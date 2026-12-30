use super::*;
pub(super) fn session(id: &str) -> Session {
    Session::new(ai_terminal::model::SessionSpec {
        id: id.into(),
        name: "same name".into(),
        directory: "same-directory".into(),
        agent: Agent::Codex,
        agent_session_id: None,
        color: None,
    })
}

#[test]
fn channel_labels_stay_put_on_hover_press_and_selection() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    let session = session("codex");
    for language in [Language::ZhCn, Language::En] {
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        for zoom in [0.88, 1.0, 1.33, 2.0] {
            ctx.set_zoom_factor(zoom);
            for width in [360., 344., 343., 280., 200.] {
                let mut chat = Gateway::default();
                chat.select(&session, Channel::Feishu);
                let mut frame = |events: Vec<Event>| {
                    let mut hits = [Rect::NOTHING; Channel::ALL.len()];
                    let hover = events.iter().find_map(|event| match event {
                        Event::PointerMoved(pos) => Some(*pos),
                        _ => None,
                    });
                    let mut height = 0.;
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            chat.content(ui, &ctx, std::slice::from_ref(&session), width);
                            hits = Channel::ALL.map(|channel| {
                                ui.read_response(ui.make_persistent_id(("im-channel", channel)))
                                    .unwrap()
                                    .rect
                            });
                            height = ui.min_rect().height();
                        },
                    );
                    let labels = Channel::ALL.map(|channel| {
                        out.shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Text(t)
                                    if t.galley.job.text == channel.label(&ctx) =>
                                {
                                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                                }
                                _ => None,
                            })
                            .unwrap()
                    });
                    let icons = Channel::ALL.map(|channel| {
                        let (image, _) = channel.item(&ctx);
                        let egui::ImageSource::Texture(texture) = image.source(&ctx) else {
                            panic!("missing channel texture");
                        };
                        out.shapes
                            .iter()
                            .find(|s| s.shape.texture_id() == texture.id)
                            .expect("channel icon")
                            .shape
                            .visual_bounding_rect()
                    });
                    if let Some(pos) = hover
                        && let Some(hit) = hits.iter().find(|rect| rect.contains(pos))
                    {
                        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Rect(r) if r.fill == chrome::TOOL_HOVER && r.rect.contains(pos) && hit.contains_rect(r.rect))));
                    }
                    let indicators = out
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.fill == chrome::WORKING && r.rect.height() == 2.0 =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    let active = hits[Gateway::index(chat.selected)];
                    assert_eq!(indicators.len(), 1);
                    assert_eq!(indicators[0].x_range(), active.x_range());
                    assert_eq!(indicators[0].bottom(), active.bottom());
                    ((labels, icons, hits, height), chat.selected)
                };
                frame(vec![]);
                let (layout, _) = frame(vec![]);
                let (labels, icons, hits, _) = layout;
                let wide = hits[0].top() == hits[2].top();
                if width == 360. || width <= 280. {
                    assert_eq!(wide, width == 360., "{language:?} {zoom} {width}");
                }
                for (i, rect) in hits.iter().enumerate() {
                    assert!(rect.contains_rect(icons[i]) && rect.contains_rect(labels[i]));
                    assert!(icons[i].right() < labels[i].left());
                    if wide {
                        assert!(
                            (rect.center().x - icons[i].union(labels[i]).center().x).abs() <= 1.
                        );
                    } else {
                        assert_eq!(icons[i].left(), icons[i % 2].left());
                        assert_eq!(labels[i].left(), labels[i % 2].left());
                    }
                }
                let mut selected = Channel::Feishu;
                let targets = Channel::ALL.into_iter().zip(labels);
                for (channel, label) in targets.clone().chain(targets.rev()) {
                    let pos = label.center();
                    let button = |pressed| Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    let outside = egui::pos2(width + 20., pos.y);
                    for event in [
                        Event::PointerMoved(pos),
                        button(true),
                        Event::PointerMoved(outside),
                        Event::PointerButton {
                            pos: outside,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                        Event::PointerGone,
                    ] {
                        assert_eq!(frame(vec![event]), (layout, selected));
                    }
                    for event in [
                        Event::PointerMoved(pos),
                        button(true),
                        button(false),
                        Event::PointerGone,
                    ] {
                        if matches!(event, Event::PointerButton { pressed: false, .. }) {
                            selected = channel;
                        }
                        assert_eq!(
                            frame(vec![event]),
                            (layout, selected),
                            "{language:?} {zoom} {width}"
                        );
                        assert_eq!(
                            frame(vec![]),
                            (layout, selected),
                            "{language:?} {zoom} {width}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn bot_fields_stay_centered_while_focus_moves_and_errors_appear() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, emath::GuiRounding};
    for language in [Language::ZhCn, Language::En] {
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.5), (360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            for channel in [Channel::Feishu, Channel::DingTalk, Channel::WeCom] {
                let mut g = Gateway::default();
                g.manage(channel);
                let frame = |g: &mut Gateway, events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            g.content(ui, &ctx, &[], width);
                        },
                    );
                    let mut tabs_bottom = 0.0_f32;
                    let mut boxes = vec![];
                    let mut focus = None;
                    for shape in out.shapes {
                        let egui::Shape::Rect(r) = shape.shape else {
                            continue;
                        };
                        if r.fill == chrome::WORKING || r.fill == chrome::BORDER {
                            tabs_bottom = tabs_bottom.max(r.rect.bottom());
                        }
                        if (r.rect.width() - width).abs() < 1.
                            && (r.rect.height() - chrome::CONTROL).abs() < 1.
                        {
                            if r.stroke.color == ai_terminal::appearance::INPUT_FOCUS {
                                assert!(r.stroke.width < 1.);
                                focus = Some(boxes.len());
                            }
                            boxes.push(r.rect.round_ui());
                        }
                    }
                    let [id, secret, action]: [_; 3] = boxes.try_into().unwrap();
                    assert!(tabs_bottom > 0.);
                    assert!(
                        ((id.top() - tabs_bottom) - (action.top() - secret.bottom())).abs() < 1.
                    );
                    ([id, secret, action], focus)
                };
                frame(&mut g, vec![]);
                let (layout, _) = frame(&mut g, vec![]);
                for index in [0, 1] {
                    let pos = layout[index].center();
                    let button = |pressed| Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    for event in [Event::PointerMoved(pos), button(true), button(false)] {
                        assert_eq!(frame(&mut g, vec![event]).0, layout);
                    }
                    assert_eq!(
                        frame(&mut g, vec![Event::PointerGone]),
                        (layout, Some(index))
                    );
                }
                g.channels[Gateway::index(channel)].stage = Stage::Failed(Error::Bot);
                assert_eq!(frame(&mut g, vec![]).0, layout);
            }
        }
    }
}

