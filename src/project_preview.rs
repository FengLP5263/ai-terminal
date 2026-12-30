//! Read-only media presentation. Disk I/O, decoding and syntax preparation belong to the worker.
use crate::{
    chrome,
    git::FilePatch,
    i18n,
    project_files::{Document, FileClient},
    project_media::{self, Markdown},
};
use egui::{Color32, TextureHandle};
mod html;
mod image;
mod interactive;
#[cfg(windows)]
pub use interactive::finish_webview_cleanup;
pub(crate) use interactive::web;
mod markdown;
mod pdf;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

// Resolve a glyph rather than the closest insertion point, including the
// right half of the last character of a link and excluding empty row margins.
fn text_index_at(galley: &egui::Galley, offset: egui::Vec2) -> Option<usize> {
    let row = galley
        .rows
        .iter()
        .find(|row| row.rect().contains(offset.to_pos2()))?;
    let cursor = galley.cursor_from_pos(offset);
    Some(
        if offset.x < galley.pos_from_cursor(cursor).left()
            && cursor.index.0 > 0
            && offset.x > row.rect().left()
        {
            cursor.index.0 - 1
        } else {
            cursor.index.0
        },
    )
}

type Images = BTreeMap<String, Result<Arc<egui::ColorImage>, String>>;
#[derive(Default)]
struct PreparedImages(Mutex<Images>);
impl egui::load::ImageLoader for PreparedImages {
    fn id(&self) -> &str {
        concat!(module_path!(), "::PreparedImages")
    }
    fn load(
        &self,
        _: &egui::Context,
        uri: &str,
        _: egui::load::SizeHint,
    ) -> egui::load::ImageLoadResult {
        match self.0.lock().unwrap().get(uri).cloned() {
            Some(Ok(image)) => Ok(egui::load::ImagePoll::Ready { image }),
            Some(Err(message)) => Err(egui::load::LoadError::Loading(message)),
            None => Err(egui::load::LoadError::NotSupported),
        }
    }
    fn forget(&self, uri: &str) {
        self.0.lock().unwrap().remove(uri);
    }
    fn forget_all(&self) {
        self.0.lock().unwrap().clear();
    }
    fn byte_size(&self) -> usize {
        self.0
            .lock()
            .unwrap()
            .values()
            .filter_map(|i| i.as_ref().ok())
            .map(|i| i.pixels.len() * 4)
            .sum()
    }
}

pub(crate) struct DocumentLink {
    pub path: PathBuf,
    pub anchor: Option<String>,
}

#[derive(Default)]
pub struct View {
    document: Option<Arc<Document>>,
    reading_location: Option<(PathBuf, u64)>,
    next_reading_view: u64,
    reading_view: u64,
    source: bool,
    wrap: Option<bool>,
    collapsed: BTreeSet<usize>,
    fold_stamp: Option<crate::project_files::Stamp>,
    selection: crate::git_ui::diff::Selection,
    text_layout: crate::git_ui::diff::document::Layout,
    zoom: Option<f32>,
    pdf: pdf::Viewer,
    interactive: interactive::Preview,
    pdf_position: pdf::Position,
    texture: Option<TextureHandle>,
    animation: Option<crate::project_media::animation::Player>,
    checker: Option<TextureHandle>,
    images: Arc<PreparedImages>,
    registered: bool,
    uris: Vec<String>,
    note: Option<String>,
    pending_link: Option<DocumentLink>,
    pending_anchor: Option<String>,
    player: Option<Result<crate::media_player::Player, String>>,
    #[cfg(windows)]
    media_position: Option<crate::media_player::PlaybackPosition>,
}

pub struct ViewBookmark {
    html_stopped: bool,
    positions: [Option<crate::git_ui::diff::document::Anchor>; 2],
    pdf_position: pdf::Position,
    location: (PathBuf, u64),
    reading_view: u64,
    source: bool,
    wrap: Option<bool>,
    collapsed: BTreeSet<usize>,
    fold_stamp: Option<crate::project_files::Stamp>,
    zoom: Option<f32>,
    #[cfg(windows)]
    media_position: Option<crate::media_player::PlaybackPosition>,
}
impl View {
    /// Select the same prepared document as the native viewer, including while minimized.
    pub fn prepare(&mut self, ctx: &egui::Context, path: &Path, data: &Arc<Document>) {
        self.select(ctx, path, data);
    }
    pub fn set_source(&mut self, source: bool) {
        if source && !self.interactive.stopped() {
            self.stop_interactive();
        }
        if self.source != source {
            self.selection = Default::default();
            self.text_layout.reset_measurements();
            self.source = source;
        }
    }

