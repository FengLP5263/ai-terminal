use crate::{
    bridge::Bridge,
    model::{Agent, SessionSpec},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

pub struct Launch {
    pub executable: String,
    pub arguments: Vec<String>,
    pub environment: HashMap<String, String>,
    pub generation: String,
}

pub fn executable(agent: Agent) -> Option<PathBuf> {
    crate::discovery::CliSearch::current().find(agent)
}

/// A native helper lets Rust handle batch-file quoting instead of interpolating
/// a cmd.exe command line through the terminal emulator's C-style argument quoting.
pub fn pty_command(
    binary: &Path,
    mut arguments: Vec<String>,
    helper: &Path,
) -> Result<(String, Vec<String>), String> {
    let program = if crate::discovery::is_batch(binary) {
        if !helper.is_file() {
            return Err("缺少 ai-terminal-hook.exe，请完整解压发行包".into());
        }
        arguments.insert(0, binary.to_string_lossy().into_owned());
        arguments.insert(0, "--launch-cli".into());
        helper
    } else {
        binary
    };
    let program = program.to_string_lossy();
    let executable = if program.contains([' ', '\t']) {
        format!("\"{program}\"")
    } else {
        program.into_owned()
    };
    Ok((executable, arguments))
}

/// Runs only in the lightweight helper, inside the owned ConPTY / Job Object.
/// Inherit interactive handles and propagate the CLI's actual exit status.
pub fn run_cli(mut arguments: impl Iterator<Item = std::ffi::OsString>) -> i32 {
    let Some(program) = arguments.next() else {
        return 2;
    };
    match std::process::Command::new(program).args(arguments).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("无法启动 CLI：{error}");
            1
        }
    }
}

pub fn build(
    spec: &SessionSpec,
    bridge: &Bridge,
    runtime: &Path,
    helper: &Path,
) -> Result<Launch, String> {
    if !spec.directory.is_dir() {
        return Err("项目目录不存在".into());
    }
    if spec.agent.is_shell() {
        return crate::shell::build(spec, bridge, runtime, helper);
    }
    let search = crate::discovery::CliSearch::current();
    let binary = search.resolve(spec.agent)?;
    let generation = uuid::Uuid::new_v4().to_string();
    let mut arguments = vec![];
    let mut environment = HashMap::from([
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "ai-terminal".into()),
        ("AI_TERMINAL_ENDPOINT".into(), bridge.endpoint.clone()),
        ("AI_TERMINAL_TOKEN".into(), bridge.token.clone()),
        ("AI_TERMINAL_REPLY_KEY".into(), bridge.reply_key.clone()),
        ("AI_TERMINAL_SESSION".into(), spec.id.clone()),
        // A directly launched agent has no enclosing managed shell invocation.
        ("AI_TERMINAL_INVOCATION".into(), String::new()),
        ("AI_TERMINAL_GENERATION".into(), generation.clone()),
        (
            "AI_TERMINAL_HELPER".into(),
            helper.to_string_lossy().into_owned(),
        ),
    ]);
    environment.insert(
        "PATH".into(),
        search
            .child_path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into_owned(),
    );
    // Avoid inheriting a parent Claude invocation's nested-session marker.
    environment.insert("CLAUDECODE".into(), String::new());
    environment.extend(crate::integration::environment(
        spec.agent,
        &runtime.join(&spec.id).join(&generation),
        helper,
    ));
    if spec.agent == Agent::Codex {
        arguments.extend(codex_title_arguments(&[]));
    }
    arguments.extend(agent_arguments(spec, runtime, helper)?);
    let (executable, arguments) = pty_command(&binary, arguments, helper)?;
    Ok(Launch {
        executable,
        arguments,
        environment,
        generation,
    })
}

pub fn codex_socket() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".codex")))
        .filter(|p| p.is_absolute())
        .map(|p| p.join("app-server-control/app-server-control.sock"))
}

