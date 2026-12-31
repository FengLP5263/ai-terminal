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

If a session fails to start because its folder is unavailable, check `instance capabilities` for `session_directory_recovery`. Run `session show ID` to compare `directory` with the proposed `recovery_directory`. Retry with `session start ID` if the original folder is back. Otherwise run `session recover ID --default` or `session recover ID --directory PATH` after choosing the new location. This saves the folder and starts the session shell. Check `running` and `directory` in the result. A running session or an available original folder prevents replacement. Older managers require an update to change a missing folder.

For Antigravity CLI use `ai-terminal-cli session run ID --agent agy` or `ai-terminal-cli session resume ID --agent agy --conversation-id CHAT_ID`. The alias `antigravity` selects the same CLI. Check the ID with `agy conversations list`.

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

Files and Git diffs share one read-only preview tab per session. Check `capabilities.preview_tabs=true` with `ai-terminal-cli instance capabilities` first. Verify the path and `preview_tab` with `file show` or `git diff`. Use `ai-terminal-cli file pin` or `ai-terminal-cli git pin` to keep the selected tab, just like a double-click. Check `editing` in `file show` after loading. Editable files open in the source editor. Use `file source` and `file preview` to switch views for Markdown, HTML and pinned text SVGs. Raster images, PDFs and diffs stay read-only. A mismatched tab returns `not_found`. On older managers, skip pinning and use their existing open behavior.

When history ends, `git more` returns `queued=false`. Use a loaded commit or working tree change for `git inspect` and `git open-diff`. A rejected request leaves the previous diff open. Check its path and revision before acting on any block.

With `capabilities.word_wrap=true`, use `file wrap --enabled true` or `file wrap --enabled false` for the current text view. Alt+Z toggles the same option. Check `document.word_wrap` in `file show`. It is `null` for unsupported views. Editable SVG source also supports wrapping.

With `capabilities.json_preview=true`, opening a complete JSON file within preview limits returns `document.kind=json` and `document.source=false` in `file show`. Use `file formatted` to read the full formatted listing and `file folds` to list ranges with `line`, `end` and `collapsed`. Both accept `--offset 0 --limit 100`. Use `file fold --line 2` or `file unfold --line 2` with a one-based formatted header from the list. Folding only affects display. Switch with `file source` and `file preview`. `file read` always reads the source page and works as a fallback for older managers. Neither query stores its result in the operation receipt cache.

- With `capabilities.animated_images`, `file open --path RELATIVE` automatically plays animated GIF, WebP and APNG files in the active image tab. Read `document.animation` in `file show` for `state` (`loading`, `playing`, `finished` or `failed`), `frame` and `iteration` (both start at 1). A static image returns `null` after detection. Older managers may omit the field.
When `instance capabilities` reports `capabilities.html_interactive_default=true`, `file open` and `file preview` run supported HTML with scripts and network access. Open only trusted pages. Use `file show` to read `document.html_preview`. It can be `pending`, `starting`, `interactive`, `stopped`, `unavailable` or `source`. Use `file source` to end the preview. Older managers may require a manual start and omit the status. With `html_preview_stop`, `file stop-preview` stops the HTML tab across tab and session switches. Use `file preview` to restart. On older managers, use `file source` to leave the interactive view.

Run `ai-terminal-cli instance capabilities` first. When `capabilities.git_diff_layout` is true, use `--git-diff-layout side_by_side|inline` to set the diff layout for all sessions. The default is side by side. When `capabilities.preview_settings` is true, use `--pasted-image-preview` to control pasted image previews. Skip unsupported options on older managers.

```powershell
ai-terminal-cli settings set --git-diff-layout side_by_side
ai-terminal-cli settings set --pasted-image-preview true
ai-terminal-cli settings show
```

Run `ai-terminal-cli settings show` to check `settings.git_diff_layout` and `settings.pasted_image_preview`. Narrow panes temporarily show inline diffs without changing the saved layout.

