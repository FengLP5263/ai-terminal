# ai-terminal collaboration rules

[简体中文](AGENTS.md) | English

## Scope and boundaries

Windows-native Agent terminal manager. The project focuses on project/session navigation, a real terminal, reliable status indicators, and conversation resumption. It does not implement a model proxy, store API keys, or automatically handle CLI trust or authorization. The native interface uses Rust, egui/eframe, Alacritty and ConPTY. Use the system WebView2 Runtime on demand only for interactive previews of trusted local HTML and user-opened web tabs. Do not bundle a runtime.

## Required reading

- All work: [architecture](.agents/architecture/overview.en.md) and [runtime and configuration](.agents/architecture/runtime.en.md).
- Data, fonts, and artifacts: [data and assets](.agents/architecture/data-and-assets.en.md).
- Agent protocols and related projects: [integration boundaries](.agents/architecture/integrations.en.md).
- Before a workflow, read its project skill: [development](.agents/skills/ai-terminal-development/SKILL.en.md), [testing](.agents/skills/ai-terminal-testing/SKILL.en.md), [packaging](.agents/skills/ai-terminal-packaging/SKILL.en.md), or [Git collaboration](.agents/skills/ai-terminal-git-workflow/SKILL.en.md).

## Source and compatibility

- Production source is `src/` and the local patches under `vendor/egui_term/src/`, `vendor/egui-winit/src/`, `vendor/egui_glow/src/`, and `vendor/winit/src/`, `vendor/alacritty_terminal/src/`, `vendor/vte/src/`; fonts are in `assets/fonts/`. Do not rearrange production source for governance.
- `src/bin/ai-terminal-hook.rs` must stay independent and lightweight, without initializing fonts or the GPU.
- Derive status only from explicit Agent lifecycle/interaction notifications and process exit; do not infer completion from silence, a bell, or process existence.
- Selecting an active session preserves its process; an unopened session opens its shell directly and clears unread state. A green dot marks an unread completed turn and disappears when viewed; it does not mean project acceptance.
- Consume status in background logic. Hidden terminals must continue draining output without repainting.
- Preserve bounded queues, 5,000 lines of history, coalesced wakeups, and viewport snapshots; avoid full-history copying, polling scans, and idle redraws.
- Inject hooks only for the session. Do not change user-level configuration, save prompts, results, or credentials, or automatically trust projects or hooks.
- Retain vendored provenance and licenses; update the affected vendor `UPSTREAM.md` when patching it.
- Keep font provenance and SHA-256 current. The application and probes share `src/appearance.rs`.
- Buttons, tabs and filters must keep their hit areas, icons, text and neighboring controls in place and at the same size on hover, press, pointer exit and selection. For new or changed controls, compare consecutive frames and verify click outcomes in both languages, including fractional zoom. See [Interaction layout tests](.agents/skills/ai-terminal-testing/SKILL.en.md#interaction-layout-tests).

## Desktop, CLI and Skill parity

Every user operation in AI Terminal must also be available in `ai-terminal-cli`. Ship each new or changed operation with its CLI command, help, result query, bilingual documentation and the public Skill under `skills/ai-terminal/`. Reuse desktop validation and execution. Opening a dialog alone is insufficient. Preserve personal scan, trust and approval steps. Test equivalent results, failures and compatibility with older managers.

## Git and files

- Use `main` as the single long-lived development and release branch. Branch from the latest `main` using `feature/<name>` for features and `fix/<name>` for fixes.
- Choose releases with the [semantic version policy](docs/versioning.en.md): patch for compatible fixes, minor with patch reset for compatible features, and major for incompatible stable contracts; the policy defines 0.x conventions. Classify the full range since the previous stable tag and never overwrite published tags/artifacts.
- After validation and review, maintainers normally merge work branches into `main` locally and push directly when authorized. PRs are optional. Commits, merges, remote operations, tags, and releases each require the user's current authorization.
- Do not track real `.env` files, private keys, user configuration, databases, output, runtime data, or handoff archives. Optional machine-local `.tools/env.ps1` and `.tools/cargo-network.toml` remain ignored.
- Use relative paths or environment variables in documentation; do not include developer usernames or personal workspace paths.
- Maintain current project-authored documentation in Chinese and English, with reciprocal links and governance checks as described in the [bilingual policy](docs/i18n.en.md); the ledger records historical translation progress.
- Do not stop user-owned terminals. Tests manage only their own processes and isolated data directories.
- Do not create extra worktrees or start subagents unless the user explicitly requests parallel work.

## Authoritative commands

See [scripts/README.en.md](scripts/README.en.md). Windows:

```powershell
.\scripts\windows\project.ps1 governance
.\scripts\windows\project.ps1 check
.\scripts\windows\project.ps1 test
.\scripts\windows\project.ps1 smoke -Release
.\scripts\windows\project.ps1 preview
.\scripts\windows\project.ps1 package
```

The POSIX counterpart is `sh scripts/posix/project.sh <action>`. Native builds currently support Windows only; unsupported macOS/Linux native actions must fail explicitly. Static governance and ZIP verification can run cross-platform. Use UTF-8 text I/O in PowerShell; save `.ps1` files containing Chinese with a UTF-8 BOM. Put common commands first in CLI help.

## Completion

There is no other source-repository dependency. Codex, Claude Code, and PowerShell are external CLIs; user-selected working directories and adjacent projects are not automatically in scope. Document the change and run governance, fmt, Clippy, and relevant tests. Terminal, UI, and lifecycle changes additionally require native smoke and actual screenshots. Distinguish real Agent checks from synthetic events. Update affected architecture, data, protocol, scripts, and project skills. Update the acceptance samples and scenario index in `tests/fixtures/preview/` whenever a user-visible feature is added or changed. Record the device steps or probes for cases that depend on the OS, external CLIs, or installation. Testing does not replace visual and input acceptance; do not invent a release workflow.
