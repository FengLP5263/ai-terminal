//! Compact desktop workbench tokens and shared vector controls.
use egui::{Color32, Rect, Response, Sense, Stroke, Vec2};
mod navigation;
mod scroll;
pub(crate) use navigation::{
    NAV_HEIGHT, TOOL_SIZE, breadcrumb_separator, codicon, file_breadcrumbs, file_navigation,
    heading_breadcrumbs, preview_action,
};
pub(crate) use scroll::{scroll, scroll_rows, scroll_viewport, scrollable_combo};
pub const WORKSPACE_INSET: i8 = 12;
pub const CONTROL: f32 = 32.0;
pub const TAB_GAP: f32 = 2.0;
pub const TAB_HEIGHT: f32 = 36.0;

pub(crate) fn tab_divider(ui: &egui::Ui) -> Stroke {
    Stroke::new(1.0 / ui.pixels_per_point(), Color32::from_rgb(48, 48, 45))
}

pub const ACTION_ICON: f32 = 16.0;
pub const SIDEBAR_ICON_WIDTH: f32 = 13.0;
pub const AVATAR: f32 = 32.0;
pub const AVATAR_ICON: f32 = 20.0;
pub const ROW: f32 = 64.0;
pub const RAIL_ROW: f32 = 44.0;
pub const PANEL_RADIUS: u8 = 5;
pub const DOCUMENT_BG: Color32 = Color32::from_rgb(29, 29, 26);
pub const CODE_LINE: Color32 = Color32::from_rgb(41, 41, 38);
pub(crate) const CODE_GUTTER: Color32 = Color32::from_rgb(123, 123, 117);
pub(crate) const CODE_ACTIVE_NUMBER: Color32 = Color32::from_rgb(149, 149, 143);
pub(crate) const CODE_GUIDE: Color32 = Color32::from_rgb(42, 41, 38);
pub(crate) const CODE_SELECTION: Color32 = Color32::from_rgb(72, 72, 67);
pub(crate) const CODE_TEXT: Color32 = Color32::WHITE;
pub const TEXT: Color32 = Color32::from_gray(225);
pub const SECONDARY: Color32 = Color32::from_gray(154);
pub const SELECTED: Color32 = Color32::from_gray(40);
pub const HOVER: Color32 = Color32::from_gray(28);
pub const BORDER: Color32 = Color32::from_gray(62);
pub const WORKING: Color32 = Color32::from_rgb(104, 183, 255);
pub const COMPLETED: Color32 = Color32::from_rgb(74, 232, 155);
pub const WAITING: Color32 = Color32::from_rgb(255, 208, 82);
pub const FAILED: Color32 = Color32::from_rgb(255, 103, 120);
pub const NEW_TERMINAL_ID: &str = "new-terminal-sidebar";

/// Project a temporary list order without moving any live entries before drop.
pub(crate) fn drag_slot(slot: usize, source: usize, destination: usize) -> usize {
    if slot == destination {
        source
    } else if source < destination && (source..destination).contains(&slot) {
        slot + 1
    } else if source > destination && (destination + 1..=source).contains(&slot) {
        slot - 1
    } else {
        slot
    }
}

/// Resize targets may be wider than the visible rule.
pub(crate) fn resize_stroke(ui: &egui::Ui, resize: &Response) -> Stroke {
    let widgets = &ui.visuals().widgets;
    let stroke = if resize.dragged() {
        widgets.active.fg_stroke
    } else if resize.hovered() {
        widgets.hovered.fg_stroke
    } else {
        widgets.noninteractive.bg_stroke
    };
    if resize.hovered() || resize.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    stroke
}

#[derive(Clone, Copy)]
pub enum ActionIcon {
    Add,
    NewTerminal,
    Chat,
    Settings,
    Close,
    Collapse,
    Expand,
    HideSidebar,
    Edit,
    Search,
}

