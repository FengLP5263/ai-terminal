//! Native preview strip capture with synthetic images and an owned ConPTY. No clipboard or Agent.
use ai_terminal::{
    appearance,
    model::{Agent, UiSettings},
    pasted_images::{Previews, ROW_HEIGHT},
};
use egui_term::{BackendCommand, BackendSettings, ImagePasteSource, TerminalBackend, TerminalView};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

struct Probe {
    renderer: egui_term::TextRendererSession,
    terminal: TerminalBackend,
    agent: Agent,
    output: PathBuf,
    paths: Vec<String>,
    capture_started: bool,
    previews: Previews,
    preferences: UiSettings,
    stage: usize,
    frames: usize,
    pending: bool,
    started: Instant,
    point: Option<egui::Pos2>,
    records: Vec<String>,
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
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        assert!(
            self.started.elapsed() < Duration::from_secs(45),
            "preview probe timed out at stage {} (captured={}, visible={}, count={})",
            self.stage,
            self.capture_started,
            self.previews.has_visible(),
            self.previews.len()
        );
        ctx.request_repaint_after(Duration::from_millis(80));
    }
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input
            .events
            .retain(|e| matches!(e, egui::Event::Screenshot { .. }));
        for event in &input.events {
            if let egui::Event::Screenshot { image, .. } = event {
                let name = [
                    "disabled.png",
                    "previews.png",
                    "expanded.png",
                    "settings.png",
                ][self.stage];
                let mut encoder = png::Encoder::new(
                    std::fs::File::create(self.output.join(name)).unwrap(),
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
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>(),
                    )
                    .unwrap();
                self.records.push(name.into());
                self.stage += 1;
                self.frames = 0;
                self.pending = false;
            }
        }
        // Input is injected into this probe's egui event queue only, never the OS or another process.
        if self.stage == 2
            && let Some(pos) = self.point
            && (self.frames == 2 || self.frames == 3)
        {
            input.focused = true;
            input.events.push(egui::Event::PointerMoved(pos));
            input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: self.frames == 2,
                modifiers: egui::Modifiers::NONE,
            });
        }
        if self.stage == 3 && self.frames == 0 {
            input.focused = true;
            input.events.push(egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if self.stage == 4 {
            std::fs::write(self.output.join("result.json"), serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"synthetic_images":true,"composer":self.agent.label(),"copied_file_fixtures":true,"preview_count":self.paths.len(),"clipboard_access":false,"escape_closed_preview":true,"model_request":false,"pty_pid":self.terminal.pty_id(),"screenshots":self.records})).unwrap()).unwrap();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.preferences.pasted_image_preview = self.stage != 0;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::BLACK)
                    .inner_margin(12),
            )
            .show(ui, |ui| {
                ui.label("Synthetic terminal fixture · no Agent or model");
                let mut size = ui.available_size();
                if self.preferences.pasted_image_preview {
                    size.y -= ROW_HEIGHT;
                }
                let view = TerminalView::new(ui, &mut self.terminal)
                    .set_font(appearance::current_terminal_font(ui.ctx(), 14.0))
                    .set_size(size);
                ui.add(view);
                if self.preferences.pasted_image_preview {
                    if !self.capture_started
                        && self.previews.observe_paste(
                            ui.ctx(),
                            self.agent,
                            self.terminal.last_content(),
                            ImagePasteSource::Files(&self.paths),
                        )
                    {
                        self.capture_started = true;
                        // The owned synthetic PowerShell fixture interprets this
                        // as a draw command, not a real Agent submission.
                        self.terminal
                            .process_command(BackendCommand::Write(vec![b'\r']));
                    }
                    self.previews
                        .reconcile(ui.ctx(), self.agent, self.terminal.last_content());
                    let top = ui.cursor().min;
                    if self.stage == 1 {
                        self.point = Some(top + egui::vec2(35.0, 35.0));
                    }
                    self.previews.show(ui);
                    if self.previews.expanded() {
                        self.previews.show_expanded(ui.ctx());
                    }
                }
            });
        if self.stage == 3 {
            assert!(
                !self.previews.expanded(),
                "Escape did not close the enlarged preview"
            );
            ai_terminal::settings::show(ui.ctx(), &mut true, &mut self.preferences);
        }
        self.frames += 1;
        if self.frames >= 9
            && !self.pending
            && self.terminal.plain_text().contains("PREVIEW_FIXTURE_READY")
            && (self.stage == 0
                || (self.previews.has_visible() && self.previews.len() == self.paths.len()))
        {
            if self.stage == 2 {
                assert!(self.previews.expanded(), "thumbnail did not open");
            }
            self.pending = true;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}
