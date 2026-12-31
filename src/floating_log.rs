//! Local, bounded floating-window incident history. No window titles or session data.
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
};

const MAX_BYTES: u64 = 128 * 1024;
const RECENT: usize = 12;

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub(crate) struct State {
    pub visible: bool,
    pub minimized: bool,
    pub topmost: bool,
    pub cloaked: Option<bool>,
    pub usable: bool,
    pub center_hit: bool,
    pub center_on_main: Option<bool>,
    pub main_topmost: Option<bool>,
    pub moving: bool,
    pub rect_px: [i32; 4],
    pub dpi: u32,
}

#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    Enter,
    Leave,
}

// Keep the existing trigger strings. Only WM_ACTIVATEAPP supplies a direction.
#[derive(Serialize, Clone, Copy, Debug)]
#[serde(tag = "trigger", content = "activation", rename_all = "snake_case")]
pub(crate) enum Trigger {
    Activation(Direction),
    Attach,
    CancelMode,
    Composition,
    Create,
    Display,
    DisplayRecheck,
    Dpi,
    DpiFollowup,
    Layout,
    MoveCancelled,
    MoveEnd,
    OrderCheck,
    Position,
    PreferenceOrEmpty,
    Resume,
    RootCheck,
    Settings,
    Show,
    Size,
    Style,
    WhileEnabled,
}

#[derive(Serialize, Clone, Debug)]
struct Entry {
    time_local: String,
    version: &'static str,
    process: u32,
    event: &'static str,
    #[serde(flatten)]
    trigger: Trigger,
    state: Option<State>,
}

fn now() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: GetLocalTime fills a caller-owned SYSTEMTIME.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

#[derive(Clone)]
pub(crate) struct Log(Arc<Inner>);

struct Inner {
    directory: PathBuf,
    recent: Mutex<VecDeque<Entry>>,
    writer: OnceLock<Option<SyncSender<Entry>>>,
    lost: Arc<AtomicUsize>,
}

fn key() -> egui::Id {
    egui::Id::new("floating-window-log")
}

pub fn enable_diagnostics(ctx: &egui::Context, data_dir: &Path) {
    let log = Log(Arc::new(Inner {
        directory: data_dir.join("diagnostics"),
        recent: Mutex::new(VecDeque::with_capacity(RECENT)),
        writer: OnceLock::new(),
        lost: Default::default(),
    }));
    ctx.data_mut(|d| d.insert_temp(key(), log));
}

impl Log {
    pub fn get(ctx: &egui::Context) -> Option<Self> {
        ctx.data(|d| d.get_temp(key()))
    }

    pub fn record(&self, event: &'static str, trigger: Trigger, state: Option<State>) {
        let entry = Entry {
            time_local: now(),
            version: env!("CARGO_PKG_VERSION"),
            process: std::process::id(),
            event,
            trigger,
            state,
        };
        if let Ok(mut recent) = self.0.recent.lock() {
            if recent.len() >= RECENT {
                recent.pop_front();
            }
            recent.push_back(entry.clone());
        }
        // No file I/O or waiting for the disk in the native window procedure.
        let tx = self.0.writer.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(32);
            let dir = self.0.directory.clone();
            let lost = self.0.lost.clone();
            std::thread::Builder::new()
                .name("floating-log".into())
                .spawn(move || {
                    for entry in rx {
                        if append(&dir, &entry).is_err() {
                            lost.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                })
                .ok()
                .map(|_| tx)
        });
        if tx.as_ref().is_none_or(|tx| tx.try_send(entry).is_err()) {
            self.0.lost.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn report(&self, enabled: bool, current: Option<State>) -> serde_json::Value {
        let recent = self.0.recent.lock().ok().map(|v| v.clone());
        serde_json::json!({"enabled":enabled,"current":current,"recent":recent,
            "missed_writes":self.0.lost.load(Ordering::Relaxed)})
    }
}

fn append(dir: &Path, entry: &Entry) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = dir.join("floating.log");
    let mut line = serde_json::to_vec(entry)?;
    line.push(b'\n');
    if let Ok(meta) = fs::metadata(&file)
        && meta.len().saturating_add(line.len() as u64) > MAX_BYTES
    {
        fs::rename(&file, dir.join("floating.previous.log"))?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_adds_direction_without_changing_the_trigger_or_recording_handles() {
        let dir = tempfile::tempdir().unwrap();
        for direction in [Direction::Enter, Direction::Leave] {
            let entry = Entry {
                time_local: now(),
                version: "test",
                process: 1,
                event: "possibly_covered",
                trigger: Trigger::Activation(direction),
                state: Some(State {
                    center_on_main: Some(true),
                    main_topmost: Some(false),
                    ..Default::default()
                }),
            };
            append(dir.path(), &entry).unwrap();
        }
        let log = fs::read_to_string(dir.path().join("floating.log")).unwrap();
        assert_eq!(log.lines().count(), 2);
        for (line, direction) in log.lines().zip(["enter", "leave"]) {
            let event: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["trigger"], "activation");
            assert_eq!(event["activation"], direction);
            assert_eq!(event["state"]["center_on_main"], true);
            assert_eq!(event["state"]["main_topmost"], false);
            assert!(!line.contains("hwnd"));
        }
    }

    #[test]
    fn incident_files_rotate_and_the_report_keeps_only_recent_typed_events() {
        let root = tempfile::tempdir().unwrap();
        let first = Entry {
            time_local: now(),
            version: "test",
            process: 1,
            event: "recovery",
            trigger: Trigger::Show,
            state: Some(State::default()),
        };
        let file = root.path().join("floating.log");
        for _ in 0..2 {
            fs::write(&file, vec![0; MAX_BYTES as usize]).unwrap();
            append(root.path(), &first).unwrap();
            assert_eq!(
                fs::metadata(root.path().join("floating.previous.log"))
                    .unwrap()
                    .len(),
                MAX_BYTES
            );
            assert!(fs::metadata(&file).unwrap().len() < MAX_BYTES);
        }
        let ctx = egui::Context::default();
        // Block only the test log directory. Diagnostic capture must remain available.
        enable_diagnostics(&ctx, &file);
        let log = Log::get(&ctx).unwrap();
        for i in 0..RECENT + 3 {
            log.record(
                "recovered",
                Trigger::Position,
                Some(State {
                    dpi: i as u32,
                    ..Default::default()
                }),
            );
        }
        let report = log.report(true, None);
        assert_eq!(report["recent"].as_array().unwrap().len(), RECENT);
        let first = &report["recent"][0];
        assert_eq!(first["state"]["dpi"], 3);
        assert_eq!(first["trigger"], "position");
        assert!(first.get("activation").is_none());
        for field in ["center_on_main", "main_topmost"] {
            assert_eq!(first["state"].get(field), Some(&serde_json::Value::Null));
        }
        assert!(!report.to_string().contains("floating.log"));
    }
}
