//! Shared project/Git workbench and a virtualized, lazy file tree.
use crate::{
    chrome, file_icons,
    git::{GitClient, PatchSource},
    git_ui::{Actions, GitView},
    i18n,
    project_files::{Entry, EntryKind, FileClient, FileError, SearchMatch},
};
use egui::{Color32, FontFamily, FontId};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

mod breadcrumbs;
pub(crate) use breadcrumbs::PathPicker;
mod edit;
mod tabs;
pub use edit::ExitSaveStatus;
pub(crate) use edit::fold_button;
pub use tabs::{DocumentTabs, SessionTab, TerminalAction};

const PANEL_SNAP_DISTANCE: f32 = 24.0;
const SEARCH_BUTTON_ID: &str = "project-file-search-toggle";
const SEARCH_INPUT_ID: &str = "project-file-search";
pub(crate) const FOLD_GUTTER: f32 = 14.0;

pub(crate) fn source_gutter(last_line: usize, digit_width: f32) -> (f32, f32) {
    // Match the editor’s five-digit minimum, folding lane and line decoration gap.
    let digits = (last_line.max(1).ilog10() + 1).max(5);
    let number_right = (digits as f32 * digit_width).round() + 3.0;
    (number_right, number_right + 12.0 + FOLD_GUTTER)
}

fn document_surface(ui: &egui::Ui) {
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0, chrome::DOCUMENT_BG);
}

pub fn search_has_focus(ctx: &egui::Context) -> bool {
    ctx.memory(|memory| memory.has_focus(egui::Id::new(SEARCH_INPUT_ID)))
}

pub const PROJECT_FILES_ICON: &str = "\u{ea83}";
const FOLDER_COLOR: egui::Color32 = egui::Color32::WHITE;
const TREE_INDENT: f32 = 16.0;

fn font(ui: &egui::Ui) -> FontId {
    let mut font = egui::TextStyle::Body.resolve(ui.style());
    font.family = FontFamily::Monospace;
    font
}
fn navigation_font(ui: &egui::Ui) -> FontId {
    FontId::proportional(egui::TextStyle::Body.resolve(ui.style()).size)
}
fn glyph_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("codicons".into()))
}
fn toolbar_icon(ui: &mut egui::Ui, id: &str, glyph: &str, label: &str) -> egui::Response {
    let font = glyph_font(font(ui).size);
    chrome::glyph_button(ui, egui::Id::new(id), glyph, font, label)
}

pub fn project_name(root: &Path) -> std::borrow::Cow<'_, str> {
    root.file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
}
pub fn project_button(
    ui: &mut egui::Ui,
    root: &Path,
    width: f32,
    selected: bool,
) -> egui::Response {
    let font = font(ui);
    let name = project_name(root);
    let response = ui.add_sized(
        [width, chrome::CONTROL],
        egui::Button::new("").selected(selected).frame(false),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name.as_ref())
    });
    let painter = ui
        .painter()
        .with_clip_rect(response.rect.intersect(ui.clip_rect()));
    painter.rect_filled(
        response.rect,
        chrome::TOOL_RADIUS,
        chrome::tool_fill(&response),
    );
    let color = if selected {
        chrome::TEXT
    } else {
        chrome::tool_color(&response)
    };
    let left = response.rect.left() + 6.0;
    painter.text(
        egui::pos2(left, response.rect.center().y),
        egui::Align2::LEFT_CENTER,
        PROJECT_FILES_ICON,
        glyph_font(font.size),
        color,
    );
    let left = left + font.size + 6.0;
    let galley = crate::ui_text::layout_font_rows(
        ui.ctx(),
        &name,
        font.clone(),
        color,
        (response.rect.right() - left - 6.0).max(1.0),
        1,
    );
    let pos = egui::pos2(left, response.rect.center().y - galley.size().y / 2.0);
    painter.galley(pos, galley.clone(), color);
    crate::ui_text::paint_emoji(&painter, pos, &galley, font.size, color);
    response.on_hover_ui(|ui| {
        crate::ui_text::multiline_label(
            ui,
            &format!(
                "{}\n{}",
                i18n::tr(ui.ctx(), "浏览项目文件", "Browse project files"),
                root.display()
            ),
        );
    })
}
fn tab(
    ui: &mut egui::Ui,
    glyph: &str,
    label: &str,
    selected: bool,
    width: f32,
    show_label: bool,
) -> egui::Response {
    let font = font(ui);
    let mut text = egui::text::LayoutJob::default();
    text.append(
        glyph,
        0.0,
        egui::TextFormat {
            font_id: glyph_font(font.size),
            color: chrome::TEXT,
            ..Default::default()
        },
    );
    if show_label {
        text.append(
            &format!(" {label}"),
            0.0,
            egui::TextFormat {
                font_id: font,
                color: chrome::TEXT,
                ..Default::default()
            },
        );
    }
    let response = ui.add_sized(
        [width, chrome::CONTROL],
        chrome::tab_button(selected, egui::Button::new(text).truncate()),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, label)
    });
    response.on_hover_text(label)
}
pub fn error_message(error: &FileError, locale: i18n::Locale) -> String {
    match error {
        FileError::Io(message)=>format!("{}: {message}",locale.text("无法读取","Could not read")),
        FileError::Link=>locale.text("链接不会自动跟随，请在对应目录的会话中查看。","Links are not followed automatically. Browse the target directory in its own session.").into(),
        FileError::OutsideProject=>locale.text("此路径不在当前项目中。","This path is outside the current project.").into(),
        FileError::TooLarge=>locale.text("图片超过 32 MiB，无法预览。","Images larger than 32 MiB cannot be previewed.").into(),
        FileError::PdfInvalid=>locale.text("无法读取 PDF，请检查文件是否完整。","Cannot read PDF. Check that the file is complete.").into(),
        FileError::PdfPassword=>locale.text("此 PDF 已加密，暂不支持输入密码。","Password-protected PDFs are not supported.").into(),
        FileError::PdfLimit=>locale.text("PDF 超出预览限制（64 MiB、4096 页或页面尺寸过大）。","PDF exceeds the preview limits (64 MiB, 4096 pages or oversized pages).").into(),
        FileError::PdfUnavailable=>locale.text("系统 PDF 渲染器不可用。","The system PDF renderer is unavailable.").into(),
        FileError::ImageLimit=>locale.text("图片超出预览的尺寸或资源上限。","Image exceeds preview dimensions or resource limits.").into(),
        FileError::Image(message)=>format!("{}: {message}",locale.text("无法解码图片","Cannot decode image")),
        FileError::Unsupported=>locale.text("此文档格式暂不支持预览。","Preview is unavailable for this document format.").into(),
        FileError::Changed=>locale.text("文件已更改，请重新加载后查看。","File has changed. Reload to continue viewing.").into(),
        FileError::Binary=>locale.text("此文件不支持文本预览。","Text preview is unavailable for this file.").into(),
        FileError::Encoding=>locale.text("无法准确解码此文件。支持 UTF-8 和带 BOM 的 UTF-16。","Cannot decode this file accurately. UTF-8 and UTF-16 with BOM are supported.").into(),
        FileError::Cancelled=>String::new(),
    }
}
#[derive(Clone)]
enum Row {
    Entry(Entry, usize),
    Note(PathBuf, usize, String),
}
#[derive(Default)]
struct FileTree {
    expanded: HashSet<PathBuf>,
    revision: Option<u64>,
    locale: Option<&'static str>,
    rows: Vec<Row>,
}