#[test]
fn saved_bot_fields_clear_only_on_release_and_never_render_secrets() {
    use ai_terminal::i18n::{self, Language};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            let mut shared_clear_rect = None;
            for channel in [Channel::Feishu, Channel::DingTalk, Channel::WeCom] {
                let dir = tempfile::tempdir().unwrap();
                let mut g = Gateway::default();
                g.manage(channel);
                let i = Gateway::index(channel);
                let chat = &mut g.channels[i];
                chat.profile = enterprise::Profile::open(dir.path(), channel);
                chat.profile.seed_test();
                chat.reset();
                let frame = |g: &mut Gateway, events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            g.content(ui, &ctx, &[], width);
                        },
                    );
                    let mut clear = None;
                    for shape in out.shapes {
                        if let egui::Shape::Text(t) = shape.shape {
                            let text = &t.galley.job.text;
                            assert!(!text.contains("private-secret"));
                            let r = t.galley.rect.translate(t.pos.to_vec2());
                            if text == tr(&ctx, "清除凭据", "Forget") {
                                clear = Some(r);
                            }
                            assert_ne!(text, tr(&ctx, "使用本机 CLI", "Use local CLI"));
                            assert_ne!(text, tr(&ctx, "本机加密保存", "Saved locally"));
                        }
                    }
                    clear
                };
                frame(&mut g, vec![]);
                let layout = frame(&mut g, vec![]);
                let rect = layout.unwrap();
                assert_eq!(*shared_clear_rect.get_or_insert(rect), rect);
                let pos = rect.center();
                let press = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for e in [
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerGone,
                    egui::Event::PointerMoved(pos),
                    press(true),
                ] {
                    assert_eq!(frame(&mut g, vec![e]), layout);
                    assert!(g.chat().profile.id().is_some());
                }
                frame(&mut g, vec![press(false)]);
                assert!(g.chat().profile.id().is_none());
                assert!(frame(&mut g, vec![egui::Event::PointerGone]).is_none());
                assert!(
                    enterprise::Profile::open(dir.path(), channel)
                        .id()
                        .is_none()
                );
            }
        }
    }
}

#[test]
fn wechat_login_has_no_cancel_and_only_buttons_act_on_click() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut session = running_session(&ctx, "chosen");
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            for stage in [
                Stage::Qr(qrcode::QrCode::new(b"offline").unwrap()),
                Stage::Scanned,
                Stage::Pin(false),
            ] {
                let mut g = Gateway::default();
                g.select(&session, Channel::Wechat);
                let (_updates, events) = mpsc::sync_channel(1);
                let (input, commands) = mpsc::sync_channel(1);
                let guard = Guard::default();
                g.channels[0].link = Some(Connection {
                    guard: guard.clone(),
                    updates: events,
                    input: Some(input),
                });
                g.channels[0].stage = stage;
                let verify = matches!(g.chat().stage, Stage::Pin(_));
                if verify {
                    g.channels[0].pin = "123456".into();
                }
                let label = match g.chat().stage {
                    Stage::Qr(_) => tr(&ctx, "微信扫码并确认", "Scan in WeChat"),
                    Stage::Scanned => tr(&ctx, "已扫码", "Scanned"),
                    Stage::Pin(_) => tr(&ctx, "验证", "Verify"),
                    _ => unreachable!(),
                };
                let frame = |g: &mut Gateway, events| {
                    let mut bounds = Rect::NOTHING;
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            g.content(ui, &ctx, std::slice::from_ref(&session), width);
                            bounds = ui.min_rect();
                        },
                    );
                    assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Text(t) if matches!(t.galley.job.text.as_str(), "取消" | "Cancel")
                    )));
                    let rect = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text == label => {
                                Some(t.galley.rect.translate(t.pos.to_vec2()))
                            }
                            _ => None,
                        })
                        .unwrap();
                    (bounds, rect)
                };
                frame(&mut g, vec![]);
                let layout = frame(&mut g, vec![]);
                if !verify {
                    assert!(
                        (layout.1.center().x - layout.0.center().x).abs() < 1.5,
                        "{label}: {layout:?}"
                    );
                }
                let pos = layout.1.center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for event in [
                    Event::PointerMoved(pos),
                    Event::PointerGone,
                    Event::PointerMoved(pos),
                    press(true),
                ] {
                    assert_eq!(frame(&mut g, vec![event]), layout);
                    assert!(g.chat().pending.is_none() && guard.check().is_ok());
                }
                assert_eq!(frame(&mut g, vec![press(false)]), layout);
                assert!(g.chat().pending.is_none());
                assert!(guard.check().is_ok());
                assert!(g.chat().routing.current().is_none());
                if verify {
                    assert_eq!(commands.try_recv().unwrap(), "123456");
                }
                assert!(commands.try_recv().is_err());
            }
        }
    }
    session.shutdown();
}

#[test]
fn channel_loading_keeps_the_dialog_and_action_in_place() {
    use ai_terminal::i18n::{self, Language};
    for language in [Language::ZhCn, Language::En] {
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        for zoom in [0.88, 1., 1.33] {
            ctx.set_zoom_factor(zoom);
            for width in [360., 320., 280., 200.] {
                let mut gateway = Gateway::default();
                let frame = |gateway: &mut Gateway| {
                    let mut bounds = egui::Rect::NOTHING;
                    let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        ui.set_width(width);
                        gateway.content(ui, &ctx, &[], width);
                        bounds = ui.min_rect();
                    });
                    let action = out.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if (r.rect.width() - width).abs() < 1.
                                && (r.rect.height() - chrome::CONTROL).abs() < 1.
                                && r.fill.b().saturating_sub(r.fill.r()) > 40 =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    });
                    (bounds, action)
                };
                frame(&mut gateway);
                let setup = frame(&mut gateway);
                assert!(setup.1.is_some());
                for channel in Channel::ALL {
                    gateway.manage(channel);
                    let i = Gateway::index(channel);
                    gateway.channels[i].credentials = enterprise::Credentials::sample();
                    let detail = format!("{channel:?} {language:?} {zoom} {width}");
                    assert_eq!(frame(&mut gateway), setup, "{detail}");
                    let _ = gateway.channels[i].credentials.take_for_connection();
                    gateway.channels[i].waiting_since = Some(-1.);
                    assert_eq!(frame(&mut gateway), setup, "waiting {detail}");
                    gateway.channels[i].waiting_since = None;
                    let result = if channel == Channel::Wechat {
                        Stage::Qr(qrcode::QrCode::new(b"offline-demo").unwrap())
                    } else {
                        Stage::Online
                    };
                    gateway.channels[i].stage = result;
                    assert_eq!(frame(&mut gateway).0, setup.0, "result {detail}");
                    if channel == Channel::Wechat {
                        gateway.channels[i].stage = Stage::Pin(true);
                        let before = frame(&mut gateway);
                        gateway.channels[i].waiting_since = Some(-1.);
                        assert_eq!(frame(&mut gateway), before, "verifying {detail}");
                        gateway.channels[i].waiting_since = None;
                    }
                    gateway.channels[i].stage = Stage::Failed(if channel == Channel::Wechat {
                        Error::Network
                    } else {
                        Error::Bot
                    });
                    assert_eq!(frame(&mut gateway), setup, "retry {detail}");
                }
            }
        }
    }
}

