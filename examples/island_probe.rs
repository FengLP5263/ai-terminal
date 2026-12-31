//! Native multi-window probe using production settings, island rendering and restore commands.
//! Synthetic metadata only; never starts an Agent or submits a model request.
use ai_terminal::{
    appearance,
    floating::{self, Action, FloatingBar, Item, Snapshot},
    i18n::{self, Language, Locale},
    model::UiSettings,
    settings,
    sidebar::Icons,
    status::Activity,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
struct Probe {
    renderer: egui_term::TextRendererSession,
    bar: FloatingBar,
    snapshot: Snapshot,
    prefs: UiSettings,
    open: bool,
    began: Instant,
    stage: u8,
    click_stage: u8,
    next_click_event: Option<Instant>,
    click_released: Option<Instant>,
    visible_switch_after: Option<Duration>,
    switch_after: Option<Duration>,
    restored_before_activation: bool,
    output: PathBuf,
    shots: usize,
    minimized: bool,
    restored: bool,
    selected: bool,
    root_frames: u64,
    frames_while_minimized: u64,
    closed: bool,
    reopened: bool,
    island_visible_minimized: bool,
    island_topmost: bool,
    recovery_rx: Option<std::sync::mpsc::Receiver<Vec<serde_json::Value>>>,
    recovery_checks: Vec<serde_json::Value>,
}
fn save_image(path: &std::path::Path, image: &egui::ColorImage) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(
            &image
                .pixels
                .iter()
                .flat_map(|c| c.to_array())
                .collect::<Vec<_>>(),
        )
        .unwrap();
}
impl eframe::App for Probe {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
    #[cfg(feature = "renderer-glow")]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.renderer.release();
    }
    #[cfg(not(feature = "renderer-glow"))]
    fn on_exit(&mut self) {
        self.renderer.release();
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let child = input.viewport_id == floating::viewport_id();
        for event in &input.events {
            if let egui::Event::Screenshot { image, .. } = event {
                let name = if child && self.stage == 10 {
                    "island-recovered.png"
                } else {
                    match (child, self.stage >= 6) {
                        (true, false) => "island-zh.png",
                        (false, false) => "settings-zh.png",
                        (true, true) => "island-en.png",
                        (false, true) => "settings-en.png",
                    }
                };
                save_image(&self.output.join(name), image);
                self.shots += 1;
            }
        }
        if child
            && matches!(self.stage, 2 | 4)
            && self.click_stage < 3
            && self
                .next_click_event
                .is_none_or(|deadline| Instant::now() >= deadline)
        {
            input.focused = true;
            input
                .viewports
                .entry(floating::viewport_id())
                .or_default()
                .focused = Some(true);
            let x = if self.stage == 2 { 124.0 } else { 28.0 };
            let pos = egui::pos2(x, 24.0);
            input.events.push(egui::Event::PointerMoved(pos));
            if self.click_stage != 0 {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: self.click_stage == 1,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let now = Instant::now();
            let delay = match self.click_stage {
                0 => Some(Duration::from_millis(90)), // Start the companion reaction.
                1 => Some(Duration::from_millis(35)), // Release well before the move hold.
                _ => None,
            };
            self.next_click_event = delay.map(|delay| {
                ctx.request_repaint_after_for(delay, floating::viewport_id());
                now + delay
            });
            if delay.is_none() {
                self.click_released = Some(now);
            }
            self.click_stage += 1;
        }
    }
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let elapsed = self.began.elapsed().as_secs_f32();
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimized {
            self.minimized = true;
            let (visible, topmost) = owned_island_state();
            self.island_visible_minimized |= visible;
            self.island_topmost |= topmost;
        }
        if self.selected && self.minimized && !minimized {
            self.restored = true;
        }
        for action in self.bar.actions() {
            match action {
                Action::Activate(id) => {
                    assert_ne!(self.snapshot.active.as_deref(), Some(id.as_str()));
                    if self.stage == 4 {
                        self.selected = id == "session-0";
                        self.switch_after = self.click_released.map(|released| released.elapsed());
                        self.restored_before_activation = !minimized;
                    }
                    self.snapshot.active = Some(id);
                }
                Action::Disable => self.prefs.floating_enabled = false,
                Action::Position(pos) => self.prefs.floating_position_pixels = Some(pos),
            }
        }
        match self.stage {
            0 if elapsed > 1.5 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                ctx.send_viewport_cmd_to(
                    floating::viewport_id(),
                    egui::ViewportCommand::Screenshot(egui::UserData::default()),
                );
                self.stage = 1;
            }
            1 if self.shots >= 2 => {
                self.stage = 2;
                ctx.request_repaint_of(floating::viewport_id());
            }
            2 if elapsed > 3.5 => {
                self.stage = 3;
                self.click_stage = 0;
                self.click_released = None;
                self.next_click_event = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            3 if elapsed > 4.5 => {
                self.snapshot.items[0].activity = Activity::Completed;
                self.snapshot.items[0].question_unread = false;
                self.stage = 4;
                ctx.request_repaint_of(floating::viewport_id());
            }
            4 if elapsed > 6.0 => {
                self.prefs.language = Language::En;
                i18n::apply(ctx, Language::En);
                self.snapshot.locale = Locale::En;
                for (i, item) in self.snapshot.items.iter_mut().take(6).enumerate() {
                    item.name = [
                        "Web app ✨",
                        "API service",
                        "Release 🚀",
                        "Documentation",
                        "Code review",
                        "Desktop app",
                    ][i]
                        .into();
                }
                self.stage = 5;
            }
            5 if elapsed > 7.0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                ctx.send_viewport_cmd_to(
                    floating::viewport_id(),
                    egui::ViewportCommand::Screenshot(egui::UserData::default()),
                );
                self.stage = 6;
            }
            6 if elapsed > 9.0 => {
                self.prefs.floating_enabled = false;
                self.stage = 7;
            }
            7 if elapsed > 10.0 => {
                self.closed =
                    !ctx.input(|i| i.raw.viewports.contains_key(&floating::viewport_id()));
                self.prefs.floating_enabled = true;
                self.stage = 8;
            }
            8 if elapsed > 11.0 => {
                self.reopened =
                    ctx.input(|i| i.raw.viewports.contains_key(&floating::viewport_id()));
                // Pause all synthetic activity and leave the root idle while
                // the worker provokes actual native window-state changes.
                for item in &mut self.snapshot.items {
                    item.activity = Activity::Idle;
                    item.unread = false;
                    item.question_unread = false;
                }
                self.recovery_rx = Some(probe_recovery(ctx.clone()));
                self.stage = 9;
            }
            9 => {
                if let Some(checks) = self.recovery_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
                    self.recovery_checks = checks;
                    ctx.send_viewport_cmd_to(
                        floating::viewport_id(),
                        egui::ViewportCommand::Screenshot(egui::UserData::default()),
                    );
                    self.stage = 10;
                }
            }
            10 if self.shots >= 5 => {
                let fast_switch = self
                    .switch_after
                    .is_some_and(|delay| delay < Duration::from_millis(400));
                let visible_switch_fast = self
                    .visible_switch_after
                    .is_some_and(|delay| delay < Duration::from_millis(300));
                let ok = visible_switch_fast
                    && self.minimized
                    && self.restored
                    && self.restored_before_activation
                    && fast_switch
                    && self.selected
                    && self.shots >= 5
                    && self.recovery_checks.len() == RECOVERY_CASES.len()
                    && self.recovery_checks.iter().all(|check| check["ok"] == true)
                    && self.closed
                    && self.reopened
                    && self.island_visible_minimized
                    && self.island_topmost;
                let result = serde_json::json!({
                    "ok": ok,
                    "main_minimized": self.minimized,
                    "main_restored": self.restored,
                    "restored_before_activation": self.restored_before_activation,
                    "visible_animated_avatar_draw_ms": self.visible_switch_after.map(|delay| delay.as_secs_f64() * 1000.0),
                    "animated_avatar_switch_ms": self.switch_after.map(|delay| delay.as_secs_f64() * 1000.0),
                    "session_clicked": self.selected,
                    "screenshots": self.shots,
                    "island_closed": self.closed,
                    "island_reopened": self.reopened,
                    "island_visible_while_main_minimized": self.island_visible_minimized,
                    "island_topmost": self.island_topmost,
                    "visibility_recovery": self.recovery_checks,
                    "floating_window": floating::diagnostics(ctx, self.prefs.floating_enabled),
                    "root_frames": self.root_frames,
                    "root_frames_while_minimized": self.frames_while_minimized,
                    "real_model_requests": false
                });
                std::fs::write(
                    self.output.join("result.json"),
                    serde_json::to_vec_pretty(&result).unwrap(),
                )
                .unwrap();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.stage = 11;
            }
            _ => {}
        }
        if self.prefs.floating_enabled {
            self.bar.update(self.snapshot.clone(), ctx);
            self.bar.show(ctx, self.prefs.floating_position_pixels);
        } else {
            self.bar.dismiss(ctx);
        }
        if elapsed > 20.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.stage == 2 {
            // Only a watchdog for this phase. The click must wake an otherwise
            // idle root while the animated floating window is drawing.
            ctx.request_repaint_after(Duration::from_secs_f32((3.55 - elapsed).max(0.0)));
        } else if self.stage == 9 {
            // No polling of the root for the recovery test. The worker wakes
            // it when validation finishes, with a one-shot timeout as backup.
            ctx.request_repaint_after(Duration::from_secs_f32((20.05 - elapsed).max(0.0)));
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.root_frames += 1;
        if self.stage == 2
            && self.snapshot.active.as_deref() == Some("session-2")
            && self.visible_switch_after.is_none()
        {
            self.visible_switch_after = self.click_released.map(|released| released.elapsed());
        }
        if ui.input(|i| i.viewport().minimized.unwrap_or(false)) {
            self.frames_while_minimized += 1;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(appearance::TERMINAL_BG)
                    .inner_margin(20),
            )
            .show(ui, |ui| {
                ui.heading("ai-terminal · native multi-window check");
                ui.label("Synthetic task states. No Agent or model request.");
                if let Some(active) = &self.snapshot.active {
                    ui.label(format!("Selected: {active}"));
                }
            });
        if settings::show(ui.ctx(), &mut self.open, &mut self.prefs) {
            i18n::apply(ui.ctx(), self.prefs.language);
            self.snapshot.locale = self.prefs.language.resolve();
        }
    }
}
fn main() -> eframe::Result {
    ai_terminal::launch::prepare_gui_environment();
    let output = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("island_probe output-directory"),
    );
    std::fs::create_dir_all(&output).unwrap();
    let verify = output.clone();
    eframe::run_native(
        "ai-terminal island probe",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1000.0, 680.0])
                .with_transparent(true)
                .with_icon(appearance::window_icon()),
            ..Default::default()
        },
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            floating::register_main_window(&cc.egui_ctx, cc);
            floating::enable_diagnostics(&cc.egui_ctx, &output);
            i18n::apply(&cc.egui_ctx, Language::ZhCn);
            let icons = Icons::new(&cc.egui_ctx);
            let snapshot = Snapshot {
                groups: Vec::new(),
                items: [
                    ("网站开发 ✨", Activity::Working),
                    ("接口联调", Activity::Waiting),
                    ("发布准备 🚀", Activity::Completed),
                    ("文档整理", Activity::Working),
                    ("代码审查", Activity::Idle),
                    ("桌面应用", Activity::Failed),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (name, activity))| Item {
                    avatar: match i {
                        0 => ai_terminal::model::SessionAvatar::Sprout,
                        2 => ai_terminal::model::SessionAvatar::Bubble,
                        _ => ai_terminal::model::SessionAvatar::Agent,
                    },
                    id: format!("session-{i}"),
                    name: name.into(),
                    agent: [
                        ai_terminal::model::Agent::Codex,
                        ai_terminal::model::Agent::Claude,
                        ai_terminal::model::Agent::QoderCn,
                        ai_terminal::model::Agent::Kimi,
                        ai_terminal::model::Agent::ZCode,
                        ai_terminal::model::Agent::Trae,
                    ][i],
                    color: None,
                    activity,
                    unread: true,
                    question_unread: i == 0,
                })
                .chain((6..12).map(|i| Item {
                    avatar: Default::default(),
                    id: format!("session-{i}"),
                    name: format!("Session {i}"),
                    agent: ai_terminal::model::Agent::Shell,
                    color: None,
                    activity: Activity::Idle,
                    unread: false,
                    question_unread: false,
                }))
                .collect(),
                active: Some("session-0".into()),
                locale: Locale::ZhCn,
            };
            Ok(Box::new(Probe {
                renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                bar: FloatingBar::new(icons),
                snapshot,
                prefs: UiSettings {
                    language: Language::ZhCn,
                    floating_enabled: true,
                    floating_position_pixels: Some([60.0, 60.0]),
                    ..Default::default()
                },
                open: true,
                began: Instant::now(),
                stage: 0,
                click_stage: 0,
                next_click_event: None,
                click_released: None,
                visible_switch_after: None,
                switch_after: None,
                restored_before_activation: false,
                output,
                shots: 0,
                minimized: false,
                restored: false,
                selected: false,
                root_frames: 0,
                frames_while_minimized: 0,
                closed: false,
                reopened: false,
                island_visible_minimized: false,
                island_topmost: false,
                recovery_rx: None,
                recovery_checks: Vec::new(),
            }))
        }),
    )?;
    let result: serde_json::Value =
        serde_json::from_slice(&std::fs::read(verify.join("result.json")).expect("probe report"))
            .unwrap();
    assert_eq!(result["ok"], true, "{result}");
    Ok(())
}