    // A restored editor can draw its existing draft before the fresh disk
    // read completes. Its bookmark already has the source wrapping choice.
    pub(crate) fn pending_source_wrap(&self, path: &Path) -> bool {
        self.reading_location.as_ref().is_some_and(|(current, _)| {
            current == path
                && self
                    .wrap
                    .unwrap_or_else(|| project_media::markdown_path(path))
        })
    }

    pub fn word_wrap(&self, data: &Document) -> Option<bool> {
        if data.pdf.is_some()
            || data.media.is_some()
            || (data.content.binary
                && !(self.source
                    && data.image.is_some()
                    && self
                        .reading_location
                        .as_ref()
                        .is_some_and(|(path, _)| crate::project_files::edit::is_svg(path))))
            || (!self.source
                && (data.html.is_some() || data.markdown.is_some() || data.image.is_some()))
        {
            return None;
        }
        Some(self.wrap.unwrap_or_else(|| {
            (!self.source && data.json.is_some())
                || self
                    .reading_location
                    .as_ref()
                    .is_some_and(|(path, _)| project_media::markdown_path(path))
        }))
    }

    pub fn set_word_wrap(&mut self, data: &Document, enabled: bool) -> bool {
        if self.word_wrap(data).is_none() {
            return false;
        }
        self.wrap = Some(enabled);
        true
    }

