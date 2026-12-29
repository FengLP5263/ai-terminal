//! Native layout of the bounded CommonMark document and prepared media.
use super::*;
use egui::emath::GuiRounding;
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::cell::RefCell;

mod emoji;
mod remote;
pub(super) use emoji::paint_labels;
mod flow;

const BODY: f32 = 14.0;
const LINE: f32 = BODY * 1.6;
const PARAGRAPH: f32 = 16.0;
const RULE: Color32 = Color32::from_rgb(70, 70, 67);
const INLINE_CODE: Color32 = Color32::from_rgb(220, 186, 125);

pub(super) fn show(ui: &mut egui::Ui, md: &Markdown, anchor: Option<&str>) -> Vec<String> {
    let clicked = RefCell::new(vec![]);
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let visuals = ui.visuals_mut();
    visuals.override_text_color = None;
    visuals.widgets.noninteractive.fg_stroke.color = Color32::WHITE;
    visuals.weak_text_color = Some(Color32::from_rgb(167, 166, 157));
    visuals.hyperlink_color = chrome::WORKING;
    visuals.code_bg_color = Color32::from_rgb(52, 52, 49);
    emoji::paint_labels(ui, md.has_emoji, |ui| {
        flow::render(ui, md, &clicked, anchor);
    });
    clicked.into_inner()
}

fn show_math(ui: &mut egui::Ui, md: &Markdown, tex: &str, inline: bool, font_size: Option<f32>) {
    let Some(picture) = md.math.get(&(inline, tex.to_owned())) else {
        let delimiter = if inline { "$" } else { "$$" };
        ui.label(format!("{delimiter}{tex}{delimiter}"))
            .on_hover_text(i18n::tr(
                ui.ctx(),
                "公式暂无法排版，保留原文。",
                "Formula could not be typeset; showing the source.",
            ));
        return;
    };
    let em = font_size.unwrap_or_else(|| egui::TextStyle::Body.resolve(ui.style()).size);
    let size = picture.em_size * em * if inline { 1.0 } else { 1.18 };
    let width = if inline {
        ui.max_rect().width()
    } else {
        ui.available_width()
    }
    .max(1.0);
    let scale = (width / size.x).min(1.0);
    let paint = |ui: &mut egui::Ui| {
        ui.add(
            egui::Image::from_uri(&picture.uri)
                .fit_to_exact_size(size * scale)
                .tint(ui.visuals().text_color()),
        )
        .on_hover_text(tex);
    };
    if inline {
        paint(ui);
    } else {
        ui.vertical_centered(|ui| {
            ui.set_min_width(width);
            ui.add_space(6.0);
            paint(ui);
            ui.add_space(6.0);
        });
    }
}

fn heading(
    ui: &mut egui::Ui,
    heading: &project_media::MarkdownHeading,
    md: &Markdown,
    clicked: &RefCell<Vec<String>>,
    anchor: Option<&str>,
    center: bool,
) {
    let scale = match heading.level {
        1 => 2.0,
        2 => 1.5,
        3 => 1.25,
        4 => 1.0,
        5 => 0.875,
        _ => 0.85,
    };
    let size = BODY * scale;
    let response = inline(
        ui,
        &heading.text,
        md,
        clicked,
        center,
        InlineStyle::heading(size),
    );
    if anchor == Some(heading.anchor.as_str()) {
        response
            .scroll_to_me_animation(Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
    }
    if !center && heading.level <= 2 {
        ui.add_space(size * 0.3);
        horizontal_rule(ui);
    }
}

fn horizontal_rule(ui: &mut egui::Ui) {
    let pixel = 1.0 / ui.pixels_per_point();
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), pixel),
        egui::Sense::hover(),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(pixel, RULE),
    );
}

