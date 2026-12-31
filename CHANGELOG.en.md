# Changelog

[简体中文](CHANGELOG.md) | English

Record user-visible additions, improvements, fixes, and compatibility changes for each release; omit categories that do not apply. Review both languages together, use the same version entry in GitHub Releases, and ship both files in the ZIP. Historical summaries follow existing GitHub release notes and UTC publication dates; development versions without a separate release do not receive invented release dates.

## [0.44.0] - 2026-12-31

### Added

- Open local HTML in a web tab by pasting an absolute path or a `file:///` URL into the address bar. Files outside the project, paths with spaces and percent-encoded Chinese filenames are supported. Plain file URLs appear as readable Windows paths.
- The management CLI accepts local HTML in `web open` and `web navigate`. Check the result with `web show`. AI Terminal Skill 0.30.0 checks the manager's `web_local_html` capability.

### Fixed

- After switching windows, if an ordinary window covers the floating status bar while it is still marked always on top, AI Terminal checks the window order and attempts to restore the bar. Other topmost windows already above it keep their position. The floating bar log records the outcome.

### Usage notes

- WebView2 runs scripts in HTML pages, which can access the network. Open only trusted local files.

## [0.43.1] - 2026-12-30

### Fixed

- Long session names in Remote chat now leave room for the refresh button, keeping the title bar aligned with the dialog. On narrow windows, a failed-reply warning can move below the reconnection status.
- Runtime diagnostics wraps long labels in narrow windows and leaves more room for session counts beside the meters.

## [0.43.0] - 2026-12-30

### Added

- Animated GIF, WebP and APNG files play automatically in image tabs. Use `file show` to check playback, frame and iteration.
- Select the globe in the session toolbar to open a website or local development server. Ctrl+click an HTTP(S) link in a terminal to open it in the same session.
- Navigate back and forward, reload and zoom each page independently. Switching tabs or sessions preserves pages and history. The × in the address bar clears only the input.
- The CLI and AI Terminal Skill 0.29.0 support `web` commands to manage tabs, navigate, zoom and check loading status.

### Upgrade notes

- Web tabs use the system WebView2 Runtime. Pages do not reopen after closing a tab or restarting the app. Downloads and permission requests such as camera access are currently disabled.

### Fixed

- Clicking the address bar after interacting with a page restores keyboard focus. Hovering leaves focus on the page.
- Returning from a web page or another tab keeps the editor’s word wrap setting while the file reloads.

## [0.42.0] - 2026-12-30

### Added

- When a project folder is unavailable, retry the original path, use the default folder or choose a new location without deleting the session. The management CLI adds `session recover`. AI Terminal Skill 0.28.0 is included.

### Improved

- Common buttons and context menus share spacing, corner radii and hover feedback. Session, file and Git lists distinguish hovered rows from selected ones. A blue marker identifies the current file in the tree, search results, breadcrumb picker and Git panel.
- Settings switches stay beside their labels when space permits. Dialog buttons fit their text and stack as a group on narrow screens. Save, Cancel and actions such as Close session use distinct colors.
- Historical Git diffs keep the path bar clear and show both short commit IDs on tab hover. `ai-terminal-cli git diff` also reports the full base commit ID.
- Folder icons in the file tree and search results now match the white PowerShell icon. Clear a file or session search and keep typing. Hovering a session shows its full details only when text is cut off.

### Fixed

- The Git panel no longer shows OS error 267 when a project folder is missing.
- Dialogs use the available height again when the main window grows, so settings do not stay confined to a small scroll area.

## [0.41.0] - 2026-12-29

### Added

- JSON opens in a foldable formatted preview. Alt+Z toggles text wrapping. The management CLI can read formatted JSON, control folds and set wrapping.

### Changed

- Supported local HTML files now open in interactive preview. Scripts run immediately and can load online resources. Only open trusted pages. The former network switch and CLI option have been removed. Use `file show` to check the preview state.

### Fixed

- Keep the reading position through wrapping, zoom and tab switches. Keep the caret visible and preserve selections, tabs and line endings when copying.
- HTML tabs remember manual stops. Returning to an unchanged page from another application keeps its state. The CLI supports `file stop-preview`.
- Generate JSON fold lists by page and keep read results out of receipts. Git commands report rejected requests.
- Retain IM connections if saving on exit fails. Avoid confirming private messages when the enterprise inbox is full. Preserve the previous complete preview build on copy failure.
- Toolbar hints appear above the HTML preview so the page cannot cover them. The source and preview icons now match the size of adjacent controls.

### Upgrade notes

- **Open only trusted HTML files.** The previous offline setting no longer applies. Remove `--html-network-access` from automation scripts. Use `ai-terminal-cli file stop-preview` to stop the current page. The bundled Skill is now at 0.26.0.
- Back up your data directory before upgrading. The default is `%LOCALAPPDATA%/ai-terminal`. To restore the old network controls, exit the app and use 0.40.1 with your backup.

## [0.40.1] - 2026-12-29

### Changed

- Tables in Markdown previews now have thin grid lines, bold headers and alternating row colors. Inline code in cells has a rounded gray background. Narrow windows leave more room for short commands so they are less likely to break across lines.
- Scrolling through long Markdown tables reuses parsed cells and layout measurements and skips offscreen rows. Resizing or zooming recalculates the layout. Tables with remote images adjust when the images load.

## [0.40.0] - 2026-12-29

### Added

- Files and Git diffs now share one read-only preview tab per session, marked by an italic title. Click another file or diff to replace the preview. Double-click the tab to keep it and edit the source of editable files. Images, PDFs and diffs stay read-only.
- Run `ai-terminal-cli file pin` or `ai-terminal-cli git pin` to keep the current tab. Check `preview_tab` with `file show` or `git diff`. The bundled Skill is now 0.24.0.

### Improvements and fixes

- Use the code and eye icons to switch between source and preview. The new terminal menu shows an icon for each shell, with a monochrome PowerShell icon alongside CMD and Git Bash.
- Fixed stale characters and background colors that could appear next to double-width emoji such as red hearts after a partial terminal redraw.

### Usage notes

- To keep several files open, double-click each tab you want to keep. Opening another preview preserves pinned tabs and unsaved changes.
- When using the CLI with an older manager, check `preview_tabs` with `instance capabilities` before running `pin`.

## [0.39.0] - 2026-12-28

### Added

- Hover over a local change in a side-by-side Git diff to stage, unstage or restore that block. Diagonal stripes mark missing rows on the opposite side. Refresh if the file or index has changed.
- Diffs open side by side by default. Choose Inline under Settings → Git → Diff view to keep that preference across restarts. Narrow panes temporarily use the inline layout.
- `ai-terminal-cli` can list diff blocks, apply changes, read operation results and set the diff layout, pasted image previews and network access for interactive HTML previews. The bundled Skill is now 0.23.0.

### Improvements and fixes

- File tabs fit their contents and use a top line to mark the active tab. Improved the close and session edit buttons and aligned toolbars and tabs at fractional zoom.
- Settings now use black and white switches and thin sliders. Click a percentage to enter the floating bar scale or background transparency. The update dialog simplifies download messages while retaining fallback between both sources.
- Added a Windows line coverage check for Rust application code and a README badge.

### Usage notes

- Restore replaces the selected working-tree block with its contents from HEAD and preserves the index. Restoring an entire new file deletes that file. CLI restore requires explicit `--force`. History, binary, conflicted and truncated diffs are read-only.

## [0.38.0] - 2026-12-25

### Added

- Run `agy` in a terminal to see the Antigravity CLI icon in the sidebar. Session status follows the CLI status line for work, confirmation requests, idle periods and errors. Custom status lines and explicit `--settings` are preserved. Idle can follow cancellation, so it does not trigger a completion alert.
- The management CLI accepts `--agent agy` for `session run` and `session resume`. Bundled Skill 0.22.0 includes usage instructions. IM forwarding is unavailable for Antigravity.
- Markdown previews load badges and images from public HTTPS URLs by default, preserve their links and show alternate text on failure. Opening a document with remote images sends requests to the image hosts.

### Improvements and fixes

- Fixed the alignment of wrapped lines in centered paragraphs. Rows of badges stay centered and wrap in narrow windows.

## [0.37.0] - 2026-12-25

### Added

- Connect Feishu, DingTalk and WeCom bots directly. After verification, AI Terminal encrypts credentials locally. Reconnect with one click, replace the secret or clear the saved credentials. Feishu no longer requires a local CLI.
- Choose an available conversation from a single list. Stop forwarding while keeping the connection open. The management CLI can also list and bind targets, configure bots, reconnect and forget credentials.
- The bundled Skill is now 0.21.0. When asked for a file, agents can check the current request with `im current`, submit the original file with `im send-file` and check its status with `im delivery`. Files outside the project are supported. Transfers use chunks and channel size limits apply.

### Improvements and fixes

- Forwarding follows a confirmed Codex conversation change after `/resume` in the same terminal. Fixed missed replies on turns with large images. When channels share a session, replies and files go only to the originating chat, which can send follow-ups during a task.
- After submission, Feishu and DingTalk react with OK on the message. WeChat and WeCom send a separate 👌. Feishu sends answers directly without quoting the question.
- Text fields share a consistent focus border. The collapsed sidebar hides channel icons and counts. The session status popup keeps notifications and diagnostics and drops the Copy /hooks button. Added recovery and diagnostics for the always-on-top floating bar.

### Upgrade notes

- **Restrict bot access to trusted accounts on the IM platform before connecting.** Pairing codes and per-account desktop approvals have been removed. Anyone who can message the bot privately can use the selected session and share its context. Group messages are ignored.
- The gateway no longer uploads paths or Markdown links from answers automatically. Update the Skill and send files explicitly for the current turn. Empty files stay uncompressed. If the channel rejects them, delivery reports a failure.
- Back up the data directory before upgrading. Reconnect and select a session after restarting. WeChat requires a new QR scan. To roll back, exit the app, restore the backup with 0.36.0 and pair again using the previous procedure.

## [0.36.0] - 2026-12-23

### Added

- Remote chat now supports DingTalk Stream and WeCom AI bots. WeChat, Feishu, DingTalk and WeCom can use separate sessions or share one. Channel icons appear beside the group badge in the sidebar.
- Send follow-up text, images or files from the same private chat while a task runs. Codex steers the active turn. Other agents handle follow-ups according to their CLI. You can take over at the desktop.
- Agents can use `ai-terminal-cli im current` to check session bindings and attachment delivery instructions. The bundled Skill is now 0.18.0.

### Improvements and fixes

- Close the dialog after approving WeChat on your phone. Channels stay paired without a running session and retry after temporary network interruptions. Forwarding still requires desktop approval.
- Select a running conversation without typing an ID. Codex matching now handles cross-folder `/resume` more reliably. Claude Code accepts messages over dim suggestions while preserving local drafts.
- Forwarded prompts keep the original wording. The gateway can deliver eligible project image and file download links from the final answer as attachments to the originating chat. Ordinary source references and bare paths stay local.
- Hide the sidebar fully and restore it beside the session title. Click a floating avatar to return to the main agent tab. Open project-relative image paths from the terminal in a session tab.

### Usage notes

- Channels sharing a session share agent context. Connect only trusted accounts. Replies go to the originating chat. Retry requests from other channels when idle. Pair again after restarting the app.
- Live bot delivery on DingTalk, WeCom and Feishu and platform-specific media limits still need verification with real accounts.

## [0.35.0] - 2026-12-22

### Added

- Pair personal WeChat and Feishu from **Remote chat** in the sidebar, then choose a running session. Right-click a session to preselect it. Both channels can serve different sessions simultaneously.
- Send and receive files, voice and video on both channels. Use explicit attachment markers in the final answer to return project files. Ordinary file links stay text.
- The new `im` CLI commands inspect channels, open pairing, propose targets, pause forwarding, disconnect and format attachment markers. The bundled Skill is now 0.16.0.

### Improved

- A session exit or restart leaves the channel connected. Confirm another target without pairing again. Switching or pausing stops further replies from previous tasks. Only the originating private chat receives replies to its own tasks.

### Usage notes

- Confirm pairing and target changes on the computer. Pair again after restarting the app. Pausing leaves submitted tasks running.
- Images are limited to 8 MiB each and other files to 20 MiB each. Each reply can include up to four items totaling 32 MiB. WeChat prefers voice transcripts when available. Other recordings go to the agent. Explicit rejection of WeChat SILK voice or video falls back to files. New media transfers and Feishu messaging await live account verification.

## [0.34.0] - 2026-12-22

### Added

- Click an underlined project file path in the terminal to open it in the current session. Drag to select text as before.
- Clicking a project `.cmd` or `.bat` path shows the full path and offers **View source** and **Run script**. The script starts only when you explicitly choose to run it.

### Improvements and fixes

