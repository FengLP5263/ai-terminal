use super::{FOLD_GUTTER, FileClient, document_surface, font, source_gutter};
use crate::{
    chrome, dialogs,
    git::{PatchKind, PatchLine, syntax},
    i18n,
    project_files::{
        FileError, Stamp,
        edit::{MAX_EDIT_BYTES, Snapshot},
    },
};
use egui::Context;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};

mod fold;
use fold::Fold;

type Reply<T> = Receiver<Result<T, FileError>>;

#[derive(Default)]
pub(super) struct Editors {
    entries: Vec<Editor>,
    highlight: Option<Highlight>,
}

struct Highlight {
    root: PathBuf,
    path: PathBuf,
    reply: Reply<SourceStyle>,
}

struct SourceStyle {
    text: String,
    presentation: syntax::Presentation,
    folds: Option<Vec<Fold>>,
}

impl SourceStyle {
    fn new(path: &Path, text: String) -> Self {
        let lines = text
            .split('\n')
            .enumerate()
            .map(|(index, line)| PatchLine {
                kind: PatchKind::Context,
                old: None,
                new: Some(index as u64 + 1),
                text: line.to_owned(),
            })
            .collect::<Vec<_>>();
        let presentation = syntax::prepare(&path.to_string_lossy(), &lines, || false);
        let folds = fold::discover(path, &lines, &presentation);
        Self {
            text,
            presentation,
            folds,
        }
    }

    fn layout(&self, ui: &egui::Ui, text: &str, font: &egui::FontId) -> Arc<egui::Galley> {
        let mut job = egui::text::LayoutJob::default();
        for (index, line) in text.split_inclusive('\n').enumerate() {
            let tokens = self
                .presentation
                .rows
                .get(index)
                .map_or(&[][..], |row| row.tokens.as_slice());
            crate::git_ui::diff::append_styled_line(&mut job, font, line, tokens);
        }
        if text.is_empty() {
            crate::git_ui::diff::append_styled_line(&mut job, font, "", &[]);
        }
        crate::ui_text::layout_job(ui.ctx(), job)
    }
}

pub(super) fn draft_id(root: &Path, path: &Path) -> egui::Id {
    egui::Id::new(("project-text-draft", root, path))
}

impl Editors {
    pub fn open(&mut self, ctx: &Context, root: &Path, path: &Path, stamp: Stamp) {
        if let Some(index) = self.index(root, path) {
            let editor = &self.entries[index];
            if stamp != editor.stamp
                && !editor.blocks_close()
                && !matches!(editor.state, State::Loading(_))
            {
                let focused = ctx.memory(|memory| memory.has_focus(draft_id(root, path)));
                editor.release(ctx);
                let mut replacement = Editor::open(ctx, root, path, stamp);
                replacement.focus = focused;
                self.entries[index] = replacement;
            }
        } else {
            self.entries.push(Editor::open(ctx, root, path, stamp));
        }
    }

    fn index(&self, root: &Path, path: &Path) -> Option<usize> {
        self.entries
            .iter()
            .position(|editor| editor.root == root && editor.path == path)
    }

    pub fn active(&self, root: &Path, path: &Path) -> Option<&Editor> {
        self.index(root, path).map(|index| &self.entries[index])
    }

    pub fn unsaved(&self, root: &Path, path: &Path) -> bool {
        self.active(root, path).is_some_and(Editor::dirty)
    }

    fn remove_at(&mut self, ctx: &Context, index: usize) {
        self.entries.remove(index).release(ctx);
    }

    pub fn close_tab(&mut self, ctx: &Context, root: &Path, path: &Path) -> bool {
        if let Some(index) = self.index(root, path) {
            let editor = &mut self.entries[index];
            if editor.blocks_close() {
                editor.confirm_close = true;
                ctx.request_repaint();
                return false;
            }
            self.remove_at(ctx, index);
        }
        true
    }

