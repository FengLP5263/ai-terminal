# Development and delivery scripts

Claude composer comparison (Windows): build with `cargo build --offline --locked --release --bins --example terminal_probe --example agents_status_probe`. From an existing trusted directory, run `terminal_probe.exe claude output/<unique-claude>` using the built examples executable path. It captures the empty composer in `startup.png` and `startup-report.json`, then types an unsent fixed sample and captures `terminal.png`. Normal mode retains the CLI's current permission mode; it sends no Enter, accepts no trust and changes no user configuration. Separately, `agents_status_probe.exe badges output/<unique-badges>` uses a local fixture to check yellow text triangles, gray placeholder text and 100%/146%/200% zoom. This is not a real model turn. Check exit status, JSON and actual PNGs separately; shared Windows/POSIX actions stay unchanged.

Native file-paste checks (Windows): build with `cargo build --offline --locked --release --bins --example file_paste_probe`, then run `target/release/examples/file_paste_probe.exe output/<unique-file-paste>`. Owned standard CF_HDROP memory uses production parsing/input encoding to reach a real no-profile PowerShell ReadLine fixture, covering multiple spaced, Chinese/emoji and UNC paths. Capture unsent input before sending Enter only to the fixture and checking UTF-8 bytes. Verify result.json, PNG, exit status and owned PTY cleanup. No system clipboard changes, user-file reads or Agent/model calls; this does not establish per-CLI attachment recognition. Shared Windows/POSIX actions stay unchanged.

[简体中文](README.md) | English

Sidebar emoji hover checks (Windows): build with `cargo build --offline --locked --release --bins --example sidebar_tooltip_probe`, then run `target/release/examples/sidebar_tooltip_probe.exe output/<unique-sidebar-tooltips>`. Fixed names, long paths, groups and status hints in the production sidebar generate six expanded/collapsed PNGs and two header captures at 100%/114%/200%, plus two divider hover captures at 88%. The result.json includes native width samples during collapse. Inspect hearts, skin/ZWJ sequences, flags, keycaps, path wrapping, toolbar icon sizes and divider highlighting. Only owned synthetic egui hover input is used: no PTY, Agent, model, user configuration or system input injection. Visually review native images and separately verify the exit code; shared Windows/POSIX actions are unchanged.

The entry points are `scripts/windows/project.ps1 <action>` on Windows and `sh scripts/posix/project.sh <action>` on POSIX. They locate the repository from the script; relative artifact paths are relative to its root. Use PowerShell `Get-Help` or POSIX `--help` for full options. Python 3.11+ is required; `AI_TERMINAL_PYTHON` optionally selects it.

| Action | Purpose |
| --- | --- |
| `governance` | Check repository files, provenance, privacy, documentation, and governance. |
| `format-check` | Check cargo formatting without rewriting source. |
| `check` | Formatting plus Clippy with warnings denied. |
| `test` | Rust workspace and Python package-verification tests. |
| `coverage` | Measure Rust application line coverage on Windows. Git Bash delegates to PowerShell. |
| `ci` | Governance, check, and test. |
| `build`, `run` | Build the debug app, or build and open its interactive window. |
| `preview` | Generate a local acceptance project and open it in an isolated Windows instance. |
| `release` | Build the optimized app. |
| `smoke -Release` | Isolated native smoke with real PTYs, synthetic status, a GPU screenshot, and owned-process cleanup. |
| `measure-idle -Release` | Short-window manager CPU and memory measurement. |
| `package` | Build a release ZIP with manifest and licenses and verify it by reading it back. |
| `verify-package -Path ZIP` | Verify a ZIP without extracting or executing it. |
| `verify-claude -AllowModelRequest` | One potentially billed model check, only with explicit user authorization. |

Use the corresponding Windows/POSIX entry point for each action. POSIX governance and package verification run Python directly; format-check can invoke configured Rust. Git Bash delegates native operations to the Windows entry point. macOS/Linux native GUI, native tests, and model-helper actions fail explicitly; Git Bash checks do not establish native macOS/Linux support.

Windows builds compile embedded icon resources through `build.rs` and Windows SDK `rc.exe`, discovered on PATH/SDK or specified by `RC`. No separate image tool is required. The source identity includes `build.rs` and `assets/branding`.

## Options and side effects

- The default action is `governance`. `-Release` selects the optimized build for preview, smoke and idle measurements. Build before running smoke or measurements.
- Labels accept letters, digits, and hyphens. The real-model helper supports debug/release profiles and defaults to release.
- Packaging requires a clean Git tree. `-AllowDirty` is only for local acceptance and marks the manifest dirty; do not present it as a clean release.
- Packaging also generates `<ZIP stem>.release/ai-terminal-windows-x64-update.json`. Ship it alongside the clean ZIP on GitHub, then mirror the same tag, ZIP and update attachment on Gitee (ZIP first), using the original filenames. `verify-package` checks the update attachment when it is present, and older ZIPs still verify on their own.
- Model verification requires both `-AllowModelRequest` and explicit user authorization; `ci` and `test` do not call it.
- Optional `.tools/env.ps1` and `.tools/cargo-network.toml` are ignored local configuration and are not packaged.
- Errors return nonzero. Default checks do not upgrade dependencies, modify user data, or access remotes. Packages use unique directories under `output/packages/` and do not overwrite running previews.
- Legacy scripts (`dev.ps1`, `smoke.ps1`, `measure-idle.ps1`, `verify-claude.py`) remain compatible and use the same safety boundaries.

Windows `test` and `ci` build the regular binaries before the Rust regressions so the native terminal tests can find the companion executable in a clean target directory. Git Bash uses the same path.

## Local acceptance project

```powershell
.\scripts\windows\project.ps1 preview
.\scripts\windows\project.ps1 preview -Release
.\scripts\windows\project.ps1 preview -GenerateOnly
```

`sh scripts/posix/project.sh preview -GenerateOnly` also generates the data. Install Python, Git and an FFmpeg build with libx264 on PATH for local video and image generation. The first launch opens the sample README. Data-only runs still create separate directories and report paths in `preview.json`.

On Windows, repeated runs of `project.ps1 preview` reuse `output/preview-current/`. An unchanged build focuses the existing window. A new build prompts for a restart. Cancel to keep the running processes. Restarting stops preview terminals, preserves the workspace and bot settings, and passes WeChat login through a one-time process pipe. The new build tries to reconnect online channels. Select forwarding targets again. Scan again after a normal exit or login expiry.

