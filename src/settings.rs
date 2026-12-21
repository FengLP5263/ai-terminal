//! Immediate, auto-saved preferences in a scoped native workbench form.
use crate::{
    appearance, chrome, dialogs,
    font_choice::FontChoice,
    i18n::{self, Language},
    model::UiSettings,
};
use egui::{Align, Color32, Layout, Response, RichText};

fn section(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title).strong());
    contents(ui);
}
fn row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui, f32) -> Response) {
    let width = ui.available_width();
    if width >= 420.0 {
        let controls = (width * 0.60).floor();
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(width, dialogs::FIELD_HEIGHT),
            egui::Sense::hover(),
        );
        let label_rect = egui::Rect::from_min_size(
            rect.min,
            egui::vec2(width - controls - dialogs::GAP, rect.height()),
        );
        let mut label_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("label", label))
                .max_rect(label_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let label_response = label_ui.label(label);
        let control_rect =
            egui::Rect::from_min_max(egui::pos2(rect.right() - controls, rect.top()), rect.max);
        let mut control_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("control", label))
                .max_rect(control_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        control(&mut control_ui, controls).labelled_by(label_response.id);
    } else {
        let label = ui.label(label);
        ui.allocate_ui_with_layout(
            egui::vec2(width, dialogs::FIELD_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                control(ui, width).labelled_by(label.id);
            },
        );
    }
}
pub fn show(ctx: &egui::Context, open: &mut bool, preferences: &mut UiSettings) -> bool {
    show_with_diagnostics(ctx, open, preferences, None)
}

