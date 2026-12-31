use super::{
    ApiError, ApiResult, Command, Descriptor, Operation, Request, Response, SCHEMA_VERSION, Shell,
};
use crate::model::{Agent, SessionColor};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
};

mod native;

pub const HELP: &str = r#"AI Terminal native management CLI

Usage: ai-terminal-cli [--data-dir PATH] [--json] COMMAND

  instance info                           Manager identity and caller session
  im status                               Connected channels and active session IDs
  im current                              Check bindings, can_send_file and turn_id
  im status ID|current                    Check bindings for a specific session
  im connect --channel wechat|feishu|dingtalk|wecom       Open desktop connection settings
  im configure --channel NAME --stdin      Connect a bot using piped JSON (id, secret)
  im reconnect --channel NAME              Reuse saved bot credentials or start WeChat QR login
  im forget --channel NAME                 Clear a disconnected bot's saved credentials
  im targets --channel NAME                List available conversations for a channel
  im bind ID|current --channel NAME [--thread CODEX_UUID]
                                          Apply a listed target (thread required for Codex)
  im route ID|current --channel wechat|feishu|dingtalk|wecom [--thread CODEX_UUID]
                                          Suggest a session in the desktop picker
  im pause --channel wechat|feishu|dingtalk|wecom         Revoke the route, stay connected
  im disconnect --channel wechat|feishu|dingtalk|wecom    End this channel
  im send-file PATH --turn UUID [--as-file]  Send one original in this turn (platform limits apply)
  im delivery UUID                        Check a delivery without repeating the upload
  im attachment PATH                       Format a local link (relative or absolute), no send
  workspace show                          Navigation metadata and live status
  workspace apply --file PATH|-            Validate and apply a team plan
      [--dry-run] [--if-revision STAMP]
  session list [--offset N] [--limit N]     Paginated list (default 100, max 200)
  session show ID|current
  session create --name NAME --directory PATH [--shell powershell|cmd|bash]
      [--color COLOR] [--group ID] [--before ID|--after ID]
  session rename ID --name NAME
  session color ID --color none|red|green|amber|blue|pink|purple
  session group ID --group ID|none
  session move ID --before ID|--after ID
  session start ID [--activate]            Start its Shell, optionally switching
  session activate ID                      Open and switch to its Shell
  session run ID --agent codex|claude|qoder|qodercn|kimi|zcode|trae|agy [--activate]
  session resume ID --agent NAME --conversation-id AGENT_ID [--activate]
  session close ID [--force]               Running sessions require --force
  group list
  group create --name NAME --members ID,ID,...
  group rename ID --name NAME
  group dissolve ID                        Keep all member sessions
  request show REQUEST_ID                  Recover a recent command receipt

IDs are full UUIDs; current refers to the caller's managed session, never selection.
Commands emit UTF-8 JSON by default (--json is accepted for Agent compatibility).
--request-id UUID reuses an in-memory receipt; never blindly retry timed-out mutations.
No running manager: fail without editing sessions.json or starting another manager.
Run starts an Agent only in a session with no running terminal. It sends no prompt,
accepts no trust dialog, and leaves authentication/permissions to the installed CLI.
Resume selects an explicit Agent-owned conversation; the manager ID and conversation
ID are different. Resume also requires no running terminal and never uses --last.
See docs/cli.md and docs/skills.md for the protocol, limits and team examples.
"#;

