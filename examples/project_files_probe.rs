//! Native project explorer captures: isolated fixtures, production views, one owned PowerShell PTY.
use ai_terminal::{
    appearance,
    git_ui::{self, GitView},
    i18n::{self, Language},
    project_files::FileClient,
    project_ui::{self, FileView},
};
use egui_term::{BackendSettings, TerminalBackend, TerminalView};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

const CASES: &[(Language, f32, Option<&str>)] = &[
    (Language::ZhCn, 1.0, None),
    (Language::ZhCn, 1.0, Some("README.md")),
    (Language::En, 1.0, Some("src/main.rs")),
    (Language::ZhCn, 1.03, Some("package.json")),
    (Language::En, 1.5, Some("scripts/demo.ps1")),
    (Language::ZhCn, 2.0, Some("docs/使用说明.md")),
    (Language::En, 1.0, Some("empty.txt")),
    (Language::ZhCn, 1.0, Some("scripts/legacy.ps1")),
    (Language::En, 1.0, Some("image.bin")),
    (Language::ZhCn, 1.0, Some("large.dat")),
    (Language::En, 1.0, Some("invalid.txt")),
    (Language::ZhCn, 1.0, Some("transparent.png")),
    (Language::En, 1.25, Some("photo.jpg")),
    (Language::ZhCn, 1.0, Some("diagram.svg")),
    (Language::ZhCn, 1.0, Some("docs/rich.md")),
    (Language::En, 1.0, Some("large-next.txt")),
    (Language::ZhCn, 1.0, Some("document.docx")),
    (Language::ZhCn, 1.0, None),
    (Language::ZhCn, 1.0, Some("archive.zip")),
    (Language::ZhCn, 1.14, Some("docs/rich.md")),
    (Language::ZhCn, 1.34, None),
    (Language::ZhCn, 1.33, Some("package.json")),
    (Language::ZhCn, 1.33, Some("package.json")),
    (Language::ZhCn, 1.33, Some("package.json")),
    (Language::ZhCn, 1.33, Some("src/example.py")),
    (Language::ZhCn, 1.33, Some("src/example.ts")),
    (Language::ZhCn, 1.33, Some("docs/source.md")),
    (Language::ZhCn, 1.33, Some("src/example.py")),
    (Language::ZhCn, 1.0, Some("docs/阅读.pdf")),
    (Language::En, 1.33, Some("docs/阅读.pdf")),
    (Language::ZhCn, 1.0, Some("dense.json")),
    (Language::ZhCn, 1.0, Some("docs/样例 #1.html")),
    (Language::En, 1.33, Some("docs/样例 #1.html")),
    (Language::ZhCn, 1.0, Some("docs/样例 #1.html")),
    (Language::ZhCn, 0.97, Some("docs/动态页面.html")),
    (Language::ZhCn, 1.0, Some("docs/动态页面.html")),
    (Language::ZhCn, 1.0, Some(".rustc_info.json")),
    (Language::En, 1.25, Some(".rustc_info.json")),
];
const JSON_STAGE: usize = CASES.len() - 2;
const COPY_STAGE: usize = 14;
const INTERACTIVE_STAGE: usize = JSON_STAGE - 1;
const DYNAMIC_STAGE: usize = INTERACTIVE_STAGE - 1;
const HTML_STAGE: usize = DYNAMIC_STAGE - 3;
const PDF_STAGE: usize = HTML_STAGE - 3;
const EXIT_STAGE: usize = PDF_STAGE - 1;
const MARKDOWN_SOURCE_STAGE: usize = EXIT_STAGE - 1;
const COMMENTS_STAGE: usize = MARKDOWN_SOURCE_STAGE - 2;
const EDIT_STAGE: usize = COMMENTS_STAGE - 1;
const FOLD_STAGE: usize = EDIT_STAGE - 1;
const SOURCE_STAGE: usize = FOLD_STAGE - 1;
const SEARCH_STAGE: usize = SOURCE_STAGE - 1;
const TABS_STAGE: usize = SEARCH_STAGE - 1;
const PREVIEW_STAGE: usize = TABS_STAGE - 1;
const COLLAPSE_BUTTON: &str = "project-file-collapse-all";
#[path = "../src/platform.rs"]
#[allow(dead_code)]
mod platform;

