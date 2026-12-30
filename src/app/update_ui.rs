use ai_terminal::{
    appearance, chrome,
    i18n::tr,
    updater::{DownloadProgress, Updater},
};
use egui::{FontFamily, FontId, RichText};
use std::time::Duration;

pub fn button(ui: &mut egui::Ui, updater: &mut Updater, live: usize, busy: usize) {
    if updater.offer.is_none() {
        return;
    }
    let ctx = ui.ctx().clone();
    let label = if updater.ready() {
        tr(&ctx, "更新已准备好", "Update ready")
    } else if updater.progress().is_some() {
        tr(&ctx, "正在下载更新", "Downloading update")
    } else {
        tr(&ctx, "有新版本可用", "Update available")
    };
    let response = ui.add_sized(
        [chrome::CONTROL, chrome::CONTROL],
        egui::Button::new("").frame(false).selected(updater.open),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let center = response.rect.center();
    if updater.open {
        ui.painter()
            .rect_filled(response.rect, chrome::TOOL_RADIUS, chrome::SELECTED);
    }
    ui.painter().rect_filled(
        response.rect,
        chrome::TOOL_RADIUS,
        chrome::tool_fill(&response),
    );
    ui.painter().circle_filled(center, 9.0, chrome::COMPLETED);
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        "\u{eaa1}",
        FontId::new(13.0, FontFamily::Name("codicons".into())),
        appearance::TERMINAL_BG,
    );
    if response.clicked() {
        updater.open = !updater.open;
        if updater.open {
            updater.check_now(&ctx);
        }
    }
    let Some(offer) = &updater.offer else { return };
    if !updater.open {
        response.clone().on_hover_text(label);
    }
    let progress = updater.progress();
    let ready = updater.ready();
    let width = (ctx.content_rect().width() - 48.0).clamp(210.0, 332.0);
    let confirmed = egui::Popup::from_response(&response)
        .open_bool(&mut updater.open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(6.0)
        .width(width)
        .frame(ai_terminal::dialogs::popup_frame(ui.style()).inner_margin(16))
        .show(|ui| {
            ui.set_width(width);
            let mut body = egui::TextStyle::Body.resolve(ui.style());
            body.family = FontFamily::Monospace;
            ui.style_mut().override_font_id = Some(body);
            let title = if ready {
                tr(&ctx, "更新已准备好", "Update ready")
            } else if progress.as_ref().is_some_and(|p| p.verifying || p.fraction() >= 1.0) {
                tr(&ctx, "正在校验更新", "Verifying update")
            } else if progress.is_some() {
                tr(&ctx, "正在下载更新", "Downloading update")
            } else {
                tr(&ctx, "发现新版本", "Update available")
            };
            ui.label(RichText::new(title).monospace().size(16.0).strong());
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} {}", tr(&ctx, "当前", "Current"), updater.current))
                    .color(chrome::SECONDARY));
                ui.label(RichText::new("→").color(chrome::SECONDARY));
                ui.label(RichText::new(format!("{} {}", tr(&ctx, "新版", "New"), offer.version)).strong());
            });
            if let Some(progress) = progress {
                download_progress(ui, &progress);
                ctx.request_repaint_after(Duration::from_millis(500));
                return false;
            }
            if let Some(bytes) = offer.package_bytes() {
                ui.label(format!("{} {:.1} MiB", tr(&ctx, "更新包", "Package"), bytes as f64 / 1048576.0));
            }
            let notes = offer.notes(ai_terminal::i18n::locale(&ctx));
            if !notes.is_empty() {
                ui.add_space(4.0);
                ui.label(notes);
            }
            ui.separator();
            if ready {
                ui.label(RichText::new(tr(&ctx,
                    "重启会关闭运行中的终端。已保存的会话和对话历史保留，未发送输入及正在执行的任务可能中断。",
                    "Restart closes running terminals. Saved sessions and history remain; unsent input and active tasks may be interrupted.",
                )).size(13.0).color(chrome::SECONDARY));
                ui.label(format!("{}: {live} · {}: {busy}", tr(&ctx, "已启动终端", "Open terminals"), tr(&ctx, "运行或等待中", "Working or waiting")));
            } else {
                ui.label(RichText::new(tr(&ctx,
                    "先下载并校验，不会关闭会话。完成后由你决定何时重启。",
                    "Download and verify first. Your sessions stay open until you choose to restart.",
                )).size(13.0).color(chrome::SECONDARY));
            }
            if updater.error.is_some() {
                ui.colored_label(chrome::FAILED, tr(&ctx, "更新失败，可以重试。", "Update failed. You can retry."));
            }
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ai_terminal::dialogs::body(ui);
                let action = if ready {
                    tr(&ctx, "立即重启", "Restart now")
                } else {
                    tr(&ctx, "下载更新", "Download update")
                };
                let confirm = ui.add(chrome::primary_button(action)).clicked();
                if ui.add(egui::Button::new(tr(&ctx, "稍后", "Later")).frame(false)).clicked() {
                    ui.close();
                }
                confirm
            }).inner
        })
        .is_some_and(|popup| popup.inner);
    if confirmed {
        if ready {
            updater.request_restart(&ctx);
        } else {
            updater.start(&ctx);
        }
    }
}

