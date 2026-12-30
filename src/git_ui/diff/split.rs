use super::{Selection, chrome, line_galley, selection::Rows};
use crate::{
    appearance,
    git::{BlockAction, Changes, FilePatch, GitClient, PatchKind},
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
    blocks: Vec<Range<usize>>,
    hovered: Option<usize>,
    confirm: Option<usize>,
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
            if patch.changes.is_some() && pair[0] != pair[1] {
                if let Some(run) = result.blocks.last_mut()
                    && run.end == index
                {
                    run.end += 1;
                } else {
                    result.blocks.push(index..index + 1);
                }
            }
            for (column, cell) in pair.iter().enumerate() {
                if cell.is_some() {
                    result.occupied[column].push(index);
                }
            }
        }
        result
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        patch: &FilePatch,
        ratio_id: egui::Id,
        git: Option<&mut GitClient>,
    ) {
        let (bounds, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let grip_id = ui.make_persistent_id("split-diff-divider");
        let tools = if git.is_some() && patch.changes.is_some() {
            TOOL_WIDTH
        } else {
            0.0
        };
        let width = bounds.width() - RULE - tools;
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
                left = clamp(pointer.x - self.grab_offset - bounds.left() - tools - RULE * 0.5);
                ui.data_mut(|data| data.insert_temp(ratio_id, left / width));
            }
        }

        let edge = bounds.left() + left + tools;
        let panes = [
            bounds.with_max_x(edge - tools),
            bounds.with_min_x(edge + RULE),
        ];
        if tools > 0.0 {
            let strip = bounds.with_min_x(edge - tools).with_max_x(edge);
            ui.painter().rect_filled(strip, 0, Color32::from_gray(25));
        }
        let font = appearance::code_font();
        for (side, rect) in panes.into_iter().enumerate() {
            let mut pane = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("split-diff-pane", side))
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            pane.set_clip_rect(ui.clip_rect().intersect(rect));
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
        if let (Some(git), Some(changes)) = (git, &patch.changes)
            && !git.loading
            && !git
                .patch
                .as_ref()
                .is_some_and(|p| p.loading || p.error.is_some())
            && !git.block_result.as_ref().is_some_and(|op| op.pending)
        {
            self.controls(ui, git, changes, bounds, edge - TOOL_WIDTH * 0.5);
        }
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
                        placeholder(ui, rect.with_min_x(code_left), visual);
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

const TOOL_WIDTH: f32 = 32.0;
const BUTTON_HEIGHT: f32 = 18.0;
const BUTTON_WIDTH: f32 = 20.0;

fn placeholder(ui: &Ui, rect: Rect, row: usize) {
    let visible = rect.intersect(ui.clip_rect());
    if !visible.is_positive() {
        return;
    }
    let painter = ui.painter().with_clip_rect(visible);
    let pitch = 8.0;
    let mut x = rect.left() - (row as f32 * rect.height()).rem_euclid(pitch);
    while x < visible.right() + rect.height() {
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x - rect.height(), rect.bottom())],
            egui::Stroke::new(1.0, Color32::from_white_alpha(17)),
        );
        x += pitch;
    }
}

fn block_button(ui: &mut Ui, rect: Rect, id: egui::Id, action: Option<BlockAction>) -> bool {
    let locale = crate::i18n::locale(ui.ctx());
    let label = match action {
        Some(BlockAction::Restore) => {
            locale.text("将此块还原为原版…", "Restore this block from the original…")
        }
        Some(BlockAction::Stage) => locale.text("暂存此块", "Stage this block"),
        Some(BlockAction::Unstage) => locale.text("取消暂存此块", "Unstage this block"),
        None => locale.text(
            "此块与暂存内容重叠，无法单独暂存",
            "This block overlaps a staged edit",
        ),
    };
    let enabled = action.is_some();
    let r = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let p = ui.painter();
    if enabled && (r.hovered() || r.has_focus() || r.is_pointer_button_down_on()) {
        let (top, bottom) = if action == Some(BlockAction::Restore) {
            (4, 0)
        } else {
            (0, 4)
        };
        let corners = egui::CornerRadius {
            nw: top,
            ne: top,
            sw: bottom,
            se: bottom,
        };
        let shade = if r.is_pointer_button_down_on() {
            77
        } else {
            60
        };
        p.rect_filled(rect, corners, Color32::from_gray(shade));
    }
    let c = rect.center();
    let stroke = egui::Stroke::new(
        1.5,
        if enabled {
            Color32::WHITE
        } else {
            Color32::GRAY
        },
    );
    let half = if action == Some(BlockAction::Restore) {
        5.0
    } else {
        6.0
    };
    p.line_segment([c - vec2(half, 0.), c + vec2(half, 0.)], stroke);
    match action {
        Some(BlockAction::Restore) => {
            for h in [-4.5, 4.5] {
                p.line_segment([c + vec2(0.5, h), c + vec2(5., 0.)], stroke);
            }
        }
        Some(BlockAction::Unstage) => {}
        _ => {
            p.line_segment([c - vec2(0., 6.), c + vec2(0., 6.)], stroke);
        }
    }
    r.on_hover_text(label).clicked() && enabled
}

