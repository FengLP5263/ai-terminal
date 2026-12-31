use super::{chrome, file_icons, i18n};
use crate::{
    git::{GitClient, PatchResult, PatchSource},
    project_files::{FileBookmark, FileClient},
    project_preview::{View, ViewBookmark},
};
use crate::{
    model::{Agent, SessionAvatar},
    sidebar::Icons,
    ui_text,
};
use chrome::{TAB_HEIGHT, tab_divider};
use std::path::{Path, PathBuf};

pub struct SessionTab<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub agent: Agent,
    pub avatar: SessionAvatar,
    pub icons: &'a Icons,
}

const MAX_TAB_WIDTH: f32 = 300.0;
const TITLE_OFFSET: f32 = 28.0;
const TITLE_GAP: f32 = 5.0;
const CLOSE_WIDTH: f32 = 26.0;
const TAB_PRESSED: egui::Color32 = egui::Color32::from_rgb(45, 73, 99);

fn tab_icon(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(16.0, 0.0),
        egui::Vec2::splat(14.0),
    )
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum Target {
    Web(Box<crate::project_preview::web::Page>),
    File(PathBuf),
    Diff(PatchSource, String),
    Terminal {
        id: u64,
        shell: Agent,
        number: usize,
        directory: PathBuf,
    },
}

impl Target {
    fn terminal_id(&self) -> Option<u64> {
        match self {
            Self::Terminal { id, .. } => Some(*id),
            _ => None,
        }
    }

    fn label(&self) -> std::borrow::Cow<'_, str> {
        let path = match self {
            Self::Web(page) => return page.label().into(),
            Self::File(path) => path.as_path(),
            Self::Diff(_, path) => Path::new(path),
            Self::Terminal {
                shell, number: 1, ..
            } => return shell.label().into(),
            Self::Terminal { shell, number, .. } => {
                return format!("{} {number}", shell.label()).into();
            }
        };
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
    }
}

struct Bookmark {
    file: FileBookmark,
    view: Option<ViewBookmark>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabMode {
    Preview,
    Pinned,
    EditWhenReady,
}

struct Tab {
    target: Target,
    mode: TabMode,
    binary: bool,
    base_commit: Option<String>,
    bookmark: Option<Bookmark>,
}

pub struct DocumentTabs {
    pub root: PathBuf,
    tabs: Tabs,
}

pub enum TerminalAction {
    New(Agent),
    Close(u64),
}

impl DocumentTabs {
    /// Returning from the floating bar must not briefly reopen a background file or diff.
    pub fn select_session(&mut self) {
        self.tabs.active = None;
    }

    pub fn remove_terminal(&mut self, id: u64) {
        self.tabs.remove_terminal(id);
    }
}

#[derive(Default)]
pub(super) struct Tabs {
    entries: Vec<Tab>,
    // None selects the live session without removing any of its documents.
    active: Option<usize>,
    reveal: bool,
    viewport_width: Option<f32>,
    terminal_action: Option<TerminalAction>,
    drag: Option<TabDrag>,
}

pub(super) struct Readers<'a> {
    pub client: &'a mut FileClient,
    pub git: Option<&'a mut GitClient>,
    pub preview: &'a mut View,
    pub editors: &'a mut super::edit::Editors,
    pub path_menu: &'a mut super::breadcrumbs::MenuState,
}

impl Readers<'_> {
    fn remember_file(&mut self, ctx: &egui::Context) -> Option<Bookmark> {
        let file = self.client.take_bookmark()?;
        let view = self.preview.take_bookmark(ctx, &file.path);
        Some(Bookmark { file, view })
    }

    fn close_diff(&mut self) {
        if let Some(git) = &mut self.git
            && git.patch.is_some()
        {
            git.close_patch();
        }
    }
}

pub(super) enum TabAction {
    Select(Option<usize>),
    Pin,
    Close(usize),
    Move(usize, usize),
}

impl Tabs {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_web(&mut self) -> Option<&mut crate::project_preview::web::Page> {
        match &mut self.entries[self.active?].target {
            Target::Web(page) => Some(page),
            _ => None,
        }
    }

    fn hide_web(&mut self) {
        if let Some(page) = self.active_web() {
            page.hide();
        }
    }

