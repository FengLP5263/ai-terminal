//! Read-only presentation adapter for recognizable, currently visible CLI composers.
//! No history scan, prompt retention, input injection or lifecycle inference.
use egui_term::{
    RenderCell, RenderableContent, TerminalColor, TerminalCursorShape, TerminalNamedColor,
    WindowSize,
};

use crate::model::Agent;

const MAX_ROWS: i32 = 128;
const MAX_DRAFT_CELLS: usize = 131_072;
// A structural bound derived from the largest inspected viewport and the
// minimum native marker length, not an arbitrary number of images.
pub(super) const MAX_MARKERS: usize = MAX_DRAFT_CELLS / 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Marker {
    pub id: u64,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Draft {
    pub markers: Vec<Marker>,
    pub cursor: usize,
    pub width: usize,
    pub selected: Option<u64>,
    // Viewport row identities, never retained composer text.
    pub rows: Vec<i32>,
}

impl Draft {
    pub fn ids(&self) -> Vec<u64> {
        self.markers.iter().map(|m| m.id).collect()
    }

    /// Claude and Qoder preserve attachment IDs after deletion. Codex compacts them.
    pub fn stable_ids(agent: Agent) -> bool {
        matches!(agent, Agent::Claude | Agent::Qoder | Agent::QoderCn)
    }

    /// Only on the first explicit image paste while a new Codex viewport is
    /// still drawing its editor/footer. No existing attachments may be visible,
    /// and no scrollback may exist. Do not display anything until the complete
    /// native composer confirms exactly the newly pasted label(s).
    pub fn startup_baseline(agent: Agent, content: &RenderableContent) -> Option<Self> {
        if !Self::fresh_viewport_without_markers(agent, content) {
            return None;
        }
        let size: WindowSize = content.terminal_size.into();
        let width = usize::from(size.num_cols);
        let last = content.cells.last()?.point.line.0;
        let candidate = content
            .cells
            .chunk_by(|a, b| a.point.line == b.point.line)
            .any(|row| row[0].point.line.0 >= last - MAX_ROWS && prompt(row, agent));
        candidate.then_some(Self {
            markers: vec![],
            cursor: usize::MAX,
            width,
            selected: None,
            rows: vec![],
        })
    }

    pub fn fresh_viewport_without_markers(agent: Agent, content: &RenderableContent) -> bool {
        if agent != Agent::Codex
            || content.display_offset != 0
            || content.history_size != 0
            || content.cells.is_empty()
            || content.cells.len() > MAX_DRAFT_CELLS
        {
            return false;
        }
        let size: WindowSize = content.terminal_size.into();
        let width = usize::from(size.num_cols);
        if !(12..=4096).contains(&width) {
            return false;
        }
        let mut markers = Vec::new();
        for row in content.cells.chunk_by(|a, b| a.point.line == b.point.line) {
            if parse_markers(row, 0, &mut markers).is_none()
                || !markers.is_empty()
                || row_contains(row, "[Image #")
                || row_contains(row, "[image:")
            {
                return false;
            }
        }
        true
    }

    pub fn read(agent: Agent, content: &RenderableContent) -> Option<Self> {
        Self::read_inner(agent, content, false)
    }

    fn read_inner(agent: Agent, content: &RenderableContent, strict: bool) -> Option<Self> {
        if agent.is_shell() || content.display_offset != 0 {
            return None;
        }
        let size: WindowSize = content.terminal_size.into();
        let width = usize::from(size.num_cols);
        if !(12..=4096).contains(&width) {
            return None;
        }
        // Ink-based Qoder draws its own caret in the editor; the actual VT
        // cursor can be hidden or parked on the footer. Its fenced trailing
        // composer is recognizable independently of the physical cursor.
        if matches!(agent, Agent::Qoder | Agent::QoderCn)
            && let Some(draft) = qoder_composer(content, width)
        {
            return Some(draft);
        }
        let cursor = content.cursor_point;
        let hidden = content.cursor_shape == TerminalCursorShape::Hidden;
        // Claude Code's Ink composer can hide/park the VT caret away from
        // the editor. Inspect the trailing fenced composer in that case.
        let reference_line = if agent == Agent::Claude && hidden {
            content
                .cells
                .iter()
                .rev()
                .find(|c| !c.cell.c.is_whitespace())?
                .point
                .line
                .0
        } else {
            cursor.line.0
        };
        if reference_line < 0 {
            return None;
        }
        let first = (reference_line - MAX_ROWS - 1).max(0);
        let last = reference_line + MAX_ROWS + 1;
        let begin = content.cells.partition_point(|c| c.point.line.0 < first);
        let end = content.cells.partition_point(|c| c.point.line.0 <= last);
        let rows: Vec<_> = content.cells[begin..end]
            .chunk_by(|a, b| a.point.line == b.point.line)
            .collect();
        let cursor_row = rows
            .iter()
            .position(|row| row[0].point.line == cursor.line)
            .unwrap_or(usize::MAX);
        if matches!(
            agent,
            Agent::Claude | Agent::Kimi | Agent::ZCode | Agent::Trae
        ) && let Some(draft) =
            fenced_composer(agent, &rows, width, cursor_row, cursor.column.0, hidden)
        {
            return Some(draft);
        }
        // Explicit remote input requires the complete native editor and footer.
        // The looser attachment-display fallback is never sufficient.
        if strict || hidden || cursor_row == usize::MAX {
            return None;
        }
        let start = (0..=cursor_row)
            .rev()
            .take(MAX_ROWS as usize)
            .find(|&i| prompt(rows[i], agent))?;
        // Qoder / Claude-style horizontal rules delimit the whole editable region.
        // Codex's shaded composer instead has a distinct continuous background.
        let fenced = start > 0 && border(rows[start - 1], width);
        let end = if fenced {
            (cursor_row + 1..rows.len())
                .take(MAX_ROWS as usize)
                .find(|&i| border(rows[i], width))?
        } else if agent == Agent::Codex {
            let bg = rows[start].first()?.cell.bg;
            if bg == TerminalColor::Named(TerminalNamedColor::Background) {
                // Some Codex terminal themes render the entire composer without
                // a background override. Require the live caret and the trailing
                // model/shortcut status separated by a blank line.
                return codex_plain_composer(&rows, width, start, cursor_row, cursor.column.0);
            }
            // Codex 0.173 renders the active composer as a padded shaded
            // rectangle: the prompt lives one row below its top.  Earlier
            // versions/themes start the shading at the prompt itself. Accept
            // bounded blank padding, but never a preceding shaded text row
            // (which could be a historical user message).
            let mut top = start;
            while top > 0 && rows[top - 1].first()?.cell.bg == bg {
                if !row_blank(rows[top - 1]) || start - top >= 3 {
                    return None;
                }
                top -= 1;
            }
            let after = (start + 1..rows.len())
                .take(MAX_ROWS as usize)
                .find(|&i| rows[i].first().is_none_or(|c| c.cell.bg != bg))?;
            if after <= cursor_row {
                return None;
            }
            after
        } else {
            return None;
        };
        if end <= cursor_row || end - start > MAX_ROWS as usize {
            return None;
        }
        // A second prompt inside a fenced region would mean we don't have a unique composer.
        if (start + 1..end).any(|i| prompt(rows[i], agent)) {
            return None;
        }
        read_region(
            &rows[start..end],
            width,
            (cursor_row - start) * width + cursor.column.0,
        )
    }
}

/// An ephemeral projection of the already-recognized editable region. Only
/// explicitly copied paths are queried; no text is stored in Previews/Draft.
pub(super) struct FileRegion {
    text: String,
    positions: Vec<(usize, usize)>,
}

impl FileRegion {
    pub fn read(draft: &Draft, content: &RenderableContent) -> Self {
        use egui_term::TerminalCellFlags as Flags;
        let mut text = String::new();
        let mut positions = Vec::new();
        for (i, &line) in draft.rows.iter().enumerate() {
            let start = content
                .cells
                .partition_point(|cell| cell.point.line.0 < line);
            let end = content
                .cells
                .partition_point(|cell| cell.point.line.0 <= line);
            let row = &content.cells[start..end];
            let first = row
                .iter()
                .position(|c| !c.cell.c.is_whitespace())
                .unwrap_or(row.len());
            let last = row
                .iter()
                .rposition(|c| !c.cell.c.is_whitespace())
                .map_or(first, |n| n + 1);
            // A CLI soft-wrap may leave unused columns at a hyphen or
            // whitespace. Preserve the row boundary, not guessed padding.
            // Only an explicitly pasted full path may traverse this boundary.
            if i > 0 {
                text.push('\n');
            }
            for cell in &row[first..last] {
                if cell
                    .cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                positions.push((text.len(), i * draft.width + cell.point.column.0));
                text.push(if cell.cell.c == '\\' {
                    '/'
                } else {
                    cell.cell.c.to_ascii_lowercase()
                });
                if let Some(chars) = cell.cell.zerowidth() {
                    for &ch in chars {
                        text.push(ch);
                    }
                }
            }
        }
        Self { text, positions }
    }

    pub fn positions(&self, path: &str) -> Vec<usize> {
        let needle = path.replace('\\', "/").to_ascii_lowercase();
        let Some(first) = needle.chars().next() else {
            return vec![];
        };
        let boundary = |ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '@' | '>');
        self.text
            .match_indices(first)
            .filter_map(|(start, _)| {
                if !self.text[..start].chars().next_back().is_none_or(boundary) {
                    return None;
                }
                let mut display = self.text[start..].chars().peekable();
                for expected in needle.chars() {
                    if display.peek() == Some(&'\n') {
                        display.next();
                        // Do not join separate paragraphs or blank rows.
                        if display.peek() == Some(&'\n') {
                            return None;
                        }
                        // Word wrapping may replace a genuine path space; a
                        // hyphen/path-component wrap does not insert one.
                        if expected == ' ' {
                            continue;
                        }
                    }
                    if display.next() != Some(expected) {
                        return None;
                    }
                }
                if !display.peek().copied().is_none_or(boundary) {
                    return None;
                }
                let index = self
                    .positions
                    .binary_search_by_key(&start, |&(byte, _)| byte)
                    .ok()?;
                Some(self.positions[index].1)
            })
            .take(MAX_MARKERS)
            .collect()
    }
}

