//! Hit-test visible, explicitly underlined paths. Never read hidden OSC targets.
use super::{cell::Flags, Dimensions, Pos2, Rect, RenderableContent};

const MAX_CELLS: usize = 2048;

pub(super) fn at(content: &RenderableContent, rect: Rect, pos: Pos2) -> Option<String> {
    if !rect.contains(pos) {
        return None;
    }
    let size = &content.terminal_size;
    let col = ((pos.x - rect.left()) / size.cell_width) as usize;
    let row = ((pos.y - rect.top()) / size.cell_height) as usize;
    let cols = size.columns();
    if col >= cols || row >= size.screen_lines() {
        return None;
    }
    let cells = &content.cells;
    let index = row * cols + col;
    let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
    let marked = |i: usize| {
        cells[i]
            .cell
            .flags
            .intersects(Flags::ALL_UNDERLINES | spacers)
    };
    let joined =
        |i: usize| !i.is_multiple_of(cols) || cells[i - 1].cell.flags.contains(Flags::WRAPLINE);
    if index >= cells.len() || !marked(index) {
        return None;
    }
    let mut first = index;
    let mut last = index;
    while first > 0 && joined(first) && marked(first - 1) {
        first -= 1;
        if last - first >= MAX_CELLS {
            return None;
        }
    }
    while last + 1 < cells.len() && joined(last + 1) && marked(last + 1) {
        last += 1;
        if last - first >= MAX_CELLS {
            return None;
        }
    }
    // Do not open a prefix of a path that continues outside the viewport.
    if cells[last].cell.flags.contains(Flags::WRAPLINE) {
        return None;
    }
    let mut text = String::new();
    for indexed in &cells[first..=last] {
        let cell = &indexed.cell;
        if cell.flags.contains(Flags::HIDDEN) {
            return None;
        }
        if !cell.flags.intersects(spacers) {
            text.push(cell.c);
            text.extend(cell.zerowidth().unwrap_or_default());
        }
    }
    let path = text.trim();
    // Exclude URLs, bare underlined headings, and directory punctuation.
    let tail = path.rsplit(['/', '\\']).next()?;
    if tail.is_empty()
        || !tail.contains('.')
        || tail.ends_with('.')
        || path.contains("://")
        || path.split_once(':').is_some_and(|(drive, rest)| {
            drive.len() != 1
                || !drive.as_bytes()[0].is_ascii_alphabetic()
                || !rest.starts_with(['/', '\\'])
        })
        || path.chars().any(char::is_control)
    {
        return None;
    }
    Some(path.to_owned())
}