    pub fn finish_close(&mut self, ctx: &Context, root: &Path, path: &Path) -> bool {
        if let Some(index) = self.index(root, path)
            && self.entries[index].close_prompt(ctx)
        {
            self.remove_at(ctx, index);
            true
        } else {
            false
        }
    }

    pub fn release_clean(&mut self, ctx: &Context) {
        self.entries.retain(|editor| {
            let keep = editor.blocks_close();
            if !keep {
                editor.release(ctx);
            }
            keep
        });
    }

    pub fn poll(&mut self, client: &mut FileClient) {
        for editor in &mut self.entries {
            editor.poll(client);
        }
        if let Some(highlight) = &self.highlight
            && let Some(result) = receive(&highlight.reply)
        {
            let highlight = self.highlight.take().unwrap();
            if let (Ok(style), Some(index)) = (result, self.index(&highlight.root, &highlight.path))
            {
                let editor = &mut self.entries[index];
                if let State::Editing {
                    style: current,
                    draft,
                    ..
                } = &mut editor.state
                {
                    if style.text == *draft {
                        let ranges = style.folds.as_deref().unwrap_or_default();
                        editor
                            .collapsed
                            .retain(|range| ranges.binary_search(range).is_ok());
                    }
                    *current = style;
                }
            }
        }
    }

    pub fn has_unsaved(&self) -> bool {
        self.entries.iter().any(Editor::blocks_close)
    }

    pub fn suspend_tab_prompts(&mut self) {
        for editor in &mut self.entries {
            editor.confirm_close = false;
        }
    }

    pub fn confirm_exit(&mut self, ctx: &Context) -> ExitSaveStatus {
        let status = if let Some(editor) = self
            .entries
            .iter_mut()
            .find(|editor| editor.blocks_close() && !editor.discard_on_exit)
        {
            match editor.save_dialog(ctx, SaveReason::Exit) {
                Some(CloseChoice::Save) => {
                    editor.save(ctx);
                    ExitSaveStatus::Pending
                }
                Some(CloseChoice::Discard) => {
                    editor.discard_on_exit = true;
                    ctx.request_repaint();
                    ExitSaveStatus::Pending
                }
                Some(CloseChoice::Cancel) => ExitSaveStatus::Cancelled,
                None => ExitSaveStatus::Pending,
            }
        } else {
            ExitSaveStatus::Ready
        };
        if status != ExitSaveStatus::Pending {
            for editor in &mut self.entries {
                editor.discard_on_exit = false;
            }
        }
        status
    }

