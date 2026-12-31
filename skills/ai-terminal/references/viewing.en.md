# Files, Git and media viewing

[简体中文](viewing.md) | English

Requires native_controls. These commands address the GUI's selected session/project. Inspect active using `workspace show`, then explicitly `session activate <UUID>` if needed. `current` still means the caller and does not implicitly select a project for file commands.

Check `instance capabilities` first. If `web_tabs` is missing, report that the manager needs an update. `web open [URL]` creates a tab and focuses a blank address bar when no URL is supplied. Use HTTP(S) addresses without credentials. For trusted local HTML explicitly requested by the user, also check `web_local_html` and request a manager update if missing. Use `web open "C:\demo\页面.html"` or `web navigate "file:///C:/demo/页面.html"`. Absolute paths outside the project work. Verify the encoded `file:///` address and `ready` state with `web show`. `web list` returns tab IDs, titles and active flags in the selected session. `web select ID` switches tabs and `web close [ID]` closes the specified or active web tab.

`web navigate URL`, `web back`, `web forward` and `web reload` act on the active web tab. After a request is accepted, use `web show` to check `id`, `url`, `title`, `can_go_back`, `can_go_forward` and `state`. States include `blank`, `loading`, `ready`, `failed` and `unavailable`. Wait for navigation when loading and check the system WebView2 Runtime when unavailable. Missing tabs return `not_found` and invalid addresses return `invalid_url`. The CLI does not read page contents.

Page zoom requires `web_zoom`. Use `web zoom 125` to set the active page to 125% (range 25–500). Reset with `web zoom 100`. Check `zoom_percent` in `web show`.

`web clear-address` requires `web_clear_address`. It clears and focuses the address field while keeping the page open. In the background, the field stays empty and receives focus when the window returns to the foreground. Check `address_empty` and `url` with `web show`.

Files and Git diffs share one read-only preview tab per session. Check `capabilities.preview_tabs=true` with `ai-terminal-cli instance capabilities` first. Verify the path and `preview_tab` with `file show` or `git diff`. Use `ai-terminal-cli file pin` or `ai-terminal-cli git pin` to keep the selected tab, just like a double-click. Check `editing` in `file show` after loading. Editable files open in the source editor. Use `file source` and `file preview` to switch views for Markdown, HTML and pinned text SVGs. Raster images, PDFs and diffs stay read-only. A mismatched tab returns `not_found`. On older managers, skip pinning and use their existing open behavior.

When history ends, `git more` returns `queued=false`. Use a loaded commit or working tree change for `git inspect` and `git open-diff`. A rejected request leaves the previous diff open. Check its path and revision before acting on any block.

With `capabilities.word_wrap=true`, use `file wrap --enabled true` or `file wrap --enabled false` for the current text view. Alt+Z toggles the same option. Check `document.word_wrap` in `file show`. It is `null` for unsupported views. Editable SVG source also supports wrapping.

With `capabilities.json_preview=true`, opening a complete JSON file within preview limits returns `document.kind=json` and `document.source=false` in `file show`. Use `file formatted` to read the full formatted listing and `file folds` to list ranges with `line`, `end` and `collapsed`. Both accept `--offset 0 --limit 100`. Use `file fold --line 2` or `file unfold --line 2` with a one-based formatted header from the list. Folding only affects display. Switch with `file source` and `file preview`. `file read` always reads the source page and works as a fallback for older managers. Neither query stores its result in the operation receipt cache.

With `capabilities.animated_images`, `file open --path RELATIVE` automatically plays animated GIF, WebP and APNG files in the active image tab. Read `document.animation` in `file show` for `state` (`loading`, `playing`, `finished` or `failed`), `frame` and `iteration` (both start at 1). A static image returns `null` after detection. Older managers may omit the field.

When `instance capabilities` reports `capabilities.html_interactive_default=true`, `file open` and `file preview` run supported HTML with scripts and network access. Open only trusted pages. Use `file show` to read `document.html_preview`. It can be `pending`, `starting`, `interactive`, `stopped`, `unavailable` or `source`. Use `file source` to end the preview. Older managers may require a manual start and omit the status. With `html_preview_stop`, `file stop-preview` stops the HTML tab across tab and session switches. Use `file preview` to restart. On older managers, use `file source` to leave the interactive view.

Tab widths follow titles and short Git revisions. For automation use full relative paths and full commit IDs. Use `file close` or `git close-diff` to close the active file or diff.

```powershell
ai-terminal-cli project show
ai-terminal-cli file list --path src --offset 0 --limit 100
ai-terminal-cli file expand --path src
ai-terminal-cli file collapse --path src
ai-terminal-cli file collapse-all
ai-terminal-cli file refresh
ai-terminal-cli file open --path README.md
ai-terminal-cli file show
ai-terminal-cli file read --offset 0 --limit 100
ai-terminal-cli file source
ai-terminal-cli file preview
ai-terminal-cli file next
ai-terminal-cli file previous
ai-terminal-cli file first
ai-terminal-cli file reload
ai-terminal-cli file close
```