fn row_blank(row: &[RenderCell]) -> bool {
    row.iter().all(|cell| cell.cell.c.is_whitespace())
}

fn trailing_status(rows: &[&[RenderCell]], words: &[&str]) -> bool {
    rows.iter()
        .any(|row| words.iter().any(|word| row_contains(row, word)))
}

fn codex_plain_composer(
    rows: &[&[RenderCell]],
    width: usize,
    start: usize,
    cursor_row: usize,
    col: usize,
) -> Option<Draft> {
    let end = (cursor_row + 1..rows.len()).find(|&i| row_blank(rows[i]))?;
    let last = rows.iter().rposition(|row| !row_blank(row))?;
    if last <= end
        || last - end > 4
        || end - start > MAX_ROWS as usize
        || !trailing_status(
            &rows[end + 1..=last],
            &[
                "GPT-",
                "gpt-",
                "for shortcuts",
                "for agents",
                "context",
                "permissions",
                "Permissions",
            ],
        )
    {
        return None;
    }
    if (start + 1..end).any(|i| prompt(rows[i], Agent::Codex)) {
        return None;
    }
    read_region(&rows[start..end], width, (cursor_row - start) * width + col)
}

fn fenced_composer(
    agent: Agent,
    rows: &[&[RenderCell]],
    width: usize,
    caret: usize,
    col: usize,
    hidden: bool,
) -> Option<Draft> {
    let footer_words: &[&str] = match agent {
        Agent::Claude => &[
            "shortcuts",
            "bypass permissions",
            "auto mode on",
            "plan mode on",
            "accept edits",
            "Shift+Tab",
            "shift+tab",
            "esc to interrupt",
        ],
        Agent::Kimi => &["context", "ctx", "model", "Model", "mode", "Ctrl", "ctrl"],
        Agent::ZCode => &["ctx", "model", "Model"],
        Agent::Trae => &["TRAE", "shortcuts", "Ctrl", "Tab", "model", "Model"],
        _ => return None,
    };
    let last = rows.iter().rposition(|row| !row_blank(row))?;
    let bottom = (0..last).rev().take(4).find(|&i| border(rows[i], width))?;
    let top = (0..bottom)
        .rev()
        .take(MAX_ROWS as usize + 1)
        .find(|&i| border(rows[i], width))?;
    if agent == Agent::ZCode {
        // ZCode renders pending attachments on a separate row above the top
        // editor rule; it can also move focus there for native deletion.
        // Attachment-selection mode inserts one native keyboard-help row
        // between the Images row and the editor's top border.
        let mut attachment_end = top;
        if top >= 2 && !attachment_row(rows[top - 1]) && attachment_row(rows[top - 2]) {
            attachment_end -= 1;
        }
        let mut attachment_start = attachment_end;
        while attachment_start > 0 && attachment_row(rows[attachment_start - 1]) {
            attachment_start -= 1;
        }
        let mut region = rows[attachment_start..attachment_end].to_vec();
        region.extend_from_slice(&rows[top + 1..bottom]);
        // Native ZCode renders an explicit › directly before the selected
        // attachment; in selection mode its physical caret is hidden on the footer.
        let mut selected = Vec::new();
        for (i, row) in rows[attachment_start..attachment_end].iter().enumerate() {
            let mut markers = Vec::new();
            parse_markers(row, i * width, &mut markers)?;
            for m in markers {
                let col = m.start - i * width;
                if row
                    .iter()
                    .find(|c| c.point.column.0 + 2 == col)
                    .is_some_and(|c| c.cell.c == '›')
                {
                    selected.push(m);
                }
            }
        }
        if selected.len() > 1
            || (attachment_end != top && selected.is_empty())
            || (selected.is_empty() && !trailing_status(&rows[bottom + 1..=last], footer_words))
        {
            return None;
        }
        let relative = if let Some(m) = selected.first() {
            m.start
        } else if (attachment_start..attachment_end).contains(&caret) {
            (caret - attachment_start) * width + col
        } else if (top + 1..bottom).contains(&caret) {
            (caret - top - 1 + attachment_end - attachment_start) * width + col
        } else {
            return None;
        };
        let mut draft = read_region(&region, width, relative)?;
        draft.selected = selected.first().map(|m| m.id);
        return Some(draft);
    }
    let in_editor = (top + 1..bottom).contains(&caret);
    if !(in_editor || agent == Agent::Claude && hidden) {
        return None;
    }
    let start = top + 1;
    if bottom - start > MAX_ROWS as usize
        || bottom == last
        || last - bottom > 4
        || !trailing_status(&rows[bottom + 1..=last], footer_words)
    {
        return None;
    }
    if !prompt(rows[start], agent) && !matches!(agent, Agent::ZCode | Agent::Kimi) {
        return None;
    }
    // The input panel must be the trailing fenced editor, not a historical
    // attachment or a trust/permission menu.
    if (start + 1..bottom).any(|i| prompt(rows[i], agent)) {
        return None;
    }
    // A parked hidden caret provides no deletion-position evidence.
    let relative = if in_editor {
        (caret - start) * width + col
    } else {
        usize::MAX
    };
    read_region(&rows[start..bottom], width, relative)
}

