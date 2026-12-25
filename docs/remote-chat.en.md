# Connect a remote chat to a running agent

[简体中文](remote-chat.md) | English
Open **Remote chat** in the [AI Terminal](../README.en.md) sidebar. You can connect without a running agent. Version 0.34.0 uses the session context menu and supports a single connection with text and images.

## Connect a channel

- **Personal WeChat**. Request a QR code, scan with a [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) account and confirm on the phone. Enter a verification code on the computer if prompted. Click × or press Esc to cancel a pending login. If you already confirmed on your phone, closing the dialog keeps the connection even if the confirmation reaches your computer a moment later. Chat privately with ClawBot.

### Feishu, DingTalk and WeCom

AI Terminal connects directly to all three bots. You don’t need a desktop chat app, a command-line tool or a public callback URL. Use dedicated bots to avoid competing clients.

- **Feishu**. Enable the bot in a custom app and subscribe to `im.message.receive_v1` over a persistent connection. Grant private message read, bot send and image/file resource permissions, publish and check availability. Enter the App ID and App Secret on the desktop. Grant `im:message.reactions:write_only` or a scope that includes it for [OK reactions](https://open.feishu.cn/document/server-docs/im-v1/message-reaction/create). Text, images and files arrive as new direct messages without quoting the original message.
- **[DingTalk Stream](https://github.com/open-dingtalk/dingtalk-stream-sdk-python)**. Add a robot to an internal application, choose Stream mode and publish it to your test users. Allow private messaging, file downloads and media uploads. Enter the Client ID (AppKey) and Client Secret (AppSecret) on the desktop. Only internal direct messages with staff IDs are supported.
- **[WeCom AI bot](https://github.com/WecomTeam/aibot-node-sdk)**. Choose API mode with a long connection, configure user access and enable proactive messages. Enter Bot ID and Secret on the desktop. Group webhooks cannot handle private conversations.

Restrict bot access in the platform settings. Enter the credentials on the computer and click **Connect**. The status changes to **Connected** after authentication. Keep secrets out of commands, chats and screenshots.

Send text, one image or one file per direct message. WeCom voice input uses platform transcripts. WeCom can return AMR voice and MP4 video. Feishu and DingTalk return recordings and videos as files. Platform format, size, frequency and permission limits still apply. Send captions separately. Rich text, mixed messages and quoted content are unsupported. Real accounts still need verification.

**The IM platform controls bot access.** Anyone who can message the bot privately can submit tasks to the selected session and share its context and permissions. Limit access to yourself if possible. AI Terminal ignores group messages, mentions in groups, stale events and duplicates. Tasks may change files, incur charges or share project content. Approve actions on the computer. The manager does not persist conversation bodies. External services and CLIs have their own history settings.

### Saved bots and reconnection

Feishu, DingTalk and WeCom connections each keep one credential set. After authentication, Windows DPAPI encrypts the ID and secret for the current Windows user in the local data directory. Use your own Windows account.

- Click **Reconnect** to use saved credentials. Restarting never reconnects or resumes forwarding automatically.
- Disconnect to edit the ID or enter a replacement secret. Failed authentication keeps the previous record.
- **Forget** deletes this channel’s credentials on this PC. The platform bot remains available.
- Scan a new QR code to reconnect WeChat.

## Choose or change the target

Click **Choose a session** and pick a conversation directly from the list. Codex entries show the title and folder. Hover for the full path and ID. The context menu and `im route` suggest a target. Use `im targets` for the same choices and `im bind` to apply one directly. Choose **No forwarding** to stay connected, or **Disconnect** to go offline. Switching tabs leaves the target unchanged.

**Several channels can share a session.** For example, select the same Codex session in WeChat and Feishu. Start in WeChat and add details in that private chat. A different sender or channel gets a busy notice. The gateway discards that input. Resend it after completion. A new task started in Feishu when idle returns only to Feishu. Shared sessions retain their conversation history. Use separate sessions to isolate context.

**A receipt confirms submission.** For each accepted message or follow-up, Feishu and DingTalk try an OK reaction on the original message. An explicit rejection triggers a standalone 👌. WeChat and WeCom send 👌 directly in the originating private chat. An uncertain network result never triggers a second attempt. Failed receipts do not cancel the task. Wait for the final reply for the outcome.

Codex steers the same turn. Kimi uses Ctrl+S. Other agents receive input through their verified composer and decide when to process it. The gateway respects pending approvals and local input and withholds replies it cannot attribute. Different sessions can work in parallel.

![WeChat and Feishu share a Codex session with local follow-ups](../assets/readme/remote-chat.en.png)

**With no running session**, keep AI Terminal running. Click the channel name in the header and choose a session to start forwarding without reconnecting.

WeChat continues long polling. Feishu uses WebSocket heartbeats. AI Terminal answers DingTalk pings and sends WeCom heartbeats every 25 seconds. Connected channels show **Reconnecting** after transient network failures, with retry delays capped at 30 seconds. Disconnect stops retries. Check the account and reconnect after login expiry, bot authorization failure or a WeCom takeover by another client. Failed messages and attachments are never automatically resent.

Exit, restart or a change of agent identity pauses forwarding and keeps the connection. Choose another session and resend your message. Paused messages are never replayed. Switching stops further replies from old tasks. Submitted tasks may continue. Connect manually and select a target after disconnecting or restarting the app. See [CLI and Skill commands](cli.en.md#remote-chat-and-attachments).

## Agent requirements

Claude Code, Qoder CN, Qoder, ZCode and TRAE report the current conversation through status events. Native events identify the running Kimi Code instance. No manual ID is needed.

A channel icon marks the forwarding destination. It appears to the left of the group badge, or at the right edge of an ungrouped row. The row shows up to two icons. A third channel adds “+1” and a fourth adds “+2”. With less space, the row keeps one icon and counts the remaining channels. Collapsing the sidebar hides channel icons and counts. Hover over the avatar to see the channel names. Pausing, disconnecting or switching removes only that channel’s badge. Remote messages go to the selected running session. Continue typing in that terminal. Questions you start on the desktop and their replies stay local. If the conversation no longer matches, forwarding pauses and the channel stays connected. Select the intended target again.

**Codex** requires a local shared [App Server](https://developers.openai.com/codex/app-server/) session. Standalone mode (`--no-daemon`) is unsupported. A normal Codex launch through AI Terminal with the local shared service already running enables a native conversation ID for that invocation. When you use `/resume`, bound channels stop forwarding to the old thread and follow after checking the new ID and folder, including untitled and cross-folder conversations. Messages during the check are never replayed. If verification fails, channels stay connected with forwarding paused. Older terminals, direct executable launches and custom arguments may lack the identifier. In those cases choose **No forwarding** before switching, then refresh and select the new conversation manually.

**Other agents** require an empty prompt with the terminal scrolled to the bottom. Send short messages up to 2 KiB. Line breaks become spaces. AI Terminal pastes the message without an ID or formatting instructions and verifies the complete draft before submitting. Check any unsent draft before retrying. A change in the observed conversation ID pauses forwarding.

**Only the originating private chat receives the final reply and attachments.** Desktop conversations stay on the computer. Claude Code, Qoder CN, Qoder, ZCode and TRAE use submission and completion hooks to receive the final answer independently of terminal dimensions. This requires a CLI version that supplies the relevant fields. Check the desktop if a reply is missing, interrupted or ambiguous. Long replies are split at UTF-8 boundaries into up to eight messages of 3,500 bytes each. A notice identifies truncated replies.

**Kimi Code** binds to the running instance. Pause forwarding before switching chats. The current native completion notification carries no answer. After completion, AI Terminal matches the question and final answer in up to 512 trailing terminal rows. Check the desktop if there was intervening input, the turn has scrolled out of range, the answer exceeds 16 KiB or the layout is unrecognized.

## Send and receive attachments

- Send one attachment per private message. WeChat also accepts a caption. Sending an attachment alone starts a task. PNG, JPEG, WebP and GIF inputs are decoded up to 24 megapixels, scaled to a 2048-pixel edge. Only the first frame is used. Codex receives native images. Other agents get a temporary path.
- Receiving large files requires temporary disk space. WeChat uses a voice transcript if available. Other attachments arrive as temporary paths. No extra speech recognition service is used. Actual interpretation depends on the CLI, model and file permissions. Randomized files use `.bin` for unknown extensions and are cleaned up at the end of the task. Crashes can leave files behind. Never execute untrusted attachments.
- Ask the agent to send a specific file or image. The [AI Terminal Skill](skills.en.md) guides it to check the current turn using `im current` and submit the requested file via [`im send-file`](cli.en.md#remote-chat-and-attachments). Only the originating private chat receives it. Paths, Markdown links and generation records never trigger uploads.
- Request files from the current conversation, desktop or earlier tasks. The gateway streams attachments without per-file or per-turn size or count quotas. Actual limits depend on the channel and account. Platform rejections return errors. Use `--as-file` to send an image as a document. The gateway preserves original filenames and bytes. Zero-byte files on Feishu produce an explicit error without creating an archive.
- WeChat and WeCom try to send MP4 as video. Feishu and DingTalk return audio and video as files. WeChat attempts SILK voice messages with file fallback on explicit rejection. Other audio travels as files. Verify actual delivery and platform limits with live accounts.

## If a reply does not arrive

- Check the channel, session and project. A task started at the computer receives no reply in chat. If approval is pending, handle it on the computer.
- A new message can replace a dim Claude Code suggestion. Typed drafts are preserved. If the session is busy, wait for the task to finish. Handle pending approvals on the computer. If submission failed, inspect the prompt for a draft before retrying. Check that the agent is ready, the prompt is empty and the terminal is scrolled to the bottom.
- For missing attachments, check the CLI delivery result, file path, size and bot resource permissions. Check the computer for truncated replies.
