//! Lazy project browsing. Filesystem and syntax work stays off the UI thread.
use crate::git::{FilePatch, PatchKind, PatchLine, PatchSource, syntax};
use crate::project_media::pdf;
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) mod edit;
mod json;
mod search;
pub use json::JsonPreview;
pub use search::{SearchMatch, SearchResults};

pub const MAX_ENTRIES: usize = 1000;
pub const MAX_DIRECTORIES: usize = 64;
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_LINES: usize = 20_000;
pub const MAX_CHARS: usize = 4000;
pub const MARKDOWN_BYTES: u64 = 256 * 1024;
pub const MARKDOWN_LINES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    Io(String),
    Link,
    OutsideProject,
    TooLarge,
    Binary,
    Encoding,
    Unsupported,
    Image(String),
    ImageLimit,
    PdfInvalid,
    PdfPassword,
    PdfLimit,
    PdfUnavailable,
    Changed,
    Cancelled,
}
impl From<std::io::Error> for FileError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Other,
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: EntryKind,
    /// A positive Git check-ignore result; missing Git/query failures leave it unmarked.
    pub ignored: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub partial: bool,
}
#[derive(Debug)]
pub struct Document {
    pub(crate) stamp: Stamp,
    pub content: FilePatch,
    pub encoding: &'static str,
    pub bytes: usize,
    pub page: Page,
    pub pdf: Option<Arc<pdf::Pdf>>,
    pub image: Option<Arc<crate::project_media::PreviewImage>>,
    pub json: Option<JsonPreview>,
    pub markdown: Option<crate::project_media::Markdown>,
    pub html: Option<crate::project_media::html::Page>,
    pub media: Option<crate::project_media::Playable>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub bytes: u64,
    pub modified: Option<std::time::SystemTime>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub offset: u64,
    pub line: u64,
    pub continued: bool,
    pub stamp: Option<Stamp>,
}
impl Default for Cursor {
    fn default() -> Self {
        Self {
            offset: 0,
            line: 1,
            continued: false,
            stamp: None,
        }
    }
}
#[derive(Debug)]
pub struct Page {
    pub cursor: Cursor,
    pub next: Option<Cursor>,
    pub total_bytes: u64,
}
#[derive(Clone, Default)]
pub struct DirectoryState {
    request_id: u64,
    pub data: Option<Arc<Listing>>,
    pub error: Option<FileError>,
    pub loading: bool,
}
#[derive(Clone)]
pub struct FileState {
    pub path: PathBuf,
    pub data: Option<Arc<Document>>,
    pub error: Option<FileError>,
    pub loading: bool,
}

pub struct FileBookmark {
    pub root: PathBuf,
    pub path: PathBuf,
    cursor: Cursor,
    history: Vec<Cursor>,
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}
fn relative(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_)))
}
/// Check a project-relative path on a worker thread, rejecting reparse points.
pub fn resolve(root: &Path, path: &Path) -> Result<PathBuf, FileError> {
    if !relative(path) {
        return Err(FileError::OutsideProject);
    }
    let mut full = root.canonicalize()?;
    for component in path.components() {
        full.push(component);
        if linked(&fs::symlink_metadata(&full)?) {
            return Err(FileError::Link);
        }
    }
    Ok(full)
}
pub fn read_directory(
    root: &Path,
    path: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<Listing, FileError> {
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let full = resolve(root, path)?;
    let began = Instant::now();
    let mut listing = Listing::default();
    for entry in fs::read_dir(&full)? {
        if cancelled() {
            return Err(FileError::Cancelled);
        }
        if listing.entries.len() == MAX_ENTRIES || began.elapsed() > Duration::from_secs(2) {
            listing.partial = true;
            break;
        }
        let entry = entry?;
        // A broken/unreadable child remains visible instead of hiding the entire directory.
        let kind = match fs::symlink_metadata(entry.path()) {
            Ok(m) if linked(&m) => EntryKind::Link,
            Ok(m) if m.is_dir() => EntryKind::Directory,
            Ok(m) if m.is_file() => EntryKind::File,
            _ => EntryKind::Other,
        };
        listing.entries.push(Entry {
            path: path.join(entry.file_name()),
            name: entry.file_name().to_string_lossy().into_owned(),
            kind,
            ignored: false,
        });
    }
    let names = listing
        .entries
        .iter()
        .filter_map(|entry| {
            entry.path.file_name()?.to_str().map(|name| {
                if entry.kind == EntryKind::Directory {
                    format!("{name}/")
                } else {
                    name.to_owned()
                }
            })
        })
        .collect::<Vec<_>>();
    match crate::git::ignored_names(&full, &names, &cancelled) {
        Ok(ignored) => {
            for entry in &mut listing.entries {
                entry.ignored = entry
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| ignored.contains(name));
            }
        }
        Err(crate::git::GitError::Cancelled) => return Err(FileError::Cancelled),
        Err(_) => {}
    }
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    listing.entries.sort_by_cached_key(|entry| {
        (
            entry.kind != EntryKind::Directory,
            entry.name.to_lowercase(),
            entry.name.clone(),
        )
    });
    Ok(listing)
}
#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Le,
    Be,
}
impl Encoding {
    fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Le => "UTF-16 LE",
            Self::Be => "UTF-16 BE",
        }
    }
    fn bytes(self, ch: char) -> usize {
        match self {
            Self::Utf8 => ch.len_utf8(),
            _ => ch.len_utf16() * 2,
        }
    }
}
fn detect_encoding(header: &[u8]) -> (Encoding, usize) {
    if header.starts_with(&[0xff, 0xfe]) {
        (Encoding::Le, 2)
    } else if header.starts_with(&[0xfe, 0xff]) {
        (Encoding::Be, 2)
    } else {
        (
            Encoding::Utf8,
            if header.starts_with(&[0xef, 0xbb, 0xbf]) {
                3
            } else {
                0
            },
        )
    }
}

