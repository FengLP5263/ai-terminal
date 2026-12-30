//! Bounded image decoding and Markdown preparation on background workers.
use crate::{
    git::FilePatch,
    project_files::{FileError, resolve},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

pub(crate) mod animation;
pub mod html;
mod markdown;
mod math;
pub mod pdf;
pub use markdown::{MarkdownHeading, MarkdownTable, prepare_markdown};
pub use math::MathPicture;

pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_SOURCE_PIXELS: u64 = 32 * 1024 * 1024;
pub const MAX_INLINE_IMAGES: usize = 16;
pub const MAX_INLINE_PIXELS: usize = 16 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,
}
#[derive(Debug)]
pub struct Playable {
    pub path: PathBuf,
    pub kind: MediaKind,
}
pub fn playable_path(path: &Path) -> Option<MediaKind> {
    match extension(path).as_str() {
        "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "aif" | "aiff" => {
            Some(MediaKind::Audio)
        }
        "mp4" | "m4v" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "mpeg" | "mpg" => {
            Some(MediaKind::Video)
        }
        _ => None,
    }
}
#[derive(Debug)]
pub struct PreviewImage {
    pub pixels: Arc<egui::ColorImage>,
    pub original: [u32; 2],
    pub format: String,
    pub(crate) animation: Option<Arc<animation::Source>>,
}
#[derive(Debug)]
pub struct Markdown {
    pub text: String,
    pub(crate) has_emoji: bool,
    pub links: Vec<String>,
    pub images: BTreeMap<String, Result<Arc<PreviewImage>, FileError>>,
    pub(crate) remote_images: BTreeMap<String, markdown::ImageSpec>,
    pub code: Vec<FilePatch>,
    pub code_sources: Vec<String>,
    pub code_marker: String,
    pub tables: Vec<MarkdownTable>,
    pub centered: Vec<String>,
    pub headings: Vec<MarkdownHeading>,
    pub math: BTreeMap<(bool, String), MathPicture>,
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
pub fn html_path(path: &Path) -> bool {
    matches!(extension(path).as_str(), "html" | "htm" | "xhtml")
}
pub fn markdown_path(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "md" | "markdown" | "mdown" | "mkd" | "mdx"
    )
}
pub fn pdf_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}
pub fn image_path(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "png"
            | "apng"
            | "jpg"
            | "jpeg"
            | "jpe"
            | "webp"
            | "gif"
            | "bmp"
            | "ico"
            | "tif"
            | "tiff"
            | "svg"
    )
}
pub fn unsupported(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "doc"
            | "docx"
            | "docm"
            | "xls"
            | "xlsx"
            | "xlsm"
            | "ppt"
            | "pptx"
            | "pptm"
            | "odt"
            | "ods"
            | "odp"
    )
}
pub fn read_image(
    root: &Path,
    path: &Path,
    inline: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<PreviewImage, FileError> {
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let full = resolve(root, path)?;
    let bytes = image_bytes(&full)?;
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let max_edge = if inline { 2048 } else { 4096 };
    let mut image = decode_image(path, &bytes, max_edge)?;
    if !inline && !cancelled() {
        image.animation = animation::Source::new(bytes);
    }
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    Ok(image)
}

/// Only explicitly pasted paths arrive here from the bounded preview worker.
pub(crate) fn read_pasted_image(path: &Path, max_edge: u32) -> Result<PreviewImage, FileError> {
    // A slow file read must not monopolize the decoder, but full-resolution
    // raster allocations still have a single decode budget across paste workers.
    let bytes = image_bytes(path)?;
    static DECODE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _permit = DECODE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    decode_image(path, &bytes, max_edge)
}

fn image_bytes(path: &Path) -> Result<Vec<u8>, FileError> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(FileError::Binary);
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(FileError::TooLarge);
    }
    let file = fs::File::open(path)?;
    let mut bytes = vec![];
    file.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(FileError::TooLarge);
    }
    Ok(bytes)
}

fn decode_image(path: &Path, bytes: &[u8], max_edge: u32) -> Result<PreviewImage, FileError> {
    if extension(path) == "svg" {
        decode_svg(bytes, max_edge, false)
    } else {
        decode_raster(bytes, max_edge)
    }
}
fn decode_raster(bytes: &[u8], max_edge: u32) -> Result<PreviewImage, FileError> {
    let format = image::guess_format(bytes).map_err(|e| FileError::Image(e.to_string()))?;
    let (width, height) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|e| FileError::Image(e.to_string()))?;
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
    {
        return Err(FileError::ImageLimit);
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(raster_limits());
    let image = reader
        .decode()
        .map_err(|e| FileError::Image(e.to_string()))?;
    Ok(PreviewImage {
        pixels: preview_pixels(image, max_edge),
        original: [width, height],
        format: format!("{format:?}").to_uppercase(),
        animation: None,
    })
}

