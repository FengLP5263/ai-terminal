//! Close only owned sessions without blocking the native window thread.
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};

const MAX_CLOSERS: usize = 4;

#[cfg(test)]
thread_local! {
    static FAIL_NEXT_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn fail_next_shutdown_worker_start() {
    FAIL_NEXT_START.set(true);
}

/// Saving owns only the metadata snapshot. Live resources remain with App
/// until this task has reported success.
pub struct SaveTask(Receiver<Result<(), String>>);

impl SaveTask {
    pub fn start(
        save: impl FnOnce() -> Result<(), String> + Send + 'static,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("session-save".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(save))
                    .unwrap_or_else(|_| Err("Session settings could not be saved".into()));
                let _ = tx.send(result);
                wake();
            })?;
        Ok(Self(rx))
    }

    pub fn poll(&self) -> Option<Result<(), String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Save worker stopped unexpectedly".into())),
        }
    }
}

pub struct ShutdownTask {
    result: Receiver<Result<(), String>>,
    done: Arc<AtomicUsize>,
    total: usize,
}

impl ShutdownTask {
    pub fn start<T: Send + 'static>(
        items: Vec<T>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        Self::start_with(|| items, wake)
    }

    /// Take ownership of live resources only after the coordinator has started.
    pub fn start_with<T: Send + 'static>(
        take_items: impl FnOnce() -> Vec<T>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        #[cfg(test)]
        if FAIL_NEXT_START.replace(false) {
            return Err(std::io::Error::other(
                "injected shutdown worker start failure",
            ));
        }
        let done = Arc::new(AtomicUsize::new(0));
        let completed = done.clone();
        let (result_tx, result) = mpsc::channel();
        // Wait for the payload on a bounded channel so starting the coordinator
        // never waits for a terminal or its child process.
        let (work_tx, work_rx) = mpsc::sync_channel::<Vec<T>>(1);
        std::thread::Builder::new()
            .name("session-shutdown".into())
            .spawn(move || {
                let Ok(items) = work_rx.recv() else {
                    return;
                };
                let total = items.len();
                let queue = Arc::new(Mutex::new(VecDeque::from(items)));
                let mut workers = Vec::new();
                for index in 0..total.min(MAX_CLOSERS - 1) {
                    let queue = queue.clone();
                    let done = completed.clone();
                    let wake = wake.clone();
                    if let Ok(worker) = std::thread::Builder::new()
                        .name(format!("session-close-{index}"))
                        .spawn(move || close_items(queue, done, wake))
                    {
                        workers.push(worker);
                    }
                }
                let mut saved = Ok(());
                // If thread creation failed, the coordinator finishes remaining jobs.
                close_items(queue, completed, wake.clone());
                for worker in workers {
                    if worker.join().is_err() && saved.is_ok() {
                        saved = Err("A session could not be closed cleanly".into());
                    }
                }
                let _ = result_tx.send(saved);
                wake();
            })?;
        let items = take_items();
        let total = items.len();
        work_tx
            .send(items)
            .map_err(|_| std::io::Error::other("shutdown worker unavailable"))?;
        Ok(Self {
            result,
            done,
            total,
        })
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.done.load(Ordering::Relaxed), self.total)
    }

    pub fn poll(&self) -> Option<Result<(), String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("Shutdown worker stopped unexpectedly".into()))
            }
        }
    }
}

fn close_items<T>(
    queue: Arc<Mutex<VecDeque<T>>>,
    done: Arc<AtomicUsize>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    loop {
        let item = queue
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pop_front();
        let Some(item) = item else { return };
        drop(item);
        done.fetch_add(1, Ordering::Relaxed);
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct BlockingResource {
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }
    impl Drop for BlockingResource {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            let _ = self.release.recv_timeout(Duration::from_secs(5));
        }
    }

    #[test]
    fn blocked_cleanup_does_not_block_the_caller_or_report_completion_early() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let task = ShutdownTask::start(
            vec![BlockingResource {
                entered: entered_tx,
                release: release_rx,
            }],
            Arc::new(|| {}),
        )
        .unwrap();
        entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(task.progress(), (0, 1));
        assert!(task.poll().is_none());
        release_tx.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = task.poll() {
                assert!(result.is_ok());
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(task.progress(), (1, 1));
    }

    #[test]
    fn saving_errors_are_reported_without_owning_resources() {
        let task = SaveTask::start(|| Err("save failed".into()), Arc::new(|| {})).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = task.poll() {
                assert_eq!(result.unwrap_err(), "save failed");
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
}