    fn draw(&mut self, ui: &mut egui::Ui, index: usize) {
        let editor = &mut self.entries[index];
        editor.show(ui);
        if self.highlight.is_none()
            && let State::Editing { draft, style, .. } = &editor.state
            && *draft != style.text
        {
            let text = draft.clone();
            let path = editor.path.clone();
            if let Ok(reply) = work(ui.ctx(), move || Ok(SourceStyle::new(&path, text))) {
                self.highlight = Some(Highlight {
                    root: editor.root.clone(),
                    path: editor.path.clone(),
                    reply,
                });
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, root: &Path, path: &Path) {
        if let Some(index) = self.index(root, path) {
            self.draw(ui, index);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExitSaveStatus {
    Pending,
    Ready,
    Cancelled,
}

enum SaveReason {
    CloseTab,
    Exit,
}

#[derive(Clone, Copy)]
enum CloseChoice {
    Save,
    Discard,
    Cancel,
}

enum State {
    Loading(Reply<(Snapshot, SourceStyle)>),
    Editing {
        source: Arc<Snapshot>,
        draft: String,
        style: SourceStyle,
        saving: Option<Reply<Snapshot>>,
    },
    Failed(FileError),
}

pub(super) struct Editor {
    root: PathBuf,
    path: PathBuf,
    state: State,
    stamp: Stamp,
    focus: bool,
    confirm_close: bool,
    collapsed: Vec<Fold>,
    discard_on_exit: bool,
    result: Option<Result<(), FileError>>,
}

impl Editor {
    fn open(ctx: &Context, root: &Path, path: &Path, stamp: Stamp) -> Self {
        let (read_root, read_path) = (root.to_owned(), path.to_owned());
        let state = match work(ctx, move || {
            let snapshot = Snapshot::open(&read_root, &read_path)?;
            let style = SourceStyle::new(&read_path, snapshot.text.clone());
            Ok((snapshot, style))
        }) {
            Ok(reply) => State::Loading(reply),
            Err(error) => State::Failed(error),
        };
        Self {
            root: root.to_owned(),
            path: path.to_owned(),
            state,
            stamp,
            focus: true,
            confirm_close: false,
            collapsed: Vec::new(),
            discard_on_exit: false,
            result: None,
        }
    }

    fn release(&self, ctx: &Context) {
        let id = draft_id(&self.root, &self.path);
        ctx.memory_mut(|memory| memory.surrender_focus(id));
        ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
    }

    fn dirty(&self) -> bool {
        matches!(&self.state, State::Editing { source, draft, .. } if draft != &source.text)
    }

    fn saving(&self) -> bool {
        matches!(
            &self.state,
            State::Editing {
                saving: Some(_),
                ..
            }
        )
    }

    fn blocks_close(&self) -> bool {
        self.saving() || self.dirty()
    }

    pub fn unavailable(&self) -> Option<&FileError> {
        match &self.state {
            State::Failed(error) => Some(error),
            _ => None,
        }
    }

    fn poll(&mut self, client: &mut FileClient) {
        match &mut self.state {
            State::Loading(receiver) => {
                if let Some(result) = receive(receiver) {
                    self.state = match result {
                        Ok((snapshot, style)) => State::Editing {
                            draft: snapshot.text.clone(),
                            source: Arc::new(snapshot),
                            style,
                            saving: None,
                        },
                        Err(error) => State::Failed(error),
                    };
                }
            }
            State::Editing { source, saving, .. } => {
                if let Some(result) = saving.as_ref().and_then(receive) {
                    *saving = None;
                    self.result = Some(result.map(|snapshot| {
                        if let Some(stamp) = snapshot.stamp {
                            self.stamp = stamp;
                        }
                        *source = Arc::new(snapshot);
                        if client.root.as_ref() == Some(&self.root)
                            && client
                                .file
                                .as_ref()
                                .is_some_and(|file| file.path == self.path)
                        {
                            client.reload_file();
                        }
                    }));
                }
            }
            State::Failed(_) => {}
        }
    }

    fn save(&mut self, ctx: &Context) {
        if let State::Editing {
            source,
            draft,
            saving,
            ..
        } = &mut self.state
            && saving.is_none()
            && *draft != source.text
        {
            let (root, path, snapshot, text) = (
                self.root.clone(),
                self.path.clone(),
                source.clone(),
                draft.clone(),
            );
            match work(ctx, move || snapshot.save(&root, &path, text)) {
                Ok(reply) => {
                    *saving = Some(reply);
                    self.result = None;
                }
                Err(error) => self.result = Some(Err(error)),
            }
        }
    }

    fn close_prompt(&mut self, ctx: &Context) -> bool {
        if !self.confirm_close {
            return false;
        }
        if !self.blocks_close() {
            return true;
        }
        match self.save_dialog(ctx, SaveReason::CloseTab) {
            Some(CloseChoice::Save) => self.save(ctx),
            Some(CloseChoice::Discard) => return true,
            Some(CloseChoice::Cancel) => {
                self.confirm_close = false;
                ctx.memory_mut(|memory| memory.request_focus(draft_id(&self.root, &self.path)));
            }
            None => {}
        }
        false
    }

    fn save_dialog(&self, ctx: &Context, reason: SaveReason) -> Option<CloseChoice> {
        let busy = self.saving();
        let locale = i18n::locale(ctx);
        let filename = self
            .path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy();
        let width = dialogs::content_width(ctx);
        let (id, title, message) = match reason {
            SaveReason::CloseTab => (
                "project-save-changes",
                locale.text("保存文件修改？", "Save file changes?"),
                locale.text(
                    "不保存就关闭会丢失本次修改。",
                    "Closing without saving will discard your changes.",
                ),
            ),
            SaveReason::Exit => (
                "project-save-before-exit",
                locale.text("退出前保存文件修改？", "Save file changes before quitting?"),
                locale.text(
                    "退出时终端会话将关闭。请选择如何处理此文件的修改。",
                    "Terminal sessions will close on exit. Choose how to handle changes to this file.",
                ),
            ),
        };
        let mut open = true;
        let choice = dialogs::window(egui::Id::new(id), title, &mut open, width)
            .modal()
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(filename.as_ref()).strong())
                    .on_hover_text(self.root.join(&self.path).to_string_lossy());
                ui.label(message);
                if busy {
                    ui.weak(locale.text("正在保存…", "Saving…"));
                }
                if let Some(Err(error)) = &self.result {
                    ui.colored_label(chrome::FAILED, edit_error(error, locale));
                }
                ui.add_space(dialogs::GAP);
                ui.add_enabled_ui(!busy, |ui| {
                    dialogs::actions(
                        ui,
                        [
                            (locale.text("保存", "Save"), CloseChoice::Save),
                            (locale.text("不保存", "Don't save"), CloseChoice::Discard),
                            (locale.text("取消", "Cancel"), CloseChoice::Cancel),
                        ],
                    )
                })
                .inner
            })
            .and_then(|response| response.inner.flatten());
        let escape =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if busy {
            None
        } else if !open || escape {
            Some(CloseChoice::Cancel)
        } else {
            choice
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        document_surface(ui);
        let locale = i18n::locale(ui.ctx());
        let busy = self.saving();
        let blocked = self.confirm_close || busy;
        if let Some(Err(error)) = &self.result {
            ui.colored_label(chrome::FAILED, edit_error(error, locale));
        }
        let State::Editing { draft, style, .. } = &mut self.state else {
            if matches!(&self.state, State::Loading(_)) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(locale.text("正在读取源码…", "Reading source…"));
                });
            }
            return;
        };
        if busy {
            ui.weak(locale.text("正在保存…", "Saving…"));
        }
        let save = !blocked
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        let id = draft_id(&self.root, &self.path);
        let height = ui.available_height().max(1.0);
        let pane_width = ui.available_width();
        egui::ScrollArea::both()
            .id_salt(id)
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                let font = font(ui);
                let digit_width = ui
                    .painter()
                    .layout_no_wrap("0".into(), font.clone(), chrome::SECONDARY)
                    .size()
                    .x;
                let line_count = draft.bytes().filter(|byte| *byte == b'\n').count() + 1;
                let (number_right, gutter) = source_gutter(line_count, digit_width);
                let number_x = ui.cursor().left() + number_right;
                let mut before = (!self.collapsed.is_empty()).then(|| draft.clone());
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
                    let text = text.as_str();
                    if let Some(previous) = &mut before
                        && *previous != text
                    {
                        fold::rebase(&mut self.collapsed, previous, text);
                        text.clone_into(previous);
                    }
                    fold::compact(style.layout(ui, text, &font), &self.collapsed)
                };
                let line_indicator = ui.painter().add(egui::Shape::Noop);
                let mut output = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(gutter);
                        let width = (pane_width - gutter).max(1.0);
                        ui.add_enabled_ui(!blocked, |ui| {
                            egui::TextEdit::multiline(draft)
                                .id(id)
                                .code_editor()
                                .font(egui::FontSelection::FontId(font.clone()))
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::ZERO)
                                .char_limit(MAX_EDIT_BYTES)
                                .desired_width(width)
                                .min_size(egui::vec2(width, height))
                                .layouter(&mut layouter)
                                .show(ui)
                        })
                        .inner
                    })
                    .inner;
                let painter = ui.painter().with_clip_rect(output.text_clip_rect);
                let origin = output.galley_pos;
                let viewport = ui.clip_rect();
                if !blocked
                    && output.response.has_focus()
                    && let Some(cursor) = output.cursor_range
                {
                    let row = output
                        .galley
                        .pos_from_cursor(cursor.primary)
                        .translate(origin.to_vec2())
                        .y_range();
                    let code = egui::Rangef::new(
                        output.response.rect.left().max(viewport.left()),
                        viewport.right(),
                    );
                    let rect = egui::Rect::from_x_y_ranges(code, row).intersect(viewport);
                    ui.painter().set(
                        line_indicator,
                        egui::Shape::rect_filled(rect, 0, egui::Color32::from_gray(37)),
                    );
                }
                crate::ui_text::paint_emoji(
                    &painter,
                    output.galley_pos,
                    &output.galley,
                    font.size,
                    chrome::TEXT,
                );
                let catalog = style.folds.as_deref().filter(|_| style.text == *draft);
                if let Some((range, header_cursor)) = paint_gutter(
                    ui,
                    &output,
                    draft,
                    Gutter {
                        catalog: catalog.unwrap_or_default(),
                        collapsed: &self.collapsed,
                        font: &font,
                        number_x,
                        indent_width: style.presentation.indent_width,
                        digit_width,
                        enabled: !blocked,
                    },
                ) {
                    match self.collapsed.binary_search(&range) {
                        Ok(index) => {
                            self.collapsed.remove(index);
                        }
                        Err(index) => {
                            self.collapsed.insert(index, range);
                            if output.cursor_range.is_some_and(|cursor| {
                                range.hides(output.galley.layout_from_cursor(cursor.primary).row)
                            }) {
                                output.state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::one(header_cursor),
                                ));
                                output.state.store(ui.ctx(), id);
                            }
                        }
                    }
                    output.response.request_focus();
                    ui.ctx().request_repaint();
                } else if output.response.has_focus()
                    && let Some(cursor) = output.cursor_range
                {
                    let line = output.galley.layout_from_cursor(cursor.primary).row;
                    let count = self.collapsed.len();
                    self.collapsed.retain(|range| !range.hides(line));
                    if self.collapsed.len() != count {
                        ui.ctx().request_repaint();
                    }
                }
                let response = output.response;
                if std::mem::take(&mut self.focus) && !super::search_has_focus(ui.ctx()) {
                    response.request_focus();
                }
            });
        if save {
            self.save(ui.ctx());
        }
    }
}

