//! Virtualized document rows. Selection always uses original character positions,
//! even when a display row wraps or a JSON subtree is hidden.
use super::{Selection, append_styled_line, chrome, selection};
use crate::{
    git::FilePatch,
    project_ui::{self, FOLD_GUTTER},
};
use egui::{Galley, Pos2, Rect, Ui, pos2, vec2};
use std::collections::{BTreeMap, BTreeSet};

// Keep just the leading visible character of each view in a tab bookmark.
// The row offsets and galleys are specific to the current width and DPI.
#[derive(Clone, Copy)]
pub(crate) struct Anchor {
    row: usize,
    character: usize,
    inset: f32,
}

#[derive(Default)]
pub(crate) struct Layout {
    pub positions: [Option<Anchor>; 2], // original and formatted
    width: f32,
    scale: f32,
    heights: Vec<usize>,
    starts: Vec<usize>,
}

impl Layout {
    pub fn reset_measurements(&mut self) {
        *self = Self {
            positions: self.positions,
            ..Default::default()
        };
    }

    pub fn invalidate_folds(&mut self) {
        self.starts.clear();
    }

    fn rebuild(
        &mut self,
        patch: &FilePatch,
        folds: &BTreeMap<usize, usize>,
        collapsed: &BTreeSet<usize>,
    ) {
        self.starts.clear();
        let mut hidden_until = 0;
        let mut top = 0;
        let mut visible = true;
        for (row, height) in patch.presentation.rows.iter().zip(&self.heights) {
            self.starts.push(top);
            if let Some(number) = patch.lines[row.source].new {
                let number = number as usize;
                visible = number >= hidden_until;
                if visible
                    && collapsed.contains(&number)
                    && let Some(close) = folds.get(&number)
                {
                    hidden_until = *close;
                }
            }
            if visible {
                top += height;
            }
        }
        self.starts.push(top);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        patch: &FilePatch,
        view: u64,
        wrap: bool,
        selection: &mut Selection,
        json: Option<(&BTreeMap<usize, usize>, &BTreeSet<usize>)>,
    ) -> Option<usize> {
        let font = crate::appearance::code_font();
        let height = crate::appearance::code_line_height();
        let inset = crate::ui_text::code_text_inset(ui.ctx());
        let advance = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let last = patch
            .lines
            .iter()
            .rev()
            .find_map(|line| line.new)
            .unwrap_or(1);
        let (number_x, gutter) = project_ui::source_gutter(last as usize, advance);
        let left = ui.available_rect_before_wrap().left();
        let salt = ("project-document", view, json.is_some());
        let id = ui.make_persistent_id(("source-selection", salt));
        let mut toggle = None;
        chrome::scroll_viewport(
            ui,
            egui::ScrollArea::new([!wrap, true])
                .id_salt(salt)
                .animated(false)
                .auto_shrink([false, false]),
            |ui, viewport| {
                let width = if wrap {
                    (viewport.width() - gutter - advance).max(1.0)
                } else {
                    f32::INFINITY
                };
                let count = patch.presentation.rows.len();
                if self.width != width
                    || self.scale != ui.pixels_per_point()
                    || self.heights.len() != count
                {
                    self.width = width;
                    self.scale = ui.pixels_per_point();
                    self.heights = vec![1; count];
                    self.starts.clear();
                }
                let empty = (BTreeMap::new(), BTreeSet::new());
                let (folds, collapsed) = json.unwrap_or((&empty.0, &empty.1));
                let mode = usize::from(json.is_some());
                let anchor = if self.starts.is_empty() {
                    self.rebuild(patch, folds, collapsed);
                    self.positions[mode].filter(|pos| pos.row < count)
                } else {
                    None
                };
                let mut origin = ui.max_rect().min;
                let first = if let Some(pos) = anchor {
                    if self.starts[pos.row] == self.starts[pos.row + 1] {
                        // A parent was folded while its child was at the top.
                        self.starts[..pos.row]
                            .partition_point(|&v| v < self.starts[pos.row])
                            .saturating_sub(1)
                    } else {
                        pos.row
                    }
                } else {
                    self.starts
                        .partition_point(|&r| r as f32 * height <= viewport.top())
                        .saturating_sub(1)
                };
                let mut scroll_y = viewport.top();
                let mut top = self.starts[first] as f32 * height;
                let mut changed = false;
                let mut visible = Vec::new();
                // Only measure visible segments. Cache their heights, never a whole document of glyph meshes.
                for i in first..count {
                    if i != first && top >= scroll_y + viewport.height() {
                        break;
                    }
                    if self.starts[i] == self.starts[i + 1] {
                        continue;
                    }
                    let row = &patch.presentation.rows[i];
                    let line = &patch.lines[row.source];
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = width;
                    append_styled_line(&mut job, &font, &line.text, &row.tokens);
                    let galley = crate::ui_text::layout_code(ui.ctx(), job);
                    let rows = galley.rows.len().max(1);
                    if i == first {
                        if let Some(pos) = anchor {
                            let offset = if i == pos.row {
                                let mut end = 0;
                                let fragment = galley
                                    .rows
                                    .iter()
                                    .position(|row| {
                                        end += row.char_count_excluding_newline().0;
                                        pos.character < end
                                    })
                                    .unwrap_or(rows - 1);
                                fragment as f32 * height + pos.inset
                            } else {
                                0.0
                            };
                            scroll_y = top + offset;
                            // Apply immediately to painting and to egui's saved scroll state.
                            let delta = viewport.top() - scroll_y;
                            origin.y += delta;
                            ui.scroll_with_delta(vec2(0.0, delta));
                        }
                        let offset = (scroll_y - top).max(0.0);
                        let fragment = ((offset / height).floor() as usize).min(rows - 1);
                        let character = galley
                            .rows
                            .iter()
                            .take(fragment)
                            .map(|row| row.char_count_excluding_newline().0)
                            .sum();
                        self.positions[mode] = Some(Anchor {
                            row: i,
                            character,
                            inset: offset % height,
                        });
                    }
                    changed |= self.heights[i] != rows;
                    self.heights[i] = rows;
                    visible.push((i, origin + vec2(gutter, top), galley));
                    top += rows as f32 * height;
                }
                if changed {
                    self.rebuild(patch, folds, collapsed);
                    ui.ctx().request_repaint();
                }
                let total = self.starts[count] as f32 * height;
                let content_width = if wrap {
                    viewport.width()
                } else {
                    viewport
                        .width()
                        .max(gutter + patch.max_columns as f32 * advance + 20.0)
                };
                ui.set_min_size(vec2(content_width, total));
                let clip = ui.clip_rect().with_min_x(left + gutter);
                let painter = ui.painter().with_clip_rect(clip);
                if !visible.is_empty() {
                    let response = ui
                        .interact(
                            clip.intersect(Rect::from_min_size(origin, vec2(content_width, total))),
                            id,
                            egui::Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Text);
                    selection.update(&response, selection::Rows::Inline(patch), |pointer| {
                        let index = visible
                            .partition_point(|(_, pos, _)| pos.y <= pointer.y)
                            .saturating_sub(1);
                        let (i, pos, galley) = &visible[index];
                        (*i, galley.cursor_from_pos(pointer - *pos).index.0)
                    });
                }
                for (index, pos, galley) in visible {
                    let row = &patch.presentation.rows[index];
                    let line = &patch.lines[row.source];
                    if let Some(number) = line.new {
                        ui.painter().text(
                            pos2(left + number_x, pos.y + inset),
                            egui::Align2::RIGHT_TOP,
                            number.to_string(),
                            font.clone(),
                            chrome::CODE_GUTTER,
                        );
                        let n = number as usize;
                        if folds.contains_key(&n) {
                            let hit = Rect::from_min_size(
                                pos2(left + number_x + 4.0, pos.y),
                                vec2(FOLD_GUTTER, height),
                            );
                            let folded = collapsed.contains(&n);
                            if project_ui::fold_button(
                                ui,
                                hit,
                                egui::Id::new(("json-fold", n)),
                                true,
                                folded,
                                true,
                                font.size,
                            )
                            .clicked()
                            {
                                toggle = Some(n);
                            }
                            if folded && let Some(last) = galley.rows.last() {
                                painter.text(
                                    pos + vec2(last.rect().right() + 5.0, last.pos.y + inset),
                                    egui::Align2::LEFT_TOP,
                                    "…",
                                    font.clone(),
                                    chrome::SECONDARY,
                                );
                            }
                        }
                    }
                    for column in (0..row.indent).step_by(patch.presentation.indent_width.max(1)) {
                        painter.vline(
                            pos.x + column as f32 * advance,
                            pos.y..=pos.y + height,
                            egui::Stroke::new(1.0 / ui.pixels_per_point(), chrome::CODE_GUIDE),
                        );
                    }
                    if let Some(range) = selection.columns(index, &line.text) {
                        paint_selection(&painter, pos, &galley, range, advance);
                    }
                    painter.galley(pos, galley.clone(), chrome::CODE_TEXT);
                    crate::ui_text::paint_emoji(
                        &painter,
                        pos,
                        &galley,
                        font.size,
                        chrome::CODE_TEXT,
                    );
                }
            },
        );
        toggle
    }
}

fn paint_selection(
    painter: &egui::Painter,
    origin: Pos2,
    galley: &Galley,
    (start, end, more): (usize, usize, bool),
    advance: f32,
) {
    let mut offset = 0;
    for row in &galley.rows {
        let next = offset + row.char_count_excluding_newline().0;
        let x = |column: usize| {
            origin.x
                + row.pos.x
                + row.x_offset(egui::text::CharIndex(column.saturating_sub(offset)))
        };
        let extra = if more && next == end {
            advance * 0.5
        } else {
            0.0
        };
        if start <= next && end >= offset {
            painter.rect_filled(
                Rect::from_x_y_ranges(
                    x(start)..=x(end) + extra,
                    (origin.y + row.pos.y)..=(origin.y + row.pos.y + row.size.y),
                ),
                0.0,
                chrome::CODE_SELECTION,
            );
        }
        offset = next;
    }
}