Preview window titles start with `[Preview HH:MM:SS]` followed by the application name, version and local date. The launch time stays fixed when an existing instance receives focus. The generator writes `.ai-terminal-preview` in the isolated data directory, including when you use `-GenerateOnly` and launch later.

Follow the README to the acceptance guide and coverage index. The fixtures and scenario mapping live in `tests/fixtures/preview/`, and `scripts/preview_project.py` generates the assets. Update the samples and guide with changes in visible behavior. The index points to dedicated probes or device-based checks for protocols, physical input, Agent behavior, installation and updates. Governance rejects unlisted top-level suites and native probes as well as stale references.

## Rust line coverage

On Windows, run `rustup component add llvm-tools-preview` for the active toolchain and `cargo install cargo-llvm-cov --version 0.9.4 --locked` to install [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov). Run `cargo fetch --locked` once to populate the cache. Run `.\scripts\windows\project.ps1 coverage` offline and open `output/coverage/summary.md` for totals and a per-file breakdown. The local command uploads nothing.

The percentage divides covered lines by all LLVM-instrumented Rust lines under `src/` for the `ai-terminal` package's Windows unit and integration tests. The tool's default test-file exclusions apply. Inline tests in source files may count. Separate test directories, examples, dependencies, vendored patches and Python scripts are outside the metric.

