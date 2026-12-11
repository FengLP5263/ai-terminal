//! Shared sizing and interaction for compact application dialogs.
use crate::{chrome, i18n, ui_text};

const TITLE_SIZE: f32 = 16.0;
pub const BODY_SIZE: f32 = 14.0;
pub const SMALL_SIZE: f32 = 12.0;
pub const FIELD_HEIGHT: f32 = chrome::CONTROL;
pub const GAP: f32 = 6.0;
const ACTION_WIDTH: f32 = 88.0;

pub fn content_width(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().width() - 68.0).clamp(200.0, 360.0)
}

#[doc(hidden)]
pub fn window<'a>(
    ctx: &egui::Context,
    id: egui::Id,
    title: &str,
    open: &'a mut bool,
    content_width: f32,
) -> egui::Window<'a> {
    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Dark))
        .inner_margin(egui::Margin::symmetric(16, 8))
        .corner_radius(chrome::PANEL_RADIUS)
        .fill(egui::Color32::from_gray(24))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(52)));
    let width = content_width + frame.total_margin().sum().x;
    egui::Window::new(egui::RichText::new(title).size(TITLE_SIZE).strong())
        .id(id)
        .open(open)
        .collapsible(false)
        .resizable(false)
        .frame(frame)
        .auto_sized()
        .default_width(width)
        .min_width(width)
        .max_width(width)
        .max_height((ctx.content_rect().height() - 32.0).max(80.0))
        .vscroll(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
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
    window(ctx, egui::Id::new(id), title, &mut open, width).show(ctx, |ui| {
        body(ui);
        ui.set_width(width);
        ui.label(message);
        ui.add_space(GAP);
        ui.allocate_ui_with_layout(
            egui::vec2(width, FIELD_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if ui
                    .add_sized([ACTION_WIDTH, FIELD_HEIGHT], egui::Button::new(action))
                    .clicked()
                {
                    result = Some(true);
                }
                if ui
                    .add_sized(
                        [ACTION_WIDTH, FIELD_HEIGHT],
                        egui::Button::new(i18n::tr(ctx, "取消", "Cancel")),
                    )
                    .clicked()
                {
                    result = Some(false);
                }
            },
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
    window(
        ctx,
        egui::Id::new(format!("{id}-window")),
        title,
        open,
        width,
    )
    .show(ctx, |ui| {
        body(ui);
        ui.set_width(width);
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