fn download_progress(ui: &mut egui::Ui, progress: &DownloadProgress) {
    progress_bar(ui, progress.fraction());
    if progress.total == 0 {
        return;
    }
    ui.label(format!(
        "{:.1} / {:.1} MiB",
        progress.received as f64 / 1048576.0,
        progress.total as f64 / 1048576.0
    ));
    let speed = progress.bytes_per_second();
    if !progress.verifying && speed > 0.0 && progress.received < progress.total {
        let remaining = ((progress.total - progress.received) as f64 / speed).ceil() as u64;
        ui.label(format!(
            "{:.1} KiB/s · {} {remaining} s",
            speed / 1024.0,
            tr(ui.ctx(), "预计剩余", "ETA")
        ));
    }
}

fn progress_bar(ui: &mut egui::Ui, fraction: f32) {
    // Reserve space for the widest percentage at the current text size.
    let size = egui::WidgetText::from(RichText::new("100%").monospace())
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size();
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), size.y), layout, |ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let percent = RichText::new(format!("{}%", (fraction * 100.0) as u32)).monospace();
        ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
            .add(egui::Label::new(percent).extend());
        ui.add(
            egui::ProgressBar::new(fraction)
                .fill(chrome::WORKING)
                .desired_height(6.0),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_terminal::i18n::{self, Language};

    #[test]
    fn download_details_show_progress_without_mirror_names() {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        let mut progress = DownloadProgress::default();
        for (language, eta) in [(Language::ZhCn, "预计剩余"), (Language::En, "ETA")] {
            i18n::apply(&ctx, language);
            for source in ["gitee.com", "github.com", ""] {
                progress.source = source;
                progress.received = 4 * 1024 * 1024;
                progress.total = 16 * 1024 * 1024;
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    download_progress(ui, &progress);
                });
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(labels.len(), 3, "{labels:?}");
                assert!(labels.contains(&"25%"));
                assert!(labels.contains(&"4.0 / 16.0 MiB"));
                assert!(
                    labels
                        .iter()
                        .any(|s| s.contains("KiB/s") && s.contains(eta))
                );
            }
        }
    }

    #[test]
    fn update_percentage_stays_visible_without_resizing_the_track() {
        for (zoom, width) in [(1.01, 332.0), (2.0, 210.0)] {
            let ctx = egui::Context::default();
            appearance::setup(&ctx);
            ctx.set_zoom_factor(zoom);
            let mut baseline = None;
            for (fraction, expected) in [(0.0, "0%"), (0.05, "5%"), (0.61, "61%"), (1.0, "100%")] {
                let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.allocate_ui(egui::vec2(width, 160.0), |ui| {
                        let mut body = egui::TextStyle::Body.resolve(ui.style());
                        body.family = FontFamily::Monospace;
                        ui.style_mut().override_font_id = Some(body);
                        progress_bar(ui, fraction);
                    });
                });
                let (track, percentage) = (
                    output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect) if rect.rect.height() == 6.0 => Some(rect.rect),
                        _ => None,
                    }),
                    output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text().trim() == expected => {
                            Some((text.visual_bounding_rect(), shape.clip_rect))
                        }
                        _ => None,
                    }),
                );
                let track = track.expect("download track");
                assert!(
                    track.bottom() < 32.0,
                    "download row consumed the available height"
                );
                let (text, clip) = percentage.expect("download percentage");
                assert!(clip.contains_rect(text), "{expected} is clipped at {zoom}");
                assert!(
                    text.left() >= track.right(),
                    "{expected} overlaps the track"
                );
                let baseline = baseline.get_or_insert(track);
                assert_eq!(track, *baseline, "track moved at {zoom} for {expected}");
            }
        }
    }
}
