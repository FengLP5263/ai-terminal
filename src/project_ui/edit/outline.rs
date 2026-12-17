use super::{SourceRows, SourceStyle, fold::Fold};
use crate::{chrome, i18n, ui_text};
use egui::{
    Align, Align2, Color32, FontId, Layout, Rect, Sense, Stroke, Ui, Vec2, pos2,
    text_edit::TextEditOutput,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::{ops::Range, path::Path};

const SECTION_SEPARATOR: &str = "  ›  ";

struct Heading {
    level: u8,
    line: usize,
    end: usize,
    last_header_line: usize,
    source: Range<usize>,
    parent: Option<usize>,
    title: String,
}

impl Heading {
    fn label(&self) -> String {
        format!("{} {}", "#".repeat(self.level as usize), self.title)
    }
}

pub(super) struct Outline {
    headings: Vec<Heading>,
}

pub(super) struct PinViewport<'a> {
    pub bounds: Rect,
    pub number_x: f32,
    pub enabled: bool,
    pub style: &'a SourceStyle,
}

impl Outline {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
        let end = starts.len() - usize::from(text.ends_with('\n'));
        let mut headings: Vec<Heading> = Vec::new();
        let mut parents: Vec<usize> = Vec::with_capacity(6);
        let mut in_heading = false;
        for (event, range) in Parser::new(text).into_offset_iter() {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    let line = starts.partition_point(|start| *start <= range.start) - 1;
                    let level = level as u8;
                    while let Some(&parent) = parents.last() {
                        if headings[parent].level < level {
                            break;
                        }
                        headings[parent].end = line;
                        parents.pop();
                    }
                    let parent = parents.last().copied();
                    parents.push(headings.len());
                    in_heading = true;
                    headings.push(Heading {
                        level,
                        line,
                        end,
                        last_header_line: starts.partition_point(|start| *start < range.end) - 1,
                        source: starts[line]..starts.get(line + 1).copied().unwrap_or(text.len()),
                        parent,
                        title: String::new(),
                    });
                }
                Event::End(TagEnd::Heading(_)) => {
                    in_heading = false;
                    let heading = headings.last_mut().unwrap();
                    heading.title = heading
                        .title
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                }
                Event::Text(text) | Event::Code(text) if in_heading => {
                    headings.last_mut().unwrap().title.push_str(&text);
                }
                Event::SoftBreak | Event::HardBreak if in_heading => {
                    headings.last_mut().unwrap().title.push(' ');
                }
                _ => {}
            }
        }
        Self { headings }
    }

    pub fn folds(&self) -> Vec<Fold> {
        self.headings
            .iter()
            .filter(|heading| heading.end > heading.last_header_line + 1)
            .map(|heading| Fold {
                header: heading.line,
                close: heading.end,
            })
            .collect()
    }

    pub fn section_at(&self, line: usize) -> Option<usize> {
        self.headings
            .partition_point(|heading| heading.line <= line)
            .checked_sub(1)
    }

    fn ancestors(&self, section: usize) -> impl Iterator<Item = &Heading> {
        std::iter::successors(self.headings.get(section), |heading| {
            heading.parent.and_then(|parent| self.headings.get(parent))
        })
    }

    fn section_labels(&self, section: usize) -> Vec<String> {
        let mut trail: Vec<_> = self.ancestors(section).map(Heading::label).collect();
        trail.reverse();
        trail
    }

    fn pin_limit(height: f32) -> usize {
        ((height / (crate::appearance::code_line_height() * 4.0)) as usize).min(3)
    }

    pub(super) fn jump_inset(&self, line: usize, height: f32, row_height: f32) -> f32 {
        let Some(section) = self.section_at(line) else {
            return 0.0;
        };
        let ancestors = self
            .ancestors(section)
            .skip(1)
            .take(Self::pin_limit(height))
            .count();
        row_height * ancestors as f32
    }

    pub(super) fn pin_headings(
        &self,
        ui: &Ui,
        edit: &TextEditOutput,
        rows: &SourceRows,
        section: Option<usize>,
        font: &FontId,
        view: PinViewport<'_>,
    ) -> (Option<usize>, f32) {
        let Some(section) = section else {
            return (None, view.bounds.top());
        };
        let inset = ui_text::code_text_inset(ui.ctx());
        let max_rows = Self::pin_limit(view.bounds.height());
        let painter = ui.painter().with_clip_rect(view.bounds);
        let origin = edit.galley_pos;
        let mut y = view.bounds.top();
        let mut jump = None;
        let headings: Vec<_> = self.ancestors(section).collect();
        for heading in headings.into_iter().rev().take(max_rows) {
            let Some(row) = rows
                .start(heading.line)
                .and_then(|index| edit.galley.rows.get(index))
            else {
                continue;
            };
            if row.size.y <= 0.0 || origin.y + row.pos.y >= y - 0.5 {
                continue;
            }
            // Match Code-OSS's range-based push-off using native row positions.
            // https://github.com/microsoft/vscode/blob/main/src/vs/editor/contrib/stickyScroll/browser/stickyScrollController.ts
            let end = rows
                .start(heading.end)
                .and_then(|index| edit.galley.rows.get(index))
                .map_or(edit.galley.rect.bottom(), |row| row.pos.y)
                + origin.y;
            if end <= y {
                continue;
            }
            let height = row.size.y;
            let bottom = (y + height).min(end);
            let top = bottom - height;
            let rect = Rect::from_min_max(
                pos2(view.bounds.left(), y),
                pos2(view.bounds.right(), bottom),
            );
            let painter = painter.with_clip_rect(rect);
            let hit = ui.interact(
                rect,
                edit.response.id.with(("pinned-heading", heading.line)),
                if view.enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            painter.rect_filled(
                rect,
                0,
                if hit.hovered() {
                    chrome::HOVER
                } else {
                    Color32::from_gray(31)
                },
            );
            painter.text(
                pos2(view.number_x, top + inset),
                Align2::RIGHT_TOP,
                (heading.line + 1).to_string(),
                font.clone(),
                chrome::SECONDARY,
            );
            let start = pos2(origin.x, top);
            let text = view.style.text[heading.source.clone()].trim_end_matches('\n');
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = (rect.right() - start.x - 8.0).max(1.0);
            job.wrap.max_rows = 1;
            view.style.append_line(&mut job, font, heading.line, text);
            let galley = ui_text::layout_code(ui.ctx(), job);
            painter.galley(start, galley.clone(), chrome::TEXT);
            ui_text::paint_emoji(&painter, start, &galley, font.size, chrome::TEXT);
            hit.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, view.enabled, text)
            });
            if hit.clicked() {
                jump = Some(heading.line);
                ui.ctx().request_repaint();
            }
            y = bottom;
        }
        if y > view.bounds.top() {
            painter.hline(
                view.bounds.x_range(),
                y,
                Stroke::new(1.0 / ui.pixels_per_point(), chrome::BORDER),
            );
        }
        (jump, y)
    }
}

