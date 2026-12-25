//! Attachment handling shared by all private-message transports.
//! Never fetch reply URLs or scan a directory looking for new images.
use super::{Error, Result};
use ai_terminal::control::{ApiError, ApiResult};
use image::ImageEncoder;
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};

const EDGE: u32 = 2048;

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) enum Kind {
    Image,
    File,
    Voice,
    Video,
}
/// Large files stay on disk. Each reader starts at offset zero, including
/// checksum passes and a channel's retry as a regular document.
#[derive(Clone)]
pub(super) struct Payload {
    file: std::sync::Arc<std::fs::File>,
    len: u64,
    prefix: [u8; 16],
}

impl Payload {
    pub fn new(mut file: std::fs::File) -> Result<Self> {
        use std::io::{Read, Seek};
        let len = file.metadata().map_err(|_| Error::Attachment)?.len();
        let mut prefix = [0; 16];
        file.rewind().map_err(|_| Error::Attachment)?;
        file.read_exact(&mut prefix[..len.min(16) as usize])
            .map_err(|_| Error::Attachment)?;
        Ok(Self {
            file: file.into(),
            len,
            prefix,
        })
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn prefix(&self) -> &[u8] {
        &self.prefix[..self.len.min(16) as usize]
    }
    fn reader(&self) -> FileReader<'_> {
        FileReader {
            data: self,
            offset: 0,
        }
    }
    pub fn chunks(
        &self,
        guard: &super::Guard,
        size: usize,
        mut consume: impl FnMut(&[u8], bool) -> Result<()>,
    ) -> Result<()> {
        use std::io::Read;
        assert!(size > 0);
        let mut reader = self.reader();
        let mut buf = vec![0; self.len.min(size as u64) as usize];
        while reader.offset < self.len {
            guard.check()?;
            let count = (self.len - reader.offset).min(size as u64) as usize;
            reader
                .read_exact(&mut buf[..count])
                .map_err(|_| Error::Attachment)?;
            consume(&buf[..count], reader.offset == self.len)?;
        }
        guard.check()
    }
    #[cfg(test)]
    pub fn bytes(&self) -> Vec<u8> {
        use std::io::Read;
        let mut data = Vec::new();
        self.reader().read_to_end(&mut data).unwrap();
        data
    }
}
#[cfg(test)]
impl From<Vec<u8>> for Payload {
    fn from(value: Vec<u8>) -> Self {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&value).unwrap();
        Self::new(file).unwrap()
    }
}

struct FileReader<'a> {
    data: &'a Payload,
    offset: u64,
}
impl std::io::Read for FileReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::os::windows::fs::FileExt;
        let count = (self.data.len.saturating_sub(self.offset)).min(buf.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        let n = self.data.file.seek_read(&mut buf[..count], self.offset)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.offset += n as u64;
        Ok(n)
    }
}
impl std::io::Seek for FileReader<'_> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom::*;
        self.offset = match pos {
            Start(offset) => Some(offset),
            Current(delta) => self.offset.checked_add_signed(delta),
            End(delta) => self.data.len.checked_add_signed(delta),
        }
        .ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.offset)
    }
}

