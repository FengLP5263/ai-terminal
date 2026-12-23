# Explicit terminal interaction and session lifecycle

[简体中文](terminal.md) | English

Requires native_controls. Use terminal content only when needed for the task; ordinary grouping, colors and renames need no screen reads. Target full UUIDs; managed callers may use current (caller, not GUI active). Commands address only real PTYs owned by this manager.

```powershell
ai-terminal-cli terminal read <UUID> --offset 0 --limit 100
ai-terminal-cli terminal write <UUID> --text 'Text to enter'
ai-terminal-cli terminal write <UUID> --file input.txt
ai-terminal-cli terminal write <UUID> --file -
ai-terminal-cli terminal key <UUID> --key escape
ai-terminal-cli terminal scroll <UUID> --lines 20
ai-terminal-cli terminal scroll <UUID> --offset 0
```

read returns the current visible grid, scope=current_viewport, without copying the entire 5,000-line history. offset/limit paginate that screen response. Use scroll then read for history: positive lines moves toward older output, offset=0 returns to the bottom. Screen text is not a completion signal; session show's native activity remains authoritative.

write accepts at most 64 KiB of UTF-8 without NUL. Choose --text or --file; file `-` reads stdin. By default it only enters text. Explicit --submit also sends Enter and may execute a Shell command or submit a model task, so it must fit the user's authorized scope. Never automatically answer trust/login/permission dialogs. Do not inject arbitrary input into an unknown running program to start an Agent; use session run.

Text follows terminal paste mode (ESC stripped in bracketed paste; ordinary newlines normalized to CR). This is not an attachment API or system clipboard simulation. Keys: enter, escape, tab, backspace, up/down/left/right, home/end, page_up/page_down, ctrl_c/ctrl_d/ctrl_l/ctrl_z. Arrow sequences respect application cursor mode. scroll changes only local history, sending no CLI mouse/arrow input. Choose --lines or --offset, bounded to 5,000.

Input/read contents are transient bounded request/response data, never manager logs, workspace data or receipts. Mutation receipts store SHA-256 request fingerprints and acknowledgements; read contents are excluded. Agents/Shells may retain their own inputs under their settings, which the manager does not change. Avoid sensitive content in command logs; use stdin/files if needed and manage files under the caller's own policy.

```powershell
ai-terminal-cli session acknowledge <UUID>
ai-terminal-cli session stop <UUID> --force
ai-terminal-cli session restart <UUID> --force
ai-terminal-cli session start <UUID>
```

acknowledge clears unread without selecting. stop ends the owned process tree but keeps UUID, group, color and order; restart creates a new Shell. Stopping/restarting a running terminal requires --force; restart of an unstarted session does not. To relaunch an Agent, explicitly stop the old program then session run; run refuses an already running Shell. process_id identifies the actual PTY; running is not task readiness/completion. session close additionally removes navigation metadata.

Newlines in multiline text can themselves execute commands in ordinary terminal mode. --submit controls an additional final Enter; it does not escape Shell syntax.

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
- Only when asked to return a file, check that it can be shared with this chat, then pass the project-relative path to `im attachment` and paste `reply_markdown` verbatim into the final reply (automatic image or file format, fall back to `markdown` on older versions), e.g. `[attachment](sessions.en.md)`. The command only formats a marker and returns `sent=false`. The sender checks the file path and size at delivery. Avoid code blocks. Use standard Markdown image syntax for images. Local desktop turns never relay replies.
- Project files are limited to 20 MiB each, images to 8 MiB, with up to four items and 32 MiB per reply. WeChat prefers a voice transcript when available. Other recordings, videos and files arrive as temporary paths. WeChat SILK replies await live testing. Feishu uses Ogg Opus. Other audio travels as files. Never auto-run attachments or use a temporary input path for outgoing files.
