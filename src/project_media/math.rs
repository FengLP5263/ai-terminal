//! Bounded, offline LaTeX typesetting on the document worker.
//! RaTeX supplies TeX layout; the existing native SVG rasterizer uses only
//! embedded KaTeX fonts (plus a known local CJK font when needed).
use egui::{ColorImage, Vec2};
use ratex_layout::LayoutOptions;
use ratex_types::{color::Color, math_style::MathStyle};
use std::sync::{Arc, OnceLock};

pub const MAX_FORMULAS: usize = 64;
pub const MAX_FORMULA_BYTES: usize = 2048;
pub const MAX_FORMULA_SOURCE_BYTES: usize = 24 * 1024;
pub const MAX_MATH_PIXELS: usize = 4 * 1024 * 1024;
const MAX_FORMULA_PIXELS: usize = 1024 * 1024;
const RASTER_EM: f64 = 48.0;
const PADDING: f64 = 2.0;

#[derive(Debug)]
pub struct MathPicture {
    pub uri: String,
    pub pixels: Arc<ColorImage>,
    /// Image dimensions in body-font em units, independent of raster resolution.
    pub em_size: Vec2,
}

// Exact filenames from the locked ratex-katex-fonts crate; the package verifier
// checks every embedded source byte against assets/math-fonts/SOURCE.json.
const FONTS: &[&str] = &[
    "KaTeX_AMS-Regular.ttf",
    "KaTeX_Caligraphic-Bold.ttf",
    "KaTeX_Caligraphic-Regular.ttf",
    "KaTeX_Fraktur-Bold.ttf",
    "KaTeX_Fraktur-Regular.ttf",
    "KaTeX_Main-Bold.ttf",
    "KaTeX_Main-BoldItalic.ttf",
    "KaTeX_Main-Italic.ttf",
    "KaTeX_Main-Regular.ttf",
    "KaTeX_Math-BoldItalic.ttf",
    "KaTeX_Math-Italic.ttf",
    "KaTeX_SansSerif-Bold.ttf",
    "KaTeX_SansSerif-Italic.ttf",
    "KaTeX_SansSerif-Regular.ttf",
    "KaTeX_Script-Regular.ttf",
    "KaTeX_Size1-Regular.ttf",
    "KaTeX_Size2-Regular.ttf",
    "KaTeX_Size3-Regular.ttf",
    "KaTeX_Size4-Regular.ttf",
    "KaTeX_Typewriter-Regular.ttf",
];

fn fonts(tex: &str) -> Arc<resvg::usvg::fontdb::Database> {
    use resvg::usvg::fontdb::Database;
    static BASE: OnceLock<Arc<Database>> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let mut db = Database::new();
        for name in FONTS {
            if let Some(bytes) = ratex_katex_fonts::ttf_bytes(name) {
                db.load_font_data(bytes.into_owned());
            }
        }
        db.set_serif_family("KaTeX_Main");
        db.set_sans_serif_family("KaTeX_SansSerif");
        Arc::new(db)
    });
    #[cfg(windows)]
    if tex
        .chars()
        .any(|c| matches!(c as u32, 0x2e80..=0x9fff | 0xf900..=0xfaff))
    {
        // No font-directory scan or installation. This fallback is lazy.
        static CJK: OnceLock<Arc<Database>> = OnceLock::new();
        return CJK
            .get_or_init(|| {
                let mut db = base.as_ref().clone();
                if let Some(windows) = std::env::var_os("WINDIR")
                    && let Ok(bytes) =
                        std::fs::read(std::path::PathBuf::from(windows).join("Fonts/msyh.ttc"))
                {
                    db.load_font_data(bytes);
                    db.set_sans_serif_family("Microsoft YaHei");
                }
                Arc::new(db)
            })
            .clone();
    }
    base.clone()
}