fn decode_page(bytes: &[u8], encoding: Encoding, eof: bool) -> Result<String, FileError> {
    match encoding {
        Encoding::Utf8 => {
            if bytes.contains(&0) {
                return Err(FileError::Binary);
            }
            let valid = match std::str::from_utf8(bytes) {
                Ok(text) => text,
                Err(e) if !eof && e.error_len().is_none() => {
                    std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap()
                }
                Err(_) => return Err(FileError::Encoding),
            };
            Ok(valid.into())
        }
        Encoding::Le | Encoding::Be => {
            if eof && !bytes.len().is_multiple_of(2) {
                return Err(FileError::Encoding);
            }
            let mut units = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| match encoding {
                    Encoding::Le => u16::from_le_bytes(*b),
                    _ => u16::from_be_bytes(*b),
                })
                .collect::<Vec<_>>();
            if !eof && units.last().is_some_and(|u| (0xd800..=0xdbff).contains(u)) {
                units.pop();
            }
            let text = String::from_utf16(&units).map_err(|_| FileError::Encoding)?;
            if text.contains('\0') {
                return Err(FileError::Binary);
            }
            Ok(text)
        }
    }
}
pub(crate) fn plain_content(path: &str) -> FilePatch {
    FilePatch {
        source: PatchSource::WorkingTree,
        path: path.into(),
        lines: vec![],
        binary: false,
        partial: false,
        first_parent: false,
        base_commit: None,
        changes: None,
        max_columns: 0,
        presentation: Default::default(),
    }
}
fn push_segment(content: &mut FilePatch, text: &str, number: Option<u64>) {
    // Like the editor, let egui lay out the tab glyph. Replacing tabs or
    // control characters here corrupts clipboard selections and CLI reads.
    content.max_columns = content.max_columns.max(
        text.chars()
            .map(|c| match c {
                '\t' => 4,
                c if c.is_ascii() => 1,
                _ => 2,
            })
            .sum(),
    );
    content.lines.push(PatchLine {
        kind: PatchKind::Context,
        old: None,
        new: number,
        text: text.to_owned(),
    });
}
pub fn read_file(
    root: &Path,
    path: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<Document, FileError> {
    read_page(root, path, Cursor::default(), cancelled)
}
pub fn read_page(
    root: &Path,
    path: &Path,
    cursor: Cursor,
    cancelled: impl Fn() -> bool,
) -> Result<Document, FileError> {
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let full = resolve(root, path)?;
    let mut file = fs::File::open(&full)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(FileError::Binary);
    }
    let stamp = Stamp {
        bytes: metadata.len(),
        modified: metadata.modified().ok(),
    };
    if cursor.stamp.is_some_and(|old| old != stamp) || cursor.offset > stamp.bytes {
        return Err(FileError::Changed);
    }
    if crate::project_media::unsupported(path) {
        return Err(FileError::Unsupported);
    }
    if crate::project_media::pdf_path(path) {
        let pdf = pdf::Pdf::read(&mut file, stamp, cancelled)?;
        let mut content = plain_content(&path.to_string_lossy());
        content.binary = true;
        return Ok(Document {
            stamp,
            content,
            encoding: "",
            bytes: stamp.bytes as usize,
            page: Page {
                cursor,
                next: None,
                total_bytes: stamp.bytes,
            },
            pdf: Some(Arc::new(pdf)),
            image: None,
            json: None,
            markdown: None,
            html: None,
            media: None,
        });
    }
    if let Some(kind) = crate::project_media::playable_path(path) {
        let mut content = plain_content(&path.to_string_lossy());
        content.binary = true;
        return Ok(Document {
            stamp,
            content,
            encoding: "",
            bytes: 0,
            page: Page {
                cursor,
                next: None,
                total_bytes: metadata.len(),
            },
            image: None,
            pdf: None,
            json: None,
            markdown: None,
            html: None,
            media: Some(crate::project_media::Playable {
                path: resolve(root, path)?,
                kind,
            }),
        });
    }
    if crate::project_media::image_path(path) {
        let image = crate::project_media::read_image(root, path, false, &cancelled)?;
        let mut content = plain_content(&path.to_string_lossy());
        content.binary = true;
        return Ok(Document {
            stamp,
            content,
            encoding: "",
            bytes: metadata.len() as usize,
            page: Page {
                cursor,
                next: None,
                total_bytes: metadata.len(),
            },
            image: Some(Arc::new(image)),
            pdf: None,
            json: None,
            markdown: None,
            html: None,
            media: None,
        });
    }
    let mut header = [0; 3];
    let n = file.read(&mut header)?;
    let (encoding, bom) = detect_encoding(&header[..n]);
    file.seek(SeekFrom::Start(cursor.offset))?;
    let markdown = crate::project_media::markdown_path(path);
    let budget = if markdown { MARKDOWN_BYTES } else { MAX_BYTES };
    let row_limit = if markdown { MARKDOWN_LINES } else { MAX_LINES };
    let mut bytes = Vec::new();
    (&mut file).take(budget).read_to_end(&mut bytes)?;
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    // Unknown extensions still display raster images detected by their actual signature.
    if cursor.offset == 0 && image::guess_format(&bytes).is_ok() {
        let image = crate::project_media::read_image(root, path, false, &cancelled)?;
        let mut content = plain_content(&path.to_string_lossy());
        content.binary = true;
        return Ok(Document {
            stamp,
            content,
            encoding: "",
            bytes: metadata.len() as usize,
            page: Page {
                cursor,
                next: None,
                total_bytes: metadata.len(),
            },
            image: Some(Arc::new(image)),
            pdf: None,
            json: None,
            markdown: None,
            html: None,
            media: None,
        });
    }
    let skip = if cursor.offset == 0 { bom } else { 0 };
    let eof = cursor.offset + bytes.len() as u64 >= metadata.len();
    let text = decode_page(&bytes[skip..], encoding, eof)?;
    let mut content = plain_content(&path.to_string_lossy());
    let mut segment = String::new();
    let mut chars = 0;
    let mut line = cursor.line;
    let mut numbered = !cursor.continued;
    let mut used_utf8 = 0;
    let mut used_bytes = skip;
    let mut at_line_start = !cursor.continued;
    for ch in text.chars() {
        if cancelled() {
            return Err(FileError::Cancelled);
        }
        used_utf8 += ch.len_utf8();
        used_bytes += encoding.bytes(ch);
        // Count both bytes of CRLF, but never let its CR fill a segment
        // (which would display a space) or start a phantom continuation row.
        if ch == '\r' && (text[used_utf8..].starts_with('\n') || used_utf8 == text.len() && !eof) {
            continue;
        }
        if ch == '\n' {
            // A full-width segment was already emitted; do not duplicate its row.
            if !segment.is_empty() || numbered {
                push_segment(&mut content, &segment, numbered.then_some(line));
            }
            segment.clear();
            chars = 0;
            line += 1;
            numbered = true;
            at_line_start = true;
        } else {
            segment.push(ch);
            chars += 1;
            at_line_start = false;
            if chars == MAX_CHARS {
                push_segment(&mut content, &segment, numbered.then_some(line));
                segment.clear();
                chars = 0;
                numbered = false;
            }
        }
        if content.lines.len() >= row_limit {
            break;
        }
    }
    let end = cursor.offset + used_bytes as u64;
    if !segment.is_empty() || (eof && used_utf8 == text.len() && text.ends_with('\n')) {
        push_segment(
            &mut content,
            segment.strip_suffix('\r').unwrap_or(&segment),
            numbered.then_some(line),
        );
    }
    let next = (end < metadata.len()).then_some(Cursor {
        offset: end,
        line,
        continued: !at_line_start,
        stamp: Some(stamp),
    });
    content.partial = next.is_some();
    content.presentation = syntax::prepare(&content.path, &content.lines, &cancelled);
    // Render only complete HTML documents, never a page cut through a tag.
    let html = if crate::project_media::html_path(path)
        && cursor.offset == 0
        && next.is_none()
        && metadata.len() <= MARKDOWN_BYTES
    {
        crate::project_media::html::prepare(root, path, &text[..used_utf8], &cancelled)?
    } else {
        None
    };
    let json = if cursor.offset == 0
        && next.is_none()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        json::prepare(path, &text[..used_utf8], &cancelled)
    } else {
        None
    };
    let prepared = if markdown {
        crate::project_media::prepare_markdown(root, path, &text[..used_utf8], &cancelled)?
    } else {
        None
    };
    if cancelled() {
        return Err(FileError::Cancelled);
    }
    let after = file.metadata()?;
    if after.len() != stamp.bytes || after.modified().ok() != stamp.modified {
        return Err(FileError::Changed);
    }
    Ok(Document {
        stamp,
        content,
        encoding: encoding.name(),
        bytes: used_bytes,
        page: Page {
            cursor,
            next,
            total_bytes: metadata.len(),
        },
        image: None,
        pdf: None,
        json,
        markdown: prepared,
        html,
        media: None,
    })
}