    pub fn web_action(
        &mut self,
        ctx: &egui::Context,
        readers: &mut Readers<'_>,
        cmd: &crate::control::actions::WebAction,
    ) -> crate::control::ApiResult<serde_json::Value> {
        use crate::{
            control::{ApiError, actions::WebAction as W},
            project_preview::web,
        };
        use serde_json::json;
        let valid = |s: &str| {
            web::address(s).ok_or_else(|| {
                ApiError::new(
                    "invalid_url",
                    "Enter an HTTP(S) URL without credentials or an absolute local HTML path",
                )
            })
        };
        let missing = || ApiError::new("not_found", "No matching web tab in this session");
        let find = |id| {
            self.entries
                .iter()
                .position(|t| matches!(&t.target,Target::Web(p) if p.id==id))
                .ok_or_else(missing)
        };
        match cmd {
            W::Open { url } => {
                let page = web::Page::new(ctx, url.as_deref().map(valid).transpose()?);
                let id = page.id;
                self.track(readers.client, readers.git.as_deref());
                let index = self.index(Target::Web(Box::new(page)));
                self.select(ctx, readers, Some(index));
                Ok(json!({"id":id}))
            }
            W::List => {
                let tabs = self
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(i, tab)| {
                        let Target::Web(page) = &tab.target else {
                            return None;
                        };
                        Some(json!({
                            "id": page.id, "active": self.active == Some(i), "title": page.label()
                        }))
                    })
                    .collect::<Vec<_>>();
                Ok(json!({"tabs":tabs}))
            }
            W::Select { id } => {
                let i = find(*id)?;
                self.select(ctx, readers, Some(i));
                Ok(json!({"id":id}))
            }
            W::Close { id } => {
                let i = if let Some(id) = id {
                    find(*id)?
                } else {
                    self.active.ok_or_else(missing)?
                };
                let Target::Web(page) = &self.entries[i].target else {
                    return Err(missing());
                };
                let id = page.id;
                self.close(ctx, readers, i);
                Ok(json!({"closed":id}))
            }
            _ => {
                let page = self.active_web().ok_or_else(missing)?;
                let ok = match cmd {
                    W::Show => return Ok(page.status()),
                    W::ClearAddress => {
                        page.clear_address();
                        return Ok(page.status());
                    }
                    W::Zoom { percent } => {
                        if !page.set_zoom(*percent) {
                            return Err(ApiError::new(
                                "invalid_argument",
                                "Expected a web zoom percentage from 25 to 500",
                            ));
                        }
                        return Ok(page.status());
                    }
                    W::Navigate { url } => {
                        page.navigate(valid(url)?);
                        true
                    }
                    W::Back | W::Forward => page.go(matches!(cmd, W::Back)),
                    W::Reload => page.reload(),
                    _ => unreachable!(),
                };
                if !ok {
                    return Err(ApiError::new("unavailable", "Navigation is not available"));
                }
                Ok(json!({"id":page.id}))
            }
        }
    }

    // A prompt in the main session can change the project root. Only documents
    // depend on that root. Never detach a running tab from its owning session.
    pub fn keep_independent_tabs(&mut self) {
        let keep = |t: &Tab| matches!(t.target, Target::Web(_) | Target::Terminal { .. });
        self.active = self
            .active
            .filter(|&i| keep(&self.entries[i]))
            .map(|i| self.entries[..i].iter().filter(|t| keep(t)).count());
        self.entries.retain(keep);
        self.reveal = true;
        self.drag = None;
    }

    fn terminal_index(&self, id: u64) -> Option<usize> {
        self.entries
            .iter()
            .position(|t| t.target.terminal_id() == Some(id))
    }

    pub fn active_terminal(&self) -> Option<u64> {
        self.entries[self.active?].target.terminal_id()
    }

    pub fn terminal_label(&self, id: u64) -> Option<std::borrow::Cow<'_, str>> {
        Some(self.entries[self.terminal_index(id)?].target.label())
    }

    pub fn take_terminal_action(&mut self) -> Option<TerminalAction> {
        self.terminal_action.take()
    }

    pub fn open_terminal(
        &mut self,
        ctx: &egui::Context,
        readers: &mut Readers<'_>,
        id: u64,
        shell: Agent,
        directory: PathBuf,
    ) {
        self.track(readers.client, readers.git.as_deref());
        let occupied = |n: &usize| {
            self.entries.iter().any(|tab| {
                matches!(tab.target, Target::Terminal { shell: agent, number, .. } if agent == shell && number == *n)
            })
        };
        let number = (1..).find(|n| !occupied(n)).unwrap();
        let index = self.index(Target::Terminal {
            id,
            shell,
            number,
            directory,
        });
        self.select(ctx, readers, Some(index));
    }

    pub fn remove_terminal(&mut self, id: u64) {
        if let Some(index) = self.terminal_index(id) {
            self.remove(index);
        }
    }

    fn reorder(&mut self, from: usize, to: usize) {
        if from == to || from >= self.entries.len() || to >= self.entries.len() {
            return;
        }
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);
        // Reordering never selects, closes or reloads a reader.
        self.active = self.active.map(|i| chrome::drag_slot(i, to, from));
    }

    fn index(&mut self, target: Target) -> usize {
        if let Some(index) = self.entries.iter().position(|tab| tab.target == target) {
            return index;
        }
        self.entries.push(Tab {
            target,
            mode: TabMode::Pinned,
            binary: false,
            base_commit: None,
            bookmark: None,
        });
        self.entries.len() - 1
    }

    fn track(&mut self, client: &FileClient, git: Option<&GitClient>) {
        let selected = self.active.map(|index| &self.entries[index].target);
        let target = if let Some(file) = &client.file {
            if matches!(selected, Some(Target::File(path)) if *path == file.path) {
                return;
            }
            Some(Target::File(file.path.clone()))
        } else if let Some(patch) = git.and_then(|git| git.patch.as_ref()) {
            if matches!(selected, Some(Target::Diff(source, path)) if *source == patch.source && *path == patch.path)
            {
                return;
            }
            Some(Target::Diff(patch.source.clone(), patch.path.clone()))
        } else {
            None
        };
        if let Some(target) = target {
            self.hide_web();
            let index = self.index(target);
            self.reveal |= self.active != Some(index);
            self.active = Some(index);
        }
    }

    fn remember(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>) {
        self.hide_web();
        if let Some(bookmark) = readers.remember_file(ctx) {
            let index = self.index(Target::File(bookmark.file.path.clone()));
            self.entries[index].bookmark = Some(bookmark);
        }
    }

    // Only the active tab owns a document or a Git read. A saved diff can wait
    // for the target session's repository snapshot, without touching another repo.
    fn resume(&mut self, readers: &mut Readers<'_>) {
        while let Some(index) = self.active {
            let tab = &mut self.entries[index];
            match &tab.target {
                Target::File(path) if readers.client.root.is_some() => {
                    if let Some(Bookmark { file, view }) = tab.bookmark.take() {
                        readers.client.restore_bookmark(file);
                        if let Some(view) = view {
                            readers.preview.restore_bookmark(view);
                        }
                    } else {
                        readers.client.open_file(path);
                    }
                    return;
                }
                Target::Diff(source, path) => {
                    if let (Some(git), Some(root)) =
                        (readers.git.as_deref_mut(), &readers.client.root)
                        && (git.reopen_file(root, source.clone(), path)
                            || (git.snapshot.is_none() && git.loading))
                    {
                        return;
                    }
                }
                Target::Terminal { .. } | Target::Web(_) => return,
                Target::File(_) => {}
            }
            self.remove(index);
        }
    }

    pub fn update(&mut self, readers: &mut Readers<'_>) {
        let git = readers.git.as_deref();
        if readers.client.file.is_some() || git.is_some_and(|git| git.patch.is_some()) {
            self.track(readers.client, git);
        } else if self.document_active() {
            self.resume(readers);
        }
    }

    pub fn select_session(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>) {
        self.track(readers.client, readers.git.as_deref());
        if self.active.is_some() {
            self.select(ctx, readers, None);
        }
    }

    pub fn preview_active(&self) -> bool {
        self.active
            .is_some_and(|i| self.entries[i].mode == TabMode::Preview)
    }

    // Store the mode on the tab so dragging, switching sessions or a pending
    // reader cannot transfer a pin request to a different document.
    pub fn pin(&mut self) {
        if let Some(i) = self.active {
            let tab = &mut self.entries[i];
            tab.mode = if matches!(tab.target, Target::File(_)) {
                TabMode::EditWhenReady
            } else {
                TabMode::Pinned
            };
        }
    }

    pub fn prepare_edit(
        &mut self,
        ctx: &egui::Context,
        client: &FileClient,
        preview: &mut View,
        editors: &mut super::edit::Editors,
    ) {
        let Some(index) = self.active else { return };
        let tab = &mut self.entries[index];
        let (Some(root), Some(file)) = (&client.root, &client.file) else {
            return;
        };
        if !matches!(&tab.target, Target::File(path) if path == &file.path) {
            return;
        }
        // Editors are shared by root and path, including sessions restored
        // after a root change. Never treat a draft as a disposable preview.
        if tab.mode == TabMode::Preview
            && editors
                .active(root, &file.path)
                .is_some_and(super::edit::Editor::blocks_close)
        {
            tab.mode = TabMode::EditWhenReady;
        }
        if tab.mode == TabMode::EditWhenReady && !file.loading {
            tab.mode = TabMode::Pinned;
            if let Some(data) = &file.data
                && super::can_edit(file)
            {
                preview.prepare(ctx, &file.path, data);
                preview.set_source(true);
                editors.open(ctx, root, &file.path, data.stamp);
            }
        }
    }

    // Only the previous preview is replaceable. Reopening a pinned document
    // selects it without displacing a different preview or losing its bookmark.
    fn activate_document(&mut self, target: Target) {
        let index = if let Some(i) = self.entries.iter().position(|t| t.target == target) {
            i
        } else {
            let tab = Tab {
                target,
                mode: TabMode::Preview,
                binary: false,
                base_commit: None,
                bookmark: None,
            };
            if let Some(i) = self.entries.iter().position(|t| t.mode == TabMode::Preview) {
                self.entries[i] = tab;
                i
            } else {
                self.entries.push(tab);
                self.entries.len() - 1
            }
        };
        self.drag = None;
        self.active = Some(index);
        self.reveal = true;
    }

    pub fn open(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, path: &Path) {
        if readers.client.root.is_none() {
            return;
        }
        self.track(readers.client, readers.git.as_deref());
        if readers
            .client
            .file
            .as_ref()
            .is_some_and(|file| file.path == path)
        {
            return;
        }
        self.remember(ctx, readers);
        readers.close_diff();
        self.activate_document(Target::File(path.into()));
        self.resume(readers);
        self.prepare_edit(ctx, readers.client, readers.preview, readers.editors);
    }

    pub fn open_diff(
        &mut self,
        ctx: &egui::Context,
        readers: &mut Readers<'_>,
        source: PatchSource,
        path: &str,
    ) -> bool {
        self.track(readers.client, readers.git.as_deref());
        let Some(git) = readers.git.as_deref_mut() else {
            return false;
        };
        if !git.open_file(source.clone(), path) {
            return false;
        }
        self.remember(ctx, readers);
        self.activate_document(Target::Diff(source, path.to_owned()));
        true
    }

    pub fn save(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>) -> Option<DocumentTabs> {
        self.track(readers.client, readers.git.as_deref());
        if self.entries.is_empty() {
            return None;
        }
        let root = readers.client.root.clone().unwrap_or_default();
        self.drag = None;
        self.remember(ctx, readers);
        Some(DocumentTabs {
            root,
            tabs: std::mem::take(self),
        })
    }

    pub fn restore(&mut self, saved: DocumentTabs, readers: &mut Readers<'_>) {
        *self = saved.tabs;
        if readers.client.root.as_ref() != Some(&saved.root) {
            self.keep_independent_tabs();
        }
        self.reveal = true;
        self.resume(readers);
    }

    fn select(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, index: Option<usize>) {
        self.remember(ctx, readers);
        readers.close_diff();
        self.active = index;
        self.reveal = true;
        self.resume(readers);
    }

    fn remove(&mut self, index: usize) {
        self.drag = None;
        self.entries.remove(index);
        if self.active != Some(index) {
            self.active = self
                .active
                .map(|active| active - usize::from(index < active));
            return;
        }
        self.active = self
            .entries
            .len()
            .checked_sub(1)
            .map(|last| index.min(last));
        self.reveal = true;
    }

    fn close(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, index: usize) -> bool {
        if let (Some(root), Target::File(path)) =
            (&readers.client.root, &self.entries[index].target)
            && !readers.editors.close_tab(ctx, root, path)
        {
            if self.active != Some(index) {
                self.select(ctx, readers, Some(index));
            }
            return false;
        }
        if self.active == Some(index) {
            if readers.client.file.is_some() {
                readers.client.close_file();
            }
            readers.preview.clear(ctx);
            readers.close_diff();
            self.remove(index);
            self.resume(readers);
        } else {
            self.remove(index);
        }
        true
    }

    pub fn close_current(
        &mut self,
        ctx: &egui::Context,
        readers: &mut Readers<'_>,
        diff: bool,
    ) -> bool {
        self.track(readers.client, readers.git.as_deref());
        if let Some(index) = self.active
            && self.document_active()
            && !matches!(self.entries[index].target, Target::Web(_))
            && matches!(self.entries[index].target, Target::Diff(..)) == diff
        {
            self.close(ctx, readers, index)
        } else {
            true
        }
    }

    pub fn apply(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, action: TabAction) {
        match action {
            TabAction::Select(index) => self.select(ctx, readers, index),
            TabAction::Pin => {
                self.pin();
                self.prepare_edit(ctx, readers.client, readers.preview, readers.editors);
            }
            TabAction::Move(from, to) => self.reorder(from, to),
            TabAction::Close(index) => {
                if let Some(id) = self.entries[index].target.terminal_id() {
                    self.terminal_action = Some(TerminalAction::Close(id));
                } else {
                    self.close(ctx, readers, index);
                }
            }
        }
    }

    pub fn document_active(&self) -> bool {
        self.active.is_some() && self.active_terminal().is_none()
    }

    pub fn has_tabs(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn multiple(&self) -> bool {
        self.entries.len() > 1
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        client: &FileClient,
        patch: Option<&PatchResult>,
        session: Option<SessionTab<'_>>,
        editors: &super::edit::Editors,
    ) -> Option<TabAction> {
        if let Some(tab) = self.active.map(|active| &mut self.entries[active])
            && let Target::Diff(source, path) = &tab.target
            && let Some(patch) = patch.filter(|p| p.source == *source && p.path == *path)
            && let Some(data) = &patch.data
        {
            tab.binary = data.binary;
            // Inactive tabs no longer own a patch. Keep the revision, not the file contents.
            if tab.base_commit != data.base_commit {
                tab.base_commit.clone_from(&data.base_commit);
            }
        }
        let band = ui.available_rect_before_wrap();
        let mut action = None;
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = TAB_HEIGHT;
        let available = band.width().max(1.0);
        let divider = tab_divider(ui);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(band.min, egui::vec2(band.width(), height)),
            0,
            egui::Color32::from_rgb(23, 23, 22),
        );
        ui.painter()
            .hline(band.x_range(), band.top() + height, divider);
        let owner = session.as_ref().map(|s| s.id);
        let session_width = session.map_or(0.0, |session| {
            let (width, clicked) = session_tab(ui, session, self.active.is_none(), band, divider);
            if clicked && self.active.is_some() {
                action = Some(TabAction::Select(None));
            }
            width
        });
        let tab_width = (available - session_width).max(1.0);
        let resized = self
            .viewport_width
            .replace(tab_width)
            .is_some_and(|previous| (previous - tab_width).abs() >= 0.5);
        self.reveal |= resized;
        let mut viewport = band;
        viewport.min.x += session_width;
        viewport.max.x = viewport.left() + tab_width;
        viewport.max.y = viewport.top() + height + 4.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(viewport), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(viewport));
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                bar_width: 4.0,
                floating_width: 2.0,
                floating_allocated_width: 4.0,
                bar_inner_margin: 0.0,
                dormant_background_opacity: 0.0,
                active_background_opacity: 0.0,
                dormant_handle_opacity: 0.13,
                active_handle_opacity: 0.24,
                ..egui::style::ScrollStyle::floating()
            };
            ui.spacing_mut().scroll.fade.strength = 0.0;
            chrome::scroll(
                ui,
                egui::ScrollArea::horizontal()
                    .id_salt(("project-document-tabs", owner))
                    .auto_shrink([false, true]),
                |ui| {
                    ui.horizontal(|ui| {
                        if let Some(change) = self.row(ui, client, patch, editors, viewport) {
                            action = Some(change);
                        }
                    });
                },
            );
        });
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        }
        ui.spacing_mut().item_spacing.y = spacing;
        action
    }

    fn row(
        &mut self,
        ui: &mut egui::Ui,
        client: &FileClient,
        patch: Option<&PatchResult>,
        editors: &super::edit::Editors,
        viewport: egui::Rect,
    ) -> Option<TabAction> {
        let root = client.root.as_deref();
        let font = super::navigation_font(ui);
        let locale = i18n::locale(ui.ctx());
        let divider = tab_divider(ui);
        let mut action = None;
        ui.spacing_mut().item_spacing.x = 0.0;

        // Measure once, independently of hover, dirty and active states. The
        // same layout drives painting, hit testing and drag insertion.
        let limit = viewport.width().clamp(88.0, MAX_TAB_WIDTH);
        let layouts: Vec<_> = self
            .entries
            .iter()
            .map(|tab| tab.layout(ui, &font, limit))
            .collect();
        let drag = self.drag_preview(ui, viewport, &layouts);
        let reveal = drag.is_none() && std::mem::take(&mut self.reveal);
        if let Some(preview) = drag
            && preview.dropped
        {
            action = Some(TabAction::Move(preview.source, preview.target));
        }
        for slot in 0..self.entries.len() {
            let index = drag.map_or(slot, |d| chrome::drag_slot(slot, d.source, d.target));
            let tab = &self.entries[index];
            let active = self.active == Some(index);
            let name = tab.target.label();

            let layout = &layouts[index];
            let (_, rect) = ui.allocate_space(egui::vec2(layout.width, TAB_HEIGHT));
            let mut open_rect = rect;
            open_rect.max.x -= CLOSE_WIDTH;
            let button = ui.interact(
                open_rect,
                ui.make_persistent_id(("document-tab", &tab.target)),
                egui::Sense::click_and_drag(),
            );
            button.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &*name)
            });
            if active && reveal {
                ui.scroll_to_rect_animation(
                    rect,
                    (rect.width() > viewport.width()).then_some(egui::Align::Max),
                    egui::style::ScrollAnimation::none(),
                );
            }

            let unsaved = matches!(&tab.target, Target::File(path)
                if root.is_some_and(|root| editors.unsaved(root, path)));
            let saving = matches!(&tab.target, Target::File(path)
                if root.and_then(|root| editors.active(root, path)).is_some_and(super::edit::Editor::saving));
            let hit = egui::Rect::from_min_max(egui::pos2(open_rect.right(), rect.top()), rect.max);
            if let Some(preview) = drag
                && !preview.dropped
                && index == preview.source
            {
                preview.paint_gap(ui, rect);
                let floating = preview.foreground(ui);
                tab.paint(&floating, preview.rect, layout, font.size, true);
                let hit = hit.translate(preview.rect.min - rect.min);
                super::paint_close_indicator(&floating, hit, unsaved, active, false);
                continue;
            }
            let hovered = drag.is_none() && ui.rect_contains_pointer(rect);
            let pressed = drag.is_none() && tab_pressed(&button);
            paint_tab(ui, rect, active, pressed, hovered, divider);
            tab.paint(ui, rect, layout, font.size, active || pressed);
            if drag.is_some() {
                super::paint_close_indicator(ui, hit, unsaved, active, false);
                continue;
            }
            if button.double_clicked()
                && active
                && matches!(tab.target, Target::File(_) | Target::Diff(..))
            {
                action = Some(TabAction::Pin);
            } else if button.clicked() && !active {
                action = Some(TabAction::Select(Some(index)));
            }
            let path = tab.path();
            let button = button.on_hover_ui(|ui| {
                let Some(path) = path else {
                    if let Target::Web(page) = &tab.target {
                        ui.label(name.as_ref());
                        let url = page.url();
                        if !url.is_empty() {
                            ui_text::multiline_label(ui, &url);
                        }
                    }
                    if let Target::Terminal { directory, .. } = &tab.target {
                        ui.label(name.as_ref());
                        ui_text::multiline_label(ui, &directory.to_string_lossy());
                    }
                    return;
                };
                if let Target::Diff(PatchSource::Commit(id), _) = &tab.target {
                    ui.monospace(crate::git_ui::diff::revision_label(
                        id,
                        tab.base_commit.as_deref(),
                    ));
                    if tab.mode == TabMode::Preview {
                        ui.weak(locale.text(
                            "预览 · 双击保留标签",
                            "Preview · Double-click to keep the tab",
                        ));
                    }
                } else {
                    if tab.mode == TabMode::Preview {
                        ui.weak(locale.text(
                            "预览 · 双击保留标签，可编辑文件将进入编辑",
                            "Preview · Double-click to keep the tab and edit supported files",
                        ));
                    }
                    if root.is_some() {
                        ui_text::multiline_label(ui, &path.to_string_lossy());
                    }
                }
                let full_path = root.map(|root| root.join(path));
                ui_text::multiline_label(
                    ui,
                    &full_path.as_deref().unwrap_or(path).to_string_lossy(),
                );
                if let Target::Diff(PatchSource::WorkingTree, _) = &tab.target {
                    ui.weak(locale.text("本地更改", "Local changes"));
                }
                if let Some(patch) = patch.filter(|_| active) {
                    crate::git_ui::diff::show_metadata(ui, patch);
                }
            });
            if let Some(path) = path {
                crate::dialogs::context_menu(&button, |ui| {
                    super::path_menu(ui, client, path, matches!(tab.target, Target::File(_)));
                });
            }
            if super::document_close(
                ui,
                hit,
                if self.multiple() {
                    ui.make_persistent_id(("close-document-tab", &tab.target))
                } else {
                    egui::Id::new(match tab.target {
                        Target::Web(_) => "project-web-close",
                        Target::Terminal { .. } => "project-terminal-close",
                        Target::File(_) => "project-document-close",
                        Target::Diff(..) => "git-diff-close",
                    })
                },
                unsaved,
                saving,
                active || hovered,
            ) {
                action = Some(TabAction::Close(index));
            }
        }

        action
    }
}

