use ai_terminal::{
    appearance,
    git_ui::GitView,
    i18n::{self, Language},
    model::{Agent, SessionAvatar},
    project_files::FileClient,
    project_ui::{self, ExitSaveStatus, FileView},
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn text_rect(output: &egui::FullOutput, value: &str) -> Option<Rect> {
    fn find(shape: &egui::Shape, value: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == value => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, value)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, value))
}
fn assert_white_folder(output: &egui::FullOutput, label: Rect, glyph: &str) {
    let folder_y = label.center().y;
    let folder_icon = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text)
            if text.galley.job.text == glyph
                && (text.galley.rect.translate(text.pos.to_vec2()).center().y - folder_y).abs()
                    < 2.0 =>
        {
            Some(text.galley.job.sections[0].format.color)
        }
        _ => None,
    });
    assert_eq!(folder_icon, Some(egui::Color32::WHITE));
}

fn file_icon_before(output: &egui::FullOutput, label: Rect) -> Option<&egui::epaint::TextShape> {
    output.shapes.iter().find_map(|shape| {
        let egui::Shape::Text(text) = &shape.shape else {
            return None;
        };
        let font = &text.galley.job.sections.first()?.format.font_id;
        let bounds = text.visual_bounding_rect();
        let gap = label.left() - bounds.right();
        (matches!(&font.family, egui::FontFamily::Name(name) if name.as_ref() == "file-icons")
            && (bounds.center().y - label.center().y).abs() < 3.0
            && (0.0..14.0).contains(&gap))
        .then_some(text)
    })
}

fn wait(client: &mut FileClient, ready: impl Fn(&FileClient) -> bool) {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        client.poll();
        if ready(client) {
            return;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
}
struct Fixture {
    root: tempfile::TempDir,
    ctx: egui::Context,
    client: FileClient,
    view: FileView,
    git: GitView,
    files_open: bool,
    git_open: bool,
    session: Option<&'static str>,
    session_icon: (Agent, SessionAvatar),
    icons: ai_terminal::sidebar::Icons,
    document_right: f32,
    exit_review: Option<ExitSaveStatus>,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src/app.rs"), "// 示例 ❤️\nfn main() {}\n").unwrap();
        std::fs::write(root.path().join("package.json"), "{\"name\":\"demo\"}").unwrap();
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, Language::En);
        let mut client = FileClient::new(ctx.clone());
        client.set_root(Some(root.path()));
        client.ensure_directory(Path::new(""));
        wait(&mut client, |c| c.directories[Path::new("")].data.is_some());
        let icons = ai_terminal::sidebar::Icons::new(&ctx);
        Self {
            root,
            ctx,
            client,
            view: Default::default(),
            git: Default::default(),
            files_open: true,
            git_open: false,
            session: None,
            session_icon: (Agent::Cmd, SessionAvatar::Sunny),
            icons,
            document_right: 0.0,
            exit_review: None,
        }
    }
    fn frame(&mut self, events: Vec<Event>, width: f32) -> egui::FullOutput {
        let mut open = None;
        let output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 720.0))),
                events,
                ..Default::default()
            },
            |ui| {
                open = project_ui::panel(
                    ui,
                    &mut self.client,
                    &mut self.view,
                    None,
                    &mut self.git,
                    &mut self.git_open,
                    &mut self.files_open,
                )
                .file;
                self.client.poll();
                self.view.poll_editors(&self.ctx, &mut self.client);
                self.document_right = ui.available_rect_before_wrap().right();
                if !self.view.workspace(
                    ui,
                    &mut self.client,
                    None,
                    self.session.map(|name| project_ui::SessionTab {
                        id: "fixture",
                        name,
                        agent: self.session_icon.0,
                        avatar: self.session_icon.1,
                        icons: &self.icons,
                    }),
                ) {
                    ui.label("TERMINAL");
                }
                if self.exit_review == Some(ExitSaveStatus::Pending) {
                    self.exit_review = Some(self.view.confirm_exit_edits(ui.ctx(), &self.client));
                }
            },
        );
        if let Some(path) = open {
            self.view
                .open_document(&self.ctx, &mut self.client, None, &path);
        }
        output
    }
    fn editor(&mut self, path: &Path, width: f32) -> egui::Response {
        if self.view.preview_tab() {
            assert_eq!(self.client.file.as_ref().unwrap().path, path);
            assert!(self.view.pin_document(&self.ctx, &self.client));
        }
        self.wait_for_editor(path, width)
    }

    fn wait_for_editor(&mut self, path: &Path, width: f32) -> egui::Response {
        let id = egui::Id::new(("project-text-draft", self.root.path(), path));
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            self.frame(vec![], width);
            if let Some(response) = self.ctx.read_response(id) {
                return response;
            }
            assert!(
                Instant::now() < deadline,
                "editor did not open for {path:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn click(&mut self, pos: Pos2, width: f32) {
        for pressed in [true, false] {
            self.frame(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
                width,
            );
        }
    }
}
#[test]
fn cancelling_quit_retains_both_drafts_after_discarding_the_first() {
    let mut f = Fixture::new();
    let paths = [Path::new("first.txt"), Path::new("second.txt")];
    for path in paths {
        std::fs::write(f.root.path().join(path), "").unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        let input = f.editor(path, 1200.0);
        f.click(input.rect.left_top() + egui::vec2(6.0, 6.0), 1200.0);
        f.frame(vec![Event::Text("edited".into())], 1200.0);
    }

    f.exit_review = Some(ExitSaveStatus::Pending);
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "Don't save").unwrap().center(), 1200.0);
    assert_eq!(f.exit_review, Some(ExitSaveStatus::Pending));
    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "Cancel").unwrap().center(), 1200.0);
    assert_eq!(f.exit_review, Some(ExitSaveStatus::Cancelled));
    for path in paths {
        assert_eq!(
            std::fs::read_to_string(f.root.path().join(path)).unwrap(),
            ""
        );
    }

    f.exit_review = Some(ExitSaveStatus::Pending);
    let deadline = Instant::now() + Duration::from_secs(8);
    while f.exit_review == Some(ExitSaveStatus::Pending) {
        let output = f.frame(vec![], 1200.0);
        if let Some(save) = text_rect(&output, "Save") {
            f.click(save.center(), 1200.0);
        }
        assert!(
            Instant::now() < deadline,
            "saving before exit did not complete"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(f.exit_review, Some(ExitSaveStatus::Ready));
    for path in paths {
        assert_eq!(
            std::fs::read_to_string(f.root.path().join(path)).unwrap(),
            "edited"
        );
    }
}

#[test]
fn source_preview_copies_a_dragged_range_without_line_numbers() {
    let mut f = Fixture::new();
    let first = "  \"name\": \"示例 👩🏽‍💻\",";
    let second = "  \"enabled\": true";
    let source = format!("{{\n{first}\n{second}\n}}\n");
    let full = f.root.path().join("package.json");
    std::fs::write(&full, &source).unwrap();
    let mut readonly = std::fs::metadata(&full).unwrap().permissions();
    let original_permissions = readonly.clone();
    readonly.set_readonly(true);
    std::fs::set_permissions(&full, readonly).unwrap();
    f.client.open_file(Path::new("package.json"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| f.data.is_some())
    });

    let deadline = Instant::now() + Duration::from_secs(8);
    let output = loop {
        let output = f.frame(vec![], 1200.0);
        if text_rect(&output, first).is_some() {
            break output;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    };
    let first_rect = text_rect(&output, first).unwrap();
    let second_rect = text_rect(&output, second).unwrap();
    let number = text_rect(&output, "2").unwrap();
    // Read-only views reserve the same five digits and folding lane as the editor.
    assert!(
        (number.right() - (5.0 * number.width() + 3.0)).abs() < 1.0,
        "{number:?}"
    );
    assert!(
        (first_rect.left() - number.right() - 26.0).abs() < 1.0,
        "{first_rect:?} {number:?}"
    );
    assert!(output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Rect(rect)
            if rect.fill == ai_terminal::chrome::DOCUMENT_BG && rect.rect.height() > 200.0)
    }));
    let from = Pos2::new(first_rect.left() + 1.0, first_rect.center().y);
    let to = Pos2::new(second_rect.right() + 4.0, second_rect.center().y);
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    f.frame(vec![Event::PointerMoved(from), pointer(from, true)], 1200.0);
    f.frame(vec![Event::PointerMoved(to)], 1200.0);
    f.frame(vec![pointer(to, false)], 1200.0);
    let output = f.frame(vec![Event::Copy], 1200.0);
    assert!(output.platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyText(text) if text == &format!("{first}\n{second}"))
    ), "{:?}", output.platform_output.commands);
    assert_eq!(std::fs::read_to_string(&full).unwrap(), source);
    std::fs::set_permissions(full, original_permissions).unwrap();
}

#[test]
fn ime_preedit_cancellation_and_rejected_commit_preserve_the_selected_draft() {
    let mut f = Fixture::new();
    let path = Path::new("ime.txt");
    let original = "原文 abc";
    std::fs::write(f.root.path().join(path), original).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.);
    f.ctx.memory_mut(|m| m.request_focus(editor.id));
    f.frame(
        vec![Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
        1200.,
    );
    assert!(f.ctx.memory(|m| m.owns_ime_events(editor.id)));
    let preedit = |s: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: s.into(),
            active_range_chars: None,
        })
    };
    let commit = |s: String| Event::Ime(egui::ImeEvent::Commit(s));
    let copied = |f: &mut Fixture, expected: &str| {
        let output = f.frame(vec![Event::Copy], 1200.);
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == expected))
        );
    };
    for events in [
        vec![preedit("")],
        vec![preedit("nin"), preedit(""), commit("中".repeat(90000))],
        vec![commit("x".repeat(256 * 1024 + 1))],
    ] {
        f.frame(vec![preedit("ni")], 1200.);
        assert!(!f.view.has_unsaved_edits(), "preedit marked the file dirty");
        f.frame(events, 1200.);
        assert!(!f.view.has_unsaved_edits());
        copied(&mut f, original);
    }
    f.frame(vec![preedit("ni")], 1200.);
    f.frame(vec![preedit(""), commit("你".into())], 1200.);
    assert!(f.view.has_unsaved_edits());
    f.frame(
        vec![Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
        1200.,
    );
    copied(&mut f, "你");
}

#[test]
fn ime_preedit_in_same_frame_as_backspace_keeps_both_changes() {
    let mut f = Fixture::new();
    let path = Path::new("keys.txt");
    std::fs::write(f.root.path().join(path), "abc").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.);
    f.ctx.memory_mut(|m| m.request_focus(editor.id));
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let preedit = |s: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: s.into(),
            active_range_chars: None,
        })
    };
    f.frame(vec![key(egui::Key::End, Modifiers::NONE)], 1200.);
    f.frame(
        vec![key(egui::Key::Backspace, Modifiers::NONE), preedit("n")],
        1200.,
    );
    assert!(f.view.has_unsaved_edits(), "lost the backspace");
    f.frame(vec![], 1200.);
    f.frame(
        vec![preedit(""), Event::Ime(egui::ImeEvent::Commit("你".into()))],
        1200.,
    );
    let output = f.frame(
        vec![key(egui::Key::A, Modifiers::COMMAND), Event::Copy],
        1200.,
    );
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "ab你"))
    );
}

#[test]
fn rejected_paste_preserves_selection_redo() {
    let mut f = Fixture::new();
    let path = Path::new("redo.txt");
    let original = "abc";
    std::fs::write(f.root.path().join(path), original).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.);
    f.ctx.memory_mut(|m| m.request_focus(editor.id));
    let cmd = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    f.frame(vec![cmd(egui::Key::A)], 1200.);
    // Stabilise the selection without depending on the undo timer.
    let mut state = egui::text_edit::TextEditState::load(&f.ctx, editor.id).unwrap();
    let mut undo = state.undoer();
    undo.add_undo(&(state.cursor.char_range().unwrap(), original.to_owned()));
    state.set_undoer(undo);
    state.store(&f.ctx, editor.id);
    f.frame(vec![Event::Paste("替换成功".into())], 1200.);
    f.frame(vec![cmd(egui::Key::Z)], 1200.);
    assert!(!f.view.has_unsaved_edits());
    f.frame(vec![Event::Paste("x".repeat(256 * 1024 + 1))], 1200.);
    f.frame(vec![cmd(egui::Key::Y)], 1200.);
    let output = f.frame(vec![cmd(egui::Key::A), Event::Copy], 1200.);
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "替换成功"))
    );
}

#[test]
fn oversized_paste_does_not_replace_a_selection_with_a_truncated_file() {
    let mut f = Fixture::new();
    let path = Path::new("sample.txt");
    let full = f.root.path().join(path);
    let original = "keep this selection\n";
    std::fs::write(&full, original).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.);
    f.ctx.memory_mut(|m| m.request_focus(editor.id));
    let command = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    for excess in ["x".repeat(256 * 1024 + 1), "中文".repeat(44000)] {
        f.frame(vec![command(egui::Key::A), Event::Paste(excess)], 1200.);
        assert!(
            !f.view.has_unsaved_edits(),
            "oversized paste changed the draft"
        );
        let output = f.frame(vec![Event::Copy], 1200.);
        assert!(
            text_rect(
                &output,
                "Edit exceeds 256 KiB. The draft was left unchanged."
            )
            .is_some()
        );
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == original))
        );
        assert_eq!(std::fs::read_to_string(&full).unwrap(), original);
    }
    f.frame(vec![Event::Paste("合法的替换".into())], 1200.);
    assert!(f.view.has_unsaved_edits());
    let output = f.frame(vec![command(egui::Key::S)], 1200.);
    assert!(
        text_rect(
            &output,
            "Edit exceeds 256 KiB. The draft was left unchanged."
        )
        .is_none()
    );
    let until = Instant::now() + Duration::from_secs(8);
    while f.view.has_unsaved_edits() {
        f.frame(vec![], 1200.);
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read_to_string(&full).unwrap(), "合法的替换");
}

#[test]
fn direct_edit_marks_dirty_and_supports_cancel_save_or_discard_on_close() {
    let mut f = Fixture::new();
    let path = Path::new("settings.txt");
    let full = f.root.path().join(path);
    std::fs::write(&full, b"original\r\n").unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| file.data.is_some())
    });
    let input = f.editor(path, 1200.0);
    f.click(input.rect.left_top() + egui::vec2(14.0, 8.0), 1200.0);
    let input_id = input.id;
    f.frame(
        vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Text("updated\n".into()),
        ],
        1200.0,
    );
    assert_eq!(std::fs::read(&full).unwrap(), b"original\r\n");
    let close = f
        .ctx
        .read_response(egui::Id::new("project-document-close"))
        .unwrap()
        .rect;
    let output = f.frame(vec![Event::PointerGone], 1200.0);
    assert!(output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Circle(dot) if dot.center == close.center() && dot.fill == ai_terminal::chrome::TEXT)
    }));
    f.view
        .open_document(&f.ctx, &mut f.client, None, Path::new("package.json"));
    assert!(f.view.pin_document(&f.ctx, &f.client));
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "Save  Ctrl+S").is_none());
    assert!(f.view.has_unsaved_edits());
    f.view.suspend_tab_prompts();
    f.exit_review = Some(ExitSaveStatus::Pending);
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "Save file changes before quitting?").is_some());
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("package.json")
    );
    f.click(text_rect(&output, "Cancel").unwrap().center(), 1200.0);
    assert_eq!(f.exit_review, Some(ExitSaveStatus::Cancelled));
    assert!(f.view.has_unsaved_edits());

    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "settings.txt").unwrap().center(), 1200.0);
    let output = f.frame(vec![], 1200.0);
    let editor = f.ctx.read_response(input_id).unwrap();
    assert!(editor.rect.right() <= f.document_right + 1.0);
    assert!(
        editor.rect.top() < 180.0,
        "source edit starts below the workspace header"
    );
    assert!(text_rect(&output, "1").unwrap().right() < editor.rect.left());
    assert!(!f.view.close_document(&f.ctx, &mut f.client, None, false));
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    let heading = text_rect(&output, "Save file changes?").unwrap();
    let save = text_rect(&output, "Save").unwrap();
    let cancel = text_rect(&output, "Cancel").unwrap();
    assert!(
        save.top() - heading.bottom() < 90.0,
        "confirmation must stay compact"
    );
    assert!(
        save.center().x > cancel.center().x,
        "primary action is on the right"
    );
    f.click(cancel.center(), 1200.0);
    assert_eq!(std::fs::read(&full).unwrap(), b"original\r\n");
    assert!(!f.view.close_document(&f.ctx, &mut f.client, None, false));
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "Save").unwrap().center(), 1200.0);
    let deadline = Instant::now() + Duration::from_secs(8);
    while f.client.file.as_ref().is_some_and(|file| file.path == path) {
        f.frame(vec![], 1200.0);
        assert!(Instant::now() < deadline, "save-and-close did not complete");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(std::fs::read(&full).unwrap(), b"updated\r\n");

    f.view.open_document(&f.ctx, &mut f.client, None, path);
    f.frame(vec![], 1200.0);
    let input = f.editor(path, 1200.0);
    f.click(input.rect.left_top() + egui::vec2(14.0, 8.0), 1200.0);
    f.frame(vec![Event::Text("changed".into())], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(output.shapes.iter().any(|shape|
        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().contains("changed"))
    ), "reopened tab did not accept input: {input:?}");
    std::fs::write(&full, b"external\r\n").unwrap();
    assert!(!f.view.close_document(&f.ctx, &mut f.client, None, false));
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "Save").unwrap().center(), 1200.0);
    let deadline = Instant::now() + Duration::from_secs(8);
    let output = loop {
        let output = f.frame(vec![], 1200.0);
        if output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().contains("The file changed on disk"))
        }) {
            break output;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(f.client.file.as_ref().unwrap().path, path);
    f.click(text_rect(&output, "Don't save").unwrap().center(), 1200.0);
    assert_eq!(std::fs::read(&full).unwrap(), b"external\r\n");
    assert_ne!(f.client.file.as_ref().unwrap().path, path);
}

#[test]
fn markdown_source_aligns_fallback_glyphs_on_each_code_baseline() {
    use ai_terminal::i18n::Language;

    let mut fixture = Fixture::new();
    let path = Path::new("mixed.md");
    let source = "## 图片\n\n<img src=\"images/照片样式.jpg\" width=\"196\" alt=\"JPEG\">\n\n| 表情 ❤️ | 状态 |\n";
    std::fs::write(fixture.root.path().join(path), source).unwrap();
    fixture.files_open = false;
    i18n::apply(&fixture.ctx, Language::En);
    fixture
        .view
        .open_document(&fixture.ctx, &mut fixture.client, None, path);
    wait(&mut fixture.client, |client| {
        client.file.as_ref().is_some_and(|file| !file.loading)
    });
    fixture.frame(vec![], 1000.0);
    fixture.view.preview_mut().set_source(true);
    fixture.editor(path, 1000.0);

    for zoom in [1.0, 1.33, 1.5, 2.0] {
        fixture.ctx.set_zoom_factor(zoom);
        fixture.frame(vec![], 1000.0);
        let output = fixture.frame(vec![], 1000.0);
        let galley = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == source => Some(&text.galley),
                _ => None,
            })
            .expect("The source galley keeps the original text");
        let ppp = fixture.ctx.pixels_per_point();
        for (i, row) in galley.rows.iter().enumerate() {
            assert!(
                (row.pos.y - i as f32 * 19.0).abs() * ppp < 0.51,
                "row {i} at {ppp}: {:?}",
                row.pos
            );
            assert!((row.rect().bottom() - (i + 1) as f32 * 19.0).abs() * ppp < 0.51);
        }
        for (index, ascii, cjk) in [(0, '#', '图'), (2, '<', '照'), (4, '|', '表')] {
            let ink = galley.rows[index].visuals.mesh_bounds;
            let line = galley.rows[index].size.y;
            assert!(
                (ink.center().y - line * 0.5).abs() * ppp < 3.0,
                "Expected centered glyphs at {zoom}, row {index}: {ink:?} / {line}"
            );
            let row = &galley.rows[index];
            let ascii = row.glyphs.iter().find(|glyph| glyph.chr == ascii).unwrap();
            let cjk = row.glyphs.iter().find(|glyph| glyph.chr == cjk).unwrap();
            assert!(
                (ascii.pos.y - cjk.pos.y).abs() < 0.01,
                "Mixed baselines at {zoom}, source row {index}: {} vs {}",
                ascii.pos.y,
                cjk.pos.y
            );
        }
    }
}

#[test]
fn source_editor_highlights_only_the_focused_caret_line_and_keeps_syntax_colors() {
    let mut f = Fixture::new();
    let path = Path::new("package.json");
    let source = "{\n  \"name\": \"demo\",\n  \"enabled\": true\n}\n";
    let full = f.root.path().join(path);
    std::fs::write(&full, source).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.0);
    let output = f.frame(vec![], 1200.0);
    let line_one = text_rect(&output, "1").unwrap();
    let line_three = text_rect(&output, "3").unwrap();
    let caret = Pos2::new(editor.rect.left() + 2.0, line_one.center().y);
    f.click(caret, 1200.0);
    let row_right = f.document_right;
    let row_at = |output: &egui::FullOutput, y| {
        output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect)
                if rect.fill == ai_terminal::chrome::CODE_LINE
                    && rect.rect.right() >= row_right - 4.0
                    && shape.clip_rect.right() >= row_right - 4.0
                    && rect.rect.y_range().contains(y))
        })
    };
    let output = f.frame(
        vec![Event::PointerMoved(Pos2::new(
            caret.x + 250.0,
            line_three.center().y,
        ))],
        1200.0,
    );
    let row = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == ai_terminal::chrome::CODE_LINE => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert!(
        output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(r) if r.rect.width() == 1.0
                && (r.rect.top() - row.top()).abs() <= 0.5
                && (r.rect.bottom() - row.bottom()).abs() <= 0.5
                && r.rect.left() >= editor.rect.left() - 1.0
                && r.rect.left() < editor.rect.left() + 12.0
        )),
        "caret must be contained in the active row"
    );
    assert!(row_at(&output, line_one.center().y));
    assert!(!row_at(&output, line_three.center().y));
    assert!(output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.text() == source
                && text.galley.job.sections.iter().any(|section|
                    section.format.color != ai_terminal::chrome::TEXT))
    }));
    let output = f.frame(vec![Event::PointerGone], 1200.0);
    assert!(row_at(&output, line_one.center().y));
    assert!(!row_at(&output, line_three.center().y));

    for _ in 0..2 {
        f.frame(
            vec![Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            1200.0,
        );
    }
    let output = f.frame(vec![], 1200.0);
    assert!(row_at(&output, line_three.center().y));
    assert!(!row_at(&output, line_one.center().y));
    f.ctx.memory_mut(|memory| memory.surrender_focus(editor.id));
    let output = f.frame(vec![Event::PointerMoved(caret)], 1200.0);
    assert!(!row_at(&output, line_three.center().y));
    assert!(!row_at(&output, line_one.center().y));

    let refreshed = "{\n  \"name\": \"refreshed\"\n}\n";
    std::fs::write(full, refreshed).unwrap();
    f.client.reload_file();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let output = f.frame(vec![], 1200.0);
        if text_rect(&output, refreshed).is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "clean source editor did not reload"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn dense_json_stays_colored_in_both_paged_source_and_editor_layout() {
    let mut f = Fixture::new();
    let path = Path::new("package.json");
    let items = serde_json::to_string(&vec!["}\"["; 5_500]).unwrap();
    let source = format!("{{\n  \"items\": {items},\n  \"after\": true\n}}");
    assert!(items.len() > 20_000);
    std::fs::write(f.root.path().join(path), &source).unwrap();
    let page = ai_terminal::project_files::read_file(f.root.path(), path, || false).unwrap();
    let rows = &page.content.presentation.rows;
    assert!(rows.len() > 4);
    assert!(rows.iter().all(|r| !r.tokens.is_empty()));
    assert_eq!(
        rows[0].tokens[0].color,
        rows.last().unwrap().tokens[0].color
    );

    f.view.open_document(&f.ctx, &mut f.client, None, path);
    f.editor(path, 1200.);
    let output = f.frame(vec![], 1200.);
    let job = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == source => Some(&text.galley.job),
            _ => None,
        })
        .expect("editor laid out the entire source");
    let color = |at| {
        job.sections
            .iter()
            .find(|s| s.byte_range.contains(&egui::text::ByteIndex(at)))
            .unwrap()
            .format
            .color
    };
    assert!(job.sections.len() > 10_000);
    assert_eq!(color(0), color(source.len() - 1));
    assert_eq!(
        color(source.find("items").unwrap()),
        color(source.find("after").unwrap())
    );
    assert_ne!(color(source.find('}').unwrap()), color(0));
    assert_ne!(color(source.rfind(']').unwrap()), color(0));
}