#[test]
fn connection_feedback_delays_the_spinner_but_locks_the_button_immediately() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    for language in [Language::ZhCn, Language::En] {
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        ctx.set_zoom_factor(1.33);
        let label = tr(&ctx, "获取微信二维码", "Get WeChat QR code");
        let progress = tr(&ctx, "正在获取二维码…", "Getting QR code…");
        let frame = |time, events, pending| {
            let mut clicked = false;
            let mut hit = Rect::NOTHING;
            let out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    dialogs::body(ui);
                    clicked = primary(ui, label, 360., true, pending);
                    hit = ui
                        .read_response(ui.make_persistent_id(("im-primary", label)))
                        .unwrap()
                        .rect;
                },
            );
            let caption = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos)),
                    _ => None,
                })
                .unwrap();
            let spinner = out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Path(_) if hit.contains_rect(s.shape.visual_bounding_rect())));
            (hit, caption, spinner, clicked)
        };
        frame(0., vec![], None);
        let idle = frame(0.01, vec![], None);
        let pos = idle.0.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(frame(0.02, vec![Event::PointerMoved(pos)], None), idle);
        assert_eq!(frame(0.03, vec![button(true)], None), idle);
        let mut release = idle.clone();
        release.3 = true;
        assert_eq!(frame(0.04, vec![button(false)], None), release);
        let busy = Some((0.04, progress));
        assert_eq!(frame(0.06, vec![button(true)], busy), idle);
        assert_eq!(frame(0.12, vec![button(false)], busy), idle);
        let (rect, (text, _), spinner, clicked) = frame(0.21, vec![], busy);
        assert_eq!(rect, idle.0);
        assert_eq!(text, progress);
        assert!(spinner && !clicked);
        assert_eq!(frame(0.4, vec![Event::PointerGone], None), idle);
    }
}

#[test]
fn codex_channels_share_a_thread_only_on_the_same_terminal() {
    let mut gateway = Gateway::default();
    let mut s = session("one");
    let thread = uuid::Uuid::new_v4().to_string();
    s.status.session_id = Some(thread.clone());
    gateway.select(&s, Channel::Wechat);
    assert_eq!(
        gateway
            .pinned_thread(gateway.choice.as_ref().unwrap())
            .as_deref(),
        Some(thread.as_str())
    );
    let binding = Binding::new(&s);
    assert!(binding.target(&uuid::Uuid::new_v4().to_string()).is_none());
    let target = binding.target(&thread).unwrap();
    gateway.channels[0].routing.bind(&s, target);
    s.status.session_id = None;
    gateway.select(&s, Channel::Feishu);
    assert_eq!(
        gateway
            .pinned_thread(gateway.choice.as_ref().unwrap())
            .as_deref(),
        Some(thread.as_str())
    );
    assert!(!gateway.thread_conflict(1, "one", &thread));
    assert!(gateway.thread_conflict(1, "one", "different"));
    gateway.select(&session("two"), Channel::DingTalk);
    assert!(
        gateway
            .pinned_thread(gateway.choice.as_ref().unwrap())
            .as_deref()
            .is_none()
    );
    assert!(gateway.thread_conflict(2, "two", &thread));
    assert!(!gateway.thread_conflict(2, "two", "different"));
    gateway.channels[0].pause();
    assert!(!gateway.thread_conflict(2, "two", &thread));
}

pub(super) fn running_session(ctx: &egui::Context, id: &str) -> Session {
    let mut s = session(id);
    s.spec.agent = Agent::Claude;
    s.status.activity = Activity::Idle;
    s.status.session_id = Some(id.into());
    s.status.last_event = Some("SessionStart".into());
    s.backend = Some(
        egui_term::TerminalBackend::new(
            120,
            ctx.clone(),
            mpsc::channel().0,
            egui_term::BackendSettings {
                shell: "cmd.exe".into(),
                args: vec!["/d".into(), "/q".into()],
                ..Default::default()
            },
        )
        .unwrap(),
    );
    s
}

#[test]
fn only_the_live_forwarding_destination_has_a_channel_badge() {
    let ctx = egui::Context::default();
    let mut s = running_session(&ctx, "a");
    let other = running_session(&ctx, "b");
    let mut gateway = Gateway::default();
    for channel in Channel::ALL {
        s.spec.agent = Agent::Codex;
        s.status.session_id = None;
        let binding = Binding::new(&s);
        let target = binding.target(&uuid::Uuid::new_v4().to_string()).unwrap();
        let i = Gateway::index(channel);
        gateway.channels[i].stage = Stage::Online;
        assert!(gateway.channels_for(&s).is_empty());
        gateway.channels[i].routing.bind(&s, target);
        let route = gateway.channels[i].routing.current().unwrap();
        assert_eq!(gateway.channels_for(&s), [channel]);
        assert!(gateway.channels_for(&other).is_empty());
        s.generation.push('x');
        assert!(gateway.channels_for(&s).is_empty());
        gateway.channels[i].pause();
        assert!(!route.active());
        assert!(gateway.channels_for(&s).is_empty());
        gateway.channels[i]
            .routing
            .bind(&other, Target::Composer(".".into()));
        let local = gateway.channels[i].routing.current().unwrap();
        assert_eq!(gateway.channels_for(&other), [channel]);
        local.guard.cancel();
        assert!(gateway.channels_for(&other).is_empty());
        gateway.channels[i].pause();
    }
    s.shutdown();
    let mut other = other;
    other.shutdown();
}

