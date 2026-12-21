//! Transient, opt-in clipboard previews. The terminal never owns the CLI's actual attachments.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};

use egui::{ColorImage, TextureHandle};
use egui_term::{ImagePasteSource, RenderableContent};

mod cache;
mod draft;
use crate::model::Agent;
use cache::{PreparedPreview, PreviewTexture};
pub use draft::composer_matches;
use draft::{Draft, FileRegion};

const MAX_EDGE: u32 = 2560;
const MAX_SOURCE_PIXELS: u64 = 32_000_000;
const PASTE_TIMEOUT: Duration = Duration::from_secs(15);
// Cold Codex startup may briefly replace the recognized editor with a blank
// TUI. Do not discard a captured first image while acknowledgement is hidden.
const STARTUP_PASTE_TIMEOUT: Duration = Duration::from_secs(45);
const STARTUP_BASELINE_GRACE: Duration = Duration::from_secs(2);
const REMOVAL_SETTLE: Duration = Duration::from_millis(40);
// A single bounded grace period for the ConPTY resize / TUI repaint caused by
// showing the strip, or a temporary incomplete composer snapshot.
const REDRAW_SETTLE: Duration = Duration::from_millis(280);
// Windows CF_HDROP itself bounds a single file list to 1,024 paths.
// This bounds concurrent decode work, not how many attachments are retained.
const FILE_DECODE_QUEUE: usize = 1024;
const FILE_DECODE_WORKERS: usize = 2;
pub const ROW_HEIGHT: f32 = 72.0;

struct FilePreviewRequest {
    path: PathBuf,
    reply: SyncSender<Option<PreparedPreview>>,
    context: egui::Context,
    alive: Weak<()>,
}

struct FileDecode {
    receiver: Receiver<Option<PreparedPreview>>,
    // Dropping the slot cancels queued, not-yet-started file reads.
    _alive: Arc<()>,
}

fn file_preview_pool(
    decode: fn(&Path) -> Option<PreparedPreview>,
) -> Option<SyncSender<FilePreviewRequest>> {
    let (sender, receiver) = mpsc::sync_channel::<FilePreviewRequest>(FILE_DECODE_QUEUE);
    let receiver = Arc::new(Mutex::new(receiver));
    let mut workers = 0;
    for index in 0..FILE_DECODE_WORKERS {
        let receiver = receiver.clone();
        if std::thread::Builder::new()
            .name(format!("pasted-file-preview-{index}"))
            .spawn(move || {
                loop {
                    // Only hold the lock when taking a job, never during file IO or decoding.
                    let request = receiver.lock().ok().and_then(|rx| rx.recv().ok());
                    let Some(request) = request else {
                        break;
                    };
                    if request.alive.strong_count() == 0 {
                        continue;
                    }
                    let image = decode(&request.path);
                    if request.reply.send(image).is_ok() {
                        request.context.request_repaint();
                    }
                }
            })
            .is_ok()
        {
            workers += 1;
        }
    }
    (workers > 0).then_some(sender)
}

fn decode_file(path: &Path) -> Option<PreparedPreview> {
    crate::project_media::read_pasted_image(path, MAX_EDGE)
        .ok()
        .and_then(|image| PreparedPreview::new(Arc::unwrap_or_clone(image.pixels)))
}

fn queue_file_preview(ctx: &egui::Context, path: PathBuf) -> Option<FileDecode> {
    static WORKER: OnceLock<Option<SyncSender<FilePreviewRequest>>> = OnceLock::new();
    let worker = WORKER
        .get_or_init(|| file_preview_pool(decode_file))
        .as_ref()?;
    let (reply, receiver) = mpsc::sync_channel(1);
    let alive = Arc::new(());
    worker
        .try_send(FilePreviewRequest {
            path,
            reply,
            context: ctx.clone(),
            alive: Arc::downgrade(&alive),
        })
        .ok()?;
    Some(FileDecode {
        receiver,
        _alive: alive,
    })
}

struct BoundImage {
    label: u64,
    texture: PreviewTexture,
}

struct FileIdentity {
    path: String,
    occurrence: usize,
}

struct BoundFile {
    identity: FileIdentity,
    position: usize,
    texture: PreviewTexture,
}

struct PendingImage {
    texture: Option<PreviewTexture>,
    // A brief, bounded retry only for the exact user-pasted clipboard sequence.
    retry: Option<(u32, Instant, u8)>,
    decoded: Option<FileDecode>,
    file_waiting: bool,
    file: Option<FileIdentity>,
    // A visible literal path is not a candidate native attachment, even
    // while its file decoder is still running.
    file_confirmed: bool,
}

#[derive(Default)]
pub struct Previews {
    items: VecDeque<BoundImage>,
    files: VecDeque<BoundFile>,
    file_removal: Option<(Vec<bool>, Instant)>,
    pending: VecDeque<PendingImage>,
    pending_until: Option<Instant>,
    pending_hard_until: Option<Instant>,
    startup_seen_at: Option<Instant>,
    draft: Option<Draft>,
    removal_candidate: Option<(Vec<u64>, Instant)>,
    unknown_until: Option<Instant>,
    layout_settle_until: Option<Instant>,
    layout_reserved: bool,
    last_grid: Option<(u16, u16)>,
    visible: bool,
    expanded: Option<egui::TextureId>,
    expanded_texture: Option<(egui::TextureId, TextureHandle)>,
}