#[derive(Clone)]
pub(super) struct Attachment {
    pub kind: Kind,
    pub name: String,
    pub data: Payload,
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
    pub fn stage(&self, guard: &super::Guard) -> Result<tempfile::NamedTempFile> {
        guard.check()?;
        if self.kind == Kind::Image {
            return incoming(&self.data);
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
        self.data.chunks(guard, 256 * 1024, |part, _| {
            f.write_all(part).map_err(|_| Error::Attachment)
        })?;
        f.flush().map_err(|_| Error::Attachment)?;
        Ok(f)
    }
    #[cfg(test)]
    pub fn image(data: Vec<u8>) -> Self {
        Self {
            kind: Kind::Image,
            name: "reply.png".into(),
            data: data.into(),
        }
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
    if input.len() > 2048 || input.is_empty() {
        return None;
    }
    let normalized = input.replace('\\', "/");
    let path = Path::new(&normalized);
    let parts = if path.is_absolute() {
        disk_root(path)?;
        normalized.get(3..)?
    } else {
        &normalized
    };
    if !parts.split('/').all(safe_name) || !allowed(&extension(&normalized)?) {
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
// Only a structured request from the active Agent can open a local file.
pub(super) fn outgoing(root: &Path, path: &str, as_file: bool) -> ApiResult<Attachment> {
    use std::os::windows::fs::OpenOptionsExt;
    let invalid = || {
        ApiError::new(
            "invalid_attachment",
            "Expected a readable regular file on a local drive",
        )
    };
    let LocalFile { base, rel } = local_file(root, Path::new(path)).ok_or_else(invalid)?;
    #[cfg(windows)]
    if !local_drive(&base) {
        return Err(invalid());
    }
    let name = rel
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(invalid)?;
    // Sending the original as a document is always available, including images.
    let kind = match extension(name).as_deref() {
        _ if as_file => Kind::File,
        Some("mp4") => Kind::Video,
        Some("amr" | "silk") => Kind::Voice,
        _ if image_name(name) => Kind::Image,
        _ => Kind::File,
    };
    let resolved = ai_terminal::project_files::resolve(&base, &rel).map_err(|_| invalid())?;
    // Hold a single read handle. Do not allow a writer to replace the bytes
    // between a platform checksum and its upload.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
        .open(resolved)
        .map_err(|_| invalid())?;
    let meta = file.metadata().map_err(|_| invalid())?;
    if !meta.is_file() {
        return Err(invalid());
    }
    let data = Payload::new(file).map_err(|_| invalid())?;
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

pub(super) fn incoming(data: &Payload) -> Result<tempfile::NamedTempFile> {
    // Decode and re-encode before exposing a local file to any agent.
    let format = image::guess_format(data.prefix()).map_err(|_| Error::Media)?;
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
    ) {
        return Err(Error::Media);
    }
    let (w, h) = image::ImageReader::with_format(std::io::BufReader::new(data.reader()), format)
        .into_dimensions()
        .map_err(|_| Error::Media)?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 24_000_000 {
        return Err(Error::Media);
    }
    let mut reader =
        image::ImageReader::with_format(std::io::BufReader::new(data.reader()), format);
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
    Ok(png)
}

struct LocalFile {
    base: PathBuf,
    rel: PathBuf,
}

fn disk_root(path: &Path) -> Option<PathBuf> {
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let std::path::Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    if !path.is_absolute() {
        return None;
    }
    Some(PathBuf::from(format!(r"{}:\", char::from(letter))))
}

fn local_file(root: &Path, path: &Path) -> Option<LocalFile> {
    let base = if path.is_relative() || path.starts_with(root) {
        root.to_owned()
    } else {
        disk_root(path)?
    };
    let relative = if path.is_absolute() {
        path.strip_prefix(&base).ok()?
    } else {
        path
    };
    let mut rel = PathBuf::new();
    let mut components = relative.components();
    while let Some(c) = components.next() {
        match c {
            Component::CurDir => {}
            Component::Normal(name)
                if name == ".codex" && components.as_path().starts_with("generated_images") =>
            {
                rel.push(name)
            }
            Component::Normal(name) if safe_name(name.to_str()?) => rel.push(name),
            _ => return None,
        }
    }
    rel.file_name()?;
    Some(LocalFile { base, rel })
}

#[cfg(windows)]
fn local_drive(base: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Prefix;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Some(Component::Prefix(p)) = base.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = p.kind() else {
        return false;
    };
    let drive = PathBuf::from(format!(r"{}:\", char::from(letter)));
    let wide: Vec<_> = drive.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated drive root lives for the duration of the call.
    matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3 | 5 | 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_replies_and_legacy_markers_carry_no_uploads() {
        let text = format!(
            "![原图](a.png)\n[📄 报告.pdf（1 字节）](报告.pdf)\n[下载](C:/Desktop/secret.txt)\n{}\n{}",
            marker("secret.txt").unwrap(),
            marker("a.png").unwrap()
        );
        let reply = Reply::from(text.clone());
        assert_eq!(reply.text, text);
        assert!(reply.attachments.is_empty());
    }

    #[test]
    fn explicit_files_keep_raw_bytes_name_and_are_resolved_in_the_selected_directory() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::Builder::new()
            .prefix("im-external-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        std::fs::write(root.join("empty.txt"), []).unwrap();
        let file = outgoing(root, "empty.txt", false).unwrap();
        assert!(file.data.is_empty());
        assert_eq!(file.name, "empty.txt");
        std::fs::write(root.join("文 件 #1.html"), "正文").unwrap();
        assert_eq!(
            outgoing(root, "文 件 #1.html", false).unwrap().data.bytes(),
            "正文".as_bytes()
        );
        let path = other.path().join("原图.jpg");
        image::RgbImage::new(5, 7).save(&path).unwrap();
        let raw = std::fs::read(&path).unwrap();
        for as_file in [false, true] {
            let a = outgoing(root, path.to_str().unwrap(), as_file).unwrap();
            assert_eq!(a.name, "原图.jpg");
            assert_eq!(a.data.bytes(), raw);
            assert_eq!(a.kind, if as_file { Kind::File } else { Kind::Image });
        }
        let generated = other.path().join(".codex/generated_images/thread");
        std::fs::create_dir_all(&generated).unwrap();
        let saved = generated.join("原图.jpg");
        std::fs::copy(&path, &saved).unwrap();
        assert_eq!(
            outgoing(root, saved.to_str().unwrap(), false)
                .unwrap()
                .data
                .bytes(),
            raw
        );
        std::fs::write(other.path().join(".codex/auth.json"), "test").unwrap();
        assert!(
            outgoing(
                root,
                other.path().join(".codex/auth.json").to_str().unwrap(),
                true
            )
            .is_err()
        );
        for name in [
            "..",
            "../secret.txt",
            "https://example.org/image.png",
            r"\\host\share\x.txt",
            "missing.txt",
            "",
            "NUL.txt",
            "empty.txt:alternate",
        ] {
            assert!(outgoing(root, name, false).is_err(), "{name}");
        }
        let large = std::fs::File::create(root.join("large.bin")).unwrap();
        let size = 33 * 1024 * 1024 + 1;
        large.set_len(size).unwrap();
        drop(large);
        let large = outgoing(root, "large.bin", false).unwrap();
        assert_eq!(large.data.len(), size);
        let mut total = 0;
        large
            .data
            .chunks(&super::super::Guard::default(), 64 * 1024, |chunk, _| {
                assert!(chunk.len() <= 64 * 1024);
                total += chunk.len() as u64;
                Ok(())
            })
            .unwrap();
        assert_eq!(total, size);
        let guard = super::super::Guard::default();
        assert!(
            large
                .data
                .chunks(&guard, 64 * 1024, |_, _| {
                    guard.cancel();
                    Ok(())
                })
                .is_err()
        );
    }

    #[test]
    fn large_input_files_and_images_are_staged_without_byte_quotas() {
        use super::super::Guard;
        use std::io::{Read, Seek, SeekFrom};
        let mut file = tempfile::tempfile().unwrap();
        let end = 21 * 1024 * 1024;
        file.seek(SeekFrom::Start(end)).unwrap();
        file.write_all(b"tail").unwrap();
        let a = Attachment {
            kind: Kind::File,
            name: "report.pdf".into(),
            data: Payload::new(file).unwrap(),
        };
        let guard = Guard::default();
        let mut staged = a.stage(&guard).unwrap();
        assert_eq!(staged.as_file().metadata().unwrap().len(), end + 4);
        staged.seek(SeekFrom::Start(end)).unwrap();
        let mut marker = [0; 4];
        staged.read_exact(&mut marker).unwrap();
        assert_eq!(&marker, b"tail");
        guard.cancel();
        assert!(matches!(a.stage(&guard), Err(Error::Stopped)));

        // A real high-entropy PNG over 8 MiB, well inside decoder pixel limits.
        let mut pixels = vec![0; 1500 * 1500 * 4];
        let mut value = 73u32;
        for block in pixels.as_chunks_mut::<4>().0 {
            value ^= value << 13;
            value ^= value >> 17;
            value ^= value << 5;
            *block = value.to_le_bytes();
        }
        let original = encode(&pixels, 1500, 1500).unwrap();
        assert!(original.len() > 8 * 1024 * 1024);
        let image = incoming(&original.into()).unwrap();
        assert_eq!(image::image_dimensions(image.path()).unwrap(), (1500, 1500));
    }

    #[test]
    fn incoming_images_are_still_checked_and_cleaned_up() {
        assert!(incoming(&b"broken image".to_vec().into()).is_err());
        let png = encode(&[1, 2, 3, 255], 1, 1).unwrap();
        let file = incoming(&png.into()).unwrap();
        let path = file.path().to_owned();
        assert_eq!(image::open(&path).unwrap().width(), 1);
        drop(file);
        assert!(!path.exists());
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
                data: b"content".to_vec().into(),
            };
            let f = a.stage(&super::super::Guard::default()).unwrap();
            let path = f.path().to_owned();
            assert_eq!(path.extension().unwrap(), ext);
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("ai-terminal-")
            );
            assert_eq!(std::fs::read(&path).unwrap(), a.data.bytes());
            drop(f);
            assert!(!path.exists());
        }
    }
}
