use super::{FOLD_GUTTER, FileClient, document_surface, source_gutter};
use crate::{
    chrome, dialogs,
    git::{PatchKind, PatchLine, syntax},
    i18n,
    project_files::{FileError, Stamp, edit::Snapshot},
};
use egui::Context;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};

mod buffer;
mod fold;
mod outline;
use fold::Fold;
use outline::Outline;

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
    outline: Option<Outline>,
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
        let outline = crate::project_media::markdown_path(path).then(|| Outline::new(&text));
        let folds = match &outline {
            Some(outline) => Some(outline.folds()),
            None => fold::discover(path, &lines, &presentation),
        };
        Self {
            text,
            presentation,
            folds,
            outline,
        }
    }

    fn layout(
        &self,
        ui: &egui::Ui,
        text: &str,
        font: &egui::FontId,
        width: f32,
    ) -> Arc<egui::Galley> {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width;
        for (index, line) in text.split_inclusive('\n').enumerate() {
            self.append_line(&mut job, font, index, line);
        }
        if text.is_empty() {
            crate::git_ui::diff::append_styled_line(&mut job, font, "", &[]);
        }
        crate::ui_text::layout_code(ui.ctx(), job)
    }

    fn append_line(
        &self,
        job: &mut egui::text::LayoutJob,
        font: &egui::FontId,
        index: usize,
        line: &str,
    ) {
        let tokens = self
            .presentation
            .rows
            .get(index)
            .map_or(&[][..], |row| row.tokens.as_slice());
        crate::git_ui::diff::append_styled_line(job, font, line, tokens);
    }
}

pub(super) fn draft_id(root: &Path, path: &Path) -> egui::Id {
    egui::Id::new(("project-text-draft", root, path))
}