pub fn paint_action(painter: &egui::Painter, rect: Rect, icon: ActionIcon, color: Color32) {
    let center = rect.center();
    let scale = rect.width() / 16.0;
    let point = |x: f32, y: f32| center + egui::vec2(x, y) * scale;
    let stroke = Stroke::new(1.5 * scale, color);
    match icon {
        ActionIcon::Settings => {
            let teeth = (0..32)
                .map(|i| {
                    let angle = i as f32 * std::f32::consts::TAU / 32.0;
                    let radius = if i % 4 < 2 { 5.8 } else { 4.35 };
                    center + egui::vec2(angle.cos(), angle.sin()) * radius * scale
                })
                .collect();
            painter.add(egui::Shape::closed_line(teeth, stroke));
            painter.circle_stroke(center, 2.0 * scale, stroke);
        }
        ActionIcon::Close => {
            painter.line_segment([point(-4.0, -4.0), point(4.0, 4.0)], stroke);
            painter.line_segment([point(-4.0, 4.0), point(4.0, -4.0)], stroke);
        }
        ActionIcon::Add => {
            painter.line_segment([point(-6.0, 0.0), point(6.0, 0.0)], stroke);
            painter.line_segment([point(0.0, -6.0), point(0.0, 6.0)], stroke);
        }
        ActionIcon::NewTerminal => {
            // Leave the top right of the terminal outline open for the plus.
            let outline = Stroke::new(1.25 * scale, color);
            painter.add(egui::Shape::line(
                vec![
                    point(0.5, -5.0),
                    point(-5.5, -5.0),
                    point(-7.0, -3.5),
                    point(-7.0, 4.5),
                    point(-5.5, 6.0),
                    point(4.0, 6.0),
                    point(5.5, 4.5),
                    point(5.5, -0.5),
                ],
                outline,
            ));
            painter.add(egui::Shape::line(
                vec![point(-4.5, -2.0), point(-2.0, 0.5), point(-4.5, 3.0)],
                outline,
            ));
            painter.line_segment([point(-0.5, 3.0), point(3.0, 3.0)], outline);
            painter.line_segment([point(2.0, -5.0), point(8.0, -5.0)], stroke);
            painter.line_segment([point(5.0, -8.0), point(5.0, -2.0)], stroke);
        }
        ActionIcon::HideSidebar => {
            for x in [-1.0, 4.0] {
                painter.add(egui::Shape::line(
                    vec![point(x, -4.0), point(x - 4.0, 0.0), point(x, 4.0)],
                    stroke,
                ));
            }
        }
        ActionIcon::Collapse | ActionIcon::Expand => {
            let outline = Stroke::new(1.2 * scale, color);
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(SIDEBAR_ICON_WIDTH, 11.5) * scale),
                3,
                outline,
                egui::StrokeKind::Inside,
            );
            let (x, half_height) = if matches!(icon, ActionIcon::Collapse) {
                (-2.0, 5.25)
            } else {
                (-3.25, 2.75)
            };
            painter.line_segment([point(x, -half_height), point(x, half_height)], outline);
        }
        ActionIcon::Chat => {
            painter.add(egui::Shape::closed_line(
                vec![
                    point(-6., -5.),
                    point(6., -5.),
                    point(6., 3.),
                    point(0., 3.),
                    point(-4., 6.),
                    point(-4., 3.),
                    point(-6., 3.),
                ],
                stroke,
            ));
            for x in [-3., 0., 3.] {
                painter.circle_filled(point(x, -1.), scale * 0.8, color);
            }
        }
        ActionIcon::Search => {
            painter.circle_stroke(point(-1.5, -1.5), 4.0 * scale, stroke);
            painter.line_segment([point(1.3, 1.3), point(5.5, 5.5)], stroke);
        }
        ActionIcon::Edit => {
            painter.add(egui::Shape::closed_line(
                vec![
                    point(-5.5, 2.5),
                    point(2.5, -5.5),
                    point(5.5, -2.5),
                    point(-2.5, 5.5),
                ],
                stroke,
            ));
            painter.line_segment([point(-5.5, 2.5), point(-6.0, 6.0)], stroke);
            painter.line_segment([point(-6.0, 6.0), point(-2.5, 5.5)], stroke);
            painter.line_segment([point(1.0, -4.0), point(4.0, -1.0)], stroke);
        }
    }
}

pub(crate) const DOCUMENT_INSET: i8 = 8;

/// Only the contents of status messages and tools are inset. Tabs, diff fills
/// and scrollbars continue to span the entire document.
pub(crate) fn document_details<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(DOCUMENT_INSET, 4))
        .show(ui, |ui| {
            ui.style_mut().override_font_id = Some(egui::FontId::proportional(13.0));
            content(ui)
        })
        .inner
}

pub(crate) fn document_notice(ui: &mut egui::Ui, text: &str) -> Response {
    document_details(ui, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap())
    })
}