fn raster_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits
}

fn preview_pixels(image: image::DynamicImage, max_edge: u32) -> Arc<egui::ColorImage> {
    let image = if image.width() > max_edge || image.height() > max_edge {
        image.thumbnail(max_edge, max_edge)
    } else {
        image
    };
    let rgba = image.into_rgba8();
    Arc::new(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}
pub(crate) const REMOTE_IMAGE_BYTES: usize = 2 * 1024 * 1024;

/// Badge endpoints often omit a file extension. Decode the response itself.
pub(crate) fn decode_remote_image(bytes: &[u8]) -> Result<PreviewImage, FileError> {
    if bytes.len() > REMOTE_IMAGE_BYTES {
        return Err(FileError::ImageLimit);
    }
    if image::guess_format(bytes).is_ok() {
        decode_raster(bytes, 1024)
    } else {
        decode_svg(bytes, 1024, true)
    }
}

fn decode_svg(bytes: &[u8], max_edge: u32, remote: bool) -> Result<PreviewImage, FileError> {
    if bytes.len() > 4 * 1024 * 1024
        || bytes.starts_with(&[0x1f, 0x8b])
        || bytes.iter().filter(|&&b| b == b'<').count() > 10_000
    {
        return Err(FileError::ImageLimit);
    }
    let mut options = resvg::usvg::Options {
        font_family: "JetBrains Mono".into(),
        ..Default::default()
    };
    // User SVGs cannot read files, follow nested SVGs, fetch URLs, or expand data images.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    options
        .fontdb_mut()
        .load_font_data(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").to_vec());
    #[cfg(windows)]
    if let Some(windows) = std::env::var_os("WINDIR") {
        let fonts = PathBuf::from(windows).join("Fonts");
        let names: &[&str] = if remote {
            options.fontdb_mut().set_sans_serif_family("Verdana");
            &["verdana.ttf", "verdanab.ttf", "segoeui.ttf"]
        } else {
            &["segoeui.ttf", "msyh.ttc"]
        };
        for name in names {
            if let Ok(bytes) = fs::read(fonts.join(name)) {
                options.fontdb_mut().load_font_data(bytes);
            }
        }
    }
    let tree = resvg::usvg::Tree::from_data(bytes, &options)
        .map_err(|e| FileError::Image(e.to_string()))?;
    let original = tree.size();
    // Retain the SVG's logical dimensions, with enough pixels for high-DPI text.
    let scale = (max_edge as f32 / original.width().max(original.height())).min(if remote {
        3.0
    } else {
        1.0
    });
    let width = (original.width() * scale).ceil().max(1.0) as u32;
    let height = (original.height() * scale).ceil().max(1.0) as u32;
    let mut bitmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or(FileError::ImageLimit)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut bitmap.as_mut(),
    );
    Ok(PreviewImage {
        pixels: Arc::new(egui::ColorImage::from_rgba_premultiplied(
            [width as usize, height as usize],
            bitmap.data(),
        )),
        original: [
            original.width().ceil() as u32,
            original.height().ceil() as u32,
        ],
        format: "SVG".into(),
        animation: None,
    })
}

/// URI policy is shared by Markdown images and internal file links. No file/network I/O here.
pub fn local_target(document: &Path, uri: &str) -> Result<PathBuf, FileError> {
    if uri.starts_with(['/', '\\']) || uri.contains(':') || uri.contains('\0') {
        return Err(FileError::OutsideProject);
    }
    let uri = uri.split(['#', '?']).next().unwrap_or("");
    let decoded = decode_component(uri)?.replace('\\', "/");
    if decoded.contains(['\0', ':']) {
        return Err(FileError::OutsideProject);
    }
    let mut result = document.parent().unwrap_or(Path::new("")).to_path_buf();
    for part in Path::new(&decoded).components() {
        match part {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            Component::ParentDir if result.pop() => {}
            _ => return Err(FileError::OutsideProject),
        }
    }
    if result.as_os_str().is_empty() {
        return Err(FileError::OutsideProject);
    }
    Ok(result)
}
pub(crate) fn decode_component(uri: &str) -> Result<String, FileError> {
    let bytes = uri.as_bytes();
    let mut decoded = vec![];
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3).ok_or(FileError::OutsideProject)?;
            let text = std::str::from_utf8(hex).map_err(|_| FileError::OutsideProject)?;
            decoded.push(u8::from_str_radix(text, 16).map_err(|_| FileError::OutsideProject)?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| FileError::OutsideProject)
}

pub fn external_link(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:"))
        && !uri.chars().any(char::is_control)
}
