use crate::git::{PatchLine, syntax};
use egui::{Galley, Rect, Vec2};
use std::{cmp::Reverse, path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Fold {
    pub header: usize,
    pub close: usize,
}

impl Fold {
    pub fn hides(self, line: usize) -> bool {
        self.header < line && line < self.close
    }
}

pub(super) fn discover(
    path: &Path,
    lines: &[PatchLine],
    syntax: &syntax::Presentation,
) -> Option<Vec<Fold>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "json"
            | "jsonc"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "mts"
            | "cts"
            | "rs"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "cs"
            | "go"
            | "java"
            | "kt"
            | "swift"
    ) {
        return None;
    }

    let mut stack = Vec::new();
    let mut ranges = Vec::new();
    for (number, (line, row)) in lines.iter().zip(&syntax.rows).enumerate() {
        if row.tokens.is_empty() && !line.text.trim().is_empty() {
            // An unparsed row can change the nesting.
            stack.clear();
        }
        let spans = std::iter::once(0).chain(row.tokens.iter().map(|token| token.end as usize));
        for (start, token) in spans.zip(&row.tokens) {
            if token.literal_or_comment {
                continue;
            }
            for byte in &line.text.as_bytes()[start..token.end as usize] {
                match byte {
                    b'{' => stack.push((b'}', number)),
                    b'[' => stack.push((b']', number)),
                    b'}' | b']' => match stack.pop() {
                        Some((closer, header)) if closer == *byte => {
                            if number > header + 1 {
                                ranges.push(Fold {
                                    header,
                                    close: number,
                                });
                            }
                        }
                        _ => stack.clear(),
                    },
                    _ => {}
                }
            }
        }
    }
    ranges.sort_unstable_by_key(|fold| (fold.header, Reverse(fold.close)));
    ranges.dedup_by_key(|fold| fold.header);
    Some(ranges)
}

pub(super) fn rebase(collapsed: &mut Vec<Fold>, before: &str, after: &str) {
    let old_count = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let new_count = after.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let common_start = before
        .split('\n')
        .zip(after.split('\n'))
        .take_while(|(a, b)| a == b)
        .count();
    let common_end = before
        .rsplit('\n')
        .zip(after.rsplit('\n'))
        .take(old_count.min(new_count) - common_start)
        .take_while(|(a, b)| a == b)
        .count();
    let old_tail = old_count - common_end;
    let new_tail = new_count - common_end;
    // Keep blocks whose source is unchanged and shift those below the edit.
    collapsed.retain_mut(|fold| {
        if fold.header >= old_tail {
            fold.header = fold.header - old_tail + new_tail;
            fold.close = fold.close - old_tail + new_tail;
            true
        } else {
            fold.close < common_start
        }
    });
}

pub(super) fn compact(mut galley: Arc<Galley>, collapsed: &[Fold]) -> Arc<Galley> {
    if collapsed.is_empty() {
        return galley;
    }
    // Keep logical rows and character indices for native selection, editing and undo.
    let view = Arc::make_mut(&mut galley);
    let mut folds = collapsed.iter().peekable();
    let mut hide_until = 0;
    let mut hidden_height = 0.0;
    let mut right: f32 = 0.0;
    view.mesh_bounds = Rect::NOTHING;
    view.num_indices = 0;
    view.num_vertices = 0;
    for (line, placed) in view.rows.iter_mut().enumerate() {
        while folds.peek().is_some_and(|fold| fold.header < line) {
            hide_until = hide_until.max(folds.next().unwrap().close);
        }
        placed.pos.y -= hidden_height;
        if line < hide_until {
            let row = Arc::make_mut(&mut placed.row);
            hidden_height += row.size.y;
            row.size = Vec2::ZERO;
            row.visuals = Default::default();
            for glyph in &mut row.glyphs {
                glyph.first_vertex = 0;
            }
        } else {
            right = right.max(placed.rect().right());
            view.mesh_bounds |= placed.visuals.mesh_bounds.translate(placed.pos.to_vec2());
            view.num_indices += placed.visuals.mesh.indices.len();
            view.num_vertices += placed.visuals.mesh.vertices.len();
        }
    }
    view.rect.max.x = right;
    view.rect.max.y -= hidden_height;
    galley
}