struct TabLayout {
    width: f32,
    title: std::sync::Arc<egui::Galley>,
    badge: Option<std::sync::Arc<egui::Galley>>,
}

impl Tab {
    fn path(&self) -> Option<&Path> {
        match &self.target {
            Target::File(path) => Some(path),
            Target::Diff(_, path) => Some(Path::new(path)),
            Target::Web(_) | Target::Terminal { .. } => None,
        }
    }

    fn layout(&self, ui: &egui::Ui, font: &egui::FontId, limit: f32) -> TabLayout {
        let locale = i18n::locale(ui.ctx());
        let badge = match &self.target {
            Target::Web(_) | Target::File(_) | Target::Terminal { .. } => None,
            Target::Diff(PatchSource::Commit(id), _) => Some(id.chars().take(7).collect()),
            Target::Diff(PatchSource::WorkingTree, _) => {
                Some(locale.text("更改", "Changes").to_owned())
            }
        }
        .map(|text| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), chrome::SECONDARY)
        })
        .filter(|badge| limit - CLOSE_WIDTH - badge.size().x >= 68.0);
        let badge_width = badge.as_ref().map_or(0.0, |g| g.size().x.ceil() + 8.0);
        let padding = TITLE_OFFSET + TITLE_GAP + CLOSE_WIDTH + badge_width;
        let title = ui_text::layout_styled_rows(
            ui.ctx(),
            &self.target.label(),
            font.clone(),
            egui::Color32::PLACEHOLDER,
            limit - padding,
            1,
            self.mode == TabMode::Preview,
        );
        TabLayout {
            width: (padding + title.size().x.ceil()).clamp(74.0, limit),
            title,
            badge,
        }
    }

    // Both the strip and the moving tab use the original icon, name and revision.
    fn paint(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        layout: &TabLayout,
        font_size: f32,
        bright: bool,
    ) {
        let mut open_rect = rect;
        open_rect.max.x -= CLOSE_WIDTH;
        let color = if bright {
            chrome::TEXT
        } else {
            chrome::SECONDARY
        };
        let icon = tab_icon(rect);
        if matches!(self.target, Target::Web(_)) {
            chrome::codicon(ui.painter(), icon.center(), "\u{eb01}", color);
        } else if let Target::Terminal { shell, .. } = self.target {
            chrome::paint_shell(ui.painter(), icon, shell);
        } else if let Some(path) = self.path() {
            file_icons::icon(path.to_string_lossy().as_ref(), self.binary).paint(ui, icon);
        }
        let painter = ui
            .painter()
            .with_clip_rect(open_rect.intersect(ui.clip_rect()));
        let pos = rect.left_center() + egui::vec2(TITLE_OFFSET, -layout.title.size().y / 2.0);
        painter.galley(pos, layout.title.clone(), color);
        ui_text::paint_emoji(&painter, pos, &layout.title, font_size, color);
        if let Some(badge) = &layout.badge {
            let origin =
                open_rect.right_center() - egui::vec2(badge.size().x + 3.0, badge.size().y / 2.0);
            painter.galley(origin, badge.clone(), chrome::SECONDARY);
        }
    }
}