#[test]
fn cli_lists_the_same_targets_and_rejects_a_stale_codex_selection() {
    use ai_terminal::control::ImCommand;
    let ctx = egui::Context::default();
    let mut sessions = [
        running_session(&ctx, "codex"),
        running_session(&ctx, "live"),
    ];
    sessions[0].spec.agent = Agent::Codex;
    sessions[0].status.session_id = None;
    let thread = uuid::Uuid::new_v4().to_string();
    let channel = Channel::Feishu;
    let mut g = Gateway::default();
    let binding = Binding::new(&sessions[0]);
    let item = codex::Candidate {
        id: thread.clone(),
        name: None,
        resumed_in: Some("other-project".into()),
    };
    g.cli_threads = threads::Picker::fixture(vec![binding], vec![vec![item]]);
    let list = ImCommand::Targets { channel };
    assert!(!list.changes_state());
    let result = g.control(&list, &sessions, &ctx).unwrap();
    assert_eq!(result["targets"].as_array().unwrap().len(), 2);
    assert_eq!(result["targets"][0]["thread_id"], thread);
    assert_eq!(result["targets"][0]["directory"], "other-project");
    assert_eq!(result["targets"][1]["session_id"], "live");
    assert!(result["targets"][1]["thread_id"].is_null());
    let bind = ImCommand::Bind {
        channel,
        id: "codex".into(),
        thread: Some(thread.clone()),
    };
    assert!(bind.changes_state());
    assert!(g.control(&bind, &sessions[..1], &ctx).is_err());
    let i = Gateway::index(channel);
    g.channels[i].stage = Stage::Online;
    let target = Binding::new(&sessions[0]).target(&thread).unwrap();
    g.channels[i].routing.bind(&sessions[0], target);
    assert_eq!(
        g.control(&bind, &sessions[..1], &ctx).unwrap()["state"],
        "already_bound"
    );
    let status = g.control(&ImCommand::Status, &[], &ctx).unwrap();
    assert_eq!(status["channels"][i]["thread_id"], thread);
    assert_eq!(g.codex_caller(&thread, &sessions).unwrap(), 0);
    assert!(g.codex_caller("other", &sessions).is_err());
    sessions[0].codex_thread = Some(uuid::Uuid::new_v4().to_string());
    assert!(g.control(&bind, &sessions[..1], &ctx).is_err());
    assert!(g.channels[i].pending.is_none());
    assert!(!g.open);
    for s in &mut sessions {
        s.shutdown();
    }
}

