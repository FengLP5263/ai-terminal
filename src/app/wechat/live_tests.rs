use super::super::{Channel, Connection, Gateway, Guard, ilink};
use super::*;
use ai_terminal::model::SessionSpec;
use egui_term::{BackendSettings, TerminalBackend};
use std::time::Duration;

#[test]
fn literals_cannot_send_keys_or_cli_commands() {
    assert_eq!(literal("a\r\nb\tc").unwrap(), "a b c");
    for bad in [
        "/clear",
        " !run",
        "\x1b[201~\r",
        "a\x03b",
        "a\u{85}b",
        "a\u{2028}b",
        &"问".repeat(684),
    ] {
        assert!(matches!(literal(bad), Err(Error::InvalidInput)));
    }
}

#[test]
fn kimi_only_returns_the_latest_complete_answer_for_the_phone_question() {
    use egui_term::RecentRow;
    let rows = |text: &str| {
        text.lines()
            .map(|line| RecentRow {
                text: line.to_owned(),
                bold_prefix: line.starts_with(" ❯ "),
                italic_body: line.contains("thought"),
            })
            .collect::<Vec<_>>()
    };
    let sample = " ❯ 你好\n\n ● private thought\n\n ● hello\n     world\n\n Worked for 3s · done 1:00 PM\n ╭────╮\n │ >  │\n ╰────╯\n model\n context: 5%";
    let current = rows(sample);
    assert_eq!(
        kimi::reply(&current, "你好", None).as_deref(),
        Some("hello\n  world")
    );
    assert!(kimi::reply(&current, "电脑", None).is_none());
    assert!(kimi::reply(&current, "你好", kimi::last_turn(&current)).is_none());
    for bad in [
        sample.replace(" ● hello", " ● private thought"),
        sample.replace(" ● hello", " ❯ desktop\n\n ● other"),
        sample.replace("hello", &"a".repeat(16385)),
        sample.replace("Worked for", "Working"),
        sample.replace("   world", "new prompt"),
        sample.replace("│ >  │", "│ > other │"),
        sample.replace("context:", "mode:"),
        sample.replace(" ❯ ", "   "),
    ] {
        assert!(kimi::reply(&rows(&bad), "你好", None).is_none());
    }
}

#[test]
fn explicit_completion_and_one_start_are_required() {
    let build = || {
        Turn::new(
            Request {
                text: "fixture".into(),
                created: Instant::now(),
                result: mpsc::sync_channel(1).0,
            },
            Agent::Kimi,
        )
    };
    let mut t = build();
    t.phase = Phase::Submitted;
    t.observe(Activity::Completed, false);
    assert!(t.phase != Phase::Complete);
    t.observe(Activity::Working, true);
    t.observe(Activity::Waiting, false);
    t.observe(Activity::Working, false);
    assert!(t.phase == Phase::Running);
    t.observe(Activity::Completed, false);
    assert!(t.phase == Phase::Complete);
    t.observe(Activity::Working, true);
    assert!(t.phase == Phase::Aborted);
    for interruption in [
        Activity::Idle,
        Activity::Exited,
        Activity::Failed,
        Activity::Working,
    ] {
        let mut t = build();
        t.phase = Phase::Running;
        t.observe(interruption, interruption == Activity::Working);
        t.observe(Activity::Completed, false);
        assert!(t.phase == Phase::Aborted);
    }
}