pub(super) fn preview_navigation(
    ui: &mut egui::Ui,
    root: &Path,
    path: &Path,
    switch: Option<&mut bool>,
    picker: &mut super::PathPicker<'_>,
) {
    outline::navigation(ui, picker, Some((root, path)), None, None, false, switch);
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

    pub(super) fn preview_status(&mut self, ui: &mut egui::Ui, root: &Path, path: &Path) {
        let Some(index) = self.index(root, path) else {
            return;
        };
        let editor = &mut self.entries[index];
        if !editor.dirty() {
            return;
        }
        let locale = i18n::locale(ui.ctx());
        chrome::document_notice(
            ui,
            locale.text(
                "预览显示已保存的版本。按 Ctrl+S 保存源码并刷新预览。",
                "Preview shows the saved version. Press Ctrl+S to save the source and refresh.",
            ),
        );
        if let Some(Err(error)) = &editor.result {
            chrome::document_details(ui, |ui| {
                ui.colored_label(chrome::FAILED, edit_error(error, locale))
            });
        }
        if !editor.confirm_close
            && !editor.saving()
            && ui.ctx().memory(|memory| memory.top_modal_layer().is_none())
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
        {
            editor.save(ui.ctx());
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

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        location: (&Path, &Path),
        wrap: bool,
        tabbed: bool,
        switch: Option<&mut bool>,
        picker: &mut super::PathPicker<'_>,
    ) {
        let Some(index) = self.index(location.0, location.1) else {
            return;
        };
        let editor = &mut self.entries[index];
        editor.show(ui, wrap, tabbed, switch, picker);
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
    last_wrap: Option<bool>,
    confirm_close: bool,
    collapsed: Vec<Fold>,
    visible_section: Option<usize>,
    pending_jump: Option<usize>,
    discard_on_exit: bool,
    composition: buffer::Composition,
    rejected_edit: bool,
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
            last_wrap: None,
            confirm_close: false,
            collapsed: Vec::new(),
            visible_section: None,
            pending_jump: None,
            discard_on_exit: false,
            composition: Default::default(),
            rejected_edit: false,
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

    pub(super) fn saving(&self) -> bool {
        matches!(
            &self.state,
            State::Editing {
                saving: Some(_),
                ..
            }
        )
    }

    pub(super) fn blocks_close(&self) -> bool {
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
                crate::ui_text::multiline_label(ui, &filename).on_hover_ui(|ui| {
                    crate::ui_text::multiline_label(
                        ui,
                        &self.root.join(&self.path).to_string_lossy(),
                    );
                });
                ui.label(message);
                if busy {
                    ui.weak(locale.text("正在保存…", "Saving…"));
                }
                if let Some(Err(error)) = &self.result {
                    ui.colored_label(chrome::FAILED, edit_error(error, locale));
                }
                ui.add_enabled_ui(!busy, |ui| {
                    dialogs::actions(
                        ui,
                        [
                            (
                                dialogs::ActionLabel::Primary(locale.text("保存", "Save")),
                                CloseChoice::Save,
                            ),
                            (
                                dialogs::ActionLabel::Danger(locale.text("不保存", "Don't save")),
                                CloseChoice::Discard,
                            ),
                            (
                                dialogs::ActionLabel::Normal(locale.text("取消", "Cancel")),
                                CloseChoice::Cancel,
                            ),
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

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        wrap: bool,
        tabbed: bool,
        switch: Option<&mut bool>,
        picker: &mut super::PathPicker<'_>,
    ) {
        document_surface(ui);
        let locale = i18n::locale(ui.ctx());
        let busy = self.saving();
        let blocked = self.confirm_close || busy;
        let location = (tabbed || self.path.components().count() > 1)
            .then_some((self.root.as_path(), self.path.as_path()));
        let show_error = |ui: &mut egui::Ui| {
            if let Some(Err(error)) = &self.result {
                chrome::document_details(ui, |ui| {
                    ui.colored_label(chrome::FAILED, edit_error(error, locale))
                });
            }
        };
        let State::Editing {
            source,
            draft,
            style,
            ..
        } = &mut self.state
        else {
            outline::navigation(ui, picker, location, None, None, false, switch);
            show_error(ui);
            if matches!(&self.state, State::Loading(_)) {
                chrome::document_placeholder(
                    ui,
                    locale.text("正在读取源码…", "Reading source…"),
                    chrome::SECONDARY,
                    None,
                );
            }
            return;
        };
        let save = !blocked
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        let id = draft_id(&self.root, &self.path);
        let draft = self.composition.draft(ui.ctx(), id, draft);
        if !blocked && buffer::reject_replacement(ui.ctx(), id, source, draft) {
            self.rejected_edit = true;
        }
        let outline = style.outline.as_ref();
        let ready = !blocked && style.text == *draft;
        let pending_jump = self.pending_jump.take().filter(|_| ready);
        if outline.is_none() && location.is_none() {
            ui.add_space(4.0);
        }
        let jump_to = outline::navigation(
            ui,
            picker,
            location,
            outline,
            self.visible_section,
            ready,
            switch,
        )
        .or(pending_jump);
        show_error(ui);
        if self.rejected_edit {
            chrome::document_details(ui, |ui| {
                ui.colored_label(
                    chrome::WAITING,
                    locale.text(
                        "本次输入会使文件超过 256 KiB，已保留原文。",
                        "Edit exceeds 256 KiB. The draft was left unchanged.",
                    ),
                );
            });
        }
        if let Some(line) = jump_to {
            self.collapsed.retain(|range| !range.hides(line));
        }
        let wrap_changed = self.last_wrap.replace(wrap).is_some_and(|old| old != wrap);
        let editor_bounds = ui.available_rect_before_wrap();
        let height = editor_bounds.height().max(1.0);
        let menu_open = outline::menu_open(ui);
        chrome::scroll_viewport(
            ui,
            egui::ScrollArea::new([!wrap, true])
                // Apply cursor reveal requests before the next keystroke (e.g. End, Home).
                .animated(false)
                .id_salt(id)
                .auto_shrink([false, false])
                .max_height(height),
            |ui, scroll_viewport| {
                // ScrollArea snaps the content origin to pixels but retains a fractional
                // offset. Anchor the gutter, text and sticky rows to the unscrolled bounds.
                let viewport = egui::Rect::from_min_size(editor_bounds.min, scroll_viewport.size())
                    .intersect(ui.clip_rect());
                ui.shrink_clip_rect(viewport);
                let viewport_top = viewport.top();
                let font = crate::appearance::code_font();
                let (digit_width, space_width) = ui.fonts_mut(|fonts| {
                    let digit_width = ('0'..='9')
                        .map(|digit| fonts.glyph_width(&font, digit))
                        .fold(0.0_f32, f32::max);
                    (digit_width, fonts.glyph_width(&font, ' '))
                });
                let line_count = draft.bytes().filter(|byte| *byte == b'\n').count() + 1;
                let (number_right, gutter) = source_gutter(line_count, digit_width);
                let number_x = viewport.left() + number_right;
                let code_left = viewport.left() + gutter;
                let width = (scroll_viewport.width() - gutter).max(1.0);
                let wrap_width = if wrap {
                    (width - space_width).max(1.0)
                } else {
                    f32::INFINITY
                };
                let mut before = (!self.collapsed.is_empty()).then(|| draft.clone());
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
                    let text = text.as_str();
                    if let Some(previous) = &mut before
                        && *previous != text
                    {
                        fold::rebase(&mut self.collapsed, previous, text);
                        text.clone_into(previous);
                    }
                    fold::compact(style.layout(ui, text, &font, wrap_width), &self.collapsed)
                };
                let line_indicator = ui.painter().add(egui::Shape::Noop);
                let mut input = buffer::DraftInput::new(draft, source);
                let mut output = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(gutter);
                        let mut clip = ui.clip_rect();
                        clip.min.x = code_left;
                        ui.set_clip_rect(clip);
                        if busy {
                            ui.visuals_mut().disabled_alpha = 1.0;
                        }
                        ui.add_enabled_ui(!blocked, |ui| {
                            ui.visuals_mut().selection.bg_fill = chrome::CODE_SELECTION;
                            ui.visuals_mut().text_cursor.preview = false;
                            egui::TextEdit::multiline(&mut input)
                                .id(id)
                                .code_editor()
                                .cursor_at_end(false)
                                .font(egui::FontSelection::FontId(font.clone()))
                                .frame(egui::Frame::NONE)
                                .margin(egui::Margin::ZERO)
                                .desired_width(width)
                                .min_size(egui::vec2(width, height))
                                .layouter(&mut layouter)
                                .show(ui)
                        })
                        .inner
                    })
                    .inner;
                if !wrap && output.galley.size().x + space_width > width {
                    // Leave room for the caret after the last glyph at fractional DPI.
                    ui.set_min_width(gutter + output.galley.size().x + space_width);
                }
                if let Some(selection) = input.rejected {
                    output.cursor_range = Some(selection);
                    output.state.cursor.set_char_range(Some(selection));
                    output.state.clone().store(ui.ctx(), id);
                    ui.ctx().request_repaint();
                }
                if output.response.changed() && self.rejected_edit != input.rejected.is_some() {
                    self.rejected_edit = input.rejected.is_some();
                    ui.ctx().request_repaint();
                }
                let painter = ui.painter().with_clip_rect(output.text_clip_rect);
                let origin = output.galley_pos;
                let rows = SourceRows::new(&output.galley, wrap);
                fit_editor_caret(ui, line_indicator, &output);
                if let Some(line) = jump_to
                    && let Some(row) = rows
                        .start(line)
                        .and_then(|index| output.galley.rows.get(index))
                {
                    let index: usize = draft
                        .split_inclusive('\n')
                        .take(line)
                        .map(|line| line.chars().count())
                        .sum();
                    let cursor = egui::text::CCursorRange::one(egui::text::CCursor::new(index));
                    output.cursor_range = Some(cursor);
                    output.state.cursor.set_char_range(Some(cursor));
                    output.state.clone().store(ui.ctx(), id);
                    output.response.request_focus();
                    let target = row.rect().translate(origin.to_vec2());
                    let pinned = outline.map_or(0.0, |outline| {
                        outline.jump_inset(line, viewport.height(), row.size.y)
                    });
                    ui.scroll_with_delta_animation(
                        egui::vec2(0.0, viewport_top + pinned - target.top()),
                        egui::style::ScrollAnimation::none(),
                    );
                }
                let mut active_line = None;
                let mut caret_rect = None;
                if !blocked
                    && output.response.has_focus()
                    && let Some(cursor) = output.cursor_range
                {
                    active_line =
                        Some(rows.line(output.galley.layout_from_cursor(cursor.primary).row));
                    let caret = output
                        .galley
                        .pos_from_cursor(cursor.primary)
                        .translate(origin.to_vec2());
                    caret_rect = Some(caret);
                    let row = caret.y_range();
                    let code = egui::Rangef::new(code_left, viewport.right());
                    let rect = egui::Rect::from_x_y_ranges(code, row).intersect(viewport);
                    ui.painter().set(
                        line_indicator,
                        egui::Shape::rect_filled(rect, 0, chrome::CODE_LINE),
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
                        active_line,
                        indent_width: style.presentation.indent_width,
                        space_width,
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
                                range.hides(
                                    rows.line(output.galley.layout_from_cursor(cursor.primary).row),
                                )
                            }) {
                                output.state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::one(header_cursor),
                                ));
                                output.state.clone().store(ui.ctx(), id);
                            }
                        }
                    }
                    output.response.request_focus();
                    ui.ctx().request_repaint();
                } else if output.response.has_focus()
                    && let Some(cursor) = output.cursor_range
                {
                    let line = rows.line(output.galley.layout_from_cursor(cursor.primary).row);
                    let count = self.collapsed.len();
                    self.collapsed.retain(|range| !range.hides(line));
                    if self.collapsed.len() != count {
                        ui.ctx().request_repaint();
                    }
                }
                let mut pinned_bottom = viewport_top;
                if let Some(outline) = outline {
                    let current = style.text == *draft;
                    let mut pinned_section = None;
                    if current {
                        let top = viewport_top - origin.y;
                        let first = output
                            .galley
                            .rows
                            .partition_point(|row| row.rect().center().y < top);
                        // Scrolling changes sticky headings independently of the editing cursor.
                        pinned_section = outline.section_at(rows.line(first));
                        let cursor_line = active_line.or_else(|| {
                            let cursor = output.state.cursor.char_range()?.primary;
                            let row = output.galley.layout_from_cursor(cursor).row;
                            let y = origin.y + output.galley.rows.get(row)?.rect().center().y;
                            viewport.y_range().contains(y).then(|| rows.line(row))
                        });
                        let section =
                            cursor_line.map_or(pinned_section, |line| outline.section_at(line));
                        if !menu_open && self.visible_section != section {
                            self.visible_section = section;
                            ui.ctx().request_repaint();
                        }
                    }
                    (self.pending_jump, pinned_bottom) = outline.pin_headings(
                        ui,
                        &output,
                        &rows,
                        pinned_section,
                        &font,
                        outline::PinViewport {
                            bounds: viewport,
                            number_x,
                            enabled: current && !blocked,
                            style,
                        },
                    );
                }
                // Only follow an active edit or keyboard movement. Scrolling to read
                // another part of the file must never snap back to the cursor.
                if let Some(mut caret) = caret_rect
                    && jump_to.is_none()
                    && (wrap_changed
                        || output.response.changed()
                        || ui.input(|input| {
                            input.events.iter().any(|event| {
                                matches!(event, egui::Event::Key { pressed: true, .. })
                            })
                        }))
                    && (caret.top() < pinned_bottom
                        || caret.left() < code_left
                        || caret.right() + space_width > viewport.right()
                        || (wrap_changed && caret.bottom() > viewport.bottom()))
                {
                    caret.min.y -= pinned_bottom - viewport_top;
                    caret.min.x -= gutter;
                    caret.max.x += space_width;
                    ui.scroll_to_rect_animation(caret, None, egui::style::ScrollAnimation::none());
                }
                let response = output.response;
                if std::mem::take(&mut self.focus) && !super::search_has_focus(ui.ctx()) {
                    response.request_focus();
                }
            },
        );
        if save {
            self.save(ui.ctx());
        }
    }
}