const TABLE_BG: Color32 = Color32::from_gray(13);
const TABLE_STRIPE: Color32 = Color32::from_rgb(18, 20, 22);
const TABLE_GRID: Color32 = Color32::from_rgb(42, 45, 49);
const TABLE_TEXT: Color32 = Color32::from_rgb(183, 190, 205);
const TABLE_CODE_BG: Color32 = Color32::from_gray(25);
const TABLE_CODE: Color32 = Color32::from_gray(207);
const CELL_SIDE_PADDING: f32 = 13.0;
const CELL_VERTICAL_PADDING: f32 = 8.0;
const MIN_ROW_HEIGHT: f32 = 38.0;
// Keep the space for a short command independent of the cell padding.
const COLUMN_WRAP_FLOOR: f32 = 96.0 + 2.0 * CELL_SIDE_PADDING;

struct TableCell {
    events: Box<[Event<'static>]>,
    size: egui::Vec2,
}

struct TableLayout {
    width: f32,
    widths: Vec<f32>,
    rows: Vec<Vec<TableCell>>,
}

type TableCache = egui::cache::FramePublisher<egui::Id, Arc<TableLayout>>;

fn table_layout(
    ui: &mut egui::Ui,
    id: &str,
    table: &project_media::MarkdownTable,
    md: &Markdown,
) -> Arc<TableLayout> {
    let available = ui.available_width().max(1.0);
    // Each prepared document has a fresh marker. Isolate sizing widgets so a
    // cache hit does not change the auto IDs of links or subsequent blocks.
    let key = egui::Id::new((
        &md.code_marker,
        id,
        available.to_bits(),
        ui.pixels_per_point().to_bits(),
    ));
    let mut probe = ui.new_child(
        egui::UiBuilder::new()
            .id_salt((id, "measure"))
            .invisible()
            .sizing_pass(),
    );
    // Renew only while the table is used. egui drops unused entries after a frame.
    if let Some(layout) = ui.memory_mut(|m| {
        let cache = m.caches.cache::<TableCache>();
        let layout = cache.get(&key)?.clone();
        cache.set(key, layout.clone());
        Some(layout)
    }) {
        return layout;
    }
    let mut widths = vec![2.0 * CELL_SIDE_PADDING + 1.0; table.alignment.len()];
    let mut rows = Vec::with_capacity(table.rows.len());
    let mut remote_image = false;
    for (row_index, row) in table.rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(widths.len());
        for (column, width) in widths.iter_mut().enumerate() {
            let text = row.get(column).map_or("", String::as_str);
            let events = inline_parser(text)
                .map(Event::into_static)
                .collect::<Box<[_]>>();
            remote_image |= events.iter().any(|e| matches!(e,
                Event::Start(Tag::Image { dest_url, .. }) if md.remote_images.contains_key(dest_url.as_ref())
            ));
            let size = measure_cell(
                &mut probe,
                (row_index, column, "natural"),
                &events,
                md,
                available.max(COLUMN_WRAP_FLOOR),
                row_index == 0,
            );
            *width = width.max(size.x.ceil() + 2.0 * CELL_SIDE_PADDING);
            cells.push(TableCell { events, size });
        }
        rows.push(cells);
    }
    let natural_width: f32 = widths.iter().sum();
    let minimum_width: f32 = widths.iter().map(|w| w.min(COLUMN_WRAP_FLOOR)).sum();
    let width = natural_width.min(available.max(minimum_width));
    if width < natural_width {
        // Short columns retain their width. Wider columns share the remaining space.
        let fraction = (width - minimum_width) / (natural_width - minimum_width);
        for column in &mut widths {
            let floor = column.min(COLUMN_WRAP_FLOOR);
            *column = floor + (*column - floor) * fraction;
        }
        for (row_index, row) in rows.iter_mut().enumerate() {
            for (column, (cell, &width)) in row.iter_mut().zip(&widths).enumerate() {
                cell.size = measure_cell(
                    &mut probe,
                    (row_index, column, "wrapped"),
                    &cell.events,
                    md,
                    width,
                    row_index == 0,
                );
            }
        }
    }
    let layout = Arc::new(TableLayout {
        width,
        widths,
        rows,
    });
    // A remote image can replace alt text or expire without a document change.
    if !remote_image {
        ui.memory_mut(|m| m.caches.cache::<TableCache>().set(key, layout.clone()));
    }
    layout
}

