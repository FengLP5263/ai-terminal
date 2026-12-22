# Connect WeChat or Feishu to a running agent

[简体中文](remote-chat.md) | English
Open **Remote chat** in the [AI Terminal](../README.en.md) sidebar. You can pair without a running agent. Version 0.34.0 uses the session context menu and supports a single connection with text and images.

## Pair a channel

- **Personal WeChat**. Request a QR code, scan with a [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) account and confirm on the phone. Enter any verification code and confirm the account on the computer. Chat privately with ClawBot.
- **Feishu**. Configure the [official lark-cli](https://github.com/larksuite/cli) with `event consume`. Enable a bot for the default app and subscribe to `im.message.receive_v1` over a persistent connection. Grant private message read, bot send and image/file resource permissions, publish and check availability. Use a dedicated bot to avoid competing consumers. Connect the bot and privately send the pairing code within three minutes. Confirm on the computer. Pairing codes stay out of agent prompts.

Pair only accounts you control. Only fresh direct messages from the paired user are accepted. Tasks inherit session permissions and may change files, incur charges or share project content. Approve actions on the computer. The manager does not persist credentials or conversation bodies. External services and CLIs have their own history settings.

## Choose or change the target

Select a running agent per channel, verify the name, directory and conversation ID, then choose **Forward to this session**. Right-click a session to preselect it. Two channels can use different targets simultaneously. Changing tabs or closing the dialog leaves routing unchanged. Reopen it from the channel status in the header.

Exit, restart or a change of agent identity pauses forwarding and keeps pairing. Confirm another session and resend your message. Paused messages are never replayed. Switching stops further replies from old tasks. Submitted tasks may continue. Pair again after disconnecting or restarting the app. See [CLI and Skill commands](cli.en.md#remote-chat-and-attachments).

## Agent requirements

**Codex** requires a local shared [App Server](https://developers.openai.com/codex/app-server/) session. Standalone mode (`--no-daemon`) is unsupported. Check the ID if sessions share a directory.

**Other agents** require an empty prompt with the terminal scrolled to the bottom. Send short messages up to 2 KiB. Line breaks become spaces. AI Terminal pastes the message without an ID or formatting instructions and verifies the complete draft before submitting. Check any unsent draft before retrying. A change in the observed conversation ID pauses forwarding.

**Only questions sent from the paired chat receive replies there.** Desktop conversations stay on the computer. Claude Code, Qoder CN, Qoder, ZCode and TRAE use submission and completion hooks to receive the final answer independently of terminal dimensions. This requires a CLI version that supplies the relevant fields. Check the desktop if a reply is missing, interrupted or ambiguous. Long replies are split at UTF-8 boundaries into up to eight messages of 3,500 bytes each. A notice identifies truncated replies.

**Kimi Code** binds to the running instance. Disconnect before switching chats. The current native completion notification carries no answer. After completion, AI Terminal matches the question and final answer in up to 512 trailing terminal rows. Check the desktop if there was intervening input, the turn has scrolled out of range, the answer exceeds 16 KiB or the layout is unrecognized.

## Send and receive attachments

- Send one attachment per private message. WeChat also accepts a caption. Sending an attachment alone starts a task. PNG, JPEG, WebP and GIF input and normalized PNGs must each fit in 8 MiB. The limit is 24 megapixels, scaled to a 2048-pixel edge. Only the first frame is used. Codex receives native images. Other agents get a temporary path.
- Each file, recording or video can be up to 20 MiB. WeChat uses a voice transcript if available. Other attachments arrive as temporary paths. No extra speech recognition service is used. Actual interpretation depends on the CLI, model and file permissions. Randomized files use `.bin` for unknown extensions and are cleaned up at the end of the task. Crashes can leave files behind. Never execute untrusted attachments.
- In the final reply use `![Result](images/rendering-0.4.9/after.png)` for an image and `[attachment](architecture.en.md)` or `[附件](architecture.en.md)` for a file. Generate a marker with `ai-terminal-cli im attachment "reports/project report.pdf"`. Supported types include common documents, spreadsheets, text, source, archives and media. Ordinary links and code blocks stay text. Only project files and images generated in the matching Codex turn qualify. Hidden paths, traversal, filesystem links and network URLs are rejected. Maximum four items and 32 MiB per reply.
- MP4 uses video delivery when recognized. Feishu uses the app icon as its video cover and takes Ogg Opus for voice. WeChat attempts SILK voice messages with file fallback on explicit rejection. Other audio travels as files. Verify actual delivery and platform limits with live accounts.

## If a reply does not arrive

- Confirm the paired account, session and project. A task started at the computer receives no reply in chat. If approval is pending, handle it on the computer.
- If submission failed, inspect the prompt for a draft before retrying. Check that the agent is ready, the prompt is empty and the terminal is scrolled to the bottom.
- For missing attachments, check the marker, path, size and bot resource permissions. Check the computer for truncated replies.