#[derive(Default)]
pub struct FileView {
    root: Option<PathBuf>,
    tree: FileTree,
    path_menu: breadcrumbs::MenuState,
    search_open: bool,
    search_focus_pending: bool,
    search_text: String,
    search_scroll_reset: bool,
    reveal_pending: Option<PathBuf>,
    preview: crate::project_preview::View,
    tabs: tabs::Tabs,
    editors: edit::Editors,
}
impl FileTree {
    fn refresh(&mut self, parent: &Path, client: &FileClient, locale: i18n::Locale) -> bool {
        let key = locale.text("zh", "en");
        if self.revision == Some(client.revision) && self.locale == Some(key) {
            return false;
        }
        self.locale = Some(key);
        self.rows.clear();
        self.flatten(parent, 0, client, locale);
        self.revision = Some(client.revision);
        true
    }

    fn flatten(&mut self, path: &Path, depth: usize, client: &FileClient, locale: i18n::Locale) {
        if self.rows.len() >= 20_000 {
            return;
        }
        if depth > 32 {
            self.rows.push(Row::Note(
                path.into(),
                depth,
                locale
                    .text(
                        "目录层级过深，暂不展开。",
                        "Folder nesting is too deep to expand.",
                    )
                    .into(),
            ));
            return;
        }
        if let Some(state) = client.directories.get(path) {
            if let Some(data) = &state.data {
                if data.entries.is_empty() && !data.partial {
                    self.rows.push(Row::Note(
                        path.into(),
                        depth,
                        locale.text("空文件夹", "Empty folder").into(),
                    ));
                }
                for entry in &data.entries {
                    if self.rows.len() >= 20_000 {
                        break;
                    }
                    self.rows.push(Row::Entry(entry.clone(), depth));
                    if entry.kind == EntryKind::Directory && self.expanded.contains(&entry.path) {
                        self.flatten(&entry.path, depth + 1, client, locale);
                    }
                }
                if data.partial {
                    self.rows.push(Row::Note(
                        path.into(),
                        depth,
                        locale
                            .text(
                                "目录过大，仅显示部分项目。",
                                "Large directory; some entries are omitted.",
                            )
                            .into(),
                    ));
                }
            } else if let Some(error) = &state.error {
                self.rows
                    .push(Row::Note(path.into(), depth, error_message(error, locale)));
            } else if state.loading {
                self.rows.push(Row::Note(
                    path.into(),
                    depth,
                    locale.text("读取中…", "Reading…").into(),
                ));
            }
        }
    }
}
impl FileView {
    pub fn has_unsaved_edits(&self) -> bool {
        self.editors.has_unsaved()
    }

    pub fn suspend_tab_prompts(&mut self) {
        self.editors.suspend_tab_prompts();
    }

    pub fn confirm_exit_edits(
        &mut self,
        ctx: &egui::Context,
        client: &FileClient,
    ) -> ExitSaveStatus {
        let status = self.editors.confirm_exit(ctx);
        if status == ExitSaveStatus::Cancelled
            && let (Some(root), Some(file)) = (&client.root, &client.file)
            && self.editors.active(root, &file.path).is_some()
        {
            ctx.memory_mut(|memory| memory.request_focus(edit::draft_id(root, &file.path)));
        }
        status
    }

    pub fn poll_editors(&mut self, ctx: &egui::Context, client: &mut FileClient) {
        // A CLI pin can arrive before the read finishes, even while minimized.
        self.tabs
            .prepare_edit(ctx, client, &mut self.preview, &mut self.editors);
        self.editors.poll(client);
    }