fn table_ui(
    ui: &mut egui::Ui,
    id: &str,
    table: &project_media::MarkdownTable,
    md: &Markdown,
    clicked: &RefCell<Vec<String>>,
) {
    let count = table.alignment.len();
    if count == 0 {
        return;
    }
    let layout = table_layout(ui, id, table, md);
    let widths = &layout.widths;
    // egui needs every label between the selection endpoints for copying.
    let selecting = ui
        .ctx()
        .plugin::<egui::text_selection::LabelSelectionState>()
        .lock()
        .has_selection();
    ui.vertical(|ui| {
        // Keep a wide table's scrollbar below the table, even inside a scrolled preview.
        ui.spacing_mut().scroll.floating = false;
        chrome::scroll(
            ui,
            egui::ScrollArea::horizontal()
                .id_salt(id)
                .auto_shrink([true, true]),
            |ui| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let ppp = ui.pixels_per_point();
                    let pixel = 1.0 / ppp;
                    let rule = egui::Stroke::new(pixel, TABLE_GRID);
                    let mut bounds = egui::Rect::NOTHING;
                    for (row_index, row) in layout.rows.iter().enumerate() {
                        let height = row
                            .iter()
                            .map(|cell| cell.size.y + 2.0 * CELL_VERTICAL_PADDING)
                            .fold(MIN_ROW_HEIGHT, f32::max);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(layout.width, height),
                            egui::Sense::hover(),
                        );
                        let rect = rect.round_to_pixels(ppp);
                        bounds = bounds.union(rect);
                        if !selecting && !ui.is_rect_visible(rect) {
                            ui.skip_ahead_auto_ids(row.len());
                            continue;
                        }
                        let striped = row_index > 0 && row_index % 2 == 0;
                        ui.painter().rect_filled(
                            rect,
                            0,
                            if striped { TABLE_STRIPE } else { TABLE_BG },
                        );
                        if row_index == 0 {
                            ui.painter()
                                .hline(rect.x_range(), rect.top() + pixel / 2.0, rule);
                        }
                        ui.painter()
                            .hline(rect.x_range(), rect.bottom() - pixel / 2.0, rule);
                        let mut x = rect.left();
                        for (column, (&cell_width, cell)) in widths.iter().zip(row).enumerate() {
                            let size = cell.size;
                            let content_width = (cell_width - 2.0 * CELL_SIDE_PADDING).max(1.0);
                            let extra = (content_width - size.x).max(0.0);
                            let gutter = match table.alignment[column] {
                                Alignment::Right => extra,
                                Alignment::Center => extra / 2.0,
                                _ => 0.0,
                            };
                            let content_left = x + CELL_SIDE_PADDING;
                            let max_rect = egui::Rect::from_min_size(
                                egui::pos2(content_left + gutter, rect.center().y - size.y / 2.0),
                                egui::vec2(content_width, size.y),
                            );
                            let mut cell_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .id_salt((id, row_index, column))
                                    .max_rect(max_rect)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                            );
                            cell_ui.set_clip_rect(ui.clip_rect().intersect(
                                egui::Rect::from_min_max(
                                    egui::pos2(content_left, rect.top()),
                                    egui::pos2(content_left + content_width, rect.bottom()),
                                ),
                            ));
                            inline_events(
                                &mut cell_ui,
                                &cell.events,
                                md,
                                clicked,
                                false,
                                InlineStyle::cell(row_index == 0),
                            );
                            x += cell_width;
                        }
                    }
                    // Paint each shared edge only once, at one physical pixel even at fractional zoom.
                    if bounds.is_positive() {
                        let mut x = bounds.left();
                        for w in widths {
                            ui.painter().vline(
                                x.round_to_pixels(ppp) + pixel / 2.0,
                                bounds.y_range(),
                                rule,
                            );
                            x += w;
                        }
                        ui.painter()
                            .vline(bounds.right() - pixel / 2.0, bounds.y_range(), rule);
                    }
                });
            },
        );
    });
}

