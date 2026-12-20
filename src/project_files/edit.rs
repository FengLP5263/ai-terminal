use super::{Encoding, FileError, Stamp, decode_page, detect_encoding, resolve};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const MAX_EDIT_BYTES: usize = 256 * 1024;

pub(crate) struct Snapshot {
    full: PathBuf,
    original: Vec<u8>,
    encoding: Encoding,
    bom: usize,
    crlf: bool,
    pub text: String,
    pub stamp: Option<Stamp>,
}

pub(crate) fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, FileError> {
    let file = fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(FileError::Unsupported);
    }
    if metadata.permissions().readonly() {
        return Err(FileError::Io("File is read-only".into()));
    }
    if metadata.len() > MAX_EDIT_BYTES as u64 {
        return Err(FileError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_EDIT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_EDIT_BYTES {
        return Err(FileError::TooLarge);
    }
    Ok(bytes)
}

impl Snapshot {
    pub(crate) fn open(root: &Path, path: &Path) -> Result<Self, FileError> {
        if crate::project_media::unsupported(path)
            || crate::project_media::pdf_path(path)
            || crate::project_media::playable_path(path).is_some()
            || (crate::project_media::image_path(path) && !is_svg(path))
        {
            return Err(FileError::Unsupported);
        }
        let full = resolve(root, path)?;
        let original = read_bounded(&full)?;
        if image::guess_format(&original).is_ok() {
            return Err(FileError::Binary);
        }
        let (encoding, bom) = detect_encoding(&original);
        let text = decode_page(&original[bom..], encoding, true)?;
        let crlf = text.contains("\r\n")
            && text
                .match_indices('\n')
                .all(|(index, _)| text[..index].ends_with('\r'));
        let text = if crlf {
            text.replace("\r\n", "\n")
        } else {
            text
        };
        Ok(Self {
            full,
            original,
            encoding,
            bom,
            crlf,
            text,
            stamp: None,
        })
    }

    /// TextEdit uses LF internally, while the document limit applies to saved bytes.
    pub(crate) fn fits_edit(&self, remaining: &str, inserted: &str) -> bool {
        let utf8_len = remaining.len().saturating_add(inserted.len());
        // Avoid walking arbitrarily large clipboard contents or scanning small drafts.
        if utf8_len > MAX_EDIT_BYTES * 2 {
            return false;
        }
        if self.bom + 4 * utf8_len <= MAX_EDIT_BYTES {
            return true;
        }
        let bytes = |s: &str| {
            let extra = if self.crlf {
                s.match_indices('\n')
                    .filter(|(i, _)| !s[..*i].ends_with('\r'))
                    .count()
            } else {
                0
            };
            match self.encoding {
                Encoding::Utf8 => s.len() + extra,
                Encoding::Le | Encoding::Be => 2 * (s.encode_utf16().count() + extra),
            }
        };
        self.bom + bytes(remaining) + bytes(inserted) <= MAX_EDIT_BYTES
    }

    pub(crate) fn save(&self, root: &Path, path: &Path, text: String) -> Result<Self, FileError> {
        if !self.fits_edit("", &text) {
            return Err(FileError::TooLarge);
        }
        if text.contains('\0') {
            return Err(FileError::Binary);
        }
        let contents = if self.crlf {
            text.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            text.clone()
        };
        let mut bytes = self.original[..self.bom].to_vec();
        match self.encoding {
            Encoding::Utf8 => bytes.extend_from_slice(contents.as_bytes()),
            Encoding::Le | Encoding::Be => {
                for unit in contents.encode_utf16() {
                    let encoded = if matches!(self.encoding, Encoding::Le) {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    };
                    bytes.extend_from_slice(&encoded);
                }
            }
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(FileError::TooLarge);
        }
        let full = resolve(root, path)?;
        if full != self.full || read_bounded(&full)? != self.original {
            return Err(FileError::Changed);
        }
        let parent = full.parent().ok_or(FileError::OutsideProject)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        // Revalidate after preparing the replacement so a slow write cannot
        // silently overwrite a newer version on disk.
        if resolve(root, path)? != full || read_bounded(&full)? != self.original {
            return Err(FileError::Changed);
        }
        let stamp = temporary.as_file().metadata().ok().map(|metadata| Stamp {
            bytes: metadata.len(),
            modified: metadata.modified().ok(),
        });
        replace(temporary, &full)?;
        Ok(Self {
            full,
            original: bytes,
            encoding: self.encoding,
            bom: self.bom,
            crlf: self.crlf,
            text,
            stamp,
        })
    }
}

#[cfg(windows)]
fn replace(temporary: tempfile::NamedTempFile, target: &Path) -> Result<(), FileError> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let replacement = temporary.into_temp_path();
    let replaced_wide: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
    let replacement_wide: Vec<_> = replacement.as_os_str().encode_wide().chain([0]).collect();
    // ReplaceFileW retains the existing file's metadata and security attributes.
    let success = unsafe {
        ReplaceFileW(
            replaced_wide.as_ptr(),
            replacement_wide.as_ptr(),
            null(),
            0,
            null(),
            null(),
        )
    };
    if success == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_preserves_bom_encoding_and_crlf() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("配置.txt");
        let full = root.path().join(path);
        let utf16 = |bom: [u8; 2], text: &str| -> Vec<u8> {
            bom.into_iter()
                .chain(text.encode_utf16().flat_map(|unit| {
                    if bom == [0xff, 0xfe] {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    }
                }))
                .collect()
        };
        let cases = [
            (
                b"\xef\xbb\xbforiginal\r\n".to_vec(),
                b"\xef\xbb\xbfupdated\r\n".to_vec(),
            ),
            (
                utf16([0xff, 0xfe], "original\r\n"),
                utf16([0xff, 0xfe], "updated\r\n"),
            ),
            (
                utf16([0xfe, 0xff], "original\r\n"),
                utf16([0xfe, 0xff], "updated\r\n"),
            ),
        ];
        for (initial, expected) in cases {
            fs::write(&full, initial).unwrap();
            let source = Snapshot::open(root.path(), path).unwrap();
            assert_eq!(source.text, "original\n");
            let saved = source.save(root.path(), path, "updated\n".into()).unwrap();
            assert_eq!(saved.text, "updated\n");
            assert_eq!(fs::read(&full).unwrap(), expected);
        }
    }

    #[test]
    fn utf16_edit_limit_counts_encoded_bytes_including_bom_and_crlf() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("中文.txt");
        let full = root.path().join(path);
        for (bom, le) in [([0xff, 0xfe], true), ([0xfe, 0xff], false)] {
            let encoded = |s: &str| {
                bom.into_iter()
                    .chain(s.encode_utf16().flat_map(|unit| {
                        if le {
                            unit.to_le_bytes()
                        } else {
                            unit.to_be_bytes()
                        }
                    }))
                    .collect::<Vec<u8>>()
            };
            let body = "中".repeat(MAX_EDIT_BYTES / 2 - 4);
            std::fs::write(&full, encoded(&format!("{body}\r\n"))).unwrap();
            let source = Snapshot::open(root.path(), path).unwrap();
            assert!(source.fits_edit(&body, "文\r\n"));
            assert!(source.fits_edit(&body, "文\n"));
            assert!(!source.fits_edit(&body, "文!\n"));
            let saved = source
                .save(root.path(), path, format!("{body}文\n"))
                .unwrap();
            let expected = encoded(&format!("{body}文\r\n"));
            assert_eq!(expected.len(), MAX_EDIT_BYTES);
            assert!(std::fs::read(&full).unwrap() == expected);
            assert!(matches!(
                saved.save(root.path(), path, format!("{body}文!\n")),
                Err(FileError::TooLarge)
            ));
            assert!(std::fs::read(&full).unwrap() == expected);
        }
    }

    #[test]
    fn external_change_does_not_replace_disk_content_or_discard_draft() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("config.txt");
        let full = root.path().join(path);
        fs::write(&full, b"value=1\n").unwrap();
        let source = Snapshot::open(root.path(), path).unwrap();
        fs::write(&full, b"value=2\n").unwrap();
        assert!(matches!(
            source.save(root.path(), path, "value=3\n".into()),
            Err(FileError::Changed)
        ));
        assert_eq!(fs::read(&full).unwrap(), b"value=2\n");
        assert_eq!(source.text, "value=1\n");
        assert!(matches!(
            Snapshot::open(root.path(), Path::new("../outside.txt")),
            Err(FileError::OutsideProject)
        ));
    }
}

#[cfg(not(windows))]
fn replace(temporary: tempfile::NamedTempFile, target: &Path) -> Result<(), FileError> {
    temporary
        .as_file()
        .set_permissions(fs::metadata(target)?.permissions())?;
    temporary.persist(target).map_err(|error| error.error)?;
    Ok(())
}