Use `ai-terminal-cli file open --path docs/sample.pdf` to open a project PDF. Wait for `file show` to finish loading and verify that `document.kind` is `pdf`. Navigate and zoom in the native window. Text pagination commands do not extract PDF text.

Paths are relative to project show's root; absolute paths inside that root are accepted. Parent traversal, outside paths and links/junctions are rejected. Viewed scripts are never executed. Open/refresh/page commands enqueue work; query show/list after loading=true settles, without recreating objects. Check error: finished loading is not necessarily success.

Directory caches hold at most 1,000 entries per level and 64 directories. Respect partial and next_offset; do not claim a complete project enumeration when truncated. file read returns only the current bounded text page's lines. --offset/--limit address page-local indices, with next_offset for response pagination. Responses hold at most 200 items and about 256 KiB of serialized items. Use next/previous for larger files; show exposes byte offset, first line, total bytes and page availability. Do not repeatedly read entire files to poll status. Use `file source` and `file preview` to switch modes for Markdown and HTML documents. Check `file show` for `kind` equal to `html` before switching an HTML file. `file close` returns `unsaved_file` while a file has unsaved changes or a save is in progress. The user resolves the edit in the file tab.

```powershell
ai-terminal-cli image fit
ai-terminal-cli image original
ai-terminal-cli image zoom --percent 200
ai-terminal-cli media status
ai-terminal-cli media volume --percent 0
ai-terminal-cli media play
ai-terminal-cli media pause
ai-terminal-cli media seek --seconds 1.5
```

Open the appropriate image/audio/video first. Image zoom is 5–800%. Media initially pauses; wait while duration_seconds is null. Volume is 0–100; seek cannot exceed duration. Playback uses verified local paths and the native Windows player, without remote URLs, playlists or a browser. Missing decoders fail explicitly. Closing a file or switching sessions releases playback resources. Managers with session preview restoration return paused at the saved position. `media status` may report `loading=true` while restoring.

```powershell
ai-terminal-cli git status
ai-terminal-cli git files --offset 0 --limit 100
ai-terminal-cli git history --offset 0 --limit 50
ai-terminal-cli git more
ai-terminal-cli git inspect --commit <FULL_SHA>
ai-terminal-cli git commit
ai-terminal-cli git open-diff --path src/main.rs
ai-terminal-cli git open-diff --path src/main.rs --commit <FULL_SHA>
ai-terminal-cli git diff --offset 0 --limit 100
ai-terminal-cli git close-diff
ai-terminal-cli git refresh
```

Viewing commands share background Git snapshots and leave the file and index unchanged. SHAs require all 40/64 hex characters. inspect/open-diff return queued; inspect commit/diff loading/error next. Missing inspection objects do not fabricate data. History next_offset paginates the current snapshot; explicitly more when more_history=true. Existing partial/omitted_files limits remain. Commit messages beyond 32,768 characters set message_truncated=true; use Git itself for raw access. Distinguish not_repository from an empty repository.

When the manager supports `git_diff_base`, a loaded historical `git diff` reports the full IDs of the comparison base and selected commit in `base_commit` and `source.Commit`. A merge uses its first parent. The base is `null` for a root commit and the field is absent for working tree changes. With an older manager, run `git inspect --commit <FULL_SHA>`, query `git commit`, verify `commit.id` and use `commit.parents[0]` as the base if present.

### Block operations

Check `instance capabilities` for `capabilities.git_blocks=true`. Older managers can still display diffs. Require an explicit request for a change. Viewing a diff alone grants no permission to write.

1. Open a working file with `git open-diff --path src/main.rs`. Query `git diff` and `git blocks` until `loading=false` without errors. Check the path, revision and line ranges in `blocks.items`. IDs start at 1. Stop if no blocks are available.
2. Follow `index_action` to stage or unstage. A null value means the index cannot be changed independently for that block. Restore replaces the working block with HEAD and preserves the index. With `new_file=true`, it deletes the working file. Only use `--force` after the user authorizes discarding those edits.
3. After `queued`, query `git blocks`. Match the path, revision, ID and action in `block_result`, wait for `pending=false` and check `error`. Read the current revision before another operation. Review the new diff on conflict.

```text
ai-terminal-cli git blocks --offset 0 --limit 100
ai-terminal-cli git stage-block --block 1 --revision <TOKEN>
ai-terminal-cli git unstage-block --block 1 --revision <TOKEN>
ai-terminal-cli git restore-block --block 1 --revision <TOKEN> --force
```
