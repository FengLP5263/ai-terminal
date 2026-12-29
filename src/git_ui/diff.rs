//! Virtualized inline and side-by-side Git diffs.
use super::{chrome, display_text, header_font, i18n};
use crate::{
    git::{GitClient, PatchKind, PatchResult},
    model::GitDiffLayout,
};
use egui::{Color32, FontId, Id, RichText, text::CCursor};
use std::sync::{Arc, Weak};

pub(crate) mod document;
mod selection;
mod split;

pub fn apply_layout(ctx: &egui::Context, layout: GitDiffLayout) {
    ctx.data_mut(|data| data.insert_temp(Id::new("git-diff-layout"), layout));
}

const ADD_BG: Color32 = Color32::from_rgb(36, 55, 41);
const REMOVE_BG: Color32 = Color32::from_rgb(51, 25, 32);

fn row_fill(kind: PatchKind) -> Option<Color32> {
    match kind {
        PatchKind::Added => Some(ADD_BG),
        PatchKind::Deleted => Some(REMOVE_BG),
        _ => None,
    }
}

#[derive(Clone, Default)]
struct Review {
    patch: Weak<crate::git::FilePatch>,
    inline: Selection,
    split: Option<split::Split>,
}
pub(crate) use selection::Selection;

/// Returns true when the user closes the file and returns to the live terminal.
pub fn show(ui: &mut egui::Ui, result: &PatchResult) -> bool {
    let close = header(ui, result, true);
    review(ui, result, None, None);
    close
}

fn header(ui: &mut egui::Ui, result: &PatchResult, read_only: bool) -> bool {
    let locale = i18n::locale(ui.ctx());
    let font = header_font(ui);
    ui.style_mut().override_font_id = Some(font.clone());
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
                .id_salt("git-diff-header")
                .max_rect(row)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let ui = &mut header;
        close = chrome::icon_button(
            ui,
            Id::new("git-diff-close"),
            chrome::ActionIcon::Close,
            locale.text("返回终端", "Return to terminal"),
        )
        .clicked();
        if read_only {
            ui.colored_label(chrome::SECONDARY, locale.text("只读", "Read only"));
        }
        let (mut short, description) = match &result.source {
            crate::git::PatchSource::Commit(id) => {
                (id.chars().take(7).collect::<String>(), id.clone())
            }
            crate::git::PatchSource::WorkingTree => (
                locale.text("本地更改", "Local changes").into(),
                locale
                    .text(
                        "当前文件相对 HEAD 的净变化（包含已暂存与未暂存）",
                        "Current file against HEAD (staged and unstaged changes combined)",
                    )
                    .into(),
            ),
        };
        if result.loading {
            short.push_str(" …");
        }
        ui.colored_label(chrome::COMPLETED, short)
            .on_hover_text(description);
        let width = ui.available_width().max(0.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, chrome::CONTROL),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(chrome::DOCUMENT_INSET as f32);
                crate::file_icons::icon(
                    &result.path,
                    result.data.as_ref().is_some_and(|p| p.binary),
                )
                .show(ui, font.size);
                crate::ui_text::document_path(ui, &display_text(&result.path, 2000), font)
                    .on_hover_ui(|ui| {
                        crate::ui_text::multiline_label(ui, &result.path);
                        show_metadata(ui, result);
                    });
            },
        );
    }
    close
}

fn first_parent_label(locale: i18n::Locale) -> &'static str {
    locale.text("相对第一父提交", "Against first parent")
}

pub(crate) fn show_metadata(ui: &mut egui::Ui, result: &PatchResult) {
    let locale = i18n::locale(ui.ctx());
    if let Some(patch) = &result.data {
        if !patch.binary {
            ui.weak(locale.text("UTF-8 · 按提交原文显示", "UTF-8 · Original committed text"));
        }
        if patch.first_parent {
            ui.weak(first_parent_label(locale));
        }
        for line in patch
            .lines
            .iter()
            .filter(|line| line.kind == PatchKind::Note)
            .take(6)
        {
            ui.weak(display_text(&line.text, 300));
        }
    }
}

pub fn show_current(ui: &mut egui::Ui, git: &mut GitClient) -> bool {
    show_workspace(ui, git, None)
}

