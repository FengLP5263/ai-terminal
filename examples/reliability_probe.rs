//! Isolated real-ConPTY soak and native navigation/diagnostic screenshots.
//! No user profile, model request, clipboard read, or system input injection.
#[path = "../src/platform.rs"]
mod platform;
#[path = "../src/shutdown.rs"]
mod shutdown;
#[path = "../src/window_geometry.rs"]
mod window_geometry;

mod app {
    include!("../src/app.rs");

    use std::io::Write as _;

    pub struct Probe {
        inner: App,
        output: PathBuf,
        pids: Vec<u32>,
        watches: Vec<crate::platform::ProcessWatch>,
        end: Duration,
        begin: Instant,
        next_work: Instant,
        next_sample: Instant,
        next_switch: Instant,
        stage: u8,
        stage_at: Instant,
        pending_screenshot: Option<&'static str>,
        switch_started: Option<Instant>,
        switch_samples: Vec<u64>,
        search_baseline: Option<egui::Rect>,
        search_displacement: f32,
        switches: usize,
        batches: usize,
        complete: bool,
        minimized: bool,
    }

    impl Probe {
        pub fn new(
            cc: &eframe::CreationContext<'_>,
            output: PathBuf,
            seconds: u64,
            count: usize,
        ) -> Self {
            let data = output.join("data");
            std::fs::create_dir_all(&data).unwrap();
            // Skip shortcuts, auto-launch and Git inspection, not production terminal UI.
            let mut inner = App::new(cc, data.clone(), false, true);
            inner.idle_benchmark = false;
            inner.startup_pending = false;
            inner.preferences.floating_enabled = false;
            inner.preferences.language = ai_terminal::i18n::Language::ZhCn;
            i18n::apply(&cc.egui_ctx, inner.preferences.language);
            let mut pids = Vec::new();
            let mut watches = Vec::new();
            for i in 0..count {
                let mut session = Session::new(SessionSpec {
                    id: format!("fixture-{i:02}"),
                    name: if i == 1 {
                        "媒体检查 ❤️".into()
                    } else {
                        format!("样例会话 {i:02}")
                    },
                    directory: PathBuf::from("sample-project"),
                    agent: Agent::Cmd,
                    agent_session_id: None,
                    color: None,
                });
                let mut backend = TerminalBackend::new(
                    10000 + i as u64,
                    cc.egui_ctx.clone(),
                    inner.pty_sender.clone(),
                    egui_term::BackendSettings {
                        shell: "cmd.exe".into(),
                        args: vec!["/D".into(), "/Q".into()],
                        working_directory: Some(data.clone()),
                        env: [("PROMPT".into(), "FIXTURE$G".into())].into(),
                    },
                )
                .unwrap();
                let pid = backend.pty_id();
                session.job = Some(crate::platform::ProcessJob::attach(pid).unwrap());
                pids.push(pid);
                watches.push(crate::platform::ProcessWatch::open(pid).unwrap());
                backend.process_command(BackendCommand::Write(
                    format!("echo FIXTURE_SESSION_{i:02}\r").into_bytes(),
                ));
                session.terminal_id = 10000 + i as u64;
                session.backend = Some(backend);
                session.status.activity = if i % 3 == 0 {
                    Activity::Working
                } else if i % 3 == 1 {
                    Activity::Waiting
                } else {
                    Activity::Completed
                };
                session.status.unread = i % 3 == 2;
                inner.sessions.push(session);
            }
            inner.groups.push(model::SessionGroup {
                id: "fixture-group".into(),
                name: "文件与媒体".into(),
                members: vec!["fixture-01".into(), "fixture-02".into()],
            });
            inner.activate("fixture-00".into(), &cc.egui_ctx);
            let now = Instant::now();
            Self {
                inner,
                output,
                pids,
                watches,
                end: Duration::from_secs(seconds),
                begin: now,
                next_work: now,
                next_sample: now,
                next_switch: now,
                stage: 0,
                stage_at: now,
                pending_screenshot: None,
                switch_started: None,
                switch_samples: Vec::new(),
                search_baseline: None,
                search_displacement: 0.0,
                switches: 0,
                batches: 0,
                complete: false,
                minimized: false,
            }
        }

        fn screenshot(&mut self, ctx: &egui::Context, name: &'static str) {
            self.pending_screenshot = Some(name);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }

