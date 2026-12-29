//! Download only images in a rendered Markdown preview. Cache the actual
//! response in this UI context; the document and its alt text remain untouched.
use super::*;
use egui::{Sense, Ui, Vec2, load::SizedTexture, vec2};
use std::time::{Duration, Instant};

const MAX_ACTIVE: usize = 4;
const MAX_ENTRIES: usize = project_media::MAX_INLINE_IMAGES * 2;
const GAP: f32 = 4.0;

#[derive(Clone)]
struct Loaded {
    handle: TextureHandle,
    original: [u32; 2],
}

enum Entry {
    Loading,
    Complete(Instant, Option<Loaded>),
}

#[derive(Default)]
struct Cache(BTreeMap<String, Entry>);

impl Cache {
    /// Reserve a slot once across layout passes, documents and repeated URLs.
    fn start(&mut self, url: &str) -> Result<(), Option<Loaded>> {
        match self.0.get(url) {
            Some(Entry::Loading) => return Err(None),
            Some(Entry::Complete(time, image)) => {
                let ttl = Duration::from_secs(if image.is_some() { 300 } else { 30 });
                if time.elapsed() < ttl {
                    return Err(image.clone());
                }
            }
            None => {}
        }
        if self
            .0
            .values()
            .filter(|e| matches!(e, Entry::Loading))
            .count()
            >= MAX_ACTIVE
        {
            return Err(None);
        }
        self.0.remove(url);
        if self.0.len() >= MAX_ENTRIES {
            let oldest = self
                .0
                .iter()
                .filter_map(|(key, e)| match e {
                    Entry::Loading => None,
                    Entry::Complete(time, _) => Some((*time, key)),
                })
                .min()
                .map(|(_, key)| key.clone());
            if let Some(key) = oldest {
                self.0.remove(&key);
            }
        }
        self.0.insert(url.to_owned(), Entry::Loading);
        Ok(())
    }

    fn finish(&mut self, url: String, image: Option<Loaded>) {
        self.0.insert(url, Entry::Complete(Instant::now(), image));
    }
}

fn cache(ctx: &egui::Context) -> Arc<Mutex<Cache>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Cache>>>(egui::Id::new(module_path!()))
            .clone()
    })
}

fn load(ctx: &egui::Context, source: &str) -> Option<Loaded> {
    let cache = cache(ctx);
    if let Err(image) = cache.lock().unwrap().start(source) {
        return image;
    }
    let ctx = ctx.clone();
    let url = source.to_owned();
    let worker_cache = cache.clone();
    let worker = std::thread::Builder::new()
        .name("markdown-image".into())
        .spawn(move || {
            let loaded = download(&url).map(|image| Loaded {
                handle: ctx.load_texture(
                    "Markdown image",
                    image.pixels,
                    egui::TextureOptions::LINEAR,
                ),
                original: image.original,
            });
            worker_cache.lock().unwrap().finish(url, loaded);
            ctx.request_repaint();
        });
    if worker.is_err() {
        cache.lock().unwrap().finish(source.to_owned(), None);
    }
    None
}

#[cfg(windows)]
fn download(source: &str) -> Option<project_media::PreviewImage> {
    let url = url::Url::parse(source).ok()?;
    let bytes = crate::https::image(&url, project_media::REMOTE_IMAGE_BYTES).ok()?;
    project_media::decode_remote_image(&bytes).ok()
}

#[cfg(not(windows))]
fn download(_: &str) -> Option<project_media::PreviewImage> {
    None
}

pub(super) fn image(ctx: &egui::Context, md: &Markdown, uri: &str) -> Option<SizedTexture> {
    let spec = md.remote_images.get(uri)?;
    let loaded = load(ctx, &spec.source)?;
    Some(SizedTexture::new(
        loaded.handle.id(),
        spec.size(loaded.original),
    ))
}

struct Item<'a> {
    image: SizedTexture,
    href: Option<&'a str>,
    alt: &'a str,
}

