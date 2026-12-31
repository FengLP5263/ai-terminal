<div align="center">

<img src="assets/branding/ai-terminal.png" width="96" alt="AI Terminal icon">

# AI Terminal

**Manage multiple agents in one window, each with its own terminals, files and Git diffs.**

AI Terminal is a native Windows terminal for Codex, Claude Code, Qoder, Qoder CN, Kimi Code, ZCode, TRAE CLI and Antigravity CLI. Continue a supported session through WeChat or Feishu and pick up where you left off at your desk.

[![GitHub Release](https://img.shields.io/github/v/release/FengLP5263/ai-terminal?label=release)](https://github.com/FengLP5263/ai-terminal/releases/latest)
[![Rust line coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FFengLP5263%2Fai-terminal%2Fcoverage-badge%2Fcoverage.json)](https://github.com/FengLP5263/ai-terminal/actions/workflows/windows-ci.yml?query=branch%3Amain+event%3Apush)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4)](#quick-start)
[![License](https://img.shields.io/badge/license-MIT-5c8a66)](LICENSE)

**[Download on GitHub](https://github.com/FengLP5263/ai-terminal/releases/latest) · [Download on Gitee](https://gitee.com/fenglp5263/ai-terminal/releases)**

[Quick start](#quick-start) · [Session workspace](#session-workspace) · [Remote chat](#remote-chat) · [Supported agents](#supported-agents) · [FAQ](#frequently-asked-questions) · [Changelog](CHANGELOG.en.md)

[简体中文](README.md) | English

</div>

![Track tasks in the sidebar, follow a sign-in fix in the terminal and inspect Git changes on the right](assets/readme/workspace.en.png)

## Quick start

1. **Install AI Terminal.** Get the Windows x64 installer from [GitHub](https://github.com/FengLP5263/ai-terminal/releases/latest) or [Gitee](https://gitee.com/fenglp5263/ai-terminal/releases). For the portable ZIP, extract the entire archive and run `ai-terminal.exe`. The native app currently supports Windows x64 only.
2. **Open a project.** Use **+** in the upper left to choose PowerShell, CMD or Git Bash. Press `Ctrl+Shift+N` for a new PowerShell session.
3. **Run an installed agent.** Substitute your project path and [CLI command](#supported-agents). Follow the CLI’s prompts for login, trust and permissions. You can also work directly in the shell.

```powershell
cd 'C:\path\to\your-project'
codex
```

When a green arrow appears in the header, open it to review the release notes and download and verify the update. Save your work before restarting. [Installation and updates](docs/installation.en.md)

## Session workspace

If a project folder moves or disappears, choose **Choose folder** in the same session to locate it or **Use default folder** to switch to the folder shown. If a drive is temporarily offline, reconnect it and choose **Retry**.

### Run tests alongside an agent

Suppose Codex is fixing a sign-in form and you want to run the tests yourself. Use the **terminal +** icon just left of the zoom level to open another PowerShell, CMD or Git Bash in the session’s current directory. Your commands run in that terminal while the agent continues working.

![The main terminal, sign-in form, test file and PowerShell share one session. All three sign-in tests pass.](assets/readme/session-tabs.en.png)

- **The upper-left + creates a separate session** for another project. **The terminal + in the header adds a tab to this session** for tests, a development server or Git commands.
- Click a file or Git diff to reuse the session’s italic preview tab. Double-click the tab to keep it open and edit supported files.
- The main session stays on the left. Drag files, Git diffs and terminal tabs into any order. Press `Esc` to cancel a drag. The tab bar hides when you close the last extra tab.
- Switching sessions keeps terminals running and preserves unsaved edits. Closing a manual terminal tab ends its process and child processes.

### Find tasks that need attention

Collapse the sidebar to the avatar rail. Click the double chevron at the bottom to hide the rail, then use the button to the left of the session title to restore it.

The sidebar shows each session’s activity. **A green dot marks a completed turn you haven’t viewed yet.** Open the session to clear it. Press `Ctrl+Shift+K` to search by name, project, group or agent. Filter by working, unread or needs attention, then press `Enter` to switch.

Keep the floating bar above your editor or browser. If an ordinary window covers its center after an app switch, AI Terminal checks the window order and tries to restore the bar while keeping higher topmost windows above it. Click a session avatar or pick a group member to jump to the first tab, where the agent runs. Files and other terminals stay open.

![Session avatars and task status in the floating bar](assets/readme/floating.en.png)

<details>
<summary>Groups, avatars and floating bar settings</summary>

Right-click a session and choose **Group** to create or join a team. Members share a badge and keep their own names, colors and history. The first member represents the group in the floating bar. Drag sessions to reorder them. Dissolving a group keeps all sessions.

Choose from six animated companions or upload a PNG, JPEG or WebP under **Session avatar**. Reuse uploaded avatars across sessions. Deleting one restores the agent icon. [Avatars](assets/readme/companion-avatars.en.png) · [Group menu](assets/readme/session-groups.en.png) · [Character designs and sources](assets/companions/SOURCE.json)

The floating bar shows up to ten avatars at a time. Drag horizontally to see more or hold briefly before dragging to move the bar. `Ctrl+wheel` zooms the bar and main window independently. Settings for opacity, border, language and terminal font save automatically. The default terminal font is JetBrains Mono. Use `ai-terminal.exe --settings` to open Settings directly.

![Font, preview, Git diff and floating bar settings](assets/readme/settings.en.png)

</details>

### Inspect files and Git diffs

Use the folder in the header to browse the project or search by name or path. Right-click a file or folder to copy its full or project-relative path. Click the branch name to inspect changes, commit history and file diffs. Diffs open side by side by default. Choose **Inline** under **Settings → Git → Diff view** to change the layout. Hover over a local change in the side-by-side diff to stage, unstage or confirm restoring that block. Commit and push from a terminal.

Click an underlined project path in the terminal to open the file. Drag to select text. For `.cmd` and `.bat` files, check the full path before choosing **View source** or **Run script**. Only run scripts you trust.

![Sign-in form diff with line numbers, syntax colors and changes](assets/readme/git-diff.en.png)

| File | What you can do in a tab |
| --- | --- |
| Source and configuration | Edit text with syntax highlighting and indentation guides. Press `Ctrl+S` to save. A dot on the tab marks unsaved changes. |
| Markdown | Switch between source and preview, jump to or fold sections and view tables, local images, code blocks and offline math. |
| Web tabs | Select the globe in the session toolbar and enter a URL or the full path to a local HTML file, or Ctrl+click an HTTP(S) link in the terminal. Each tab has Back, Forward and Reload controls. |
| HTML | Trusted pages open directly in interactive preview with online resources. Switch to source or open in your default browser. |
| PDFs and images | Scroll continuously through PDFs, jump to pages and zoom. Fit images to the window, inspect actual size and see transparent areas. |
| Audio and video | Play media and resume from your previous position when you return. Format support depends on Windows codecs. |

The main window uses Rust, egui and ConPTY. Web tabs and local HTML previews use the system WebView2 Runtime on demand. The installer ships no browser engine. **Open only trusted HTML files. Scripts run automatically and can send data to external servers.**

[Files and editing](docs/files.en.md) · [Markdown example](assets/readme/markdown-preview.en.png) · [Image example](assets/readme/image-preview.en.png) · [Git panel](docs/git.en.md) · [Commit history example](assets/readme/git-history.en.png)

## Remote chat

**Ask “Which branch am I on? What changed?” in WeChat, then type “Which three files?” at your desk.** Both turns appear in the original Codex terminal.

![WeChat and Feishu icons beside the group badge and both turns in one Codex terminal](assets/readme/remote-chat.en.png)

WeChat, Feishu, DingTalk and WeCom can use one session or separate sessions. **Only the private chat that started a task receives its answer and attachments.** Add details in that chat while the task runs. Other channels or senders receive a busy notice and can resend after completion. Different sessions can work in parallel. Desktop tasks stay local.

Open **Remote chat** in the sidebar and connect a channel. It stays online even without an agent. Select a running session to start forwarding or choose **No forwarding** to keep the channel connected. Choose by title if several Codex conversations match. Check the folder after `/resume`. Other agents need connected status, an empty prompt and a terminal scrolled to the bottom.

| Channel | How to connect |
| --- | --- |
| Personal WeChat | Scan the QR code and confirm on your phone. Enter a verification code if requested. Chat privately with ClawBot. |
| Feishu | Enter the custom bot’s App ID and App Secret. |
| DingTalk | Use an internal Stream bot. Enter the application credentials on the desktop. |
| WeCom | Use an API-mode AI bot with a long connection. Enter Bot ID and Secret on the desktop. |

**Restrict bot access on the IM platform.** Anyone who can message a Feishu, DingTalk or WeCom bot privately can submit tasks to the selected session and share its context. Group messages and mentions are ignored. AI Terminal encrypts bot credentials locally. After a restart, click **Reconnect** and choose a session. Scan a new QR code for WeChat.

Send text, images, files, voice and video. Ask the agent to send a specific file or image. The [AI Terminal Skill](docs/skills.en.md) guides it to check the current turn with `im current` and hand the requested file to the gateway with `im send-file`. Paths, links and image generation events never trigger an upload.

[Connecting, switching sessions and attachment limits](docs/remote-chat.en.md) · [Manage remote chat with the CLI and Skill](docs/cli.en.md#remote-chat-and-attachments)

## Supported agents

AI Terminal uses the Windows CLIs you install. Each CLI manages login, models, permissions and conversation history. Run these commands in a managed terminal.

| Icon | Agent | Windows command | Task status |
| --- | --- | --- | --- |
| <img src="assets/readme/agent-codex.png" width="32" height="32" alt="Codex CLI"> | [Codex CLI](https://github.com/openai/codex) | `codex` | Native events and legacy hooks |
| <img src="assets/readme/agent-claude.png" width="32" height="32" alt="Claude Code"> | [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview) | `claude` | Session hooks |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CN CLI"> | [Qoder CN CLI](https://docs.qoder.cn/en/cli/installation) | `qodercn` / `qoderclicn` | Session hooks |
| <img src="assets/readme/agent-qoder-cn.png" width="32" height="32" alt="Qoder CLI"> | [Qoder CLI](https://docs.qoder.com/cli/cli-reference) | `qoder` / `qodercli` | Session hooks |
| <img src="assets/readme/agent-kimi.png" width="32" height="32" alt="Kimi Code CLI"> | [Kimi Code CLI](https://www.kimi.com/code/docs/) | `kimi` | Native events |
| <img src="assets/readme/agent-zcode.png" width="32" height="32" alt="ZCode"> | [ZCode](https://zcode.z.ai/) | `zcode` | Partial hook support |
| <img src="assets/readme/agent-trae.png" width="32" height="32" alt="TRAE CLI"> | [TRAE CLI](https://docs.trae.cn/cli_about-trae-code-cli-2) | `traecli` | Hooks require review in the CLI |
| <img src="assets/readme/agent-antigravity.png" width="32" height="32" alt="Antigravity CLI"> | [Antigravity CLI](https://antigravity.google/docs/cli/reference/) | `agy` | Session status line |

Status comes from explicit CLI lifecycle events, session hooks and process exits. Until an event arrives, the session shows **Awaiting task events**. Start a fresh CLI after installation or an upgrade and review hook trust when prompted.

<details>
<summary>Status support and limits by CLI</summary>

- **Codex** uses native lifecycle events by default. Older versions can use compatible hooks in standalone mode. That mode cannot connect to remote chat.
- **Kimi Code** reports activity, waiting, completion and failure via OSC 7501 in the managed process. An explicit `PI_PROGRAM_STATUS=0` disables it.
- **TRAE CLI** integration was tested for the enterprise CLI. It requires an eligible enterprise account and PAT. Review trust in `/hooks` at startup. A remote service may not support local hooks.
- **Antigravity CLI** starts with `agy`. Use `agy --continue` for the latest conversation or `agy --conversation ID` for a specific one. AI Terminal uses the [status line](https://antigravity.google/docs/cli/statusline/) when available. It preserves custom status lines and explicit `--settings`. Remote chat is unavailable for this Agent.
- **ZCode** was tested with the community [zcode-app-cli](https://github.com/kingsword09/zcode-cli) 3.17.2-44 and runtime 0.17.1. It can report start, tool use, questions and completion. Some waits, interruptions and failures may leave the previous status visible. AI Terminal skips injection if it finds custom hooks, MCP or plugin settings, an incompatible configuration or an explicit `ZCODE_CLI_SETTINGS_FILE`.

</details>

## Frequently asked questions

**Can I continue a conversation after closing the app?**

Restarting restores your session list and preferences. Terminal processes, screen contents and manual terminal tabs do not persist. Use the CLI’s resume feature to continue an agent conversation. Tasks in the shared Codex background service may keep running.

**Why can’t I start an installed command?**

Check that Windows can find its `.exe`, `.cmd` or `.bat` on `PATH`. A WSL-only install or PowerShell alias may be invisible to the Windows launcher. Git Bash requires Git for Windows. PowerShell and CMD work independently.

**How do I review output or paste images?**

The terminal retains 5,000 lines of history. Use `Shift+wheel` for local scrollback when a full-screen app captures the wheel. Press `Ctrl+V` or `Shift+Insert` to paste a bitmap or image file into a supported CLI. Enable pasted image previews under **Settings → Terminal**. Previews are off by default and attachment support depends on the CLI. [Thumbnail example](assets/readme/pasted-image-strip.png)

**What does AI Terminal store?**

The default data directory is `%LOCALAPPDATA%/ai-terminal`. The manager stores session metadata, preferences and temporary hook configuration. It does not save prompts, conversation text or API keys. Each CLI and messaging platform has its own history. Use runtime diagnostics in Settings to copy a redacted report with the current floating bar state and up to 12 recent events from this run. The data directory contains `diagnostics/floating.log` for incidents and recovery, with a 128 KiB limit per file and one backup.

## CLI and Agent Skill

The bundled `ai-terminal-cli` lets a lead agent create, group and sort sessions, explicitly start other agents and open file or Git views. Run this read-only command inside AI Terminal to inspect the current instance’s capabilities.

The second command lists Feishu targets on instances with `im_routing` support.

```powershell
ai-terminal-cli instance capabilities --json
ai-terminal-cli im targets --channel feishu
```

[Management CLI](docs/cli.en.md) · [Standalone Skill and installation](docs/skills.en.md) · [Team orchestration examples](skills/ai-terminal/references/teams.en.md)

## Develop from source

You will need Windows x64, Rust stable MSVC, Visual Studio C++ Build Tools, the Windows SDK with `rc.exe`, and Python 3.11+.

```powershell
git clone https://github.com/FengLP5263/ai-terminal.git
cd ai-terminal
rustup component add rustfmt clippy
.\scripts\windows\project.ps1 ci
.\scripts\windows\project.ps1 run
```

The `ci` command runs repository checks, formatting checks, Clippy, and the Rust and Python tests. It makes no model calls. [Development scripts](scripts/README.en.md)

## Contribute

[Documentation](docs/README.en.md) · [Contribution guide](CONTRIBUTING.en.md) · [Project rules](AGENTS.en.md) · [Report an issue](https://github.com/FengLP5263/ai-terminal/issues)

Screenshots use native components and fixed sample data. Tasks, conversations and Git metadata are simulated. See [screenshot sources](assets/readme/SOURCE.json) for individual versions. Remove private conversations and credentials before reporting issues.

Released under the [MIT License](LICENSE). [Third-party components, fonts and icons](THIRD_PARTY_NOTICES.en.md)
