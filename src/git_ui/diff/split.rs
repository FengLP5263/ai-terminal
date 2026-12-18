use super::{Selection, chrome, line_galley, selection::Rows};
use crate::{
    appearance,
    git::{FilePatch, PatchKind},
};
use egui::{Align2, Color32, FontId, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use std::ops::Range;

// Keep the resting rule thin, with a wider hit target like the editor sash.
const RULE: f32 = 1.0;
const GRIP: f32 = 4.0;
const MIN_PANE: f32 = 100.0;

#[derive(Clone, Default)]
pub(super) struct Split {
    pairs: Vec<[Option<usize>; 2]>,
    occupied: [Vec<usize>; 2],
    selections: [Selection; 2],
    scroll_y: f32,
    grab_offset: f32,
}

impl Split {
    pub(super) fn new(patch: &FilePatch) -> Self {
        let mut result = Self::default();
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for (index, row) in patch.presentation.rows.iter().enumerate() {
            match patch.lines[row.source].kind {
                PatchKind::Deleted => removed.push(index),
                PatchKind::Added => added.push(index),
                PatchKind::Context => {
                    pair_changes(patch, &mut result.pairs, &mut removed, &mut added);
                    result.pairs.push([Some(index), Some(index)]);
                }
                PatchKind::Hunk | PatchKind::Note => {}
            }
        }
        pair_changes(patch, &mut result.pairs, &mut removed, &mut added);
        for (index, pair) in result.pairs.iter().enumerate() {
            for (column, cell) in pair.iter().enumerate() {
                if cell.is_some() {
                    result.occupied[column].push(index);
                }
            }
        }
        result
    }

    pub(super) fn show(&mut self, ui: &mut Ui, patch: &FilePatch, ratio_id: egui::Id) {
        let (bounds, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let grip_id = ui.make_persistent_id("split-diff-divider");
        let width = bounds.width() - RULE;
        let minimum = MIN_PANE.min(width * 0.5);
        let clamp = |left: f32| left.clamp(minimum, width - minimum);
        let mut left = clamp(width * ui.data(|data| data.get_temp::<f32>(ratio_id).unwrap_or(0.5)));

        // Read the current input before laying out either pane. Re-register on top
        // of the scroll areas afterwards, so a drag cannot also select text.
        if let Some(response) = ui.read_response(grip_id) {
            let primary = egui::PointerButton::Primary;
            if response.double_clicked() {
                left = width * 0.5;
                ui.data_mut(|data| data.remove::<f32>(ratio_id));
            } else if (response.dragged_by(primary) || response.drag_stopped_by(primary))
                && let Some(pointer) = response.interact_pointer_pos()
            {
                if response.drag_started() {
                    self.grab_offset = ui
                        .input(|input| input.pointer.press_origin())
                        .map_or(0.0, |start| start.x - response.rect.center().x);
                }
                left = clamp(pointer.x - self.grab_offset - bounds.left() - RULE * 0.5);
                ui.data_mut(|data| data.insert_temp(ratio_id, left / width));
            }
        }

        let edge = bounds.left() + left;
        let panes = [bounds.with_max_x(edge), bounds.with_min_x(edge + RULE)];
        let font = appearance::code_font();
        for (side, rect) in panes.into_iter().enumerate() {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("split-diff-pane", side))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            pane.set_clip_rect(ui.clip_rect().intersect(rect));
            let locale = crate::i18n::locale(ui.ctx());
            let label = if side == 0 {
                locale.text("原版", "Original")
            } else {
                locale.text("修改后", "Modified")
            };
            pane.add_space(3.0);
            pane.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(label)
                        .size(12.0)
                        .color(chrome::SECONDARY),
                );
            });
            pane.add_space(3.0);
            let view = Pane {
                patch,
                split: &self.pairs,
                occupied: &self.occupied[side],
                side,
                font: &font,
            };
            let y = view.show(&mut pane, &mut self.selections[side], self.scroll_y);
            if (self.scroll_y - y).abs() > 0.1 {
                self.scroll_y = y;
                ui.ctx().request_repaint();
            }
        }

        let x = edge + RULE * 0.5;
        let grip = Rect::from_center_size(pos2(x, bounds.center().y), vec2(GRIP, bounds.height()));
        let response = ui.interact(grip, grip_id, Sense::click_and_drag());
        let stroke = chrome::resize_stroke(ui, &response);
        ui.painter().vline(x, bounds.y_range(), stroke);
    }
}