#[derive(Clone, Copy)]
struct TabDrag {
    id: egui::Id,
    source: usize,
    grab: egui::Vec2,
}

#[derive(Clone, Copy)]
struct DragPreview {
    source: usize,
    target: usize,
    rect: egui::Rect,
    dropped: bool,
}

impl Tabs {
    fn drag_preview(
        &mut self,
        ui: &egui::Ui,
        viewport: egui::Rect,
        layouts: &[TabLayout],
    ) -> Option<DragPreview> {
        let ctx = ui.ctx();
        // Read the pressed tab before projecting the row, so even the first
        // drag frame can open a gap without shifting the original grab point.
        if let Some(id) = ctx.drag_started_id()
            && let Some(response) = ctx.read_response(id)
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(source) = self
                .entries
                .iter()
                .position(|t| ui.make_persistent_id(("document-tab", &t.target)) == id)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some(TabDrag {
                id,
                source,
                grab: origin - response.rect.min,
            });
        }
        let drag = self.drag?;
        // Consume Escape before an active shell or image viewer can handle it.
        if ui.input_mut(|i| !i.focused || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.drag = None;
            return None;
        }
        let dropped = ctx.drag_stopped_id() == Some(drag.id)
            && ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
        if !dropped && ctx.dragged_id() != Some(drag.id) {
            self.drag = None;
            return None;
        }
        let pos = ui.input(|i| i.pointer.interact_pos())?;
        let size = egui::vec2(layouts.get(drag.source)?.width, TAB_HEIGHT);
        let rect = egui::Rect::from_min_size(pos - drag.grab, size);
        let inside = viewport.contains(pos);
        if dropped && !inside {
            return None;
        }
        // Compare against the midpoints with the source removed, so opening
        // a gap cannot change the target while the pointer stays still.
        let start = ui.cursor().left();
        let mut target = drag.source;
        if inside {
            target = 0;
            let mut left = start;
            for (index, layout) in layouts.iter().enumerate() {
                if index == drag.source {
                    continue;
                }
                if rect.left() < left + layout.width * 0.5 {
                    break;
                }
                left += layout.width;
                target += 1;
            }
        }
        if !dropped {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            if inside {
                let end = start + layouts.iter().map(|l| l.width).sum::<f32>();
                scroll_dragged_tab(ui, viewport, pos, start, end);
            }
        }
        Some(DragPreview {
            source: drag.source,
            target,
            rect,
            dropped,
        })
    }
}

