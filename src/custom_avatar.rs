use image::{ImageDecoder, ImageFormat, ImageReader, RgbaImage, imageops::FilterType};
use std::{
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const SIDE: u32 = 192;
const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;
const MAX_STORED_BYTES: usize = 256 * 1024;
const MAX_SOURCE_EDGE: u32 = 8192;
const MAX_SOURCE_PIXELS: u64 = 20_000_000;

fn read(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn decode(
    bytes: &[u8],
    format: ImageFormat,
    edge: u32,
    pixels: u64,
) -> Option<image::DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(edge);
    limits.max_image_height = Some(edge);
    limits.max_alloc = Some(pixels * 12);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > pixels {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

pub fn import(path: &Path) -> Option<RgbaImage> {
    let bytes = read(path, MAX_SOURCE_BYTES).ok()?;
    let format = image::guess_format(&bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return None;
    }
    let mut image = decode(&bytes, format, MAX_SOURCE_EDGE, MAX_SOURCE_PIXELS)?
        .resize_to_fill(SIDE, SIDE, FilterType::Lanczos3)
        .into_rgba8();
    let radius = SIDE as f32 / 2.0;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let distance = (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
        let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
        pixel.0[3] = (f32::from(pixel.0[3]) * coverage).round() as u8;
        if pixel.0[3] == 0 {
            pixel.0 = [0; 4];
        }
    }
    Some(image)
}

fn path(directory: &Path, id: Uuid) -> PathBuf {
    directory.join("avatars").join(format!("{id}.png"))
}

pub(crate) fn save(directory: &Path, image: RgbaImage) -> io::Result<Uuid> {
    let id = Uuid::new_v4();
    let destination = path(directory, id);
    let parent = destination.parent().expect("avatar directory");
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    image
        .write_to(file.as_file_mut(), ImageFormat::Png)
        .map_err(io::Error::other)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist_noclobber(destination)?;
    Ok(id)
}

pub(crate) fn load(directory: &Path, id: Uuid) -> Option<egui::ColorImage> {
    let bytes = read(&path(directory, id), MAX_STORED_BYTES).ok()?;
    let image = decode(&bytes, ImageFormat::Png, SIDE, u64::from(SIDE * SIDE))?.into_rgba8();
    (image.dimensions() == (SIDE, SIDE))
        .then(|| egui::ColorImage::from_rgba_unmultiplied([SIDE as usize; 2], image.as_raw()))
}

/// Imported PNGs are the library, including images saved by older versions.
pub(crate) fn library(directory: &Path) -> Vec<Uuid> {
    let Ok(entries) = fs::read_dir(directory.join("avatars")) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let id = Uuid::parse_str(name.strip_suffix(".png")?).ok()?;
            if name != format!("{id}.png") || !entry.file_type().ok()?.is_file() {
                return None;
            }
            Some((entry.metadata().ok()?.modified().ok(), id))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.cmp(a));
    entries.into_iter().map(|(_, id)| id).collect()
}

pub(crate) fn missing(directory: &Path, id: Uuid) -> bool {
    matches!(path(directory, id).try_exists(), Ok(false))
}

pub(crate) fn remove(directory: &Path, id: Uuid) -> io::Result<()> {
    match fs::remove_file(path(directory, id)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(windows)]
pub fn pick_file(owner: isize, english: bool) -> windows::core::Result<Option<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FileOpenDialog, IFileOpenDialog,
                SIGDN_FILESYSPATH,
            },
        },
        core::{HRESULT, w},
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FILEMUSTEXIST
                | FOS_FORCEFILESYSTEM
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(if english {
            w!("Choose a session avatar")
        } else {
            w!("选择会话头像")
        })?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: if english { w!("Images") } else { w!("图片") },
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.webp"),
        }])?;
        match dialog.Show((owner != 0).then_some(HWND(owner as *mut _))) {
            Err(err) if err.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            result => result?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SessionAvatar;

    #[test]
    fn imports_a_centered_circle_that_survives_workspace_reload() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let original = directory.join("demo.png");
        let image = RgbaImage::from_fn(240, 120, |x, _| {
            image::Rgba(if (60..180).contains(&x) {
                [16, 92, 240, 255]
            } else {
                [220, 40, 50, 255]
            })
        });
        image.save(&original).unwrap();
        let imported = import(&original).expect("valid PNG");
        assert_eq!(imported.dimensions(), (SIDE, SIDE));
        assert_eq!(imported.get_pixel(0, 0).0, [0; 4]);
        assert_eq!(imported.get_pixel(96, 96).0, [16, 92, 240, 255]);
        let id = save(directory, imported).unwrap();
        fs::remove_file(original).unwrap();

        let saved = serde_json::to_string(&SessionAvatar::Custom(id)).unwrap();
        let restored: SessionAvatar = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, SessionAvatar::Custom(id));
        assert!(
            saved.starts_with(r#""custom:"#),
            "legacy readers see an unknown string"
        );
        let restored_image = load(directory, id).unwrap();
        assert_eq!(restored_image.size, [192; 2]);
        assert_eq!(restored_image.pixels[0], egui::Color32::TRANSPARENT);
        remove(directory, id).unwrap();
        assert!(load(directory, id).is_none());
    }

    #[test]
    fn library_only_recognizes_canonical_import_files() {
        let dir = tempfile::tempdir().unwrap();
        let key = save(dir.path(), RgbaImage::new(SIDE, SIDE)).unwrap();
        let folder = dir.path().join("avatars");
        fs::write(folder.join("unrelated.png"), b"unchanged").unwrap();
        fs::write(
            folder.join(format!("{}.png", Uuid::new_v4().simple())),
            b"unchanged",
        )
        .unwrap();
        fs::create_dir(folder.join(format!("{}.png", Uuid::new_v4()))).unwrap();
        assert_eq!(library(dir.path()), vec![key]);
        remove(dir.path(), key).unwrap();
        assert!(library(dir.path()).is_empty());
        assert_eq!(
            fs::read(folder.join("unrelated.png")).unwrap(),
            b"unchanged"
        );
    }

    #[test]
    fn rejects_invalid_and_oversized_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("invalid.png");
        fs::write(&path, b"not an image").unwrap();
        assert!(import(&path).is_none());
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_SOURCE_BYTES as u64 + 1)
            .unwrap();
        assert!(import(&path).is_none());
        assert_eq!(
            serde_json::from_str::<SessionAvatar>(r#""custom:../../user""#).unwrap(),
            SessionAvatar::Agent,
        );
    }
}
