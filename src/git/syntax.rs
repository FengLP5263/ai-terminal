//! Background-only syntax preparation. No filesystem lookup, code execution or formatting.
use super::patch::{PatchKind, PatchLine};
use serde::Deserialize;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
use syntect::{
    easy::ScopeRangeIterator,
    highlighting::{
        Color, FontStyle, HighlightState, Highlighter, RangedHighlightIterator, StyleModifier,
        Theme, ThemeItem,
    },
    parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet},
};

mod json;

const MAX_TOKENS: usize = 100_000;
const BRACKET_COLORS: [[u8; 3]; 3] = [[255, 215, 0], [218, 112, 214], [23, 159, 255]];

#[derive(Debug, Clone)]
pub struct Token {
    pub end: u32,
    pub color: [u8; 3],
    pub literal_or_comment: bool,
    pub italics: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub source: usize,
    pub indent: usize,
    pub tokens: Vec<Token>,
}
#[derive(Debug, Clone, Default)]
pub struct Presentation {
    pub rows: Vec<Row>,
    pub indent_width: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditorTheme {
    token_colors: Vec<TokenRule>,
}

#[derive(Deserialize)]
struct TokenRule {
    scope: Selectors,
    settings: TokenSettings,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Selectors {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenSettings {
    foreground: Option<String>,
    font_style: Option<String>,
}

fn theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        let source: EditorTheme =
            serde_json::from_str(include_str!("../../assets/syntaxes/Qoder-dark.json"))
                .expect("embedded Qoder Dark palette");
        let mut theme = Theme::default();
        theme.settings.foreground = Some(theme_color("#FFFFFF"));
        // Syntect retains the first rule at equal specificity. TextMate retains the last.
        for rule in source.token_colors.into_iter().rev() {
            let selectors = match rule.scope {
                Selectors::One(scope) => vec![scope],
                Selectors::Many(scopes) => scopes,
            };
            let style = StyleModifier {
                foreground: rule.settings.foreground.as_deref().map(theme_color),
                font_style: rule.settings.font_style.as_deref().map(|style| {
                    if style.split_whitespace().any(|word| word == "italic") {
                        FontStyle::ITALIC
                    } else {
                        FontStyle::empty()
                    }
                }),
                ..Default::default()
            };
            for selector in selectors.iter().flat_map(|scopes| scopes.split(',')) {
                // Bridge scope names that differ between TextMate and the bundled grammars.
                let alias = match selector.trim() {
                    "punctuation.definition.heading.markdown" => Some("markup.heading punctuation.definition.heading.begin.markdown, markup.heading punctuation.definition.heading.end.markdown"),
                    "markup.inline.raw.markdown" => Some("markup.raw.inline.markdown"),
                    "string.other.link.description.markdown" => Some("meta.link.inline.description.markdown, meta.image.inline.description.markdown"),
                    "punctuation.definition.list.markdown" => Some("punctuation.definition.list_item.markdown"),
                    "punctuation.definition.bold.markdown" => Some("punctuation.definition.bold.begin.markdown, punctuation.definition.bold.end.markdown"),
                    "support.type.property-name.json" => {
                        Some("meta.mapping.key.json string.quoted")
                    }
                    "source.json meta.structure.dictionary.json > constant.language.json" => {
                        Some("meta.mapping.value.json constant.language.json")
                    }
                    _ => None,
                };
                // Match the preview accent only for Markdown destinations.
                // Other languages also use the theme's original cyan.
                let mut style = style;
                if matches!(selector.trim(), "markup.underline.link.markdown" | "markup.underline.link.image.markdown") {
                    let [r, g, b, a] = crate::chrome::WORKING.to_array();
                    style.foreground = Some(Color { r, g, b, a });
                }
                let selector = selector.replace('>', " ");
                for scope in std::iter::once(selector.as_str()).chain(alias) {
                    theme.scopes.push(ThemeItem {
                        scope: scope.parse().expect("embedded theme selector"),
                        style,
                    });
                }
            }
        }
        theme
    })
}

