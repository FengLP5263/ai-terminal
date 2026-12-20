//! Windows' built-in PDF renderer. Use the already validated file handle and
//! in-memory streams only. All Windows calls run on the existing file worker.
use crate::project_files::{FileError, Stamp};
use egui::{ColorImage, Vec2};
use std::{fs::File, io::Read, sync::mpsc::SyncSender};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{ERROR_INVALID_PASSWORD, ERROR_WRITE_FAULT},
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::Shell::{DEVICE_PRIMARY, GetScaleFactorForDevice},
    },
};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PAGES: u32 = 4096;
const MAX_EDGE: u32 = 4096;
const MAX_PIXELS: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct Pdf {
    document: PdfDocument,
    pub(crate) sizes: Vec<Vec2>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Raster {
    pub index: usize,
    pub width: u32,
    pub height: u32,
}
pub(crate) struct Job {
    pub pdf: std::sync::Arc<Pdf>,
    pub raster: Raster,
    pub reply: SyncSender<Result<ColorImage, FileError>>,
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Only created on success, and dropped on this same thread.
        unsafe { RoUninitialize() };
    }
}

fn initialize() -> Result<(), FileError> {
    thread_local! {
        // SAFETY: The file worker owns this thread and initializes WinRT once.
        static MTA: Result<Apartment,windows_core::Error> =
            unsafe {RoInitialize(RO_INIT_MULTITHREADED)}.map(|_|Apartment);
    }
    MTA.with(|a| {
        a.as_ref()
            .map(|_| ())
            .map_err(|_| FileError::PdfUnavailable)
    })
}

fn decode_error(error: windows_core::Error) -> FileError {
    if error.code() == windows_core::HRESULT::from_win32(ERROR_INVALID_PASSWORD.0) {
        FileError::PdfPassword
    } else {
        FileError::PdfInvalid
    }
}

fn load(bytes: &[u8]) -> windows_core::Result<PdfDocument> {
    let input = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&input.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    if writer.StoreAsync()?.join()? as usize != bytes.len() {
        return Err(windows_core::Error::from(
            windows_core::HRESULT::from_win32(ERROR_WRITE_FAULT.0),
        ));
    }
    writer.DetachStream()?;
    input.Seek(0)?;
    PdfDocument::LoadFromStreamAsync(&input)?.join()
}