fn pair_changes(
    patch: &FilePatch,
    pairs: &mut Vec<[Option<usize>; 2]>,
    removed: &mut Vec<usize>,
    added: &mut Vec<usize>,
) {
    // Score only short replacement runs. Pure additions/deletions and large
    // replacements use positional pairing, keeping first render work bounded.
    if removed.is_empty() || added.is_empty() || removed.len() * added.len() > 4096 {
        pairs.extend(
            (0..removed.len().max(added.len()))
                .map(|i| [removed.get(i).copied(), added.get(i).copied()]),
        );
    } else {
        let line = |index: usize| {
            patch.lines[patch.presentation.rows[index].source]
                .text
                .trim_start()
        };
        let columns = added.len() + 1;
        let cell = |old, new| old * columns + new;
        let mut scores = vec![0; (removed.len() + 1) * columns];
        let mut matched = vec![false; scores.len()];
        for (old, &old_index) in removed.iter().enumerate().rev() {
            for (new, &new_index) in added.iter().enumerate().rev() {
                let prefix = line(old_index)
                    .bytes()
                    .zip(line(new_index).bytes())
                    .take(48)
                    .take_while(|(a, b)| a == b)
                    .count();
                let pair = 1 + prefix + scores[cell(old + 1, new + 1)];
                let skip = scores[cell(old + 1, new)].max(scores[cell(old, new + 1)]);
                scores[cell(old, new)] = pair.max(skip);
                matched[cell(old, new)] = pair >= skip;
            }
        }
        let (mut old, mut new) = (0, 0);
        while let (Some(&old_index), Some(&new_index)) = (removed.get(old), added.get(new)) {
            if matched[cell(old, new)] {
                pairs.push([Some(old_index), Some(new_index)]);
                old += 1;
                new += 1;
            } else if scores[cell(old + 1, new)] >= scores[cell(old, new + 1)] {
                pairs.push([Some(old_index), None]);
                old += 1;
            } else {
                pairs.push([None, Some(new_index)]);
                new += 1;
            }
        }
        pairs.extend(removed[old..].iter().map(|&index| [Some(index), None]));
        pairs.extend(added[new..].iter().map(|&index| [None, Some(index)]));
    }
    removed.clear();
    added.clear();
}

struct Pane<'a> {
    patch: &'a FilePatch,
    split: &'a [[Option<usize>; 2]],
    occupied: &'a [usize],
    side: usize,
    font: &'a FontId,
}

