# Connect a remote chat to a running agent

[简体中文](remote-chat.md) | English
Open **Remote chat** in the [AI Terminal](../README.en.md) sidebar. You can pair without a running agent. Version 0.34.0 uses the session context menu and supports a single connection with text and images.

## Pair a channel

- **Personal WeChat**. Request a QR code, scan with a [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) account and confirm on the phone. Enter a verification code on the computer if prompted. AI Terminal connects on phone approval. You can close the dialog immediately with × or Esc. Choose **Cancel** to stop waiting for approval. Chat privately with ClawBot.
- **Feishu**. Configure the [official lark-cli](https://github.com/larksuite/cli) with `event consume`. Enable a bot for the default app and subscribe to `im.message.receive_v1` over a persistent connection. Grant private message read, bot send and image/file resource permissions, publish and check availability. Use a dedicated bot to avoid competing consumers. Connect the bot and privately send the pairing code within three minutes. Confirm on the computer. Pairing codes stay out of agent prompts.

### DingTalk and WeCom

Starting with 0.36.0, AI Terminal connects directly to DingTalk and WeCom over outbound connections. Neither requires a public callback URL. Use dedicated bots to avoid competing clients.

- **[DingTalk Stream](https://github.com/open-dingtalk/dingtalk-stream-sdk-python)**. Add a robot to an internal application, choose Stream mode and publish it to your test users. Allow private messaging, file downloads and media uploads. Enter the Client ID (AppKey) and Client Secret (AppSecret) on the desktop. Only internal direct messages with staff IDs are supported.
- **[WeCom AI bot](https://github.com/WecomTeam/aibot-node-sdk)**. Choose API mode with a long connection, configure user access and enable proactive messages. Enter Bot ID and Secret on the desktop. Group webhooks cannot handle private conversations.

Connect, send the code in a private message within three minutes, verify the account suffix and confirm on the computer. Credentials stay in memory for this connection. Pair again after a connection failure. Keep secrets out of commands, chat messages and screenshots.

Send text, one image or one file per direct message. WeCom voice input uses platform transcripts. WeCom can return AMR voice and MP4 video, while DingTalk returns recordings and videos as files. Platform format, size, frequency and permission limits still apply. Send captions separately. Rich text, mixed messages and quoted content are unsupported. Real accounts still need verification.

Pair only accounts you control. Only fresh direct messages from the paired user are accepted. Tasks inherit session permissions and may change files, incur charges or share project content. Approve actions on the computer. The manager does not persist credentials or conversation bodies. External services and CLIs have their own history settings.

## Choose or change the target

The pairing dialog shows the account suffix and target together. Right-click a session to preselect it, or open the sidebar dialog to use the current eligible agent. If the current session is unavailable, the only eligible session is preselected when unique. For WeChat, check the account, target and folder before choosing **Allow forwarding**. For Feishu, DingTalk and WeCom, choose **Connect & forward** or **Pair only** on the computer. For paired channels use **Start forwarding** or **Switch target**. Preselection and tab changes never start forwarding. Reopen the dialog from the channel status in the header.

**Use several channels with one session.** For example, connect WeChat to a Codex session, then pair Feishu and select the same session. AI Terminal reuses its confirmed Codex conversation. Each reply goes only to the requesting chat. The agent shares context across channels, so connect only accounts you trust. Add text, an image or a file in the same chat while the task runs. Codex steers the same turn. Kimi uses Ctrl+S. Other agents receive input through their verified composer and decide when to process it. Retry competing requests from other channels when the agent is idle. The gateway respects pending approvals and local input and withholds replies it cannot attribute. Different sessions can work in parallel.

![WeChat and Feishu share a Codex session with local follow-ups](../assets/readme/remote-chat.en.png)

**With no running session**, keep AI Terminal running. Click the channel name in the header and choose a session to start forwarding without pairing again.

WeChat continues long polling. The official CLI maintains the Feishu subscription. AI Terminal answers DingTalk pings and sends WeCom heartbeats every 25 seconds. Paired channels show **Reconnecting** after transient network failures, with retry delays capped at 30 seconds. Disconnect stops retries. Check the account and reconnect after login expiry, bot authorization failure or a WeCom takeover by another client. Failed messages and attachments are never automatically resent.

Exit, restart or a change of agent identity pauses forwarding and keeps pairing. Confirm another session and resend your message. Paused messages are never replayed. Switching stops further replies from old tasks. Submitted tasks may continue. Pair again after disconnecting or restarting the app. See [CLI and Skill commands](cli.en.md#remote-chat-and-attachments).

## Agent requirements

Claude Code, Qoder CN, Qoder, ZCode and TRAE report the current conversation through status events. Native events identify the running Kimi Code instance. No manual ID is needed.

A channel icon marks the forwarding destination. It appears to the left of the group badge, or at the right edge of an ungrouped row. The row shows up to two icons. A third channel adds “+1” and a fourth adds “+2”. With less space, the row keeps one icon and counts the remaining channels. In the collapsed sidebar, the bottom left of the avatar shows a single icon or the channel count. Hover to see all channels. Pausing, disconnecting or switching removes only that channel’s badge. Remote messages go to the selected running session. Continue typing in that terminal. Questions you start on the desktop and their replies stay local. If the conversation no longer matches, forwarding pauses and the channel stays connected. Select the intended target again.

**Codex** requires a local shared [App Server](https://developers.openai.com/codex/app-server/) session. Standalone mode (`--no-daemon`) is unsupported. AI Terminal checks the known conversation ID first. It preselects a unique conversation when only one terminal and one conversation share a folder. If `/resume` opens a conversation from another folder, the picker shows loaded main conversations matching the native Codex title. Choose by title, folder and the last six characters of the ID. Hover to see the full path. If nothing matches, wait for the native title and refresh. No typing is needed. Confirmation rechecks the ID and the actual folder used for attachments.

**Other agents** require an empty prompt with the terminal scrolled to the bottom. Send short messages up to 2 KiB. Line breaks become spaces. AI Terminal pastes the message without an ID or formatting instructions and verifies the complete draft before submitting. Check any unsent draft before retrying. A change in the observed conversation ID pauses forwarding.

**Only questions sent from the paired chat receive replies there.** Desktop conversations stay on the computer. Claude Code, Qoder CN, Qoder, ZCode and TRAE use submission and completion hooks to receive the final answer independently of terminal dimensions. This requires a CLI version that supplies the relevant fields. Check the desktop if a reply is missing, interrupted or ambiguous. Long replies are split at UTF-8 boundaries into up to eight messages of 3,500 bytes each. A notice identifies truncated replies.

**Kimi Code** binds to the running instance. Pause forwarding before switching chats. The current native completion notification carries no answer. After completion, AI Terminal matches the question and final answer in up to 512 trailing terminal rows. Check the desktop if there was intervening input, the turn has scrolled out of range, the answer exceeds 16 KiB or the layout is unrecognized.

## Send and receive attachments

- Send one attachment per private message. WeChat also accepts a caption. Sending an attachment alone starts a task. PNG, JPEG, WebP and GIF input and normalized PNGs must each fit in 8 MiB. The limit is 24 megapixels, scaled to a 2048-pixel edge. Only the first frame is used. Codex receives native images. Other agents get a temporary path.
- Each file, recording or video can be up to 20 MiB. WeChat uses a voice transcript if available. Other attachments arrive as temporary paths. No extra speech recognition service is used. Actual interpretation depends on the CLI, model and file permissions. Randomized files use `.bin` for unknown extensions and are cleaned up at the end of the task. Crashes can leave files behind. Never execute untrusted attachments.
- In the final reply use `![Result](images/rendering-0.4.9/after.png)` for an image and `[attachment](architecture.en.md)` or `[附件](architecture.en.md)` for a file. Generate a marker with `ai-terminal-cli im attachment "reports/project report.pdf"`. Supported types include common documents, spreadsheets, text, source, archives and media. Use `ai-terminal-cli im current` inside the session to check bindings and delivery instructions. Copy the attachment command’s `reply_markdown` verbatim into the final reply for the gateway to validate and upload. The Skill and CLI provide attachment instructions. The gateway adds no instructions to initial messages or follow-ups.
- Common documents and media also support inline project links labeled with the filename, a download action or “点击查看原图”. HTML qualifies when the filename link is on its own line, the filename label includes a file icon, or the label is a download action. Resumed conversations use their own project directory. The terminal retains the link. The private chat receives the caption and attachment, with local destinations removed from recognized attachment links. Ordinary source and configuration references, bare paths and code blocks stay text. Only project files and images generated in the matching Codex turn qualify. Hidden paths, traversal, filesystem links and network URLs are rejected. Maximum four items and 32 MiB per reply.
- MP4 uses video delivery when recognized. Feishu uses the app icon as its video cover and takes Ogg Opus for voice. WeChat attempts SILK voice messages with file fallback on explicit rejection. Other audio travels as files. Verify actual delivery and platform limits with live accounts.

## If a reply does not arrive

- Confirm the paired account, session and project. A task started at the computer receives no reply in chat. If approval is pending, handle it on the computer.
- A new message can replace a dim Claude Code suggestion. Typed drafts are preserved. If the session is busy, wait for the task to finish. Handle pending approvals on the computer. If submission failed, inspect the prompt for a draft before retrying. Check that the agent is ready, the prompt is empty and the terminal is scrolled to the bottom.
- For missing attachments, check the marker, path, size and bot resource permissions. Check the computer for truncated replies.