fn attachment_row(row: &[RenderCell]) -> bool {
    let mut markers = Vec::new();
    if parse_markers(row, 0, &mut markers).is_none() || markers.is_empty() {
        return false;
    }
    // The real ZCode attachment row includes an "Images" heading. Only
    // recognize the dedicated adjacent row, never an arbitrary history line.
    let first = markers[0].start;
    let heading: String = row
        .iter()
        .filter(|c| c.point.column.0 < first)
        .map(|c| c.cell.c)
        .collect();
    let heading = heading.trim();
    // Real ZCode uses its own label and selection hints/separators. Accept the
    // exact heading with punctuation, regardless of decoration after labels.
    if [
        "Images",
        "images",
        "Attachments",
        "attachments",
        "Pending images",
        "图片",
        "附件",
    ]
    .iter()
    .any(|word| {
        heading
            .strip_prefix(word)
            .is_some_and(|tail| tail.chars().all(|ch| !ch.is_alphanumeric()))
    }) {
        return true;
    }
    if !heading.is_empty() {
        return false;
    }
    row.iter()
        .filter(|c| c.point.column.0 >= first)
        .all(|cell| {
            cell.cell.c.is_whitespace()
                || "·•⋅│|,;".contains(cell.cell.c)
                || markers
                    .iter()
                    .any(|m| (m.start..m.end).contains(&cell.point.column.0))
        })
}

/// Recognize a numbered label that exactly spans two adjacent terminal rows.
/// Only inspect the label-sized suffix and prefix inside the recognized composer.
fn wrapped_number(
    row: &[RenderCell],
    next: &[RenderCell],
    width: usize,
) -> Option<(usize, Marker)> {
    if row.last()?.point.line.0 + 1 != next.first()?.point.line.0 {
        return None;
    }
    // TUI word wrapping can split "[Image #26]" at the space even
    // several columns before the edge, with continuation indentation.
    // Padding must not be part of a numbered label.
    let row_end = row.iter().rposition(|cell| !cell.cell.c.is_whitespace())? + 1;
    let next_start = next.iter().position(|cell| !cell.cell.c.is_whitespace())?;
    let suffix = &row[row_end.saturating_sub(27)..row_end];
    let at = suffix.iter().rposition(|cell| cell.cell.c == '[')?;
    let tail = &suffix[at..];
    if tail.iter().any(|cell| cell.cell.c == ']') {
        return None;
    }
    let end = next[next_start..]
        .iter()
        .take(28 - tail.len())
        .position(|cell| cell.cell.c == ']')?
        + next_start;
    let head: String = tail.iter().map(|cell| cell.cell.c).collect();
    let rest: String = next[next_start..=end]
        .iter()
        .map(|cell| cell.cell.c)
        .collect();
    let parse = |label: &str| {
        let digits = label.strip_prefix("[Image #")?.strip_suffix(']')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u64>().ok().filter(|id| *id < 1u64 << 63)
    };
    let id = parse(&format!("{head}{rest}")).or_else(|| parse(&format!("{head} {rest}")))?;
    Some((
        row_end - tail.len(),
        Marker {
            id,
            start: tail[0].point.column.0,
            end: width + next[end].point.column.0 + 1,
        },
    ))
}

fn read_region(rows: &[&[RenderCell]], width: usize, cursor: usize) -> Option<Draft> {
    if rows.iter().map(|row| row.len()).sum::<usize>() > MAX_DRAFT_CELLS {
        return None;
    }
    let mut markers = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some((split, mut marker)) = rows
            .get(i + 1)
            .and_then(|next| wrapped_number(row, next, width))
        {
            parse_markers(&row[..split], i * width, &mut markers)?;
            marker.start += i * width;
            marker.end += i * width;
            markers.push(marker);
        } else {
            parse_markers(row, i * width, &mut markers)?;
        }
        if markers.len() > MAX_MARKERS {
            return None;
        }
    }
    let mut ids = std::collections::HashSet::with_capacity(markers.len());
    if markers.iter().any(|marker| !ids.insert(marker.id)) {
        return None;
    }
    Some(Draft {
        markers,
        cursor,
        width,
        selected: None,
        rows: rows.iter().map(|row| row[0].point.line.0).collect(),
    })
}

fn row_contains(row: &[RenderCell], needle: &str) -> bool {
    let chars: Vec<_> = needle.chars().collect();
    row.windows(chars.len()).any(|span| {
        span.iter()
            .zip(&chars)
            .all(|(c, &ch)| c.cell.c == ch || (ch == ' ' && c.cell.c == '\u{a0}'))
    })
}

fn qoder_composer(content: &RenderableContent, width: usize) -> Option<Draft> {
    // The current Qoder composer is at the end of the rendered content
    // (which can be well above the bottom of the viewport). A scrolled
    // history snapshot was already rejected by Draft::read.
    let last = content
        .cells
        .iter()
        .rev()
        .find(|c| c.cell.c != ' ')?
        .point
        .line
        .0;
    if last < 4 {
        return None;
    }
    let first = (last - MAX_ROWS - 6).max(0);
    let begin = content.cells.partition_point(|c| c.point.line.0 < first);
    let end = content.cells.partition_point(|c| c.point.line.0 <= last);
    let rows: Vec<_> = content.cells[begin..end]
        .chunk_by(|a, b| a.point.line == b.point.line)
        .collect();
    // Allow a wrapped footer (up to three rows), but require the final
    // three-rule structure of the action header, editable prompt and footer.
    let mut found = None;
    for bottom in (0..rows.len().saturating_sub(1)).rev().take(3) {
        if !border(rows[bottom], width) || bottom < 4 {
            continue;
        }
        for start in (3..bottom).rev().take(MAX_ROWS as usize) {
            let Some(glyph @ ('>' | '*')) = prompt_glyph(rows[start]) else {
                continue;
            };
            if !border(rows[start - 1], width) || !border(rows[start - 3], width) {
                continue;
            }
            let header = rows[start - 2];
            if !["Shift+Tab", "MCP", "skills", "技能"]
                .iter()
                .any(|s| row_contains(header, s))
            {
                continue;
            }
            // YOLO uses '*' instead of '>' in the editor. Tie it to the
            // mode label in the action header so list bullets are not prompts.
            let yolo = header
                .iter()
                .map(|cell| cell.cell.c)
                .skip_while(|c| c.is_whitespace())
                .take(5)
                .eq("YOLO ".chars());
            // An asterisk inside an already fenced draft can be a list bullet.
            // Only the first row is eligible for the YOLO prompt.
            if (glyph == '*' && !yolo)
                || (start + 1..bottom)
                    .any(|i| prompt(rows[i], Agent::Qoder) || border(rows[i], width))
            {
                continue;
            }
            let cursor = content.cursor_point;
            let cursor_row = cursor.line.0 - rows[start][0].point.line.0;
            let relative = if cursor_row >= 0 && (cursor_row as usize) < bottom - start {
                cursor_row as usize * width + cursor.column.0
            } else {
                0
            };
            let draft = read_region(&rows[start..bottom], width, relative)?;
            if found.is_some() {
                return None;
            }
            found = Some(draft);
        }
    }
    found
}