        fn sample(&self) {
            let record = serde_json::json!({
                "elapsed_ms": self.begin.elapsed().as_millis(), "manager": diagnostics::process_sample(),
                "frames": self.inner.frames, "switches": self.switches, "output_batches": self.batches,
                "minimized": self.minimized, "terminals": self.pids.len()
            });
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.output.join("samples.jsonl"))
                .unwrap();
            writeln!(file, "{record}").unwrap();
        }
    }

    impl eframe::App for Probe {
        #[cfg(feature = "renderer-glow")]
        fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
            self.inner.on_exit(gl);
        }
        #[cfg(not(feature = "renderer-glow"))]
        fn on_exit(&mut self) {
            self.inner.on_exit();
        }

        fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
            // These events are private to this eframe instance.
            if self.stage <= 1 || self.stage == 3 {
                input.focused = true;
                input
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .focused = Some(true);
            }
            if self.stage == 0 && self.stage_at.elapsed() > Duration::from_millis(900) {
                input.events.push(egui::Event::Key {
                    key: egui::Key::K,
                    physical_key: Some(egui::Key::K),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                });
                self.stage = 1;
                self.stage_at = Instant::now();
            } else if self.stage == 1 && self.stage_at.elapsed() > Duration::from_millis(400) {
                assert!(
                    self.inner.search.open,
                    "the global search shortcut did not open the dialog"
                );
                input.events.push(egui::Event::Text("媒体".into()));
                self.stage = 2;
                self.stage_at = Instant::now();
            } else if self.stage == 3 {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: Some(egui::Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
                self.stage = 4;
                self.stage_at = Instant::now();
            }
            self.inner.raw_input_hook(ctx, input);
        }

        fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
            self.inner.logic(ctx, frame);
            if ctx.viewport_id() != egui::ViewportId::ROOT || self.complete {
                return;
            }
            let now = Instant::now();
            let elapsed = self.begin.elapsed();
            assert!(
                self.stage >= 7 || elapsed < Duration::from_secs(18),
                "native UI fixture timed out"
            );
            if self.stage >= 7 && self.inner.closing.is_none() {
                // First minute: warm-up, then alternate work and quiet periods.
                // Minimized phases verify background draining with no forced drawing.
                let phase = elapsed.as_secs() % 60;
                let minimized = phase >= 45;
                if self.minimized != minimized {
                    self.minimized = minimized;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(minimized));
                }
                if now >= self.next_work && (phase < 30 || minimized) {
                    self.next_work = now + Duration::from_secs(4);
                    for (i, session) in self.inner.sessions.iter_mut().enumerate() {
                        if let Some(backend) = &mut session.backend {
                            backend.process_command(BackendCommand::Write(
                                format!(
                                    "for /L %i in (1,1,180) do @echo BATCH_{} FIXTURE_{i:02} %i\r",
                                    self.batches
                                )
                                .into_bytes(),
                            ));
                        }
                    }
                    self.batches += 1;
                }
                if now >= self.next_switch && phase < 30 && !self.minimized {
                    self.next_switch = now + Duration::from_secs(2);
                    self.switch_started = Some(now);
                    let index = (self.switches + 1) % self.pids.len();
                    self.inner.activate(format!("fixture-{index:02}"), ctx);
                    self.switches += 1;
                }
            }
            if now >= self.next_sample {
                self.sample();
                self.next_sample = now + Duration::from_secs(5);
            }
            if elapsed >= self.end
                && self.stage >= 7
                && self.inner.closing.is_none()
                && !self.inner.shutdown_saved
            {
                // Verify there was no PTY replacement during switching; read only
                // bounded local sample output (no live Agent).
                assert!(
                    self.inner
                        .sessions
                        .iter()
                        .zip(&self.pids)
                        .all(|(s, pid)| s.backend.as_ref().is_some_and(|b| b.pty_id() == *pid))
                );
                assert!(self.watches.iter().all(|w| !w.exited()));
                for (i, session) in self.inner.sessions.iter_mut().enumerate() {
                    let text = session.backend.as_mut().unwrap().plain_text();
                    assert!(
                        text.contains(&format!("FIXTURE_{i:02}")),
                        "owned output was not drained"
                    );
                }
                self.inner.begin_shutdown(ctx);
            }
            if self.inner.shutdown_saved {
                let deadline = Instant::now() + Duration::from_secs(3);
                while self.watches.iter().any(|w| !w.exited()) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                self.complete = true;
                let mut latency = self.switch_samples.clone();
                latency.sort_unstable();
                let p95 = latency
                    .get(latency.len().saturating_sub(1) * 95 / 100)
                    .copied();
                std::fs::write(self.output.join("result.json"), serde_json::to_vec_pretty(&serde_json::json!({
                    "ok": self.watches.iter().all(|w| w.exited()),
                    "synthetic_only": true, "seconds": elapsed.as_secs(), "sessions": self.pids.len(),
                    "switches": self.switches, "output_batches": self.batches,
                    "switch_to_draw_p95_us": p95, "switch_draw_samples": latency.len(),
                    "search_field_max_displacement_points": self.search_displacement,
                    "diagnostics_copy_feedback_simulated": true,
                    "screenshots": ["search.png", "diagnostics.png"]
                })).unwrap()).unwrap();
            } else {
                ctx.request_repaint_after(Duration::from_millis(if self.stage < 7 {
                    100
                } else {
                    1000
                }));
            }
        }

        fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            if ctx.viewport_id() != egui::ViewportId::ROOT {
                return;
            }
            self.inner.ui(ui, frame);
            if self.inner.search.open
                && let Some(response) = ctx.read_response(egui::Id::new("quick-session-query"))
            {
                if self.stage == 1 {
                    self.search_baseline = Some(response.rect);
                } else if self.stage == 2 || self.stage == 3 {
                    let baseline = self
                        .search_baseline
                        .expect("empty-query search field was drawn");
                    let movement = (response.rect.min - baseline.min).length();
                    self.search_displacement = self.search_displacement.max(movement);
                    assert!(
                        movement <= 1.0 / ctx.pixels_per_point() + 0.02,
                        "typing moved the search field: {baseline:?} -> {:?}",
                        response.rect
                    );
                }
            }
            if let Some(started) = self.switch_started.take()
                && self.switch_samples.len() < 20_000
            {
                self.switch_samples
                    .push(started.elapsed().as_micros() as u64);
            }
            if let Some(image) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) && let Some(name) = self.pending_screenshot.take()
            {
                let file = std::fs::File::create(self.output.join(name)).unwrap();
                let mut encoder = png::Encoder::new(
                    std::io::BufWriter::new(file),
                    image.width() as u32,
                    image.height() as u32,
                );
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_color(png::ColorType::Rgba);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(
                        &image
                            .pixels
                            .iter()
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>(),
                    )
                    .unwrap();
                self.stage += 1;
                self.stage_at = Instant::now();
            }
            if self.stage_at.elapsed() < Duration::from_millis(900)
                || self.pending_screenshot.is_some()
            {
                return;
            }
            match self.stage {
                2 => {
                    self.screenshot(&ctx, "search.png");
                }
                4 => {
                    assert_eq!(
                        self.inner.active.as_deref(),
                        Some("fixture-01"),
                        "search Enter did not switch to the matching live terminal"
                    );
                    assert!(!self.inner.search.open);
                    self.inner.diagnostics.open = true;
                    // Native screenshot of the success UI, with a synthetic
                    // successful write. Never overwrite the user's clipboard.
                    self.inner.diagnostics.copy_feedback = Some(diagnostics::copy_report(
                        &serde_json::json!({"schema":1}),
                        |_| true,
                        Instant::now(),
                    ));
                    self.stage = 5;
                    self.stage_at = Instant::now();
                }
                5 if self.stage_at.elapsed() > Duration::from_secs(2) => {
                    self.screenshot(&ctx, "diagnostics.png");
                }
                6 => {
                    self.inner.diagnostics.open = false;
                    self.inner.terminal_focus_pending = true;
                    self.stage = 7;
                }
                _ => {}
            }
        }
    }
}

fn main() -> eframe::Result {
    ai_terminal::launch::prepare_gui_environment();
    let mut args = std::env::args().skip(1);
    let output = std::path::PathBuf::from(
        args.next()
            .expect("reliability_probe <new-output-dir> [seconds=90] [sessions=12]"),
    );
    let seconds: u64 = args.next().map(|a| a.parse().unwrap()).unwrap_or(90);
    let sessions: usize = args.next().map(|a| a.parse().unwrap()).unwrap_or(12);
    assert!((20..=86400).contains(&seconds) && (4..=20).contains(&sessions));
    std::fs::create_dir(&output).expect("output must be a fresh directory");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 760.0])
            .with_icon(ai_terminal::appearance::window_icon())
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "AI Terminal / local reliability fixture",
        options,
        Box::new(move |cc| Ok(Box::new(app::Probe::new(cc, output, seconds, sessions)))),
    )
}