#[cfg(windows)]
fn owned_island_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        // Read window metadata for this probe process only; never send OS input.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == std::process::id() {
                let mut title = [0u16; 80];
                let len = GetWindowTextW(window, title.as_mut_ptr(), 80);
                if String::from_utf16_lossy(&title[..len as usize]) == "ai-terminal status" {
                    *(data as *mut HWND) = window;
                    return 0;
                }
            }
            1
        }
    }
    let mut hwnd: HWND = std::ptr::null_mut();
    unsafe {
        EnumWindows(Some(visit), &mut hwnd as *mut _ as LPARAM);
    };
    hwnd
}

#[cfg(windows)]
fn owned_island_state() -> (bool, bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let hwnd = owned_island_window();
    unsafe {
        (
            IsWindowVisible(hwnd) != 0,
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0,
        )
    }
}

const RECOVERY_CASES: [&str; 8] = [
    "hidden",
    "minimized",
    "not_topmost",
    "offscreen",
    "clipped",
    "cancelled_move",
    "resume",
    "topmost_peer",
];

// A real topmost peer covering the center must stay above the bar, even
// across activation and the delayed surface refresh. This worker owns the
// temporary peer. Only the probe's own bar receives synthetic messages.
#[cfg(windows)]
fn topmost_peer_stays_above(
    bar: windows_sys::Win32::Foundation::HWND,
    rect: &windows_sys::Win32::Foundation::RECT,
) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};
    let center = POINT {
        x: rect.left.midpoint(rect.right),
        y: rect.top.midpoint(rect.bottom),
    };
    unsafe {
        let peer = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            windows::core::w!("BUTTON").0,
            null(),
            WS_POPUP,
            center.x - 10,
            center.y - 10,
            20,
            20,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if peer.is_null() {
            return false;
        }
        ShowWindow(peer, SW_SHOWNOACTIVATE);
        let covered = WindowFromPoint(center) == peer;
        SendMessageW(bar, WM_ACTIVATEAPP, 1, 0);
        SendMessageW(bar, WM_DISPLAYCHANGE, 32, 0);
        std::thread::sleep(Duration::from_millis(720));
        let stayed_above = WindowFromPoint(center) == peer;
        DestroyWindow(peer);
        SendMessageW(bar, WM_ACTIVATEAPP, 0, 0);
        covered && stayed_above
    }
}

