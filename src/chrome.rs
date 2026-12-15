//! Compact desktop workbench tokens and shared vector controls.
use egui::{Color32, Rect, Response, Sense, Stroke, Vec2};
pub const CONTROL: f32 = 32.0;
pub const ACTION_ICON: f32 = 16.0;
pub const AVATAR: f32 = 32.0;
pub const AVATAR_ICON: f32 = 20.0;
pub const ROW: f32 = 64.0;
pub const RAIL_ROW: f32 = 44.0;
pub const PANEL_RADIUS: u8 = 5;
pub const DOCUMENT_BG: Color32 = Color32::from_gray(25);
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
#[derive(Clone, Copy)]
pub enum ActionIcon {
    Add,
    Settings,
    Close,
    Collapse,
    Expand,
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
        ActionIcon::Collapse | ActionIcon::Expand => {
            let outline = Stroke::new(1.2 * scale, color);
            painter.rect_stroke(
                Rect::from_min_max(point(-6.5, -5.75), point(6.5, 5.75)),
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

fn action_button(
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
    } else if response.hovered() {
        Color32::from_gray(35)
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
        let disc = avatar_square(rect.center(), AVATAR, ui.pixels_per_point());
        ui.painter()
            .circle_filled(disc.center(), disc.width() / 2.0, fill);
    } else {
        ui.painter().rect_filled(rect, 6, fill);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            6,
            Stroke::new(1.0, Color32::from_rgb(136, 180, 246)),
            egui::StrokeKind::Inside,
        );
    }
    paint_icon(
        ui.painter(),
        if ui.is_enabled() {
            Color32::from_gray(210)
        } else {
            Color32::from_gray(110)
        },
    );
    response.on_hover_text(label)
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

pub(crate) fn avatar_square(center: egui::Pos2, side: f32, pixels_per_point: f32) -> Rect {
    let side = (side * pixels_per_point).round().max(1.0);
    let min = (center * pixels_per_point - Vec2::splat(side / 2.0)).round() / pixels_per_point;
    Rect::from_min_size(min, Vec2::splat(side / pixels_per_point))
}

/// The collapsed rail uses the same square tile, disc and glyph sizes as sessions.
pub fn rail_button(ui: &mut egui::Ui, id: egui::Id, icon: ActionIcon, label: &str) -> Response {
    sidebar_button(ui, id, icon, label, true)
}

pub(crate) fn sidebar_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    icon: ActionIcon,
    label: &str,
    rail: bool,
) -> Response {
    let side = if rail { RAIL_ROW } else { CONTROL };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let glyph = avatar_square(rect.center(), AVATAR_ICON, ui.pixels_per_point());
    action_button(ui, rect, id, label, rail, |painter, color| {
        paint_action(painter, glyph, icon, color);
    })
}

pub fn paint_shell(painter: &egui::Painter, rect: Rect, agent: crate::model::Agent) {
    use crate::model::Agent;
    // Official Microsoft Codicons terminal glyphs, shared by menus and avatars.
    let (glyph, color) = match agent {
        Agent::Shell => ("\u{ebc7}", Color32::from_rgb(83, 145, 254)),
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