// egui extends the cursor past both ends of a row. Keep its native blink,
// selection and IME handling, adjusting only the caret emitted by this edit.
fn fit_editor_caret(
    ui: &egui::Ui,
    before: egui::layers::ShapeIdx,
    output: &egui::text_edit::TextEditOutput,
) {
    let Some(cursor) = output.cursor_range.filter(|_| output.response.has_focus()) else {
        return;
    };
    let caret = output
        .galley
        .pos_from_cursor(cursor.primary)
        .translate(output.galley_pos.to_vec2() - egui::vec2(output.galley.rect.left(), 0.0));
    if caret.center().x < output.text_clip_rect.left() - 0.5 {
        return;
    }
    let scale = ui.pixels_per_point();
    let pixels = scale.round().max(1.0);
    let left = (caret.center().x * scale - pixels / 2.0)
        .round()
        .max((output.text_clip_rect.left() * scale).ceil());
    let rect = egui::Rect::from_min_max(
        egui::pos2(left / scale, (caret.top() * scale).round() / scale),
        egui::pos2(
            (left + pixels) / scale,
            (caret.bottom() * scale).round() / scale,
        ),
    );
    let layer = ui.layer_id();
    ui.graphics_mut(|layers| {
        let list = layers.entry(layer);
        for index in before.0 + 1..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |entry| {
                if let egui::Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } = &entry.shape
                    && a.x == b.x
                    && (a.x - caret.center().x).abs() < 0.5
                    && a.y <= caret.top()
                    && b.y >= caret.bottom()
                {
                    entry.shape = egui::Shape::rect_filled(rect, 0, stroke.color);
                }
            });
        }
    });
}

