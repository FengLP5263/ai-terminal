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
