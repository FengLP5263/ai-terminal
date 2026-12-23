//! Attachment handling shared by all private-message transports.
//! Never fetch reply URLs or scan a directory looking for new images.
use super::{Error, Guard, Result};
use image::ImageEncoder;
use pulldown_cmark::{Event, Parser, Tag};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};

pub(super) const MAX_IMAGE: usize = 8 * 1024 * 1024;
pub(super) const MAX_FILES: usize = 4;
const EDGE: u32 = 2048;

pub(super) const MAX_ATTACHMENT: usize = 20 * 1024 * 1024;
pub(super) const MAX_TOTAL: usize = 32 * 1024 * 1024;

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Kind {
    Image,
    File,
    Voice,
    Video,
}
impl Kind {
    pub fn limit(self) -> usize {
        if self == Self::Image {
            MAX_IMAGE
        } else {
            MAX_ATTACHMENT
        }
    }
}

pub(super) struct Attachment {
    pub kind: Kind,
    pub name: String,
    pub data: Vec<u8>,
}
fn extension(name: &str) -> Option<String> {
    Path::new(name)
        .extension()?
        .to_str()
        .map(str::to_ascii_lowercase)
}
fn safe_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !stem.is_empty()
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
        )
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
        && name.len() <= 180
        && name.trim() == name
        && !name.ends_with('.')
        && !name.contains(['/', '\\', ':', '"', '*', '?', '|', '<', '>'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

impl Attachment {
    pub fn stage(&self) -> Result<tempfile::NamedTempFile> {
        if self.kind == Kind::Image {
            return incoming(&self.data);
        }
        if self.data.is_empty() || self.data.len() > MAX_ATTACHMENT {
            return Err(Error::Attachment);
        }
        // Never pass sender-controlled filenames or command syntax to a shell.
        let ext = extension(&self.name)
            .filter(|ext| allowed(ext))
            .unwrap_or_else(|| "bin".into());
        let mut f = tempfile::Builder::new()
            .prefix("ai-terminal-")
            .suffix(&format!(".{ext}"))
            .tempfile()
            .map_err(|_| Error::Attachment)?;
        f.write_all(&self.data)
            .and_then(|_| f.flush())
            .map_err(|_| Error::Attachment)?;
        Ok(f)
    }
    pub fn image(data: Vec<u8>) -> Self {
        Self {
            kind: Kind::Image,
            name: "reply.png".into(),
            data,
        }
    }
    pub fn opus(&self) -> bool {
        self.kind == Kind::Voice
            && self.data.starts_with(b"OggS")
            && self.data.get(28..36) == Some(b"OpusHead")
    }
}

fn allowed(ext: &str) -> bool {
    matches!(
        ext,
        "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "txt"
            | "md"
            | "csv"
            | "tsv"
            | "json"
            | "xml"
            | "log"
            | "zip"
            | "7z"
            | "rar"
            | "tar"
            | "gz"
            | "odt"
            | "ods"
            | "odp"
            | "rtf"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "mp4"
            | "mov"
            | "mkv"
            | "webm"
            | "avi"
            | "m4v"
            | "ogg"
            | "opus"
            | "silk"
            | "wav"
            | "mp3"
            | "aac"
            | "amr"
            | "m4a"
            | "flac"
            | "pcm"
            | "speex"
            | "rs"
            | "py"
            | "js"
            | "ts"
            | "java"
            | "go"
            | "css"
            | "html"
            | "htm"
            | "yaml"
            | "yml"
            | "toml"
    )
}
pub(super) fn image_name(name: &str) -> bool {
    matches!(
        extension(name).as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif")
    )
}
pub(super) fn marker(input: &str) -> Option<String> {
    if input.len() > 2048 || input.is_empty() || Path::new(input).is_absolute() {
        return None;
    }
    let normalized = input.replace('\\', "/");
    if !normalized.split('/').all(safe_name) || !allowed(&extension(&normalized)?) {
        return None;
    }
    let mut encoded = String::new();
    for c in normalized.chars() {
        match c {
            '%' | '(' | ')' | ' ' | ']' | '[' | '#' | '&' | '\u{0060}' => {
                encoded.push_str(&format!("%{:02X}", c as u32))
            }
            _ => encoded.push(c),
        }
    }
    Some(format!("[附件]({encoded})"))
}
fn read_attachment(root: &Path, rel: &Path, remaining: usize) -> Result<Attachment> {
    use std::io::Read;
    let name = rel
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| safe_name(s))
        .ok_or(Error::Attachment)?;
    let ext = extension(name)
        .filter(|e| allowed(e))
        .ok_or(Error::Attachment)?;
    let resolved = ai_terminal::project_files::resolve(root, rel).map_err(|_| Error::Attachment)?;
    let file = std::fs::File::open(resolved).map_err(|_| Error::Attachment)?;
    let meta = file.metadata().map_err(|_| Error::Attachment)?;
    let limit = remaining.min(MAX_ATTACHMENT);
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(Error::Attachment);
    }
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| Error::Attachment)?;
    if data.len() as u64 != meta.len() {
        return Err(Error::Attachment);
    }
    let kind = match ext.as_str() {
        "ogg" | "opus" | "silk" | "mp3" | "wav" | "aac" | "amr" | "m4a" | "flac" | "pcm"
        | "speex" => Kind::Voice,
        "mp4" | "mov" | "webm" | "mkv" | "avi" | "m4v" => Kind::Video,
        _ => Kind::File,
    };
    Ok(Attachment {
        kind,
        name: name.to_owned(),
        data,
    })
}