// TextEdit uses visual rows for cursor navigation. Folding and headings use source lines.
struct SourceRows(Option<Vec<usize>>);

impl SourceRows {
    fn new(galley: &egui::Galley, wrapped: bool) -> Self {
        Self(wrapped.then(|| {
            std::iter::once(0)
                .chain(
                    galley
                        .rows
                        .iter()
                        .enumerate()
                        .filter_map(|(index, row)| row.ends_with_newline.then_some(index + 1)),
                )
                .collect()
        }))
    }

    fn line(&self, row: usize) -> usize {
        self.0.as_ref().map_or(row, |starts| {
            starts.partition_point(|start| *start <= row) - 1
        })
    }

    fn start(&self, line: usize) -> Option<usize> {
        match &self.0 {
            Some(starts) => starts.get(line).copied(),
            None => Some(line),
        }
    }
}

struct Gutter<'a> {
    catalog: &'a [Fold],
    collapsed: &'a [Fold],
    font: &'a egui::FontId,
    number_x: f32,
    active_line: Option<usize>,
    indent_width: usize,
    space_width: f32,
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
    let inset = crate::ui_text::code_text_inset(ui.ctx());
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
                egui::pos2(gutter.number_x, top + inset),
                egui::Align2::RIGHT_TOP,
                (number + 1).to_string(),
                gutter.font.clone(),
                if gutter.active_line == Some(number) {
                    chrome::CODE_ACTIVE_NUMBER
                } else {
                    chrome::CODE_GUTTER
                },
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
                let response = fold_button(
                    ui,
                    hit,
                    output.response.id.with(("fold", number)),
                    gutter.enabled,
                    collapsed,
                    gutter_hovered,
                    gutter.font.size,
                );
                if collapsed {
                    ui.painter().with_clip_rect(output.text_clip_rect).text(
                        egui::pos2(output.galley_pos.x + row.rect().right() + 6.0, top + inset),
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
                let x = output.galley_pos.x + column as f32 * gutter.space_width;
                ui.painter().with_clip_rect(output.text_clip_rect).vline(
                    x,
                    egui::Rangef::new(top, top + row.size.y),
                    egui::Stroke::new(1.0 / ui.pixels_per_point(), chrome::CODE_GUIDE),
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

pub(crate) fn fold_button(
    ui: &egui::Ui,
    hit: egui::Rect,
    id: egui::Id,
    enabled: bool,
    collapsed: bool,
    gutter_hovered: bool,
    font_size: f32,
) -> egui::Response {
    let label = if collapsed {
        i18n::tr(ui.ctx(), "展开代码块", "Expand code block")
    } else {
        i18n::tr(ui.ctx(), "折叠代码块", "Fold code block")
    };
    let response = ui
        .interact(
            hit,
            id,
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        )
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let hovered = gutter_hovered && response.hovered();
    let focused = response.has_focus();
    if hovered {
        ui.painter().rect_filled(hit, 3.0, chrome::HOVER);
    }
    if collapsed || gutter_hovered || focused {
        ui.painter().text(
            hit.center(),
            egui::Align2::CENTER_CENTER,
            if collapsed { "\u{eab6}" } else { "\u{eab4}" },
            super::glyph_font((font_size - 2.0).max(10.0)),
            if hovered || focused {
                chrome::TEXT
            } else {
                chrome::SECONDARY
            },
        );
    }
    response
}