#[test]
fn cli_profile_management_respects_unsaved_edits_and_active_connections() {
    use ai_terminal::control::ImCommand;
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let channel = Channel::Feishu;
    let i = Gateway::index(channel);
    let mut g = Gateway::new(dir.path());
    let forget = ImCommand::Forget { channel };
    let reconnect = ImCommand::Reconnect { channel };
    assert!(g.control(&reconnect, &[], &ctx).is_err());
    let sealed =
        ai_terminal::user_protection::protect(br#"["feishu",{"id":"demo","secret":"test"}]"#, true)
            .unwrap();
    assert!(enterprise::Credentials::from_cli(channel, &sealed).is_some());
    assert!(enterprise::Credentials::from_cli(Channel::WeCom, &sealed).is_none());
    g.channels[i].profile.seed_test();
    g.channels[i].credentials = enterprise::Credentials::sample();
    assert!(g.control(&reconnect, &[], &ctx).is_err());
    assert!(g.control(&forget, &[], &ctx).is_err());
    g.channels[i].reset();
    g.channels[i].stage = Stage::Online;
    assert!(g.control(&forget, &[], &ctx).is_err());
    let status = g.control(&ImCommand::Status, &[], &ctx).unwrap();
    assert_eq!(status["channels"][i]["saved"], true);
    assert!(!status.to_string().contains("demo-bot"));
    g.channels[i].reset();
    assert_eq!(g.control(&forget, &[], &ctx).unwrap()["state"], "forgotten");
    assert!(
        enterprise::Profile::open(dir.path(), channel)
            .id()
            .is_none()
    );
}

#[test]
fn channels_share_one_session_and_have_independent_pause_state() {
    use ai_terminal::control::ImCommand;
    let ctx = egui::Context::default();
    let mut session = running_session(&ctx, "shared");
    let mut gateway = Gateway::default();
    let mut workers = Vec::new();
    for channel in Channel::ALL {
        let i = Gateway::index(channel);
        gateway.channels[i].stage = Stage::Online;
        gateway
            .control(
                &ImCommand::Route {
                    channel,
                    id: session.spec.id.clone(),
                    thread: None,
                },
                std::slice::from_ref(&session),
                &ctx,
            )
            .unwrap();
        let binding = gateway.choice.clone().unwrap();
        let chat = &mut gateway.channels[i];
        assert!(chat.routing.current().is_none());
        let (updates, rx) = mpsc::sync_channel(8);
        let (tx, input) = mpsc::sync_channel(1);
        chat.link = Some(Connection {
            guard: Guard::default(),
            updates: rx,
            input: Some(tx),
        });
        let bind = ImCommand::Bind {
            channel,
            id: binding.id.clone(),
            thread: None,
        };
        let applied = gateway
            .control(&bind, std::slice::from_ref(&session), &ctx)
            .unwrap();
        assert_eq!(applied["state"], "validating");
        let chat = &mut gateway.channels[i];
        let deadline = Instant::now() + Duration::from_secs(3);
        while chat.pending.is_some() {
            assert!(Instant::now() < deadline);
            chat.tick(std::slice::from_mut(&mut session), &ctx, None);
            std::thread::yield_now();
        }
        assert!(!chat.route_error);
        workers.push(Worker {
            routing: chat.routing.clone(),
            guard: Guard::default(),
            updates,
            input,
            ctx: ctx.clone(),
        });
    }
    assert_eq!(gateway.channels_for(&session), Channel::ALL);
    let query = ImCommand::Session {
        id: "current".into(),
    };
    assert!(!query.changes_state());
    let snapshot = gateway
        .control(&query, std::slice::from_ref(&session), &ctx)
        .unwrap();
    assert_eq!(snapshot["bound"], true);
    assert_eq!(snapshot["channels"], serde_json::json!(Channel::ALL));
    assert!(snapshot["working_channel"].is_null());
    assert_eq!(snapshot["can_send_file"], false);
    assert!(snapshot["turn_id"].is_null());
    let cmd = ImCommand::SendFile {
        path: "unused.txt".into(),
        turn: uuid::Uuid::new_v4().to_string(),
        as_file: false,
    };
    assert_eq!(
        gateway
            .control(&cmd, std::slice::from_ref(&session), &ctx)
            .unwrap_err()
            .code,
        "no_active_turn"
    );
    assert!(
        snapshot["attachments"]["command"]
            .as_str()
            .unwrap()
            .contains("im send-file")
    );
    assert!(gateway.control(&query, &[], &ctx).is_err());
    let mut other = running_session(&ctx, "other");
    let isolated = gateway
        .control(&query, std::slice::from_ref(&other), &ctx)
        .unwrap();
    assert_eq!(isolated["bound"], false);
    assert_eq!(isolated["channels"], serde_json::json!([]));
    other.shutdown();
    let state = gateway.control(&ImCommand::Status, &[], &ctx).unwrap();
    for item in state["channels"].as_array().unwrap() {
        assert_eq!(item["state"], "forwarding");
        assert_eq!(item["session_id"], "shared");
    }
    let now = routing::now_ms() + 1;
    workers[0]
        .exchange(
            now,
            "first",
            |_| Err(Error::Attachment),
            |r, _| {
                assert!(r.text.contains("附件不可用"));
                Ok(())
            },
        )
        .unwrap();
    gateway
        .control(
            &ImCommand::Pause {
                channel: Channel::Wechat,
            },
            &[],
            &ctx,
        )
        .unwrap();
    assert_eq!(gateway.channels_for(&session), &Channel::ALL[1..]);
    gateway.channels[1].stage = Stage::Working;
    let snapshot = gateway
        .control(&query, std::slice::from_ref(&session), &ctx)
        .unwrap();
    assert_eq!(snapshot["channels"], serde_json::json!(Channel::ALL[1..]));
    assert_eq!(snapshot["working_channel"], "feishu");
    gateway.channels[1].stage = Stage::Online;
    for (i, worker) in workers.into_iter().enumerate().skip(1) {
        let chat = &mut gateway.channels[i];
        std::thread::scope(|scope| {
            let (tx, replies) = mpsc::channel();
            let job = scope.spawn(move || {
                worker
                    .exchange(
                        now,
                        "question",
                        |_| Ok(None),
                        move |r, _| {
                            let _ = tx.send(r.text.clone());
                            Ok(())
                        },
                    )
                    .unwrap();
            });
            let updates = &chat.link.as_ref().unwrap().updates;
            let next = || updates.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(matches!(next(), Stage::Working));
            let Stage::Message(_, request) = next() else {
                panic!()
            };
            live::Turn::new(request, Agent::Claude).finish(Ok(format!("answer {i}")));
            assert!(matches!(next(), Stage::Online));
            job.join().unwrap();
            assert_eq!(replies.try_recv().unwrap(), format!("answer {i}"));
        });
    }
    session.shutdown();
}

#[test]
fn title_change_blocks_old_target_and_failed_validation_leaves_channel_connected() {
    let ctx = egui::Context::default();
    let mut s = running_session(&ctx, "a");
    s.spec.agent = Agent::Codex;
    s.status.session_id = None;
    s.status.native_lifecycle = true;
    let binding = Binding::new(&s);
    let target = binding.target(&uuid::Uuid::new_v4().to_string()).unwrap();
    let (tx, result) = mpsc::sync_channel(1);
    let (_sender, updates) = mpsc::sync_channel(1);
    let mut chat = Chat::default();
    chat.link = Some(Connection {
        guard: Guard::default(),
        updates,
        input: Some(mpsc::sync_channel(1).0),
    });
    chat.stage = Stage::Online;
    chat.routing.bind(&s, target);
    let route = chat.routing.current().unwrap();
    s.adopt_terminal_title(egui_term::ProgramApp::Codex, "Another | project");
    assert_eq!(s.codex_name.as_deref(), Some("Another"));
    chat.recheck = Some(Pending {
        binding: Binding::new(&s),
        guard: Guard::default(),
        thread: route.target.thread().map(str::to_owned),
        result,
    });
    chat.tick(std::slice::from_mut(&mut s), &ctx, None);
    assert!(!route.active());
    tx.send(Err(Error::Target)).unwrap();
    chat.tick(std::slice::from_mut(&mut s), &ctx, None);
    assert!(route.guard.check().is_err() && chat.routing.current().is_none());
    assert!(chat.online() && chat.route_error && chat.link.is_some());
    s.shutdown();
}

#[test]
fn suggestion_respects_active_explicit_and_busy_sessions_and_first_identity() {
    let ctx = egui::Context::default();
    let mut sessions = [
        running_session(&ctx, "first"),
        running_session(&ctx, "second"),
    ];
    let mut g = Gateway::default();
    g.manage(Channel::Wechat);
    g.channels[0].stage = Stage::Online;
    g.suggest(&sessions, Some("shell"));
    assert!(g.choice.is_none());
    g.suggest(&sessions, Some("second"));
    assert_eq!(g.choice.as_ref().unwrap().id, "second");
    g.suggest(&sessions, Some("first"));
    assert_eq!(g.choice.as_ref().unwrap().id, "second");
    assert!(g.channels[0].pending.is_none());
    assert!(g.channels[0].routing.current().is_none());
    g.channels[1]
        .routing
        .bind(&sessions[1], Target::Composer(".".into()));
    g.manage(Channel::Wechat);
    g.suggest(&sessions, None);
    assert!(g.choice.is_none());
    g.suggest(&sessions, Some("second"));
    assert_eq!(g.choice.as_ref().unwrap().id, "second");
    sessions[0].status.session_id = Some("second".into());
    g.manage(Channel::Wechat);
    g.suggest(&sessions, Some("first"));
    assert!(g.occupied(0, &Binding::new(&sessions[0])));
    assert_eq!(g.choice.as_ref().unwrap().id, "second");
    g.channels[1].pause();
    sessions[0].status.session_id = None;
    g.select(&sessions[0], Channel::Wechat);
    g.suggest(&sessions, Some("second"));
    sessions[0].status.session_id = Some("new".into());
    g.tick(&mut sessions, &ctx, None);
    assert!(g.choice.as_ref().unwrap().ready(&sessions[0]));
    sessions[0].status.session_id = Some("replaced".into());
    g.tick(&mut sessions, &ctx, None);
    g.suggest(&sessions, Some("second"));
    assert!(g.choice.is_none());
    for s in &mut sessions {
        s.shutdown();
    }
}

#[test]
fn picking_a_session_routes_immediately_and_clearing_it_keeps_the_bot_connected() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut s = running_session(&ctx, "chosen");
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            let mut g = Gateway::default();
            g.manage(Channel::Feishu);
            let i = Gateway::index(Channel::Feishu);
            let (_tx, updates) = mpsc::sync_channel(1);
            g.channels[i].link = Some(Connection {
                guard: Guard::default(),
                updates,
                input: None,
            });
            g.channels[i].stage = Stage::Online;
            g.suggest(std::slice::from_ref(&s), Some("chosen"));
            let click = |g: &mut Gateway, s: &Session, label: &str| {
                let frame = |g: &mut Gateway, events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            g.content(ui, &ctx, std::slice::from_ref(s), width);
                        },
                    );
                    out.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.job.text == label => {
                            Some(Rect::from_min_size(t.pos, t.galley.size()))
                        }
                        _ => None,
                    })
                };
                frame(g, vec![]);
                let rect = frame(g, vec![]).unwrap_or_else(|| panic!("missing {label} at {width}"));
                let pos = rect.center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for e in [Event::PointerMoved(pos), press(true)] {
                    assert_eq!(frame(g, vec![e]), Some(rect));
                    assert!(g.chat().pending.is_none());
                }
                frame(g, vec![press(false)]);
            };
            click(&mut g, &s, tr(&ctx, "选择会话", "Choose a session"));
            assert!(g.chat().pending.is_none());
            click(&mut g, &s, "same name · Claude Code");
            assert!(g.chat().pending.is_some());
            let until = Instant::now() + Duration::from_secs(3);
            while g.chat().pending.is_some() {
                assert!(Instant::now() < until);
                g.tick(std::slice::from_mut(&mut s), &ctx, None);
                std::thread::yield_now();
            }
            assert_eq!(g.channels_for(&s), [Channel::Feishu]);
            click(&mut g, &s, "same name · Claude Code");
            click(&mut g, &s, tr(&ctx, "不转发", "No forwarding"));
            assert!(g.chat().online() && g.chat().routing.current().is_none());
            g.dismiss();
            assert!(g.chat().online());
        }
    }
    s.shutdown();
}