pub(crate) fn show_workspace(
    ui: &mut egui::Ui,
    git: &mut GitClient,
    picker: Option<&mut crate::project_ui::PathPicker<'_>>,
) -> bool {
    let Some(result) = git.patch.clone() else {
        return false;
    };
    let close = picker.is_none()
        && header(
            ui,
            &result,
            result.data.as_ref().is_none_or(|p| p.changes.is_none()),
        );
    review(ui, &result, picker, Some(git));
    close
}

pub(crate) fn loading(ui: &mut egui::Ui) {
    let locale = i18n::locale(ui.ctx());
    chrome::document_placeholder(
        ui,
        locale.text("正在读取文件差异…", "Reading file diff…"),
        chrome::SECONDARY,
        None,
    );
}

fn review(
    ui: &mut egui::Ui,
    result: &PatchResult,
    picker: Option<&mut crate::project_ui::PathPicker<'_>>,
    git: Option<&mut GitClient>,
) {
    let breadcrumbs = picker.is_some();
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0, chrome::DOCUMENT_BG);
    let locale = i18n::locale(ui.ctx());
    ui.style_mut().override_font_id = Some(header_font(ui));
    let layout = ui
        .data(|data| data.get_temp::<GitDiffLayout>(Id::new("git-diff-layout")))
        .unwrap_or_default();
    let side_by_side = layout == GitDiffLayout::SideBySide && ui.available_width() >= 520.0;
    let text_diff = result
        .data
        .as_ref()
        .is_some_and(|patch| !patch.binary && !patch.presentation.rows.is_empty());
    let first_parent = result.data.as_ref().is_some_and(|patch| patch.first_parent);
    if breadcrumbs || first_parent {
        chrome::document_navigation(ui, "git-diff-navigation", chrome::NAV_HEIGHT, |bar| {
            let width = bar.available_width().max(0.0);
            bar.allocate_ui_with_layout(
                egui::vec2(width, bar.max_rect().height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if let Some(picker) = picker {
                        let path = display_text(&result.path, result.path.len());
                        let limit = ui.available_width()
                            * if first_parent && width >= 240.0 {
                                0.64
                            } else {
                                1.0
                            };
                        picker.show(
                            ui,
                            std::path::Path::new(&result.path),
                            &path,
                            result.data.as_ref().is_some_and(|patch| patch.binary),
                            limit,
                            |ui| {
                                crate::ui_text::multiline_label(ui, &result.path);
                                show_metadata(ui, result);
                            },
                        );
                    }
                    if first_parent && (!breadcrumbs || width >= 240.0) {
                        if breadcrumbs {
                            ui.weak("·");
                        }
                        ui.add(
                            egui::Label::new(RichText::new(first_parent_label(locale)).weak())
                                .truncate(),
                        );
                    }
                },
            );
        });
    }
    if let Some(status) = git.as_ref().and_then(|g| g.block_result.as_ref())
        && status.path == result.path
        && result.source == crate::git::PatchSource::WorkingTree
    {
        if let Some(error) = &status.error {
            chrome::document_details(ui, |ui| {
                ui.colored_label(
                    chrome::FAILED,
                    locale.text(
                        "未应用更改，请刷新后重试。",
                        "Could not apply this block. Refresh and try again.",
                    ),
                )
            })
            .on_hover_text(error);
        } else if status.pending {
            chrome::document_details(ui, |ui| {
                ui.weak(locale.text("正在应用更改…", "Applying changes…"))
            });
        }
    }
    if let Some(error) = &result.error {
        let message = if matches!(error, crate::git::GitError::InvalidUtf8) {
            locale.text(
                "文件内容不是有效 UTF-8，无法准确显示。",
                "File content is not valid UTF-8 and cannot be displayed accurately.",
            )
        } else {
            locale.text("无法读取文件差异", "Could not read file diff")
        };
        if !text_diff {
            chrome::document_placeholder(ui, message, chrome::WAITING, None)
                .on_hover_text(format!("{error:?}"));
            return;
        }
        chrome::document_details(ui, |ui| ui.colored_label(chrome::WAITING, message))
            .on_hover_text(format!("{error:?}"));
    } else if result.loading && result.data.is_none() {
        loading(ui);
        return;
    }
    if let Some(patch) = &result.data {
        if patch.binary {
            chrome::document_placeholder(
                ui,
                locale.text(
                    "二进制文件已更改，无法显示文本差异。",
                    "Binary file changed; text diff is unavailable.",
                ),
                chrome::SECONDARY,
                None,
            );
            return;
        }
        if patch.partial {
            chrome::document_notice(ui, locale.text(
                "显示上限：20,000 行、每行 4,000 个字符；超出部分已省略。",
                "Display limits: 20,000 lines and 4,000 characters per line; excess content is omitted.",
            ));
        }
        if patch.presentation.rows.is_empty() {
            chrome::document_placeholder(
                ui,
                locale.text("文件内容为空。", "File is empty."),
                chrome::SECONDARY,
                None,
            );
            return;
        }
        let state_id = ui.make_persistent_id("git-diff-text-selection");
        let document = Arc::downgrade(patch);
        let mut state = ui.data_mut(|data| {
            data.remove_temp::<Review>(state_id)
                .filter(|previous| previous.patch.ptr_eq(&document))
                .unwrap_or(Review {
                    patch: document,
                    inline: Selection::default(),
                    split: None,
                })
        });
        let key = ("git-file-diff", &result.source, &result.path);
        if side_by_side && text_diff {
            let ratio = ui.make_persistent_id("git-diff-divider-ratio");
            ui.push_id(key, |ui| {
                state
                    .split
                    .get_or_insert_with(|| split::Split::new(patch))
                    .show(ui, patch, ratio, git);
            });
        } else {
            body(ui, patch, key, false, &mut state.inline);
        }
        ui.data_mut(|data| data.insert_temp(state_id, state));
    }
}

