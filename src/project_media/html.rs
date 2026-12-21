//! Convert a complete local HTML document into inert, owned layout data on the file worker.
mod style;
use super::{MAX_INLINE_IMAGES, MAX_INLINE_PIXELS, PreviewImage, local_target, read_image};
use crate::project_files::{FileError, resolve};
use egui::{Color32, text::LayoutJob};
use scraper::{ElementRef, Html};
use simplecss::StyleSheet;
use std::{collections::BTreeMap, io::Read, ops::Range, path::Path, sync::Arc};
use style::Style;

const MAX_ELEMENTS: usize = 4096;
const MAX_CSS: usize = 32 * 1024;

#[derive(Debug)]
pub struct Page {
    pub(crate) body: Block,
    pub(crate) background: Color32,
    pub(crate) empty: bool,
    pub(crate) needs_script: bool,
    pub(crate) source: Arc<str>,
    pub(crate) images: BTreeMap<String, Arc<PreviewImage>>,
}
#[derive(Debug)]
pub(crate) struct Block {
    pub style: Style,
    pub anchor: Option<String>,
    pub items: Vec<Item>,
}
#[derive(Debug)]
pub(crate) enum Item {
    Block(Block),
    Paragraph(Paragraph),
    Image {
        uri: String,
        width: Option<f32>,
        link: Option<Arc<str>>,
    },
    Rule,
}
#[derive(Default, Debug)]
pub(crate) struct Paragraph {
    pub job: LayoutJob,
    pub links: Vec<(Range<usize>, Arc<str>)>,
    chars: usize,
    space: bool,
}

impl Block {
    fn empty(&self) -> bool {
        self.items
            .iter()
            .all(|item| matches!(item, Item::Block(child) if child.empty()))
    }
}

impl Paragraph {
    fn append(&mut self, text: &str, style: Style, link: Option<&Arc<str>>) {
        let mut value = String::new();
        if style.pre {
            value.push_str(text);
        } else {
            for ch in text.chars() {
                if ch.is_ascii_whitespace() {
                    self.space = true;
                    continue;
                }
                if self.space
                    && (!value.is_empty()
                        || (!self.job.text.is_empty() && !self.job.text.ends_with('\n')))
                {
                    value.push(' ');
                }
                self.space = false;
                value.push(ch);
            }
        }
        if value.is_empty() {
            return;
        }
        let start = self.chars;
        self.chars += value.chars().count();
        if let Some(href) = link {
            self.links.push((start..self.chars, href.clone()));
        }
        self.job.append(&value, 0., style.format());
    }
    fn flush(&mut self, block: &mut Block) {
        if !self.job.text.is_empty() {
            self.job.halign = block.style.align;
            block.items.push(Item::Paragraph(std::mem::take(self)));
        }
        self.space = false;
    }
}

struct Builder<'a> {
    root: &'a Path,
    document: &'a Path,
    sheet: StyleSheet<'a>,
    images: BTreeMap<String, Arc<PreviewImage>>,
    sources: BTreeMap<String, Option<String>>,
    pixels: usize,
    cancelled: &'a dyn Fn() -> bool,
}

impl Builder<'_> {
    fn image(&mut self, src: &str) -> Result<Option<String>, FileError> {
        if let Some(uri) = self.sources.get(src) {
            return Ok(uri.clone());
        }
        if self.sources.len() >= MAX_INLINE_IMAGES || src.trim().is_empty() {
            return Ok(None);
        }
        let result = local_target(self.document, src)
            .and_then(|path| read_image(self.root, &path, true, &self.cancelled));
        let uri = match result {
            Ok(image) if self.pixels + image.pixels.pixels.len() <= MAX_INLINE_PIXELS => {
                self.pixels += image.pixels.pixels.len();
                let uri = format!("ai-terminal-html://{}", uuid::Uuid::new_v4().simple());
                self.images.insert(uri.clone(), Arc::new(image));
                Some(uri)
            }
            Err(FileError::Cancelled) => return Err(FileError::Cancelled),
            _ => None,
        };
        self.sources.insert(src.to_owned(), uri.clone());
        Ok(uri)
    }

    fn children(
        &mut self,
        el: ElementRef<'_>,
        style: Style,
        link: Option<&Arc<str>>,
        block: &mut Block,
        p: &mut Paragraph,
        depth: usize,
    ) -> Result<(), FileError> {
        if depth > 32 {
            return Err(FileError::TooLarge);
        }
        let mut number = el
            .attr("start")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(1);
        for node in el.children() {
            if (self.cancelled)() {
                return Err(FileError::Cancelled);
            }
            if let Some(text) = node.value().as_text() {
                p.append(text, style, link);
                continue;
            }
            let Some(child) = ElementRef::wrap(node) else {
                continue;
            };
            let name = child.value().name();
            if child.attr("hidden").is_some()
                || (name == "dialog" && child.attr("open").is_none())
                || matches!(
                    name,
                    "script"
                        | "style"
                        | "head"
                        | "title"
                        | "link"
                        | "meta"
                        | "template"
                        | "iframe"
                        | "frame"
                        | "object"
                        | "embed"
                        | "svg"
                        | "canvas"
                        | "audio"
                        | "video"
                        | "source"
                        | "input"
                        | "base"
                )
            {
                continue;
            }
            let s = style.child(child, &self.sheet);
            if s.hidden {
                continue;
            }
            let href = if name == "a" {
                child.attr("href").map(Arc::<str>::from)
            } else {
                None
            };
            let link = href.as_ref().or(link);
            match name {
                "br" => {
                    // A following run can have a different font size and baseline.
                    // Keep each explicit line break in its own layout.
                    if p.job.text.is_empty() {
                        p.job.append(" ", 0., s.format());
                    }
                    p.flush(block);
                }
                "hr" => {
                    p.flush(block);
                    block.items.push(Item::Rule);
                }
                "img" => {
                    if let Some(uri) = self.image(child.attr("src").unwrap_or(""))? {
                        p.flush(block);
                        block.items.push(Item::Image {
                            uri,
                            width: s.width,
                            link: link.cloned(),
                        });
                    } else {
                        p.append(child.attr("alt").unwrap_or(""), s, link);
                    }
                }
                _ if s.block => {
                    p.flush(block);
                    let mut nested = Block {
                        style: s,
                        anchor: child.attr("id").map(str::to_owned),
                        items: vec![],
                    };
                    if name == "li" {
                        if el.value().name() == "ol" {
                            p.append(&format!("{number}. "), s, None);
                            number = number.saturating_add(1);
                        } else {
                            p.append("• ", s, None);
                        }
                    }
                    self.children(child, s, link, &mut nested, p, depth + 1)?;
                    p.flush(&mut nested);
                    block.items.push(Item::Block(nested));
                }
                _ => self.children(child, s, link, block, p, depth + 1)?,
            }
        }
        Ok(())
    }
}