impl DragPreview {
    fn paint_gap(self, ui: &egui::Ui, rect: egui::Rect) {
        let gap = rect.shrink(1.0);
        ui.painter()
            .rect_filled(gap, 2, egui::Color32::from_gray(18));
        ui.painter().rect_stroke(
            gap,
            2,
            egui::Stroke::new(1.0, chrome::BORDER),
            egui::StrokeKind::Inside,
        );
        let edge = if self.target > self.source {
            gap.right()
        } else {
            gap.left()
        };
        ui.painter()
            .vline(edge, gap.y_range(), egui::Stroke::new(2.0, chrome::WORKING));
    }

    fn foreground(self, ui: &mut egui::Ui) -> egui::Ui {
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("tab-drag-preview"));
        let mut floating = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(self.rect));
        floating.set_clip_rect(ui.ctx().content_rect());
        let painter = floating.painter();
        painter.rect_filled(
            self.rect.translate(egui::vec2(0.0, 3.0)).expand(2.0),
            4,
            egui::Color32::from_black_alpha(100),
        );
        painter.rect_filled(self.rect, 2, TAB_PRESSED);
        painter.rect_stroke(
            self.rect,
            2,
            egui::Stroke::new(1.0, egui::Color32::from_gray(76)),
            egui::StrokeKind::Inside,
        );
        painter.hline(
            self.rect.x_range(),
            self.rect.top() + 1.0,
            egui::Stroke::new(1.5, chrome::WORKING),
        );
        floating
    }
}

