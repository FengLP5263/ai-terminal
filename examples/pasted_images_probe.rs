//! Native preview strip capture with synthetic images and an owned ConPTY. No clipboard or Agent.
use ai_terminal::{
    appearance,
    model::UiSettings,
    pasted_images::{Previews, ROW_HEIGHT},
};
use egui_term::{BackendSettings, TerminalBackend, TerminalView};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

struct Probe {
    renderer: egui_term::TextRendererSession,
    terminal: TerminalBackend,
    output: PathBuf,
    image_size: [usize; 2],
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
            "preview probe timed out"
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
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if self.stage == 4 {
            std::fs::write(self.output.join("result.json"), serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"synthetic_images":true,"clipboard_access":false,"model_request":false,"pty_pid":self.terminal.pty_id(),"screenshots":self.records})).unwrap()).unwrap();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.preferences.pasted_image_preview = self.stage != 0;
        if self.stage == 1 && self.previews.is_empty() {
            let [width, height] = self.image_size;
            for n in 0..14 {
                let pixels = (0..width * height)
                    .map(|i| {
                        let x = i % width;
                        let y = i / width;
                        if n == 0 {
                            if (x / 60 + y / 40) % 2 == 0 {
                                egui::Color32::from_rgb(60, 175, 224)
                            } else {
                                egui::Color32::from_rgb(26, 62, 107)
                            }
                        } else {
                            egui::Color32::from_rgb(
                                (x * 255 / width) as u8,
                                (y * 255 / height) as u8,
                                18 * n as u8,
                            )
                        }
                    })
                    .collect();
                self.previews
                    .push(ui.ctx(), egui::ColorImage::new(self.image_size, pixels));
            }
        }
        if self.stage == 1 {
            assert_eq!(self.previews.len(), 14);
        }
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
                    let top = ui.cursor().min;
                    if self.stage == 1 {
                        self.point = Some(top + egui::vec2(35.0, 35.0));
                    }
                    self.previews.show(ui);
                    if self.stage == 2 {
                        self.previews.show_expanded(ui.ctx());
                    }
                }
            });
        if self.stage == 3 {
            ai_terminal::settings::show(ui.ctx(), &mut true, &mut self.preferences);
        }
        self.frames += 1;
        if self.frames >= 9
            && !self.pending
            && self.terminal.plain_text().contains("PREVIEW_FIXTURE_READY")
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
    let image_size = if std::env::args().nth(2).as_deref() == Some("portrait") {
        [200, 360]
    } else {
        [360, 200]
    };
    assert!(!output.exists());
    std::fs::create_dir_all(&output).unwrap();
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
            args: vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), "[Console]::WriteLine('PREVIEW_FIXTURE_READY'); [Console]::WriteLine((-join (1..14 | ForEach-Object { '[Image #' + $_ + ']' }))); [Console]::ReadLine()".into()],
            ..Default::default()
        }).unwrap();
            Ok(Box::new(Probe {
                renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                terminal,
                output,
                image_size,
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