fn theme_color(hex: &str) -> Color {
    let hex = hex.strip_prefix('#').expect("embedded theme color");
    let value = u32::from_str_radix(hex, 16).expect("embedded theme hex color");
    let [r, g, b, a] = if hex.len() == 6 {
        (value << 8 | 255).to_be_bytes()
    } else {
        value.to_be_bytes()
    };
    let bg = crate::chrome::DOCUMENT_BG;
    let blend = |ink, paper| {
        let alpha = u16::from(a);
        ((u16::from(ink) * alpha + u16::from(paper) * (255 - alpha) + 127) / 255) as u8
    };
    Color {
        r: blend(r, bg.r()),
        g: blend(g, bg.g()),
        b: blend(b, bg.b()),
        a: 255,
    }
}

struct LineSyntax {
    parser: ParseState,
    highlight: HighlightState,
    scopes: ScopeStack,
    brackets: Option<Vec<u8>>,
}

impl LineSyntax {
    fn new(syntax: &SyntaxReference, highlighter: &Highlighter<'_>, brackets: bool) -> Self {
        Self {
            parser: ParseState::new(syntax),
            highlight: HighlightState::new(highlighter, ScopeStack::new()),
            scopes: ScopeStack::new(),
            brackets: brackets.then(Vec::new),
        }
    }

    fn tokens(
        &mut self,
        line: &str,
        syntaxes: &SyntaxSet,
        highlighter: &Highlighter<'_>,
        limit: usize,
    ) -> Option<Vec<Token>> {
        static TOKEN_SCOPES: OnceLock<[Scope; 7]> = OnceLock::new();
        let [
            comment,
            string,
            character,
            punctuation,
            doc,
            block_doc,
            line_doc,
        ] = TOKEN_SCOPES.get_or_init(|| {
            [
                "comment",
                "string",
                "constant.character",
                "punctuation.definition.comment",
                "comment.documentation",
                "comment.block.documentation",
                "comment.line.documentation",
            ]
            .map(|scope| Scope::new(scope).expect("fixed token scopes"))
        });
        let operations = self.parser.parse_line(line, syntaxes).ok()?;
        let mut styles =
            RangedHighlightIterator::new(&mut self.highlight, &operations, line, highlighter);
        let mut tokens = Vec::<Token>::new();
        let mut compact = false;
        let mut append = |token: Token| {
            // Limit paint data, not lexical state. Even an unpainted suffix can close
            // an outer bracket or open a block that continues on the next line.
            if tokens.len() > limit {
                return;
            }
            if !tokens
                .last_mut()
                .is_some_and(|last| last.merge(&token, compact))
            {
                tokens.push(token);
            }
            if !compact && tokens.len() > limit {
                // Many escape sequences can exhaust the budget inside one string.
                // Keep its base color and the boundaries needed for folding.
                compact = true;
                tokens.dedup_by(|next, previous| previous.merge(next, true));
            }
        };
        for (range, operation) in ScopeRangeIterator::new(&operations, line) {
            self.scopes.apply(operation).ok()?;
            if range.is_empty() {
                continue;
            }
            let (style, _, styled) = styles.next()?;
            debug_assert_eq!(range, styled);
            let scopes = self.scopes.as_slice();
            let is_comment = scopes.iter().any(|scope| comment.is_prefix_of(*scope));
            let documentation = scopes.iter().any(|scope| {
                [doc, block_doc, line_doc]
                    .iter()
                    .any(|kind| kind.is_prefix_of(*scope))
            }) && !scopes.iter().any(|scope| punctuation.is_prefix_of(*scope));
            let color = if documentation {
                [149, 149, 143]
            } else {
                [style.foreground.r, style.foreground.g, style.foreground.b]
            };
            let italics = style.font_style.contains(FontStyle::ITALIC);
            let literal_or_comment = is_comment
                || scopes
                    .iter()
                    .any(|scope| string.is_prefix_of(*scope) || character.is_prefix_of(*scope));
            let token = Token {
                end: range.end as u32,
                color,
                literal_or_comment,
                italics,
            };
            if !literal_or_comment && let Some(stack) = &mut self.brackets {
                let mut start = range.start;
                for (offset, byte) in line.as_bytes()[range.clone()].iter().copied().enumerate() {
                    let Some(color) = bracket_color(stack, byte) else {
                        continue;
                    };
                    let offset = range.start + offset;
                    if start < offset {
                        append(Token {
                            end: offset as u32,
                            ..token
                        });
                    }
                    start = offset + 1;
                    append(Token {
                        end: start as u32,
                        color,
                        ..token
                    });
                }
                if start == range.end {
                    continue;
                }
            }
            append(token);
        }
        // Flush scope changes at the end of the line even if no text follows them.
        let _ = styles.next();
        if tokens.len() > limit {
            tokens.clear();
        }
        Some(tokens)
    }
}

