//! Block spacing follows the Code-OSS Markdown preview stylesheet.
//! https://github.com/microsoft/vscode/blob/main/extensions/markdown-language-features/media/markdown.css
use super::*;
use std::iter::Peekable;

const LIST_GAP: f32 = 0.7 * BODY;
const QUOTE_BG: Color32 = Color32::from_gray(34);

pub(super) fn render(
    ui: &mut egui::Ui,
    md: &Markdown,
    clicked: &RefCell<Vec<String>>,
    anchor: Option<&str>,
) {
    let page = Page {
        md,
        clicked,
        anchor,
    };
    page.fragment(ui, &md.text, 0);
}

struct Page<'a> {
    md: &'a Markdown,
    clicked: &'a RefCell<Vec<String>>,
    anchor: Option<&'a str>,
}

// Delay the lower margin until the next block. Adjacent vertical margins
// collapse to their maximum, including those around a heading or a list.
#[derive(Default)]
struct Flow {
    gap: f32,
    list_depth: usize,
    centered_depth: usize,
}
impl Flow {
    fn begin(&mut self, ui: &mut egui::Ui, before: f32, after: f32) {
        ui.add_space(self.gap.max(before));
        self.gap = after;
    }
}

type Events<'a> = Peekable<Parser<'a>>;

