//! Read-only, bounded JSON presentation prepared on the file worker.
use super::{FilePatch, MAX_BYTES, MAX_CHARS, MAX_LINES, plain_content, push_segment, syntax};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug)]
pub struct JsonPreview {
    pub content: FilePatch,
    /// One-based formatted line numbers, independent of wrapping and visibility.
    pub folds: BTreeMap<usize, usize>,
}

pub(super) fn prepare(
    path: &Path,
    text: &str,
    cancelled: impl Fn() -> bool,
) -> Option<JsonPreview> {
    // Validate without deserializing into a map. Only change whitespace outside
    // strings: preserve duplicate keys, source order, escapes and numeric spelling.
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let mut pretty = String::with_capacity(text.len());
    let mut stack = Vec::new();
    let mut folds = BTreeMap::new();
    let mut line = 1;
    let mut quoted = false;
    let mut escaped = false;
    let mut newline = false;
    for (index, ch) in text.char_indices() {
        if index % 4096 == 0 && cancelled() {
            return None;
        }
        if quoted {
            quoted = escaped || ch != '"';
            escaped = !escaped && ch == '\\';
            pretty.push(ch);
        } else if !ch.is_ascii_whitespace() {
            if matches!(ch, '}' | ']') {
                let header = stack.pop()?;
                newline = header != line;
                if newline {
                    folds.insert(header, line + 1);
                }
            }
            if newline {
                line += 1;
                if line > MAX_LINES {
                    return None;
                }
                pretty.push('\n');
                pretty.extend(std::iter::repeat_n(' ', stack.len() * 2));
            }
            pretty.push(ch);
            newline = matches!(ch, '{' | '[' | ',');
            match ch {
                '{' | '[' => {
                    if stack.len() >= 128 {
                        return None;
                    }
                    stack.push(line);
                }
                ':' => pretty.push(' '),
                '"' => quoted = true,
                _ => {}
            }
        }
        if pretty.len() > MAX_BYTES as usize {
            return None;
        }
    }

    let mut content = plain_content(&path.to_string_lossy());
    for (index, line) in pretty.lines().enumerate() {
        if cancelled() {
            return None;
        }
        let mut rest = line;
        let mut number = Some(index as u64 + 1);
        loop {
            if content.lines.len() >= MAX_LINES {
                return None;
            }
            let end = rest
                .char_indices()
                .nth(MAX_CHARS)
                .map_or(rest.len(), |(i, _)| i);
            push_segment(&mut content, &rest[..end], number.take());
            rest = &rest[end..];
            if rest.is_empty() {
                break;
            }
        }
    }
    content.presentation = syntax::prepare(&content.path, &content.lines, cancelled);
    Some(JsonPreview { content, folds })
}
