# Local development

[简体中文](SKILL.md) | English

When a release changes a core workflow, entry point or platform requirement, review both READMEs. Check the quick start, screenshots and navigation links against the shipped UI. Mark any development-only behavior separately.

## Interaction layout

Prefer `chrome::tab_button` for tabs and filters in a row. For custom controls, allocate the hit area first and paint feedback inside it. Reserve the same border, padding, font size and icon slots across states. Reserve space for the widest displayed count. Borders or close buttons appearing on hover must keep adjacent content in place. Test intentional reflow from dragging or changing content separately.

Add [interaction layout tests](../ai-terminal-testing/SKILL.en.md#interaction-layout-tests) for new or changed controls.

## CLI and Skill parity

Map each desktop action to an ai-terminal-cli command and a result query. Share validation and execution, expose capabilities for older clients, update --help and docs/cli, and ship both languages of skills/ai-terminal with its own version. Preserve explicit human approval where required.

## Development workflow

When user-visible behavior changes, update the sample and coverage mapping in `tests/fixtures/preview/`. Run `.\scripts\windows\project.ps1 preview` to build and open an isolated Windows acceptance project. Git Bash can delegate the launch. POSIX accepts `-GenerateOnly` for data generation.

On Windows, repeated runs of `project.ps1 preview` reuse `output/preview-current/`. An unchanged build focuses the existing window. A new build prompts for a restart. Cancel to keep the running processes. Restarting stops preview terminals, preserves the workspace and bot settings, and passes WeChat login through a one-time process pipe. The new build tries to reconnect online channels. Select forwarding targets again. Scan again after a normal exit or login expiry.

The preview workspace generator creates `data/.ai-terminal-preview`. For a custom isolated preview, create or preserve this empty file before launch and verify the main window title includes Preview and the local launch time.

Read root [AGENTS.en.md](../../../AGENTS.en.md) and the architecture records. Windows x64 requires Rust stable MSVC and C++ Build Tools/SDK; governance and packaging need Python 3.11+. Prefer PATH; the ignored `.tools/env.ps1` is optional. Do not record personal tool paths in tracked files.

```powershell
.\scripts\windows\project.ps1 governance
.\scripts\windows\project.ps1 build
.\scripts\windows\project.ps1 run
```

The POSIX counterpart is `sh scripts/posix/project.sh <action>`. Git Bash can delegate to Windows; unsupported macOS/Linux native actions fail explicitly. OpenGL is the default renderer; use DX12 only for explicit A/B measurements and do not mix old binary results.

Load Git Bash system/user login configuration before adding session integration, preserving PS1 and PROMPT_COMMAND without editing user files. Discover Git via PATH, installation records and environment-based locations; explicitly offer an available shell when Git is missing. Tests use a temporary HOME.

Preserve source layout, the independent helper, font provenance, and session-scoped hooks. Normal exit manages only its own sessions; do not kill existing user CLIs. For fonts, input, or rendering, perform actual screenshot and interaction acceptance; test counts alone do not prove appearance or input compatibility. Follow the [testing skill](../ai-terminal-testing/SKILL.en.md); update architecture, scripts, and vendor `UPSTREAM.md` when affected.

All visible debug windows, floating windows, and example EXEs use the selected B icon in `assets/branding`, not framework defaults or early icons. Check both window icon and EXE resources; the hook helper has no GUI icon.

Pinned native console assets live in assets/windows/conpty. build.rs stages conpty.dll/OpenConsole.exe in Cargo's actual output directories; the two ai-terminal EXEs alone are incomplete. Native frame changes target only owned windows, never system personalization. Bound literal-target checks to standard npm launchers, preserve opaque custom wrappers, and do not run health probes or retry CLIs after nonzero exits.


For 0.4.10, the font catalog and Settings share FontChoice; changes must preserve running terminals. Embedded fonts retain original bytes, while system fonts are read only from Windows Fonts, never installed/copied. Installer sources live in scripts/installer independently of the Rust GUI/helper. Configure the pinned compiler under ignored tooling or AI_TERMINAL_NSIS; see scripts/README.en.md.

Prefer the integrated Microsoft Codicons for general feature icons, keeping size and zoom consistent. Preserve official provenance, original licenses and hashes for new assets.


Management lives in src/control and src/app/control.rs; the console entry src/bin/ai-terminal-cli.rs does not initialize GUI resources. Keep docs/cli, docs/skills and public skills/ai-terminal references bilingual and synchronized; development skills are separate from product usage. build/release produce three executables, and owned sessions inherit only a process-local instance capability.

cli_probe native-control coverage uses the real external CLI for minimized settings, 50% floating transparency, preserved PTY PID, file pagination/Markdown/images, synthetic muted WAV playback/pause/seek, read-only Git, explicit fixture input and stop/restart. New commands execute in App::logic; read contents never enter receipts. Never reacquire Context locks inside ctx.input.

Validate session resume through control::resume_arguments and pass it through the existing shim; reject older managers through agent_resume capability preflight. Public Skill version.json is independent of Cargo versions; update archive verification and bilingual guidance with version changes. Files/Git state lives in Workspace.session_panels; UiSettings booleans only project the active session, with no extra writes on switching.