fn main() -> eframe::Result {
    ai_terminal::launch::prepare_gui_environment();
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("unique output directory required"),
    );
    let mode = std::env::args().nth(2);
    let yolo = mode.as_deref() == Some("qodercn-yolo");
    let count = match mode.as_deref() {
        Some("many") => 96u8,
        Some("qodercn-yolo" | "detail") => 3u8,
        _ => 14u8,
    };
    let image_size = match mode.as_deref() {
        Some("portrait") => [200, 360],
        Some("detail") => [1920, 1080],
        _ => [360, 200],
    };
    assert!(!output.exists());
    std::fs::create_dir_all(&output).unwrap();
    let [width, height] = image_size;
    let paths: Vec<_> = (0..count)
        .map(|n| {
            let pixels = image::RgbImage::from_fn(width as u32, height as u32, |x, y| {
                let rgb = if n == 0 && mode.as_deref() == Some("detail") {
                    match (x / 160 + y / 120) % 2 {
                        0 => [50 + 30 * (x % 8 < 2) as u8, 170, 226],
                        _ => [24, 66 + 30 * (y % 8 < 2) as u8, 118],
                    }
                } else if n == 0 {
                    if (x / 60 + y / 40) % 2 == 0 {
                        [60, 175, 224]
                    } else {
                        [26, 62, 107]
                    }
                } else {
                    [
                        (x * 255 / width as u32) as u8,
                        (y * 255 / height as u32) as u8,
                        18u8.wrapping_mul(n),
                    ]
                };
                image::Rgb(rgb)
            });
            let path = output.join(format!("sample image {n}.png"));
            pixels.save(&path).unwrap();
            path.canonicalize().unwrap().display().to_string()
        })
        .collect();
    eframe::run_native(
        "AI Terminal image preview verification",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_icon(appearance::window_icon())
                .with_active(false)
                .with_inner_size([1000.0, 680.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            ai_terminal::i18n::apply(&cc.egui_ctx, ai_terminal::i18n::Language::ZhCn);
            let (tx, _) = mpsc::channel();
            let terminal = TerminalBackend::new(995, cc.egui_ctx.clone(), tx, BackendSettings {
            shell: "powershell.exe".into(),
            args: vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $e=[char]27; $bg=$e+'[48;2;48;48;48m'; $reset=$e+'[0m'; $count=__COUNT__; $yolo=__YOLO__;
function draw([bool]$filled) {
    [Console]::Write($e+'[2J'+$e+'[HPREVIEW_FIXTURE_READY');
    if($yolo){
        $rule=([string][char]0x2500)*96;
        $labels=if($filled){-join (0..($count-1) | ForEach-Object {'[Image #'+$_+'] '})}else{''};
        [Console]::Write($e+'[3;1H'+$rule+$e+'[4;1HYOLO  Shift+Tab to cycle mode'+$e+'[5;1H'+$rule+$e+'[6;1H * '+$e+'[35m'+$labels+$reset+$e+'[7;1H'+$rule+$e+'[8;1HModel context ctx 0%'+$e+'[?25l'+$e+'[6;4H');
        return;
    }
    [Console]::Write($e+'[3;1H'+$bg+(' '*90)+$reset);
    $row=4;$caret=3;
    if($filled){
        for($n=1;$n -le $count;$n+=7){
            $end=[Math]::Min($count,$n+6);
            $labels=-join($n..$end | ForEach-Object {'[Image #'+$_+']'});
            $prefix=if($n -eq 1){[string][char]0x203a+' '}else{''};
            $caret=1+$prefix.Length+$labels.Length;
            [Console]::Write($e+'['+$row+';1H'+$bg+$prefix+$e+'[36m'+$labels+$e+'[39m'+(' '*(90-$prefix.Length-$labels.Length))+$reset);
            $row++;
        }
    }else{
        [Console]::Write($e+'[4;1H'+$bg+[char]0x203a+' '+(' '*88)+$reset);$row++;
    }
    [Console]::Write($e+'['+$row+';1H'+$bg+(' '*90)+$reset+$e+'['+($row+1)+';1HGPT-Sample context'+$e+'['+($row-1)+';'+$caret+'H');
}; draw $false; [void][Console]::ReadLine(); draw $true; [void][Console]::ReadLine()"#.replace("__COUNT__", &count.to_string()).replace("__YOLO__", if yolo { "$true" } else { "$false" })],
            ..Default::default()
        }).unwrap();
            Ok(Box::new(Probe {
                renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                terminal,
                agent: if yolo { Agent::QoderCn } else { Agent::Codex },
                output,
                paths,
                capture_started: false,
                previews: Default::default(),
                preferences: Default::default(),
                stage: 0,
                frames: 0,
                pending: false,
                started: Instant::now(),
                point: None,
                records: vec![],
            }))
        }),
    )
}
