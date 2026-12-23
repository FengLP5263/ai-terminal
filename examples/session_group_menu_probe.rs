//! Production context menus, with owned fixtures and bounded synthetic input.
use ai_terminal::{
    appearance,
    i18n::{self, Language},
    model::{Agent, SessionAvatar, SessionGroup},
    sidebar::{self, Entry, Icons},
    status::Activity,
};
use egui::{Event, Pos2, Rect};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn text(ctx: &egui::Context, wanted: &str) -> Option<(Rect, usize)> {
    fn find(shape: &egui::Shape, wanted: &str) -> Option<(Rect, usize)> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == wanted => Some((
                Rect::from_min_size(t.pos, t.galley.size()),
                t.galley.rows.len(),
            )),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, wanted)),
            _ => None,
        }
    }
    let layers: Vec<_> = ctx.memory(|m| m.layer_ids().collect());
    ctx.graphics(|g| {
        layers
            .iter()
            .filter_map(|id| g.get(*id))
            .flat_map(|list| list.all_entries())
            .find_map(|s| find(&s.shape, wanted))
    })
}
struct Probe {
    renderer: egui_term::TextRendererSession,
    icons: Icons,
    output: PathBuf,
    began: Instant,
    since: Instant,
    case: usize,
    phase: usize,
    input_phase: Option<(usize, usize)>,
    target: Option<Pos2>,
    pending: bool,
    done: bool,
    checks: Vec<serde_json::Value>,
    avatars: bool,
    last_case: usize,
}
impl Probe {
    fn scale(&self) -> f32 {
        [1.0, 1.33, 2.0][self.case / 2]
    }
    fn english(&self) -> bool {
        self.case % 2 == 1
    }
    fn custom_tile(&self, ctx: &egui::Context) -> Pos2 {
        let (heading, _) = text(
            ctx,
            if self.english() {
                "Custom avatars"
            } else {
                "自定义头像"
            },
        )
        .expect("custom group heading");
        let (upload, _) = text(
            ctx,
            if self.english() {
                "Upload custom avatar…"
            } else {
                "上传自定义头像…"
            },
        )
        .expect("import action");
        egui::pos2(
            heading.left() + 27.0,
            (heading.bottom() + upload.top()) / 2.0,
        )
    }
    fn advance(&mut self) {
        self.phase += 1;
        self.since = Instant::now();
    }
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
        for event in &input.events {
            if let Event::Screenshot { image, .. } = event {
                let name = format!(
                    "{}-{}-{}.png",
                    if self.avatars { "avatars" } else { "menu" },
                    (self.scale() * 100.0).round() as u32,
                    if self.english() { "en" } else { "zh" }
                );
                write_capture(&self.output.join(name), image);
                self.done = true;
            }
        }
        input.focused = true;
        input
            .events
            .retain(|e| matches!(e, Event::Screenshot { .. }));
        if self.input_phase == Some((self.case, self.phase)) {
            return;
        }
        self.input_phase = Some((self.case, self.phase));
        let pos = if self.phase < 3 {
            ctx.read_response(egui::Id::new(("session-row", "one")))
                .map(|r| r.rect.center())
        } else {
            self.target
        };
        if let Some(pos) = pos {
            input.events.push(Event::PointerMoved(pos));
            if matches!(self.phase, 1 | 2 | 4 | 5 | 7 | 8 | 10 | 11) {
                input.events.push(Event::PointerButton {
                    pos,
                    button: if self.phase < 3 {
                        egui::PointerButton::Secondary
                    } else {
                        egui::PointerButton::Primary
                    },
                    pressed: matches!(self.phase, 1 | 4 | 7 | 10),
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
    }
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        assert!(
            self.began.elapsed() < Duration::from_secs(40),
            "menu capture timed out at {} / {}",
            self.case,
            self.phase
        );
        ctx.request_repaint_after(Duration::from_millis(60));
        if self.done && (!self.avatars || self.phase == if self.case < 4 { 9 } else { 12 }) {
            if self.case == self.last_case {
                std::fs::write(self.output.join("result.json"),serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"checks":self.checks,"synthetic_events":true,"model_requests":false})).unwrap()).unwrap();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            egui::Popup::close_all(ctx);
            self.case += 1;
            self.phase = 0;
            self.since = Instant::now();
            self.pending = false;
            self.done = false;
            self.target = None;
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.phase == 0 {
            ctx.set_zoom_factor(self.scale());
            i18n::apply(
                &ctx,
                if self.english() {
                    Language::En
                } else {
                    Language::ZhCn
                },
            );
            if self.input_phase != Some((self.case, 0)) {
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(780.0, 460.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(20.0, 20.0)));
        }
        let mut entries = vec![Entry {
            avatar: Default::default(),
            id: "one",
            name: if self.english() {
                "Demo workspace"
            } else {
                "演示工作区"
            },
            directory: std::path::Path::new("demo-project"),
            agent: Agent::Shell,
            color: None,
            activity: Activity::Idle,
            unread: false,
            question_unread: false,
            remote: Vec::new(),
            hint: String::new(),
        }];
        if self.avatars {
            let labels = if self.english() {
                [
                    ("sprout", "Sprout · Files"),
                    ("sunny", "Sunny · Audio"),
                    ("bubble", "Bubble · Video"),
                    ("mochi", "Mochi · Git"),
                    ("star", "Star · Docs"),
                    ("ember", "Ember · Terminal"),
                ]
            } else {
                [
                    ("sprout", "芽芽 · 文件"),
                    ("sunny", "小晴 · 音频"),
                    ("bubble", "泡泡 · 视频"),
                    ("mochi", "团团 · Git"),
                    ("star", "星星 · 文档"),
                    ("ember", "小炭 · 终端"),
                ]
            };
            entries.extend(labels.into_iter().zip(SessionAvatar::COMPANIONS).map(
                |((id, name), avatar)| Entry {
                    id,
                    name,
                    avatar,
                    directory: std::path::Path::new("demo-project"),
                    agent: Agent::Shell,
                    color: None,
                    activity: Activity::Idle,
                    unread: false,
                    question_unread: false,
                    remote: Vec::new(),
                    hint: String::new(),
                },
            ));
        }
        let groups = [
            SessionGroup {
                id: "team".into(),
                name: if self.english() {
                    "Demo team"
                } else {
                    "演示小组"
                }
                .into(),
                members: vec!["one".into()],
            },
            SessionGroup {
                id: "long".into(),
                name: "较长的项目队伍名称 / A longer project team name".into(),
                members: vec!["other".into()],
            },
        ];
        let actions = sidebar::show_with_groups(
            ui,
            &entries,
            Some("one"),
            false,
            238.0,
            &self.icons,
            &groups,
        );
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::BLACK))
            .show(ui, |_| {});
        match self.phase {
            0 if self.since.elapsed() > Duration::from_millis(350) => self.advance(),
            1 | 2 | 4 | 5 if self.input_phase == Some((self.case, self.phase)) => self.advance(),
            3 => {
                let label = match (self.avatars, self.english()) {
                    (true, true) => "Session avatar",
                    (true, false) => "会话头像",
                    (false, true) => "Group",
                    (false, false) => "分组",
                };
                if let Some((rect, _)) = text(&ctx, label) {
                    self.target = Some(rect.center());
                    self.advance();
                }
            }
            6 if self.avatars && self.done => {
                self.target = Some(match self.case {
                    0 | 1 => text(&ctx, if self.english() { "Bubble" } else { "泡泡" })
                        .expect("companion")
                        .0
                        .center(),
                    2 | 3 => self.custom_tile(&ctx),
                    _ => text(&ctx, if self.english() { "Manage" } else { "管理" })
                        .expect("manage")
                        .0
                        .center(),
                });
                self.advance();
            }
            7 | 10 if self.input_phase == Some((self.case, self.phase)) => self.advance(),
            8 if self.input_phase == Some((self.case, self.phase)) => {
                if self.case < 4 {
                    let expected = if self.case < 2 {
                        SessionAvatar::Bubble
                    } else {
                        SessionAvatar::Custom(self.icons.custom_avatar_ids()[0])
                    };
                    assert_eq!(actions.avatar, Some(("one".into(), expected)));
                }
                self.advance();
            }
            9 if self.avatars && self.case >= 4 => {
                let done = if self.english() { "Done" } else { "完成" };
                assert!(text(&ctx, done).is_some(), "management mode stays open");
                self.target = Some(self.custom_tile(&ctx));
                self.advance();
            }
            11 if self.input_phase == Some((self.case, self.phase)) => {
                assert_eq!(
                    actions.delete_avatar,
                    Some(self.icons.custom_avatar_ids()[0])
                );
                self.advance();
            }
            6 if self.since.elapsed() > Duration::from_millis(400) && !self.pending => {
                if self.avatars {
                    for heading in ["内置头像", "Built-in avatars"] {
                        assert!(text(&ctx, heading).is_none(), "redundant avatar heading");
                    }
                    let labels = if self.english() {
                        [
                            "Agent icon",
                            "Custom avatars",
                            "Manage",
                            "Upload custom avatar…",
                            "Sprout",
                            "Sunny",
                            "Bubble",
                            "Mochi",
                            "Star",
                            "Ember",
                        ]
                    } else {
                        [
                            "随 Agent 显示",
                            "自定义头像",
                            "管理",
                            "上传自定义头像…",
                            "芽芽",
                            "小晴",
                            "泡泡",
                            "团团",
                            "星星",
                            "小炭",
                        ]
                    };
                    for label in labels {
                        let (rect, rows) =
                            text(&ctx, label).unwrap_or_else(|| panic!("missing {label}"));
                        assert_eq!(rows, 1);
                        assert!(
                            ctx.content_rect().contains_rect(rect),
                            "clipped avatar choice"
                        );
                    }
                    self.checks.push(serde_json::json!({"scale":self.scale(),"language":if self.english(){"en"}else{"zh"},"companion_count":6}));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                    self.pending = true;
                    return;
                }
                let labels = if self.english() {
                    [
                        "New group…",
                        "Remove from group",
                        "Rename group…",
                        "Ungroup sessions",
                    ]
                } else {
                    ["新建分组…", "移出分组", "重命名分组…", "解散分组"]
                };
                let parent = if self.english() {
                    ["Rename", "Session color", "Close session"]
                } else {
                    ["编辑名称", "会话颜色", "关闭会话"]
                };
                for label in labels.into_iter().chain(parent) {
                    let (rect, rows) =
                        text(&ctx, label).unwrap_or_else(|| panic!("missing {label}"));
                    assert_eq!(rows, 1);
                    assert!(rect.width() <= 200.0);
                }
                self.checks.push(serde_json::json!({"scale":self.scale(),"language":if self.english(){"en"}else{"zh"},"single_line_commands":true}));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.pending = true;
            }
            _ => {}
        }
    }
}
fn write_capture(path: &Path, image: &egui::ColorImage) {
    let mut encoder = png::Encoder::new(
        std::fs::File::create(path).unwrap(),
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
                .flat_map(|pixel| pixel.to_array())
                .collect::<Vec<_>>(),
        )
        .unwrap();
}