impl Token {
    fn merge(&mut self, next: &Self, compact: bool) -> bool {
        if self.literal_or_comment != next.literal_or_comment {
            return false;
        }
        if self.color != next.color || self.italics != next.italics {
            if !compact {
                return false;
            }
            if !self.literal_or_comment {
                // Preserve the matching colors of brackets on the dense row itself.
                if BRACKET_COLORS.contains(&self.color) || BRACKET_COLORS.contains(&next.color) {
                    return false;
                }
                let [r, g, b, _] = crate::chrome::CODE_TEXT.to_array();
                self.color = [r, g, b];
                self.italics = false;
            }
        }
        self.end = next.end;
        true
    }
}

fn bracket_color(stack: &mut Vec<u8>, byte: u8) -> Option<[u8; 3]> {
    let closer = match byte {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b')' | b']' | b'}' if stack.last() == Some(&byte) => {
            stack.pop();
            return Some(BRACKET_COLORS[stack.len() % BRACKET_COLORS.len()]);
        }
        _ => return None,
    };
    let color = BRACKET_COLORS[stack.len() % BRACKET_COLORS.len()];
    stack.push(closer);
    Some(color)
}

pub(crate) fn bracket_language(extension: &str) -> bool {
    matches!(
        extension,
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
    )
}

pub fn is_file_line(line: &PatchLine) -> bool {
    matches!(
        line.kind,
        PatchKind::Context | PatchKind::Added | PatchKind::Deleted
    )
}

/// Expand visual tabs at tab stops; preserve all source spaces, without reformatting.
pub fn display_text(text: &str) -> String {
    let (mut output, mut column) = (String::with_capacity(text.len()), 0);
    for c in text.chars() {
        if c == '\t' {
            let spaces = 4 - column % 4;
            output.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            output.push(if c.is_control() { ' ' } else { c });
            column += if c.is_ascii() { 1 } else { 2 };
        }
    }
    output
}

/// Bounded presentation preparation for source lines, shared by native showcase fixtures.
pub fn prepare(path: &str, lines: &[PatchLine], cancelled: impl Fn() -> bool) -> Presentation {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or(name.as_str(), |(_, ext)| ext);
    if matches!(ext, "json" | "jsonc") {
        return prepare_rows(
            ext,
            lines,
            cancelled,
            json::Lexer::default,
            json::Lexer::tokens,
        );
    }
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    let began = Instant::now();
    let syntaxes = SYNTAXES.get_or_init(two_face::syntax::extra_no_newlines);
    let syntax = syntax_for_path(syntaxes, &name, ext, lines);
    let highlighter = Highlighter::new(theme());
    let brackets = bracket_language(ext);
    let mut used = 0;
    prepare_rows(
        ext,
        lines,
        cancelled,
        || LineSyntax::new(syntax, &highlighter, brackets),
        |state, text, continuation| {
            if continuation || used >= MAX_TOKENS || began.elapsed() > Duration::from_secs(2) {
                return Vec::new();
            }
            let limit = 256.min(MAX_TOKENS - used);
            let tokens = state
                .tokens(text, syntaxes, &highlighter, limit)
                .unwrap_or_default();
            used += tokens.len();
            tokens
        },
    )
}