// Read only project-local stylesheets. CSS imports, url() and font sources never load resources.
fn styles(root: &Path, document: &Path, dom: &Html) -> String {
    let mut css = String::new();
    let mut remaining = 4;
    for el in dom.tree.nodes().filter_map(ElementRef::wrap) {
        match el.value().name() {
            "style" => {
                for part in el.text() {
                    if css.len() + part.len() + 1 > MAX_CSS {
                        return css;
                    }
                    css.push_str(part);
                    css.push('\n');
                }
            }
            "link"
                if remaining > 0
                    && el
                        .attr("rel")
                        .is_some_and(|s| s.eq_ignore_ascii_case("stylesheet")) =>
            {
                remaining -= 1;
                let Some(path) = el
                    .attr("href")
                    .and_then(|href| local_target(document, href).ok())
                else {
                    continue;
                };
                if !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("css"))
                {
                    continue;
                }
                let Ok(path) = resolve(root, &path) else {
                    continue;
                };
                if !path.is_file() {
                    continue;
                }
                let Ok(file) = std::fs::File::open(path) else {
                    continue;
                };
                let mut text = String::new();
                if file
                    .take(MAX_CSS as u64 + 1)
                    .read_to_string(&mut text)
                    .is_ok()
                    && css.len() + text.len() < MAX_CSS
                {
                    css.push_str(&text);
                    css.push('\n');
                }
            }
            _ => {}
        }
    }
    css
}

fn javascript(el: ElementRef<'_>) -> bool {
    if el.value().name() != "script" {
        return false;
    }
    let kind = el
        .attr("type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    [
        "",
        "module",
        "text/javascript",
        "application/javascript",
        "text/ecmascript",
        "application/ecmascript",
    ]
    .iter()
    .any(|v| kind.eq_ignore_ascii_case(v))
        && (el.attr("src").is_some() || el.text().any(|s| !s.trim().is_empty()))
}

// A client-rendered page can have real navigation and a footer but no main
// content yet. Look only at the primary region, never at an arbitrary spinner.
fn script_placeholder(body: ElementRef<'_>) -> bool {
    let primary = body
        .descendants()
        .filter_map(ElementRef::wrap)
        .find(|el| {
            el.attr("hidden").is_none()
                && (el.value().name() == "main" || el.attr("role") == Some("main"))
        })
        .or_else(|| {
            body.descendants().filter_map(ElementRef::wrap).find(|el| {
                el.attr("hidden").is_none()
                    && matches!(el.attr("id"), Some("app" | "root" | "__next"))
            })
        });
    let region = primary.unwrap_or(body);
    let mut label = String::new();
    for node in region.descendants() {
        if let Some(el) = ElementRef::wrap(node)
            && matches!(el.value().name(), "img" | "picture" | "table" | "pre")
        {
            return false;
        }
        if let Some(text) = node.value().as_text() {
            if node.parent().and_then(ElementRef::wrap).is_some_and(|el| {
                matches!(
                    el.value().name(),
                    "style" | "script" | "template" | "noscript"
                )
            }) {
                continue;
            }
            label.push_str(text.trim());
            if label.len() > 64 {
                return false;
            }
        }
    }
    let label = label.trim_end_matches(['.', '…', '。']).trim_end();
    label.eq_ignore_ascii_case("loading")
        || matches!(label, "正在加载" | "加载中")
        || (primary.is_some() && label.is_empty() && region.attr("aria-busy") == Some("true"))
}