#[derive(Default)]
struct Args {
    words: Vec<String>,
    flags: BTreeMap<String, String>,
}
impl Args {
    fn parse(arguments: Vec<OsString>) -> ApiResult<Self> {
        let mut result = Self::default();
        let mut it = arguments.into_iter();
        while let Some(arg) = it.next() {
            let arg = arg
                .into_string()
                .map_err(|_| invalid("Arguments must be Unicode"))?;
            if let Some(key) = arg.strip_prefix("--") {
                let value = if matches!(
                    key,
                    "json"
                        | "dry-run"
                        | "force"
                        | "activate"
                        | "submit"
                        | "stdin"
                        | "as-file"
                        | "default"
                ) {
                    "true".into()
                } else {
                    it.next()
                        .ok_or_else(|| invalid(format!("Missing value for --{key}")))?
                        .into_string()
                        .map_err(|_| invalid("Arguments must be Unicode"))?
                };
                if result.flags.insert(key.into(), value).is_some() {
                    return Err(invalid(format!("Duplicate --{key}")));
                }
            } else {
                result.words.push(arg);
            }
        }
        Ok(result)
    }
    fn take(&mut self, key: &str) -> Option<String> {
        self.flags.remove(key)
    }
    fn required(&mut self, key: &str) -> ApiResult<String> {
        self.take(key)
            .ok_or_else(|| invalid(format!("Missing --{key}")))
    }
    fn yes(&mut self, key: &str) -> bool {
        self.take(key).is_some()
    }
    fn id(&self) -> ApiResult<String> {
        self.words
            .get(2)
            .cloned()
            .ok_or_else(|| invalid("Missing target ID"))
    }
    fn finish(&self, words: usize) -> ApiResult<()> {
        if !self.flags.is_empty() || self.words.len() != words {
            return Err(invalid(format!(
                "Unexpected arguments; use --help. Unknown options: {}",
                self.flags.keys().cloned().collect::<Vec<_>>().join(", ")
            )));
        }
        Ok(())
    }
}
fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new("invalid_argument", message)
}
fn number(value: Option<String>, default: usize) -> ApiResult<usize> {
    value
        .map(|v| {
            v.parse()
                .map_err(|_| invalid("Expected a nonnegative integer"))
        })
        .unwrap_or(Ok(default))
}
fn color(value: &str) -> ApiResult<Option<SessionColor>> {
    match value {
        "none" => Ok(None),
        "red" => Ok(Some(SessionColor::Red)),
        "green" => Ok(Some(SessionColor::Green)),
        "amber" | "yellow" => Ok(Some(SessionColor::Amber)),
        "blue" => Ok(Some(SessionColor::Blue)),
        "pink" => Ok(Some(SessionColor::Pink)),
        "purple" => Ok(Some(SessionColor::Purple)),
        _ => Err(invalid(
            "Unknown color; use none, red, green, amber, blue, pink, purple",
        )),
    }
}
pub fn agent(value: &str) -> ApiResult<Agent> {
    match value {
        "codex" => Ok(Agent::Codex),
        "claude" => Ok(Agent::Claude),
        "qoder" | "qodercli" => Ok(Agent::Qoder),
        "qodercn" | "qoderclicn" => Ok(Agent::QoderCn),
        "kimi" => Ok(Agent::Kimi),
        "zcode" => Ok(Agent::ZCode),
        "trae" | "traecli" => Ok(Agent::Trae),
        "agy" | "antigravity" => Ok(Agent::Antigravity),
        _ => Err(invalid("Unknown Agent")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    schema_version: u32,
    operations: Vec<Operation>,
    #[serde(default)]
    if_revision: Option<String>,
}
fn plan(path: &str) -> ApiResult<Plan> {
    let mut bytes = Vec::new();
    let base = if path == "-" {
        std::io::stdin()
            .take(super::MAX_FRAME as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid(e.to_string()))?;
        std::env::current_dir().map_err(|e| invalid(e.to_string()))?
    } else {
        let absolute = std::path::absolute(path).map_err(|e| invalid(e.to_string()))?;
        std::fs::File::open(&absolute)
            .map_err(|e| invalid(e.to_string()))?
            .take(super::MAX_FRAME as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| invalid(e.to_string()))?;
        absolute.parent().unwrap_or(Path::new(".")).to_owned()
    };
    if bytes.len() > super::MAX_FRAME {
        return Err(invalid("Plan exceeds 256 KiB"));
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let mut plan: Plan = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    if plan.schema_version != SCHEMA_VERSION {
        return Err(invalid("Unsupported plan schema_version"));
    }
    for op in &mut plan.operations {
        if let Operation::Create { directory, .. } = op {
            *directory =
                std::path::absolute(base.join(&directory)).map_err(|e| invalid(e.to_string()))?;
        }
    }
    Ok(plan)
}

pub struct Parsed {
    pub directory: Option<PathBuf>,
    pub request_id: String,
    pub command: Command,
}
pub fn parse(arguments: Vec<OsString>) -> ApiResult<Parsed> {
    let mut args = Args::parse(arguments)?;
    args.take("json");
    let directory = args.take("data-dir").map(PathBuf::from);
    let request_id = args
        .take("request-id")
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if uuid::Uuid::parse_str(&request_id).is_err() {
        return Err(invalid("--request-id must be a UUID"));
    }
    if let Some((action, count)) = native::parse(&mut args)? {
        args.finish(count)?;
        return Ok(Parsed {
            directory,
            request_id,
            command: Command::Native { action },
        });
    }
    let action = (
        args.words.first().cloned().unwrap_or_default(),
        args.words.get(1).cloned().unwrap_or_default(),
    );
    let mut operations = Vec::new();
    let mut command = None;
    let mut count = 2;
    match (action.0.as_str(), action.1.as_str()) {
        ("im", op) => {
            use super::ImCommand;
            use crate::sidebar::RemoteChannel;
            let action = match op {
                "current" => ImCommand::Session {
                    id: "current".into(),
                },
                "status" if args.words.len() == 3 => {
                    count = 3;
                    ImCommand::Session { id: args.id()? }
                }
                "status" => ImCommand::Status,
                "send-file" => {
                    count = 3;
                    let turn = args
                        .take("turn")
                        .and_then(|v| uuid::Uuid::parse_str(&v).ok())
                        .ok_or_else(|| invalid("Use --turn with the turn_id from im current"))?
                        .to_string();
                    let path = args.id()?;
                    if path.is_empty() {
                        return Err(invalid("Expected a file path"));
                    }
                    ImCommand::SendFile {
                        path,
                        turn,
                        as_file: args.yes("as-file"),
                    }
                }
                "delivery" => {
                    count = 3;
                    let id = uuid::Uuid::parse_str(&args.id()?)
                        .map_err(|_| invalid("Expected a delivery UUID"))?;
                    ImCommand::Delivery { id: id.to_string() }
                }
                "attachment" => {
                    count = 3;
                    ImCommand::Attachment { path: args.id()? }
                }
                "connect" | "configure" | "reconnect" | "forget" | "targets" | "bind" | "route"
                | "pause" | "disconnect" => {
                    let channel = match args.required("channel")?.as_str() {
                        "wechat" => RemoteChannel::Wechat,
                        "feishu" => RemoteChannel::Feishu,
                        "dingtalk" => RemoteChannel::DingTalk,
                        "wecom" => RemoteChannel::WeCom,
                        _ => {
                            return Err(invalid("Use --channel wechat, feishu, dingtalk or wecom"));
                        }
                    };
                    match op {
                        "connect" => ImCommand::Connect { channel },
                        "configure" => {
                            if channel == RemoteChannel::Wechat || !args.yes("stdin") {
                                return Err(invalid("Use --stdin with feishu, dingtalk or wecom"));
                            }
                            ImCommand::Configure {
                                channel,
                                sealed: Vec::new(),
                            }
                        }
                        "reconnect" => ImCommand::Reconnect { channel },
                        "forget" if channel == RemoteChannel::Wechat => {
                            return Err(invalid("WeChat has no saved bot credentials"));
                        }
                        "forget" => ImCommand::Forget { channel },
                        "targets" => ImCommand::Targets { channel },
                        "pause" => ImCommand::Pause { channel },
                        "disconnect" => ImCommand::Disconnect { channel },
                        _ => {
                            count = 3;
                            let thread = args
                                .take("thread")
                                .map(|s| {
                                    uuid::Uuid::parse_str(&s)
                                        .map(|v| v.to_string())
                                        .map_err(|_| invalid("Expected Codex thread UUID"))
                                })
                                .transpose()?;
                            let id = args.id()?;
                            if op == "bind" {
                                ImCommand::Bind {
                                    channel,
                                    id,
                                    thread,
                                }
                            } else {
                                ImCommand::Route {
                                    channel,
                                    id,
                                    thread,
                                }
                            }
                        }
                    }
                }
                _ => return Err(invalid("Unknown im subcommand")),
            };
            command = Some(Command::Im { action });
        }
        ("instance", "info" | "capabilities") => command = Some(Command::Info),
        ("workspace", "show") => command = Some(Command::WorkspaceShow),
        ("workspace", "apply") => {
            let p = plan(&args.required("file")?)?;
            let if_revision = args.take("if-revision").or(p.if_revision);
            command = Some(Command::Apply {
                operations: p.operations,
                dry_run: args.yes("dry-run"),
                if_revision,
            });
        }
        ("session", "list") => {
            command = Some(Command::SessionList {
                offset: number(args.take("offset"), 0)?,
                limit: number(args.take("limit"), 100)?,
            })
        }
        ("session", "show") => {
            count = 3;
            command = Some(Command::SessionShow { id: args.id()? });
        }
        ("session", "create") => {
            let name = args.required("name")?;
            let directory = std::path::absolute(args.required("directory")?)
                .map_err(|e| invalid(e.to_string()))?;
            let shell = match args.take("shell").as_deref().unwrap_or("powershell") {
                "powershell" => Shell::Powershell,
                "cmd" => Shell::Cmd,
                "bash" => Shell::Bash,
                _ => return Err(invalid("Unknown shell")),
            };
            let color = args.take("color").map(|v| color(&v)).transpose()?.flatten();
            operations.push(Operation::Create {
                key: Some("created".into()),
                name,
                directory,
                shell,
                color,
            });
            if let Some(group) = args.take("group") {
                operations.push(Operation::Assign {
                    id: "$created".into(),
                    group: Some(group),
                });
            }
            let before = args.take("before");
            let after = args.take("after");
            if before.is_some() || after.is_some() {
                operations.push(Operation::Move {
                    id: "$created".into(),
                    before,
                    after,
                });
            }
        }
        ("session", "rename") => {
            count = 3;
            operations.push(Operation::Rename {
                id: args.id()?,
                name: args.required("name")?,
            });
        }
        ("session", "color") => {
            count = 3;
            operations.push(Operation::Color {
                id: args.id()?,
                color: color(&args.required("color")?)?,
            });
        }
        ("session", "group") => {
            count = 3;
            let group = args.required("group")?;
            operations.push(Operation::Assign {
                id: args.id()?,
                group: (group != "none").then_some(group),
            });
        }
        ("session", "move") => {
            count = 3;
            operations.push(Operation::Move {
                id: args.id()?,
                before: args.take("before"),
                after: args.take("after"),
            });
        }
        ("session", "start" | "activate") => {
            count = 3;
            command = Some(Command::Start {
                id: args.id()?,
                activate: args.yes("activate") || action.1 == "activate",
            });
        }
        ("session", "run") => {
            count = 3;
            command = Some(Command::Run {
                id: args.id()?,
                agent: agent(&args.required("agent")?)?,
                activate: args.yes("activate"),
            });
        }
        ("session", "resume") => {
            count = 3;
            let agent = agent(&args.required("agent")?)?;
            let conversation_id = args.required("conversation-id")?;
            super::resume_arguments(agent, &conversation_id)?;
            command = Some(Command::Resume {
                id: args.id()?,
                agent,
                conversation_id,
                activate: args.yes("activate"),
            });
        }
        ("session", "close") => {
            count = 3;
            command = Some(Command::Close {
                id: args.id()?,
                force: args.yes("force"),
            });
        }
        ("group", "list") => command = Some(Command::GroupList),
        ("group", "create") => operations.push(Operation::GroupCreate {
            key: None,
            name: args.required("name")?,
            members: args
                .required("members")?
                .split(',')
                .map(str::to_owned)
                .collect(),
        }),
        ("group", "rename") => {
            count = 3;
            operations.push(Operation::GroupRename {
                id: args.id()?,
                name: args.required("name")?,
            });
        }
        ("group", "dissolve") => {
            count = 3;
            operations.push(Operation::GroupDissolve { id: args.id()? });
        }
        ("request", "show") => {
            count = 3;
            command = Some(Command::Receipt { id: args.id()? });
        }
        _ => return Err(invalid("Unknown command; use --help")),
    }
    args.finish(count)?;
    let command = command.unwrap_or(Command::Apply {
        operations,
        dry_run: false,
        if_revision: None,
    });
    Ok(Parsed {
        directory,
        request_id,
        command,
    })
}

// A shared Codex server may launch tools outside the managed PTY. Only
// the manager can map the native thread to a unique live IM binding.
fn shared_thread(cmd: &Command) -> Option<String> {
    use super::ImCommand;
    match cmd {
        Command::Im {
            action: ImCommand::Session { id },
        } if id == "current" => {}
        Command::Im {
            action: ImCommand::SendFile { .. } | ImCommand::Delivery { .. },
        } => {}
        _ => return None,
    }
    let id = std::env::var("CODEX_THREAD_ID").ok()?;
    Some(format!("codex:{}", uuid::Uuid::parse_str(&id).ok()?))
}

fn preview_data() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let slot = exe.parent()?;
    let root = slot.parent()?;
    let data = root.join("data");
    (matches!(slot.file_name()?.to_str()?, "bin-a" | "bin-b")
        && root.ends_with("output/preview-current")
        && data.join(".ai-terminal-preview").is_file())
    .then_some(data)
}

fn target(directory: Option<&Path>) -> ApiResult<(Descriptor, Option<String>)> {
    let inherited = std::env::var("AI_TERMINAL_CONTROL_INSTANCE").ok();
    let descriptor = if let Some(directory) = directory {
        super::read_descriptor(directory)?
    } else if let Some(instance_id) = &inherited {
        Descriptor {
            schema_version: SCHEMA_VERSION,
            instance_id: instance_id.clone(),
            pid: 0,
            version: String::new(),
            data_directory: PathBuf::new(),
            endpoint: std::env::var("AI_TERMINAL_CONTROL_ENDPOINT")
                .map_err(|_| invalid("Incomplete inherited control capability"))?,
            token: std::env::var("AI_TERMINAL_CONTROL_TOKEN")
                .map_err(|_| invalid("Incomplete inherited control capability"))?,
        }
    } else {
        super::read_descriptor(&preview_data().unwrap_or_else(crate::model::data_directory))?
    };
    let caller = (inherited.as_deref() == Some(&descriptor.instance_id))
        .then(|| std::env::var("AI_TERMINAL_SESSION").ok())
        .flatten();
    Ok((descriptor, caller))
}
// Read only after the manager passes capability negotiation. Never put bot
// secrets in command arguments, diagnostic text or plaintext control frames.
fn bot_input(channel: crate::sidebar::RemoteChannel, input: impl Read) -> ApiResult<Vec<u8>> {
    let rejected = || invalid("Expected piped JSON with bot id and secret");
    let mut raw = Vec::new();
    input
        .take(4097)
        .read_to_end(&mut raw)
        .map_err(|_| rejected())?;
    if raw.len() > 4096 {
        return Err(rejected());
    }
    let value: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| rejected())?;
    if value.as_object().is_none_or(|o| o.len() != 2)
        || ["id", "secret"]
            .iter()
            .any(|key| value[*key].as_str().is_none_or(str::is_empty))
    {
        return Err(rejected());
    }
    let bytes = serde_json::to_vec(&(channel, value)).map_err(|_| rejected())?;
    crate::user_protection::protect(&bytes, true)
        .map_err(|_| ApiError::new("unavailable", "Cannot protect bot input"))
}

// Submit exactly once. A slow or unconfirmed upload must not be repeated.
fn send_file(descriptor: &Descriptor, request: Request) -> ApiResult<Response> {
    use std::time::{Duration, Instant};
    let mut response = super::call(descriptor, request.clone())?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut wait = Duration::from_millis(60);
    while response.ok
        && response
            .result
            .as_ref()
            .is_some_and(|v| v["state"] == "sending")
    {
        let id = response
            .result
            .as_ref()
            .and_then(|v| v["delivery_id"].as_str())
            .ok_or_else(|| ApiError::new("delivery_unknown", "Missing delivery ID"))?
            .to_owned();
        let unknown = || {
            ApiError::new(
                "delivery_unknown",
                format!("Check im delivery {id} before retrying"),
            )
        };
        if Instant::now() >= deadline {
            return Err(unknown());
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(600));
        response = super::call(
            descriptor,
            Request {
                request_id: uuid::Uuid::new_v4().to_string(),
                action: Command::Im {
                    action: super::ImCommand::Delivery { id: id.clone() },
                },
                ..request.clone()
            },
        )
        .map_err(|_| unknown())?;
        response.request_id.clone_from(&request.request_id);
    }
    Ok(response)
}

fn read_targets(descriptor: &Descriptor, request: Request) -> ApiResult<Response> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let response = super::call(descriptor, request.clone())?;
        if !response.ok
            || response
                .result
                .as_ref()
                .is_none_or(|v| v["state"] != "loading")
        {
            return Ok(response);
        }
        if Instant::now() >= deadline {
            return Err(ApiError::new(
                "busy",
                "Conversation lookup still in progress",
            ));
        }
        std::thread::sleep(Duration::from_millis(120));
    }
}