fn prepare_rows<T>(
    ext: &str,
    lines: &[PatchLine],
    cancelled: impl Fn() -> bool,
    init: impl Fn() -> T,
    mut highlight: impl FnMut(&mut T, &str, bool) -> Vec<Token>,
) -> Presentation {
    let (mut old, mut new) = (init(), init());
    let mut presentation = Presentation::default();
    let (mut previous_old, mut previous_new) = (None, None);
    let mut indent_unit = 0;
    for (source, line) in lines.iter().enumerate().filter(|(_, l)| is_file_line(l)) {
        if cancelled() {
            break;
        }
        let indent = line.text.chars().take_while(|c| *c == ' ').count();
        if line.new.is_some() && (2..=8).contains(&indent) {
            indent_unit = if indent_unit == 0 {
                indent
            } else {
                gcd(indent_unit, indent)
            };
        }
        // Preserve separate old/new lexical states. Removed comments/quotes must
        // never affect the new version, including when jumping across a partial file.
        if line
            .old
            .is_some_and(|n| previous_old.is_some_and(|p| n != p + 1))
        {
            old = init();
        }
        if line
            .new
            .is_some_and(|n| previous_new.is_some_and(|p| n != p + 1))
        {
            new = init();
        }
        let mut tokens = Vec::new();
        if line.old.is_some() {
            tokens = highlight(&mut old, &line.text, false);
        }
        if line.new.is_some() || line.old.is_none() {
            tokens = highlight(&mut new, &line.text, line.new.is_none());
        }
        if let Some(n) = line.old {
            previous_old = Some(n);
        }
        if let Some(n) = line.new {
            previous_new = Some(n);
        }
        presentation.rows.push(Row {
            source,
            indent,
            tokens,
        });
    }
    presentation.indent_width = if indent_unit >= 2 {
        indent_unit
    } else if matches!(ext, "json" | "jsonc" | "js" | "md" | "yaml" | "yml") {
        2
    } else {
        4
    };
    presentation
}
fn syntax_for_path<'a>(
    syntaxes: &'a SyntaxSet,
    name: &str,
    ext: &str,
    lines: &[PatchLine],
) -> &'a SyntaxReference {
    let alias = if name.starts_with(".env.") {
        "env"
    } else if name.starts_with("dockerfile.") {
        "Dockerfile"
    } else {
        match name {
            ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" | ".zprofile" | ".envrc" => "sh",
            _ => match ext {
                "psm1" | "psd1" => "ps1",
                "cmd" => "bat",
                "mjs" | "cjs" | "jsx" => "js",
                "jsonc" | "json5" => "json",
                "mdx" => "md",
                _ => ext,
            },
        }
    };
    syntaxes
        .find_syntax_by_extension(name)
        .or_else(|| syntaxes.find_syntax_by_extension(ext))
        .or_else(|| syntaxes.find_syntax_by_extension(alias))
        .or_else(|| {
            // Shebang recognition is in memory only. Never open another file,
            // consult project syntax settings or execute the interpreter.
            lines
                .iter()
                .find(|l| is_file_line(l) && l.new == Some(1))
                .or_else(|| lines.iter().find(|l| is_file_line(l) && l.old == Some(1)))
                .and_then(|l| {
                    syntaxes.find_syntax_by_first_line(l.text.trim_start_matches('\u{feff}'))
                })
        })
        .unwrap_or_else(|| syntaxes.find_syntax_plain_text())
}
fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: [u8; 3] = [255, 255, 255];
    const KEY: [u8; 3] = [130, 210, 206];
    const STRING: [u8; 3] = [227, 148, 220];
    const NUMBER: [u8; 3] = [235, 200, 141];
    const KEYWORD: [u8; 3] = [130, 210, 206];
    const VARIABLE: [u8; 3] = [135, 195, 255];
    const COMMENT: [u8; 3] = [102, 102, 100];
    const DOCUMENTATION: [u8; 3] = [149, 149, 143];

    fn line(kind: PatchKind, old: Option<u64>, new: Option<u64>, text: &str) -> PatchLine {
        PatchLine {
            kind,
            old,
            new,
            text: text.into(),
        }
    }
    fn at(row: &Row, text: &str, needle: &str) -> [u8; 3] {
        let start = text.find(needle).unwrap();
        row.tokens
            .iter()
            .find(|t| t.end as usize > start)
            .map_or(TEXT, |t| t.color)
    }
    #[test]
    fn json_tokens_keep_the_same_colors_on_added_deleted_and_context_rows() {
        let text = "  \"name\": \"sample\", \"count\": 42, \"enabled\": true";
        let lines = vec![
            line(PatchKind::Context, Some(1), Some(1), "{"),
            line(PatchKind::Deleted, Some(2), None, text),
            line(PatchKind::Added, None, Some(2), text),
            line(PatchKind::Context, Some(3), Some(3), "}"),
        ];
        let p = prepare("config.json", &lines, || false);
        let old = &p.rows[1];
        let new = &p.rows[2];
        for token in ["name", "sample", "42", "true"] {
            assert_eq!(at(old, text, token), at(new, text, token));
        }
        assert_eq!(at(new, text, "name"), KEY);
        assert_eq!(at(new, text, "sample"), STRING);
        assert_eq!(at(new, text, "42"), NUMBER);
        assert_eq!(at(new, text, "true"), [214, 214, 221]);
        assert_eq!(p.indent_width, 2);
    }
    #[test]
    fn json_brackets_survive_long_escaped_strings_and_dense_rows() {
        let command = serde_json::to_string(&"cmd(\"file}]\") ".repeat(180)).unwrap();
        let dense = format!("    {{\"items\": [{}]}},", "0,".repeat(300) + "1");
        // Brackets inside many distinct string literals must not affect the stack.
        let overflow = format!(
            "    \"many\": {}",
            serde_json::to_string(&vec!["}"; 300]).unwrap()
        );
        let source = [
            "{",
            "  \"options\": {",
            "    \"allow\": [",
            &command,
            "    ],",
            "    \"dense\":",
            &dense,
            &overflow,
            "  }",
            "}",
        ];
        serde_json::from_str::<serde_json::Value>(&source.join("\n")).unwrap();
        let lines: Vec<_> = source
            .iter()
            .enumerate()
            .map(|(i, text)| line(PatchKind::Context, None, Some(i as u64 + 1), text))
            .collect();
        let result = prepare("settings.local.json", &lines, || false);
        for (index, needle, depth) in [
            (4, "]", 2),
            (6, "]", 0),
            (6, "}", 2),
            (8, "}", 1),
            (9, "}", 0),
        ] {
            assert_eq!(
                at(&result.rows[index], source[index], needle),
                BRACKET_COLORS[depth]
            );
        }
        assert_eq!(at(&result.rows[3], &command, "cmd"), STRING);
        assert_eq!(at(&result.rows[7], &overflow, "}"), STRING);
        assert_eq!(at(&result.rows[7], &overflow, "]"), BRACKET_COLORS[2]);
        for index in [3, 6, 7] {
            let tokens = &result.rows[index].tokens;
            assert!(tokens.len() > 256);
            assert_eq!(tokens.last().unwrap().end as usize, source[index].len());
        }
    }

    #[test]
    fn jsonc_tracks_comments_and_escapes_across_dense_and_split_rows() {
        let dense = format!("  \"many\": [{}false],", r#""中\"}]\t",-2,"#.repeat(14500));
        let lines = [
            line(PatchKind::Context, None, Some(1), "{"),
            line(PatchKind::Context, None, Some(2), &dense),
            line(PatchKind::Context, None, Some(3), " /* [ }"),
            line(
                PatchKind::Context,
                None,
                Some(4),
                " ] */ \"next\": [\"abc\\",
            ),
            line(PatchKind::Context, None, None, "\"}]\", 123] // }"),
            line(PatchKind::Context, None, Some(5), "}"),
        ];
        let p = prepare("DENSE.JSONC", &lines, || false);
        assert!(p.rows[1].tokens.len() > 100_000);
        assert_eq!(at(&p.rows[1], &dense, "中"), STRING);
        assert_eq!(at(&p.rows[1], &dense, "-2"), NUMBER);
        assert_eq!(at(&p.rows[1], &dense, "],"), BRACKET_COLORS[1]);
        assert_eq!(at(&p.rows[3], &lines[3].text, "]"), COMMENT);
        assert_eq!(at(&p.rows[3], &lines[3].text, "next"), KEY);
        assert_eq!(at(&p.rows[4], &lines[4].text, "}]"), STRING);
        assert_eq!(at(&p.rows[4], &lines[4].text, "] //"), BRACKET_COLORS[1]);
        assert_eq!(at(&p.rows[5], "}", "}"), BRACKET_COLORS[0]);
        for (row, line) in p.rows.iter().zip(&lines) {
            assert!(
                row.tokens
                    .iter()
                    .all(|t| line.text.is_char_boundary(t.end as usize))
            );
            assert_eq!(row.tokens.last().unwrap().end as usize, line.text.len());
        }
    }

    #[test]
    fn qoder_typescript_colors_and_matched_brackets_preserve_string_contents() {
        let source = [
            "interface EditorOptions {",
            "  name: string;",
            "}",
            "export function show(options: EditorOptions) {",
            r#"  return [{ label: "保留 [括号]" }];"#,
            "}",
        ];
        let lines: Vec<_> = source
            .iter()
            .enumerate()
            .map(|(index, text)| line(PatchKind::Context, None, Some(index as u64 + 1), text))
            .collect();
        let result = prepare("EditorSample.ts", &lines, || false);
        for (row, text, expected) in [
            (0, "interface", KEYWORD),
            (0, "EditorOptions", [239, 176, 128]),
            (0, "{", BRACKET_COLORS[0]),
            (2, "}", BRACKET_COLORS[0]),
            (3, "show", [239, 176, 128]),
            (4, "[{", BRACKET_COLORS[1]),
            (4, "{ label", BRACKET_COLORS[2]),
            (4, "[括号]", STRING),
            (4, "}]", BRACKET_COLORS[2]),
        ] {
            assert_eq!(at(&result.rows[row], source[row], text), expected, "{text}");
        }
    }

    #[test]
    fn markdown_code_and_unknown_files_use_language_rules_without_reformatting() {
        let lines = vec![
            line(PatchKind::Hunk, None, None, "@@ -1 +1 @@"),
            line(PatchKind::Note, None, None, "new file mode 100644"),
            line(PatchKind::Added, None, Some(1), "# Heading"),
            line(
                PatchKind::Added,
                None,
                Some(2),
                "  - **bold** and `code` [Guide](docs/a.md)",
            ),
            line(PatchKind::Added, None, Some(3), "```json"),
            line(PatchKind::Added, None, Some(4), "{\"count\": 42}"),
            line(PatchKind::Added, None, Some(5), "```"),
        ];
        let p = prepare("readme.md", &lines, || false);
        assert_eq!(p.rows.len(), 5);
        assert_eq!(p.rows[0].source, 2);
        for (row, value, expected) in [
            (0, "#", [214, 214, 221]),
            (0, "Heading", [214, 214, 221]),
            (1, "code", [227, 148, 220]),
            (1, "Guide", [170, 160, 250]),
            (1, "docs/a.md", [104, 183, 255]),
            (1, "**", [248, 199, 98]),
        ] {
            assert_eq!(
                at(&p.rows[row], &lines[row + 2].text, value),
                expected,
                "{value}"
            );
        }
        assert_eq!(display_text(" \tvalue\tend"), "    value   end");
        let plain = prepare("unknown.zzz", &lines[2..3], || false);
        assert_eq!(at(&plain.rows[0], &lines[2].text, "Heading"), TEXT);
        let code = vec![
            line(PatchKind::Deleted, Some(1), None, "/* removed open comment"),
            line(PatchKind::Added, None, Some(1), "const answer = 42;"),
        ];
        let p = prepare("file.js", &code, || false);
        assert_eq!(at(&p.rows[1], &code[1].text, "42"), NUMBER);
    }

    #[test]
    fn common_scripts_and_configuration_files_select_real_language_grammars() {
        let set = two_face::syntax::extra_no_newlines();
        for (path, extension) in [
            ("tasks.PS1", "ps1"),
            ("module.psm1", "psm1"),
            ("module.psd1", "psd1"),
            ("setup.cmd", "cmd"),
            ("setup.bat", "bat"),
            ("build.sh", "sh"),
            (".bashrc", "bashrc"),
            (".zshrc", "zshrc"),
            ("task.py", "py"),
            ("app.js", "js"),
            ("app.mjs", "mjs"),
            ("app.cjs", "cjs"),
            ("types.ts", "ts"),
            ("App.tsx", "tsx"),
            ("App.jsx", "jsx"),
            ("Dockerfile", "dockerfile"),
            ("Dockerfile.dev", "dev"),
            ("Cargo.toml", "toml"),
            ("settings.ini", "ini"),
            (".env", "env"),
            (".env.production", "production"),
            ("build.yml", "yml"),
            ("settings.jsonc", "jsonc"),
            ("Makefile", "makefile"),
            ("CMakeLists.txt", "txt"),
        ] {
            let syntax = syntax_for_path(&set, &path.to_ascii_lowercase(), extension, &[]);
            assert_ne!(syntax.name, "Plain Text", "No grammar for {path}");
            if matches!(extension, "ts" | "tsx") {
                assert!(
                    syntax.name.contains("TypeScript"),
                    "{path}: {}",
                    syntax.name
                );
            }
        }
    }

    #[test]
    fn ordinary_comments_use_the_same_muted_theme_color_across_grammars() {
        for (path, text, marker) in [
            ("example.py", "# 留下说明", "#"),
            ("example.sh", "# 留下说明", "#"),
            ("example.ps1", "# 留下说明", "#"),
            ("example.rb", "# 留下说明", "#"),
            ("example.rs", "// 留下说明", "//"),
            ("example.ts", "// 留下说明", "//"),
            ("example.js", "// 留下说明", "//"),
            ("example.cpp", "// 留下说明", "//"),
            ("example.java", "// 留下说明", "//"),
            ("example.go", "// 留下说明", "//"),
            ("example.css", "/* 留下说明 */", "/*"),
            ("example.html", "<!-- 留下说明 -->", "<!--"),
            ("example.sql", "-- 留下说明", "--"),
            ("example.yaml", "# 留下说明", "#"),
            ("example.toml", "# 留下说明", "#"),
            ("example.ini", "; 留下说明", ";"),
        ] {
            let lines = [line(PatchKind::Context, None, Some(1), text)];
            let p = prepare(path, &lines, || false);
            assert_eq!(at(&p.rows[0], text, marker), COMMENT, "{path}: {marker}");
            assert_eq!(at(&p.rows[0], text, "说明"), COMMENT, "{path}: {text}");
            assert!(
                p.rows[0]
                    .tokens
                    .iter()
                    .all(|token| token.literal_or_comment && token.italics),
                "{path}"
            );
        }
    }

    #[test]
    fn documentation_comments_and_strings_use_distinct_theme_colors() {
        let python = [
            "# Python 注释",
            "\"\"\"Python 文档字符串",
            "第二行\"\"\"",
            "value = 'a # inside a string'  # 行尾注释",
        ];
        let rust = [
            "// Rust 注释",
            "/* 块注释",
            "第二行 */",
            "/// 文档注释",
            "fn main() {",
        ];
        let typescript = ["// 普通注释", "/** 文档注释 */", "const label = 'text';"];
        for (path, texts, expected) in [
            (
                "example.py",
                python.as_slice(),
                &[
                    (0, "#", COMMENT),
                    (1, "\"\"\"", COMMENT),
                    (1, "文档", DOCUMENTATION),
                    (2, "\"\"\"", COMMENT),
                    (3, "# inside", STRING),
                    (3, "# 行尾", COMMENT),
                ][..],
            ),
            (
                "example.rs",
                rust.as_slice(),
                &[
                    (1, "/*", COMMENT),
                    (2, "*/", COMMENT),
                    (3, "///", COMMENT),
                    (3, "文档", DOCUMENTATION),
                    (4, "{", BRACKET_COLORS[0]),
                ][..],
            ),
            (
                "example.ts",
                typescript.as_slice(),
                &[
                    (0, "//", COMMENT),
                    (1, "文档", DOCUMENTATION),
                    (2, "text", STRING),
                ][..],
            ),
        ] {
            let lines = texts
                .iter()
                .enumerate()
                .map(|(idx, text)| line(PatchKind::Context, None, Some(idx as u64 + 1), text))
                .collect::<Vec<_>>();
            let p = prepare(path, &lines, || false);
            for &(row, text, color) in expected {
                assert_eq!(
                    at(&p.rows[row], texts[row], text),
                    color,
                    "{path}: {text:?}"
                );
                let offset = texts[row].find(text).unwrap() as u32;
                let token = p.rows[row]
                    .tokens
                    .iter()
                    .find(|token| token.end > offset)
                    .unwrap();
                assert_eq!(token.literal_or_comment, text != "{", "{path}: {text:?}");
            }
        }
    }

    #[test]
    fn powershell_distinguishes_keywords_variables_types_commands_strings_and_comments() {
        let texts = [
            "# 注释只作为文字显示，不运行脚本",
            "param([switch]$List, [string]$Item)",
            "if ($List -and $env:USERPROFILE) {",
            "    Write-Host \"Hello $Item\"; $count = 42 # trailing comment",
            "    $literal = 'literal $Item'; $enabled = $true",
            "}",
        ];
        for path in ["test.ps1", "module.psm1", "module.psd1", "TEST.PS1"] {
            let lines: Vec<_> = texts
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    line(
                        PatchKind::Context,
                        Some(i as u64 + 1),
                        Some(i as u64 + 1),
                        t,
                    )
                })
                .collect();
            let p = prepare(path, &lines, || false);
            for (i, token, expected) in [
                (0, "注释", COMMENT),
                (1, "param", KEYWORD),
                (1, "List", VARIABLE),
                (2, "if", KEYWORD),
                (2, "USERPROFILE", VARIABLE),
                (3, "Write-Host", [239, 176, 128]),
                (3, "Hello", STRING),
                (3, "Item", VARIABLE),
                (3, "42", NUMBER),
                (3, "trailing", COMMENT),
                (4, "literal $Item", STRING),
            ] {
                assert_eq!(at(&p.rows[i], texts[i], token), expected, "{path}: {token}");
            }
        }
    }

    #[test]
    fn powershell_multiline_states_and_diff_versions_stay_independent() {
        let texts = [
            "<# block comment",
            "comment $var",
            "#>",
            "$text = @\"",
            "hello $name",
            "\"@",
            "if ($true) { $answer = 42 }",
        ];
        let mut lines: Vec<_> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| {
                line(
                    PatchKind::Context,
                    Some(i as u64 + 1),
                    Some(i as u64 + 1),
                    t,
                )
            })
            .collect();
        lines.push(line(
            PatchKind::Deleted,
            Some(8),
            None,
            "<# deleted unclosed comment",
        ));
        lines.push(line(PatchKind::Added, None, Some(8), "$next = 7 # comment"));
        let p = prepare("test.ps1", &lines, || false);
        assert_eq!(at(&p.rows[1], texts[1], "comment"), COMMENT);
        assert_eq!(at(&p.rows[4], texts[4], "hello"), STRING);
        assert_eq!(at(&p.rows[4], texts[4], "name"), VARIABLE);
        assert_eq!(at(&p.rows[6], texts[6], "if"), KEYWORD);
        assert_eq!(at(&p.rows[8], &lines[8].text, "7"), NUMBER);
        assert_eq!(at(&p.rows[8], &lines[8].text, "comment"), COMMENT);
        assert_eq!(p.rows[8].indent, 0);
    }

    #[test]
    fn other_scripts_shebangs_and_unknown_files_keep_source_and_cancel_promptly() {
        for (path, text, word) in [
            ("setup.cmd", "if defined NAME echo hello", "if"),
            ("setup.bat", "rem comment", "comment"),
            ("build.sh", "if [ -n \"$HOME\" ]; then", "if"),
            ("task.py", "def hello(name): # comment", "def"),
            ("app.ts", "interface User { name: string }", "interface"),
            (
                "App.tsx",
                "export const App = () => <div>Hello</div>;",
                "export",
            ),
            ("Dockerfile.dev", "FROM alpine:3.20", "FROM"),
            ("Cargo.toml", "name = \"demo\"", "demo"),
        ] {
            let lines = vec![line(PatchKind::Added, None, Some(1), text)];
            let p = prepare(path, &lines, || false);
            assert_ne!(at(&p.rows[0], text, word), TEXT, "{path}: {word}");
            assert_eq!(lines[0].text, text);
        }
        let lines = vec![
            line(
                PatchKind::Context,
                Some(1),
                Some(1),
                "#!/usr/bin/env python3",
            ),
            line(PatchKind::Context, Some(2), Some(2), "def hello():"),
        ];
        let p = prepare("scripts/runner", &lines, || false);
        assert_ne!(at(&p.rows[1], &lines[1].text, "def"), TEXT);
        let p = prepare("file.unknown-type", &lines[1..], || false);
        assert_eq!(at(&p.rows[0], &lines[1].text, "def"), TEXT);
        assert!(prepare("file.ps1", &lines, || true).rows.is_empty());
    }
}
