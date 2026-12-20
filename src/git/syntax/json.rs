//! Linear JSON/JSONC scan. The editor, file pager and diff already bound input
//! bytes. Emit at most one span per byte, without a second cut-off midway through
//! a string or array. The same spans drive both painting and folding.
use super::{Highlighter, Scope, Token, bracket_color, theme};
use std::sync::OnceLock;

struct Palette {
    key: Token,
    string: Token,
    escape: Token,
    number: Token,
    constant: Token,
    comment: Token,
    plain: Token,
}

fn palette() -> &'static Palette {
    static COLORS: OnceLock<Palette> = OnceLock::new();
    COLORS.get_or_init(|| {
        let theme = Highlighter::new(theme());
        let token = |names: &str, literal_or_comment| {
            let scopes: Vec<_> = names
                .split_whitespace()
                .map(|s| Scope::new(s).unwrap())
                .collect();
            let style = theme.style_for_stack(&scopes);
            let c = style.foreground;
            Token {
                end: 0,
                color: [c.r, c.g, c.b],
                italics: style.font_style.contains(super::FontStyle::ITALIC),
                literal_or_comment,
            }
        };
        Palette {
            key: token("source.json support.type.property-name.json", true),
            string: token("source.json string.quoted.double.json", true),
            escape: token("source.json constant.character.escape.json", true),
            number: token("source.json constant.numeric.json", false),
            constant: token(
                "source.json meta.structure.dictionary.json constant.language.json",
                false,
            ),
            comment: token("source.json comment.line.double-slash.json", true),
            plain: token("source.json", false),
        }
    })
}

#[derive(Default)]
enum Mode {
    #[default]
    Code,
    String {
        key: bool,
        escaped: bool,
    },
    BlockComment,
    LineComment,
}

#[derive(Default)]
pub(super) struct Lexer {
    mode: Mode,
    brackets: Vec<u8>,
    key: bool,
}

impl Lexer {
    pub(super) fn tokens(&mut self, line: &str, continuation: bool) -> Vec<Token> {
        let p = palette();
        if !continuation && !matches!(self.mode, Mode::BlockComment) {
            // Recover from unfinished input at a real newline, never at a
            // continuation of a long display row in the read-only file view.
            self.mode = Mode::Code;
        }
        let bytes = line.as_bytes();
        let mut spans = Vec::<Token>::new();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            let mut end = i + 1;
            let style = match &mut self.mode {
                Mode::LineComment => {
                    end = bytes.len();
                    &p.comment
                }
                Mode::BlockComment => {
                    if let Some(close) = bytes[i..].windows(2).position(|pair| pair == b"*/") {
                        end = i + close + 2;
                        self.mode = Mode::Code;
                    } else {
                        end = bytes.len()
                    }
                    &p.comment
                }
                Mode::String { key, escaped } => {
                    if *escaped || b == b'\\' {
                        *escaped = !*escaped;
                        &p.escape
                    } else {
                        let style = if *key { &p.key } else { &p.string };
                        if b == b'"' {
                            self.mode = Mode::Code;
                        }
                        style
                    }
                }
                Mode::Code => match b {
                    b'/' if bytes.get(end) == Some(&b'/') => {
                        end = bytes.len();
                        self.mode = Mode::LineComment;
                        &p.comment
                    }
                    b'/' if bytes.get(end) == Some(&b'*') => {
                        end += 1;
                        self.mode = Mode::BlockComment;
                        &p.comment
                    }
                    b'"' => {
                        self.mode = Mode::String {
                            key: self.key,
                            escaped: false,
                        };
                        if self.key { &p.key } else { &p.string }
                    }
                    b'{' | b'[' | b'}' | b']' => {
                        self.key = b == b'{';
                        if let Some(color) = bracket_color(&mut self.brackets, b) {
                            spans.push(Token {
                                end: end as u32,
                                color,
                                ..p.plain
                            });
                            i = end;
                            continue;
                        }
                        &p.plain
                    }
                    b',' | b':' => {
                        self.key = b == b',' && self.brackets.last() == Some(&b'}');
                        &p.plain
                    }
                    b'0'..=b'9' | b'-' => {
                        while matches!(
                            bytes.get(end),
                            Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                        ) {
                            end += 1
                        }
                        &p.number
                    }
                    b't' | b'f' | b'n' => {
                        while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                            end += 1
                        }
                        if matches!(&bytes[i..end], b"true" | b"false" | b"null") {
                            &p.constant
                        } else {
                            &p.plain
                        }
                    }
                    _ => &p.plain,
                },
            };
            // Boundaries are always valid UTF-8 even during an incomplete edit.
            while !line.is_char_boundary(end) {
                end += 1;
            }
            let next = Token {
                end: end as u32,
                ..*style
            };
            if !spans
                .last_mut()
                .is_some_and(|last| last.merge(&next, false))
            {
                spans.push(next);
            }
            i = end;
        }
        spans
    }
}