/// Shared source rendering for diffs and ordinary project documents; only visible rows are laid out.
pub(crate) fn body(
    ui: &mut egui::Ui,
    patch: &crate::git::FilePatch,
    salt: impl std::hash::Hash + std::fmt::Debug,
    single_numbers: bool,
    selection: &mut Selection,
) {
    let font = crate::appearance::code_font();
    let row_height = crate::appearance::code_line_height();
    let inset = crate::ui_text::code_text_inset(ui.ctx());
    let char_width = ui
        .painter()
        .layout_no_wrap("0".into(), font.clone(), chrome::TEXT)
        .size()
        .x;
    let (number_right, gutter) = if single_numbers {
        let last_line = patch.lines.last().and_then(|line| line.new).unwrap_or(1) as usize;
        crate::project_ui::source_gutter(last_line, char_width)
    } else {
        (0.0, char_width * 13.0)
    };
    let width = (gutter + patch.max_columns as f32 * char_width + 20.0).max(ui.available_width());
    let selection_id = ui.make_persistent_id(("source-selection", &salt));
    ui.push_id(("diff-source-body", &salt), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let left = ui.available_rect_before_wrap().left();
        let code_left = left + gutter;
        chrome::scroll_rows(
            ui,
            egui::ScrollArea::both()
                .id_salt(&salt)
                .auto_shrink([false, false]),
            row_height,
            patch.presentation.rows.len(),
            |ui, rows| {
                if !rows.is_empty() {
                    let first = ui.max_rect().min;
                    let response = ui
                        .interact(
                            egui::Rect::from_min_max(
                                egui::pos2(code_left, first.y),
                                egui::pos2(first.x + width, ui.max_rect().bottom()),
                            ),
                            selection_id,
                            egui::Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Text);
                    let locate = |pointer: egui::Pos2| {
                        let index = rows.start
                            + (((pointer.y - first.y) / row_height).floor() as usize)
                                .min(rows.len() - 1);
                        let row = &patch.presentation.rows[index];
                        let line = &patch.lines[row.source];
                        let origin =
                            first + egui::vec2(gutter, (index - rows.start) as f32 * row_height);
                        let column = line_galley(ui, &font, line, row)
                            .cursor_from_pos(pointer - origin)
                            .index
                            .0;
                        (index, column)
                    };
                    selection.update(&response, selection::Rows::Inline(patch), locate);
                }
                for index in rows {
                    let row = &patch.presentation.rows[index];
                    let line = &patch.lines[row.source];
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, row_height), egui::Sense::hover());
                    let (color, marker) = match line.kind {
                        PatchKind::Added => (chrome::COMPLETED, "+"),
                        PatchKind::Deleted => (chrome::FAILED, "−"),
                        _ => (chrome::TEXT, ""),
                    };
                    if let Some(fill) = row_fill(line.kind) {
                        let code =
                            egui::Rect::from_min_max(egui::pos2(code_left, rect.top()), rect.max);
                        ui.painter().rect_filled(code, 0.0, fill);
                    }
                    let numbers = if single_numbers {
                        line.new.map(|n| n.to_string()).unwrap_or_default()
                    } else {
                        format!(
                            "{:>5} {:>5}",
                            line.old.map(|n| n.to_string()).unwrap_or_default(),
                            line.new.map(|n| n.to_string()).unwrap_or_default()
                        )
                    };
                    let origin = egui::pos2(left, rect.top());
                    ui.painter().text(
                        origin + egui::vec2(number_right, inset),
                        if single_numbers {
                            egui::Align2::RIGHT_TOP
                        } else {
                            egui::Align2::LEFT_TOP
                        },
                        numbers,
                        font.clone(),
                        chrome::CODE_GUTTER,
                    );
                    if !marker.is_empty() {
                        ui.painter().text(
                            origin + egui::vec2(char_width * 11.5, inset),
                            egui::Align2::LEFT_TOP,
                            marker,
                            font.clone(),
                            color,
                        );
                    }
                    let text_origin = rect.left_top() + egui::vec2(gutter, 0.0);
                    let clip = ui.clip_rect();
                    ui.set_clip_rect(clip.with_min_x(code_left));
                    paint_code(
                        ui,
                        patch,
                        index,
                        &font,
                        text_origin,
                        selection.columns(index, &line.text),
                        None,
                    );
                    ui.set_clip_rect(clip);
                }
            },
        );
    });
}

