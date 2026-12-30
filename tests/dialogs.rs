#![cfg(windows)]
use ai_terminal::{
    appearance, chrome, dialogs,
    i18n::{self, Language},
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

fn text_rect(output: &egui::FullOutput, text: &str) -> Option<Rect> {
    fn find(shape: &egui::Shape, text: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == text => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, text))
}

#[test]
fn common_windows_fit_the_dialog_width() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for zoom in [1., 1.33] {
            ctx.set_zoom_factor(zoom);
            for viewport in [900., 484., 483., 268.] {
                for settings in [false, true] {
                    let mut rect = Rect::NOTHING;
                    for _ in 0..3 {
                        let _ = ctx.run_ui(
                            egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(
                                    Pos2::ZERO,
                                    egui::vec2(viewport, 1200.),
                                )),
                                ..Default::default()
                            },
                            |_| {
                                let id = if settings {
                                    let mut open = true;
                                    ai_terminal::settings::show(
                                        &ctx,
                                        &mut open,
                                        &mut Default::default(),
                                    );
                                    "app-settings-window"
                                } else {
                                    dialogs::confirm(
                                        &ctx,
                                        "test-confirm",
                                        "Confirm",
                                        &"路径-and-name".repeat(16),
                                        dialogs::ActionLabel::Normal("OK"),
                                    );
                                    "test-confirm"
                                };
                                rect = ctx.memory(|m| m.area_rect(egui::Id::new(id))).unwrap();
                            },
                        );
                    }
                    let width = if settings {
                        (viewport - 64.).clamp(200., 480.)
                    } else {
                        dialogs::content_width(&ctx)
                    };
                    assert!(
                        (rect.width() - (width + 34.)).abs() <= 1.,
                        "{language:?} {zoom} {settings} {width} {rect:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn rename_requires_a_nonempty_name_and_preserves_unicode_when_saved() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let _renderer = egui_term::TextRendererSession::new(&ctx);
    let mut open = true;
    let mut name = String::new();
    let mut tick = 0;
    let mut frame = |events: Vec<Event>, name: &mut String| {
        tick += 1;
        let mut submitted = false;
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 650.0))),
                time: Some(tick as f64 * 0.1),
                events,
                ..Default::default()
            },
            |_| {
                submitted = dialogs::rename(&ctx, &mut open, name);
            },
        );
        (output, submitted)
    };
    frame(vec![], &mut name);
    let (out, _) = frame(vec![], &mut name);
    let point = text_rect(&out, "Save").unwrap().center();
    let pointer = |pressed| {
        vec![
            Event::PointerMoved(point),
            Event::PointerButton {
                pos: point,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    frame(pointer(true), &mut name);
    assert!(!frame(pointer(false), &mut name).1);
    name = "AI终端 👩🏽‍💻 ❤️".into();
    frame(vec![], &mut name);
    frame(pointer(true), &mut name);
    assert!(frame(pointer(false), &mut name).1);
    assert_eq!(name, "AI终端 👩🏽‍💻 ❤️");
}

#[test]
fn confirmation_actions_return_only_the_clicked_choice() {
    for (label, expected) in [("Quit", true), ("Cancel", false)] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, Language::En);
        let mut choice = None;
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 650.0))),
                    ..Default::default()
                },
                |_| {
                    choice = dialogs::confirm(
                        &ctx,
                        "fixture-confirm",
                        "Quit ai-terminal?",
                        "Terminal sessions will close.",
                        dialogs::ActionLabel::Danger("Quit"),
                    );
                },
            )
        };
        frame(vec![]);
        let output = frame(vec![]);
        let pos = text_rect(&output, label).unwrap().center();
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(choice, Some(expected));
    }
}