- [Settings/windows](../skills/ai-terminal/references/settings.en.md): all visible settings, floating enable/transparency/border/zoom/position, collapsing, hiding and restoring the sidebar, window state and capture. `floating status` returns the bar settings. When enabled, the manager checks for obstructions after events such as app switches. No repeated command is needed.
- Web tabs require `web_tabs`. In the selected session, use `web open [URL]` to create a tab, `web list` to find its ID, `web select ID` to switch and `web close [ID]` to close. Use `web navigate URL`, `web back`, `web forward` or `web reload` on the active web tab. Check the current URL, title, load state and available history with `web show`.
- Local HTML in a web tab also requires `web_local_html`. Run `web open "C:\demo\页面.html"` for a new tab or `web navigate "file:///C:/demo/页面.html"` for the active one. Open only trusted HTML requested by the user. Check `url` and `state` with `web show`. Local addresses are encoded `file:///` URLs. Invalid paths return `invalid_url` and files that fail to load report `failed`.
- Page zoom requires `web_zoom`. Use `web zoom 125` to set the active page to 125% (range 25–500). Reset with `web zoom 100`. Check `zoom_percent` in `web show`.
- `web clear-address` requires `web_clear_address`. It clears and focuses the address field while keeping the page open. In the background, the field stays empty and receives focus when the window returns to the foreground. Check `address_empty` and `url` with `web show`.
- [Files/Git/media](../skills/ai-terminal/references/viewing.en.md): lazy tree, paginated reads, read-only PDF previews, interactive HTML previews, rendered Markdown, image zoom, media playback, Git diffs and block operations. Use `git blocks` to get the block ID and revision for `git stage-block`, `git unstage-block` or `git restore-block`. Restore changes the working tree and requires explicit authorization and `--force`.
- [Terminal interaction](../skills/ai-terminal/references/terminal.en.md): explicit viewport reads, text/keys/local scrolling, stop/restart and unread acknowledgement.

Commands reuse native implementations. Settings validate/save before immediate application. Files/Git/media queue asynchronous work; inspect loading/error and actual results. The CLI does not operate system file pickers, installation/uninstallation, other applications or the user's clipboard, and adds no Git writes absent from the GUI. See `--help` for the complete command list.

When the manager supports `git_diff_base`, a loaded historical `git diff` reports the full IDs of the comparison base and selected commit in `base_commit` and `source.Commit`. A merge uses its first parent. The base is `null` for a root commit and the field is absent for working tree changes. With an older manager, run `git inspect --commit <FULL_SHA>`, query `git commit`, verify `commit.id` and use `commit.parents[0]` as the base if present.

Unreleased changes persist the right-side Files/Git panel by manager session UUID. Switching restores that session's Files tab, Git tab or closed state; new sessions start closed. CLI panel open/close affects the selected session only.

Unreleased changes also separate question notices from lifecycle. Explicit Codex OSC9 `Question:` events show a yellow unread marker in the sidebar/floating bar while the Agent can remain Working. session list/show expose question_unread; viewing/acknowledge clears the notice without implying an answer. Question contents are never retained.

Codex 0.167 Auto notifications may use only a bell for unrecognized terminals, carrying no typed question information. Users can choose `tui.notification_method = "osc9"` in Codex; `tui.notification_condition = "always"` also emits while the terminal remains focused. Custom notification allowlists need async-question. The manager edits no user config and injects no -c options that would disable Codex's shared daemon. Sources: [question notifications](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/chatwidget/notifications.rs), [notification backends](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/notifications/mod.rs).

## Remote chat and attachments

AI Terminal routes plain text replies. Sending an original file requires `capabilities.im_send_file=true`. First check for `capabilities.im_gateway=true` in `instance info`. Check `im status` for the available channels. Newer builds also return `capabilities.im_channels`. Version 0.35.0 supports `wechat` and `feishu`. Version 0.36.0 adds `dingtalk` and `wecom`.

```powershell
ai-terminal-cli instance info
ai-terminal-cli im status
ai-terminal-cli im current --json
ai-terminal-cli im status current
ai-terminal-cli im connect --channel wechat
ai-terminal-cli im targets --channel wechat
ai-terminal-cli im bind current --channel wechat --thread <CODEX_UUID>
ai-terminal-cli im send-file "reports/report.pdf" --turn TURN_ID --json
ai-terminal-cli im delivery DELIVERY_ID --json
ai-terminal-cli im pause --channel wechat
ai-terminal-cli im disconnect --channel wechat
```