- Right-click a session and choose **Remote chat** to open the WeChat or Feishu pairing screen directly from its icon. Existing connections stay with the paired session.
- Fixed layout shifts when hovering over Git changes and history or switching between the WeChat and Feishu buttons. Files and Git tabs and session search filters also keep labels and click targets in place.
- Updated both READMEs and workspace screenshots. A new guide covers pairing, image limits and troubleshooting for WeChat and Feishu.

### Limitations

- Terminal file links work for recognized paths inside the current project. Check the path and contents before running a script. Only run scripts you trust. WeChat images and Feishu messaging still need live account verification.

## [0.33.0] - 2026-12-22

### Added

- Use the terminal-plus icon beside the zoom level to open PowerShell, CMD or Git Bash in the session directory. Shells keep running across session switches. Closing a tab ends only its shell and child processes.
- Right-click a running session to pair a Feishu bot in a private chat. WeChat and Feishu can send images to the agent and receive local Markdown images from its final reply. Only tasks started in that chat send replies back there.

### Improvements and fixes

- Drag files, Git diffs and manual terminals into any order. Tabs highlight on press and move aside as you drag. Press Esc to cancel. The main session stays pinned on the left and the tab bar hides when only that session remains.
- The right panel keeps Files and Git accessible as it narrows. Git messages for binary diffs, empty views and loading errors appear in the center of the content area.

### Limitations

- Feishu requires the official lark-cli with long-connection event support and a configured custom bot. Connect one channel and session at a time. Approve requests on the computer. Pair again after restarting the app. Manual terminal processes do not resume.
- Send one image per message, up to 8 MiB. Codex receives the image directly. Other agents get a temporary file path and need a compatible model and file access. Replies can include up to four images from allowed paths. Simulations passed for WeChat images and Feishu messaging. Live account verification is pending.

## [0.32.0] - 2026-12-21

### Added

- Personal WeChat now also connects to running Claude Code, Qoder CN, Qoder, Kimi Code, ZCode and TRAE sessions. Right-click the session, select WeChat, wait for status to connect, scan the code and confirm on the computer. Codex still uses a session ID.
- Only tasks initiated in WeChat send replies back there. Conversations started on the computer stay on the computer. Long replies are split into messages with a notice if truncated.

### Limitations

- This release supports text in direct messages only. For agents other than Codex, leave the prompt empty and scroll to the bottom. Questions are limited to 2 KiB and line breaks become spaces. Check the draft on the computer before resending an unsubmitted message.
- Kimi checks the current reply against the last 512 terminal lines. The other newly supported agents need a CLI version that supplies the reply field. Check the computer if a reply is incomplete or cannot be attributed to the request. Tasks use existing session permissions and approvals remain on the computer.

## [0.31.0] - 2026-12-21

### Added

- Chat with a running Codex session from personal WeChat. Copy the session ID from `/status`, right-click the session in the sidebar, choose **WeChat…** and paste the ID to get a QR code. Scan and confirm on the desktop to exchange text in the private ClawBot chat.
- Switching tabs keeps the link on the selected ID. Use **WeChat** in the header to view or disconnect it. AI Terminal does not save WeChat credentials or messages. Scan again after restarting.

### Known limitations

- Connect one local shared session at a time. Only new private text messages from the scanning account are accepted. Groups, attachments and standalone `--no-daemon` sessions are unsupported. Check the ID carefully when sessions share a directory.
- Tasks use the current Codex permissions and can change the project, incur model costs or return project content to WeChat. Approvals stay on the desktop. Disconnecting does not cancel tasks already submitted.

## [0.30.0] - 2026-12-21

### Added

- Choose **Start interactive preview** to click buttons, fill in fields and navigate trusted local HTML in its file tab. Use Back, Forward and Reload, or click the red square inside the circle to stop the preview and keep the tab open.
- Network access is off by default. For external scripts, styles and APIs, enable **Allow network access** in **Settings → Interactive HTML preview**. The setting applies to all projects. Changing it ends the current preview.

### Changed

- Scripted pages whose main content only shows a loading message now offer interactive preview and the default browser. Ordinary HTML still opens in static preview without automatically running scripts.
- Image details and zoom controls share one row. Click the current percentage for actual size or the four-corner icon to fit the window.

### Fixed

- Fixed HTML preview buttons shifting and flickering when hovered near their edges.
- Zooming now starts at the fitted scale so clicking minus no longer enlarges a fitted image.

### Upgrade notes

- Interactive preview uses the installed WebView2 Runtime on demand. No browser engine is bundled. Without WebView2 you can still view the source or open the file in your default browser. Only enable interactive preview for trusted pages. With network access enabled, scripts can send data to servers.

## [0.29.0] - 2026-12-20

### Added

- Preview local HTML in a file tab and switch to source to edit and save. Static previews support a subset of CSS and local project images. They run no scripts and fetch no remote resources. Right-click a trusted page to open it in the default browser.
- Copy full or relative paths from the file tree, search results, file tabs and breadcrumbs.

### Changed

- File errors and retry controls appear in the center of the document area. Links in Markdown and HTML previews can jump to sections in other files.

### Fixed

- The 256 KiB edit limit accounts for the saved encoding, BOM and line endings. Oversized pastes leave the text, selection and redo history intact without inserting a partial result.
- Cancelling Chinese input preserves the selection. Starting a composition immediately after Backspace keeps the preceding edit.
- Switching between sessions in the same directory clears stale searches and expanded folders.

## [0.28.0] - 2026-12-20

### Added

- Open PDFs in a read-only file tab. Scroll continuously, jump to a page, fit the width or the whole page, or zoom manually. Switching tabs preserves the reading position and zoom.
- Windows renders PDFs locally. Each file is limited to 64 MiB and 4,096 pages. Password entry, text selection, full-text search and annotations are not supported yet.

### Fixed

- Fixed JSON and JSONC lines losing their colors after 256 highlighting spans. Dense arrays and escaped strings retain highlighting, and brackets inside strings and comments no longer disrupt subsequent bracket colors or code folding.

## [0.27.1] - 2026-12-18

### Changed

- The Files and Git divider follows the pointer. Drag to the right edge to temporarily hide the panel, drag back to reveal it, or release at the edge to collapse it.
- Moved the Preview and Source toggle for Markdown and SVG to the right end of the navigation row below the tabs.
- Scrollbars across the app, including the terminal, sidebars, editor, Git views and dialogs, keep their usual gray on hover and while dragging. The thumb has smaller rounded corners.

### Fixed

- Markdown preview now has the same slim scrollbar as the source editor until you hover over it. Horizontal document scrollbars sit at the bottom edge of the window.
- Fixed undersized default Agent and Shell icons in session tabs.
- Fixed inconsistent character heights in italic and bold italic Chinese text in the terminal.
- Fixed bracket colors and folding after long JSON strings with many escape sequences.

## [0.27.0] - 2026-12-18

### Added

- Select the pinned session tab on the left to return to the original terminal while files or Git diffs are open. Switch back to find your unsaved edits and reading position intact.
- Click a folder or filename in the path above a source file or Git diff to browse its siblings. Expand folders in place, open working copies, or right-click to copy a path.

### Changed

- The session tab matches the file tabs in width and shows the same avatar as the sidebar. In very narrow windows, the avatar alone keeps the terminal within reach.
- Drag the Files or Git divider to the right edge to hide the panel. Reopening the panel restores its previous width.

### Fixed

- Fixed text showing through the edge of sticky headings while scrolling Markdown source.
- Matched the visual size and alignment of the Preview and Source icons.

## [0.26.0] - 2026-12-17

### Added

- Fold Markdown source by heading. The editor header shows the current section and its parents and opens a list for jumping to any section. Long Markdown lines wrap to fit the editor, and parent and section headings stick to the top with their original line numbers.

### Improved

- File source and Markdown preview code blocks share monospace font and line-height settings. Line numbers and indentation use measured glyph widths.
- The file tree and search results use compact proportional text. The tree, tabs and Git share Qoder IDE's built-in AIcoding Seti file theme, using its original glyphs, palette and rules for README, Markdown, Git ignore files, and TypeScript and Compose configuration.
- Source views, Git diffs and Markdown code blocks share the Qoder Dark syntax palette, with italic comments and brighter documentation comments. The editor uses a warm charcoal background, more space between the gutter and code, quieter inactive tabs, and colors for nested bracket pairs. Mixed CJK and Latin text shares a baseline. Matching right chevrons separate folders, files and sections. A borderless title bar icon switches Markdown and SVG between preview and source.
- Git history uses compact rows for commits and files. Branch lines stay connected as commits expand, and hovering over a row enlarges its node. Drag the side-by-side diff divider to resize the panes or double-click it to restore equal widths.
- Git diffs support side-by-side and inline layouts. Side-by-side views scroll together vertically and emphasize changed text within paired lines.
- File tabs and scrollbars now meet the pane dividers. Markdown preview aligns inline code, keycaps and text hearts with the surrounding text. Line numbers align with the text in source and diff views.
- Markdown preview keeps fixed side insets and fits more text per line in wider panes. Headings, paragraphs, quotes and lists have updated spacing. Preview and source use distinct Chinese typefaces for reading and editing. Preview links and link destinations in Markdown source now share the same blue accent.

### Fixed

- Keep the caret within its row, show color emoji in chapter menus, and inset binary diff messages. Keep line numbers visible during horizontal scrolling and leave room for pinned headings when jumping to a Markdown subsection.
- Align path labels, chevrons and file icons in the shared navigation bar. The split diff divider now uses the same hover and drag styling as the sidebar. Historical diffs show the first-parent note next to the file path. Narrow panels show Files and Git icons with full names on hover. Resizing keeps the active tab and its close button visible.
- The Markdown Copy button keeps its position and size while displaying copy feedback.
- Align both side margins of full-width terminal backgrounds with the right panel open or closed.

## [0.25.0] - 2026-12-15

### Added

- Edit source and configuration files directly in project tabs with syntax highlighting, line numbers, indentation guides and color emoji. A subtle highlight marks the caret line and a tab dot marks unsaved changes. Saving checks for external changes to the file.
- Fold or unfold multiline code blocks from the line-number gutter. Copying and saving preserve the complete source. Closing a tab, quitting or restarting for an update offers Save, Don't save and Cancel.

### Improved

- Source views, Git diffs and Markdown code blocks share Catppuccin Mocha. Regular and documentation comments are italicized at different brightness levels. File icons use smoother antialiasing at their displayed size.
- Drag the left divider to collapse or expand the sidebar, with a smooth transition across the threshold. Both toolbar orientations use icons of the same size. The divider highlights on hover and drag.
- Dialogs share a title bar, border and confirmation button style. Successfully copying a diagnostics report shows a green message.

### Fixed

- Keep checking for newer updates after a package is verified. Reopening the update popup triggers an immediate check.
- Fit image previews to physical pixels, preserve more detail when enlarging pasted images, and close previews with Esc.
- Align the file search field with the panel's right margin and place the clear button inside the field.

## [0.24.3] - 2026-12-14

### Fixed

- Show the full download percentage beside the updater's progress bar and keep the bar width fixed as the value changes.

## [0.24.2] - 2026-12-14

### Improved

- Use inward-facing chevrons for the Collapse all button in the Files panel. Search, Collapse all, Refresh and Close share the same hover background.
- Color-code memory and status values in runtime diagnostics. Add segmented bars for one-core CPU usage and the proportion of open terminals. Values share a left edge, and the bars stay in place as readings change.

### Fixed

- Keep the quick session switcher filters in place on hover.

## [0.24.1] - 2026-12-14

### Fixed

- Keep circled numbers and other oversized glyphs from being clipped in Windows terminal cells while preserving column widths, original text and ANSI colors. Circled numbers retain their shape and can draw larger when an adjacent space is available.
- Restore pasted-image thumbnails in Qoder CN YOLO mode and keep them synchronized with the attachment order and removals in the composer.

## [0.24.0] - 2026-12-11

### Added

- Sidebar search and Ctrl + Shift + K find sessions by name, project, group and Agent, filter explicit states, and switch with the keyboard without replacing the original terminal. The search field and results layout stay fixed as queries or filters change.
- Runtime diagnostics in Settings shows manager CPU, working set/private memory, session counts, preview and update states. Copying the report includes only sanitized counts and fixed state labels, with success/failure feedback from the native clipboard write.
- Markdown preview typesets inline and display LaTeX math offline; invalid, oversized or unsupported expressions remain visible as source.
- Windows automated checks and an isolated configurable soak probe, with real ConPTY and synthetic task states explicitly distinguished.

### Improved and fixed

- Quit/update first saves session metadata atomically on a worker, then closes owned terminals. Save failures preserve live sessions and allow retry.
- Download and verification no longer restart automatically. Show source, size, average speed, ETA and live state counts, then require a separate restart decision. Ordinary Quit does not implicitly install.
- Two bounded file-decoding workers isolate some slow image reads while preserving native attachment matching and preview budgets.

### Verification

