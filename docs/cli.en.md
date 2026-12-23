# Native management CLI

[简体中文](cli.md) | English

Starting with 0.14.0, ai-terminal-cli.exe lets people and Agents manage a running AI Terminal. It ships beside the manager and hook helper; managers through 0.13.0 do not expose this interface. Full Windows releases include the CLI; the Agent Skill is also available as a separate ZIP.

## Quick start

Open the matching ai-terminal.exe, then inside its Shell/Agent:

```powershell
ai-terminal-cli instance info --json
ai-terminal-cli session list --json
ai-terminal-cli session rename current --name 'Coordinator' --json
```

Create and explicitly launch a member:

```powershell
$r = ai-terminal-cli session create --name 'Frontend ✨' --directory $PWD.Path --color blue --json | ConvertFrom-Json
if (-not $r.ok) { throw $r.error.message }
ai-terminal-cli session run $r.result.results[0].id --agent codex --json
```

Creation does not start a process. session start launches a Shell; session run launches a selected Agent only when no terminal is running. A restart does not automatically run Agents again. Login, trust and model tasks retain the CLI's own interaction; the manager does not submit prompts or approve permissions.

Continuing existing work requires the Agent's historical conversation; starting its process does not restore that conversation. Unreleased changes add `session resume <manager-UUID> --agent codex --conversation-id <Codex-UUID>`. Check agent_resume capability first; the 0.14.0 release does not support it. See the [session reference](../skills/ai-terminal/references/sessions.en.md#starting-versus-resuming-a-conversation) for distinct IDs, safe restoration from an existing Shell and verification.

External callers use the full executable path and, if needed, --data-dir to select manager metadata, not the project directory. User PATH is unchanged; owned child processes temporarily receive the executable path and AI_TERMINAL_CLI. current identifies the caller, not GUI selection. External callers query full UUIDs first.

## Commands and teams

- [Session reference](../skills/ai-terminal/references/sessions.en.md): query, create, rename, color, start, activate, close.
- [Groups and ordering](../skills/ai-terminal/references/groups.en.md): the representative follows global session order.
- [Team plans](../skills/ai-terminal/references/teams.en.md): create members, reference the primary session, group and order, with dry-run and revision checks.
- [Protocol/troubleshooting](../skills/ai-terminal/references/protocol.en.md): JSON, exit codes, receipts, instance selection and limits.
- [Install/use the Agent Skill](skills.en.md).

Batches validate all metadata before atomic persistence and UI synchronization; failures do not leave partial teams. Existing terminals retain their processes. Startup/closure are separate commands; closing a running session requires --force. Dissolving keeps members. This version provides explicit terminal reads/input when needed for a task, without retaining content or proxying models.

## Native operation coverage

0.14.0 extends the CLI across the workspace's main native operations. Confirm native_controls using `instance capabilities` first:

```powershell
ai-terminal-cli floating set --enabled true --transparency 50
ai-terminal-cli settings set --language en --scale 114
ai-terminal-cli panel open files
ai-terminal-cli file open --path README.md
```

- [Settings/windows](../skills/ai-terminal/references/settings.en.md): all visible settings, floating enable/transparency/border/zoom/position, collapsing, hiding and restoring the sidebar, window state and capture.
- [Files/Git/media](../skills/ai-terminal/references/viewing.en.md): lazy tree, paginated reads, read-only PDF previews, static HTML previews, rendered Markdown, image zoom, media playback and read-only Git.
- [Terminal interaction](../skills/ai-terminal/references/terminal.en.md): explicit viewport reads, text/keys/local scrolling, stop/restart and unread acknowledgement.

Commands reuse native implementations. Settings validate/save before immediate application. Files/Git/media queue asynchronous work; inspect loading/error and actual results. The CLI does not operate system file pickers, installation/uninstallation, other applications or the user's clipboard, and adds no Git writes absent from the GUI. See `--help` for the complete command list.

Unreleased changes persist the right-side Files/Git panel by manager session UUID. Switching restores that session's Files tab, Git tab or closed state; new sessions start closed. CLI panel open/close affects the selected session only.

Unreleased changes also separate question notices from lifecycle. Explicit Codex OSC9 `Question:` events show a yellow unread marker in the sidebar/floating bar while the Agent can remain Working. session list/show expose question_unread; viewing/acknowledge clears the notice without implying an answer. Question contents are never retained.