fn scroll_dragged_tab(ui: &egui::Ui, viewport: egui::Rect, pos: egui::Pos2, start: f32, end: f32) {
    let edge = (viewport.width() / 4.0).min(24.0);
    let direction = if pos.x < viewport.left() + edge && start < viewport.left() - 0.5 {
        1.0
    } else if pos.x > viewport.right() - edge && end > viewport.right() + 0.5 {
        -1.0
    } else {
        return;
    };
    let step = ui.input(|i| i.stable_dt.min(0.05)) * 620.0;
    ui.scroll_with_delta_animation(
        egui::vec2(direction * step, 0.0),
        egui::style::ScrollAnimation::none(),
    );
    ui.ctx().request_repaint();
}

// Show the press immediately, but wait for a click before switching documents.
// The same press may turn into a reorder without ever activating the tab.
fn tab_pressed(response: &egui::Response) -> bool {
    response.is_pointer_button_down_on() && response.ctx.input(|i| i.pointer.primary_down())
}

fn paint_tab(
    ui: &egui::Ui,
    rect: egui::Rect,
    active: bool,
    pressed: bool,
    hovered: bool,
    divider: egui::Stroke,
) {
    if pressed {
        ui.painter().rect_filled(rect, 0, TAB_PRESSED);
    } else if hovered && !active {
        ui.painter().rect_filled(rect, 0, chrome::HOVER);
    }
    // Keep the strip background visible. Only the current tab owns the top line.
    if active {
        ui.painter().hline(
            rect.x_range(),
            rect.top() + 1.0,
            egui::Stroke::new(2.0, chrome::WORKING),
        );
    }
    ui.painter()
        .vline(rect.right() - divider.width / 2.0, rect.y_range(), divider);
}