- Windows regression tests cover session switching, save failures on quit and update, and image previews. The native smoke test and preview probes verified search field position, copy feedback, and formula layout. The copy-feedback probe simulated the clipboard result, and the user copied a diagnostic report in the interactive preview.

## [0.23.1] - 2026-12-11

### Fixed

- Restore previews when image files are copied directly in Explorer and pasted. Recognize native attachment placeholders and exact image paths retained by the CLI, preserving draft order and synchronizing removals.
- Fix recognition of wrapped file paths and attachment numbers, and prevent slow file decoding from blocking subsequent bitmap previews in mixed pastes.
- Remove fixed-count eviction of earlier previews when continued pasting or switching sessions crosses the former 32/48 thresholds.

### Improved

- Keep small thumbnail textures and upload enlarged detail on demand. Use a pixel-byte budget, favoring reduced resolution for new previews rather than discarding old ones under memory pressure. Native CLI attachment and submission behavior are unchanged; pasted-image previews remain off by default.

### Verification

- User interaction acceptance passed; isolated real Codex, Claude Code, Qoder CN and ZCode file-paste checks passed. International Qoder was blocked at login; signed-in verification for Kimi Code and TRAE CLI remains pending.
- Offline regression covers 30 mixed long-path pastes, 128 native labels, 40 bitmaps plus 80 copied image files, cross-session retention, synchronized deletion and byte-budget fallback. Native Windows thumbnails and enlarged preview screenshots were checked with 96 synthetic image files.

## [0.23.0] - 2026-12-11

### Added

- In-app updates check GitHub and Gitee concurrently and select the newest stable release. If both mirrors agree on the package, Gitee is preferred and GitHub is used on connection or integrity failure.
- Both platforms share the same ZIP and SHA-256 update manifest. The updater handles mirror lag, temporary discovery failures, and conflicting identities while retaining package verification, resumable downloads, and safe restart.

### Upgrade

- Upgrading from 0.22.1 or earlier still uses the existing GitHub update entry point. The complete ZIP is also available on Gitee. Version 0.23.0 uses both sources automatically.

### Verification

- Verified real WinHTTP discovery, download, SHA-256, and extraction from the public Gitee mirror, plus regression coverage of dual-source discovery, fallback, and conflicting versions.

## [0.22.1] - 2026-12-09

### Fixed

- Center enlarged pasted images horizontally and vertically, preserve their aspect ratio, and fit them to the available window size.
- Fit color emoji to terminal cells using their visible glyph bounds, improving undersized hearts, warning signs, and other emoji next to text and punctuation.
- Restore the running main window when launching the same session data directory again, preserving terminal processes. Show a message if window restoration fails.

### Verification

- Windows native probes cover landscape and portrait images, five font zoom levels, and restoring a minimized window through a duplicate launch while preserving instance and PTY identity.

## [0.22.0] - 2026-12-08

### Added

- Enable attachment thumbnails in Settings → Terminal → Pasted image previews. The setting is off by default. Once the CLI accepts an image, its thumbnail appears in composer order. Click to enlarge it, or remove the attachment in the CLI to remove its thumbnail.
- Each session retains up to 32 previews in memory. Scroll horizontally to browse longer lists.

### Verification

- Verified with Codex, Claude Code, Qoder, Qoder CN and ZCode. Adapters are included for Kimi Code and TRAE CLI. Signed-in verification for those two clients is still pending.

## [0.21.3] - 2026-12-07

### Fixed

- Recover an enabled floating bar if Windows hides or minimizes it, removes its topmost status, or leaves it off-screen. Preserve its position or move it into an available display.

## [0.21.2] - 2026-12-04

### Fixed

- Switch sessions during a floating avatar's reaction. Releasing the primary button activates the session while the reaction keeps playing and restores the main window if it is minimized.
- Display the floating bar's drag cursor only after a primary-button hold. Start a drag from an edge, a gap, or an avatar.

## [0.21.1] - 2026-12-03

### Fixed

- Allow up to 20 minutes for in-app ZIP downloads and automatically try to resume after a temporary connection failure.

### Upgrade

- If an in-app update from 0.21.0 or earlier still times out, download the Windows x64 ZIP from the release page to update manually.

## [0.21.0] - 2026-12-03

### Added

- Upload a PNG, JPEG, or WebP from the session avatar menu to save a circular portrait under **Custom avatars** for use in any session. Deleting a saved portrait restores the agent icon in sessions that used it.

### Changed

- Move the floating bar by dragging blank space or briefly holding an avatar before dragging. A short click switches sessions and a quick horizontal swipe browses avatars.
- Re-capture the English and Chinese README screenshots using fictional sessions and sample projects.

### Fixed

- Floating bar hints appear as the avatar reaction starts. Moving directly to another avatar switches to its session details or group member list. Standalone CMD and PowerShell icons show the session name, shell and status.

## [0.20.1] - 2026-12-02

### Changed

- The six companion avatars use brighter colors and closer face framing. Each has a distinct hover reaction, with a subtle zoom and its own head movement and expression.
- The asset manifest records the original generation prompt, character descriptions, and a template for regenerating close-up portraits.

### Upgrade

- Saved avatar choices automatically use the refreshed portraits.

## [0.20.0] - 2026-12-02

### Added

- Choose from six original cartoon companion avatars in the session context menu. The sidebar and floating bar show the same portrait, animate it briefly on hover, and restore the choice on restart. Existing sessions use their current Agent icon on first upgrade.

### Improved

- Bundle AI Terminal Skill 0.15.2 with bilingual guidance for selecting avatars, resetting the choice, and checking version requirements.

## [0.19.0] - 2026-12-02

### Added

- Open read-only files and Git diffs in one tab strip per session. File tabs restore reading and playback positions. Diff tabs show their revision source.

### Improved

- Reuse a background path index when searching for files so each query does not rescan the project.
- Center the unavailable-preview message in the file pane.
- Select and copy read-only Git diff text with its line breaks.

## [0.18.1] - 2026-12-01

### Fixed

- Continue checking hourly while an update is pending and refresh the offer when a newer stable release is found.
- Retry connection failures or a missing manifest after 10 seconds and 60 seconds, then every 15 minutes if failures continue.

## [0.18.0] - 2026-11-30

### Added

- Find folders by name or path in the Files panel. Select a result to reveal and expand it in the file tree.
- Drag to select, select the current page, and copy text in read-only source previews. Copy the file path from the document title.

### Improved

- Click the magnifier in the Files toolbar to open and focus the search field.
- Mark the current Git commit with a green ring and center dot, and make regular commit dots slightly larger. Align the current branch along a straight green line and give side branches their own node and line colors.

### Fixed

- Vertically center Markdown table headers and body cells.
- Fix a flashing outline when switching folders in the Files panel.

## [0.17.2] - 2026-11-30

### Fixed

- Keep the AI Terminal icon in the Windows taskbar when the floating bar is enabled, including after an in-app update.
- Size compact Markdown tables to their content, wrap long cells within their columns, and scroll wide tables horizontally inside the preview.
- Refresh search results in an open Files panel when the window regains focus and preserve the capitalization of directory names on disk.

### Improved

- Keep Git history green and draw branch and merge paths from commit parents. Use hollow nodes for merge commits.

## [0.17.1] - 2026-11-29

### Fixed

- Hide the floating bar after the last session closes. Center the New terminal button in the empty workspace and restore the floating bar when a session is created if enabled.
- Use smaller titles, corner radii, and control spacing in Settings, naming, and confirmation dialogs. Separate settings sections with a thin rule.
- Mute names of Git-ignored entries in the file tree and preserve icon colors so file types remain identifiable inside ignored folders.

## [0.17.0] - 2026-11-27

### Added

- Search the Files tab by filename or relative path, including unopened folders and files ignored by Git. Click a result for a read-only preview or right-click to copy its full path.
- Check stable GitHub releases in the background and show a green arrow in the terminal header when an update is available. Confirm to download and verify the Windows update, save sessions, and restart automatically.
- In-app updates start with 0.17.0. Upgrade from an earlier version by downloading the installer or portable ZIP once. Restarting for an update ends running terminal processes and preserves saved sessions and Agent conversation history.

## [0.16.0] - 2026-11-25

### Added

- New terminals without a custom name adopt the first available Agent conversation title. Supported sources include Codex, Qoder, Qoder CN, Kimi Code, TRAE CLI, ZCode and custom titles from Claude Code.
- Manual names take precedence. Kimi Code supplies the terminal title with a limit of 32 UTF-16 code units.

### Fixed

- Preserve native Codex lifecycle events received before the launch receipt, including the first idle notification.

## [0.15.4] - 2026-11-24

### Fixed

- Keep the Windows Chinese IME candidate list at the terminal cursor and resume typing immediately after canceling or committing composition.

## [0.15.3] - 2026-11-23

### Fixed

- Restore the last open file, page, scroll position, and view mode when returning to a session. Audio and video return paused at the previous position with the same volume.
- Overlay playback controls at the bottom of the video. They fade out smoothly after about 2.5 seconds of idle playback and reappear when the pointer moves. They stay visible while paused or in use.

### Compatibility

- Existing sessions and settings need no migration. Each session keeps its file preview and playback position during the current app run.
- Standalone Agent Skill 0.15.1 updates the media restoration guidance and still requires CLI 0.14.0 or later.

## [0.15.2] - 2026-11-22

### Fixed

- Render plain triangles in Claude's mode bar as text rather than emoji, preserving the terminal's yellow foreground and normal text scale.
- Close the previous session's file or Git diff preview when switching sessions, so the current terminal is visible even when both sessions use the same directory.
- Use the same native color emoji as the source view in Markdown prose, headings, quotes, links, and tables.
- Keep the current file page and reading position when returning to AI Terminal. Show source with an explanation when Markdown content exceeds the rendering limits.

### Improved

- Skip workspace snapshots and revision calculation for CLI operations that do not use a workspace revision, such as reading settings or scrolling the terminal.

## [0.15.1] - 2026-11-19

### Fixed

- Improve native Markdown safe HTML, image dimensions, centering, heading anchors, wrapped tables and code-block layout. Repeated images share resources so later illustrations do not incorrectly exhaust the limit.
- Extend full-row backgrounds in terminal history after zoom/window resizing. Shrinking no longer wraps background padding into extra blank lines; text and explicit line breaks remain intact.
- Send cursor position and other generated protocol replies directly to the PTY I/O queue, avoiding late replies leaking into CLI input when normal event forwarding is blocked.
- Fix lost Windows pipe readiness after a large-output read budget, which could leave the bottom of the terminal showing stale output without the composer. Add 146% zoom and hidden-output regressions.

## [0.15.0] - 2026-11-18

### Added

- Add CLI `session resume` for an explicit Agent conversation ID. Manager session UUIDs and Agent conversation IDs are validated separately; `agent_resume` capability checks reject unsupported older managers.
- Add independent Skill/minimum CLI version and protocol metadata, clearer team startup/resume guidance, and version/checksum verification in Skill and software archives.

### Improved and fixed

- Persist right-side Files/Git visibility and the selected tab per session. Legacy global preferences migrate only to their original active session; switching preserves running terminals.
- Receive explicit Codex async-question OSC9 notices and prioritize a yellow unread marker in the existing sidebar/floating status slot. Preserve actual work state and clear on view; bells and ordinary text never imply questions.
- Prioritize group floating attention over unread completion over running work. Viewed completion does not obscure another member's running indication.
- Center images horizontally and vertically in a scrollable canvas, use a centered compact audio player, and place video controls below the picture. Standard controls include play/pause, time, seek dragging, mute restoration and replay after EOF, with responsive narrow layouts.

### Compatibility and validation

- Preserve sessions, groups, directories, colors and running processes. The new panel map reads legacy data; question unread state stays in memory. Control protocol schema remains 1.
- `session resume` requires the newer CLI and an `agent_resume` manager. The base Skill remains compatible with CLI 0.14.0; older clients check Help first and use the documented explicit Shell restoration flow. No automatic `--last`, trust acceptance, model request or replacement of a live Agent is added.
- Early question notices require Codex OSC9 and the corresponding notification types; the application does not rewrite personal Codex settings. Media continues to use Windows codecs, starts paused and releases the player on close/file changes.
- The user accepted the preview UI. Offline regressions, isolated native CLI/event fixtures, wide/narrow captures and generated local-media playback checks are recorded separately; synthetic notices are not presented as real model-turn validation.

## [0.14.0] - 2026-11-18

### Added

- Bundle the standalone ai-terminal-cli for creating, naming, coloring, grouping, ordering, activating and closing sessions, atomically configuring teams and explicitly launching installed Agents.
- CLI controls for language, font, UI zoom, sidebar, floating enable/transparency/border/position, window state, panels and main-window captures.
- CLI access to lazy file trees, paginated text, Markdown source/rendered modes, image zoom, read-only Git queries/diffs and media playback controls.
- Explicit terminal viewport reads, text input, keys and local history scrolling, plus session stop/restart and unread acknowledgement. Bodies never enter manager logs or receipts.
- A bilingual Agent Skill, task-specific command references, team examples and a standalone Skill ZIP, with CLI/Skill installation documented together.