// -c alone selects the embedded engine. Only set the TUI title on an
// interactive invocation connected to an existing local shared server.
pub(crate) fn codex_title_arguments(args: &[std::ffi::OsString]) -> Vec<String> {
    let Some(socket) = codex_socket() else {
        return vec![];
    };
    if !args.is_empty()
        && !matches!(
            args[0].to_str(),
            Some(
                "resume"
                    | "fork"
                    | "--remote"
                    | "--yolo"
                    | "--no-alt-screen"
                    | "--dangerously-bypass-approvals-and-sandbox"
            )
        )
    {
        return vec![];
    }
    if args.iter().any(|v| {
        let v = v.to_string_lossy();
        matches!(
            v.as_ref(),
            "--no-daemon"
                | "--help"
                | "-h"
                | "--version"
                | "-V"
                | "-c"
                | "--config"
                | "--profile"
                | "-p"
        ) || v.starts_with("--config=")
            || v.starts_with("--remote=")
    }) {
        return vec![];
    }
    let remote = args.iter().position(|a| a == "--remote");
    if remote.is_some_and(|i| !args.get(i + 1).is_some_and(|v| v == "unix://"))
        || uds_windows::UnixStream::connect(socket).is_err()
    {
        return vec![];
    }
    let mut result = Vec::new();
    if remote.is_none() {
        result.extend(["--remote".into(), "unix://".into()]);
    }
    result.extend([
        "-c".into(),
        "tui.terminal_title=['spinner','thread-id','thread-name','project']".into(),
    ]);
    result
}

pub fn agent_arguments(
    spec: &SessionSpec,
    runtime: &Path,
    helper: &Path,
) -> Result<Vec<String>, String> {
    let mut arguments = Vec::new();
    match spec.agent {
        Agent::Claude | Agent::QoderCn | Agent::Qoder => {
            let mut hooks = serde_json::Map::new();
            for event in [
                "SessionStart",
                "UserPromptSubmit",
                "PreToolUse",
                "PermissionRequest",
                "PostToolUse",
                "PostToolUseFailure",
                "PostToolBatch",
                "PermissionDenied",
                "Notification",
                "Stop",
                "StopFailure",
                "SessionEnd",
                "Elicitation",
                "ElicitationResult",
            ] {
                if matches!(spec.agent, Agent::QoderCn | Agent::Qoder) && event == "PostToolBatch" {
                    continue;
                }
                hooks.insert(event.into(),serde_json::json!([{"hooks":[{"type":"command","command":helper,"args":["--hook"],"timeout":2}]}]));
            }
            std::fs::create_dir_all(runtime).map_err(|e| e.to_string())?;
            let kind = match spec.agent {
                Agent::QoderCn => "qoder-cn",
                Agent::Qoder => "qoder",
                _ => "claude",
            };
            let path = runtime.join(format!("{}-{kind}.json", spec.id));
            let bytes = serde_json::to_vec(&serde_json::json!({"hooks":hooks}))
                .map_err(|e| e.to_string())?;
            if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            }
            arguments.extend(["--settings".into(), path.to_string_lossy().into_owned()]);
            if let Some(id) = &spec.agent_session_id {
                arguments.extend(["--resume".into(), id.clone()]);
            }
        }
        Agent::Codex => {
            // Codex's native OSC 7501 lifecycle works with its shared server.
            // Invocation-scoped -c hooks would force it back to embedded mode.
            if let Some(id) = &spec.agent_session_id {
                arguments.extend(["resume".into(), id.clone()]);
            }
        }
        Agent::Trae => {
            arguments.extend(
                trae_hook_overrides()
                    .into_iter()
                    .flat_map(|s| ["-c".into(), s]),
            );
            if let Some(id) = &spec.agent_session_id {
                arguments.extend(["resume".into(), id.clone()]);
            }
        }
        Agent::Antigravity => {
            let settings = std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join(".gemini/antigravity-cli/settings.json"));
            if settings
                .as_deref()
                .is_some_and(antigravity_status_available)
                && let Ok(path) = antigravity_settings(runtime)
            {
                arguments.extend(["--settings".into(), path.to_string_lossy().into_owned()]);
            }
            if let Some(id) = &spec.agent_session_id {
                arguments.extend(
                    crate::control::resume_arguments(Agent::Antigravity, id)
                        .map_err(|err| err.message)?,
                );
            }
        }
        Agent::Kimi | Agent::ZCode => {}
        Agent::Shell | Agent::Cmd | Agent::Bash => {}
    }
    Ok(arguments)
}

