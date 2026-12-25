//! A continuous page strip. Only visible pages own textures, with one outstanding
//! decode per reader. Bookmarks retain the reading position, never PDF bytes.
use super::byte_size;
use crate::{
    chrome, i18n,
    project_files::{FileClient, FileError},
    project_media::pdf::{Job, Pdf, Raster},
};
use egui::{Align, Color32, Key, Layout, Rect, Sense, TextureHandle, Ui, Vec2, vec2};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
};

const GAP: f32 = 16.;
#[derive(Clone, Copy, Default, PartialEq)]
enum Zoom {
    #[default]
    Width,
    Page,
    Scale(f32),
}
impl Zoom {
    fn scale(self, page: Vec2, viewport: Vec2) -> f32 {
        let avail = (viewport - Vec2::splat(2. * GAP)).max(Vec2::splat(1.));
        let width = avail.x / page.x;
        match self {
            Self::Width => width.min(4.),
            Self::Page => width.min(avail.y / page.y).min(4.),
            Self::Scale(scale) => scale,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Position {
    zoom: Zoom,
    page: usize,
    fraction: f32,
}
#[derive(Default)]
struct Pages {
    viewport: Vec2,
    zoom: Zoom,
    rects: Vec<Rect>,
    size: Vec2,
}
impl Pages {
    fn layout(&mut self, pdf: &Pdf, viewport: Vec2, zoom: Zoom) {
        if self.viewport == viewport && self.zoom == zoom && !self.rects.is_empty() {
            return;
        }
        self.viewport = viewport;
        self.zoom = zoom;
        self.rects.clear();
        self.size = vec2(viewport.x, GAP);
        for &page in &pdf.sizes {
            let size = page * zoom.scale(page, viewport);
            let slot = if zoom == Zoom::Page {
                size.y.max(viewport.y - 2. * GAP)
            } else {
                size.y
            };
            self.rects.push(Rect::from_min_size(
                egui::pos2(0., self.size.y + (slot - size.y) / 2.),
                size,
            ));
            self.size.x = self.size.x.max(size.x + 2. * GAP);
            self.size.y += slot + GAP;
        }
        for rect in &mut self.rects {
            *rect = rect.translate(vec2((self.size.x - rect.width()) * 0.5, 0.));
        }
    }
}
type PageResult = Result<egui::ColorImage, FileError>;
#[derive(Default)]
pub(super) struct Viewer {
    pages: Pages,
    rendered: BTreeMap<usize, (Raster, Result<TextureHandle, FileError>)>,
    pending: Option<(Raster, Receiver<PageResult>)>,
    page_text: String,
    last_top: f32,
}

fn icon(ui: &mut Ui, id: &str, glyph: &str, label: &str, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(chrome::TOOL_SIZE), Sense::hover());
        chrome::action_button(
            ui,
            rect,
            ui.id().with(id),
            label,
            false,
            |painter, color| {
                chrome::codicon(painter, rect.center(), glyph, color);
            },
        )
        .clicked()
    })
    .inner
}