fn row_text(cells: &[RenderCell]) -> String {
    use egui_term::TerminalCellFlags as Flags;
    let mut text = String::new();
    for cell in cells {
        if !cell
            .cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            text.push(cell.cell.c);
            text.extend(cell.cell.zerowidth().unwrap_or_default());
        }
    }
    text
}

// Kimi Code 2.10 places a full-width box inside a one-column gutter. Match
// the trailing editor only. Older versions still use the plain fenced layout.
fn kimi_box_matches(content: &RenderableContent, expected: &str) -> Option<bool> {
    let mut rows = content
        .cells
        .chunk_by(|a, b| a.point.line == b.point.line)
        .rev()
        .skip_while(|row| row_blank(row));
    let footer = rows.next()?;
    let bottom = rows
        .by_ref()
        .take(2)
        .find(|row| row.get(1).is_some_and(|c| c.cell.c == '╰'))?;
    let size: WindowSize = content.terminal_size.into();
    let width = usize::from(size.num_cols);
    if !(12..=4096).contains(&width)
        || !row_contains(footer, "context:")
        || !row_contains(footer, "%")
    {
        return Some(false);
    }
    let rule = "─".repeat(width - 4);
    if row_text(bottom) != format!(" ╰{rule}╯ ") {
        return Some(false);
    }
    let mut body = Vec::new();
    for row in rows.take(MAX_ROWS as usize + 1) {
        if row.len() != width || row[1].cell.c != '│' {
            if row_text(row) != format!(" ╭{rule}╮ ") || body.is_empty() {
                return Some(false);
            }
            return Some(kimi_body_matches(&body, content, expected));
        }
        body.push(row);
    }
    Some(false)
}

// Rows run backwards from the bottom border. The VT caret tracks the
// insertion point even when Kimi hides it and paints its own cursor.
fn kimi_body_matches(body: &[&[RenderCell]], content: &RenderableContent, expected: &str) -> bool {
    let cursor = content.cursor_point;
    let col = cursor.column.0;
    if cursor.line != body[0][0].point.line
        || !(5..body[0].len() - 2).contains(&col)
        || (expected.is_empty() && (body.len() != 1 || col != 5))
    {
        return false;
    }
    let mut remaining = expected;
    for (index, row) in body.iter().rev().enumerate() {
        let prefix = if index == 0 { " │ > " } else { " │   " };
        let text = row_text(row);
        let Some(value) = text.strip_prefix(prefix).and_then(|s| s.strip_suffix("│ ")) else {
            return false;
        };
        // A word wrap can leave a space from the message immediately
        // before the editor padding. Consume only spaces present in both.
        let visible = value.trim_end_matches(' ');
        let Some(tail) = remaining.strip_prefix(visible) else {
            return false;
        };
        let spaces = tail.len() - tail.trim_start_matches(' ').len();
        remaining = &tail[spaces.min(value.len() - visible.len())..];
    }
    remaining.is_empty()
}

// Claude renders both startup hints and generated follow-up suggestions in
// dim text. The first glyph can instead be an inverse (including wide) caret.
// A draft with the cursor at Home can also have that first inverse glyph.
fn claude_suggestion(row: &[RenderCell]) -> bool {
    use egui_term::TerminalCellFlags as Flags;
    let [prompt, space, first, tail @ ..] = row else {
        return false;
    };
    if prompt.cell.c != '❯'
        || !space.cell.c.is_whitespace()
        || first.cell.c.is_whitespace()
        || !first.cell.flags.intersects(Flags::INVERSE | Flags::DIM)
    {
        return false;
    }
    let mut dim = first.cell.flags.contains(Flags::DIM);
    for c in tail {
        if c.cell.c.is_whitespace() || c.cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        if !c.cell.flags.contains(Flags::DIM) || c.cell.flags.contains(Flags::INVERSE) {
            return false;
        }
        dim = true;
    }
    dim
}

/// Check only the trailing, unscrolled native editor. A positive match for an
/// empty editor never authorizes submission. The *entire* paste must match again.
pub fn composer_matches(agent: Agent, content: &RenderableContent, expected: &str) -> bool {
    use egui_term::TerminalCellFlags as Flags;
    if content.display_offset != 0
        || content.selectable_range.is_some()
        || content.cells.len() > MAX_DRAFT_CELLS
    {
        return false;
    }
    if agent == Agent::Kimi
        && let Some(matches) = kimi_box_matches(content, expected)
    {
        return matches;
    }
    let Some(draft) = Draft::read_inner(agent, content, true) else {
        return false;
    };
    if !draft.markers.is_empty() || draft.rows.is_empty() {
        return false;
    }
    let mut remaining = expected;
    for (index, line) in draft.rows.iter().enumerate() {
        let start = content.cells.partition_point(|c| c.point.line.0 < *line);
        let cells = &content.cells[start..];
        let end = cells.partition_point(|c| c.point.line.0 == *line);
        let text = row_text(&cells[..end]);
        let mut row = text.trim_start();
        if index == 0 && !matches!(agent, Agent::ZCode | Agent::Kimi) {
            let Some(tail) = row.strip_prefix(['❯', '›', '>', '*']) else {
                return false;
            };
            row = tail.trim_start();
        } else if index == 0
            && row.starts_with(['❯', '›', '>'])
            && row.chars().nth(1).is_none_or(char::is_whitespace)
        {
            row = row.strip_prefix(['❯', '›', '>']).unwrap().trim_start();
        }
        // An unfocused or blinking editor may lose inverse video. Check
        // native hint styling and cursor position inside the verified editor.
        if index == 0 && draft.rows.len() == 1 {
            let caret = cells[..end]
                .iter()
                .find(|c| c.cell.flags.contains(Flags::INVERSE));
            let hint = row.trim_end();
            let at_start = |column: usize| {
                content.cursor_point.line.0 == *line && content.cursor_point.column.0 == column
            };
            let footer_has = |needle: &str| {
                cells[end..]
                    .chunk_by(|a, b| a.point.line == b.point.line)
                    .skip(1)
                    .take(3)
                    .any(|line| row_contains(line, needle))
            };
            if matches!(agent, Agent::Qoder | Agent::QoderCn)
                && hint == "Type your message or @path/to/file"
                && (caret.is_some_and(|c| c.cell.c == ' ' && c.point.column.0 <= 4)
                    || (caret.is_none()
                        && at_start(3)
                        && (footer_has("context") || footer_has("ctx"))
                        && footer_has("%")))
                && text
                    .trim_start()
                    .strip_prefix(['>', '*'])
                    .is_some_and(|s| s.starts_with("   "))
            {
                return expected.is_empty();
            }
            if agent == Agent::Claude && at_start(2) && claude_suggestion(&cells[..end]) {
                return expected.is_empty();
            }
        }
        let Some(tail) = remaining.trim_start().strip_prefix(row.trim_end()) else {
            return false;
        };
        remaining = tail;
    }
    remaining.is_empty()
}