Codex 0.167 Auto notifications may use only a bell for unrecognized terminals, carrying no typed question information. Users can choose `tui.notification_method = "osc9"` in Codex; `tui.notification_condition = "always"` also emits while the terminal remains focused. Custom notification allowlists need async-question. The manager edits no user config and injects no -c options that would disable Codex's shared daemon. Sources: [question notifications](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/chatwidget/notifications.rs), [notification backends](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/notifications/mod.rs).

## Remote chat and attachments

Check for `capabilities.im_gateway=true` in `instance info`. Choose individual commands as needed. Check `im status` for the available channels. Newer builds also return `capabilities.im_channels`. Version 0.35.0 supports `wechat` and `feishu`. Version 0.36.0 adds `dingtalk` and `wecom`.

```powershell
ai-terminal-cli instance info
ai-terminal-cli im status
ai-terminal-cli im current
ai-terminal-cli im status current
ai-terminal-cli im connect --channel wechat
ai-terminal-cli session list
ai-terminal-cli im route current --channel wechat
ai-terminal-cli im attachment "reports/project report.pdf"
ai-terminal-cli im pause --channel wechat
ai-terminal-cli im disconnect --channel wechat
```

- `im status` reports channel state, target manager UUID and media limits. Pairing is independent of routing. Starting with 0.36.0, `paused` with `connected=true` means paired without forwarding. Wait for `reconnecting` to finish before attempting to pair again. Each channel has at most one target. Starting with 0.36.0, several channels can share a session. Confirm each separately and check for the same `session_id` in `im status`. The originating private chat can add instructions and receives the reply. Retry competing requests from other channels when idle.
- With `capabilities.im_current`, run `im current` (equivalent to `im status current`) in the calling session or `im status ID` with its manager ID externally. Check `bound`, `channels`, `working_channel` and `attachments`. Paused channels are excluded. A working channel does not establish the origin of a desktop request. On older builds match `caller_session` from `instance info` against `session_id` from `im status`. Never infer the caller from the selected tab.
- Use `ai-terminal-cli im connect --channel dingtalk` or `ai-terminal-cli im connect --channel wecom` only when the instance lists that channel. Let the user enter credentials on the desktop. Never pass them via CLI, environment or chat.
- `connect` opens desktop pairing. Starting with 0.36.0, the user confirms WeChat on their phone and may dismiss the dialog immediately. Authorize forwarding to a specific session on the desktop. Confirm private bot pairing on the computer. Check im status first. Skip route if the desired target is already forwarding. Never read or relay QR codes, pairing codes, private identities or credentials.
- `route` proposes a target. Replace `current` with a verified manager UUID if needed. For Codex, the desktop detects loaded conversations in that folder. After a cross-folder `/resume`, check the folder and select a match for the native title on the desktop. The optional `--thread <conversation UUID>` is for an already verified Codex conversation. After `confirmation_required`, wait for desktop approval and verify `session_id` with state `forwarding` or `working`. A `paused` channel can be routed again without pairing.
- `pause` revokes routing and retains pairing. `disconnect` ends the channel. Submitted tasks may continue. Make changes only on request.
- Only when asked to return a file, check that it can be shared with this chat, then pass the project-relative path to `im attachment` and paste `reply_markdown` verbatim into the final reply (automatic image or file format, fall back to `markdown` on older versions), e.g. `[attachment](architecture.en.md)`. The command only formats a marker and returns `sent=false`. The sender checks the file path and size at delivery. Avoid code blocks. For images use `![Result](images/rendering-0.4.9/after.png)`. Local desktop turns never relay replies.
- Project files are limited to 20 MiB each, images to 8 MiB, with up to four items and 32 MiB per reply. WeChat prefers a voice transcript when available. Other recordings, videos and files arrive as temporary paths. WeChat SILK replies await live testing. Feishu uses Ogg Opus. Other audio travels as files. Never auto-run attachments or use a temporary input path for outgoing files.

## Build and verify

```powershell
.\scripts\windows\project.ps1 build
.\target\debug\ai-terminal-cli.exe --help
```

Builds produce three distinct entry points. See [Development scripts](../scripts/README.en.md) and [Runtime/configuration](../.agents/architecture/runtime.en.md).