#[test]
fn folded_source_keeps_nested_state_line_numbers_and_full_copy_and_save() {
    let mut f = Fixture::new();
    let path = Path::new("config.json");
    // More than 256 escaped spans on one line must not drop the outer folds.
    let source = "{\n  \"options\": {\n    \"values\": [\n      \"[示例 ❤️]\",\n      \"}\"\n    ]\n  },\n  \"enabled\": true\n}\n";
    let source = source.replace("示例", &r#"示例(\"}]\")"#.repeat(150));
    let source = source.replace(r#""}""#, &serde_json::to_string(&vec!["}"; 300]).unwrap());
    let source = source.as_str();
    let full = f.root.path().join(path);
    std::fs::write(&full, source).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 1200.0);
    let output = f.frame(vec![Event::PointerGone], 1200.0);
    let inner = editor.id.with(("fold", 2usize));
    let outer = editor.id.with(("fold", 1usize));
    assert!(text_rect(&output, "\u{eab4}").is_none());
    let button = f.ctx.read_response(inner).expect("fold arrow");
    let output = f.frame(vec![Event::PointerMoved(button.rect.center())], 1200.0);
    assert!(text_rect(&output, "\u{eab4}").is_some());
    for id in [inner, outer] {
        let button = f.ctx.read_response(id).expect("fold arrow");
        f.click(button.rect.center(), 1200.0);
        f.frame(vec![], 1200.0);
    }
    let output = f.frame(vec![Event::PointerGone], 1200.0);
    assert!(text_rect(&output, "\u{eab4}").is_none());
    assert!(text_rect(&output, "\u{eab6}").is_some());
    assert!(text_rect(&output, "3").is_none());
    assert!(f.ctx.read_response(inner).is_none());
    assert!(text_rect(&output, "8").is_some());
    assert!(text_rect(&output, "…").is_some());
    assert!(
        !f.view.has_unsaved_edits(),
        "folding does not dirty the file"
    );
    let command = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let output = f.frame(vec![command(egui::Key::A), Event::Copy], 1200.0);
    assert!(
        output.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == source)
        )
    );
    let button = f.ctx.read_response(outer).unwrap();
    f.click(button.rect.center(), 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "3").is_some());
    assert!(text_rect(&output, "4").is_none(), "nested fold survived");
    let last = text_rect(&output, "8").unwrap().center();
    f.click(
        egui::pos2(editor.interact_rect.right() - 30.0, last.y),
        1200.0,
    );
    f.frame(vec![Event::Text(" ".into())], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(
        text_rect(&output, "4").is_none(),
        "editing outside keeps the fold"
    );
    f.frame(vec![command(egui::Key::S)], 1200.0);
    let expected = source.replace("true\n", "true \n");
    let deadline = Instant::now() + Duration::from_secs(8);
    while !std::fs::read_to_string(&full).is_ok_and(|text| text == expected) {
        f.frame(vec![], 1200.0);
        assert!(
            Instant::now() < deadline,
            "saving did not preserve the hidden source"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let button = loop {
        f.frame(vec![], 1200.0);
        if let Some(button) = f.ctx.read_response(inner)
            && button.sense.senses_click()
        {
            break button;
        }
        assert!(
            Instant::now() < deadline,
            "fold control did not resume after saving"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    f.click(button.rect.center(), 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "4").is_some());
}

#[test]
fn document_scrollbar_expands_on_hover_and_keeps_its_gray_and_small_corners() {
    let mut f = Fixture::new();
    f.files_open = false;
    let path = Path::new("README.md");
    std::fs::write(f.root.path().join(path), "Example text\n\n".repeat(80)).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    let width = 1000.0;
    f.frame(vec![], width);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let thumb = |out: egui::FullOutput| {
        out.shapes
            .into_iter()
            .find_map(|entry| match entry.shape {
                egui::Shape::Rect(r)
                    if r.rect.right() >= width - 1.0
                        && r.rect.width() <= 12.0
                        && (45.0..550.0).contains(&r.rect.height()) =>
                {
                    Some(r)
                }
                _ => None,
            })
            .expect("document scrollbar")
    };
    for source in [true, false] {
        f.view.preview_mut().set_source(source);
        if source {
            f.editor(path, width);
        }
        let settle = |f: &mut Fixture, pos| {
            f.frame(vec![Event::PointerMoved(pos)], width);
            for _ in 0..16 {
                f.frame(vec![], width);
            }
            thumb(f.frame(vec![], width))
        };
        let body = egui::pos2(220.0, 200.0);
        let normal = settle(&mut f, body);
        assert_eq!(normal.rect.width(), 2.0, "idle width, source={source}");
        // The grab zone extends inward beyond the thin thumb.
        let pos = egui::pos2(normal.rect.right() - 5.0, normal.rect.center().y);
        let hovered = settle(&mut f, pos);
        assert!(hovered.rect.contains(pos));
        let held = thumb(f.frame(vec![button(pos, true)], width));
        let down = pos + egui::vec2(0.0, 48.0);
        let dragged = thumb(f.frame(vec![Event::PointerMoved(down)], width));
        f.frame(vec![button(down, false)], width);
        assert!(dragged.rect.top() > normal.rect.top() + 40.0);
        assert!(normal.fill.a() > 0 && normal.fill.a() < 200);
        let restored = settle(&mut f, body);
        assert_eq!(restored.rect.width(), normal.rect.width());
        assert_eq!(dragged.rect.width(), hovered.rect.width());
        for bar in [&normal, &hovered, &held, &dragged, &restored] {
            assert_eq!(bar.rect.right(), normal.rect.right());
            assert_eq!(bar.fill, normal.fill);
            assert_eq!(bar.corner_radius, egui::CornerRadius::same(1));
        }
    }
}

#[test]
fn markdown_pinned_rows_meet_the_editor_clip_during_fractional_scrolling() {
    let mut f = Fixture::new();
    f.files_open = false;
    // 107% application zoom on a 150% display.
    f.ctx.set_zoom_factor(1.07 * 1.5);
    let path = Path::new("CONTRIBUTING.md");
    let source = format!(
        "# 参与贡献\n\n{}## 反馈\n{}",
        "说明\n".repeat(3),
        "正文\n".repeat(60)
    );
    std::fs::write(f.root.path().join(path), &source).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 1200.0);
    f.view.preview_mut().set_source(true);
    let editor = f.editor(path, 1200.0);
    let pinned = |line: usize| editor.id.with(("pinned-heading", line));
    let mut saw_single = false;
    let mut saw_nested = false;
    for _ in 0..30 {
        let output = f.frame(
            vec![
                Event::PointerMoved(egui::pos2(280.0, 280.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0.0, -5.25),
                    modifiers: Modifiers::NONE,
                },
            ],
            1200.0,
        );
        let Some(first) = f.ctx.read_response(pinned(0)) else {
            continue;
        };
        let clip = output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                egui::Shape::Text(text) if text.galley.text() == source => Some(entry.clip_rect),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            first.rect.top(),
            clip.top(),
            "source leaks above the pinned heading"
        );
        if let Some(second) = f.ctx.read_response(pinned(5)) {
            assert_eq!(first.rect.bottom(), second.rect.top());
            saw_nested = true;
        } else {
            saw_single = true;
        }
    }
    assert!(saw_single && saw_nested);
}

#[test]
fn markdown_chapters_fold_and_jump_to_the_original_source() {
    let mut f = Fixture::new();
    let path = Path::new("src/manual.md");
    let _renderer = egui_term::TextRendererSession::new(&f.ctx);
    let start = "# 指南 🧪\n\n```md\n# Fenced sample\n```\n\n";
    let paragraph = "一段可以自动折行的 Markdown，包含中文、code 和彩色表情 👩🏽‍💻。".repeat(24);
    let prefix = format!("{start}{paragraph}\n{}", "Introduction.\n".repeat(35));
    let source = format!(
        "{prefix}## 使用 **说明**\n\n{}",
        "Instructions.\n".repeat(44)
    );
    let full = f.root.path().join(path);
    std::fs::write(&full, &source).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |client| {
        client.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 1200.0);
    f.view.preview_mut().set_source(true);
    let editor = f.editor(path, 1200.0);
    let output = f.frame(vec![], 1200.0);
    let text = text_rect(&output, &source).unwrap();
    assert!(
        text.right() <= f.document_right,
        "long Markdown rows {text:?} must fit the editor ending at {}",
        f.document_right
    );
    let first = text_rect(&output, "1").unwrap();
    let second = text_rect(&output, "2").unwrap();
    assert!((second.top() - first.top() - 19.0).abs() < 1.0);
    let paragraph = text_rect(&output, "7").unwrap();
    let following = text_rect(&output, "8").unwrap();
    assert!(following.top() - paragraph.top() > 3.0 * paragraph.height());

    let fold = f
        .ctx
        .read_response(editor.id.with(("fold", 0usize)))
        .unwrap();
    f.click(fold.rect.center(), 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "src").is_some());
    assert!(text_rect(&output, "manual.md").is_some());
    assert!(text_rect(&output, "3").is_none());

    let button = text_rect(&output, "# 指南 🧪").unwrap().center();
    assert!(
        output.shapes.iter().any(|entry| matches!(&entry.shape,
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default()
                && (mesh.calc_bounds().center().y - button.y).abs() <= 1.0
        )),
        "chapter breadcrumb should use native emoji"
    );
    let arrows = output
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Text(text)
                if text.galley.text() == "\u{eab6}"
                    && (text.visual_bounding_rect().center().y - button.y).abs() <= 1.0 =>
            {
                Some(text)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(arrows.len(), 2, "path and section use the same chevron");
    for arrow in arrows {
        assert_eq!(arrow.galley.job.sections[0].format.font_id.size, 16.0);
    }
    assert!(text_rect(&output, "\u{ea93}").is_some());
    f.click(button, 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "# Fenced sample").is_none());
    let target = text_rect(&output, "## 使用 说明").unwrap().center();
    f.click(target, 1200.0);

    let state = egui::text_edit::TextEditState::load(&f.ctx, editor.id).unwrap();
    assert_eq!(
        state.cursor.char_range().unwrap().primary.index,
        egui::text::CCursor::new(prefix.chars().count()).index
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let output = f.frame(vec![], 1200.0);
        if text_rect(&output, "## 使用 说明")
            .is_some_and(|label| (label.center().y - button.y).abs() < 1.0)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "section did not scroll into view"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = f.frame(vec![], 1200.0);
    let pinned = f
        .ctx
        .read_response(editor.id.with(("pinned-heading", 0usize)))
        .unwrap();
    assert!(text_rect(&output, "# 指南 🧪").is_some());
    let target_number = (prefix.lines().count() + 1).to_string();
    let target = text_rect(&output, &target_number).unwrap();
    assert!(
        target.top() >= pinned.rect.bottom() - 0.5,
        "jump target {target:?} is under {:?}",
        pinned.rect
    );
    assert!(pinned.rect.right() <= f.document_right);
    let copy = f.frame(
        vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Copy,
        ],
        1200.0,
    );
    assert!(
        copy.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == &source)
        )
    );
    f.click(pinned.rect.center(), 1200.0);
    f.frame(vec![], 1200.0);
    let state = egui::text_edit::TextEditState::load(&f.ctx, editor.id).unwrap();
    assert_eq!(
        state.cursor.char_range().unwrap().primary.index,
        egui::text::CCursor::new(0).index
    );
    assert!(!f.view.has_unsaved_edits());
    assert_eq!(std::fs::read_to_string(full).unwrap(), source);
}

#[test]
fn horizontal_scroll_keeps_line_numbers_in_place_and_home_reveals_the_caret() {
    let mut f = Fixture::new();
    f.session = Some("Terminal");
    f.files_open = false;
    let path = Path::new("long.rs");
    let text = format!("fn main() {{\n    // {}\n}}\n", "1234567890".repeat(60));
    std::fs::write(f.root.path().join(path), &text).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, 680.0);
    let output = f.frame(vec![], 680.0);
    let line = text_rect(&output, "2").unwrap();
    let left = text_rect(&output, &text).unwrap().left();
    f.click(Pos2::new(editor.rect.left() + 80.0, line.center().y), 680.0);
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for (k, scrolled) in [(egui::Key::End, true), (egui::Key::Home, false)] {
        f.frame(vec![key(k)], 680.0);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let output = f.frame(vec![], 680.0);
            assert!((text_rect(&output, "2").unwrap().left() - line.left()).abs() < 0.5);
            let current = text_rect(&output, &text).unwrap().left();
            if (scrolled && current < left - 2000.0) || (!scrolled && (current - left).abs() < 1.0)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Key {k:?} left source at {current}, expected start {left}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    f.frame(vec![key(egui::Key::End)], 680.0);
    let scrolled = text_rect(&f.frame(vec![], 680.0), &text).unwrap().left();
    assert!(scrolled < left - 2000.0);
    let session = f
        .ctx
        .read_response(egui::Id::new("project-session-tab"))
        .unwrap()
        .rect;
    f.click(session.center(), 680.0);
    let output = f.frame(vec![], 680.0);
    f.click(text_rect(&output, "long.rs").unwrap().center(), 680.0);
    f.editor(path, 680.0);
    let restored = text_rect(&f.frame(vec![], 680.0), &text).unwrap().left();
    assert!((restored - scrolled).abs() <= 1.0);
}

#[test]
fn markdown_preview_explains_unsaved_source_and_can_save_it() {
    saved_preview("notes.md");
}

#[test]
fn html_preview_explains_unsaved_source_and_can_save_it() {
    saved_preview("notes.html");
}

fn saved_preview(name: &str) {
    let mut f = Fixture::new();
    f.files_open = false;
    let path = Path::new(name);
    let full = f.root.path().join(path);
    std::fs::write(&full, "Original\n").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 930.0);
    f.view.preview_mut().set_source(true);
    let input = f.editor(path, 930.0);
    f.click(input.rect.left_top() + egui::vec2(0.5, 8.0), 930.0);
    f.frame(vec![Event::Text("New ".into())], 930.0);
    f.view.preview_mut().set_source(false);
    let output = f.frame(vec![], 930.0);
    let hint = "Preview shows the saved version. Press Ctrl+S to save the source and refresh.";
    assert!(text_rect(&output, hint).is_some());
    assert_eq!(std::fs::read_to_string(&full).unwrap(), "Original\n");
    f.frame(
        vec![Event::Key {
            key: egui::Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
        930.0,
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let output = f.frame(vec![], 930.0);
        let refreshed = if name.ends_with(".html") {
            f.client
                .file
                .as_ref()
                .and_then(|file| file.data.as_ref())
                .is_some_and(|data| data.html.is_some() && data.bytes == "New Original\n".len())
                && text_rect(&output, hint).is_none()
                && f.view.preview_mut().html_preview_status() == "starting"
        } else {
            text_rect(&output, "New Original").is_some()
        };
        if refreshed {
            assert!(text_rect(&output, hint).is_none());
            break;
        }
        assert!(
            Instant::now() < deadline,
            "saved preview did not refresh: {} {:?}",
            f.view.preview_mut().html_preview_status(),
            std::fs::read_to_string(&full)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(std::fs::read_to_string(full).unwrap(), "New Original\n");
}

#[test]
fn sources_keep_the_same_left_gutter_without_fold_controls() {
    let mut f = Fixture::new();
    let json = Path::new("config.json");
    let notes = Path::new("notes.md");
    std::fs::write(f.root.path().join(json), "{\n  \"enabled\": true\n}\n").unwrap();
    std::fs::write(f.root.path().join(notes), "# Notes\n").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, json);
    let editor = f.editor(json, 1200.0);
    assert!(
        f.ctx
            .read_response(editor.id.with(("fold", 0usize)))
            .is_some()
    );
    f.view.open_document(&f.ctx, &mut f.client, None, notes);
    wait(&mut f.client, |client| {
        client.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 1200.0);
    f.view.preview_mut().set_source(true);
    let plain = f.editor(notes, 1200.0);
    assert!(
        f.ctx
            .read_response(plain.id.with(("fold", 0usize)))
            .is_none()
    );
    assert_eq!(plain.rect.left(), editor.rect.left());
}

#[test]
fn escape_closes_the_current_image_preview() {
    close_image_with_escape(false);
}

#[test]
fn escape_and_close_in_one_frame_remove_the_image_only_once() {
    close_image_with_escape(true);
}

fn close_image_with_escape(click_close: bool) {
    let mut f = Fixture::new();
    f.session = click_close.then_some("Agent");
    let path = Path::new("wide.png");
    image::RgbaImage::from_pixel(160, 90, image::Rgba([31, 110, 182, 255]))
        .save(f.root.path().join(path))
        .unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file
            .as_ref()
            .and_then(|f| f.data.as_ref())
            .is_some_and(|d| d.image.is_some())
    });
    f.frame(vec![], 1200.0);
    let mut events = vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }];
    if click_close {
        let pos = f
            .ctx
            .read_response(egui::Id::new("project-document-close"))
            .unwrap()
            .rect
            .center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        f.frame(vec![Event::PointerMoved(pos), button(true)], 1200.);
        events.push(button(false));
    }
    f.frame(events, 1200.);
    assert!(f.client.file.is_none() && !f.view.has_documents());
}

#[test]
fn selecting_the_current_page_copies_long_lines_without_added_breaks() {
    let mut f = Fixture::new();
    let source = format!("{{\n  \"text\": \"{}\"\n}}\n", "测试".repeat(2500));
    std::fs::write(f.root.path().join("package.json"), &source).unwrap();
    f.client.open_file(Path::new("package.json"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| f.data.is_some())
    });
    // Direct FileClient opens are already pinned. Choose the original JSON for editing.
    f.frame(vec![], 1200.);
    f.view.preview_mut().set_source(true);
    let editor = f.editor(Path::new("package.json"), 1200.0);
    f.click(editor.rect.left_top() + egui::vec2(6.0, 8.0), 1200.0);
    let output = f.frame(
        vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers {
                    ctrl: true,
                    command: true,
                    ..Modifiers::NONE
                },
            },
            Event::Copy,
        ],
        1200.0,
    );
    assert!(
        output.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == &source)
        ),
        "select-all did not copy the source page"
    );
}

#[test]
fn file_title_context_menu_copies_the_full_path() {
    let mut f = Fixture::new();
    f.client.open_file(Path::new("src/app.rs"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| file.data.is_some())
    });
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    let title = text_rect(&output, "src/app.rs").unwrap().center();
    let pointer = |pos, button, pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    f.frame(
        vec![
            Event::PointerMoved(title),
            pointer(title, PointerButton::Secondary, true),
        ],
        1200.0,
    );
    f.frame(
        vec![pointer(title, PointerButton::Secondary, false)],
        1200.0,
    );
    let output = f.frame(vec![], 1200.0);
    let copy = text_rect(&output, "Copy full path").unwrap().center();
    f.frame(
        vec![
            Event::PointerMoved(copy),
            pointer(copy, PointerButton::Primary, true),
        ],
        1200.0,
    );
    let output = f.frame(vec![pointer(copy, PointerButton::Primary, false)], 1200.0);
    let full = f.client.root.as_ref().unwrap().join("src/app.rs");
    assert!(output.platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyText(path) if path == &full.to_string_lossy())
    ), "{:?}", output.platform_output.commands);
}

#[test]
fn one_preview_survives_hover_and_pins_only_on_double_click() {
    for (language, zoom) in [(Language::ZhCn, 1.0), (Language::En, 1.17)] {
        let mut f = Fixture::new();
        f.session = Some("Workspace");
        f.files_open = false;
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        let width = 1080.;
        let first = Path::new("package.json");
        let second = Path::new("src/app.rs");
        let third = Path::new("笔记.md");
        std::fs::write(f.root.path().join(third), "# Notes").unwrap();
        // Replace even a still-loading document. Its result must never win.
        f.view.open_document(&f.ctx, &mut f.client, None, first);
        f.view.open_document(&f.ctx, &mut f.client, None, second);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|file| file.data.is_some())
        });
        f.frame(vec![], width);
        let out = f.frame(vec![], width);
        let title = text_rect(&out, "app.rs").unwrap();
        assert!(text_rect(&out, "src").unwrap().top() > title.bottom());
        let session = f
            .ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect;
        assert!(text_rect(&out, "package.json").is_none());
        let pos = title.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![],
            vec![button(true)],
            vec![button(false)],
            vec![button(true)],
        ] {
            let frame = f.frame(events, width);
            assert_eq!(text_rect(&frame, "app.rs"), Some(title));
            assert_eq!(
                f.ctx
                    .read_response(egui::Id::new("project-session-tab"))
                    .unwrap()
                    .rect,
                session
            );
            assert!(f.view.preview_tab());
            assert!(!f.view.editing_document(&f.client));
            assert!(
                f.ctx
                    .read_response(egui::Id::new(("project-text-draft", f.root.path(), second)))
                    .is_none()
            );
        }
        f.frame(vec![button(false)], width);
        assert!(!f.view.preview_tab());
        let pinned = f.frame(vec![Event::PointerGone], width);
        assert_eq!(text_rect(&pinned, "src"), text_rect(&out, "src"));
        let editor = f.wait_for_editor(second, width);
        f.click(editor.rect.left_top() + egui::vec2(6., 6.), width);
        f.frame(vec![Event::Text("unsaved".into())], width);
        assert!(f.view.has_unsaved_edits());

        f.view.open_document(&f.ctx, &mut f.client, None, first);
        f.view.open_document(&f.ctx, &mut f.client, None, second);
        assert!(!f.view.preview_tab());
        f.view.open_document(&f.ctx, &mut f.client, None, third);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|file| file.data.is_some())
        });
        f.frame(vec![], width);
        let out = f.frame(vec![], width);
        assert!(text_rect(&out, "app.rs").is_some());
        assert!(text_rect(&out, "笔记.md").is_some());
        assert!(text_rect(&out, "package.json").is_none());
        assert!(f.view.preview_tab() && !f.view.preview_mut().controls().0);
        assert!(f.view.close_document(&f.ctx, &mut f.client, None, false));
        assert_eq!(f.client.file.as_ref().unwrap().path, second);
        assert!(f.view.has_unsaved_edits());
        assert!(!f.view.close_document(&f.ctx, &mut f.client, None, false));
        assert_eq!(
            std::fs::read_to_string(f.root.path().join(second)).unwrap(),
            "// 示例 ❤️\nfn main() {}\n"
        );
    }
}