fn measure_cell(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    cell: &[Event<'_>],
    md: &Markdown,
    width: f32,
    strong: bool,
) -> egui::Vec2 {
    let mut measure = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .layout(egui::Layout::top_down(egui::Align::Min))
            .invisible()
            .sizing_pass(),
    );
    measure.set_width((width - 2.0 * CELL_SIDE_PADDING).max(1.0));
    inline_events(
        &mut measure,
        cell,
        md,
        &RefCell::new(vec![]),
        false,
        InlineStyle::cell(strong),
    )
    .rect
    .size()
}

fn inline_parser(text: &str) -> Parser<'_> {
    Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH)
}

fn inline(
    ui: &mut egui::Ui,
    text: &str,
    md: &Markdown,
    clicked: &RefCell<Vec<String>>,
    center: bool,
    style: InlineStyle,
) -> egui::Response {
    let events = inline_parser(text).collect::<Vec<_>>();
    inline_events(ui, &events, md, clicked, center, style)
}

fn inline_events(
    ui: &mut egui::Ui,
    events: &[Event<'_>],
    md: &Markdown,
    clicked: &RefCell<Vec<String>>,
    center: bool,
    style: InlineStyle,
) -> egui::Response {
    if center && let Some(row) = remote::row(ui, md, events, clicked) {
        return row;
    }
    if center {
        if let Some(response) = centered_text(ui, events, clicked, style) {
            return response;
        }
        let available = ui.available_width();
        let mut measure = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("inline-measure")
                .invisible()
                .sizing_pass(),
        );
        let measured = inline_events(
            &mut measure,
            events,
            md,
            &RefCell::new(vec![]),
            false,
            style,
        );
        let gutter = ((available - measured.rect.width()) / 2.0).max(0.0);
        return ui
            .horizontal_top(|ui| {
                ui.add_space(gutter);
                inline_events(ui, events, md, clicked, false, style);
            })
            .response;
    }
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), layout, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut style = style;
        if style.table {
            ui.visuals_mut().code_bg_color = TABLE_CODE_BG;
        }
        let mut link: Option<(&str, String)> = None;
        let mut image: Option<(&str, String)> = None;
        for (index, event) in events.iter().enumerate() {
            if style.format(event) {
                continue;
            }
            let is_code = matches!(event, Event::Code(_));
            let inline_math = matches!(event, Event::InlineMath(_));
            match event {
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some((dest_url.as_ref(), String::new()))
                }
                Event::End(TagEnd::Link) => {
                    if let Some((url, title)) = link.take()
                        && !title.is_empty()
                    {
                        let response = ui.link(
                            style
                                .rich(ui, &title, false)
                                .color(ui.visuals().hyperlink_color),
                        );
                        if response.clicked() {
                            clicked.borrow_mut().push(url.to_owned());
                        }
                        response.on_hover_text(url);
                    }
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    image = Some((dest_url.as_ref(), String::new()))
                }
                Event::End(TagEnd::Image) => {
                    if let Some((url, alt)) = image.take() {
                        let response = if let Some(texture) = remote::image(ui.ctx(), md, url) {
                            ui.add(
                                egui::Image::new(texture)
                                    .max_width(ui.max_rect().width().max(1.0))
                                    .sense(egui::Sense::click()),
                            )
                        } else if md.images.get(url).is_some_and(Result::is_ok) {
                            ui.add(
                                egui::Image::from_uri(url)
                                    .fit_to_original_size(1.0)
                                    .max_width(ui.available_width().max(1.0))
                                    .sense(egui::Sense::click()),
                            )
                        } else {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&alt).weak())
                                    .wrap()
                                    .sense(egui::Sense::click()),
                            )
                        };
                        if response.clicked()
                            && let Some((target, _)) = &link
                        {
                            clicked.borrow_mut().push((*target).to_owned());
                        }
                        response.on_hover_text(alt);
                    }
                }
                Event::InlineMath(tex) | Event::DisplayMath(tex) => {
                    if let Some((_, alt)) = &mut image {
                        alt.push_str(tex);
                    } else if let Some((_, title)) = &mut link {
                        title.push_str(tex);
                    } else {
                        show_math(ui, md, tex, inline_math, style.heading_size);
                    }
                }
                Event::Text(value) | Event::Code(value) => {
                    if let Some((_, alt)) = &mut image {
                        alt.push_str(value);
                    } else if let Some((_, title)) = &mut link {
                        title.push_str(value);
                    } else if is_code && style.heading_size.is_none() {
                        let label = style.rich(ui, value, true);
                        inline_code(ui, label, value, events.get(index + 1), style.table);
                    } else {
                        ui.add(
                            egui::Label::new(style.rich(ui, value, is_code))
                                .selectable(true)
                                .wrap(),
                        );
                    }
                }
                Event::FootnoteReference(name) => {
                    ui.label(
                        egui::RichText::new(format!("[{name}]"))
                            .small()
                            .raised()
                            .color(ui.visuals().hyperlink_color),
                    );
                }
                Event::TaskListMarker(done) => {
                    let mut checked = *done;
                    ui.add_enabled(false, egui::Checkbox::without_text(&mut checked));
                    ui.add_space(4.0);
                }
                Event::SoftBreak => {
                    ui.label(style.rich(ui, " ", false));
                }
                Event::HardBreak => {
                    ui.end_row();
                }
                _ => {}
            }
        }
    })
    .response
}