pub(super) fn render(
    tex: &str,
    inline: bool,
    uri: String,
    pixel_budget: usize,
) -> Option<MathPicture> {
    if tex.trim().is_empty() || tex.len() > MAX_FORMULA_BYTES || pixel_budget == 0 {
        return None;
    }
    // A document preview never imports TeX files, accepts external resources
    // or expands document-defined macros. Unsupported input stays visible as TeX.
    if [
        r"\def",
        r"\gdef",
        r"\edef",
        r"\xdef",
        r"\let",
        r"\newcommand",
        r"\renewcommand",
        r"\providecommand",
        r"\input",
        r"\include",
        r"\write",
        r"\catcode",
        r"\html",
        r"\href",
    ]
    .iter()
    .any(|command| tex.contains(command))
    {
        return None;
    }
    let nodes = ratex_parser::parse(tex).ok()?;
    let options = LayoutOptions::default()
        .with_style(if inline {
            MathStyle::Text
        } else {
            MathStyle::Display
        })
        .with_color(Color::WHITE);
    let layout = ratex_layout::layout(&nodes, &options);
    ratex_layout::validate_layout(&layout).ok()?;
    if !layout.width.is_finite()
        || !layout.height.is_finite()
        || !layout.depth.is_finite()
        || layout.width <= 0.0
        || layout.width > 160.0
        || layout.height.abs() > 48.0
        || layout.depth.abs() > 48.0
        || layout.height + layout.depth <= 0.0
        || layout.height + layout.depth > 48.0
    {
        return None;
    }
    let display = ratex_layout::to_display_list(&layout);
    if display.items.len() > 2048 {
        return None;
    }
    let svg = ratex_svg::render_to_svg_with_color_syntax(
        &display,
        &ratex_svg::SvgOptions {
            font_size: RASTER_EM,
            padding: PADDING,
            ..Default::default()
        },
        ratex_svg::SvgColorSyntax::Rgb,
    );
    if svg.len() > 1024 * 1024 {
        return None;
    }
    let mut options = resvg::usvg::Options {
        font_family: "KaTeX_Main".into(),
        fontdb: fonts(tex),
        ..Default::default()
    };
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = resvg::usvg::Tree::from_str(&svg, &options).ok()?;
    let size = tree.size();
    let max_pixels = pixel_budget.min(MAX_FORMULA_PIXELS) as f32;
    let scale = (2048.0 / size.width().max(size.height()))
        .min((max_pixels / (size.width() * size.height())).sqrt())
        .min(1.0);
    if !scale.is_finite() || scale < 0.25 {
        return None;
    }
    let width = (size.width() * scale).floor().max(1.0) as u32;
    let height = (size.height() * scale).floor().max(1.0) as u32;
    if width as usize * height as usize > pixel_budget.min(MAX_FORMULA_PIXELS) {
        return None;
    }
    let mut bitmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            width as f32 / size.width(),
            height as f32 / size.height(),
        ),
        &mut bitmap.as_mut(),
    );
    if !bitmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != 0)
    {
        return None;
    }
    Some(MathPicture {
        uri,
        pixels: Arc::new(ColorImage::from_rgba_premultiplied(
            [width as usize, height as usize],
            bitmap.data(),
        )),
        em_size: Vec2::new(
            size.width() / RASTER_EM as f32,
            size.height() / RASTER_EM as f32,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_math_uses_embedded_faces_and_renders_real_layouts() {
        assert!(
            fonts("")
                .faces()
                .any(|face| face.families.iter().any(|(name, _)| name == "KaTeX_Main"))
        );
        let inline = render("E = mc^2", true, "inline".into(), MAX_MATH_PIXELS).unwrap();
        let display = render(
            r"\sum_{k=1}^{n} k = \frac{n(n+1)}{2}",
            false,
            "display".into(),
            MAX_MATH_PIXELS,
        )
        .unwrap();
        assert!(display.em_size.y > inline.em_size.y * 1.5);
        assert!(display.pixels.pixels.iter().any(|p| p.a() > 100));
        assert!(
            render(
                r"\sqrt{\alpha^2+\beta^2}",
                true,
                "root".into(),
                MAX_MATH_PIXELS
            )
            .is_some()
        );
        assert!(render(r"\frac{1}{", true, "bad".into(), MAX_MATH_PIXELS).is_none());
        assert!(render(r"\input{private}", true, "bad".into(), MAX_MATH_PIXELS).is_none());
        assert!(
            render(
                &"x".repeat(MAX_FORMULA_BYTES + 1),
                true,
                "large".into(),
                MAX_MATH_PIXELS
            )
            .is_none()
        );
    }
}
