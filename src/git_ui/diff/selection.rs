use crate::{git::FilePatch, i18n};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Response};

type Point = (usize, usize);

#[derive(Clone, Default)]
pub(crate) struct Selection {
    anchor: Point,
    end: Point,
}

impl Selection {
    pub(super) fn update(
        &mut self,
        response: &Response,
        patch: &FilePatch,
        locate: impl Fn(Pos2) -> Point,
    ) {
        let ctx = &response.ctx;
        let primary = PointerButton::Primary;
        let pressed = response.is_pointer_button_down_on()
            && ctx.input(|input| input.pointer.button_pressed(primary));
        if (pressed || response.clicked_by(primary))
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.anchor = locate(pointer);
            self.end = self.anchor;
            response.request_focus();
        }
        if (response.dragged_by(primary) || response.drag_stopped_by(primary))
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.end = locate(pointer);
        }

        let page_end = || {
            let row = patch.presentation.rows.len() - 1;
            (
                row,
                patch.lines[patch.presentation.rows[row].source]
                    .text
                    .chars()
                    .count(),
            )
        };
        if response.has_focus() {
            let (select_all, copy) = ctx.input_mut(|input| {
                let select_all = input.consume_key(Modifiers::COMMAND, Key::A);
                let copy_key = input.consume_key(Modifiers::COMMAND, Key::C);
                let mut copy = copy_key;
                input.events.retain(|event| {
                    if matches!(event, Event::Copy) {
                        copy = true;
                        false
                    } else {
                        true
                    }
                });
                (select_all, copy)
            });
            if select_all {
                self.anchor = (0, 0);
                self.end = page_end();
            }
            if copy && self.anchor != self.end {
                ctx.copy_text(source_text(
                    patch,
                    self.anchor.min(self.end),
                    self.anchor.max(self.end),
                ));
            }
        }
        response.context_menu(|ui| {
            if ui
                .add_enabled(
                    self.anchor != self.end,
                    egui::Button::new(i18n::tr(ctx, "复制所选文字", "Copy selected text")),
                )
                .clicked()
            {
                ctx.copy_text(source_text(
                    patch,
                    self.anchor.min(self.end),
                    self.anchor.max(self.end),
                ));
                ui.close();
            }
            if ui
                .button(i18n::tr(ctx, "复制当前页", "Copy current page"))
                .clicked()
            {
                ctx.copy_text(source_text(patch, (0, 0), page_end()));
                ui.close();
            }
        });
    }

    pub(super) fn columns(&self, row: usize, text: &str) -> Option<(usize, usize, bool)> {
        let start = self.anchor.min(self.end);
        let end = self.anchor.max(self.end);
        if start == end || !(start.0..=end.0).contains(&row) {
            return None;
        }
        let length = text.chars().count();
        let first = if row == start.0 {
            start.1.min(length)
        } else {
            0
        };
        let last = if row == end.0 {
            end.1.min(length)
        } else {
            length
        };
        Some((first, last, row < end.0))
    }
}

fn source_text(patch: &FilePatch, start: Point, end: Point) -> String {
    let mut text = String::new();
    for index in start.0..=end.0 {
        let line = &patch.lines[patch.presentation.rows[index].source];
        // Only project-file continuation rows have neither a new nor an old number.
        if index > start.0 && (line.new.is_some() || line.old.is_some()) {
            text.push('\n');
        }
        let from = if index == start.0 {
            char_byte(&line.text, start.1)
        } else {
            0
        };
        let to = if index == end.0 {
            char_byte(&line.text, end.1)
        } else {
            line.text.len()
        };
        text.push_str(&line.text[from..to]);
    }
    text
}

fn char_byte(text: &str, column: usize) -> usize {
    text.char_indices()
        .nth(column)
        .map_or(text.len(), |(byte, _)| byte)
}