fn prompt(row: &[RenderCell], agent: Agent) -> bool {
    prompt_glyph(row).is_some_and(|glyph| match agent {
        Agent::Qoder | Agent::QoderCn => glyph == '>',
        Agent::Codex => matches!(glyph, '›' | '❯'),
        _ => matches!(glyph, '>' | '❯' | '›'),
    })
}

fn prompt_glyph(row: &[RenderCell]) -> Option<char> {
    let (i, cell) = row
        .iter()
        .take(5)
        .enumerate()
        .find(|(_, c)| !c.cell.c.is_whitespace())?;
    row.get(i + 1)
        .filter(|c| c.cell.c.is_whitespace())
        .map(|_| cell.cell.c)
}

fn border(row: &[RenderCell], width: usize) -> bool {
    let mut horizontal = 0;
    for cell in row {
        match cell.cell.c {
            '─' | '━' | '═' | '-' => horizontal += 1,
            ch if ch.is_whitespace() => {}
            _ => return false,
        }
    }
    horizontal >= (width / 2).max(8)
}

fn parse_markers(row: &[RenderCell], origin: usize, result: &mut Vec<Marker>) -> Option<()> {
    use std::hash::{Hash, Hasher};
    let prefix: &[u8] = b"[Image #";
    let named = b"[image:";
    let matches = |at: usize, prefix: &[u8]| {
        row.get(at..at + prefix.len()).is_some_and(|span| {
            span.iter()
                .zip(prefix)
                .all(|(c, b)| c.cell.c == char::from(*b))
        })
    };
    let mut i = 0;
    while i + named.len() <= row.len() {
        if matches(i, named) {
            let j = (i + named.len()..row.len().min(i + 512)).find(|&j| row[j].cell.c == ']');
            if let Some(j) = j {
                if j == i + named.len() {
                    i += 1;
                    continue;
                }
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                for cell in &row[i + named.len()..j] {
                    cell.cell.c.hash(&mut hash);
                }
                result.push(Marker {
                    id: hash.finish() | (1u64 << 63),
                    start: origin + row[i].point.column.0,
                    end: origin + row[j].point.column.0 + 1,
                });
                i = j + 1;
                continue;
            }
            return None;
        }
        if i + prefix.len() > row.len() {
            break;
        }
        // Qoder actually emits default foreground in some VT configurations.
        // Color is not an attachment identity. The recognized composer and the
        // pre-paste baseline isolate known images from ordinary text.
        if !row[i..i + prefix.len()]
            .iter()
            .zip(prefix)
            .all(|(c, b)| c.cell.c == char::from(*b))
        {
            i += 1;
            continue;
        }
        let mut j = i + prefix.len();
        let mut id = 0u64;
        let mut digits = 0;
        while let Some(cell) = row.get(j) {
            let Some(digit) = cell.cell.c.to_digit(10) else {
                break;
            };
            id = id.checked_mul(10)?.checked_add(u64::from(digit))?;
            digits += 1;
            j += 1;
        }
        if digits == 0 || row.get(j).is_none_or(|c| c.cell.c != ']') {
            // The CLI permits editing inside an image label. An incomplete
            // label in the middle of a row must not hide all other attachments.
            // At a row boundary it could still be a wrapped native label.
            if j == row.len() {
                return None;
            }
            i += 1;
            continue;
        }
        if id >= 1u64 << 63 {
            return None;
        }
        result.push(Marker {
            id,
            start: origin + row[i].point.column.0,
            end: origin + row[j].point.column.0 + 1,
        });
        i = j + 1;
    }
    let max = prefix.len().min(row.len());
    for len in 2..max {
        let tail = &row[row.len() - len..];
        if tail
            .iter()
            .zip(prefix)
            .all(|(c, b)| c.cell.c == char::from(*b))
        {
            return None;
        }
    }
    Some(())
}