### Compatibility and validation

- Preserve existing session formats and terminal processes. The local authenticated API provides capability discovery, bounded queues, request fingerprints, receipts and revision checks; older managers reject unsupported commands explicitly.
- User acceptance covered session names/colors/order, groups, floating transparency, 100% UI zoom and both side panels. Offline tests and isolated native integration are verified separately, without automatically submitting real model tasks or accepting trust/permissions.

## [0.14.0-preview.2] - 2026-11-18

### Added

- CLI controls for language, font, zoom, sidebar and floating settings, windows and panels, project files, Markdown, images, read-only Git queries and media playback.
- Explicit terminal viewport reads, text input, keys and scrolling, plus stop, restart and unread acknowledgement. Content is transient; receipts retain only request fingerprints.
- Capability discovery and main-window captures, with bilingual command/Skill references and isolated native regression coverage.

## [0.14.0-preview.1] - 2026-11-18

### Added

- Add the standalone ai-terminal-cli for session discovery, creation, startup, activation, closure, naming, colors, grouping and ordering, with validated atomic team plans.
- Explicitly launch installed Agents in unstarted sessions through existing session-scoped integration, without submitting prompts or accepting trust dialogs.
- Ship a distributable ai-terminal Skill, command reference, team examples and standalone skill ZIP, with CLI and Skills documentation sections.

## [0.13.0] - 2026-11-17

### Added

- Support international Qoder CLI through managed `qoder` / `qodercli` entries, a distinct session identity, resume arguments and session-scoped task hooks, sharing the Qoder CN avatar.
- Native audio/video previews in project files with play/pause, seeking and volume. Opening a file does not autoplay; closing the preview, switching sessions or exiting releases the player. Actual format support depends on installed Windows codecs.

### Compatibility and validation

- Existing sessions and preferences remain compatible; the international edition uses a distinct Qoder identity and reuses the existing avatar. User CLI authentication, configuration and trust remain under CLI control.
- Media previews use Windows system codecs without a browser runtime or bundled codec pack. Video preview frames are limited to 1,920 pixels per edge and 30 fps; unsupported codecs or damaged files show an error. Missing optional media components do not prevent terminal startup.
- The user accepted the local preview. Native Qoder 1.1.90 startup, synthetic hook/state regressions, WAV/MP3/H.264 MP4 playback controls and resource release were checked separately. No real model request was sent automatically.

## [0.12.0] - 2026-11-17

### Added

- Read-only PNG, JPEG, GIF, WebP, BMP, ICO, TIFF and SVG previews with fit, actual-size, zoom and transparency checkerboard controls.
- Markdown render/source switching, tables, syntax-colored code blocks and project-local images; paged large-text reading preserves line numbers, continued long lines and Unicode characters.

### Changed

- Git line totals follow Git diff. Untracked files show U without supplemental body reads, counting or dedicated caches. Before the first commit, only staged content contributes.
- Worktree lists display up to 10,000 entries and paint visible rows only, separating display limits from count completeness. History rows no longer repeat copy buttons; hover details still copy full IDs.

### Fixed

- Copying files in Explorer now pastes one or more quoted paths into terminals, including Unicode, spaces and network paths, without Enter. Bitmap screenshots retain native CLI image paste.
- Header session status inherits the surrounding font size. Session, header name/path, project-entry and group-name hover tips share native color emoji and preserve complete wrapped clusters.

### Compatibility and upgrade

- Existing sessions, groups, settings and terminal recovery remain compatible without data migration. File views remain read-only; Office documents are not previewed and remote images are not downloaded automatically.
- Images/Markdown retain explicit size and complexity bounds; animated images show the first frame and Markdown structures can break across pages. Git queries retain six-second/2 MiB output limits; see the file and Git documentation.
- Offline regressions and native terminal/UI checks passed, and the user accepted the preview. This does not establish every CLI attachment behavior or real paid-model turn.

## [0.12.0-preview.5] - 2026-11-17

Local development preview, not publicly released.

### Changed

- Git line totals follow Git diff only. Untracked files retain U entries without supplemental body reads, counting or caches; unborn repositories use staged content.
- Remove repeated copy buttons from history rows; the hover card still copies full commit IDs.

### Fixed

- Explorer file-list paste inserts quoted paths for multiple files, Unicode and spaces without Enter or attachment copies. Bitmap image paste remains native to the CLI.
- Header name/directory and project-button hover tips share native color-emoji rendering.

## [0.12.0-preview.4] - 2026-11-16

Local development preview, not publicly released; the date records this preview.

### Fixed

- Session hover tips use the same native color-emoji rendering as titles for complete Unicode clusters in names, paths, groups and status hints. Group-menu hover names share that path.
- Multiline content and wrapping remain intact, covering skin modifiers, ZWJ sequences, flags, keycaps, expanded/collapsed sidebars and multiple zoom levels. Original names, status, font assets and terminal processes are unchanged.

## [0.12.0-preview.3] - 2026-11-16

Local development preview, not publicly released; the date records this preview.

### Fixed

- The header session status inherits the same font, size and zoom as Git metadata and the zoom control instead of forcing a 12-point size.
- Existing multi-font, 100%/114%/200% size and single-row alignment checks now include status text; native Git captures also display a synthetic status.

## [0.12.0-preview.2] - 2026-11-16

Local development preview, not publicly released; the date records this preview.

### Changed

- Git new-file counting uses a fixed streaming buffer without the old 1 MiB per-file/8 MiB aggregate skip rules. Unchanged counts are reused, retaining cancellation and actual read-failure protection.
- The working list displays up to 10,000 files and paints visible rows only. Totals include files outside that list; display truncation no longer marks counts incomplete. Actual omissions expose their count and reasons on hover.
- Isolated regressions cover 128 MiB text, aggregates above 8 MiB, 10,001 files, binary data, cache invalidation, same-size/timestamp-preserving edits, locked-file recovery, cancellation and repository switching, alongside native window checks.

## [0.12.0-preview.1] - 2026-11-16

Local development preview, not publicly released; the date records this preview.

### Added

- Project files now preview images with zoom and a transparency checkerboard, plus rendered/source Markdown, tables, syntax-colored code blocks and project-local illustrations.
- Large text loads in background pages instead of rejecting entire files above 2 MiB. Long lines continue in segments, with preserved line numbers and file-change detection across pages.
- Viewing remains read-only; Office documents are not previewed. No automatic image downloads, file execution or out-of-project link reads; the current terminal and process remain connected.

## [0.11.1] - 2026-11-16

### Fixed

- Opening a detected terminal link no longer acquires the same grid lock twice. Read the target under one lock, release it before invoking the system launcher, and avoid freezing the interface and the affected terminal's output drain during input.

### Compatibility and upgrade

- Fix the same locking defect that remains in 0.11.0, preserving workspaces, session groups, settings, recovery records, and CLI integrations.
- Close the old instance before starting the new version. An upgrade cannot release an existing deadlock inside an old process and does not automatically terminate its terminal sessions.

## [0.11.0] - 2026-11-13

### Added

- Session groups: create, join, leave, rename and dissolve teams from session context menus. Monochrome badges identify members while preserving session order, directories and colors.
- The floating bar collapses each team into its first avatar with a simplified badge. Hover to see “Group name × N”, member avatars, titles and individual states; click a member to open its terminal. Pending and unread member states remain visible.
- The floating bar has an enabled-by-default outline that can be toggled and saved immediately, independently of opacity and floating scale.

### Changed

- Name badges fit their text and truncate long names on one line. Member cards keep session colors and clear spacing; order and a neutral divider distinguish the first member without a role marker.
- Session and group context menus retain tidy, single-line commands; hover over truncated group names to see them in full.
- Floating background transparency now spans 0%–100%. Avatars, state indicators and the enabled outline remain clear and clickable at full transparency.
- README includes bilingual group guidance, current native screenshots and updated asset provenance.

### Fixed

- Remove native caption, menu and edge styles from the floating window and keep it frameless during backend style refreshes, preventing legacy system chrome from appearing while scaling. The application outline, transparency, movement and independent scale are preserved.

### Compatibility and boundaries

- Older workspaces load with no groups. Group metadata and the outline preference use compatible defaults and atomic saves, preserving existing sessions, colors, directories, fonts, scales and transparency.
- Grouping and dissolving only change navigation: terminals are not restarted, histories are not combined, and member states do not imply team completion. Removing the first member selects the next avatar in session order.
- Windows x64 support is unchanged. Screenshots and lifecycle probes use isolated data and synthetic events, without paid model requests or automatic trust actions.

## [0.11.0-preview.6] - 2026-11-13

### Changed

- Floating member cards have six-point gaps, with a twelve-point gap and neutral divider after the first session. Panel height includes the spacing, and longer lists remain scrollable.

## [0.11.0-preview.5] - 2026-11-13

### Improved

- Group name badges fit their text with small, equal horizontal padding; long names remain truncated on one line.
- Grouped floating avatars share the collapsed sidebar’s white badge with a black group-name initial. Hover headers show member counts as “Group name × N”.

### Fixed

- All hover-list members retain their session background colors. Normal, hovered and selected surfaces match the sidebar, including the background behind status indicators.

## [0.11.0-preview.4] - 2026-11-13

### Changed

- Group badges use simple white rectangles with black names, removing colored dots/outlines and all lead markers or labels. Order and a neutral divider distinguish the first member; floating counts and panel headings use neutral colors.
- Floating background transparency now spans 0%–100%. At full transparency, avatars, status indicators and the enabled outline remain visible and avatars stay clickable. Saved opacity supports 0.0–1.0.

## [0.11.0-preview.3] - 2026-11-13

### Added

- Grouped sessions show name badges with stable colors and a separate directory line. The first member has a lead marker and divider, also represented in the collapsed sidebar and hover member panel.
- A thin floating-bar outline is enabled by default, with an immediately applied, saved settings toggle. It is independent of background opacity and preserves window position, avatar hitboxes and native frame behavior.

## [0.11.0-preview.2] - 2026-11-13

### Fixed

- Keep session context-menu and group submenu items on single rows with a consistent width. Long names are truncated with full hover text; the ungroup action keeps session-preservation details in its tooltip, preventing narrow multiline commands.

## [0.11.0-preview.1] - 2026-11-13

### Added

- Session groups: create, join, leave, rename or dissolve teams from the session context menu. The sidebar shows group names while preserving session order.
- The floating bar collapses each group to its first session avatar with a member count. Hover to see member avatars, titles and individual states; click a member to restore the main window and its existing terminal. Pending/unread states remain visible without restarting terminals or merging histories.
- Group metadata is saved atomically with the workspace. Old workspaces remain ungrouped; closing the first member promotes the next session avatar.

## [0.10.0] - 2026-11-11

### Added

- Floating background transparency from 0% to 80%, applied and saved immediately in Settings. Avatars, status badges and hints remain clear; existing settings default to opaque.
- Muted names/icons and hover explanations for Git-ignored files and folders. Entries remain expandable and readable; nested rules, negations, repository/global excludes and tracked-file semantics follow Git.

### Changed

- Shared lightweight Tabler outline file-type icons across the tree, Git changes/commits and file titles. Python, HTML, Rust, JS/TS, scripts, media and documents have distinct icons, rasterized at final DPI with bounded caches. The `.gitignore` icon is neutral gray.
- Header order is project folder, Git summary, status, zoom. Project entries show a name and full-path tooltip. Remove duplicate root headings and extra dividers, retaining narrow-window truncation and click behavior.
- File and diff title icons stay beside left-aligned names; read-only indicators and close buttons align to the right edge.
- Settings, rename, session-close and quit dialogs share compact desktop typography, 36-point controls and coordinated spacing. Application zoom, font choices and immediate saving are retained.
- Refresh bilingual native README captures and ship the original Tabler MIT license, pinned source and hashes.

### Fixed

- Explicitly enable DWM desktop alpha composition for Windows/WGL floating bars and restore it after composition changes, fixing transparency sliders that changed without revealing the desktop.
- Remove the floating window’s system border, shadow and extra client insets while preserving smooth application corners, eliminating light-background outlines and gaps.

### Compatibility and limits

- Existing sessions, directories, fonts, zoom and history-recovery settings are retained. Missing `ui.floating_opacity` defaults to opaque; no migration is needed.
- Ignore classification runs in background batches only on directory loads or on-demand refreshes, with existing cache/cancellation/Git-query limits. Ordinary directories and missing Git remain browsable. No periodic scan or file-content persistence is added.
- Windows x64 support remains unchanged. No model proxy, paid model requests or automatic trust actions are introduced.

## [0.10.0-preview.5] - 2026-11-11

