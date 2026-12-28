# Installation and font selection

[简体中文](installation.md) | English

## Installed builds

Choose `*-setup-*.exe` from the matching release assets and follow the wizard. It installs for the current user, defaulting to `%LOCALAPPDATA%/Programs/AI Terminal`, without administrator privileges. The Start menu contains launch/uninstall entries; the desktop shortcut is optional. Launch after setup is unchecked by default. The portable ZIP remains available; extract it completely before running.

Both formats share sessions/settings at `%LOCALAPPDATA%/ai-terminal`. Application files and data stay separate. Setup does not install Agent CLIs, edit their configuration or install system fonts. Busy files stop upgrade/uninstall and ask the user to close the corresponding program; tasks are never terminated automatically. Uninstall deletes listed application files and retains sessions, settings and unrelated user files. Nonempty unrecognized folders, the session-data root and directory links are rejected as installation targets.

Installed builds carry `.ai-terminal-installed` in their program directory and leave desktop-shortcut ownership to Setup; ZIP builds retain their original first-run behavior. Upgrades reuse the registered directory by default; an explicit `/D=` override takes priority. Installation records use only the current user's Windows uninstall registry. No background service is required.

Version 0.4.10 introduces installed builds alongside the portable ZIP. Public availability follows actual GitHub Release assets.

## Update in the app

AI Terminal checks the project's stable GitHub and Gitee releases concurrently in the background after startup and selects the newest available version. A green arrow appears in the terminal header when an update is available. Open it to see versions and release notes, then choose **Download update**. Keep using the terminal while the package downloads and verifies. The popup shows the percentage complete, downloaded and total sizes, average speed and estimated time remaining. Verification leaves live sessions untouched; only **Restart now** closes them, with the current open and working/waiting terminal counts shown before confirmation. **Later** dismisses the popup and retains the verified candidate for the current run. A session-save failure leaves terminals alive and prevents activation; retry after resolving the write problem. Ordinary Quit does not apply the pending update. Running terminal processes end after confirmed restart; Agents retain saved conversation history, but unsent input and active tasks may be interrupted.

The updater reads the version, release summary, and Windows x64 ZIP SHA-256 digest from a fixed-name release attachment. When both mirrors agree on filename, size, and hash for a version, it prefers Gitee and falls back to GitHub on download failure. A release discovered from one source can use that source, or try the same-version alternate if the other check failed. GitHub is authoritative when the same version has conflicting identities. The ZIP must match the expected SHA-256 and pass package manifest checks. The new version is staged under `updates` in the session data directory. The original launcher continues to open the app. Opening a shortcut for the same data directory again restores the running main window and preserves its terminals. The active version changes after the new window starts. If preparation is interrupted, open AI Terminal as usual. If active update files are damaged, the original launcher starts its bundled version.

## Terminal fonts

Choose Settings → Terminal font. Changes apply to all sessions immediately and persist without restarting terminals or Agents.

| Font | Source | Notes |
| --- | --- | --- |
| JetBrains Mono | Four original embedded styles | Default, v2.304, SIL OFL 1.1 |
| Cascadia Mono | Four original embedded styles | Matching 0.4.9 |
| Hack | Four original embedded styles | Matching 0.4.8 |
| Consolas | Installed Windows font | Disabled when unavailable |
| Courier New | Installed Windows font | Disabled when unavailable |

Chinese keeps system Microsoft YaHei UI and emoji keeps the system color font. This setting changes terminal text and, from 0.5.0, the terminal header and Git panel. Interface language and other controls remain unchanged. System fonts are not copied into application/installer files. New workspaces, older settings without a font field and unknown future font IDs use JetBrains Mono. Existing saved choices are preserved, and unavailable fonts from another PC safely fall back to the default. Known system files are checked once; no complete font scan or per-frame disk reads are used.

## Local build and acceptance

See the [script catalog](../scripts/README.en.md) for commands and pinned NSIS preparation. `installer` first builds and verifies a ZIP, or accepts an existing ZIP through `-Path`; dirty previews require explicit `-AllowDirty`. The installer also has an EXE digest, checksum file and JSON record identifying the ZIP source, installer scripts and compiler. `verify-installer` checks only the EXE digest; it does not execute Setup or claim signature verification.

`-Acceptance` uses separate registry/shortcut identities. `installer-smoke` accepts only these builds and tests fresh install, busy-file rejection, upgrade, installed six-PTY smoke, data-preserving uninstall and its own registry cleanup under unique `output/` paths containing Chinese and spaces. Build old/new packages with the same `-AcceptanceId` and pass `-Previous` for a real version transition. Failed artifacts remain available; failed screenshots or incomplete uninstalls do not count as passing evidence.