#[test]
fn folder_click_loads_children_and_file_click_opens_a_document_preview() {
    let mut f = Fixture::new();
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    let src = text_rect(&output, "src").unwrap();
    f.click(src.center(), 1200.0);
    wait(&mut f.client, |c| {
        c.directories
            .get(Path::new("src"))
            .is_some_and(|s| s.data.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    let file = text_rect(&output, "app.rs").unwrap();
    f.click(file.center(), 1200.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "src/app.rs").is_some());
    f.editor(Path::new("src/app.rs"), 1200.0);
    assert_eq!(
        std::fs::read_to_string(f.root.path().join("src/app.rs")).unwrap(),
        "// 示例 ❤️\nfn main() {}\n"
    );
    let close = f
        .ctx
        .read_response(egui::Id::new("project-document-close"))
        .unwrap()
        .rect
        .center();
    f.click(close, 1200.0);
    assert!(f.client.file.is_none());
}

#[test]
fn a_folder_move_between_mouse_down_and_up_does_not_open_a_different_entry() {
    let mut f = Fixture::new();
    std::fs::create_dir(f.root.path().join("docs")).unwrap();
    std::fs::write(f.root.path().join("docs/readme.md"), "# Docs").unwrap();
    f.client.refresh();
    wait(&mut f.client, |c| {
        c.directories[Path::new("")]
            .data
            .as_ref()
            .is_some_and(|listing| {
                listing
                    .entries
                    .iter()
                    .any(|entry| entry.path == Path::new("docs"))
            })
    });

    f.frame(vec![], 900.0);
    let output = f.frame(vec![], 900.0);
    let pos = text_rect(&output, "src").unwrap().center();
    let mouse = |pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    f.frame(mouse(true), 900.0);
    // A newly loaded ancestor can insert rows above a pressed item.
    f.view.expand(Path::new("docs"), &mut f.client);
    wait(&mut f.client, |c| {
        c.directories[Path::new("docs")].data.is_some()
    });
    let output = f.frame(vec![], 900.0);
    assert!(
        text_rect(&output, "readme.md")
            .unwrap()
            .y_range()
            .contains(pos.y)
    );
    f.frame(mouse(false), 900.0);
    assert!(f.client.file.is_none());
}

#[test]
fn same_directory_session_switch_resets_tree_and_search_with_the_file_cache() {
    let mut f = Fixture::new();
    let src = Path::new("src");
    f.view.expand(src, &mut f.client);
    wait(&mut f.client, |client| {
        client.directories[src].data.is_some()
    });
    let out = f.frame(vec![], 1200.);
    assert!(text_rect(&out, "app.rs").is_some());
    let search = f
        .ctx
        .read_response(egui::Id::new("project-file-search-toggle"))
        .unwrap();
    f.click(search.rect.center(), 1200.);
    f.frame(vec![], 1200.);
    f.frame(vec![Event::Text("app".into())], 1200.);
    assert!(f.client.search_state().is_some());

    f.view.release_document(&f.ctx);
    f.client.set_root(None);
    f.client.set_root(Some(f.root.path()));
    f.frame(vec![], 1200.);
    wait(&mut f.client, |c| {
        c.directories[Path::new("")].data.is_some()
    });
    let out = f.frame(vec![], 1200.);
    assert!(
        f.ctx
            .read_response(egui::Id::new("project-file-search"))
            .is_none()
    );
    assert!(!project_ui::search_has_focus(&f.ctx));
    assert!(f.client.search_state().is_none());
    f.click(text_rect(&out, "src").unwrap().center(), 1200.);
    assert!(
        f.client.directories.contains_key(src),
        "first click should expand"
    );
    wait(&mut f.client, |client| {
        client.directories[src].data.is_some()
    });
    assert!(text_rect(&f.frame(vec![], 1200.), "app.rs").is_some());
}

#[test]
fn typing_a_file_search_opens_an_unexpanded_match_and_clear_restores_the_tree() {
    let mut f = Fixture::new();
    f.frame(vec![], 1200.0);
    f.frame(vec![], 1200.0);
    let search_id = egui::Id::new("project-file-search");
    let button_id = egui::Id::new("project-file-search-toggle");
    assert!(f.ctx.read_response(search_id).is_none());
    let button = f.ctx.read_response(button_id).unwrap().rect;
    f.click(button.center(), 1200.0);
    assert!(project_ui::search_has_focus(&f.ctx));
    f.frame(vec![], 1200.0);
    let search = f.ctx.read_response(search_id).unwrap().rect;
    assert!((f.ctx.content_rect().right() - 12.0 - search.right()).abs() < 1.0);
    f.frame(vec![Event::Text("APP.RS".into())], 1200.0);
    wait(&mut f.client, |c| {
        c.search_state().is_some_and(|s| s.result.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    let filled_search = f.ctx.read_response(search_id).unwrap().rect;
    assert!((filled_search.right() - search.right()).abs() < 1.0);
    assert!(!f.client.directories.contains_key(Path::new("src")));
    f.click(text_rect(&output, "app.rs").unwrap().center(), 1200.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );

    let search = f.ctx.read_response(search_id).unwrap().rect;
    f.click(search.center(), 1200.0);
    let output = f.frame(
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        1200.0,
    );
    assert!(f.client.search_state().is_none());
    assert!(text_rect(&output, "package.json").is_some());
    f.frame(vec![Event::Text("APP".into())], 1200.0);
    f.frame(vec![], 1200.0);
    let search = f.ctx.read_response(search_id).unwrap().rect;
    f.click(egui::pos2(search.right() - 14.0, search.center().y), 1200.0);
    assert!(f.client.search_state().is_none());
    assert!(project_ui::search_has_focus(&f.ctx));
    let button = f.ctx.read_response(button_id).unwrap().rect;
    f.click(button.center(), 1200.0);
    f.frame(vec![], 1200.0);
    assert!(f.ctx.read_response(search_id).is_none());
    assert!(!project_ui::search_has_focus(&f.ctx));
}
#[test]
fn selecting_a_folder_match_reveals_its_contents_in_the_tree() {
    let mut f = Fixture::new();
    let nested = f.root.path().join("src/nested");
    std::fs::create_dir_all(nested.join("target")).unwrap();
    for index in 0..60 {
        std::fs::create_dir(nested.join(format!("folder-{index:02}"))).unwrap();
    }
    std::fs::write(nested.join("target/child.txt"), "child").unwrap();
    f.client.open_file(Path::new("package.json"));
    f.frame(vec![], 1200.0);
    f.frame(vec![], 1200.0);
    let button = f
        .ctx
        .read_response(egui::Id::new("project-file-search-toggle"))
        .unwrap();
    f.click(button.rect.center(), 1200.0);
    f.frame(vec![Event::Text("src/nested/target".into())], 1200.0);
    wait(&mut f.client, |c| {
        c.search_state().is_some_and(|s| s.result.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    let target = text_rect(&output, "target").unwrap();
    assert_white_folder(&output, target, "\u{ea83}");
    f.click(target.center(), 1200.0);

    assert!(f.client.search_state().is_none());
    wait(&mut f.client, |c| {
        ["src", "src/nested", "src/nested/target"]
            .iter()
            .all(|path| {
                c.directories
                    .get(Path::new(path))
                    .is_some_and(|state| state.data.is_some())
            })
    });
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "target").is_some());
    assert!(text_rect(&output, "child.txt").is_some());
    assert!(!project_ui::search_has_focus(&f.ctx));
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("package.json")
    );
}

#[test]
fn narrow_project_panel_keeps_navigation_before_right_hand_actions() {
    let mut f = Fixture::new();
    let width = 1000.;
    let resize = |f: &mut Fixture, size: f32| {
        f.ctx
            .data_mut(|data| data.insert_persisted(egui::Id::new("project-panel-divider"), size));
        f.frame(vec![], width);
        f.frame(vec![], width)
    };
    let actions = |f: &Fixture| {
        [
            "project-file-search-toggle",
            "project-file-collapse-all",
            "project-panel-refresh",
            "project-panel-close",
        ]
        .map(|name| f.ctx.read_response(egui::Id::new(name)).is_some())
    };
    for (size, count) in [
        (240., 4),
        (210., 3),
        (170., 2),
        (130., 1),
        (112., 0),
        (70., 0),
    ] {
        let out = resize(&mut f, size);
        let files = text_rect(&out, "\u{ea83}").unwrap();
        let git = text_rect(&out, "\u{ec6f}").unwrap();
        assert!(
            files.left() >= f.document_right && files.right() < git.left() && git.right() <= width
        );
        assert_eq!(
            actions(&f),
            std::array::from_fn(|i| i < count),
            "panel width {size}"
        );
    }
    let out = resize(&mut f, 112.);
    f.click(text_rect(&out, "\u{ec6f}").unwrap().center(), width);
    assert!(f.git_open && !f.files_open);
    assert_eq!(actions(&f), [false; 4]);
    let out = resize(&mut f, 30.);
    assert!(text_rect(&out, "\u{ec6f}").is_some());
    assert_eq!(actions(&f), [false; 4]);
    let out = resize(&mut f, 130.);
    assert_eq!(actions(&f), [false, false, true, false]);
    f.click(text_rect(&out, "\u{ea83}").unwrap().center(), width);
    assert!(f.files_open && !f.git_open);
    resize(&mut f, 340.);
    assert_eq!(actions(&f), [true; 4]);
}

#[test]
fn panel_tabs_are_exclusive_and_the_files_entry_exists_outside_git() {
    let mut f = Fixture::new();
    f.frame(vec![], 1000.0);
    let search = f
        .ctx
        .read_response(egui::Id::new("project-file-search-toggle"))
        .unwrap();
    f.click(search.rect.center(), 1000.0);
    let output = f.frame(vec![Event::Text("APP.RS".into())], 1000.0);
    assert!(f.client.search_state().is_some());
    let git = text_rect(&output, "\u{ec6f} Git").unwrap();
    f.click(git.center(), 1000.0);
    assert!(f.git_open && !f.files_open);
    assert!(f.client.search_state().is_none());
    assert!(!project_ui::search_has_focus(&f.ctx));
    let output = f.frame(vec![], 1000.0);
    assert!(
        f.ctx
            .read_response(egui::Id::new("project-file-search-toggle"))
            .is_none()
    );
    let files = text_rect(&output, "\u{ea83} Files").unwrap();
    f.click(files.center(), 1000.0);
    assert!(f.files_open && !f.git_open);

    f.frame(vec![], 440.0);
    let output = f.frame(vec![], 440.0);
    let narrow_git = text_rect(&output, "\u{ec6f}").unwrap();
    let narrow_files = text_rect(&output, "\u{ea83}").unwrap();
    assert!((narrow_git.center().y - narrow_files.center().y).abs() < 1.0);
    f.click(narrow_git.center(), 440.0);
    assert!(f.git_open && !f.files_open);
    let output = f.frame(vec![], 440.0);
    let narrow_files = text_rect(&output, "\u{ea83}").unwrap();
    f.click(narrow_files.center(), 440.0);
    assert!(f.files_open && !f.git_open);

    let mut git_open = false;
    let mut files_open = false;
    let mut frame = |events| {
        f.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 500.0))),
                events,
                ..Default::default()
            },
            |ui| {
                ai_terminal::git_ui::header_with_files(
                    ui,
                    ai_terminal::git_ui::Header {
                        name: "Shell",
                        directory: f.root.path(),
                        scale: 1.0,
                        connection: None,
                    },
                    None,
                    &mut git_open,
                    &mut files_open,
                    None,
                );
            },
        )
    };
    frame(vec![]);
    let output = frame(vec![]);
    let icon = text_rect(&output, "\u{ea83}").unwrap();
    for pressed in [true, false] {
        frame(vec![
            Event::PointerMoved(icon.center()),
            Event::PointerButton {
                pos: icon.center(),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    assert!(files_open && !git_open);
}

#[test]
fn markdown_renders_code_switches_to_source_and_routes_only_safe_local_links() {
    let mut f = Fixture::new();
    let source = "# Preview title\n\n**Strong text**\n\n```json\n{\n  \"name\": \"demo\"\n}\n```\n\n[Local file](src/app.rs) [Blocked](javascript:alert)\n";
    std::fs::write(f.root.path().join("README.md"), source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "Preview title").is_some());
    assert!(output.shapes.iter().any(|s| matches!(
        &s.shape, egui::Shape::Text(t)
            if t.galley.text() == "Local file"
                && t.galley.job.sections[0].format.color == ai_terminal::chrome::WORKING
    )));
    assert!(
        text_rect(&output, "  \"name\": \"demo\"").is_some_and(|row| text_rect(&output, "{").is_some_and(|first| row.top()>first.top())),
        "fenced code must be rendered"
    );
    let id = egui::Id::new("document-preview-toggle");
    let action = f.ctx.read_response(id).unwrap().rect;
    assert_eq!(action.size(), egui::Vec2::splat(24.0));
    let glyph_size = |out: &egui::FullOutput, glyph: &str| {
        out.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == glyph => {
                    let rect = text.visual_bounding_rect();
                    assert!(rect.center().distance(action.center()) <= 1.0);
                    Some(rect.size())
                }
                _ => None,
            })
            .unwrap()
    };
    let source_icon = glyph_size(&output, "\u{eac4}");
    let encoding = text_rect(&output, &format!("UTF-8 · {} B", source.len())).unwrap();
    assert!(encoding.top() >= action.bottom());
    let hover = f.frame(vec![Event::PointerMoved(action.center())], 1200.0);
    assert!(f.ctx.read_response(id).unwrap().hovered());
    assert!(!hover.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.contains(action.center()) && r.rect.width() <= action.width()+2.0 && r.stroke.width > 0.0)));
    f.click(action.center(), 1200.0);
    f.editor(Path::new("README.md"), 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, source).is_some());
    assert_eq!(f.ctx.read_response(id).unwrap().rect, action);
    let preview_icon = glyph_size(&output, "\u{ea70}");
    assert!(
        // Allow for the different proportions of the two symbols while
        // keeping both clear of the edges of their shared 24 pt button.
        (13.0..=18.0).contains(&preview_icon.x)
            && preview_icon.y >= 8.0
            && source_icon.y >= 13.0
            && source_icon.x <= action.width() - 4.0,
        "{preview_icon:?}, {source_icon:?}"
    );
    f.click(action.center(), 1200.0);
    let output = f.frame(vec![], 1200.0);
    let blocked = text_rect(&output, "Blocked").unwrap();
    // Inline galleys include preceding horizontal layout space in their bounding box.
    f.click(
        egui::pos2(blocked.right() - 5.0, blocked.center().y),
        1200.0,
    );
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "This link is not supported.").is_some());
    assert!(
        !output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_)))
    );
    f.click(text_rect(&output, "Local file").unwrap().center(), 1200.0);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
    assert_eq!(
        std::fs::read_to_string(f.root.path().join("README.md")).unwrap(),
        source
    );
}

#[test]
fn preview_icons_switch_on_release_without_moving_or_pinning_the_tab() {
    let id = egui::Id::new("document-preview-toggle");
    for (language, zoom) in [(Language::ZhCn, 1.33), (Language::En, 1.14)] {
        let mut f = Fixture::new();
        f.session = Some("Agent");
        f.files_open = false;
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        let path = Path::new("README.md");
        std::fs::write(f.root.path().join(path), "# Title\n").unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| !s.loading)
        });
        let width = 680.;
        // Apply the new zoom before measuring the previous frame's response.
        f.frame(vec![], width);
        f.frame(vec![], width);
        let first = f.frame(vec![], width);
        let rect = f.ctx.read_response(id).unwrap().rect;
        let tab = text_rect(&first, "README.md").unwrap();
        for (source, glyph) in [(false, "\u{eac4}"), (true, "\u{ea70}")] {
            let pos = rect.center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let output = f.frame(vec![Event::PointerGone], width);
            let icon = text_rect(&output, glyph).unwrap();
            for events in [
                vec![Event::PointerMoved(pos)],
                vec![button(true)],
                vec![button(false)],
            ] {
                let out = f.frame(events, width);
                assert_eq!(f.ctx.read_response(id).unwrap().rect, rect);
                assert_eq!(text_rect(&out, glyph), Some(icon));
                assert_eq!(text_rect(&out, "README.md"), Some(tab));
                assert!(f.view.preview_tab());
                assert!(!f.view.editing_document(&f.client));
            }
            assert_eq!(f.view.preview_mut().controls().0, !source);
        }
        let out = f.frame(vec![Event::PointerGone], width);
        assert!(text_rect(&out, "\u{eac4}").is_some());
    }
}

#[test]
fn tabbed_markdown_switch_stays_in_the_navigation_row_when_editing_or_reading() {
    let mut f = Fixture::new();
    f.session = Some("Agent");
    f.files_open = false;
    let path = Path::new("src/guide.md");
    let source = "# A long heading that must leave room for the action\n\nBody\n";
    std::fs::write(f.root.path().join(path), source).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    let id = egui::Id::new("document-preview-toggle");
    for width in [1000.0, 285.0] {
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let action = f.ctx.read_response(id).unwrap().rect;
        let tab = f
            .ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect;
        assert!(action.top() >= tab.bottom());
        assert_eq!(action.size(), egui::Vec2::splat(24.0));
        assert!((f.document_right - action.right() - 8.0).abs() < 1.0);
        let encoding = text_rect(&output, &format!("UTF-8 · {} B", source.len())).unwrap();
        assert!((action.center().y - encoding.center().y).abs() <= 2.0);
        f.click(action.center(), width);
        f.editor(path, width);
        let output = f.frame(vec![], width);
        assert_eq!(f.ctx.read_response(id).unwrap().rect, action);
        let chevron = text_rect(&output, "\u{eab6}").unwrap();
        assert!((chevron.center().y - action.center().y).abs() <= 2.0);
        assert!(chevron.right() < action.left());
        assert!(text_rect(&output, "\u{ea70}").is_some());
        f.click(action.center(), width);
        f.frame(vec![], width);
        assert!(!f.view.preview_mut().controls().0);
    }
}

