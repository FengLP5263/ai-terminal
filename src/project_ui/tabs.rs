use super::{chrome, file_icons, i18n};
use crate::ui_text;
use crate::{
    git::{GitClient, PatchResult, PatchSource},
    project_files::{FileBookmark, FileClient},
    project_preview::{View, ViewBookmark},
};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq, Hash)]
enum Target {
    File(PathBuf),
    Diff(PatchSource, String),
}

impl Target {
    fn path(&self) -> &Path {
        match self {
            Self::File(path) => path,
            Self::Diff(_, path) => Path::new(path),
        }
    }
}

struct Bookmark {
    file: FileBookmark,
    view: Option<ViewBookmark>,
}

struct Tab {
    target: Target,
    binary: bool,
    bookmark: Option<Bookmark>,
}

pub struct DocumentTabs {
    pub root: PathBuf,
    tabs: Tabs,
}

#[derive(Default)]
pub(super) struct Tabs {
    entries: Vec<Tab>,
    active: Option<usize>,
    reveal: bool,
    viewport_width: Option<f32>,
}

pub(super) struct Readers<'a> {
    pub client: &'a mut FileClient,
    pub git: Option<&'a mut GitClient>,
    pub preview: &'a mut View,
    pub editors: &'a mut super::edit::Editors,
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
    Select(usize),
    Close(usize),
}

impl Tabs {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn index(&mut self, target: Target) -> usize {
        if let Some(index) = self.entries.iter().position(|tab| tab.target == target) {
            return index;
        }
        self.entries.push(Tab {
            target,
            binary: false,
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
            let index = self.index(target);
            self.reveal |= self.active != Some(index);
            self.active = Some(index);
        }
    }