/// Leave administrative subcommands, scripted output and explicit settings untouched.
pub(crate) fn antigravity_interactive(args: &[std::ffi::OsString]) -> bool {
    args.first()
        .is_none_or(|a| a.to_string_lossy().starts_with('-'))
        && !args.iter().any(|a| {
            matches!(
                a.to_string_lossy().split('=').next().unwrap_or(""),
                "--settings"
                    | "--version"
                    | "-v"
                    | "-V"
                    | "--help"
                    | "-h"
                    | "-p"
                    | "--prompt"
                    | "--print"
                    | "--output-format"
                    | "--input-format"
                    | "--hub"
                    | "--remote-agent"
            )
        })
}

fn antigravity_status_available(path: &Path) -> bool {
    use std::io::Read;
    match std::fs::File::open(path) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(file) => serde_json::from_reader::<_, serde_json::Value>(file.take(1024 * 1024))
            .is_ok_and(|value| value.is_object() && value.get("statusLine").is_none()),
    }
}

fn antigravity_settings(runtime: &Path) -> std::io::Result<PathBuf> {
    // Windows agy runs statusLine via cmd /c. Resolve the helper via the
    // existing process environment, keeping user paths out of the command.
    let settings = serde_json::json!({"statusLine": {
        "type":"command", "command":r#"@"%AI_TERMINAL_HELPER%" --agy-status"#,
        "stack_with_default":true
    }});
    let path = std::path::absolute(runtime.join("antigravity-status.json"))?;
    std::fs::create_dir_all(runtime)?;
    let bytes = serde_json::to_vec(&settings)?;
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes)?;
    }
    Ok(path)
}