    pub fn preview_mut(&mut self) -> &mut crate::project_preview::View {
        &mut self.preview
    }
    pub fn collapse(&mut self, path: &Path, client: &mut FileClient) {
        self.reveal_pending = None;
        self.tree.expanded.retain(|p| !p.starts_with(path));
        client.collapse(path);
        self.tree.revision = None;
    }
    pub fn expand(&mut self, path: &Path, client: &mut FileClient) {
        if self.root != client.root {
            self.root = client.root.clone();
            self.tree.expanded.clear();
            self.reveal_pending = None;
            self.search_text.clear();
        }
        self.tree.expanded.insert(path.into());
        client.ensure_directory(path);
        self.tree.revision = None;
    }
    pub fn collapse_all(&mut self, client: &mut FileClient) {
        self.reveal_pending = None;
        self.tree.expanded.clear();
        client.collapse(Path::new(""));
        self.tree.revision = None;
    }
    pub fn contents(&mut self, ui: &mut egui::Ui, client: &mut FileClient) -> Option<PathBuf> {
        let locale = i18n::locale(ui.ctx());
        if self.root != client.root {
            self.root = client.root.clone();
            self.tree.expanded.clear();
            self.reveal_pending = None;
            self.tree.revision = None;
            self.search_text.clear();
        }
        if client.root.is_none() {
            self.hide_search(ui.ctx(), client);
            chrome::list_message(
                ui,
                locale.text(
                    "当前会话没有工作目录。",
                    "This session has no working directory.",
                ),
            );
            return None;
        }
        if self.search_open {
            self.search_field(ui, client, locale);
        }
        if let Some(search) = client.search_state() {
            let reset_scroll = (search.result.is_some() || search.initial.is_some())
                && std::mem::take(&mut self.search_scroll_reset);
            let entry = search_results(ui, search, client, locale, reset_scroll)?;
            if !entry.is_directory {
                return Some(entry.path);
            }
            self.hide_search(ui.ctx(), client);
            let ancestors: Vec<_> = entry
                .path
                .ancestors()
                .take_while(|path| !path.as_os_str().is_empty())
                .collect();
            for directory in ancestors.into_iter().rev() {
                self.expand(directory, client);
            }
            self.reveal_pending = Some(entry.path);
            ui.ctx().request_repaint();
            return None;
        }
        client.ensure_directory(Path::new(""));
        let mut reveal_row = None;
        if self.tree.refresh(Path::new(""), client, locale)
            && let Some(path) = &self.reveal_pending
        {
            reveal_row = self
                .tree
                .rows
                .iter()
                .position(|row| matches!(row, Row::Entry(entry, _) if entry.path == *path));
            if reveal_row.is_some() {
                self.reveal_pending = None;
            }
        }
        let font = navigation_font(ui);
        ui.style_mut().override_font_id = Some(font.clone());
        ui.spacing_mut().item_spacing.y = 2.0;
        let height = (ui.fonts_mut(|fonts| fonts.row_height(&font)) + 6.0).max(22.0);
        let selected = client.file.as_ref().map(|f| f.path.clone());
        let mut toggle = None;
        let mut open = None;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("project-tree", &self.root))
            .auto_shrink([false, false]);
        if let Some(row) = reveal_row {
            scroll =
                scroll.vertical_scroll_offset(row as f32 * (height + ui.spacing().item_spacing.y));
        }
        chrome::scroll_rows(ui, scroll, height, self.tree.rows.len(), |ui, range| {
            for index in range {
                match &self.tree.rows[index] {
                    Row::Note(path, depth, note) => {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), height),
                            egui::Sense::hover(),
                        );
                        // Follow the parent folder while leaving room for a readable note.
                        let inset = if *depth == 0 {
                            chrome::GAP
                        } else {
                            *depth as f32 * TREE_INDENT + font.size + chrome::GAP
                        }
                        .min((rect.width() - 80.).max(0.));
                        let text = crate::ui_text::layout_font_rows(
                            ui.ctx(),
                            note,
                            font.clone(),
                            chrome::SECONDARY,
                            (rect.width() - inset).max(1.),
                            1,
                        );
                        let origin = rect.left_center() + egui::vec2(inset, -text.size().y * 0.5);
                        ui.painter().galley(origin, text, chrome::SECONDARY);
                        response.on_hover_text(format!("{}\n{}", path.display(), note));
                    }
                    Row::Entry(entry, depth) => {
                        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), height));
                        // Loading a folder can insert rows above an active pointer gesture.
                        let response = ui.interact(
                            rect,
                            ui.make_persistent_id(("tree-entry", &entry.path)),
                            egui::Sense::click(),
                        );
                        let response = response.on_hover_text(format!(
                            "{}{}{}",
                            client.root.as_ref().unwrap().join(&entry.path).display(),
                            if entry.kind == EntryKind::Link {
                                locale.text(
                                    "\n链接（不自动跟随）",
                                    "\nLink (not followed automatically)",
                                )
                            } else {
                                ""
                            },
                            if entry.ignored {
                                locale.text("\n已被 Git 忽略", "\nIgnored by Git")
                            } else {
                                ""
                            }
                        ));
                        crate::dialogs::context_menu(&response, |ui| {
                            path_menu(ui, client, &entry.path, entry.kind == EntryKind::File)
                        });
                        let active = selected.as_deref() == Some(entry.path.as_path());
                        chrome::marked_row(ui, rect, &response, active);
                        let mut left = rect.left() + *depth as f32 * TREE_INDENT + 4.0;
                        let center = rect.center().y;
                        if entry.kind == EntryKind::Directory {
                            ui.painter().text(
                                egui::pos2(left, center),
                                egui::Align2::LEFT_CENTER,
                                if self.tree.expanded.contains(&entry.path) {
                                    "\u{eab4}"
                                } else {
                                    "\u{eab6}"
                                },
                                glyph_font(font.size),
                                chrome::SECONDARY,
                            );
                        }
                        left += font.size + 4.0;
                        match entry.kind {
                            EntryKind::Directory | EntryKind::Link => {
                                let glyph = if entry.kind == EntryKind::Link {
                                    "\u{eaee}"
                                } else if self.tree.expanded.contains(&entry.path) {
                                    "\u{eaf7}"
                                } else {
                                    PROJECT_FILES_ICON
                                };
                                ui.painter().text(
                                    egui::pos2(left, center),
                                    egui::Align2::LEFT_CENTER,
                                    glyph,
                                    glyph_font(font.size),
                                    if entry.kind == EntryKind::Link {
                                        chrome::SECONDARY
                                    } else {
                                        FOLDER_COLOR
                                    },
                                );
                            }
                            _ => {
                                file_icons::icon(&entry.path.to_string_lossy(), false).paint(
                                    ui,
                                    egui::Rect::from_center_size(
                                        egui::pos2(left + font.size / 2.0, center),
                                        egui::Vec2::splat(font.size),
                                    ),
                                );
                            }
                        }
                        left += font.size + 7.0;
                        let bounds =
                            egui::Rect::from_min_max(egui::pos2(left, rect.top()), rect.max);
                        let mut text_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("tree-file", &entry.path))
                                .max_rect(bounds)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        text_ui.set_clip_rect(bounds.intersect(ui.clip_rect()));
                        crate::ui_text::label_with_font(
                            &mut text_ui,
                            &entry.name,
                            font.clone(),
                            if entry.ignored {
                                chrome::SECONDARY
                            } else {
                                chrome::TEXT
                            },
                            bounds.width().max(0.0),
                        );
                        if response.clicked() {
                            if entry.kind == EntryKind::Directory {
                                toggle = Some(entry.path.clone());
                            } else {
                                open = Some(entry.path.clone());
                            }
                        }
                    }
                }
            }
        });
        if let Some(path) = toggle {
            self.reveal_pending = None;
            if self.tree.expanded.remove(&path) {
                self.tree.expanded.retain(|p| !p.starts_with(&path));
                client.collapse(&path);
            } else {
                self.expand(&path, client);
            }
            self.tree.revision = None;
        }
        if self.tree.rows.len() >= 20_000 {
            ui.weak(locale.text(
                "展开内容过多，请收起部分文件夹。",
                "Too many expanded entries; collapse some folders.",
            ));
        }
        if client.limit_reached {
            ui.weak(locale.text(
                "请收起一些文件夹后继续展开。",
                "Collapse some folders before expanding more.",
            ));
        }
        open
    }

    fn hide_search(&mut self, ctx: &egui::Context, client: &mut FileClient) {
        if self.search_open {
            self.reset_search(ctx);
            client.set_search("");
        }
    }

    fn reset_search(&mut self, ctx: &egui::Context) {
        self.search_open = false;
        self.search_text.clear();
        self.search_focus_pending = false;
        self.search_scroll_reset = false;
        let id = egui::Id::new(SEARCH_INPUT_ID);
        ctx.memory_mut(|memory| memory.surrender_focus(id));
        ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
    }

    fn search_field(&mut self, ui: &mut egui::Ui, client: &mut FileClient, locale: i18n::Locale) {
        ui.horizontal(|ui| {
            let response = crate::ui_text::search_edit(
                ui,
                &mut self.search_text,
                egui::Id::new(SEARCH_INPUT_ID),
                locale.text("搜索文件或文件夹", "Find files or folders"),
                1024,
            );
            if std::mem::take(&mut self.search_focus_pending) {
                response.request_focus();
            }
            let escape = response.has_focus()
                && ui
                    .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            if response.has_focus() {
                ui.memory_mut(|memory| {
                    memory.set_focus_lock_filter(
                        response.id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                            ..Default::default()
                        },
                    )
                });
            }
            if escape && self.search_text.is_empty() {
                self.hide_search(ui.ctx(), client);
                return;
            }
            if escape {
                self.search_text.clear();
                response.request_focus();
            }
            // Synchronize on change only. A new request cancels the previous query.
            if response.changed() || escape {
                self.reveal_pending = None;
                client.set_search(&self.search_text);
                self.search_scroll_reset = true;
            }
        });
    }
}

