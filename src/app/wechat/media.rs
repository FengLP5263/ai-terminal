//! Image handling shared by the two private-message transports.
//! Never fetch reply URLs or scan a directory looking for new images.
use super::{Error, Guard, Result};
use image::ImageEncoder;
use pulldown_cmark::{Event, Parser, Tag};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};

pub(super) const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 4;
const EDGE: u32 = 2048;

pub(super) struct Reply {
    pub text: String,
    pub images: Vec<Vec<u8>>,
}

impl From<String> for Reply {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
        }
    }
}

pub(super) fn incoming(data: &[u8]) -> Result<tempfile::NamedTempFile> {
    // Decode and re-encode before exposing a local file to any agent.
    if data.is_empty() || data.len() > MAX_IMAGE {
        return Err(Error::Media);
    }
    let format = image::guess_format(data).map_err(|_| Error::Media)?;
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
    ) {
        return Err(Error::Media);
    }
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(data), format)
        .into_dimensions()
        .map_err(|_| Error::Media)?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 24_000_000 {
        return Err(Error::Media);
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| Error::Media)?;
    let rgba = if w > EDGE || h > EDGE {
        img.thumbnail(EDGE, EDGE)
    } else {
        img
    }
    .into_rgba8();
    let png = encode(rgba.as_raw(), rgba.width(), rgba.height())?;
    let mut f = tempfile::Builder::new()
        .prefix("ai-terminal-")
        .suffix(".png")
        .tempfile()
        .map_err(|_| Error::Media)?;
    f.write_all(&png).map_err(|_| Error::Media)?;
    f.flush().map_err(|_| Error::Media)?;
    Ok(f)
}

fn encode(pixels: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(pixels, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|_| Error::Media)?;
    if png.len() > MAX_IMAGE {
        return Err(Error::Media);
    }
    Ok(png)
}

fn path_for(root: &Path, reference: &str) -> Option<PathBuf> {
    let reference = reference.strip_prefix("sandbox:").unwrap_or(reference);
    let decoded = url::form_urlencoded::parse(
        format!("img={}", reference.replace('+', "%2B").replace('&', "%26")).as_bytes(),
    )
    .next()?
    .1
    .to_string();
    if decoded.contains('\u{fffd}') || decoded.chars().any(char::is_control) {
        return None;
    }
    let path = Path::new(&decoded);
    let path = if path.is_absolute() {
        path.strip_prefix(root).ok()?
    } else {
        path
    };
    let mut clean = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(name)
                if !name.to_str()?.contains(':') && !name.to_str()?.starts_with('.') =>
            {
                clean.push(name)
            }
            _ => return None,
        }
    }
    matches!(
        clean.extension()?.to_str()?.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif"
    )
    .then_some(clean)
}

fn render(root: &Path, rel: &Path, guard: &Guard) -> Result<Vec<u8>> {
    let img = ai_terminal::project_media::read_image(root, rel, true, &|| guard.check().is_err())
        .map_err(|_| Error::Media)?;
    let rgba: Vec<_> = img
        .pixels
        .pixels
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    encode(&rgba, img.pixels.width() as u32, img.pixels.height() as u32)
}

impl Reply {
    pub fn collect(
        text: String,
        root: &Path,
        generated: Vec<PathBuf>,
        codex_root: Option<&Path>,
        guard: &Guard,
    ) -> Result<Self> {
        guard.check()?;
        let mut loaded = Vec::new();
        let mut seen = Vec::new();
        let mut missed = false;
        let refs = Parser::new(&text).filter_map(|e| match e {
            Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.to_string()),
            _ => None,
        });
        for path in generated
            .into_iter()
            .chain(refs.map(PathBuf::from))
            .take(16)
        {
            guard.check()?;
            let Some(s) = path.to_str() else { continue };
            let base = codex_root.filter(|r| path.starts_with(r)).unwrap_or(root);
            let Some(rel) = path_for(base, s) else {
                missed = true;
                continue;
            };
            let full = base.join(&rel);
            if seen.contains(&full) {
                continue;
            }
            if seen.len() == MAX_FILES {
                missed = true;
                break;
            }
            let image = render(base, &rel, guard);
            seen.push(full);
            match image {
                Ok(img) => loaded.push(img),
                Err(_) => missed = true,
            }
        }
        let mut reply = Self {
            text,
            images: loaded,
        };
        if missed {
            reply.text.push_str("\n部分图片无法发送，请在电脑上查看。")
        }
        guard.check()?;
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_reply_images_only_and_incoming_file_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let png = encode(&[200, 0, 12, 255], 1, 1).unwrap();
        std::fs::write(root.join("图 +.png"), &png).unwrap();
        let temp = incoming(&png).unwrap();
        let path = temp.path().to_path_buf();
        assert_eq!(image::image_dimensions(&path).unwrap(), (1, 1));
        drop(temp);
        assert!(!path.exists());
        let text = "![图](图%20+.png) ![再发](图%20+.png)".to_string();
        let reply = Reply::collect(text.clone(), root, vec![], None, &Guard::default()).unwrap();
        assert_eq!(reply.images.len(), 1);
        assert_eq!(reply.text, text);
        assert!(incoming(b"not an image").is_err());
        assert!(incoming(&vec![0; MAX_IMAGE + 1]).is_err());
        let revoked = Guard::default();
        revoked.0.store(true, std::sync::atomic::Ordering::Release);
        assert!(Reply::collect(text, root, vec![], None, &revoked).is_err());
    }
    #[test]
    fn never_upload_plain_links_or_external_files() {
        let tmp = tempfile::tempdir().unwrap();
        for reference in [
            "../pic.png",
            "C:/elsewhere/pic.png",
            "https://example.com/file.png",
            "//server/share/a.png",
            "a.png:secret.png",
            "%2e%2e/image.png",
            ".git/pic.png",
            "script.svg",
            "file:///secret.png",
        ] {
            assert!(path_for(tmp.path(), reference).is_none(), "{reference}");
        }
        let text = "[文件](plot.png)".to_owned();
        let reply =
            Reply::collect(text.clone(), tmp.path(), vec![], None, &Guard::default()).unwrap();
        assert!(reply.images.is_empty());
        assert_eq!(reply.text, text);
    }
}
