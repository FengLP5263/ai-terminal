//! Immediate, auto-saved preferences in a scoped native workbench form.
use crate::{
    appearance, chrome, dialogs,
    font_choice::FontChoice,
    i18n::{self, Language},
    model::{GitDiffLayout, UiSettings},
};
use egui::{Align, Color32, Layout, Response, RichText, Stroke, StrokeKind};

const SWITCH_WIDTH: f32 = 36.0;

fn switch(ui: &mut egui::Ui, key: &str, value: &mut bool) -> Response {
    // Keep the entire field height clickable without stretching the track.
    let (_, hit) = ui.allocate_space(egui::vec2(SWITCH_WIDTH, dialogs::FIELD_HEIGHT));
    let id = egui::Id::new(("settings-switch", key));
    let mut response = ui.interact(hit, id, egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, "")
    });

    let track = egui::Rect::from_center_size(hit.center(), egui::vec2(hit.width(), 20.0));
    let (fill, thumb) = if *value {
        (Color32::WHITE, Color32::BLACK)
    } else {
        (Color32::BLACK, Color32::WHITE)
    };
    let outline = if response.is_pointer_button_down_on() {
        Color32::from_gray(175)
    } else if response.hovered() || response.has_focus() {
        thumb
    } else if *value {
        fill
    } else {
        Color32::from_gray(125)
    };
    let painter = ui.painter();
    painter.rect(
        track,
        10,
        fill,
        Stroke::new(1.0, outline),
        StrokeKind::Inside,
    );
    let x = if *value {
        track.right() - 10.0
    } else {
        track.left() + 10.0
    };
    painter.circle_filled(egui::pos2(x, track.center().y), 7.0, thumb);
    if response.has_focus() {
        painter.rect_stroke(
            track.expand(2.0),
            12,
            Stroke::new(1.0, Color32::WHITE),
            StrokeKind::Outside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn percentage_slider(
    ui: &mut egui::Ui,
    width: f32,
    enabled: bool,
    percent: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> Response {
    if !enabled {
        ui.disable();
    }
    appearance::text_input_style(ui);
    // Reserve the value column even at 0%, so dragging never moves the rail.
    let slider = ui
        .scope(|ui| {
            let style = ui.style_mut();
            style.spacing.slider_width = width - 60.0;
            style.spacing.slider_rail_height = 3.0;
            style.spacing.interact_size.y = 18.0;
            style.visuals.selection.bg_fill = Color32::from_gray(230);
            let widgets = &mut style.visuals.widgets;
            widgets.inactive.corner_radius = 2.into();
            widgets.inactive.bg_fill = Color32::from_gray(68);
            widgets.inactive.fg_stroke = Stroke::new(2.5, Color32::from_gray(240));
            for state in [&mut widgets.hovered, &mut widgets.active] {
                state.bg_fill = Color32::WHITE;
                state.fg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::Slider::new(percent, range.clone())
                    .show_value(false)
                    .trailing_fill(true)
                    .step_by(1.0)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        })
        .inner;

    let value = ui
        .with_layout(Layout::right_to_left(Align::Center), |ui| {
            let style = ui.style_mut();
            style.spacing.interact_size = egui::vec2(12.0, 26.0);
            style.spacing.button_padding = egui::vec2(5.0, 2.0);
            let widgets = &mut style.visuals.widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            for state in [&mut widgets.hovered, &mut widgets.active] {
                state.weak_bg_fill = Color32::from_gray(44);
                state.bg_stroke = Stroke::NONE;
            }
            ui.add(
                egui::DragValue::new(percent)
                    .range(range)
                    .speed(1.0)
                    .fixed_decimals(0)
                    .custom_formatter(|value, _| format!("{value:.0}%"))
                    .custom_parser(|text| {
                        text.trim()
                            .trim_end_matches('%')
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.is_finite())
                    }),
            )
        })
        .inner;
    slider | value
}

fn section(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title).size(13.0).weak());
    contents(ui);
}
fn divider(ui: &mut egui::Ui) {
    ui.add(egui::Separator::default().spacing(dialogs::GAP));
}

fn row(
    ui: &mut egui::Ui,
    label: &str,
    field_width: Option<f32>,
    control: impl FnOnce(&mut egui::Ui, f32) -> Response,
) {
    let width = ui.available_width();
    if let Some(controls) = field_width {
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
        let pasted = locale.text("粘贴图片预览", "Pasted image previews");
        let floating = locale.text("置顶状态浮窗", "Always-on-top status bar");
        let transparency = locale.text("背景透明度", "Background transparency");
        let measure = |label: &str| {
            let font = egui::TextStyle::Body.resolve(ui.style());
            ui.painter().layout_no_wrap(label.to_owned(), font, chrome::TEXT).size().x.ceil()
        };
        // Reserve a common label column. On narrow screens only switches need
        // to fit beside their labels, aligned to the right edge of the fields.
        let switch_labels = measure(pasted).max(measure(floating)) + dialogs::GAP;
        let labels = switch_labels.max(measure(transparency) + dialogs::GAP);
        let controls = (width * 0.60).floor().min(width - labels);
        let fields = (width >= 420.0 && controls >= 200.0).then_some(controls);
        let switches = fields.or((width >= switch_labels + SWITCH_WIDTH).then_some(SWITCH_WIDTH));
        section(ui, locale.text("外观", "Appearance"), |ui| {
            row(
                ui,
                locale.text("界面语言", "Interface language"),
                fields,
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
                fields,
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
        divider(ui);
        section(ui, locale.text("终端", "Terminal"), |ui| {
            row(ui, pasted, switches, |ui, _| {
                switch(ui, "pasted-image-preview", &mut preferences.pasted_image_preview)
                    .on_hover_text(locale.text(
                        "粘贴时显示图片缩略图，附件仍由 CLI 管理；删除附件请使用 CLI 的输入编辑功能。",
                        "Show thumbnails of pasted images. Attachments remain managed by the CLI; remove them using its input editor.",
                    ))
            });
        });
        divider(ui);
        section(ui, "Git", |ui| {
            row(ui, locale.text("差异视图", "Diff view"), fields, |ui, width| {
                let label = |layout| match layout {
                    GitDiffLayout::SideBySide => locale.text("并排", "Side by side"),
                    GitDiffLayout::Inline => locale.text("行内", "Inline"),
                };
                let combo = egui::ComboBox::from_id_salt("git-diff-layout")
                    .width(width)
                    .selected_text(label(preferences.git_diff_layout));
                chrome::scrollable_combo(ui, combo, |ui| {
                    for layout in [GitDiffLayout::SideBySide, GitDiffLayout::Inline] {
                        ui.selectable_value(&mut preferences.git_diff_layout, layout, label(layout));
                    }
                })
            });
        });
        divider(ui);
        section(ui, locale.text("浮窗", "Floating bar"), |ui| {
            row(
                ui,
                floating, switches,
                |ui, _| switch(ui, "floating-enabled", &mut preferences.floating_enabled),
            );
            row(ui, locale.text("浮窗边框", "Floating border"), switches, |ui, _| {
                if !preferences.floating_enabled {
                    ui.disable();
                }
                switch(ui, "floating-border", &mut preferences.floating_border)
            });
            row(ui, locale.text("浮窗缩放", "Floating bar scale"), fields, |ui, width| {
                let mut scale = (preferences.floating_scale * 100.0).round();
                let response = percentage_slider(
                    ui, width, preferences.floating_enabled, &mut scale,
                    UiSettings::MIN_ZOOM * 100.0..=UiSettings::MAX_ZOOM * 100.0,
                );
                if response.changed() {
                    preferences.floating_scale = scale / 100.0;
                }
                response
            });
            row(ui, transparency, fields, |ui, width| {
                let mut transparency = ((1.0 - preferences.floating_opacity) * 100.0).round();
                let response = percentage_slider(
                    ui, width, preferences.floating_enabled, &mut transparency, 0.0..=100.0,
                ).on_hover_text(locale.text(
                    "0% 为不透明，100% 为背景完全透明。头像、状态标记和已开启的边框保持可见。",
                    "0% is opaque. At 100% the background is fully transparent. Avatars, status badges and the enabled border stay visible.",
                ));
                if response.changed() {
                    preferences.floating_opacity = UiSettings::normalize_floating_opacity(1.0 - transparency / 100.0);
                }
                response
            });

        });
        if let Some(diagnostics) = diagnostics {
            divider(ui);
            let label = dialogs::ActionLabel::Normal(locale.text("运行诊断", "Runtime diagnostics"));
            if dialogs::actions(ui, [(label, ())]).is_some() {
                *diagnostics = true;
            }
        }
    });
    before != *preferences
}