#[test]
fn tabbed_svg_shares_the_zoom_row_and_keeps_source_action_in_place() {
    let mut f = Fixture::new();
    f.session = Some("Agent");
    f.files_open = false;
    let path = Path::new("sample.svg");
    std::fs::write(f.root.path().join(path), r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="12" height="20"/></svg>"#).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    assert!(f.view.pin_document(&f.ctx, &f.client));
    f.view.preview_mut().set_source(false);
    let width = 480.0;
    f.frame(vec![], width);
    let output = f.frame(vec![], width);
    let id = egui::Id::new("document-preview-toggle");
    let action = f.ctx.read_response(id).unwrap().rect;
    let fit = f
        .ctx
        .read_response(egui::Id::new("image-fit"))
        .unwrap()
        .rect;
    assert_eq!(fit.center().y, action.center().y);
    assert!(fit.right() <= action.left());
    assert!(text_rect(&output, "100%").is_some());
    let data = f.client.file.as_ref().unwrap().data.clone().unwrap();
    assert_eq!(f.view.preview_mut().word_wrap(&data), None);
    f.click(action.center(), width);
    let editor = f.editor(path, width);
    f.frame(vec![alt_z()], width);
    assert_eq!(f.view.preview_mut().word_wrap(&data), Some(true));
    assert_eq!(f.ctx.read_response(id).unwrap().rect, action);
    f.click(editor.rect.left_top() + egui::vec2(0.5, 8.0), width);
    f.frame(vec![Event::Text(" ".into())], width);
    assert!(f.view.has_unsaved_edits());
    f.click(action.center(), width);
    let output = f.frame(vec![], width);
    let notice = text_rect(
        &output,
        "Preview shows the saved version. Press Ctrl+S to save the source and refresh.",
    )
    .unwrap();
    assert!(notice.top() >= action.bottom());
    assert_eq!(f.ctx.read_response(id).unwrap().rect, action);
    assert!(text_rect(&output, "100%").is_some());
    assert_eq!(
        f.ctx
            .read_response(egui::Id::new("image-fit"))
            .unwrap()
            .rect,
        fit
    );
}

#[test]
fn markdown_insets_stay_fixed_while_prose_reflows_and_nested_lists_indent() {
    let mut f = Fixture::new();
    f.files_open = false;
    let prose = "A long sample paragraph with mixed 中文 and English. ".repeat(10);
    let source = format!("> Quote\n\n- Parent\n  - Child\n\n{prose}\n\n");
    std::fs::write(f.root.path().join("README.md"), &source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for zoom in [1.0, 1.33] {
        f.ctx.set_zoom_factor(zoom);
        let mut narrow = 0.0;
        for width in [700.0, 1620.0] {
            f.frame(vec![], width);
            let output = f.frame(vec![], width);
            let quote = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == egui::Color32::from_gray(34)
                            && rect.rect.width() > 300.0 =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .unwrap();
            let paragraph = text_rect(&output, prose.trim()).unwrap();
            assert!((quote.left() - 52.0).abs() < 1.0, "{quote:?}");
            assert!(
                (f.document_right - quote.right() - 52.0).abs() < 1.0,
                "{quote:?} {}",
                f.document_right
            );
            assert!((paragraph.left() - quote.left()).abs() < 1.0);
            for (label, offset) in [("Parent", 40.0), ("Child", 80.0)] {
                let item = text_rect(&output, label).unwrap();
                assert!(
                    (item.left() - quote.left() - offset).abs() < 1.0,
                    "{label} {item:?}"
                );
            }
            if width == 700.0 {
                narrow = paragraph.height();
            } else {
                assert!(paragraph.height() < narrow);
            }
        }
    }
}

const TABLE_BG: egui::Color32 = egui::Color32::from_gray(13);

#[test]
fn markdown_grid_draws_each_edge_once_and_stripes_only_alternate_body_rows() {
    let mut f = Fixture::new();
    f.files_open = false;
    let source = "| 名称 | Command | Result |\n| :--- | :---: | ---: |\n| [Open](src/app.rs) | `test` | 1 |\n| Check | `build` | 22 |\n| Run | `run` | 333 |\n";
    std::fs::write(f.root.path().join("grid.md"), source).unwrap();
    f.client.open_file(Path::new("grid.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for (language, zoom) in [(Language::ZhCn, 1.0), (Language::En, 1.33)] {
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        for _ in 0..3 {
            f.frame(vec![], 960.0);
        }
        let output = f.frame(vec![], 960.0);
        let mut rows = Vec::new();
        let mut vertical = Vec::new();
        let mut horizontal = Vec::new();
        let stripe = egui::Color32::from_rgb(18, 20, 22);
        for shape in &output.shapes {
            match &shape.shape {
                egui::Shape::Rect(r) if [TABLE_BG, stripe].contains(&r.fill) => {
                    rows.push((r.rect, r.fill))
                }
                egui::Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } if stroke.color == egui::Color32::from_rgb(42, 45, 49) => {
                    assert!((stroke.width * f.ctx.pixels_per_point() - 1.0).abs() < 0.01);
                    if a.x == b.x {
                        vertical.push((*a, *b))
                    } else {
                        horizontal.push((*a, *b))
                    }
                }
                _ => {}
            }
        }
        assert_eq!(
            rows.iter().map(|r| r.1).collect::<Vec<_>>(),
            [TABLE_BG, TABLE_BG, stripe, TABLE_BG]
        );
        let bounds = rows[0].0.union(rows[3].0);
        assert_eq!(vertical.len(), 4);
        assert_eq!(horizontal.len(), 5);
        for (a, b) in &vertical {
            assert_eq!((a.y, b.y), (bounds.top(), bounds.bottom()));
        }
        for (a, b) in &horizontal {
            assert_eq!((a.x, b.x), (bounds.left(), bounds.right()));
        }
        for (index, [left, center, right]) in [
            ["名称", "Command", "Result"],
            ["Open", "test", "1"],
            ["Check", "build", "22"],
            ["Run", "run", "333"],
        ]
        .iter()
        .enumerate()
        {
            let [l, c, r] = [left, center, right].map(|name| text_rect(&output, name).unwrap());
            let row = rows[index].0;
            assert!(row.shrink(4.0).contains_rect(l.union(c).union(r)));
            assert!((c.center().x - (vertical[1].0.x + vertical[2].0.x) / 2.0).abs() < 2.0);
            assert!((l.left() - row.left() - 13.0).abs() < 1.5);
            assert!((r.right() - row.right() + 13.0).abs() < 1.5);
        }
    }
}

#[test]
fn markdown_html_header_is_centered_and_tables_wrap_without_raw_tags_or_page_overflow() {
    let mut f = Fixture::new();
    f.files_open = false;
    image::RgbaImage::from_pixel(160, 80, image::Rgba([30, 120, 210, 255]))
        .save(f.root.path().join("logo.png"))
        .unwrap();
    let description = "This table description must wrap within its own column instead of widening the entire document. ".repeat(3);
    let source = format!(
        "<div align='center'>\n\n<img src='logo.png' width='96'>\n\n# Doc title\n\n[Header file](src/app.rs)\n\n</div>\n\n| Icon | Description | Action |\n|---|---|:---:|\n| <img src='logo.png' width='32' height='32'> | {description} | [Cell link](src/app.rs) |\n\n[After table](src/app.rs)\n"
    );
    std::fs::write(f.root.path().join("README.md"), &source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for width in [700.0, 1100.0] {
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let heading = text_rect(&output, "Doc title").unwrap();
        assert!(
            (heading.center().x - width / 2.0).abs() < 4.0,
            "Centered heading at width {width}: {heading:?}"
        );
        let cell = text_rect(&output, description.trim()).unwrap();
        assert!(
            output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Rect(row)
                    if row.fill == TABLE_BG && row.rect.shrink(4.0).contains_rect(cell)
            )),
            "Row borders must remain outside wrapped text: {cell:?}"
        );
        let link = text_rect(&output, "Cell link").unwrap();
        assert!(
            (link.center().y - cell.center().y).abs() < 2.0,
            "Single-line cell must center in a wrapped row: {link:?}, {cell:?}"
        );
        assert!(
            cell.height() > 30.0 && cell.right() < width - 15.0,
            "Table cell must wrap: {cell:?}"
        );
        assert!(text_rect(&output, "<img src='logo.png' width='32' height='32'>").is_none());
        let manager = f.ctx.tex_manager();
        let manager = manager.read();
        let image_bounds: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Rect(rect) = &shape.shape
                    && let Some(brush) = &rect.brush
                    && manager
                        .meta(brush.fill_texture_id)
                        .is_some_and(|meta| meta.name.contains("-image-"))
                {
                    return Some(rect.rect);
                }
                if let egui::Shape::Mesh(mesh) = &shape.shape
                    && manager
                        .meta(mesh.texture_id)
                        .is_some_and(|meta| meta.name.contains("-image-"))
                {
                    Some(mesh.calc_bounds())
                } else {
                    None
                }
            })
            .collect();
        assert!(image_bounds.iter().any(|rect| (rect.width() - 96.0).abs() < 1.0 && (rect.height() - 48.0).abs() < 1.0), "Header image dimensions: {image_bounds:?}");
        assert!(image_bounds.iter().any(|rect| (rect.width() - 32.0).abs() < 1.0 && (rect.height() - 32.0).abs() < 1.0), "Table icon dimensions: {image_bounds:?}");
    }
    let output = f.frame(vec![], 1100.0);
    f.click(text_rect(&output, "Header file").unwrap().center(), 1100.0);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
    assert_eq!(
        std::fs::read_to_string(f.root.path().join("README.md")).unwrap(),
        source
    );
}

#[test]
fn compact_markdown_table_keeps_its_content_width_as_the_pane_resizes() {
    let mut f = Fixture::new();
    f.files_open = false;
    let source = "| Key | Value |\n| --- | --- |\n| 样例 | [Data file](src/app.rs) |\n";
    std::fs::write(f.root.path().join("README.md"), source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });

    let mut widths = Vec::new();
    for pane in [680.0, 1120.0] {
        f.frame(vec![], pane);
        let output = f.frame(vec![], pane);
        let header = text_rect(&output, "Value").unwrap();
        let body = text_rect(&output, "Data file").unwrap();
        let header_row = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(row)
                    if row.fill == TABLE_BG && row.rect.contains_rect(header) =>
                {
                    Some(row.rect)
                }
                _ => None,
            })
            .unwrap();
        assert!(
            (header.center().y - header_row.center().y).abs() < 2.0,
            "Header text must center vertically: {header:?}, {header_row:?}"
        );
        assert!(body.right() + 8.0 < header_row.right());
        assert!(header_row.width() < pane / 2.0, "{header_row:?}");
        widths.push(header_row.width());
    }
    assert!((widths[0] - widths[1]).abs() < 1.0, "{widths:?}");
    let output = f.frame(vec![], 1120.0);
    f.click(text_rect(&output, "Data file").unwrap().center(), 1120.0);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
}

#[test]
fn wide_markdown_table_scrolls_within_the_document_pane() {
    let mut f = Fixture::new();
    f.files_open = false;
    let cells = "| Column title ".repeat(12) + "|";
    let dividers = "| --- ".repeat(12) + "|";
    let body = cells.replacen("Column title", "`qodercn` / `qoderclicn`", 1);
    let document = format!("{cells}\n{dividers}\n{body}\n\nAfter the wide table.\n");
    std::fs::write(f.root.path().join("README.md"), document).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    let pane = 680.0;
    f.frame(vec![], pane);
    let output = f.frame(vec![], pane);
    let table_row = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(row) if row.fill == TABLE_BG => Some((row.rect, shape.clip_rect)),
            _ => None,
        })
        .unwrap();
    let first = text_rect(&output, "qodercn").unwrap();
    let second = text_rect(&output, "qoderclicn").unwrap();
    assert!(second.top() >= first.bottom());
    assert!(
        (first.height() - second.height()).abs() < 1.0,
        "Keep short commands intact"
    );
    assert!(table_row.0.right() > f.document_right);
    assert!(table_row.1.right() <= f.document_right);
    assert!(text_rect(&output, "After the wide table.").unwrap().right() < f.document_right);
}

#[test]
fn markdown_table_links_stay_clickable_after_scrolling() {
    let mut f = Fixture::new();
    f.files_open = false;
    let mut source = "| Name | Status |\n| --- | --- |\n".to_owned();
    for i in 0..80 {
        source.push_str(&format!("| [Entry {i}](src/app.rs) | OK |\n"));
    }
    std::fs::write(f.root.path().join("long.md"), source).unwrap();
    f.client.open_file(Path::new("long.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    let width = 860.0;
    f.frame(vec![], width);
    let first = text_rect(&f.frame(vec![], width), "Entry 0").unwrap();
    f.frame(
        vec![
            Event::PointerMoved(first.center()),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, -900.0),
                modifiers: Modifiers::NONE,
            },
        ],
        width,
    );
    for _ in 0..20 {
        f.frame(vec![], width);
    }
    let output = f.frame(vec![], width);
    assert!(text_rect(&output, "Entry 0").is_none());
    let target = (1..80)
        .filter_map(|i| text_rect(&output, &format!("Entry {i}")))
        .find(|r| (240.0..480.0).contains(&r.center().y))
        .unwrap();
    f.click(target.center(), width);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
}

#[test]
fn cross_file_fragments_reach_markdown_and_html_sections_after_tab_switch() {
    let mut f = Fixture::new();
    f.files_open = false;
    f.session = Some("Fixture");
    let index = Path::new("README.md");
    let md = Path::new("src/notes.md");
    let html = Path::new("page.html");
    let filler = "First paragraph\n\n".repeat(60);
    std::fs::write(
        f.root.path().join(index),
        "[Jump](src/notes.md#%E7%AC%AC%E4%BA%8C%E8%8A%82)",
    )
    .unwrap();
    std::fs::write(
        f.root.path().join(md),
        format!("{filler}## 第二节\n\n[Next page](../page.html#part2)"),
    )
    .unwrap();
    std::fs::write(
        f.root.path().join(html),
        format!(
            "{}<h2 id='part2'>Destination</h2>",
            "<p>Before</p>".repeat(60)
        ),
    )
    .unwrap();
    let width = 920.;
    for path in [html, index] {
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| s.data.is_some())
        });
        f.frame(vec![], width);
    }
    for (label, target, heading) in [("Jump", md, "第二节"), ("Next page", html, "Destination")]
    {
        let output = f.frame(vec![], width);
        f.click(text_rect(&output, label).unwrap().center(), width);
        assert_eq!(f.client.file.as_ref().unwrap().path, target);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| s.data.is_some())
        });
        for _ in 0..20 {
            f.frame(vec![], width);
        }
        let after = f.frame(vec![], width);
        if target == html {
            assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
            stop_html(&mut f, width);
            for _ in 0..20 {
                f.frame(vec![], width);
            }
        }
        let after = if target == html {
            f.frame(vec![], width)
        } else {
            after
        };
        let rect = text_rect(&after, heading).expect("linked heading");
        assert!(
            rect.top() >= 0. && rect.bottom() <= 720.,
            "{heading} should be visible: {rect:?}"
        );
    }
}

#[test]
fn markdown_centers_wrapped_lines_and_keeps_fallback_links_in_the_whole_pane() {
    let mut f = Fixture::new();
    f.files_open = false;
    let prose = "从这里继续对话。Center each wrapped line in a narrow window. ".repeat(3);
    let source = format!(
        "<div align=\"center\">\n\n{prose}\n\n\
        [![GitHub Release](https://example.invalid/missing)](https://example.org/latest)\n\
        [![License](https://example.invalid/also-missing)](src/app.rs)\n\n\
        </div>\n\n![Unavailable](https://example.invalid/unavailable.png)\n\n{}",
        "More content\n\n".repeat(50)
    );
    std::fs::write(f.root.path().join("README.md"), source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for (language, zoom) in [(Language::ZhCn, 1.0), (Language::En, 1.33)] {
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        for width in [390., 900.] {
            for _ in 0..3 {
                f.frame(vec![], width);
            }
            let output = f.frame(vec![], width);
            let text = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == prose.trim() => Some(t),
                    _ => None,
                })
                .expect("centered prose");
            assert!(text.galley.rows.len() > 1);
            for row in &text.galley.rows {
                let center = text.pos.x + row.rect().center().x;
                assert!(
                    (center - width / 2.).abs() < 1.,
                    "off-center: {center} / {width}"
                );
            }
            assert!(text_rect(&output, "Unavailable").is_some());
            let release = text_rect(&output, "GitHub Release").unwrap();
            let license = text_rect(&output, "License").unwrap();
            let pos = release.center();
            for pressed in [true, false] {
                let frame = f.frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    width,
                );
                assert_eq!(text_rect(&frame, "GitHub Release"), Some(release));
                assert_eq!(text_rect(&frame, "License"), Some(license));
                assert_eq!(frame.platform_output.commands.iter().any(|cmd|matches!(cmd,egui::OutputCommand::OpenUrl(url) if url.url=="https://example.org/latest")),!pressed);
            }
            let after = f.frame(vec![Event::PointerGone], width);
            assert_eq!(text_rect(&after, "GitHub Release"), Some(release));
        }
    }
    // An inline galley includes the preceding widgets in its bounding box.
    let license = text_rect(&f.frame(vec![], 900.), "License").unwrap();
    f.click(egui::pos2(license.right() - 5., license.center().y), 900.);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
}

#[test]
fn markdown_centered_navigation_scrolls_to_a_generated_section_anchor() {
    let mut f = Fixture::new();
    f.files_open = false;
    let source = format!(
        "<div align='center'>\n\n[Jump to end](#end)\n\n</div>\n\n# Start\n\n{}\n\n## End\n\nLast paragraph",
        "A paragraph with enough room to test scrolling.\n\n".repeat(50)
    );
    std::fs::write(f.root.path().join("README.md"), source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 900.0);
    let before = f.frame(vec![], 900.0);
    assert!(text_rect(&before, "End").is_none_or(|rect| rect.top() > 720.0));
    f.click(text_rect(&before, "Jump to end").unwrap().center(), 900.0);
    for _ in 0..8 {
        f.frame(vec![], 900.0);
    }
    let after = f.frame(vec![], 900.0);
    assert!(
        text_rect(&after, "End").unwrap().top() < 650.0,
        "A local section link must scroll the document"
    );
    assert!(
        !after
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
    );
}

#[test]
#[cfg(windows)]
fn markdown_inline_runs_share_the_prose_line() {
    let mut f = Fixture::new();
    f.files_open = false;
    let _renderer = egui_term::TextRendererSession::new(&f.ctx);
    let source = "正文 Ab `cargo check`、键帽 1️⃣、组合家庭 👨‍👩‍👧‍👦。对照 `❤︎` 和 ❤️ 的文本。";
    let path = Path::new("README.md");
    std::fs::write(f.root.path().join(path), source).unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for density in [1.0, 1.455, 1.5, 1.995, 2.0] {
        f.ctx.set_zoom_factor(density);
        f.frame(vec![], 1400.0);
        let output = f.frame(vec![], 1400.0);
        let baseline = |run: &str, ch: char| {
            output
                .shapes
                .iter()
                .find_map(|entry| {
                    let egui::Shape::Text(text) = &entry.shape else {
                        return None;
                    };
                    if text.galley.text() != run {
                        return None;
                    }
                    let row = &text.galley.rows[0];
                    let glyph = row.glyphs.iter().find(|glyph| glyph.chr == ch)?;
                    Some(text.pos.y + row.pos.y + glyph.pos.y)
                })
                .expect(run)
        };
        let line = baseline("正文 Ab ", 'A');
        for (run, ch) in [
            ("正文 Ab ", '正'),
            ("cargo check", 'c'),
            ("❤︎", '❤'),
            (" 和 ❤️ 的文本。", '和'),
        ] {
            assert!(
                (baseline(run, ch) - line).abs() * density <= 0.5,
                "{run} at {density}"
            );
        }
        let center = text_rect(&output, "正文 Ab ").unwrap().center().y;
        let mut count = 0;
        for entry in &output.shapes {
            if let egui::Shape::Mesh(mesh) = &entry.shape
                && mesh.texture_id != egui::TextureId::default()
            {
                assert!(
                    (mesh.calc_bounds().center().y - center).abs() * density <= 0.5,
                    "Emoji shifted by the text leading at {density}"
                );
                count += 1;
            }
        }
        assert_eq!(count, 3, "Keycap, family and color heart only");
    }
}

#[test]
#[cfg(windows)]
fn markdown_prose_headings_and_tables_use_native_color_emoji() {
    let mut f = Fixture::new();
    f.files_open = false;
    let _renderer = egui_term::TextRendererSession::new(&f.ctx);
    let source =
        "# Heading 🧠\n\nParagraph 📋\n\n| Title |\n| --- |\n| Cell 👩🏽‍💻 |\n\nMath $E=mc^2$.\n";
    let path = Path::new("README.md");
    std::fs::write(f.root.path().join(path), source).unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 900.0);
    let output = f.frame(vec![], 900.0);
    let color_glyphs = output
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                Some(mesh.calc_bounds())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    for label in ["Heading 🧠", "Paragraph 📋", "Cell 👩🏽‍💻"] {
        let rect = text_rect(&output, label).expect(label);
        assert_eq!(
            color_glyphs
                .iter()
                .filter(|glyph| glyph.intersects(rect))
                .count(),
            1,
            "Expected one native glyph for the full emoji in {label}"
        );
    }
    assert!(text_rect(&output, "Math $E=mc^2$.").is_none());
    let label = text_rect(&output, "Math ").expect("the prose surrounding the formula is retained");
    let math_rects: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Rect(shape) if shape.fill_texture_id() != egui::TextureId::default() => {
                Some(shape.rect)
            }
            _ => None,
        })
        .collect();
    assert!(
        math_rects
            .iter()
            .any(|rect| rect.left() >= label.right() - 1.0
                && rect.center().y >= label.top()
                && rect.center().y <= label.bottom() + 8.0),
        "The native inline math picture must share the prose row: label {label:?}, images {math_rects:?}"
    );
    f.view.preview_mut().set_source(true);
    f.editor(path, 900.0);
    let source_view = f.frame(vec![], 900.0);
    assert!(text_rect(&source_view, source).is_some());
    assert_eq!(
        std::fs::read_to_string(f.root.path().join(path)).unwrap(),
        source
    );
}

#[test]
fn refreshing_and_reopening_a_markdown_page_keep_its_reading_position() {
    let mut f = Fixture::new();
    f.files_open = false;
    let path = Path::new("README.md");
    let source = (0..80)
        .map(|i| format!("Reading paragraph {i}\n\n"))
        .collect::<String>();
    std::fs::write(f.root.path().join(path), &source).unwrap();
    f.client.open_file(path);
    let loaded = |c: &FileClient| c.file.as_ref().is_some_and(|file| !file.loading);
    wait(&mut f.client, loaded);
    let output = f.frame(vec![], 900.0);
    let top = text_rect(&output, "Reading paragraph 0").unwrap();
    f.frame(
        vec![
            Event::PointerMoved(egui::pos2(300.0, 350.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, -650.0),
                modifiers: Modifiers::NONE,
            },
        ],
        900.0,
    );
    let mut scrolled = f.frame(vec![], 900.0);
    for _ in 0..10 {
        scrolled = f.frame(vec![], 900.0);
    }
    let (marker, before) = (1..80)
        .find_map(|i| {
            let text = format!("Reading paragraph {i}");
            let rect = text_rect(&scrolled, &text)?;
            (rect.center().y > 180.0 && rect.center().y < 490.0).then_some((text, rect))
        })
        .expect("scrolled paragraph must be visible");
    assert!(
        text_rect(&scrolled, "Reading paragraph 0")
            .is_none_or(|rect| rect.top() < top.top() - 50.0)
    );
    std::fs::write(f.root.path().join(path), source + "\nFresh content\n").unwrap();
    f.client.refresh_on_focus(false);
    wait(&mut f.client, loaded);
    let refreshed = f.frame(vec![], 900.0);
    let after = text_rect(&refreshed, &marker).expect("reading position survived refresh");
    assert!(
        (before.top() - after.top()).abs() < 8.0,
        "{before:?} -> {after:?}"
    );

    let file = f.client.take_bookmark().unwrap();
    let view = f.view.preview_mut().take_bookmark(&f.ctx, path).unwrap();
    f.client.restore_bookmark(file);
    f.view.preview_mut().restore_bookmark(view);
    f.frame(vec![], 900.0);
    wait(&mut f.client, loaded);
    let reopened = f.frame(vec![], 900.0);
    let restored = text_rect(&reopened, &marker).expect("reading position survived reopening");
    assert!((after.top() - restored.top()).abs() < 8.0);
}

#[test]
fn markdown_without_a_rendered_preview_shows_source_without_a_preview_button() {
    let mut f = Fixture::new();
    f.files_open = false;
    let path = Path::new("nested.md");
    let source = format!("# Actual source\n\n{}deep\n", "> ".repeat(40));
    std::fs::write(f.root.path().join(path), &source).unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    let document = f.client.file.as_ref().unwrap().data.as_ref().unwrap();
    assert!(document.markdown.is_none());
    f.editor(path, 900.0);
    let output = f.frame(vec![], 900.0);
    assert!(text_rect(&output, "Source").is_some());
    assert!(text_rect(&output, "Preview").is_none());
    assert!(text_rect(&output, &source).is_some());
    assert!(text_rect(&output, "This content exceeds the Markdown preview limits.").is_some());
}

