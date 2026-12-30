//! Interaction colors shared by the native workbench. State changes only
//! affect paint, never the space reserved for the border or the label.
use super::{CONTROL, PANEL_RADIUS, SELECTED, TEXT, WORKING};
use egui::{Color32, CornerRadius, Rect, Response, Stroke, Ui, Vec2, Visuals};

pub const GAP: f32 = 8.0;
pub const TOOL_GAP: f32 = 4.0;
pub const TOOL_RADIUS: u8 = 4;

pub(crate) const ROW_HOVER: Color32 = Color32::from_gray(33);
pub(crate) const ROW_PRESSED: Color32 = Color32::from_gray(50);
pub(crate) const BUTTON_HOVER: u8 = 52;
pub const PRIMARY: Color32 = Color32::from_rgb(24, 92, 156);
const PRIMARY_HOVER: Color32 = Color32::from_rgb(28, 105, 176);
const PRIMARY_PRESSED: Color32 = Color32::from_rgb(20, 78, 131);

// Translucent highlights work on the black terminal, the sidebar and the
// lighter dialog headers, including the close button on a dialog.
pub const TOOL_HOVER: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
const TOOL_PRESSED: Color32 = Color32::from_rgba_premultiplied(44, 44, 44, 44);

pub(crate) fn button_theme(visuals: &mut Visuals, form: bool) {
    let widgets = &mut visuals.widgets;
    for (state, fill, border) in [
        (&mut widgets.inactive, 40, 62),
        (&mut widgets.hovered, BUTTON_HOVER, 84),
        (&mut widgets.active, 34, 92),
        (&mut widgets.open, 48, 78),
    ] {
        state.weak_bg_fill = Color32::from_gray(fill);
        if form {
            state.bg_fill = state.weak_bg_fill;
            state.bg_stroke = Stroke::new(1.0, Color32::from_gray(border));
        } else {
            // Outside forms, retain the native insets used by menus, editors and tabs.
            state.bg_stroke.color = Color32::from_gray(border);
        }
        state.corner_radius = CornerRadius::same(PANEL_RADIUS);
        state.expansion = 0.0;
    }
}

pub fn primary_button(label: &str) -> impl egui::Widget + '_ {
    move |ui: &mut egui::Ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        let original = widgets.clone();
        for (state, fill) in [
            (&mut widgets.inactive, PRIMARY),
            (&mut widgets.hovered, PRIMARY_HOVER),
            (&mut widgets.active, PRIMARY_PRESSED),
        ] {
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.expansion = 0.0;
        }
        let response = ui.add(
            egui::Button::new(egui::RichText::new(label).size(14.0).color(Color32::WHITE))
                .corner_radius(PANEL_RADIUS)
                .min_size(Vec2::new(0., CONTROL)),
        );
        ui.visuals_mut().widgets = original;
        response
    }
}

/// Loading buttons draw their own progress indicator and ignore pointer feedback.
pub fn primary_fill(response: &Response, interactive: bool) -> Color32 {
    if interactive && response.is_pointer_button_down_on() {
        PRIMARY_PRESSED
    } else if interactive && (response.hovered() || response.has_focus()) {
        PRIMARY_HOVER
    } else {
        PRIMARY
    }
}

pub fn tool_fill(response: &Response) -> Color32 {
    if response.is_pointer_button_down_on() {
        TOOL_PRESSED
    } else if response.hovered() || response.has_focus() {
        TOOL_HOVER
    } else {
        Color32::TRANSPARENT
    }
}

pub fn tool_color(response: &Response) -> Color32 {
    if !response.enabled() {
        Color32::from_gray(110)
    } else if response.is_pointer_button_down_on() {
        TEXT
    } else if response.hovered() || response.has_focus() {
        Color32::WHITE
    } else {
        Color32::from_gray(210)
    }
}

/// Paint behind the existing row. Keep the selection visible while pointing
/// elsewhere, and leave disabled entries (for example, links) unhighlighted.
pub(crate) fn list_row(ui: &Ui, rect: Rect, response: &Response, selected: bool) -> Color32 {
    let interactive = response.enabled() && response.sense.senses_click();
    let fill = if interactive && response.is_pointer_button_down_on() {
        ROW_PRESSED
    } else if selected {
        SELECTED
    } else if interactive && (response.hovered() || response.has_focus()) {
        ROW_HOVER
    } else {
        return Color32::TRANSPARENT;
    };
    ui.painter().rect_filled(rect, 3, fill);
    fill
}

pub(crate) fn marked_row(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    list_row(ui, rect, response, selected);
    if selected {
        let mark = Rect::from_min_size(
            rect.left_top() + egui::vec2(0.0, 2.0),
            egui::vec2(2.0, (rect.height() - 4.0).max(0.0)),
        );
        ui.painter().rect_filled(mark, 1, WORKING);
    }
}

/// Quiet, wrapped status text for otherwise empty navigation lists.
pub(crate) fn list_message(ui: &mut Ui, text: &str) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(GAP as i8, 4))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(egui::FontId::proportional(13.0))
                        .color(super::SECONDARY),
                )
                .wrap(),
            );
        });
}