pub fn show_with_diagnostics(
    ctx: &egui::Context,
    open: &mut bool,
    preferences: &mut UiSettings,
    diagnostics: Option<&mut bool>,
) -> bool {
    if !*open {
        return false;
    }
    let before = *preferences;
    let locale = i18n::locale(ctx);
    let width = (ctx.content_rect().width() - 64.0).clamp(200.0, 480.0);
    dialogs::window(
        egui::Id::new("app-settings-window"),
        locale.text("设置", "Settings"),
        open,
        width,
    )
    .show(ctx, |ui| {
        section(ui, locale.text("外观", "Appearance"), |ui| {
            row(
                ui,
                locale.text("界面语言", "Interface language"),
                |ui, width| {
                    let combo = egui::ComboBox::from_id_salt("language-preference")
                        .width(width)
                        .selected_text(preferences.language.label(locale));
                    chrome::scrollable_combo(ui, combo, |ui| {
                        for language in [Language::System, Language::ZhCn, Language::En] {
                            ui.selectable_value(
                                &mut preferences.language,
                                language,
                                language.label(locale),
                            );
                        }
                    })
                },
            );
            row(
                ui,
                locale.text("终端字体", "Terminal font"),
                |ui, width| {
                    let combo = egui::ComboBox::from_id_salt("terminal-font-preference")
                        .width(width)
                        .selected_text(preferences.terminal_font.family());
                    chrome::scrollable_combo(ui, combo, |ui| {
                        for choice in FontChoice::ALL {
                            let available = appearance::font_available(choice);
                            ui.add_enabled_ui(available, |ui| {
                                let label = if available {
                                    choice.family().to_owned()
                                } else {
                                    format!(
                                        "{} {}",
                                        choice.family(),
                                        locale.text("（未安装）", "(Not installed)")
                                    )
                                };
                                ui.selectable_value(
                                    &mut preferences.terminal_font,
                                    choice,
                                    label,
                                );
                            });
                        }
                    })
                },
            );
            if !appearance::font_available(preferences.terminal_font) {
                ui.label(
                    RichText::new(locale.text(
                        "所选字体未安装，当前使用默认字体。",
                        "The selected font is not installed. Using the default font.",
                    ))
                    .size(dialogs::SMALL_SIZE),
                );
            }
        });
        ui.add(egui::Separator::default().spacing(12.0));
        section(ui, locale.text("终端", "Terminal"), |ui| {
            row(ui, locale.text("粘贴图片预览", "Pasted image previews"), |ui, _| {
                ui.checkbox(&mut preferences.pasted_image_preview, locale.text("启用", "Enabled"))
                    .on_hover_text(locale.text(
                        "粘贴时显示图片缩略图，附件仍由 CLI 管理；删除附件请使用 CLI 的输入编辑功能。",
                        "Show thumbnails of pasted images. Attachments remain managed by the CLI; remove them using its input editor.",
                    ))
            });
        });
        ui.add(egui::Separator::default().spacing(12.0));
        section(ui, locale.text("HTML 交互预览", "Interactive HTML preview"), |ui| {
            row(ui, locale.text("网络访问", "Network access"), |ui, _| {
                ui.checkbox(&mut preferences.html_network_access, locale.text("允许联网", "Allow network access"))
            });
            ui.label(RichText::new(locale.text(
                "开启后，网页可加载外部资源、向服务器发送数据。更改此项会结束当前交互预览。",
                "Pages can load external resources and send data to servers. Changing this setting ends the current interactive preview.",
            )).size(dialogs::SMALL_SIZE).color(Color32::from_gray(178)));
        });
        ui.add(egui::Separator::default().spacing(12.0));
        section(ui, locale.text("浮窗", "Floating bar"), |ui| {
            row(
                ui,
                locale.text("置顶状态浮窗", "Always-on-top status bar"),
                |ui, _| {
                    ui.checkbox(
                        &mut preferences.floating_enabled,
                        locale.text("启用", "Enabled"),
                    )
                },
            );
            row(ui, locale.text("浮窗边框", "Floating border"), |ui, _| {
                ui.add_enabled(preferences.floating_enabled,
                    egui::Checkbox::new(&mut preferences.floating_border, locale.text("显示", "Show")))
            });
            row(
                ui,
                locale.text("浮窗缩放", "Floating bar scale"),
                |ui, width| {
                    ui.spacing_mut().slider_width = (width - 80.0).max(60.0);
                    ui.add_enabled(
                        preferences.floating_enabled,
                        egui::Slider::new(
                            &mut preferences.floating_scale,
                            UiSettings::MIN_ZOOM..=UiSettings::MAX_ZOOM,
                        )
                        .step_by(0.01)
                        .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 0.18 })
                        .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
                        .custom_parser(|text| {
                            text.trim()
                                .trim_end_matches('%')
                                .trim()
                                .parse::<f64>()
                                .ok()
                                .filter(|n| n.is_finite())
                                .map(|n| n / 100.0)
                        }),
                    )
                },
            );
            row(ui, locale.text("背景透明度", "Background transparency"), |ui, width| {
                ui.spacing_mut().slider_width = (width - 80.0).max(60.0);
                let mut transparency = ((1.0 - preferences.floating_opacity) * 100.0).round();
                let response = ui.add_enabled(preferences.floating_enabled,
                    egui::Slider::new(&mut transparency, 0.0..=100.0).step_by(1.0).custom_formatter(|value,_| format!("{value:.0}%")).custom_parser(|text| text.trim().trim_end_matches('%').trim().parse::<f64>().ok().filter(|v|v.is_finite()))
                    .handle_shape(egui::style::HandleShape::Rect { aspect_ratio: 0.18 }))
                    .on_hover_text(locale.text("0% 为不透明，100% 为背景完全透明。头像、状态标记和已开启的边框保持可见。", "0% is opaque; 100% makes the background fully transparent. Avatars, status badges and the enabled border stay visible."));
                if response.changed() { preferences.floating_opacity = UiSettings::normalize_floating_opacity(1.0 - transparency / 100.0); }
                response
            });
            ui.label(
                RichText::new(locale.text(
                    "与主窗口独立 · Ctrl + 滚轮调整",
                    "Independent of the main window · Ctrl+wheel",
                ))
                .size(dialogs::SMALL_SIZE)
                .color(Color32::from_gray(178)),
            );
        });
        if let Some(diagnostics) = diagnostics {
            ui.add(egui::Separator::default().spacing(12.0));
            if ui.button(locale.text("运行诊断", "Runtime diagnostics")).clicked() {
                *diagnostics = true;
            }
        }
    });
    before != *preferences
}