fn search_results(
    ui: &mut egui::Ui,
    search: &crate::project_files::SearchState,
    client: &FileClient,
    locale: i18n::Locale,
    reset_scroll: bool,
) -> Option<SearchMatch> {
    let results = match &search.result {
        None => {
            ui.weak(locale.text("正在搜索…", "Searching…"));
            search.initial.as_ref()?
        }
        Some(Err(error)) => {
            ui.weak(error_message(error, locale));
            return None;
        }
        Some(Ok(results)) => results,
    };
    if search.result.is_some() && results.partial {
        ui.weak(locale.text(
            "仅显示部分结果，可输入更具体的路径。",
            "Partial results. Try a more specific path.",
        ));
    } else if search.result.is_some() && results.entries.is_empty() {
        chrome::list_message(ui, locale.text("未找到匹配项", "No matches found"));
    }
    let font = navigation_font(ui);
    let path_font = egui::FontId::proportional((font.size - 2.0).max(1.0));
    let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let path_height = ui.fonts_mut(|fonts| fonts.row_height(&path_font));
    let row_height = line_height + path_height + 8.0;
    let root = client.root.as_deref().unwrap_or_else(|| Path::new(""));
    let mut open = None;
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("project-search-results", root))
        .auto_shrink([false, false]);
    if reset_scroll {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    let count = results.entries.len();
    chrome::scroll_rows(ui, scroll, row_height, count, |ui, range| {
        for entry in &results.entries[range] {
            let path = &entry.path;
            let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), row_height));
            let response = ui.interact(
                rect,
                ui.make_persistent_id(("search-entry", path)),
                egui::Sense::click(),
            );
            let absolute = root.join(path).display().to_string();
            let response = response.on_hover_text(&absolute);
            let selected = client.file.as_ref().is_some_and(|file| file.path == *path);
            chrome::marked_row(ui, rect, &response, selected);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let parent = path.parent().filter(|dir| !dir.as_os_str().is_empty());
            let top = if parent.is_some() {
                rect.top() + 3.0
            } else {
                rect.center().y - line_height * 0.5
            };
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 6., top + (line_height - font.size) * 0.5),
                egui::Vec2::splat(font.size),
            );
            if entry.is_directory {
                ui.painter().text(
                    icon_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    PROJECT_FILES_ICON,
                    glyph_font(font.size),
                    FOLDER_COLOR,
                );
            } else {
                file_icons::icon(&path.to_string_lossy(), false).paint(ui, icon_rect);
            }
            let bounds =
                egui::Rect::from_min_max(egui::pos2(icon_rect.right() + 7.0, top), rect.max);
            let mut labels = ui.new_child(egui::UiBuilder::new().id_salt(path).max_rect(bounds));
            labels.set_clip_rect(bounds.intersect(ui.clip_rect()));
            labels.spacing_mut().item_spacing.y = 0.0;
            crate::ui_text::label_with_font(
                &mut labels,
                &name,
                font.clone(),
                chrome::TEXT,
                bounds.width().max(0.0),
            );
            if let Some(directory) = parent {
                crate::ui_text::label_with_font(
                    &mut labels,
                    &directory.to_string_lossy(),
                    path_font.clone(),
                    chrome::SECONDARY,
                    bounds.width().max(0.0),
                );
            }
            crate::dialogs::context_menu(&response, |ui| {
                path_menu(ui, client, path, !entry.is_directory)
            });
            if response.clicked() {
                open = Some(entry.clone());
            }
        }
    });
    open
}