pub(super) struct Reply {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl From<String> for Reply {
    fn from(text: String) -> Self {
        Self {
            text,
            attachments: Vec::new(),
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

fn local_path(root: &Path, reference: &str) -> Option<PathBuf> {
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
    // Codex may render the same local Windows link as /C:/..., file:///C:/...
    // or C:/... . Never interpret an authority or a network share as local.
    let decoded = decoded
        .strip_prefix("file:///")
        .or_else(|| decoded.strip_prefix('/'))
        .filter(|s| matches!(s.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', b'/', ..]))
        .unwrap_or(&decoded);
    let path = Path::new(decoded);
    let path = if path.is_absolute() {
        path.strip_prefix(root).ok()?
    } else {
        path
    };
    let mut clean = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::Normal(name) if safe_name(name.to_str()?) => clean.push(name),
            _ => return None,
        }
    }
    Some(clean)
}
fn path_for(root: &Path, reference: &str) -> Option<PathBuf> {
    let clean = local_path(root, reference)?;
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

// An agent often labels an inline deliverable with its actual filename or
// a download action. Keep incidental source/config links text-only.
fn delivery_link(root: &Path, url: &str, label: &str, standalone: bool) -> Option<bool> {
    if label == "附件" || label.eq_ignore_ascii_case("attachment") {
        return Some(false);
    }
    let rel = local_path(root, url)?;
    let name = rel.file_name()?.to_str()?;
    let ext = extension(name)?;
    let image = image_name(name);
    if !allowed(&ext)
        || matches!(
            ext.as_str(),
            "rs" | "py"
                | "js"
                | "ts"
                | "java"
                | "go"
                | "css"
                | "yaml"
                | "yml"
                | "toml"
                | "json"
                | "xml"
                | "log"
        )
    {
        return None;
    }
    let file_icon = label.trim_start().starts_with(['📄', '📎', '📥']);
    let label = label
        .trim_start_matches(['📄', '📎', '🖼', '\u{fe0f}', '📥', ' '])
        .trim();
    let action = label.starts_with("下载")
        || label.starts_with("点击下载")
        || label.to_ascii_lowercase().starts_with("download")
        || (image
            && matches!(
                label,
                "原图" | "查看原图" | "点击查看原图" | "查看图片" | "查看大图" | "点击查看大图"
            ));
    // HTML can be either a deliverable or a source reference. Only infer
    // delivery for a dedicated file line, a file icon or a download action.
    if matches!(ext.as_str(), "html" | "htm") && !standalone && !file_icon && !action {
        return None;
    }
    (action || label.eq_ignore_ascii_case(name)).then_some(image)
}

// Include the optional icon outside a Markdown link in a standalone file row.
fn file_line(text: &str, span: &std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
    let before = text[..span.start].trim_end_matches([' ', '\t', '📄', '📎', '📥', '\u{fe0f}']);
    let after = text[span.end..].trim_start_matches([' ', '\t', '\r']);
    if (!before.is_empty() && !before.ends_with('\n'))
        || (!after.is_empty() && !after.starts_with('\n'))
    {
        return None;
    }
    Some(before.len()..text.len() - after.strip_prefix('\n').unwrap_or(after).len())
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
        let mut events = Parser::new(&text).into_offset_iter().peekable();
        let mut caption = String::new();
        let mut copied = 0;
        let refs = std::iter::from_fn(|| {
            loop {
                let (event, span) = events.next()?;
                // A Markdown image's alt text may itself contain links.
                if span.start < copied {
                    continue;
                }
                let (url, image) = match event {
                    Event::Start(Tag::Image { dest_url, .. }) => (dest_url, true),
                    Event::Start(Tag::Link {
                        dest_url,
                        link_type,
                        ..
                    }) => {
                        let Some((Event::Text(label) | Event::Code(label), _)) =
                            events.next_if(|(e, _)| matches!(e, Event::Text(_) | Event::Code(_)))
                        else {
                            continue;
                        };
                        if !matches!(
                            events.peek(),
                            Some((Event::End(pulldown_cmark::TagEnd::Link), _))
                        ) {
                            continue;
                        }
                        let explicit =
                            label.as_ref() == "附件" || label.eq_ignore_ascii_case("attachment");
                        if !explicit && link_type != pulldown_cmark::LinkType::Inline {
                            continue;
                        }
                        let Some(image) = delivery_link(
                            root,
                            &dest_url,
                            &label,
                            file_line(&text, &span).is_some(),
                        ) else {
                            continue;
                        };
                        (dest_url, image)
                    }
                    _ => continue,
                };
                // Only change the IM copy. The original terminal keeps its
                // clickable link. Never expose a local destination in its caption.
                if let Some(rel) = local_path(root, &url)
                    && let Some(name) = rel.file_name().and_then(|n| n.to_str())
                {
                    if let Some(line) = file_line(&text, &span) {
                        caption.push_str(&text[copied..line.start]);
                        copied = line.end;
                    } else {
                        caption.push_str(&text[copied..span.start]);
                        caption.push_str(name);
                        copied = span.end;
                    }
                }
                return Some((PathBuf::from(url.as_ref()), image));
            }
        });
        let mut remaining = MAX_TOTAL;
        for (path, is_image) in generated
            .into_iter()
            .map(|p| (p, true))
            .chain(refs)
            .take(16)
        {
            guard.check()?;
            let Some(s) = path.to_str() else { continue };
            let base = codex_root
                .filter(|r| is_image && path.starts_with(r))
                .unwrap_or(root);
            let Some(rel) = (if is_image {
                path_for(base, s)
            } else {
                local_path(root, s)
            }) else {
                missed = true;
                continue;
            };
            let full = base.join(&rel);
            if seen.contains(&full) {
                continue;
            }
            if seen.len() >= MAX_FILES {
                missed = true;
                break;
            }
            seen.push(full);
            let attachment = if is_image {
                render(base, &rel, guard).map(Attachment::image)
            } else {
                read_attachment(root, &rel, remaining)
            };
            match attachment {
                Ok(a) if a.data.len() <= remaining => {
                    remaining -= a.data.len();
                    loaded.push(a)
                }
                _ => missed = true,
            }
        }
        let text = if copied == 0 {
            text
        } else {
            caption.push_str(&text[copied..]);
            caption.trim_matches(['\r', '\n']).to_owned()
        };
        let mut reply = Self {
            text,
            attachments: loaded,
        };
        if missed {
            if !reply.text.is_empty() {
                reply.text.push('\n');
            }
            reply.text.push_str("部分附件无法发送，请在电脑上查看。")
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
        assert_eq!(reply.attachments.len(), 1);
        assert_eq!(reply.text, "图 +.png 图 +.png");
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
        assert!(reply.attachments.is_empty());
        assert_eq!(reply.text, text);
    }

    #[test]
    fn attachment_marker_roundtrips_and_only_explicit_files_are_sent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("reports")).unwrap();
        let rel = "reports/中文 表#(1)+%.pdf";
        std::fs::write(root.join(rel), b"pdf").unwrap();
        std::fs::write(root.join("x.rs"), b"private").unwrap();
        let mark = marker(rel).unwrap();
        let text = format!(
            "{mark} {mark} [源码](x.rs) `[附件](x.rs)` [附件](../x.rs) [attachment](http://host/x.rs)"
        );
        let r = Reply::collect(text, root, vec![], None, &Guard::default()).unwrap();
        assert_eq!(r.attachments.len(), 1);
        assert_eq!(&r.attachments[0].data, b"pdf");
        assert_eq!(r.attachments[0].kind, Kind::File);
        assert!(r.text.contains("部分附件"));
        for bad in [
            ".env",
            "a/.git/config.txt",
            "../x.pdf",
            "NUL.txt",
            "dir/a.exe",
            "C:\\test.txt",
            "a:b.txt",
            "../.ssh/id_rsa",
            "a\nb.pdf",
            "a%/../x.pdf",
        ] {
            assert!(marker(bad).is_none(), "{bad}");
        }
        assert!(read_attachment(root, Path::new(rel), 2).is_err());
        let text = (0..5)
            .map(|i| {
                let s = format!("doc{i}.txt");
                std::fs::write(root.join(&s), b"test").unwrap();
                format!("[attachment]({s}) ")
            })
            .collect();
        let r = Reply::collect(text, root, vec![], None, &Guard::default()).unwrap();
        assert_eq!(r.attachments.len(), 4);
        assert!(r.text.contains("部分附件"));
    }
    #[test]
    fn html_deliveries_do_not_include_source_references_or_repeat_markers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("index.html"), b"source").unwrap();
        std::fs::write(root.join("第九秒.html"), b"story").unwrap();
        let collect = |text: &str| {
            Reply::collect(text.into(), root, vec![], None, &Guard::default()).unwrap()
        };
        let source = "参考 [index.html](index.html) 的源码。\n[查看源码](index.html)\n`[下载](index.html)`\n[下载](https://example.org/index.html)\n[下载](../index.html)";
        let r = collect(source);
        assert!(r.attachments.is_empty());
        assert_eq!(r.text, source);
        let r = collect("📄 [`第九秒.html`](第九秒.html)\r\n\r\n[附件](第九秒.html)");
        assert_eq!(r.attachments.len(), 1);
        assert_eq!(r.attachments[0].data, b"story");
        assert!(r.text.is_empty());
        let r = collect("请查收 [📎 第九秒.html](第九秒.html)。");
        assert_eq!(r.text, "请查收 第九秒.html。");
        assert_eq!(r.attachments.len(), 1);
        let r = collect("[下载](missing.html)");
        assert!(r.attachments.is_empty());
        assert!(r.text.contains("部分附件"));
        assert!(!r.text.contains("missing.html"));
        let r = collect("![图 [附件](index.html)](missing.png)\n正文");
        assert!(r.attachments.is_empty());
        assert!(r.text.starts_with("正文"));
    }

    #[test]
    fn incoming_staging_discards_untrusted_names_and_cleans_up() {
        for (name, ext) in [
            ("../attack.cmd", "bin"),
            ("$(unsafe).docx", "docx"),
            ("test.silk", "silk"),
        ] {
            let a = Attachment {
                kind: Kind::File,
                name: name.into(),
                data: b"content".to_vec(),
            };
            let f = a.stage().unwrap();
            let path = f.path().to_owned();
            assert_eq!(path.extension().unwrap(), ext);
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("ai-terminal-")
            );
            assert_eq!(std::fs::read(&path).unwrap(), a.data);
            drop(f);
            assert!(!path.exists());
        }
    }
}
