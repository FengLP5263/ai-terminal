mod http;
mod install;
mod package;
mod release;
#[cfg(test)]
mod tests;

pub use install::{Install, Staged};
use semver::Version;
use std::{
    io,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
const CHECK_RETRIES: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(15 * 60),
];

#[derive(Clone)]
pub enum Source {
    Remote,
    #[cfg(feature = "update-preview")]
    Preview {
        archive: std::path::PathBuf,
        version: Version,
        apply: bool,
    },
}

impl Source {
    pub fn from_args(_args: &[String], _isolated: bool) -> io::Result<Self> {
        #[cfg(feature = "update-preview")]
        if let Some(pair) = _args
            .windows(2)
            .find(|pair| pair[0] == "--update-preview-archive")
        {
            if !_isolated {
                return Err(io::Error::other(
                    "Update preview requires an isolated --data-dir",
                ));
            }
            let version = _args
                .windows(2)
                .find(|pair| pair[0] == "--update-preview-version")
                .and_then(|pair| Version::parse(&pair[1]).ok())
                .ok_or_else(|| io::Error::other("Update preview requires a package version"))?;
            return Ok(Self::Preview {
                archive: std::path::Path::new(&pair[1]).canonicalize()?,
                version,
                apply: _args.iter().any(|arg| arg == "--apply-update-preview"),
            });
        }
        Ok(Self::Remote)
    }
}

#[derive(Clone)]
enum Payload {
    Remote(release::Release),
    #[cfg(feature = "update-preview")]
    Local(std::path::PathBuf),
}
#[derive(Clone)]
pub struct Offer {
    pub version: Version,
    notes: release::Notes,
    payload: Payload,
}
impl Offer {
    pub fn notes(&self, locale: crate::i18n::Locale) -> &str {
        match locale {
            crate::i18n::Locale::ZhCn => &self.notes.zh_cn,
            crate::i18n::Locale::En => &self.notes.en,
        }
    }

    fn discover(source: Source, current: &Version) -> io::Result<Option<Self>> {
        match source {
            Source::Remote => release::check(current).map(|offer| {
                offer.map(|release| Self {
                    version: release.version.clone(),
                    notes: release.notes.clone(),
                    payload: Payload::Remote(release),
                })
            }),
            #[cfg(feature = "update-preview")]
            Source::Preview {
                archive, version, ..
            } => Ok((&version > current).then(|| Self {
                version,
                notes: release::Notes {
                    zh_cn: "右侧文件面板支持按文件名和路径搜索。".into(),
                    en: "Search the Files tab by name or path.".into(),
                },
                payload: Payload::Local(archive),
            })),
        }
    }
    fn incomplete(&self) -> bool {
        matches!(&self.payload, Payload::Remote(release) if release.incomplete)
    }

    pub fn package_bytes(&self) -> Option<usize> {
        match &self.payload {
            Payload::Remote(release) => Some(release.size()),
            #[cfg(feature = "update-preview")]
            Payload::Local(_) => None,
        }
    }

    fn prepare(self, install: Install, progress: &Mutex<DownloadProgress>) -> io::Result<Staged> {
        let bytes = match &self.payload {
            Payload::Remote(release) => release.download(|source, received, total| {
                if let Ok(mut progress) = progress.lock() {
                    progress.report(source, received, total);
                }
            })?,
            #[cfg(feature = "update-preview")]
            Payload::Local(archive) => {
                use std::io::Read as _;
                let mut bytes = Vec::new();
                std::fs::File::open(archive)?
                    .take(package::MAX_ARCHIVE_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() > package::MAX_ARCHIVE_BYTES {
                    return Err(io::Error::other(
                        "The preview package exceeds its size limit",
                    ));
                }
                bytes
            }
        };
        if let Ok(mut progress) = progress.lock() {
            progress.verifying = true;
            progress.received = bytes.len();
            progress.total = bytes.len();
        }
        install.stage(self.version, bytes)
    }
}

/// Progress contains only a fixed source label and byte counts.
#[derive(Clone, Debug)]
pub struct DownloadProgress {
    pub source: &'static str,
    pub received: usize,
    pub total: usize,
    pub verifying: bool,
    began: Instant,
}

impl Default for DownloadProgress {
    fn default() -> Self {
        Self {
            source: "",
            received: 0,
            total: 0,
            verifying: false,
            began: Instant::now(),
        }
    }
}

impl DownloadProgress {
    fn report(&mut self, source: &'static str, received: usize, total: usize) {
        if source != self.source || received < self.received {
            self.began = Instant::now();
        }
        self.source = source;
        self.received = received.min(total);
        self.total = total;
    }

