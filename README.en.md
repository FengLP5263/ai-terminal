<div align="center">

<img src="assets/branding/ai-terminal.png" width="96" alt="AI Terminal icon">

# AI Terminal

**A calmer workspace for your AI sessions.**

Use Codex, Claude Code, Qoder / Qoder CN, Kimi Code, ZCode and TRAE CLI in a familiar terminal, keep an eye on their status, and return to any session in a click.

[![GitHub Release](https://img.shields.io/github/v/release/FengLP5263/ai-terminal?label=release)](https://github.com/FengLP5263/ai-terminal/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4)](#platform-support)
[![License](https://img.shields.io/badge/license-MIT-5c8a66)](LICENSE)

[Get started](#quick-start) · [Features](#built-for-multiple-sessions) · [Companion avatars](#personalize-session-avatars) · [Git workspace](#inspect-git-changes-and-history) · [Supported Agents](#supported-agents) · [CLI and Skill](#cli-and-agent-skill) · [Changelog](CHANGELOG.en.md) · [FAQ](#frequently-asked-questions) · [Contribute](CONTRIBUTING.en.md)

[简体中文](README.md) | English

</div>

## Why AI Terminal?

AI tasks can run for a long time. When several windows are open, repeatedly checking which session is working or needs attention can interrupt your focus. AI Terminal brings terminal sessions and their status together so you can keep using your familiar Shell and Agent, and return when needed.

It is a native Windows terminal workspace. It does not bundle a model service or require you to change your CLI login, permissions, or workflow.

## A look inside

![AI Terminal workspace with several sessions in the sidebar and a terminal on the right](assets/readme/workspace.en.png)

Enable the floating bar to see session avatars and status above other windows. Click an avatar to return to that session:

![AI Terminal floating session bar](assets/readme/floating.en.png)

> Screenshots use real native components with synthetic sessions, terminal text, Git metadata and task status. Per-image versions and sources are recorded in [SOURCE.json](assets/readme/SOURCE.json). They contain no real user data or private conversations. Click an image for its original resolution.

## Built for multiple sessions

| Feature | What you can do |
| --- | --- |
| **A real terminal** | Open PowerShell, CMD, or Git Bash and run your installed command-line tools directly. |
| **Session groups** | Create or join teams from session context menus; compact monochrome name badges identify team members. The floating bar shows the first avatar and a simplified badge; hover to see “Group name × N” and switch between members with their session colors. |
| **Agent recognition** | Starting Codex, Claude Code, Qoder / Qoder CN, Kimi Code, ZCode or TRAE CLI shows the corresponding Agent icon by default. Other commands run in ordinary terminal sessions. |
| **Task status** | See working, needs attention, completed, or failed states for supported Agents in the sidebar and floating bar. Status comes from supported lifecycle notifications and process exits; it is not a universal inference for every CLI. |
| **Always-on-top bar** | Show only session avatars and status, up to 10 at a time. Swipe across the avatars to see more, or click one to return to its session. Press and hold the primary button briefly anywhere in the bar to move it. Scale it independently in Settings or with Ctrl+wheel over the bar. Background transparency can be adjusted immediately in Settings while avatars and status badges remain clear. |
| **Switch sessions quickly** | Click the sidebar search icon or press Ctrl + Shift + K. Search names, projects, groups and Agents; filter working, unread or attention-needed sessions. Select with arrows and switch with Enter. |
| **Your workspace** | Drag to reorder, rename or color sessions, collapse the sidebar, and scale the entire interface with Ctrl + mouse wheel. |
| **Familiar terminal behavior** | Use Chinese text, ANSI colors, and system color emoji; pass clipboard images to Codex, Claude Code or Qoder CN CLI for the CLI to handle. |
| **Project files** | Browse the project tree, preview files with syntax colors, line numbers and emoji, and edit project text files. Files / Git share the right panel and standard icons. See [project files](docs/files.en.md). |
| **Git workspace** | See the current branch and line additions/deletions in the header, with changed files and current-branch history in a collapsible right panel that follows the terminal directory. See [Git panel](docs/git.en.md). |
| **Locate long output** | Drag the terminal history scrollbar or click its track to revisit earlier output, with up to 5,000 history lines. |
| **Read-only file diffs** | Click a working or committed file to inspect its complete body, syntax colors and red/green change backgrounds. |
| **Terminal fonts** | Default to JetBrains Mono and switch instantly to Cascadia Mono, Hack or two available Windows fonts in Settings while sessions stay connected and saved choices are preserved. |
| **Chinese and English** | Follow the system language or choose Simplified Chinese or English in settings. |

## Personalize session avatars

Right-click a session in the sidebar and open **Session avatar** to choose Sprout, Sunny, Bubble, Mochi, Star, or Ember. In 0.21.0 or later, upload a PNG, JPEG, or WebP under **Custom avatars**. The app crops it to a circle and makes it available to every session. Choose **Manage** to delete a saved avatar. Sessions using it return to **Agent icon**.

Each session remembers its choice across restarts. The sidebar and floating bar show the same portrait. Each companion has a distinct hover expression and head movement. On the floating bar, the session hint or group member list appears as the companion starts its reaction. [Original prompts, character descriptions, and regeneration template](assets/companions/SOURCE.json)

![AI Terminal's session avatar menu with six cartoon companions](assets/readme/companion-avatars.en.png)

## Organize sessions into teams

Right-click a session → **Group** to create or join a team. Members share a compact monochrome name badge while keeping their individual names, colors and draggable order. The same menu can remove a member, rename a group or dissolve it; dissolving keeps every session.

The floating bar shows each team’s first avatar with the same simplified badge used by the collapsed sidebar. Hover to see “Group name × N” and each member’s avatar, title and state, then click to open its terminal. A neutral divider separates the first member; the other cards retain their colors and spacing. Order helps organize the team without granting extra permissions or combining histories.

![AI Terminal session grouping menu for a fictional demo team](assets/readme/session-groups.en.png)

Pending and unread member states remain visible on the floating bar. Grouping, removing members or dissolving a team never restarts terminals. Closing or removing the first member uses the next avatar in session order.

## Browse project files

Click the folder button in the terminal header to browse the current project in the right-side Files tab. Switch between Files and Git, expand folders on demand, refresh or collapse all folders. Drag the divider to resize the panel or pull it near the right edge to hide the panel. Ordinary directories work too. Git-ignored entries have muted names and icons, remain expandable/readable, and explain their status on hover.

Click the magnifying glass at the top of the Files tab to search for files and folders by name or path. Search builds its index in the background and reuses it as you type.

Open a supported text file to edit its source in the current tab with line numbers, Qoder Dark syntax colors, indentation guides and color emoji. A dot marks unsaved changes. Press Ctrl+S to save. Open files and Git diffs in the same session's tab bar and switch between them with reading positions preserved. Select the pinned session tab on the left to return to your running terminal with files and drafts intact. The tab bar hides when only the main session remains. Select the terminal icon with a plus sign to the left of the zoom percentage to open PowerShell, CMD or Git Bash in the session directory and run commands independently. Drag file, Git diff and terminal tabs into any order. See [project files](docs/files.en.md) for encoding support and read limits.

Read PDFs in a tab with continuous scrolling, page navigation and zoom. Zoom images and switch Markdown between rendered content and source. Text above 2 MiB remains readable through pages. Word and similar Office documents are not previewed, and remote images are not downloaded automatically.

![AI Terminal project files: tree, standard folder icons and read-only syntax highlighting](assets/readme/project-files.en.png)

Switch Markdown between rendered content and source, with syntax-colored code blocks, project-local images and offline native typesetting for inline `$...$` and display `$$...$$` LaTeX math.

![Rendered Markdown, tables, code colors and local images](assets/readme/markdown-preview.en.png)

Fit images to the window, view actual size or zoom; a checkerboard shows transparent areas.

Press Esc to exit the preview.

[View the image preview screenshot](assets/readme/image-preview.en.png)

Images and media are centered in the content area. Video controls overlay the bottom of the picture and fade when the pointer is idle during playback. Returning to a media tab restores its position and volume, ready to resume playback. Format availability depends on Windows codecs.

## Inspect Git changes and history

When the terminal directory belongs to a Git repository, the header shows its branch and line additions/deletions alongside the session name and path. Click the branch to open the right panel, then switch between Changes and History. Resize or collapse the panel while the terminal stays connected.

Changes shows file status and net line totals against HEAD, combining staged and unstaged changes; untracked files are listed as U without line counts. History shows commits reachable from the current branch with authors, dates and commit IDs; load 50 at a time, up to 300. A dot-and-line timeline supports hover details, full-ID copying and clicking to expand files changed in a commit. Changing the terminal directory or repository refreshes the view automatically, with Refresh also available.

![AI Terminal Git history with branch and line totals beside the terminal](assets/readme/git-history.en.png)

Requires an installed Git for Windows. The panel is read-only; staging, committing, pulling and pushing remain terminal operations. See [Git panel details](docs/git.en.md) for binary, content-filter and large-file counting boundaries.

Drag the right-side terminal history thumb or click its track to locate earlier output. The terminal retains up to 5,000 history lines, and scrollbar gestures do not send arrow keys to the CLI.

Click a file in Changes to see its net changes against HEAD, combining staged and unstaged edits. Untracked files show full additions and a green U marker with an Untracked hover explanation. Click a file under an expanded commit to inspect that commit’s diff. Both views include the first through last lines, old/new line numbers, file-type syntax highlighting (including PowerShell, shell, TS/TSX, JSON and Markdown), indent guides, color emoji and a current-file indicator. Red and green backgrounds mark changes while code retains its syntax colors. Drag to select diff text and press Ctrl+C to copy it with its line breaks.

![AI Terminal read-only file diff with syntax highlighting, full line numbers and change backgrounds](assets/readme/git-diff.en.png)

Git diff views are read-only. See [Git panel](docs/git.en.md) for encoding, binary, size and linked-file boundaries.

## Settings and floating bar

Settings apply and save immediately. The floating outline is enabled by default and can be turned off separately. Floating-bar zoom is independent of the main window, and background transparency ranges from 0% to 100% while avatars and status badges stay clear. Settings, rename and confirmation dialogs use compact desktop typography and controls.

![AI Terminal settings: fonts, independent floating zoom and background transparency](assets/readme/settings.en.png)

## Supported Agents

| Icon | Agent | Windows command | Avatar and launch/exit recognition | Automatic task status |
| --- | --- | --- | --- | --- |
| <img src="assets/readme/agent-codex.png" width="32" height="32" alt="Codex CLI"> | [Codex CLI](https://github.com/openai/codex) | `codex` | Supported | Native lifecycle; compatibility hooks for older versions |
| <img src="assets/readme/agent-claude.png" width="32" height="32" alt="Claude Code"> | [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview) | `claude` | Supported | Session-scoped hooks |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CN CLI"> | [Qoder CN CLI](https://docs.qoder.cn/en/cli/installation) | `qodercn` / `qoderclicn` | Supported | Session-scoped hooks |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CLI"> | [Qoder CLI](https://docs.qoder.com/cli/cli-reference) | `qoder` / `qodercli` | Supported | Session-scoped hooks; resolves the public `qodercli` entry to distinguish the IDE. |
| <img src="assets/readme/agent-kimi.png" width="32" height="32" alt="Kimi Code CLI"> | [Kimi Code CLI](https://www.kimi.com/code/docs/) | `kimi` | Supported | Native lifecycle (Kimi Code 2.5.0) |
| <img src="assets/readme/agent-zcode.png" width="32" height="32" alt="ZCode"> | [ZCode](https://zcode.z.ai/) | `zcode` | Supported | Session hooks: start / tools / completion; configuration limits below |
| <img src="assets/readme/agent-trae.png" width="32" height="32" alt="TRAE CLI"> | [TRAE CLI](https://docs.trae.cn/cli_about-trae-code-cli-2) | `traecli` | Supported | Session-scoped hooks; review trust in the CLI |

Status comes only from explicit lifecycle events, hooks and process exits. Without an event, the manager keeps “Awaiting task events” and never infers completion from terminal text or silence. The new integrations are available from 0.4.8. Startup checks, synthetic events and real model turns are recorded separately; 0.4.7 still recognizes only identity and launch/exit for these three CLIs.

- Kimi: the managed `kimi` entry enables OSC 7501 for this process, covering work, permission/question/login waits, completion and failure. Child-agent records and message bodies are discarded. Explicit `PI_PROGRAM_STATUS=0` keeps it disabled.
- TRAE: the current enterprise CLI requires a TRAE Enterprise flagship account and its PAT; a personal subscription or third-party model API key is not a substitute. See the [official CLI guide](https://docs.trae.cn/cli_about-trae-code-cli-2). Invocation-scoped `-c` options provide lifecycle hooks without editing user/project files. Review trust in `/hooks`. Later explicit overrides remain CLI-owned; local hooks are not guaranteed with remote servers.
- ZCode: applies only to community zcode-app-cli 3.17.2-44 / runtime 0.17.1. Start, tools, question tools and completion are supported. Status follows received hooks directly: start/tool execution shows Working, question interactions show Needs attention, and Stop shows Completed. The interface lacks some approval-wait, task-failure and interruption events. Without a later event, the last state remains; explicit failure or abnormal exit is required for Failed. `ZCODE_CLI_SETTINGS_FILE` selects a basic settings snapshot for this process. Only credential-free basic options are allowed; existing hooks, nonempty custom lists, MCP/plugin definitions, unknown settings or an explicit environment override preserve the original configuration and skip integration. Provider/credential files are never opened. Settings changed in the snapshot last only for this invocation; status connection help explains the custom-configuration boundary.

Restart existing CLI processes to apply these integrations. Review login, workspace trust and hook trust within each Agent.

ZCode was tested with the community distribution [zcode-app-cli](https://github.com/kingsword09/zcode-cli) 3.17.2-44 (runtime 0.17.1), not as acceptance of Z.ai's official standalone CLI. The manager forwards the installed public `zcode` entry and neither bundles nor installs Agents automatically. Icons reuse the production painter on a dark surface for legibility on light and dark README pages; see [third-party notices](THIRD_PARTY_NOTICES.en.md).

## Connect personal WeChat to an agent

1. Right-click a running session in the sidebar and choose **WeChat / Feishu…** → **WeChat**. For Codex, run `/status` first and paste the current session ID. Claude Code, Qoder CN, Qoder, Kimi Code, ZCode and TRAE use the selected terminal once its status channel is connected.
2. Choose **Get WeChat QR code**, scan with a personal account that supports [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) and confirm on your phone. If a code appears, enter it on the computer. Check the project, session and scanning account. Select **Allow connection** only if you just scanned it yourself.
3. Send text or an image in the private ClawBot chat. Switching tabs keeps the target. Closing the dialog leaves the link active. Select **WeChat** in the header to disconnect. Connect one session at a time and scan again after restarting.

**Codex** requires a local shared [App Server](https://developers.openai.com/codex/app-server/) session. Standalone mode (`--no-daemon`) is unsupported. Check the ID if sessions share a directory.

**Other agents** require an empty prompt with the terminal scrolled to the bottom. Send short messages up to 2 KiB. Line breaks become spaces. AI Terminal pastes the message without an ID or formatting instructions and verifies the complete draft before submitting. Check any unsent draft before retrying. A change in the observed conversation ID disconnects the link.

**Only questions sent from WeChat receive replies there.** Desktop conversations stay on the computer. Claude Code, Qoder CN, Qoder, ZCode and TRAE use submission and completion hooks to receive the final answer independently of terminal dimensions. This requires a CLI version that supplies the relevant fields. Check the desktop if a reply is missing, interrupted or ambiguous. Long replies are split at UTF-8 boundaries into up to eight messages of 3,500 bytes each. A notice identifies truncated replies.

**Kimi Code** binds to the running instance. Disconnect before switching chats. The current native completion notification carries no answer. After completion, AI Terminal matches the question and final answer in up to 512 trailing terminal rows. Check the desktop if there was intervening input, the turn has scrolled out of range, the answer exceeds 16 KiB or the layout is unrecognized.

Only new private text and images from the scanning account are accepted. Groups and other attachments are ignored. Retry later if busy. Tasks use existing permissions and may change the project, incur model costs or return project information. Approvals stay on the desktop. Disconnecting does not undo submitted tasks. AI Terminal does not write WeChat credentials or messages to disk. WeChat and each agent retain their own histories under their respective settings.

## Connect a Feishu bot to an agent

1. Install and configure the [official lark-cli](https://github.com/larksuite/cli) on Windows with event consume support. Enable the bot in the default profile’s custom app. Subscribe to im.message.receive_v1 over a persistent connection. Grant permissions to read direct messages, send as the bot and access image resources. Publish the app and check its audience. Use a dedicated test bot to avoid competing with another event consumer.
2. Right-click the running session and choose **WeChat / Feishu…** → **Feishu**. Codex still requires a session ID. Select **Connect Feishu bot**, send the code privately to the bot within three minutes and confirm on the computer. Pairing codes are never submitted as tasks.
3. Send tasks from the same account in the original private chat. Disconnect before switching channels or sessions. Only tasks from that chat receive replies there. Reconnect after restarting. Approvals remain on the computer. AI Terminal does not read or store Feishu app secrets.

### Images on both channels

- Send one PNG, JPEG, WebP or GIF. WeChat also accepts one caption in the same message. Both input and converted PNG must fit in 8 MiB. Inputs are limited to 24 megapixels and resized to a maximum edge of 2048 pixels. Only the first frame is used. Sending an image alone starts a task.
- Codex receives a native image input. Other agents receive a temporary PNG path. Viewing depends on the CLI, model and file permissions. The temporary file is removed after processing or disconnecting. Agents may retain images or paths.
- Use Markdown images in final answers, such as `![Result](docs/images/rendering-0.4.9/after.png)`. Up to four local images from the project or the current Codex session’s image output folder can be sent. Ordinary links, URLs, hidden directories, outside paths and symlinks are excluded. Confirm that the bot may receive this content before pairing.

## Platform support

| Platform | Status |
| --- | --- |
| Windows x64 | Supported |
| macOS / Linux | Native GUI not currently supported |

## Quick start

### 1. Download and run

Choose the Windows x64 installer or portable ZIP from GitHub Releases. For the ZIP, **extract the entire archive**, then run `ai-terminal.exe` and keep the other application files in the same directory. [GitHub downloads](https://github.com/FengLP5263/ai-terminal/releases/latest) · [Gitee ZIP mirror](https://gitee.com/fenglp5263/ai-terminal/releases)

If you already use AI Terminal, click the green arrow in the header when a new version is available, choose **Download update**, and select **Restart now** after verification. Settings → Runtime diagnostics shows manager memory, CPU, session counts and update state with an optional sanitized report. [Installation and in-app updates](docs/installation.en.md)

### 2. Open a terminal and start an Agent

Select a Shell with the **+** button at the top left, or press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>N</kbd> for a new PowerShell session. Change to your project directory and run an installed CLI (replace the example path with your own):

```powershell
cd 'C:\path\to\your-project'
codex
# or run claude / qoder / qodercn / kimi / zcode / traecli
```

Install and configure [Codex CLI](https://github.com/openai/codex), [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview), [Qoder CN CLI](https://docs.qoder.cn/en/cli/installation), Kimi Code, ZCode or TRAE CLI separately. AI Terminal respects the CLI's own login, model, trust, and permission settings.

### 3. Make it yours

Use the gear at the top left to set the language, terminal font and floating bar. Hover over a session avatar for details and click it to switch sessions. Hold the primary button inside the floating bar until the drag cursor appears, then drag to reposition it. You can turn it off in Settings. Hold <kbd>Ctrl</kbd> and scroll to scale the entire interface.

With the default Agent icon selected, interactively launching `powershell`, `cmd` or `bash` through a managed entry shows the current shell's icon; `exit` restores each level. Codex/Claude/Qoder/Qoder CN/Kimi Code/ZCode/TRAE CLI take avatar priority while active, then return to the current shell. One-off scripts and tool commands inside Agents do not change shell identity.

The terminal defaults to embedded **JetBrains Mono** with system **Microsoft YaHei UI** for CJK, preserving saved font choices. Settings also offers Cascadia Mono, Hack and available Windows fonts. Original native rendering is retained, and regular, bold, italic and bold-italic styles of embedded families ship with the app. See [third-party notices](THIRD_PARTY_NOTICES.en.md) for provenance and licensing.

## Frequently asked questions

### Why is an installed CLI not found?

Make sure its Windows `.exe`, `.cmd`, or `.bat` launcher is available on the current, user, or system `PATH`. A program installed only in WSL or exposed only as a PowerShell alias is not a supported Windows entry point.

### Can I use it without Git Bash?

Yes, use PowerShell or CMD directly. Git Bash is optional; selecting it when unavailable offers a button to switch to an available shell. Portable Git needs its `cmd` or `bin` directory on `PATH`. Git Bash loads its system/user startup configuration, preserving prompts, aliases and completion.

### Why is there no Agent status?

Status depends on explicit CLI lifecycle notifications. Codex uses native events while preserving the shared agents overview; older versions can explicitly run `codex --no-daemon` for compatibility hooks. Claude Code and Qoder / Qoder CN use session-scoped hooks. Stable 0.4.7 only recognizes Kimi Code, ZCode and TRAE CLI avatars and launch/exit. The table above describes integration in 0.4.8. Without notifications, status stays "Awaiting task events"; a ZCode start event shows "Working", followed by subsequent hook updates. The manager never trusts hooks or edits user/project hook configuration on your behalf.

### Can I continue a conversation after restarting?

The app restores the session list and interface settings, not running processes or terminal screen contents. Continue conversations with the CLI's own recovery feature. Exit reaps only owned terminals/helpers; tasks in Codex's shared server may keep running under Codex's control.

### How do I scroll terminal history or paste an image?

Use the mouse wheel for history. When a full-screen app takes over the wheel, use <kbd>Shift</kbd> + wheel for local history. When Codex, Claude Code, Qoder / Qoder CN, Kimi Code, ZCode or TRAE CLI is recognized, <kbd>Ctrl</kbd> + <kbd>V</kbd> or <kbd>Shift</kbd> + <kbd>Insert</kbd> passes a clipboard image to the CLI.

Starting with 0.22.0, enable previews in Settings → Terminal → Pasted image previews (off by default). For recognizable CLI composers, thumbnails follow the native image placeholder order and disappear when the corresponding attachments are removed. Click a thumbnail for a detailed preview and press Esc to close it. Previews have no fixed attachment-count cap, and later pastes never evict confirmed earlier previews. Scroll horizontally to see the rest of the strip. The strip uses small textures and uploads enlarged detail on demand; memory pressure favors reduced resolution for new previews rather than evicting old ones. Native CLI attachment limits are unchanged. In addition to bitmap screenshots, copy PNG, JPEG and other image files in Explorer and paste them: previews follow native attachments or the exact file paths retained in the composer, and disappear when these are removed. The CLI handles attachment editing. Composer adapters cover Codex, Claude Code, both Qoder editions, Kimi, ZCode and TRAE; display depends on actual native attachment or file-path acceptance and recognizable layout. [See a 14-attachment example](assets/readme/pasted-image-strip.png).

### Does the first run create a desktop shortcut?

When launched for the first time with the default data directory, the app tries to create `ai-terminal.lnk` on the Desktop so it is easy to reopen. It attempts once and startup continues if creation fails. Runs using `--data-dir` with a non-default data directory, isolated smoke runs, or a failed workspace load never create it, and a shortcut deleted by the user is not recreated. The shortcut targets the current `ai-terminal.exe` with no arguments or credentials.

### Are conversations or API keys saved?

The default data directory is `%LOCALAPPDATA%/ai-terminal`. It stores session metadata, interface preferences, and temporary hook configuration, not prompts, conversation text, or API keys. Each CLI manages its own data and configuration.

## CLI and Agent Skill

The manager provides a native management CLI for session creation, names, colors, grouping, ordering and explicit member-Agent startup, plus native settings, floating/window controls, file/Git viewing, media playback and explicit terminal interaction. Batch plans support validation, dry runs and atomic persistence while preserving existing terminals. [CLI documentation](docs/cli.en.md) · [Agent Skill package](docs/skills.en.md). Managers through 0.13.0 do not expose this API. Version 0.15.0 adds explicit history restoration, per-session Files/Git panels, improved question notices and centered image/media previews.


Run these commands inside a terminal created by this version:

```powershell
ai-terminal-cli instance capabilities --json
ai-terminal-cli floating set --enabled true --transparency 0
```

The full Windows package includes the CLI. Download the standalone Skill ZIP from the release page, extract it, and place the ai-terminal folder in your Agent's skill directory. User PATH is unchanged; owned sessions inherit this instance's CLI automatically. See the linked guides for external terminal use and installation details.

AI Terminal Skill 0.15.2 adds bilingual guidance for choosing a companion avatar and restoring the default icon. The Skill and the app have independent versions. The avatar menu is available from app version 0.20.0. [Skill versions and upgrades](docs/skills.en.md#versions-and-upgrades) · [Download the standalone Skill](https://github.com/FengLP5263/ai-terminal/releases/download/app-v0.20.0/ai-terminal-skills-v0.15.2-20261202T084403Z-2f3773.zip)

## Develop from source

You will need Windows x64, Rust stable MSVC, Visual Studio C++ Build Tools, the Windows SDK with `rc.exe`, and Python 3.11+.

```powershell
git clone https://github.com/FengLP5263/ai-terminal.git
cd ai-terminal
rustup component add rustfmt clippy
.\scripts\windows\project.ps1 ci
.\scripts\windows\project.ps1 run
```

`ci` runs governance, formatting, Clippy, Rust, and Python checks without calling model APIs. Artifact source identity covers the local graphics patch, its shaders, and the window-backend patch. See the [documentation](docs/README.en.md) and [development scripts](scripts/README.en.md) for development, testing, and packaging details.

## Contribute

Issues, ideas, terminal improvements, and documentation contributions are welcome! Please read the [contributing guide](CONTRIBUTING.en.md) and [collaboration guidelines](AGENTS.en.md) first. Do not include credentials or private conversations in reports.

[Open an issue](https://github.com/FengLP5263/ai-terminal/issues) · [Contributing guide](CONTRIBUTING.en.md) · [Documentation](docs/README.en.md)

## License

Project code is available under the [MIT License](LICENSE). Third-party components retain their own licenses; see [third-party notices](THIRD_PARTY_NOTICES.en.md).

Agent brand-icon provenance and licenses are recorded per file; see [third-party notices](THIRD_PARTY_NOTICES.en.md). ZIPs include provenance and available original license texts in agent-icons/.

## 0.4.9 update

Fix false Qoder automatic-permission status, TUI cursor queries and wide-character block cursors, color emoji in floating hints, and intermittent overlapping/flashing text. Default to Cascadia Mono plus Microsoft YaHei UI, retaining natural rendering and existing session directories. See the [changelog](CHANGELOG.en.md) for scope and [0.4.9 rendering checks](docs/rendering-0.4.9.en.md) for controlled reproduction images and user acceptance. Release ZIPs include both changelogs and third-party licenses.

## Installer and font settings

Version 0.4.10 adds a per-user installer and five terminal fonts, defaulting to JetBrains Mono while retaining the portable ZIP. Public downloads follow actual release assets. See [installation, upgrades and font selection](docs/installation.en.md).




On Windows, `ai-terminal.exe --settings` opens settings directly; edits apply immediately.

Launch with `ai-terminal.exe --settings` to open Settings directly. Language, font and floating bar changes apply immediately and save automatically.