fn paint_code(
    ui: &egui::Ui,
    patch: &crate::git::FilePatch,
    index: usize,
    font: &FontId,
    origin: egui::Pos2,
    selection: Option<(usize, usize, bool)>,
    difference: Option<std::ops::Range<usize>>,
) {
    let row = &patch.presentation.rows[index];
    let line = &patch.lines[row.source];
    let height = crate::appearance::code_line_height();
    let advance = ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '));
    for column in (0..row.indent).step_by(patch.presentation.indent_width.max(1)) {
        let x = origin.x + column as f32 * advance;
        ui.painter().vline(
            x,
            egui::Rangef::new(origin.y, origin.y + height),
            egui::Stroke::new(1.0 / ui.pixels_per_point(), chrome::CODE_GUIDE),
        );
    }
    let galley = line_galley(ui, font, line, row);
    let at = |column| origin.x + galley.pos_from_cursor(CCursor::new(column)).left();
    let paint_span = |start, end, extra, color| {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(at(start), origin.y),
                egui::pos2(at(end) + extra, origin.y + height),
            ),
            0.0,
            color,
        );
    };
    if let Some(span) = difference.filter(|range| !range.is_empty()) {
        let fill = if line.kind == PatchKind::Added {
            Color32::from_rgb(52, 82, 59)
        } else {
            Color32::from_rgb(84, 37, 48)
        };
        paint_span(span.start, span.end, 0.0, fill);
    }
    if let Some((start, end, continues)) = selection {
        paint_span(
            start,
            end,
            if continues { advance * 0.5 } else { 0.0 },
            chrome::CODE_SELECTION,
        );
    }
    ui.painter()
        .galley(origin, galley.clone(), chrome::CODE_TEXT);
    crate::ui_text::paint_emoji(ui.painter(), origin, &galley, font.size, chrome::CODE_TEXT);
}

fn line_galley(
    ui: &egui::Ui,
    font: &FontId,
    line: &crate::git::PatchLine,
    row: &crate::git::syntax::Row,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    append_styled_line(&mut job, font, &line.text, &row.tokens);
    crate::ui_text::layout_code(ui.ctx(), job)
}

pub(crate) fn append_styled_line(
    job: &mut egui::text::LayoutJob,
    font: &FontId,
    line: &str,
    tokens: &[crate::git::syntax::Token],
) {
    let mut start = 0;
    let mut append = |text, color, italics| {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                italics,
                ..Default::default()
            },
        );
    };
    for token in tokens {
        let end = (token.end as usize).min(line.len());
        if let Some(text) = line.get(start..end) {
            append(
                text,
                Color32::from_rgb(token.color[0], token.color[1], token.color[2]),
                token.italics,
            );
            start = end;
        }
    }
    if start < line.len() || line.is_empty() {
        append(&line[start..], chrome::CODE_TEXT, false);
    }
}
