//! A small, bounded subset of author CSS for the native document reader.
use egui::{Align, Color32, FontFamily, FontId, Stroke, TextFormat};
use scraper::ElementRef;
use simplecss::{AttributeOperator, Element, PseudoClass, StyleSheet};

struct Node<'a>(ElementRef<'a>);
impl Element for Node<'_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent().and_then(ElementRef::wrap).map(Self)
    }
    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_siblings().find_map(ElementRef::wrap).map(Self)
    }
    fn has_local_name(&self, name: &str) -> bool {
        self.0.value().name() == name
    }
    fn attribute_matches(&self, name: &str, op: AttributeOperator<'_>) -> bool {
        self.0.attr(name).is_some_and(|s| op.matches(s))
    }
    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        match class {
            PseudoClass::FirstChild => self.prev_sibling_element().is_none(),
            PseudoClass::Link => self.0.attr("href").is_some(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum LineHeight {
    Multiple(f32),
    Length(f32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Style {
    pub color: Color32,
    pub fill: Color32,
    pub padding: egui::Margin,
    pub margin: egui::Margin,
    pub radius: u8,
    pub width: Option<f32>,
    pub max_width: Option<f32>,
    pub centered: bool,
    pub align: Align,
    pub columns: usize,
    pub gap: f32,
    pub block: bool,
    pub hidden: bool,
    pub pre: bool,
    pub size: f32,
    bold: bool,
    mono: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    line: LineHeight,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: Color32::from_rgb(28, 32, 38),
            fill: Color32::TRANSPARENT,
            margin: egui::Margin::ZERO,
            padding: egui::Margin::ZERO,
            radius: 0,
            width: None,
            max_width: None,
            centered: false,
            align: Align::Min,
            columns: 1,
            gap: 0.,
            block: true,
            hidden: false,
            pre: false,
            size: 16.,
            bold: false,
            mono: false,
            italic: false,
            strike: false,
            underline: false,
            line: LineHeight::Multiple(1.5),
        }
    }
}

impl Style {
    pub fn format(&self) -> TextFormat {
        use crate::appearance::{MARKDOWN_BODY_FAMILY, MARKDOWN_BOLD_FAMILY, MARKDOWN_CODE_FAMILY};
        let family = if self.mono {
            MARKDOWN_CODE_FAMILY
        } else if self.bold {
            MARKDOWN_BOLD_FAMILY
        } else {
            MARKDOWN_BODY_FAMILY
        };
        TextFormat {
            font_id: FontId::new(self.size, FontFamily::Name(family.into())),
            line_height: Some(match self.line {
                LineHeight::Multiple(factor) => self.size * factor,
                LineHeight::Length(px) => px.clamp(self.size, 3. * self.size),
            }),
            color: self.color,
            italics: self.italic,
            underline: if self.underline {
                Stroke::new(1., self.color)
            } else {
                Stroke::NONE
            },
            strikethrough: if self.strike {
                Stroke::new(1., self.color)
            } else {
                Stroke::NONE
            },
            background: if self.block {
                Color32::TRANSPARENT
            } else {
                self.fill
            },
            ..Default::default()
        }
    }

    pub fn child(self, el: ElementRef<'_>, sheet: &StyleSheet<'_>) -> Self {
        let tag = el.value().name();
        let mut s = Self {
            color: self.color,
            size: self.size,
            align: self.align,
            line: self.line,
            italic: self.italic,
            bold: self.bold,
            mono: self.mono,
            underline: self.underline,
            strike: self.strike,
            pre: self.pre,
            block: matches!(
                tag,
                "html"
                    | "body"
                    | "div"
                    | "main"
                    | "article"
                    | "section"
                    | "header"
                    | "footer"
                    | "aside"
                    | "nav"
                    | "address"
                    | "figure"
                    | "figcaption"
                    | "center"
                    | "blockquote"
                    | "p"
                    | "pre"
                    | "table"
                    | "thead"
                    | "tbody"
                    | "tr"
                    | "td"
                    | "th"
                    | "tfoot"
                    | "caption"
                    | "form"
                    | "ul"
                    | "ol"
                    | "li"
                    | "dl"
                    | "dt"
                    | "dd"
                    | "details"
                    | "summary"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
            ),
            ..Self::default()
        };
        match tag {
            "body" => s.margin = egui::Margin::same(8),
            "p" | "dl" | "table" => s.margin.bottom = 14,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                s.bold = true;
                s.size = (s.size
                    * match tag {
                        "h1" => 2.,
                        "h2" => 1.5,
                        "h3" => 1.25,
                        "h4" => 1.,
                        _ => 0.9,
                    })
                .min(80.);
                s.line = LineHeight::Multiple(1.3);
                s.margin = egui::Margin {
                    top: 14,
                    bottom: 10,
                    ..Default::default()
                };
            }
            "strong" | "b" | "dt" | "summary" => s.bold = true,
            "s" | "del" | "strike" => s.strike = true,
            "i" | "em" => s.italic = true,
            "u" | "ins" => s.underline = true,
            "mark" => {
                s.fill = Color32::YELLOW;
                s.color = Color32::BLACK;
            }
            "code" | "kbd" | "samp" | "pre" => {
                s.mono = true;
                if tag == "pre" {
                    s.pre = true;
                    s.padding = egui::Margin::same(12);
                    s.margin.bottom = 12;
                    s.fill = Color32::from_black_alpha(12);
                }
            }
            "a" if el.attr("href").is_some() => {
                s.color = Color32::from_rgb(17, 104, 201);
                s.underline = true;
            }
            "blockquote" => {
                s.padding.left = 16;
                s.margin.bottom = 12;
            }
            "ul" | "ol" => {
                s.padding.left = 16;
                s.margin.bottom = 10;
            }
            "li" => s.margin.bottom = 4,
            "tr" => s.columns = usize::MAX,
            "td" | "th" => {
                s.padding = egui::Margin::symmetric(8, 5);
                if tag == "th" {
                    s.bold = true;
                    s.fill = Color32::from_black_alpha(16);
                }
            }
            "center" => s.align = Align::Center,
            "small" => s.size = (s.size * 0.85).max(9.),
            _ => {}
        }
        for (attr, key) in [
            ("align", "text-align"),
            ("bgcolor", "background-color"),
            ("width", "width"),
        ] {
            if let Some(value) = el.attr(attr) {
                s.set(key, value);
            }
        }
        // Resolve line-height after the font size, regardless of declaration order.
        let rules = sheet
            .rules
            .iter()
            .filter(|rule| rule.selector.matches(&Node(el)))
            .flat_map(|rule| rule.declarations.iter().map(|d| (d.name, d.value)));
        let inline = simplecss::DeclarationTokenizer::from(el.attr("style").unwrap_or(""))
            .map(|d| (d.name, d.value));
        let mut line_height = None;
        for (key, value) in rules.chain(inline) {
            if key == "line-height" {
                line_height = Some(value.trim());
            } else {
                s.set(key, value);
            }
        }
        if let Some(value) = line_height {
            if value == "normal" {
                s.line = LineHeight::Multiple(1.5);
            } else if let Ok(factor) = value.parse::<f32>()
                && factor.is_finite()
            {
                s.line = LineHeight::Multiple(factor.clamp(1., 3.));
            } else if let Some(px) = value
                .strip_suffix('%')
                .and_then(|percent| percent.parse::<f32>().ok())
                .map(|percent| s.size * percent / 100.)
                .or_else(|| points(value, s.size))
                .filter(|px| px.is_finite())
            {
                s.line = LineHeight::Length(px);
            }
        }
        s
    }

    fn set(&mut self, key: &str, value: &str) {
        let value = value.trim();
        let length = |v: &str| points(v, self.size);
        match key {
            "color" | "background" | "background-color" => {
                if let Ok(c) = value.parse::<svgtypes::Color>() {
                    let color = Color32::from_rgba_unmultiplied(c.red, c.green, c.blue, c.alpha);
                    if key == "color" {
                        self.color = color;
                    } else {
                        self.fill = color;
                    }
                }
            }
            "font-weight" => {
                self.bold = matches!(value, "bold" | "bolder" | "600" | "700" | "800" | "900")
            }
            "font-style" => self.italic = matches!(value, "italic" | "oblique"),
            "font-family" => self.mono = value.contains("monospace"),
            "font-size" => {
                if let Some(n) = length(value) {
                    self.size = n.clamp(9., 80.);
                }
            }
            "white-space" => self.pre = matches!(value, "pre" | "pre-wrap" | "break-spaces"),
            "text-decoration" => {
                self.strike = value.contains("line-through");
                self.underline = value.contains("underline");
            }
            "text-align" => {
                self.align = match value {
                    "center" => Align::Center,
                    "right" | "end" => Align::Max,
                    _ => Align::Min,
                }
            }
            "display" => match value {
                "none" => self.hidden = true,
                "block" => self.block = true,
                "inline" => self.block = false,
                "flex" | "grid" => {
                    self.block = true;
                    self.columns = usize::MAX;
                }
                _ => {}
            },
            "flex-direction" if value.starts_with("column") => self.columns = 1,
            "grid-template-columns" => {
                self.columns = value
                    .strip_prefix("repeat(")
                    .and_then(|v| v.split_once(','))
                    .and_then(|(n, _)| n.trim().parse().ok())
                    .unwrap_or_else(|| value.split_whitespace().count())
                    .clamp(1, 12);
            }
            "gap" => {
                if let Some(n) = length(value) {
                    self.gap = n.min(64.);
                }
            }
            "border-radius" => {
                if let Some(n) = length(value) {
                    self.radius = n.min(64.) as u8;
                }
            }
            "max-width" => self.max_width = length(value),
            "width" => self.width = length(value),
            "margin" | "padding" => {
                let mut values = Vec::new();
                for token in value.split_whitespace().take(4) {
                    if key == "margin" && token == "auto" {
                        self.centered = true;
                        values.push(0);
                    } else if let Some(n) = length(token) {
                        values.push(n.min(96.) as i8);
                    } else {
                        return;
                    }
                }
                let [top, right, bottom, left] = match values.as_slice() {
                    [a] => [*a; 4],
                    [a, b] => [*a, *b, *a, *b],
                    [a, b, c] => [*a, *b, *c, *b],
                    [a, b, c, d] => [*a, *b, *c, *d],
                    _ => return,
                };
                let m = egui::Margin {
                    top,
                    right,
                    bottom,
                    left,
                };
                if key == "padding" {
                    self.padding = m;
                } else {
                    self.margin = m;
                }
            }
            _ => {
                if let Some((kind, side)) = key.split_once('-')
                    && matches!(kind, "margin" | "padding")
                    && let Some(n) = length(value)
                {
                    let m = if kind == "padding" {
                        &mut self.padding
                    } else {
                        &mut self.margin
                    };
                    let n = n.min(96.) as i8;
                    match side {
                        "left" => m.left = n,
                        "right" => m.right = n,
                        "top" => m.top = n,
                        "bottom" => m.bottom = n,
                        _ => {}
                    }
                }
            }
        }
    }
}

fn points(text: &str, em: f32) -> Option<f32> {
    let (n, scale) = if let Some(v) = text.strip_suffix("rem") {
        (v, 16.)
    } else if let Some(v) = text.strip_suffix("em") {
        (v, em)
    } else {
        (text.strip_suffix("px").unwrap_or(text), 1.)
    };
    let n = n.parse::<f32>().ok()? * scale;
    n.is_finite().then(|| n.clamp(0., 4096.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_height_resolves_units_after_font_size_and_inherits_fixed_lengths() {
        for (height, size, expected, nested) in [
            ("1.5", 16, 24., 18.),
            ("24px", 16, 24., 24.),
            ("1.5em", 16, 24., 24.),
            ("1.5rem", 20, 24., 24.),
            ("150%", 20, 30., 30.),
        ] {
            let dom = scraper::Html::parse_fragment(&format!(
                "<p style='line-height:{height};font-size:{size}px'><span style='font-size:12px'>text</span></p>"
            ));
            let p = dom.root_element().child_elements().next().unwrap();
            let span = p.child_elements().next().unwrap();
            let sheet = StyleSheet::parse("");
            let style = Style::default().child(p, &sheet);
            assert_eq!(style.format().line_height, Some(expected), "{height}");
            assert_eq!(
                style.child(span, &sheet).format().line_height,
                Some(nested),
                "{height}"
            );
        }
    }
}