const REACTION_CAPTURE_FRAMES: usize = 46;

struct ReactionProbe {
    icons: Icons,
    output: PathBuf,
    frame: usize,
    pending: bool,
    began: Instant,
}

impl eframe::App for ReactionProbe {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if self.pending {
            for event in &input.events {
                if let Event::Screenshot { image, .. } = event {
                    let file = self.output.join(format!("reaction-{:03}.png", self.frame));
                    write_capture(&file, image);
                    self.frame += 1;
                    self.pending = false;
                    break;
                }
            }
        }
        // Advance by one sample only when the previous frame's actual GPU image arrived.
        input.time = Some(0.1 + self.frame as f64 / 24.0);
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        assert!(self.began.elapsed() < Duration::from_secs(35));
        ctx.request_repaint_after(Duration::from_millis(30));
        if self.frame == REACTION_CAPTURE_FRAMES {
            std::fs::write(
                self.output.join("result.json"),
                serde_json::to_vec_pretty(&serde_json::json!({
                    "ok": true,
                    "fps": 24,
                    "frames": REACTION_CAPTURE_FRAMES,
                    "version": env!("CARGO_PKG_VERSION"),
                    "synthetic_events": true,
                    "model_requests": false,
                }))
                .unwrap(),
            )
            .unwrap();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(20, 22, 26)))
            .show(ui, |ui| {
                for (index, choice) in SessionAvatar::COMPANIONS.into_iter().enumerate() {
                    let center = ui.max_rect().center()
                        + egui::vec2(
                            (index as f32 % 3.0 - 1.0) * 118.0,
                            (index / 3) as f32 * 118.0 - 59.0,
                        );
                    let avatar = Rect::from_center_size(center, egui::Vec2::splat(102.0));
                    self.icons.paint_avatar(
                        ui.painter(),
                        avatar,
                        Agent::Shell,
                        choice,
                        egui::Id::new("companion-reactions-timeline"),
                        true,
                    );
                }
            });
        if !self.pending && self.frame < REACTION_CAPTURE_FRAMES {
            self.pending = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}