#[test]
fn markdown_code_blocks_share_reading_width_keep_gaps_and_copy_raw_emoji_and_tabs() {
    let mut f = Fixture::new();
    f.files_open = false;
    let _renderer = egui_term::TextRendererSession::new(&f.ctx);
    let short = "ai-terminal-cli instance info --json\nai-terminal-cli session list --json\nai-terminal-cli session rename current --name '主协调' --json";
    let long = format!(
        "$r = ai-terminal-cli session create --name '前端 ✨ 👩🏽‍💻' --directory $PWD.Path --json {}\n\tif (-not $r.ok) {{ throw $r.error.message }}\nai-terminal-cli session run $r.result.results[0].id --agent codex",
        " --argument=value".repeat(25)
    );
    let source = format!(
        "Before code\n\n```powershell\n{short}\n```\n\nBetween blocks\n\n```powershell\n{long}\n```\n\nAfter code\n\n{}",
        "Scrollable content.\n\n".repeat(24)
    );
    std::fs::write(f.root.path().join("README.md"), &source).unwrap();
    f.client.open_file(Path::new("README.md"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    for (width, zoom) in [(800.0, 1.0), (1400.0, 1.0), (1200.0, 1.33)] {
        f.ctx.set_zoom_factor(zoom);
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let blocks: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == egui::Color32::from_rgb(36, 36, 33)
                        && rect.rect.width() > 250.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(blocks.len(), 2);
        assert!(
            (blocks[0].width() - blocks[1].width()).abs() < 1.0
                && (blocks[0].left() - blocks[1].left()).abs() < 1.0,
            "Code blocks must use the same reading width: {blocks:?}"
        );
        let before = text_rect(&output, "Before code").unwrap();
        let mut rows = short.lines();
        let first = text_rect(&output, rows.next().unwrap()).unwrap();
        let second = text_rect(&output, rows.next().unwrap()).unwrap();
        let ppp = f.ctx.pixels_per_point();
        assert!(((second.top() - first.top()) * ppp - (19.0 * ppp).round()).abs() <= 1.0);
        let between = text_rect(&output, "Between blocks").unwrap();
        let after = text_rect(&output, "After code").unwrap();
        assert!(blocks[0].top() - before.bottom() >= 10.0);
        assert!(between.top() - blocks[0].bottom() >= 10.0);
        assert!(blocks[1].top() - between.bottom() >= 10.0);
        assert!(after.top() - blocks[1].bottom() >= 10.0);
        let copies: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Copy" => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(copies.len(), 2);
        for (block, button) in blocks.iter().zip(&copies) {
            assert!(
                block.right() - button.right() < 30.0 && block.contains_rect(*button),
                "Copy stays in the right header: {block:?} {button:?}"
            );
        }
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())), "Code emoji must use the native bitmap path");
    }
    f.ctx.set_zoom_factor(1.0);
    f.frame(vec![], 1000.0);
    f.frame(
        vec![
            Event::PointerMoved(egui::pos2(300.0, 320.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, -92.0),
                modifiers: Modifiers::NONE,
            },
        ],
        1000.0,
    );
    // Let pending wheel animation settle before measuring pointer interaction.
    for _ in 0..40 {
        f.frame(vec![], 1000.0);
    }
    let output = f.frame(vec![], 1000.0);
    let copy = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Copy" => {
                Some(text.galley.rect.translate(text.pos.to_vec2()).center())
            }
            _ => None,
        })
        .nth(1)
        .unwrap();
    let pointer = |pressed| Event::PointerButton {
        pos: copy,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let first_line = long.lines().next().unwrap();
    let initial = text_rect(&output, first_line).unwrap();
    let after = text_rect(&output, "After code").unwrap();
    let pressed = f.frame(vec![Event::PointerMoved(copy), pointer(true)], 1000.0);
    let copied = f.frame(vec![pointer(false)], 1000.0);
    let feedback = f.frame(vec![], 1000.0);
    for frame in [&pressed, &copied, &feedback] {
        assert_eq!(
            text_rect(frame, first_line),
            Some(initial),
            "code moved after the click"
        );
        assert_eq!(
            text_rect(frame, "After code"),
            Some(after),
            "prose moved after the click"
        );
    }
    let copied_position = text_rect(&feedback, "Copied").unwrap().center();
    assert!(
        copied_position.distance(copy) <= 1.0,
        "copy at {copy:?}; feedback at {copied_position:?}"
    );
    assert!(
        copied.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(value) if value == &long)
        ),
        "Copy must preserve tabs and the original Unicode text"
    );
    let pointer = egui::pos2(initial.left() + 30.0, initial.center().y);
    f.frame(
        vec![
            Event::PointerMoved(pointer),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(-400.0, 0.0),
                modifiers: Modifiers::NONE,
            },
        ],
        1000.0,
    );
    for _ in 0..8 {
        f.frame(vec![], 1000.0);
    }
    let scrolled = f.frame(vec![], 1000.0);
    assert!(
        text_rect(&scrolled, first_line).unwrap().left() < initial.left() - 30.0,
        "Long code lines must remain reachable by horizontal scrolling"
    );
    assert_eq!(
        std::fs::read_to_string(f.root.path().join("README.md")).unwrap(),
        source
    );
}

fn image_bounds(f: &Fixture, output: &egui::FullOutput) -> (Rect, Rect) {
    let manager = f.ctx.tex_manager();
    let manager = manager.read();
    output
        .shapes
        .iter()
        .find_map(|shape| {
            if let egui::Shape::Mesh(mesh) = &shape.shape
                && manager
                    .meta(mesh.texture_id)
                    .is_some_and(|meta| meta.name == "project-image")
            {
                Some((mesh.calc_bounds(), shape.clip_rect))
            } else {
                None
            }
        })
        .expect("The loaded image must be drawn")
}

#[test]
fn image_toolbar_zooms_from_fit_and_reports_physical_size_without_moving_controls() {
    let mut f = Fixture::new();
    f.files_open = false;
    f.session = Some("Agent");
    let path = Path::new("portrait.png");
    image::RgbaImage::from_pixel(390, 844, image::Rgba([30, 120, 210, 255]))
        .save(f.root.path().join(path))
        .unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    let controls = |f: &Fixture| {
        [
            "image-zoom-out",
            "image-original",
            "image-zoom-in",
            "image-fit",
        ]
        .map(|id| f.ctx.read_response(egui::Id::new(id)).unwrap().rect)
    };
    for width in [160., 330., 821.] {
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let rects = controls(&f);
        assert!(rects[0].left() >= 0. && rects[3].right() <= f.document_right);
        for pair in rects.windows(2) {
            assert!(pair[0].right() <= pair[1].left());
            assert_eq!(pair[0].center().y, pair[1].center().y);
        }
        let (image, _) = image_bounds(&f, &output);
        let fit = image.height() * f.ctx.pixels_per_point() / 844.;
        assert!(fit < 0.8);
        assert!(text_rect(&output, &format!("{:.0}%", fit * 100.)).is_some());
        f.click(rects[0].center(), width);
        let output = f.frame(vec![], width);
        assert!((image_bounds(&f, &output).0.height() - image.height() / 1.25).abs() < 0.1);
        assert_eq!(rects, controls(&f));
        f.click(rects[1].center(), width);
        let output = f.frame(vec![], width);
        assert!(text_rect(&output, "100%").is_some());
        assert!((image_bounds(&f, &output).0.height() - 844.).abs() < 0.1);
        f.click(rects[3].center(), width);
        f.frame(vec![], width);
        assert_eq!(f.view.preview_mut().controls().1, None);
        f.click(rects[2].center(), width);
        let output = f.frame(vec![], width);
        assert!((image_bounds(&f, &output).0.height() - image.height() * 1.25).abs() < 0.1);
        f.click(rects[3].center(), width);
    }
}

#[test]
fn image_controls_and_text_page_buttons_remain_inside_the_read_only_view() {
    let mut f = Fixture::new();
    image::RgbaImage::from_pixel(16, 8, image::Rgba([10, 100, 210, 128]))
        .save(f.root.path().join("image.png"))
        .unwrap();
    f.client.open_file(Path::new("image.png"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    f.frame(vec![], 1200.0);
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "\u{eb4c}").is_some());
    assert!(text_rect(&output, "100%").is_some());
    assert!(text_rect(&output, "Read only").is_some());
    for (width, zoom) in [(800.0, 1.0), (1200.0, 1.33), (1600.0, 2.0)] {
        f.ctx.set_zoom_factor(zoom);
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let image = image_bounds(&f, &output);
        for edge in [image.0.left(), image.0.top()] {
            let px = edge * f.ctx.pixels_per_point();
            assert!((px - px.round()).abs() < 0.001);
        }
        assert!((image.0.width() * f.ctx.pixels_per_point() - 16.).abs() < 0.001);
        assert!(
            (image.0.center().x - image.1.center().x).abs() < 1.0,
            "Image must be centered horizontally"
        );
        assert!(
            (image.0.center().y - image.1.center().y).abs() < 1.0,
            "Image must be centered vertically"
        );
    }
    f.ctx.set_zoom_factor(1.0);
    std::fs::write(f.root.path().join("large.txt"), "row\n".repeat(20_004)).unwrap();
    f.client.open_file(Path::new("large.txt"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    let output = f.frame(vec![], 1200.0);
    f.click(text_rect(&output, "Next").unwrap().center(), 1200.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    let output = f.frame(vec![], 1200.0);
    assert_eq!(
        f.client
            .file
            .as_ref()
            .unwrap()
            .data
            .as_ref()
            .unwrap()
            .content
            .lines[0]
            .new,
        Some(20_001)
    );
    f.click(text_rect(&output, "Previous").unwrap().center(), 1200.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| !s.loading)
    });
    assert_eq!(
        f.client
            .file
            .as_ref()
            .unwrap()
            .data
            .as_ref()
            .unwrap()
            .page
            .cursor
            .offset,
        0
    );
}

#[test]
fn ignored_rows_mute_names_and_keep_icons_and_preview_access() {
    let mut f = Fixture::new();
    let git = ai_terminal::discovery::CliSearch::current().git().unwrap();
    assert!(
        std::process::Command::new(git)
            .args(["init", "-q"])
            .current_dir(f.root.path())
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(f.root.path().join(".gitignore"), "src/\n").unwrap();
    std::fs::write(f.root.path().join("base.rs"), "// Fixture").unwrap();
    f.client.refresh();
    wait(&mut f.client, |c| !c.directories[Path::new("")].loading);
    let output = f.frame(vec![], 1200.0);
    fn color(output: &egui::FullOutput, name: &str) -> egui::Color32 {
        fn find(shape: &egui::Shape, name: &str) -> Option<egui::Color32> {
            match shape {
                egui::Shape::Text(text) if text.galley.job.text == name => {
                    Some(text.galley.job.sections[0].format.color)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, name)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, name))
            .unwrap()
    }
    assert_eq!(color(&output, "src"), ai_terminal::chrome::SECONDARY);
    assert_ne!(color(&output, "src"), color(&output, "package.json"));
    assert_white_folder(&output, text_rect(&output, "src").unwrap(), "\u{ea83}");
    f.click(text_rect(&output, "src").unwrap().center(), 1200.0);
    wait(&mut f.client, |c| {
        c.directories
            .get(Path::new("src"))
            .is_some_and(|s| s.data.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    assert_white_folder(&output, text_rect(&output, "src").unwrap(), "\u{eaf7}");
    assert_eq!(color(&output, "app.rs"), ai_terminal::chrome::SECONDARY);
    let icon_signature = |name| {
        let label = text_rect(&output, name).unwrap();
        let text = file_icon_before(&output, label).unwrap();
        let format = &text.galley.job.sections[0].format;
        assert_eq!(
            format.color,
            ai_terminal::file_icons::icon(name, false).color
        );
        assert!(text.visual_bounding_rect().is_positive());
        (&text.galley.job.text, format.color)
    };
    assert_eq!(icon_signature("app.rs"), icon_signature("base.rs"));
    f.click(text_rect(&output, "app.rs").unwrap().center(), 1200.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    let output = f.frame(vec![], 1200.0);
    assert!(text_rect(&output, "src/app.rs").is_some());
    f.editor(Path::new("src/app.rs"), 1200.0);
}
#[test]
fn file_toolbar_buttons_share_the_search_hover_surface() {
    let mut f = Fixture::new();
    f.frame(vec![], 900.0);
    f.frame(vec![], 900.0);
    let mut search_radius = None;
    for name in [
        "project-file-search-toggle",
        "project-file-collapse-all",
        "project-panel-refresh",
        "project-panel-close",
    ] {
        let id = egui::Id::new(name);
        let response = f.ctx.read_response(id).unwrap();
        assert_eq!(
            response.rect.size(),
            egui::Vec2::splat(ai_terminal::chrome::CONTROL)
        );
        let output = f.frame(vec![Event::PointerMoved(response.rect.center())], 900.0);
        let hovered = f.ctx.read_response(id).unwrap();
        assert!(hovered.hovered(), "{name} did not receive hover");
        let background = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.rect == hovered.rect
                        && rect.fill == ai_terminal::chrome::TOOL_HOVER =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} did not paint the toolbar hover fill"));
        assert_eq!(background.stroke.width, 0.0);
        let radius = search_radius.get_or_insert(background.corner_radius);
        assert_eq!(
            *radius, background.corner_radius,
            "{name} uses a different radius"
        );
    }
}

#[test]
fn files_use_shared_type_icons_and_inherited_font_without_scaling_a_painted_layer() {
    let mut f = Fixture::new();
    for zoom in [0.71, 1.0, 1.5, 2.0] {
        f.ctx.set_zoom_factor(zoom);
        f.frame(vec![], 520.0);
        let output = f.frame(vec![], 520.0);
        let root_name = f.root.path().file_name().unwrap().to_string_lossy();
        assert!(
            text_rect(&output, &root_name).is_none(),
            "The panel repeats the project name"
        );
        let tabs = text_rect(&output, "\u{ea83} Files")
            .or_else(|| text_rect(&output, "\u{ea83}"))
            .unwrap();
        let collapse = text_rect(&output, "\u{eaf5}").unwrap();
        let refresh = text_rect(&output, "\u{eb37}").unwrap();
        let close = text_rect(&output, "\u{ea76}").unwrap();
        assert!((tabs.center().y - collapse.center().y).abs() < 2.0);
        assert!((collapse.center().y - refresh.center().y).abs() < 2.0);
        assert!((refresh.center().y - close.center().y).abs() < 2.0);
        let search = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle)
                    if circle.stroke.color == egui::Color32::from_gray(210) =>
                {
                    Some(circle)
                }
                _ => None,
            })
            .unwrap();
        let search_center = search.center;
        let button_half = ai_terminal::chrome::CONTROL * 0.5;
        assert!((tabs.center().y - search_center.y).abs() < 3.0);
        assert!(
            tabs.right() <= search_center.x - button_half
                && search_center.x + button_half <= collapse.left()
                && collapse.right() <= refresh.left()
                && refresh.right() <= close.left(),
            "zoom {zoom}: tabs={tabs:?} search={search_center:?} collapse={collapse:?} refresh={refresh:?} close={close:?}"
        );
        assert!(
            f.ctx
                .read_response(egui::Id::new("project-file-search"))
                .is_none()
        );
        f.click(search_center, 520.0);
        let output = f.frame(vec![], 520.0);
        let search = f
            .ctx
            .read_response(egui::Id::new("project-file-search"))
            .unwrap()
            .rect;
        let tree = text_rect(&output, "src").unwrap();
        assert!(search.top() > tabs.bottom() && search.bottom() <= tree.top());
        assert!(tree.top() - search.bottom() < 20.0);
        let texts = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    Some(t)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let file = texts
            .iter()
            .find(|t| t.galley.job.text == "package.json")
            .unwrap();
        let file_rect = text_rect(&output, "package.json").unwrap();
        let icon = file_icon_before(&output, file_rect).expect("Seti glyph beside tree label");
        let file_size = file.galley.job.sections[0].format.font_id.size;
        let icon_size = icon.galley.job.sections[0].format.font_id.size;
        assert!((icon_size - file_size * 1.5).abs() < 1.0);
        assert!(icon.visual_bounding_rect().width() > file_size * 0.5);
        assert!(
            text_rect(&output, "\u{ec6f} Git")
                .or_else(|| text_rect(&output, "\u{ec6f}"))
                .unwrap()
                .right()
                < text_rect(&output, "\u{ea76}").unwrap().left()
        );
        f.click(search_center, 520.0);
        f.frame(vec![], 520.0);
    }
}
#[test]
fn old_settings_keep_git_preference_and_new_file_panel_round_trips() {
    let old: ai_terminal::model::UiSettings =
        serde_json::from_str("{\"git_panel_open\":true}").unwrap();
    assert!(old.git_panel_open && !old.project_files_open);
    let mut new = old;
    new.project_files_open = true;
    let new = new.normalize();
    assert!(!new.git_panel_open && new.project_files_open);
    let saved: ai_terminal::model::UiSettings =
        serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
    assert_eq!(saved, new);
}

#[test]
fn web_button_opens_once_on_release_without_moving_the_terminal_button() {
    use ai_terminal::git_ui::{Header, session_header};
    for language in [Language::ZhCn, Language::En] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        for zoom in [1., 1.33] {
            ctx.set_zoom_factor(zoom);
            let frame = |events| {
                let mut response = None;
                let _ = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(740., 180.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let actions = session_header(
                            ui,
                            Header {
                                name: "Shell",
                                directory: Path::new("project"),
                                scale: zoom,
                                connection: None,
                            },
                            None,
                            &mut false,
                            &mut false,
                            None,
                            "fixture",
                        );
                        assert!(actions.new_terminal.is_none());
                        // Sample this pass, including the first frame after a scale change.
                        let rect = |key| {
                            ui.ctx()
                                .read_response(egui::Id::new((key, "fixture")))
                                .unwrap()
                                .rect
                        };
                        response = Some((
                            (rect("new-web-tab"), rect("new-terminal-tab")),
                            actions.new_web,
                        ));
                    },
                );
                response.unwrap()
            };
            frame(vec![]);
            let (layout, clicked) = frame(vec![]);
            assert!(!clicked);
            assert!(layout.1.right() < layout.0.left());
            assert_eq!(layout.0.size(), layout.1.size());
            let pos = layout.0.center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for (event, open) in [
                (Event::PointerMoved(pos), false),
                (button(true), false),
                (button(false), true),
                (Event::PointerGone, false),
            ] {
                assert_eq!(frame(vec![event]), (layout, open));
            }
        }
    }
}

#[test]
fn named_project_entry_uses_the_tree_root_and_opens_when_its_text_is_clicked() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let project = Path::new("C:/Workspace/项目文件 ❤️ long project name");
    let directory = project.join("src");
    let status = ai_terminal::status::Status::default();
    for (width, zoom) in [(180.0, 0.94), (320.0, 1.0), (540.0, 1.33), (1100.0, 2.0)] {
        ctx.set_zoom_factor(zoom);
        let mut git_open = true;
        let mut files_open = false;
        let add_rect = std::cell::Cell::new(Rect::NOTHING);
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 200.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ai_terminal::git_ui::session_header(
                        ui,
                        ai_terminal::git_ui::Header {
                            name: "Shell",
                            directory: &directory,
                            scale: zoom,
                            connection: Some((ai_terminal::model::Agent::Codex, &status)),
                        },
                        None,
                        &mut git_open,
                        &mut files_open,
                        Some(project),
                        "fixture",
                    );
                    // Capture the current pass. The previous one can have a different zoom.
                    add_rect.set(
                        ui.ctx()
                            .read_response(egui::Id::new(("new-terminal-tab", "fixture")))
                            .unwrap()
                            .rect,
                    );
                    ui.label("TERMINAL");
                },
            )
        };
        frame(vec![]);
        let output = frame(vec![]);
        let label = text_rect(&output, project.file_name().unwrap().to_str().unwrap()).unwrap();
        let scale = text_rect(&output, &format!("{:.0}%", zoom * 100.0)).unwrap();
        let add = add_rect.get();
        assert_eq!(add.size(), egui::Vec2::splat(ai_terminal::chrome::CONTROL));
        assert!(
            label.right() <= add.left() && add.right() <= scale.left(),
            "width {width} project {label:?} button {add:?} scale {scale:?}"
        );
        assert!((scale.center().y - add.center().y).abs() < 2.0);
        assert!(label.top() < 40.0);
        if width > 540.0 {
            let state = text_rect(
                &output,
                ai_terminal::i18n::activity(ai_terminal::i18n::Locale::En, status.activity),
            )
            .unwrap();
            assert!(
                label.right() <= state.left() && state.right() <= add.left(),
                "Expected folder, status, new terminal, zoom order"
            );
        }
        assert!(text_rect(&output, "TERMINAL").unwrap().top() < 50.0);
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(label.center()),
                Event::PointerButton {
                    pos: label.center(),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert!(files_open && !git_open);
    }
}

#[test]
fn document_title_keeps_the_icon_next_to_the_left_aligned_filename() {
    let mut f = Fixture::new();
    f.client.open_file(Path::new("src/app.rs"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    for (width, zoom) in [(900.0, 1.0), (1200.0, 1.33), (1600.0, 2.0)] {
        f.ctx.set_zoom_factor(zoom);
        // read_response uses the preceding pass; settle the DPI and width transition.
        f.frame(vec![], width);
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let title = text_rect(&output, "src/app.rs").unwrap();
        let close = f
            .ctx
            .read_response(egui::Id::new("project-document-close"))
            .unwrap()
            .rect;
        assert!(
            (close.right() - f.document_right).abs() < 1.0,
            "Close must align with the content edge: width={width} zoom={zoom} close={close:?} right={}",
            f.document_right
        );

        let icon = file_icon_before(&output, title).unwrap_or_else(|| {
            panic!("Missing adjacent title glyph: width={width} zoom={zoom} title={title:?}")
        });
        assert!(icon.visual_bounding_rect().is_positive());
    }
}

#[test]
fn nested_file_breadcrumb_has_a_path_menu() {
    let mut f = Fixture::new();
    let path = Path::new("src/nested.md");
    std::fs::write(f.root.path().join(path), "# Nested").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], 1000.0);
    f.view.preview_mut().set_source(true);
    f.editor(path, 1000.0);
    let output = f.frame(vec![], 1000.0);
    let pos = text_rect(&output, "nested.md").unwrap().center();
    for pressed in [true, false] {
        f.frame(
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
            1000.0,
        );
    }
    let output = f.frame(vec![], 1000.0);
    assert!(text_rect(&output, "Copy relative path").is_some());
    assert!(text_rect(&output, "Copy full path").is_some());
}

#[test]
fn session_avatar_and_file_icons_align_across_variable_tab_widths() {
    let mut f = Fixture::new();
    f.session = Some("A very long session name with 中文");
    f.files_open = false;
    for name in ["src/app.rs", "package.json"] {
        let path = Path::new(name);
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        f.editor(path, 960.0);
    }
    for width in [960.0, 270.0] {
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        let session = f
            .ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect;
        let first = text_rect(&output, "app.rs").unwrap();
        let second = text_rect(&output, "package.json").unwrap();
        assert!((first.left() - session.right() - 28.0).abs() < 1.);
        let first_width = second.left() - first.left();
        assert!((first_width - first.width() - 59.0).abs() < 2.);
        assert!(first_width < session.width());
        let icon = file_icon_before(&output, first)
            .unwrap()
            .visual_bounding_rect();
        let center = icon.center() - egui::vec2(session.width(), 0.);
        assert_tab_icon(&output, center, f.session_icon);
    }
}

fn assert_tab_icon(out: &egui::FullOutput, center: Pos2, icon: (Agent, SessionAvatar)) {
    let bounds = out.shapes.iter().find_map(|s| {
        let rect = match &s.shape {
            egui::Shape::Mesh(mesh) => mesh.calc_bounds(),
            egui::Shape::Text(text)
                if matches!(&text.galley.job.sections.first()?.format.font_id.family,
                    egui::FontFamily::Name(name) if name.as_ref() == "codicons") =>
            {
                text.visual_bounding_rect()
            }
            _ => return None,
        };
        (rect.center().distance(center) <= 1.5).then_some(rect)
    });
    let bounds = bounds.unwrap_or_else(|| panic!("missing {icon:?} at {center:?}"));
    assert!(
        (12.0..=15.0).contains(&bounds.size().max_elem()),
        "{icon:?} has bounds {bounds:?}"
    );
}