impl Page<'_> {
    fn fragment(&self, ui: &mut egui::Ui, text: &str, centered_depth: usize) -> f32 {
        let options = Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_MATH
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_TASKLISTS;
        let mut events = Parser::new_ext(text, options).peekable();
        let mut flow = Flow {
            centered_depth,
            ..Default::default()
        };
        self.blocks(ui, &mut events, &mut flow);
        flow.gap
    }

    fn blocks(&self, ui: &mut egui::Ui, events: &mut Events<'_>, flow: &mut Flow) {
        while let Some(event) = events.next() {
            match event {
                Event::Start(Tag::List(mut number)) => {
                    flow.begin(ui, 0.0, if flow.list_depth == 0 { LIST_GAP } else { 0.0 });
                    while let Some(item) = events.next() {
                        match item {
                            Event::Start(Tag::Item) => {
                                self.item(ui, events, flow, number);
                                if let Some(n) = number.as_mut() {
                                    *n = n.saturating_add(1);
                                }
                            }
                            Event::End(TagEnd::List(_)) => break,
                            _ => {}
                        }
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    flow.begin(ui, 0.0, PARAGRAPH);
                    let mut nested = Flow { gap: 0.0, ..*flow };
                    let frame = egui::Frame::new()
                        .fill(QUOTE_BG)
                        .corner_radius(2.0)
                        .inner_margin(egui::Margin {
                            left: 15,
                            right: 16,
                            top: 0,
                            bottom: 0,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width().max(1.0));
                            self.blocks(ui, events, &mut nested);
                        });
                    let mut stripe = frame.response.rect;
                    stripe.max.x = stripe.left() + 5.0;
                    ui.painter()
                        .rect_filled(stripe, 1.0, Color32::from_rgb(42, 41, 38));
                }
                Event::Start(Tag::FootnoteDefinition(id)) => {
                    flow.begin(ui, 0.0, PARAGRAPH);
                    ui.horizontal_top(|ui| {
                        ui.label(egui::RichText::new(format!("[{id}] ")).small().raised());
                        ui.vertical(|ui| self.blocks(ui, events, &mut Flow { gap: 0.0, ..*flow }));
                    });
                }
                Event::End(TagEnd::BlockQuote(_) | TagEnd::Item | TagEnd::FootnoteDefinition) => {
                    break;
                }
                Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock) => {}
                Event::Html(raw) => self.prepared(ui, &raw, flow),
                Event::Rule => {
                    flow.begin(ui, BODY * 0.5, BODY * 0.5);
                    horizontal_rule(ui);
                }
                first => {
                    // Tight list items have inline events without a paragraph wrapper.
                    let mut run = Vec::new();
                    if matches!(first, Event::Start(Tag::Paragraph)) {
                        run.extend(
                            events
                                .by_ref()
                                .take_while(|e| !matches!(e, Event::End(TagEnd::Paragraph))),
                        );
                        // A standalone HTML image in a centered header sits on the
                        // inline baseline. Leave its descender before the title.
                        let after = if flow.centered_depth > 0
                            && matches!(run.first(), Some(Event::Start(Tag::Image { .. })))
                            && matches!(run.last(), Some(Event::End(TagEnd::Image)))
                        {
                            BODY * 0.4
                        } else if flow.list_depth > 0 {
                            LIST_GAP
                        } else {
                            PARAGRAPH
                        };
                        flow.begin(ui, 0.0, after);
                    } else {
                        run.push(first);
                        while let Some(event) = events.next_if(|e| {
                            !matches!(
                                e,
                                Event::Start(
                                    Tag::List(_)
                                        | Tag::BlockQuote(_)
                                        | Tag::Paragraph
                                        | Tag::HtmlBlock
                                ) | Event::Html(_)
                                    | Event::Rule
                                    | Event::End(
                                        TagEnd::Item
                                            | TagEnd::BlockQuote(_)
                                            | TagEnd::FootnoteDefinition
                                    )
                            )
                        }) {
                            run.push(event);
                        }
                        flow.begin(ui, 0.0, 0.0);
                    }
                    inline_events(
                        ui,
                        &run,
                        self.md,
                        self.clicked,
                        flow.centered_depth > 0,
                        None,
                        false,
                    );
                }
            }
        }
    }

    fn item(&self, ui: &mut egui::Ui, events: &mut Events<'_>, flow: &Flow, number: Option<u64>) {
        let indent = ui.available_width().clamp(0.0, 40.0);
        let marker = number.map_or_else(
            || match flow.list_depth {
                0 => "•".to_owned(),
                1 => "◦".to_owned(),
                _ => "▪".to_owned(),
            },
            |n| format!("{n}."),
        );
        let start = ui.cursor().left_top();
        ui.painter().text(
            start + egui::vec2(indent - 4.0, LINE * 0.5),
            egui::Align2::RIGHT_CENTER,
            marker,
            egui::FontId::proportional(BODY),
            Color32::WHITE,
        );
        ui.horizontal_top(|ui| {
            ui.add_space(indent);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width().max(1.0));
                ui.set_min_height(LINE);
                let mut nested = Flow {
                    gap: 0.0,
                    list_depth: flow.list_depth + 1,
                    ..*flow
                };
                self.blocks(ui, events, &mut nested);
            });
        });
    }

    fn prepared(&self, ui: &mut egui::Ui, raw: &str, flow: &mut Flow) {
        let md = self.md;
        let Some(key) = raw
            .trim()
            .strip_prefix('<')
            .and_then(|s| s.strip_prefix(&md.code_marker))
            .and_then(|s| s.strip_prefix('-'))
            .and_then(|s| s.strip_suffix(" />"))
        else {
            return;
        };
        let index = |kind: &str| key.strip_prefix(kind)?.parse::<usize>().ok();
        if let Some(title) = index("heading-").and_then(|i| md.headings.get(i)) {
            flow.begin(ui, if title.level == 1 { 0.0 } else { 24.0 }, PARAGRAPH);
            heading(
                ui,
                title,
                md,
                self.clicked,
                self.anchor,
                flow.centered_depth > 0,
            );
        } else if let Some(table) = index("table-").and_then(|i| md.tables.get(i)) {
            flow.begin(ui, 0.0, LIST_GAP);
            table_ui(ui, key, table, md, self.clicked);
        } else if let Some(body) = index("center-").and_then(|i| md.centered.get(i)) {
            if flow.centered_depth < 16 {
                flow.begin(ui, 0.0, 0.0);
                flow.gap = self.fragment(ui, body, flow.centered_depth + 1);
            }
        } else if let Some(i) = index("")
            && let Some(code) = md.code.get(i)
            && let Some(source) = md.code_sources.get(i)
        {
            flow.begin(ui, 0.0, BODY);
            super::super::code_block(ui, code, source, egui::Id::new((&md.code_marker, i)));
        }
    }
}