#[test]
fn delivery_warning_fits_the_dialog_width() {
    use ai_terminal::i18n::{self, Language};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut gateway = Gateway::default();
    gateway.manage(Channel::Wechat);
    let chat = &mut gateway.channels[Gateway::index(Channel::Wechat)];
    chat.stage = Stage::DeliveryFailed;
    chat.reconnecting = true;
    chat.route_error = true;
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for zoom in [1., 1.33] {
            ctx.set_zoom_factor(zoom);
            for width in [360., 200.] {
                let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_width(width);
                    gateway.content(ui, &ctx, &[], width);
                    assert!(
                        ui.min_rect().width() <= width + 1.,
                        "{language:?} {zoom} {width} {:?}",
                        ui.min_rect()
                    );
                });
                let line = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text == label => {
                                assert!(!t.galley.elided && t.galley.rows.len() == 1);
                                Some(t.pos.y)
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let status = line(tr(&ctx, "正在重连…", "Reconnecting…"));
                let warning = line(tr(&ctx, "上次回复发送失败", "Last reply failed"));
                assert_eq!(
                    warning > status + 1.,
                    width == 200.,
                    "{language:?} {zoom} {width} {warning} {status}"
                );
            }
        }
    }
}

#[test]
fn long_codex_target_keeps_refresh_inside_the_dialog() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};

    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut session = running_session(&ctx, "active");
    session.spec.agent = Agent::Codex;
    session.spec.name = "Desktop companion".into();
    session.status.session_id = None;
    let binding = Binding::new(&session);
    let sessions = std::slice::from_ref(&session);
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.), (360., 1.33), (200., 1.1)] {
            ctx.set_zoom_factor(zoom);
            let thread = uuid::Uuid::new_v4().to_string();
            let item = codex::Candidate {
                id: thread.clone(),
                name: Some("示例对话 · Desktop companion with a long conversation title".into()),
                resumed_in: Some("desktop-companion".into()),
            };
            let mut g = Gateway::default();
            g.manage(Channel::Wechat);
            let i = Gateway::index(Channel::Wechat);
            g.channels[i].stage = Stage::Online;
            g.channels[i]
                .routing
                .bind(&session, item.target(&binding).unwrap());
            g.threads = threads::Picker::fixture(vec![binding.clone()], vec![vec![item]]);
            let frame = |g: &mut Gateway, events| {
                let mut body = Rect::NOTHING;
                let out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(width);
                        g.content(ui, &ctx, sessions, width);
                        body = ui.min_rect();
                    },
                );
                let text = |prefix: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text.starts_with(prefix) => {
                                Some(t)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {prefix}"))
                };
                let title = text("示例对话");
                assert!(title.galley.elided);
                let rect =
                    |t: &egui::epaint::TextShape| Rect::from_min_size(t.pos, t.galley.size());
                [
                    body,
                    rect(title),
                    rect(text("\u{eb37}")),
                    rect(text(tr(&ctx, "断开连接", "Disconnect"))),
                ]
            };
            frame(&mut g, vec![]);
            let layout = frame(&mut g, vec![]);
            let [body, title, icon, _] = layout;
            assert!(body.width() <= width + 1., "body {body:?} exceeds {width}");
            let pos = icon.center();
            assert!((pos.x + chrome::CONTROL * 0.5 - body.right()).abs() <= 1.);
            assert!(title.right() < pos.x - chrome::CONTROL * 0.5);
            let press = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [
                Event::PointerMoved(pos),
                Event::PointerGone,
                Event::PointerMoved(pos),
                press(true),
            ] {
                assert_eq!(frame(&mut g, vec![event]), layout);
                assert!(!g.threads.items(&binding).is_empty());
            }
            assert_eq!(frame(&mut g, vec![press(false)]), layout);
            assert!(g.threads.items(&binding).is_empty());
            assert_eq!(
                g.channels[i].routing.current().unwrap().target.thread(),
                Some(thread.as_str())
            );
        }
    }
    session.shutdown();
}

#[test]
fn connected_channels_offer_one_disconnect_action_without_granting_a_route() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut s = running_session(&ctx, "chosen");
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            for channel in Channel::ALL {
                let mut g = Gateway::default();
                g.manage(channel);
                let i = Gateway::index(channel);
                let (_tx, updates) = mpsc::sync_channel(1);
                let guard = Guard::default();
                g.channels[i].link = Some(Connection {
                    guard: guard.clone(),
                    updates,
                    input: None,
                });
                g.channels[i].stage = Stage::Online;
                let sessions = std::slice::from_ref(&s);
                g.suggest(sessions, Some("chosen"));
                let frame = |g: &mut Gateway, events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            g.content(ui, &ctx, sessions, width);
                        },
                    );
                    let text = |label: &str| {
                        out.shapes
                            .iter()
                            .find_map(|shape| match &shape.shape {
                                egui::Shape::Text(t) if t.galley.job.text == label => {
                                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| panic!("missing label {label}"))
                    };
                    [
                        text(tr(&ctx, "已连接", "Connected")),
                        text(tr(&ctx, "断开连接", "Disconnect")),
                    ]
                };
                frame(&mut g, vec![]);
                let layout = frame(&mut g, vec![]);
                let pos = layout[1].center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for event in [
                    Event::PointerMoved(pos),
                    Event::PointerGone,
                    Event::PointerMoved(pos),
                    press(true),
                ] {
                    assert_eq!(frame(&mut g, vec![event]), layout);
                    assert!(g.chat().pending.is_none() && g.chat().online());
                    assert!(g.chat().routing.current().is_none());
                }
                assert_eq!(frame(&mut g, vec![press(false)]), layout);
                assert!(!g.chat().online() && guard.check().is_err());
            }
        }
    }
    s.shutdown();
}