### Changed

- Use compact typography across settings, rename and confirmation dialogs: 18-point titles, 16-point section headings, 14-point body/buttons, 12-point supporting text and 36-point controls. Adjust spacing and confirmation width to match the main interface, retaining application zoom, font choices and immediate saving.

## [0.10.0-preview.4] - 2026-11-11

### Changed

- Move the project folder entry before the Git branch summary. Header order is project, Git, status, zoom, retaining truncation and click behavior in narrow windows.

## [0.10.0-preview.3] - 2026-11-11

### Added

- Project files and folders excluded by Git use muted names and icons with an ignore tooltip. They remain expandable and readable; tracked files and negated patterns retain their normal appearance.

### Fixed

- The transparent floating bar disables its own system border, shadow and extra client insets while retaining application corners. Native captures check enlarged edges and avatar clicks over light and gray backgrounds.

## [0.10.0-preview.2] - 2026-11-11

### Fixed

- Explicitly enable DWM transparency for the Windows/WGL floating bar and restore it after composition changes, fixing a black background despite slider changes. Verify actual desktop pixels over an owned white backdrop, rather than framebuffer alpha alone.
- Use a neutral gray ignored-file icon for `.gitignore` to reduce visual emphasis.

## [0.10.0-preview.1] - 2026-11-11

### Added

- Floating background transparency (0%–80%) in Settings, applied immediately and saved automatically. Avatars, status badges and hover text stay clear; old settings default to opaque.

### Fixed

- Align read-only labels and close buttons with the content area's right edge in files and Git diffs, keeping filenames beside their type icons on the left.

## [0.9.1-preview.4] - 2026-11-11

### Fixed

- File types use lightweight Tabler outline SVGs, including outline language symbols such as Python. Tree, Git lists and viewer titles share final-DPI rasterization with bounded caching and original MIT provenance/license.
- File-title icons and names are adjacent and left-aligned, correcting the gap caused by centered names.
- Header order is Git information, project folder, session status, zoom. Existing status sources, sessions and terminal processes are preserved.

## [0.9.1-preview.3] - 2026-11-11

### Fixed

- The file tree, Git changes/commit files and read-only titles share Seti type icons for Python, HTML, Rust, JS/TS, React, Vue, CSS, scripts, media, documents and more. Common project filenames take precedence; unknown types retain plain-file/binary fallbacks.
- Icons use the original upstream MIT font and palette, embedded and rasterized at the current size and zoom. No system-font installation is needed; terminal fonts, sessions and directories are unchanged. Packages include provenance, SHA-256 and the original license.

## [0.9.1-preview.2] - 2026-11-11

### Fixed

- Remove the repeated dividers and gap between the Git panel tabs and Changes/History, retaining the divider above the file list.

## [0.9.1-preview.1] - 2026-11-11

### Fixed

- The project-files entry now shows a folder icon and project name, using the same root as the file tree. Long names are shortened; hover shows the full path.
- The shared Files/Git panel removes the repeated centered root name. Collapse-all, refresh and close share the tab row, with tab text shortened to fit narrow windows.
- Existing sessions, working directories, fonts, zoom and terminal processes are preserved. No settings or assets are added.

## [0.9.0] - 2026-11-10

### Added

- A project file tree shares the collapsible, resizable right panel with Git. Open it from the folder button; folders load on demand and sort first, with refresh and collapse-all actions. Ordinary directories are supported too.
- Click a file to read its full content with line numbers, file-type syntax colors, indentation guides and color emoji. UTF-8 with or without BOM and UTF-16 with BOM are supported; the open file stays marked.
- The header entry, tab and directories use standard Codicons folder icons. File-type icons are shared with Git and follow the application's font, size and zoom.

### Compatibility and boundaries

- Closing a file returns to the original terminal, keeping its process and background output connected. Bounded background work handles directory reads and syntax preparation on demand; file bodies and directory snapshots are not persisted.
- Preview limits are 2 MiB, 20,000 lines and 4,000 characters per line; directories show up to 1,000 entries each, with at most 64 expanded directories cached. Size, permission, encoding, binary and link boundaries have explicit messages; links and Windows junctions are not followed automatically.
- The new `ui.project_files_open` preference defaults to off for old configurations. Upgrades preserve sessions, working directories, fonts, zoom and existing Git preferences.

## [0.9.0-preview.2] - 2026-11-10

### Fixed

- The Project files header entry and Files tab now share the standard Codicons folder glyph to represent project-directory browsing.

## [0.9.0-preview.1] - 2026-11-10

Local preview awaiting project-file browsing acceptance.

### Added

- A project file tree shares the collapsible right panel with Git, opened by a standard header icon. Folders load lazily and sort first; refresh, collapse all and ordinary folders are supported.
- Click files to view full contents read-only, with a single line-number column, syntax colors, indent guides and color emoji. UTF-8/BOM and BOM-marked UTF-16 are supported. The current file stays marked; closing returns to the original terminal.
- Icons use Microsoft Codicons, sharing file-type glyphs with Git and inheriting app font, size and zoom.

### Compatibility and limits

- Bounded background work handles directory reads and syntax preparation with on-demand refresh. Existing terminal processes/output remain; file bodies and directory snapshots are not persisted.
- Previews are limited to 2 MiB, 20,000 lines and 4,000 characters per line. Each directory has at most 1,000 entries, with 64 expanded directories cached. Limits, access errors, invalid encodings, binary files and links are explicit; links and Windows junctions are not followed automatically.
- The new `ui.project_files_open` preference defaults off for legacy settings, preserving Git preferences, sessions, directories and fonts.

## [0.8.0] - 2026-11-10

### Added

- Separate saved scales for the floating bar and main window. Adjust the bar in Settings, with Ctrl+wheel, Ctrl plus/minus, or Ctrl+0 over the bar. Legacy settings inherit the previous scale once, preserving sessions, directories and fonts.
- Broader read-only diff syntax highlighting for PowerShell, CMD/Bash, real TS/TSX, Dockerfile, TOML and other common types, distinguishing keywords, variables, strings and comments. Special filenames and extensionless script shebangs are recognized.
- `--settings` opens Settings at startup.

### Changed

- Settings apply immediately and save automatically, without Done. Appearance/Floating bar groups share consistent typography, control heights, spacing and alignment; narrow windows stack fields and allow scrolling. Rename, close-session and quit confirmations use the same form styling.
- PowerShell, Bash and CMD use standard Microsoft Codicons avatars consistently across creation menus, the sidebar and floating bar.
- The Git panel combines the repository name and actions. Branch and change totals appear only in the terminal header; untracked files use green U with a full hover explanation, and non-repository headers hide the Git placeholder.
- Packages include complete upstream syntax notices and provenance, checking locked versions, Cargo archives and file hashes.

### Fixed

- Floating icons render at their final physical size, removing blur from a second layer scaling pass when main/bar scales differ. Clicks, dragging, status badges and hints follow the independent scale.

### Upgrade notes

- Portable and current-user installer builds retain the existing data location, sessions, working directories and preferences. Fonts need no reconfiguration.

## [0.8.0-preview.3] - 2026-11-10

### Fixed

- Rasterize floating terminal glyphs and agent textures at their final pixel size, removing blur from whole-layer resampling. Clicks, dragging, badges and hints retain independent scaling.

### Changed

- Add `--settings` to open Settings directly. Remove Done from Settings; edits apply immediately and save automatically. Appearance/floating groups share aligned fields, control heights, typography, spacing and dark surfaces, stacking and scrolling on narrow windows.
- Rename, close-session and quit dialogs share the same form style, with explicit save and confirmation semantics.

## [0.8.0-preview.2] - 2026-11-10

### Added

- Use the two-face 0.5.2+bat-0.26.1 extended syntax set for PowerShell, CMD/Bash, real TS/TSX, Dockerfile, TOML and other common formats. Variables have a distinct color; source text, indentation and red/green diff backgrounds remain intact.
- Recognize common shell startup files, Dockerfile/environment variants and in-memory shebangs for extensionless scripts. Unknown formats retain plain text.

### Changed

- PowerShell, Bash and CMD use standard Microsoft Codicons terminal avatars consistently in creation menus, the sidebar and floating bar.
- Package the full upstream syntax license texts and provenance, checking the locked version, Cargo archive identity and file hashes.

## [0.8.0-preview.1] - 2026-11-10

Local preview for independent floating scaling and Git panel acceptance.

### Added

- The floating bar has its own saved scale, adjustable in Settings or with Ctrl+wheel / Ctrl plus/minus and Ctrl+0 over its window. Legacy settings inherit the former shared scale once, then adjust independently.
- Native bar size, avatars, clicks/dragging and hover hints follow the separate scale. Changing the bar does not resize or restart the main terminal.

### Improved

- Removed the standalone Git title and placed the repository name beside Refresh/Close. Branch and line totals appear only in the terminal header; the panel retains file/history controls.
- Untracked files use a green U, with an “Untracked (not added to Git)” tooltip that distinguishes merge conflicts.
- Non-Git directories no longer show a repository placeholder in the terminal header; explicit panel messages and manual refresh remain available.

## [0.7.0] - 2026-11-10

### Added

- A right-side terminal history scrollbar supports thumb dragging and track clicks for long output, retaining the 5,000-line limit and staying hidden on alternate screens.
- Open committed files or files in Changes in a complete-file read-only diff with old/new line numbers, red/green backgrounds, syntax highlighting, indent guides and native color emoji. The right panel marks the current file; closing returns to the original terminal.
- Working files show staged and unstaged net changes against HEAD. Untracked/unborn files show full additions, and removed files retain old content. Untracked labels and descriptions distinguish staging and merge conflicts.

### Improved

- JSON, Markdown and common code use file-type syntax colors independently of diff backgrounds. Source indentation/tab stops are preserved; raw @@ ranges and mode rows are hidden, with metadata on title hover.
- Queries, syntax preparation and cancellation run in the background, with only visible rows laid out. Repeated clicks reuse results; repository events/manual refresh update working files, without added polling or idle repaint.
- Refreshed both READMEs and native workspace/floating/Git-history screenshots, with a new read-only diff showcase. English examples use English text.

### Fixed

- File views render color emoji as complete graphemes, fixing monochrome outlines and syntax splits inside composite sequences. Explicit text variants retain text presentation.
- Strict UTF-8 validation and first-line BOM handling report invalid encoding rather than replacing bytes. Already-corrupted historical text is retained faithfully. Slow queries no longer trigger an immediate duplicate fallback refresh.

### Compatibility and verification

- Sessions, directories, ordering, fonts, the default data location and running terminals are preserved. There is no editing, index/configuration write, disk diff cache, external diff, textconv or content-filter execution.
- Git commands retain 6-second/2-MiB limits; file views show at most 20,000 lines/4,000 characters per line with explicit limit notices. Binary files have no text view; working-file links/junctions are not followed. Recreated staged-deletion paths show complete old/new sides.
- Compatible features since 0.6.0 raise the minor version to 0.7.0. The user accepted preview.6. Offline regressions, native scale checks, six-terminal smoke and isolated installer upgrades are recorded separately from real model rounds, with no model API requests.

## [0.7.0-preview.6] - 2026-11-10

Local preview for working-file diff acceptance.

### Added

- Files in Changes open a read-only diff of the current file against HEAD, combining staged and unstaged changes. Untracked files and unborn repositories show additions; removed files show deletions. The full-file line numbers, syntax highlighting, color emoji and red/green diff backgrounds are shared, without editing.
- Working and historical files have distinct source identities and persistent selection indicators; closing returns to the original terminal. The bounded background request/result slot is reused. Repository events or manual refresh results trigger rereads; repeated clicks reuse results, and directory switches cancel stale requests.

### Improved

- `??` now reads “Untracked”, with a tooltip explaining that the file has not been added to Git. Other status descriptions distinguish staged, unstaged and merge conflicts.
- Reads do not modify files, the index or Git configuration, or execute external diff, textconv or content filters. UTF-8, 2 MiB, 20,000-line and 4,000-character limits remain. Linked/junction files report an error rather than following outside the repository.

## [0.7.0-preview.5] - 2026-11-10

Local preview for continued acceptance of emoji in file bodies.

### Fixed

- Git syntax-highlighted files use the existing Windows native color emoji renderer, fixing monochrome outlines for fire and prohibited signs while preserving Unicode source, syntax colors and diff backgrounds.
- Skin tones, ZWJ, flags, keycaps and variation sequences retain complete grapheme slots even across syntax-span boundaries. Explicit text variants keep the source font and color instead of forcing color presentation.

## [0.7.0-preview.4] - 2026-11-10

Local preview for continued file-selection and encoding acceptance.

### Fixed