#[derive(Default)]
pub struct PanelActions {
    pub git: Actions,
    pub file: Option<PathBuf>,
}
#[allow(clippy::too_many_arguments)]
pub fn panel(
    ui: &mut egui::Ui,
    client: &mut FileClient,
    view: &mut FileView,
    git: Option<&GitClient>,
    git_view: &mut GitView,
    git_open: &mut bool,
    files_open: &mut bool,
) -> PanelActions {
    if !*files_open {
        view.hide_search(ui.ctx(), client);
    }
    if !*git_open && !*files_open {
        return PanelActions::default();
    }
    let mut result = PanelActions::default();
    let bounds = ui.available_rect_before_wrap();
    let grip = egui::Id::new("project-panel-divider");
    let primary = egui::PointerButton::Primary;
    // Keep the last committed width separate from the live layout, including
    // while the pointer is beyond the window and the panel occupies no space.
    let maximum = bounds.width() - (bounds.width() * 0.45).min(180.0);
    let mut width = ui
        .data_mut(|data| data.get_persisted::<f32>(grip))
        .unwrap_or_else(|| 340.0_f32.min(bounds.width() * 0.55))
        .min(maximum);
    if let Some(drag) = ui.read_response(grip)
        && (drag.dragged_by(primary) || drag.drag_stopped_by(primary))
        && let Some(pointer) = drag.interact_pointer_pos()
    {
        let distance = bounds.right() - pointer.x;
        if distance <= PANEL_SNAP_DISTANCE {
            if drag.drag_stopped_by(primary) {
                *git_open = false;
                *files_open = false;
                view.hide_search(ui.ctx(), client);
            } else {
                // Retain capture without drawing a panel or changing session preferences.
                panel_divider(ui, bounds.right(), grip, false);
            }
            return result;
        }
        width = distance.min(maximum);
        if drag.drag_stopped_by(primary) {
            ui.data_mut(|data| data.insert_persisted(grip, width));
        }
    }
    let panel = egui::Panel::right("repository-inspector")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(width)
        .frame(
            egui::Frame::new()
                .fill(chrome::PANEL_BG)
                .inner_margin(egui::Margin::symmetric(
                    ((width - 100.0) / 2.0).clamp(4.0, 12.0) as i8,
                    chrome::WORKSPACE_INSET,
                )),
        )
        .show(ui, |panel| {
            // A long filename or a Git toolbar may be wider than the visible
            // slice. Keep their minimum widths out of the panel's measurement.
            let mut contents = panel.new_child(egui::UiBuilder::new().max_rect(panel.max_rect()));
            let ui = &mut contents;
            ui.style_mut().override_font_id = Some(font(ui));
            let locale = i18n::locale(ui.ctx());
            // Keep pixel rounding inside the toolbar from shifting the Git tabs
            // relative to the workspace header at fractional zoom.
            let (toolbar, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), chrome::CONTROL),
                egui::Sense::hover(),
            );
            {
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(toolbar));
                ui.spacing_mut().item_spacing.x = chrome::TOOL_GAP;
                ui.spacing_mut().button_padding.x = 4.0;
                ui.horizontal(|ui| {
                    // Preserve the left-hand navigation as the divider moves right.
                    // Budget for both views so switching to Git never shifts the tabs.
                    let gap = ui.spacing().item_spacing.x;
                    let width = ui.available_width();
                    let slots = ((width + gap) / (chrome::CONTROL + gap)) as usize;
                    let controls = slots.saturating_sub(2).min(4);
                    let available = width - controls as f32 * (chrome::CONTROL + gap) - gap;
                    let font = font(ui);
                    let files_label = locale.text("文件", "Files");
                    let git_icon = "\u{ec6f}";
                    if slots < 2 {
                        ui.spacing_mut().button_padding.x = 0.0;
                        if available < 2.0 * (font.size + 4.0) {
                            let (glyph, label) = if *files_open {
                                (PROJECT_FILES_ICON, files_label)
                            } else {
                                (git_icon, "Git")
                            };
                            tab(ui, glyph, label, true, width.min(chrome::CONTROL), false);
                            return;
                        }
                    }
                    let file_width = font.size
                        + ui.painter()
                            .layout_no_wrap(files_label.into(), font.clone(), chrome::TEXT)
                            .size()
                            .x
                        + 18.0;
                    let git_width = font.size
                        + ui.painter()
                            .layout_no_wrap("Git".into(), font, chrome::TEXT)
                            .size()
                            .x
                        + 18.0;
                    let show_labels = available >= file_width + git_width;
                    let icon_width = (available / 2.0).min(chrome::CONTROL);
                    if tab(
                        ui,
                        PROJECT_FILES_ICON,
                        files_label,
                        *files_open,
                        if show_labels { file_width } else { icon_width },
                        show_labels,
                    )
                    .clicked()
                    {
                        *files_open = true;
                        *git_open = false;
                    }
                    if tab(
                        ui,
                        git_icon,
                        "Git",
                        *git_open,
                        if show_labels { git_width } else { icon_width },
                        show_labels,
                    )
                    .clicked()
                    {
                        *git_open = true;
                        *files_open = false;
                    }
                    if controls == 0 {
                        return;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Actions disappear from the right edge first.
                        let file_actions = if *files_open { 2 } else { 0 };
                        if controls >= file_actions + 2
                            && toolbar_icon(
                                ui,
                                "project-panel-close",
                                "\u{ea76}",
                                locale.text("收起面板", "Close panel"),
                            )
                            .clicked()
                        {
                            *git_open = false;
                            *files_open = false;
                            return;
                        }
                        if controls > file_actions
                            && toolbar_icon(
                                ui,
                                "project-panel-refresh",
                                "\u{eb37}",
                                locale.text("刷新", "Refresh"),
                            )
                            .clicked()
                        {
                            if *files_open {
                                client.refresh();
                            } else {
                                result.git.refresh = true;
                            }
                        }
                        if !*files_open {
                            return;
                        }
                        if controls >= 2
                            && toolbar_icon(
                                ui,
                                "project-file-collapse-all",
                                "\u{eaf5}",
                                locale.text("全部收起", "Collapse all folders"),
                            )
                            .clicked()
                        {
                            view.collapse_all(client);
                        }
                        if client.root.is_some() && !ui.is_sizing_pass() {
                            let label = if view.search_open {
                                locale.text("收起搜索", "Hide file search")
                            } else {
                                locale.text("搜索文件和文件夹", "Search files and folders")
                            };
                            if chrome::icon_button(
                                ui,
                                egui::Id::new(SEARCH_BUTTON_ID),
                                chrome::ActionIcon::Search,
                                label,
                            )
                            .clicked()
                            {
                                if view.search_open {
                                    view.hide_search(ui.ctx(), client);
                                } else {
                                    view.search_open = true;
                                    view.search_focus_pending = true;
                                    client.prepare_search();
                                }
                            }
                        }
                    });
                });
            }
            if *files_open {
                ui.separator();
                result.file = view.contents(ui, client);
            } else {
                view.hide_search(ui.ctx(), client);
                if !*git_open {
                    return;
                }
                let actions = git_view.contents_without_header(ui, git);
                result.git.refresh |= actions.refresh;
                result.git.more = actions.more;
                result.git.inspect = actions.inspect;
                result.git.file = actions.file;
            }
        });
    panel_divider(ui, panel.response.rect.left(), grip, true);
    result
}

fn panel_divider(ui: &mut egui::Ui, x: f32, id: egui::Id, visible: bool) {
    let bounds = ui.available_rect_before_wrap();
    let hit = egui::Rect::from_x_y_ranges(x - 3.0..=x + 3.0, bounds.y_range());
    let response = ui.interact(hit, id, egui::Sense::drag());
    let stroke = chrome::resize_stroke(ui, &response);
    if visible {
        ui.painter()
            .vline(x + stroke.width * 0.5, bounds.y_range(), stroke);
    }
}

