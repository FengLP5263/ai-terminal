# egui_term upstream and local patches

With `capture_path_link` enabled, Ctrl+clicking an HTTP(S) link returns the target to the host for a web tab in the current session. Other schemes keep their existing behavior.

For a WeChat turn, input_revision detects intervening input without recording bytes. recent_rows reads up to 512 rows and 131,072 cells before Kimi submission and after completion, preserving the viewport and selection. The application checks the echoed prompt and final answer layout.

Unreleased support for Codex thread identifiers in native terminal titles. Preserve a full UUID or its truncated prefix alongside the optional conversation name and project after native identification. Resolve the identifier against the shared service in the host.

0.12.0-preview.5: terminal paste reads Windows CF_HDROP on demand with DragQueryFileW, quoting and space-separating paths when no text is available, ahead of image formats. No file bodies, attachment copies, clipboard changes or Enter are produced; bitmap images retain native CLI paste. Lists are bounded to 1,024 entries/65,536 UTF-16 units, falling back as a whole on invalid data. Attachment recognition belongs to the CLI.

[简体中文](UPSTREAM.zh.md) | English · [Original mixed-language record](UPSTREAM.md)

Source: https://github.com/kemokempo/egui_term

Revision: `31bbc7ab8503c9518fcee5717cfa29011e59f451`

License: MIT; original LICENSE preserved.

Unreleased: correct U+23F4..U+23F7 text triangles incorrectly classified as emoji. Claude's U+23F5 mode badges use normal text size and the ANSI foreground. Based on the [Unicode 17 Emoji property](https://www.unicode.org/Public/17.0.0/ucd/emoji/emoji-data.txt), genuine emoji and VS15/VS16 rules remain intact. A regression checks yellow glyph meshes; the native probe covers three zoom levels.

Local changes: viewport-only snapshots; 5,000-line scrollback; no background redraw; coalesced output wakeups; receiver-disconnect termination; per-child environment and Windows argument escaping; IME commits; keyboard focus independent of pointer; bracketed paste; live-grid selection copy; hidden-cursor support.

Color palettes and default key bindings are cached/shared. Rendering avoids per-cell mapping rebuilds, color-string clones and hex parsing. Theme OSC color queries are answered for CLI compatibility; IME candidate positioning is supplied. Terminal row height accounts for the CJK fallback face to avoid overlapping Chinese and Latin lines.

Input/display repair: stable widget identity; request focus only when needed (repeated focus cancels native IME); terminal owns Tab/arrows/Escape; suppress raw candidate keys during composition; never interpret literal Text events as key names. Round cell widths up; paint backgrounds before glyphs; retain combining marks and concealed cells; use native cursor shape, wide cursor positions and dynamic colors; clip drawing to the pane. Draw common box/block/quadrant glyphs as cell geometry to avoid seams.

0.1.2 typography: logical cell geometry is quantized to physical DPI pixels; ConPTY receives physical cell pixels; selection uses the same floating-point metrics. Glyphs share a baseline; terminal flags select real bold/italic, and placeholder-color galleys are reused across ANSI colors. The application embeds licensed Hack faces.

## 0.2.0: Clarity and size stability

- Pure black background and neutral gray text; font size, grid and baseline align to physical pixels. Compute line height using mixed glyph ink bounds and 1.2× font size so CJK fallback does not enlarge every line.
- Resize ConPTY only when rows, columns or physical cell size change; minor layout changes update only local layout. Ctrl+wheel was consumed locally by the host to update TerminalFont; normal scroll, IME and PTY input stayed available.

## 0.2.1: Native Windows text and whole-window zoom

- Host consumes Ctrl+wheel/plus/minus/0 in `raw_input_hook` to scale the whole egui window. TerminalFont may use a process-local font set. Windows uses DirectWrite layout and Direct2D/WIC atlas rasterization with system color fonts, without installing fonts.
- Chinese uses Microsoft YaHei UI; Chinese/Latin share baseline and physical alignment, with grayscale anti-aliasing to avoid RGB fringes.
- NativeFont caches up to 64 formats/metrics and eight 1024² atlases per context; the thread keeps at most two contexts. Rasterize on demand without background polling.
- Compose skin tones, ZWJ, and flags as Unicode graphemes while retaining original emulator coordinates. A VS16 heart followed by a space occupies two cells. Native tiles use actual background/cursor colors; insertion cursor draws after text.
- Release `TextRendererSession` in `on_exit` before window/COM teardown; Drop is backup. If Windows native rendering fails or on other platforms, retain epaint fallback, which does not imply color emoji support.

0.3.0: Forward `ai-terminal-cwd;` OSC title events to the host for generation-validated working-directory updates; other titles are not used to infer Agent identity or state.