- The active committed file has a persistent gray background and thin blue marker, identified by full commit ID plus path. Hover does not move it; file switches, close and repository changes synchronize it, including loading/error states.
- Committed files validate UTF-8 strictly rather than silently replacing invalid bytes. UTF-8 BOMs are handled at the first code line, preserving Chinese, accented text and emoji. Invalid UTF-8 has an explicit localized error; already-corrupted but valid UTF-8 history is retained without guessed conversion.
- The file-title hover describes original UTF-8 text, and truncation messaging clarifies that either the row or per-line limit may apply.

## [0.7.0-preview.3] - 2026-11-10

Local preview for continued file-reading acceptance.

### Added

- Syntect 5.3.0 default grammars color JSON, Markdown and common source code by file type; unknown types fall back to plain text. Source spaces remain intact, tabs use four-column stops, and thin indent guides follow existing indentation without formatting files.
- Syntax is prepared and cached in the Git file worker with separate old/new parse states. Diff status only changes the existing red/green backgrounds and markers; syntax colors stay consistent. Scrolling still lays out visible rows only, and close/directory changes cancel stale work.

### Changed

- The body shows actual file rows instead of raw hunk ranges (@@) or file modes. Mode metadata is available on the file-title hover.
- Syntax preparation has a two-second soft budget, 100,000-token cap and 256-span-per-line cap. Errors or exhausted budgets fall back to plain text while retaining complete text within existing read/display limits.

- Start fallback refresh cooldown when a slow Git result is consumed, so a query taking over two seconds does not immediately trigger another read of fresh results.

## [0.7.0-preview.2] - 2026-11-09

Local preview for continued file-diff acceptance.

### Fixed

- Added/deleted code keeps its normal body text color instead of turning green/red. Only row backgrounds and +/− markers use the application green/red; line numbers keep the secondary text color.

- File views include unchanged content from the first through the last line, retaining inline additions/deletions and old/new line numbers. Mode-only commits also show the complete body. Existing read/display limits remain explicit.

## [0.7.0-preview.1] - 2026-11-09

Local preview awaiting hands-on acceptance.

### Added

- A narrow right-side terminal history scrollbar supports thumb dragging and track clicks. The 5,000-line limit and viewport snapshots remain; a fixed gutter avoids CLI reflow when history appears. Scrollbar gestures never reach the terminal application, and alternate screens do not show local history.
- Click a committed file to open a read-only diff in the main area while retaining the commit panel. Old/new line numbers and the existing application green/red distinguish additions/deletions. Closing returns to the same terminal; background output continues draining.
- File diffs load on demand in the background and cancel stale requests without mixing in uncommitted content. Root and first-parent merge comparisons match the file list. Binary files have explicit messaging; display is bounded to 20,000 lines and 4,000 characters per line. Queries exceeding six seconds or 2 MiB fail explicitly.

### Compatibility

- No new workspace fields or changes to data directories, session identity, font choices or Agent lifecycle. Compatible features target 0.7.0 under SemVer; the stable 0.6.0 tag and assets remain unchanged.

### Validation scope

- Governance, formatting, Clippy, 235 Rust tests and 20 Python tests pass. Real isolated ConPTY regressions verify scroll positions, mouse-input isolation and terminal preservation; Git tests cover file diffs and bounded reads. Native screenshots and six-terminal smoke evidence are recorded separately and do not claim real Agent model-turn acceptance.

## [0.6.0] - 2026-11-09

### Added

- Show commit history as a compact dot-and-line timeline. Hover for author, UTC time, message and file/line totals; display a commit icon and seven-character ID, while row and card controls copy the full commit ID.
- Click a commit to expand changed files, then click again to collapse. Handle root, empty and merge commits, explicitly comparing merges against their first parent. Read details on demand in the background and cancel old requests when directories change.

### Changed

- Share compact file rows between Changes and commits and align expanded file icons with commit text. Distinguish Markdown, code, JSON, configuration, scripts, media, PDF, archives and binary files with Microsoft Codicons glyphs.
- Keep reading status inside the existing refresh button without adding a row or shifting the list.
- Let healthy directory monitoring own automatic updates, reusing snapshots on prompts, focus and panel opens. Missing-watch fallback is action-driven and limited to once every two seconds; explicit refresh remains available. Ignore Git reflog, lock and object writes and coalesce edits using a 250 ms quiet window, capped at one second during sustained changes.
- Simplify quit confirmation to “Terminal sessions will close. You can resume conversations next time.” in both languages, and update native README images.

### Compatibility

- Preserve workspaces, session directories/order, fonts and running terminals. Commit details stay in bounded memory, with no new persisted fields, repository writes or Git-configuration changes.
- Git for Windows is still required, with six-second/2 MiB per-command limits. Display at most 500 commit files while totals cover all queried results. Binary files have no line counts; renames appear as deletion and addition.
- Compatible features added since 0.5.0 advance the minor version to 0.6.0 under semantic versioning. Isolated preview data directories are local acceptance fixtures; the stable program keeps its original default data directory.

### Verification scope

- Passed 229 Rust and 20 Python offline regressions, governance, formatting and Clippy. Coverage includes abbreviated display/full-ID copying, alignment at three zoom levels, stable loading layout, root/empty/merge commits, query limits, monitoring filters and refresh gating.
- Twelve native Git images cover Chinese/English, 100%/103%/114%/200%, JetBrains Mono/Hack, changes/expanded history/collapsed views and hover cards. Six-terminal smoke makes no model requests. The user accepted preview.3; see the release notes for stable installation-upgrade and artifact verification records.

## [0.6.0-preview.3] - 2026-11-09

Local preview for continued interface acceptance.

### Changed

- Show a Microsoft Codicons commit icon and seven-character abbreviated ID in commit hover cards; copy controls still copy the full commit ID.
- Simplify quit confirmation to “Terminal sessions will close. You can resume conversations next time.” with matching Chinese text.

## [0.6.0-preview.2] - 2026-11-09

Local preview for continued Git-panel acceptance.

### Changed

- Share compact file rows between Changes and expanded commits. Align file-icon left edges with commit text and distinguish Markdown, code, JSON, configuration, scripts, media, archives, PDF and binary files with Microsoft Codicons glyphs.
- Put reading status inside the existing refresh button instead of inserting a row or shifting the list.
- Let healthy directory monitoring own automatic refreshes. Prompts, focus and opening the panel no longer repeat full queries. If monitoring fails, action-driven fallback reads are limited to once every two seconds; explicit refresh remains available. Ignore Git reflog, lock and object writes and coalesce ongoing edits with a quiet window.

## [0.6.0-preview.1] - 2026-11-09

Local preview pending user acceptance; not a public release. Compatible features added since 0.5.0 target minor version 0.6.0.

### Added

- Show commit history as a compact dot-and-line timeline. Hover for author, UTC time, message and line totals; copy the full commit ID from the card or row.
- Click a commit to expand changed files, status and totals, then click again to collapse. Root, empty, merge and binary changes have explicit displays; merge changes compare against the first parent.
- Read details on demand in the background and cancel old requests on directory changes. Preserve terminals, working directories and font settings; reuse Microsoft Codicons for copy/file symbols.

### Verification scope

- Passed 226 Rust and 20 Python offline regressions, governance, formatting and Clippy, plus a final rerun of 16 Git-specific tests.
- The isolated native repository probe produces twelve Chinese/English captures covering zoom levels, changes/history/collapsed views and hover cards, with normal exit and owned PTY cleanup verified. Six-terminal smoke passed without model requests.

## [0.5.0] - 2026-11-09

### Added

- Add a Git workspace view for the active terminal directory: branch and line totals in the header, plus changed files and history reachable from the current HEAD in a collapsible, resizable right panel. Load 50 commits at a time, up to 300.
- Run read-only local Git queries in the background and coalesce Windows directory notifications, filtering ignored build files. Support prompt, focus and manual refresh, reject stale directory results on session changes and preserve running terminals during panel operations.

### Changed

- Share one header row for the name, path, branch and line totals. Follow the font selected in ai-terminal settings, inherit application text size and shorten long metadata to fit.
- Use the original Microsoft Codicons branch glyph, scaling with text. Preserve original font/mapping bytes, provenance hashes and the CC BY 4.0 license.
- Present red, green, yellow, blue, pink, purple and No color in one menu row. Draw a clear No color circle/slash; hovered and selected sessions share emphasized fills and text brightness, with no separate card outline in either sidebar layout.
- Establish ongoing semantic versioning. Compatible features added since 0.4.11 advance the minor version to 0.5.0; future releases classify their complete change range.

### Compatibility

- Keep the existing workspace, session names, directories, order and font preferences. Preserve readable/savable legacy teal/orange IDs while mapping them to blue/red. The Git panel defaults to collapsed for older records.
- Git views require an installed Git for Windows and display local data without modifying repositories, Git configuration or credentials. Binary, large and content-filter files and display limits have explicit counting boundaries. Content filters and missing-object downloads do not run automatically. See [Git panel](docs/git.en.md).
- Setup and portable ZIP continue sharing the same data directory. No system fonts are installed and user terminals are not stopped automatically. Existing public tags and release assets remain unchanged.

### Verification scope

- Automated regressions cover real Git net changes, untracked files, unborn/detached HEAD, branch history, pagination, notifications, filter isolation and output caps, plus session colors, single-row headers, settings-font inheritance and preserved ConPTY identity.
- Native Git captures check Chinese/English, 100%/103%/114%/200% zoom, JetBrains Mono/Hack, changes/history/collapsed panels and composite emoji. Six-terminal smoke uses synthetic lifecycle events without real model calls. See release notes for installer upgrades and final artifact digests.

## [0.4.11] - 2026-11-06

### Fixed

- Fix recursive launch when a public dispatcher such as Qoder resolves another alias through PATH and reenters the session shim. Exclude only this session's entry directory from CLI-child PATH, preserving the outer interactive shell, public launchers, original arguments, exit codes and a single lifecycle pair.
- Preserve user PATH, CLI installations and configuration. Hooks keep their existing absolute paths; running sessions are not terminated and trust is not accepted automatically.

### Verification scope

- A bounded regression reproduces recursion in old code and reaches the public alias after the fix. PATH coverage includes case, slashes, CJK/spaces and similar directories; both regressions run in normal test/ci. Governance, formatting, Clippy, 207 Rust and 20 Python tests pass.
- Both real qodercn/qoderclicn --version entries return 1.1.83, and native six-PTY smoke passes. These checks are separate from real model-turn acceptance; no model requests.

## [0.4.10] - 2026-11-06

### Added

- Add a per-user Windows Setup alongside the portable ZIP, with installation directory selection, Start menu entries, an optional desktop shortcut and uninstallation.
- Select five terminal fonts in Settings: JetBrains Mono (default), Cascadia Mono, Hack, and installed Consolas or Courier New. Options show only family names. Apply and save immediately; unavailable system fonts are identified and fall back to the default. Existing saved font choices are preserved.

### Changed

- Font changes preserve terminal and Agent processes. Chinese and emoji keep their system fonts; the four embedded styles and original native rendering parameters are retained.
- Installed builds continue using `%LOCALAPPDATA%/ai-terminal` for sessions/settings. Upgrades reuse the registered installation directory, with an explicit directory override taking priority. Uninstall deletes managed program files and preserves data and unrelated user files. Upgrade/uninstall checks busy files without terminating sessions automatically.
- Pin the NSIS toolchain source, version and digest, retain its original license, and use isolated registry keys, shortcuts and data directories for acceptance.
- Native smoke waits for all six fixed fixtures before capturing instead of counting an early blank screenshot as passing evidence.

### Compatibility and validation

- Pass governance, formatting, Clippy, 205 Rust and 20 Python regressions. The stable build runs isolated smoke with six real PowerShell PTYs and synthetic task events, without model requests.
- Inspect native captures of all five fonts at 100%/103%/110%/150%/200%. The user accepted font selection and the JetBrains Mono default. Existing sessions, working directories and explicitly saved font choices are preserved.
- Isolated installer acceptance covers fresh install, upgrade from 0.4.9, rejection of upgrade/uninstall while running, installed six-PTY smoke, uninstall preserving data/unrelated files, and registry cleanup. Page-by-page wizard interaction and cross-device upgrades still need practical acceptance.
- Automatic update checking and code signing are not integrated; existing Agent login, trust and permission boundaries remain.

## [0.4.9] - 2026-11-05

### Fixed

- Qoder automatic permission checks no longer falsely request attention. Correlate manual waits with tool IDs, reject delayed notices for settled tools, and preserve genuine questions and MCP waits.
- Reply correctly to private cursor-position queries so responses do not leak into TUI input. Use the correct inverted glyphs and paint order for wide-character block cursors.
- Full floating hints share native color-emoji rendering, with long-name wrapping, work-area positioning, no activation and mouse passthrough.
- Ignore temporary sizing, invisible, already discarded and unknown-screen layouts when resizing terminals; restrict main-terminal UI and background state processing to the root viewport.
- Fix intermittent stretched, overlapping or flashing text on Windows OpenGL by uploading the frame's vertices and indices before drawing, retaining buffer-capacity reuse.

