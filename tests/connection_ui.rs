use ai_terminal::{
    appearance, connection_ui, i18n,
    model::Agent,
    status::{Activity, Status},
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
fn text_rect(output: &egui::FullOutput, wanted: &str) -> Option<Rect> {
    fn find(s: &egui::Shape, wanted: &str) -> Option<Rect> {
        match s {
            egui::Shape::Text(t) if t.galley.job.text.contains(wanted) => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, wanted)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, wanted))
}

fn check_popup(agent: Agent, language: i18n::Language, status: &Status, expected: &str) {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, language);
    ctx.set_zoom_factor(1.14);
    let label = i18n::activity(i18n::locale(&ctx), status.activity);
    let mut tick = 0;
    let mut frame = |events| {
        tick += 1;
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
                time: Some(tick as f64 * 0.1),
                events,
                ..Default::default()
            },
            |ui| {
                connection_ui::show(ui, agent, status);
            },
        );
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
        );
        output
    };
    let click = |pos, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    frame(vec![]);
    let rect = text_rect(&frame(vec![]), label).unwrap();
    for pressed in [true, false] {
        let output = frame(click(rect.center(), pressed));
        assert_eq!(text_rect(&output, label), Some(rect));
    }
    let output = frame(vec![]);
    assert!(
        text_rect(&output, expected).is_some(),
        "{} missing {expected}",
        agent.label()
    );
    if status.last_event.is_none() {
        assert!(text_rect(&output, &format!("已识别 {}", agent.label())).is_some());
    }
    for action in ["复制 /hooks", "Copy /hooks"] {
        assert!(text_rect(&output, action).is_none());
    }
    for pressed in [true, false] {
        frame(click(egui::pos2(670.0, 450.0), pressed));
    }
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[test]
fn pending_status_explains_agent_setup_without_a_copy_action() {
    for (agent, guidance) in [
        (Agent::Codex, "OSC9"),
        (Agent::Claude, "在当前 Claude 输入 /hooks"),
        (Agent::QoderCn, "--settings"),
        (Agent::Qoder, "--settings"),
        (Agent::Kimi, "Kimi Code 2.5.0"),
        (Agent::Trae, "TRAE 通过本次启动"),
        (Agent::Antigravity, "statusLine"),
        (Agent::ZCode, "社区 zcode-app-cli"),
    ] {
        check_popup(agent, i18n::Language::ZhCn, &Status::default(), guidance);
    }
}

#[test]
fn connected_status_shows_notification_source_without_a_copy_action() {
    let mut status = Status::default();
    status.activity = Activity::Completed;
    status.last_event = Some("Stop".into());
    for (native, zh, en) in [
        (
            false,
            "已连接 Agent 的任务通知",
            "Connected to agent task events",
        ),
        (
            true,
            "已连接 Agent 原生状态通知",
            "Connected to agent native lifecycle",
        ),
    ] {
        status.native_lifecycle = native;
        check_popup(Agent::Codex, i18n::Language::ZhCn, &status, zh);
        check_popup(Agent::Codex, i18n::Language::En, &status, en);
    }
}