#[test]
fn connected_channels_outlive_the_last_agent_without_following_a_new_one() {
    use ai_terminal::control::ImCommand;
    let ctx = egui::Context::default();
    let mut g = Gateway::default();
    let mut first = running_session(&ctx, "first");
    let mut workers = Vec::new();
    for chat in &mut g.channels {
        let (updates, events) = mpsc::sync_channel(8);
        let (input, commands) = mpsc::sync_channel(1);
        let guard = Guard::default();
        chat.link = Some(Connection {
            guard: guard.clone(),
            updates: events,
            input: Some(input),
        });
        chat.stage = Stage::Online;
        chat.routing.bind(&first, Target::Composer(".".into()));
        workers.push(Worker {
            guard,
            routing: chat.routing.clone(),
            updates,
            input: commands,
            ctx: ctx.clone(),
        });
    }
    first.shutdown();
    g.tick(&mut [], &ctx, None);
    g.dismiss();
    let mut other = running_session(&ctx, "other");
    g.tick(std::slice::from_mut(&mut other), &ctx, None);
    assert!(g.channels_for(&other).is_empty());
    for (i, worker) in workers.iter().enumerate() {
        assert!(!g.channels[i].route_error);
        for error in [Error::Network, Error::Timeout, Error::Rejected, Error::Bot] {
            worker
                .exchange(
                    routing::now_ms() + 1,
                    "paused",
                    |_| panic!("unexpected download"),
                    move |notice, _| {
                        assert!(notice.text.contains("未转发"));
                        Err(error)
                    },
                )
                .unwrap();
        }
        worker.guard.check().unwrap();
        let status = g.control(&ImCommand::Status, &[], &ctx).unwrap();
        let state = &status["channels"][i];
        assert_eq!(state["state"], "paused");
        assert_eq!(state["connected"], true);
        assert!(state["session_id"].is_null());
        assert!(matches!(
            worker.exchange(
                routing::now_ms() + 1,
                "expired",
                |_| panic!(),
                |_, _| Err(Error::Expired)
            ),
            Err(Error::Expired)
        ));
        g.control(
            &ImCommand::Disconnect {
                channel: Channel::ALL[i],
            },
            &[],
            &ctx,
        )
        .unwrap();
        assert!(worker.guard.check().is_err());
    }
    other.shutdown();
}

#[test]
fn changing_the_candidate_does_not_change_an_online_route() {
    let mut gateway = Gateway::default();
    let first = session("first");
    let routing = &gateway.channels[1].routing;
    routing.bind(&first, Target::Composer(".".into()));
    let old = routing.current().unwrap();
    gateway.select(&session("second"), Channel::Feishu);
    assert_eq!(
        gateway.chat().routing.current().unwrap().binding.id,
        "first"
    );
    gateway.manage(Channel::Wechat);
    assert!(gateway.chat().routing.current().is_none());
    assert!(old.guard.check().is_ok());
    gateway.channels[1].pause();
    assert!(old.guard.check().is_err());
}
#[test]
fn disconnect_revokes_worker_before_it_can_dispatch() {
    let guard = Guard::default();
    let (_, updates) = mpsc::sync_channel(1);
    let (input, _) = mpsc::sync_channel(1);
    drop(Connection {
        guard: guard.clone(),
        updates,
        input: Some(input),
    });
    assert!(matches!(guard.check(), Err(Error::Stopped)));
}

#[test]
fn rebind_revokes_in_flight_reply_without_replacing_the_channel() {
    let routing = Routing::default();
    let bind = |id| {
        let mut s = session(id);
        s.spec.agent = Agent::Claude;
        routing.bind(&s, Target::Composer(".".into()));
    };
    bind("first");
    let (updates, rx) = mpsc::sync_channel(8);
    let (_, input) = mpsc::sync_channel(1);
    let worker = Worker {
        routing: routing.clone(),
        guard: Guard::default(),
        updates,
        input,
        ctx: egui::Context::default(),
    };
    let exchange = |worker: Worker| {
        std::thread::spawn(move || {
            let (tx, sent) = mpsc::channel();
            worker
                .exchange(
                    routing::now_ms() + 1,
                    "hello",
                    |_| Ok(None),
                    move |r, _| {
                        tx.send(r.text.clone()).unwrap();
                        Ok(())
                    },
                )
                .unwrap();
            (worker, sent.try_recv().ok())
        })
    };
    let receive = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let request = || {
        assert!(matches!(receive(), Stage::Working));
        let Stage::Message(guard, request) = receive() else {
            panic!()
        };
        (guard, live::Turn::new(request, Agent::Claude))
    };
    let start = exchange(worker);
    let (old, turn) = request();
    bind("second");
    assert!(old.check().is_err());
    turn.finish(Ok("late".into()));
    let (worker, sent) = start.join().unwrap();
    assert!(sent.is_none());
    assert!(matches!(receive(), Stage::Online));
    worker
        .exchange(
            1,
            "old",
            |_| panic!("stale attachment"),
            |r, _| {
                assert!(r.text.contains("未转发"));
                Ok(())
            },
        )
        .unwrap();
    let fresh = exchange(worker);
    let (current, turn) = request();
    assert!(current.check().is_ok());
    turn.finish(Ok("new".into()));
    let (worker, sent) = fresh.join().unwrap();
    assert_eq!(sent.as_deref(), Some("new"));
    routing.clear();
    assert!(current.check().is_err());
    worker
        .exchange(
            routing::now_ms() + 1,
            "paused",
            |_| panic!("paused attachment"),
            |r, _| {
                assert!(r.text.contains("未转发"));
                Ok(())
            },
        )
        .unwrap();
    assert!(worker.guard.check().is_ok());
}

#[test]
fn gateway_control_is_redacted_and_channels_can_pause_independently() {
    use ai_terminal::control::ImCommand;
    let ctx = egui::Context::default();
    let mut g = Gateway::default();
    for (i, c) in g.channels.iter_mut().enumerate() {
        c.stage = Stage::Online;
        c.pin = "private-code".into();
        c.credentials = enterprise::Credentials::sample();
        c.routing
            .bind(&session(&i.to_string()), Target::Composer(".".into()));
    }
    let status = g.control(&ImCommand::Status, &[], &ctx).unwrap();
    assert_eq!(status["channels"][0]["session_id"], "0");
    assert_eq!(status["channels"][2]["channel"], "dingtalk");
    assert_eq!(status["channels"][3]["channel"], "wecom");
    for (i, channel) in Channel::ALL.into_iter().enumerate() {
        assert_eq!(Gateway::index(channel), i);
        let test_binding = Binding::new(&session(&i.to_string()));
        assert!(!g.occupied(i, &test_binding));
        assert!(!g.occupied((i + 1) % 4, &test_binding));
    }
    for secret in ["private-code", "same-directory", "same name"] {
        assert!(!status.to_string().contains(secret))
    }
    g.control(
        &ImCommand::Pause {
            channel: Channel::Wechat,
        },
        &[],
        &ctx,
    )
    .unwrap();
    let status = g.control(&ImCommand::Status, &[], &ctx).unwrap();
    assert_eq!(status["channels"][0]["state"], "paused");
    assert_eq!(status["channels"][0]["connected"], true);
    assert!(status["channels"][0]["session_id"].is_null());
    assert_eq!(status["channels"][1]["session_id"], "1");
    g.control(
        &ImCommand::Disconnect {
            channel: Channel::Wechat,
        },
        &[],
        &ctx,
    )
    .unwrap();
    assert!(!g.channels[0].online());
    assert!(g.channels[1].online());
    assert!(
        g.control(
            &ImCommand::Attachment {
                path: "../x.pdf".into()
            },
            &[],
            &ctx
        )
        .is_err()
    );
    let marker = g
        .control(
            &ImCommand::Attachment {
                path: "新 文件.pdf".into(),
            },
            &[],
            &ctx,
        )
        .unwrap();
    assert_eq!(marker["sent"], false);
    assert_eq!(marker["markdown"], "[附件](新%20文件.pdf)");
    assert_eq!(marker["reply_markdown"], marker["markdown"]);
    let image = g
        .control(
            &ImCommand::Attachment {
                path: "海报 1.png".into(),
            },
            &[],
            &ctx,
        )
        .unwrap();
    assert_eq!(image["reply_markdown"], "![附件](海报%201.png)");
    assert_eq!(image["sent"], false);
}