    pub(crate) fn handle_wrap_shortcut(&mut self, ui: &egui::Ui, data: &Document) {
        if let Some(enabled) = self.word_wrap(data)
            && ui.ctx().memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::Z))
        {
            self.set_word_wrap(data, !enabled);
            ui.ctx().request_repaint();
        }
    }

    pub fn json_folds(
        &self,
        data: &Document,
    ) -> Option<impl ExactSizeIterator<Item = (usize, usize, bool)>> {
        if self.source {
            return None;
        }
        Some(
            data.json
                .as_ref()?
                .folds
                .iter()
                .map(|(&start, &end)| (start, end, self.collapsed.contains(&start))),
        )
    }

    pub fn set_json_fold(&mut self, data: &Document, line: usize, collapsed: bool) -> bool {
        if self.source
            || !data
                .json
                .as_ref()
                .is_some_and(|json| json.folds.contains_key(&line))
        {
            return false;
        }
        if collapsed {
            self.collapsed.insert(line);
        } else {
            self.collapsed.remove(&line);
        }
        self.text_layout.invalidate_folds();
        true
    }
    pub fn set_zoom(&mut self, zoom: Option<f32>) {
        self.zoom = zoom;
    }
    pub fn controls(&self) -> (bool, Option<f32>) {
        (self.source, self.zoom)
    }
    pub fn media_player(
        &mut self,
        ctx: &egui::Context,
        media: &crate::project_media::Playable,
    ) -> Result<&mut crate::media_player::Player, String> {
        let player = self
            .player
            .get_or_insert_with(|| crate::media_player::Player::new(ctx, media))
            .as_mut()
            .map_err(|e| e.clone())?;
        #[cfg(windows)]
        if let Some(position) = self.media_position.take() {
            player.restore_position(position);
        }
        Ok(player)
    }

    pub fn take_bookmark(&mut self, ctx: &egui::Context, path: &Path) -> Option<ViewBookmark> {
        let bookmark = self
            .reading_location
            .take()
            .filter(|(current, _)| current == path)
            .map(|location| ViewBookmark {
                location,
                html_stopped: self.interactive.stopped(),
                positions: self.text_layout.positions,
                pdf_position: self.pdf_position,
                reading_view: self.reading_view,
                source: self.source,
                wrap: self.wrap,
                collapsed: std::mem::take(&mut self.collapsed),
                fold_stamp: self.fold_stamp,
                zoom: self.zoom,
                #[cfg(windows)]
                media_position: self
                    .player
                    .as_ref()
                    .and_then(|player| player.as_ref().ok())
                    .map(crate::media_player::Player::playback_position)
                    .or(self.media_position),
            });
        self.clear(ctx);
        bookmark
    }

    pub fn restore_bookmark(&mut self, bookmark: ViewBookmark) {
        self.reading_location = Some(bookmark.location);
        if bookmark.html_stopped {
            self.interactive.stop();
        }
        self.reading_view = bookmark.reading_view;
        self.source = bookmark.source;
        self.text_layout.positions = bookmark.positions;
        self.wrap = bookmark.wrap;
        self.collapsed = bookmark.collapsed;
        self.fold_stamp = bookmark.fold_stamp;
        self.pdf_position = bookmark.pdf_position;
        self.zoom = bookmark.zoom;
        #[cfg(windows)]
        {
            self.media_position = bookmark.media_position;
        }
    }

    pub fn clear(&mut self, ctx: &egui::Context) {
        self.reading_location = None;
        self.pending_anchor = None;
        self.pdf_position = Default::default();
        self.source = false;
        self.wrap = None;
        self.text_layout = Default::default();
        self.collapsed.clear();
        self.fold_stamp = None;
        self.zoom = None;
        #[cfg(windows)]
        {
            self.media_position = None;
        }
        self.release_rendered(ctx);
        self.stop_interactive();
    }

    fn release_rendered(&mut self, ctx: &egui::Context) {
        self.selection = Default::default();
        self.text_layout.reset_measurements();
        if self.document.is_none() {
            return;
        }
        for uri in self.uris.drain(..) {
            ctx.forget_image(&uri);
        }
        self.images.0.lock().unwrap().clear();
        self.player = None;
        self.document = None;
        self.animation = None;
        self.texture = None;
        self.pdf = Default::default();
        self.note = None;
        self.pending_link = None;
    }

    pub(crate) fn jump_to_anchor(&mut self, anchor: String) {
        self.source = false;
        self.pending_anchor = Some(anchor);
    }
    fn select(&mut self, ctx: &egui::Context, path: &Path, data: &Arc<Document>) {
        if self
            .document
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, data))
        {
            return;
        }
        let same_file = self
            .reading_location
            .as_ref()
            .is_some_and(|(current, _)| current == path);
        // Worker results can replace the document while the user is still reading
        // the same page. Reserve a new scroll position for actual navigation.
        if !same_file
            || self
                .reading_location
                .as_ref()
                .is_none_or(|(_, offset)| *offset != data.page.cursor.offset)
        {
            self.text_layout.positions = Default::default();
            self.next_reading_view = self.next_reading_view.wrapping_add(1);
            self.reading_view = self.next_reading_view;
        }
        // Never carry a live WebView across reads. An explicit stop belongs
        // to this tab and survives reloads and bookmark restoration.
        if !same_file || !self.interactive.stopped() {
            self.stop_interactive();
        }
        self.release_rendered(ctx);
        self.reading_location = Some((path.to_owned(), data.page.cursor.offset));
        self.document = Some(data.clone());
        if !same_file || self.fold_stamp != Some(data.stamp) {
            self.text_layout.positions = Default::default();
            self.fold_stamp = Some(data.stamp);
            self.collapsed.clear();
        }
        if !same_file {
            self.wrap = None;
            self.pdf_position = Default::default();
            self.source = false;
            self.zoom = None;
            #[cfg(windows)]
            {
                self.media_position = None;
            }
        }
        if !self.registered {
            ctx.add_image_loader(self.images.clone());
            self.registered = true;
        }
        if let Some(page) = &data.html {
            let mut images = self.images.0.lock().unwrap();
            for (uri, image) in &page.images {
                self.uris.push(uri.clone());
                images.insert(uri.clone(), Ok(image.pixels.clone()));
            }
        }
        if let Some(md) = &data.markdown {
            let locale = i18n::locale(ctx);
            let mut images = self.images.0.lock().unwrap();
            for (uri, result) in &md.images {
                self.uris.push(uri.clone());
                images.insert(
                    uri.clone(),
                    result
                        .as_ref()
                        .map(|i| i.pixels.clone())
                        .map_err(|e| crate::project_ui::error_message(e, locale)),
                );
            }
            for picture in md.math.values() {
                self.uris.push(picture.uri.clone());
                images.insert(picture.uri.clone(), Ok(picture.pixels.clone()));
            }
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        client: &mut FileClient,
        data: &Arc<Document>,
        path: &Path,
    ) -> Option<PathBuf> {
        self.show_contents(ui, client, data, path, None, |_| {})
            .map(|link| link.path)
    }

    fn reading_navigation(
        &mut self,
        ui: &mut egui::Ui,
        data: &Document,
        switch: Option<&mut bool>,
    ) -> bool {
        let paged = data.page.next.is_some() || data.page.cursor.offset > 0;
        if switch.is_none() && (data.media.is_some() || data.pdf.is_some() || paged) {
            return false;
        }
        let mut browser = false;
        let label = if !self.source && data.json.is_some() {
            format!(
                "JSON · {} · {}",
                data.encoding,
                byte_size(data.page.total_bytes)
            )
        } else if let Some(page) = &data.html {
            let kind = if self.interactive.active() {
                i18n::tr(ui.ctx(), "HTML 交互预览", "Interactive HTML")
            } else if page.needs_script {
                "HTML"
            } else {
                i18n::tr(ui.ctx(), "HTML 静态预览", "Static HTML preview")
            };
            format!(
                "{kind} · {} · {}",
                data.encoding,
                byte_size(data.page.total_bytes)
            )
        } else {
            format!("{} · {}", data.encoding, byte_size(data.page.total_bytes))
        };
        chrome::file_navigation(ui, "document-reading-navigation", switch, |bar| {
            if !self.source
                && let Some(page) = &data.html
            {
                browser = self.interactive.toolbar(bar, page);
            }
            let width = bar.available_width().max(0.0);
            bar.allocate_ui_with_layout(
                egui::vec2(width, bar.max_rect().height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(label).weak()).truncate());
                },
            );
        });
        browser
    }

    pub(crate) fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        client: &mut FileClient,
        data: &Arc<Document>,
        path: &Path,
        switch: Option<&mut bool>,
        preview_status: impl FnOnce(&mut egui::Ui),
    ) -> Option<DocumentLink> {
        self.select(ui.ctx(), path, data);
        if let Some(image) = &data.image {
            self.show_image(ui, image, data.page.total_bytes, switch, preview_status);
            return None;
        }
        if !self.source
            && let Some(page) = &data.html
        {
            self.interactive.begin(
                page,
                client.root.as_deref(),
                path,
                self.pending_anchor.as_deref(),
            );
        }
        if self.reading_navigation(ui, data, switch) {
            client.open_in_browser(path);
        }
        preview_status(ui);
        if let Some(pdf) = &data.pdf {
            self.pdf.show(
                ui,
                client,
                pdf,
                data.page.total_bytes,
                self.reading_view,
                &mut self.pdf_position,
            );
            return None;
        }
        if let Some(media) = &data.media {
            match self.media_player(ui.ctx(), media) {
                Ok(player) => player.show(ui),
                Err(error) => {
                    let locale = i18n::locale(ui.ctx());
                    let message = locale.text(
                        "无法初始化音视频预览，请检查 Windows 媒体组件。",
                        "Cannot initialize media preview. Check Windows media components.",
                    );
                    chrome::document_placeholder(
                        ui,
                        format!("{message}\n{error}"),
                        chrome::WAITING,
                        None,
                    );
                }
            }
            return None;
        }
        let locale = i18n::locale(ui.ctx());
        let paged = data.page.next.is_some() || data.page.cursor.offset > 0;
        let is_markdown = project_media::markdown_path(path);
        let preview_available = data.markdown.is_some() || data.html.is_some();
        let mut previous = false;
        let mut next = false;
        if paged {
            chrome::document_details(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if is_markdown && !preview_available {
                        // The file is already being shown as source, with no alternate view.
                        ui.label(locale.text("源码", "Source"));
                        ui.add_space(8.0);
                    }
                    if data.page.cursor.offset > 0
                        && ui
                            .add(chrome::document_button(locale.text("开头", "First")))
                            .clicked()
                    {
                        client.reload_file();
                    }
                    previous = ui
                        .add_enabled(
                            client.can_previous_page()
                                && !client.file.as_ref().is_some_and(|f| f.loading),
                            chrome::document_button(locale.text("上一页", "Previous")),
                        )
                        .clicked();
                    next = ui
                        .add_enabled(
                            data.page.next.is_some()
                                && !client.file.as_ref().is_some_and(|f| f.loading),
                            chrome::document_button(locale.text("下一页", "Next")),
                        )
                        .clicked();
                    let end = data.page.next.map_or(data.page.total_bytes, |c| c.offset);
                    ui.weak(format!(
                        "{}–{} / {}",
                        byte_size(data.page.cursor.offset),
                        byte_size(end),
                        byte_size(data.page.total_bytes)
                    ));
                })
            });
            chrome::document_notice(
                ui,
                locale.text(
                    "分段查看；长行会折成连续行，内容不会省略。",
                    "Paged view; long lines continue on following rows without omissions.",
                ),
            );
        }
        if let Some(note) = &self.note {
            chrome::document_notice(ui, note);
        }
        if !self.source
            && let Some(json) = &data.json
        {
            let wrap = self.word_wrap(data).unwrap_or_default();
            if let Some(line) = self.text_layout.show(
                ui,
                &json.content,
                self.reading_view,
                wrap,
                &mut self.selection,
                Some((&json.folds, &self.collapsed)),
            ) {
                self.set_json_fold(data, line, !self.collapsed.contains(&line));
                ui.ctx().request_repaint();
            }
        } else if preview_available && !self.source {
            if let Some(page) = &data.html
                && (self.interactive.active() || page.empty || page.needs_script)
            {
                self.interactive.show(ui);
            } else {
                if data.html.is_some() && self.interactive.failed() {
                    chrome::document_notice(
                        ui,
                        locale.text(
                            "无法启动 WebView2，已显示静态预览。",
                            "WebView2 unavailable. Showing a static preview.",
                        ),
                    );
                }
                self.show_rich_document(ui, path);
            }
        } else {
            if project_media::html_path(path) && !preview_available {
                chrome::document_notice(
                    ui,
                    locale.text(
                        "此 HTML 文件超出预览限制，已显示源码。",
                        "HTML exceeds preview limits. Showing source.",
                    ),
                );
            }
            if is_markdown && !preview_available {
                chrome::document_notice(
                    ui,
                    locale.text(
                        "这段内容超出 Markdown 预览上限。",
                        "This content exceeds the Markdown preview limits.",
                    ),
                );
            }
            self.show_source(ui, data);
        }
        // Apply requests only after rendering the immutable worker result.
        if previous {
            client.previous_page();
        }
        if next {
            client.next_page();
        }
        self.pending_link.take()
    }
    pub(crate) fn show_source(&mut self, ui: &mut egui::Ui, data: &Document) {
        if data.content.lines.is_empty() {
            chrome::document_placeholder(
                ui,
                i18n::tr(ui.ctx(), "文件内容为空。", "File is empty."),
                chrome::SECONDARY,
                None,
            );
        } else {
            self.text_layout.show(
                ui,
                &data.content,
                self.reading_view,
                self.word_wrap(data).unwrap_or(false),
                &mut self.selection,
                None,
            );
        }
    }

    fn show_rich_document(&mut self, ui: &mut egui::Ui, path: &Path) {
        ui.style_mut().override_font_id = None;
        // The Markdown right inset can accommodate the floating scrollbar.
        // Reserving its width again shifts the reading column off center.
        let document = self.document.as_ref().unwrap();
        let inset = 52.0_f32.min((ui.available_width() - 64.0).max(0.0) / 2.0);
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.floating = true;
        scroll.floating_allocated_width = if document.html.is_some() {
            15.0
        } else {
            (15.0 - inset).max(0.0)
        };
        // Inherit the thin resting width from the editor style, keeping the full grab zone.
        scroll.bar_width = 9.0;
        scroll.dormant_handle_opacity = 0.15;
        scroll.active_handle_opacity = 0.35;
        scroll.dormant_background_opacity = 0.0;
        scroll.active_background_opacity = 0.0;
        scroll.bar_inner_margin = 6.0;
        scroll.bar_outer_margin = 0.0;
        let target = self.pending_anchor.take();
        let mut links = vec![];
        chrome::scroll(
            ui,
            egui::ScrollArea::vertical()
                .id_salt(("project-markdown", self.reading_view))
                .auto_shrink([false, false]),
            |ui| {
                if let Some(page) = &document.html {
                    links = html::show(ui, page, target.as_deref());
                    return;
                }
                // Qoder's bundled Code-OSS markdown.css applies 26px on both html and body.
                // Shrink only when the pane cannot fit the two insets and a word.
                let available = ui.available_width();
                let width = (available - 2.0 * inset).max(1.0);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                ui.horizontal_top(|ui| {
                    ui.add_space(inset);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add_space(14.0);
                        links = markdown::show(
                            ui,
                            document.markdown.as_ref().unwrap(),
                            target.as_deref(),
                        );
                        ui.add_space(24.0);
                    });
                });
            },
        );
        for link in links {
            if project_media::external_link(&link) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(link));
                continue;
            }
            let anchor = link.split_once('#').map(|(_, fragment)| {
                project_media::decode_component(fragment).unwrap_or_else(|_| fragment.to_owned())
            });
            if link.starts_with('#') {
                self.pending_anchor = anchor;
                ui.ctx().request_repaint();
            } else if let Ok(path) = project_media::local_target(path, &link) {
                self.pending_link = Some(DocumentLink { path, anchor });
            } else {
                self.note = Some(
                    i18n::tr(ui.ctx(), "不支持此链接。", "This link is not supported.").into(),
                );
            }
        }
    }
}
fn code_block(ui: &mut egui::Ui, patch: &FilePatch, source: &str, id: egui::Id) {
    let width = ui.available_width();
    ui.vertical(|ui| {
        ui.set_width(width);
        egui::Frame::new()
            .fill(Color32::from_rgb(36, 36, 33))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(54, 54, 49)))
            .inner_margin(16.0)
            .corner_radius(3.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(1.0));
                code_header(ui, patch, source, id);
                ui.add_space(4.0);
                ui.spacing_mut().scroll.floating = false;
                ui.spacing_mut().scroll.bar_width = 6.0;
                ui.spacing_mut().scroll.bar_inner_margin = 4.0;
                ui.spacing_mut().scroll.bar_outer_margin = 0.0;
                chrome::scroll(
                    ui,
                    egui::ScrollArea::horizontal()
                        .id_salt(("markdown-code", id))
                        .auto_shrink([false, true]),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let font = crate::appearance::code_font();
                        for row in &patch.presentation.rows {
                            let Some(line) = patch.lines.get(row.source) else {
                                continue;
                            };
                            let mut job = egui::text::LayoutJob::default();
                            crate::git_ui::diff::append_styled_line(
                                &mut job,
                                &font,
                                &line.text,
                                &row.tokens,
                            );
                            let galley = crate::ui_text::layout_code(ui.ctx(), job);
                            let response =
                                ui.add(egui::Label::new(galley.clone()).selectable(true));
                            crate::ui_text::paint_emoji(
                                ui.painter(),
                                response.rect.min,
                                &galley,
                                font.size,
                                chrome::TEXT,
                            );
                        }
                    },
                );
            });
    });
}