impl Viewer {
    fn toolbar(
        &mut self,
        ui: &mut Ui,
        pos: &mut Position,
        count: usize,
        scale: f32,
        bytes: u64,
    ) -> bool {
        let locale = i18n::locale(ui.ctx());
        let mut jump = false;
        let previous = pos.page;
        let page_id = ui.id().with("pdf-page-number");
        if !ui.ctx().egui_wants_keyboard_input() {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::PageUp) {
                    pos.page = pos.page.saturating_sub(1);
                }
                if i.consume_key(egui::Modifiers::NONE, Key::PageDown) {
                    pos.page = (pos.page + 1).min(count - 1);
                }
                if i.consume_key(egui::Modifiers::NONE, Key::Home) {
                    pos.page = 0;
                    jump = true;
                }
                if i.consume_key(egui::Modifiers::NONE, Key::End) {
                    pos.page = count - 1;
                    jump = true;
                }
            });
        }
        chrome::document_navigation(ui, "pdf-tools", 30., |bar| {
            let size = bar.available_size();
            bar.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding.x = 5.;
                if size.x > 505. {
                    let left = ui.cursor().left();
                    ui.weak(format!("PDF  ·  {}", byte_size(bytes)));
                    ui.add_space((left + size.x * 0.5 - 160. - ui.cursor().left()).max(0.));
                }
                if icon(
                    ui,
                    "previous",
                    "\u{eab7}",
                    locale.text("上一页 (Page Up)", "Previous page (Page Up)"),
                    pos.page > 0,
                ) {
                    pos.page -= 1;
                }
                if !ui.memory(|m| m.has_focus(page_id)) {
                    self.page_text = (pos.page + 1).to_string();
                }
                let input = ui
                    .scope(|ui| {
                        crate::appearance::text_input_style(ui);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.page_text)
                                .id(page_id)
                                .font(egui::FontId::proportional(13.))
                                .char_limit(4)
                                .horizontal_align(Align::Center)
                                .desired_width(35.),
                        )
                    })
                    .inner;
                if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Ok(n) = self.page_text.trim().parse::<usize>() {
                        pos.page = n.clamp(1, count) - 1;
                        jump = true;
                    }
                    self.page_text = (pos.page + 1).to_string();
                }
                ui.weak(format!("/ {count}"));
                if icon(
                    ui,
                    "next",
                    "\u{eab4}",
                    locale.text("下一页 (Page Down)", "Next page (Page Down)"),
                    pos.page + 1 < count,
                ) {
                    pos.page += 1;
                }
                if size.x < 225. {
                    return;
                }
                ui.add_space(6.);
                if icon(
                    ui,
                    "out",
                    "\u{eb3b}",
                    locale.text("缩小", "Zoom out"),
                    scale > 0.1,
                ) {
                    pos.zoom = Zoom::Scale((scale / 1.25).max(0.1));
                }
                if ui
                    .add(
                        chrome::document_button(format!("{:.0}%", scale * 100.))
                            .min_size(vec2(51., 20.)),
                    )
                    .on_hover_text(locale.text("原始大小", "Actual size"))
                    .clicked()
                {
                    pos.zoom = Zoom::Scale(1.);
                }
                if icon(
                    ui,
                    "in",
                    "\u{ea60}",
                    locale.text("放大", "Zoom in"),
                    scale < 4.,
                ) {
                    pos.zoom = Zoom::Scale((scale * 1.25).min(4.));
                }
                for (mode, label) in [
                    (Zoom::Width, locale.text("适应宽度", "Fit width")),
                    (Zoom::Page, locale.text("整页", "Fit page")),
                ] {
                    if ui.available_width() < if mode == Zoom::Width { 72. } else { 60. } {
                        break;
                    }
                    if ui
                        .add(chrome::document_button(label).selected(pos.zoom == mode))
                        .clicked()
                    {
                        pos.zoom = mode;
                    }
                }
            });
        });
        jump || previous != pos.page
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        client: &FileClient,
        pdf: &Arc<Pdf>,
        bytes: u64,
        id: u64,
        pos: &mut Position,
    ) {
        pos.page = pos.page.min(pdf.page_count() - 1);
        let scale = pos
            .zoom
            .scale(pdf.sizes[pos.page], ui.available_size() - vec2(0., 30.));
        let jump = self.toolbar(ui, pos, pdf.page_count(), scale, bytes);
        let viewport = ui.available_size().max(Vec2::splat(1.));
        let changed = self.pages.viewport != viewport || self.pages.zoom != pos.zoom;
        self.pages.layout(pdf, viewport, pos.zoom);
        let mut scroll = egui::ScrollArea::both()
            .id_salt(("pdf", id))
            .auto_shrink([false; 2]);
        if changed || jump {
            let page = self.pages.rects[pos.page];
            if jump || pos.zoom == Zoom::Page {
                pos.fraction = 0.;
            }
            let y = if pos.zoom == Zoom::Page {
                page.center().y - viewport.y * 0.5
            } else {
                page.top() - GAP + pos.fraction * page.height()
            };
            self.last_top = y.clamp(0., (self.pages.size.y - viewport.y).max(0.));
            scroll = scroll.vertical_scroll_offset(self.last_top);
            if changed {
                scroll =
                    scroll.horizontal_scroll_offset((self.pages.size.x - viewport.x).max(0.) * 0.5);
            }
        }
        if let Some((raster, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    let texture = result.map(|image| {
                        ui.ctx()
                            .load_texture("pdf-page", image, egui::TextureOptions::LINEAR)
                    });
                    self.rendered.insert(raster.index, (*raster, texture));
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let old = pos.page;
        chrome::scroll_viewport(ui, scroll, |ui, visible| {
            let origin = ui.min_rect().min.to_vec2();
            ui.set_min_size(self.pages.size);
            let pages = &self.pages.rects;
            let start = pages.partition_point(|r| r.bottom() < visible.top());
            let end = pages.partition_point(|r| r.top() <= visible.bottom());
            // A requested page may share the screen with several others at low
            // zoom. Only follow the viewport after an actual scroll.
            if (visible.top() - self.last_top).abs() > 0.5 {
                pos.page = if visible.top() <= 0.5 {
                    0
                } else if visible.bottom() >= self.pages.size.y - 0.5 {
                    pages.len() - 1
                } else {
                    pages
                        .partition_point(|r| r.bottom() + GAP * 0.5 < visible.center().y)
                        .min(pages.len() - 1)
                };
                self.last_top = visible.top();
                pos.fraction =
                    (visible.top() + GAP - pages[pos.page].top()) / pages[pos.page].height();
            }
            let active = pos.page;
            self.rendered
                .retain(|index, _| (start..end).contains(index));
            let mut request = None;
            // Cap the combined texture area for many unusually short pages.
            let area: f32 = pages[start..end].iter().map(Rect::area).sum();
            let ppp = ui
                .pixels_per_point()
                .min((16_777_216. / area.max(1.)).sqrt());
            for (index, page_rect) in pages.iter().enumerate().take(end).skip(start) {
                let rect = page_rect.translate(origin);
                let raster = pdf.raster(index, rect.width() / pdf.sizes[index].x * ppp);
                let page = self.rendered.get(&index);
                if page.is_none_or(|(r, _)| *r != raster) && (request.is_none() || index == active)
                {
                    request = Some(raster);
                }
                let painter = ui.painter();
                match page {
                    Some((_, Ok(texture))) => {
                        painter.image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                    other => {
                        painter.rect_filled(rect, 0, Color32::from_gray(40));
                        let message = if let Some((_, Err(error))) = other {
                            crate::project_ui::error_message(error, i18n::locale(ui.ctx()))
                        } else {
                            i18n::tr(ui.ctx(), "正在渲染…", "Rendering…").to_owned()
                        };
                        painter.text(
                            rect.intersect(ui.clip_rect()).center(),
                            egui::Align2::CENTER_CENTER,
                            message,
                            egui::FontId::proportional(13.),
                            chrome::SECONDARY,
                        );
                    }
                }
            }
            if self.pending.is_none()
                && let Some(raster) = request
            {
                let (reply, receiver) = mpsc::sync_channel(1);
                client.render_pdf(Job {
                    pdf: pdf.clone(),
                    raster,
                    reply,
                });
                self.pending = Some((raster, receiver));
            }
        });
        if old != pos.page || changed || jump {
            ui.ctx().request_repaint();
        }
    }
}
