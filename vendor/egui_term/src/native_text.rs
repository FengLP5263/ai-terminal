//! Windows text rasterization. COM stays on the UI thread; only bounded GPU atlases persist.
use crate::{font::NativeFont, types::Size};
use egui::{Color32, Context, Pos2, Rect, Shape, TextureHandle, TextureOptions};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::Arc,
};
use windows::{
    core::{w, Interface, PCWSTR},
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
    },
};

const ATLAS: usize = 1024;
const MAX_PAGES: usize = 8;
const SURFACE_W: u32 = 256;
const SURFACE_H: u32 = 160;

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key {
    text: String,
    pixels: u16,
    style: u8,
    width: u16,
    height: u16,
    baseline: u16,
}
#[derive(Clone, Copy)]
struct Tile {
    texture: egui::TextureId,
    uv: Rect,
}
struct Page {
    texture: TextureHandle,
    x: usize,
    y: usize,
    row: usize,
}
struct Engine {
    factory: IDWriteFactory5,

    collection: Option<IDWriteFontCollection>,
    system_collection: IDWriteFontCollection,
    bitmap: IWICBitmap,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: HashMap<(u16, u8), IDWriteTextFormat>,
    metrics: HashMap<u16, (Size, f32)>,
    tiles: HashMap<Key, Tile>,
    pages: Vec<Page>,
    retired: Vec<TextureHandle>,
    frame: u64,
    family: String,
    cjk_family: String,
    identity: usize,
    _registration: Option<RegisteredFonts>,
    _apartment: Apartment,
}
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
struct RegisteredFonts {
    factory: IDWriteFactory5,
    loader: IDWriteInMemoryFontFileLoader,
}
impl Drop for RegisteredFonts {
    fn drop(&mut self) {
        unsafe {
            let _ = self.factory.UnregisterFontFileLoader(&self.loader);
        }
    }
}
thread_local! {static ENGINES:RefCell<VecDeque<(usize,Option<Engine>)>>=const {RefCell::new(VecDeque::new())};}

pub(super) fn release(ctx: &Context) {
    let manager = ctx.tex_manager();
    let id = Arc::as_ptr(&manager) as usize;
    ENGINES.with(|engines| engines.borrow_mut().retain(|(key, _)| *key != id));
}

fn with_engine<T>(
    ctx: &Context,
    font: &NativeFont,
    run: impl FnOnce(&mut Engine) -> windows::core::Result<T>,
) -> Option<T> {
    let manager = ctx.tex_manager();
    let id = Arc::as_ptr(&manager) as usize;
    ENGINES.with(|engines| {
        let mut engines = engines.borrow_mut();
        let index = engines.iter().position(|(key, _)| *key == id);
        let index = match index {
            Some(i) => i,
            None => {
                if engines.len() == 2 {
                    engines.pop_front();
                }
                engines.push_back((id, Engine::new(font).ok()));
                engines.len() - 1
            }
        };
        let engine = engines[index].1.as_mut()?;
        if engine.family != font.family
            || engine.cjk_family != font.cjk_family
            || engine.identity != font.identity()
        {
            engines[index].1 = Engine::new(font).ok();
        }
        run(engines[index].1.as_mut()?).ok()
    })
}