#[cfg(windows)]
fn probe_recovery(ctx: egui::Context) -> std::sync::mpsc::Receiver<Vec<serde_json::Value>> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow},
        UI::WindowsAndMessaging::*,
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(350));
        let hwnd = owned_island_window();
        let mut original = RECT::default();
        let mut checks = Vec::new();
        if hwnd.is_null() || unsafe { GetWindowRect(hwnd, &mut original) } == 0 {
            let _ = sender.send(checks);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        for name in RECOVERY_CASES {
            if owned_island_window() != hwnd {
                break;
            }
            let began = Instant::now();
            // Restrict fault injection to the verified native HWND of this
            // isolated probe, with no global input or desktop manipulation.
            let applied = unsafe {
                match name {
                    "topmost_peer" => topmost_peer_stays_above(hwnd, &original),
                    "hidden" => ShowWindow(hwnd, SW_HIDE) != 0,
                    "minimized" => ShowWindow(hwnd, SW_SHOWMINNOACTIVE) != 0,
                    "not_topmost" => {
                        SetWindowPos(
                            hwnd,
                            HWND_NOTOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        ) != 0
                    }
                    "cancelled_move" | "resume" => {
                        // Simulate a native drag interrupted before WM_EXITSIZEMOVE.
                        SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
                        if name == "cancelled_move" {
                            SendMessageW(hwnd, WM_CANCELMODE, 0, 0);
                            ShowWindow(hwnd, SW_HIDE) != 0
                        } else {
                            let moved = SetWindowPos(
                                hwnd,
                                HWND_NOTOPMOST,
                                -30_000,
                                -30_000,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                            // Only this window receives the simulated system notifications.
                            SendMessageW(hwnd, WM_DISPLAYCHANGE, 32, 0);
                            SendMessageW(
                                hwnd,
                                WM_POWERBROADCAST,
                                PBT_APMRESUMEAUTOMATIC as usize,
                                0,
                            );
                            moved != 0
                        }
                    }
                    _ => {
                        let (x, y) = if name == "clipped" {
                            // A 1px strip touches a monitor but contains no usable avatar.
                            (
                                original.left,
                                GetSystemMetrics(SM_YVIRTUALSCREEN) + 1
                                    - (original.bottom - original.top),
                            )
                        } else {
                            (-30_000, -30_000)
                        };
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        ) != 0
                    }
                }
            };
            // Let system messages and the app's deferred reconciliation settle.
            let settle = if name == "resume" { 500 } else { 70 };
            std::thread::sleep(Duration::from_millis(settle));
            let restored = loop {
                let (visible, topmost) = owned_island_state();
                let mut rect = RECT::default();
                let healthy = owned_island_window() == hwnd
                    && visible
                    && topmost
                    && unsafe {
                        IsIconic(hwnd) == 0
                            && !MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).is_null()
                            && GetWindowRect(hwnd, &mut rect) != 0
                    }
                    && (original.left - rect.left).abs() <= 2
                    && (original.top - rect.top).abs() <= 2
                    && (original.right - rect.right).abs() <= 2
                    && (original.bottom - rect.bottom).abs() <= 2;
                if healthy || began.elapsed() > Duration::from_secs(1) {
                    break healthy;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            checks.push(serde_json::json!({
                "case": name,
                "ok": applied && restored,
                "elapsed_ms": began.elapsed().as_millis(),
            }));
            if !applied || !restored {
                // Reset only our probe window so the next case is independent.
                if owned_island_window() != hwnd {
                    break;
                }
                unsafe {
                    SendMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        original.left,
                        original.top,
                        original.right - original.left,
                        original.bottom - original.top,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    );
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = sender.send(checks);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    });
    receiver
}

#[cfg(not(windows))]
fn probe_recovery(_: egui::Context) -> std::sync::mpsc::Receiver<Vec<serde_json::Value>> {
    panic!("Native recovery acceptance requires Windows");
}

#[cfg(not(windows))]
fn owned_island_state() -> (bool, bool) {
    (false, false)
}