// Keep the terminal reachable even when the file strip overflows.
fn session_tab(
    ui: &mut egui::Ui,
    session: SessionTab<'_>,
    active: bool,
    band: egui::Rect,
    divider: egui::Stroke,
) -> (f32, bool) {
    let name = session.name;
    let font = super::navigation_font(ui);
    // Pin the session while leaving room for a document on narrow panes.
    let limit = (band.width() * 0.5).min(210.0);
    let label = (limit >= 88.0).then(|| {
        ui_text::layout_font_rows(
            ui.ctx(),
            name,
            font.clone(),
            egui::Color32::PLACEHOLDER,
            limit - TITLE_OFFSET - 10.0,
            1,
        )
    });
    let width = label.as_ref().map_or(TAB_HEIGHT, |text| {
        (TITLE_OFFSET + text.size().x.ceil() + 10.0).clamp(64.0, limit)
    });
    let rect = egui::Rect::from_min_size(band.min, egui::vec2(width, TAB_HEIGHT));
    let title = i18n::tr(ui.ctx(), "终端", "Terminal");
    let response = ui
        .interact(
            rect,
            egui::Id::new("project-session-tab"),
            egui::Sense::click(),
        )
        .on_hover_ui(|ui| {
            ui_text::multiline_label(ui, &format!("{title} · {name}"));
        });
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            active,
            format!("{title} · {name}"),
        )
    });
    let hovered = ui.rect_contains_pointer(rect);
    let pressed = tab_pressed(&response);
    paint_tab(ui, rect, active, pressed, hovered, divider);
    let mut icon = tab_icon(rect);
    if let Some(label) = label {
        let color = if active || pressed {
            chrome::TEXT
        } else {
            chrome::SECONDARY
        };
        let pos = rect.left_center() + egui::vec2(TITLE_OFFSET, -label.size().y * 0.5);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.galley(pos, label.clone(), color);
        ui_text::paint_emoji(&painter, pos, &label, font.size, color);
    } else {
        icon.set_center(rect.center());
    }
    // The tab slot already matches a file icon. Only sidebar and floating discs need padding.
    let icon = chrome::pixel_aligned_square(icon.center(), icon.width(), ui.pixels_per_point());
    if !session.icons.paint_portrait(
        ui.painter(),
        icon,
        session.avatar,
        egui::Id::new(("tab-avatar", session.id)),
        hovered,
    ) {
        session
            .icons
            .paint_agent_icon(ui.painter(), icon, session.agent);
    }
    if response.clicked() {
        response.surrender_focus();
    }
    (width, response.clicked())
}
