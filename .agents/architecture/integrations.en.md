# External integrations and related repositories

0.12.0-preview.5: terminal paste recognizes Windows CF_HDROP on demand, reads paths with DragQueryFileW, quotes each path and writes a space-separated list to the PTY. Without text, file lists take priority over image formats. It reads no file bodies, creates no temporary attachments, changes no clipboard data and sends no Enter. Bitmap screenshots retain native CLI image paste; attachment recognition belongs to the CLI. Lists are bounded to 1,024 items/65,536 UTF-16 units; invalid data falls back to existing paste behavior.

[简体中文](integrations.md) | English

| Integration | Ownership and coordination |
| --- | --- |
| Codex CLI | Uses current/persistent PATH and user installation. CLI owns authentication, trust and hook schema; the manager injects only session-scoped options. Recheck parsing, `/hooks`, and lifecycle after upgrades. |
| Claude Code | Uses current/persistent PATH and user installation. CLI owns authentication, models, plugins and permissions; `--settings` is session-scoped. Model requests require explicit authorization. |
| Qoder CN CLI | Public qodercn/qoderclicn entries, native/npm installs. CLI owns login, models and directory trust; settings are session-scoped and explicit user settings win. Verify synthetic state separately from real startup, without automatic trust approval or model prompts. |
| Kimi Code CLI | Public `kimi` entry. CLI owns models, login and configuration. Stable 0.4.7 has identity only; 0.4.8 preview adds task events as described below. |
| ZCode CLI | Public `zcode` entry; tested with community zcode-app-cli. The distribution owns configuration/authentication. Distinguish community/official results and preview limitations below. |
| TRAE CLI | Public `traecli` entry. CLI owns models, login and configuration. Stable 0.4.7 has identity only; 0.4.8 preview adds session hooks as described below. |
| PowerShell | Ordinary Windows shell. The manager owns its session process tree, not the user's profile; do not infer AI status. |
| Git Bash | Optional Git for Windows installation. Load system/user startup configuration before adding session-scoped directory notifications and Agent entries; do not edit user files. When absent, explicitly offer available PowerShell/CMD. WSL and other Bash distributions are not substituted. |
| User working directory | The user and that project's rules own its contents. Opening it does not authorize modifying its code. |
| Warp | Manual reference/static REA comparison only, not a runtime dependency or data interface. Do not inject into its process or copy private implementation. |

No other source repository is known as a dependency. Adjacent projects are not automatically in scope. Use relative paths or `REPO_ROOT`, keeping personal workspaces and session IDs in ignored local records.

The hook protocol in `src/status.rs`, `bridge.rs`, and `launch.rs` carries local session, generation, Agent session and turn metadata needed by the reducer, not prompt/output bodies. The helper returns an empty result and makes no authorization decision. Preserve stale-generation/turn/child filtering and deduplication; CLI updates can break hooks, so static parsing alone is not end-to-end verification.

Optional parent_invocation and console_processes correlate nested-shell parents and console membership; older senders default to None. ShellStarted/ShellEnded update only transient avatar identity, never task state. Console process ID lists are not persisted.

Validation order: installed configured CLI → manager/helper build → offline tests → isolated native smoke → user reviews hooks → authorized real turn. Synthetic smoke events, unsent text in real TUI, and actual model turns are different evidence. No cross-repository deployment ordering exists.

Since 0.3.0, session-local `codex`/`claude` entries forward to the installed CLI; launch/exit and task lifecycle are separate. Do not guess identity/status for unsupported launchers. The stable Codex hook reads `AI_TERMINAL_HELPER` rather than embedding an installation path; no user/project trust record is changed. Explicit in-process resume/clear/fork can change the foreground session ID; terminal output is not used for identity or state.

Since 0.3.6, `agent_id` child events do not drive root state; `agent_type` alone does not indicate a child. Claude fullscreen wheel events use its requested mouse protocol without changing the user's renderer preference. Since 0.3.7, Codex keeps its native TUI and own engine; SessionStart may wait until the first task. A real CLI with a loopback fake Responses service must be called an offline fake-model test, not real-model acceptance. Windows image paste forwards native Alt+V after a format check; the CLI handles the image.

0.4.0 adds optional `exit_code` to HookEvent; old senders default to None and managed ShellAgentEnded forwards the real code. Claude StopFailure and non-interrupted nonzero exits mark Failed. A tool error followed by recovery remains Working; user interruption is not failure. Current Codex hooks do not expose StopFailure, so internal errors absent from official events are not guessed from output or silence. Verify details in the CLI. The floating monitor navigates only the current manager's sessions, without taking over another process or changing user CLI trust/configuration.