impl Pdf {
    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    pub(crate) fn read(
        file: &mut File,
        stamp: Stamp,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, FileError> {
        if stamp.bytes > MAX_BYTES {
            return Err(FileError::PdfLimit);
        }
        let mut bytes = Vec::with_capacity(stamp.bytes as usize);
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if cancelled() {
            return Err(FileError::Cancelled);
        }
        let after = file.metadata()?;
        if bytes.len() as u64 != stamp.bytes
            || after.len() != stamp.bytes
            || after.modified().ok() != stamp.modified
        {
            return Err(FileError::Changed);
        }
        initialize()?;
        let document = load(&bytes).map_err(decode_error)?;
        drop(bytes);
        let count = document.PageCount().map_err(decode_error)?;
        if count == 0 {
            return Err(FileError::PdfInvalid);
        }
        if count > MAX_PAGES {
            return Err(FileError::PdfLimit);
        }
        let mut sizes = Vec::with_capacity(count as usize);
        for index in 0..count {
            if cancelled() {
                return Err(FileError::Cancelled);
            }
            let page = document.GetPage(index).map_err(decode_error)?;
            let size = page.Size();
            page.Close().map_err(decode_error)?;
            let size = size.map_err(decode_error)?;
            let size = Vec2::new(size.Width, size.Height);
            if !size.is_finite() || size.min_elem() <= 0. || size.max_elem() > 32768. {
                return Err(FileError::PdfLimit);
            }
            sizes.push(size);
        }
        Ok(Self { document, sizes })
    }

    pub(crate) fn raster(&self, index: usize, scale: f32) -> Raster {
        let size = self.sizes[index];
        let scale = scale
            .min(MAX_EDGE as f32 / size.max_elem())
            .min((MAX_PIXELS as f32 / (size.x * size.y)).sqrt());
        Raster {
            index,
            width: (size.x * scale).floor().max(1.) as u32,
            height: (size.y * scale).floor().max(1.) as u32,
        }
    }

    fn encode(&self, raster: Raster) -> windows_core::Result<InMemoryRandomAccessStream> {
        let output = InMemoryRandomAccessStream::new()?;
        let options = PdfPageRenderOptions::new()?;
        // Destination sizes are DIPs. WinRT applies the device scale (which can
        // differ from the window's DPI). The requested texture already includes it.
        // SAFETY: This system query takes a fixed, valid device type.
        let scale = unsafe { GetScaleFactorForDevice(DEVICE_PRIMARY) }
            .0
            .max(100) as u32;
        let dips = |pixels: u32| (pixels * 100 / scale).max(1);
        options.SetDestinationWidth(dips(raster.width))?;
        options.SetDestinationHeight(dips(raster.height))?;
        options.SetIsIgnoringHighContrast(true)?;
        let page = self.document.GetPage(raster.index as u32)?;
        let result = page
            .RenderWithOptionsToStreamAsync(&output, &options)
            .and_then(|request| request.join());
        page.Close()?;
        result?;
        Ok(output)
    }

    pub(crate) fn render(&self, raster: Raster) -> Result<ColorImage, FileError> {
        initialize()?;
        let output = self.encode(raster).map_err(decode_error)?;
        let size = output.Size().map_err(decode_error)?;
        if size == 0 || size > MAX_BYTES {
            return Err(FileError::PdfLimit);
        }
        let stream = output.GetInputStreamAt(0).map_err(decode_error)?;
        let reader = DataReader::CreateDataReader(&stream).map_err(decode_error)?;
        let len = reader
            .LoadAsync(size as u32)
            .and_then(|request| request.join())
            .map_err(decode_error)?;
        if u64::from(len) != size {
            return Err(FileError::PdfInvalid);
        }
        let mut png = vec![0; len as usize];
        reader.ReadBytes(&mut png).map_err(decode_error)?;
        let (w, h) =
            image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png)
                .into_dimensions()
                .map_err(|_| FileError::PdfInvalid)?;
        if w.max(h) > MAX_EDGE || u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(FileError::PdfLimit);
        }
        let image = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .map_err(|_| FileError::PdfInvalid)?
            .into_rgba8();
        Ok(ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_files::read_file;
    use std::path::Path;

    #[test]
    fn windows_pdf_renders_real_mixed_pages_and_bounds_output() {
        let root = tempfile::tempdir().unwrap();
        let path = Path::new("中文 空格.PDF");
        let data = include_bytes!("../../tests/fixtures/preview/reading.pdf");
        std::fs::write(root.path().join(path), data).unwrap();
        let doc = read_file(root.path(), path, || false).unwrap();
        assert!(doc.content.binary && doc.content.lines.is_empty());
        let pdf = doc.pdf.unwrap();
        assert_eq!(pdf.page_count(), 3);
        for i in 0..3 {
            let request = pdf.raster(i, 0.75);
            let image = pdf.render(request).unwrap();
            assert!(image.width().abs_diff(request.width as usize) <= 4);
            assert!(image.height().abs_diff(request.height as usize) <= 4);
            assert_eq!(image.width() > image.height(), i == 1);
            assert!(image.pixels.iter().any(|c| c.b() > 180 && c.r() < 60));
            assert!(image.pixels.contains(&egui::Color32::WHITE));
            let large = pdf.raster(i, 100.);
            assert!(large.width.max(large.height) <= MAX_EDGE);
            assert!(u64::from(large.width) * u64::from(large.height) <= MAX_PIXELS);
        }
        assert_eq!(std::fs::read(root.path().join(path)).unwrap(), data);
        assert_eq!(
            read_file(root.path(), path, || true).unwrap_err(),
            FileError::Cancelled
        );
        assert_eq!(
            read_file(root.path(), Path::new("../private.pdf"), || false).unwrap_err(),
            FileError::OutsideProject
        );
        std::fs::write(root.path().join(path), b"%PDF-1.7\nbroken").unwrap();
        assert_eq!(
            read_file(root.path(), path, || false).unwrap_err(),
            FileError::PdfInvalid
        );
        File::create(root.path().join(path))
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert_eq!(
            read_file(root.path(), path, || false).unwrap_err(),
            FileError::PdfLimit
        );
    }
}