    pub fn bytes_per_second(&self) -> f64 {
        self.received as f64 / self.began.elapsed().as_secs_f64().max(0.1)
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.received as f32 / self.total as f32
        }
    }
}

enum Task {
    Check(Receiver<io::Result<Option<Offer>>>),
    Prepare(Receiver<io::Result<Staged>>, Arc<Mutex<DownloadProgress>>),
}

type Discover = fn(Source, &Version) -> io::Result<Option<Offer>>;

pub struct Updater {
    install: Install,
    source: Source,
    pub current: Version,
    pub offer: Option<Offer>,
    pub error: Option<String>,
    pub open: bool,
    next_check: Instant,
    retry_step: usize,
    task: Option<Task>,
    staged: Option<(Offer, Staged)>,
    restart_requested: bool,
    activate: bool,
    restart: SyncSender<Staged>,
}

impl Updater {
    pub fn new(
        install: Install,
        source: Source,
        current: Version,
        activate: bool,
        restart: SyncSender<Staged>,
    ) -> Self {
        Self {
            install,
            source,
            current,
            activate,
            restart,
            offer: None,
            error: None,
            open: false,
            next_check: Instant::now(),
            retry_step: 0,
            task: None,
            staged: None,
            restart_requested: false,
        }
    }

    /// Files are fully verified before the app begins saving and closing sessions.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        self.poll_at(ctx, Instant::now(), Offer::discover)
    }

    pub fn check_now(&mut self, ctx: &egui::Context) {
        if self.task.is_none() && !self.restart_requested {
            self.next_check = Instant::now();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    fn schedule_retry(&mut self, now: Instant) {
        self.next_check = now + CHECK_RETRIES[self.retry_step];
        self.retry_step = (self.retry_step + 1).min(CHECK_RETRIES.len() - 1);
    }

    fn poll_at(&mut self, ctx: &egui::Context, now: Instant, discover: Discover) -> bool {
        if self.restart_requested {
            return true;
        }
        match self.task.as_ref() {
            Some(Task::Check(receiver)) => match receiver.try_recv() {
                Ok(offer) => {
                    self.task = None;
                    match offer {
                        // One reachable mirror may still advertise an older release.
                        Ok(Some(ref offer))
                            if offer.incomplete()
                                && self
                                    .offer
                                    .as_ref()
                                    .is_some_and(|known| known.version > offer.version) =>
                        {
                            self.schedule_retry(now);
                        }
                        Ok(offer) => {
                            if offer.as_ref().is_some_and(Offer::incomplete) {
                                self.schedule_retry(now);
                            } else {
                                self.next_check = now + CHECK_INTERVAL;
                                self.retry_step = 0;
                            }
                            let offer = match &self.staged {
                                Some((verified, _))
                                    if offer
                                        .as_ref()
                                        .is_none_or(|offer| offer.version < verified.version) =>
                                {
                                    Some(verified.clone())
                                }
                                _ => offer,
                            };
                            let changed = offer.as_ref().map(|offer| &offer.version)
                                != self.offer.as_ref().map(|offer| &offer.version);
                            if changed {
                                self.error = None;
                            }
                            self.offer = offer;
                            self.open &= self.offer.is_some();
                            #[cfg(feature = "update-preview")]
                            if let Source::Preview { apply, .. } = self.source
                                && self.offer.is_some()
                                && changed
                            {
                                self.open = true;
                                if apply {
                                    self.start(ctx);
                                }
                            }
                        }
                        Err(_) => self.schedule_retry(now),
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.task = None;
                    self.schedule_retry(now);
                }
                Err(TryRecvError::Empty) => {}
            },
            Some(Task::Prepare(receiver, _)) => match receiver.try_recv() {
                Ok(Ok(staged)) => {
                    self.task = None;
                    self.staged = self.offer.clone().map(|offer| (offer, staged));
                    // Downloads never grant permission to terminate a running CLI.
                    // Only the isolated explicit auto-apply probe is exempt.
                    #[cfg(feature = "update-preview")]
                    if matches!(self.source, Source::Preview { apply: true, .. }) {
                        self.restart_requested = true;
                    }
                    if self.restart_requested {
                        return true;
                    }
                }
                Ok(Err(error)) => {
                    self.task = None;
                    self.error = Some(error.to_string());
                    self.open = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.task = None;
                    self.error = Some("Update worker stopped".into());
                }
                Err(TryRecvError::Empty) => {}
            },
            None if now >= self.next_check => {
                let current = self.current.clone();
                let source = self.source.clone();
                if let Ok(receiver) = background(ctx, move || discover(source, &current)) {
                    self.task = Some(Task::Check(receiver));
                } else {
                    self.schedule_retry(now);
                }
            }
            None => {}
        }
        if self.task.is_none() {
            ctx.request_repaint_after(self.next_check.saturating_duration_since(now));
        }
        false
    }

    pub fn start(&mut self, ctx: &egui::Context) {
        if self.ready() || matches!(self.task, Some(Task::Prepare(..))) {
            return;
        }
        let Some(offer) = self.offer.clone() else {
            return;
        };
        let install = self.install.clone();
        let progress = Arc::new(Mutex::new(DownloadProgress::default()));
        let report = progress.clone();
        self.error = None;
        match background(ctx, move || offer.prepare(install, &report)) {
            Ok(receiver) => self.task = Some(Task::Prepare(receiver, progress)),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn progress(&self) -> Option<DownloadProgress> {
        match &self.task {
            Some(Task::Prepare(_, progress)) => progress.lock().ok().map(|p| p.clone()),
            _ => None,
        }
    }

    pub fn ready(&self) -> bool {
        self.staged
            .as_ref()
            .zip(self.offer.as_ref())
            .is_some_and(|((verified, _), offer)| offer.version == verified.version)
    }

    pub fn request_restart(&mut self, ctx: &egui::Context) {
        if self.ready() {
            self.restart_requested = true;
            self.open = false;
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }

    pub fn complete_shutdown(&mut self) {
        if std::mem::take(&mut self.restart_requested)
            && let Some((_, staged)) = self.staged.take()
        {
            let _ = self.restart.try_send(staged);
        }
    }

    pub fn cancel_shutdown(&mut self) -> bool {
        let requested = std::mem::take(&mut self.restart_requested);
        if requested {
            self.open = true;
        }
        requested
    }

    /// No error strings, paths, URLs or release text enter diagnostics.
    pub fn diagnostic_state(&self) -> &'static str {
        if self.ready() {
            "ready"
        } else if matches!(self.task, Some(Task::Prepare(..))) {
            "downloading"
        } else if self.error.is_some() {
            "error"
        } else if self.offer.is_some() {
            "available"
        } else if matches!(self.task, Some(Task::Check(..))) {
            "checking"
        } else {
            "idle"
        }
    }

    pub fn first_frame(&mut self, ctx: &egui::Context, frame: u64) -> io::Result<()> {
        if self.activate && frame < 2 {
            ctx.request_repaint();
            return Ok(());
        }
        if std::mem::take(&mut self.activate) {
            self.install.activate(&self.current)?;
        }
        Ok(())
    }
}

fn background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Receiver<T>> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("app-update".into())
        .spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        })?;
    Ok(receiver)
}