## Native console and public launchers

Microsoft.Windows.Console.ConPTY is a pinned local runtime dependency with provenance and MIT license in assets/windows/conpty, not a model proxy or related source repository. It runs from files beside the app and follows the existing ConPTY/Job lifecycle.

Literal-target checks for standard npm launchers execute no script, read no CLI authentication/model settings, change no global PATH, and never retry model commands based on arbitrary exit codes. Unknown wrappers retain their original invocation behavior.

User decision on 2026-11-03: prioritize accurate Codex state indicators and defer the shared agents entry. Keep independent mode and session-scoped hooks; do not remove injected arguments, change user configuration, or infer state from output merely to restore for agents. The 0.166.0 startup source still excludes the shared server for incompatible session-level configuration. Restoring the entry must also verify cross-terminal state ownership, conversation switching, and shutdown; see [UI checks](../../docs/ui-rendering.en.md).

Follow-up development uses explicit Codex OSC 7501 lifecycle to remove the conflict between default session overrides and the shared server. Retain the 2026-11-03 deferral as history; the runtime record defines native and explicit --no-daemon compatibility modes. Native lifecycle belongs only to the managed PTY; it does not subscribe to or control other user daemon sessions or collect conversation text/credentials.

0.4.6: Native Codex notifications with app identity can establish identity for the current PTY, including absolute paths, aliases and remote resume entries. Do not rewrite these commands or subscribe to the shared server. Clear does not establish identity or mean exit; this generation's shell prompt clears identity established without a helper. Other Agents still require managed entries.

## Qoder CN CLI (0.4.6)

Recognize the official public `qodercn`/`qoderclicn` commands only, keeping Qoder IDE's `qoder` and international CLI distinct. Reuse PATH, persistent registry PATH and existing npm/user installation directories. Prefer native exe within a directory before cmd/bat; skip only confirmed stale standard npm wrappers.

Session `--settings` points only to a runtime hook file. Exec-form native helpers with `args` avoid a PowerShell launch per event and return no permission decision or context. Register only Qoder events, excluding Claude's PostToolBatch. Preserve explicit user `--settings` without merging private contents. Resume uses `--resume <id>`. Login, models, permissions and directory trust remain CLI-owned; the CLI may block hooks in untrusted directories.

Status follows official SessionStart, UserPromptSubmit, tool/interaction notices, Stop, StopFailure and actual process exit, never terminal-output heuristics or process presence. The bridge still drops child Agents, conversation content and authentication data, with invocation/generation isolation. Qoder source=new can switch foreground conversation. Reuse production drag selection and Alt+V image paste.