#[test]
fn session_tab_does_not_inset_agent_icons_inside_the_avatar_slot() {
    let mut f = Fixture::new();
    f.session = Some("Test");
    f.files_open = false;
    f.icons = f.icons.with_custom_avatars(f.root.path().to_owned());
    let custom = f
        .icons
        .import_custom_avatar(image::RgbaImage::from_pixel(
            192,
            192,
            image::Rgba([40, 150, 225, 255]),
        ))
        .unwrap();
    let path = Path::new("src/app.rs");
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    f.editor(path, 960.0);
    let agents = [
        Agent::Codex,
        Agent::Claude,
        Agent::Qoder,
        Agent::QoderCn,
        Agent::Kimi,
        Agent::ZCode,
        Agent::Trae,
        Agent::Shell,
        Agent::Cmd,
        Agent::Bash,
    ];
    let avatars = SessionAvatar::COMPANIONS.into_iter().chain([
        SessionAvatar::Custom(custom),
        SessionAvatar::Custom(uuid::Uuid::nil()),
    ]);
    for icon in agents
        .into_iter()
        .map(|a| (a, SessionAvatar::Agent))
        .chain(avatars.map(|a| (Agent::Codex, a)))
    {
        f.session_icon = icon;
        for width in [960.0, 160.0] {
            f.frame(vec![], width);
            let out = f.frame(vec![], width);
            let tab = f
                .ctx
                .read_response(egui::Id::new("project-session-tab"))
                .unwrap()
                .rect;
            let center = if width == 160.0 {
                tab.center()
            } else {
                tab.left_center() + egui::vec2(16., 0.)
            };
            assert_tab_icon(&out, center, icon);
        }
    }
}

#[test]
fn historical_html_breadcrumb_never_offers_to_launch_the_disk_version() {
    use ai_terminal::git::{GitClient, PatchResult, PatchSource};
    let mut f = Fixture::new();
    let mut git = GitClient::new(f.ctx.clone());
    git.patch = Some(PatchResult {
        path: "src/old.html".into(),
        source: PatchSource::Commit("a".repeat(40)),
        data: None,
        error: None,
        loading: true,
    });
    let mut frame = |events| {
        f.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1180., 600.))),
                events,
                ..Default::default()
            },
            |ui| {
                f.view.workspace(
                    ui,
                    &mut f.client,
                    Some(&mut git),
                    Some(project_ui::SessionTab {
                        id: "fixture",
                        name: "Shell",
                        agent: Agent::Cmd,
                        avatar: SessionAvatar::Sunny,
                        icons: &f.icons,
                    }),
                );
            },
        )
    };
    let dir = text_rect(&frame(vec![]), "src").unwrap();
    let pos = egui::pos2(dir.right() + 56., dir.center().y);
    for pressed in [true, false] {
        frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    frame(vec![]);
    let menu = frame(vec![]);
    assert!(text_rect(&menu, "Copy relative path").is_some());
    assert!(text_rect(&menu, "Open in default browser").is_none());
}

#[test]
fn historical_diff_tabs_show_their_own_revisions_only_on_hover() {
    use ai_terminal::git::{FilePatch, GitClient, PatchResult, PatchSource};
    let patch = |base: &str, target: &str| {
        let source = PatchSource::Commit(target.into());
        let path = "docs/architecture/data-and-assets.en.md";
        PatchResult {
            source: source.clone(),
            path: path.into(),
            data: Some(std::sync::Arc::new(FilePatch {
                source,
                path: path.into(),
                lines: vec![],
                binary: false,
                partial: false,
                first_parent: true,
                base_commit: Some(base.into()),
                changes: None,
                max_columns: 0,
                presentation: Default::default(),
            })),
            error: None,
            loading: false,
        }
    };
    for (language, zoom, old_hint) in [
        (Language::ZhCn, 1.0, "相对第一父提交"),
        (Language::En, 1.33, "Against first parent"),
    ] {
        let mut f = Fixture::new();
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        let mut git = GitClient::new(f.ctx.clone());
        git.patch = Some(patch(&"a".repeat(40), &"b".repeat(40)));
        let mut tick = 0;
        let mut frame = |f: &mut Fixture, git: &mut GitClient, events| {
            tick += 1;
            f.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(920., 520.))),
                    time: Some(tick as f64 * 0.2),
                    events,
                    ..Default::default()
                },
                |ui| {
                    f.view.workspace(
                        ui,
                        &mut f.client,
                        Some(git),
                        Some(project_ui::SessionTab {
                            id: "fixture",
                            name: "Agent",
                            agent: Agent::Cmd,
                            avatar: SessionAvatar::Sunny,
                            icons: &f.icons,
                        }),
                    );
                },
            )
        };
        frame(&mut f, &mut git, vec![]);
        assert!(f.view.pin_document(&f.ctx, &f.client));
        git.patch = Some(patch(
            &format!("ccccccc{}", "d".repeat(33)),
            &"c".repeat(40),
        ));
        frame(&mut f, &mut git, vec![]);
        for (badge, pair) in [
            ("bbbbbbb", "aaaaaaa → bbbbbbb"),
            ("ccccccc", "cccccccd → cccccccc"),
        ] {
            let idle = frame(&mut f, &mut git, vec![Event::PointerGone]);
            let pos = text_rect(&idle, badge).unwrap();
            let path = text_rect(&idle, "architecture").unwrap();
            assert!(text_rect(&idle, old_hint).is_none());
            assert!(text_rect(&idle, pair).is_none());
            frame(&mut f, &mut git, vec![Event::PointerMoved(pos.center())]);
            let mut out = frame(&mut f, &mut git, vec![]);
            for _ in 0..6 {
                out = frame(&mut f, &mut git, vec![]);
            }
            assert!(text_rect(&out, pair).is_some(), "missing {pair}");
            assert_eq!(text_rect(&out, badge), Some(pos));
            assert_eq!(text_rect(&out, "architecture"), Some(path));
            assert!(text_rect(&frame(&mut f, &mut git, vec![Event::PointerGone]), pair).is_none());
        }
    }
}

#[test]
fn git_breadcrumb_opens_a_working_file_from_a_narrow_diff() {
    use ai_terminal::git::{GitClient, PatchResult, PatchSource};
    let mut f = Fixture::new();
    let mut git = GitClient::new(f.ctx.clone());
    git.patch = Some(PatchResult {
        path: "src/app.rs".into(),
        source: PatchSource::WorkingTree,
        data: None,
        error: None,
        loading: true,
    });
    let mut frame = |events| {
        f.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(300., 520.))),
                events,
                ..Default::default()
            },
            |ui| {
                f.view.workspace(
                    ui,
                    &mut f.client,
                    Some(&mut git),
                    Some(project_ui::SessionTab {
                        id: "fixture",
                        name: "Agent",
                        agent: ai_terminal::model::Agent::Cmd,
                        avatar: ai_terminal::model::SessionAvatar::Sunny,
                        icons: &f.icons,
                    }),
                );
            },
        )
    };
    let click = |pos, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let src = text_rect(&frame(vec![]), "src").unwrap().center();
    frame(click(src, true));
    frame(click(src, false));
    frame(vec![]);
    let file = text_rect(&frame(vec![]), "package.json").unwrap().center();
    assert!(file.x < 300. && file.y > src.y);
    frame(click(file, true));
    frame(click(file, false));
    assert!(git.patch.is_none());
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("package.json")
    );
}

#[test]
fn breadcrumb_picker_expands_siblings_preserves_drafts_and_closes_on_escape() {
    let mut f = Fixture::new();
    f.session = Some("Agent");
    f.files_open = false;
    let path = Path::new("src/nested/inner.json");
    let target = Path::new("src/other/target.ts");
    for file in [
        path,
        target,
        Path::new("src/nested/peer.json"),
        Path::new("src/other/a.ts"),
        Path::new("src/other/b.ts"),
        Path::new("src/other/c.ts"),
    ] {
        std::fs::create_dir_all(f.root.path().join(file.parent().unwrap())).unwrap();
        std::fs::write(f.root.path().join(file), "{}").unwrap();
    }
    let width = 960.;
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    let editor = f.editor(path, width);
    f.click(editor.rect.left_top() + egui::vec2(8., 8.), width);
    let output = f.frame(vec![Event::Text("changed".into())], width);
    assert!(f.view.has_unsaved_edits());
    let nested = text_rect(&output, "nested").unwrap();
    f.click(nested.center(), width);
    let wait_dir = |f: &mut Fixture, dir: &str| {
        wait(&mut f.client, |c| {
            c.directories
                .get(Path::new(dir))
                .is_some_and(|d| d.data.is_some())
        });
        f.frame(vec![], width);
        f.frame(vec![], width)
    };
    let output = wait_dir(&mut f, "src");
    let other = text_rect(&output, "other").unwrap();
    assert!(other.top() > nested.bottom());
    assert!(text_rect(&output, "app.rs").is_some());
    f.click(other.center(), width);
    wait_dir(&mut f, "src/other");
    f.click(other.center(), width);
    f.frame(vec![], width);
    assert!(!f.client.directories.contains_key(Path::new("src/other")));
    assert!(f.client.directories.contains_key(Path::new("src")));
    f.click(other.center(), width);
    let output = wait_dir(&mut f, "src/other");
    f.click(text_rect(&output, "target.ts").unwrap().center(), width);
    f.editor(target, width);
    assert_eq!(f.client.file.as_ref().unwrap().path, target);
    assert!(f.view.has_unsaved_edits());
    let output = f.frame(vec![], width);
    f.click(text_rect(&output, "inner.json").unwrap().center(), width);
    f.editor(path, width);
    let output = f.frame(vec![], width);
    let file = output
        .shapes
        .iter()
        .find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            let bounds = t.visual_bounding_rect();
            (t.galley.text() == "inner.json" && (bounds.center().y - nested.center().y).abs() < 3.)
                .then_some(bounds)
        })
        .unwrap();
    f.click(file.center(), width);
    let output = wait_dir(&mut f, "src/nested");
    assert!(text_rect(&output, "peer.json").is_some());
    f.frame(
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        width,
    );
    let output = f.frame(vec![], width);
    assert!(text_rect(&output, "peer.json").is_none());
    assert_eq!(f.client.file.as_ref().unwrap().path, path);
    assert!(f.view.has_unsaved_edits());
    assert!(!f.files_open);
    assert_eq!(f.client.directories.len(), 1);
}

#[test]
fn session_tab_keeps_drafts_and_reader_state_across_overflow_and_session_switches() {
    let mut f = Fixture::new();
    f.session = Some("Agent");
    f.files_open = false;
    let id = egui::Id::new("project-session-tab");
    f.frame(vec![], 960.0);
    assert!(f.ctx.read_response(id).is_none());

    let draft = Path::new("draft.txt");
    std::fs::write(f.root.path().join(draft), "").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, draft);
    let editor = f.editor(draft, 960.0);
    f.click(editor.rect.left_top() + egui::vec2(6.0, 6.0), 960.0);
    f.frame(vec![Event::Text("parked draft".into())], 960.0);
    assert!(f.view.has_unsaved_edits());
    let session = f.ctx.read_response(id).unwrap().rect;
    f.click(session.center(), 960.0);
    let output = f.frame(vec![], 960.0);
    assert!(f.client.file.is_none() && f.view.has_documents() && !f.view.document_active());
    assert!(text_rect(&output, "TERMINAL").unwrap().top() >= session.bottom());
    assert!(text_rect(&output, "draft.txt").is_some() && f.view.has_unsaved_edits());
    assert!(text_rect(&output, "Don't save").is_none());

    let saved = f.view.take_documents(&f.ctx, &mut f.client, None).unwrap();
    f.view.release_document(&f.ctx);
    f.view.restore_documents(saved, &mut f.client, None);
    let output = f.frame(vec![], 960.0);
    assert!(text_rect(&output, "TERMINAL").is_some());
    f.click(text_rect(&output, "draft.txt").unwrap().center(), 960.0);
    f.editor(draft, 960.0);
    let output = f.frame(vec![], 960.0);
    assert!(text_rect(&output, "parked draft").is_some());
    assert_eq!(std::fs::read(f.root.path().join(draft)).unwrap(), b"");

    for file in [
        "a very long filename.md",
        "a second long filename.md",
        "Final.md",
    ] {
        let path = Path::new(file);
        std::fs::write(f.root.path().join(path), "# Heading").unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| !s.loading)
        });
        assert!(f.view.pin_document(&f.ctx, &f.client));
        f.frame(vec![], 330.0);
    }
    f.view.preview_mut().set_source(true);
    for _ in 0..5 {
        f.frame(vec![], 330.0);
    }
    let narrow = f.ctx.read_response(id).unwrap().rect;
    assert_eq!(session.left(), narrow.left());
    f.click(narrow.center(), 330.0);
    let output = f.frame(vec![], 330.0);
    let last = text_rect(&output, "Final.md").unwrap();
    assert!(last.left() >= narrow.right() && last.center().x < f.document_right);
    f.click(last.center(), 330.0);
    f.editor(Path::new("Final.md"), 330.0);
    assert!(f.view.preview_mut().controls().0 && f.view.has_unsaved_edits());
}

#[test]
fn dragging_the_files_or_git_divider_to_the_edge_closes_and_restores_its_width() {
    for git in [false, true] {
        let mut f = Fixture::new();
        let width = 1200.0;
        f.git_open = git;
        f.files_open = !git;
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        f.frame(vec![], width);
        f.frame(vec![], width);
        let start = egui::pos2(f.document_right, 300.0);
        if !git {
            let search = f
                .ctx
                .read_response(egui::Id::new("project-file-search-toggle"))
                .unwrap();
            f.click(search.rect.center(), width);
            f.frame(vec![Event::Text("app.rs".into())], width);
            assert!(f.client.search_state().is_some());
        }
        let resized = start - egui::vec2(74.0, 0.0);
        f.frame(
            vec![Event::PointerMoved(start), pointer(start, true)],
            width,
        );
        f.frame(vec![Event::PointerMoved(resized)], width);
        f.frame(vec![pointer(resized, false)], width);
        f.frame(vec![], width);
        assert!((f.document_right - resized.x).abs() < 2.0);

        f.frame(
            vec![Event::PointerMoved(resized), pointer(resized, true)],
            width,
        );
        // Cross both old limits (240 points and 55% of the workspace).
        // The live width changes in the very frame that receives each move.
        for distance in [180.0, 70.0, 25.0, 12.0, -12.0, 55.0, 720.0, 8.0] {
            let pos = egui::pos2(width - distance, 300.0);
            f.frame(vec![Event::PointerMoved(pos)], width);
            assert_eq!((f.files_open, f.git_open), (!git, git));
            assert_eq!(f.client.search_state().is_some(), !git);
            let expected = if distance <= 24.0 { width } else { pos.x };
            assert!(
                (f.document_right - expected).abs() < 1.0,
                "{distance}: {}",
                f.document_right
            );
        }
        // The final position can arrive only with the release.
        let narrow = egui::pos2(width - 130.0, 300.0);
        f.frame(vec![pointer(narrow, false)], width);
        f.frame(vec![], width);
        assert_eq!((f.files_open, f.git_open), (!git, git));
        assert!((f.document_right - narrow.x).abs() < 1.0);
        f.frame(
            vec![Event::PointerMoved(narrow), pointer(narrow, true)],
            width,
        );
        let edge = egui::pos2(width - 20.0, 300.0);
        if git {
            f.frame(vec![Event::PointerMoved(edge), pointer(edge, false)], width);
        } else {
            f.frame(vec![Event::PointerMoved(edge)], width);
            f.frame(vec![], width);
            assert_eq!((f.files_open, f.git_open), (true, false));
            assert!((f.document_right - width).abs() < 1.0);
            f.frame(vec![pointer(edge, false)], width);
        }
        assert!(!f.files_open && !f.git_open);
        assert!(f.client.search_state().is_none());
        assert!((f.document_right - width).abs() < 1.0);
        f.files_open = !git;
        f.git_open = git;
        f.frame(vec![], width);
        assert!((f.document_right - narrow.x).abs() < 1.0);
    }
}

#[test]
fn open_file_tabs_restore_reader_state_and_close_individually() {
    let mut f = Fixture::new();
    f.files_open = false;
    let markdown = Path::new("README.md");
    let code = Path::new("src/app.rs");
    std::fs::write(f.root.path().join(markdown), "# Tab state").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, markdown);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    f.frame(vec![], 1000.0);
    assert!(f.view.pin_document(&f.ctx, &f.client));

    f.view.open_document(&f.ctx, &mut f.client, None, code);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    f.frame(vec![], 1000.0);
    let output = f.frame(vec![], 1000.0);
    let tab = text_rect(&output, "README.md").unwrap();
    let editor = f.editor(code, 1000.0);
    let output = f.frame(vec![], 1000.0);
    let path = output
        .shapes
        .iter()
        .find_map(|entry| match &entry.shape {
            egui::Shape::Text(text)
                if text.galley.text() == "app.rs"
                    && text.pos.y > tab.bottom()
                    && text.pos.x < f.document_right =>
            {
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            _ => None,
        })
        .expect("the file name belongs to the breadcrumb below the tabs");
    assert!(text_rect(&output, "\u{eab6}").is_some());
    assert!(
        f.ctx
            .read_response(egui::Id::new("document-preview-toggle"))
            .is_none()
    );
    assert!(path.top() - tab.bottom() < 24.0);
    assert!(editor.rect.top() - path.bottom() < 24.0);
    assert!(text_rect(&output, "app.rs").is_some());
    f.click(tab.center(), 1000.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    assert_eq!(f.client.file.as_ref().unwrap().path, markdown);
    f.frame(vec![], 1000.0);
    assert!(f.view.preview_mut().controls().0);

    let saved = f.view.take_documents(&f.ctx, &mut f.client, None).unwrap();
    let other = tempfile::tempdir().unwrap();
    f.client.set_root(Some(other.path()));
    assert!(f.client.file.is_none());
    f.client.set_root(Some(f.root.path()));
    f.view.restore_documents(saved, &mut f.client, None);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    let output = f.frame(vec![], 1000.0);
    assert!(text_rect(&output, "app.rs").is_some());
    let tab = text_rect(&output, "README.md").unwrap();
    f.click(egui::pos2(tab.right() + 15.0, tab.center().y), 1000.0);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    assert_eq!(f.client.file.as_ref().unwrap().path, code);
    let output = f.frame(vec![], 1000.0);
    assert!(text_rect(&output, "README.md").is_none());

    for name in [
        "Development walkthrough.txt",
        "A long verification checklist.txt",
        "Reference for integration environments.txt",
        "Current document.md",
    ] {
        let path = Path::new(name);
        std::fs::write(f.root.path().join(path), "Tab contents").unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|file| !file.loading)
        });
        if name != "Current document.md" {
            assert!(f.view.pin_document(&f.ctx, &f.client));
        }
        f.frame(vec![], 1300.0);
    }
    // egui applies its scroll target on a subsequent frame.
    let mut close = None;
    for _ in 0..12 {
        let output = f.frame(vec![], 420.0);
        if let Some(current) = text_rect(&output, "Current document.md") {
            let point = egui::pos2(current.right() + 15.0, current.center().y);
            // Use this paint pass, as read_response may still have the wide layout.
            let icon = text_rect(&output, "\u{eac4}").unwrap();
            assert!(icon.right() <= f.document_right);
            assert!(icon.top() >= current.bottom());
            if point.x + 13.0 <= f.document_right {
                close = Some(point);
                break;
            }
        }
    }
    let close = close.expect("active tab and close button visible after resizing");
    f.click(close, 420.0);
    assert_ne!(
        f.client.file.as_ref().unwrap().path,
        Path::new("Current document.md")
    );
}

#[test]
fn non_previewable_file_centers_message_and_reload_inside_the_preview() {
    let mut f = Fixture::new();
    let binary = Path::new("archive.zip");
    std::fs::write(f.root.path().join(binary), [b'P', b'K', 0, 0, 255]).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, binary);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|f| !f.loading)
    });
    let output = f.frame(vec![], 1040.0);
    let message = text_rect(&output, "Text preview is unavailable for this file.").unwrap();
    let reload = text_rect(&output, "Reload").unwrap();
    assert!((message.center().x - f.document_right / 2.0).abs() < 12.0);
    assert!((reload.center().x - message.center().x).abs() < 2.0);
    assert!(message.top() > 300.0 && reload.bottom() < 480.0);
}

#[test]
fn failed_previews_center_wrapped_lines_and_reload_in_the_document_pane() {
    let mut f = Fixture::new();
    f.session = Some("Session");
    for (name, bytes) in [
        ("broken.pdf", b"%PDF-1.7\nbroken\n".as_slice()),
        ("invalid.txt", &[0xff]),
        ("broken.png", b"Not a PNG"),
    ] {
        let path = Path::new(name);
        std::fs::write(f.root.path().join(path), bytes).unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| !s.loading)
        });
        let error = f.client.file.as_ref().unwrap().error.as_ref().unwrap();
        let message = project_ui::error_message(error, i18n::locale(&f.ctx));
        for (width, zoom) in [(1180.0, 1.0), (540.0, 1.33)] {
            f.ctx.set_zoom_factor(zoom);
            f.frame(vec![], width);
            let output = f.frame(vec![], width);
            let pane = output
                .shapes
                .iter()
                .filter_map(|entry| match &entry.shape {
                    egui::Shape::Rect(rect) if rect.fill == ai_terminal::chrome::DOCUMENT_BG => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap();
            let text = output
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(text) if text.galley.job.text == message => Some(text),
                    _ => None,
                })
                .unwrap();
            if width == 540.0 && name == "broken.png" {
                assert!(text.galley.rows.len() > 1);
            }
            for row in &text.galley.rows {
                let line = row.rect().translate(text.pos.to_vec2());
                assert!(
                    (line.center().x - pane.center().x).abs() < 1.5,
                    "{name} {line:?} in {pane:?}"
                );
            }
            let label = text_rect(&output, &message).unwrap();
            let reload = text_rect(&output, "Reload").unwrap();
            assert!(label.bottom() < reload.top());
            assert!((reload.center().x - pane.center().x).abs() < 1.5);
            assert!((label.union(reload).center().y - pane.center().y).abs() < 6.0);
            if name == "broken.png" && width == 540.0 {
                image::RgbaImage::new(8, 8)
                    .save(f.root.path().join(path))
                    .unwrap();
                f.click(reload.center(), width);
                wait(&mut f.client, |c| {
                    c.file.as_ref().is_some_and(|s| !s.loading)
                });
                assert!(
                    f.client
                        .file
                        .as_ref()
                        .unwrap()
                        .data
                        .as_ref()
                        .unwrap()
                        .image
                        .is_some()
                );
            }
        }
    }
}

