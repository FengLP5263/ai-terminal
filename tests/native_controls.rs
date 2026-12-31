use ai_terminal::{
    control::{self, actions::*},
    model::UiSettings,
};
fn parse(args: &[&str]) -> control::ApiResult<Action> {
    match control::cli::parse(args.iter().map(|s| (*s).into()).collect())?.command {
        control::Command::Native { action } => Ok(action),
        _ => panic!("native command expected"),
    }
}
#[test]
fn directory_recovery_requires_one_explicit_destination() {
    let args = ["session", "recover", "current"];
    assert!(matches!(
        parse(&[&args[..], &["--default"]].concat()).unwrap(),
        Action::SessionRecover {
            directory: None,
            ..
        }
    ));
    assert!(
        matches!(parse(&[&args[..], &["--directory","folder with spaces"]].concat()).unwrap(), Action::SessionRecover {directory:Some(p),..} if p.is_absolute() && p.ends_with("folder with spaces"))
    );
    for flags in [
        &[][..],
        &["--directory", ""],
        &["--directory", "path", "--default"],
    ] {
        assert!(parse(&[&args[..], flags].concat()).is_err());
    }
}

#[test]
fn settings_ranges_are_strict_and_transparency_is_not_opacity() {
    let current = UiSettings::default();
    let patch = SettingsPatch {
        floating_transparency_percent: Some(50.),
        floating_scale_percent: Some(142.),
        ..Default::default()
    };
    let next = patch.apply(current).unwrap();
    assert_eq!(next.floating_opacity, 0.5);
    assert_eq!(next.floating_scale, 1.42);
    assert_eq!(next.ui_scale, current.ui_scale);
    for v in [-1., 100.1, f32::NAN, f32::INFINITY] {
        assert!(
            SettingsPatch {
                floating_transparency_percent: Some(v),
                ..Default::default()
            }
            .apply(current)
            .is_err()
        );
    }
    for v in [0., 100.] {
        assert!(
            SettingsPatch {
                floating_transparency_percent: Some(v),
                ..Default::default()
            }
            .apply(current)
            .is_ok()
        );
    }
    for bad in [
        r#"{"terminal_font":"typo"}"#,
        r#"{"language":"typo"}"#,
        r#"{"sidebar_width":999}"#,
        r#"{"floating_center":true,"floating_position_pixels":[0,0]}"#,
    ] {
        let p: SettingsPatch = serde_json::from_str(bad).unwrap();
        assert!(p.apply(current).is_err(), "{bad}");
    }
    assert!(serde_json::from_str::<SettingsPatch>(r#"{"floating_opactiy":0.5}"#).is_err());
}
#[test]
fn native_parser_covers_ui_domains_and_rejects_ambiguous_options() {
    for args in [
        vec![
            "floating",
            "set",
            "--enabled",
            "true",
            "--transparency",
            "50%",
            "--border",
            "false",
        ],
        vec![
            "settings",
            "set",
            "--font",
            "hack",
            "--language",
            "en",
            "--scale",
            "114",
        ],
        vec!["sidebar", "set", "--width", "210"],
        vec!["panel", "open", "history"],
        vec!["window", "set", "--width", "1000", "--height", "700"],
        vec![
            "file", "list", "--path", "src", "--offset", "10", "--limit", "20",
        ],
        vec!["file", "preview"],
        vec!["file", "stop-preview"],
        vec!["file", "pin"],
        vec!["git", "pin"],
        vec!["image", "zoom", "--percent", "200"],
        vec!["media", "seek", "--seconds", "1.25"],
        vec!["git", "open-diff", "--path", "中文 #1.rs"],
        vec!["git", "blocks"],
        vec!["git", "stage-block", "--revision", "abcdef", "--block", "1"],
        vec![
            "git",
            "unstage-block",
            "--revision",
            "abcdef",
            "--block",
            "1",
        ],
        vec![
            "git",
            "restore-block",
            "--revision",
            "abcdef",
            "--block",
            "1",
            "--force",
        ],
        vec!["terminal", "key", "current", "--key", "ctrl+c"],
        vec![
            "terminal",
            "write",
            "current",
            "--text",
            "你好 😀",
            "--submit",
        ],
        vec!["session", "restart", "current", "--force"],
        vec!["terminal", "scroll", "current", "--lines", "-20"],
        vec!["window", "capture-status"],
    ] {
        let action = parse(&args).unwrap();
        let req = control::Request {
            schema_version: 1,
            request_id: uuid::Uuid::new_v4().to_string(),
            caller_session: None,
            action: control::Command::Native { action },
        };
        let data = serde_json::to_vec(&req).unwrap();
        assert!(
            serde_json::from_slice::<control::Request>(&data).is_ok(),
            "{args:?}"
        );
    }
    for args in [
        vec!["floating", "set", "--enabled", "maybe"],
        vec!["floating", "set", "--x", "1"],
        vec!["settings", "set", "--scale", "NaN"],
        vec!["settings", "set", "--git-diff-layout", "stacked"],
        vec!["settings", "set", "--html-network-access", "true"],
        vec!["settings", "set", "--pasted-image-preview", "maybe"],
        vec!["media", "volume"],
        vec!["terminal", "write", "current", "--text", "a", "--file", "b"],
        vec!["file", "show", "unexpected"],
        vec![
            "git",
            "restore-block",
            "--block",
            "1",
            "--revision",
            "abcdef",
        ],
        vec!["git", "stage-block", "--block", "0", "--revision", "abcdef"],
        vec!["settings", "set", "--floating-opactiy", "50"],
        vec!["terminal", "key", "current", "--key", "magic"],
    ] {
        assert!(parse(&args).is_err(), "{args:?}");
    }
}
#[test]
fn query_contents_are_never_receipts_and_key_modes_are_preserved() {
    assert!(
        !Action::TerminalRead {
            id: "current".into(),
            offset: 0,
            limit: 1
        }
        .cache_receipt()
    );
    assert!(
        !Action::FileShow {
            content: true,
            offset: 0,
            limit: 1
        }
        .cache_receipt()
    );
    assert!(
        !Action::GitShow {
            section: GitSection::Diff,
            offset: 0,
            limit: 1
        }
        .cache_receipt()
    );
    assert!(
        Action::TerminalWrite {
            id: "current".into(),
            text: "private".into(),
            submit: false
        }
        .cache_receipt()
    );
    assert_eq!(TerminalKey::Up.bytes(true), b"\x1bOA");
    assert_eq!(TerminalKey::Up.bytes(false), b"\x1b[A");
    assert_eq!(TerminalKey::CtrlC.bytes(false), b"\x03");
}
#[cfg(windows)]
#[test]
fn request_fingerprints_use_sha256_without_retaining_input() {
    let digest = fingerprint(b"abc").unwrap();
    assert_eq!(
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_ne!(digest, fingerprint(b"abd").unwrap());
}

#[cfg(windows)]
#[test]
fn newer_cli_preflights_old_manager_without_sending_a_native_mutation() {
    use std::{sync::Arc, time::Duration};
    for (arguments, info) in [
        (
            vec!["session", "recover", "current", "--default"],
            serde_json::json!({"capabilities":{"native_controls":true,"session_lifecycle":true}}),
        ),
        (
            vec!["file", "stop-preview"],
            serde_json::json!({"capabilities":{"native_controls":true,"html_interactive_default":true}}),
        ),
        (
            vec!["file", "wrap", "--enabled", "true"],
            serde_json::json!({"capabilities":{"native_controls":true,"files":true}}),
        ),
        (
            vec!["file", "fold", "--line", "1"],
            serde_json::json!({"capabilities":{"native_controls":true,"files":true}}),
        ),
        (
            vec!["web", "open", r"C:\demo.html"],
            serde_json::json!({"capabilities":{"native_controls":true,"web_tabs":true}}),
        ),
        (
            vec!["web", "navigate", "file:///C:/demo.html"],
            serde_json::json!({"capabilities":{"native_controls":true,"web_tabs":true}}),
        ),
        (
            vec!["web", "clear-address"],
            serde_json::json!({"capabilities":{"native_controls":true,"web_tabs":true}}),
        ),
        (
            vec!["web", "zoom", "125"],
            serde_json::json!({"capabilities":{"native_controls":true,"web_tabs":true}}),
        ),
        (
            vec!["web", "open", "localhost:3000"],
            serde_json::json!({"capabilities":{"native_controls":true,"files":true}}),
        ),
        (
            vec!["file", "pin"],
            serde_json::json!({"capabilities":{"native_controls":true,"files":true}}),
        ),
        (
            vec!["settings", "set", "--git-diff-layout", "inline"],
            serde_json::json!({"capabilities":{"native_controls":true,"settings":true,"preview_settings":true}}),
        ),
        (
            vec!["settings", "set", "--pasted-image-preview", "true"],
            serde_json::json!({"capabilities":{"native_controls":true,"settings":true}}),
        ),
        (
            vec!["floating", "show"],
            serde_json::json!({"version":"0.14.0-preview.1"}),
        ),
        (
            vec![
                "session",
                "resume",
                "current",
                "--agent",
                "codex",
                "--conversation-id",
                "a1234567-1234-4234-8234-123456789abc",
            ],
            serde_json::json!({"version":"0.14.0","capabilities":{"native_controls":true}}),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let server = control::ControlServer::start(dir.path(), Arc::new(|| {})).unwrap();
        let path = dir.path().to_owned();
        let client = std::thread::spawn(move || {
            std::process::Command::new(env!("CARGO_BIN_EXE_ai-terminal-cli"))
                .args(["--data-dir", path.to_str().unwrap()])
                .args(arguments)
                .output()
                .unwrap()
        });
        let pending = server
            .receiver
            .recv_timeout(Duration::from_secs(4))
            .unwrap();
        assert!(matches!(pending.request.action, control::Command::Info));
        pending
            .reply
            .send(control::Response::new(
                &pending.request.request_id,
                &server.descriptor.instance_id,
                Ok(info),
            ))
            .unwrap();
        let result = client.join().unwrap();
        assert_eq!(result.status.code(), Some(2));
        let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(value["error"]["code"], "unsupported_command");
        assert!(server.receiver.try_recv().is_err());
    }
}

#[test]
fn file_wrap_and_json_commands_validate_inputs() {
    for verb in ["formatted", "folds"] {
        let action = parse(&["file", verb]).unwrap();
        assert!(!action.mutates());
        assert!(!action.cache_receipt());
    }
    assert!(parse(&["file", "fold", "--line", "1"]).unwrap().mutates());
    assert!(parse(&["file", "stop-preview"]).unwrap().mutates());
    assert!(matches!(
        parse(&["file", "wrap", "--enabled", "false"]).unwrap(),
        Action::FileWrap { enabled: false }
    ));
    assert!(matches!(
        parse(&["file", "unfold", "--line", "123"]).unwrap(),
        Action::JsonFold {
            line: 123,
            collapsed: false
        }
    ));
    assert!(matches!(
        parse(&["file", "formatted", "--limit", "5"]).unwrap(),
        Action::JsonView {
            folds: false,
            limit: 5,
            ..
        }
    ));
    assert!(parse(&["file", "wrap", "--enabled", "sometimes"]).is_err());
    assert!(parse(&["file", "fold", "--line", "0"]).is_err());
    assert!(parse(&["file", "unfold"]).is_err());
}

#[test]
fn web_commands_round_trip_through_the_native_wire_protocol() {
    let id = "1864034d-d205-4c6d-a706-e09aeff82eb1";
    for words in [
        &["open"][..],
        &["open", "https://example.com/"],
        &["navigate", "localhost:3000"],
        &["clear-address"],
        &["zoom", "125"],
        &["zoom", "25"],
        &["zoom", "500"],
        &["show"],
        &["select", id],
        &["close"],
        &["close", id],
        &["back"],
        &["forward"],
        &["reload"],
        &["list"],
    ] {
        let action = parse(&[&["web"][..], words].concat()).unwrap();
        assert!(matches!(action, Action::Web { .. }));
        assert_eq!(action.mutates(), !matches!(words[0], "list" | "show"));
        assert_eq!(action.cache_receipt(), action.mutates());
        let request = control::Request {
            schema_version: 1,
            request_id: id.into(),
            caller_session: None,
            action: control::Command::Native { action },
        };
        let bytes = serde_json::to_vec(&request).unwrap();
        let parsed: control::Request = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&parsed).unwrap(), bytes);
    }
    for words in [
        &["navigate"][..],
        &["zoom"],
        &["clear-address", "extra"],
        &["zoom", "24"],
        &["zoom", "501"],
        &["zoom", "abc"],
        &["select"],
        &["close", "bad-id"],
        &["list", id],
        &["open", "a", "b"],
    ] {
        assert!(parse(&[&["web"][..], words].concat()).is_err());
    }
}