// An owned, no-profile ConPTY fixture. It only echoes the fixed offline message
// and writes a framed answer once it has received a separate Enter key.
#[test]
fn all_six_composers_accept_follow_up_before_completion() {
    let ctx = egui::Context::default();
    let bridge = Bridge::start(std::sync::Arc::new(|| {})).unwrap();
    let helper = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("ai-terminal-hook.exe");
    assert!(helper.is_file());
    for agent in [
        Agent::Claude,
        Agent::QoderCn,
        Agent::Qoder,
        Agent::Kimi,
        Agent::ZCode,
        Agent::Trae,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.ps1");
        let (prefix, footer) = match agent {
            Agent::Qoder | Agent::QoderCn => ("> ", "Qoder"),
            Agent::Claude => ("❯\u{a0}", "⏵⏵ auto mode on · ← 1 agent"),
            Agent::Kimi => ("", "Ctrl shortcuts"),
            Agent::ZCode => ("", "model: fixture ctx 0%"),
            Agent::Trae => ("❯ ", "TRAE Ctrl shortcuts"),
            _ => unreachable!(),
        };
        let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
[Console]::InputEncoding=[Text.UTF8Encoding]::new($false)
$e=[char]27
$rule='-'*75
function Show-Editor([string]$value){
    if ($env:TEST_AGENT -eq 'Claude' -and !$value) {
        # A local suggestion is a full-width inverse caret followed by dim text.
        $value="$e[7m重$e[0;2m新发图片$e[0m"
    }
    if ($env:TEST_AGENT -eq 'Kimi') {
        $cols=[Console]::WindowWidth
        $rule='─'*($cols-4)
        $lines=" ╭$rule╮`r`n │ > "
        $row=2
        $used=0
        foreach ($ch in $value.ToCharArray()) {
            $width=if ([int]$ch -lt 128) {1} else {2}
            if ($used+$width -gt $cols-10) {
                $lines+=(' '*($cols-7-$used))+"│`r`n │   "
                $used=0
                $row++
            }
            $lines+=$ch
            $used+=$width
        }
        $lines+=(' '*($cols-7-$used))+"│`r`n ╰$rule╯`r`n kimi`r`n context: 10%"
        [Console]::Write("$e[2J$e[H$e[?2004h$e[?25l$lines$e[$row;$($used+6)H")
        return
    }
    [Console]::Write("$e[2J$e[H$e[?2004h$rule`r`nShift+Tab`r`n$rule`r`nPREFIX$value`r`n$rule`r`nFOOTER$e[4;3H")
}
if ($env:TEST_AGENT -eq 'Kimi') {
    # Native TUIs use raw input. Cooked Windows consoles consume Ctrl+S.
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class TerminalInput {
    [DllImport("kernel32.dll")] public static extern IntPtr GetStdHandle(int n);
    [DllImport("kernel32.dll")] public static extern bool SetConsoleMode(IntPtr h, uint mode);
}
"@
    [void][TerminalInput]::SetConsoleMode([TerminalInput]::GetStdHandle(-10), 0)
}
function Read-Message([string]$expected){
Show-Editor ''
$text=''
while ($true) {
    $key=[Console]::ReadKey($true)
    if ($key.Key -eq 'Enter' -or [int]$key.KeyChar -eq 19) {
        $steer=($expected -eq 'add-detail' -and $env:TEST_AGENT -eq 'Kimi')
        if ($steer -ne ([int]$key.KeyChar -eq 19) -or !$text.Contains($expected)) { exit 2 }
        return
    }
    $text += $key.KeyChar
    if ($text.EndsWith($expected)) {
        if ($text -notmatch ('^(?:\x1b?\[200~)?'+$expected+'$')) {exit 1}
        Show-Editor $expected
    }
}
}
$OutputEncoding=[Console]::OutputEncoding
Read-Message 'offline-ping'
if ($env:TEST_AGENT -ne 'Kimi') {
    @{hook_event_name='UserPromptSubmit';session_id='fixture';prompt='offline-ping';turn_id='a'} | ConvertTo-Json -Compress | & $env:TEST_HELPER --hook | Out-Null
}
Read-Message 'add-detail'
$prompt='add-detail'
if ($env:TEST_AGENT -ne 'Kimi') {
    [Console]::Write("$e[2J$e[Hprivate desktop message")
    @{hook_event_name='UserPromptSubmit';session_id='fixture';prompt=$prompt;turn_id='b'} | ConvertTo-Json -Compress | & $env:TEST_HELPER --hook | Out-Null
    @{hook_event_name='Stop';session_id='fixture';last_assistant_message=('offline-ok 你好'*800);turn_id='b'} | ConvertTo-Json -Compress | & $env:TEST_HELPER --hook | Out-Null
} else {
    [Console]::Write("$e[2J$e[Hprivate history`r`n $e[1m❯ $prompt$e[0m`r`n`r`n ● $e[3mprivate thought$e[0m`r`n`r`n ● offline-ok 你好" + ("`r`n"*90) + " Worked for 4s · done 11:46 PM`r`n ╭─────╮`r`n │ >   │`r`n ╰─────╯`r`n KIMI_DONE`r`n context: 1%")
}
[Console]::ReadKey($true) | Out-Null
"#.replace("PREFIX", prefix).replace("FOOTER", footer);
        std::fs::write(&path, format!("\u{feff}{script}")).unwrap();
        let (events, _rx) = mpsc::channel();
        let backend = TerminalBackend::new(
            20,
            ctx.clone(),
            events,
            BackendSettings {
                shell: "powershell.exe".into(),
                args: vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-ExecutionPolicy".into(),
                    "Bypass".into(),
                    "-File".into(),
                    "fixture.ps1".into(),
                ],
                working_directory: Some(dir.path().to_owned()),
                env: std::collections::HashMap::from([
                    ("AI_TERMINAL_ENDPOINT".into(), bridge.endpoint.clone()),
                    ("AI_TERMINAL_TOKEN".into(), bridge.token.clone()),
                    ("AI_TERMINAL_REPLY_KEY".into(), bridge.reply_key.clone()),
                    ("AI_TERMINAL_GENERATION".into(), "test-launch".into()),
                    ("AI_TERMINAL_INVOCATION".into(), String::new()),
                    ("AI_TERMINAL_SESSION".into(), "sample".into()),
                    ("TEST_HELPER".into(), helper.to_string_lossy().into_owned()),
                    ("TEST_AGENT".into(), format!("{agent:?}")),
                ]),
            },
        )
        .unwrap();
        let mut session = Session::new(SessionSpec {
            id: "sample".into(),
            name: "fixture".into(),
            agent,
            directory: dir.path().to_owned(),
            agent_session_id: None,
            color: None,
        });
        session.backend = Some(backend);
        session.generation = "test-launch".into();
        session.status.activity = Activity::Idle;
        session.status.native_lifecycle = agent == Agent::Kimi;
        session.status.last_event = Some("SessionStart".into());
        session.status.session_id = Some("fixture".into());
        let start = Instant::now();
        let backend = session.backend.as_mut().unwrap();
        while !composer_matches(agent, backend.sync(), "") {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "{agent:?} input missed: {}",
                backend.plain_text().trim()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            backend
                .sync()
                .terminal_mode
                .contains(TerminalMode::BRACKETED_PASTE),
            "{agent:?}"
        );
        // Even a lookalike editor in a shell, or a pending authorization on a
        // connected agent, must never receive a character from the worker.
        for shell in [Agent::Shell, Agent::Cmd, Agent::Bash] {
            session.spec.agent = shell;
            assert!(!connected(&session));
        }
        session.spec.agent = agent;
        for (state, notice) in [
            (Activity::Waiting, "等待确认"),
            (Activity::Working, "正忙"),
            (Activity::Failed, "任务失败"),
        ] {
            session.status.activity = state;
            let revision = session.backend.as_ref().unwrap().input_revision();
            let mut pending = Turn::new(
                Request {
                    text: "must-not-reach-input".into(),
                    created: Instant::now(),
                    result: mpsc::sync_channel(1).0,
                },
                agent,
            );
            let error = pending
                .advance(&mut session, &ctx, Some(&bridge))
                .unwrap()
                .unwrap_err();
            let reply = super::super::routing::answer(Err(error)).unwrap();
            assert!(reply.text.contains(notice));
            assert!(!reply.text.contains("或等待"));
            assert_eq!(session.backend.as_ref().unwrap().input_revision(), revision);
        }
        session.status.activity = Activity::Idle;
        let revision = session.backend.as_ref().unwrap().input_revision();
        for phase in [Phase::Ready, Phase::Pasted, Phase::Submitted] {
            let mut interrupted = Turn::new(
                Request {
                    text: "你好".into(),
                    created: Instant::now(),
                    result: mpsc::sync_channel(1).0,
                },
                agent,
            );
            assert_eq!(interrupted.request.text, "你好");
            interrupted.phase = phase;
            interrupted.input_revision = Some(revision.wrapping_sub(1));
            assert!(matches!(
                interrupted.advance(&mut session, &ctx, Some(&bridge)),
                Some(Err(_))
            ));
            assert_eq!(session.backend.as_ref().unwrap().input_revision(), revision);
        }
        // Use the same single approval as the pairing dialog for every agent.
        let mut gateway = Gateway::default();
        gateway.manage(Channel::Wechat);
        gateway.channels[0].stage = Stage::WechatOnline("123456".into());
        if agent == Agent::Kimi {
            session.status.session_id = None;
        }
        gateway.suggest(std::slice::from_ref(&session), None);
        let binding = gateway.choice.take().expect("unique connected session");
        assert_eq!(binding.agent, agent);
        let target = binding.target("").unwrap();
        let chat = &mut gateway.channels[0];
        let routing = chat.routing.clone();
        let (tx, updates) = mpsc::sync_channel(8);
        let (input, rx) = mpsc::sync_channel(1);
        let guard = Guard::default();
        chat.link = Some(Connection {
            guard: guard.clone(),
            updates,
            input,
        });
        chat.start_route(&ctx, binding, target);
        // Phone login is complete. Starting forwarding sends no second login command.
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
        let start = Instant::now();
        while routing.current().is_none() {
            chat.tick(std::slice::from_mut(&mut session), &ctx, Some(&bridge));
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        let worker = Worker {
            routing: routing.clone(),
            guard,
            updates: tx,
            input: rx,
            ctx: ctx.clone(),
        };
        let exchange = std::thread::spawn(move || {
            let expected = "offline-ok 你好".repeat(if agent == Agent::Kimi { 1 } else { 800 });
            ilink::exercise_reply(&expected, |text| worker.exchange_burst(text));
            worker // The polling worker stays alive across a session change.
        });
        let start = Instant::now();
        let mut confirmed = false;
        while !exchange.is_finished() {
            chat.tick(std::slice::from_mut(&mut session), &ctx, Some(&bridge));
            for event in bridge.receiver.try_iter() {
                assert!(session.event(&event, false));
                chat.observe(&session, Some(&event));
                confirmed |= event.name == "Stop";
            }
            if agent == Agent::Kimi && chat.turn.as_ref().is_some_and(Turn::awaiting_start) {
                session.status.activity = Activity::Working;
                chat.observe(&session, None);
            }
            if agent == Agent::Kimi
                && !confirmed
                && session
                    .backend
                    .as_mut()
                    .unwrap()
                    .plain_text()
                    .contains("KIMI_DONE")
            {
                assert!(
                    !session
                        .backend
                        .as_mut()
                        .unwrap()
                        .plain_text()
                        .contains("offline-ok")
                );
                confirmed = true;
                session.status.activity = Activity::Working;
                chat.observe(&session, None);
                session.status.activity = Activity::Completed;
                chat.observe(&session, None);
            }
            assert!(
                start.elapsed() < Duration::from_secs(9),
                "{agent:?} {:?}",
                session.backend.as_mut().unwrap().plain_text()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            confirmed,
            "{agent:?} paste failed: {}",
            session.backend.as_mut().unwrap().plain_text().trim()
        );
        let _worker = exchange.join().unwrap();
        match agent {
            Agent::Kimi => session.invocation = Some("next-call".into()),
            Agent::QoderCn => session.generation = "next-generation".into(),
            Agent::ZCode => session.detected_agent = Some(Agent::Claude),
            _ => session.status.session_id = Some("different".into()),
        }
        chat.tick(std::slice::from_mut(&mut session), &ctx, Some(&bridge));
        assert!(chat.online());
        assert!(chat.routing.current().is_none());
        session.shutdown();
    }
}
