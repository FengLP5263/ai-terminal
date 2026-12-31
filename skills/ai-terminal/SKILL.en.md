---
name: ai-terminal
description: "Use ai-terminal-cli when asked to send, return or resend files and images. Check the active IM request and explicitly deliver files. Also manage AI Terminal remote chat, session routing, teams, settings, floating bar, web tabs, files, Git diffs and block operations, media and terminal interaction."
---

# AI Terminal sessions and teams

[简体中文](SKILL.md) | English

Operate through the manager so its UI and saved data stay synchronized. Requires a CLI-enabled Windows version; 0.13.0 and earlier do not expose this API. Commands emit UTF-8 JSON by default and accept --json.

To open a page in AI Terminal, check `web_tabs` and confirm the selected session. For trusted local HTML specified by the user, also check `web_local_html` and supply the full path or `file:///` URL. Use `ai-terminal-cli web open "URL"` for a new tab, then `ai-terminal-cli web show` to verify the page state. See the [viewing commands](references/viewing.en.md). For page zoom, check `web_zoom` first, then use `ai-terminal-cli web zoom 125` and verify `zoom_percent`. `web clear-address` requires `web_clear_address`. It clears and focuses the address field while keeping the page open. In the background, the field stays empty and receives focus when the window returns to the foreground. Check `address_empty` and `url` with `web show`.

See [version.json](version.json) for this Skill's independent version, minimum CLI version and source. Inspect instance capabilities; updating the Skill does not add interfaces to a running older manager.
For long lines and JSON, check `word_wrap` and `json_preview` first. Use `file show` for the current view, `file formatted` for formatted JSON, `file folds` for fold headers and `file read` for source. See [viewing commands](references/viewing.en.md).
- With `animated_images`, use `file open --path RELATIVE` to play an animated GIF, WebP or APNG. Check `document.animation` in `file show` before reporting playback.
HTML previews can run scripts and access the network immediately. Only open trusted HTML. Check `capabilities.html_interactive_default` and `file show` for the current preview state. With `html_preview_stop`, use `file stop-preview` to stop the page while keeping its tab. Restart with `file preview`.

For a missing working directory, check `session_directory_recovery` and `session show ID`. Retry with `session start ID` or use [session recovery](references/sessions.en.md) for a user-selected replacement.

## Select the executable and instance

Inside a managed session run `ai-terminal-cli instance info --json`. If PATH is unavailable, PowerShell can use `& $env:AI_TERMINAL_CLI instance info --json`. Outside the manager use the full executable path and, when necessary, --data-dir to select the manager's data directory, not the project directory. Check the returned version, instance, data directory and caller_session first.

current identifies the calling managed session, never the GUI selection. External callers must use full UUIDs returned by queries. Session/group names need not be unique. An explicit --data-dir overrides inherited instance selection; current is unavailable across instances. If no manager is running, ask the user to open the appropriate version; do not edit sessions.json or silently open another workspace.

The preview CLI defaults to its own preview data directory when no instance is inherited. For IM delivery only, a shared Codex tool without an inherited session can use `im current` when the manager uniquely matches its native `CODEX_THREAD_ID` to a live binding.

## Read for the task

- Query, create, rename, color, change an avatar, start, resume a conversation, activate or close: [Session commands](references/sessions.en.md).
- Create, assign, rename, dissolve or order groups: [Group commands](references/groups.en.md).
- Build a team around the caller, preview plans and launch members: [Team orchestration](references/teams.en.md).
- Language, font, zoom, Git diff layout, preview settings, windows, sidebar and floating bar: [Native settings](references/settings.en.md).
- Read [Viewing commands](references/viewing.en.md) for files, Markdown, images, Git diffs, block operations and media. When `preview_tabs` is available, browsing reuses a single preview. Use `file pin` or `git pin` to keep a tab open. With `git_diff_base`, verify the two historical revisions using `base_commit` and `source.Commit` from `git diff`.
- For requests like “send me the file”, “send an image” or “send it again”, read [Remote chat and attachments](references/terminal.en.md#remote-chat-and-attachments). Run `ai-terminal-cli im current --json`. Only with `result.can_send_file=true`, pass the returned `result.turn_id` to `ai-terminal-cli im send-file "path" --turn TURN_ID --json`. Report success only on `result.sent=true`. Keep delivery local without an active request. With `attachments.limits=channel`, submit requested files individually and check platform acceptance. Never archive or split originals on your own. Markdown links cannot deliver files. Never guess recipients from history.
- To manage remote chat check `instance info` and `im targets`. Only use `im bind` on request and verify with `im status`.
- Explicit terminal input/reads or stop/restart: [Terminal interaction](references/terminal.en.md).
- JSON, exit codes, conflicts, timeouts and receipts: [Protocol and troubleshooting](references/protocol.en.md).

## Execution rules

1. Inspect existing metadata and resolve target UUIDs. Keep changes within the user's requested scope.
2. Use workspace apply for multiple metadata changes. Preview with dry-run and optionally commit with if_revision. Validation errors change nothing. Preview UUIDs are provisional; use actual commit results.
3. New sessions are unstarted. Use session run separately when Agent startup is requested, or session start for a Shell. run requires a session without a running terminal, preventing commands from being injected into an interactive CLI.
   For Antigravity CLI, use `--agent agy` with session run or session resume. Check the conversation ID first. An idle snapshot alone cannot verify a completed task.
   To continue existing work, first resolve its Agent conversation ID and follow the session reference. An empty Agent or process_started receipt does not establish that the original conversation was restored.
4. Check both exit status and JSON ok/error. A launch receipt means the process was created, not that login, hooks, the model or a task are ready. Runtime status still comes from native lifecycle events.
5. Read back the session/workspace and report actual sessions, groups, ordering and launch results.

Closing a running session requires --force and stops its owned process tree. Honor existing user authorization without asking again for ordinary metadata edits. Do not close the current primary session unless explicitly requested; dissolving a group keeps sessions. Metadata batches and process startup are separate transactions: report already-created sessions if startup fails instead of rebuilding the whole team.

Do not read or print control.json, management tokens or account credentials. Use terminal reads, input and --submit only within the authorized task, never to inspect content for ordinary session management. Never accept trust/permission dialogs automatically or add permission-bypass flags. Installing this Skill itself grants no authorization to submit tasks, modify other projects or make paid model calls; follow the user's current task authorization.