pub(crate) fn prepare(
    root: &Path,
    document: &Path,
    text: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Page>, FileError> {
    if text.matches('<').count() > MAX_ELEMENTS * 2 {
        return Ok(None);
    }
    let dom = Html::parse_document(text);
    if dom.tree.nodes().take(MAX_ELEMENTS * 2 + 1).count() > MAX_ELEMENTS * 2 {
        return Ok(None);
    }
    let html = dom.root_element();
    let Some(body) = html.child_elements().find(|e| e.value().name() == "body") else {
        return Ok(None);
    };
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let css = styles(root, document, &dom);
    let mut sheet = StyleSheet::parse(&css);
    // Bound both the rule scans and descendant-selector backtracking.
    sheet.rules.truncate(256);
    sheet
        .rules
        .retain(|r| r.selector.to_string().split_whitespace().count() <= 3);
    let base = Style::default().child(html, &sheet);
    let style = base.child(body, &sheet);
    let mut builder = Builder {
        root,
        document,
        sheet,
        images: BTreeMap::new(),
        sources: BTreeMap::new(),
        pixels: 0,
        cancelled,
    };
    let mut block = Block {
        style,
        anchor: None,
        items: vec![],
    };
    let mut p = Paragraph::default();
    if !base.hidden && !style.hidden && body.attr("hidden").is_none() {
        match builder.children(body, style, None, &mut block, &mut p, 0) {
            Ok(()) => p.flush(&mut block),
            Err(FileError::TooLarge) => return Ok(None),
            Err(err) => return Err(err),
        }
    }
    let background = if style.fill != Color32::TRANSPARENT {
        style.fill
    } else if base.fill != Color32::TRANSPARENT {
        base.fill
    } else {
        Color32::WHITE
    };
    let empty = block.empty();
    let needs_script = (empty || script_placeholder(body))
        && html
            .descendants()
            .filter_map(ElementRef::wrap)
            .any(javascript);
    Ok(Some(Page {
        empty,
        needs_script,
        source: Arc::from(text),
        body: block,
        background,
        images: builder.images,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_shell_detection_ignores_chrome_but_preserves_real_static_content() {
        let requires_script = |text: &str| {
            prepare(Path::new("."), Path::new("x.html"), text, &|| false)
                .unwrap()
                .unwrap()
                .needs_script
        };
        assert!(requires_script(
            r#"<nav>Overview</nav><main><div>正在加载...</div></main><dialog>OK</dialog><script>start()</script>"#
        ));
        assert!(requires_script(
            r#"<div id="app">Loading…</div><script type="module" src="app.js"></script>"#
        ));
        assert!(requires_script(
            r#"<div role="main" aria-busy="true"></div><script src="app.js"></script>"#
        ));
        for text in [
            "<main>正在加载...</main>",
            "<main>Loading...</main><script type='application/json'>{}</script>",
            "<main>Loading...<p>Ready</p></main><script>start()</script>",
            "<main><img alt='photo'>Loading...</main><script>start()</script>",
            "<main>Article</main><aside>Loading...</aside><script>start()</script>",
        ] {
            assert!(!requires_script(text), "{text}");
        }
    }

    #[test]
    fn interactive_source_preserves_script_references_and_hides_closed_dialogs() {
        let parse = |text: &str| {
            prepare(Path::new("."), Path::new("x.html"), text, &|| false)
                .unwrap()
                .unwrap()
        };
        let source = include_str!("../../tests/fixtures/preview/dynamic.html");
        let external = format!("{source}<script src='vendor.js'></script>");
        let page = parse(&external);
        assert!(page.needs_script);
        assert_eq!(&*page.source, external);
        assert!(parse("<dialog>Hidden</dialog>").empty);
        assert!(!parse("<dialog open>Visible</dialog>").empty);
        assert!(!parse("<main>Ready</main><script>start()</script>").needs_script);
    }

    #[test]
    fn html_images_stay_local_and_share_the_decode_budget() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let png = image::RgbImage::new(4, 2);
        png.save(root.join("local #1.png")).unwrap();
        png.save(dir.path().join("outside.png")).unwrap();
        let text = r#"<img src="local%20%231.png"><img src="local%20%231.png">
            <img src="../outside.png" alt="outside"><img src="https://example.invalid/a.png">
            <img src="file:///untrusted.png"><img src="data:image/png;base64,AA==">"#;
        let page = prepare(&root, Path::new("x.html"), text, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(page.images.len(), 1);
        assert_eq!(page.images.values().next().unwrap().original, [4, 2]);
        assert_eq!(
            page.body
                .items
                .iter()
                .filter(|i| matches!(i, Item::Image { .. }))
                .count(),
            2
        );
        assert!(matches!(
            prepare(&root, Path::new("x.html"), text, &|| true),
            Err(FileError::Cancelled)
        ));
    }
}
