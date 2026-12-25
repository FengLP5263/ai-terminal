//! Kimi's regular TUI strips OSC 133 before writing to the PTY. Its OSC 7501
//! completion has no answer. Inspect only a fresh, complete rendered turn,
//! after the native start and completion. Never expose arbitrary screen text.
use egui_term::RecentRow;
use std::hash::{DefaultHasher, Hash, Hasher};

fn question(row: &RecentRow) -> bool {
    row.bold_prefix && row.text.starts_with(" ❯ ")
}

fn finished(row: &RecentRow) -> bool {
    row.text.trim_start().starts_with("Worked for ") && row.text.contains(" · done ")
}

// Keep only a change detector for the previous completed turn. An old frame
// must not supply an answer, even when two successive questions are identical.
pub(super) fn last_turn(rows: &[RecentRow]) -> Option<u64> {
    let end = rows.iter().rposition(finished)?;
    let start = rows[..end].iter().rposition(question)?;
    let mut hash = DefaultHasher::new();
    for row in &rows[start..=end] {
        row.text.hash(&mut hash);
    }
    Some(hash.finish())
}

pub(super) fn reply(rows: &[RecentRow], prompt: &str, previous: Option<u64>) -> Option<String> {
    if prompt.is_empty() || Some(last_turn(rows)?) == previous {
        return None;
    }
    let end = rows.iter().rposition(finished)?;
    // No later turn, question, menu, in-progress output or pending draft.
    let mut footer = rows[end + 1..]
        .iter()
        .map(|r| r.text.trim())
        .filter(|s| !s.is_empty());
    let top = footer.next()?;
    if !top.starts_with("╭─")
        || !top.ends_with("─╮")
        || !footer
            .next()?
            .strip_prefix("│ > ")?
            .strip_suffix('│')?
            .trim()
            .is_empty()
        || !footer.next()?.starts_with("╰─")
        || footer.clone().count() > 2
        || !footer.next_back()?.contains("context:")
    {
        return None;
    }
    let start = rows[..end].iter().rposition(question)?;
    let turn = &rows[start..end];
    let mut remaining = prompt;
    let mut body = turn.iter();
    for (index, row) in body.by_ref().enumerate() {
        let head = if index == 0 { " ❯ " } else { "   " };
        let part = row.text.strip_prefix(head)?.trim_end();
        if part.is_empty() {
            return None;
        }
        remaining = remaining.strip_prefix(part)?.trim_start_matches(' ');
        if remaining.is_empty() {
            break;
        }
    }
    if !remaining.is_empty()
        || body
            .as_slice()
            .first()
            .is_none_or(|r| !r.text.trim().is_empty())
    {
        return None;
    }
    // Thoughts and tool progress can precede the last assistant block. Never
    // fall back to them when the last block is missing or still italic.
    let body = body.as_slice();
    let first = body.iter().rposition(|row| row.text.starts_with(" ● "))?;
    if first == 0 || !body[first - 1].text.trim().is_empty() || body[first].italic_body {
        return None;
    }
    let mut result = String::new();
    for (index, row) in body[first..].iter().enumerate() {
        if index > 0 {
            result.push('\n');
        }
        if !row.text.trim().is_empty() {
            let prefix = if index == 0 { " ● " } else { "   " };
            result.push_str(row.text.strip_prefix(prefix)?.trim_end());
        }
        if result.len() > 16384 {
            return None;
        }
    }
    let result = result.trim();
    (!result.is_empty() && !result.chars().any(|c| c.is_control() && c != '\n'))
        .then(|| result.to_owned())
}