0.3.2: Expose `TerminalFont::emoji_shape` to host name/edit fields, reusing the engine and bounded atlas with system Segoe UI Emoji for composed sequences. UI tiles retain PBGRA transparency and upload premultiplied colors; terminal opaque backgrounds retain their semantics. No new font-engine cache or background polling.

0.3.3: Normal wheel used `Term::scroll_display`, without generating ESC OA/OB for ALTERNATE_SCROLL+ALT_SCREEN. Real keyboard/pointer and Ctrl zoom remained; the Codex entry also used public `--no-alt-screen` for normal history. This was superseded by 0.3.7.

0.3.6: Route a separate MouseWheel command according to backend mode: standard SGR/traditional mouse wheel when MOUSE_MODE is enabled; local history otherwise. Shift forces local history; Ctrl/Command belongs to host zoom. Pointer position uses screen grid, at most 32 events per input; no synthetic arrows. Preserve smooth-point remainder and bounded history, selecting mouse protocol from current mode.

0.3.7: The host can enable `native_image_paste` for recognized coding CLIs. On Paste query only Windows image formats; forward Alt+V for CLI-owned image attachment. Text keeps bracketed paste/newline behavior. No pixel copy, temporary image, clipboard writes, or background query. Codex restored default fullscreen TUI without forced `--no-alt-screen`.

0.4.0: PTY metadata, exit and redraw events explicitly request ROOT viewport repaint. With a deferred floating status window, waking root logic cannot depend on the viewport currently being painted. Terminal I/O, hidden-output draining, mouse protocol and bounded history remain unchanged.

Managed Codex invocations: a bounded, session-scoped OSC 9 observer forwards only recognized attention-notification metadata; content is discarded. The read/write wrapper preserves the PTY stream and coalesces repeated notices. No ordinary output or bell is used to infer completion.

Input responsiveness: avoid duplicate grid snapshots on frames without input and skip unchanged resize locks. Queue input before waiting for the grid, and coalesce adjacent keyboard bytes within a bounded 64 KiB batch while preserving action order.

During the application exit confirmation, TerminalView can paint its last snapshot without acquiring the active terminal grid lock. Output continues to drain and the normal live view resumes if the user cancels.

IME focus recovery: clear unfinished composition when the native window or terminal loses focus, or focus is explicitly restored. Cancellation received while unfocused must not leave later keyboard input suppressed. Ordinary repaints preserve active composition. A real ConPTY regression covers cancellation during focus loss and typing/submission after returning.

Coding CLI drag selection: the host can enable set_drag_selection to prefer local selection for ordinary left drags under application mouse tracking. A 3-point threshold distinguishes a drag from a click; clicks forward a press/release pair on release. Shift forces local selection and other applications retain 1002/1003 drag reports; wheel routing is independent. Copying a selection sends no Ctrl+C to the PTY, while copying without one preserves interruption. Real ConPTY regressions cover normal/SGR mouse modes, clicks, drags, copying and interruption. Native selection screenshots do not overwrite the system clipboard.

Windows compatibility acceptance: publicly re-export Alacritty WindowSize for host probes to inspect final ConPTY rows/columns and physical cell dimensions. The host bundles pinned Microsoft conpty.dll/OpenConsole.exe beside its executable, using Alacritty's existing dynamic loading path; this patch does not alter its ConPTY protocol implementation.

Use DirectWrite ink bounds to center and size color emoji within the occupied terminal cells, including a single-column heart next to punctuation.

Unreleased: fit native emoji clusters into cell bounds instead of clipping their fallback line boxes; narrow pause/play badges may use following padding. VS15 keeps text presentation. Emulator coordinates, selection and bounded atlas ownership remain unchanged.

Native Codex lifecycle: recognized OSC 7501 state/app/kind metadata only, with a bounded 32-state ordered queue, coalesced wakeups and invocation-epoch rejection. PTY bytes remain intact; no prompt/activity text is stored. Adjacent narrow mode badges keep equal visual widths; only isolated badges extend into following padding.

Unreleased: native glyph atlas keys exclude foreground/background colors. Tiles rasterize a white mask and receive color from mesh vertex colors, so animated TUI gradients and per-frame recoloring no longer duplicate glyphs. A full atlas retires only the oldest page and keeps its texture handle until a later frame, preventing shapes recorded this frame from sampling an early-freed texture; the atlas is no longer cleared and rebuilt wholesale.

Unreleased retirement fix: run old-page cleanup before the glyph-cache hit return. Repeated cache hits in later frames now release retired textures; same-frame shapes retain valid handles. Native regressions verify both the texture free delta and same-frame shape references without adding polling or idle repaint.