impl Pane<'_> {
    fn show(&self, ui: &mut Ui, selection: &mut Selection, scroll_y: f32) -> f32 {
        let rows = Rows::Pane(self.patch, self.split, self.side);
        let row_height = appearance::code_line_height();
        let inset = crate::ui_text::code_text_inset(ui.ctx());
        let digit = ui.fonts_mut(|fonts| fonts.glyph_width(self.font, '0'));
        let gutter = 16.0 + digit * 5.0;
        let content_width =
            (gutter + self.patch.max_columns as f32 * digit + 14.0).max(ui.available_width());
        let id = ui.make_persistent_id(("split-diff-selection", self.side));
        ui.spacing_mut().item_spacing.y = 0.0;
        let code_left = ui.available_rect_before_wrap().left() + gutter;
        chrome::scroll_rows(
            ui,
            ScrollArea::both()
                .id_salt(("split-diff", self.side))
                .vertical_scroll_offset(scroll_y)
                .auto_shrink([false, false]),
            row_height,
            self.split.len(),
            |ui, visible| {
                let first = ui.max_rect().min;
                let origin = first + vec2(gutter, 0.0);
                let focus = if !self.occupied.is_empty() && !visible.is_empty() {
                    let response = ui
                        .interact(
                            Rect::from_min_max(
                                pos2(code_left, first.y),
                                pos2(
                                    first.x + content_width,
                                    ui.clip_rect().bottom().max(first.y),
                                ),
                            ),
                            id,
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Text);
                    selection.update(&response, rows, |point| {
                        let slot = visible.start
                            + (((point.y - first.y) / row_height).floor() as usize)
                                .min(visible.len() - 1);
                        let next = self.occupied.partition_point(|&row| row < slot);
                        let row = rows.index(slot).map_or_else(
                            || {
                                self.occupied
                                    .get(next)
                                    .copied()
                                    .unwrap_or_else(|| *self.occupied.last().unwrap())
                            },
                            |_| slot,
                        );
                        let source = &self.patch.presentation.rows[rows.index(row).unwrap()];
                        let line = &self.patch.lines[source.source];
                        let col = line_galley(ui, self.font, line, source)
                            .cursor_from_pos(vec2(point.x - origin.x, row_height / 2.0))
                            .index
                            .0;
                        (row, col)
                    });
                    response.has_focus()
                } else {
                    false
                };
                for visual in visible {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(content_width, row_height), Sense::hover());
                    let Some(index) = rows.index(visual) else {
                        ui.painter()
                            .rect_filled(rect, 0.0, Color32::from_rgb(34, 34, 32));
                        continue;
                    };
                    let source = &self.patch.presentation.rows[index];
                    let line = &self.patch.lines[source.source];
                    let (number, marker) = if self.side == 0 {
                        (line.old, (line.kind == PatchKind::Deleted).then_some("−"))
                    } else {
                        (line.new, (line.kind == PatchKind::Added).then_some("+"))
                    };
                    let origin = rect.left_top() + vec2(gutter, 0.0);
                    if let Some(color) = super::row_fill(line.kind) {
                        let code = Rect::from_min_max(pos2(code_left, rect.top()), rect.max);
                        ui.painter().rect_filled(code, 0.0, color);
                    }
                    if let Some(number) = number {
                        ui.painter().text(
                            pos2(code_left - 15.0, rect.top() + inset),
                            Align2::RIGHT_TOP,
                            number,
                            self.font.clone(),
                            chrome::CODE_GUTTER,
                        );
                    }
                    if let Some(marker) = marker {
                        let color = if self.side == 0 {
                            chrome::FAILED
                        } else {
                            chrome::COMPLETED
                        };
                        ui.painter().text(
                            pos2(code_left - 7.0, rect.top() + inset),
                            Align2::CENTER_TOP,
                            marker,
                            self.font.clone(),
                            color,
                        );
                    }
                    let other = self.split[visual][1 - self.side];
                    let emphasis = other.filter(|&other| other != index).map(|other| {
                        changed_span(
                            &line.text,
                            &self.patch.lines[self.patch.presentation.rows[other].source].text,
                        )
                    });
                    let selected = focus
                        .then(|| selection.columns(visual, &line.text))
                        .flatten();
                    let clip = ui.clip_rect();
                    ui.set_clip_rect(clip.with_min_x(code_left));
                    super::paint_code(ui, self.patch, index, self.font, origin, selected, emphasis);
                    ui.set_clip_rect(clip);
                }
            },
        )
        .state
        .offset
        .y
    }
}

fn changed_span(this: &str, other: &str) -> Range<usize> {
    let prefix = this
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let a = this.chars().count();
    let b = other.chars().count();
    let suffix = this
        .chars()
        .rev()
        .zip(other.chars().rev())
        .take(a.min(b) - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    prefix..a - suffix
}