/// Determine how old identities map to compacted labels after a deletion.
/// Ambiguous edits (including a renumber with no caret evidence) never guess.
pub(super) fn compact_removal(before: &Draft, after: &Draft) -> Option<Vec<(u64, u64)>> {
    if after.markers.is_empty() {
        return Some(vec![]);
    }
    let removed = before.markers.len().checked_sub(after.markers.len())?;
    if removed == 0 {
        return None;
    }
    let new_ids = after.ids();
    let starts = 0..=before.markers.len() - removed;
    let caret_matches = |start: usize| {
        let first = before.markers[start];
        let last = before.markers[start + removed - 1];
        (removed == 1 && before.selected == Some(first.id))
            || (before.width == after.width
                && before.cursor >= first.start
                && before.cursor <= last.end
                && after.cursor == first.start)
    };
    let mapping_for = |start: usize| -> Option<Vec<(u64, u64)>> {
        let range = start..start + removed;
        let mut deleted: Vec<_> = before.markers[range.clone()].iter().map(|m| m.id).collect();
        deleted.sort_unstable();
        let mapping = before
            .markers
            .iter()
            .enumerate()
            .filter(|(i, _)| !range.contains(i))
            .map(|(_, m)| {
                (
                    m.id,
                    m.id.saturating_sub(deleted.partition_point(|&id| id < m.id) as u64),
                )
            });
        if !mapping
            .clone()
            .map(|(_, id)| id)
            .eq(new_ids.iter().copied())
        {
            return None;
        }
        Some(mapping.collect())
    };
    // Usually only the old/new caret identifies a removal; do not construct
    // every possible mapping for hundreds of sequential labels.
    let mut matching = starts
        .clone()
        .filter(|&start| caret_matches(start))
        .filter_map(mapping_for);
    if let Some(mapping) = matching.next() {
        return matching.next().is_none().then_some(mapping);
    }
    // If the caret is unavailable, one unique candidate can still be safe.
    let mut matching = starts.filter_map(mapping_for);
    let mapping = matching.next()?;
    matching.next().is_none().then_some(mapping)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(lines: &[&str], caret: (i32, usize), hidden: bool) -> RenderableContent {
        let mut content = RenderableContent::default();
        content.cursor_point.line.0 = caret.0;
        content.cursor_point.column.0 = caret.1;
        content.cursor_shape = if hidden {
            TerminalCursorShape::Hidden
        } else {
            TerminalCursorShape::Block
        };
        for (row, text) in lines.iter().enumerate() {
            for (column, ch) in text
                .chars()
                .chain(std::iter::repeat(' '))
                .take(80)
                .enumerate()
            {
                let mut point = content.cursor_point;
                point.line.0 = row as i32;
                point.column.0 = column;
                let mut cell = RenderCell {
                    point,
                    cell: Default::default(),
                };
                cell.cell.c = ch;
                content.cells.push(cell);
            }
        }
        content
    }

    #[test]
    fn placeholder_words_alone_never_authorize_a_paste() {
        let rule = "-".repeat(80);
        for (agent, hint, col) in [
            (Agent::Qoder, " >   Type your message or @path/to/file", 3),
            (Agent::Claude, "❯ Try \"fix lint errors\"", 2),
        ] {
            let mut view = grid(
                &[&rule, "Shift+Tab", &rule, hint, &rule, "? for shortcuts"],
                (3, col),
                true,
            );
            assert!(!composer_matches(agent, &view, ""));
            view.cells[3 * 80 + col]
                .cell
                .flags
                .insert(egui_term::TerminalCellFlags::INVERSE);
            if agent == Agent::Claude {
                assert!(!composer_matches(agent, &view, ""));
                for c in &mut view.cells[3 * 80 + col + 1..3 * 80 + hint.chars().count()] {
                    c.cell.flags.insert(egui_term::TerminalCellFlags::DIM);
                }
            }
            assert!(composer_matches(agent, &view, ""));
            assert!(!composer_matches(agent, &view, "message"));
        }
    }

    #[test]
    fn idle_hints_during_a_caret_blink_require_the_native_position_and_footer() {
        let rule = "─".repeat(80);
        for agent in [Agent::QoderCn, Agent::Qoder] {
            let mut view = grid(
                &[
                    &rule,
                    " Default Shift+Tab",
                    &rule,
                    " >   Type your message or @path/to/file",
                    &rule,
                    " Model · context 12%",
                ],
                (3, 3),
                true,
            );
            assert!(composer_matches(agent, &view, ""));
            assert!(!composer_matches(
                agent,
                &view,
                "Type your message or @path/to/file"
            ));
            view.cursor_point.column.0 = 39;
            assert!(!composer_matches(agent, &view, ""));
        }
        let mut view = grid(
            &[&rule, "❯\u{a0}Try \"help\"", &rule, "? for shortcuts"],
            (1, 2),
            true,
        );
        for c in &mut view.cells[82..160] {
            c.cell.flags.insert(egui_term::TerminalCellFlags::DIM);
        }
        assert!(composer_matches(Agent::Claude, &view, ""));
        view.cursor_point.column.0 = 12;
        assert!(!composer_matches(Agent::Claude, &view, ""));
    }

    #[test]
    fn kimi_box_accepts_only_the_idle_editor_and_complete_paste() {
        let top = format!(" ╭{}╮", "─".repeat(76));
        let bottom = format!(" ╰{}╯", "─".repeat(76));
        let first = |value: &str| format!(" │ > {value:<73}│");
        let footer = "                                            context: 12%";
        let empty = first("");
        let lines = [&*top, &empty, &bottom, " kimi", footer, ""];
        for hidden in [false, true] {
            let mut view = grid(&lines, (1, 5), hidden);
            assert!(composer_matches(Agent::Kimi, &view, ""));
            assert!(!composer_matches(Agent::Claude, &view, ""));
            assert!(!composer_matches(Agent::Kimi, &view, "missing"));
            view.display_offset = 1;
            assert!(!composer_matches(Agent::Kimi, &view, ""));
        }
        for caret in [(1, 6), (4, 5), (0, 5)] {
            assert!(!composer_matches(
                Agent::Kimi,
                &grid(&lines, caret, true),
                ""
            ));
        }
        for (i, invalid) in [
            (0, " ├─┤".to_owned()),
            (1, first("draft")),
            (1, first(" ").replace('>', "!")),
            (1, empty.replace('│', " ")),
            (2, " ╰─╯".to_owned()),
            (4, " Allow permission?".to_owned()),
            (5, " Choose an option".to_owned()),
        ] {
            let mut modified = lines;
            modified[i] = &invalid;
            assert!(!composer_matches(
                Agent::Kimi,
                &grid(&modified, (1, 5), true),
                ""
            ));
        }
        let head = "a".repeat(72);
        let tail = format!(" │   {:<73}│", "│end│");
        let view = grid(
            &[&top, &first(&head), &tail, &bottom, footer],
            (2, 10),
            true,
        );
        assert!(composer_matches(
            Agent::Kimi,
            &view,
            &format!("{head}│end│")
        ));
        assert!(composer_matches(
            Agent::Kimi,
            &view,
            &format!("{head} │end│")
        ));
        assert!(!composer_matches(
            Agent::Kimi,
            &view,
            &format!("{head}  │end│")
        ));
        for bad in ["", &head, &format!("{head}end"), &format!("{head}│end│!")] {
            assert!(!composer_matches(Agent::Kimi, &view, bad));
        }
    }

    #[test]
    fn claude_auto_mode_dim_hint_is_not_a_draft_during_cursor_blink() {
        let rule = "─".repeat(80);
        let hint = "❯\u{a0}Try \"write a test for <filepath>\"";
        let footer = "  ⏵⏵ auto mode on (shift+tab to cycle) · ← for agents";
        for hidden in [false, true] {
            for status in [
                footer,
                "  ⏵⏵ auto mode on · ← 1 agent",
                "Allow this action?",
            ] {
                let mut view = grid(&[&rule, hint, &rule, status], (1, 2), hidden);
                // A user can type the same words. Only accept the styled hint.
                assert!(!composer_matches(Agent::Claude, &view, ""));
                for cell in &mut view.cells[82..80 + hint.chars().count()] {
                    cell.cell.flags.insert(egui_term::TerminalCellFlags::DIM);
                }
                assert_eq!(
                    composer_matches(Agent::Claude, &view, ""),
                    status.contains("auto mode")
                );
                assert!(!composer_matches(Agent::Claude, &view, "好的"));
                view.cursor_point.column.0 = 4;
                assert!(!composer_matches(Agent::Claude, &view, ""));
            }
        }
    }

    #[test]
    fn claude_generated_suggestions_require_a_dim_tail_and_the_start_caret() {
        use egui_term::TerminalCellFlags as Flags;
        let rule = "─".repeat(80);
        let footer = "  ⏵⏵ auto mode on (shift+tab to cycle) · ← 1 agent";
        for hidden in [false, true] {
            for hint in ["重新发图片", "Send another image", "继续运行 tests"] {
                let mut view = grid(&[&rule, "❯\u{a0}", &rule, footer], (1, 2), hidden);
                let mut pos = 82;
                for ch in hint.chars() {
                    view.cells[pos].cell.c = ch;
                    view.cells[pos].cell.flags = if hidden && pos == 82 {
                        Flags::INVERSE
                    } else {
                        Flags::DIM
                    };
                    if !ch.is_ascii() {
                        view.cells[pos].cell.flags.insert(Flags::WIDE_CHAR);
                        let flags = view.cells[pos].cell.flags - Flags::WIDE_CHAR;
                        pos += 1;
                        view.cells[pos].cell.flags = flags | Flags::WIDE_CHAR_SPACER;
                    }
                    pos += 1;
                }
                assert!(composer_matches(Agent::Claude, &view, ""), "{hint}");
                assert!(!composer_matches(Agent::Claude, &view, hint));
                view.cursor_point.column.0 = 4;
                assert!(!composer_matches(Agent::Claude, &view, ""));
                view.cursor_point.column.0 = 2;
                // A real draft with a dim completion or a cursor at Home must stay intact.
                view.cells[82].cell.flags.remove(Flags::DIM);
                view.cells[84].cell.flags.remove(Flags::DIM);
                assert!(!composer_matches(Agent::Claude, &view, ""));
                for c in &mut view.cells[82..pos] {
                    c.cell.flags.remove(Flags::DIM);
                }
                assert!(!composer_matches(Agent::Claude, &view, ""));
                assert!(composer_matches(Agent::Claude, &view, hint));
            }
        }
    }

    #[test]
    fn claude_compact_auto_mode_has_no_shortcut_hint() {
        let rule = "─".repeat(80);
        for footer in [
            "  ⏵⏵ auto mode on · ← 1 agent",
            "  ⏵⏵ auto\u{a0}mode\u{a0}on (shift+tab to cycle) · ← 1 agent",
            "  ⏵⏵ auto mode on",
            "  ⏸ plan mode on",
        ] {
            for hidden in [true, false] {
                let view = |text: &str| {
                    grid(
                        &[
                            "✓ Update installed · Restart to update",
                            &rule,
                            &format!("❯\u{a0}{text}"),
                            &rule,
                            footer,
                        ],
                        if hidden { (4, 0) } else { (2, 2) },
                        hidden,
                    )
                };
                assert!(composer_matches(Agent::Claude, &view(""), ""));
                assert!(composer_matches(Agent::Claude, &view("好的"), "好的"));
                for draft in ["草稿", "[Image #1]", "好的，继续", "1. Allow"] {
                    assert!(!composer_matches(Agent::Claude, &view(draft), ""));
                    assert!(!composer_matches(Agent::Claude, &view(draft), "好的"));
                }
            }
        }
        for footer in [
            "← 1 agent",
            "Do you trust this folder?",
            "Allow this action?",
        ] {
            let view = grid(&[&rule, "❯\u{a0}", &rule, footer], (1, 2), true);
            assert!(!composer_matches(Agent::Claude, &view, ""));
        }
    }

    #[test]
    fn remote_text_requires_the_full_editor_and_the_exact_paste() {
        let rule = "-".repeat(80);
        for (agent, prompt, footer) in [
            (Agent::Claude, "❯\u{a0}", "? for shortcuts"),
            (Agent::QoderCn, "> ", "Qoder CN"),
            (Agent::Qoder, "> ", "Qoder"),
            (Agent::ZCode, "", "model: fixture · ctx 0%"),
            (Agent::Kimi, "", "Ctrl shortcuts"),
            (Agent::Trae, "❯ ", "TRAE · Ctrl shortcuts"),
        ] {
            let view = |text: &str, second: &str| {
                grid(
                    &[
                        "older user message",
                        &rule,
                        "Shift+Tab",
                        &rule,
                        &format!("{prompt}{text}"),
                        second,
                        &rule,
                        footer,
                    ],
                    (4, 2),
                    agent == Agent::Claude,
                )
            };
            assert!(composer_matches(agent, &view("", ""), ""), "{agent:?}");
            assert!(!composer_matches(agent, &view("draft", ""), ""));
            assert!(!composer_matches(agent, &view("[Image #1]", ""), ""));
            assert!(composer_matches(
                agent,
                &view("微信问题", "测试"),
                "微信问题测试"
            ));
            assert!(!composer_matches(
                agent,
                &view("微信问题", "测试!"),
                "微信问题测试"
            ));
            assert!(!composer_matches(
                agent,
                &view("微信问题", ""),
                "微信问题测试"
            ));
            let mut scrolled = view("", "");
            scrolled.display_offset = 1;
            assert!(!composer_matches(agent, &scrolled, ""));
            let trust = grid(
                &[&rule, "❯ Trust project?", &rule, "Enter to confirm"],
                (1, 2),
                false,
            );
            assert!(!composer_matches(agent, &trust, ""));
        }
    }

    #[test]
    fn actual_plain_codex_and_zcode_layouts_isolate_current_attachments() {
        let rule =
            "────────────────────────────────────────────────────────────────────────────────";
        let codex = grid(
            &[
                "› [Image #99] history",
                "",
                "› [Image #1][Image #2]",
                "",
                "gpt-5 · for shortcuts",
            ],
            (2, 23),
            false,
        );
        assert_eq!(Draft::read(Agent::Codex, &codex).unwrap().ids(), [1, 2]);
        let zcode = grid(
            &[
                "[Image #99] history",
                "Images • [Image #1] • [Image #2] • [Image #3]",
                rule,
                "",
                rule,
                "model: fixture · ctx 0%",
            ],
            (3, 1),
            false,
        );
        assert_eq!(Draft::read(Agent::ZCode, &zcode).unwrap().ids(), [1, 2, 3]);
        let focused = grid(
            &[
                "[Image #99] history",
                "Images • [Image #1] • [Image #2] • [Image #3]",
                rule,
                "",
                rule,
                "model: fixture · ctx 0%",
            ],
            (1, 22),
            false,
        );
        assert_eq!(
            Draft::read(Agent::ZCode, &focused).unwrap().ids(),
            [1, 2, 3]
        );
        let claude = grid(
            &[
                "history [Image #99]",
                rule,
                "❯ [Image #1] [Image #2]",
                rule,
                "? for shortcuts",
            ],
            (2, 24),
            true,
        );
        assert_eq!(Draft::read(Agent::Claude, &claude).unwrap().ids(), [1, 2]);
        let trae = grid(
            &[
                "history [Image #99]",
                rule,
                "❯ [Image #1] [Image #2]",
                rule,
                "TRAE · Ctrl shortcuts",
            ],
            (2, 24),
            false,
        );
        assert_eq!(Draft::read(Agent::Trae, &trae).unwrap().ids(), [1, 2]);
        let kimi = grid(
            &[
                "history [image:old.png,80x80]",
                rule,
                "❯ [image:a.png,8x8][image:b.png,8x8]",
                rule,
                "context · model fixture",
            ],
            (2, 36),
            true,
        );
        let labels = Draft::read(Agent::Kimi, &kimi).unwrap().ids();
        assert_eq!(labels.len(), 2);
        assert_ne!(labels[0], labels[1]);
        assert!(labels.iter().all(|id| *id >= 1u64 << 63));
        let deleted = grid(
            &[rule, "❯ [image:b.png,8x8]", rule, "context · model fixture"],
            (1, 2),
            true,
        );
        assert_eq!(
            Draft::read(Agent::Kimi, &deleted).unwrap().ids(),
            [labels[1]]
        );
        let trust = grid(
            &[rule, "Trust this directory?", "❯ Trust and continue", rule],
            (2, 2),
            true,
        );
        assert!(Draft::read(Agent::Kimi, &trust).is_none());
        assert!(Draft::read(Agent::Claude, &trust).is_none());
    }

    fn draft(ids: &[u64], cursor: usize) -> Draft {
        Draft {
            markers: ids
                .iter()
                .enumerate()
                .map(|(i, id)| Marker {
                    id: *id,
                    start: 2 + i * 12,
                    end: 12 + i * 12,
                })
                .collect(),
            cursor,
            width: 80,
            selected: None,
            rows: vec![],
        }
    }

    #[test]
    fn codex_startup_baseline_is_only_for_unambiguous_fresh_visible_drafts() {
        let mut partial = grid(&["OpenAI Codex", "", "› Ask Codex"], (2, 2), false);
        assert!(Draft::read(Agent::Codex, &partial).is_none());
        assert!(
            Draft::startup_baseline(Agent::Codex, &partial)
                .unwrap()
                .ids()
                .is_empty()
        );
        partial.history_size = 1;
        assert!(Draft::startup_baseline(Agent::Codex, &partial).is_none());
        partial.history_size = 0;
        partial.display_offset = 1;
        assert!(Draft::startup_baseline(Agent::Codex, &partial).is_none());
        let old = grid(&["[Image #99]", "› Ask Codex"], (1, 2), false);
        assert!(Draft::startup_baseline(Agent::Codex, &old).is_none());
        let pending = grid(&["OpenAI Codex", "› [Image #1"], (1, 11), false);
        assert!(Draft::startup_baseline(Agent::Codex, &pending).is_none());
        let no_prompt = grid(&["OpenAI Codex", "Loading"], (1, 2), false);
        assert!(Draft::startup_baseline(Agent::Codex, &no_prompt).is_none());
    }

    #[test]
    fn qoder_yolo_asterisk_requires_the_current_mode_header() {
        let rule =
            "────────────────────────────────────────────────────────────────────────────────";
        let draft = |header, prompt| {
            grid(
                &[
                    "history [Image #99]",
                    rule,
                    header,
                    rule,
                    prompt,
                    rule,
                    "Model · context ctx 0%",
                ],
                (4, 3),
                true,
            )
        };
        let yolo = draft(
            "YOLO Shift+Tab to cycle mode       4 MCP servers",
            " * [Image #0]",
        );
        let multiline = grid(
            &[
                rule,
                "YOLO Shift+Tab to cycle mode",
                rule,
                " * [Image #0]",
                " * bullet followed by [Image #1]",
                rule,
                "Model · context ctx 0%",
            ],
            (3, 3),
            true,
        );
        let ordinary = draft("Default Shift+Tab to Accept Edits", " > [Image #0]");
        let bullet = draft("Default Shift+Tab to Accept Edits", " * [Image #0]");
        let misleading = draft(
            "Default Shift+Tab to Accept Edits · YOLO skill",
            " * [Image #0]",
        );
        for agent in [Agent::QoderCn, Agent::Qoder] {
            assert_eq!(Draft::read(agent, &yolo).unwrap().ids(), [0]);
            assert_eq!(Draft::read(agent, &multiline).unwrap().ids(), [0, 1]);
            assert_eq!(Draft::read(agent, &ordinary).unwrap().ids(), [0]);
            assert!(Draft::read(agent, &bullet).is_none());
            assert!(Draft::read(agent, &misleading).is_none());
        }
    }

    #[test]
    fn claude_native_nbsp_prompt_and_hidden_footer_caret() {
        let rule =
            "────────────────────────────────────────────────────────────────────────────────";
        let input = grid(
            &[
                "Claude Code · history [Image #99]",
                "",
                rule,
                "❯\u{a0}[Image #1] [Image #2]",
                rule,
                "shift+tab to cycle permissions",
            ],
            (5, 10),
            true,
        );
        assert_eq!(Draft::read(Agent::Claude, &input).unwrap().ids(), [1, 2]);
        let empty = grid(
            &[
                "history [Image #99]",
                rule,
                "❯\u{a0}",
                rule,
                "shift+tab to cycle permissions",
            ],
            (4, 9),
            true,
        );
        assert!(Draft::read(Agent::Claude, &empty).unwrap().ids().is_empty());
        let modal = grid(
            &[rule, "❯\u{a0}Trust project?", rule, "Enter to confirm"],
            (3, 1),
            true,
        );
        assert!(Draft::read(Agent::Claude, &modal).is_none());
    }

    #[test]
    fn codex_padded_shaded_composer_matches_native_0173_layout() {
        // The user's native 0.173 screenshot: blank shaded top, prompt,
        // blank shaded bottom, then the model and warning status lines.
        let bg = TerminalColor::Indexed(236);
        let mut content = grid(
            &[
                "history [Image #99]",
                "",
                "",
                "› [Image #1]",
                "",
                "GPT-6.2-Astra xhigh",
                "1 warning · f2 to view",
            ],
            (3, 12),
            false,
        );
        for cell in &mut content.cells {
            if (2..=4).contains(&cell.point.line.0) {
                cell.cell.bg = bg;
            }
        }
        assert_eq!(Draft::read(Agent::Codex, &content).unwrap().ids(), [1]);
        for cell in &mut content.cells {
            if cell.point.line.0 == 2 && cell.point.column.0 == 0 {
                cell.cell.c = 'x';
            }
        }
        assert!(
            Draft::read(Agent::Codex, &content).is_none(),
            "do not include shaded historical text above the prompt"
        );
    }

    #[test]
    fn zcode_selected_attachment_with_keyboard_help_and_hidden_caret() {
        let rule =
            "────────────────────────────────────────────────────────────────────────────────";
        let before = grid(
            &[
                "Images · [Image #1] › [Image #2] · [Image #3] · [Image #4]",
                "Left Right · Backspace removes",
                rule,
                "",
                rule,
                "model: fixture · ctx 0%",
            ],
            (5, 20),
            true,
        );
        let after = grid(
            &[
                "Images · [Image #1] › [Image #2] · [Image #3]",
                "Left Right · Backspace removes",
                rule,
                "",
                rule,
                "model: fixture · ctx 0%",
            ],
            (5, 20),
            true,
        );
        let before = Draft::read(Agent::ZCode, &before).unwrap();
        let after = Draft::read(Agent::ZCode, &after).unwrap();
        assert_eq!(before.selected, Some(2));
        assert_eq!(
            compact_removal(&before, &after),
            Some(vec![(1, 1), (3, 2), (4, 3)])
        );
    }

    #[test]
    fn compacted_middle_deletion_uses_caret_not_reused_number() {
        let before = draft(&[1, 2, 3], 24);
        let after = draft(&[1, 2], 14);
        assert_eq!(compact_removal(&before, &after), Some(vec![(1, 1), (3, 2)]));
        let before = draft(&[1, 2, 3], 50);
        assert!(compact_removal(&before, &after).is_none());
        assert_eq!(compact_removal(&before, &draft(&[], 2)), Some(vec![]));
    }

    #[test]
    fn renumbering_preserves_native_visual_order_not_paste_order() {
        let before = draft(&[3, 1, 2], 12);
        let after = draft(&[1, 2], 2);
        assert_eq!(compact_removal(&before, &after), Some(vec![(1, 1), (2, 2)]));
    }
}