pub fn run(arguments: Vec<OsString>) -> i32 {
    if arguments.is_empty() || arguments.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}\n{}", native::HELP);
        return 0;
    }
    if arguments.len() == 1 && arguments[0] == "--version" {
        println!(
            "ai-terminal-cli {} (schema {})",
            env!("CARGO_PKG_VERSION"),
            SCHEMA_VERSION
        );
        return 0;
    }
    let mut request_id = String::new();
    let mut instance_id = String::new();
    let result: ApiResult<Response> = (|| {
        let mut parsed = parse(arguments)?;
        request_id = parsed.request_id.clone();
        let (descriptor, caller_session) = target(parsed.directory.as_deref())?;
        let caller_session = caller_session.or_else(|| shared_thread(&parsed.command));
        instance_id = descriptor.instance_id.clone();
        if matches!(
            parsed.command,
            Command::Native { .. } | Command::Resume { .. } | Command::Im { .. }
        ) {
            let check = super::call(
                &descriptor,
                Request {
                    schema_version: SCHEMA_VERSION,
                    request_id: uuid::Uuid::new_v4().to_string(),
                    caller_session: caller_session.clone(),
                    action: Command::Info,
                },
            )?;
            use super::{
                ImCommand,
                actions::{Action, GitSection},
            };
            use crate::sidebar::RemoteChannel;
            if let Command::Im {
                action:
                    ImCommand::Connect { channel }
                    | ImCommand::Targets { channel }
                    | ImCommand::Bind { channel, .. }
                    | ImCommand::Configure { channel, .. }
                    | ImCommand::Reconnect { channel }
                    | ImCommand::Forget { channel }
                    | ImCommand::Route { channel, .. }
                    | ImCommand::Disconnect { channel }
                    | ImCommand::Pause { channel },
            } = &parsed.command
                && matches!(channel, RemoteChannel::DingTalk | RemoteChannel::WeCom)
                && !check
                    .result
                    .as_ref()
                    .and_then(|v| v["capabilities"]["im_channels"].as_array())
                    .is_some_and(|channels| channels.contains(&serde_json::json!(channel)))
            {
                return Err(ApiError::new(
                    "unsupported_command",
                    "This manager does not support the selected remote chat channel. Check im status and select a compatible instance.",
                ));
            }
            let capability = if matches!(
                &parsed.command,
                Command::Im {
                    action: ImCommand::SendFile { .. } | ImCommand::Delivery { .. }
                }
            ) {
                "im_send_file"
            } else if matches!(
                parsed.command,
                Command::Im {
                    action: ImCommand::Targets { .. }
                        | ImCommand::Bind { .. }
                        | ImCommand::Configure { .. }
                        | ImCommand::Reconnect { .. }
                        | ImCommand::Forget { .. }
                }
            ) {
                "im_routing"
            } else if matches!(parsed.command, Command::Im { .. }) {
                "im_gateway"
            } else if matches!(parsed.command, Command::Resume { .. }) {
                "agent_resume"
            } else if let Command::Native {
                action: Action::SettingsSet { patch },
            } = &parsed.command
            {
                for (requested, feature) in [
                    (patch.git_diff_layout.is_some(), "git_diff_layout"),
                    (patch.pasted_image_preview.is_some(), "preview_settings"),
                ] {
                    if requested
                        && !check
                            .result
                            .as_ref()
                            .is_some_and(|v| v["capabilities"][feature] == true)
                    {
                        return Err(ApiError::new(
                            "unsupported_command",
                            format!("This manager does not support {feature}."),
                        ));
                    }
                }
                "native_controls"
            } else if let Command::Native {
                action: Action::Web { command },
            } = &parsed.command
            {
                match command {
                    super::actions::WebAction::Open { url: Some(url) }
                    | super::actions::WebAction::Navigate { url }
                        if crate::project_preview::web::local_input(url) =>
                    {
                        "web_local_html"
                    }
                    super::actions::WebAction::Zoom { .. } => "web_zoom",
                    super::actions::WebAction::ClearAddress => "web_clear_address",
                    _ => "web_tabs",
                }
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::GitBlock { .. }
                        | Action::GitShow {
                            section: GitSection::Blocks,
                            ..
                        }
                }
            ) {
                "git_blocks"
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::DocumentPin { .. }
                }
            ) {
                "preview_tabs"
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::FileWrap { .. }
                }
            ) {
                "word_wrap"
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::FileStopPreview
                }
            ) {
                "html_preview_stop"
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::SessionRecover { .. }
                }
            ) {
                "session_directory_recovery"
            } else if matches!(
                parsed.command,
                Command::Native {
                    action: Action::JsonFold { .. } | Action::JsonView { .. }
                }
            ) {
                "json_preview"
            } else {
                "native_controls"
            };
            if check
                .result
                .as_ref()
                .and_then(|v| v["capabilities"][capability].as_bool())
                != Some(true)
            {
                return Err(ApiError::new(
                    "unsupported_command",
                    format!(
                        "This manager does not support {capability}. Open a matching newer manager; existing sessions are left running."
                    ),
                ));
            }
        }
        if let Command::Im {
            action: super::ImCommand::Configure { channel, sealed },
        } = &mut parsed.command
        {
            use std::io::IsTerminal;
            let stdin = std::io::stdin();
            if stdin.is_terminal() {
                return Err(invalid(
                    "Pipe credentials from a trusted local source. Interactive echo is disabled.",
                ));
            }
            *sealed = bot_input(*channel, stdin.lock())?;
        }
        let request = Request {
            schema_version: SCHEMA_VERSION,
            request_id: parsed.request_id,
            caller_session: caller_session.clone(),
            action: parsed.command,
        };
        // Metadata lookup runs off the manager UI thread. Only poll the read,
        // never retry a mutation or reuse its receipt ID for another operation.
        if let Command::Im { action } = &request.action {
            match action {
                super::ImCommand::SendFile { .. } => return send_file(&descriptor, request),
                super::ImCommand::Targets { .. } => return read_targets(&descriptor, request),
                super::ImCommand::Bind {
                    channel,
                    thread: Some(_),
                    ..
                } => {
                    let lookup = Request {
                        request_id: uuid::Uuid::new_v4().to_string(),
                        action: Command::Im {
                            action: super::ImCommand::Targets { channel: *channel },
                        },
                        ..request.clone()
                    };
                    if let Some(error) = read_targets(&descriptor, lookup)?.error {
                        return Err(error);
                    }
                }
                _ => {}
            }
        }
        super::call(&descriptor, request)
    })();
    let response = result.unwrap_or_else(|e| Response::new(&request_id, &instance_id, Err(e)));
    println!(
        "{}",
        serde_json::to_string(&response).expect("serializable response")
    );
    if response.ok {
        0
    } else {
        match response
            .error
            .as_ref()
            .map(|e| e.code.as_str())
            .unwrap_or("")
        {
            "invalid_argument"
            | "invalid_directory"
            | "too_large"
            | "unsupported_version"
            | "unsupported_command" => 2,
            "not_running" => 3,
            "not_found" | "no_current_session" => 4,
            "conflict" | "session_running" | "request_id_reused" => 5,
            "busy" => 6,
            _ => 1,
        }
    }
}

#[cfg(all(windows, test))]
#[test]
fn bot_input_is_bounded_channel_specific_and_redacted() {
    use crate::sidebar::RemoteChannel;
    let channel = RemoteChannel::Feishu;
    let raw = br#"{"id":"private-test-id","secret":"private-test-key"}"#;
    let sealed = bot_input(channel, &raw[..]).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("private-test"));
    let data = crate::user_protection::protect(&sealed, false).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(v[0], "feishu");
    assert_eq!(v[1]["secret"], "private-test-key");
    assert!(bot_input(channel, &[b'x'; 4097][..]).is_err());
    let err = bot_input(channel, &br#"{"secret":"private-test-key"}"#[..]).unwrap_err();
    assert!(!err.message.contains("private-test"));
}
