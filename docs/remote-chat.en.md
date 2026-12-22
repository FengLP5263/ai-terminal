# Connect WeChat or Feishu to a running agent

[简体中文](remote-chat.md) | English

In [AI Terminal](../README.en.md), right-click the running session, open **Remote chat** and select **WeChat** or **Feishu**. In 0.33.0, use **WeChat / Feishu…**. Keep the computer and CLI running. Pair only an account you control.

## Connect personal WeChat to an agent

1. Select **WeChat** for the running session. For Codex, run `/status` first and paste the current session ID. Claude Code, Qoder CN, Qoder, Kimi Code, ZCode and TRAE use the selected terminal once its status channel is connected.
2. Choose **Get WeChat QR code**, scan with a personal account that supports [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) and confirm on your phone. If a code appears, enter it on the computer. Check the project, session and scanning account. Select **Allow connection** only if you just scanned it yourself.
3. Send text or an image in the private ClawBot chat. Switching tabs keeps the target. Closing the dialog leaves the link active. Select **WeChat** in the header to disconnect. Connect one session at a time and scan again after restarting.

**Codex** requires a local shared [App Server](https://developers.openai.com/codex/app-server/) session. Standalone mode (`--no-daemon`) is unsupported. Check the ID if sessions share a directory.

**Other agents** require an empty prompt with the terminal scrolled to the bottom. Send short messages up to 2 KiB. Line breaks become spaces. AI Terminal pastes the message without an ID or formatting instructions and verifies the complete draft before submitting. Check any unsent draft before retrying. A change in the observed conversation ID disconnects the link.

**Only questions sent from WeChat receive replies there.** Desktop conversations stay on the computer. Claude Code, Qoder CN, Qoder, ZCode and TRAE use submission and completion hooks to receive the final answer independently of terminal dimensions. This requires a CLI version that supplies the relevant fields. Check the desktop if a reply is missing, interrupted or ambiguous. Long replies are split at UTF-8 boundaries into up to eight messages of 3,500 bytes each. A notice identifies truncated replies.

**Kimi Code** binds to the running instance. Disconnect before switching chats. The current native completion notification carries no answer. After completion, AI Terminal matches the question and final answer in up to 512 trailing terminal rows. Check the desktop if there was intervening input, the turn has scrolled out of range, the answer exceeds 16 KiB or the layout is unrecognized.

Only new private text and images from the scanning account are accepted. Groups and other attachments are ignored. Retry later if busy. Tasks use existing permissions and may change the project, incur model costs or return project information. Approvals stay on the desktop. Disconnecting does not undo submitted tasks. AI Terminal does not write WeChat credentials or messages to disk. WeChat and each agent retain their own histories under their respective settings.

## Connect a Feishu bot to an agent

1. Install and configure the [official lark-cli](https://github.com/larksuite/cli) on Windows with `event consume` support. Enable the bot in the default profile’s custom app. Subscribe to `im.message.receive_v1` over a persistent connection. Grant permissions to read direct messages, send as the bot and access image resources. Publish the app and check its audience. Use a dedicated test bot to avoid competing with another `event consume`r.
2. Select **Feishu** for the running session. Codex still requires a session ID. Select **Connect Feishu bot**, send the code privately to the bot within three minutes and confirm on the computer. Pairing codes are never submitted as tasks.
3. Send tasks from the same account in the original private chat. Disconnect before switching channels or sessions. Only tasks from that chat receive replies there. Reconnect after restarting. Approvals remain on the computer. AI Terminal does not read or store Feishu app secrets.

## Images on both channels

- Send one PNG, JPEG, WebP or GIF. WeChat also accepts one caption in the same message. Both input and converted PNG must fit in 8 MiB. Inputs are limited to 24 megapixels and resized to a maximum edge of 2048 pixels. Only the first frame is used. Sending an image alone starts a task.
- Codex receives a native image input. Other agents receive a temporary PNG path. Viewing depends on the CLI, model and file permissions. The temporary file is removed after processing or disconnecting. Agents may retain images or paths.
- Use Markdown images in final answers, such as `![Result](images/rendering-0.4.9/after.png)`. Resolve the example path from the project root. Up to four local images from the project or the current Codex session’s image output folder can be sent. Ordinary links, URLs, hidden directories, outside paths and symlinks are excluded. Confirm that the bot may receive this content before pairing.

## If a reply does not arrive

- Confirm the paired account, session and project. A task started at the computer receives no reply in chat. If approval is pending, handle it on the computer.
- If submission failed, inspect the prompt for a draft before retrying. Check that the agent is ready, the prompt is empty and the terminal is scrolled to the bottom.
- If only an image is missing, check the final answer’s Markdown image syntax, file location and size. If only part of a long answer arrived, read the full answer in the terminal.