fn capture_reactions(output: PathBuf) -> eframe::Result {
    let report = output.join("result.json");
    eframe::run_native(
        "AI Terminal companion expressions",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_icon(appearance::window_icon())
                .with_active(false)
                .with_inner_size([370.0, 258.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            ai_terminal::window_frame::apply_dark(cc);
            Ok(Box::new(ReactionProbe {
                icons: Icons::new(&cc.egui_ctx),
                output,
                frame: 0,
                pending: false,
                began: Instant::now(),
            }))
        }),
    )?;
    assert!(report.is_file(), "native expressions capture result");
    Ok(())
}

fn main() -> eframe::Result {
    if !cfg!(windows) {
        eprintln!("session_group_menu_probe requires Windows");
        std::process::exit(1);
    }
    ai_terminal::launch::prepare_gui_environment();
    let output = PathBuf::from(std::env::args().nth(1).expect("fresh output directory"));
    std::fs::create_dir_all(&output).unwrap();
    let mode = std::env::args().nth(2);
    if mode.as_deref() == Some("avatar-reactions") {
        return capture_reactions(output);
    }
    let avatars = mode.as_deref() == Some("avatars");
    let last_case = if mode.as_deref() == Some("readme-groups") {
        1
    } else {
        5
    };
    let verify = output.clone();
    eframe::run_native(
        if avatars {
            "ai-terminal avatar menu acceptance"
        } else {
            "ai-terminal group menu acceptance"
        },
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_icon(appearance::window_icon())
                .with_active(false)
                .with_inner_size([780.0, 460.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            ai_terminal::window_frame::apply_dark(cc);
            let mut icons = Icons::new(&cc.egui_ctx);
            if avatars {
                icons = icons.with_custom_avatars(output.join("fixture-data"));
                let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures/preview/custom-avatar.png");
                icons
                    .import_custom_avatar(
                        ai_terminal::custom_avatar::import(&sample).expect("synthetic landscape"),
                    )
                    .unwrap();
            }
            Ok(Box::new(Probe {
                renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                icons,
                output,
                began: Instant::now(),
                since: Instant::now(),
                case: 0,
                phase: 0,
                input_phase: None,
                target: None,
                pending: false,
                done: false,
                checks: vec![],
                avatars,
                last_case,
            }))
        }),
    )?;
    let result: serde_json::Value = serde_json::from_slice(
        &std::fs::read(verify.join("result.json")).expect("native menu result"),
    )
    .unwrap();
    assert_eq!(result["ok"], true);
    Ok(())
}