/// A standalone state owns the space below the document controls. Notices
/// accompanying readable content stay inline with that content.
/// Returns the button response if present, otherwise the message response for tooltips.
pub(crate) fn document_placeholder(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    color: Color32,
    action: Option<&str>,
) -> Response {
    let area = ui.available_rect_before_wrap();
    let width = (area.width() - 2.0 * f32::from(DOCUMENT_INSET)).clamp(1.0, 460.0);
    let gap = 10.0;
    let action_height = if action.is_some() { gap + CONTROL } else { 0.0 };
    let font = egui::FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::simple(text.into(), font.clone(), color, width);
    job.halign = egui::Align::Center;
    let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    job.wrap.max_rows = ((area.height() - action_height) / line_height)
        .floor()
        .max(1.0) as usize;
    let message = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let height = message.size().y + action_height;
    let content = Rect::from_center_size(area.center(), Vec2::new(width, height));
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt("document-placeholder")
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Center)),
        |ui| {
            ui.shrink_clip_rect(area);
            ui.style_mut().override_font_id = Some(font);
            ui.spacing_mut().item_spacing.y = 0.0;
            let response = ui.label(message);
            if let Some(label) = action {
                ui.add_space(gap);
                ui.add(document_button(label).min_size(Vec2::new(width.min(108.0), CONTROL)))
            } else {
                response
            }
        },
    )
    .inner
}

pub(crate) fn document_navigation<R>(
    ui: &mut egui::Ui,
    salt: &'static str,
    height: f32,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    content(&mut document_bar(ui, salt, height))
}

/// Reserve the strip first when its controls depend on the remaining canvas.
pub(crate) fn document_bar(ui: &mut egui::Ui, salt: &'static str, height: f32) -> egui::Ui {
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.spacing_mut().item_spacing.y = spacing;

    let inner = row.shrink2(Vec2::new(DOCUMENT_INSET as f32, 0.0));
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(salt)
            .max_rect(inner)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    bar.set_clip_rect(ui.clip_rect().intersect(row));
    bar.spacing_mut().item_spacing.x = 4.0;
    bar.spacing_mut().button_padding = Vec2::new(8.0, 0.0);
    bar.style_mut().override_font_id = Some(egui::FontId::proportional(13.0));
    let pixel = 1.0 / ui.pixels_per_point();
    ui.painter().hline(
        row.x_range(),
        row.bottom() - pixel / 2.0,
        Stroke::new(pixel, CODE_GUIDE),
    );
    bar
}

/// Preserve the idle inset. egui computes margins from the theme's stroke and
/// expansion *before* applying a button's own stroke override.
pub fn tab_button(selected: bool, button: egui::Button<'_>) -> impl egui::Widget + '_ {
    move |ui: &mut egui::Ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        let original = widgets.clone();
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
            &mut widgets.open,
        ] {
            state.bg_stroke.width = original.inactive.bg_stroke.width;
            state.expansion = 0.0;
        }
        let response = ui.add(
            button
                .selected(selected)
                .frame_when_inactive(selected)
                .stroke(Stroke::NONE),
        );
        ui.visuals_mut().widgets = original;
        response
    }
}

pub(crate) fn document_button(label: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(label.into())
        .small()
        .min_size(Vec2::new(0.0, 20.0))
        .stroke(Stroke::NONE)
        .frame_when_inactive(false)
        .corner_radius(3)
        .truncate()
}

pub fn icon_at(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: ActionIcon,
    label: &str,
) -> Response {
    let glyph = Rect::from_center_size(rect.center(), Vec2::splat(ACTION_ICON));
    action_button(ui, rect, id, label, false, |painter, color| {
        paint_action(painter, glyph, icon, color);
    })
}

pub(crate) fn action_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    rail: bool,
    paint_icon: impl FnOnce(&egui::Painter, Color32),
) -> Response {
    painted_action(ui, rect, id, label, rail, paint_icon).on_hover_text(label)
}

// WebView2 paints a child HWND below the document toolbar, above egui's
// surface. Keep hints on the tab side without hiding or resizing the page.
pub(crate) fn navigation_action(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    paint_icon: impl FnOnce(&egui::Painter, Color32),
) -> Response {
    let response = painted_action(ui, rect, id, label, false, paint_icon);
    let mut hint = egui::Tooltip::for_enabled(&response);
    hint.popup = hint
        .popup
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[egui::RectAlign::TOP, egui::RectAlign::TOP_START]);
    hint.show(|ui| ui.label(label));
    response
}

fn painted_action(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    rail: bool,
    paint_icon: impl FnOnce(&egui::Painter, Color32),
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let fill = if response.is_pointer_button_down_on() {
        Color32::from_gray(48)
    } else if response.has_focus() {
        Color32::from_gray(54)
    } else if response.hovered() {
        Color32::from_gray(if rect.height() <= TOOL_SIZE { 43 } else { 35 })
    } else {
        if rail {
            Color32::from_gray(29)
        } else {
            Color32::TRANSPARENT
        }
    };
    if rail {
        let tile = if response.hovered() || response.is_pointer_button_down_on() {
            fill
        } else {
            Color32::from_gray(24)
        };
        ui.painter().rect_filled(rect, 6, tile);
        let disc = pixel_aligned_square(rect.center(), AVATAR, ui.pixels_per_point());
        ui.painter()
            .circle_filled(disc.center(), disc.width() / 2.0, fill);
    } else {
        ui.painter().rect_filled(rect, 4, fill);
    }
    paint_icon(
        ui.painter(),
        if ui.is_enabled() {
            Color32::from_gray(210)
        } else {
            Color32::from_gray(110)
        },
    );
    response
}