impl FileView {
    pub fn release_document(&mut self, ctx: &egui::Context) {
        self.tabs.clear();
        self.release_project(ctx);
    }

    pub fn release_project(&mut self, ctx: &egui::Context) {
        // A new session has fresh directory/search caches even for the same project.
        self.root = None;
        self.tree = Default::default();
        self.reveal_pending = None;
        self.reset_search(ctx);
        self.preview.clear(ctx);
        self.tabs.keep_independent_tabs();
        self.path_menu = Default::default();
        self.editors.release_clean(ctx);
    }

    fn tab_readers<'a>(
        &'a mut self,
        client: &'a mut FileClient,
        git: Option<&'a mut GitClient>,
    ) -> (&'a mut tabs::Tabs, tabs::Readers<'a>) {
        (
            &mut self.tabs,
            tabs::Readers {
                client,
                git,
                preview: &mut self.preview,
                editors: &mut self.editors,
                path_menu: &mut self.path_menu,
            },
        )
    }

    pub fn preview_tab(&self) -> bool {
        self.tabs.preview_active()
    }

    /// Same operation as double-clicking the selected document tab.
    pub fn pin_document(&mut self, ctx: &egui::Context, client: &FileClient) -> bool {
        if !self.tabs.document_active() {
            return false;
        }
        self.tabs.pin();
        self.tabs
            .prepare_edit(ctx, client, &mut self.preview, &mut self.editors);
        ctx.request_repaint();
        true
    }

    pub fn can_switch_source(&self, client: &FileClient) -> bool {
        client
            .file
            .as_ref()
            .is_some_and(|state| has_source_switch(state, self.preview_tab()))
    }

    pub fn editing_document(&self, client: &FileClient) -> bool {
        let (Some(root), Some(file)) = (&client.root, &client.file) else {
            return false;
        };
        !self.preview_tab()
            && self
                .editors
                .active(root, &file.path)
                .is_some_and(|editor| editor.unavailable().is_none())
            && (self.preview.controls().0 || !self.can_switch_source(client))
    }

    pub fn open_document(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
        path: &Path,
    ) {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.open(ctx, &mut readers, path);
    }

    pub fn open_diff(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: &mut GitClient,
        source: PatchSource,
        path: &str,
    ) -> bool {
        let (tabs, mut readers) = self.tab_readers(client, Some(git));
        tabs.open_diff(ctx, &mut readers, source, path)
    }

    pub fn close_document(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
        diff: bool,
    ) -> bool {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.close_current(ctx, &mut readers, diff)
    }

    pub fn web_action(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
        cmd: &crate::control::actions::WebAction,
    ) -> crate::control::ApiResult<serde_json::Value> {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.web_action(ctx, &mut readers, cmd)
    }

    pub fn web_shortcuts(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(page) = self.tabs.active_web() {
            page.shortcuts(ctx, input);
        }
    }

    pub fn finish_web(
        &mut self,
        ctx: &egui::Context,
        frame: &impl raw_window_handle::HasWindowHandle,
    ) {
        if let Some(page) = self.tabs.active_web() {
            page.finish(ctx, frame);
        }
    }

    pub fn take_documents(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
    ) -> Option<DocumentTabs> {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.save(ctx, &mut readers)
    }

    pub fn restore_documents(
        &mut self,
        saved: DocumentTabs,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
    ) {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.restore(saved, &mut readers);
    }

    pub fn update_documents(&mut self, client: &mut FileClient, git: Option<&mut GitClient>) {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.update(&mut readers);
    }

    pub fn select_session_tab(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
    ) {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.select_session(ctx, &mut readers);
    }

    pub fn active_terminal(&self) -> Option<u64> {
        self.tabs.active_terminal()
    }

    pub fn terminal_label(&self, id: u64) -> Option<std::borrow::Cow<'_, str>> {
        self.tabs.terminal_label(id)
    }

    pub fn take_terminal_action(&mut self) -> Option<TerminalAction> {
        self.tabs.take_terminal_action()
    }

    pub fn open_terminal(
        &mut self,
        ctx: &egui::Context,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
        id: u64,
        shell: crate::model::Agent,
        directory: PathBuf,
    ) {
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.open_terminal(ctx, &mut readers, id, shell, directory);
    }

    pub fn remove_terminal(
        &mut self,
        id: u64,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
    ) {
        self.tabs.remove_terminal(id);
        self.update_documents(client, git);
    }

    pub fn has_documents(&self) -> bool {
        self.tabs.has_tabs()
    }

    /// Only the selected surface affects terminal visibility and input.
    pub fn document_active(&self) -> bool {
        self.tabs.document_active()
    }

    /// Returns whether an editor, document or pending diff occupies the center pane.
    pub fn document(
        &mut self,
        ui: &mut egui::Ui,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
    ) -> bool {
        self.workspace(ui, client, git, None)
    }

    /// Keep the session pinned while there are additional tabs. With only
    /// the main session, leave the entire area for its terminal.
    pub fn workspace(
        &mut self,
        ui: &mut egui::Ui,
        client: &mut FileClient,
        git: Option<&mut GitClient>,
        session: Option<SessionTab<'_>>,
    ) -> bool {
        browser_result(ui, client);
        self.path_menu
            .cleanup(ui.ctx(), client, &self.tree.expanded);
        let (tabs, mut readers) = self.tab_readers(client, git);
        tabs.update(&mut readers);
        if !tabs.has_tabs() {
            return false;
        }
        tabs.prepare_edit(ui.ctx(), readers.client, readers.preview, readers.editors);
        let preview_tab = tabs.preview_active();
        let tabbed = session.is_some() || tabs.multiple();
        let patch = readers.git.as_deref().and_then(|git| git.patch.as_ref());
        let state = readers.client.file.clone();
        let waiting = state.is_none() && patch.is_none();
        let ctx = ui.ctx().clone();
        let mut switch = state.as_ref().and_then(|state| {
            let data = state.data.as_ref()?;
            readers.preview.prepare(&ctx, &state.path, data);
            has_source_switch(state, preview_tab).then(|| readers.preview.controls().0)
        });
        let action = if tabbed || waiting {
            tabs.show(ui, readers.client, patch, session, readers.editors)
        } else {
            None
        };
        if let Some(page) = tabs.active_web() {
            page.show(ui);
            if let Some(action) = action {
                tabs.apply(&ctx, &mut readers, action);
                ctx.request_repaint();
            }
            return true;
        }
        if !tabs.document_active() {
            if let Some(action) = action {
                tabs.apply(&ctx, &mut readers, action);
                ctx.request_repaint();
            }
            return tabs.document_active();
        }
        // A fade darkens pinned headings and line numbers when the document scrolls.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        if let Some(state) = state {
            let root = readers.client.root.clone();
            let editor = root
                .as_ref()
                .and_then(|root| readers.editors.active(root, &state.path));
            let dirty = root
                .as_ref()
                .is_some_and(|root| readers.editors.unsaved(root, &state.path));
            let editable =
                can_edit(&state) && editor.is_none_or(|editor| editor.unavailable().is_none());
            let saving = editor.is_some_and(edit::Editor::saving);
            let close = !tabbed
                && file_header(
                    ui,
                    &state,
                    readers.client,
                    dirty,
                    saving,
                    editable,
                    switch.as_mut(),
                );
            let source = switch.unwrap_or(true);
            let mut navigation_switch = switch.filter(|_| tabbed);
            if !tabbed && switch.is_some() {
                readers.preview.set_source(source);
            }
            let wrap = if let Some(data) = &state.data {
                readers.preview.handle_wrap_shortcut(ui, data);
                readers.preview.word_wrap(data).unwrap_or(false)
            } else {
                readers.preview.pending_source_wrap(&state.path)
            };
            if let Some(root) = &root
                && let Some(data) = &state.data
                && source
                && !preview_tab
                && can_edit(&state)
            {
                readers.editors.open(&ctx, root, &state.path, data.stamp);
            }
            let editing = !preview_tab
                && source
                && root
                    .as_ref()
                    .and_then(|root| readers.editors.active(root, &state.path))
                    .is_some_and(|editor| editor.unavailable().is_none());
            // Keep path navigation available before an editor exists.
            let preview_source = preview_tab
                && tabbed
                && source
                && editable
                && state.data.as_ref().is_some_and(|d| !d.content.binary);
            // Tab actions refer to the strip as drawn. Never pop an image
            // with Escape first and then apply a click to a stale tab index.
            let link = if close
                || (action.is_none()
                    && !editing
                    && state
                        .data
                        .as_ref()
                        .is_some_and(|data| data.image.is_some() || data.pdf.is_some())
                    && ctx.memory(|memory| memory.top_modal_layer().is_none())
                    && ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    })) {
                tabs.close_current(&ctx, &mut readers, false);
                None
            } else if (editing || preview_source)
                && let Some(root) = &root
            {
                if switch.is_none() && crate::project_media::html_path(&state.path) {
                    document_surface(ui);
                    chrome::document_notice(
                        ui,
                        i18n::tr(
                            &ctx,
                            "此 HTML 文件超出预览限制，已显示源码。",
                            "HTML exceeds preview limits. Showing source.",
                        ),
                    );
                }
                if switch.is_none() && crate::project_media::markdown_path(&state.path) {
                    document_surface(ui);
                    chrome::document_details(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(i18n::tr(&ctx, "源码", "Source"));
                            ui.weak(i18n::tr(
                                &ctx,
                                "内容超出 Markdown 预览限制。",
                                "This content exceeds the Markdown preview limits.",
                            ));
                        });
                    });
                }
                let mut picker = PathPicker::new(readers.client, readers.path_menu);
                if editing {
                    readers.editors.show(
                        ui,
                        (root, &state.path),
                        wrap,
                        tabbed || switch.is_some(),
                        navigation_switch.as_mut(),
                        &mut picker,
                    );
                } else if let Some(data) = &state.data {
                    document_surface(ui);
                    edit::preview_navigation(
                        ui,
                        root,
                        &state.path,
                        navigation_switch.as_mut(),
                        &mut picker,
                    );
                    ui.style_mut().override_font_id = Some(font(ui));
                    readers.preview.show_source(ui, data);
                }
                picker
                    .selected
                    .map(|path| crate::project_preview::DocumentLink { path, anchor: None })
            } else {
                document_surface(ui);
                ui.style_mut().override_font_id = Some(font(ui));
                if let Some(data) = &state.data {
                    readers.preview.show_contents(
                        ui,
                        readers.client,
                        data,
                        &state.path,
                        navigation_switch.as_mut(),
                        |ui| {
                            if !source
                                && dirty
                                && let Some(root) = &root
                            {
                                readers.editors.preview_status(ui, root, &state.path);
                            }
                        },
                    )
                } else {
                    file_placeholder(ui, readers.client, readers.preview, &state);
                    None
                }
            };
            if let Some(next) = navigation_switch
                && next != source
            {
                readers.preview.set_source(next);
            }
            if let Some(link) = link {
                tabs.open(&ctx, &mut readers, &link.path);
                // Switching tabs clears the old preview and restores the target's bookmark.
                // Apply an explicit destination only after that transition.
                if let Some(anchor) = link.anchor
                    && (crate::project_media::markdown_path(&link.path)
                        || crate::project_media::html_path(&link.path))
                {
                    readers.preview.jump_to_anchor(anchor);
                    ctx.request_repaint();
                }
            }
        } else if let Some(git) = readers.git.as_deref_mut().filter(|g| g.patch.is_some()) {
            if tabbed {
                let mut picker = PathPicker::new(readers.client, readers.path_menu);
                crate::git_ui::diff::show_workspace(ui, git, Some(&mut picker));
                if let Some(path) = picker.selected {
                    tabs.open(&ctx, &mut readers, &path);
                }
            } else if crate::git_ui::diff::show_current(ui, git) {
                tabs.close_current(&ctx, &mut readers, true);
            }
        } else {
            document_surface(ui);
            crate::git_ui::diff::loading(ui);
        }
        if let Some(action) = action {
            tabs.apply(&ctx, &mut readers, action);
            ctx.request_repaint();
        }
        if let (Some(root), Some(file)) = (&readers.client.root, &readers.client.file)
            && readers.editors.finish_close(&ctx, root, &file.path)
        {
            tabs.close_current(&ctx, &mut readers, false);
        }
        true
    }
}