0.4.8 preview: OSC 7501 observations retain explicit Codex/Kimi root identity alongside state, discard optional title/msg immediately and reject child IDs, duplicate/unknown fields and unrecognized apps. Deduplication includes app identity; the 32-event bound, invocation epochs and coalesced ROOT wakeup remain. The Codex-only drain accessor stays available; hidden-ConPTY regression verifies Kimi identity, body disposal and child filtering.

0.4.9: cell backgrounds precede two-cell block cursors and inverted glyphs use the actual cell background. Preview.2 reverts preview.1 GDI classic fitting to 0.4.8 native default rendering parameters, including color emoji. Bounded atlas, premultiplied alpha and nearest-neighbor sampling are unchanged.

Font comparison can select a system CJK family, still Microsoft YaHei UI by default. Recreate the native engine on family changes to avoid reusing another CJK face glyph cache; cache capacity is unchanged.

0.4.9-preview.3: the host defaults to four embedded Cascadia Mono faces with Microsoft YaHei UI for CJK. The renderer keeps default parameters without added stem fitting, sharpening or filters.

0.4.9-preview.4: TerminalView suppresses ConPTY resize during sizing/invisible/already discarded passes and when raw screen geometry is unknown or invalid. Input processing remains independent, and visible real-window resizing stays enabled. No history copy, polling or idle repaint is added.

0.7.0 preview: snapshots add O(1) history size and the backend provides clamped absolute local ScrollTo. A fixed-gutter viewport scrollbar consumes drag/track gestures locally, including release outside, without PTY mouse reports. Empty history/alternate screens hide it; 5,000-line retention, viewport-only copying and event-driven repaint remain.

Unreleased: recognize Codex 0.167 explicit OSC9 `Question:` asynchronous-question notifications alongside `Plan mode prompt:` through the existing bounded, invocation-scoped, coalesced-wakeup channel. Only the question kind is retained, never titles or question contents. Ordinary output, OSC2 titles and bells never imply a question. The host presents lifecycle and unread-question attention independently.

Unreleased terminal resize fix: on column changes, normal-buffer rows with a solid padded background receive a transient paint hint, including TUIs reserving the final column. One colored blank remains as an anchor; the remaining presentation padding becomes ordinary empty cells so narrowing does not wrap it into extra blank rows. egui_term extends only that background to the current terminal edge. Text, hard breaks, soft-wrap semantics, cursor coordinates and PTY identity remain intact. Inline highlights, mixed backgrounds, underlines and alternate screens do not expand; explicitly erasing or overwriting the leading cell clears the hint. No persistent settings, history copies, polling or input injection are added; the existing 5,000-line bound and resize events remain.

Unreleased scroll/input fix: generated terminal protocol replies, including standard and private cursor reports, enter the existing PTY I/O queue directly after parsing. The writer is initialized before the reader starts and bypasses ordinary state/title forwarding. Protocol bytes are neither rewritten nor deduplicated; user input is not scanned or filtered. Hidden terminals also respond. Windows ConPTY pipes re-arm readiness after each event batch. Buffered output posts another notification; an empty pipe atomically checks readiness and registers its waker, preventing a read-budget yield from losing the next output wake. Waker registration holds no lock acquired by its callback. Existing parse budgets, bounded pipes, 5,000-line history and hidden output draining remain; there is no idle polling or synthetic key input.

Unreleased: optional host observer receives the pre-paste viewport when an image is routed, including native Alt+V. The per-CLI image route can explicitly select Ctrl+V (ZCode); ordinary text/file paste and shell behavior remain unchanged. The vendor reads no image pixels and adds no extra keystrokes.

The opt-in paste observer now distinguishes a native bitmap from the exact raw CF_HDROP paths. Paths are still quoted and written unchanged; the vendor never opens file contents.

On a cache miss, the Windows rasterizer uses DirectWrite ink bounds to fit italic and bold italic CJK glyphs within their terminal cells. It shifts the glyph horizontally and reduces only its width if necessary, preserving height and baseline. Other overflowing non-ASCII glyphs still scale proportionally. Circled numbers scale around their natural vertical center. An isolated one-column circle may extend up to half a column into each adjoining plain, unselected space with the same background and no cursor. Consecutive circles share the same one-column sizing. Columns, cursor placement, selection and copying use the PTY grid, and glyphs retain the ANSI foreground color.

Terminal painting and grid resizing share the padded row background check. A solid background across the current row is painted up to the scrollbar, including when a TUI leaves the final cell empty to avoid autowrap. This paint preserves the actual grid, cursor coordinates and copied text.

The terminal history thumb keeps its normal gray on hover and drag, with a one-point corner radius. The three-point width and twelve-point input area are unchanged.

Terminal path patch. Hit-test visible underlined file paths, skipping wide-cell spacers and joining soft wraps up to 2,048 cells. Return a click to the host only if press and release match the same path. Drags still select locally. Other application mouse events and URL handling remain separate.