### Changed

- Default to four original embedded Cascadia Mono faces: regular, bold, italic and bold-italic. CJK continues to use system Microsoft YaHei UI with natural native default rendering parameters.
- Bundle the original Cascadia SIL OFL 1.1 and font provenance, checking font identity and license completeness on build and archive verification. Include local protocol patches in source identity and third-party licensing records.

### Compatibility and validation

- Keep the fixed `%LOCALAPPDATA%/ai-terminal` session-data directory and existing names, directories, order and UI preferences. CLI login, trust and permission decisions remain with the user.
- Pass 201 Rust and 16 Python regressions, governance, formatting and Clippy; verify native six-PTY smoke, five typography scales and three full-hint scales.
- Capture 656 fixed-table frames at 100%/103%/110%/200% with identical fixed-region pixels and visible grids, including 512 consecutive captures at 103%. See the rendering-check document for reproduction images and scope.
- The user tested preview.5, reported no issues and authorized stable publication. Synthetic events, controlled graphics fixtures and real Agent use are recorded separately. Developer checks made no paid model requests and do not establish coverage of every CLI or long-duration interaction.

## [0.4.9-preview.5] - 2026-11-05

### Fixed

- Fix occasional stretched, overlapping or briefly flashing text on the Windows OpenGL path: upload the frame's vertices and indices before drawing in their original order, avoiding repeated overwrites of regions referenced by earlier meshes in the same paint call.
- Retain GPU buffer capacity reuse. Reusable CPU staging contains only current visible-frame geometry; textures, clipping, callback order and the selected fonts retain their behavior.

### Developer checks

- A fixed local file table and changing glyphs in another terminal region captured one corrupt frame on the old path; the same 48 comparisons on the new path had no pixel differences. Record this controlled reproduction separately from long-term acceptance in a real user session.
- Add regressions for cross-texture/callback index offsets, size overflow, repeated-frame clearing and raster independence from prior glyphs.

## [0.4.9-preview.4] - 2026-11-05

### Fixed

- Terminal sizing ignores measurement, invisible, already discarded and unknown-screen layouts; real window changes still resize ConPTY.
- Main-terminal drawing and background state processing are restricted to the root viewport, keeping floating/hint geometry and minimized state separate.
- Retain preview.3's selected Cascadia Mono plus Microsoft YaHei UI and native default font rendering parameters.

### Developer checks

- Add real-ConPTY layout-isolation regressions. Record single Qoder startup captures separately from full reproduction of the user's duplicate-page report; defensive regressions do not establish acceptance of every scenario.

## [0.4.9-preview.3] - 2026-11-05

### Changed

- Adopt the visually selected Cascadia Mono + Microsoft YaHei UI combination, retaining size and 0.4.8 native default rendering parameters; preview.1 GDI classic fitting stays reverted.
- Embed four original regular/bold/italic/bold-italic faces from Microsoft's official v2407.24 archive. No Latin font installation is needed; system CJK/emoji fonts are not copied.

### Packaging and checks

- Pin font archive, revision and per-file SHA-256; bundle the original SIL OFL 1.1 and provenance. Reject tampered fonts or declared fonts without provenance/licenses; old archives remain verifiable.
- Production UI and probes share the new defaults. Preference for the independent system-font sample and actual acceptance of this embedded version are recorded separately. Workspace directories and session format are unchanged.

## [0.4.9-preview.2] - 2026-11-05

### Fixed

- Revert preview.1 GDI classic stem fitting after visual user acceptance found it stiffer. Restore 0.4.8 native default rendering parameters; retain the accepted status, protocol, cursor and emoji fixes.

### Development checks

- typography_probe adds fixed-size comparisons with original antialiasing: Hack/Consolas/Cascadia Mono and Microsoft YaHei UI/Microsoft YaHei/DengXian, with interactive switching. It uses local fonts and fixed samples, without changing daily font/session settings or installing/copying system fonts.
- Default terminal fonts remain Hack/Microsoft YaHei UI. Candidate shape and clarity require visual user choice; passing regressions does not establish better appearance.

## [0.4.9-preview.1] - 2026-11-05

### Fixed

- Qoder automatic approval no longer reports false attention. Correlate manual permission waits by tool ID, reject delayed notices for settled tools, and preserve genuine questions/MCP waits.
- Add private cursor-position queries with correctly prefixed responses, allowing TUIs to recognize them; ordinary responses are unchanged.
- Floating hints share production color emoji rendering while retaining long-title wrapping, work-area placement, mouse passthrough and no activation.
- Correct wide-character block-cursor inversion and drawing order so the final Chinese input character is not obscured by a black block or adjacent backgrounds.

### Improved

- Keep font files and adjust native physical-pixel stem fitting for ordinary terminal text to improve small-size/fractional-scale clarity; emoji retains its color parameters.

### Compatibility and acceptance

- Ordinary/private query regressions, synthetic hooks, native screenshots and real model tasks are recorded separately. This preview does not claim complete long-running Agent acceptance. No automatic trust approval or paid model request.
- Daily startup retains the fixed `%LOCALAPPDATA%/ai-terminal` data directory and existing session directories; isolated probes do not migrate user data.

## [0.4.8] - 2026-11-05

### Added

- Kimi Code 2.5.0 native OSC 7501 lifecycle uses explicit root-session events for working, interaction/login waits, completion and failure; child Agents, message bodies and stale invocations are ignored.
- TRAE CLI 0.213.1 receives lifecycle hooks through invocation-scoped `-c` options, preserving CLI trust review and later user overrides.
- Community zcode-app-cli 3.17.2-44 / runtime 0.17.1 receives start, tool and completion events through a credential-free basic-settings snapshot, leaving user files and authentication unchanged.

### Fixed

- Floating hints use an owned native window for full names, Agent and status text beyond capsule bounds, with monitor-aware placement, scaling, long-title wrapping, mouse passthrough and no focus activation.
- ZCode shares the explicit hook-event reducer: start/tool execution shows Working, questions show Needs attention, Stop shows Completed and explicit failure shows Failed. Remove preview.2’s unconfirmed downgrade.

### Changed

- README support tables and icons cover six Agents. Refresh four native workspace/floating captures in Chinese and English; English examples, names and controls use English.

### Compatibility and upgrade notes

- Restart existing CLIs in the new version. Users review login, directory and hook trust in the CLI; no automatic authorization or model request is performed.
- Existing ZCode hooks, custom lists, MCP/plugins, unknown settings or explicit `ZCODE_CLI_SETTINGS_FILE` preserve the original configuration and skip integration. Only credential-free basic options are copied; provider/credential files are never opened. Snapshot settings changes last only for that invocation.
- Status reflects the last explicit notification. If ZCode emits no failure/interruption event, the previous state remains; terminal text, silence and timeouts are not used to infer results.
- The current enterprise TRAE CLI requires an Enterprise flagship account and PAT. Personal subscriptions and third-party model API keys do not replace login; remote services cannot be assumed to execute local hooks.

### Verification

- 190 Rust and 14 Python regressions, governance, formatting and Clippy pass. The optimized release passes six-PTY smoke, owned-process cleanup, bilingual main-image captures and native floating-hint checks.
- Native hints cover 100%/142%/200% zoom, long titles, no activation, mouse passthrough and hiding on leave. Real startup checks cover Kimi directory-trust notifications, ZCode basic-settings snapshot/TUI and the TRAE login page. After actual ZCode use, the user requested direct hook-state display. Development made no model requests in this run and does not claim real failure/interruption-turn coverage for every CLI.

## [0.4.8-preview.2] - 2026-11-05

### Fixed

- Floating-bar hover hints use an owned native window to display the full name, Agent and status beyond capsule bounds, with monitor-aware placement, scaling and long-title wrapping.
- Community ZCode shows Status unconfirmed with a hollow gray marker after submission when reliable model-failure/interruption end events are unavailable, avoiding an indefinite working animation. Explicit completion, failure and process exit still update the result.

### Compatibility and limits

- Terminal error text, silence and timeouts are not used to infer results. Inspect errors in this ZCode version inside the CLI. Existing processes must be restarted in the new preview.
- Clarify the TRAE enterprise CLI’s flagship account/PAT prerequisite and bilingual status guidance. This local preview is not a stable publication.

### Verification and upgrade notes

- 191 Rust and 14 Python regressions, governance, formatting and Clippy pass. The final optimized build passes six-PTY smoke, owned-process cleanup and native screenshot checks.
- Native hints cover 100%/142%/200% zoom, full Chinese/English and long titles, mouse passthrough, no activation and hiding on leave. Missing ZCode end events use synthetic metadata; real error-turn acceptance remains with the user. No model request was made.

## [0.4.8-preview.1] - 2026-11-04

### Added

- Native OSC 7501 lifecycle for Kimi Code 2.5.0: explicit root events drive work, interaction/login waits, completion and failure. Child records, message bodies and stale invocations are ignored.
- Invocation-scoped `-c` lifecycle hooks for TRAE CLI 0.213.1, preserving CLI trust review and later explicit overrides.
- Start, tool and completion hooks for community zcode-app-cli 3.17.2-44 / runtime 0.17.1 through a credential-free basic settings snapshot, preserving original user files and authentication.

### Improved

- Refresh both native README workspace and floating-bar images with six Agents. The English README uses separate English UI, synthetic content and names.
- Status connection help explains each transport, configuration boundary and user trust step.

### Compatibility and limits

- Existing ZCode hooks, custom lists, MCP/plugin definitions, unknown settings or explicit `ZCODE_CLI_SETTINGS_FILE` skip automatic integration and keep the original configuration. Changes within a basic settings snapshot last only for this invocation; providers, credentials and custom commands are not copied. Upstream lacks reliable approval-wait, failure and interruption events, so these states may not update immediately.
- Restart existing CLIs to apply integration. This preview does not log in, approve trust or request models automatically. Real account/model-turn acceptance remains with the user; this is not a stable release.

### Validation and upgrade notes

- 187 Rust and 14 Python tests, governance, formatting, Clippy, optimized build and six-PTY native smoke passed. All four final native Chinese/English workspace/floating-bar captures were inspected.
- Real Kimi reported native permission status on the workspace-trust page. The final ZCode build verified its basic settings snapshot, TUI startup and return to PowerShell. TRAE reached its login page and was cancelled. No model prompts or trust approvals were submitted; these checks are not real model-turn acceptance.

## [0.4.7] - 2026-11-04

### Added

- Recognize Kimi Code (`kimi`), ZCode (`zcode`) and TRAE CLI (`traecli`) public entries in managed shells, showing their avatars and restoring the current shell on exit. Discovery keeps the exe/cmd/bat order and stale standard-npm-launcher checks.
- On first launch with the default data directory, create `ai-terminal.lnk` on the Desktop targeting the current program. The app attempts once and startup continues if creation fails; `--data-dir` with a non-default directory, isolated smoke runs, or a failed workspace load never create it, and a user-deleted shortcut is not recreated.

### Changed

- Use verified official Kimi Code, ZCode and TRAE product icons, with pinned provenance and per-file license declarations. Packages include icon provenance, available original licenses and bilingual third-party notices.

### Fixed

- Release retired atlas pages even when later frames only hit the glyph cache, while preserving texture lifetimes for shapes recorded in the same frame.
- The native glyph atlas no longer keys cached tiles by foreground/background color. Animated TUI gradients, blinking and per-frame recoloring reuse the same glyphs instead of rapidly filling the atlas and rebuilding it wholesale; a full page now retires only the oldest page and keeps its texture handle until a later frame, reducing terminal garbling and flicker.

### Compatibility and boundaries

- Kimi Code, ZCode and TRAE CLI provide identity and launch/exit recognition only in this release; session-scoped task events are not integrated. The manager does not copy or edit user/project hook configuration or infer task status from output/process existence. ZCode was tested with the community zcode-app-cli 3.17.2-44 (runtime 0.17.1), not as acceptance of Z.ai's official standalone CLI.

### Verification and upgrade notes

- Passed 181 Rust and 14 Python regressions, governance, formatting, Clippy, the optimized build and six-session native smoke. Native captures verified actual startup, avatars and return to PowerShell for Kimi Code 2.5.0, community zcode-app-cli 3.17.2-44 / runtime 0.17.1, and TRAE CLI 0.213.1 public. Kimi was cancelled at directory trust and TRAE at login; no trust approval or model prompt was submitted.
- The bilingual README now lists six Agents, matching production-rendered icons, launch commands and task-status boundaries. Extract the whole new ZIP; it includes icon provenance, available original licenses and bilingual third-party notices.
- Actual first-run Desktop creation, real model tasks, Windows 10 and sustained workload remain outside this release's new checks. Startup captures and offline fixtures do not establish those acceptance results.

## [0.4.6] - 2026-11-04

### Added

