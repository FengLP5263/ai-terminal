//! Native, width-responsive rendering of the file worker's inert HTML tree.
use crate::project_media::html::{Block, Item, Page, Paragraph};
use egui::{Align, Color32, Rect, Sense, Ui, UiBuilder, pos2, vec2};

pub(super) fn show(ui: &mut Ui, page: &Page, anchor: Option<&str>) -> Vec<String> {
    ui.painter()
        .rect_filled(ui.clip_rect().intersect(ui.max_rect()), 0, page.background);
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let mut reader = Reader {
        page,
        anchor,
        links: vec![],
    };
    super::markdown::paint_labels(ui, true, |ui| reader.block(ui, &page.body));
    reader.links
}

struct Reader<'a> {
    page: &'a Page,
    anchor: Option<&'a str>,
    links: Vec<String>,
}

impl Reader<'_> {
    fn block(&mut self, ui: &mut Ui, block: &Block) {
        let s = block.style;
        let outer = ui.available_width().max(1.);
        let available = (outer - s.margin.sum().x).max(1.);
        let width = s
            .width
            .unwrap_or(available)
            .min(s.max_width.unwrap_or(available))
            .clamp(1., available);
        let x = if s.centered {
            (outer - width) * 0.5
        } else {
            (s.margin.left as f32).min(outer - 1.)
        };
        let origin = ui.next_widget_position() + vec2(x, s.margin.top as f32);
        let mut padding = s.padding;
        let limit = (width / 2.).min(96.) as i8;
        padding.left = padding.left.min(limit);
        padding.right = padding.right.min(limit);
        let inner = (width - padding.sum().x).max(1.);
        let top = origin + vec2(padding.left as f32, padding.top as f32);
        let mut child = ui.new_child(
            UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(inner, f32::INFINITY))),
        );
        child.set_width(inner);
        let bg = ui.painter().add(egui::Shape::Noop);
        let cols = s.columns.min(block.items.len()).max(1);
        if cols > 1 {
            let gap = s.gap.min(inner / (cols as f32 * 2.));
            let cell = ((inner - gap * (cols - 1) as f32) / cols as f32).max(1.);
            for (index, row) in block.items.chunks(cols).enumerate() {
                if index != 0 {
                    child.add_space(gap);
                }
                let start = child.next_widget_position();
                let mut bottom = start.y;
                for (col, item) in row.iter().enumerate() {
                    let min = start + vec2(col as f32 * (cell + gap), 0.);
                    let mut column = child.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_size(min, vec2(cell, f32::INFINITY))),
                    );
                    column.set_width(cell);
                    self.item(&mut column, item, s.align);
                    bottom = bottom.max(column.min_rect().bottom());
                }
                child.allocate_space(vec2(inner, bottom - start.y));
            }
        } else {
            for item in &block.items {
                self.item(&mut child, item, s.align);
            }
        }
        let height = child.min_size().y + padding.sum().y;
        let rect = Rect::from_min_size(origin, vec2(width, height));
        if s.fill != Color32::TRANSPARENT {
            ui.painter()
                .set(bg, egui::Shape::rect_filled(rect, s.radius, s.fill));
        }
        if self.anchor.is_some() && self.anchor == block.anchor.as_deref() {
            ui.scroll_to_rect(rect, Some(Align::Min));
        }
        ui.allocate_space(vec2(outer, height + s.margin.sum().y));
    }

    fn item(&mut self, ui: &mut Ui, item: &Item, align: Align) {
        match item {
            Item::Block(block) => self.block(ui, block),
            Item::Paragraph(p) => self.paragraph(ui, p),
            Item::Rule => {
                ui.add_space(8.);
                ui.separator();
                ui.add_space(8.);
            }
            Item::Image { uri, width, link } => {
                let original = self.page.images[uri].pixels.source_size;
                let width = width
                    .unwrap_or(original.x)
                    .min(ui.available_width())
                    .max(1.);
                let size = original * (width / original.x.max(1.));
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
                let rect = egui::Align2([align, Align::Min]).align_size_within_rect(size, row);
                if ui.is_rect_visible(rect) {
                    egui::Image::from_uri(uri)
                        .fit_to_exact_size(size)
                        .paint_at(ui, rect);
                    if let Some(link) = link {
                        let response = ui.interact(rect, ui.next_auto_id(), Sense::click());
                        self.link(response, link);
                    }
                }
            }
        }
    }

    fn paragraph(&mut self, ui: &mut Ui, p: &Paragraph) {
        let mut job = p.job.clone();
        let width = ui.available_width().max(1.);
        job.wrap.max_width = width;
        let align = job.halign;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let (rect, response) = ui.allocate_exact_size(
            vec2(width, galley.size().y),
            if p.links.is_empty() {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        let origin = pos2(egui::lerp(rect.x_range(), align.to_factor()), rect.top());
        if let Some(pos) = response.hover_pos() {
            let offset = pos - origin;
            if let Some(row) = galley
                .rows
                .iter()
                .find(|row| row.rect().contains(offset.to_pos2()))
            {
                let cursor = galley.cursor_from_pos(offset);
                let index = if offset.x < galley.pos_from_cursor(cursor).left()
                    && cursor.index.0 > 0
                    && offset.x > row.rect().left()
                {
                    cursor.index.0 - 1
                } else {
                    cursor.index.0
                };
                if let Some((_, href)) = p.links.iter().find(|(range, _)| range.contains(&index)) {
                    self.link(response, href);
                }
            }
        }
        ui.painter().galley(origin, galley, Color32::BLACK);
    }
    fn link(&mut self, response: egui::Response, href: &str) {
        if response.clicked() {
            self.links.push(href.to_owned());
        }
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(href);
    }
}
