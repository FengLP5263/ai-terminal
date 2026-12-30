//! Native image preview. Zoom is relative to the source image in physical pixels.
use super::{View, byte_size};
use crate::{chrome, i18n, project_media::PreviewImage};
use egui::{Color32, FontId, Rect, Sense, Ui, Vec2, vec2};

impl View {
    pub fn image_animation(&self) -> Option<serde_json::Value> {
        self.animation.as_ref().and_then(|p| p.status())
    }

    pub(super) fn show_image(
        &mut self,
        ui: &mut Ui,
        image: &PreviewImage,
        bytes: u64,
        switch: Option<&mut bool>,
        preview_status: impl FnOnce(&mut Ui),
    ) {
        let locale = i18n::locale(ui.ctx());
        let mut bar = chrome::document_bar(ui, "image-tools", chrome::TOOL_SIZE);
        if let Some(source) = switch {
            let (rect, _) = bar.allocate_exact_size(Vec2::splat(chrome::TOOL_SIZE), Sense::hover());
            chrome::preview_action(&mut bar, rect, source);
        }
        preview_status(ui);
        if image.pixels.size != [image.original[0] as usize, image.original[1] as usize] {
            chrome::document_notice(
                ui,
                locale.text(
                    "大图已缩采样预览，原文件保持不变。",
                    "Large image downsampled for preview; original file unchanged.",
                ),
            );
        }

        let texture = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "project-image",
                egui::ImageData::Color(image.pixels.clone()),
                egui::TextureOptions::LINEAR,
            )
        });
        if let Some(source) = &image.animation {
            let player = self.animation.get_or_insert_with(|| {
                crate::project_media::animation::Player::start(ui.ctx(), source.clone())
            });
            player.update(texture);
            if player.failed() {
                chrome::document_notice(
                    ui,
                    locale.text(
                        "无法继续播放动画。",
                        "Could not continue playing the animation.",
                    ),
                );
            }
        }
        let checker = self.checker.get_or_insert_with(|| {
            let pixels = (0..16)
                .flat_map(|y| {
                    (0..16).map(move |x| {
                        Color32::from_gray(if (x / 8 + y / 8) % 2 == 0 { 48 } else { 62 })
                    })
                })
                .collect();
            ui.ctx().load_texture(
                "project-image-checker",
                egui::ColorImage::new([16, 16], pixels),
                egui::TextureOptions {
                    wrap_mode: egui::TextureWrapMode::Repeat,
                    ..egui::TextureOptions::NEAREST
                },
            )
        });
        let original = vec2(image.original[0] as f32, image.original[1] as f32);
        let ppp = ui.pixels_per_point();
        let available = (ui.available_size() - Vec2::splat(32.)).max(Vec2::splat(1.));
        let pixels = (available * ppp).min(texture.size_vec2());
        let fit = (pixels.x / original.x).min(pixels.y / original.y);
        toolbar(&mut bar, image, bytes, fit, &mut self.zoom);
        let size = original * (self.zoom.unwrap_or(fit) / ppp);
        chrome::scroll_viewport(
            ui,
            egui::ScrollArea::both()
                .id_salt(("project-image", self.reading_view))
                .auto_shrink([false, false]),
            |ui, viewport| {
                let (canvas, _) =
                    ui.allocate_exact_size(viewport.size().max(size), egui::Sense::hover());
                // Align the texture origin to a physical pixel to avoid filtering at 1:1.
                let origin = (canvas.center() - size * 0.5).to_vec2();
                let rect = Rect::from_min_size(((origin * ppp).round() / ppp).to_pos2(), size);
                ui.painter().image(
                    checker.id(),
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, (size / 16.0).to_pos2()),
                    Color32::WHITE,
                );
                ui.painter().image(
                    texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            },
        );
    }
}

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 8.;
const STEP: f32 = 1.25;