fn code_header(ui: &mut egui::Ui, patch: &FilePatch, source: &str, id: egui::Id) {
    let ctx = ui.ctx().clone();
    let locale = i18n::locale(&ctx);
    let action = ui.make_persistent_id(("markdown-code-copy", id));
    let now = ctx.input(|input| input.time);
    let copied_until = ctx
        .data(|data| data.get_temp::<f64>(action))
        .filter(|until| *until > now);
    let label = if copied_until.is_some() {
        locale.text("已复制", "Copied")
    } else {
        locale.text("复制", "Copy")
    };

    // Reserve the whole header once. Copy feedback is painted in a fixed hit area.
    let (header, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
    let button = egui::Rect::from_min_max(
        egui::pos2((header.right() - 52.0).max(header.left()), header.top()),
        header.max,
    );
    let response = chrome::action_button(ui, button, action, label, false, |painter, color| {
        painter.with_clip_rect(button).text(
            button.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(13.0),
            color,
        );
    });
    if response.clicked() {
        ctx.copy_text(source.to_owned());
        ctx.data_mut(|data| data.insert_temp(action, now + 2.0));
        ctx.request_repaint();
    } else if let Some(until) = copied_until {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }

    let title_width = button.left() - header.left() - 8.0;
    if title_width > 0.0 {
        let language = match patch.path.strip_prefix("code.").unwrap_or(&patch.path) {
            "ps1" => "PowerShell",
            "sh" => "Bash",
            "rs" => "Rust",
            "py" => "Python",
            other => other,
        };
        let galley =
            crate::ui_text::layout_rows(&ctx, language, 13.0, chrome::SECONDARY, title_width, 1);
        ui.painter().galley(
            egui::pos2(header.left(), header.center().y - galley.size().y / 2.0),
            galley,
            chrome::SECONDARY,
        );
    }
}

pub fn byte_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