fn browser_url(root: &Path, path: &Path) -> Result<String, FileError> {
    if !crate::project_media::html_path(path) {
        return Err(FileError::Unsupported);
    }
    let file = resolve(root, path)?;
    if !file.metadata()?.is_file() {
        return Err(FileError::Unsupported);
    }
    // Encode paths as data, including spaces, Unicode, "#" and "%".
    url::Url::from_file_path(file)
        .map(String::from)
        .map_err(|_| FileError::OutsideProject)
}

enum Kind {
    Browser,
    Directory(u64),
    File(u64, Cursor),
    Pdf(u64, pdf::Job),
    Search(u64, String, u64),
}
struct Request {
    epoch: u64,
    root: PathBuf,
    path: PathBuf,
    kind: Kind,
}
enum ResultData {
    Browser(Result<String, FileError>),
    Directory(u64, Result<Arc<Listing>, FileError>),
    File(u64, Result<Arc<Document>, FileError>),
    Search(u64, Result<SearchResults, FileError>, bool),
}
struct Response {
    epoch: u64,
    path: PathBuf,
    data: ResultData,
}
#[derive(Default)]
struct Queue {
    requests: VecDeque<Request>,
    responses: VecDeque<Response>,
}
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    stop: AtomicBool,
    epoch: AtomicU64,
    ticket: AtomicU64,
    search_ticket: AtomicU64,
    search_generation: AtomicU64,
}