/// Wrap a centered row at image boundaries. Mixed content and unavailable
/// images use the ordinary inline layout, including its clickable fallback.
pub(super) fn row(
    ui: &mut Ui,
    md: &Markdown,
    mut events: &[Event<'_>],
    clicked: &RefCell<Vec<String>>,
) -> Option<egui::Response> {
    let mut items = Vec::new();
    let width = ui.available_width().max(1.);
    while !events.is_empty() {
        let href = if let [Event::Start(Tag::Link { dest_url, .. }), rest @ ..] = events {
            events = rest;
            Some(dest_url.as_ref())
        } else {
            None
        };
        let [Event::Start(Tag::Image { dest_url, .. }), rest @ ..] = events else {
            return None;
        };
        let (alt, rest) = match rest {
            [Event::Text(alt), rest @ ..] => (alt.as_ref(), rest),
            _ => ("", rest),
        };
        let [Event::End(TagEnd::Image), rest @ ..] = rest else {
            return None;
        };
        let mut image = image(ui.ctx(), md, dest_url)?;
        image.size *= (width / image.size.x).min(1.0);
        items.push(Item { image, href, alt });
        events = match (href, rest) {
            (None, rest) => rest,
            (Some(_), [Event::End(TagEnd::Link), rest @ ..]) => rest,
            _ => return None,
        };
        if let [Event::SoftBreak, rest @ ..] = events {
            events = rest;
        } else if let [Event::Text(space), rest @ ..] = events
            && space.trim().is_empty()
        {
            events = rest;
        }
    }
    if items.is_empty() {
        return None;
    }
    Some(
        ui.scope(|ui| {
            let mut remaining = items.as_slice();
            while !remaining.is_empty() {
                let (count, size) = line_size(remaining.iter().map(|item| item.image.size), width);
                let (line, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
                let mut x = line.center().x - size.x * 0.5;
                for item in &remaining[..count] {
                    let size = item.image.size;
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(x, line.center().y - size.y * 0.5),
                        size,
                    );
                    egui::Image::new(item.image).paint_at(ui, rect);
                    if let Some(href) = item.href {
                        let response = ui
                            .interact(rect, ui.id().with(remaining.len()), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(href);
                        if response.clicked() {
                            clicked.borrow_mut().push(href.to_owned());
                        }
                    } else if !item.alt.is_empty() {
                        ui.interact(rect, ui.id().with(remaining.len()), Sense::hover())
                            .on_hover_text(item.alt);
                    }
                    x = rect.right() + GAP;
                    remaining = &remaining[1..];
                }
                if !remaining.is_empty() {
                    ui.add_space(GAP);
                }
            }
        })
        .response,
    )
}

fn line_size(sizes: impl Iterator<Item = Vec2>, width: f32) -> (usize, Vec2) {
    let mut used = Vec2::ZERO;
    let mut count = 0;
    for size in sizes {
        let next = used.x + size.x + if count == 0 { 0. } else { GAP };
        if count > 0 && next > width {
            break;
        }
        count += 1;
        used = vec2(next, used.y.max(size.y));
    }
    (count, used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_requests_and_failures_are_bounded() {
        let mut state = Cache::default();
        assert!(state.start("a").is_ok());
        assert!(state.start("a").is_err());
        for id in 1..MAX_ACTIVE {
            assert!(state.start(&id.to_string()).is_ok());
        }
        assert!(state.start("other").is_err());
        state.finish("a".into(), None);
        assert!(state.start("a").is_err());
        for i in 0..MAX_ENTRIES * 2 {
            let key = format!("extra-{i}");
            assert!(state.start(&key).is_ok());
            state.finish(key, None);
        }
        assert_eq!(state.0.len(), MAX_ENTRIES);
        assert!(matches!(state.0.get("1"), Some(Entry::Loading)));
    }

    #[test]
    fn table_layout_tracks_document_width_scale_and_remote_image_loads() {
        let ctx = egui::Context::default();
        crate::appearance::setup(&ctx);
        let prepare = |cell: &str| {
            let source = format!("| Name |\n| --- |\n| {cell} |\n");
            project_media::prepare_markdown(Path::new("."), Path::new("table.md"), &source, &|| {
                false
            })
            .unwrap()
            .unwrap()
        };
        let frame = |md: &Markdown, width| {
            let mut layout = None;
            let _ = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                layout = Some(table_layout(ui, "table-0", &md.tables[0], md));
            });
            layout.unwrap()
        };
        let doc = prepare("A long line of text that wraps in a narrow window");
        let wide = frame(&doc, 640.);
        assert!(Arc::ptr_eq(&wide, &frame(&doc, 640.)));
        let narrow = frame(&doc, 160.);
        assert!(narrow.rows[1][0].size.y > wide.rows[1][0].size.y);
        ctx.set_zoom_factor(1.33);
        let scaled = frame(&doc, 160.);
        assert!(!Arc::ptr_eq(&narrow, &scaled));
        assert!(Arc::ptr_eq(&scaled, &frame(&doc, 160.)));
        assert!(frame(&prepare("new"), 160.).width < scaled.width);

        let uri = "https://badges.example.org/table";
        let doc = prepare(&format!("![alt]({uri})"));
        cache(&ctx).lock().unwrap().finish(uri.into(), None);
        let fallback = frame(&doc, 640.);
        let pixels = egui::ColorImage::filled([180, 24], Color32::WHITE);
        let handle = ctx.load_texture("table-image", pixels, Default::default());
        cache(&ctx).lock().unwrap().finish(
            uri.into(),
            Some(Loaded {
                handle,
                original: [180, 24],
            }),
        );
        assert!(frame(&doc, 640.).width > fallback.width);
    }

    #[test]
    fn linked_images_use_response_dimensions_and_keep_their_targets_after_wrapping() {
        let ctx = egui::Context::default();
        let uri = "https://badges.example.org/current?style=flat";
        let source = format!("[![first]({uri})](#first) [![]({uri})](#second)");
        let md =
            project_media::prepare_markdown(Path::new("."), Path::new("test.md"), &source, &|| {
                false
            })
            .unwrap()
            .unwrap();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="86" height="20"><rect width="86" height="20" fill="#228822"/></svg>"##;
        let decoded = project_media::decode_remote_image(svg).unwrap();
        let handle = ctx.load_texture("fixture", decoded.pixels, Default::default());
        let id = handle.id();
        cache(&ctx).lock().unwrap().finish(
            uri.into(),
            Some(Loaded {
                handle,
                original: decoded.original,
            }),
        );
        let events = Parser::new(&source)
            .filter(|e| {
                !matches!(
                    e,
                    Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph)
                )
            })
            .collect::<Vec<_>>();
        for (width, zoom) in [(140., 1.33), (360., 1.)] {
            ctx.set_zoom_factor(zoom);
            let clicked = RefCell::new(Vec::new());
            let frame = |events_in| {
                let result = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 160.),
                        )),
                        events: events_in,
                        ..Default::default()
                    },
                    |ui| {
                        row(ui, &md, &events, &clicked).unwrap();
                    },
                );
                result
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.fill_texture_id() == id => Some(r.rect),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            frame(vec![]);
            let rects = frame(vec![]);
            assert_eq!(rects.len(), 2);
            assert!((rects[0].width() - 86.).abs() < 1.);
            assert_eq!(rects[1].top() > rects[0].bottom(), width < 200.);
            assert!(((rects[0].left() + rects[1].right()) - width).abs() < 2.);
            let pos = rects[1].center();
            for pressed in [true, false] {
                let current = frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                        pressed,
                    },
                ]);
                assert_eq!(current, rects);
            }
            assert_eq!(*clicked.borrow(), ["#second"]);
        }
    }
}
