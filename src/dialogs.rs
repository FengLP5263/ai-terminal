//! Shared sizing and interaction for compact application dialogs.
use crate::{chrome, i18n, ui_text};

const TITLE_SIZE: f32 = 16.0;
pub const BODY_SIZE: f32 = 14.0;
pub const SMALL_SIZE: f32 = 12.0;
pub const FIELD_HEIGHT: f32 = chrome::CONTROL;
pub const GAP: f32 = 6.0;
const ACTION_WIDTH: f32 = 88.0;
const HEADER_HEIGHT: f32 = 40.0;
const BODY_MARGIN: egui::Margin = egui::Margin::symmetric(16, 8);
const WINDOW_FILL: egui::Color32 = egui::Color32::from_gray(24);
const HEADER_FILL: egui::Color32 = egui::Color32::from_gray(43);
const WINDOW_BORDER: egui::Color32 = egui::Color32::from_gray(52);

pub fn content_width(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().width() - 68.0).clamp(200.0, 360.0)
}

pub fn popup_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style)
        .corner_radius(chrome::PANEL_RADIUS)
        .fill(WINDOW_FILL)
        .stroke(egui::Stroke::new(1.0, WINDOW_BORDER))
}

pub(crate) fn preview_canvas_size(ctx: &egui::Context) -> egui::Vec2 {
    (ctx.content_rect().size()
        - egui::Vec2::splat(66.0)
        - BODY_MARGIN.sum()
        - egui::vec2(0.0, HEADER_HEIGHT))
    .max(egui::Vec2::splat(1.0))
}

#[must_use]
pub struct Window<'a> {
    id: egui::Id,
    title: &'a str,
    open: &'a mut bool,
    width: f32,
    modal: bool,
}

pub fn window<'a>(id: egui::Id, title: &'a str, open: &'a mut bool, width: f32) -> Window<'a> {
    Window {
        id,
        title,
        open,
        width,
        modal: false,
    }
}

impl Window<'_> {
    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    pub fn show<R>(
        self,
        ctx: &egui::Context,
        content: impl FnOnce(&mut egui::Ui) -> R,
    ) -> Option<egui::InnerResponse<Option<R>>> {
        let Self {
            id,
            title,
            open,
            width,
            modal,
        } = self;
        let inner_width = width + BODY_MARGIN.sum().x;
        let outer_width = inner_width + 2.0;
        let order = if modal {
            egui::Order::Foreground
        } else {
            egui::Order::Middle
        };
        if modal {
            ctx.memory_mut(|memory| memory.set_modal_layer(egui::LayerId::new(order, id)));
        }
        let mut closed = false;
        let result = egui::Window::new(title)
            .id(id)
            .order(order)
            .open(open)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(popup_frame(&ctx.global_style()).inner_margin(0))
            .auto_sized()
            .default_width(outer_width)
            .min_width(outer_width)
            .max_width(outer_width)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                closed = header(ui, id, title, inner_width);
                let max_body = (ctx.content_rect().height() - HEADER_HEIGHT - 34.0).max(40.0);
                chrome::scroll(
                    ui,
                    egui::ScrollArea::vertical()
                        .max_height(max_body)
                        .content_margin(BODY_MARGIN),
                    |ui| {
                        body(ui);
                        ui.set_width(width);
                        content(ui)
                    },
                )
                .inner
            });
        *open &= !closed;
        result
    }
}

fn header(ui: &mut egui::Ui, id: egui::Id, title: &str, width: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, HEADER_HEIGHT), egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius {
            nw: chrome::PANEL_RADIUS,
            ne: chrome::PANEL_RADIUS,
            ..Default::default()
        },
        HEADER_FILL,
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, WINDOW_BORDER),
    );
    let mut title_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(42.0, 0.0)))
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::TopDown,
            )),
    );
    title_ui.add(egui::Label::new(egui::RichText::new(title).size(TITLE_SIZE).strong()).truncate());
    let close = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 24.0, rect.center().y),
        egui::Vec2::splat(28.0),
    );
    let label = i18n::tr(ui.ctx(), "关闭", "Close");
    chrome::icon_at(
        ui,
        close,
        id.with("close"),
        chrome::ActionIcon::Close,
        label,
    )
    .clicked()
}

