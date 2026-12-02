use super::{FileError, linked, resolve};
use std::{
    collections::{BinaryHeap, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_RESULTS: usize = 200;
const MAX_PENDING: usize = 16_384;
const MAX_ENTRIES: usize = 200_000;
const MAX_PATH_BYTES: usize = 32 * 1024 * 1024;
const CACHE_AGE: Duration = Duration::from_secs(30);
const SCAN_TIME: Duration = Duration::from_secs(3);
const SLICE: Duration = Duration::from_millis(12);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub path: PathBuf,
    pub is_directory: bool,
}

#[derive(Clone, Debug)]
pub struct SearchResults {
    pub entries: Vec<SearchMatch>,
    pub partial: bool,
}

pub(super) fn normalize(query: &str) -> String {
    let query = query.replace('\\', "/");
    query
        .strip_prefix("./")
        .unwrap_or(&query)
        .trim_end_matches('/')
        .to_owned()
}

pub(super) fn scope(root: &Path, query: &str) -> PathBuf {
    query
        .rsplit_once('/')
        .map(|(prefix, _)| Path::new(prefix))
        .filter(|path| !inside_git(path))
        .and_then(|path| resolve(root, path).ok())
        .and_then(|full| full.canonicalize().ok())
        .filter(|full| full.is_dir())
        .and_then(|full| full.strip_prefix(root).ok().map(Path::to_owned))
        .filter(|path| !inside_git(path))
        .unwrap_or_default()
}

fn inside_git(path: &Path) -> bool {
    path.iter().any(|part| part.eq_ignore_ascii_case(".git"))
}

struct IndexedEntry {
    path: PathBuf,
    key: String,
    filename: usize,
    is_directory: bool,
}

struct Directory {
    path: PathBuf,
    key: String,
    entries: fs::ReadDir,
}

pub(super) struct Index {
    scope: PathBuf,
    directories: VecDeque<PathBuf>,
    directory: Option<Directory>,
    entries: Vec<IndexedEntry>,
    visited: usize,
    path_bytes: usize,
    elapsed: Duration,
    finished: Option<Instant>,
    partial: bool,
    pub(super) shown_ticket: Option<u64>,
}

impl Index {
    pub(super) fn new(scope: PathBuf) -> Self {
        Self {
            directories: VecDeque::from([scope.clone()]),
            scope,
            directory: None,
            entries: Vec::new(),
            visited: 0,
            path_bytes: 0,
            elapsed: Duration::ZERO,
            finished: None,
            partial: false,
            shown_ticket: None,
        }
    }

    pub(super) fn covers(&self, scope: &Path) -> bool {
        let complete_root =
            self.scope.as_os_str().is_empty() && self.finished.is_some() && !self.partial;
        (self.scope == scope || complete_root)
            && self.finished.is_none_or(|time| time.elapsed() < CACHE_AGE)
    }

    fn finish(&mut self) -> bool {
        self.directory = None;
        self.directories.clear();
        self.finished = Some(Instant::now());
        true
    }

    pub(super) fn advance(
        &mut self,
        root: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<bool, FileError> {
        if self.finished.is_some() {
            return Ok(true);
        }
        let began = Instant::now();
        let budget = SCAN_TIME.saturating_sub(self.elapsed);
        loop {
            if cancelled() {
                return Err(FileError::Cancelled);
            }
            let elapsed = began.elapsed();
            if self.visited >= MAX_ENTRIES || self.path_bytes >= MAX_PATH_BYTES || elapsed >= budget
            {
                self.partial = true;
                return Ok(self.finish());
            }
            if elapsed >= SLICE {
                self.elapsed += elapsed;
                return Ok(false);
            }
            if self.directory.is_none() {
                let Some(path) = self.directories.pop_front() else {
                    return Ok(self.finish());
                };
                let full = root.join(&path);
                // A directory may have been replaced while waiting in the queue.
                match full.symlink_metadata() {
                    Ok(metadata) if !linked(&metadata) => {}
                    Ok(_) if path == self.scope => return Err(FileError::Link),
                    Err(error) if path == self.scope => return Err(error.into()),
                    _ => {
                        self.partial = true;
                        continue;
                    }
                }
                match fs::read_dir(full) {
                    Ok(entries) => {
                        let key = path.to_string_lossy().replace('\\', "/").to_lowercase();
                        self.directory = Some(Directory { path, key, entries });
                    }
                    Err(error) if path == self.scope => return Err(error.into()),
                    Err(_) => self.partial = true,
                }
                continue;
            }
            let directory = self.directory.as_mut().unwrap();
            let Some(entry) = directory.entries.next() else {
                self.directory = None;
                continue;
            };
            self.visited += 1;
            let Ok(entry) = entry else {
                self.partial = true;
                continue;
            };
            let name = entry.file_name();
            if name.eq_ignore_ascii_case(".git") {
                continue;
            }
            // Windows returns the metadata and reparse attributes from enumeration.
            let Ok(metadata) = entry.metadata() else {
                self.partial = true;
                continue;
            };
            if linked(&metadata) {
                continue;
            }
            let is_directory = metadata.is_dir();
            if !is_directory && !metadata.is_file() {
                continue;
            }
            let path = directory.path.join(&name);
            let lower = name.to_string_lossy().to_lowercase();
            let (key, filename) = if directory.key.is_empty() {
                (lower, 0)
            } else {
                (
                    format!("{}/{lower}", directory.key),
                    directory.key.len() + 1,
                )
            };
            self.path_bytes += path.as_os_str().len() + key.len();
            if is_directory {
                if self.directories.len() >= MAX_PENDING {
                    self.partial = true;
                } else {
                    self.directories.push_back(path.clone());
                }
            }
            self.entries.push(IndexedEntry {
                path,
                key,
                filename,
                is_directory,
            });
        }
    }

    pub(super) fn query(
        &self,
        needle: &str,
        scope: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Result<SearchResults, FileError> {
        let mut ranked = BinaryHeap::new();
        let mut partial = self.partial;
        for entry in &self.entries {
            if cancelled() {
                return Err(FileError::Cancelled);
            }
            if !scope.as_os_str().is_empty()
                && (entry.path == scope || !entry.path.starts_with(scope))
            {
                continue;
            }
            let name = &entry.key[entry.filename..];
            let rank = if name == needle || entry.key == needle {
                0
            } else if name.starts_with(needle) {
                1
            } else if name.contains(needle) {
                2
            } else if entry.key.contains(needle) {
                3
            } else {
                continue;
            };
            ranked.push((rank, &entry.key, &entry.path, entry.is_directory));
            if ranked.len() > MAX_RESULTS {
                ranked.pop();
                partial = true;
            }
        }
        Ok(SearchResults {
            entries: ranked
                .into_sorted_vec()
                .into_iter()
                .map(|(_, _, path, is_directory)| SearchMatch {
                    path: path.clone(),
                    is_directory,
                })
                .collect(),
            partial,
        })
    }
}