#[test]
fn primary_secondary_and_icon_buttons_change_paint_without_moving() {
    for language in [Language::ZhCn, Language::En] {
        for scale in [1.0, 1.33, 1.5] {
            let ctx = egui::Context::default();
            appearance::setup(&ctx);
            ctx.set_zoom_factor(scale);
            i18n::apply(&ctx, language);
            let locale = language.resolve();
            let labels = [locale.text("保存", "Save"), locale.text("取消", "Cancel")];
            let frame = |events| {
                let mut buttons = None;
                let out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        dialogs::body(ui);
                        ui.horizontal(|ui| {
                            let size = [104., chrome::CONTROL];
                            buttons = Some([
                                ui.add_sized(size, chrome::primary_button(labels[0])),
                                ui.add_sized(size, egui::Button::new(labels[1])),
                                chrome::icon_button(
                                    ui,
                                    egui::Id::new("close"),
                                    chrome::ActionIcon::Close,
                                    locale.text("关闭", "Close"),
                                ),
                            ]);
                        });
                    },
                );
                let responses = buttons.unwrap();
                let geometry = responses.each_ref().map(|r| (r.rect, r.interact_rect));
                let clicks = responses.map(|r| r.clicked());
                let labels = labels.map(|text| text_rect(&out, text).unwrap());
                let icon = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::LineSegment { points, .. }
                            if geometry[2].0.contains(points[0]) =>
                        {
                            Some(*points)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(icon.len(), 2);
                let fills = geometry.map(|(rect, _)| {
                    out.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect.contains(rect.center())
                                && r.rect.width() <= rect.width() + 1. =>
                        {
                            Some(r.fill)
                        }
                        _ => None,
                    })
                });
                ((geometry, labels, icon), clicks, fills)
            };
            frame(vec![]);
            let (baseline, _, idle) = frame(vec![]);
            let [(primary, _), (secondary, _), _] = baseline.0;
            assert_eq!(primary.y_range(), secondary.y_range());
            assert_eq!(secondary.left() - primary.right(), chrome::GAP);
            assert_eq!(idle[0], Some(chrome::PRIMARY));
            assert_ne!(idle[0], idle[1]);
            for index in [0, 1, 2, 1, 0] {
                let pos = baseline.0[index].1.center();
                let event = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let mut hover = None;
                for (step, events) in [
                    vec![Event::PointerMoved(pos)],
                    vec![],
                    vec![event(true)],
                    vec![event(false)],
                    vec![Event::PointerGone],
                ]
                .into_iter()
                .enumerate()
                {
                    let (geometry, clicks, fills) = frame(events);
                    assert_eq!(
                        geometry, baseline,
                        "{language:?} {scale} {index} step {step}"
                    );
                    assert_eq!(clicks, std::array::from_fn(|i| i == index && step == 3));
                    if step == 1 {
                        assert_ne!(fills[index], idle[index]);
                        hover = fills[index];
                    } else if step == 2 {
                        assert_ne!(fills[index], hover);
                    }
                }
            }
        }
    }
}

#[test]
fn dialog_actions_keep_their_order_and_targets_when_stacked_or_inline() {
    use dialogs::ActionLabel::{Danger, Normal, Primary};
    for language in [Language::ZhCn, Language::En] {
        let locale = language.resolve();
        let labels = [
            locale.text("保存", "Save"),
            locale.text("不保存", "Don't save"),
            locale.text("取消", "Cancel"),
        ];
        for zoom in [1.0, 1.33] {
            let ctx = egui::Context::default();
            appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(zoom);
            for width in [360., 200., 360.] {
                let frame = |events| {
                    let mut choice = None;
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            dialogs::body(ui);
                            choice = dialogs::actions(
                                ui,
                                [
                                    (Primary(labels[0]), 0),
                                    (Danger(labels[1]), 1),
                                    (Normal(labels[2]), 2),
                                ],
                            );
                        },
                    );
                    let geometry = labels.map(|label| {
                        let text = text_rect(&out, label).unwrap();
                        let button = out
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Rect(r)
                                    if r.rect.contains_rect(text)
                                        && (r.rect.height() - dialogs::FIELD_HEIGHT).abs()
                                            < 1.0 =>
                                {
                                    Some(r.rect)
                                }
                                _ => None,
                            })
                            .unwrap();
                        assert!(button.width() <= width + 1.);
                        assert!((button.center().x - text.center().x).abs() < 1.);
                        (button, text)
                    });
                    (geometry, choice)
                };
                frame(vec![]);
                let (layout, _) = frame(vec![]);
                for pair in layout.windows(2) {
                    let (a, b) = (pair[0].0, pair[1].0);
                    if width == 200. {
                        assert_eq!(a.x_range(), b.x_range());
                        assert!((a.width() - width).abs() < 1.);
                        assert!((b.top() - a.bottom() - dialogs::GAP).abs() < 1.);
                    } else {
                        assert_eq!(a.y_range(), b.y_range());
                        assert!((a.left() - b.right() - dialogs::GAP).abs() < 1.);
                    }
                }
                for index in [0, 1, 2, 1, 0] {
                    let pos = layout[index].0.left_center() + egui::vec2(3., 0.);
                    let button = |pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    let outside = egui::pos2(width + 16., pos.y);
                    for event in [
                        Event::PointerMoved(pos),
                        button(true),
                        Event::PointerMoved(outside),
                        Event::PointerButton {
                            pos: outside,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                        Event::PointerGone,
                    ] {
                        assert_eq!(frame(vec![event]), (layout, None));
                    }
                    for (event, expected) in [
                        (Event::PointerMoved(pos), None),
                        (button(true), None),
                        (button(false), Some(index)),
                        (Event::PointerGone, None),
                    ] {
                        assert_eq!(
                            frame(vec![event]),
                            (layout, expected),
                            "{language:?} {zoom} {width}"
                        );
                    }
                }
            }
        }
    }
}