pub fn icon_button(ui: &mut egui::Ui, id: egui::Id, icon: ActionIcon, label: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(CONTROL), Sense::hover());
    icon_at(ui, rect, id, icon, label)
}

pub(crate) fn glyph_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    glyph: &str,
    font: egui::FontId,
    label: &str,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(CONTROL), Sense::hover());
    action_button(ui, rect, id, label, false, |painter, color| {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            font,
            color,
        );
    })
}

pub(crate) fn pixel_aligned_square(center: egui::Pos2, side: f32, pixels_per_point: f32) -> Rect {
    let side = (side * pixels_per_point).round().max(1.0);
    let min = (center * pixels_per_point - Vec2::splat(side / 2.0)).round() / pixels_per_point;
    Rect::from_min_size(min, Vec2::splat(side / pixels_per_point))
}

/// The collapsed rail uses the same square tile, disc and glyph sizes as sessions.
pub fn rail_button(ui: &mut egui::Ui, id: egui::Id, icon: ActionIcon, label: &str) -> Response {
    sidebar_button(ui, id, icon, label, true)
}

pub(crate) fn sidebar_button_size(rail: bool) -> f32 {
    if rail { RAIL_ROW } else { CONTROL }
}

pub(crate) fn sidebar_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    icon: ActionIcon,
    label: &str,
    rail: bool,
) -> Response {
    let side = sidebar_button_size(rail);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let glyph = pixel_aligned_square(rect.center(), AVATAR_ICON, ui.pixels_per_point());
    action_button(ui, rect, id, label, rail, |painter, color| {
        paint_action(painter, glyph, icon, color);
    })
}

pub fn paint_shell(painter: &egui::Painter, rect: Rect, agent: crate::model::Agent) {
    use crate::model::Agent;
    // Official Microsoft Codicons terminal glyphs, shared by menus and avatars.
    let (glyph, color) = match agent {
        Agent::Shell => ("\u{ebc7}", Color32::WHITE),
        Agent::Bash => ("\u{ebca}", Color32::from_rgb(133, 200, 145)),
        _ => ("\u{ebc4}", Color32::from_gray(210)),
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::new(rect.height(), egui::FontFamily::Name("codicons".into())),
        color,
    );
}

/// Opaque row surfaces also provide the exact background for lifecycle badges.
pub fn session_fill(
    color: Option<crate::model::SessionColor>,
    selected: bool,
    hovered: bool,
) -> Color32 {
    if let Some(color) = color {
        tint(color, if selected || hovered { 0.52 } else { 0.15 })
    } else if selected || hovered {
        SELECTED
    } else {
        crate::appearance::SIDEBAR_BG
    }
}
pub fn session_border(color: Option<crate::model::SessionColor>) -> Color32 {
    color.map(|color| tint(color, 0.85)).unwrap_or(BORDER)
}
fn tint(color: crate::model::SessionColor, amount: f32) -> Color32 {
    let rgb = color
        .rgb()
        .map(|v| (18.0 + (v as f32 - 18.0) * amount).round() as u8);
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_button_keeps_hit_targets_in_place_across_states() {
        let ctx = egui::Context::default();
        crate::appearance::setup(&ctx);
        for zoom in [1.0, 1.33] {
            ctx.set_zoom_factor(zoom);
            let frame = |selected, events| {
                let mut areas = None;
                let _ = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        crate::dialogs::body(ui);
                        ui.visuals_mut().widgets.hovered.bg_stroke.width = 3.0;
                        ui.horizontal(|ui| {
                            areas = Some(["First", "Second"].map(|label| {
                                let response =
                                    ui.add(tab_button(label == selected, egui::Button::new(label)));
                                (response.rect, response.interact_rect)
                            }));
                        });
                    },
                );
                areas.unwrap()
            };
            frame("Second", vec![]);
            let baseline = frame("Second", vec![]);
            let pos = baseline[0].1.center();
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for (selected, event) in [
                ("Second", egui::Event::PointerMoved(pos)),
                ("Second", button(true)),
                ("Second", button(false)),
                ("First", egui::Event::PointerGone),
            ] {
                assert_eq!(frame(selected, vec![event]), baseline, "{zoom}×");
            }
        }
    }
}