impl Split {
    fn controls(
        &mut self,
        ui: &mut Ui,
        git: &mut GitClient,
        changes: &Changes,
        area: Rect,
        x: f32,
    ) {
        let h = appearance::code_line_height();
        if area.height() < BUTTON_HEIGHT * 2.0 || self.blocks.len() != changes.blocks.len() {
            return;
        }
        let buttons = |range: &Range<usize>, scroll: f32| {
            let top = (area.top() + h * range.start as f32 - scroll).max(area.top());
            let bottom = (area.top() + h * range.end as f32 - scroll).min(area.bottom());
            let y = ((top + bottom) * 0.5)
                .clamp(area.top() + BUTTON_HEIGHT, area.bottom() - BUTTON_HEIGHT);
            Rect::from_center_size(pos2(x, y), vec2(BUTTON_WIDTH, BUTTON_HEIGHT * 2.0))
        };
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| area.contains(*p));
        self.hovered = pointer.and_then(|p| {
            if let Some(i) = self.hovered
                && buttons(&self.blocks[i], self.scroll_y).contains(p)
                && self.blocks[i].end as f32 * h > self.scroll_y
                && (self.blocks[i].start as f32 * h) < self.scroll_y + area.height()
            {
                return Some(i);
            }
            let row = ((p.y - area.top() + self.scroll_y) / h).floor() as usize;
            let i = self.blocks.partition_point(|r| r.end <= row);
            self.blocks.get(i).filter(|r| r.contains(&row)).map(|_| i)
        });
        let mut request = None;
        if let Some(i) = self.hovered {
            let rect = buttons(&self.blocks[i], self.scroll_y);
            ui.painter().rect_filled(rect, 4, Color32::from_gray(42));
            let block = &changes.blocks[i];
            let id = ui.make_persistent_id(("diff-block", &changes.revision, block.id));
            if block_button(
                ui,
                rect.with_max_y(rect.center().y),
                id.with(0),
                Some(BlockAction::Restore),
            ) {
                self.confirm = Some(i);
            }
            if block_button(
                ui,
                rect.with_min_y(rect.center().y),
                id.with(1),
                block.index_action,
            ) && let Some(action) = block.index_action
            {
                request = Some((block.id, action));
            }
        }
        if let Some(i) = self.confirm {
            let block = &changes.blocks[i];
            let ctx = ui.ctx();
            let locale = crate::i18n::locale(ctx);
            let mut open = true;
            let title = locale.text("还原此块？", "Restore this block?");
            let message = if changes.new_file {
                locale.text(
                    "将删除工作区中的新增文件。暂存区保持不变。",
                    "This deletes the new working file. The index stays unchanged.",
                )
            } else {
                locale.text(
                    "将用左侧原文替换工作区中的这一块。暂存区保持不变。",
                    "Replace this working-tree block with the original text on the left. The index stays unchanged.",
                )
            };
            let confirm = crate::dialogs::window(
                ui.id().with("restore-block"),
                title,
                &mut open,
                crate::dialogs::content_width(ctx),
            )
            .modal()
            .show(ctx, |ui| {
                if let Some(p) = &git.patch {
                    crate::ui_text::multiline_label(ui, &p.path);
                }
                ui.label(message);
                ui.add_space(crate::dialogs::GAP);
                crate::dialogs::actions(
                    ui,
                    [
                        (
                            crate::dialogs::ActionLabel::Normal(locale.text("取消", "Cancel")),
                            false,
                        ),
                        (
                            crate::dialogs::ActionLabel::Danger(locale.text("还原", "Restore")),
                            true,
                        ),
                    ],
                )
            })
            .and_then(|r| r.inner.flatten());
            if !open || confirm.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.confirm = None;
                if confirm == Some(true) {
                    request = Some((block.id, BlockAction::Restore));
                }
            }
        }
        if let Some((id, action)) = request
            && git
                .change_block(ui.ctx(), &changes.revision, id, action)
                .is_err()
        {
            git.refresh();
        }
    }
}
