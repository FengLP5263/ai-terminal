use super::{
    GitError, Inspection, MAX_COMMITS, PAGE, Snapshot, command::Runner, commit::Inspector,
    watch::Watcher,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Request {
    directory: PathBuf,
    limit: usize,
    id: u64,
}
type Response = (u64, Result<Option<Snapshot>, GitError>, bool);
#[derive(Default)]
pub(super) struct Changes {
    pub metadata: bool,
    pub paths: HashSet<PathBuf>,
}
pub(super) struct Shared {
    request: Mutex<Option<Request>>,
    response: Mutex<Option<Response>>,
    pub changes: Mutex<Changes>,
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    manual: AtomicBool,
    pub signal: SyncSender<()>,
}
impl Shared {
    pub fn changed(&self, path: Option<PathBuf>) {
        let mut changes = self.changes.lock().unwrap();
        if let Some(path) = path {
            if changes.paths.len() < 64 {
                changes.paths.insert(path);
            } else {
                changes.metadata = true;
            }
        } else {
            changes.metadata = true;
        }
        drop(changes);
        let _ = self.signal.try_send(());
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BlockResult {
    pub path: String,
    pub revision: String,
    pub id: usize,
    pub action: super::BlockAction,
    pub pending: bool,
    pub error: Option<String>,
}

/// One active repository, one coalesced request/result slot, event-driven updates.
pub struct GitClient {
    inspector: Inspector,
    block_task: Option<mpsc::Receiver<Result<(), GitError>>>,
    pub block_result: Option<BlockResult>,
    patch_reader: super::patch::Reader,
    pub patch: Option<super::PatchResult>,
    pub inspection: Option<Inspection>,
    shared: Arc<Shared>,
    directory: Option<PathBuf>,
    pub snapshot: Option<Arc<Snapshot>>,
    pub error: Option<GitError>,
    pub loading: bool,
    pub not_repository: bool,
    pub watching: bool,
    pub limit: usize,
    last_refresh: Option<Instant>,
}
impl GitClient {
    pub fn new(ctx: egui::Context) -> Self {
        let inspector = Inspector::new(ctx.clone());
        let patch_reader = super::patch::Reader::new(ctx.clone());
        let (tx, rx) = mpsc::sync_channel(1);
        let shared = Arc::new(Shared {
            request: Mutex::new(None),
            response: Mutex::new(None),
            changes: Mutex::new(Changes::default()),
            stop: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            manual: AtomicBool::new(false),
            signal: tx,
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("git-snapshots".into())
            .spawn(move || {
                let mut watchers: Vec<Watcher> = Vec::new();
                let mut watched: Vec<PathBuf> = Vec::new();
                while rx.recv().is_ok() {
                    if worker.stop.load(Ordering::Acquire) {
                        break;
                    }
                    // Wait for a quiet burst, bounded to one second under sustained edits.
                    // The outer recv blocks indefinitely when idle; this is not polling.
                    let burst = Instant::now();
                    while burst.elapsed() < Duration::from_secs(1) {
                        let wait = Duration::from_millis(250)
                            .min(Duration::from_secs(1).saturating_sub(burst.elapsed()));
                        if rx.recv_timeout(wait).is_err() {
                            break;
                        }
                    }
                    if worker.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let request = worker.request.lock().unwrap().clone();
                    let Some(request) = request else {
                        watchers.clear();
                        watched.clear();
                        continue;
                    };
                    let manual = worker.manual.swap(false, Ordering::AcqRel);
                    let changes = std::mem::take(&mut *worker.changes.lock().unwrap());
                    let runner = Runner::cancellable(
                        worker.stop.clone(),
                        worker.generation.clone(),
                        request.id,
                    );
                    let mut result = runner.and_then(|runner| {
                        if !manual && !changes.metadata && !changes.paths.is_empty() {
                            // Git itself identifies ignored build/cache paths; tracked ignored
                            // files remain visible because check-ignore preserves tracked paths.
                            let input: Vec<u8> = changes
                                .paths
                                .iter()
                                .flat_map(|p| {
                                    p.to_string_lossy()
                                        .as_bytes()
                                        .iter()
                                        .copied()
                                        .chain([0])
                                        .collect::<Vec<_>>()
                                })
                                .collect();
                            if let Ok(ignored) = runner.run(
                                watched.first().unwrap_or(&request.directory),
                                &["check-ignore", "-z", "--stdin"],
                                Some(&input),
                            ) {
                                let count = ignored
                                    .data
                                    .split(|b| *b == 0)
                                    .filter(|p| !p.is_empty())
                                    .count();
                                if ignored.success && count == changes.paths.len() {
                                    return Err(GitError::Cancelled);
                                }
                            }
                        }
                        super::read_with(&runner, &request.directory, request.limit)
                    });
                    if worker.generation.load(Ordering::Acquire) != request.id
                        || matches!(result, Err(GitError::Cancelled))
                    {
                        continue;
                    }
                    let mut roots = Vec::new();
                    if let Ok(Some(snapshot)) = &result {
                        for path in [&snapshot.root, &snapshot.git_dir, &snapshot.common_dir] {
                            if !roots.contains(path) {
                                roots.push(path.clone());
                            }
                        }
                    }
                    if roots != watched {
                        watchers.clear();
                        for (index, path) in roots.iter().enumerate() {
                            if let Ok(watcher) = Watcher::start(path, index != 0, worker.clone()) {
                                watchers.push(watcher);
                            }
                        }
                        watched = roots;
                        if !watchers.is_empty() {
                            // Publish only after watching has started, so edits between the
                            // first discovery query and monitor attachment cannot be lost.
                            result = Runner::cancellable(
                                worker.stop.clone(),
                                worker.generation.clone(),
                                request.id,
                            )
                            .and_then(|runner| {
                                super::read_with(&runner, &request.directory, request.limit)
                            });
                        }
                    }
                    if worker.generation.load(Ordering::Acquire) != request.id {
                        continue;
                    }
                    *worker.response.lock().unwrap() = Some((
                        request.id,
                        result,
                        !watched.is_empty()
                            && watchers.len() == watched.len()
                            && watchers.iter().all(Watcher::is_alive),
                    ));
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            })
            .expect("Git worker thread");
        Self {
            inspector,
            block_task: None,
            block_result: None,
            patch_reader,
            patch: None,
            inspection: None,
            shared,
            directory: None,
            snapshot: None,
            error: None,
            loading: false,
            not_repository: false,
            watching: false,
            limit: PAGE,
            last_refresh: None,
        }
    }
    pub fn set_directory(&mut self, directory: Option<&Path>) -> bool {
        if self.directory.as_deref() == directory {
            return false;
        }
        self.directory = directory.map(Path::to_owned);
        self.inspector.clear();
        self.inspection = None;
        self.block_result = None;
        self.close_patch();
        self.snapshot = None;
        self.error = None;
        self.not_repository = false;
        self.limit = PAGE;
        self.refresh();
        true
    }
    pub fn refresh(&mut self) {
        self.last_refresh = Some(Instant::now());
        let id = self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.loading = self.directory.is_some();
        *self.shared.request.lock().unwrap() = self.directory.clone().map(|directory| Request {
            directory,
            limit: self.limit,
            id,
        });
        self.shared.manual.store(true, Ordering::Release);
        let _ = self.shared.signal.try_send(());
    }
    /// Prompts, focus and opening a panel are fallback opportunities, not change signals.
    /// Healthy filesystem monitoring already keeps the snapshot current.
    pub fn refresh_if_needed(&mut self) -> bool {
        if self.directory.is_none()
            || self.loading
            || (self.watching && self.error.is_none())
            || self
                .last_refresh
                .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        self.refresh();
        true
    }
    pub fn more_available(&self) -> bool {
        self.limit < MAX_COMMITS && self.snapshot.as_ref().is_some_and(|s| s.more)
    }
    pub fn more(&mut self) {
        if self.more_available() {
            self.limit = (self.limit + PAGE).min(MAX_COMMITS);
            self.refresh();
        }
    }
    pub fn inspect(&mut self, id: &str) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if !snapshot.commits.iter().any(|c| c.id == id)
            || self
                .inspection
                .as_ref()
                .is_some_and(|i| i.id == id && i.error.is_none())
        {
            return;
        }
        self.inspector.inspect(&snapshot.root, id);
        self.inspection = Some(Inspection {
            id: id.into(),
            data: None,
            error: None,
            loading: true,
        });
    }
    /// Restrict requests to a commit in the active repository's displayed history.
    pub fn open_patch(&mut self, id: &str, path: &str) {
        self.open_file(super::PatchSource::Commit(id.into()), path);
    }
    pub fn open_file(&mut self, source: super::PatchSource, path: &str) -> bool {
        let Some(snapshot) = &self.snapshot else {
            return false;
        };
        let valid = match &source {
            super::PatchSource::Commit(id) => snapshot.commits.iter().any(|c| &c.id == id),
            super::PatchSource::WorkingTree => snapshot.files.iter().any(|f| f.path == path),
        };
        if valid {
            self.request_patch(source, path);
        }
        valid
    }
    /// Restore a previously validated tab, even if the commit is outside the loaded page.
    pub(crate) fn reopen_file(
        &mut self,
        root: &Path,
        source: super::PatchSource,
        path: &str,
    ) -> bool {
        let Some(snapshot) = self
            .snapshot
            .as_ref()
            .filter(|snapshot| snapshot.root == root)
        else {
            return false;
        };
        if source == super::PatchSource::WorkingTree
            && !snapshot.files.iter().any(|f| f.path == path)
        {
            return false;
        }
        self.request_patch(source, path);
        true
    }
    fn request_patch(&mut self, source: super::PatchSource, path: &str) {
        if self
            .patch
            .as_ref()
            .is_some_and(|p| p.source == source && p.path == path && p.error.is_none())
        {
            return;
        }
        let snapshot = self.snapshot.as_ref().unwrap();
        self.patch_reader.read(&snapshot.root, source.clone(), path);
        self.patch = Some(super::PatchResult {
            source,
            path: path.into(),
            data: None,
            error: None,
            loading: true,
        });
    }
    pub fn close_patch(&mut self) {
        self.patch_reader.clear();
        self.patch = None;
    }
    pub fn change_block(
        &mut self,
        ctx: &egui::Context,
        revision: &str,
        id: usize,
        action: super::BlockAction,
    ) -> Result<(), GitError> {
        let busy = || GitError::Command("Wait for a current working-tree diff".into());
        if self.block_task.is_some() || self.loading {
            return Err(busy());
        }
        let snapshot = self.snapshot.as_ref().ok_or_else(busy)?;
        let patch = self
            .patch
            .as_ref()
            .filter(|p| {
                !p.loading && p.error.is_none() && p.source == super::PatchSource::WorkingTree
            })
            .ok_or_else(busy)?;
        let changes = patch
            .data
            .as_ref()
            .and_then(|p| p.changes.as_ref())
            .ok_or_else(busy)?;
        changes.validate(revision, id, action)?;
        let root = snapshot.root.clone();
        let result = BlockResult {
            path: patch.path.clone(),
            revision: revision.into(),
            id,
            action,
            pending: true,
            error: None,
        };
        let task = result.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("git-change-block".into())
            .spawn(move || {
                let result = super::apply_block(&root, &task.path, &task.revision, id, action);
                let _ = tx.send(result);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            })
            .map_err(|e| GitError::Command(e.to_string()))?;
        self.block_task = Some(rx);
        self.block_result = Some(result);
        Ok(())
    }

    fn poll_block(&mut self) -> bool {
        let Some(rx) = &self.block_task else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err(GitError::Cancelled),
            Ok(result) => result,
        };
        self.block_task = None;
        if let Some(status) = self.block_result.as_mut() {
            status.pending = false;
            status.error = result.err().map(|e| format!("{e:?}"));
            self.refresh();
        }
        true
    }

    pub fn poll(&mut self) -> bool {
        let mut updated = self.poll_block();
        if let Some(patch) = self.patch_reader.poll() {
            self.patch = Some(patch);
            updated = true;
        }
        if let Some(inspection) = self.inspector.poll() {
            self.inspection = Some(inspection);
            updated = true;
        }
        let response = self.shared.response.lock().unwrap().take();
        if let Some((id, result, watching)) = response {
            if id != self.shared.generation.load(Ordering::Acquire) {
                return false;
            }
            self.loading = false;
            // A slow completed query is still fresh; fallback cooldown begins
            // when its result is consumed, rather than when it was requested.
            self.last_refresh = Some(Instant::now());
            self.watching = watching;
            match result {
                Ok(snapshot) => {
                    if self.inspection.as_ref().is_some_and(|i| {
                        !snapshot
                            .as_ref()
                            .is_some_and(|s| s.commits.iter().any(|c| c.id == i.id))
                    }) {
                        self.inspector.clear();
                        self.inspection = None;
                    }
                    if self.patch.as_ref().is_some_and(|patch| {
                        !snapshot.as_ref().is_some_and(|next| {
                            self.snapshot
                                .as_ref()
                                .is_some_and(|current| current.root == next.root)
                                && (patch.source != super::PatchSource::WorkingTree
                                    || next.files.iter().any(|file| file.path == patch.path))
                        })
                    }) {
                        self.close_patch();
                    }
                    // Mutable files refresh only when an event/manual repository query
                    // finishes. Repeated UI draws/clicks reuse the current result.
                    if let Some(patch) = self.patch.as_mut()
                        && patch.source == super::PatchSource::WorkingTree
                        && let Some(snapshot) = &snapshot
                    {
                        self.patch_reader
                            .read(&snapshot.root, patch.source.clone(), &patch.path);
                        patch.loading = true;
                    }
                    self.not_repository = snapshot.is_none();
                    self.snapshot = snapshot.map(Arc::new);
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
            return true;
        }
        updated
    }
}
impl Drop for GitClient {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        let _ = self.shared.signal.try_send(());
    }
}