#[derive(Clone, Copy, Default)]
struct InlineStyle {
    strong: bool,
    bold: bool,
    emphasis: bool,
    strike: bool,
    heading_size: Option<f32>,
    table: bool,
}
impl InlineStyle {
    fn heading(size: f32) -> Self {
        Self {
            strong: true,
            bold: true,
            heading_size: Some(size),
            ..Self::default()
        }
    }
    fn cell(header: bool) -> Self {
        Self {
            strong: header,
            bold: header,
            table: true,
            ..Self::default()
        }
    }
    fn format(&mut self, event: &Event<'_>) -> bool {
        match event {
            Event::Start(Tag::Strong) => self.bold = true,
            Event::End(TagEnd::Strong) => self.bold = self.strong,
            Event::Start(Tag::Emphasis) => self.emphasis = true,
            Event::End(TagEnd::Emphasis) => self.emphasis = false,
            Event::Start(Tag::Strikethrough) => self.strike = true,
            Event::End(TagEnd::Strikethrough) => self.strike = false,
            _ => return false,
        }
        true
    }
    fn rich(&self, ui: &egui::Ui, value: &str, code: bool) -> egui::RichText {
        let Self {
            bold,
            emphasis,
            strike,
            heading_size,
            table,
            ..
        } = *self;
        let family = match (code, bold, heading_size) {
            (true, _, _) => crate::appearance::MARKDOWN_CODE_FAMILY,
            (_, true, Some(_)) => crate::appearance::MARKDOWN_STRONG_FAMILY,
            (_, true, None) => crate::appearance::MARKDOWN_BOLD_FAMILY,
            _ => crate::appearance::MARKDOWN_BODY_FAMILY,
        };
        let size = if table && !code {
            16.0
        } else {
            heading_size.unwrap_or(BODY)
        };
        let mut rich = egui::RichText::new(value)
            .family(inline_family(family, value))
            .size(size)
            .line_height(Some(heading_size.map_or(LINE, |size| size * 1.25)));
        if table {
            rich = rich.color(TABLE_TEXT);
        }
        if emphasis {
            rich = rich.italics();
        }
        if strike {
            rich = rich.strikethrough();
        }
        if code {
            rich = rich
                .color(if table { TABLE_CODE } else { INLINE_CODE })
                .background_color(ui.visuals().code_bg_color);
        }
        rich
    }
}