struct Gutter<'a> {
    catalog: &'a [Fold],
    collapsed: &'a [Fold],
    font: &'a egui::FontId,
    number_x: f32,
    indent_width: usize,
    digit_width: f32,
    enabled: bool,
}

fn paint_gutter(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    gutter: Gutter<'_>,
) -> Option<(Fold, egui::text::CCursor)> {
    let mut toggle = None;
    let clip = ui.clip_rect();
    let fold_x = gutter.number_x + 4.0;
    let fold_gutter = egui::Rect::from_x_y_ranges(
        egui::Rangef::new(clip.left(), fold_x + FOLD_GUTTER),
        output.response.rect.y_range(),
    );
    let gutter_hovered = gutter.enabled
        && ui.input(|input| input.pointer.has_pointer())
        && ui.rect_contains_pointer(fold_gutter);
    let mut lines = text.split('\n').enumerate();
    let mut starts_line = true;
    for row in &output.galley.rows {
        let top = output.galley_pos.y + row.pos.y;
        if top >= clip.bottom() {
            break;
        }
        if starts_line
            && let Some((number, line)) = lines.next()
            && row.size.y > 0.0
            && top + row.size.y > clip.top()
        {
            ui.painter().text(
                egui::pos2(gutter.number_x, top),
                egui::Align2::RIGHT_TOP,
                (number + 1).to_string(),
                gutter.font.clone(),
                chrome::SECONDARY,
            );
            let range = gutter
                .collapsed
                .binary_search_by_key(&number, |fold| fold.header)
                .ok()
                .map(|index| (gutter.collapsed[index], true))
                .or_else(|| {
                    gutter
                        .catalog
                        .binary_search_by_key(&number, |fold| fold.header)
                        .ok()
                        .map(|index| (gutter.catalog[index], false))
                });
            if let Some((range, collapsed)) = range {
                let center = egui::pos2(fold_x + FOLD_GUTTER / 2.0, top + row.size.y / 2.0);
                let hit = egui::Rect::from_center_size(center, egui::vec2(FOLD_GUTTER, row.size.y));
                let label = if collapsed {
                    i18n::tr(ui.ctx(), "展开代码块", "Expand code block")
                } else {
                    i18n::tr(ui.ctx(), "折叠代码块", "Fold code block")
                };
                let response = ui
                    .interact(
                        hit,
                        output.response.id.with(("fold", number)),
                        if gutter.enabled {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    )
                    .on_hover_text(label);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, gutter.enabled, label)
                });
                let hovered = gutter_hovered && response.hovered();
                let focused = response.has_focus();
                if hovered {
                    ui.painter().rect_filled(hit, 3.0, chrome::HOVER);
                }
                if collapsed || gutter_hovered || focused {
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        if collapsed { "\u{eab6}" } else { "\u{eab4}" },
                        super::glyph_font((gutter.font.size - 2.0).max(10.0)),
                        if hovered || focused {
                            chrome::TEXT
                        } else {
                            chrome::SECONDARY
                        },
                    );
                }
                if collapsed {
                    ui.painter().text(
                        egui::pos2(output.galley_pos.x + row.rect().right() + 6.0, top),
                        egui::Align2::LEFT_TOP,
                        "…",
                        gutter.font.clone(),
                        chrome::SECONDARY,
                    );
                }
                if gutter.enabled && response.clicked() {
                    let position = egui::vec2(row.rect().right(), row.rect().center().y);
                    toggle = Some((range, output.galley.cursor_from_pos(position)));
                }
            }
            let indent = line
                .chars()
                .take_while(|ch| matches!(ch, ' ' | '\t'))
                .map(|ch| if ch == '\t' { 4 } else { 1 })
                .sum::<usize>();
            for column in (0..indent).step_by(gutter.indent_width.max(1)) {
                let x = output.galley_pos.x + column as f32 * gutter.digit_width;
                ui.painter().with_clip_rect(output.text_clip_rect).vline(
                    x,
                    egui::Rangef::new(top, top + row.size.y),
                    egui::Stroke::new(1.0 / ui.pixels_per_point(), egui::Color32::from_gray(53)),
                );
            }
        }
        starts_line = row.ends_with_newline;
    }
    toggle
}

pub(super) fn edit_error(error: &FileError, locale: i18n::Locale) -> String {
    match error {
        FileError::Changed => locale.text("磁盘上的文件已更改。草稿仍在，请先核对磁盘版本。", "The file changed on disk. Your draft is still here. Review the disk version before trying again.").into(),
        FileError::TooLarge => locale.text("文本编辑支持最多 256 KiB。", "Text editing supports up to 256 KiB.").into(),
        FileError::Io(message) => format!("{} · {message}", locale.text("文件操作失败", "File operation failed")),
        _ => super::error_message(error, locale),
    }
}

fn work<T: Send + 'static>(
    ctx: &Context,
    run: impl FnOnce() -> Result<T, FileError> + Send + 'static,
) -> Result<Reply<T>, FileError> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("project-file-edit".into())
        .spawn(move || {
            let _ = sender.send(run());
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        })?;
    Ok(receiver)
}

fn receive<T>(reply: &Reply<T>) -> Option<Result<T, FileError>> {
    match reply.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            Some(Err(FileError::Io("File editing worker stopped".into())))
        }
    }
}