impl Previews {
    pub fn len(&self) -> usize {
        self.items.len() + self.files.len() + self.pending.len()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn has_texture(&self) -> bool {
        !self.items.is_empty()
            || !self.files.is_empty()
            || self.pending.iter().any(|p| p.texture.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.files.is_empty() && self.pending.is_empty()
    }

    pub fn has_visible(&self) -> bool {
        self.visible && (!self.items.is_empty() || !self.files.is_empty())
    }

    /// Called with the actual UI reservation before TerminalView may resize.
    /// No periodic wake is scheduled by a stable layout.
    pub fn set_layout_reserved(&mut self, reserved: bool) {
        if self.layout_reserved != reserved {
            self.layout_reserved = reserved;
            self.layout_settle_until = Some(Instant::now() + REDRAW_SETTLE);
        }
    }

    pub fn expanded(&self) -> bool {
        self.expanded.is_some()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn close_expanded(&mut self) {
        self.expanded = None;
        self.expanded_texture = None;
    }

    fn texture(ctx: &egui::Context, image: ColorImage) -> Option<PreviewTexture> {
        PreparedPreview::new(image).map(|image| image.upload(ctx))
    }

    /// Observe the exact input selected by TerminalView before it is forwarded.
    pub fn observe_paste(
        &mut self,
        ctx: &egui::Context,
        agent: Agent,
        content: &RenderableContent,
        source: ImagePasteSource<'_>,
    ) -> bool {
        match source {
            ImagePasteSource::Clipboard => self.capture(ctx, agent, content),
            ImagePasteSource::Files(paths) => self.capture_files(ctx, agent, content, paths),
        }
    }

    fn capture_files(
        &mut self,
        ctx: &egui::Context,
        agent: Agent,
        content: &RenderableContent,
        paths: &[String],
    ) -> bool {
        let images: Vec<_> = paths
            .iter()
            .map(Path::new)
            .filter(|path| path.is_absolute() && crate::project_media::image_path(path))
            .take(draft::MAX_MARKERS)
            .collect();
        if images.is_empty() || !self.prepare_capture(ctx, agent, content) {
            return false;
        }
        let first_fresh = agent == Agent::Codex
            && content.history_size == 0
            && self.is_empty()
            && self.draft.as_ref().is_some_and(|d| d.markers.is_empty());
        let region = Draft::read(agent, content).map(|d| FileRegion::read(&d, content));
        if self.pending.len() + images.len() > draft::MAX_MARKERS {
            return false;
        }
        for path in images {
            let path = path.to_string_lossy().into_owned();
            let count = region.as_ref().map_or(0, |r| r.positions(&path).len());
            let occurrence = self
                .pending
                .iter()
                .filter_map(|p| p.file.as_ref())
                .filter(|f| f.path.eq_ignore_ascii_case(&path))
                .map(|f| f.occurrence + 1)
                .max()
                .unwrap_or(0)
                .max(count);
            self.stage(ctx, None);
            if let Some(slot) = self.pending.back_mut() {
                slot.decoded = queue_file_preview(ctx, PathBuf::from(&path));
                slot.file_waiting = slot.decoded.is_none();
                slot.file = Some(FileIdentity { path, occurrence });
            }
        }
        if first_fresh && !self.pending.is_empty() {
            self.pending_hard_until = Some(Instant::now() + STARTUP_PASTE_TIMEOUT);
        }
        true
    }

    /// Called only for an explicitly routed image paste, never on a timer.
    /// The pre-paste draft is the baseline; never assume forwarding means acceptance.
    pub fn capture(
        &mut self,
        ctx: &egui::Context,
        agent: Agent,
        content: &RenderableContent,
    ) -> bool {
        if !self.prepare_capture(ctx, agent, content) {
            return false;
        }
        let first_fresh = agent == Agent::Codex
            && content.history_size == 0
            && self.pending.is_empty()
            && self.items.is_empty()
            && self.draft.as_ref().is_some_and(|d| d.markers.is_empty());
        let sequence = clipboard_sequence();
        let image = clipboard_image();
        let unchanged = sequence == clipboard_sequence();
        let retry = if image.is_none() && unchanged {
            sequence.map(|seq| (seq, Instant::now() + Duration::from_millis(30), 3))
        } else {
            None
        };
        if !self.stage(ctx, if unchanged { image } else { None }) {
            return false;
        }
        if first_fresh && self.pending.len() == 1 {
            self.pending_hard_until = Some(Instant::now() + STARTUP_PASTE_TIMEOUT);
        }
        if let Some(slot) = self.pending.back_mut() {
            slot.retry = retry;
        }
        if retry.is_some() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        true
    }

    fn prepare_capture(
        &mut self,
        ctx: &egui::Context,
        agent: Agent,
        content: &RenderableContent,
    ) -> bool {
        if content.display_offset != 0 {
            return false;
        }
        if let Some(current) = Draft::read(agent, content) {
            if self.draft.is_none() || self.is_empty() {
                self.reconcile_draft(ctx, agent, current);
            } else {
                self.reconcile(ctx, agent, content);
            }
        } else if self.draft.is_none() || self.is_empty() {
            if let Some(baseline) = Draft::startup_baseline(agent, content) {
                self.reconcile_draft(ctx, agent, baseline);
            } else if !(self
                .startup_seen_at
                .is_some_and(|t| t.elapsed() <= STARTUP_BASELINE_GRACE)
                && self.draft.as_ref().is_some_and(|d| d.markers.is_empty())
                && Draft::fresh_viewport_without_markers(agent, content))
            {
                return false;
            }
        }
        self.startup_seen_at = None;
        // Preserve confirmed identities through partial redraws.
        true
    }

    fn stage(&mut self, ctx: &egui::Context, image: Option<ColorImage>) -> bool {
        if self.pending.len() >= draft::MAX_MARKERS {
            // Keep the already staged images intact at the structural bound.
            return false;
        }
        self.pending.push_back(PendingImage {
            texture: image.and_then(|img| Self::texture(ctx, img)),
            retry: None,
            decoded: None,
            file_waiting: false,
            file: None,
            file_confirmed: false,
        });
        let until = Instant::now() + PASTE_TIMEOUT;
        self.pending_until = Some(until);
        ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
        true
    }

    /// Reuse the already-rendered viewport. No scans of scrollback or extra PTY locks.
    pub fn reconcile(&mut self, ctx: &egui::Context, agent: Agent, content: &RenderableContent) {
        if self.is_empty() {
            if agent == Agent::Codex
                && self.draft.is_none()
                && content.history_size == 0
                && let Some(d) = Draft::read(agent, content)
            {
                self.startup_seen_at = d.markers.is_empty().then(Instant::now);
                self.draft = Some(d);
            }
            return;
        }
        let size: egui_term::WindowSize = content.terminal_size.into();
        let grid = (size.num_cols, size.num_lines);
        if let Some(previous) = self.last_grid.replace(grid)
            && previous != grid
        {
            self.layout_settle_until = Some(Instant::now() + REDRAW_SETTLE);
        }
        self.retry_pending(ctx);
        if content.display_offset != 0 {
            // History is never the live draft; hide immediately and do not
            // carry a transient grace period into a scrollback view.
            if self.visible {
                self.visible = false;
                self.close_expanded();
                ctx.request_repaint();
            }
            self.unknown_until = None;
            self.removal_candidate = None;
            self.file_removal = None;
            self.expire_pending_unseen(ctx);
            return;
        }
        let Some(current) = Draft::read(agent, content) else {
            self.removal_candidate = None;
            self.file_removal = None;
            self.expire_pending_unseen(ctx);
            if self.has_visible() {
                let now = Instant::now();
                let until = *self.unknown_until.get_or_insert(now + REDRAW_SETTLE);
                if now < until {
                    // Keeping the confirmed thumbnails and reserved geometry
                    // avoids a resize -> missing draft -> resize feedback loop.
                    ctx.request_repaint_after(until - now);
                    return;
                }
                self.visible = false;
                self.close_expanded();
                ctx.request_repaint();
            }
            return;
        };
        self.unknown_until = None;
        // A partial TUI redraw can briefly contain an empty prompt between
        // two still-painted borders. Confirm removals once, then stop waking.
        if let Some(previous) = &self.draft
            && previous.markers.len() > current.markers.len()
        {
            let ids = current.ids();
            let now = Instant::now();
            let until = match &self.removal_candidate {
                Some((candidate, until)) if *candidate == ids => *until,
                _ => {
                    let until = (now + REMOVAL_SETTLE).max(self.layout_settle_until.unwrap_or(now));
                    self.removal_candidate = Some((ids, until));
                    until
                }
            };
            if now < until {
                ctx.request_repaint_after(until - now);
                return;
            }
        }
        self.reconcile_file_paths(ctx, &current, content);
        self.reconcile_draft(ctx, agent, current);
    }

    fn reconcile_file_paths(
        &mut self,
        ctx: &egui::Context,
        draft: &Draft,
        content: &RenderableContent,
    ) {
        if self.files.is_empty() && !self.pending.iter().any(|p| p.file.is_some()) {
            return;
        }
        let region = FileRegion::read(draft, content);
        let present: Vec<_> = self
            .files
            .iter_mut()
            .map(|file| {
                let pos = region
                    .positions(&file.identity.path)
                    .get(file.identity.occurrence)
                    .copied();
                if let Some(pos) = pos {
                    file.position = pos;
                }
                pos.is_some()
            })
            .collect();
        if present.iter().any(|&exists| !exists) {
            let now = Instant::now();
            let until = match &self.file_removal {
                Some((candidate, until)) if *candidate == present => *until,
                _ => {
                    let until = (now + REMOVAL_SETTLE).max(self.layout_settle_until.unwrap_or(now));
                    self.file_removal = Some((present.clone(), until));
                    until
                }
            };
            if now >= until {
                let mut present = present.into_iter();
                self.files.retain(|_| present.next().unwrap_or(false));
                self.file_removal = None;
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(until - now);
            }
        } else {
            self.file_removal = None;
        }
        // A file may become a native attachment or remain a literal path.
        // Acknowledge an exact new occurrence before matching native markers.
        let mut index = 0;
        while index < self.pending.len() {
            let matched = self.pending[index]
                .file
                .as_ref()
                .and_then(|file| region.positions(&file.path).get(file.occurrence).copied());
            if let Some(position) = matched {
                self.pending[index].file_confirmed = true;
                if self.pending[index].decoded.is_some() || self.pending[index].file_waiting {
                    index += 1;
                    continue;
                }
                let pending = self.pending.remove(index).unwrap();
                if let (Some(identity), Some(texture)) = (pending.file, pending.texture) {
                    self.files.push_back(BoundFile {
                        identity,
                        position,
                        texture,
                    });
                    ctx.request_repaint();
                }
            } else {
                index += 1;
            }
        }
        if self.pending.is_empty() {
            self.clear_pending();
        }
    }

    fn retry_pending(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut decode_progress = false;
        for slot in &mut self.pending {
            if slot.file_waiting
                && let Some(file) = &slot.file
            {
                slot.decoded = queue_file_preview(ctx, PathBuf::from(&file.path));
                slot.file_waiting = slot.decoded.is_none();
            }
            if let Some(decoded) = &slot.decoded {
                match decoded.receiver.try_recv() {
                    Ok(image) => {
                        decode_progress = true;
                        slot.decoded = None;
                        slot.texture = image.map(|image| image.upload(ctx));
                    }
                    Err(TryRecvError::Disconnected) => {
                        decode_progress = true;
                        slot.decoded = None;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            let Some((sequence, at, remaining)) = slot.retry else {
                continue;
            };
            if clipboard_sequence() != Some(sequence) {
                slot.retry = None;
                continue;
            }
            if now < at {
                ctx.request_repaint_after(at - now);
                continue;
            }
            slot.retry = None;
            let image = clipboard_image();
            if clipboard_sequence() != Some(sequence) {
                continue;
            }
            if let Some(texture) = image.and_then(|image| Self::texture(ctx, image)) {
                slot.texture = Some(texture);
            } else if remaining > 1 {
                let delay = Duration::from_millis(35);
                slot.retry = Some((sequence, now + delay, remaining - 1));
                ctx.request_repaint_after(delay);
            }
        }
        if decode_progress
            && self
                .pending
                .iter()
                .any(|slot| slot.decoded.is_some() || slot.file_waiting)
        {
            let until = now + PASTE_TIMEOUT;
            self.pending_until = Some(until);
            ctx.request_repaint_after(PASTE_TIMEOUT);
        }
    }

    fn clear_pending(&mut self) {
        self.pending.clear();
        self.pending_until = None;
        self.pending_hard_until = None;
    }
    fn clear_native_pending(&mut self) {
        self.pending.retain(|slot| slot.file_confirmed);
        if self.pending.is_empty() {
            self.clear_pending();
        }
    }
    fn expire_pending_known(&mut self) {
        if self.pending_until.is_some_and(|t| Instant::now() >= t) {
            self.clear_pending();
        }
    }
    fn expire_pending_unseen(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let deadline = self.pending_hard_until.or(self.pending_until);
        if let Some(t) = deadline {
            if now >= t {
                self.clear_pending();
            } else if self.pending_until.is_some_and(|soft| now >= soft) {
                ctx.request_repaint_after(t - now);
            }
        }
    }

    fn reconcile_draft(&mut self, ctx: &egui::Context, agent: Agent, current: Draft) {
        self.removal_candidate = None;
        self.unknown_until = None;
        // A valid native acknowledgement must be considered before the soft
        // deadline. Only the bounded hard timeout can preempt it.
        self.expire_pending_unseen(ctx);
        let was_visible = self.has_visible();
        self.visible = true;
        let Some(previous) = self.draft.take() else {
            self.items.clear();
            self.close_expanded();
            self.clear_pending();
            self.draft = Some(current);
            if was_visible {
                ctx.request_repaint();
            }
            return;
        };
        let before = previous.ids();
        let after = current.ids();
        let before_set: HashSet<_> = before.iter().copied().collect();
        let after_set: HashSet<_> = after.iter().copied().collect();
        // Always reconcile deletion/reordering against the actual visible markers.
        // Qoder keeps stable numbers; compacting CLIs require disambiguation via caret.
        let stable_ids =
            Draft::stable_ids(agent) || before.iter().chain(&after).all(|id| *id >= 1u64 << 63);
        if after.len() < before.len() && !stable_ids {
            if let Some(mapping) = draft::compact_removal(&previous, &current) {
                self.items.retain_mut(|item| {
                    if let Some((_, new)) = mapping.iter().find(|(old, _)| *old == item.label) {
                        item.label = *new;
                        true
                    } else {
                        false
                    }
                });
            } else {
                self.items.clear();
            }
            self.clear_native_pending();
        } else {
            let mut added: Vec<_> = after
                .iter()
                .filter(|id| !before_set.contains(id))
                .copied()
                .collect();
            // Numeric native indices are assigned in paste order; opaque Kimi
            // labels instead follow their native insertion order in the draft.
            if added.iter().all(|id| *id < 1u64 << 63) {
                added.sort_unstable();
            }
            let removed = before.iter().any(|id| !after_set.contains(id));
            if !stable_ids && removed {
                // Replacement or a non-contiguous renumber is not a unique identity mapping.
                self.items.clear();
                self.clear_native_pending();
            } else {
                self.items.retain(|item| after_set.contains(&item.label));
                if removed {
                    self.clear_native_pending();
                }
                let native_count = self
                    .pending
                    .iter()
                    .filter(|slot| !slot.file_confirmed)
                    .count();
                if !added.is_empty() && native_count > 0 {
                    if !removed
                        && (added.len() < native_count
                            || self.pending.iter().any(|slot| {
                                !slot.file_confirmed
                                    && (slot.retry.is_some()
                                        || slot.decoded.is_some()
                                        || slot.file_waiting)
                            }))
                    {
                        // CLI is still rendering the batch. Re-use the original baseline.
                        self.draft = Some(previous);
                        self.order_items(&after);
                        if was_visible != self.has_visible() {
                            ctx.request_repaint();
                        }
                        return;
                    }
                    if !removed && added.len() == native_count {
                        let (literal, native): (VecDeque<_>, VecDeque<_>) =
                            std::mem::take(&mut self.pending)
                                .into_iter()
                                .partition(|slot| slot.file_confirmed);
                        self.pending = literal;
                        for (label, texture) in added.into_iter().zip(native) {
                            if let Some(texture) = texture.texture {
                                self.items.push_back(BoundImage { label, texture });
                            }
                        }
                    }
                    self.clear_native_pending();
                }
            }
        }
        self.expire_pending_known();
        self.order_items(&after);
        if was_visible != self.has_visible() || before != after {
            ctx.request_repaint();
        }
        self.draft = Some(current);
    }

    fn order_items(&mut self, order: &[u64]) {
        let positions: HashMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        self.items
            .retain(|item| positions.contains_key(&item.label));
        self.items
            .make_contiguous()
            .sort_by_key(|item| positions[&item.label]);
        if self.expanded.is_some_and(|id| {
            !self.items.iter().any(|item| item.texture.id() == id)
                && !self.files.iter().any(|file| file.texture.id() == id)
        }) {
            self.close_expanded();
        }
    }

    /// Synthetic fixtures use this to exercise the presentation without system clipboard access.
    pub fn push(&mut self, ctx: &egui::Context, image: ColorImage) {
        let Some(texture) = Self::texture(ctx, image) else {
            return;
        };
        let label = self.items.back().map_or(1, |t| t.label + 1);
        self.items.push_back(BoundImage { label, texture });
        self.visible = true;
        ctx.request_repaint();
    }

    /// Only thumbnails, in current CLI draft order. There is no synthetic delete button.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        if !self.has_visible() {
            return;
        }
        let locale = crate::i18n::locale(ui.ctx());
        ui.separator();
        crate::chrome::scroll(
            ui,
            egui::ScrollArea::horizontal()
                .id_salt("pasted-images")
                .stick_to_right(true)
                .max_height(66.0),
            |ui| {
                ui.horizontal(|ui| {
                    let positions: HashMap<_, _> =
                        self.draft.as_ref().map_or_else(HashMap::new, |draft| {
                            draft.markers.iter().map(|m| (m.id, m.start)).collect()
                        });
                    let mut ordered: Vec<_> = self
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| {
                            (
                                positions.get(&item.label).copied().unwrap_or(i),
                                &item.texture,
                            )
                        })
                        .chain(self.files.iter().map(|file| (file.position, &file.texture)))
                        .collect();
                    ordered.sort_by_key(|(position, _)| *position);
                    for (_, texture) in ordered {
                        let size = texture.size_vec2();
                        let scale = (100.0 / size.x).min(58.0 / size.y).min(1.0);
                        let response = ui
                            .add(
                                egui::Image::new((texture.id(), size * scale))
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_text(locale.text("点击放大", "Click to enlarge"));
                        if response.clicked() {
                            self.expanded = Some(texture.id());
                        }
                    }
                });
            },
        );
    }

    pub fn show_expanded(&mut self, ctx: &egui::Context) -> bool {
        if self.expanded.is_some()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.close_expanded();
            return true;
        }
        let Some(texture) = self
            .items
            .iter()
            .map(|item| &item.texture)
            .chain(self.files.iter().map(|file| &file.texture))
            .find(|t| Some(t.id()) == self.expanded)
        else {
            self.close_expanded();
            return false;
        };
        let id = texture.id();
        let size = texture.size_vec2();
        if self
            .expanded_texture
            .as_ref()
            .is_none_or(|(key, _)| *key != id)
        {
            self.expanded_texture = Some((id, texture.enlarged(ctx)));
        }
        let texture = &self.expanded_texture.as_ref().unwrap().1;
        let pixels = texture.size_vec2();
        let points_per_pixel = 1.0 / ctx.pixels_per_point();
        let locale = crate::i18n::locale(ctx);
        let mut open = true;
        let available = crate::dialogs::preview_canvas_size(ctx);
        crate::dialogs::window(
            egui::Id::new("clipboard-image-expanded"),
            locale.text("图片预览", "Image preview"),
            &mut open,
            available.x,
        )
        .show(ctx, |ui| {
            let (canvas, _) = ui.allocate_exact_size(available, egui::Sense::hover());
            let scale = (canvas.width() / size.x)
                .min(canvas.height() / size.y)
                .min((pixels.x / size.x).min(pixels.y / size.y) * points_per_pixel);
            let rect = egui::Rect::from_center_size(canvas.center(), size * scale);
            egui::Image::new(texture).paint_at(ui, rect);
        });
        if !open {
            self.close_expanded();
            return true;
        }
        false
    }
}

fn preview_size(width: u32, height: u32) -> Option<[u32; 2]> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
        return None;
    }
    let edge = width.max(height);
    if edge <= MAX_EDGE {
        Some([width, height])
    } else {
        Some([
            ((u64::from(width) * u64::from(MAX_EDGE)) / u64::from(edge)).max(1) as u32,
            ((u64::from(height) * u64::from(MAX_EDGE)) / u64::from(edge)).max(1) as u32,
        ])
    }
}

fn clipboard_sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn clipboard_image() -> Option<ColorImage> {
    use windows_sys::Win32::System::DataExchange::*;
    // No retry loop, no clipboard modification, no file creation.
    if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
        return None;
    }
    struct Close;
    impl Drop for Close {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let _close = Close;
    let bitmap = unsafe { GetClipboardData(2) }; // CF_BITMAP, including Windows-synthesized DIB.
    if !bitmap.is_null()
        && let Some(image) = bitmap_preview(bitmap)
    {
        return Some(image);
    }
    // Some applications publish only PNG. Bound the compressed buffer before copying it.
    let png = unsafe { RegisterClipboardFormatW([80u16, 78, 71, 0].as_ptr()) };
    if png == 0 {
        return None;
    }
    let handle = unsafe { GetClipboardData(png) };
    if handle.is_null() {
        return None;
    }
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    let bytes = unsafe {
        let length = GlobalSize(handle);
        if length == 0 || length > 8 * 1024 * 1024 {
            return None;
        }
        let data = GlobalLock(handle);
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), length).to_vec();
        GlobalUnlock(handle);
        bytes
    };
    drop(_close);
    png_preview(&bytes)
}