/// Scope the workbench form style to a dialog, keeping terminal typography intact.
pub fn body(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.override_font_id = None;
    for (role, size) in [
        (egui::TextStyle::Body, BODY_SIZE),
        (egui::TextStyle::Button, BODY_SIZE),
        (egui::TextStyle::Small, SMALL_SIZE),
        (egui::TextStyle::Heading, TITLE_SIZE),
    ] {
        style
            .text_styles
            .insert(role, egui::FontId::proportional(size));
    }
    style.spacing.item_spacing = egui::vec2(GAP, GAP);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size.y = FIELD_HEIGHT;
    style.visuals.override_text_color = Some(crate::chrome::TEXT);
    style.visuals.weak_text_color = Some(egui::Color32::from_gray(178));
    for (widget, fill) in [
        (&mut style.visuals.widgets.inactive, 40),
        (&mut style.visuals.widgets.hovered, 48),
        (&mut style.visuals.widgets.active, 56),
    ] {
        widget.corner_radius = egui::CornerRadius::same(chrome::PANEL_RADIUS);
        widget.bg_fill = egui::Color32::from_gray(fill);
        widget.weak_bg_fill = egui::Color32::from_gray(fill);
        widget.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_gray(68));
    }
}

pub fn actions<T: Copy, const N: usize>(ui: &mut egui::Ui, choices: [(&str, T); N]) -> Option<T> {
    let width = ui.available_width();
    let columns = ((width + GAP) / (ACTION_WIDTH + GAP)).floor().max(1.0) as usize;
    let mut selected = None;
    for row in choices.chunks(columns) {
        ui.allocate_ui_with_layout(
            egui::vec2(width, FIELD_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                for &(label, choice) in row {
                    if ui
                        .add_sized([ACTION_WIDTH, FIELD_HEIGHT], egui::Button::new(label))
                        .clicked()
                    {
                        selected = Some(choice);
                    }
                }
            },
        );
    }
    selected
}

/// The same native form surface and trailing actions for session/exit confirmations.
pub fn confirm(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    message: &str,
    action: &str,
) -> Option<bool> {
    let width = content_width(ctx);
    let mut open = true;
    let mut result = None;
    window(egui::Id::new(id), title, &mut open, width).show(ctx, |ui| {
        ui.label(message);
        ui.add_space(GAP);
        result = actions(
            ui,
            [(action, true), (i18n::tr(ctx, "取消", "Cancel"), false)],
        );
    });
    if !open {
        result = Some(false);
    }
    result
}

/// Returns true only when a nonempty name has been submitted.
pub fn rename(ctx: &egui::Context, open: &mut bool, text: &mut String) -> bool {
    name_input(
        ctx,
        open,
        text,
        "session-rename",
        i18n::tr(ctx, "重命名", "Rename"),
        i18n::tr(ctx, "会话名称", "Session name"),
    )
}

pub fn name_input(
    ctx: &egui::Context,
    open: &mut bool,
    text: &mut String,
    id: &str,
    title: &str,
    label: &str,
) -> bool {
    let width = content_width(ctx);
    let mut done = false;
    window(egui::Id::new(format!("{id}-window")), title, open, width).show(ctx, |ui| {
        ui.label(label);
        let input =
            ui_text::edit_sized(ui, text, egui::Id::new(format!("{id}-input")), width).response;
        done = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(4.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, FIELD_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                done |= ui
                    .add_enabled(
                        !text.trim().is_empty(),
                        egui::Button::new(i18n::tr(ctx, "保存", "Save"))
                            .min_size(egui::vec2(ACTION_WIDTH, FIELD_HEIGHT)),
                    )
                    .clicked();
            },
        );
    });
    done && !text.trim().is_empty()
}