#[test]
fn pdf_navigation_zoom_and_bookmark_are_read_only() {
    let mut f = Fixture::new();
    f.session = Some("Session");
    let path = Path::new("sample.PDF");
    let original = include_bytes!("fixtures/preview/reading.pdf");
    std::fs::write(f.root.path().join(path), original).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    let w = 1120.;
    let _ = f.frame(vec![], w);
    let output = f.frame(vec![], w);
    let fit = text_rect(&output, "Fit page").expect("fit page command");
    assert!(text_rect(&output, "/ 3").is_some());
    f.click(fit.center(), w);
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    f.frame(vec![key(egui::Key::PageDown)], w);
    let output = f.frame(vec![], w);
    assert!(
        text_rect(&output, "2").is_some(),
        "Page Down should show page 2"
    );
    let plus = text_rect(&output, "\u{ea60}").unwrap();
    f.click(plus.center(), w);
    let output = f.frame(vec![], w);
    let percentage = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else {
                    return None;
                };
                text.galley.text().strip_suffix('%')?.parse::<u32>().ok()
            })
            .unwrap()
    };
    let zoom = percentage(&output);
    let page = text_rect(&output, "2").unwrap();
    f.click(page.center(), w);
    f.frame(
        vec![
            Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Text("3".into()),
            key(egui::Key::Enter),
        ],
        w,
    );
    let output = f.frame(vec![], w);
    assert!(text_rect(&output, "3").is_some(), "typed page number");
    assert!(f.view.pin_document(&f.ctx, &f.client));
    assert!(!f.view.editing_document(&f.client));
    f.view
        .open_document(&f.ctx, &mut f.client, None, Path::new("src/app.rs"));
    f.editor(Path::new("src/app.rs"), w);
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|file| !file.loading)
    });
    f.frame(vec![], w);
    let restored = f.frame(vec![], w);
    assert!(text_rect(&restored, "3").is_some(), "restored page number");
    assert_eq!(percentage(&restored), zoom);
    let minus = text_rect(&restored, "\u{eb3b}").unwrap();
    for _ in 0..18 {
        f.click(minus.center(), w);
    }
    assert_eq!(percentage(&f.frame(vec![], w)), 10);
    for (key_code, number) in [
        (egui::Key::Home, "1"),
        (egui::Key::PageDown, "2"),
        (egui::Key::End, "3"),
    ] {
        f.frame(vec![key(key_code)], w);
        assert!(
            text_rect(&f.frame(vec![], w), number).is_some(),
            "page {number} at 10%"
        );
    }
    assert!(!f.view.has_unsaved_edits());
    assert_eq!(std::fs::read(f.root.path().join(path)).unwrap(), original);
}

fn press_mouse(f: &mut Fixture, pos: Pos2, button: PointerButton) -> egui::FullOutput {
    let event = |pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    f.frame(vec![Event::PointerMoved(pos), event(true)], 1200.);
    f.frame(vec![event(false)], 1200.)
}

fn row_menu(f: &mut Fixture, name: &str) -> egui::FullOutput {
    f.frame(vec![], 1200.);
    let row = text_rect(&f.frame(vec![], 1200.), name).unwrap().center();
    press_mouse(f, row, PointerButton::Secondary);
    f.frame(vec![], 1200.)
}

#[test]
fn path_commands_keep_their_positions_and_only_copy_on_release() {
    for language in [Language::ZhCn, Language::En] {
        for zoom in [1.0, 1.33] {
            let mut f = Fixture::new();
            f.ctx.set_zoom_factor(zoom);
            i18n::apply(&f.ctx, language);
            let labels = [
                language
                    .resolve()
                    .text("复制相对路径", "Copy relative path"),
                language.resolve().text("复制完整路径", "Copy full path"),
            ];
            let rects = |out: &egui::FullOutput| labels.map(|label| text_rect(out, label).unwrap());
            let menu = row_menu(&mut f, "src");
            let baseline = rects(&menu);
            assert_eq!(baseline[0].left(), baseline[1].left());
            assert!((baseline[1].center().y - baseline[0].center().y - 30.0).abs() < 1.0);
            let pos = baseline[0].center();
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let copied = |out: &egui::FullOutput| {
                out.platform_output
                    .commands
                    .iter()
                    .filter(|command| matches!(command, egui::OutputCommand::CopyText(_)))
                    .count()
            };
            for events in [
                vec![Event::PointerMoved(pos)],
                vec![],
                vec![Event::PointerMoved(baseline[1].center())],
                vec![],
                vec![Event::PointerMoved(pos)],
                vec![press(true)],
            ] {
                let out = f.frame(events, 1200.);
                assert_eq!(rects(&out), baseline);
                assert_eq!(copied(&out), 0);
            }
            let released = f.frame(vec![press(false)], 1200.);
            assert_eq!(copied(&released), 1);
            let after = f.frame(vec![Event::PointerGone], 1200.);
            assert!(text_rect(&after, labels[0]).is_none());
            assert_eq!(copied(&after), 0);
            assert!(f.client.file.is_none());
        }
    }
}

#[test]
fn tree_menu_copies_both_paths_without_opening_or_expanding_the_row() {
    let mut f = Fixture::new();
    for (name, choice, path) in [
        (
            "src",
            "Copy full path",
            f.root.path().join("src").to_string_lossy().to_string(),
        ),
        ("src", "Copy relative path", "src".to_owned()),
    ] {
        let menu = row_menu(&mut f, name);
        assert!(text_rect(&menu, "Open in default browser").is_none());
        let pos = text_rect(&menu, choice).unwrap().center();
        let output = press_mouse(&mut f, pos, PointerButton::Primary);
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s==&path))
        );
        assert!(!f.client.directories.contains_key(Path::new("src")));
    }
    f.view.expand(Path::new("src"), &mut f.client);
    wait(&mut f.client, |c| {
        c.directories[Path::new("src")].data.is_some()
    });
    for (choice, path) in [
        ("Copy relative path", "src/app.rs".to_string()),
        (
            "Copy full path",
            f.root
                .path()
                .join("src")
                .join("app.rs")
                .display()
                .to_string(),
        ),
    ] {
        let menu = row_menu(&mut f, "app.rs");
        assert!(text_rect(&menu, "Open in default browser").is_none());
        let output = press_mouse(
            &mut f,
            text_rect(&menu, choice).unwrap().center(),
            PointerButton::Primary,
        );
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s==&path))
        );
        assert!(f.client.file.is_none());
    }
}

#[test]
fn html_browser_menu_dispatches_one_encoded_file_url_only_on_explicit_click() {
    let mut f = Fixture::new();
    let name = "中文 #1%.HtM";
    let file = f.root.path().join("src").join(name);
    std::fs::write(&file, "<p>Ready</p>").unwrap();
    std::fs::create_dir(f.root.path().join("src/not.html")).unwrap();
    f.view.expand(Path::new("src"), &mut f.client);
    wait(&mut f.client, |c| {
        c.directories[Path::new("src")].data.is_some()
    });
    let folder = row_menu(&mut f, "not.html");
    assert!(text_rect(&folder, "Open in default browser").is_none());
    f.click(egui::pos2(80., 550.), 1200.);
    let menu = row_menu(&mut f, name);
    assert!(
        !menu
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_)))
    );
    let pos = text_rect(&menu, "Open in default browser")
        .unwrap()
        .center();
    assert_browser_opens(&mut f, pos, &file);
    assert!(f.client.file.is_none());
    assert!(
        !f.frame(vec![], 1200.)
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_)))
    );
}

fn toolbar_rect(f: &Fixture, key: &str) -> Rect {
    f.ctx
        .read_response(egui::Id::new(key))
        .unwrap_or_else(|| panic!("missing {key}"))
        .rect
}

fn stop_html(f: &mut Fixture, width: f32) {
    f.frame(vec![], width);
    f.click(toolbar_rect(f, "html-stop").center(), width);
    f.frame(vec![], width);
    assert_eq!(f.view.preview_mut().html_preview_status(), "stopped");
}

#[test]
fn html_static_preview_uses_local_styles_and_preserves_source() {
    let mut f = Fixture::new();
    let path = Path::new("src/index.HTML");
    let html = r#"<html><head><title>Page title</title><link rel="stylesheet" href="theme.css"></head><body>
        <h1>你好 &amp; Welcome</h1><p class="hide">hidden</p>
        <script>window.open('https://example.org')</script>
        <iframe src="https://example.org">frame</iframe>
        <img src="https://example.org/img.png" alt="remote image">
        <p><a href="app.rs">source link</a></p></body></html>"#;
    std::fs::write(f.root.path().join(path), html).unwrap();
    std::fs::write(
        f.root.path().join("src/theme.css"),
        ".hide { display: none; } h1 { color: #de5163; }",
    )
    .unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    f.frame(vec![], 1200.);
    stop_html(&mut f, 1200.);
    let output = f.frame(vec![], 1200.);
    assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="你好 & Welcome" && t.galley.job.sections[0].format.color==egui::Color32::from_rgb(222,81,99))));
    assert!(text_rect(&output, "remote image").is_some());
    for hidden in [
        "hidden",
        "Page title",
        "frame",
        "window.open('https://example.org')",
    ] {
        assert!(text_rect(&output, hidden).is_none());
    }
    assert!(
        !output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_)))
    );
    let toggle = egui::Id::new("document-preview-toggle");
    f.click(f.ctx.read_response(toggle).unwrap().rect.center(), 1200.);
    f.editor(path, 1200.);
    f.click(f.ctx.read_response(toggle).unwrap().rect.center(), 1200.);
    // A source round trip must not restart scripts after a manual stop.
    f.frame(vec![], 1200.);
    assert_eq!(f.view.preview_mut().html_preview_status(), "stopped");
    f.click(toolbar_rect(&f, "html-interactive").center(), 1200.);
    f.frame(vec![], 1200.);
    assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
    stop_html(&mut f, 1200.);
    let output = f.frame(vec![], 1200.);
    assert_eq!(
        std::fs::read_to_string(f.root.path().join(path)).unwrap(),
        html
    );
    f.click(text_rect(&output, "source link").unwrap().center(), 1200.);
    assert_eq!(
        f.client.file.as_ref().unwrap().path,
        Path::new("src/app.rs")
    );
}

#[test]
fn search_menu_offers_html_actions_and_copies_the_project_path() {
    let mut f = Fixture::new();
    std::fs::write(f.root.path().join("src/report.xhtml"), "<p>Report</p>").unwrap();
    f.frame(vec![], 1200.);
    let button = f
        .ctx
        .read_response(egui::Id::new("project-file-search-toggle"))
        .unwrap();
    f.click(button.rect.center(), 1200.);
    f.frame(vec![], 1200.);
    f.frame(vec![Event::Text("report".into())], 1200.);
    wait(&mut f.client, |c| {
        c.search_state().is_some_and(|s| s.result.is_some())
    });
    let menu = row_menu(&mut f, "report.xhtml");
    assert!(text_rect(&menu, "Open in default browser").is_some());
    assert!(text_rect(&menu, "Copy full path").is_some());
    let output = press_mouse(
        &mut f,
        text_rect(&menu, "Copy relative path").unwrap().center(),
        PointerButton::Primary,
    );
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s=="src/report.xhtml"))
    );
    assert!(f.client.file.is_none());
}

#[test]
fn html_shell_starts_inline_without_launching_an_external_browser() {
    let mut f = Fixture::new();
    let path = Path::new("blank.html");
    std::fs::write(
        f.root.path().join(path),
        r#"<div id="app"></div><script>document.body.textContent='dynamic'</script>"#,
    )
    .unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    f.frame(vec![], 1200.);
    let output = f.frame(vec![], 1200.);
    assert!(toolbar_rect(&f, "html-browser").is_positive());
    assert!(text_rect(&output, "dynamic").is_none());
    assert!(
        !output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_)))
    );
}

#[test]
fn html_loading_shell_with_navigation_offers_browser_without_auto_launch() {
    let mut f = Fixture::new();
    let path = Path::new("dynamic #1.html");
    std::fs::write(
        f.root.path().join(path),
        include_bytes!("fixtures/preview/dynamic.html"),
    )
    .unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    for width in [1200., 650., 1200.] {
        f.frame(vec![], width);
        let output = f.frame(vec![], width);
        assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
        assert!(text_rect(&output, "Start interactive preview").is_none());
        assert!(text_rect(&output, "正在加载...").is_none());
        assert!(text_rect(&output, "确认").is_none());
        assert!(toolbar_rect(&f, "html-browser").is_positive());
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::OpenUrl(_)))
        );
    }
    f.frame(vec![], 1200.);
    let pos = toolbar_rect(&f, "html-browser").center();
    let file = f.root.path().join(path);
    assert_browser_opens(&mut f, pos, &file);
}

fn assert_browser_opens(f: &mut Fixture, pos: Pos2, file: &Path) {
    let mut output = press_mouse(f, pos, PointerButton::Primary);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(url) = output
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                egui::OutputCommand::OpenUrl(url) => Some(url),
                _ => None,
            })
        {
            let parsed = url::Url::parse(&url.url).unwrap();
            assert_eq!(parsed.scheme(), "file");
            assert!(parsed.fragment().is_none());
            assert_eq!(
                parsed.to_file_path().unwrap().canonicalize().unwrap(),
                file.canonicalize().unwrap()
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{:?}",
            output.platform_output.commands
        );
        std::thread::sleep(Duration::from_millis(5));
        output = f.frame(vec![], 1200.);
    }
}

#[test]
fn html_starts_only_on_display_and_can_be_stopped_or_switched_to_source() {
    let mut f = Fixture::new();
    let path = Path::new("dashboard.html");
    let source = b"<main>Static content</main><script>document.title = 'Hello'</script>";
    std::fs::write(f.root.path().join(path), source).unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    assert_eq!(f.view.preview_mut().html_preview_status(), "pending");
    f.frame(vec![], 1200.);
    let output = f.frame(vec![], 1200.);
    assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
    f.click(text_rect(&output, "Cancel").unwrap().center(), 1200.);
    for _ in 0..3 {
        assert!(text_rect(&f.frame(vec![], 1200.), "Static content").is_some());
        assert_eq!(f.view.preview_mut().html_preview_status(), "stopped");
    }
    for (id, expected) in [
        ("html-interactive", "starting"),
        ("document-preview-toggle", "source"),
        ("document-preview-toggle", "starting"),
    ] {
        f.frame(vec![], 1200.);
        f.click(toolbar_rect(&f, id).center(), 1200.);
        f.frame(vec![], 1200.);
        assert_eq!(f.view.preview_mut().html_preview_status(), expected);
    }
    assert_eq!(std::fs::read(f.root.path().join(path)).unwrap(), source);
}

#[test]
fn html_stop_is_centered_and_only_appears_during_interactive_preview() {
    let mut f = Fixture::new();
    let path = Path::new("index.html");
    std::fs::write(f.root.path().join(path), "<main>Static preview</main>").unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    // read_response uses the preceding layout. Draw the new toolbar before querying it.
    let toolbar = |f: &mut Fixture| {
        f.frame(vec![], 1200.);
        f.frame(vec![], 1200.)
    };
    for zoom in [0.97, 1., 1.07, 1.25, 1.33, 1.5, 1.75, 2.] {
        f.ctx.set_zoom_factor(zoom);
        // egui rescales the previous viewport on the first pass after a zoom change.
        f.frame(vec![Event::PointerGone], 1200.);
        let output = toolbar(&mut f);
        let stop = toolbar_rect(&f, "html-stop");
        let browser = toolbar_rect(&f, "html-browser");
        assert_eq!(stop.size(), browser.size());
        assert_eq!(stop.center().y, browser.center().y);
        let check_center = |output: &egui::FullOutput| {
            let scale = output.pixels_per_point;
            let square = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(r)
                        if r.fill == ai_terminal::chrome::FAILED
                            && stop.contains(r.rect.center()) =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("stop square");
            let ring = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(c)
                        if stop.contains(c.center) && c.radius > 5. && c.stroke.width > 0. =>
                    {
                        Some(c.center)
                    }
                    _ => None,
                })
                .expect("stop ring");
            // Check final physical edges, including the odd 9 px square at 150%.
            let min = (square.min * scale).round();
            let max = (square.max * scale).round();
            assert_eq!(max - min, egui::Vec2::splat((6.0 * scale).round()));
            let painted = min.lerp(max, 0.5);
            assert!(
                painted.distance(ring * scale) < 0.001,
                "{zoom}: {painted:?} vs {ring:?}"
            );
            assert!(((ring - stop.center()) * scale).abs().max_elem() <= 0.501);
            (square, ring)
        };
        let baseline = check_center(&output);
        for events in [
            vec![Event::PointerMoved(stop.center())],
            vec![],
            vec![Event::PointerGone],
        ] {
            assert_eq!(check_center(&f.frame(events, 1200.)), baseline);
            assert_eq!(toolbar_rect(&f, "html-stop"), stop);
        }
        stop_html(&mut f, 1200.);
        assert!(text_rect(&toolbar(&mut f), "Static preview").is_some());
        assert!(f.ctx.read_response(egui::Id::new("html-stop")).is_none());
        f.click(toolbar_rect(&f, "html-interactive").center(), 1200.);
    }
}

#[test]
fn html_dynamic_stop_and_retry_do_not_require_a_network_prompt() {
    let mut f = Fixture::new();
    let path = Path::new("interactive.html");
    std::fs::write(
        f.root.path().join(path),
        include_bytes!("fixtures/preview/dynamic.html"),
    )
    .unwrap();
    f.client.open_file(path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    for _ in 0..2 {
        let output = f.frame(vec![], 1200.);
        assert!(text_rect(&output, "Cancel").is_some());
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if t.galley.job.text.contains("Network "))));
        stop_html(&mut f, 1200.);
        let output = f.frame(vec![], 1200.);
        f.click(
            text_rect(&output, "Start interactive preview")
                .unwrap()
                .center(),
            1200.,
        );
    }
}

#[test]
fn html_without_a_native_window_falls_back_and_waits_for_explicit_retry() {
    struct MissingWindow;
    impl raw_window_handle::HasWindowHandle for MissingWindow {
        fn window_handle(
            &self,
        ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            Err(raw_window_handle::HandleError::Unavailable)
        }
    }

    for (html, label) in [
        ("<main>Saved content</main>", "Saved content"),
        ("<script>document.title='demo'</script>", "Retry"),
    ] {
        let mut f = Fixture::new();
        let path = Path::new("fallback.html");
        std::fs::write(f.root.path().join(path), html).unwrap();
        f.client.open_file(path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| s.data.is_some())
        });
        f.frame(vec![], 1200.);
        assert!(
            !f.view
                .preview_mut()
                .finish_interactive(&f.ctx, &MissingWindow)
        );
        for _ in 0..3 {
            let frame = f.frame(vec![], 1200.);
            assert_eq!(f.view.preview_mut().html_preview_status(), "unavailable");
            assert!(text_rect(&frame, label).is_some());
            assert!(
                !frame
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, egui::OutputCommand::OpenUrl(_)))
            );
        }
        f.view.preview_mut().resume_html_preview();
        f.frame(vec![], 1200.);
        assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
    }
}

#[test]
fn html_toolbar_hints_stay_above_the_webview_and_controls_do_not_move() {
    for (language, scale) in [
        (Language::ZhCn, 0.97),
        (Language::ZhCn, 1.),
        (Language::En, 1.),
        (Language::En, 1.25),
        (Language::En, 1.33),
        (Language::ZhCn, 1.5),
    ] {
        let mut f = Fixture::new();
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(scale);
        f.session = Some("Shell");
        f.ctx
            .global_style_mut(|style| style.interaction.tooltip_delay = 0.);
        let path = Path::new("index.html");
        std::fs::write(f.root.path().join(path), "<main>Body</main>").unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| s.data.is_some())
        });
        for _ in 0..4 {
            f.frame(vec![], 1200.);
        }
        let locale = language.resolve();
        let labels = [
            locale.text("源码", "Source"),
            locale.text("在默认浏览器中打开", "Open in default browser"),
            locale.text("退出交互预览", "Exit interactive preview"),
        ];
        let layout = |f: &Fixture| {
            ["document-preview-toggle", "html-browser", "html-stop"].map(|key| toolbar_rect(f, key))
        };
        let bounds = layout(&f);
        for (slot, label) in bounds.into_iter().zip(labels) {
            f.frame(vec![Event::PointerMoved(slot.center())], 1200.);
            for _ in 0..5 {
                f.frame(vec![], 1200.);
            }
            assert_eq!(layout(&f), bounds);
            let output = f.frame(vec![], 1200.);
            let hint =
                text_rect(&output, label).unwrap_or_else(|| panic!("missing {label} at {scale}"));
            assert!(
                hint.bottom() <= slot.top() && hint.top() >= 0.,
                "{label}: {hint:?} vs {slot:?}"
            );
            f.frame(vec![Event::PointerGone], 1200.);
            assert_eq!(layout(&f), bounds);
        }
        let toolbar = f.frame(vec![], 1200.);
        let icon_size = |frame: &egui::FullOutput, glyph: &str| {
            frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == glyph => {
                        Some(text.visual_bounding_rect().size())
                    }
                    _ => None,
                })
                .unwrap()
        };
        let browser = icon_size(&toolbar, "\u{eb14}");
        let source = icon_size(&toolbar, "\u{eac4}");
        f.click(bounds[0].center(), 1200.);
        let preview = icon_size(&f.frame(vec![], 1200.), "\u{ea70}");
        // Width alone missed the short code glyph. Compare height and the
        // combined footprint of both dimensions against the adjacent action.
        let scale_px = toolbar.pixels_per_point;
        let height_delta_px = ((source.y - browser.y).abs() * scale_px).round();
        assert!(
            height_delta_px <= (2.0 * scale_px).round()
                && (source.x + source.y - browser.x - browser.y).abs() <= 4.0
                && source.x <= bounds[0].width() - 4.0
                && (preview.x - browser.x).abs() <= 1.5,
            "scale={scale} browser={browser:?} source={source:?} preview={preview:?}"
        );
        f.click(bounds[0].center(), 1200.);
        f.frame(vec![Event::PointerGone], 1200.);
        stop_html(&mut f, 1200.);
    }
}

impl Fixture {
    fn drag_tab(&mut self, start: Pos2, end: Pos2, width: f32, escape: bool) -> egui::FullOutput {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(start), button(start, true)], width);
        self.frame(vec![Event::PointerMoved(start.lerp(end, 0.4))], width);
        self.frame(vec![Event::PointerMoved(end)], width);
        if escape {
            self.frame(
                vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                width,
            );
        }
        self.frame(vec![button(end, false)], width);
        self.frame(vec![], width)
    }
}

#[test]
fn tabs_highlight_on_mouse_down_before_movement_or_activation() {
    for (language, zoom) in [(Language::En, 1.0), (Language::ZhCn, 1.33)] {
        check_tab_indicator(language, zoom);
    }
}

