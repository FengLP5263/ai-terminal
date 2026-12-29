# Files, Git and media viewing

[简体中文](viewing.md) | English

Requires native_controls. These commands address the GUI's selected session/project. Inspect active using `workspace show`, then explicitly `session activate <UUID>` if needed. `current` still means the caller and does not implicitly select a project for file commands.

Files and Git diffs share one read-only preview tab per session. Check `capabilities.preview_tabs=true` with `ai-terminal-cli instance capabilities` first. Verify the path and `preview_tab` with `file show` or `git diff`. Use `ai-terminal-cli file pin` or `ai-terminal-cli git pin` to keep the selected tab, just like a double-click. Check `editing` in `file show` after loading. Editable files open in the source editor. Use `file source` and `file preview` to switch views for Markdown, HTML and pinned text SVGs. Raster images, PDFs and diffs stay read-only. A mismatched tab returns `not_found`. On older managers, skip pinning and use their existing open behavior.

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

Directory caches hold at most 1,000 entries per level and 64 directories. Respect partial and next_offset; do not claim a complete project enumeration when truncated. file read returns only the current bounded text page's lines. --offset/--limit address page-local indices, with next_offset for response pagination. Responses hold at most 200 items and about 256 KiB of serialized items. Use next/previous for larger files; show exposes byte offset, first line, total bytes and page availability. Do not repeatedly read entire files to poll status. Use `file source` and `file preview` to switch modes for Markdown and HTML documents. Check `file show` for `kind` equal to `html` before switching an HTML file. The native preview displays saved content without running scripts or fetching remote resources. `file close` returns `unsaved_file` while a file has unsaved changes or a save is in progress. The user resolves the edit in the file tab.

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