/// TRAE supports invocation-scoped TOML hook overrides.
/// The stable command uses the inherited helper path; trust remains CLI-owned.
pub fn trae_hook_overrides() -> Vec<String> {
    let command = serde_json::to_string("& $env:AI_TERMINAL_HELPER --hook").unwrap();
    ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PostToolUseFailure", "Notification", "Stop", "Interrupt", "SessionEnd"].into_iter().map(|event| format!("hooks.{event}=[{{hooks=[{{type=\"command\",command={command},commandWindows={command},timeout=2}}]}}]")).collect()
}

/// Explicit compatibility mode for older CLIs. Never silently retry a CLI.
/// The caller supplies --no-daemon; preserve its native TUI and hook review.
pub fn codex_legacy_overrides() -> Vec<String> {
    codex_hook_overrides()
        .into_iter()
        .chain(codex_notification_overrides())
        .flat_map(|setting| ["-c".into(), setting])
        .collect()
}

/// Enable explicit user-attention notifications only within this managed Codex invocation.
pub fn codex_notification_overrides() -> Vec<String> {
    vec![
        "tui.notifications=['approval-requested','plan-mode-prompt','async-question']".into(),
        "tui.notification_method='osc9'".into(),
        "tui.notification_condition='always'".into(),
    ]
}

pub fn codex_hook_overrides() -> Vec<String> {
    // Stable definition across install/preview paths; trust is reviewed by Codex.
    // The actual executable is supplied only in this managed session's environment.
    let shell_command = "& $env:AI_TERMINAL_HELPER --hook";
    let command = serde_json::to_string(shell_command).expect("valid string");
    ["SessionStart","UserPromptSubmit","PreToolUse","PermissionRequest","PostToolUse","Stop","Interrupt","SessionEnd"].into_iter().map(|event|format!("hooks.{event}=[{{hooks=[{{type=\"command\",command={command},command_windows={command},timeout=5}}]}}]")).collect()
}

/// Called at process entry, before our GUI or session threads exist. This is
/// process-local: it never changes Windows user/machine environment settings.
pub fn prepare_gui_environment() {
    // The coding-agent launcher injects NO_COLOR=1/TERM=dumb for command output;
    // those flags do not describe a newly created, full-color interactive PTY.
    // SAFETY: run before application-created threads; Windows environment
    // mutation is supported by std on this platform.
    unsafe {
        std::env::remove_var("NO_COLOR");
        std::env::remove_var("FORCE_COLOR");
        std::env::remove_var("CLICOLOR_FORCE");
        std::env::set_var("TERM", "xterm-256color");
        std::env::set_var("COLORTERM", "truecolor");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn agy_preserves_personal_status_lines_and_noninteractive_commands() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(antigravity_status_available(&path));
        for (config, expected) in [
            ("{}", true),
            (r#"{"statusLine":{"enabled":false}}"#, false),
            (r#"{"statusLine":{"command":"custom"}}"#, false),
            ("invalid", false),
        ] {
            std::fs::write(&path, config).unwrap();
            assert_eq!(antigravity_status_available(&path), expected);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), config);
        }
        for (args, expected) in [
            (vec![], true),
            (vec!["--conversation", "earlier"], true),
            (vec!["-c"], true),
            (vec!["login"], false),
            (vec!["--version"], false),
            (vec!["--settings", "local.json"], false),
            (vec!["--settings={}"], false),
            (vec!["--model", "example", "--print", "hello"], false),
        ] {
            let values = args.into_iter().map(Into::into).collect::<Vec<_>>();
            assert_eq!(antigravity_interactive(&values), expected);
        }
        let generated = antigravity_settings(dir.path()).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(generated).unwrap()).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 1);
        assert_eq!(value["statusLine"]["stack_with_default"], true);
    }

    #[test]
    fn shared_title_configuration_leaves_custom_and_noninteractive_invocations_alone() {
        for args in [
            &["exec", "help"][..],
            &["--remote", "wss://example.invalid"],
            &["--remote", "unix://", "--config", "tui.terminal_title=[]"],
            &["resume", "--profile", "alternate"],
            &["--no-daemon"],
            &["--version"],
        ] {
            let args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
            assert!(codex_title_arguments(&args).is_empty());
        }
    }
    #[test]
    fn hook_config_has_stable_identity_and_never_auto_trusts() {
        let args = codex_hook_overrides();
        assert!(args.iter().all(|s| s.contains("$env:AI_TERMINAL_HELPER")));
        assert!(
            !args
                .iter()
                .any(|s| s.contains("trusted") || s.contains("bypass"))
        );
    }
    #[test]
    fn launch_is_scoped_and_keeps_actual_resume_id() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::start(Arc::new(|| {})).unwrap();
        let spec = SessionSpec {
            id: "local".into(),
            name: "test".into(),
            directory: dir.path().into(),
            agent: Agent::Claude,
            agent_session_id: Some("actual-id".into()),
            color: None,
        };
        if executable(Agent::Claude).is_none() {
            return;
        }
        let helper = dir.path().join("ai-terminal-hook.exe");
        std::fs::write(&helper, b"fixture").unwrap();
        let plan = build(&spec, &bridge, dir.path(), &helper).unwrap();
        assert!(
            plan.arguments
                .windows(2)
                .any(|s| s == ["--resume", "actual-id"])
        );
        assert!(
            !plan
                .environment
                .keys()
                .any(|k| k.contains("ANTHROPIC") || k.contains("OPENAI"))
        );
        let config: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("local-claude.json")).unwrap())
                .unwrap();
        assert_eq!(config.as_object().unwrap().len(), 1);
        assert!(config.get("hooks").is_some());
    }
}
