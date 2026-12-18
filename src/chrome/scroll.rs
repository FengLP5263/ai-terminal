//! Shared scrollbar paint for native views. Each view still owns its geometry and visibility.
use egui::{Rect, ScrollArea, Style, Ui, scroll_area::ScrollAreaOutput};
use std::{ops::Range, sync::Arc};

fn scrollbar_style(style: &mut Style) {
    let scroll = &mut style.spacing.scroll;
    scroll.interact_handle_opacity = scroll.active_handle_opacity;
    scroll.interact_background_opacity = scroll.active_background_opacity;
    let widgets = &mut style.visuals.widgets;
    let normal = widgets.inactive;
    for widget in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        // egui uses the foreground for floating bars and the fill for solid bars.
        widget.fg_stroke.color = normal.fg_stroke.color;
        widget.bg_fill = normal.bg_fill;
        widget.corner_radius = egui::CornerRadius::same(1);
    }
}

// ScrollArea paints from the parent style after laying out the child. Keep
// the original style on the contents and restore it for subsequent siblings.
fn with_scrollbar<R>(ui: &mut Ui, show: impl FnOnce(&mut Ui, Arc<Style>) -> R) -> R {
    let original = ui.style().clone();
    scrollbar_style(ui.style_mut());
    let result = show(ui, original.clone());
    ui.set_style(original);
    result
}

pub(crate) fn scroll<R>(
    ui: &mut Ui,
    area: ScrollArea,
    content: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    scroll_viewport(ui, area, |ui, _| content(ui))
}

pub(crate) fn scroll_viewport<R>(
    ui: &mut Ui,
    area: ScrollArea,
    content: impl FnOnce(&mut Ui, Rect) -> R,
) -> ScrollAreaOutput<R> {
    with_scrollbar(ui, |ui, original| {
        area.show_viewport(ui, |body, viewport| {
            body.set_style(original);
            content(body, viewport)
        })
    })
}

pub(crate) fn scroll_rows<R>(
    ui: &mut Ui,
    area: ScrollArea,
    height: f32,
    count: usize,
    content: impl FnOnce(&mut Ui, Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    with_scrollbar(ui, |ui, original| {
        area.show_rows(ui, height, count, |body, rows| {
            body.set_style(original);
            content(body, rows)
        })
    })
}

// ComboBox creates its own ScrollArea in a separate popup layer.
pub(crate) fn scrollable_combo(
    ui: &mut Ui,
    combo: egui::ComboBox,
    content: impl FnOnce(&mut Ui),
) -> egui::Response {
    combo
        .popup_style(scrollbar_style.into())
        .show_ui(ui, |body| {
            body.visuals_mut().widgets = body.ctx().global_style().visuals.widgets.clone();
            content(body);
        })
        .response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};

    #[test]
    fn scrollbars_keep_their_idle_paint_without_restyling_content_or_siblings() {
        for (vertical, floating) in [(true, true), (false, true), (false, false)] {
            let ctx = egui::Context::default();
            crate::appearance::setup(&ctx);
            let frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 320.0))),
                    events,
                    ..Default::default()
                };
                let output = ctx.run_ui(input, |ui| {
                    let scroll_style = &mut ui.spacing_mut().scroll;
                    scroll_style.floating = floating;
                    scroll_style.floating_width = 8.0;
                    scroll_style.bar_width = 8.0;
                    scroll_style.foreground_color = floating;
                    let original = ui.style().clone();
                    if vertical {
                        let area = ScrollArea::vertical().auto_shrink([false, false]);
                        scroll_rows(ui, area, 24.0, 60, |body, rows| {
                            assert_eq!(body.style(), &original);
                            assert!(rows.len() < 60);
                        });
                    } else {
                        scroll(ui, ScrollArea::horizontal(), |body| {
                            assert_eq!(body.style(), &original);
                            body.set_min_size(vec2(1200.0, 200.0));
                        });
                    }
                    assert_eq!(ui.style(), &original);
                });
                output
                    .shapes
                    .into_iter()
                    .find_map(|entry| match entry.shape {
                        egui::Shape::Rect(r)
                            if r.rect.width().min(r.rect.height()) == 8.0
                                && (25.0..190.0).contains(&r.rect.width().max(r.rect.height())) =>
                        {
                            Some(r)
                        }
                        _ => None,
                    })
            };
            let over_body = || vec![Event::PointerMoved(pos2(100.0, 90.0))];
            frame(over_body());
            let idle = frame(over_body()).expect("visible thumb");
            assert!(idle.fill.a() > 0, "vertical={vertical} floating={floating}");
            let pos = idle.rect.center();
            let hovered = frame(vec![Event::PointerMoved(pos)]).unwrap();
            let pressed = frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }])
            .unwrap();
            let offset = if vertical {
                vec2(0.0, 32.0)
            } else {
                vec2(32.0, 0.0)
            };
            let dragged = frame(vec![Event::PointerMoved(pos + offset)]).unwrap();
            assert!(dragged.rect.center().distance(pos + offset) < 1.0);
            for bar in [&idle, &hovered, &pressed, &dragged] {
                assert_eq!(bar.fill, idle.fill);
                assert_eq!(bar.corner_radius, egui::CornerRadius::same(1));
            }
        }
    }
}