// A centered paragraph needs one wrapping job. Centering the bounding box of
// left-aligned widgets leaves the final line of a wrapped paragraph off-axis.
fn centered_text(
    ui: &mut egui::Ui,
    events: &[Event<'_>],
    clicked: &RefCell<Vec<String>>,
    mut style: InlineStyle,
) -> Option<egui::Response> {
    let mut job = egui::text::LayoutJob::default();
    let mut links = Vec::new();
    let mut link = None;
    let mut chars = 0;
    for event in events {
        if style.format(event) {
            continue;
        }
        let value = match event {
            Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => continue,
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some((chars, dest_url));
                continue;
            }
            Event::End(TagEnd::Link) => {
                let (start, href) = link.take()?;
                links.push((start..chars, href));
                continue;
            }
            Event::Text(text) | Event::Code(text) => text.as_ref(),
            Event::SoftBreak => " ",
            Event::HardBreak => "\n",
            // Media and math keep their own widgets and intrinsic sizes.
            _ => return None,
        };
        let mut rich = style.rich(ui, value, matches!(event, Event::Code(_)));
        if link.is_some() {
            rich = rich.color(ui.visuals().hyperlink_color);
        }
        rich.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            egui::Align::Center,
        );
        chars += value.chars().count();
    }
    job.halign = egui::Align::Center;
    job.wrap.max_width = ui.available_width().max(1.);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let response = ui
        .vertical_centered(|ui| ui.add(egui::Label::new(galley.clone()).selectable(true)))
        .inner;
    if !links.is_empty()
        && let Some(pos) = response.hover_pos()
        && let Some(index) = super::text_index_at(&galley, pos - response.rect.center_top())
        && let Some((_, href)) = links.iter().find(|(range, _)| range.contains(&index))
    {
        if response.clicked() {
            clicked.borrow_mut().push(href.to_string());
        }
        return Some(
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(href.as_ref()),
        );
    }
    Some(response)
}

fn inline_family(name: &str, text: &str) -> egui::FontFamily {
    if text.contains('\u{fe0e}') {
        egui::FontFamily::Name(format!("{name}-text").into())
    } else {
        egui::FontFamily::Name(name.into())
    }
}

fn inline_code(
    ui: &mut egui::Ui,
    label: egui::RichText,
    value: &str,
    next: Option<&Event<'_>>,
    table: bool,
) {
    let pad = if table { 6.0 } else { 3.0 };
    let font = egui::FontId::new(
        BODY,
        inline_family(crate::appearance::MARKDOWN_CODE_FAMILY, value),
    );
    let width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(value.to_owned(), font, INLINE_CODE)
            .size()
            .x
    }) + 2.0 * pad;
    if width > ui.available_width() {
        ui.add(egui::Label::new(label).selectable(true).wrap());
        return;
    }
    // Keep a short code span with its closing punctuation when it fits on a fresh line.
    let tail = match next {
        Some(Event::Text(text))
            if text.starts_with(['。', '，', '；', '、', '：', '？', '！', '）', '」', '】']) =>
        {
            BODY
        }
        _ => 0.0,
    };
    if (width + tail).min(ui.available_width()) > ui.available_size_before_wrap().x {
        ui.end_row();
    }
    ui.add_space(pad);
    let bg = ui.painter().add(egui::Shape::Noop);
    let label = label.background_color(Color32::TRANSPARENT);
    let response = ui.add(egui::Label::new(label).selectable(true).extend());
    ui.painter().set(
        bg,
        egui::Shape::rect_filled(
            response.rect.expand2(egui::vec2(pad, -2.0)),
            if table { 6.0 } else { 4.0 },
            ui.visuals().code_bg_color,
        ),
    );
    ui.add_space(pad);
}