- Support Qoder CN CLI's `qodercn`/`qoderclicn` entries, avatar, lifecycle hooks, conversation recovery, drag selection and image paste. Resolve native/npm installs and preserve explicit user `--settings`, global configuration and directory trust.

### Fixed

- Codex launched through an absolute path, alias or `--remote … resume …` can establish its avatar and update state from explicit native notifications. Restore shell identity at its prompt and support repeated invocations. Hidden sessions still consume notifications in background logic, without inferring state from content or changing resume arguments or saved conversation IDs.

### Upgrade notes and verification boundaries

- Use the updated manager binary for already open windows; the CLI still owns login, trust and models. Record Qoder's offline synthetic lifecycle, real startup and user preview acceptance separately. This release does not automatically accept trust or send paid model requests.
- Passed 168 Rust and 13 Python regressions, governance, formatting, Clippy, Release smoke, real Codex 0.166.0 absolute-path remote startup and seven synthetic Qoder state captures. A fake CLI in a real ConPTY covers resume arguments and repeated invocation. Startup captures are not real model-task acceptance; long-duration load and Windows 10 retesting were not run.
- The user separately confirmed that the Qoder CN preview and recovery of an existing Codex conversation work correctly and authorized release. User acceptance is recorded separately from the developer's synthetic/startup checks above.

## [0.4.6-preview.1] - 2026-11-04

Local feature preview; not a published release.

### Added

- Support Qoder CN CLI's `qodercn`/`qoderclicn` entries, avatar and explicit lifecycle status. Exit restores the current shell; keep native terminal interaction, drag selection and image paste.
- Inject metadata-only hooks with session-scoped `--settings`, preserving explicit user settings, global/project configuration and directory trust. Resolve native executables and npm launchers and preserve resume arguments.

## [0.4.5] - 2026-11-04

### Changed

- Preserve Codex's shared server and `← for agents` by default. Explicit native OSC 7501 lifecycle from the current terminal updates status, including hidden sessions. Explicit `codex --no-daemon` retains the legacy hook integration.
- Show a full session card at the pointer's original grab point while the list makes space. Release commits the order; Escape or release outside cancels. Holding a card at an overflowing list's edge scrolls further. Hide hover tooltips during dragging so they do not cover the card.

### Fixed

- Treat failure red dots and completion green dots as unread badges: viewing clears them from the sidebar and floating rail while retaining the failed/completed state. Record unread state for startup failures and abnormal process exits too.
- Give adjacent narrow Claude mode badges equal visual widths, fixing mismatched double-triangle sizes. Preserve isolated badges, combined emoji and VS15 text presentation.
- Normalize bilingual document digests as UTF-8/LF text, preventing false governance failures after Windows checkout or editor line-ending conversions.

### Upgrade notes and verification limits

- Native lifecycle and agents navigation were checked with Codex 0.166.0. Older CLIs without native events can use `codex --no-daemon` and review compatibility hooks in `/hooks`; that mode has no shared agents entry. Existing CLIs must be exited and relaunched to use the new integration; the manager does not restart sessions or alter user configuration automatically.
- Codex owns shared background tasks. Closing the manager reaps only its terminals and helpers; tasks in the shared server may continue running.
- Passed 161 Rust and 13 Python regressions, governance, formatting, Clippy, Release smoke and native UI captures; the user accepted the local preview. Synthetic lifecycle, real CLI navigation and actual model tasks are recorded separately. No paid model turns, long-duration load measurements or remote Windows 10 retest were run for this release.

## [0.4.5-preview.2] - 2026-11-04

Local feature preview; not a published release. Includes preview.1's native Codex status and mode-badge fixes.

### Changed

- Show a full session card at the pointer's original grab point during reordering, with a live destination gap. Commit on release; Escape or release outside the list cancels. Holding a card at an overflowing list's edge scrolls further.

### Fixed

- Treat failure red dots and completion green dots as unread badges: viewing clears them from the sidebar and floating rail while retaining the failed status. Record unread state for startup failures and abnormal process exits as well.

## [0.4.5-preview.1] - 2026-11-03

Local feature preview; not a published release.

### Changed

- Preserve Codex's shared server and `← for agents` by default, updating status from explicit OSC 7501 lifecycle in the current terminal. Explicit `codex --no-daemon` retains the legacy hook integration. Codex owns shared background tasks.

### Fixed

- Use equal visual widths for adjacent narrow mode badges, fixing mismatched sizes in Claude's double-triangle indicator; isolated badges can still use following padding for a complete glyph.

## [0.4.4] - 2026-11-03

### Improved

- Prefilter, cache and pixel-align Agent avatars at their physical display size for sharper thin strokes and zoomed rendering. Refresh the README with native high-resolution captures using synthetic, private-data-free content.
- Refresh session colors, selected borders and status brightness. Match collapsed-rail settings/new/expand controls to session-avatar size and balance expanded-card side insets.

### Fixed

- Stop collapsed-sidebar jitter near the overflow threshold. Fixed square tiles keep row height independent of scrollbar visibility; the scrollbar disappears when the pointer leaves.
- Correct old-monitor nudges, flicker, abnormal resizing and mouse-anchor jumps during mixed-DPI main/floating-window dragging. Native movement follows the OS-suggested rectangle; extra floating-size repairs wait until release.
- Separate floating-position observations from placement commands to prevent snapback, stretched containers and clipped avatars, while retaining zoom centering, up to ten visible sessions and drag browsing.
- Fit complete native emoji tiles, improving Claude manual-mode badges and narrow-emoji clipping while preserving composed clusters and text-presentation selectors.

### Upgrade and verification scope

- Fully extract the Windows x64 ZIP and keep both EXEs with conpty.dll/OpenConsole.exe. Existing session data remains compatible and user-level CLI settings are unchanged.
- Offline regressions, native smoke and two-monitor DPI/zoom/sidebar checks passed; the user confirmed physical cross-monitor dragging locally. This release did not repeat remote Windows 10 hardware acceptance or real-model turns; older evidence is not presented as current testing.
- Retain Codex independent mode and accurate status indicators under the current tradeoff. The shared `for agents` entry remains deferred.

## [0.4.4-preview.4] - 2026-11-03

Local repair preview, not a stable release; the date identifies this preview build.

### Fixed

- Correct the winit 0.30.13 path that repeatedly pushes Windows native drags back across mixed-DPI monitors. Apply the OS-suggested rectangle directly for both main and floating windows, addressing flicker, resizing and mouse-anchor jumps.
- Pause additional floating-window size repairs during native movement and reconcile after release. Extend the two-window probe to keep move state active across DPI boundaries and compare suggested/actual rectangles and recursive transitions.
- Keep equal space on both sides of expanded-sidebar cards while retaining the scrollbar beside the divider and the compact collapsed rail.

## [0.4.4-preview.3] - 2026-11-03

Local repair preview, not a stable release; the date identifies this preview build.

### Fixed

- Separate floating-window position observations from placement commands so a cross-monitor move is not pulled back to an old position. Reconcile the client area from that window's native DPI/size events to prevent stretched containers and clipped avatars, without idle polling.
- Give collapsed-sidebar settings, new-terminal and expand controls the same circular surface, glyph size and square tile as session avatars, with tighter vertical spacing.
- Add native two-monitor movement, position retention after movement, oversized-client recovery, zoom and close/reopen checks. Automated probes do not replace physical mouse-drag acceptance.

## [0.4.4-preview.2] - 2026-11-03

Local repair preview, not a stable release; the date identifies this preview build.

### Fixed

- Stop continuous collapsed-sidebar jitter caused by row geometry and scrollbar visibility influencing each other. Session tiles remain 44×44 logical pixels; scrollbar visibility no longer changes row height.
- Add multi-frame, zoom, hover, and idle-repaint regressions near the overflow threshold, plus native-window geometry and screenshot checks.

## [0.4.4-preview.1] - 2026-11-03

Local preview, not a stable release; the date identifies this preview build.

### Improved

- Refresh session colors and selected borders, and brighten working, attention, failure, and unread-completion indicators.
- Prefilter Agent avatars at their physical display size and cache the results, preserving thin strokes when reducing large source images.

### Fixed

- Keep collapsed-sidebar selection tiles square; hide the scrollbar when the pointer leaves the sidebar without changing its reserved gutter.
- Fit complete emoji into terminal cells, improving Claude mode badges and narrow emoji clipping.
- Reapply floating-window dimensions and position conversions using its own DPI when moving between monitors.

### Known limitations

- Keep Codex independent mode and accurate state indicators per the current decision. Shared `for agents` integration is deferred and is not a fix delivered in this preview.

## [0.4.3] - 2026-11-03

### Added

- A bilingual changelog with published-release summaries. Packaging checks the current version entry so new archives cannot omit release notes.

### Changed

- Session avatars follow the active shell when entering or exiting nested CMD, PowerShell, and Git Bash sessions.
- Sidebar scrollbars stay thin beside the divider, changing opacity on hover or scroll. Panel resizing and scrollbar dragging no longer compete.

### Fixed

- Git Bash loads system and user startup configuration while preserving prompts, aliases, and completion. Portable/registered installations are discovered, with an explicit PowerShell/CMD fallback when unavailable.
- Codex/Claude Code text supports ordinary left-drag selection followed by Ctrl+C to copy. Without a selection, Ctrl+C still interrupts; clicks and application scrolling remain available.
- Bundled, pinned Microsoft-signed console components address missing fullscreen and mouse control information with the older Windows 10 console runtime.
- Native captions remain dark under a light system theme and retain that policy after theme notifications. [#13](https://github.com/FengLP5263/ai-terminal/issues/13)
- Discovery continues past standard npm launchers with missing targets to find a working Codex/Claude entry. Custom scripts retain precedence and global PATH is unchanged. [#11](https://github.com/FengLP5263/ai-terminal/issues/11)

### Upgrade and verification scope

- On Windows x64 (Windows 10 1809/build 17763 or later), extract the complete ZIP and keep `ai-terminal.exe`, `ai-terminal-hook.exe`, `conpty.dll`, and `OpenConsole.exe` together. Rust, Python, and Electron are not required to run it.
- Windows 10 22H2 and the local Windows environment passed native checks and user preview trials. Regression coverage includes 125%, 150%, and 151.13608% zoom, captions, selection, the sidebar, and the floating window.
- The original high-zoom composer trigger has not been reliably reproduced, although current regressions and user trials passed. [#12](https://github.com/FengLP5263/ai-terminal/issues/12) remains tracked; synthetic responses are not real multi-turn Agent acceptance. See the [verification record](docs/windows10-compatibility.en.md).

## [0.4.2] - 2026-11-02

### Changed

- Reuse Windows OpenGL buffers and reduce repeated rendering/input work during long sessions.
- Save and close owned sessions in the background to improve responsiveness when exiting with multiple sessions.

### Fixed

- Address memory growth and input lag on some devices, and stale composition state after IME focus changes.
- Refine settings/rename dialogs and record graphics-patch provenance and licenses.

## [0.4.1] - 2026-11-02

### Changed

- Improve layout when moving between displays with different scaling; refresh bilingual READMEs, screenshots, and setup guidance.

### Fixed

- Clear unread completion markers when viewed; reduce false Codex/Claude attention signals during automatic approval and related flows.
- Request dark native captions; further Windows 10 fixes are included in 0.4.3.

## [0.4.0] - 2026-11-01

### Added

- Settings for automatic system language or manual Simplified Chinese/English selection.
- An optional always-on-top session rail with avatars and status; ten visible sessions, with dragging to reach more.

### Changed

- Scale and center the floating window on the current display, handle different DPI settings, and use the approved application icon consistently.
- Derive state from lifecycle notifications and actual process exits, without guessing completion from quiet output.

## [0.3.7] - 2026-11-01 (prerelease)

### Fixed

- Restore Codex's native fullscreen TUI, startup screen, bottom composer, and task notifications; improve Claude application scrolling.
- Restore native Codex/Claude image paste, prevent inherited stale managed launchers, and include dependency/license inventories.

## [0.3.4] - 2026-11-01 (prerelease)

### Added

- Shell-first sessions with PowerShell, CMD, Git Bash, recent directories, and Agent avatars identified from launch commands.
- Session colors, dividers, colorful emoji names, and the B stacked-session application icon.

### Fixed

- Prevent wheel input from navigating input history and improve public CLI discovery across devices.

## [0.2.1] - 2026-10-30 (prerelease)

### Added

- First public preview: multiple Agent sessions, status indicators, reordering, renaming, collapsible sidebar, and whole-window zoom.
- Windows-native text, Chinese/color emoji, and saved session metadata and UI preferences.

[0.20.1]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.20.1
[0.4.3]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.4.3
[0.4.2]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.4.2
[0.4.1]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.4.1
[0.4.0]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.4.0
[0.3.7]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.3.7
[0.3.4]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.3.4
[0.2.1]: https://github.com/FengLP5263/ai-terminal/releases/tag/app-v0.2.1