pub struct SearchState {
    query: String,
    pub result: Option<Result<SearchResults, FileError>>,
    pub initial: Option<SearchResults>,
}

/// One worker and bounded queues/cache for browsing and on-demand search.
pub struct FileClient {
    pub root: Option<PathBuf>,
    pub directories: BTreeMap<PathBuf, DirectoryState>,
    pub file: Option<FileState>,
    pub revision: u64,
    pub limit_reached: bool,
    pub(crate) browser: Option<Result<String, FileError>>,
    shared: Arc<Shared>,
    next_directory: u64,
    file_cursor: Cursor,
    focus_refresh: bool,
    page_history: Vec<Cursor>,
    search: Option<SearchState>,
}
impl FileClient {
    pub fn new(ctx: egui::Context) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
            ticket: AtomicU64::new(0),
            search_ticket: AtomicU64::new(0),
            search_generation: AtomicU64::new(0),
        });
        let state = shared.clone();
        std::thread::Builder::new()
            .name("project-files".into())
            .spawn(move || {
                let mut cached = None::<(u64, u64, PathBuf, search::Index)>;
                loop {
                    let request = {
                        let mut queue = state.queue.lock().unwrap();
                        while queue.requests.is_empty() && !state.stop.load(Ordering::Relaxed) {
                            queue = state.wake.wait(queue).unwrap();
                        }
                        if state.stop.load(Ordering::Relaxed) {
                            break;
                        }
                        queue.requests.pop_front().unwrap()
                    };
                    let cancelled = || {
                        state.stop.load(Ordering::Relaxed)
                            || state.epoch.load(Ordering::Relaxed) != request.epoch
                            || match &request.kind {
                                Kind::File(ticket, _) | Kind::Pdf(ticket, _) => {
                                    state.ticket.load(Ordering::Relaxed) != *ticket
                                }
                                Kind::Search(ticket, _, generation) => {
                                    state.search_ticket.load(Ordering::Relaxed) != *ticket
                                        || state.search_generation.load(Ordering::Relaxed)
                                            != *generation
                                }
                                Kind::Directory(_) | Kind::Browser => false,
                            }
                    };
                    if cancelled() {
                        continue;
                    }
                    let mut more = false;
                    let data = match &request.kind {
                        Kind::Browser => Some(ResultData::Browser(browser_url(
                            &request.root,
                            &request.path,
                        ))),
                        Kind::Pdf(_, job) => {
                            let page = job.pdf.render(job.raster);
                            if !cancelled() && job.reply.try_send(page).is_ok() {
                                ctx.request_repaint_of(egui::ViewportId::ROOT);
                            }
                            continue;
                        }
                        Kind::Directory(ticket) => Some(ResultData::Directory(
                            *ticket,
                            read_directory(&request.root, &request.path, cancelled).map(Arc::new),
                        )),
                        Kind::File(ticket, cursor) => Some(ResultData::File(
                            *ticket,
                            read_page(&request.root, &request.path, *cursor, cancelled)
                                .map(Arc::new),
                        )),
                        Kind::Search(ticket, query, generation) => {
                            let result = (|| {
                                if cached.as_ref().is_none_or(|(epoch, current, _, _)| {
                                    *epoch != request.epoch || current != generation
                                }) {
                                    let root = resolve(&request.root, Path::new(""))?;
                                    cached = Some((
                                        request.epoch,
                                        *generation,
                                        root,
                                        search::Index::new(PathBuf::new()),
                                    ));
                                }
                                let (_, _, root, index) = cached.as_mut().unwrap();
                                let warming = query.is_empty();
                                let query = search::normalize(query);
                                let scope = search::scope(root, &query);
                                if !index.covers(&scope) {
                                    *index = search::Index::new(scope.clone());
                                }
                                // Typing supersedes the result, not the directory scan.
                                more = !index.advance(root, || {
                                    state.stop.load(Ordering::Relaxed)
                                        || state.epoch.load(Ordering::Relaxed) != request.epoch
                                        || state.search_generation.load(Ordering::Relaxed)
                                            != *generation
                                })?;
                                if warming {
                                    return Ok(None);
                                }
                                if more && index.shown_ticket == Some(*ticket) {
                                    return Ok(None);
                                }
                                let matches =
                                    index.query(&query.to_lowercase(), &scope, cancelled)?;
                                if more && matches.entries.is_empty() {
                                    return Ok(None);
                                }
                                index.shown_ticket = Some(*ticket);
                                Ok(Some(matches))
                            })();
                            match result {
                                Ok(None) => None,
                                Ok(Some(results)) => {
                                    Some(ResultData::Search(*ticket, Ok(results), more))
                                }
                                Err(FileError::Cancelled) => None,
                                Err(error) => {
                                    more = false;
                                    Some(ResultData::Search(*ticket, Err(error), false))
                                }
                            }
                        }
                    };
                    if cancelled() {
                        continue;
                    }
                    let mut queue = state.queue.lock().unwrap();
                    if cancelled() {
                        continue;
                    }
                    let changed = data.is_some();
                    if let Some(data) = data
                        && queue.responses.len() < 128
                    {
                        queue.responses.push_back(Response {
                            epoch: request.epoch,
                            path: request.path.clone(),
                            data,
                        });
                    }
                    // Give queued directory and preview work a turn between search batches.
                    if more {
                        queue.requests.push_back(request);
                    }
                    drop(queue);
                    if changed {
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            })
            .expect("project file worker");
        Self {
            root: None,
            directories: BTreeMap::new(),
            file: None,
            revision: 0,
            limit_reached: false,
            browser: None,
            next_directory: 0,
            file_cursor: Cursor::default(),
            focus_refresh: false,
            page_history: vec![],
            search: None,
            shared,
        }
    }
    pub fn set_root(&mut self, root: Option<&Path>) -> bool {
        if self.root.as_deref() == root {
            return false;
        }
        self.shared.epoch.fetch_add(1, Ordering::Relaxed);
        self.close_file();
        self.search = None;
        self.browser = None;
        self.root = root.map(Path::to_owned);
        self.directories.clear();
        self.limit_reached = false;
        self.revision += 1;
        let mut queue = self.shared.queue.lock().unwrap();
        queue.requests.clear();
        queue.responses.clear();
        true
    }
    pub(crate) fn open_in_browser(&self, path: &Path) {
        self.request(path, Kind::Browser);
    }
    fn request(&self, path: &Path, kind: Kind) {
        if let Some(root) = &self.root {
            let mut queue = self.shared.queue.lock().unwrap();
            if matches!(kind, Kind::Browser) {
                queue.requests.retain(|r| !matches!(r.kind, Kind::Browser));
            }
            let is_file = matches!(kind, Kind::File(..));
            if is_file {
                queue
                    .requests
                    .retain(|r| !matches!(r.kind, Kind::File(..) | Kind::Pdf(..)));
                queue
                    .responses
                    .retain(|r| !matches!(r.data, ResultData::File(..)));
            }
            let request = Request {
                epoch: self.shared.epoch.load(Ordering::Relaxed),
                root: root.clone(),
                path: path.into(),
                kind,
            };
            if is_file {
                queue.requests.push_front(request);
            } else {
                queue.requests.push_back(request);
            }
            self.shared.wake.notify_one();
        }
    }
    pub fn search_state(&self) -> Option<&SearchState> {
        self.search.as_ref()
    }
    pub fn set_search(&mut self, query: &str) {
        let query = query.trim();
        if self.search.as_ref().map_or("", |search| &search.query) != query {
            self.request_search(query, false);
        }
    }
    pub fn prepare_search(&mut self) {
        if self.search.is_none() {
            self.request_search("", true);
        }
    }

    fn request_search(&mut self, query: &str, warm: bool) {
        let ticket = self.shared.search_ticket.fetch_add(1, Ordering::Relaxed) + 1;
        let mut queue = self.shared.queue.lock().unwrap();
        queue
            .requests
            .retain(|request| !matches!(request.kind, Kind::Search(..)));
        queue
            .responses
            .retain(|response| !matches!(response.data, ResultData::Search(..)));
        self.search = None;
        if let Some(root) = &self.root
            && (warm || !query.is_empty())
        {
            self.search = (!query.is_empty()).then(|| SearchState {
                query: query.to_owned(),
                result: None,
                initial: None,
            });
            let request = Request {
                epoch: self.shared.epoch.load(Ordering::Relaxed),
                root: root.clone(),
                path: PathBuf::new(),
                kind: Kind::Search(
                    ticket,
                    query.to_owned(),
                    self.shared.search_generation.load(Ordering::Relaxed),
                ),
            };
            // A queued file preview takes priority over traversing the project.
            let position = usize::from(
                queue
                    .requests
                    .front()
                    .is_some_and(|r| matches!(r.kind, Kind::File(..))),
            );
            queue.requests.insert(position, request);
            self.shared.wake.notify_one();
        }
    }
    pub fn ensure_directory(&mut self, path: &Path) {
        if self.root.is_none() || self.directories.contains_key(path) {
            return;
        }
        if self.directories.len() == MAX_DIRECTORIES {
            self.limit_reached = true;
            return;
        }
        self.next_directory = self.next_directory.wrapping_add(1);
        self.directories.insert(
            path.into(),
            DirectoryState {
                request_id: self.next_directory,
                loading: true,
                ..Default::default()
            },
        );
        self.request(path, Kind::Directory(self.next_directory));
        self.revision += 1;
    }
    pub fn open_file(&mut self, path: &Path) {
        if self.root.is_none() || self.file.as_ref().is_some_and(|f| f.path == path) {
            return;
        }
        self.page_history.clear();
        self.open_page(path.to_owned(), Cursor::default());
    }

    fn open_page(&mut self, path: PathBuf, cursor: Cursor) {
        self.file = Some(FileState {
            path,
            data: None,
            error: None,
            loading: true,
        });
        self.request_page(cursor);
    }

    pub fn take_bookmark(&mut self) -> Option<FileBookmark> {
        let bookmark = FileBookmark {
            root: self.root.clone()?,
            path: self.file.take()?.path,
            cursor: self.file_cursor,
            history: std::mem::take(&mut self.page_history),
        };
        self.close_file();
        Some(bookmark)
    }

    pub fn restore_bookmark(&mut self, bookmark: FileBookmark) {
        if self.root.as_ref() == Some(&bookmark.root) {
            self.page_history = bookmark.history;
            self.open_page(bookmark.path, bookmark.cursor);
        }
    }
    pub fn close_file(&mut self) {
        self.page_history.clear();
        self.shared.ticket.fetch_add(1, Ordering::Relaxed);
        self.file = None;
        self.revision += 1;
    }
    pub fn refresh(&mut self) {
        self.refresh_directories();
        self.reload_file();
        self.refresh_search();
    }

    fn refresh_search(&mut self) {
        self.shared
            .search_generation
            .fetch_add(1, Ordering::Relaxed);
        if let Some(query) = self.search.as_ref().map(|search| search.query.clone()) {
            self.request_search(&query, false);
        }
    }

    pub fn refresh_on_focus(&mut self, refresh_tree: bool) {
        if refresh_tree {
            self.refresh_directories();
            self.refresh_search();
        }
        let Some(state) = self.file.as_ref().filter(|state| !state.loading) else {
            return;
        };
        if let Some(data) = &state.data {
            if data.media.is_none() {
                self.request_page(data.page.cursor);
                self.focus_refresh = true;
            }
        } else {
            self.reload_file();
        }
    }

    fn refresh_directories(&mut self) {
        let directories = self.directories.keys().cloned().collect::<Vec<_>>();
        {
            let mut queue = self.shared.queue.lock().unwrap();
            queue
                .requests
                .retain(|request| !matches!(request.kind, Kind::Directory(_)));
            queue
                .responses
                .retain(|response| !matches!(response.data, ResultData::Directory(..)));
        }
        self.limit_reached = false;
        for path in directories {
            self.next_directory = self.next_directory.wrapping_add(1);
            if let Some(state) = self.directories.get_mut(&path) {
                state.request_id = self.next_directory;
                state.loading = true;
                state.error = None;
            }
            self.request(&path, Kind::Directory(self.next_directory));
        }
        self.revision += 1;
    }
    pub fn reload_file(&mut self) {
        self.page_history.clear();
        self.request_page(Cursor::default());
    }
    pub(crate) fn render_pdf(&self, job: pdf::Job) {
        if let Some(state) = &self.file
            && !state.loading
        {
            self.request(
                &state.path,
                Kind::Pdf(self.shared.ticket.load(Ordering::Relaxed), job),
            );
        }
    }
    pub fn can_previous_page(&self) -> bool {
        !self.page_history.is_empty()
    }
    fn request_page(&mut self, cursor: Cursor) {
        let Some(state) = self.file.as_mut() else {
            return;
        };
        state.loading = true;
        state.error = None;
        self.file_cursor = cursor;
        self.focus_refresh = false;
        let path = state.path.clone();
        let ticket = self.shared.ticket.fetch_add(1, Ordering::Relaxed) + 1;
        self.request(&path, Kind::File(ticket, cursor));
        self.revision += 1;
    }
    pub fn next_page(&mut self) {
        let Some(state) = self.file.as_ref().filter(|s| !s.loading) else {
            return;
        };
        let Some(data) = &state.data else {
            return;
        };
        let Some(cursor) = data.page.next else {
            return;
        };
        if self.page_history.len() == 64 {
            self.page_history.remove(0);
        }
        self.page_history.push(data.page.cursor);
        self.request_page(cursor);
    }
    pub fn previous_page(&mut self) {
        if self.file.as_ref().is_some_and(|s| !s.loading)
            && let Some(cursor) = self.page_history.pop()
        {
            self.request_page(cursor);
        }
    }
    pub fn collapse(&mut self, path: &Path) {
        self.directories
            .retain(|key, _| key.as_os_str().is_empty() || !key.starts_with(path));
        let mut queue = self.shared.queue.lock().unwrap();
        queue.requests.retain(|r| {
            !matches!(r.kind, Kind::Directory(_))
                || r.path.as_os_str().is_empty()
                || !r.path.starts_with(path)
        });
        queue.responses.retain(|r| {
            !matches!(r.data, ResultData::Directory(..))
                || r.path.as_os_str().is_empty()
                || !r.path.starts_with(path)
        });
        self.limit_reached = false;
        self.revision += 1;
    }
    pub fn poll(&mut self) {
        let responses = std::mem::take(&mut self.shared.queue.lock().unwrap().responses);
        for response in responses {
            if response.epoch != self.shared.epoch.load(Ordering::Relaxed) {
                continue;
            }
            match response.data {
                ResultData::Browser(result) => {
                    self.browser = Some(result);
                    continue;
                }
                ResultData::Search(ticket, result, more) => {
                    if self.shared.search_ticket.load(Ordering::Relaxed) == ticket
                        && let Some(search) = &mut self.search
                    {
                        if more {
                            search.initial = result.ok();
                        } else {
                            search.initial = None;
                            search.result = Some(result);
                        }
                    }
                    continue;
                }
                ResultData::Directory(ticket, result) => {
                    if let Some(state) = self
                        .directories
                        .get_mut(&response.path)
                        .filter(|s| s.request_id == ticket)
                    {
                        state.loading = false;
                        match result {
                            Ok(data) => {
                                state.data = Some(data);
                                state.error = None;
                            }
                            Err(error) => {
                                state.data = None;
                                state.error = Some(error);
                            }
                        }
                    }
                }
                ResultData::File(ticket, result)
                    if self.shared.ticket.load(Ordering::Relaxed) == ticket =>
                {
                    if let Some(state) = self.file.as_mut().filter(|f| f.path == response.path) {
                        state.loading = false;
                        match result {
                            Ok(data) => {
                                // A focus check must not rerun unchanged scripts or
                                // discard form input. Explicit reload always replaces it.
                                let keep_html = self.focus_refresh
                                    && state.data.as_ref().is_some_and(|old| {
                                        old.stamp == data.stamp
                                            && old
                                                .html
                                                .as_ref()
                                                .zip(data.html.as_ref())
                                                .is_some_and(|(a, b)| a.source == b.source)
                                    });
                                if !keep_html {
                                    state.data = Some(data);
                                }
                                state.error = None;
                            }
                            Err(error) => {
                                state.data = None;
                                state.error = Some(error);
                            }
                        }
                    }
                }
                _ => {}
            }
            self.revision += 1;
        }
    }
}
impl Drop for FileClient {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_directory_results_cannot_replace_a_reopened_folder() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("folder")).unwrap();
        let mut client = FileClient::new(egui::Context::default());
        client.set_root(Some(root.path()));
        let path = Path::new("folder");
        client.ensure_directory(path);
        let old = client.directories[path].request_id;
        client.collapse(path);
        client.ensure_directory(path);
        assert_ne!(old, client.directories[path].request_id);
        let stale = Listing {
            entries: vec![Entry {
                path: "folder/stale.txt".into(),
                name: "stale.txt".into(),
                kind: EntryKind::File,
                ignored: false,
            }],
            partial: false,
        };
        let epoch = client.shared.epoch.load(Ordering::Relaxed);
        {
            let mut queue = client.shared.queue.lock().unwrap();
            queue.responses.push_back(Response {
                epoch,
                path: path.into(),
                data: ResultData::Directory(old, Ok(Arc::new(stale))),
            });
            queue.responses.push_back(Response {
                epoch,
                path: path.into(),
                data: ResultData::Directory(old, Err(FileError::Io("late failure".into()))),
            });
        }
        client.poll();
        let state = &client.directories[path];
        assert!(state.error.is_none());
        assert!(
            state
                .data
                .as_ref()
                .is_none_or(|d| d.entries.iter().all(|e| e.name != "stale.txt"))
        );
    }
}

#[cfg(test)]
mod browser_tests {
    use super::*;
    #[test]
    fn browser_opens_only_regular_html_files_under_the_current_root() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["outside.html", "inside.html", "test.exe"] {
            fs::write(dir.path().join(name), "text").unwrap();
        }
        fs::create_dir(dir.path().join("folder.html")).unwrap();
        for path in ["folder.html", "test.exe", "../outside.html", "missing.html"] {
            assert!(browser_url(dir.path(), Path::new(path)).is_err());
        }
        assert!(browser_url(dir.path(), &dir.path().join("inside.html")).is_err());
        assert!(
            browser_url(dir.path(), Path::new("inside.html"))
                .unwrap()
                .starts_with("file:///")
        );
    }
}