- Inspect connections and forwarding with `im status`. `connected=true` and `paused` mean the channel is online without forwarding. Wait for recovery during `reconnecting`. Each channel has one target at most. Multiple channels can share a session. Only the originating chat can supplement the current task. Other senders and channels must resend when idle. Receipts, replies and files go only to the initiating private chat.
- `im current` (also `im status current`) reports the calling session's bindings. Neither `bound` nor `working_channel` establishes send eligibility. The gateway opens delivery after confirmed input submission. Managed terminals use their session identifier. Shared Codex without that identifier requires a unique live binding matching `CODEX_THREAD_ID`. Switching, pausing, exiting or completing the turn invalidates the old TURN_ID.
- `im connect --channel NAME` opens desktop settings. Check `capabilities.im_routing=true` before using the direct actions below. Change credentials, connections or routing only at the user's explicit request. Older managers can suggest a target with `im route ID --channel NAME`. On `confirmation_required`, wait for the user to choose on the desktop.
- `im reconnect --channel NAME` uses saved bot credentials or opens the WeChat QR code for personal approval. Check `saved` in `im status` for a reusable bot profile. Select a target separately after connecting. After disconnecting, use `im forget --channel NAME` to clear that bot's local credentials.
- To connect or replace a Feishu, DingTalk or WeCom bot, use `im configure --channel NAME --stdin`. Pipe a UTF-8 JSON object with `id` and `secret` from a trusted local process, up to 4096 bytes. Only successful authentication replaces the saved values. Keep secrets out of arguments, environment variables, conversations and logs. Never read or relay QR codes, verification codes, private identities or credentials.
- `im targets --channel NAME` lists eligible conversations. Verify `label` and `directory`. Apply a listed `session_id` with `im bind ID --channel NAME` or use `current` inside a managed session. Codex requires `--thread UUID` with the full `thread_id` from the same entry. Omit that option for other Agents. Retry the lookup if `codex_lookup_failed=true`. Never guess an ID.
- `validating` indicates a pending check. Verify `session_id`, `thread_id` and `forwarding` or `working` with `im status`. Managed Codex sessions with native identity follow `/resume` automatically. Refresh targets on `route_error=true`. `im pause --channel NAME` stops forwarding while keeping the connection. `im disconnect --channel NAME` ends the connection. Submitted tasks may keep running.
- For an explicit request to send, return or resend a file, run `ai-terminal-cli im current --json`. Only on success with `result.can_send_file=true`, use `result.turn_id` as TURN_ID in `ai-terminal-cli im send-file "file path" --turn TURN_ID --json`. Send one original per call. Query again on every resend request. The gateway chooses the originating private chat. Without an active IM request, keep delivery local. Never bind or broadcast on your own.
- Report channel acceptance only when `ok=true` and `result.sent=true`. For unknown status with a DELIVERY_ID, check `im delivery DELIVERY_ID` without blindly resending. Explain rejections or failures without exposing local paths in private replies. The running instance keeps up to 64 pending or completed delivery records in memory.
- Use a path relative to the current conversation directory or an absolute local drive path. Desktop files and earlier outputs are supported. Network addresses, parent traversal and reparse points are excluded. With `attachments.limits=channel`, the gateway imposes no file size, turn size or attachment count quotas. Call once per item and check each result. Report `channel_limit` as a platform limit. Never automatically archive, split or retry. Use `--as-file` for images or media as original documents. Empty files stay empty. Feishu returns `empty_file`. The gateway never archives files or infers attachments from prose, Markdown or generation events. Legacy `im attachment PATH` only formats a local `reply_markdown` link.

## Build and verify

```powershell
.\scripts\windows\project.ps1 build
.\target\debug\ai-terminal-cli.exe --help
```

Builds produce three distinct entry points. See [Development scripts](../scripts/README.en.md) and [Runtime/configuration](../.agents/architecture/runtime.en.md).