fn toolbar(bar: &mut Ui, image: &PreviewImage, bytes: u64, fit: f32, zoom: &mut Option<f32>) {
    let locale = i18n::locale(bar.ctx());
    let current = zoom.unwrap_or(fit);
    let percentage = if current < 0.01 {
        "<1%".to_owned()
    } else {
        format!("{:.0}%", current * 100.)
    };
    let [w, h] = image.original;
    let dimensions = format!("{w} × {h}");
    let details = format!("{dimensions}  ·  {}  ·  {}", image.format, byte_size(bytes));
    let space = bar.available_rect_before_wrap();
    let font = FontId::proportional(13.);
    // Keep the percentage centered on the image, including when SVG has a source action.
    let compact = space.width() < 140.;
    let (gap, value_width, divider) = if compact {
        (0., 40., 0.)
    } else {
        (2., 48., 16.)
    };
    let side =
        ((space.width() - value_width - divider - gap * 2.) / 3.).clamp(0., chrome::TOOL_SIZE);
    let half = side + gap + value_width / 2.;
    let right = half + divider + side;
    let center = bar
        .max_rect()
        .center()
        .x
        .min(space.right() - right)
        .max(space.left() + half);
    let left = center - half;
    let available = left - space.left() - 12.;
    for text in [&details, &dimensions] {
        let label = bar
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), chrome::SECONDARY);
        if label.size().x <= available {
            let pos = egui::pos2(
                space.left(),
                space.center().y - label.mesh_bounds.center().y,
            );
            bar.painter().galley(pos, label.clone(), chrome::SECONDARY);
            if text == &dimensions {
                bar.interact(
                    label.rect.translate(pos.to_vec2()),
                    bar.id().with("dimensions"),
                    Sense::hover(),
                )
                .on_hover_text(&details);
            }
            break;
        }
    }

    let slot = |x, width| {
        Rect::from_center_size(
            egui::pos2(x, space.center().y),
            vec2(width, chrome::TOOL_SIZE),
        )
    };
    let icon = |ui: &mut Ui, id, x, glyph, label: &str, enabled: bool, selected: bool| {
        let rect = slot(x, side);
        let mut button = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if !enabled {
            button.disable();
        }
        chrome::action_button(
            &mut button,
            rect,
            egui::Id::new(id),
            label,
            false,
            |painter, color| {
                chrome::codicon(
                    painter,
                    rect.center(),
                    glyph,
                    if selected { chrome::WORKING } else { color },
                );
            },
        )
        .clicked()
    };
    let out = icon(
        bar,
        "image-zoom-out",
        left + side / 2.,
        "\u{eb3b}",
        locale.text("缩小", "Zoom out"),
        current > MIN_ZOOM,
        false,
    );
    let value = slot(center, value_width);
    let reset = chrome::action_button(
        bar,
        value,
        egui::Id::new("image-original"),
        locale.text("原始大小 (100%)", "Actual size (100%)"),
        false,
        |painter, color| {
            let label = painter.layout_no_wrap(percentage, font, color);
            painter.galley(
                value.center() - label.mesh_bounds.center().to_vec2(),
                label,
                color,
            );
        },
    )
    .clicked();
    let more = icon(
        bar,
        "image-zoom-in",
        center + half - side / 2.,
        "\u{ea60}",
        locale.text("放大", "Zoom in"),
        current < MAX_ZOOM,
        false,
    );
    if !compact {
        let line = center + half + divider / 2.;
        bar.painter().vline(
            line,
            space.center().y - 7. ..=space.center().y + 7.,
            egui::Stroke::new(1. / bar.pixels_per_point(), chrome::BORDER),
        );
    }
    let fit_clicked = icon(
        bar,
        "image-fit",
        center + right - side / 2.,
        "\u{eb4c}",
        locale.text("适应窗口", "Fit to window"),
        true,
        zoom.is_none(),
    );
    if out {
        *zoom = Some((current / STEP).max(MIN_ZOOM));
    } else if reset {
        *zoom = Some(1.);
    } else if more {
        *zoom = Some((current * STEP).clamp(MIN_ZOOM, MAX_ZOOM));
    } else if fit_clicked {
        *zoom = None;
    } else {
        return;
    }
    bar.ctx().request_repaint();
}
