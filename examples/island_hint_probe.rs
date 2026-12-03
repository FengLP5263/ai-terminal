//! Owned-window native tooltip and hook-lifecycle acceptance. Synthetic data only.
#[cfg(not(windows))]
fn main() {
    panic!("Native tooltip acceptance requires Windows");
}
#[cfg(windows)]
fn main() -> eframe::Result {
    windows::run()
}
#[cfg(windows)]
mod windows {
    use ai_terminal::{
        appearance,
        floating::{self, FloatingBar, Item, Snapshot},
        i18n::{Language, Locale},
        model::{Agent, SessionAvatar, SessionColor, SessionGroup},
        sidebar::Icons,
        status::{Activity, HookEvent, Status},
    };
    use std::{
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{
                BitBlt, CAPTUREBLT, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
                DeleteDC, DeleteObject, GetDC, GetPixel, ReleaseDC, SRCCOPY, SelectObject,
            },
        },
        UI::WindowsAndMessaging::*,
    };
    struct Probe {
        renderer: egui_term::TextRendererSession,
        bar: FloatingBar,
        icons: Icons,
        snapshot: Snapshot,
        output: PathBuf,
        began: Instant,
        since: Instant,
        stage: usize,
        checks: Vec<serde_json::Value>,
        root_capture: bool,
        bar_capture: bool,
        capture_requested: bool,
        hover_stage: Option<usize>,
        hint_capture: Option<usize>,
        hint_requested: bool,
        color_pixels: usize,
        last_switch_window: Option<(bool, usize)>,
        popup_frames: [u64; 2],
        popup_frame_before_move: u64,
        group_paint: Option<std::sync::mpsc::Receiver<Option<Duration>>>,
        painted_after: Option<Duration>,
    }
    // Mix animated companions, groups and the two static shell icons on one rail.
    const SWITCHES: [(usize, bool); 10] = [
        (0, false),
        (1, false),
        (2, true),
        (3, true),
        (2, true),
        (0, false),
        (4, false),
        (5, false),
        (3, true),
        (5, false),
    ];

    fn switch_at(stage: usize) -> Option<(usize, bool)> {
        stage.checked_sub(3).and_then(|i| SWITCHES.get(i)).copied()
    }

    fn own_windows() -> (HWND, HWND, HWND) {
        unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid != std::process::id() {
                return 1;
            }
            let mut title = [0u16; 100];
            let a = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), 100) };
            let result = unsafe { &mut *(data as *mut (HWND, HWND, HWND)) };
            if unsafe { IsWindowVisible(hwnd) } != 0 {
                match String::from_utf16_lossy(&title[..a as usize]).as_str() {
                    "ai-terminal status" => result.0 = hwnd,
                    "ai-terminal hint" => result.1 = hwnd,
                    "ai-terminal group" => result.2 = hwnd,
                    _ => {}
                }
            }
            1
        }
        let mut result = (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        unsafe { EnumWindows(Some(visit), &mut result as *mut _ as LPARAM) };
        result
    }
    fn rect(hwnd: HWND) -> [i32; 4] {
        let mut r = RECT::default();
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut r) }, 0);
        [r.left, r.top, r.right, r.bottom]
    }
    // Sample the painted member row without invalidating, capturing, or waking its window.
    fn measure_group_paint(
        ctx: egui::Context,
        slot: usize,
    ) -> std::sync::mpsc::Receiver<Option<Duration>> {
        let start = Instant::now();
        let (sender, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let color = if slot == 2 {
                SessionColor::Green
            } else {
                SessionColor::Red
            };
            let expected = ai_terminal::chrome::session_fill(Some(color), false, false);
            let elapsed = loop {
                let (bar, _, group) = own_windows();
                if !bar.is_null() && !group.is_null() {
                    let bar = rect(bar);
                    let popup = rect(group);
                    let scale = (bar[3] - bar[1]) as f32 / 48.0;
                    let target = bar[0] + ((28.0 + slot as f32 * 48.0) * scale).round() as i32;
                    if ((popup[0] + popup[2]) / 2 - target).abs() <= 2 {
                        let dc = unsafe { GetDC(group) };
                        let pixel = unsafe {
                            GetPixel(
                                dc,
                                (popup[2] - popup[0]) * 4 / 5,
                                (116.0 * scale).round() as i32,
                            )
                        };
                        unsafe { ReleaseDC(group, dc) };
                        let rgb = pixel.to_le_bytes();
                        if rgb[..3]
                            .iter()
                            .zip(expected.to_array())
                            .all(|(a, b)| a.abs_diff(b) <= 2)
                        {
                            break Some(start.elapsed());
                        }
                    }
                }
                if start.elapsed() > Duration::from_secs(3) {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let _ = sender.send(elapsed);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
        result
    }
    // A framebuffer readback can contain text even if Windows never displays the HWND.
    // Check the background and sample glyphs across the name, shell and status on screen.
    fn assert_presented_hint(hwnd: HWND, image: &egui::ColorImage) {
        assert!(!hwnd.is_null(), "expected a visible session hint");
        let [width, height] = image.size;
        // Stay clear of the native window's rounded corners.
        let mut samples = vec![(width / 2, 3), (width / 2, height - 4)];
        for band in 0..6 {
            let columns = width * band / 6..width * (band + 1) / 6;
            if let Some(pos) = (0..height).find_map(|y| {
                columns.clone().find_map(|x| {
                    let [r, g, b, _] = image[(x, y)].to_array();
                    (r.min(g).min(b) >= 225).then_some((x, y))
                })
            }) {
                samples.push(pos);
            }
        }
        assert!(samples.len() >= 5, "need text samples across the hint");
        let mut origin = POINT::default();
        unsafe {
            assert_ne!(ClientToScreen(hwnd, &mut origin), 0);
            DwmFlush();
            let screen = GetDC(std::ptr::null_mut());
            assert!(!screen.is_null());
            let mut client = RECT::default();
            assert_ne!(GetClientRect(hwnd, &mut client), 0);
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
            assert!(!memory.is_null() && !bitmap.is_null());
            let previous = SelectObject(memory, bitmap);
            let copied = BitBlt(
                memory,
                0,
                0,
                client.right,
                client.bottom,
                screen,
                origin.x,
                origin.y,
                SRCCOPY | CAPTUREBLT,
            );
            let missing = samples.iter().find(|&&(x, y)| {
                let expected = image[(x, y)].to_array();
                let px = x as i32 * client.right / width as i32;
                let py = y as i32 * client.bottom / height as i32;
                // DWM can resample the client by a pixel at fractional DPI.
                !(-2..=2).any(|dy| {
                    (-2..=2).any(|dx| {
                        let pixel = GetPixel(memory, px + dx, py + dy);
                        pixel != u32::MAX
                            && pixel.to_le_bytes()[..3]
                                .iter()
                                .zip(expected)
                                .all(|(&actual, expected)| actual.abs_diff(expected) <= 16)
                    })
                })
            });
            SelectObject(memory, previous);
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
            assert_ne!(copied, 0);
            assert!(
                missing.is_none(),
                "session hint pixel {missing:?} missing from desktop"
            );
        }
    }

    fn save(path: &Path, width: u32, height: u32, pixels: &[u8]) {
        let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
    }
    fn fixture(completed: bool) -> Status {
        let mut status = Status::default();
        let mut event:HookEvent=serde_json::from_value(serde_json::json!({"event_id":"one","local_id":"one","generation":"g","name":"UserPromptSubmit","session_id":"root","turn_id":"turn","background_running":false})).unwrap();
        status.apply(&event, false);
        assert_eq!(status.activity, Activity::Working);
        if completed {
            event.name = "Stop".into();
            status.apply(&event, false);
        }
        status
    }
    impl eframe::App for Probe {
        #[cfg(feature = "renderer-glow")]
        fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
            self.renderer.release();
        }
        #[cfg(not(feature = "renderer-glow"))]
        fn on_exit(&mut self) {
            self.renderer.release();
        }
        fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
            if input.viewport_id == floating::hint_viewport_id() {
                self.popup_frames[0] += 1;
            } else if input.viewport_id == floating::group_viewport_id() {
                self.popup_frames[1] += 1;
            }
            for event in &input.events {
                if let egui::Event::Screenshot { image, .. } = event {
                    if input.viewport_id == floating::hint_viewport_id() {
                        assert_presented_hint(own_windows().1, image);
                    }
                    let raw: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    save(
                        &self
                            .output
                            .join(if input.viewport_id == floating::viewport_id() {
                                "capsule-working.png".to_owned()
                            } else if input.viewport_id == floating::hint_viewport_id() {
                                format!("hint-{}.png", self.stage)
                            } else if input.viewport_id == floating::group_viewport_id() {
                                format!("group-{}.png", self.stage)
                            } else {
                                "hook-status.png".to_owned()
                            }),
                        image.width() as u32,
                        image.height() as u32,
                        &raw,
                    );
                    if input.viewport_id == floating::viewport_id() {
                        self.bar_capture = true;
                    } else if input.viewport_id == floating::hint_viewport_id()
                        || input.viewport_id == floating::group_viewport_id()
                    {
                        self.hint_capture = Some(self.stage);
                        self.color_pixels = image
                            .pixels
                            .iter()
                            .filter(|p| {
                                let [r, g, b, _] = p.to_array();
                                r > 100 && r > g.saturating_add(25) && r > b.saturating_add(15)
                            })
                            .count();
                    } else {
                        self.root_capture = true;
                    }
                }
            }
            input
                .events
                .retain(|e| matches!(e, egui::Event::Screenshot { .. }));
            if input.viewport_id == floating::viewport_id() && self.hover_stage != Some(self.stage)
            {
                input.events.push(if self.stage < 3 {
                    egui::Event::PointerMoved(egui::pos2(76.0, 24.0))
                } else if let Some((slot, grouped)) = switch_at(self.stage) {
                    if self.since.elapsed() < Duration::from_millis(150) {
                        return;
                    }
                    self.popup_frame_before_move = self.popup_frames[usize::from(grouped)];
                    if grouped {
                        self.group_paint = Some(measure_group_paint(ctx.clone(), slot));
                    }
                    egui::Event::PointerMoved(egui::pos2(28.0 + 48.0 * slot as f32, 24.0))
                } else {
                    egui::Event::PointerGone
                });
                self.hover_stage = Some(self.stage);
            }
        }
        fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
            if self.began.elapsed() >= Duration::from_secs(40) {
                let (bar, hint, group) = own_windows();
                let windows = [bar, hint, group].map(|h| (!h.is_null()).then(|| rect(h)));
                let status = ctx.input(|i| {
                    [floating::hint_viewport_id(), floating::group_viewport_id()].map(|id| {
                        i.raw
                            .viewports
                            .get(&id)
                            .map(|v| (v.minimized, v.occluded, v.focused))
                    })
                });
                panic!(
                    "native hover probe at {}: pointer {:?}, capture {:?}, requested {}, windows {windows:?}, status {status:?}",
                    self.stage, self.hover_stage, self.hint_capture, self.hint_requested
                );
            }
            self.bar.update(self.snapshot.clone(), ctx);
            self.bar.set_scale(ctx, ctx.zoom_factor());
            self.bar
                .show(ctx, (self.stage < 3).then_some([40.0, 650.0]));
            if self.stage < 3
                || self.hover_stage != Some(self.stage)
                    && self.since.elapsed() >= Duration::from_millis(150)
            {
                ctx.request_repaint_of(floating::viewport_id());
            }
            if let Some(measurement) = &self.group_paint {
                match measurement.try_recv() {
                    Ok(duration) => {
                        let elapsed = duration.expect("expected member row was not painted");
                        assert!(
                            elapsed < Duration::from_millis(500),
                            "member list appeared after {elapsed:?}"
                        );
                        self.painted_after = Some(elapsed);
                        self.group_paint = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return,
                    Err(error) => panic!("native paint measurement stopped: {error}"),
                }
            }
            // The passive observer wakes ROOT once the new members are visible.
            if switch_at(self.stage).is_none_or(|(_, grouped)| !grouped)
                || self.since.elapsed() < Duration::from_millis(150)
                || self.painted_after.is_some()
            {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            if self.since.elapsed() > Duration::from_secs(2) && self.stage < 3 {
                if self.stage == 1 && !(self.root_capture && self.bar_capture) {
                    if !self.capture_requested {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                            egui::UserData::default(),
                        ));
                        ctx.send_viewport_cmd_to(
                            floating::viewport_id(),
                            egui::ViewportCommand::Screenshot(egui::UserData::default()),
                        );
                        self.capture_requested = true;
                    }
                    // Keep zoom/language stable until both native framebuffers arrive.
                    return;
                }
                if self.hint_capture != Some(self.stage) {
                    if !self.hint_requested {
                        ctx.send_viewport_cmd_to(
                            floating::hint_viewport_id(),
                            egui::ViewportCommand::Screenshot(egui::UserData::default()),
                        );
                        self.hint_requested = true;
                    }
                    return;
                }
                assert!(self.color_pixels > 8, "native hint contains colored hearts");
                let (bar, tip, _) = own_windows();
                assert!(
                    !bar.is_null() && !tip.is_null(),
                    "owned native hint is visible"
                );
                let br = rect(bar);
                let tr = rect(tip);
                let styles = unsafe { GetWindowLongPtrW(tip, GWL_EXSTYLE) } as u32;
                assert_eq!(unsafe { GetWindow(tip, GW_OWNER) }, bar);
                assert_ne!(styles & WS_EX_NOACTIVATE, 0);
                assert_ne!(styles & WS_EX_TRANSPARENT, 0);
                assert_ne!(unsafe { GetForegroundWindow() }, tip);
                assert!(tr[2] - tr[0] > br[2] - br[0]);
                assert!(
                    tr[1] >= br[3] || tr[3] <= br[1],
                    "hint extends outside capsule, without covering avatars"
                );
                let expected = format!(
                    "{} · ZCode · {}",
                    self.snapshot.items[1].name,
                    ai_terminal::i18n::activity(
                        self.snapshot.locale,
                        self.snapshot.items[1].activity
                    )
                );

                self.checks.push(serde_json::json!({"bar":br,"hint":tr,"text":expected,"colored_pixels":self.color_pixels,"scale":ctx.zoom_factor(),"no_activate":true,"mouse_passthrough":true}));
                self.stage += 1;
                self.hint_requested = false;
                self.since = Instant::now();
                if self.stage < 3 {
                    ctx.set_zoom_factor([1.0, 1.42, 2.0][self.stage]);
                    self.snapshot.locale = if self.stage == 2 {
                        Locale::En
                    } else {
                        Locale::ZhCn
                    };
                    ai_terminal::i18n::apply(
                        ctx,
                        if self.stage == 2 {
                            Language::En
                        } else {
                            Language::ZhCn
                        },
                    );
                    self.snapshot.items[1].activity = fixture(false).activity;
                    self.snapshot.items[1].name = if self.stage == 2 {
                        "Code review ❤️ 💕 🧑‍💻 — a longer session title for native wrapping".into()
                    } else {
                        "AI终端❤️ 💕 🧑‍💻".into()
                    };
                } else {
                    self.snapshot.items = [
                        "Review 1", "Review 2", "Design 1", "Design 2", "Build 1", "Build 2",
                    ]
                    .into_iter()
                    .zip(SessionAvatar::COMPANIONS)
                    .map(|(name, avatar)| (name, Agent::Shell, avatar))
                    .chain([
                        ("Command", Agent::Cmd, SessionAvatar::Agent),
                        ("Console", Agent::Shell, SessionAvatar::Agent),
                    ])
                    .map(|(name, agent, avatar)| Item {
                        id: name.into(),
                        name: name.into(),
                        agent,
                        activity: Activity::Idle,
                        unread: false,
                        question_unread: false,
                        avatar,
                        color: match name {
                            "Design 2" => Some(SessionColor::Green),
                            "Build 2" => Some(SessionColor::Red),
                            _ => None,
                        },
                    })
                    .collect();
                    self.snapshot.groups = ["Design", "Build"]
                        .into_iter()
                        .map(|name| SessionGroup {
                            id: name.into(),
                            name: name.into(),
                            members: vec![format!("{name} 1"), format!("{name} 2")],
                        })
                        .collect();
                }
            } else if let Some((slot, grouped)) = switch_at(self.stage) {
                let (bar, hint, group) = own_windows();
                let popup = if grouped { group } else { hint };
                if self.hover_stage != Some(self.stage) || bar.is_null() || popup.is_null() {
                    return;
                }
                let br = rect(bar);
                let pr = rect(popup);
                let scale = (br[3] - br[1]) as f32 / 48.0;
                let expected_x = br[0] + ((28.0 + 48.0 * slot as f32) * scale).round() as i32;
                // Inspect the real window before requesting a screenshot, which itself wakes it.
                if ((pr[0] + pr[2]) / 2 - expected_x).abs() > 2 {
                    return;
                }
                let inactive = if grouped { hint } else { group };
                assert!(inactive.is_null(), "only the current popup is visible");
                assert_ne!(
                    unsafe { GetForegroundWindow() },
                    popup,
                    "hover does not take focus"
                );
                let id = if grouped {
                    floating::group_viewport_id()
                } else {
                    floating::hint_viewport_id()
                };
                if self
                    .last_switch_window
                    .is_some_and(|(was_group, _)| was_group == grouped)
                    && self.popup_frames[usize::from(grouped)] <= self.popup_frame_before_move
                {
                    return;
                }
                if self.hint_capture != Some(self.stage) {
                    if self.hint_requested {
                        // Deliver the requested readback in the idle popup's next input batch.
                        unsafe {
                            PostMessageW(popup, WM_PAINT, 0, 0);
                        }
                    } else {
                        ctx.send_viewport_cmd_to(
                            id,
                            egui::ViewportCommand::Screenshot(egui::UserData::default()),
                        );
                        self.hint_requested = true;
                    }
                    return;
                }
                if let Some((was_group, previous)) = self.last_switch_window
                    && was_group == grouped
                {
                    assert_eq!(
                        popup as usize, previous,
                        "switching like popups reuses the native window"
                    );
                }
                self.last_switch_window = Some((grouped, popup as usize));
                self.checks.push(serde_json::json!({"slot":slot,"group":grouped,"popup":pr,"anchor_x":expected_x,"paint_ms":self.painted_after.take().map(|d| d.as_millis())}));
                self.stage += 1;
                self.hint_requested = false;
                self.since = Instant::now();
            } else if self.stage == 3 + SWITCHES.len()
                && self.since.elapsed() > Duration::from_secs(1)
            {
                let (_, tip, group) = own_windows();
                assert!(
                    tip.is_null() && group.is_null(),
                    "popup disappears on pointer leave"
                );
                assert!(self.root_capture);
                assert!(self.bar_capture);
                std::fs::write(self.output.join("result.json"),serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"checks":self.checks,"hide_on_leave":true,"model_requests":false,"synthetic_events":true})).unwrap()).unwrap();
                self.stage += 1;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.heading("ZCode — local fixture");
                let status = fixture(false);
                assert_eq!(status.activity, Activity::Working);
                ai_terminal::connection_ui::show(ui, Agent::ZCode, &status);
                let (avatar, _) =
                    ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                self.icons.paint(ui.painter(), avatar, Agent::ZCode);
                ai_terminal::sidebar::paint_status(
                    ui,
                    avatar,
                    status.activity,
                    status.unread,
                    egui::Color32::from_gray(16),
                );
            });
        }
    }
    pub fn run() -> eframe::Result {
        ai_terminal::launch::prepare_gui_environment();
        eprintln!("environment ready");
        let output = PathBuf::from(std::env::args().nth(1).expect("fresh output directory"));
        std::fs::create_dir_all(&output).unwrap();
        let verify = output.clone();
        eframe::run_native(
            "ai-terminal hint acceptance",
            eframe::NativeOptions {
                renderer: eframe::Renderer::Glow,
                viewport: egui::ViewportBuilder::default()
                    .with_icon(appearance::window_icon())
                    .with_active(false)
                    .with_always_on_top()
                    .with_inner_size([840.0, 300.0]),
                ..Default::default()
            },
            Box::new(move |cc| {
                eprintln!("creation ready");
                appearance::setup(&cc.egui_ctx);
                ai_terminal::i18n::apply(&cc.egui_ctx, Language::ZhCn);
                ai_terminal::window_frame::apply_dark(cc);
                Ok(Box::new(Probe {
                    renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                    bar: FloatingBar::new(Icons::new(&cc.egui_ctx)),
                    icons: Icons::new(&cc.egui_ctx),
                    snapshot: Snapshot {
                        groups: Vec::new(),
                        items: vec![
                            Item {
                                avatar: Default::default(),
                                id: "kimi".into(),
                                name: "Kimi".into(),
                                agent: Agent::Kimi,
                                color: None,
                                activity: Activity::Idle,
                                unread: false,
                                question_unread: false,
                            },
                            Item {
                                avatar: Default::default(),
                                id: "zcode".into(),
                                name: "AI终端❤️ 💕 🧑‍💻".into(),
                                agent: Agent::ZCode,
                                color: None,
                                activity: fixture(true).activity,
                                unread: true,
                                question_unread: false,
                            },
                        ],
                        active: Some("zcode".into()),
                        locale: Locale::ZhCn,
                    },
                    output,
                    began: Instant::now(),
                    since: Instant::now(),
                    stage: 0,
                    checks: vec![],
                    root_capture: false,
                    bar_capture: false,
                    capture_requested: false,
                    hover_stage: None,
                    hint_capture: None,
                    hint_requested: false,
                    color_pixels: 0,
                    last_switch_window: None,
                    popup_frames: [0; 2],
                    popup_frame_before_move: 0,
                    group_paint: None,
                    painted_after: None,
                }))
            }),
        )?;
        let result: serde_json::Value = serde_json::from_slice(
            &std::fs::read(verify.join("result.json")).expect("probe result"),
        )
        .unwrap();
        assert_eq!(result["ok"], true);
        let capture = |name: &str| std::fs::read(verify.join(name)).expect("native popup capture");
        let first = capture("hint-3.png");
        assert!(
            first != capture("hint-4.png"),
            "the second session must show different text"
        );
        assert!(
            capture("group-5.png") != capture("group-6.png"),
            "the group member lists must differ"
        );
        assert!(
            first == capture("hint-8.png"),
            "returning to the first session must restore its hint"
        );
        assert_ne!(
            capture("hint-9.png"),
            capture("hint-10.png"),
            "the static CMD and PowerShell icons must show their own details"
        );
        assert_eq!(
            capture("hint-10.png"),
            capture("hint-12.png"),
            "moving from a group back to PowerShell must restore its text"
        );
        Ok(())
    }
}