fn has_source_switch(state: &crate::project_files::FileState, preview: bool) -> bool {
    state.data.as_ref().is_some_and(|data| {
        data.html.is_some()
            || data.json.is_some()
            || data.markdown.is_some()
            || (!preview
                && data.image.is_some()
                && crate::project_files::edit::is_svg(&state.path)
                && can_edit(state))
    })
}

fn can_edit(state: &crate::project_files::FileState) -> bool {
    !state.loading
        && state.data.as_ref().is_some_and(|data| {
            data.page.total_bytes <= crate::project_files::edit::MAX_EDIT_BYTES as u64
                && data.page.cursor.offset == 0
                && data.page.next.is_none()
                && (!data.content.binary || crate::project_files::edit::is_svg(&state.path))
        })
}

fn file_placeholder(
    ui: &mut egui::Ui,
    client: &mut FileClient,
    preview: &mut crate::project_preview::View,
    state: &crate::project_files::FileState,
) {
    let locale = i18n::locale(ui.ctx());
    if state.loading {
        chrome::document_placeholder(
            ui,
            locale.text("正在读取文件…", "Reading file…"),
            chrome::SECONDARY,
            None,
        );
    } else {
        preview.clear(ui.ctx());
        if let Some(error) = &state.error
            && chrome::document_placeholder(
                ui,
                error_message(error, locale),
                chrome::WAITING,
                Some(locale.text("重新加载", "Reload")),
            )
            .clicked()
        {
            client.reload_file();
        }
    }
}