[Windows validation](https://github.com/FengLP5263/ai-terminal/actions/workflows/windows-ci.yml) includes the breakdown in the run summary. Once both validation and coverage pass for the current `main` push, a separate job updates `coverage.json` on the data-only `coverage-badge` branch if the value changed. [Shields.io](https://shields.io/badges/endpoint-badge) reads this file. Pull requests, manual runs and failed checks leave the public value unchanged. The badge becomes available after the first successful publication and may be cached.

## Verification boundaries

governance, ci, and package require a unique dated entry with categorized changes for the current Cargo version in both root changelogs, with matching dates. Packaging includes both complete files and their bytes in source identity. Windows/POSIX entry points and arguments are unchanged. Regressions cover missing translations, wrong/duplicate versions, date differences, and empty current entries.

`project.ps1 ci` is vendor-independent; a local run is not a GitHub Actions result. Standard CI does not require a GPU, model account, or proxy. Native GPU smoke and visual acceptance are separate interactive Windows checks. Historical Windows CI, native smoke, idle measurement, package, and Git Bash governance/format results are documented in the [Chinese record](README.md); native macOS/Linux remains unverified.

Since 0.3.7, test/CI also explicitly run `egui-winit`'s `paste_tests`. The `codex-image` and `claude-image` terminal probes insert but do not send an attachment. `lifecycle_probe offline` uses a local fake Responses service, not a real billed model turn.

Packaging respects Cargo's `target_directory` and `CARGO_TARGET_DIR`. If the default binary is in use, build with a separate ignored target directory; do not overwrite a running preview.

For 0.4.0 multi-window acceptance, build `island_probe` offline with `cargo build --offline --locked --example island_probe`, then run `target/debug/examples/island_probe.exe output/<unique-island-probe>`. It uses synthetic states and its own windows, writes PNG/JSON, and exits. Record whether the floating monitor and active status are enabled during performance checks.

For zoom, build `island_zoom_probe` with `cargo build --offline --locked --example island_zoom_probe`, then run `target/debug/examples/island_zoom_probe.exe output/<unique-zoom-probe>`. Verify physical viewport size, screen centering, vertical position, and screenshots at 50%, 71%, 100%, and 150%. The optional physical display X coordinate tests different-DPI monitors; the probe only reads its own windows and uses synthetic sessions.

For native Git Bash startup/screenshots (Windows only, from either PowerShell or Git Bash), build with `cargo build --offline --locked --bins --example bash_probe`, then run `target/debug/examples/bash_probe.exe output/<unique-bash-probe>`. It uses real Git Bash, a temporary HOME and synthetic user startup files; verifies directory metadata, configuration/Agent entries and a PNG, then exits. It reads no real user profile and starts no model. Missing Git or failed validation explicitly returns nonzero. Record synthetic missing-shell fallback checks separately from installed-Git native acceptance.

For native shell-avatar screenshots (Windows only, PowerShell/Git Bash), build with `cargo build --offline --locked --release --bins --example shell_switch_probe`, then run `target/release/examples/shell_switch_probe.exe output/<unique-shell-switch-probe>`. It uses the production App controls and B icon, isolated session data and the system directory, without user profiles or Agent/model startup. Synthetic input goes only to its own window: CMD→PowerShell→CMD→per-level exit. It writes five screenshots and exits normally. capture.json reports capture only; manually verify content, avatars and successful exit rather than treating it as automatic visual acceptance.

Append `codex-direct` to the same probe: `target/release/examples/shell_switch_probe.exe output/<unique-codex-direct> codex-direct`. In the current already trusted directory, launch real `codex --remote unix:// -C <cwd>` by absolute path and capture the production Shell/Codex UI twice. Submit no model prompt, accept no trust/hook and do not stop the shared server. Exit reaps only the probe's terminal. POSIX native limitations are unchanged; no new project action is added.

For sidebar overflow/scrollbar screenshots (Windows only, PowerShell/Git Bash), build with `cargo build --offline --locked --release --bins --example workspace_probe`, then run `target/release/examples/workspace_probe.exe output/<unique-sidebar-probe> 1160 many`. The many mode creates 30 synthetic sessions and captures expanded, zoomed and collapsed/scrollbar-hover states as PNG/JSON. It uses only its own ANSI-fixture PTY, without an Agent or model. Verify the bar stays narrow and clear of avatars, and confirm normal exit.

For fullscreen wheel/drag-selection screenshots (Windows only), build with `cargo build --offline --locked --release --example scroll_probe`, then compile the local fixture with `rustc --edition=2024 --crate-name mouse_console tests/fixtures/mouse_console.rs -o output/mouse-console.exe`. Run `target/release/examples/scroll_probe.exe output/mouse-console.exe output/<unique-selection-probe>`. Verify scrolling in both directions, ordinary left-drag selection highlighting, the connection popup and successful exit. Real ConPTY regressions in `tests/terminal_interaction.rs` cover copying. The native probe sends input only to its own window, never writes the system clipboard and starts no Agent/model.

Artifact source identity also includes the local egui_glow Cargo manifest, Rust sources, and GLSL shaders so the graphics patch is covered.

For Windows compatibility probes, build with `cargo build --offline --locked --release --bins --example composer_probe --example titlebar_probe --example discovery_probe` and compile output/mouse-console.exe with the rustc command above. Run `target/release/examples/composer_probe.exe output/mouse-console.exe output/<unique-composer-probe>`, `target/release/examples/titlebar_probe.exe output/<unique-titlebar-probe>` and `target/release/examples/discovery_probe.exe output/<unique-discovery-probe>`. The first two use only owned windows/local fixtures; the last runs installed CLIs with --version only. Check JSON, PNG and exit codes, recording Windows 10/11 separately. Builds stage pinned native-console companions; copying only a probe EXE to another device is incomplete.

Floating cross-monitor/DPI check (at least two physical monitors): cargo build --offline --locked --release --example island_move_probe, then target/release/examples/island_move_probe.exe output/unique-island-move. It moves only its own floating viewport, checking native client dimensions and writing stage PNG/JSON at zoom levels including 71%, 142%, and 200%. Missing a second monitor fails explicitly. No user-window operations, Agent or model requests. Inspect screenshots manually; see [UI rendering](../docs/ui-rendering.en.md) for causes and the Codex agents-entry boundary.
Actual Claude manual mode: run terminal_probe.exe claude-manual output/unique-manual-probe from an existing trusted directory, using the built examples executable path. It adds --permission-mode default only to this CLI invocation, does not change user preferences, and submits no model request. Missing screenshots/results cause nonzero exit; a trust prompt is not a successful capture.

Collapsed-sidebar threshold layout: cargo build --offline --locked --example workspace_probe, then target/debug/examples/workspace_probe.exe output/unique-sidebar-threshold 900 threshold. Seven synthetic sessions and an isolated fixture PTY compare session geometry across consecutive frames at normal size, after zoom, and after resizing. It writes three PNGs and a stability_checks count; oscillating geometry fails the probe. The existing many mode covers long-list scrollbar screenshots and does not replace threshold checks.

The preview.3 island_move_probe also checks native movement enter/exit notifications, multi-frame position retention and oversized-client recovery. Notifications and programmatic monitor transitions run separately and do not simulate the system mouse modal loop; physical_mouse_drag is false in the result JSON, and physical cross-monitor dragging requires separate acceptance.

The preview.4 cross-monitor probe uses the same commands and moves its own main and floating windows while native movement state spans DPI changes, saving main-*.png/move-*.png and dpi_trace. Check suggested/actual rectangle error, nested DPI depth, deferred mid-move size repair and stable dimensions on repeated crossings. physical_mouse_drag remains false; physical mouse-modal dragging requires separate acceptance. Local winit build sources/embedded assets are included in package source identity and its license is collected in the dependency inventory.

Public README captures (Windows only; PowerShell / Git Bash):

```powershell
cargo build --offline --locked --release --example readme_capture --example island_probe
target/release/examples/readme_capture.exe output/<unique-workspace-zh> zh
target/release/examples/readme_capture.exe output/<unique-workspace-en> en
target/release/examples/readme_capture.exe output/<unique-remote-zh> zh remote
target/release/examples/readme_capture.exe output/<unique-remote-en> en remote
target/release/examples/readme_capture.exe output/<unique-tabs-zh> zh tabs
target/release/examples/readme_capture.exe output/<unique-tabs-en> en tabs
target/release/examples/readme_capture.exe output/<unique-history-zh> zh history
target/release/examples/readme_capture.exe output/<unique-history-en> en history
target/release/examples/readme_capture.exe output/<unique-diff-zh> zh diff
target/release/examples/readme_capture.exe output/<unique-diff-en> en diff
target/release/examples/readme_capture.exe output/<unique-files-zh> zh files
target/release/examples/readme_capture.exe output/<unique-files-en> en files
target/release/examples/island_probe.exe output/<unique-floating>
```

Use a fresh directory each time. `readme_capture <output> [zh|en] [history|diff|files]` defaults to Changes; the third argument selects History, a read-only diff or the project file tree. History injects a click only into its own egui context to expand a fixture commit; diff uses fixed source lines and production syntax preparation. All four modes produce workspace.png. Production sidebar, font, header, shared Files/Git panel and terminal components use only fixed text, example paths and synthetic Git/task metadata, without querying user repositories. `island_probe` produces Chinese/English floating-bar and Settings captures. Neither launches Agents/models or reads user profiles; only owned windows and PTYs are managed. Verify exit codes, result.json, owned PTY cleanup, actual PNGs and privacy, then copy both workspace.png files, the history/diff-mode workspace.png files and island-zh.png/island-en.png unchanged to their workspace, git-history, git-diff, project-files and floating bilingual names in assets/readme. Update version, source, dimensions and SHA-256 in SOURCE.json. Display fixtures do not replace actual Git or Agent acceptance.

Native Codex lifecycle/overview and mode badges (Windows only): build `cargo build --offline --locked --release --bins --example agents_status_probe`. From an existing trusted directory, run `target/release/examples/agents_status_probe.exe codex output/<unique-agents-probe>`; only Left/overview and Esc/return are sent, producing three PNGs and finite-state JSON. No prompts, project/hook trust acceptance or shared-server stop. `target/release/examples/agents_status_probe.exe badges output/<unique-badge-probe>` uses fixed PowerShell text to capture adjacent triangles/pause/emoji at 100%/146%/200%. Check JSON, exit code and actual images; startup/navigation is not a model turn. Existing POSIX native restrictions apply; no new project action is added.

Sidebar drag and unread-failure captures (Windows only; PowerShell/Git Bash): build with `cargo build --offline --locked --release --example sidebar_drag_probe`, then run `target/release/examples/sidebar_drag_probe.exe output/<unique-sidebar-drag-probe>`. Production sidebar/floating components, the standard B icon and a fixed sample directory produce eight native PNGs plus result.json for expanded/collapsed unread, read, dragged-card and committed-order states. Synthetic input goes only to the probe's own egui instance; it starts no PTY, Agent or model, reads no user configuration and injects no system mouse input. Check the process exit code, grab point, destination gap and cleared red badge; capture completion does not replace visual review.

Qoder CN startup/synthetic status captures (Windows only, PowerShell/Git Bash): build with `cargo build --offline --locked --release --bins --example qoder_cn_probe`. Run `target/release/examples/qoder_cn_probe.exe output/<unique-qoder-fixture> fixture` for seven synthetic state captures. Omitting fixture only starts the installed Qoder CN and captures it, without prompts or trust approval. Default mode uses the current directory; run in an already trusted one. result.json records synthetic, hook_connected, event names and absence of model prompts separately. Check the exit code and actual images.

package also copies icon provenance and available original license texts into the ZIP's agent-icons/ and includes bilingual THIRD_PARTY_NOTICES. Brand assets have separate source declarations rather than a blanket Lobe MIT declaration. Windows/POSIX entry points and arguments are unchanged.

0.4.7 adds native startup checks for installed CLIs: build `cargo build --offline --locked --release --bins --example shell_switch_probe`, then run `target/release/examples/shell_switch_probe.exe output/<unique-cli-probe> kimi` (the last argument also accepts `zcode`, `traecli` or `agy`). Only the launch command, an empty-terminal focus click and Esc/Ctrl+C are sent; no prompt or trust approval. Inspect three captures for the avatar, awaiting-events status and return to shell, recording the actual distribution. README avatars are generated with `cargo build --offline --locked --release --example agent_icons_capture` and `target/release/examples/agent_icons_capture.exe output/<unique-agent-icons>`. They reuse the production avatar painter and B application icon, with no PTY, Agent or model. Inspect all seven PNGs, copy them unchanged into assets/readme, and update SOURCE.json. These native modes support Windows only; no project action or argument is added.

0.4.8 preview README captures: after building Release `readme_capture`, run `target/release/examples/readme_capture.exe output/readme-zh` and `target/release/examples/readme_capture.exe output/readme-en en` with fresh directories. English mode changes controls, names and synthetic terminal content. `island_probe` generates Chinese/English floating bars with six Agents in one run. Check exit codes, result.json and all four actual PNGs before copying them unchanged into assets/readme and updating SOURCE.json. These are not model acceptance tests.

Native floating-hint check (Windows): build `cargo build --offline --locked --release --example island_hint_probe`, then run `target/release/examples/island_hint_probe.exe output/<unique-hint-probe>`. It sends synthetic hover input only to its own egui window. At 100%/142%/200% zoom it checks full Chinese/English hints beyond the capsule, long-title wrapping, ownership, no activation, mouse passthrough and hiding on leave. Native hint PNGs, a hook Working-state capture and JSON are generated without Agents/models or user-window operations. The probe moves across individual companions, animated groups and the default CMD and PowerShell icons. It compares the text and background of each session hint against pixels on the Windows desktop. From pointer entry it times the first painted member list, the switch to the other group, and the switch back. It samples the second member’s actual color and the native window position, records the timings in JSON, then captures each popup for visual inspection. Pure placement tests also cover negative-coordinate monitors and work-area edges. Inspect images manually; synthetic hook states are not real model requests.

0.4.9: qoder_cn_probe fixture produces 11 status frames covering automatic approval, genuine questions, manual waits, tool-failure recovery and delayed notices. island_hint_probe captures the actual egui hint viewport and checks colored hearts/ZWJ emoji, ownership, no activation, passthrough and hiding on leave. Build `cargo build --offline --locked --release --example typography_probe`, then run `target/release/examples/typography_probe.exe output/<unique-typography-probe>` for a real PowerShell ConPTY fixed sample at 100%/103%/110%/150%/200%: Chinese/English, color emoji and a black wide-character cursor on gray input. No Agent/model or user profile is involved. terminal_interaction separately verifies ordinary/private cursor responses and background/cursor/inverted-glyph ordering. Review each native image; test counts alone cannot prove visual quality.

Qoder input check in an already trusted directory: `target/release/examples/qoder_cn_probe.exe output/<unique-qoder-input> input`. Only fixed unsent markers, 100%/103%/110% zoom and retyping after a single Ctrl+C; four native images and visibility records. Never sends Enter or confirms trust; this is not real task-completion acceptance.

Font comparison: `typography_probe output/<unique-font-check> compare` opens an interactive window for three Latin/CJK faces and zoom levels. It does not save choices or modify the user workspace. Automated capture accepts `hack`/`consolas`/`cascadia` as the second argument, optionally `yahei`/`dengxian` as the third (Microsoft YaHei UI by default), with six scale captures. Candidate system fonts must already be installed; fallback glyphs must not be reported as the selected font. The production App still uses appearance.rs defaults and 0.4.8 native parameters.

0.4.9-preview.3 embeds four static Cascadia Mono faces by default and uses system Microsoft YaHei UI for CJK; preview.1 GDI classic fitting remains reverted. package checks all asset bytes/hashes against assets/fonts/SOURCE.json and copies the original Cascadia OFL/provenance. verify-package retains old-archive compatibility and requires provenance/license files when new fonts metadata is declared. Windows/POSIX entry points and arguments are unchanged.

Qoder sizing diagnostics: after building qoder_cn_probe, run `target/release/examples/qoder_cn_probe.exe output/<unique-qoder-trace> trace <isolated-directory>`. Start the CLI once, programmatically resize through four window sizes at 103%, and record at most 128 geometry samples plus four screenshots. No prompt or trust approval is sent. Trust/authentication pages are distinct from real model tasks.

Windows transient-render check: build with `cargo build --offline --locked --release --example render_update_probe`, then run `target/release/examples/render_update_probe.exe output/<unique-render-update> 1.03 48`. Optional arguments select zoom (0.5–2.5) and 8–512 screenshot comparisons. This probe checks a fixed table in one window; island_hint_probe separately checks the multiple-window hover path. Two local PowerShell fixtures supply a fixed file table and a changing-size glyph region; no Agent/model or user profile is used. Compare fixed-region pixels and visible-grid hashes, saving baseline/stage/first-failure images and JSON; timeout or any pixel/grid difference fails. Root size follows the chosen zoom, so large scales may exceed the display; captures come from its own GPU framebuffer. Production gains no polling or idle repaint.

## Windows installer (0.4.10 preview)

```powershell
.\scripts\windows\project.ps1 installer -AllowDirty
.\scripts\windows\project.ps1 installer -Path output/packages/<package>.zip -Acceptance -AcceptanceId <unique-id> -AllowDirty
.\scripts\windows\project.ps1 verify-installer -Path output/installers/<build>/<setup>.json
.\scripts\windows\project.ps1 installer-smoke -Path output/installers/<new>/<setup>.json -Previous output/installers/<old>/<setup>.json
```

POSIX provides matching actions/arguments. `verify-installer` is portable and read-only; other installer actions require Windows/Git Bash. Without `-Path`, `installer` builds the existing ZIP first. Stable builds reject dirty source/payloads; local previews use explicit `-AllowDirty`. `-Acceptance` uses an isolated identity; pair two versions with the same `-AcceptanceId` (6–64 lowercase letters, digits or hyphens). Native acceptance refuses production installers and owns only its test files/registry while checking fresh install, upgrade, busy-file rejection and uninstall. Unrelated files and session data are retained.

Builds require the pinned official NSIS 3.13 ZIP. Obtain `nsis-3.13.zip` from the [official NSIS download](https://nsis.sourceforge.io/Download), extract it completely under ignored `.tools/nsis/` (compiler: `.tools/nsis/nsis-3.13/makensis.exe`), or point `AI_TERMINAL_NSIS` at the compiler from that same tree. Verify the archive and complete file-tree SHA-256 recorded in `scripts/installer/TOOLCHAIN.json`. Builds do not download/install tools or execute user NSIS configuration. Original licenses remain in `scripts/installer/NSIS-LICENSE.txt`; TOOLCHAIN.json records the source-code URL. End users do not need the compiler.

Outputs are an EXE, `.sha256` and `.json`. Digest verification does not establish signing or successful installation. Records identify the ZIP, installer scripts, compiler and preview state without personal paths. See [installation and font selection](../docs/installation.en.md).

Native font captures: use the production default JetBrains Mono when no font is specified. Build `typography_probe`, then use `cascadia`, `hack`, `consolas`, `courier_new` or `jetbrains_mono` as its second argument to capture 100%/103%/110%/114%/150%/200%. The sample compares circled numbers in compact runs and beside spaces. A fourth argument `settings-zh`/`settings-en` (third argument `default`) captures the real settings controls. Missing fonts fail explicitly rather than presenting a fallback as the requested family. Inspect the actual screenshots; fixtures contain only fixed local text.

Session-color captures: build `cargo build --offline --locked --release --example session_color_probe`, then run `target/release/examples/session_color_probe.exe output/<unique-session-colors>`. Capture production palette/sidebar selected, hovered, No color and collapsed states at 100%/103%/200%. Fixed sessions and synthetic pointers only; no user-window operations or Agent launches. Check JSON, PNG and exit status.

## Native Git panel acceptance

```powershell
cargo build --offline --locked --release --example git_probe
target/release/examples/git_probe.exe output/<unique-git-probe>
```

Run on Windows with Git for Windows installed; Git Bash can use the same commands. Native builds on macOS/Linux are unsupported. The probe creates an isolated fixture repository, uses production Git components and its own real PowerShell PTY, and writes twelve Chinese/English changes/history/collapsed screenshots with actual file-expansion clicks and Chinese/English hover cards at 100%/103%/114%/200%, including JetBrains Mono and Hack font inheritance plus result.json, checking totals and PTY PID. Synthetic pointer events target only its own egui context, without injecting system input or changing the clipboard; git_panel verifies full-ID copy output commands. Check normal exit and actual images; no model calls or user terminals/repositories are involved.

Git preview.2 keeps the git_probe commands above. Its commit fixture includes Markdown, JSON, configuration, PowerShell and media files; inspect file-type symbols, alignment with commit text and inline reading status. git_panel, git_repository and watch-module regressions cover layout and refresh gating.

Native terminal-history captures (Windows only; PowerShell/Git Bash): build `cargo build --offline --locked --release --example history_probe`, then run `target/release/examples/history_probe.exe output/<unique-history-probe>`. Fixed no-profile PowerShell output and probe-local egui drags generate nine oldest/middle/latest PNGs at 100%/103%/200%, checking offsets and the same PTY. No user windows, Agents or models are used. git_probe expands to 16 images, adding committed-file clicks and Chinese/English diffs at multiple scales. Check normal exit, owned PTY cleanup and actual images visually. Unified Windows/POSIX entry points and parameters are unchanged; native macOS/Linux actions remain explicitly unsupported.

git_probe keeps its existing command and now produces 20 images, adding Chinese/English settings.json and history.md file views at multiple scales. Verify that raw @@/mode rows are absent, syntax colors are distinct and indent guides are visible. Grammars come from the locked Syntect crate; builds need cached dependencies, while runtime uses no network or project syntax scripts. Unified Windows/POSIX entry points and parameters are unchanged.

git_probe now includes UTF-8-BOM JSON with normal Chinese. Its command and 20-capture count remain unchanged; check correct text and the active-file gray background/thin marker after the pointer leaves. Record invalid encoding separately from already-corrupted historical source; guessed substitutions are not source restoration.

For 0.7.0-preview.5, git_probe uses the same command and produces 22 images. Markdown table color emoji and text variants use the production file view at 100%/103%/114%/200% with JetBrains Mono/Hack. It uses only its isolated repository and owned PTY; verify normal exit and process reaping after captures.

For 0.7.0-preview.6, the same git_probe command produces 26 images, adding Changes file clicks and read-only additions/modifications/binary views. Check Untracked labels, the active-file marker, fonts and multiple scales. Commands and entry-point arguments are unchanged.

Native independent-scale checks: build with `cargo build --offline --locked --release --bins --example floating_scale_probe --example island_probe --example island_hint_probe`, then run `target/release/examples/floating_scale_probe.exe output/<unique-independent-scale>`. It generates 18 main/bar/hint images at six scale pairs, checking native dimensions, hint size, scaled-avatar activation and a non-repository header. Only synthetic metadata/own egui input is used, with no PTY, model or system input injection. island_probe times the first root UI frame with the selected session after a click during a portrait reaction. It also checks minimized restore and close/reopen. The probe applies native hide, minimize, topmost removal, off-screen positioning, one-pixel clipping, cancelled drag and simulated display and resume notifications (without changing system power state) to its own floating HWND, checks recovery of visibility and position on the same handle, and saves island-recovered.png, per-case timings, diagnostics/floating.log and the floating_window report snapshot. island_hint_probe checks long hints. Entry points/arguments are unchanged and native actions remain Windows-only.

Native syntax verification (Windows only): build `cargo build --offline --locked --release --example git_syntax_probe`, then run `target/release/examples/git_syntax_probe.exe output/<unique-syntax-probe>` for 32 images covering 16 fixtures and two scales through the production read-only viewer. No scripts or models run. When maintaining syntax dependencies, `cargo run --offline --locked --example git_syntax_probe -- --export-notices assets/syntaxes/LICENSES.json` exports upstream notices for the pinned grammars and Catppuccin theme without a GUI; then update SOURCE.json version, Cargo checksum and file hash. Packages also record SHA-256 for Qoder Dark and its original extension manifest and include the corresponding MIT notice. Windows/POSIX package and verify-package actions include and verify these records.

Native form verification (Windows): build `cargo build --offline --locked --release --example settings_probe --example floating_scale_probe`, then run `target/release/examples/settings_probe.exe output/<unique-forms>` and `target/release/examples/floating_scale_probe.exe output/<unique-pixels>`. The former captures 14 images in Chinese and English covering wide and narrow windows, black and white toggle switches, the Git diff setting and confirmations; the latter captures 18 independent-scale images and root-window same-size reference avatar coordinates for pixel comparison. No user tasks, real workspace edits or model calls; existing Windows/POSIX action parameters are unchanged.

Native Windows settings entry: `ai-terminal.exe --settings`, optionally with `--data-dir <directory>` for an isolated preview. Existing Windows/POSIX project actions and parameters are unchanged; non-Windows POSIX hosts still explicitly reject native GUI actions.

After building the file probe, run `target/release/examples/project_files_probe.exe output/<unique-html> html`. Inspect screenshots 31–34 for the stopped static page, English file menu at 133%, source and the browser tooltip. Use `interactive` in another fresh directory to check the source tooltip in screenshot 35. Both hints should be above the toolbar. The probe checks WebView2 visibility separately because the parent screenshot excludes native child windows. Use `cargo test --locked --offline --lib webview -- --ignored --test-threads=1` for navigation, local assets and automatic cross-origin loading on loopback.

To check PDFs and dense JSON on Windows, build the file probe below and run `target/release/examples/project_files_probe.exe output/<unique-pdf> pdf`. Inspect screenshots 28 through 30 for the first PDF page, the landscape second page at 133% UI scale, and colors on dense strings and closing brackets.

Run `target/release/examples/project_files_probe.exe output/<unique-json> json` on Windows. Inspect screenshot 36 for the formatted preview and fold arrows, then screenshot 37 for wrapped source with a single line number at 125% UI scale. An optional final argument selects a local compact JSON sample. The probe copies it into its isolated project.

Native project-file checks (Windows): build with `cargo build --offline --locked --release --bins --example project_files_probe`, then run `target/release/examples/project_files_probe.exe output/<unique-project-files>`. Production tree, shared panel and document components and owned fixtures generate bilingual/scaled captures, including errors, transparent PNG, JPEG, SVG, Markdown tables/code/illustrations, a large-text next page, and file search. One real no-profile PowerShell PTY retains identity while viewing; the probe Job reaps only owned processes. No user configuration, fixture code or model is executed. Existing Windows/POSIX actions and arguments are unchanged; non-Windows native actions still fail explicitly. Append `copy` to capture Markdown copy feedback and verify the copied text inside the probe while preserving the system clipboard. Append `search` to run only the file search case. It activates the toolbar button by keyboard, then types a query and captures the results. Append `comments` to capture Python and TypeScript comments and documentation, at 133% zoom, then scroll Markdown source to capture wrapped text, the folding gutter, and pinned headings with their original line numbers. Append `edit` to capture syntax colors, the caret line highlight and open tabs in an isolated JSON fixture at 133% zoom, followed by a folded code block and the save confirmation for closing a modified tab. Append `exit` to capture the confirmation for quitting with an unsaved file. Use project_files_probe with tabs following the output path to capture the centered archive message, open file tabs, and search results. The 114% tabs capture hovers over Collapse all. The ignored measures_file_search_latency test in project_files compares initial and subsequent query times in an isolated 6,400-file project.

The 0.9.0 README `files` mode creates fixed sample files only inside its owned output directory and reuses the production file tree and read-only document components. The public header uses a fixed example path, without reading user projects. Inspect both project-files native PNGs for the open-file marker, folder icons, syntax colors, indentation and emoji before copying unchanged and recording hashes.

0.9.1-preview.3 adds the original Seti file-icon font MIT license as `Seti-LICENSE.txt`. font_notices verifies every declared font-source hash and includes this license in manifest fonts.licenses; ZIP verification requires it. Windows/POSIX actions and arguments are unchanged.

Native file-icon check (Windows): build `cargo build --offline --locked --release --example file_icons_probe`, then run `target/release/examples/file_icons_probe.exe output/<unique-file-icons>`. Production Seti mappings/font generate three 36-type matrices with JetBrains Mono/Hack/Cascadia Mono at 100%/133%/200%. Inspect Python/HTML shapes, colors, alignment and zoom clarity. Fixed names only: no PTY, Agent, model or user configuration. Verify clean exit, result.json and native PNGs. readme_capture files/history additionally verifies shared production tree/Git-row mappings.

The current version uses the same icon probe command to inspect Qoder IDE's built-in AIcoding Seti glyphs and palette. Packaging verifies the source font, runtime font, theme and language associations. ZIPs retain `FILE-ICONS-SOURCE.json`, `Seti-VSCode-LICENSE.txt`, `Qoder-Seti-ThirdPartyNotices.txt` and the original MIT-declared extension manifest `Qoder-Seti-extension.json`.

In 0.9.1-preview.4, the same file_icons_probe command captures Tabler outline matrices; readme_capture files/history/diff checks left-aligned titles, cross-view consistency and Git→project→status→zoom order. SVGs, original MIT license and provenance are verified through assets/file-icons/SOURCE.json. ZIPs include FILE-ICONS-SOURCE.json and Tabler-Icons-LICENSE.txt. Windows/POSIX actions and arguments are unchanged.

Floating background transparency: run `cargo build --offline --locked --release --example floating_opacity_probe`, then `target/release/examples/floating_opacity_probe.exe output/<unique-opacity-check>`. It emits twelve native PNGs of Chinese/English settings, 100%/50%/20% opacity, and desktop composition. result.json checks background alpha, actual desktop RGB over a white reference, avatar colors, composition-reset recovery, stable HWND/position/size, and synthetic clicks at maximum transparency. Only owned windows are created; no PTY/Agent or system input is used.

0.10.0-preview.3 keeps the floating_opacity_probe command and 12 captures, adding a gray backdrop, per-pixel corner composition and a 16-pixel exterior check for system borders/shadows at 136%. readme_capture files uses an owned Git fixture to show muted ignored files/folders; this is separate from user-repository acceptance.

0.10.0-preview.5 keeps the settings_probe command and generates 14 native PNGs, including bilingual confirmations and quit dialogs at 133%/150%. It draws fixtures without ending real sessions.

Native session-group acceptance: build with `cargo build --offline --locked --release --example session_groups_probe`, then run `target/release/examples/session_groups_probe.exe output/<unique-session-groups>`. Using owned metadata and synthetic egui input only, it checks wide/narrow/collapsed sidebar badges, neutral first-member dividers, representative avatars/counts, cross-window hover, member activation, non-activating/interactive window styles and closing on leave at 100%/142%/200%, emitting twelve native PNGs and result.json. It injects no system input and starts no Agent/model. App regressions separately verify real ConPTY identity and per-member unread state. The probe is Windows-only; native POSIX actions fail explicitly.

Use the same probe with `readme-groups` to capture bilingual group menus at 100% for the README. To verify the avatar picker, append `avatars` after the output directory. The same probe captures six localized and scaled picker screenshots and checks that choosing a portrait emits a session action. Use `avatar-reactions` to capture all six companions' expressions and head movements at 24 frames per second.

Native group-menu acceptance: build with `cargo build --offline --locked --release --example session_group_menu_probe`, then run `target/release/examples/session_group_menu_probe.exe output/<unique-group-menus>`. It captures six Chinese/English PNGs of the production sidebar context menu at 100%/133%/200%, checking single-line parent/submenu commands, consistent width and truncated long group names. It uses owned fixtures and synthetic egui input only, with no PTY/Agent or system input injection; Windows-only.

Badge/outline checks use the same session_groups_probe command, emitting twelve images with two teams, neutral first-member dividers, 190-point/collapsed sidebars and outline on/off. Native pixel comparisons allow changes only at the edges and verify stable HWND/position/size. floating_opacity_probe disables the outline to independently verify opacity, corners and desktop composition.

0.11.0-preview.4 keeps the group/menu probe commands, showing white badges with black names and no lead marker. floating_opacity_probe emits fifteen images, adding 100% background transparency and avatar activation at that setting; it still checks owned native windows, desktop composition, corners and opaque avatars without model calls or system input injection.

0.11.0 group captures: `target/release/examples/session_groups_probe.exe output/<unique-groups-zh>` uses Chinese fixtures; append `en` for fully English fixtures. Each run still performs all twelve captures and interaction checks. README uses the first group’s case-0-members.png without modifying its PNG bytes. All readme_capture modes use the same fixed product team to show sidebar badges, without reading user groups.

Native Git scale checks (Windows): build with `cargo build --offline --locked --release --bins --example git_count_probe`, then run `target/release/examples/git_count_probe.exe output/<unique-git-counts>`. Four production-component captures cover 15 MB aggregate untracked text, 10,001 new files and exclusive-lock/release states. Untracked bodies contribute neither line totals nor lock-related omissions. One owned PowerShell PTY retains identity without model calls or user-project changes. Offline tests cover tracked net diffs, unborn index totals and virtualized lists; the native example is Windows-only.

0.12.0 README captures: readme_capture accepts files/history/diff/markdown/image as its fourth argument, an isolated output directory as the second and zh/en as the third. Markdown/image modes create only fixed bilingual documents and a transparent PNG in owned directories, render production read-only components and display fixed example paths. No user-project reads or model calls. Public PNG bytes remain unmodified, with per-file version, language, dimensions and hash in assets/readme/SOURCE.json.

Qoder international startup: build `cargo build --offline --locked --release --bins --example qoder_cn_probe`, then run `target/release/examples/qoder_cn_probe.exe output/<unique-qoder> qoder <isolated-directory>`. Starts installed qodercli without a prompt, login or trust approval; checks the reused avatar and records actual hook connectivity separately. `tests/qoder.rs`, App reducer tests and PowerShell/CMD/Git Bash fixture tests cover identity, resume, advisory hooks and explicit settings.

Native media: build `cargo build --offline --locked --release --example media_probe`. In a unique output directory generate a six-second WAV and four-second H.264 MP4 with a local fixture generator (for example an existing ffmpeg), named `音频 😀.wav` and `视频 #1.mp4`; run `target/release/examples/media_probe.exe output/<unique-media>`. Uses the real production player, muted, to check initial pause, playback progression, pause, seek, end-of-file, release and unsupported input. Inspect result.json and three native PNGs. Generated fixtures only; no user media, network, Agent or model requests. `tests/media_playback.rs` additionally checks large-file dispatch without body reads and escaped local paths.


## Management CLI and Skill

In a managed session, run `ai-terminal-cli im current --json`. For an explicitly requested file, use `ai-terminal-cli im send-file "reports/sample.txt" --turn TURN_ID --json` only if `can_send_file=true`, with the returned `turn_id`. Check `sent` or use `im delivery DELIVERY_ID`. Legacy `im attachment` only formats links.

build/release produce ai-terminal.exe, ai-terminal-hook.exe and the console ai-terminal-cli.exe. See [CLI documentation](../docs/cli.en.md); no user/system PATH configuration is written.

```powershell
.\scripts\windows\project.ps1 skill-package
.\scripts\windows\project.ps1 verify-skills -Path output/skills/<archive>.zip
cargo build --offline --locked --release --bins --example cli_probe
target/release/examples/cli_probe.exe output/<fresh-directory>
```

Matching POSIX skill-package/verify-skills actions are portable; the native CLI/GUI still require Windows. cli_probe stages only its own binaries and calls the production App through real CLI subprocesses. It covers remote target listing, a rejected offline binding, attachment marker formatting, team preview/commit, duplicate receipts, revision conflicts, minimized updates, Agent shim startup/caller identity, running-close protection and owned-process cleanup, producing three native PNGs and result.json. The Agent is a local stand-in: no model request, user profile or system input. Full Windows ZIPs include the CLI, public Skill and bilingual usage documentation, while verification remains compatible with older archives. Extended checks cover native settings/floating transparency, file pagination/Markdown/images, synthetic muted WAV playback, Git queries, block staging, unstaging, restoration and stale revision rejection, explicit fixture input, stop and restart.

0.15.0 cli_probe checks also verify exact resume arguments/conversation IDs, independent Files/Git panels across sessions and preserved PTY identity, adding session-back-git.png and session-leader-files.png. A second native launch against the same data directory checks restoration of a minimized window and preservation of instance and PTY identity. Standalone Skills carry independent version.json metadata and schema 2 manifests, recording minimum CLI and build-time software versions separately. Previously published Skill archives remain verifiable.

The cli_probe Agent stand-in also sends explicit working → blocked/question events to check waiting and the yellow screenshot indicator; this is not acceptance of a real Codex model question.

The async-question phase adds async-question-unread.png: an explicit background OSC9 Question sets an independent unread flag while activity stays working. Viewing clears the notice without stopping work, followed by a blocking-wait check. Codex's user-selected OSC9 backend is a separate integration prerequisite.

The media_probe also verifies real control clicks, mute restoration and replay after EOF, producing four wide/narrow audio/video layout captures and an unsupported-file capture. Synthetic input targets only its own egui window and playback stays silent. project_ui checks centering/zoom using the actual image texture.

Native Markdown verification: build `cargo build --offline --locked --release --bins --example markdown_probe`, then run `target/release/examples/markdown_probe.exe output/<unique-markdown>`. Only public repository READMEs and PNG assets are copied into an isolated directory. The first nine images cover centered headers, 96-point branding, 32-point table icons, both languages, two/five-column tables, a narrow window and 133% scaling, plus equal-width short/long code blocks, block spacing, right-aligned copy buttons and color emoji in the CLI guide. Check result.json, normal exit and actual PNGs. project_media/project_ui regressions cover embedded HTML, path boundaries, unchanged source, heading anchors, image sizes and table wrapping. No PTY, Agent, model or user configuration is involved. Captures 10–12 compare preview, source, and a narrow 133% viewport with one synthetic Markdown document containing prose, quotes, headings, links, tables, and inline/display formulas. Captures 13 and 14 show the Chinese and English README headers at 133% in a narrow window. Check centered lines, equal margins and the three linked badges against the actual HTTPS responses. Capture 15 checks a GitHub Actions badge, two other Shields images and clickable fallback text. On an offline run, verify the fallback and record that live loading is unverified.

The additional settings-context.md capture prepares every resource in the full README before focusing on the Settings section, asserting that settings.png loads. Regressions cover shared URIs for repeated HTML images, the remaining image budget, and all seven icon references plus the later settings screenshot in both READMEs.

Terminal resize background acceptance (Windows): terminal_resize_probe uses production fonts, a real ConPTY and its own no-profile PowerShell fixture. It prints a full-row background and an inline highlight once, then only changes window width and 97%/114%/125% zoom, producing five native PNGs. Inspect each for the old background reaching the new grid's last column while inline highlights stay local; check result.json, normal exit and owned-PTY cleanup. It reads no user sessions and starts no Agent/model; no refresh keys are sent during resizing. terminal_interaction also covers growing/shrinking, CJK and joined emoji, text/cursor/PID preservation, explicit erasure/repaint, alternate screens, long-line soft reflow and hard code line breaks.

```powershell
cargo build --offline --locked --release --bins --example terminal_resize_probe
target/release/examples/terminal_resize_probe.exe output/<unique-terminal-resize>
```

Native Qoder scroll/cancel acceptance: qoder_cn_probe scroll (CN) and qoder-scroll (international) first create 180 fixed long history lines, then start the installed public CLI with unsubmitted input. Four PNGs and result.json cover 146% zoom, wheel scrolling up and back to the bottom, typing after Ctrl+C and cursor-report leakage. Use an already trusted directory; do not approve trust, send Enter/model prompts, modify user configuration or operate existing CLIs. CLI-owned startup behavior and synthetic history are separate evidence. protocol_reply_tests::cursor_replies_do_not_wait_for_the_state_event_forwarder checks standard/private queries without waiting for ordinary event forwarding. The terminal_interaction burst-output regression reaches the final marker in visible and hidden terminals, preserving PID and bottom content through resizing; the old readiness path must fail.

```powershell
cargo build --offline --locked --release --bins --example qoder_cn_probe
target/release/examples/qoder_cn_probe.exe output/<unique-cn-scroll> scroll <trusted-directory>
target/release/examples/qoder_cn_probe.exe output/<unique-qoder-scroll> qoder-scroll <trusted-directory>
```

Native burst-output/bottom acceptance: terminal_output_probe uses its own no-profile PowerShell to emit 2,048 long lines, exceeding the parse budget and exercising the history bound. After one fixture trigger it sends no keys. Five PNGs check 100%/146%/97%, actual wheel gestures up and back to the bottom, final-composer pixels, cursor/clip bounds and the original PTY. Local fixtures only; no Agent/model or user data.

```powershell
cargo build --offline --locked --release --bins --example terminal_output_probe
target/release/examples/terminal_output_probe.exe output/<unique-terminal-output>
```

Native pasted-image preview verification (Windows): run cargo build --offline --locked --release --bins --example pasted_images_probe, then target/release/examples/pasted_images_probe.exe output/<unique-pasted-images>. Append many to expand the default 14 fixtures to 96, or qodercn-yolo to check three fixtures in the YOLO composer with its asterisk prompt. Use detail for 1920×1080 detail fixtures. The probe checks that Esc closes the enlarged preview. Uses synthetic PNG files, the production background file decoder, simulated native markers in its own PowerShell ConPTY and probe-local egui clicks only; captures disabled, enabled, enlarged and settings screenshots. Check result.json, exit code and PTY cleanup. Does not read or alter the clipboard or start an Agent/model.

### Safe exit and long-running reliability check (Windows)

Build with `cargo build --offline --locked --release --bins --example reliability_probe`, then run `target/release/examples/reliability_probe.exe output/reliability-short 90 12`. Use a fresh directory and arguments `28800 12` for an eight-hour run (20–86400 seconds, 4–20 sessions). Alternate output bursts, switching, quiet periods, minimization and restoration. Only fixed local CMD fixtures run: no user profiles, Agent, clipboard read or model request. Check search.png, diagnostics.png, samples.jsonl, result.json, exit code, unchanged PTY IDs and owned-process cleanup. Switch P95 measures probe-triggered activation to completion of the UI draw, not end-to-end physical click or CLI response. Samples every five seconds measure the manager only; treat the first minute as warm-up. A short run does not substitute for the soak. The floating bar is disabled; real multi-monitor and Agent login checks are separate.

GitHub Windows validation pins Rust 1.99.1 to match the release build. Cargo 1.100 changes the internal build paths used by the native regression setup. The workflow runs governance, fmt, Clippy, offline regressions and coverage. An optional manual workflow_dispatch verifies a local ZIP without uploading release assets, using model credentials, merging or publishing. Interactive visual, installed CLI and installer checks remain separate isolated Windows desktop acceptance.

Markdown math checks use the existing Release `markdown_probe` captures of emoji-and-math.md in rendered, source and narrow/zoomed views. `project_media` and `project_ui` regressions cover worker preparation, code exclusion, raw-source fallback and inline image placement. Package verifies all 20 locked-crate original TTF SHA-256 identities and bundles the assets/math-fonts record, OFL, font notice and RaTeX MIT; governance statically verifies the record and notice hashes. Old ZIPs remain verifiable.