    fn remember(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>) {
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
                Target::File(_) => {}
            }
            self.remove_active(index);
        }
    }

    pub fn update(&mut self, readers: &mut Readers<'_>) {
        let git = readers.git.as_deref();
        if readers.client.file.is_some() || git.is_some_and(|git| git.patch.is_some()) {
            self.track(readers.client, git);
        } else if self.active.is_some() {
            self.resume(readers);
        }
    }

    pub fn open(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, path: &Path) {
        if readers.client.root.is_none() {
            return;
        }
        self.track(readers.client, readers.git.as_deref());
        let index = self.index(Target::File(path.into()));
        if self.active != Some(index) {
            self.select(ctx, readers, index);
        }
    }

    pub fn open_diff(
        &mut self,
        ctx: &egui::Context,
        readers: &mut Readers<'_>,
        source: PatchSource,
        path: &str,
    ) {
        self.track(readers.client, readers.git.as_deref());
        let Some(git) = readers.git.as_deref_mut() else {
            return;
        };
        if !git.open_file(source.clone(), path) {
            return;
        }
        self.remember(ctx, readers);
        self.active = Some(self.index(Target::Diff(source, path.to_owned())));
        self.reveal = true;
    }

    pub fn save(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>) -> Option<DocumentTabs> {
        self.track(readers.client, readers.git.as_deref());
        self.active?;
        let root = readers.client.root.clone()?;
        self.remember(ctx, readers);
        Some(DocumentTabs {
            root,
            tabs: std::mem::take(self),
        })
    }

    pub fn restore(&mut self, saved: DocumentTabs, readers: &mut Readers<'_>) {
        if readers.client.root.as_ref() == Some(&saved.root) {
            *self = saved.tabs;
            self.reveal = true;
            self.resume(readers);
        }
    }

    fn select(&mut self, ctx: &egui::Context, readers: &mut Readers<'_>, index: usize) {
        self.remember(ctx, readers);
        readers.close_diff();
        self.active = Some(index);
        self.reveal = true;
        self.resume(readers);
    }

    fn remove_active(&mut self, index: usize) {
        self.entries.remove(index);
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
                self.select(ctx, readers, index);
            }
            return false;
        }
        if self.active == Some(index) {
            if readers.client.file.is_some() {
                readers.client.close_file();
            }
            readers.preview.clear(ctx);
            readers.close_diff();
            self.remove_active(index);
            self.resume(readers);
        } else {
            self.entries.remove(index);
            self.active = self
                .active
                .map(|active| active - usize::from(index < active));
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
            TabAction::Close(index) => {
                self.close(ctx, readers, index);
            }
        }
    }

    pub fn has_document(&self) -> bool {
        self.active.is_some()
    }

    pub fn multiple(&self) -> bool {
        self.entries.len() > 1
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        root: Option<&Path>,
        patch: Option<&PatchResult>,
        waiting: bool,
        editors: &super::edit::Editors,
        switch: Option<&mut bool>,
    ) -> Option<TabAction> {
        let active = self.active?;
        let tab = &mut self.entries[active];
        if let Target::Diff(source, path) = &tab.target
            && let Some(patch) = patch.filter(|p| p.source == *source && p.path == *path)
            && let Some(data) = &patch.data
        {
            tab.binary = data.binary;
        }
        if !self.multiple() && !waiting {
            return None;
        }
        let band = ui.available_rect_before_wrap();
        let rail = if switch.is_some() {
            chrome::TOOL_SIZE + 12.0
        } else {
            0.0
        };
        let tab_width = (band.width() - rail).max(1.0);
        let resized = self
            .viewport_width
            .replace(tab_width)
            .is_some_and(|previous| (previous - tab_width).abs() >= 0.5);
        let reveal = std::mem::take(&mut self.reveal) || resized;
        let locale = i18n::locale(ui.ctx());
        let font = super::navigation_font(ui);
        let mut change = None;
        let mut close = None;
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        let height = 36.0;
        let divider = egui::Stroke::new(
            1.0 / ui.pixels_per_point(),
            egui::Color32::from_rgb(48, 48, 45),
        );
        ui.painter().rect_filled(
            egui::Rect::from_min_size(band.min, egui::vec2(band.width(), height)),
            0,
            egui::Color32::from_rgb(23, 23, 22),
        );
        ui.painter()
            .hline(band.x_range(), band.top() + height, divider);
        if let Some(source) = switch {
            let rect = egui::Rect::from_center_size(
                egui::pos2(band.right() - rail * 0.5, band.top() + height * 0.5),
                egui::Vec2::splat(chrome::TOOL_SIZE),
            );
            chrome::preview_action(ui, rect, source);
        }
        ui.scope(|ui| {
            ui.set_max_width(tab_width);
            ui.set_clip_rect(ui.clip_rect().intersect(band.with_max_x(band.left()+tab_width)));
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                bar_width: 4.0,
                floating_width: 2.0,
                floating_allocated_width: 4.0,
                bar_inner_margin: 0.0,
                dormant_background_opacity: 0.0,
                active_background_opacity: 0.0,
                interact_background_opacity: 0.0,
                dormant_handle_opacity: 0.13,
                active_handle_opacity: 0.24,
                interact_handle_opacity: 0.38,
                ..egui::style::ScrollStyle::floating()
            };
            ui.spacing_mut().scroll.fade.strength = 0.0;
            egui::ScrollArea::horizontal()
                .id_salt("project-document-tabs")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (index, tab) in self.entries.iter().enumerate() {
                            let path = tab.target.path();
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            let close_width = 26.0;
                            let badge = match &tab.target {
                                Target::File(_) => None,
                                Target::Diff(PatchSource::Commit(id), _) => {
                                    Some(id.chars().take(7).collect())
                                }
                                Target::Diff(PatchSource::WorkingTree, _) => {
                                    Some(locale.text("更改", "Changes").to_owned())
                                }
                            }
                            .map(|text| {
                                ui.painter()
                                    .layout_no_wrap(text, font.clone(), chrome::SECONDARY)
                            });
                            let badge_width = badge.as_ref().map_or(0.0, |g| g.size().x + 8.0);
                            let padding = 32.0 + close_width + badge_width;
                            let color = if index == active {
                                chrome::TEXT
                            } else {
                                chrome::SECONDARY
                            };
                            let galley = ui_text::layout_font_rows(
                                ui.ctx(),
                                &name,
                                font.clone(),
                                color,
                                172.0,
                                1,
                            );
                            let width = (galley.size().x + padding).clamp(80.0, 172.0 + padding);
                            let (_, rect) = ui.allocate_space(egui::vec2(width, height));
                            let mut open_rect = rect;
                            open_rect.max.x -= close_width;
                            let button = ui
                                .interact(
                                    open_rect,
                                    ui.make_persistent_id(("document-tab", &tab.target)),
                                    egui::Sense::click(),
                                )
                                .on_hover_ui(|ui| {
                                    ui_text::multiline_label(ui, &path.to_string_lossy());
                                    if let Some(root) = root {
                                        ui_text::multiline_label(
                                            ui,
                                            &root.join(path).to_string_lossy(),
                                        );
                                    }
                                    if let Target::Diff(source, _) = &tab.target {
                                        match source {
                                            PatchSource::Commit(id) => ui.weak(id),
                                            PatchSource::WorkingTree => {
                                                ui.weak(locale.text("本地更改", "Local changes"))
                                            }
                                        };
                                    }
                                    if let Some(patch) = patch.filter(|_| index == active) {
                                        crate::git_ui::diff::show_metadata(ui, patch);
                                    }
                                });
                            button.context_menu(|ui| super::copy_path_menu(ui, root, path));
                            button.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    true,
                                    active == index,
                                    &*name,
                                )
                            });
                            let hovered = ui.rect_contains_pointer(rect);
                            if active == index || hovered {
                                ui.painter().rect_filled(
                                    if active == index {
                                        rect.expand2(egui::vec2(0.0, divider.width / 2.0))
                                    } else {
                                        rect
                                    },
                                    0,
                                    if active == index {
                                        chrome::DOCUMENT_BG
                                    } else {
                                        chrome::HOVER
                                    },
                                );
                            }
                            if active == index {
                                ui.painter().hline(
                                    rect.x_range(),
                                    rect.top() + 1.0,
                                    egui::Stroke::new(1.0, chrome::WORKING),
                                );
                                if reveal {
                                    ui.scroll_to_rect_animation(
                                        rect,
                                        (rect.width() > tab_width).then_some(egui::Align::Max),
                                        egui::style::ScrollAnimation::none(),
                                    );
                                }
                            }
                            ui.painter().vline(
                                rect.right() - divider.width / 2.0,
                                rect.y_range(),
                                divider,
                            );
                            let icon = egui::Rect::from_center_size(
                                egui::pos2(rect.left() + 16.0, rect.center().y),
                                egui::Vec2::splat(14.0),
                            );
                            file_icons::icon(path.to_string_lossy().as_ref(), tab.binary)
                                .paint(ui, icon);
                            let label = egui::Rect::from_min_max(
                                egui::pos2(icon.right() + 5.0, rect.top()),
                                open_rect.max - egui::vec2(badge_width, 0.0),
                            );
                            let painter =
                                ui.painter().with_clip_rect(label.intersect(ui.clip_rect()));
                            let pos = label.left_center() - egui::vec2(0.0, galley.size().y / 2.0);
                            painter.galley(pos, galley.clone(), color);
                            ui_text::paint_emoji(&painter, pos, &galley, font.size, color);
                            if let Some(badge) = badge {
                                let origin = open_rect.right_center()
                                    - egui::vec2(badge.size().x + 3.0, badge.size().y / 2.0);
                                ui.painter().galley(origin, badge, chrome::SECONDARY);
                            }
                            if button.clicked() && index != active {
                                change = Some(index);
                            }
                            {
                                let hit = egui::Rect::from_min_max(
                                    egui::pos2(open_rect.right(), rect.top()),
                                    rect.max,
                                );
                                let unsaved = matches!(&tab.target, Target::File(path)
                                    if root.is_some_and(|root| editors.unsaved(root, path)));
                                let saving = matches!(&tab.target, Target::File(path)
                                    if root.and_then(|root| editors.active(root, path)).is_some_and(super::edit::Editor::saving));
                                if super::document_close(
                                    ui,
                                    hit,
                                    ui.make_persistent_id(("close-document-tab", &tab.target)),
                                    unsaved,
                                    saving,
                                    active == index || hovered,
                                ) {
                                    close = Some(index);
                                }
                            }
                        }
                    });
                });
        });
        ui.spacing_mut().item_spacing.y = spacing;
        close
            .map(TabAction::Close)
            .or_else(|| change.map(TabAction::Select))
    }
}
