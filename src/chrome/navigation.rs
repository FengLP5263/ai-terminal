//! Editor title actions and the shared source/diff breadcrumb strip.
use super::{ACTION_ICON, SECONDARY, TEXT};
use crate::{file_icons, i18n, ui_text};
use egui::{Color32, FontFamily, FontId, Rect, Response, Sense, Ui, Vec2, vec2};

pub(crate) const NAV_HEIGHT: f32 = 22.0;
const BREADCRUMB_SIZE: f32 = 13.0;
pub(crate) const TOOL_SIZE: f32 = 24.0;

pub(crate) fn codicon(painter: &egui::Painter, center: egui::Pos2, glyph: &str, color: Color32) {
    // The code glyph has short chevrons. Size it for optical height, not
    // just its advance width. Keep the same hit target in both modes.
    let size = match glyph {
        "\u{ea70}" => ACTION_ICON + 3.,
        "\u{eac4}" => ACTION_ICON + 4.,
        _ => ACTION_ICON,
    };
    let font = FontId::new(size, FontFamily::Name("codicons".into()));
    let icon = painter.layout_no_wrap(glyph.into(), font, color);
    painter.galley(center - icon.mesh_bounds.center().to_vec2(), icon, color);
}

pub(crate) fn preview_action(ui: &mut Ui, rect: Rect, source: &mut bool) {
    let locale = i18n::locale(ui.ctx());
    let (glyph, label) = if *source {
        ("\u{ea70}", locale.text("预览", "Preview"))
    } else {
        ("\u{eac4}", locale.text("源码", "Source"))
    };
    let id = egui::Id::new("document-preview-toggle");
    let response = super::navigation_action(ui, rect, id, label, |painter, color| {
        codicon(painter, rect.center(), glyph, color);
    });
    if response.clicked() {
        *source = !*source;
        ui.ctx().request_repaint();
    }
}

/// Both reading and editing reserve the action before measuring the path.
pub(crate) fn file_navigation(
    ui: &mut Ui,
    salt: &'static str,
    switch: Option<&mut bool>,
    content: impl FnOnce(&mut Ui),
) {
    let height = if switch.is_some() {
        TOOL_SIZE
    } else {
        NAV_HEIGHT
    };
    super::document_navigation(ui, salt, height, |bar| {
        if let Some(source) = switch {
            let (rect, _) = bar.allocate_exact_size(Vec2::splat(TOOL_SIZE), Sense::hover());
            preview_action(bar, rect, source);
        }
        content(bar);
    });
}

pub(crate) fn breadcrumb_separator(ui: &mut Ui) {
    let (slot, _) = ui.allocate_exact_size(vec2(ACTION_ICON, NAV_HEIGHT), Sense::hover());
    codicon(ui.painter(), slot.center(), "\u{eab6}", SECONDARY);
}

pub(crate) fn file_breadcrumbs(ui: &mut Ui, path: &str, binary: bool, width: f32) -> Vec<Response> {
    let parts = path.rsplit(['/', '\\']).filter(|s| !s.is_empty());
    breadcrumbs(
        ui,
        parts,
        Some((path, file_icons::icon(path, binary))),
        width,
    )
    .1
}

pub(crate) fn heading_breadcrumbs(ui: &mut Ui, labels: &[String]) -> Response {
    breadcrumbs(
        ui,
        labels.iter().rev().map(String::as_str),
        None,
        ui.available_width(),
    )
    .0
}