fn check_tab_indicator(language: Language, zoom: f32) {
    let mut f = Fixture::new();
    i18n::apply(&f.ctx, language);
    f.ctx.set_zoom_factor(zoom);
    f.files_open = false;
    f.session = Some("Workspace");
    let width = 960.;
    let path = Path::new("package.json");
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    f.editor(path, width);
    f.view.open_terminal(
        &f.ctx,
        &mut f.client,
        None,
        71,
        Agent::Cmd,
        f.root.path().to_owned(),
    );
    let background = |out: &egui::FullOutput, pos: Pos2| {
        out.shapes.iter().rev().find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.rect.contains(pos) && r.rect.width() < 200. && r.rect.height() >= 35. =>
            {
                Some(r.fill)
            }
            _ => None,
        })
    };
    let active_lines = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == ai_terminal::chrome::WORKING
                        && points[0].y == points[1].y
                        && points[0].y < 5.0 =>
                {
                    Some(*points)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let out = f.frame(vec![], width);
    let cmd = text_rect(&out, "CMD").unwrap().center();
    assert_eq!(background(&out, cmd), None);
    assert_eq!(active_lines(&out).len(), 1);
    for (label, current) in [
        ("CMD", Some(71)),
        ("package.json", Some(71)),
        ("Workspace", None),
        ("CMD", None),
    ] {
        let out = f.frame(vec![], width);
        let pos = text_rect(&out, label).unwrap().center();
        let hover = f.frame(vec![Event::PointerMoved(pos)], width);
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let down = f.frame(vec![button(true)], width);
        assert_eq!(active_lines(&down).len(), 1);
        assert_eq!(active_lines(&down), active_lines(&hover));
        let pressed = background(&down, pos).unwrap();
        assert_ne!(Some(pressed), background(&hover, pos), "{label}");
        assert!(pressed.b() > pressed.r());
        assert_eq!(text_rect(&down, label), text_rect(&out, label));
        let held = f.frame(vec![], width);
        assert_eq!(background(&held, pos), Some(pressed));
        assert_eq!(f.view.active_terminal(), current);
        f.frame(vec![button(false)], width);
        let selected = f.frame(vec![], width);
        for frame in [selected, f.frame(vec![Event::PointerGone], width)] {
            assert_eq!(background(&frame, pos), None, "{label}");
            assert_eq!(text_rect(&frame, label), text_rect(&out, label));
            let lines = active_lines(&frame);
            assert_eq!(lines.len(), 1);
            assert!(lines[0][0].x < pos.x && pos.x < lines[0][1].x, "{label}");
        }
    }
    assert_eq!(f.view.active_terminal(), Some(71));
}

#[test]
fn shell_tabs_share_the_strip_and_drag_keeps_selection_and_drafts() {
    let mut f = Fixture::new();
    f.files_open = false;
    f.session = Some("Workspace");
    let width = 960.;
    let session = egui::Id::new("project-session-tab");
    let solo = f.frame(vec![], width);
    assert!(f.ctx.read_response(session).is_none());
    assert!(text_rect(&solo, "TERMINAL").unwrap().top() < 4.);
    let draft = Path::new("first.txt");
    std::fs::write(f.root.path().join(draft), "").unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, draft);
    let editor = f.editor(draft, width);
    let pinned = f.ctx.read_response(session).unwrap().rect;
    assert!(
        f.ctx
            .read_response(egui::Id::new(("new-terminal-tab", "fixture")))
            .is_none()
    );
    f.click(editor.rect.left_top() + egui::vec2(6., 6.), width);
    f.frame(vec![Event::Text("preserved".into())], width);
    let directory = f.root.path().to_owned();
    f.view.open_terminal(
        &f.ctx,
        &mut f.client,
        None,
        71,
        Agent::Cmd,
        directory.clone(),
    );
    f.view
        .open_document(&f.ctx, &mut f.client, None, Path::new("package.json"));
    f.editor(Path::new("package.json"), width);
    f.view
        .open_terminal(&f.ctx, &mut f.client, None, 72, Agent::Cmd, directory);
    assert!(f.client.file.is_none() && !f.view.document_active());
    let output = f.frame(vec![], width);
    let center = |out: &egui::FullOutput, name: &str| text_rect(out, name).unwrap().center();
    let first = center(&output, "first.txt");
    let last = center(&output, "CMD 2");
    // Grab the name away from the center, then hold between slots. Both
    // the filename and the unsaved dot must follow the pointer into the foreground.
    let press = first - egui::vec2(13., 5.);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let cmd = center(&output, "CMD");
    let pitch =
        text_rect(&output, "CMD").unwrap().left() - text_rect(&output, "first.txt").unwrap().left();
    let delta = egui::vec2(last.x - first.x, 10.);
    let pointer = press + delta;
    let dot = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Circle(c) if (c.radius - 3.4).abs() < 0.01 => Some(c.center),
                _ => None,
            })
            .unwrap()
    };
    let initial_dot = dot(&output);
    f.frame(vec![Event::PointerMoved(press), button(press, true)], width);
    let lifted = f.frame(
        vec![Event::PointerMoved(press + egui::vec2(30., 3.))],
        width,
    );
    assert!((center(&lifted, "first.txt") - first - egui::vec2(30., 3.)).length() < 1.);
    let mut held = f.frame(vec![Event::PointerMoved(pointer)], width);
    for _ in 0..4 {
        assert!((center(&held, "first.txt") - first - delta).length() < 1.);
        assert!((dot(&held) - initial_dot - delta).length() < 1.);
        assert!((center(&held, "CMD").x - cmd.x + pitch).abs() < 1.);
        assert!((center(&held, "CMD 2").x - last.x + pitch).abs() < 1.);
        assert_eq!(
            held.shapes
                .iter()
                .filter(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "first.txt"))
                .count(),
            1
        );
        assert_eq!(f.view.active_terminal(), Some(72));
        held = f.frame(vec![], width);
    }
    let outside = pointer + egui::vec2(0., 80.);
    let away = f.frame(vec![Event::PointerMoved(outside)], width);
    assert!((center(&away, "first.txt") - first - (outside - press)).length() < 1.);
    assert_eq!(center(&away, "CMD"), cmd);
    f.frame(vec![Event::PointerMoved(pointer)], width);
    f.frame(vec![button(pointer, false)], width);
    let output = f.frame(vec![], width);
    assert!(center(&output, "first.txt").x > center(&output, "CMD 2").x);
    assert_eq!(f.view.active_terminal(), Some(72));
    let output = f.drag_tab(center(&output, "CMD 2"), first, width, false);
    assert!(center(&output, "CMD 2").x < center(&output, "CMD").x);
    assert_eq!(f.view.active_terminal(), Some(72));
    let output = f.drag_tab(first, last, width, true);
    assert!(center(&output, "CMD 2").x < center(&output, "CMD").x);
    let output = f.drag_tab(first, last + egui::vec2(0., 95.), width, false);
    assert!(center(&output, "CMD 2").x < center(&output, "CMD").x);
    assert_eq!(
        f.ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect,
        pinned
    );
    f.click(center(&output, "first.txt"), width);
    f.editor(draft, width);
    let output = f.frame(vec![], width);
    assert!(text_rect(&output, "preserved").is_some());
    let output = f.drag_tab(
        center(&output, "package.json"),
        center(&output, "first.txt"),
        width,
        false,
    );
    assert!(center(&output, "package.json").x > center(&output, "first.txt").x);
    assert_eq!(f.client.file.as_ref().unwrap().path, draft);
    assert!(f.view.has_unsaved_edits());
    f.view.remove_terminal(71, &mut f.client, None);
    assert!(f.view.terminal_label(71).is_none());
    assert_eq!(f.view.terminal_label(72).as_deref(), Some("CMD 2"));
    assert_eq!(f.client.file.as_ref().unwrap().path, draft);
    let output = f.frame(vec![], width);
    f.click(center(&output, "CMD 2"), width);
    assert_eq!(f.view.active_terminal(), Some(72));
    assert!(f.view.close_document(&f.ctx, &mut f.client, None, false));
    assert_eq!(f.view.active_terminal(), Some(72));
    f.view.release_project(&f.ctx);
    assert_eq!(f.view.active_terminal(), Some(72));
    f.view.remove_terminal(72, &mut f.client, None);
    assert!(f.view.active_terminal().is_none() && !f.view.document_active());
}

#[test]
fn dragging_at_either_edge_scrolls_past_the_visible_tabs() {
    let mut f = Fixture::new();
    f.files_open = false;
    f.session = Some("Workspace");
    let width = 500.;
    for id in 1..=7 {
        f.view.open_terminal(
            &f.ctx,
            &mut f.client,
            None,
            id,
            Agent::Cmd,
            f.root.path().to_owned(),
        );
    }
    // Let the initial reveal scroll the active tab into the viewport.
    for _ in 0..4 {
        f.frame(vec![], width);
    }
    let mut output = f.frame(vec![], width);
    let pinned = f
        .ctx
        .read_response(egui::Id::new("project-session-tab"))
        .unwrap()
        .rect;
    let button = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    for left in [true, false] {
        let start = text_rect(&output, "CMD 7").unwrap().center();
        assert!(start.x > pinned.right() && start.x < width);
        let x = if left {
            pinned.right() + 4.
        } else {
            width - 10.
        };
        let end = egui::pos2(x, start.y);
        f.frame(vec![Event::PointerMoved(start), button(start, true)], width);
        f.frame(vec![Event::PointerMoved(start.lerp(end, 0.5))], width);
        f.frame(vec![Event::PointerMoved(end)], width);
        for _ in 0..85 {
            f.frame(vec![], width);
        }
        f.frame(vec![button(end, false)], width);
        output = f.frame(vec![], width);
        let moved = text_rect(&output, "CMD 7").unwrap().center();
        let neighbor = text_rect(&output, if left { "CMD" } else { "CMD 6" })
            .unwrap()
            .center();
        assert!(moved.x > pinned.right() && moved.x < width, "{moved:?}");
        assert_eq!(moved.x < neighbor.x, left, "{moved:?} {neighbor:?}");
        assert_eq!(f.view.active_terminal(), Some(7));
    }
}

#[test]
fn variable_tab_titles_and_square_close_keep_their_bounds_until_release() {
    let width = 1260.;
    for (lang, zoom) in [(Language::En, 1.0), (Language::ZhCn, 1.33)] {
        let mut f = Fixture::new();
        f.files_open = false;
        f.session = Some("Workspace");
        f.ctx.set_zoom_factor(zoom);
        i18n::apply(&f.ctx, lang);
        let names = ["a.rs", "check-repository.py", "双语配置清单.json"];
        for name in names {
            std::fs::write(f.root.path().join(name), "live").unwrap();
            f.view
                .open_document(&f.ctx, &mut f.client, None, Path::new(name));
            f.editor(Path::new(name), width);
        }
        let rects = |out: &egui::FullOutput| names.map(|name| text_rect(out, name).unwrap());
        let start = f.frame(vec![], width);
        let titles = rects(&start);
        let short = titles[1].left() - titles[0].left();
        let long = titles[2].left() - titles[1].left();
        assert!(long > short + 30.);
        for (title, space) in titles.iter().zip([short, long]) {
            assert!((space - title.width() - 59.).abs() < 2.);
        }
        let x = titles[2].left() - 13. - 28.;
        let pos = egui::pos2(x, titles[1].center().y);
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![],
            vec![press(true)],
            vec![],
        ] {
            let out = f.frame(events, width);
            assert_eq!(rects(&out), titles);
            let button = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.contains(pos) && r.rect.height() < 30. => {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("square close hover");
            assert!((button.width() - 20.).abs() < 0.1 && (button.height() - 20.).abs() < 0.1);
            assert!((button.center() - pos).length() < 1.5);
            let lines=out.shapes.iter().filter(|s|matches!(&s.shape,
                egui::Shape::LineSegment{points:[a,b],stroke}
                    if button.contains(*a)&&button.contains(*b) && stroke.color==egui::Color32::WHITE
                        && stroke.width>=1.5 && (a.x-b.x).abs()>=8.
            )).count();
            assert_eq!(lines, 2);
        }
        f.frame(vec![press(false)], width);
        let closed = f.frame(vec![Event::PointerGone], width);
        assert!(text_rect(&closed, names[1]).is_none());
        assert_eq!(f.client.file.as_ref().unwrap().path, Path::new(names[2]));
        assert_eq!(text_rect(&closed, names[0]).unwrap(), titles[0]);
    }
}

fn alt_z() -> Event {
    Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::ALT,
    }
}

#[test]
fn compact_json_folds_without_moving_controls_and_switches_to_original_text() {
    for (language, zoom) in [
        (Language::ZhCn, 1.),
        (Language::En, 1.),
        (Language::ZhCn, 1.07),
        (Language::En, 1.33),
    ] {
        let mut f = Fixture::new();
        i18n::apply(&f.ctx, language);
        f.ctx.set_zoom_factor(zoom);
        f.session = Some("Shell");
        f.files_open = false;
        let width = 940.;
        let path = Path::new("compact.json");
        let source = format!(
            r#"{{"options":{{"items":[1,2]}},"message":"{}"}}"#,
            "字母ABC".repeat(55)
        );
        std::fs::write(f.root.path().join(path), &source).unwrap();
        f.view.open_document(&f.ctx, &mut f.client, None, path);
        wait(&mut f.client, |c| {
            c.file.as_ref().is_some_and(|s| s.data.is_some())
        });
        // egui applies zoom on the next pass and responses refer to the previous frame.
        for _ in 0..3 {
            f.frame(vec![], width);
        }
        let output = f.frame(vec![], width);
        let data = f.client.file.as_ref().unwrap().data.clone().unwrap();
        assert_eq!(f.view.preview_mut().word_wrap(&data), Some(true));
        let outer = egui::Id::new(("json-fold", 2usize));
        let inner = egui::Id::new(("json-fold", 3usize));
        let switch = egui::Id::new("document-preview-toggle");
        let hit = f.ctx.read_response(outer).unwrap().rect;
        let toggle = f.ctx.read_response(switch).unwrap().rect;
        let label = r#"  "options": {"#;
        let bounds = text_rect(&output, label).unwrap();
        let pos = hit.center();
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for (step, events) in [
            vec![Event::PointerMoved(pos)],
            vec![],
            vec![click(true)],
            vec![click(false)],
            vec![Event::PointerGone],
        ]
        .into_iter()
        .enumerate()
        {
            let frame = f.frame(events, width);
            if step < 3 {
                assert!(text_rect(&frame, r#"    "items": ["#).is_some());
            }
            assert_eq!(f.ctx.read_response(outer).unwrap().rect, hit);
            assert_eq!(f.ctx.read_response(switch).unwrap().rect, toggle);
            assert_eq!(text_rect(&frame, label), Some(bounds));
        }
        let folded = f.frame(vec![], width);
        assert!(text_rect(&folded, r#"    "items": ["#).is_none());
        assert!(f.ctx.read_response(inner).is_none());
        assert!(
            f.view
                .preview_mut()
                .json_folds(&data)
                .unwrap()
                .any(|(line, _, collapsed)| line == 2 && collapsed)
        );
        f.click(pos, width);
        f.frame(vec![], width);
        f.frame(vec![], width);
        assert!(f.ctx.read_response(inner).is_some());
        f.click(toggle.center(), width);
        let single = f.frame(vec![], width);
        let line = text_rect(&single, &source).unwrap();
        assert!(line.width() > width);
        let wrapped = f.frame(vec![alt_z()], width);
        let wrapped = text_rect(&wrapped, &source).unwrap();
        assert!(wrapped.height() > line.height() && wrapped.right() <= width);
        f.click(wrapped.left_top() + egui::vec2(5., 5.), width);
        let all = Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let copy = f.frame(vec![all, Event::Copy], width);
        assert!(
            copy.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(value) if value==&source))
        );
        f.editor(path, width);
        let frame = f.frame(vec![], width);
        assert!(text_rect(&frame, &source).unwrap().height() > line.height());
        let nowrap = f.frame(vec![alt_z()], width);
        assert!(text_rect(&nowrap, &source).unwrap().width() > width);
        assert!(!f.view.has_unsaved_edits());
        assert_eq!(
            std::fs::read_to_string(f.root.path().join(path)).unwrap(),
            source
        );
    }
}

#[test]
fn wrap_is_tab_local_and_reflows_plain_text_without_editing() {
    let mut f = Fixture::new();
    f.session = Some("Shell");
    f.files_open = false;
    let path = Path::new("long.txt");
    let line = "ABCDEFGHIJKLMNOPQRSTUVWXYZ".repeat(10);
    std::fs::write(f.root.path().join(path), format!("{line}\nlast")).unwrap();
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    let original = f.frame(vec![], 940.);
    assert!(text_rect(&original, &line).unwrap().width() > 940.);
    let wrapped = f.frame(vec![alt_z()], 940.);
    let wide = text_rect(&wrapped, &line).unwrap();
    let narrow = f.frame(vec![], 540.);
    let small = text_rect(&narrow, &line).unwrap();
    assert!(small.height() > wide.height() && small.right() <= 540.);
    assert!(text_rect(&narrow, "last").unwrap().top() >= small.bottom() - 1.);
    assert!(
        (text_rect(&narrow, "2").unwrap().top() - text_rect(&narrow, "last").unwrap().top()).abs()
            < 5.
    );
    f.editor(path, 940.);
    f.view
        .open_document(&f.ctx, &mut f.client, None, Path::new("src/app.rs"));
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    f.frame(vec![], 940.);
    let other = f.client.file.as_ref().unwrap().data.clone().unwrap();
    assert_eq!(f.view.preview_mut().word_wrap(&other), Some(false));
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    // Draw the restored editor before polling the new disk read. Its draft
    // and per-tab wrap choice are already available at this point.
    assert!(f.client.file.as_ref().unwrap().loading);
    let pending = f.ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(940., 720.))),
            ..Default::default()
        },
        |ui| {
            assert!(f.view.workspace(ui, &mut f.client, None, None));
        },
    );
    assert!(
        text_rect(&pending, &format!("{line}\nlast"))
            .unwrap()
            .height()
            >= wide.height()
    );
    wait(&mut f.client, |c| {
        c.file.as_ref().is_some_and(|s| s.data.is_some())
    });
    f.wait_for_editor(path, 940.);
    let restored = f.frame(vec![], 940.);
    assert!(
        text_rect(&restored, &format!("{line}\nlast"))
            .unwrap()
            .height()
            >= wide.height()
    );
    assert!(!f.view.has_unsaved_edits());
}

fn open_test_tab(f: &mut Fixture, path: &Path) {
    f.view.open_document(&f.ctx, &mut f.client, None, path);
    wait(&mut f.client, |c| {
        c.file
            .as_ref()
            .is_some_and(|s| !s.loading && s.data.is_some())
    });
    for _ in 0..3 {
        f.frame(vec![], 900.);
    }
}

#[test]
fn stopped_html_survives_tab_changes_until_an_explicit_restart() {
    let mut f = Fixture::new();
    f.session = Some("Shell");
    f.files_open = false;
    let path = Path::new("stopped.html");
    std::fs::write(
        f.root.path().join(path),
        "<main>Static</main><script>document.title='test'</script>",
    )
    .unwrap();
    open_test_tab(&mut f, path);
    f.editor(path, 900.);
    f.view.preview_mut().set_source(false);
    f.frame(vec![], 900.);
    stop_html(&mut f, 900.);
    open_test_tab(&mut f, Path::new("src/app.rs"));
    assert!(!f.view.preview_mut().stop_html_preview());
    open_test_tab(&mut f, path);
    assert_eq!(f.view.preview_mut().html_preview_status(), "stopped");
    f.client.reload_file();
    wait(&mut f.client, |c| !c.file.as_ref().unwrap().loading);
    f.frame(vec![], 900.);
    assert_eq!(f.view.preview_mut().html_preview_status(), "stopped");
    f.view.preview_mut().resume_html_preview();
    f.frame(vec![], 900.);
    assert_eq!(f.view.preview_mut().html_preview_status(), "starting");
}

#[test]
fn json_keeps_the_top_field_across_zoom_wrap_resize_and_tab_changes() {
    let mut f = Fixture::new();
    f.session = Some("Shell");
    f.files_open = false;
    let path = Path::new("wrapped.json");
    let fields = (0..240)
        .map(|i| format!(r#""field_{i:03}":"{}""#, "abcdef".repeat(42)))
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(f.root.path().join(path), format!("{{{fields}}}")).unwrap();
    open_test_tab(&mut f, path);
    f.editor(path, 900.);
    f.view.preview_mut().set_source(false);
    for _ in 0..4 {
        f.frame(vec![], 900.);
    }
    for _ in 0..3 {
        f.frame(
            vec![
                Event::PointerMoved(egui::pos2(363., 250.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0., -430.),
                    modifiers: Modifiers::NONE,
                },
            ],
            900.,
        );
        for _ in 0..20 {
            f.frame(vec![], 900.);
        }
    }
    let top = |f: &mut Fixture, width| {
        for _ in 0..4 {
            f.frame(vec![], width);
        }
        f.frame(vec![], width)
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && s.clip_rect
                        .intersects(t.galley.rect.translate(t.pos.to_vec2()))
                    && t.galley.job.text.contains("field_")
                {
                    return Some(t.galley.job.text.clone());
                }
                None
            })
            .unwrap()
    };
    let before = top(&mut f, 900.);
    assert!(!before.contains("field_000"));
    open_test_tab(&mut f, Path::new("src/app.rs"));
    open_test_tab(&mut f, path);
    assert_eq!(top(&mut f, 900.), before);
    assert_eq!(top(&mut f, 680.), before);
    f.ctx.set_zoom_factor(1.07);
    assert_eq!(top(&mut f, 680.), before);
    for _ in 0..2 {
        f.frame(vec![alt_z()], 680.);
        assert_eq!(top(&mut f, 680.), before);
    }
}

#[test]
fn toggling_wrap_keeps_keyboard_selection_and_editor_caret_visible() {
    let mut f = Fixture::new();
    f.files_open = false;
    f.session = Some("Shell");
    let path = Path::new("sample.txt");
    let text = format!("a\t{}", "abcdef".repeat(1200));
    std::fs::write(f.root.path().join(path), &text).unwrap();
    open_test_tab(&mut f, path);
    let output = f.frame(vec![], 900.);
    let first = text_rect(&output, &text[..4000]).unwrap();
    f.click(first.left_center() + egui::vec2(20., 0.), 900.);
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    f.frame(vec![key(egui::Key::A, Modifiers::COMMAND)], 900.);
    f.frame(vec![alt_z()], 900.);
    let output = f.frame(vec![Event::Copy], 900.);
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&text))
    );
    f.frame(vec![alt_z()], 900.);
    let editor = f.editor(path, 900.);
    f.click(editor.rect.left_top() + egui::vec2(20., 10.), 900.);
    for event in [key(egui::Key::End, Modifiers::NONE), alt_z(), alt_z()] {
        f.frame(vec![event], 900.);
        for _ in 0..5 {
            f.frame(vec![], 900.);
        }
        let output = f.frame(vec![], 900.);
        let state = egui::text_edit::TextEditState::load(&f.ctx, editor.id).unwrap();
        let cursor = state.cursor.char_range().unwrap().primary;
        assert_eq!(cursor.index.0, text.len());
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text==text && s.clip_rect.intersects(t.galley.pos_from_cursor(cursor).translate(t.pos.to_vec2())))));
    }
}