struct Probe {
    _job: platform::ProcessJob,
    renderer: egui_term::TextRendererSession,
    client: FileClient,
    view: FileView,
    icons: ai_terminal::sidebar::Icons,
    git: GitView,
    terminal: TerminalBackend,
    root: PathBuf,
    output: PathBuf,
    stage: usize,
    frames: usize,
    pending: bool,
    began: Instant,
    since: Instant,
    records: Vec<serde_json::Value>,
    initial_pid: u32,
    end_stage: usize,
    edit_point: Option<egui::Pos2>,
    edit_step: usize,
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
            self.began.elapsed() < Duration::from_secs(65),
            "project explorer capture timeout"
        );
        self.client.poll();
        ctx.request_repaint_after(Duration::from_millis(40));
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        for event in &input.events {
            if let egui::Event::Screenshot { image, .. } = event {
                let name = format!("project-{}.png", self.stage);
                let mut encoder = png::Encoder::new(
                    std::fs::File::create(self.output.join(&name)).unwrap(),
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
                self.records.push(serde_json::json!({"image":name,"language":format!("{:?}",CASES[self.stage].0),"zoom":CASES[self.stage].1,"path":CASES[self.stage].2,"pty_pid":self.terminal.pty_id(),"lines":self.client.file.as_ref().and_then(|f|f.data.as_ref()).map(|d|d.content.lines.len()),"page_offset":self.client.file.as_ref().and_then(|f|f.data.as_ref()).map(|d|d.page.cursor.offset),"image_preview":self.client.file.as_ref().and_then(|f|f.data.as_ref()).is_some_and(|d|d.image.is_some()),"markdown_preview":self.client.file.as_ref().and_then(|f|f.data.as_ref()).is_some_and(|d|d.markdown.is_some())}));
                if self.stage == HTML_STAGE + 1 {
                    egui::Popup::close_all(ctx);
                }
                self.stage += 1;
                self.frames = 0;
                self.pending = false;
                self.since = Instant::now();
                self.edit_point = None;
                self.edit_step = 0;
            }
        }
        input
            .events
            .retain(|e| matches!(e, egui::Event::Screenshot { .. }));
        if matches!(self.stage, DYNAMIC_STAGE | INTERACTIVE_STAGE)
            && let Some(pos) = self.edit_point
        {
            input.focused = true;
            if self.edit_step == 0 {
                // One movement, then a stationary pointer for the normal hover delay.
                input.events.push(egui::Event::PointerMoved(pos));
                self.edit_step = 1;
            }
        }
        if self.stage == TABS_STAGE
            && self.frames > 3
            && let Some(button) = ctx.read_response(egui::Id::new(COLLAPSE_BUTTON))
        {
            input.focused = true;
            input
                .events
                .push(egui::Event::PointerMoved(button.rect.center()));
        }
        if matches!(
            self.stage,
            COPY_STAGE | SOURCE_STAGE | FOLD_STAGE | EDIT_STAGE | EXIT_STAGE | HTML_STAGE
        ) && let Some(pos) = self.edit_point
        {
            input.focused = true;
            if self.stage == FOLD_STAGE && self.edit_step >= 3 {
                input.events.push(egui::Event::PointerGone);
            } else {
                let pointer = if self.stage == SOURCE_STAGE && self.edit_step >= 3 {
                    pos + egui::vec2(48.0, 54.0)
                } else {
                    pos
                };
                input.events.push(egui::Event::PointerMoved(pointer));
            }
            match self.edit_step {
                1 | 2 => input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: self.edit_step == 1,
                    modifiers: egui::Modifiers::NONE,
                }),
                3 if matches!(self.stage, EDIT_STAGE | EXIT_STAGE) => {
                    input.events.push(egui::Event::Text(" ".into()))
                }
                _ => {}
            }
            self.edit_step = (self.edit_step + 1).min(5);
        }
        if self.stage == MARKDOWN_SOURCE_STAGE
            && self.edit_step == 0
            && let Some(pos) = self.edit_point
        {
            input.focused = true;
            input.events.extend([
                egui::Event::PointerMoved(pos),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0.0, -184.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            self.edit_step = 1;
        }
        if self.stage == PDF_STAGE + 1
            && self.frames > 4
            && self.edit_step == 0
            && self
                .client
                .file
                .as_ref()
                .is_some_and(|file| file.data.is_some())
        {
            input.focused = true;
            input.events.push(egui::Event::Key {
                key: egui::Key::PageDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            self.edit_step = 1;
        }
        if self.stage == HTML_STAGE + 1
            && let Some(pos) = self.edit_point
            && self.edit_step < 2
        {
            input.focused = true;
            input.events.push(egui::Event::PointerMoved(pos));
            input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: self.edit_step == 0,
                modifiers: egui::Modifiers::NONE,
            });
            self.edit_step += 1;
        }
        if self.stage == SEARCH_STAGE {
            input.focused = true;
            if self.frames == 3 {
                ctx.memory_mut(|memory| {
                    memory.request_focus(egui::Id::new("project-file-search-toggle"));
                });
                input.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            if self.frames == 4 && project_ui::search_has_focus(ctx) {
                input.events.push(egui::Event::Text("说明".into()));
            }
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.stage == self.end_stage {
            // Close child HWNDs while the parent and its message loop still exist.
            self.view.release_document(ui.ctx());
            assert_eq!(self.terminal.pty_id(), self.initial_pid);
            std::fs::write(self.output.join("result.json"),serde_json::to_vec_pretty(&serde_json::json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"screenshots":self.records,"pty_pid":self.initial_pid,"same_pty":true,"model_requests":false,"user_profiles":false,"read_only":true,"fixture_ready":true})).unwrap()).unwrap();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let (language, zoom, path) = CASES[self.stage];
        if self.frames == 0 {
            ui.ctx().set_zoom_factor(zoom);
            i18n::apply(ui.ctx(), language);
            self.view.release_document(ui.ctx());
            self.client.close_file();
            if matches!(path, Some("transparent.png" | "photo.jpg" | "diagram.svg")) {
                self.view.open_document(
                    ui.ctx(),
                    &mut self.client,
                    None,
                    std::path::Path::new("README.md"),
                );
                assert!(self.view.pin_document(ui.ctx(), &self.client));
            }
            if matches!(
                self.stage,
                TABS_STAGE | SOURCE_STAGE | FOLD_STAGE | EDIT_STAGE
            ) {
                for open in ["README.md", "src/main.rs", "package.json"] {
                    self.view.open_document(
                        ui.ctx(),
                        &mut self.client,
                        None,
                        std::path::Path::new(open),
                    );
                    assert!(self.view.pin_document(ui.ctx(), &self.client));
                }
            }
            if let Some(path) = path {
                if let Some(parent) = std::path::Path::new(path)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                {
                    self.view.expand(parent, &mut self.client);
                }
                self.view.open_document(
                    ui.ctx(),
                    &mut self.client,
                    None,
                    std::path::Path::new(path),
                );
                if (SOURCE_STAGE..=EXIT_STAGE).contains(&self.stage) || self.stage == HTML_STAGE + 2
                {
                    assert!(self.view.pin_document(ui.ctx(), &self.client));
                }
            }
        }
        if self.frames == 1 {
            let size = if path == Some("diagram.svg") {
                egui::vec2(520., 530.)
            } else {
                egui::vec2(1160., 760.)
            };
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(
                size / ui.ctx().zoom_factor(),
            ));
        }
        if path == Some("large-next.txt")
            && self.frames > 2
            && self.client.file.as_ref().is_some_and(|f| {
                !f.loading && f.data.as_ref().is_some_and(|d| d.page.cursor.offset == 0)
            })
        {
            self.client.next_page();
        }
        let ctx = ui.ctx().clone();
        egui::Panel::top("project-header").show(ui, |ui| {
            git_ui::header_with_files(
                ui,
                git_ui::Header {
                    name: i18n::tr(&ctx, "项目文件预览", "Project file preview"),
                    directory: &self.root,
                    scale: zoom,
                    connection: None,
                },
                None,
                &mut false,
                &mut true,
                None,
            );
        });
        let actions = project_ui::panel(
            ui,
            &mut self.client,
            &mut self.view,
            None,
            &mut self.git,
            &mut false,
            &mut true,
        );
        assert!(actions.file.is_none());
        self.view.poll_editors(&ctx, &mut self.client);
        if (self.stage == MARKDOWN_SOURCE_STAGE
            || self.stage == HTML_STAGE + 2
            || self.stage == PDF_STAGE + 2)
            && self.frames > 2
        {
            self.view.preview_mut().set_source(true);
        }
        if self.stage == JSON_STAGE + 1
            && self.frames > 2
            && let Some(file) = &self.client.file
            && let Some(data) = &file.data
        {
            let preview = self.view.preview_mut();
            preview.prepare(&ctx, &file.path, data);
            preview.set_source(true);
            assert!(preview.set_word_wrap(data, true));
        }
        if self.client.file.is_some() {
            let tab = (self.stage >= DYNAMIC_STAGE).then_some(project_ui::SessionTab {
                id: "html-preview",
                name: "PowerShell",
                agent: ai_terminal::model::Agent::Shell,
                avatar: ai_terminal::model::SessionAvatar::Sunny,
                icons: &self.icons,
            });
            self.view.workspace(ui, &mut self.client, None, tab);
        } else {
            let view =
                TerminalView::new(ui, &mut self.terminal).set_font(appearance::terminal_font(14.0));
            ui.add(view);
        }
        let web_visible = self.view.preview_mut().finish_interactive(&ctx, frame);
        if self.stage == HTML_STAGE + 1 && self.frames > 3 && self.edit_point.is_none() {
            self.edit_point = painted_label(ui, "样例 #1.html");
        }
        if self.frames > 3 && self.edit_point.is_none() {
            let target = match self.stage {
                HTML_STAGE => Some("html-stop"),
                DYNAMIC_STAGE if web_visible => Some("html-browser"),
                INTERACTIVE_STAGE if web_visible => Some("document-preview-toggle"),
                _ => None,
            };
            self.edit_point = target
                .and_then(|id| ctx.read_response(egui::Id::new(id)))
                .map(|response| response.rect.center());
        }
        if self.stage == COPY_STAGE {
            // Inspect the actual copy command from the production view without replacing the system clipboard.
            ctx.output_mut(|output| {
                output.commands.retain(|command| {
                    if let egui::OutputCommand::CopyText(text) = command {
                        assert_eq!(text, "{\n  \"name\": \"ai-terminal\",\n  \"preview\": true,\n  \"count\": 42\n}");
                        false
                    } else {
                        true
                    }
                });
            });
        }
        let editor_id = egui::Id::new((
            "project-text-draft",
            self.root.as_path(),
            std::path::Path::new(path.unwrap_or("package.json")),
        ));
        if self.edit_point.is_none() && self.frames > 3 {
            match self.stage {
                SOURCE_STAGE | EDIT_STAGE | EXIT_STAGE | MARKDOWN_SOURCE_STAGE => {
                    self.edit_point = ctx
                        .read_response(editor_id)
                        .map(|response| response.rect.left_top() + egui::vec2(96.0, 49.0));
                }
                COPY_STAGE => {
                    self.edit_point = painted_label(ui, "复制");
                }
                FOLD_STAGE => {
                    self.edit_point = ctx
                        .read_response(editor_id.with(("fold", 2usize)))
                        .map(|response| response.rect.center());
                }
                _ => {}
            }
        }
        if self.stage == EDIT_STAGE && self.edit_step == 4 {
            assert!(
                !self
                    .view
                    .close_document(&ctx, &mut self.client, None, false)
            );
        }
        if self.stage == EXIT_STAGE && self.edit_step >= 4 {
            assert!(self.view.has_unsaved_edits());
            assert_eq!(
                self.view.confirm_exit_edits(&ctx, &self.client),
                project_ui::ExitSaveStatus::Pending
            );
        }
        self.frames += 1;
        let ready = self.terminal.plain_text().contains("PROJECT_READY")
            && self
                .client
                .directories
                .get(std::path::Path::new(""))
                .is_some_and(|s| s.data.is_some())
            && self.client.file.as_ref().is_none_or(|f| !f.loading);
        let search_ready = self.stage != SEARCH_STAGE
            || self.client.search_state().is_some_and(|s| {
                s.result.as_ref().is_some_and(|r| {
                    r.as_ref().is_ok_and(|r| {
                        let [folder, file] = r.entries.as_slice() else {
                            return false;
                        };
                        folder.is_directory
                            && folder.path == std::path::Path::new("docs/说明资料")
                            && !file.is_directory
                            && file.path == std::path::Path::new("docs/使用说明.md")
                    })
                })
            });
        let hover_ready = self.stage != TABS_STAGE
            || ctx
                .read_response(egui::Id::new(COLLAPSE_BUTTON))
                .is_some_and(|button| button.hovered());
        let edit_ready = match self.stage {
            JSON_STAGE => ctx
                .read_response(egui::Id::new(("json-fold", 1usize)))
                .is_some(),
            stage if stage == JSON_STAGE + 1 => self.view.preview_mut().controls().0,
            DYNAMIC_STAGE | INTERACTIVE_STAGE => {
                // The screenshot only contains the parent surface. Require the
                // child to remain visible while the toolbar hint is showing.
                let id = egui::Id::new(if self.stage == DYNAMIC_STAGE {
                    "html-browser"
                } else {
                    "document-preview-toggle"
                });
                web_visible
                    && ctx.read_response(egui::Id::new("html-reload")).is_some()
                    && ctx
                        .read_response(id)
                        .is_some_and(|button| button.hovered() && button.is_tooltip_open())
            }
            HTML_STAGE => painted_label(ui, "项目周报").is_some(),
            stage if stage == HTML_STAGE + 1 => {
                self.edit_step == 2 && egui::Popup::is_any_open(&ctx)
            }
            stage if stage == HTML_STAGE + 2 => ctx.read_response(editor_id).is_some(),
            COPY_STAGE => painted_label(ui, "已复制").is_some(),
            SOURCE_STAGE => self.edit_step >= 4 && ctx.memory(|memory| memory.has_focus(editor_id)),
            FOLD_STAGE => {
                self.edit_step >= 4
                    && ctx
                        .read_response(editor_id.with(("fold", 3usize)))
                        .is_none()
            }
            EDIT_STAGE | EXIT_STAGE => ctx.memory(|memory| memory.top_modal_layer().is_some()),
            MARKDOWN_SOURCE_STAGE => [0usize, 4].into_iter().all(|line| {
                ctx.read_response(editor_id.with(("pinned-heading", line)))
                    .is_some()
            }),
            COMMENTS_STAGE..MARKDOWN_SOURCE_STAGE => ctx.read_response(editor_id).is_some(),
            _ => true,
        };
        if !self.pending
            && ready
            && edit_ready
            && search_ready
            && hover_ready
            && (self.stage < PDF_STAGE || self.since.elapsed() > Duration::from_millis(1300))
            && self.frames > 8
            && self.since.elapsed() > Duration::from_millis(450)
        {
            self.pending = true;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}
fn painted_label(ui: &egui::Ui, label: &str) -> Option<egui::Pos2> {
    ui.ctx().graphics_mut(|graphics| {
        graphics
            .entry(ui.layer_id())
            .all_entries()
            .find_map(|entry| {
                let egui::Shape::Text(text) = &entry.shape else {
                    return None;
                };
                let center = text.pos + text.galley.rect.center().to_vec2();
                (text.galley.text() == label && entry.clip_rect.contains(center)).then_some(center)
            })
    })
}

fn main() -> eframe::Result {
    ai_terminal::launch::prepare_gui_environment();
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(args.next().expect("fresh output directory"));
    let first_stage = match args.next().as_deref() {
        Some("copy") => COPY_STAGE,
        Some("search") => SEARCH_STAGE,
        Some("tabs") => PREVIEW_STAGE,
        Some("edit") => SOURCE_STAGE,
        Some("comments") => COMMENTS_STAGE,
        Some("exit") => EXIT_STAGE,
        Some("html") => HTML_STAGE,
        Some("interactive") => INTERACTIVE_STAGE,
        Some("json") => JSON_STAGE,
        Some("pdf") => PDF_STAGE,
        _ => 0,
    };
    let end_stage = match first_stage {
        COPY_STAGE => COPY_STAGE + 1,
        EXIT_STAGE => PDF_STAGE,
        HTML_STAGE => INTERACTIVE_STAGE,
        INTERACTIVE_STAGE => JSON_STAGE,
        JSON_STAGE => CASES.len(),
        PDF_STAGE => HTML_STAGE,
        COMMENTS_STAGE => EXIT_STAGE,
        SOURCE_STAGE => COMMENTS_STAGE,
        _ => SOURCE_STAGE,
    };
    std::fs::create_dir_all(&output).unwrap();
    assert!(!output.join("result.json").exists());
    let root = std::path::absolute(output.join("demo-project")).unwrap();
    std::fs::create_dir(&root).unwrap();
    {
        use std::io::Write as _;
        let file = std::fs::File::create(root.join("archive.zip")).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("sample.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"Archive preview fixture").unwrap();
        archive.finish().unwrap();
    }
    for folder in ["src", "scripts", "docs", "docs/说明资料"] {
        std::fs::create_dir(root.join(folder)).unwrap();
    }
    for (path, text) in [
        (
            "README.md",
            "# 项目文件预览 ❤️\n\n> 可以预览或编辑项目内的文本文件。\n\n- 文件夹按需展开\n- 代码保持语法配色\n- 返回原来的终端 👩🏽‍💻\n",
        ),
        (
            "src/main.rs",
            "// Rust file preview\nfn main() {\n    let name = \"project\";\n    println!(\"Hello {name}\");\n}\n",
        ),
        (
            "src/example.py",
            "def label(name: str) -> str:\n    \"\"\"返回用于展示的名称。\"\"\"\n    return f\"你好，{name}\"\n\n\"\"\"这里是一段说明文字。\"\"\"\n\n# 普通行注释。\n",
        ),
        (
            "src/example.ts",
            "// 普通行注释。\n\n/** 返回项目的显示名称。 */\nexport function label(name: string): string {\n    const text = \"项目名称\";\n    return text + name;\n}\n",
        ),
        (
            "package.json",
            "{\n  \"name\": \"project-preview\",\n  \"options\": {\n    \"values\": [\n      \"源码预览\",\n      \"[示例]\"\n    ],\n    \"enabled\": true\n  },\n  \"version\": \"1.0.0\"\n}\n",
        ),
        (
            "scripts/demo.ps1",
            "# PowerShell preview\nparam([string]$Name)\n$ErrorActionPreference = 'Stop'\nif ($Name) {\n    Write-Host \"Hello $Name\"\n}\n",
        ),
        (
            "docs/使用说明.md",
            "# 文件查看 👩🏽‍💻 ❤️\n\n这是中文与彩色 emoji 的只读预览。\n\n```json\n{ \"mode\": \"preview\" }\n```\n\n## 第二节\n\n最后一行：继续使用原来的终端。\n",
        ),
        ("empty.txt", ""),
        (".env.example", "MODE=preview\n"),
    ] {
        std::fs::write(root.join(path), text).unwrap();
    }
    let checklist = (1..=24)
        .map(|index| format!("- 检查 {index}：源码区域保留行号与语法配色。\n"))
        .collect::<String>();
    std::fs::write(
        root.join("docs/source.md"),
        format!(
            "# 技术手册\n\n用 `config.json` 设置项目名称与语言。\n\n## 相关文件\n\n{}\n\n- [Python 示例](../src/example.py)\n- [TypeScript 示例](../src/example.ts)\n\n{checklist}",
            "查看项目文件时，即使一行包含大量文字、中文和 English，以及彩色 emoji 👩🏽‍💻，也能在当前编辑区读完整段。".repeat(6),
        ),
    )
    .unwrap();
    let mut legacy = vec![0xff, 0xfe];
    for c in "# UTF-16 示例\r\n$name = '项目'\r\n".encode_utf16() {
        legacy.extend_from_slice(&c.to_le_bytes());
    }
    std::fs::write(root.join("scripts/legacy.ps1"), legacy).unwrap();
    std::fs::write(root.join("image.bin"), [0, 1, 2, 3]).unwrap();
    if matches!(first_stage, HTML_STAGE | INTERACTIVE_STAGE) {
        std::fs::write(
            root.join("docs/动态页面.html"),
            include_bytes!("../tests/fixtures/preview/dynamic.html"),
        )
        .unwrap();
        std::fs::write(
            root.join("docs/样例 #1.html"),
            include_bytes!("../tests/fixtures/preview/page.html"),
        )
        .unwrap();
    }
    if first_stage == JSON_STAGE {
        let data = args
            .next()
            .map(|path| std::fs::read(path).unwrap())
            .unwrap_or_else(|| include_bytes!("../tests/fixtures/preview/compact.json").to_vec());
        std::fs::write(root.join(".rustc_info.json"), data).unwrap();
    }
    if first_stage == PDF_STAGE {
        std::fs::write(
            root.join("docs/阅读.pdf"),
            include_bytes!("../tests/fixtures/preview/reading.pdf"),
        )
        .unwrap();
        let items = serde_json::to_string(&vec!["}]"; 500]).unwrap();
        std::fs::write(
            root.join("dense.json"),
            format!("{{\n  \"items\": {items},\n  \"status\": true\n}}\n"),
        )
        .unwrap();
    }
    std::fs::write(root.join("invalid.txt"), [0xff]).unwrap();
    std::fs::write(
        root.join("large.dat"),
        "// 中文 😀 · large text preview\n".repeat(80_000),
    )
    .unwrap();
    std::fs::write(
        root.join("large-next.txt"),
        (1..=50_010)
            .map(|n| format!("row {n}: 中文 😀 · next page\n"))
            .collect::<String>(),
    )
    .unwrap();
    std::fs::write(
        root.join("document.docx"),
        "Office documents are not opened.",
    )
    .unwrap();
    let rgba = image::RgbaImage::from_fn(640, 320, |x, y| {
        image::Rgba([
            40 + (x / 4) as u8,
            100 + (y / 4) as u8,
            210,
            if (x / 80 + y / 80) % 2 == 0 { 255 } else { 90 },
        ])
    });
    rgba.save(root.join("transparent.png")).unwrap();
    // Use a phone-sized portrait to check fit and centering at fractional UI zoom.
    image::DynamicImage::ImageRgba8(rgba)
        .resize_exact(390, 844, image::imageops::FilterType::Nearest)
        .into_rgb8()
        .save(root.join("photo.jpg"))
        .unwrap();
    std::fs::write(root.join("diagram.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="240"><rect width="640" height="240" rx="20" fill="#202b38"/><rect x="40" y="70" width="180" height="90" rx="8" fill="#326daa"/><path d="M230 115h150m-20-20 20 20-20 20" stroke="#80c0ef" stroke-width="4" fill="none"/><rect x="400" y="70" width="200" height="90" rx="8" fill="#365f4c"/><text x="60" y="122" fill="white" font-size="22">Project files</text><text x="422" y="122" fill="white" font-size="22">Native preview</text></svg>"##).unwrap();
    std::fs::write(root.join("docs/rich.md"), "# 项目预览\n\n支持 **Markdown**、表格、代码块和项目内图片。\n\n| 类型 | 查看方式 |\n|---|---|\n| 文本 | 分页源码 |\n| 图片 | 缩放预览 |\n\n```json\n{\n  \"name\": \"ai-terminal\",\n  \"preview\": true,\n  \"count\": 42\n}\n```\n\n![透明图片](../transparent.png)\n\n[查看 Rust 文件](../src/main.rs)\n").unwrap();
    let result = eframe::run_native(
        "ai-terminal project files preview",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_icon(appearance::window_icon())
                .with_active(false)
                .with_inner_size([1160.0, 760.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            appearance::setup(&cc.egui_ctx);
            let mut client = FileClient::new(cc.egui_ctx.clone());
            client.set_root(Some(&root));
            client.ensure_directory(std::path::Path::new(""));
            let (tx, _) = mpsc::channel();
            let terminal=TerminalBackend::new(940,cc.egui_ctx.clone(),tx,BackendSettings {shell:std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32/WindowsPowerShell/v1.0/powershell.exe").to_string_lossy().into_owned(),args:vec!["-NoLogo".into(),"-NoProfile".into(),"-Command".into(),"Write-Output 'PROJECT_READY · 项目文件浏览 · 原终端保持连接'; Start-Sleep -Seconds 70".into()],working_directory:Some(root.clone()),..Default::default()}).unwrap();
            let initial_pid = terminal.pty_id();
            let job = platform::ProcessJob::attach(initial_pid).unwrap();
            Ok(Box::new(Probe {
                _job: job,
                renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
                client,
                view: Default::default(),
                icons: ai_terminal::sidebar::Icons::new(&cc.egui_ctx),
                git: Default::default(),
                terminal,
                root,
                output,
                stage: first_stage,
                frames: 0,
                pending: false,
                began: Instant::now(),
                since: Instant::now(),
                records: vec![],
                initial_pid,
                end_stage,
                edit_point: None,
                edit_step: 0,
            }))
        }),
    );
    #[cfg(windows)]
    ai_terminal::project_preview::finish_webview_cleanup();
    result
}