// Measure from the leaf so a narrow window keeps the current file and section.
// Each separator has the same slot, independent of surrounding font fallback.
fn breadcrumbs<'a>(
    ui: &mut Ui,
    parts: impl Iterator<Item = &'a str>,
    file: Option<(&str, file_icons::FileIcon)>,
    width: f32,
) -> (Response, Vec<Response>) {
    let font = FontId::proportional(BREADCRUMB_SIZE);
    // Use the same cap-height center as the icons. Font fallback changes
    // the line box even when adjacent path segments share a type size.
    let baseline = ui_text::baseline_from_center(ui.ctx(), font.clone());
    let mut items = Vec::new();
    let mut used = 0.0;
    let width = width.max(0.0);
    for part in parts {
        let has_icon = items.is_empty() || file.is_none();
        let prefix = if has_icon { ACTION_ICON + 3.0 } else { 0.0 };
        let separator = if items.is_empty() { 0.0 } else { ACTION_ICON };
        let remaining = width - used - prefix - separator;
        if !items.is_empty() && remaining < 16.0 {
            break;
        }
        let mut galley = ui_text::layout_font_rows(
            ui.ctx(),
            part,
            font.clone(),
            Color32::PLACEHOLDER,
            remaining.max(1.0),
            1,
        );
        let target = galley.size().y * 0.5 + baseline;
        ui_text::align_baselines(&mut galley, target);
        let elided = galley.elided;
        used += prefix + separator + galley.size().x;
        items.push((has_icon, galley));
        if elided {
            break;
        }
    }
    let interactive = file.is_none();
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(used.min(width), NAV_HEIGHT), sense);
    let color = if interactive && (response.hovered() || response.has_focus()) {
        TEXT
    } else {
        SECONDARY
    };
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    row.set_clip_rect(ui.clip_rect().intersect(rect));
    let mut buttons = Vec::new();
    let mut point = rect.left_center();
    let count = items.len();
    for (depth, (has_icon, galley)) in items.into_iter().enumerate().rev() {
        let offset = vec2(ACTION_ICON * 0.5, 0.0);
        if depth + 1 < count {
            codicon(row.painter(), point + offset, "\u{eab6}", SECONDARY);
            point.x += ACTION_ICON;
        }
        let mut underline = false;
        let color = if let Some((path, _)) = file {
            let prefix = if has_icon { ACTION_ICON + 3.0 } else { 0.0 };
            let bounds = Rect::from_min_max(
                egui::pos2(point.x, rect.top()),
                egui::pos2(point.x + prefix + galley.size().x, rect.bottom()),
            );
            let id = row.make_persistent_id(("file-crumb", path, depth));
            let button = row
                .interact(bounds.intersect(rect), id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            button.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, galley.text())
            });
            underline = button.hovered()
                || button.has_focus()
                || egui::Popup::is_id_open(ui.ctx(), id.with("siblings"));
            buttons.push(button);
            if underline { TEXT } else { SECONDARY }
        } else {
            color
        };
        if has_icon {
            if let Some((_, icon)) = file {
                icon.paint(
                    &row,
                    Rect::from_center_size(point + offset, Vec2::splat(ACTION_ICON)),
                );
            } else {
                codicon(row.painter(), point + offset, "\u{ea93}", color);
            }
            point.x += ACTION_ICON + 3.0;
        }
        let pos = point - vec2(0.0, galley.size().y * 0.5);
        row.painter().galley(pos, galley.clone(), color);
        ui_text::paint_emoji(row.painter(), pos, &galley, BREADCRUMB_SIZE, color);
        point.x += galley.size().x;
        if underline {
            row.painter().hline(
                pos.x..=point.x,
                rect.bottom() - 3.0,
                egui::Stroke::new(1.0, color),
            );
        }
    }
    (response, buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_path_segments_share_a_baseline_centered_on_the_icon_row() {
        let ctx = egui::Context::default();
        crate::appearance::setup(&ctx);
        for scale in [1.0, 1.605, 2.0] {
            ctx.set_zoom_factor(scale);
            let mut center = 0.0;
            let output = ctx.run_ui(Default::default(), |ui| {
                ui.horizontal(|ui| {
                    center = file_breadcrumbs(ui, "src/组件/example.ts", false, 440.0)
                        .last()
                        .unwrap()
                        .rect
                        .center()
                        .y;
                });
            });
            let baseline =
                center + ui_text::baseline_from_center(&ctx, FontId::proportional(BREADCRUMB_SIZE));
            let mut counts = (0, 0);
            for shape in &output.shapes {
                let egui::Shape::Text(t) = &shape.shape else {
                    continue;
                };
                match t.galley.text() {
                    "src" | "组件" | "example.ts" => {
                        counts.0 += 1;
                        for glyph in &t.galley.rows[0].glyphs {
                            assert!((t.pos.y + glyph.pos.y - baseline).abs() * scale <= 1.01);
                        }
                    }
                    _ => {
                        counts.1 += 1;
                        assert!(
                            (t.visual_bounding_rect().center().y - center).abs() * scale <= 1.01
                        );
                    }
                }
            }
            assert_eq!(counts, (3, 3));
        }
    }
}