fn file_header(
    ui: &mut egui::Ui,
    state: &crate::project_files::FileState,
    client: &FileClient,
    dirty: bool,
    saving: bool,
    editable: bool,
    switch: Option<&mut bool>,
) -> bool {
    let font = font(ui);
    let close;
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), chrome::CONTROL),
        egui::Sense::hover(),
    );
    ui.spacing_mut().item_spacing.y = spacing;
    ui.painter().rect_filled(row, 0, chrome::DOCUMENT_BG);
    {
        let mut header = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("project-document-header")
                .max_rect(row)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut header;
        let (icon, _) =
            ui.allocate_exact_size(egui::Vec2::splat(chrome::CONTROL), egui::Sense::hover());
        close = document_close(
            ui,
            icon,
            egui::Id::new("project-document-close"),
            dirty,
            saving,
            true,
        );
        if let Some(source) = switch {
            let (rect, _) =
                ui.allocate_exact_size(egui::Vec2::splat(chrome::TOOL_SIZE), egui::Sense::hover());
            chrome::preview_action(ui, rect, source);
        }
        if state.loading {
            ui.label("…");
        } else if !editable {
            ui.weak(i18n::tr(ui.ctx(), "只读", "Read only"));
        }
        let width = ui.available_width().max(0.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, chrome::CONTROL),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(chrome::DOCUMENT_INSET as f32);
                file_icons::icon(&state.path.to_string_lossy(), false).show(ui, font.size);
                let path = state.path.to_string_lossy().replace('\\', "/");
                let absolute = client
                    .root
                    .as_deref()
                    .map_or_else(|| state.path.clone(), |dir| dir.join(&state.path));
                let response = crate::ui_text::document_path(ui, &path, font).on_hover_ui(|ui| {
                    crate::ui_text::multiline_label(ui, &absolute.to_string_lossy());
                });
                crate::dialogs::context_menu(&response, |ui| {
                    path_menu(ui, client, &state.path, true)
                });
            },
        );
    }
    close
}

fn document_close(
    ui: &mut egui::Ui,
    hit: egui::Rect,
    id: egui::Id,
    dirty: bool,
    saving: bool,
    show_close: bool,
) -> bool {
    let locale = i18n::locale(ui.ctx());
    if saving {
        let status = locale.text("正在保存…", "Saving…");
        let spinner = egui::Rect::from_center_size(hit.center(), egui::Vec2::splat(13.0));
        egui::Spinner::new().paint_at(ui, spinner);
        ui.interact(hit, id, egui::Sense::hover())
            .on_hover_text(status);
        return false;
    }
    let label = if dirty {
        locale.text("未保存 · 关闭标签页", "Unsaved changes · Close tab")
    } else {
        locale.text("关闭标签页", "Close tab")
    };
    let response = ui
        .interact(hit, id, egui::Sense::click())
        .on_hover_text(label);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let fill = chrome::tool_fill(&response);
    let hovered = fill != Color32::TRANSPARENT;
    if hovered {
        // Keep the full-height hit target, but draw a compact square around ×.
        let button = egui::Rect::from_center_size(hit.center(), egui::Vec2::splat(20.0));
        ui.painter().rect_filled(button, chrome::TOOL_RADIUS, fill);
    }
    paint_close_indicator(ui, hit, dirty, show_close, hovered);
    response.clicked()
}

fn paint_close_indicator(
    ui: &egui::Ui,
    hit: egui::Rect,
    dirty: bool,
    show_close: bool,
    hovered: bool,
) {
    if dirty && !hovered {
        ui.painter().circle_filled(hit.center(), 3.4, chrome::TEXT);
    } else if show_close || hovered {
        chrome::paint_action(
            ui.painter(),
            egui::Rect::from_center_size(hit.center(), egui::Vec2::splat(18.0)),
            chrome::ActionIcon::Close,
            if hovered {
                Color32::WHITE
            } else {
                chrome::TEXT
            },
        );
    }
}

fn browser_result(ui: &mut egui::Ui, client: &mut FileClient) {
    match &client.browser {
        Some(Ok(url)) => {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            client.browser = None;
        }
        Some(Err(error)) => {
            let locale = i18n::locale(ui.ctx());
            let modal =
                egui::Modal::new(egui::Id::new("browser-open-error")).show(ui.ctx(), |ui| {
                    ui.label(locale.text(
                        "无法在默认浏览器中打开文件",
                        "Cannot open file in default browser",
                    ));
                    ui.weak(error_message(error, locale));
                    if ui.button(locale.text("关闭", "Close")).clicked() {
                        ui.close();
                    }
                });
            if modal.should_close() {
                client.browser = None;
            }
        }
        None => {}
    }
}
fn path_menu(ui: &mut egui::Ui, client: &FileClient, path: &Path, file: bool) {
    let root = client.root.as_deref();
    let locale = i18n::locale(ui.ctx());
    if ui
        .button(locale.text("复制相对路径", "Copy relative path"))
        .clicked()
    {
        ui.ctx()
            .copy_text(path.to_string_lossy().replace('\\', "/"));
        ui.close();
    }
    if let Some(root) = root
        && ui
            .button(locale.text("复制完整路径", "Copy full path"))
            .clicked()
    {
        ui.ctx()
            .copy_text(root.join(path).to_string_lossy().into_owned());
        ui.close();
    }
    if file && root.is_some() && crate::project_media::html_path(path) {
        ui.separator();
        if ui
            .button(locale.text("在默认浏览器中打开", "Open in default browser"))
            .clicked()
        {
            client.open_in_browser(path);
            ui.close();
        }
    }
}