#[cfg(not(windows))]
fn clipboard_image() -> Option<ColorImage> {
    None
}

#[cfg(windows)]
fn bitmap_preview(bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP) -> Option<ColorImage> {
    use std::{mem, ptr};
    use windows_sys::Win32::Graphics::Gdi::*;
    // Read the dimensions first, then downsample directly into a small DIB.
    let mut info: BITMAP = unsafe { mem::zeroed() };
    if unsafe {
        GetObjectW(
            bitmap,
            mem::size_of::<BITMAP>() as i32,
            (&mut info as *mut BITMAP).cast(),
        )
    } == 0
    {
        return None;
    }
    let [width, height] = preview_size(
        info.bmWidth.try_into().ok()?,
        info.bmHeight.try_into().ok()?,
    )?;
    struct Dc(HDC);
    impl Drop for Dc {
        fn drop(&mut self) {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }
    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
    let source = Dc(unsafe { CreateCompatibleDC(ptr::null_mut()) });
    let target = Dc(unsafe { CreateCompatibleDC(ptr::null_mut()) });
    if source.0.is_null() || target.0.is_null() {
        return None;
    }
    let old_source = unsafe { SelectObject(source.0, bitmap) };
    if old_source.is_null() {
        return None;
    }
    let mut bmi: BITMAPINFO = unsafe { mem::zeroed() };
    bmi.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width as i32;
    bmi.bmiHeader.biHeight = -(height as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits = ptr::null_mut();
    let dest = Bitmap(unsafe {
        CreateDIBSection(
            target.0,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            ptr::null_mut(),
            0,
        )
    });
    let result = if dest.0.is_null() || bits.is_null() {
        None
    } else {
        let old_target = unsafe { SelectObject(target.0, dest.0) };
        if old_target.is_null() {
            None
        } else {
            let ok = unsafe {
                SetStretchBltMode(target.0, HALFTONE);
                StretchBlt(
                    target.0,
                    0,
                    0,
                    width as i32,
                    height as i32,
                    source.0,
                    0,
                    0,
                    info.bmWidth,
                    info.bmHeight,
                    SRCCOPY,
                ) != 0
            };
            let image = if ok {
                unsafe {
                    GdiFlush();
                }
                let bgra = unsafe {
                    std::slice::from_raw_parts(
                        bits.cast::<u8>(),
                        width as usize * height as usize * 4,
                    )
                };
                let mut rgba = Vec::with_capacity(bgra.len());
                for pixel in bgra.as_chunks::<4>().0 {
                    rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
                }
                Some(ColorImage::from_rgba_unmultiplied(
                    [width as usize, height as usize],
                    &rgba,
                ))
            } else {
                None
            };
            unsafe {
                SelectObject(target.0, old_target);
            }
            image
        }
    };
    unsafe {
        SelectObject(source.0, old_source);
    }
    result
}

#[cfg(any(windows, test))]
fn png_preview(bytes: &[u8]) -> Option<ColorImage> {
    use image::{ImageFormat, ImageReader, Limits};
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::Png);
    let (width, height) = reader.into_dimensions().ok()?;
    let [w, h] = preview_size(width, height)?;
    reader = ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let rgba = decoded.thumbnail_exact(w, h).into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qoder_stable_ids_follow_middle_delete_reorder_and_new_paste() {
        use draft::Marker;
        let ctx = egui::Context::default();
        let mut previews = Previews::default();
        let agent = Agent::QoderCn;
        let make = |ids: &[u64], cursor| Draft {
            markers: ids
                .iter()
                .enumerate()
                .map(|(i, id)| Marker {
                    id: *id,
                    start: 2 + i * 12,
                    end: 12 + i * 12,
                })
                .collect(),
            cursor,
            width: 80,
            selected: None,
            rows: vec![],
        };
        let sync = |p: &mut Previews, ids: &[u64]| p.reconcile_draft(&ctx, agent, make(ids, 2));
        sync(&mut previews, &[]);
        for color in [
            egui::Color32::RED,
            egui::Color32::GREEN,
            egui::Color32::BLUE,
        ] {
            previews.stage(&ctx, Some(ColorImage::filled([8, 8], color)));
        }
        assert!(!previews.has_visible());
        sync(&mut previews, &[0]);
        assert!(!previews.has_visible()); // partial render is not a complete batch
        sync(&mut previews, &[0, 1, 2]);
        assert_eq!(previews.len(), 3);
        let identities: Vec<_> = previews.items.iter().map(|i| i.texture.id()).collect();
        sync(&mut previews, &[0, 2]);
        assert_eq!(
            previews
                .items
                .iter()
                .map(|i| i.texture.id())
                .collect::<Vec<_>>(),
            vec![identities[0], identities[2]]
        );
        sync(&mut previews, &[2, 0]);
        assert_eq!(
            previews
                .items
                .iter()
                .map(|i| i.texture.id())
                .collect::<Vec<_>>(),
            vec![identities[2], identities[0]]
        );
        previews.stage(
            &ctx,
            Some(ColorImage::filled([8, 8], egui::Color32::YELLOW)),
        );
        sync(&mut previews, &[2, 4, 0]);
        assert_eq!(
            previews.items.iter().map(|i| i.label).collect::<Vec<_>>(),
            vec![2, 4, 0]
        );
        assert_eq!(previews.items[2].texture.id(), identities[0]);
        sync(&mut previews, &[]);
        assert!(previews.is_empty());
    }

    #[test]
    fn rapid_paste_preserves_confirmed_baseline_during_missing_snapshot() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let draft = |ids: &[u64]| Draft {
            markers: ids
                .iter()
                .enumerate()
                .map(|(i, id)| draft::Marker {
                    id: *id,
                    start: 2 + i * 10,
                    end: 12 + i * 10,
                })
                .collect(),
            cursor: 2,
            width: 80,
            selected: None,
            rows: vec![],
        };
        let img = || ColorImage::filled([8, 8], egui::Color32::GREEN);
        p.reconcile_draft(&ctx, Agent::QoderCn, draft(&[]));
        p.stage(&ctx, Some(img()));
        p.reconcile_draft(&ctx, Agent::QoderCn, draft(&[0]));
        let first = p.items[0].texture.id();
        for _ in 0..3 {
            assert!(p.prepare_capture(&ctx, Agent::QoderCn, &RenderableContent::default()));
            p.stage(&ctx, Some(img()));
        }
        p.reconcile_draft(&ctx, Agent::QoderCn, draft(&[0, 1, 2, 3]));
        assert_eq!(p.items.len(), 4);
        assert_eq!(p.items[0].texture.id(), first);
    }

    fn codex_snapshot(input: &str, complete: bool) -> RenderableContent {
        let prompt = format!("› {input}");
        let chars: Vec<_> = prompt.chars().collect();
        codex_snapshot_rows(chars.chunks(80).map(|row| row.iter().collect()), complete)
    }

    fn codex_snapshot_rows(
        rows: impl IntoIterator<Item = String>,
        complete: bool,
    ) -> RenderableContent {
        let mut content = RenderableContent::default();
        let mut lines = vec!["OpenAI Codex".to_owned(), String::new()];
        lines.extend(rows);
        let cursor_row = lines.len() - 1;
        if complete {
            lines.extend([String::new(), "GPT-6.2-Astra xhigh".to_owned()]);
        }
        content.cursor_point.line.0 = cursor_row as i32;
        content.cursor_point.column.0 = lines[cursor_row].chars().count();
        content.cursor_shape = egui_term::TerminalCursorShape::Block;
        for (y, text) in lines.iter().enumerate() {
            for (x, c) in text
                .chars()
                .chain(std::iter::repeat(' '))
                .take(80)
                .enumerate()
            {
                let mut point = content.cursor_point;
                point.line.0 = y as i32;
                point.column.0 = x;
                let mut cell = egui_term::RenderCell {
                    point,
                    cell: Default::default(),
                };
                cell.cell.c = c;
                if complete && (1..=cursor_row + 1).contains(&y) {
                    cell.cell.bg = egui_term::TerminalColor::Indexed(236);
                }
                content.cells.push(cell);
            }
        }
        content
    }

    // Codex's composer wraps at words and hyphens, leaving padding on
    // the right and indenting continuation lines. Reproduce both styles.
    fn codex_soft_snapshot(input: &str) -> RenderableContent {
        let prompt = format!("› {input}");
        let chars: Vec<_> = prompt.chars().collect();
        let mut rows = vec![];
        let mut start = 0;
        while start < chars.len() {
            let indent = if start == 0 { 0 } else { 2 };
            let limit = (start + 76 - indent).min(chars.len());
            let end = if limit < chars.len() {
                (start + 1..limit)
                    .rev()
                    .take(22)
                    .find(|&i| matches!(chars[i - 1], ' ' | '-'))
                    .unwrap_or(limit)
            } else {
                limit
            };
            let mut row = " ".repeat(indent);
            row.extend(&chars[start..end]);
            rows.push(row.trim_end().to_owned());
            start = end;
            while chars.get(start) == Some(&' ') {
                start += 1;
            }
        }
        codex_snapshot_rows(rows, true)
    }

    #[test]
    fn soft_wrap_matches_exact_paths_and_numbered_labels_without_padding() {
        let path = r"C:\fixture\resources\word-space and-long-name-2026-12-11.jpg";
        let rows = [
            r#"› [Image #15] "C:\fixture\resources\word-space"#,
            "  and-long-name-2026-",
            "  12-11.jpg\"[Image",
            "  #16]",
        ];
        let content = codex_snapshot_rows(rows.into_iter().map(str::to_owned), true);
        let d = Draft::read(Agent::Codex, &content).unwrap();
        assert_eq!(d.ids(), vec![15, 16]);
        let region = FileRegion::read(&d, &content);
        assert_eq!(region.positions(path).len(), 1);
        assert!(
            region
                .positions(r"C:\fixture\resources\word-space and-long-name-2026-12-12.jpg")
                .is_empty()
        );
    }

    #[cfg(windows)]
    #[test]
    fn fifteen_bitmaps_four_repeated_long_paths_then_eleven_bitmaps_all_survive() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder
            .path()
            .join("fixture-images-with-long-wrapped-components-2026-12-11")
            .join("sample-fixture-12345-00000000-1111-2222-3333-444444444444-test picture.jpg");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(40, 80, image::Rgb([10, 140, 220]))
            .save(&path)
            .unwrap();
        let path = path.display().to_string();
        let paths = vec![path.clone()];
        let mut p = Previews::default();
        let mut input = String::new();
        p.reconcile(&ctx, Agent::Codex, &codex_soft_snapshot(&input));
        let mut native = vec![];
        let bitmap = |p: &mut Previews, input: &mut String, label: u64, native: &mut Vec<_>| {
            assert!(p.prepare_capture(&ctx, Agent::Codex, &codex_soft_snapshot(input)));
            p.stage(
                &ctx,
                Some(ColorImage::filled(
                    [8, 8],
                    egui::Color32::from_gray(label as u8),
                )),
            );
            native.push(p.pending.back().unwrap().texture.as_ref().unwrap().id());
            input.push_str(&format!("[Image #{label}] "));
            p.reconcile(&ctx, Agent::Codex, &codex_soft_snapshot(input));
        };
        for label in 1..=15 {
            bitmap(&mut p, &mut input, label, &mut native);
        }
        assert_eq!(p.items.len(), 15);
        let before_paths = input.clone();
        for _ in 0..4 {
            assert!(p.observe_paste(
                &ctx,
                Agent::Codex,
                &codex_soft_snapshot(&input),
                ImagePasteSource::Files(&paths)
            ));
            input.push_str(&format!("\"{path}\""));
            p.reconcile(&ctx, Agent::Codex, &codex_soft_snapshot(&input));
        }
        let after_paths = input.clone();
        for label in 16..=26 {
            bitmap(&mut p, &mut input, label, &mut native);
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        let draft = codex_soft_snapshot(&input);
        let recognized = Draft::read(Agent::Codex, &draft).unwrap();
        assert_eq!(recognized.ids(), (1..=26).collect::<Vec<_>>());
        assert_eq!(
            FileRegion::read(&recognized, &draft).positions(&path).len(),
            4
        );
        loop {
            p.reconcile(&ctx, Agent::Codex, &draft);
            if p.items.len() == 26 && p.files.len() == 4 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "native={}, literal={}, pending={}",
                p.items.len(),
                p.files.len(),
                p.pending.len()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            p.items
                .iter()
                .map(|item| item.texture.id())
                .collect::<Vec<_>>(),
            native
        );
        assert!(p.files.iter().all(|item| item.texture.size() == [40, 80]));
        // Removing one of the repeated paths must not delete the later native images.
        let mut edited = before_paths;
        for _ in 0..3 {
            edited.push_str(&format!("\"{path}\""));
        }
        edited.push_str(&input[after_paths.len()..]);
        let edited = codex_soft_snapshot(&edited);
        p.reconcile(&ctx, Agent::Codex, &edited);
        p.file_removal.as_mut().unwrap().1 = Instant::now();
        p.reconcile(&ctx, Agent::Codex, &edited);
        assert_eq!(p.files.len(), 3);
        assert_eq!(
            p.items
                .iter()
                .map(|item| item.texture.id())
                .collect::<Vec<_>>(),
            native
        );
    }

    #[test]
    fn confirmed_slow_file_decode_does_not_block_following_bitmap() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let empty = codex_soft_snapshot("");
        assert!(p.prepare_capture(&ctx, Agent::Codex, &empty));
        p.stage(&ctx, None);
        let path = r"C:\fixture\long-file-name.jpg".to_owned();
        let (reply, receiver) = mpsc::sync_channel(1);
        let slot = p.pending.back_mut().unwrap();
        slot.file = Some(FileIdentity {
            path: path.clone(),
            occurrence: 0,
        });
        slot.decoded = Some(FileDecode {
            receiver,
            _alive: Arc::new(()),
        });
        let input = format!("\"{path}\"");
        p.reconcile(&ctx, Agent::Codex, &codex_soft_snapshot(&input));
        assert!(p.pending[0].file_confirmed);
        p.stage(&ctx, Some(ColorImage::filled([4, 4], egui::Color32::RED)));
        let native = p.pending.back().unwrap().texture.as_ref().unwrap().id();
        let complete = codex_soft_snapshot(&format!("{input}[Image #1]"));
        p.reconcile(&ctx, Agent::Codex, &complete);
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].texture.id(), native);
        assert_eq!(p.pending.len(), 1);
        reply
            .send(PreparedPreview::new(ColorImage::filled(
                [7, 7],
                egui::Color32::GREEN,
            )))
            .unwrap();
        p.reconcile(&ctx, Agent::Codex, &complete);
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.items[0].texture.id(), native);
        assert!(p.pending.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn copied_files_decode_in_background_and_follow_native_or_literal_draft() {
        let ctx = egui::Context::default();
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("sample one.png");
        let second = directory.path().join("sample-two.jpg");
        let text = directory.path().join("notes.txt");
        image::RgbImage::from_pixel(80, 40, image::Rgb([230, 40, 10]))
            .save(&first)
            .unwrap();
        image::RgbImage::from_pixel(30, 60, image::Rgb([10, 180, 240]))
            .save(&second)
            .unwrap();
        std::fs::write(&text, "not an image").unwrap();
        let paths: Vec<_> = [&first, &text, &second]
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let empty = codex_snapshot("", true);
        let draft = codex_snapshot(&format!("[Image #1] \"{}\"", second.display()), true);
        let mut p = Previews::default();
        assert!(p.observe_paste(&ctx, Agent::Codex, &empty, ImagePasteSource::Files(&paths)));
        assert!(!p.has_visible());
        assert_eq!(p.pending.len(), 2);
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            p.reconcile(&ctx, Agent::Codex, &draft);
            if p.items.len() == 1 && p.files.len() == 1 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "decoded PNG/JPEG must bind to actual draft"
            );
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(p.items[0].texture.size(), [80, 40]);
        assert_eq!(p.files[0].texture.size(), [30, 60]);
        let surviving = p.files[0].texture.id();
        // Native deletion compacts the numeric marker; the literal file survives.
        let file_only = codex_snapshot(&format!("\"{}\"", second.display()), true);
        p.reconcile(&ctx, Agent::Codex, &file_only);
        p.removal_candidate.as_mut().unwrap().1 = Instant::now();
        p.reconcile(&ctx, Agent::Codex, &file_only);
        assert!(p.items.is_empty());
        assert_eq!(p.files[0].texture.id(), surviving);
        p.reconcile(&ctx, Agent::Codex, &empty);
        p.file_removal.as_mut().unwrap().1 = Instant::now();
        p.reconcile(&ctx, Agent::Codex, &empty);
        assert!(p.is_empty());
        // Non-image file paths never enter the worker.
        assert!(!p.observe_paste(
            &ctx,
            Agent::Codex,
            &empty,
            ImagePasteSource::Files(&paths[1..2])
        ));
    }

    #[cfg(windows)]
    #[test]
    fn copied_file_baseline_and_invalid_file_never_create_phantom_previews() {
        let ctx = egui::Context::default();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("broken.png");
        std::fs::write(&path, "not PNG bytes").unwrap();
        let path = path.display().to_string();
        let original = codex_snapshot(&format!("\"{path}\""), true);
        let mut p = Previews::default();
        assert!(p.observe_paste(
            &ctx,
            Agent::Codex,
            &original,
            ImagePasteSource::Files(std::slice::from_ref(&path))
        ));
        assert_eq!(p.pending[0].file.as_ref().unwrap().occurrence, 1);
        let deadline = Instant::now() + Duration::from_secs(8);
        while p.pending[0].decoded.is_some() {
            p.reconcile(&ctx, Agent::Codex, &original);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(!p.has_visible());
        let twice = codex_snapshot(&format!("\"{path}\" \"{path}\""), true);
        p.reconcile(&ctx, Agent::Codex, &twice);
        assert!(p.is_empty());
    }

    #[test]
    fn many_native_pastes_keep_all_128_images_in_order() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let mut input = String::new();
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot(&input, true));
        let mut textures = Vec::new();
        for n in 1..=128 {
            let image = ColorImage::filled([8, 8], egui::Color32::from_gray(n as u8));
            assert!(p.stage(&ctx, Some(image)));
            textures.push(p.pending.back().unwrap().texture.as_ref().unwrap().id());
            input.push_str(&format!("[Image #{n}]"));
            if matches!(n, 14 | 32 | 33 | 64 | 65 | 96 | 128) {
                p.reconcile(&ctx, Agent::Codex, &codex_snapshot(&input, true));
                assert_eq!(
                    p.items.iter().map(|i| i.texture.id()).collect::<Vec<_>>(),
                    textures
                );
                assert!(p.items.iter().map(|i| i.label).eq(1..=n as u64));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn more_than_64_copied_images_preserve_earlier_bitmaps_and_all_file_ids() {
        let ctx = egui::Context::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("fixture.png");
        image::RgbImage::from_pixel(32, 24, image::Rgb([10, 150, 200]))
            .save(&path)
            .unwrap();
        let mut p = Previews::default();
        let mut input = String::new();
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot("", true));
        for label in 1..=40 {
            assert!(p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::RED))));
            input.push_str(&format!("[Image #{label}]"));
        }
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot(&input, true));
        let original: Vec<_> = p.items.iter().map(|item| item.texture.id()).collect();
        let paths = vec![path.display().to_string(); 80];
        assert!(p.observe_paste(
            &ctx,
            Agent::Codex,
            &codex_snapshot(&input, true),
            ImagePasteSource::Files(&paths)
        ));
        for label in 41..=120 {
            input.push_str(&format!("[Image #{label}]"));
        }
        let draft = codex_snapshot(&input, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            p.reconcile(&ctx, Agent::Codex, &draft);
            if p.items.len() == 120 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "expected all 120 previews: {}",
                p.items.len()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(p.items.iter().map(|item| item.label).eq(1..=120));
        assert_eq!(
            p.items
                .iter()
                .take(40)
                .map(|item| item.texture.id())
                .collect::<Vec<_>>(),
            original
        );
        assert!(
            p.items
                .iter()
                .skip(40)
                .all(|item| item.texture.size() == [32, 24])
        );
    }

    #[test]
    fn expanded_image_stays_centered_across_aspects_and_viewport_sizes() {
        let ctx = egui::Context::default();
        let mut previews = Previews::default();
        for (size, viewport) in [
            ([600, 120], [900.0, 550.0]),
            ([120, 600], [900.0, 550.0]),
            ([600, 120], [350.0, 420.0]),
            ([12, 30], [350.0, 420.0]),
        ] {
            previews.push(&ctx, ColorImage::filled(size, egui::Color32::RED));
            let id = previews.items.back().unwrap().texture.id();
            previews.expanded = Some(id);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, viewport.into());
            let mut frame = || {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        previews.show_expanded(ui.ctx());
                    },
                )
            };
            // Allow the anchored window to settle after its contents change.
            frame();
            frame();
            let output = frame();
            let painted_id = previews.expanded_texture.as_ref().unwrap().1.id();
            let image = ctx
                .tessellate(output.shapes, output.pixels_per_point)
                .into_iter()
                .find_map(|shape| match shape.primitive {
                    egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == painted_id => {
                        Some(mesh.calc_bounds())
                    }
                    _ => None,
                })
                .expect("expanded image must be painted");
            let offset = image.center() - screen.center();
            assert!(
                offset.x.abs() <= 2.0 && (0.0..=24.0).contains(&offset.y),
                "{size:?}: {image:?} in {screen:?}"
            );
            assert!(screen.contains_rect(image));
            let source = egui::vec2(size[0] as f32, size[1] as f32);
            let space = screen.size() - egui::Vec2::splat(64.0);
            // Outer window dimensions include its frame and title bar.
            let min_content = space - egui::vec2(36.0, 60.0);
            let pixel_fit = output.pixels_per_point.recip();
            let min_fit = (min_content.x / source.x)
                .min(min_content.y / source.y)
                .min(pixel_fit);
            let max_fit = (space.x / source.x).min(space.y / source.y).min(pixel_fit);
            let largest = source.max_elem();
            assert!(
                (largest * min_fit - 2.0..=largest * max_fit + 2.0)
                    .contains(&image.size().max_elem())
            );
            assert!((image.size() - source * (image.size().max_elem() / largest)).length() < 2.0);
        }
    }

    #[test]
    fn a_narrow_strip_scrolls_from_the_ninety_sixth_thumbnail_back_to_the_first() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        for n in 1..=96 {
            p.push(
                &ctx,
                ColorImage::filled([100, 58], egui::Color32::from_gray(n)),
            );
        }
        let first = p.items.front().unwrap().texture.id();
        let last = p.items.back().unwrap().texture.id();
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(360.0, 100.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| p.show(ui),
            )
        };
        let visible = |output: &egui::FullOutput, id| {
            ctx.tessellate(output.shapes.clone(), output.pixels_per_point)
                .iter()
                .any(|shape| {
                    matches!(&shape.primitive, egui::epaint::Primitive::Mesh(mesh)
                    if mesh.texture_id == id && shape.clip_rect.intersects(mesh.calc_bounds()))
                })
        };
        frame(vec![]);
        let end = frame(vec![]);
        assert!(visible(&end, last) && !visible(&end, first));
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(120.0, 28.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(30000.0, 0.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        for _ in 0..40 {
            frame(vec![]);
        }
        let start = frame(vec![]);
        assert!(visible(&start, first) && !visible(&start, last));
    }

    #[test]
    fn missing_pending_pixels_do_not_shift_any_of_100_native_labels() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot("", true));
        let mut input = String::new();
        for n in 1..=100 {
            assert!(p.stage(
                &ctx,
                (n != 1 && n != 50).then(|| ColorImage::filled([2, 2], egui::Color32::RED))
            ));
            input.push_str(&format!("[Image #{n}]"));
        }
        assert_eq!(p.pending.len(), 100);
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot(&input, true));
        assert!(
            p.items
                .iter()
                .map(|i| i.label)
                .eq((1..=100).filter(|n| *n != 1 && *n != 50))
        );
    }

    #[test]
    fn first_codex_thumbnail_survives_incomplete_startup_and_resize_repaint() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let partial = codex_snapshot("Ask Codex", false);
        let full = codex_snapshot("[Image #1]", true);
        let empty = codex_snapshot("", true);
        assert!(Draft::read(Agent::Codex, &partial).is_none());
        assert!(p.prepare_capture(&ctx, Agent::Codex, &partial));
        p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::GREEN)));
        assert!(!p.has_visible());
        p.reconcile(&ctx, Agent::Codex, &full);
        assert!(p.has_visible());
        assert_eq!(p.items.len(), 1);
        let texture = p.items[0].texture.id();
        // Adding the tray changes terminal height. Hold both unknown and
        // temporarily empty redraws without repeatedly resizing the PTY.
        p.set_layout_reserved(true);
        p.reconcile(&ctx, Agent::Codex, &RenderableContent::default());
        assert!(p.has_visible());
        p.reconcile(&ctx, Agent::Codex, &empty);
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(8));
        p.reconcile(&ctx, Agent::Codex, &empty);
        assert!(p.has_visible());
        p.reconcile(&ctx, Agent::Codex, &full);
        assert_eq!(p.items[0].texture.id(), texture);
        assert!(p.has_visible());
        // Sustained non-composer hides the strip once; scrollback hides immediately.
        p.reconcile(&ctx, Agent::Codex, &RenderableContent::default());
        p.unknown_until = Some(Instant::now() - Duration::from_millis(1));
        p.reconcile(&ctx, Agent::Codex, &RenderableContent::default());
        assert!(!p.has_visible());
        p.reconcile(&ctx, Agent::Codex, &full);
        assert!(p.has_visible());
        let mut scrolled = codex_snapshot("[Image #1]", true);
        scrolled.display_offset = 1;
        p.reconcile(&ctx, Agent::Codex, &scrolled);
        assert!(!p.has_visible());
        p.reconcile(&ctx, Agent::Codex, &full);
        assert!(p.has_visible());
        // Native deletion after layout is stable still uses the short confirmation.
        p.layout_settle_until = Some(Instant::now() - Duration::from_millis(1));
        p.reconcile(&ctx, Agent::Codex, &empty);
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(8));
        p.reconcile(&ctx, Agent::Codex, &empty);
        assert!(p.is_empty());
    }

    #[test]
    fn codex_fresh_capture_survives_prompt_disappearing_after_first_draw() {
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let empty = codex_snapshot("Ask Codex", true);
        p.reconcile(&ctx, Agent::Codex, &empty);
        let mut repaint = codex_snapshot("", false);
        for cell in &mut repaint.cells {
            cell.cell.c = ' ';
        }
        assert!(Draft::read(Agent::Codex, &repaint).is_none());
        assert!(Draft::startup_baseline(Agent::Codex, &repaint).is_none());
        assert!(p.prepare_capture(&ctx, Agent::Codex, &repaint));
        p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::GREEN)));
        p.reconcile(&ctx, Agent::Codex, &codex_snapshot("[Image #1]", true));
        assert!(p.has_visible());
        let mut stale = Previews::default();
        stale.reconcile(&ctx, Agent::Codex, &empty);
        stale.startup_seen_at =
            Some(Instant::now() - STARTUP_BASELINE_GRACE - Duration::from_millis(1));
        assert!(!stale.prepare_capture(&ctx, Agent::Codex, &repaint));
    }

    #[test]
    fn codex_cold_start_acknowledgement_beats_soft_timeout_without_matching_rejected_pastes() {
        let ctx = egui::Context::default();
        let empty = codex_snapshot("", true);
        let accepted = codex_snapshot("[Image #1]", true);
        let image = || ColorImage::filled([8, 8], egui::Color32::GREEN);
        let stage = |p: &mut Previews| {
            assert!(p.prepare_capture(&ctx, Agent::Codex, &empty));
            p.stage(&ctx, Some(image()));
            p.pending_until = Some(Instant::now() - Duration::from_millis(1));
            p.pending_hard_until = Some(Instant::now() + STARTUP_PASTE_TIMEOUT);
        };
        let mut p = Previews::default();
        stage(&mut p);
        p.reconcile(&ctx, Agent::Codex, &RenderableContent::default());
        assert_eq!(p.pending.len(), 1);
        p.reconcile(&ctx, Agent::Codex, &accepted);
        assert!(p.has_visible());
        // A recognized empty editor after the soft deadline is evidence that
        // no attachment was acknowledged. Discard it before the next paste.
        let mut rejected = Previews::default();
        stage(&mut rejected);
        rejected.reconcile(&ctx, Agent::Codex, &empty);
        assert!(rejected.pending.is_empty());
        assert!(rejected.prepare_capture(&ctx, Agent::Codex, &empty));
        rejected.stage(&ctx, Some(image()));
        rejected.reconcile(&ctx, Agent::Codex, &accepted);
        assert!(rejected.has_visible());
        let mut expired = Previews::default();
        stage(&mut expired);
        expired.pending_hard_until = Some(Instant::now() - Duration::from_millis(1));
        expired.reconcile(&ctx, Agent::Codex, &accepted);
        assert!(!expired.has_visible());
    }

    #[test]
    fn codex_compacted_labels_do_not_misidentify_images() {
        use draft::Marker;
        let ctx = egui::Context::default();
        let mut p = Previews::default();
        let make = |ids: &[u64], cursor| Draft {
            markers: ids
                .iter()
                .enumerate()
                .map(|(i, id)| Marker {
                    id: *id,
                    start: 2 + i * 12,
                    end: 12 + i * 12,
                })
                .collect(),
            cursor,
            width: 80,
            selected: None,
            rows: vec![],
        };
        p.reconcile_draft(&ctx, Agent::Codex, make(&[], 2));
        for _ in 0..3 {
            p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::RED)));
        }
        p.reconcile_draft(&ctx, Agent::Codex, make(&[1, 2, 3], 24));
        let identities: Vec<_> = p.items.iter().map(|i| i.texture.id()).collect();
        p.reconcile_draft(&ctx, Agent::Codex, make(&[1, 2], 14));
        assert_eq!(p.items[1].texture.id(), identities[2]);
        assert_eq!(p.items[1].label, 2);
        p.reconcile_draft(&ctx, Agent::Codex, make(&[1, 2], 50));
        p.reconcile_draft(&ctx, Agent::Codex, make(&[1], 2));
        assert!(
            p.is_empty(),
            "ambiguous renumbering must not show an incorrect image"
        );
    }

    #[cfg(windows)]
    #[test]
    fn visible_qoder_draft_reconciles_real_conpty_frames_without_history() {
        use egui_term::{BackendCommand, BackendSettings, TerminalBackend};
        let ctx = egui::Context::default();
        let (tx, _) = std::sync::mpsc::channel();
        let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $e=[char]27; $r=([string][char]0x2500)*60;
function draw([string]$draft,[bool]$yolo) {
 $header=if($yolo){'YOLO Shift+Tab to cycle mode'}else{'Default Shift+Tab to Accept Edits'}
 $prompt=if($yolo){' * '}else{' > '}
 [Console]::Write($e+'[2J'+$e+'[H'+$e+'[35m[Image #99]'+$e+'[0m history'+$e+'[2;1H'+$r+$e+'[3;1H'+$header+$e+'[4;1H'+$r+$e+'[5;1H'+$prompt+'[Image #97] '+$draft+$e+'[6;1H'+$r+$e+'[7;1HModel context ctx 0%'+$e+'[?25l'+$e+'[8;1H')
}
draw '' $true; [void][Console]::ReadLine(); draw '[Image #0] [Image #1] [Image #2]' $true; [void][Console]::ReadLine(); draw '[Image #0] [Image #] [Image #2]' $true; [void][Console]::ReadLine(); draw '' $false; Start-Sleep -Seconds 15"#;
        let mut backend = TerminalBackend::new(
            9407,
            ctx.clone(),
            tx,
            BackendSettings {
                shell: "powershell.exe".into(),
                args: vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-Command".into(),
                    script.into(),
                ],
                ..Default::default()
            },
        )
        .unwrap();
        let wait = |backend: &mut TerminalBackend, ids: &[u64]| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(d) = Draft::read(Agent::QoderCn, backend.sync())
                    && d.ids() == ids
                {
                    return d;
                }
                assert!(
                    Instant::now() < until,
                    "expected visible composer markers {ids:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let mut p = Previews::default();
        wait(&mut backend, &[97]);
        assert!(p.prepare_capture(&ctx, Agent::QoderCn, backend.last_content()));
        for _ in 0..3 {
            p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::GREEN)));
        }
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        p.reconcile_draft(&ctx, Agent::QoderCn, wait(&mut backend, &[97, 0, 1, 2]));
        assert_eq!(p.items.len(), 3);
        let last = p.items[2].texture.id();
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[97, 0, 2]);
        p.reconcile(&ctx, Agent::QoderCn, backend.last_content());
        assert_eq!(
            p.items.len(),
            3,
            "partial redraw must not remove a thumbnail immediately"
        );
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(10));
        p.reconcile(&ctx, Agent::QoderCn, backend.last_content());
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[1].texture.id(), last);
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[97]);
        p.reconcile(&ctx, Agent::QoderCn, backend.last_content());
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(10));
        p.reconcile(&ctx, Agent::QoderCn, backend.last_content());
        assert!(p.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn codex_shaded_input_is_distinct_from_history_in_real_conpty() {
        use egui_term::{BackendCommand, BackendSettings, TerminalBackend};
        let ctx = egui::Context::default();
        let (tx, _) = std::sync::mpsc::channel();
        // Own PowerShell fixture only: matches the full padded rectangle observed
        // in the live 0.173 Codex preview. No clipboard access or Agent request.
        let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $e=[char]27;$bg=$e+'[48;2;48;48;48m';$reset=$e+'[0m';$spaces=' '*70;
function draw([string]$draft,[int]$column) {
 [Console]::Write($e+'[2J'+$e+'[H'+$e+'[36m[Image #99]'+$reset+' history'+$e+'[3;1H'+$bg+$spaces+$reset+$e+'[4;1H'+$bg+[char]0x203a+' '+$e+'[36m'+$draft+$e+'[39m'+(' '*(68-$draft.Length))+$reset+$e+'[5;1H'+$bg+$spaces+$reset+$e+'[6;1HGPT-6.2-Astra xhigh'+$e+'[7;1H1 warning'+$e+'[4;'+$column+'H')
};draw '' 3; [void][Console]::ReadLine();draw '[Image #1]' 13;[void][Console]::ReadLine();draw '' 3;Start-Sleep -Seconds 15"#;
        let mut backend = TerminalBackend::new(
            9408,
            ctx.clone(),
            tx,
            BackendSettings {
                shell: "powershell.exe".into(),
                args: vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-Command".into(),
                    script.into(),
                ],
                ..Default::default()
            },
        )
        .unwrap();
        let wait = |backend: &mut TerminalBackend, ids: &[u64]| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(d) = Draft::read(Agent::Codex, backend.sync())
                    && d.ids() == ids
                {
                    break;
                }
                assert!(
                    Instant::now() < until,
                    "expected padded shaded Codex draft {ids:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&mut backend, &[]);
        let mut p = Previews::default();
        assert!(p.prepare_capture(&ctx, Agent::Codex, backend.last_content()));
        p.stage(&ctx, Some(ColorImage::filled([8, 8], egui::Color32::GREEN)));
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[1]);
        p.reconcile(&ctx, Agent::Codex, backend.last_content());
        assert!(p.has_visible());
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].label, 1);
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[]);
        p.reconcile(&ctx, Agent::Codex, backend.last_content());
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(10));
        p.reconcile(&ctx, Agent::Codex, backend.last_content());
        assert!(p.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn claude_nbsp_hidden_caret_uses_real_conpty_draft() {
        use egui_term::{BackendCommand, BackendSettings, TerminalBackend};
        let ctx = egui::Context::default();
        let (tx, _) = std::sync::mpsc::channel();
        let script = r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);$e=[char]27;$rule=([string][char]0x2500)*60;
function draw([string]$draft){[Console]::Write($e+'[2J'+$e+'[H[Image #99] history'+$e+'[3;1H'+$rule+$e+'[4;1H'+[char]0x276f+[char]0xA0+$draft+$e+'[5;1H'+$rule+$e+'[6;1Hshift+tab to cycle permissions'+$e+'[?25l'+$e+'[6;10H')}
 draw '';[void][Console]::ReadLine();draw '[Image #1] [Image #2] [Image #3]';[void][Console]::ReadLine();draw '[Image #1] [Image #3]';[void][Console]::ReadLine();draw '';Start-Sleep -Seconds 15"#;
        let mut backend = TerminalBackend::new(
            9409,
            ctx.clone(),
            tx,
            BackendSettings {
                shell: "powershell.exe".into(),
                args: vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-Command".into(),
                    script.into(),
                ],
                ..Default::default()
            },
        )
        .unwrap();
        let wait = |backend: &mut TerminalBackend, ids: &[u64]| {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(d) = Draft::read(Agent::Claude, backend.sync())
                    && d.ids() == ids
                {
                    return;
                }
                assert!(
                    Instant::now() < until,
                    "expected actual Claude draft {ids:?}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&mut backend, &[]);
        let mut p = Previews::default();
        assert!(p.prepare_capture(&ctx, Agent::Claude, backend.last_content()));
        for color in [
            egui::Color32::RED,
            egui::Color32::GREEN,
            egui::Color32::BLUE,
        ] {
            p.stage(&ctx, Some(ColorImage::filled([8, 8], color)));
        }
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[1, 2, 3]);
        p.reconcile(&ctx, Agent::Claude, backend.last_content());
        assert_eq!(p.items.len(), 3);
        let survivors = [p.items[0].texture.id(), p.items[2].texture.id()];
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[1, 3]);
        p.reconcile(&ctx, Agent::Claude, backend.last_content());
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(10));
        p.reconcile(&ctx, Agent::Claude, backend.last_content());
        assert!(p.has_visible());
        assert!(p.items.iter().map(|i| i.texture.id()).eq(survivors));
        backend.process_command(BackendCommand::Write(vec![b'\r']));
        wait(&mut backend, &[]);
        p.reconcile(&ctx, Agent::Claude, backend.last_content());
        std::thread::sleep(REMOVAL_SETTLE + Duration::from_millis(10));
        p.reconcile(&ctx, Agent::Claude, backend.last_content());
        assert!(p.is_empty());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "explicitly run only against an already-trusted isolated Qoder CN test directory"]
    fn live_qoder_cn_composer_is_recognized_without_physical_caret() {
        use egui_term::{BackendSettings, TerminalBackend};
        let directory = std::env::var_os("AI_TERMINAL_QODER_PROBE_DIR")
            .expect("trusted isolated working directory required");
        let ctx = egui::Context::default();
        let (tx, _) = std::sync::mpsc::channel();
        let mut backend = TerminalBackend::new(
            9410,
            ctx,
            tx,
            BackendSettings {
                shell: "cmd.exe".into(),
                args: vec!["/d".into(), "/c".into(), "qodercn".into()],
                working_directory: Some(directory.into()),
                ..Default::default()
            },
        )
        .unwrap();
        let until = Instant::now() + Duration::from_secs(18);
        loop {
            let content = backend.sync();
            if let Some(d) = Draft::read(Agent::QoderCn, content) {
                println!(
                    "live Qoder CN empty composer recognized; cursor shape={:?}; row={}; markers={}",
                    content.cursor_shape,
                    content.cursor_point.line.0,
                    d.markers.len()
                );
                assert!(d.markers.is_empty());
                break;
            }
            assert!(
                Instant::now() < until,
                "live Qoder CN composer not recognized; no trust or input was sent"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "explicit user authorization for a non-sensitive clipboard image and a trusted isolated Qoder directory"]
    fn live_qoder_cn_native_image_paste_chain() {
        use egui_term::{BackendSettings, TerminalBackend, TerminalView};
        let directory = std::env::var_os("AI_TERMINAL_QODER_PROBE_DIR")
            .expect("trusted isolated working directory");
        assert_eq!(
            std::env::var("AI_TERMINAL_CLIPBOARD_TEST_CONSENT").as_deref(),
            Ok("1"),
            "explicit clipboard consent required"
        );
        let ctx = egui::Context::default();
        crate::appearance::setup(&ctx);
        let (tx, _) = std::sync::mpsc::channel();
        let mut backend = TerminalBackend::new(
            9411,
            ctx.clone(),
            tx,
            BackendSettings {
                shell: "cmd.exe".into(),
                args: vec!["/d".into(), "/c".into(), "qodercn".into()],
                working_directory: Some(directory.into()),
                ..Default::default()
            },
        )
        .unwrap();
        let mut previews = Previews::default();
        let mut calls = 0;
        let mut accepted = 0;
        let mut captured = 0;
        let mut frame = |events: Vec<egui::Event>,
                         backend: &mut TerminalBackend,
                         previews: &mut Previews| {
            let mut input = egui::RawInput {
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1380., 730.),
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(true);
            let _ = ctx.run_ui(input, |ui| {
                let show_previews = previews.has_visible();
                previews.set_layout_reserved(show_previews);
                let mut size = ui.available_size();
                if show_previews {
                    size.y -= ROW_HEIGHT;
                }
                let mut observer = |content: &RenderableContent, source: ImagePasteSource<'_>| {
                    calls += 1;
                    if previews.observe_paste(&ctx, Agent::QoderCn, content, source) {
                        accepted += 1;
                    }
                    if previews.has_texture() {
                        captured += 1;
                    }
                };
                let view = TerminalView::new(ui, backend)
                    .set_native_image_paste(true)
                    .set_focus(true)
                    .request_focus(true)
                    .set_font(crate::appearance::current_terminal_font(&ctx, 14.))
                    .observe_image_paste(&mut observer)
                    .set_size(size);
                ui.add(view);
                previews.reconcile(&ctx, Agent::QoderCn, backend.last_content());
                if show_previews {
                    previews.show(ui);
                }
            });
        };
        let wait = Instant::now() + Duration::from_secs(20);
        loop {
            frame(vec![], &mut backend, &mut previews);
            let content = backend.last_content();
            if let Some(d) = Draft::read(Agent::QoderCn, content) {
                assert!(d.markers.is_empty());
                println!(
                    "actual composer ready: cursor={:?}, size={:?}",
                    content.cursor_shape,
                    egui_term::WindowSize::from(content.terminal_size)
                );
                break;
            }
            assert!(
                Instant::now() < wait,
                "trusted native editor did not become ready; no input was sent"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        // Explicitly consented image, passed to our owned TUI through the
        // production event path. Never send Enter, and stop if the clipboard changes.
        std::thread::sleep(Duration::from_millis(500));
        frame(vec![], &mut backend, &mut previews);
        let sequence =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        for expected in 1..=3 {
            assert_eq!(
                unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
                sequence,
                "clipboard changed during the consented image test"
            );
            frame(
                vec![egui::Event::Paste(String::new())],
                &mut backend,
                &mut previews,
            );
            let pasted_at = Instant::now();
            let wait = pasted_at + Duration::from_secs(12);
            loop {
                frame(vec![], &mut backend, &mut previews);
                if previews.items.len() == expected && previews.has_visible() {
                    break;
                }
                assert!(
                    Instant::now() < wait,
                    "Qoder image {expected} was not acknowledged and bound; observed={:?}, pending={}, bound={}",
                    Draft::read(Agent::QoderCn, backend.last_content()).map(|d| d.ids()),
                    previews.pending.len(),
                    previews.items.len()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            let native = Draft::read(Agent::QoderCn, backend.last_content())
                .unwrap()
                .ids();
            assert_eq!(
                previews.items.iter().map(|i| i.label).collect::<Vec<_>>(),
                native
            );
            println!(
                "native paste {expected} bound in {} ms, labels={native:?}",
                pasted_at.elapsed().as_millis()
            );
        }
        let initial: Vec<_> = previews
            .items
            .iter()
            .map(|i| (i.label, i.texture.id()))
            .collect();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        // Qoder moves by character inside a placeholder. Cross the last
        // exact label in this owned test, then delete at its preceding token boundary.
        let last = initial.last().unwrap().0;
        let steps = format!("[Image #{last}]").chars().count();
        frame(
            (0..steps).map(|_| key(egui::Key::ArrowLeft)).collect(),
            &mut backend,
            &mut previews,
        );
        std::thread::sleep(Duration::from_millis(150));
        frame(vec![], &mut backend, &mut previews);
        frame(vec![key(egui::Key::Backspace)], &mut backend, &mut previews);
        let wait = Instant::now() + Duration::from_secs(5);
        loop {
            frame(vec![], &mut backend, &mut previews);
            if previews.items.len() == 2 {
                break;
            }
            if Instant::now() >= wait {
                let grid = backend.last_content();
                for row in grid.cells.chunk_by(|a, b| a.point.line == b.point.line) {
                    let t: String = row.iter().map(|c| c.cell.c).collect();
                    if t.trim_start().starts_with('>') && t.contains("[Image #") {
                        let sanitized: String = t
                            .trim()
                            .chars()
                            .take(120)
                            .map(|c| {
                                if " >[Image#]0123456789".contains(c) {
                                    c
                                } else {
                                    '?'
                                }
                            })
                            .collect();
                        println!("owned test prompt pattern: {sanitized}");
                    }
                }
            }
            assert!(
                Instant::now() < wait,
                "native deletion did not synchronize; observed={:?}",
                Draft::read(Agent::QoderCn, backend.last_content()).map(|d| d.ids())
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let survivors = Draft::read(Agent::QoderCn, backend.last_content())
            .unwrap()
            .ids();
        assert_eq!(
            survivors,
            vec![initial[0].0, initial[2].0],
            "native middle attachment was not removed"
        );
        let expected: Vec<_> = survivors
            .iter()
            .map(|label| initial.iter().find(|(id, _)| id == label).unwrap().1)
            .collect();
        assert_eq!(
            previews
                .items
                .iter()
                .map(|i| i.texture.id())
                .collect::<Vec<_>>(),
            expected
        );
        println!(
            "native deletion survivors={survivors:?}, matched textures={}",
            expected.len()
        );
        // Clear remaining images with actual editor Backspace, not submit.
        for expected in (0..2).rev() {
            frame(vec![key(egui::Key::End)], &mut backend, &mut previews);
            std::thread::sleep(Duration::from_millis(150));
            frame(vec![], &mut backend, &mut previews);
            frame(vec![key(egui::Key::Backspace)], &mut backend, &mut previews);
            let wait = Instant::now() + Duration::from_secs(5);
            loop {
                frame(vec![], &mut backend, &mut previews);
                if previews.items.len() == expected {
                    break;
                }
                assert!(Instant::now() < wait, "native cleanup did not synchronize");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        assert_eq!(
            Draft::read(Agent::QoderCn, backend.last_content()).map(|d| d.ids()),
            Some(vec![])
        );
        assert!(previews.is_empty());
        assert_eq!(calls, 3);
        assert_eq!(accepted, 3);
        assert_eq!(captured, 3);
        println!("all three native paste observations and native removals passed");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "owned isolated native CLI layout check; no model request"]
    fn live_agent_image_layout() {
        use egui_term::{BackendSettings, TerminalBackend, TerminalView};
        let directory =
            std::env::var_os("AI_TERMINAL_QODER_PROBE_DIR").expect("isolated directory");
        let name = std::env::var("AI_TERMINAL_AGENT_PROBE").expect("agent");
        let agent = match name.as_str() {
            "codex" => Agent::Codex,
            "claude" => Agent::Claude,
            "qoder" => Agent::Qoder,
            "qodercn" | "qodercn-yolo" => Agent::QoderCn,
            "kimi" => Agent::Kimi,
            "zcode" => Agent::ZCode,
            "trae" => Agent::Trae,
            _ => panic!("unknown agent"),
        };
        let Some(binary) = crate::launch::executable(agent) else {
            println!("{}: executable not installed", agent.label());
            return;
        };
        let helper = std::path::Path::new("target/debug/ai-terminal-hook.exe")
            .canonicalize()
            .unwrap();
        let args = if agent == Agent::Codex {
            vec!["-c".into(), "check_for_update_on_startup=false".into()]
        } else if name == "qodercn-yolo" {
            vec!["--permission-mode".into(), "bypass_permissions".into()]
        } else {
            vec![]
        };
        let (shell, args) = crate::launch::pty_command(&binary, args, &helper).unwrap();
        let ctx = egui::Context::default();
        crate::appearance::setup(&ctx);
        let (tx, _) = std::sync::mpsc::channel();
        let mut backend = TerminalBackend::new(
            9412,
            ctx.clone(),
            tx,
            BackendSettings {
                shell,
                args,
                working_directory: Some(directory.into()),
                env: std::collections::HashMap::from([
                    ("TERM".into(), "xterm-256color".into()),
                    ("COLORTERM".into(), "truecolor".into()),
                    ("TERM_PROGRAM".into(), "ai-terminal".into()),
                    ("CLAUDECODE".into(), String::new()),
                ]),
            },
        )
        .unwrap();
        let mut previews = Previews::default();
        let frame = |events: Vec<egui::Event>,
                     backend: &mut TerminalBackend,
                     previews: &mut Previews| {
            let mut input = egui::RawInput {
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1380., 730.),
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(true);
            let _ = ctx.run_ui(input, |ui| {
                let has = previews.has_visible();
                let mut size = ui.available_size();
                if has {
                    size.y -= ROW_HEIGHT;
                }
                let mut observer = |content: &RenderableContent, source: ImagePasteSource<'_>| {
                    previews.observe_paste(&ctx, agent, content, source);
                };
                let view = TerminalView::new(ui, backend)
                    .set_native_image_paste(true)
                    .set_native_image_ctrl_v(agent == Agent::ZCode)
                    .set_focus(true)
                    .request_focus(true)
                    .set_font(crate::appearance::current_terminal_font(&ctx, 14.))
                    .observe_image_paste(&mut observer)
                    .set_size(size);
                ui.add(view);
                previews.reconcile(&ctx, agent, backend.last_content());
                if has {
                    previews.show(ui);
                }
            });
        };
        let dump = |content: &RenderableContent| {
            println!(
                "{}: cursor={:?}@{}:{}, size={:?}, draft={:?}",
                agent.label(),
                content.cursor_shape,
                content.cursor_point.line.0,
                content.cursor_point.column.0,
                egui_term::WindowSize::from(content.terminal_size),
                Draft::read(agent, content).map(|d| d.ids())
            );
            // Only structural characters and allowlisted UI terms; no paths, account names, or prompt text.
            for row in content.cells.chunk_by(|a, b| a.point.line == b.point.line) {
                let t: String = row.iter().map(|c| c.cell.c).collect();
                let t = t.trim();
                if t.is_empty() {
                    continue;
                }
                let known: Vec<_> = [
                    "Ask Codex",
                    "OpenAI Codex",
                    "Claude Code",
                    "Qoder CLI",
                    "Kimi",
                    "ZCode",
                    "TRAE",
                    "Trae",
                    "Shift+Tab",
                    "YOLO",
                    "Default",
                    "Accept Edits",
                    "skills",
                    "MCP",
                    "ctx",
                    "context",
                    "Type",
                    "Enter",
                    "trust",
                    "Trust",
                    "login",
                    "Login",
                    "Sign in",
                    "Signed in",
                    "[Image #",
                    "Images",
                    "Attachments",
                    "images",
                    "[image:",
                    "attachments",
                    "Attach",
                    "thinking",
                    "model",
                    "Model",
                    "Ctrl",
                    "Alt",
                    "Tab",
                    "permission",
                    "Permission",
                    "Welcome",
                    "Failed to paste image",
                    "no image",
                    "clipboard",
                    "paste image",
                ]
                .into_iter()
                .filter(|word| t.contains(word))
                .collect();
                let pattern: String = t
                    .chars()
                    .take(36)
                    .map(|ch| {
                        if " *>❯›─━═-│┃┌┐└┘╭╮╰╯[]✨✦●○:|".contains(ch)
                        {
                            ch
                        } else {
                            '·'
                        }
                    })
                    .collect();
                println!(
                    "row {} bg={:?}: {} terms={known:?}",
                    row[0].point.line.0, row[0].cell.bg, pattern
                );
            }
        };
        let until = Instant::now() + Duration::from_secs(18);
        let mut recognized = false;
        loop {
            frame(vec![], &mut backend, &mut previews);
            if Draft::read(agent, backend.last_content()).is_some_and(|d| d.markers.is_empty()) {
                recognized = true;
                break;
            }
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(500));
        frame(vec![], &mut backend, &mut previews);
        if agent == Agent::Trae {
            std::thread::sleep(Duration::from_secs(2));
            frame(vec![], &mut backend, &mut previews);
        }
        recognized &=
            Draft::read(agent, backend.last_content()).is_some_and(|d| d.markers.is_empty());
        dump(backend.last_content());
        if name == "qodercn-yolo" {
            assert!(recognized, "native Qoder CN YOLO editor was not recognized");
            assert!(
                backend
                    .last_content()
                    .cells
                    .chunk_by(|a, b| a.point.line == b.point.line)
                    .any(|row| row
                        .iter()
                        .map(|cell| cell.cell.c)
                        .skip_while(|c| c.is_whitespace())
                        .take(5)
                        .eq("YOLO ".chars())),
                "the owned CLI must display its YOLO header"
            );
        }
        if std::env::var_os("AI_TERMINAL_FILE_FIXTURE_PASTE").is_some() {
            if !recognized {
                println!(
                    "{}: blocked by login/trust or unrecognized layout",
                    agent.label()
                );
                return;
            }
            let fixtures = tempfile::tempdir().unwrap();
            let repeat = std::env::var_os("AI_TERMINAL_FILE_FIXTURE_REPEAT").is_some();
            let path = if repeat {
                fixtures
                    .path()
                    .join("long-copied-images-resource-2026-01-01")
                    .join("fixture-file-00000000-1111-2222-3333-444444444444-with spaces.png")
            } else {
                fixtures.path().join("sample file.png")
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            image::RgbImage::from_pixel(80, 40, image::Rgb([30, 140, 220]))
                .save(&path)
                .unwrap();
            let paths = vec![path.display().to_string()];
            for expected in 1..=if repeat { 4 } else { 1 } {
                assert!(previews.observe_paste(
                    &ctx,
                    agent,
                    backend.last_content(),
                    ImagePasteSource::Files(&paths)
                ));
                let input = format!("\x1b[200~\"{}\"\x1b[201~", paths[0]);
                backend.process_command(egui_term::BackendCommand::Write(input.into_bytes()));
                let deadline = Instant::now() + Duration::from_secs(8);
                loop {
                    frame(vec![], &mut backend, &mut previews);
                    if previews.has_visible()
                        && previews.items.len() + previews.files.len() == expected
                    {
                        break;
                    }
                    if Instant::now() >= deadline {
                        dump(backend.last_content());
                        panic!(
                            "{}: expected {expected} previews; native={}, literal={}, pending={}",
                            agent.label(),
                            previews.items.len(),
                            previews.files.len(),
                            previews.pending.len()
                        );
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                println!(
                    "{}: file preview confirmed; expected={expected}, native={}, literal={}",
                    agent.label(),
                    previews.items.len(),
                    previews.files.len()
                );
            }
            if name == "qodercn-yolo" {
                let original = previews
                    .items
                    .iter()
                    .map(|item| (item.label, item.texture.id()))
                    .collect::<Vec<_>>();
                assert_eq!(original.len(), if repeat { 4 } else { 1 });
                let key = |key| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(vec![key(egui::Key::End)], &mut backend, &mut previews);
                std::thread::sleep(Duration::from_millis(150));
                frame(vec![], &mut backend, &mut previews);
                frame(vec![key(egui::Key::Backspace)], &mut backend, &mut previews);
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut remove_separator = Some(Instant::now() + Duration::from_millis(500));
                loop {
                    frame(vec![], &mut backend, &mut previews);
                    let surviving = &original[..original.len() - 1];
                    let thumbnails_match = previews
                        .items
                        .iter()
                        .map(|item| (item.label, item.texture.id()))
                        .eq(surviving.iter().copied());
                    let native_ids =
                        Draft::read(agent, backend.last_content()).map(|draft| draft.ids());
                    if thumbnails_match
                        && native_ids.as_ref().is_some_and(|ids| {
                            ids.iter().copied().eq(surviving.iter().map(|item| item.0))
                        })
                    {
                        println!(
                            "Qoder CN YOLO: native deletion retained {} original thumbnails",
                            surviving.len()
                        );
                        break;
                    }
                    // File paste can leave a whitespace separator after the marker.
                    if remove_separator.is_some_and(|retry| Instant::now() >= retry)
                        && native_ids.as_ref().is_some_and(|ids| {
                            ids.iter().copied().eq(original.iter().map(|item| item.0))
                        })
                    {
                        remove_separator = None;
                        frame(vec![key(egui::Key::Backspace)], &mut backend, &mut previews);
                    }
                    assert!(
                        Instant::now() < deadline,
                        "Qoder CN YOLO native deletion did not synchronize: native IDs={native_ids:?}, thumbnails={}",
                        previews.items.len()
                    );
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            return; // Drop only this owned PTY. Never submit the draft.
        }
        if agent == Agent::Claude && std::env::var_os("AI_TERMINAL_CLAUDE_FIXTURE_PASTE").is_some()
        {
            use egui_term::BackendCommand;
            assert!(recognized, "Claude editor must be ready");
            let fixtures = tempfile::tempdir().unwrap();
            let wait_for = |backend: &mut TerminalBackend, previews: &mut Previews, ids: &[u64]| {
                let deadline = Instant::now() + Duration::from_secs(8);
                loop {
                    frame(vec![], backend, previews);
                    if previews
                        .items
                        .iter()
                        .map(|item| item.label)
                        .eq(ids.iter().copied())
                        && Draft::read(agent, backend.last_content())
                            .is_some_and(|d| d.ids() == ids)
                    {
                        break;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "native IDs and thumbnails must match {ids:?}"
                    );
                    std::thread::sleep(Duration::from_millis(40));
                }
            };
            let mut ids = vec![];
            let mut textures = vec![];
            for n in 1..=3u8 {
                let path = fixtures.path().join(format!("sample-{n}.png"));
                let pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([30, n * 75, 20, 255]));
                pixels.save(&path).unwrap();
                assert!(previews.prepare_capture(&ctx, agent, backend.last_content()));
                previews.stage(
                    &ctx,
                    Some(ColorImage::from_rgba_unmultiplied([8, 8], pixels.as_raw())),
                );
                let input = format!("\x1b[200~{}\x1b[201~", path.display());
                backend.process_command(BackendCommand::Write(input.into_bytes()));
                ids.push(u64::from(n));
                wait_for(&mut backend, &mut previews, &ids);
                textures.push(previews.items.back().unwrap().texture.id());
            }
            // At the end Claude inserts a space after a file paste. Two left
            // arrows put the caret directly after the second attachment.
            for bytes in [b"\x1b[D".as_slice(), b"\x1b[D", b"\x7f"] {
                backend.process_command(BackendCommand::Write(bytes.to_vec()));
                std::thread::sleep(Duration::from_millis(180));
                frame(vec![], &mut backend, &mut previews);
            }
            wait_for(&mut backend, &mut previews, &[1, 3]);
            assert_eq!(previews.items[0].texture.id(), textures[0]);
            assert_eq!(previews.items[1].texture.id(), textures[2]);
            backend.process_command(BackendCommand::Write(b"\x7f\x7f".to_vec()));
            wait_for(&mut backend, &mut previews, &[3]);
            assert_eq!(previews.items[0].texture.id(), textures[2]);
            println!(
                "Claude native deletion: [1, 2, 3] -> [1, 3] -> [3], original textures retained"
            );
            return;
        }
        if !recognized || std::env::var("AI_TERMINAL_CLIPBOARD_TEST_CONSENT").as_deref() != Ok("1")
        {
            println!("No input sent: editor not confirmed or layout-only check");
            return;
        }
        if clipboard_image().is_none() {
            println!("No input sent: authorized clipboard image is no longer available");
            return;
        }
        let sequence =
            unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        for _ in 0..4 {
            assert_eq!(
                unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() },
                sequence
            );
            frame(
                vec![egui::Event::Paste(String::new())],
                &mut backend,
                &mut previews,
            );
            std::thread::sleep(Duration::from_millis(160));
        }
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            frame(vec![], &mut backend, &mut previews);
            if previews.items.len() == 4 && previews.has_visible() {
                break;
            }
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        dump(backend.last_content());
        println!(
            "rapid native paste: bound={}, pending={}, visible={}",
            previews.items.len(),
            previews.pending.len(),
            previews.has_visible()
        );
        assert_eq!(
            previews.items.len(),
            4,
            "four native pastes must match four thumbnails"
        );
        assert_eq!(
            previews.items.iter().map(|i| i.label).collect::<Vec<_>>(),
            Draft::read(agent, backend.last_content()).unwrap().ids()
        );
        if agent == Agent::ZCode {
            let key = |key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let before = previews
                .items
                .iter()
                .map(|i| i.texture.id())
                .collect::<Vec<_>>();
            let observe_selection = |backend: &TerminalBackend| {
                let content = backend.last_content();
                println!(
                    "selection: caret {:?}@{}:{}, draft {:?}",
                    content.cursor_shape,
                    content.cursor_point.line.0,
                    content.cursor_point.column.0,
                    Draft::read(agent, content)
                );
                for row in content.cells.chunk_by(|a, b| a.point.line == b.point.line) {
                    let text: String = row.iter().map(|c| c.cell.c).collect();
                    if text.contains("Images") && text.contains("[Image #") {
                        let structural: String = text
                            .chars()
                            .take(150)
                            .map(|ch| {
                                if "Images#0123456789 []·•⋅<>(){}|:›❯←→↑↓★▶◀-=".contains(ch)
                                {
                                    ch
                                } else {
                                    '?'
                                }
                            })
                            .collect();
                        println!("attachment row structure: {}", structural.trim_end());
                        for c in row.iter().filter(|c| c.cell.c == '[' || c.cell.c == ']') {
                            println!(
                                "marker boundary col={} fg={:?} bg={:?} flags={:?}",
                                c.point.column.0, c.cell.fg, c.cell.bg, c.cell.flags
                            );
                        }
                    }
                }
            };
            for k in [
                egui::Key::ArrowUp,
                egui::Key::ArrowRight,
                egui::Key::ArrowRight,
            ] {
                frame(vec![key(k)], &mut backend, &mut previews);
                std::thread::sleep(Duration::from_millis(350));
                frame(vec![], &mut backend, &mut previews);
                observe_selection(&backend);
                if Draft::read(agent, backend.last_content()).is_none() {
                    dump(backend.last_content());
                }
            }
            frame(vec![key(egui::Key::Backspace)], &mut backend, &mut previews);
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                frame(vec![], &mut backend, &mut previews);
                if previews.items.len() == 3 {
                    break;
                }
                if Instant::now() >= until {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            observe_selection(&backend);
            println!(
                "ZCode native deletion: remaining thumbnails={}, original textures retained={}",
                previews.items.len(),
                previews
                    .items
                    .iter()
                    .filter(|item| before.contains(&item.texture.id()))
                    .count()
            );
            assert_eq!(previews.items.len(), 3);
            assert_eq!(
                previews
                    .items
                    .iter()
                    .map(|i| i.texture.id())
                    .collect::<Vec<_>>(),
                vec![before[0], before[2], before[3]]
            );
        }
    }

    #[test]
    fn bounds_and_aspect_ratio() {
        assert_eq!(preview_size(3840, 2160), Some([2560, 1440]));
        assert_eq!(preview_size(100, 200), Some([100, 200]));
        assert_eq!(preview_size(1, 10000), Some([1, 2560]));
        assert_eq!(preview_size(u32::MAX, u32::MAX), None);
        assert_eq!(preview_size(0, 20), None);
    }

    #[cfg(windows)]
    #[test]
    fn owned_windows_bitmap_is_scaled_without_clipboard_access() {
        use windows_sys::Win32::Graphics::Gdi::*;
        let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 1280;
        info.bmiHeader.biHeight = -720;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = std::ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(
                std::ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            )
        };
        assert!(!bitmap.is_null() && !bits.is_null());
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), 1280 * 720 * 4) };
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[20, 90, 210, 255]);
        }
        let result = bitmap_preview(bitmap);
        unsafe {
            DeleteObject(bitmap);
        }
        let preview = result.unwrap();
        assert_eq!(preview.size, [1280, 720]);
        assert_eq!(preview.pixels[0], egui::Color32::from_rgb(210, 90, 20));
    }

    #[test]
    fn png_and_retention_are_bounded_and_isolated() {
        let image = image::RgbaImage::from_pixel(1280, 720, image::Rgba([48, 216, 130, 200]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let preview = png_preview(bytes.get_ref()).unwrap();
        assert_eq!(preview.size, [1280, 720]);
        assert!(png_preview(b"not a PNG").is_none());
        let ctx = egui::Context::default();
        let mut a = Previews::default();
        let mut b = Previews::default();
        for _ in 0..40 {
            a.push(&ctx, preview.clone());
        }
        let first = a.items[0].texture.id();
        for _ in 0..20 {
            b.push(&ctx, preview.clone());
        }
        assert_eq!(a.len(), 40);
        assert_eq!(a.items[0].texture.id(), first);
        assert_eq!(b.len(), 20);
        a.clear();
        assert!(a.is_empty());
        assert_eq!(b.len(), 20);
    }
}

#[cfg(test)]
mod file_pool_tests {
    use super::*;

    #[test]
    fn slow_file_read_does_not_block_another_worker() {
        static ENTERED: OnceLock<mpsc::Sender<()>> = OnceLock::new();
        static RELEASE: OnceLock<Mutex<mpsc::Receiver<()>>> = OnceLock::new();
        let (entered, wait_entered) = mpsc::channel();
        let (release, wait_release) = mpsc::channel();
        assert!(ENTERED.set(entered).is_ok());
        assert!(RELEASE.set(Mutex::new(wait_release)).is_ok());
        fn decode(path: &Path) -> Option<PreparedPreview> {
            if path == Path::new("slow-fixture") {
                ENTERED.get().unwrap().send(()).unwrap();
                RELEASE
                    .get()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
            None // completion is enough; no real file read or texture needed.
        }
        let pool = file_preview_pool(decode).unwrap();
        let ctx = egui::Context::default();
        let guard = Arc::new(());
        let submit = |path: &str| {
            let (reply, receiver) = mpsc::sync_channel(1);
            pool.send(FilePreviewRequest {
                path: PathBuf::from(path),
                reply,
                context: ctx.clone(),
                alive: Arc::downgrade(&guard),
            })
            .ok()
            .unwrap();
            receiver
        };
        let slow = submit("slow-fixture");
        wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
        let fast = submit("fast-fixture");
        let fast_result = fast.recv_timeout(Duration::from_secs(2));
        let _ = release.send(());
        assert!(
            fast_result.is_ok(),
            "the fast request was blocked behind the slow read"
        );
        assert!(slow.recv_timeout(Duration::from_secs(2)).is_ok());
    }
}