fn chapter_button(ui: &mut Ui, name: &str, selected: bool) -> egui::Response {
    let width = ui.available_width().max(0.0);
    let galley = ui_text::layout_font_rows(
        ui.ctx(),
        name,
        FontId::proportional(13.0),
        chrome::TEXT,
        (width - 8.0).max(1.0),
        1,
    );
    let size = Vec2::new(width, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, name)
    });
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
    if response.hovered() || response.has_focus() || selected {
        painter.rect_filled(
            rect,
            3,
            if selected {
                chrome::CODE_SELECTION
            } else {
                chrome::HOVER
            },
        );
    }
    let pos = rect.left_center() + egui::vec2(4.0, -galley.size().y * 0.5);
    painter.galley(pos, galley.clone(), chrome::TEXT);
    ui_text::paint_emoji(&painter, pos, &galley, 13.0, chrome::TEXT);
    response
}

pub(super) fn menu_open(ui: &Ui) -> bool {
    egui::Popup::is_id_open(ui.ctx(), ui.make_persistent_id("source-chapters"))
}

pub(super) fn navigation(
    ui: &mut Ui,
    location: Option<(&Path, &Path)>,
    outline: Option<&Outline>,
    section: Option<usize>,
    ready: bool,
) -> Option<usize> {
    let heading_list = outline.filter(|outline| !outline.headings.is_empty());
    if location.is_none() && heading_list.is_none() {
        return None;
    }
    let locale = i18n::locale(ui.ctx());
    let mut target = None;
    let menu_id = ui.make_persistent_id("source-chapters");
    chrome::document_navigation(ui, "source-navigation", chrome::NAV_HEIGHT, |bar| {
        let height = bar.max_rect().height();
        let content_width = bar.available_width().max(0.0);
        bar.allocate_ui_with_layout(
            Vec2::new(content_width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if let Some((root, path)) = location {
                    let width =
                        ui.available_width() * if heading_list.is_some() { 0.5 } else { 1.0 };
                    chrome::file_breadcrumbs(ui, &path.to_string_lossy(), false, width)
                        .interact(Sense::click())
                        .on_hover_ui(|ui| {
                            ui_text::multiline_label(ui, &root.join(path).to_string_lossy());
                        })
                        .context_menu(|ui| super::super::copy_path_menu(ui, Some(root), path));
                    if heading_list.is_some() {
                        chrome::breadcrumb_separator(ui);
                    }
                }
                if let Some(outline) = heading_list {
                    let labels = section
                        .map(|index| outline.section_labels(index))
                        .unwrap_or_else(|| vec![locale.text("章节", "Sections").to_owned()]);
                    let name = labels.join(SECTION_SEPARATOR);
                    let tooltip = locale.text("跳到 Markdown 章节", "Go to Markdown section");
                    let button = ui
                        .add_enabled(ready, |ui: &mut Ui| {
                            chrome::heading_breadcrumbs(ui, &labels)
                        })
                        .on_hover_ui(|ui| {
                            ui_text::multiline_label(ui, &format!("{tooltip}\n{name}"));
                        });
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, ready, &name)
                    });
                    egui::Popup::menu(&button)
                        .id(menu_id)
                        .frame(crate::dialogs::popup_frame(ui.style()))
                        .show(|ui| {
                            let width = (button.rect.width() + 100.0).clamp(200.0, 380.0);
                            ui.set_width(
                                width.min((ui.ctx().content_rect().width() - 24.0).max(1.0)),
                            );
                            let height =
                                280.0_f32.min((ui.ctx().content_rect().height() - 48.0).max(26.0));
                            let mut scroll = egui::ScrollArea::vertical().max_height(height);
                            if button.clicked() {
                                let step = 26.0 + ui.spacing().item_spacing.y;
                                let offset =
                                    (section.unwrap_or(0) as f32 + 0.5) * step - height / 2.0;
                                scroll = scroll.vertical_scroll_offset(offset.max(0.0));
                            }
                            scroll.show_rows(ui, 26.0, outline.headings.len(), |ui, range| {
                                for index in range {
                                    let heading = &outline.headings[index];
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(ui.available_width(), 26.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add_space((heading.level as f32 - 1.0) * 10.0);
                                            if chapter_button(
                                                ui,
                                                &heading.label(),
                                                section == Some(index),
                                            )
                                            .clicked()
                                            {
                                                target = Some(heading.line);
                                                ui.close();
                                            }
                                        },
                                    );
                                }
                            });
                        });
                }
            },
        );
    });
    target
}