#[test]
fn native_resume_revokes_every_route_before_rebinding_and_never_replays_stale_results() {
    let ctx = egui::Context::default();
    let mut s = running_session(&ctx, "a");
    s.spec.agent = Agent::Codex;
    s.status.native_lifecycle = true;
    s.status.session_id = None;
    let mark = |s: &mut Session, id: &str| {
        s.adopt_terminal_title(
            egui_term::ProgramApp::Codex,
            &format!("{}... | project", &id[..29]),
        );
    };
    let old = uuid::Uuid::new_v4().to_string();
    let next = uuid::Uuid::new_v4().to_string();
    let final_id = uuid::Uuid::new_v4().to_string();
    mark(&mut s, &old);
    let mut g = Gateway::default();
    let mut old_routes = Vec::new();
    let mut senders = Vec::new();
    for channel in [Channel::Feishu, Channel::Wechat] {
        let chat = &mut g.channels[Gateway::index(channel)];
        let (tx, updates) = mpsc::sync_channel(1);
        senders.push(tx);
        chat.link = Some(Connection {
            guard: Guard::default(),
            updates,
            input: None,
        });
        chat.stage = Stage::Online;
        chat.routing
            .bind(&s, Binding::new(&s).target(&old).unwrap());
        old_routes.push(chat.routing.current().unwrap());
    }
    mark(&mut s, &next);
    g.observe(&s, None);
    assert!(old_routes.iter().all(|r| !r.active()));
    assert!(g.channels_for(&s).is_empty());
    let item = codex::Candidate {
        id: next.clone(),
        name: None,
        resumed_in: Some("another-project".into()),
    };
    g.threads = threads::Picker::fixture(vec![Binding::new(&s)], vec![vec![item]]);
    // Complete the application-side handoff with a mock validation response.
    g.finish_switches(|chat,binding,target|{
        assert!(binding.ready(&s));
        assert_eq!(target.thread(),Some(next.as_str()));
        assert!(matches!(&target,Target::Codex(t) if t.directory==std::path::Path::new("another-project")));
        chat.routing.bind(&s,target);
    });
    assert_eq!(g.channels_for(&s), [Channel::Wechat, Channel::Feishu]);
    assert!(!g.open);
    // A rapid second /resume with stale metadata must not keep the previous route.
    mark(&mut s, &final_id);
    g.observe(&s, None);
    let b = Binding::new(&s);
    for c in g.channels.iter().filter(|c| c.online()) {
        assert!(c.follow.as_ref() == Some(&b));
        assert!(c.routing.current().is_none());
    }
    let stale = codex::Candidate {
        id: next,
        name: None,
        resumed_in: None,
    };
    g.threads = threads::Picker::fixture(vec![b], vec![vec![stale]]);
    g.tick(std::slice::from_mut(&mut s), &ctx, None);
    for channel in [Channel::Feishu, Channel::Wechat] {
        let c = &g.channels[Gateway::index(channel)];
        assert!(c.online() && c.route_error && c.link.is_some());
        assert!(c.routing.current().is_none() && c.pending.is_none());
    }
    s.shutdown();
}

#[test]
fn one_picker_lists_conversations_and_composers_and_selects_the_exact_thread() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    let ctx = egui::Context::default();
    ai_terminal::appearance::setup(&ctx);
    let mut sessions = [running_session(&ctx, "a"), running_session(&ctx, "b")];
    sessions[0].spec.agent = Agent::Codex;
    sessions[0].spec.name = "Codex".into();
    sessions[0].status.session_id = None;
    sessions[0].status.native_lifecycle = true;
    let b = Binding::new(&sessions[0]);
    let ids = [
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
    ];
    for language in [Language::ZhCn, Language::En] {
        i18n::apply(&ctx, language);
        for (width, zoom) in [(360., 1.33), (200., 0.88)] {
            ctx.set_zoom_factor(zoom);
            let mut g = Gateway::default();
            g.manage(Channel::Feishu);
            let items = ids
                .iter()
                .map(|id| codex::Candidate {
                    id: id.clone(),
                    name: None,
                    resumed_in: None,
                })
                .collect();
            g.threads = threads::Picker::fixture(vec![b.clone()], vec![items]);
            let mut frame = |events| {
                let mut picked = None;
                let out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(width);
                        picked = g.target_picker(ui, &ctx, &sessions, width);
                    },
                );
                let texts: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some((
                            t.galley.job.text.clone(),
                            Rect::from_min_size(t.pos, t.galley.size()),
                        )),
                        _ => None,
                    })
                    .collect();
                (texts, picked)
            };
            for (needle, select) in [
                (tr(&ctx, "选择会话", "Choose a session"), false),
                (&ids[1][30..], true),
            ] {
                let locate = |texts: &[(String, Rect)]| {
                    texts
                        .iter()
                        .find(|(t, _)| t.contains(needle))
                        .map(|t| t.1)
                        .unwrap()
                };
                frame(vec![]);
                let (texts, picked) = frame(vec![]);
                assert!(picked.is_none());
                if select {
                    assert!(texts.iter().any(|(t, _)| t.contains(&ids[0][30..])));
                    assert!(texts.iter().any(|(t, _)| t.contains("Claude Code")));
                }
                let rect = locate(&texts);
                let pos = rect.center();
                let press = |pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for event in [
                    Event::PointerMoved(pos),
                    Event::PointerMoved(egui::pos2(2., 2.)),
                    Event::PointerMoved(pos),
                    press(true),
                ] {
                    let (texts, picked) = frame(vec![event]);
                    assert!(picked.is_none());
                    assert_eq!(rect, locate(&texts));
                }
                let (_, picked) = frame(vec![press(false)]);
                if select {
                    let (binding, target) = picked.unwrap();
                    assert!(binding == b);
                    assert_eq!(target.thread(), Some(ids[1].as_str()));
                } else {
                    assert!(picked.is_none())
                }
            }
        }
    }
    for s in &mut sessions {
        s.shutdown();
    }
}