Sources: [flags](https://docs.qoder.cn/en/cli/cli-reference), [settings merge](https://docs.qoder.cn/en/cli/settings), [hooks](https://docs.qoder.cn/en/cli/hooks-reference), [shortcuts](https://docs.qoder.cn/en/cli/interface). Record installed-version checks, unsubmitted startup captures, synthetic hooks and real model tasks separately.

## Kimi Code / ZCode / TRAE CLI (0.4.7)

Recognize the installed public entries `kimi`, `zcode` and `traecli`. Session shims forward original arguments and report ShellAgentStarted/ShellAgentEnded with invocation IDs for avatar and launch/exit recognition. They do not parse output or infer task progress. This release does not integrate session-scoped task notifications for these three CLIs, and does not copy or edit user/project hook, provider or authentication configuration. Upstream hook capabilities vary by version; lack of manager integration does not mean a CLI has no hooks.

Installed versions checked for this release are Kimi Code 2.5.0, TRAE CLI 0.213.1 public, and the community zcode-app-cli 3.17.2-44 with runtime 0.17.1. The latter is an independent community terminal frontend, not Z.ai's official standalone CLI distribution; its startup check does not establish compatibility of other ZCode builds. Product-icon provenance is independent of the installed CLI distribution and is recorded per file in assets/icons/SOURCE.json.

Native shell_switch_probe modes `kimi`, `zcode`, `traecli` launch the selected installed entry in a fresh manager workspace, capture startup, and focus the empty terminal and cancel only their own CLI with Esc/Ctrl+C before checking the return-to-shell capture. They never submit a model prompt or accept directory/hook trust. Real startup, synthetic lifecycle and paid model rounds remain separate evidence.

## 0.4.8 preview integration

Kimi Code 2.5.0 uses its pi-tui OSC 7501 `app=kimi-code`. The managed entry enables process-local `PI_PROGRAM_STATUS`, respecting explicit disablement. TRAE CLI 0.213.1 uses its own `-c` TOML hook overrides and CLI trust review; actual events and native startup are verified separately. Community ZCode uses the settings path from its public [Host integration v1](https://github.com/kingsword09/zcode-cli/blob/main/docs/HOST_INTEGRATION.md), never a private vendor entry. Runtime notes describe configuration protection for whole-file replacement and missing events. The community frontend is not represented as the official ZCode CLI.

All three avoid screen-text parsing, automatic login and trust approval. Real model tasks still require user acceptance.

0.4.8-preview.2: community ZCode lacks a public model-failure/interruption end event attributable to the current TUI turn. Following user acceptance feedback, 0.4.8 displays received hook states directly: start events show Working, retaining that state until a later event arrives. Internal turn.failed, notification text and debug logs are not stable integration protocols. An explicit completion hook is required for completed status; abnormal process exit can still report failure. The current enterprise TRAE CLI requires an Enterprise flagship account and PAT; personal subscriptions and third-party API keys do not replace that login.

0.4.9 preview Qoder metadata adds only allowlisted permission_mode and bounded toolName/toolUseId from Notification.details; input, message and unknown modes are discarded immediately. Public CN 1.1.83 installed code and official hook/permission documentation were checked. Synthetic helper events, real CLI startup and user model-task acceptance remain separate evidence.

0.4.11 preview: before launching a real Agent, exclude only this session's shim directory from child PATH so public dispatchers resolving another alias cannot reenter manager wrappers. The outer interactive shell retains its entries; user PATH, CLI files and configuration remain unchanged, and hooks retain absolute helper paths.

0.4.12: Git for Windows is an optional read-only tool for the active directory's branch, status and history. It is not bundled or automatically installed, and no remotes are accessed. Viewing a repository grants no authority to edit, commit or synchronize it. File contents, commit history and credentials are not persisted. See [Git panel](../../docs/git.en.md).

0.13.0: international Qoder resolves public qodercli (managed shells provide both qoder/qodercli), independently of Qoder CN, without treating the IDE qoder launcher as the CLI. It reuses session-scoped --settings, --resume and Qoder hook events, preserving explicit settings and leaving user configuration and trust decisions untouched. Native startup with installed 1.1.90, synthetic hooks and real model turns are recorded separately. Official contracts: https://docs.qoder.com/cli/cli-reference and https://docs.qoder.com/cli/hooks . Audio/video decoding uses system Media Foundation, without another source repository.

0.16.0. Automatic naming uses the public Qoder and Qoder CN CLI entry points in `--acp` mode. It sends only `initialize` and directory-scoped `session/list`, then takes the `title` for the conversation ID from the lifecycle event. The terminal keeps its existing name if the title is unavailable. A separate process runs each lookup with time, page and output limits. See [Qoder CLI](https://docs.qoder.com/cli/cli-reference) and [Qoder CN ACP](https://docs.qoder.cn/cli/acp).

TRAE CLI reads the `name` for the exact ID through `thread/read` on its public `app-server --stdio`, with `includeTurns` set to false. Community ZCode sends one `sessionIds` entry to `session/list` on its public `zcode app-server` and adopts the `title` for the matching ID. Interfaces were checked with TRAE CLI 0.214.1 and zcode-app-cli 3.17.2-44 with runtime 0.17.1. The terminal keeps its existing name when the CLI version or configuration lacks the required interface.

Claude Code supplies custom titles in `session_title` through its [official hooks](https://code.claude.com/docs/en/hooks#sessionstart-input). Kimi Code uses its own terminal title, associated with its root program identity. Title adoption uses the configured session-scoped hooks and terminal lifecycle channels.


0.14.0 preview allows other Agents to use ai-terminal-cli for navigation, owned-session process lifecycle and team orchestration within user authorization. session run invokes existing public CLIs/shims only when no terminal is running, without injecting into an interactive terminal, submitting prompts or accepting trust/permissions. Preview.1 queries expose navigation/status metadata; preview.2 explicit content APIs are described below and never expose hook tokens or accounts. See docs/cli.en.md and skills/ai-terminal/SKILL.en.md.

0.14.0-preview.2: src/control/actions.rs and cli/native.rs define native commands; src/app/control/native.rs executes settings, windows/floating bar, panels, read-only file/Git viewing, media and explicit terminal I/O in App::logic. Settings validate and save atomically before application, preserving PTYs. File/Git commands reuse bounded background readers with loading/error/pagination; media reuses the current document-owned native engine. Terminal reads cover only the viewport; input is bounded to 64 KiB and transferred only on explicit request, never used for lifecycle inference. Receipts keep SHA-256 request fingerprints and acknowledgements without bodies; read responses are not cached. Captures address only this instance's main window, encode PNGs in the background and never overwrite existing files; outputs are explicit artifacts, not automatic logs. instance capabilities discovers support; Info preflight rejects new commands on older managers.

0.15.0: session resume uses existing Codex/TRAE resume ID and Claude/Qoder/Qoder CN --resume ID entry points. Manager UUIDs and Agent conversation IDs are validated separately; Codex requires a UUID and other supported resume entries accept bounded ASCII IDs. Kimi/ZCode fail explicitly without accepting arbitrary launch arguments. The CLI reads no private Agent history database, prompts or credentials, and process_started is never claimed as verified conversation restoration.

0.22.0: per-Agent adapters bind thumbnails only after native attachment placeholders are confirmed. Qoder/Qoder CN use three rules and stable numbering (including #0); Codex uses shaded or default-background composers and deletion compaction; Claude/TRAE use fenced input; Kimi also accepts opaque [image:…] identities; ZCode uses native Ctrl+V and its separate Images row, while other CLIs retain their original image shortcut. Owned real ConPTY checks confirmed four rapid pastes in both Qoder editions and ZCode, including native ZCode middle deletion and correct renumbering. A user live check confirmed native Codex 0.173 attachment acceptance; padded shaded composer recognition and first-image binding/removal passed isolated regressions and the user accepted the updated preview; Claude Code native acceptance was observed in the user preview; the NBSP prompt/hidden-caret fix passed four rapid real pastes. An isolated Claude Code process accepted three generated PNGs. Native deletion preserved IDs #1 and #3, then #3 alone, each with its original thumbnail. Kimi and TRAE lack test accounts and remain unverified. Synthetic layouts are not live acceptance. Ambiguous images are not misidentified; no synthetic deletion keys, attachment or model proxy.

File lists still enter the PTY as the original quoted paths. With previews enabled, the host receives the same raw paths selected for paste and reads explicitly copied image files using one bounded background decoder. Thumbnails appear in draft order only when the recognizable live composer confirms native image placeholders or the exact pasted file paths. Native deletion or path removal removes the corresponding preview. Non-image, unreadable, oversized or unconfirmed files do not display; when disabled, no file decoding occurs. Clipboard, attachment copying and CLI input are unchanged.

Copied-file live verification: isolated Codex and ZCode processes retained complete paths containing spaces; Claude Code and Qoder CN converted them into native image placeholders. All four confirmed the corresponding preview. International Qoder was blocked at login; Kimi and TRAE had no real paste acceptance for this change. A further live Codex check pasted a long file path with spaces four times and confirmed all four previews (one literal path, three native attachments). Separate synthetic ConPTY and file-decoding regressions cover mixed PNG/JPEG, ordinary-file filtering, native-marker/path removal, 14 thumbnails with native screenshots, a 30-preview soft-wrap sequence of 15 bitmap pastes, four repeated long paths and 11 bitmap pastes, and isolated slow decoding.

## Personal WeChat and Codex

Personal WeChat uses [Tencent iLink](https://github.com/Tencent/openclaw-weixin/blob/main/docs/protocol.md) self-binding and WinHTTP HTTPS long polling. Accept only new private plain text from the scanning user after confirmation, deduplicate by message ID and reply with that message’s context. Ignore groups, attachments and stale messages. Process messages serially. The sender has the target session’s existing capabilities. Approvals stay on the desktop.

[Codex App Server](https://developers.openai.com/codex/app-server/) uses app-server-control/app-server-control.sock under CODEX_HOME (default .codex in the home directory). Connect only to the running local shared service. Native notifications cannot prove thread identity. Users must verify IDs when sessions share a directory. Check the target ID and directory with thread/read and use turn/start only when idle. Query explicit state and the latest turn summary only for the pending request. Return only the completed final_answer matching both the turn ID and the sole user message’s client ID. Standalone mode is unsupported. No thread resume, shell input, permission changes or subscriptions to other sessions.