impl Engine {
    fn new(font: &NativeFont) -> windows::core::Result<Self> {
        // eframe may have initialized a different COM apartment already; both support WIC.
        unsafe {
            let apartment = Apartment(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
            let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let (registration, collection) = if font.faces.is_empty() {
                (None, None)
            } else {
                let loader = factory.CreateInMemoryFontFileLoader()?;
                factory.RegisterFontFileLoader(&loader)?;
                let guard = RegisteredFonts {
                    factory: factory.clone(),
                    loader: loader.clone(),
                };
                let builder = factory.CreateFontSetBuilder()?;
                for bytes in font.faces {
                    let file = loader.CreateInMemoryFontFileReference(
                        &factory,
                        bytes.as_ptr().cast(),
                        bytes.len() as u32,
                        None::<&windows::core::IUnknown>,
                    )?;
                    builder.AddFontFile(&file)?;
                }
                let set = builder.CreateFontSet()?;
                let collection = factory
                    .CreateFontCollectionFromFontSet(&set)?
                    .cast::<IDWriteFontCollection>()?;
                (Some(guard), Some(collection))
            };
            let mut system = None;
            factory
                .cast::<IDWriteFactory>()?
                .GetSystemFontCollection(&mut system, false)?;
            let system_collection = system.expect("DirectWrite system collection");
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                SURFACE_W,
                SURFACE_H,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let params = factory.CreateRenderingParams()?;
            target.SetTextRenderingParams(&params);
            let brush = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            Ok(Self {
                factory,
                collection,
                system_collection,
                bitmap,
                target,
                brush,
                formats: HashMap::new(),
                metrics: HashMap::new(),
                tiles: HashMap::new(),
                pages: Vec::new(),
                retired: Vec::new(),
                frame: 0,
                family: font.family.clone(),
                cjk_family: font.cjk_family.clone(),
                identity: font.identity(),
                _registration: registration,
                _apartment: apartment,
            })
        }
    }
    fn format(&mut self, pixels: u16, style: u8) -> windows::core::Result<IDWriteTextFormat> {
        if let Some(format) = self.formats.get(&(pixels, style)) {
            return Ok(format.clone());
        }
        unsafe {
            let emoji = style & 4 != 0;
            let family = if emoji {
                "Segoe UI Emoji"
            } else {
                &self.family
            };
            let name: Vec<u16> = family.encode_utf16().chain(Some(0)).collect();
            let format = self.factory.CreateTextFormat(
                PCWSTR(name.as_ptr()),
                if emoji {
                    Some(&self.system_collection)
                } else {
                    self.collection.as_ref()
                },
                if style & 1 != 0 {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if style & 2 != 0 {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                pixels as f32,
                w!("en-US"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if self.formats.len() >= 64 {
                self.formats.clear();
            }
            self.formats.insert((pixels, style), format.clone());
            Ok(format)
        }
    }
    fn layout(
        &mut self,
        text: &str,
        pixels: u16,
        style: u8,
    ) -> windows::core::Result<(IDWriteTextLayout, f32, f32)> {
        let format = self.format(pixels, style)?;
        unsafe {
            let cjk = text.chars().any(is_cjk);
            let text: Vec<u16> = text.encode_utf16().collect();
            let layout = self
                .factory
                .CreateTextLayout(&text, &format, 4096.0, 512.0)?;
            if cjk {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: text.len() as u32,
                };
                layout.SetFontCollection(&self.system_collection, range)?;
                let cjk: Vec<u16> = self.cjk_family.encode_utf16().chain(Some(0)).collect();
                layout.SetFontFamilyName(PCWSTR(cjk.as_ptr()), range)?;
            }
            let fallback = self.factory.GetSystemFontFallback()?;
            layout
                .cast::<IDWriteTextLayout2>()?
                .SetFontFallback(&fallback)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            let mut line = [DWRITE_LINE_METRICS::default(); 1];
            let mut count = 0;
            layout.GetLineMetrics(Some(&mut line), &mut count)?;
            Ok((
                layout,
                line[0].baseline,
                metrics.widthIncludingTrailingWhitespace,
            ))
        }
    }
    fn measure(&mut self, pixels: u16) -> windows::core::Result<(Size, f32)> {
        if let Some(metrics) = self.metrics.get(&pixels) {
            return Ok(*metrics);
        }
        let (_, baseline, width) = self.layout("MMMM", pixels, 0)?;
        let height = (pixels as f32 * 1.2).ceil();
        let value = (
            Size::new((width / 4.0).round().max(1.0), height),
            baseline.round(),
        );
        if self.metrics.len() >= 64 {
            self.metrics.clear();
        }
        self.metrics.insert(pixels, value);
        Ok(value)
    }
    fn raster(&mut self, key: &Key) -> windows::core::Result<Vec<u8>> {
        let (layout, baseline, natural_width) = self.layout(&key.text, key.pixels, key.style)?;
        let color = |rgba: [u8; 4]| D2D1_COLOR_F {
            r: rgba[0] as f32 / 255.0,
            g: rgba[1] as f32 / 255.0,
            b: rgba[2] as f32 / 255.0,
            a: rgba[3] as f32 / 255.0,
        };
        unsafe {
            let clip = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: key.width as f32,
                bottom: key.height as f32,
            };
            let (scale_x, scale_y, left, top) = if key.style & 4 != 0 {
                // DirectWrite reports signed ink overhangs relative to the layout box.
                // Fit the painted cluster within the columns allocated by the terminal.
                let ink = layout.GetOverhangMetrics()?;
                let ink_width = layout.GetMaxWidth() + ink.right + ink.left;
                let ink_height = layout.GetMaxHeight() + ink.bottom + ink.top;
                let scale = ((key.width as f32 - 2.0).max(1.0) / ink_width.max(1.0))
                    .min((key.height as f32 - 2.0).max(1.0) / ink_height.max(1.0))
                    .min(1.0);
                let left = (key.width as f32 - ink_width * scale) * 0.5 + ink.left * scale;
                let top = (key.height as f32 - ink_height * scale) * 0.5 + ink.top * scale;
                (scale, scale, left, top)
            } else {
                let width = f32::from(key.width);
                let mut left = if key.text.chars().any(|c| c as u32 >= 0x2E80) {
                    ((width - natural_width) / 2.0).max(0.0).round()
                } else {
                    0.0
                };
                let mut scale_x = 1.0;
                let mut scale_y = 1.0;
                let mut top = f32::from(key.baseline) - baseline;
                if !key.text.is_ascii() {
                    // A fallback font can paint beyond the PTY's assigned columns.
                    let ink = layout.GetOverhangMetrics()?;
                    let start = -ink.left;
                    let end = layout.GetMaxWidth() + ink.right;
                    let ink_width = (end - start).max(1.0);
                    let mut chars = key.text.chars();
                    if chars.next().is_some_and(is_circled_number) && chars.next().is_none() {
                        let ink_top = -ink.top;
                        let ink_bottom = layout.GetMaxHeight() + ink.bottom;
                        let height = f32::from(key.height);
                        let ink_height = (ink_bottom - ink_top).max(1.0);
                        scale_x = ((width - 1.0).max(1.0) / ink_width)
                            .min((height - 1.0).max(1.0) / ink_height)
                            .min(1.0);
                        scale_y = scale_x;
                        left = (width - ink_width * scale_x) * 0.5 - start * scale_x;
                        // Keep the fitted circle centered on its natural text position.
                        let center = top + (ink_top + ink_bottom) * 0.5;
                        let fitted_height = ink_height * scale_y;
                        top = (center - fitted_height * 0.5).clamp(0.0, height - fitted_height)
                            - ink_top * scale_y;
                    } else if key.style & 2 != 0 && key.text.chars().any(is_cjk) {
                        // DirectWrite's italic overhang varies by glyph. Shift into the
                        // cell first, fitting only X if necessary to keep a common baseline.
                        scale_x = ((width - 1.0).max(1.0) / ink_width).min(1.0);
                        let min_left = 0.5 - start * scale_x;
                        let max_left = width - 0.5 - end * scale_x;
                        left = left.clamp(min_left, max_left.max(min_left));
                    } else if start + left < -0.5 || end + left > width + 0.5 {
                        scale_x = ((width - 2.0).max(1.0) / ink_width).min(1.0);
                        left = (width - ink_width * scale_x) * 0.5 - start * scale_x;
                        scale_y = scale_x;
                        top = f32::from(key.baseline) - baseline * scale_y;
                    }
                }
                (scale_x, scale_y, left, top)
            };
            self.target.BeginDraw();
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            self.target.Clear(Some(&color([0; 4])));
            self.brush.SetColor(&color([255; 4]));
            self.target.SetTransform(&windows_numerics::Matrix3x2 {
                M11: scale_x,
                M12: 0.0,
                M21: 0.0,
                M22: scale_y,
                M31: left,
                M32: top,
            });
            self.target.DrawTextLayout(
                windows_numerics::Vector2 { X: 0.0, Y: 0.0 },
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            self.target
                .SetTransform(&windows_numerics::Matrix3x2::identity());
            self.target.PopAxisAlignedClip();
            self.target.EndDraw(None, None)?;
            let mut bgra = vec![0; key.width as usize * key.height as usize * 4];
            self.bitmap.CopyPixels(
                &WICRect {
                    X: 0,
                    Y: 0,
                    Width: key.width as i32,
                    Height: key.height as i32,
                },
                key.width as u32 * 4,
                &mut bgra,
            )?;
            for pixel in bgra.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            Ok(bgra)
        }
    }
    fn expire_retired(&mut self, ctx: &Context) {
        let frame = ctx.cumulative_frame_nr();
        if frame != self.frame {
            self.frame = frame;
            // Shapes from the previous frame have been painted; unused pages
            // may now release their GPU textures.
            self.retired.clear();
        }
    }

    fn evict(&mut self) {
        let page = self.pages.remove(0);
        let retired = page.texture.id();
        self.tiles.retain(|_, tile| tile.texture != retired);
        // Keep the handle alive until a later frame: shapes already recorded
        // in this frame may still sample this texture.
        self.retired.push(page.texture);
    }

    fn tile(&mut self, ctx: &Context, key: Key) -> windows::core::Result<Tile> {
        self.expire_retired(ctx);
        if let Some(tile) = self.tiles.get(&key) {
            return Ok(*tile);
        }
        let pixels = self.raster(&key)?;
        let width = key.width as usize;
        let height = key.height as usize;
        let fits = |page: &Page| {
            page.y + page.row.max(height) < ATLAS
                && (page.x + width < ATLAS || page.y + page.row + height + 2 <= ATLAS)
        };
        if !self.pages.last().is_some_and(fits) {
            while self.pages.len() >= MAX_PAGES {
                self.evict();
            }
            let texture = ctx.load_texture(
                format!("native-text-{}", self.pages.len()),
                egui::ColorImage::filled([ATLAS, ATLAS], Color32::TRANSPARENT),
                TextureOptions::NEAREST,
            );
            self.pages.push(Page {
                texture,
                x: 0,
                y: 0,
                row: 0,
            });
        }
        let page = self.pages.last_mut().unwrap();
        if page.x + width + 1 > ATLAS {
            page.y += page.row + 1;
            page.x = 0;
            page.row = 0;
        }
        let pos = [page.x, page.y];
        page.texture.set_partial(
            pos,
            egui::ColorImage::from_rgba_premultiplied([width, height], &pixels),
            TextureOptions::NEAREST,
        );
        let uv = Rect::from_min_max(
            egui::pos2(pos[0] as f32 / ATLAS as f32, pos[1] as f32 / ATLAS as f32),
            egui::pos2(
                (pos[0] + width) as f32 / ATLAS as f32,
                (pos[1] + height) as f32 / ATLAS as f32,
            ),
        );
        let tile = Tile {
            texture: page.texture.id(),
            uv,
        };
        page.x += width + 1;
        page.row = page.row.max(height);
        self.tiles.insert(key, tile);
        Ok(tile)
    }
}

pub fn metrics(ctx: &Context, font: &NativeFont, size: f32) -> Option<(Size, f32)> {
    let scale = ctx.pixels_per_point();
    let pixels = (size * scale).round().clamp(1.0, 128.0) as u16;
    with_engine(ctx, font, |engine| engine.measure(pixels)).map(|(size, baseline)| {
        (
            Size::new(size.width / scale, size.height / scale),
            baseline / scale,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub fn shape(
    ctx: &Context,
    font: &NativeFont,
    size: f32,
    text: &str,
    rect: Rect,
    baseline: f32,
    bold: bool,
    italic: bool,
    fg: Color32,
) -> Option<Shape> {
    let scale = ctx.pixels_per_point();
    let width = (rect.width() * scale).round() as u16;
    let height = (rect.height() * scale).round() as u16;
    if width == 0 || height == 0 || width as u32 > SURFACE_W || height as u32 > SURFACE_H {
        return None;
    }
    let key = Key {
        text: text.into(),
        pixels: (size * scale).round().clamp(1.0, 128.0) as u16,
        style: u8::from(bold)
            | u8::from(italic) << 1
            | u8::from(crate::view::emoji_presentation(text)) << 2,
        width,
        height,
        baseline: (baseline * scale).round() as u16,
    };
    let tint = if key.style & 4 != 0 {
        Color32::WHITE
    } else {
        fg
    };
    cached_shape(ctx, font, key, rect.min, tint)
}

pub fn emoji_shape(
    ctx: &Context,
    font: &NativeFont,
    size: f32,
    text: &str,
    rect: Rect,
) -> Option<Shape> {
    let scale = ctx.pixels_per_point();
    let width = (rect.width() * scale).round() as u16;
    let height = (rect.height() * scale).round() as u16;
    if width == 0 || height == 0 || width as u32 > SURFACE_W || height as u32 > SURFACE_H {
        return None;
    }
    cached_shape(
        ctx,
        font,
        Key {
            text: text.into(),
            pixels: (size * scale).round().clamp(1.0, 128.0) as u16,
            style: 4,
            width,
            height,
            baseline: 0,
        },
        rect.min,
        Color32::WHITE,
    )
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef | 0x20000..=0x3134f)
}

pub(crate) fn is_circled_number(c: char) -> bool {
    matches!(
        c as u32,
        0x2460..=0x2473 | 0x24EA..=0x24FF | 0x2776..=0x2793 | 0x3251..=0x325F | 0x32B1..=0x32BF
    )
}

fn cached_shape(
    ctx: &Context,
    font: &NativeFont,
    key: Key,
    position: Pos2,
    tint: Color32,
) -> Option<Shape> {
    let scale = ctx.pixels_per_point();
    let width = key.width;
    let height = key.height;
    with_engine(ctx, font, |engine| engine.tile(ctx, key)).map(|tile| {
        let mut mesh = egui::Mesh::with_texture(tile.texture);
        let min = Pos2::new(
            (position.x * scale).round() / scale,
            (position.y * scale).round() / scale,
        );
        mesh.add_rect_with_uv(
            Rect::from_min_size(min, egui::vec2(width as f32 / scale, height as f32 / scale)),
            tile.uv,
            tint,
        );
        Shape::mesh(mesh)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn native() -> NativeFont {
        NativeFont {
            family: "Consolas".into(),
            cjk_family: "Microsoft YaHei UI".into(),
            faces: &[],
        }
    }
    #[test]
    fn glyph_raster_does_not_retain_ink_from_previous_tile_sizes() {
        let keys: Vec<_> = [
            ("W", 14, 10, 20, 16, 0),
            ("i", 22, 12, 28, 21, 0),
            ("文", 22, 24, 28, 21, 0),
            ("👩‍💻", 32, 64, 42, 0, 4),
            ("original-files.sha256", 22, 248, 32, 24, 0),
            (" ", 14, 9, 18, 14, 0),
        ]
        .into_iter()
        .map(|(text, pixels, width, height, baseline, style)| Key {
            text: text.into(),
            pixels,
            width,
            height,
            baseline,
            style,
        })
        .collect();
        let expected: Vec<_> = keys
            .iter()
            .map(|key| Engine::new(&native()).unwrap().raster(key).unwrap())
            .collect();
        let mut engine = Engine::new(&native()).unwrap();
        for _ in 0..4 {
            for (key, pixels) in keys.iter().zip(&expected) {
                assert_eq!(
                    &engine.raster(key).unwrap(),
                    pixels,
                    "dirty tile for {:?}",
                    key.text
                );
            }
        }
    }
    #[test]
    fn italic_chinese_keeps_the_upright_height_and_baseline() {
        let mut engine = Engine::new(&native()).unwrap();
        for (pixels, width) in [(19, 22), (21, 26), (24, 28), (42, 50)] {
            let (cell, baseline) = engine.measure(pixels).unwrap();
            for style in [1, 0] {
                for ch in "我对项目的理解第一轮已完成的优化验证结果".chars() {
                    let mut key = Key {
                        text: ch.to_string(),
                        pixels,
                        style,
                        width,
                        height: cell.height as u16,
                        baseline: baseline as u16,
                    };
                    let bounds = |bitmap: &[u8]| {
                        let mut rows = bitmap
                            .chunks_exact(usize::from(width) * 4)
                            .map(|row| row.as_chunks::<4>().0.iter().any(|p| p[3] > 48));
                        let top = rows.clone().position(|ink| ink).unwrap();
                        let bottom = rows.rposition(|ink| ink).unwrap();
                        (top, bottom)
                    };
                    let upright_pixels = engine.raster(&key).unwrap();
                    key.style |= 2;
                    let italic_pixels = engine.raster(&key).unwrap();
                    if ch == '目' {
                        assert_ne!(upright_pixels, italic_pixels, "italic style was lost");
                    }
                    let upright = bounds(&upright_pixels);
                    let italic = bounds(&italic_pixels);
                    assert!(
                        upright.0.abs_diff(italic.0) <= 1 && upright.1.abs_diff(italic.1) <= 1,
                        "{ch} at {pixels}px, style {style}: upright {upright:?}, italic {italic:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn circled_numbers_use_the_available_width_without_stretching() {
        let mut engine = Engine::new(&native()).unwrap();
        for size in [16, 24, 32] {
            let (cell, baseline) = engine.measure(size).unwrap();
            for text in ["①", "②", "⑩"] {
                let width = cell.width as u16 - 2;
                let key = Key {
                    text: text.into(),
                    pixels: size,
                    style: 0,
                    width,
                    height: cell.height as u16,
                    baseline: baseline as u16,
                };
                let bounds = |rgba: &[u8], width: u16| {
                    let mut min = (usize::MAX, usize::MAX);
                    let mut max = (0, 0);
                    for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
                        if pixel[3] > 32 {
                            let (x, y) = (i % usize::from(width), i / usize::from(width));
                            min = (min.0.min(x), min.1.min(y));
                            max = (max.0.max(x), max.1.max(y));
                        }
                    }
                    assert!(min.0 <= max.0 && min.1 <= max.1, "missing glyph {text}");
                    (min, max)
                };
                let (min, max) = bounds(&engine.raster(&key).unwrap(), width);
                let ink_width = max.0 - min.0 + 1;
                let ink_height = max.1 - min.1 + 1;
                assert!(
                    ink_width >= usize::from(width) - 2,
                    "{text} underfills its cell"
                );
                assert!(
                    ink_width.abs_diff(ink_height) <= 2,
                    "{text} at {size}px has stretched ink {ink_width}×{ink_height}"
                );
                let wide_key = Key {
                    width: size * 2,
                    ..key
                };
                let (wide_min, wide_max) =
                    bounds(&engine.raster(&wide_key).unwrap(), wide_key.width);
                assert!(
                    wide_max.1 - wide_min.1 + 1 > ink_height,
                    "{text} should grow into space"
                );
                assert!(
                    (min.1 + max.1).abs_diff(wide_min.1 + wide_max.1) <= 2,
                    "{text} shifted vertically when fitted"
                );
            }
        }
    }

    #[test]
    fn inline_heart_uses_the_single_column_before_punctuation() {
        let mut engine = Engine::new(&native()).unwrap();
        for (width, pixels) in [(8, 14), (14, 22), (17, 28)] {
            for heart in ["❤", "❤️"] {
                let key = Key {
                    text: heart.into(),
                    style: 4,
                    width,
                    pixels,
                    height: pixels + 4,
                    baseline: 0,
                };
                let rgba = engine.raster(&key).unwrap();
                let xs = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p[0] > 80 && p[0] > p[1] && p[3] >= 64)
                    .map(|(i, _)| i % usize::from(width));
                let first = xs.clone().min().unwrap();
                let last = xs.max().unwrap();
                let ink_width = last + 1 - first;
                assert!(
                    ink_width >= usize::from(width) - 2,
                    "{heart} ink {ink_width}px in a {width}px cell"
                );
            }
        }
    }

    #[test]
    fn emoji_fits_narrow_cells_without_cutting_off_ink() {
        let mut engine = Engine::new(&native()).unwrap();
        for text in ["⏸", "⏸️", "⏵", "⚠️", "👩‍💻", "❤️"] {
            for width in [14, 28] {
                let key = Key {
                    text: text.into(),
                    pixels: 32,
                    style: 4,
                    width,
                    height: 30,
                    baseline: 0,
                };
                let rgba = engine.raster(&key).unwrap();
                let pixels = rgba.as_chunks::<4>().0;
                assert!(
                    pixels.iter().filter(|p| p[3] > 32).count() > 12,
                    "missing badge: {text}"
                );
                let edge_ink = pixels
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        let x = i % width as usize;
                        let y = i / width as usize;
                        (x == 0 || x + 1 == width as usize || y == 0 || y == 29) && p[3] > 32
                    })
                    .count();
                assert_eq!(edge_ink, 0, "clipped emoji {text}, width {width}");
            }
        }
    }
    #[test]
    fn windows_color_emoji_is_multicolor_and_styles_are_distinct() {
        let mut engine = Engine::new(&native()).expect("DirectWrite/Direct2D must initialize");
        let base = Key {
            text: "👋".into(),
            pixels: 28,
            style: 0,
            width: 64,
            height: 42,
            baseline: 30,
        };
        let rgba = engine.raster(&base).unwrap();
        assert!(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 180 && p[1] > 130 && p[2] < 90)
                .count()
                > 50,
            "emoji was rendered as a monochrome fallback"
        );
        let regular = Key {
            text: "Hack".into(),
            width: 84,
            ..base.clone()
        };
        let bold = Key {
            style: 1,
            ..regular.clone()
        };
        assert_ne!(
            engine.raster(&regular).unwrap(),
            engine.raster(&bold).unwrap()
        );
    }
    #[test]
    fn foreground_color_reuses_the_same_glyph_tile() {
        let ctx = Context::default();
        let font = native();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(10.0, 20.0));
        let mesh = |fg| match shape(&ctx, &font, 14.0, "A", rect, 15.0, false, false, fg) {
            Some(Shape::Mesh(mesh)) => mesh,
            _ => panic!("native glyph shape"),
        };
        let red = mesh(Color32::RED);
        let blue = mesh(Color32::BLUE);
        assert_eq!(red.texture_id, blue.texture_id);
        assert_eq!(red.vertices[0].uv, blue.vertices[0].uv);
        assert_ne!(red.vertices[0].color, blue.vertices[0].color);
    }

    #[test]
    fn non_emoji_media_triangles_preserve_terminal_foreground() {
        let ctx = Context::default();
        let font = native();
        let yellow = Color32::from_rgb(255, 204, 0);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(18.0, 36.0));
        for triangle in ['\u{23f4}', '\u{23f5}', '\u{23f6}', '\u{23f7}'] {
            let text = triangle.to_string();
            assert!(
                !crate::view::emoji_presentation(&text),
                "{triangle} is a text symbol"
            );
            let Some(Shape::Mesh(mesh)) =
                shape(&ctx, &font, 28.0, &text, rect, 28.0, false, false, yellow)
            else {
                panic!("native text triangle was not rendered");
            };
            assert!(
                mesh.vertices.iter().all(|vertex| vertex.color == yellow),
                "{triangle} discarded its ANSI foreground"
            );
        }
    }

    fn full_atlas(ctx: &Context) -> Engine {
        let mut engine = Engine::new(&native()).unwrap();
        for page in 0..MAX_PAGES {
            engine.pages.push(Page {
                texture: ctx.load_texture(
                    format!("full-atlas-{page}"),
                    egui::ColorImage::filled([ATLAS, ATLAS], Color32::TRANSPARENT),
                    TextureOptions::NEAREST,
                ),
                x: ATLAS,
                y: ATLAS,
                row: 0,
            });
        }
        engine
    }

    fn atlas_glyph() -> Key {
        Key {
            text: "A".into(),
            pixels: 14,
            style: 0,
            width: 12,
            height: 22,
            baseline: 16,
        }
    }

    #[test]
    fn evicted_texture_survives_shapes_and_cache_hits_in_the_same_frame() {
        let ctx = Context::default();
        let mut engine = full_atlas(&ctx);
        let retired = engine.pages[0].texture.id();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.painter().image(
                retired,
                Rect::from_min_size(Pos2::ZERO, egui::vec2(12.0, 22.0)),
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            let tile = engine.tile(&ctx, atlas_glyph()).unwrap();
            assert_ne!(tile.texture, retired);
            assert_eq!(engine.pages.len(), MAX_PAGES);
            assert_eq!(engine.retired.len(), 1);
            engine.tile(&ctx, atlas_glyph()).unwrap();
            assert_eq!(engine.retired.len(), 1);
        });
        assert!(!output.textures_delta.free.contains(&retired));
        assert!(output
            .shapes
            .iter()
            .any(|shape| matches!(&shape.shape, Shape::Mesh(mesh) if mesh.texture_id == retired)));
    }

    #[test]
    fn cache_hit_in_the_next_frame_releases_the_evicted_texture() {
        let ctx = Context::default();
        let mut engine = full_atlas(&ctx);
        let retired = engine.pages[0].texture.id();
        let mut cached = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {
            cached = Some(engine.tile(&ctx, atlas_glyph()).unwrap());
        });
        assert_eq!(engine.retired.len(), 1);
        let cached = cached.unwrap();
        for frame in 0..4 {
            let output = ctx.run_ui(egui::RawInput::default(), |_| {
                let tile = engine.tile(&ctx, atlas_glyph()).unwrap();
                assert_eq!(tile.texture, cached.texture);
                assert_eq!(tile.uv, cached.uv);
                assert_eq!(engine.pages.len(), MAX_PAGES);
                assert!(engine.retired.is_empty());
            });
            assert_eq!(output.textures_delta.free.contains(&retired), frame == 0);
        }
    }
    #[test]
    fn monochrome_glyph_tiles_keep_a_transparent_background() {
        let mut engine = Engine::new(&native()).unwrap();
        let rgba = engine
            .raster(&Key {
                text: "A".into(),
                pixels: 28,
                style: 0,
                width: 18,
                height: 34,
                baseline: 27,
            })
            .unwrap();
        let pixels = rgba.as_chunks::<4>().0;
        assert!(pixels.iter().filter(|p| p[3] > 0).count() > 5);
        assert!(
            pixels.iter().filter(|p| p[3] == 0).count() > pixels.len() / 2,
            "glyph tile paints an opaque cell background"
        );
    }
    #[test]
    fn ui_emoji_preserves_color_and_transparent_background() {
        let mut engine = Engine::new(&native()).unwrap();
        for text in ["😀", "👋🏽", "👩‍💻", "❤️"] {
            let rgba = engine
                .raster(&Key {
                    text: text.into(),
                    pixels: 28,
                    style: 4,
                    width: 42,
                    height: 38,
                    baseline: 0,
                })
                .unwrap();
            let pixels = rgba.as_chunks::<4>().0;
            assert!(
                pixels.iter().filter(|p| p[3] == 0).count() > 100,
                "opaque emoji rectangle: {text}"
            );
            assert!(
                pixels
                    .iter()
                    .filter(|p| p[3] > 128 && p[0].abs_diff(p[2]) > 40)
                    .count()
                    > 30,
                "missing color: {text}"
            );
        }
    }
}
