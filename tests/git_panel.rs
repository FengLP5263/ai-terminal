use ai_terminal::{
    appearance,
    git::{Commit, FileChange, GitError, Snapshot},
    git_ui::{Actions, GitView},
    i18n::{self, Language},
    model::Workspace,
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

fn fixture() -> Snapshot {
    Snapshot {
        root: "C:/Projects/demo".into(),
        git_dir: "C:/Projects/demo/.git".into(),
        common_dir: "C:/Projects/demo/.git".into(),
        branch: "feature/native-git".into(),
        detached: false,
        unborn: false,
        added: 3,
        deleted: 1,
        total_files: 1,
        partial: false,
        omitted_files: 0,
        more: true,
        files: vec![FileChange {
            path: "src/终端.rs".into(),
            index: ' ',
            worktree: 'M',
            added: 3,
            deleted: 1,
            binary: false,
            omitted: false,
        }],
        commits: vec![Commit {
            id: "1234567890abcdef1234567890abcdef12345678".into(),
            parents: vec![],
            author: "Fixture".into(),
            timestamp: 0,
            subject: "feat: local Git panel".into(),
        }],
    }
}
fn text_rect(output: &egui::FullOutput, value: &str) -> Option<Rect> {
    fn find(shape: &egui::Shape, value: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.job.text == value => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, value)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, value))
}

fn file_icon_before(output: &egui::FullOutput, label: Rect) -> Option<&egui::epaint::TextShape> {
    output.shapes.iter().find_map(|shape| {
        let egui::Shape::Text(text) = &shape.shape else {
            return None;
        };
        let font = &text.galley.job.sections.first()?.format.font_id;
        let bounds = text.visual_bounding_rect();
        let gap = label.left() - bounds.right();
        let file_icon = matches!(&font.family, egui::FontFamily::Name(name) if name.as_ref() == "file-icons")
            || text.galley.job.text == "\u{eae8}";
        (file_icon
            && (bounds.center().y - label.center().y).abs() < 3.0
            && (0.0..14.0).contains(&gap))
        .then_some(text)
    })
}

#[test]
fn standalone_diff_messages_are_centered_below_controls_even_when_wrapped() {
    use ai_terminal::git::{FilePatch, PatchResult, PatchSource};
    use std::sync::Arc;
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let path = "git-samples/sample.bin";
    let patch = |binary| {
        Some(Arc::new(FilePatch {
            source: PatchSource::WorkingTree,
            path: path.into(),
            presentation: ai_terminal::git::syntax::prepare(path, &[], || false),
            lines: vec![],
            binary,
            partial: false,
            first_parent: false,
            base_commit: None,
            changes: None,
            max_columns: 0,
        }))
    };
    for (data, error, message) in [
        (
            patch(true),
            None,
            "Binary file changed; text diff is unavailable.",
        ),
        (patch(false), None, "File is empty."),
        (None, None, "Reading file diff…"),
        (None, Some(GitError::Missing), "Could not read file diff"),
        (
            None,
            Some(GitError::InvalidUtf8),
            "File content is not valid UTF-8 and cannot be displayed accurately.",
        ),
    ] {
        let result = PatchResult {
            source: PatchSource::WorkingTree,
            path: path.into(),
            loading: data.is_none() && error.is_none(),
            data,
            error,
        };
        for (width, scale) in [(1050., 1.0), (630., 1.455), (230., 2.055)] {
            ctx.set_zoom_factor(scale);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 400.0))),
                ..Default::default()
            };
            // egui applies zoom changes using the previous viewport for one frame.
            let _ = ctx.run_ui(input.clone(), |_| {});
            let mut body = Rect::NOTHING;
            let output = ctx.run_ui(input, |ui| {
                body = ui.available_rect_before_wrap();
                body.min.y += ai_terminal::chrome::CONTROL;
                assert!(!ai_terminal::git_ui::diff::show(ui, &result));
            });
            let text = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.job.text == message => Some(t),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {message}"));
            let notice = text.galley.rect.translate(text.pos.to_vec2());
            assert!(
                (notice.center().y - body.center().y).abs() < 1.5,
                "{notice:?} in {body:?}"
            );
            for row in &text.galley.rows {
                let line = row.rect().translate(text.pos.to_vec2());
                assert!(
                    (line.center().x - body.center().x).abs() < 1.5,
                    "{line:?} in {body:?}"
                );
            }
            if width < 250. && matches!(result.error, Some(GitError::InvalidUtf8)) {
                assert!(text.galley.rows.len() > 1, "{notice:?} in {body:?}");
            }
            assert!(text_rect(&output, "Inline").is_none());
            assert!(text_rect(&output, "Side by side").is_none());
        }
    }
}

#[test]
fn historical_diff_copies_displayed_text_in_inline_and_split_layouts() {
    use ai_terminal::git::{FilePatch, PatchKind, PatchLine, PatchResult, PatchSource};
    use std::sync::Arc;

    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let source = PatchSource::Commit("1".repeat(40));
    let path = "docs/copy.txt";
    let old_first = "旧版 👩🏽‍💻";
    let old_second = "  shared declaration: original";
    let new = "  shared declaration: changed";
    let lines = [
        (PatchKind::Deleted, Some(1), None, old_first),
        (PatchKind::Deleted, Some(2), None, old_second),
        (PatchKind::Added, None, Some(1), new),
        (PatchKind::Context, Some(3), Some(2), "Common context"),
    ]
    .map(|(kind, old, new, text)| PatchLine {
        kind,
        old,
        new,
        text: text.into(),
    })
    .to_vec();
    let result = PatchResult {
        source: source.clone(),
        path: path.into(),
        data: Some(Arc::new(FilePatch {
            source,
            path: path.into(),
            presentation: ai_terminal::git::syntax::prepare(path, &lines, || false),
            lines,
            binary: false,
            partial: false,
            first_parent: true,
            base_commit: Some("2".repeat(40)),
            changes: None,
            max_columns: 32,
        })),
        error: None,
        loading: false,
    };
    let frame = |result: &PatchResult, width, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 600.0))),
                events,
                ..Default::default()
            },
            |ui| assert!(!ai_terminal::git_ui::diff::show(ui, result)),
        )
    };
    use ai_terminal::{git_ui::diff::apply_layout, model::GitDiffLayout};
    apply_layout(&ctx, GitDiffLayout::Inline);
    frame(&result, 900.0, vec![]);
    let rendered = frame(&result, 900.0, vec![]);
    let start = text_rect(&rendered, old_first).unwrap();
    let end = text_rect(&rendered, new).unwrap();
    let from = Pos2::new(start.left() + 1.0, start.center().y);
    let to = Pos2::new(end.right() + 5.0, end.center().y);
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &result,
        900.0,
        vec![Event::PointerMoved(from), pointer(from, true)],
    );
    frame(&result, 900.0, vec![Event::PointerMoved(to)]);
    frame(&result, 900.0, vec![pointer(to, false)]);

    let copied = frame(&result, 900.0, vec![Event::Copy]);
    let expected = format!("{old_first}\n{old_second}\n{new}");
    assert!(copied.platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyText(text) if text == &expected)
    ));

    let mut reread = result.clone();
    let refreshed = Arc::make_mut(reread.data.as_mut().unwrap());
    refreshed.lines.truncate(1);
    refreshed.presentation = ai_terminal::git::syntax::prepare(path, &refreshed.lines, || false);
    assert!(
        !frame(&reread, 900.0, vec![Event::Copy])
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::CopyText(_)))
    );

    apply_layout(&ctx, GitDiffLayout::SideBySide);
    frame(&result, 1200.0, vec![Event::PointerGone]);
    let split = frame(&result, 1200.0, vec![]);
    let old = text_rect(&split, old_first).unwrap();
    let added = text_rect(&split, new).unwrap();
    assert!(added.left() - old.left() > 500.0);
    let last = text_rect(&split, old_second).unwrap();
    assert!((last.center().y - added.center().y).abs() < 1.0);
    assert!(old.center().y < added.center().y);
    let from = Pos2::new(old.left() + 1.0, old.center().y);
    let to = Pos2::new(last.right() + 5.0, last.center().y);
    frame(
        &result,
        1200.0,
        vec![Event::PointerMoved(from), pointer(from, true)],
    );
    frame(&result, 1200.0, vec![Event::PointerMoved(to)]);
    frame(&result, 1200.0, vec![pointer(to, false)]);
    let copied = frame(&result, 1200.0, vec![Event::Copy]);
    let expected = format!("{old_first}\n{old_second}");
    assert!(copied.platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyText(text) if text == &expected)
    ));

    for (language, inline, parallel, parent) in [
        (
            Language::En,
            "Inline",
            "Side by side",
            "Against first parent",
        ),
        (Language::ZhCn, "行内", "并排", "相对第一父提交"),
    ] {
        i18n::apply(&ctx, language);
        for scale in [1.0, 1.33, 2.0] {
            ctx.set_zoom_factor(scale);
            for layout in [GitDiffLayout::SideBySide, GitDiffLayout::Inline] {
                apply_layout(&ctx, layout);
                let width = 760.0;
                frame(&result, width, vec![Event::PointerGone]);
                let output = frame(&result, width, vec![]);
                assert!(text_rect(&output, inline).is_none());
                assert!(text_rect(&output, parallel).is_none());
                assert!(text_rect(&output, parent).is_none());
                let old = text_rect(&output, old_first).unwrap();
                let new = text_rect(&output, new).unwrap();
                assert!(text_rect(&output, "2222222 → 1111111").is_none());
                if layout == GitDiffLayout::SideBySide {
                    assert!(new.left() - old.left() > 320.);
                } else {
                    assert!((new.left() - old.left()).abs() < 2.);
                }
            }
        }
    }
}

fn working_tree_diff() -> ai_terminal::git::PatchResult {
    use ai_terminal::git::{FilePatch, PatchKind, PatchLine, PatchResult};
    let mut lines = vec![
        PatchLine {
            kind: PatchKind::Deleted,
            old: Some(3),
            new: None,
            text: "old value".into(),
        },
        PatchLine {
            kind: PatchKind::Added,
            old: None,
            new: Some(3),
            text: "new value".into(),
        },
    ];
    lines.extend((4..6000).map(|n| PatchLine {
        kind: PatchKind::Context,
        old: Some(n),
        new: Some(n),
        text: format!("context {n}"),
    }));
    let presentation = ai_terminal::git::syntax::Presentation {
        rows: (0..lines.len())
            .map(|source| ai_terminal::git::syntax::Row {
                source,
                ..Default::default()
            })
            .collect(),
        indent_width: 2,
    };
    PatchResult {
        source: ai_terminal::git::PatchSource::WorkingTree,
        path: "package-lock.json".into(),
        data: Some(std::sync::Arc::new(FilePatch {
            source: ai_terminal::git::PatchSource::WorkingTree,
            path: "package-lock.json".into(),
            lines,
            binary: false,
            partial: false,
            first_parent: false,
            base_commit: None,
            changes: None,
            max_columns: 20,
            presentation,
        })),
        error: None,
        loading: false,
    }
}

#[test]
fn split_divider_tracks_the_pointer_clamps_resets_and_recovers_after_inline_fallback() {
    use ai_terminal::git_ui::diff;
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let patch = working_tree_diff();
    let frame = |width, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                assert!(!diff::show(ui, &patch));
            },
        )
    };
    let divider = |out: &egui::FullOutput| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::LineSegment { points: [a, b], .. }
                if a.x == b.x && (a.y - b.y).abs() > 400.0 =>
            {
                Some(a.x)
            }
            _ => None,
        })
    };
    let pos = |x| Pos2::new(x, 175.0);
    let start = frame(1200.0, vec![]);
    let center = divider(&start).unwrap();
    assert!((center - 600.0).abs() < 1.0);
    let x = center - 1.0;
    let hover = frame(1200.0, vec![Event::PointerMoved(pos(x))]);
    assert_eq!(
        hover.platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    frame(1200.0, pointer(pos(x), true));
    let drag = frame(1200.0, vec![Event::PointerMoved(pos(x + 180.0))]);
    assert_eq!(
        drag.platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    assert!((divider(&drag).unwrap() - center - 180.0).abs() < 0.1);
    let style = ctx.global_style();
    for (out, expected) in [
        (&start, style.visuals.widgets.noninteractive.bg_stroke),
        (&hover, style.visuals.widgets.hovered.fg_stroke),
        (&drag, style.visuals.widgets.active.fg_stroke),
    ] {
        let x = divider(out).unwrap();
        assert!(out.shapes.iter().any(|entry| matches!(
            entry.shape,
            egui::Shape::LineSegment { points: [a,b], stroke }
                if a.x == x && b.x == x && (a.y-b.y).abs() > 400.0 && stroke == expected
        )));
    }
    for (target, expected) in [(-12.0, 100.5), (1210.0, 1099.5)] {
        let out = frame(1200.0, vec![Event::PointerMoved(pos(target))]);
        assert!((divider(&out).unwrap() - expected).abs() < 1.0);
    }
    let release = frame(1200.0, pointer(pos(x + 120.0), false));
    let stop = divider(&release).unwrap();
    assert!((stop - center - 120.0).abs() < 0.1, "{stop}");
    let old = text_rect(&release, "old value").unwrap();
    let new = text_rect(&release, "new value").unwrap();
    assert_eq!(old.top(), new.top());
    assert_eq!(old.left(), text_rect(&start, "old value").unwrap().left());
    assert!((new.left() - text_rect(&start, "new value").unwrap().left() - 120.0).abs() < 1.0);

    // The resized panes must still scroll together when the wheel is over the right pane.
    frame(
        1200.0,
        vec![
            Event::PointerMoved(pos(stop + 100.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, -160.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..30 {
        frame(1200.0, vec![]);
    }
    let scrolled = frame(1200.0, vec![]);
    assert!(text_rect(&scrolled, "old value").is_none());
    assert!(text_rect(&scrolled, "new value").is_none());
    let rows = scrolled
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == "context 20" => Some(t.pos),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].x < stop && rows[1].x > stop);
    assert!((rows[0].y - rows[1].y).abs() < 1.0);
    assert_eq!(divider(&scrolled), Some(stop));

    assert!(divider(&frame(480.0, vec![Event::PointerGone])).is_none());
    let restored = frame(1000.0, vec![]);
    let resized = divider(&restored).unwrap();
    assert!((resized - 600.0).abs() < 1.0);
    // Reset works near the bottom of the divider as well as beside the header.
    let at = Pos2::new(resized, 580.0);
    for _ in 0..2 {
        frame(1000.0, pointer(at, true));
        frame(1000.0, pointer(at, false));
    }
    let reset = frame(1000.0, vec![Event::PointerGone]);
    assert!((divider(&reset).unwrap() - 500.0).abs() < 1.0);
}

#[test]
fn file_diff_is_read_only_and_keeps_text_colors_over_red_green_backgrounds() {
    use ai_terminal::chrome;
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let result = working_tree_diff();
    let frame = |events| {
        let mut close = false;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                close = ai_terminal::git_ui::diff::show(ui, &result);
            },
        );
        (out, close)
    };
    frame(vec![]);
    let (out, _) = frame(vec![Event::Text("MUST NOT EDIT".into())]);
    assert!(text_rect(&out, "Read only").is_some());
    assert!(text_rect(&out, "Local changes").is_some());
    let title = text_rect(&out, "package-lock.json").unwrap();
    assert!(file_icon_before(&out, title).is_some());

    assert!(text_rect(&out, "old value").is_some());
    assert!(text_rect(&out, "new value").is_some());
    assert!(
        text_rect(&out, "context 5000").is_none(),
        "offscreen history should not be laid out"
    );
    assert!(out.shapes.len() < 180, "all diff rows were painted");
    for (text, color) in [
        ("old value", egui::Color32::WHITE),
        ("new value", egui::Color32::WHITE),
        ("−", chrome::FAILED),
        ("+", chrome::COMPLETED),
    ] {
        let shape = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    if t.galley.job.text == text {
                        Some(t)
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(shape.galley.job.sections[0].format.color, color);
    }
    for color in [
        egui::Color32::from_rgb(51, 25, 32),
        egui::Color32::from_rgb(36, 55, 41),
    ] {
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(rect) if rect.fill == color)),
            "Diff background must distinguish old and new lines"
        );
    }
    assert!(
        (ctx.read_response(egui::Id::new("git-diff-close"))
            .unwrap()
            .rect
            .right()
            - 900.0)
            .abs()
            < 1.0
    );
    let pos = ctx
        .read_response(egui::Id::new("git-diff-close"))
        .expect("close control")
        .rect
        .center();
    frame(pointer(pos, true));
    let (_, closed) = frame(pointer(pos, false));
    assert!(closed);
}
fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

#[test]
fn opened_file_highlight_survives_hover_switches_with_the_file_and_clears_on_close() {
    use ai_terminal::git::{CommitDetails, CommitFile, GitClient, Inspection, PatchResult};
    use std::sync::Arc;
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let snapshot = fixture();
    let id = snapshot.commits[0].id.clone();
    let mut client = GitClient::new(ctx.clone());
    client.snapshot = Some(Arc::new(snapshot));
    client.watching = true;
    client.inspection = Some(Inspection {
        id: id.clone(),
        data: Some(Arc::new(CommitDetails {
            id: id.clone(),
            message: "fixture".into(),
            parents: vec![],
            files: ["first.json", "second.json"]
                .into_iter()
                .map(|path| CommitFile {
                    path: path.into(),
                    status: 'M',
                    added: 1,
                    deleted: 1,
                    binary: false,
                })
                .collect(),
            total_files: 2,
            added: 2,
            deleted: 2,
            partial: false,
        })),
        error: None,
        loading: false,
    });
    let mut view = GitView::default();
    view.set_history(true);
    fn frame(
        ctx: &egui::Context,
        view: &mut GitView,
        client: &GitClient,
        events: Vec<Event>,
    ) -> egui::FullOutput {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            },
            |ui| {
                view.panel(ui, Some(client), &mut true);
            },
        )
    }
    frame(&ctx, &mut view, &client, vec![]);
    frame(&ctx, &mut view, &client, vec![]);
    let row = ctx
        .read_response(egui::Id::new(("git-commit-row", &id)))
        .unwrap()
        .rect;
    for pressed in [true, false] {
        frame(&ctx, &mut view, &client, pointer(row.center(), pressed));
    }
    frame(&ctx, &mut view, &client, vec![]);
    let first = ctx
        .read_response(egui::Id::new(("git-commit-file", &id, "first.json")))
        .unwrap()
        .rect;
    let second = ctx
        .read_response(egui::Id::new(("git-commit-file", &id, "second.json")))
        .unwrap()
        .rect;
    let selected = |out: &egui::FullOutput, rect: Rect| {
        out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Rect(r) if r.fill==ai_terminal::chrome::WORKING && (r.rect.center().y-rect.center().y).abs()<0.5 && r.rect.width()==2.0))
    };
    let opened = |id: &str, path: &str| {
        Some(PatchResult {
            source: ai_terminal::git::PatchSource::Commit(id.into()),
            path: path.into(),
            data: None,
            error: None,
            loading: true,
        })
    };
    client.patch = opened(&id, "first.json");
    let out = frame(
        &ctx,
        &mut view,
        &client,
        vec![Event::PointerMoved(second.center())],
    );
    assert!(
        selected(&out, first) && !selected(&out, second),
        "hover must not move the active file indication"
    );
    client.patch = opened(&id, "second.json");
    let out = frame(&ctx, &mut view, &client, vec![Event::PointerGone]);
    assert!(!selected(&out, first) && selected(&out, second));
    client.patch = opened(&"b".repeat(40), "second.json");
    let out = frame(&ctx, &mut view, &client, vec![]);
    assert!(
        !selected(&out, second),
        "matching paths from another commit must not appear selected"
    );
    client.patch = None;
    let out = frame(&ctx, &mut view, &client, vec![]);
    assert!(!selected(&out, first) && !selected(&out, second));
}

#[test]
fn syntax_coloring_and_indentation_do_not_show_raw_git_headers_or_use_diff_text_colors() {
    use ai_terminal::{
        chrome,
        git::{
            FilePatch, PatchKind, PatchLine, PatchResult,
            syntax::{Presentation, Row, Token},
        },
    };
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    #[cfg(windows)]
    let _renderer = egui_term::TextRendererSession::new(&ctx);
    let text = "    \"count\": 42, // 🔥 ⛔ 👩🏽‍💻";
    let number = text.find("42").unwrap();
    let key = [137, 180, 250];
    let numeric = [250, 179, 135];
    let tokens = vec![
        Token {
            end: number as u32,
            color: key,
            literal_or_comment: true,
            italics: false,
        },
        Token {
            end: (number + 2) as u32,
            color: numeric,
            literal_or_comment: false,
            italics: false,
        },
        Token {
            end: text.len() as u32,
            color: [205, 214, 244],
            literal_or_comment: true,
            italics: true,
        },
    ];
    let patch = FilePatch {
        source: ai_terminal::git::PatchSource::Commit("a".repeat(40)),
        path: "config.json".into(),
        lines: vec![
            PatchLine {
                kind: PatchKind::Note,
                old: None,
                new: None,
                text: "new file mode 100644".into(),
            },
            PatchLine {
                kind: PatchKind::Hunk,
                old: None,
                new: None,
                text: "@@ -1 +1 @@".into(),
            },
            PatchLine {
                kind: PatchKind::Deleted,
                old: Some(1),
                new: None,
                text: text.into(),
            },
            PatchLine {
                kind: PatchKind::Added,
                old: None,
                new: Some(1),
                text: text.into(),
            },
        ],
        binary: false,
        partial: false,
        first_parent: false,
        base_commit: None,
        changes: None,
        max_columns: 20,
        presentation: Presentation {
            rows: vec![
                Row {
                    source: 2,
                    indent: 4,
                    tokens: tokens.clone(),
                },
                Row {
                    source: 3,
                    indent: 4,
                    tokens,
                },
            ],
            indent_width: 2,
        },
    };
    let result = PatchResult {
        source: patch.source.clone(),
        path: patch.path.clone(),
        data: Some(std::sync::Arc::new(patch)),
        error: None,
        loading: false,
    };
    let frame = || {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                ai_terminal::git_ui::diff::show(ui, &result);
            },
        )
    };
    frame();
    let out = frame();
    assert!(text_rect(&out, "new file mode 100644").is_none());
    assert!(text_rect(&out, "@@ -1 +1 @@").is_none());
    let colors: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.job.text == text {
                    Some(
                        t.galley
                            .job
                            .sections
                            .iter()
                            .map(|s| s.format.color)
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                }
            } else {
                None
            }
        })
        .collect();
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0], colors[1]);
    assert_eq!(
        colors[0][0],
        egui::Color32::from_rgb(key[0], key[1], key[2])
    );
    assert_eq!(
        colors[0][1],
        egui::Color32::from_rgb(numeric[0], numeric[1], numeric[2])
    );
    assert!(!colors[0].contains(&chrome::COMPLETED) && !colors[0].contains(&chrome::FAILED));
    assert!(colors[0].contains(&egui::Color32::TRANSPARENT));
    #[cfg(windows)]
    assert_eq!(
        out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.calc_bounds().center().y > chrome::CONTROL && mesh.vertices.iter().all(|v| v.color == egui::Color32::WHITE))).count(),
        6,
        "Both deleted and added rows must paint three native color emoji overlays"
    );
    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==egui::Color32::from_rgb(42,41,38))));
}
#[test]
fn git_view_tabs_stay_put_during_hover_click_and_refresh() {
    for (locale, changes, history) in [
        (Language::ZhCn, "更改", "提交历史"),
        (Language::En, "Changes", "History"),
    ] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, locale);
        let mut git = ai_terminal::git::GitClient::new(ctx.clone());
        for scale in [1.0, 1.07, 1.33, 2.0] {
            ctx.set_zoom_factor(scale);
            let mut view = GitView::default();
            let mut frame = |events, count| {
                git.watching = count != 10;
                git.loading = count == 9;
                git.error = (count == 112).then_some(GitError::Missing);
                git.snapshot = Some(std::sync::Arc::new(Snapshot {
                    files: vec![],
                    total_files: count,
                    partial: count > 100,
                    ..fixture()
                }));
                let out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(320.0, 500.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        view.contents_without_header(ui, Some(&git));
                    },
                );
                let full_label = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) if t.galley.job.text == label => {
                                assert!(!t.galley.elided, "{label} truncated at {scale}×");
                                Some(Rect::from_min_size(t.pos, t.galley.size()))
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let left = full_label(&format!("{changes} ({count})"));
                let right = full_label(history);
                assert!(left.right() < right.left());
                (
                    left.min,
                    right,
                    text_rect(&out, "feat: local Git panel").is_some(),
                )
            };
            frame(vec![Event::PointerGone], 0);
            let (left, right, _) = frame(vec![], 0);
            for (pos, show_history) in [(right.center(), true), (left + egui::vec2(8., 5.), false)]
            {
                for events in [
                    vec![Event::PointerMoved(pos)],
                    vec![],
                    pointer(pos, true),
                    pointer(pos, false),
                    vec![Event::PointerGone],
                ] {
                    let (a, b, _) = frame(events, 0);
                    assert_eq!((a, b), (left, right), "{history} at {scale}×");
                }
                for count in [0, 9, 10, 112, 10001, 0] {
                    let (a, b, visible) = frame(vec![], count);
                    assert_eq!(
                        (a, b),
                        (left, right),
                        "{history} at {scale}×, {count} files"
                    );
                    assert_eq!(visible, show_history);
                }
            }
        }
    }
}

#[test]
fn real_controls_switch_history_expand_commit_request_more_and_refresh() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let snapshot = fixture();
    let mut view = GitView::default();
    let mut tick = 0;
    let mut frame = |events| {
        tick += 1;
        let mut action = Actions::default();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(340.0, 700.0))),
                time: Some(tick as f64 * 0.1),
                events,
                ..Default::default()
            },
            |ui| {
                action = view.contents(ui, Some(&snapshot), None, false, false, 50);
            },
        );
        (output, action)
    };
    frame(vec![]);
    let (out, _) = frame(vec![]);
    assert!(text_rect(&out, "src/终端.rs").is_some());
    let pos = text_rect(&out, "History").unwrap().center();
    frame(pointer(pos, true));
    let (out, _) = frame(pointer(pos, false));
    let (out, _) = if text_rect(&out, "feat: local Git panel").is_none() {
        frame(vec![])
    } else {
        (out, Actions::default())
    };
    let pos = text_rect(&out, "feat: local Git panel").unwrap().center();
    frame(pointer(pos, true));
    let (_, action) = frame(pointer(pos, false));
    assert_eq!(
        action.inspect.as_deref(),
        Some(snapshot.commits[0].id.as_str())
    );
    let (out, _) = frame(vec![]);
    assert!(text_rect(&out, "Reading commit files…").is_some());
    let pos = text_rect(&out, "Load more commits").unwrap().center();
    frame(pointer(pos, true));
    let (_, actions) = frame(pointer(pos, false));
    assert!(actions.more);
    let (out, _) = frame(vec![]);
    let pos = text_rect(&out, "Refresh").unwrap().center();
    frame(pointer(pos, true));
    let (_, actions) = frame(pointer(pos, false));
    assert!(actions.refresh);
    let pos = ctx
        .read_response(egui::Id::new("git-close"))
        .unwrap()
        .rect
        .center();
    frame(pointer(pos, true));
    let (_, actions) = frame(pointer(pos, false));
    assert!(actions.close);
}
#[test]
fn missing_git_non_repository_and_unborn_states_are_explicit_and_settings_are_compatible() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let mut view = GitView::default();
    let out = ctx.run_ui(Default::default(), |ui| {
        view.contents(ui, None, None, false, true, 50);
    });
    assert!(text_rect(&out, "The current directory is not in a Git repository.").is_some());
    let out = ctx.run_ui(Default::default(), |ui| {
        view.contents(ui, None, Some(&GitError::Missing), false, false, 50);
    });
    assert!(
        text_rect(
            &out,
            "Git was not found. Install Git for Windows, then refresh."
        )
        .is_some()
    );
    let mut snapshot = fixture();
    snapshot.unborn = true;
    snapshot.commits.clear();
    let out = ctx.run_ui(Default::default(), |ui| {
        view.contents(ui, Some(&snapshot), None, false, false, 50);
    });
    assert!(text_rect(&out, "No commits yet").is_some());
    snapshot.files.clear();
    snapshot.total_files = 0;
    for history in [false, true] {
        view.set_history(history);
        let out = ctx.run_ui(Default::default(), |ui| {
            view.contents(ui, Some(&snapshot), None, false, false, 50);
        });
        assert_eq!(text_rect(&out, "No commits yet").is_some(), !history);
        assert_eq!(
            text_rect(&out, "This branch has no commits yet.").is_some(),
            history
        );
        assert!(text_rect(&out, "Working tree clean").is_none());
    }
    let old: Workspace = serde_json::from_str(r#"{"sessions":[],"active":null,"ui":{}}"#).unwrap();
    assert!(!old.ui.git_panel_open);
}

#[test]
fn long_commit_subjects_keep_a_compact_row_inside_narrow_panels() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    let mut snapshot = fixture();
    snapshot.commits[0].subject =
        "fix: preserve active terminal during all repository layout changes and session switches"
            .into();
    let mut view = GitView::default();
    view.set_history(true);
    let mut last = None;
    for _ in 0..3 {
        last = Some(ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(240.0, 700.0))),
                ..Default::default()
            },
            |ui| {
                view.contents(ui, Some(&snapshot), None, false, false, 50);
            },
        ));
    }
    let rect = text_rect(last.as_ref().unwrap(), &snapshot.commits[0].subject).unwrap();
    assert!(
        rect.width() <= 240.0,
        "Commit text escaped its panel: {rect:?}"
    );
    assert!(
        rect.height() <= 22.0,
        "The history must keep one row per commit"
    );
}

#[test]
fn history_rows_are_contiguous_at_fractional_scales() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    let mut snapshot = fixture();
    let mut parent = snapshot.commits[0].clone();
    parent.id = "a".repeat(40);
    parent.subject = "修复 🧪 mixed title".into();
    snapshot.commits[0].parents.push(parent.id.clone());
    snapshot.commits.push(parent);
    let mut view = GitView::default();
    view.set_history(true);
    for scale in [1.0, 1.455, 2.055] {
        ctx.set_zoom_factor(scale);
        for _ in 0..2 {
            let _ = ctx.run_ui(Default::default(), |ui| {
                view.contents(ui, Some(&snapshot), None, false, false, 50);
            });
        }
        let row = |n: usize| {
            ctx.read_response(egui::Id::new(("git-commit-row", &snapshot.commits[n].id)))
                .unwrap()
                .rect
        };
        assert!((row(0).height() - 22.0).abs() < 0.5);
        assert!((row(0).bottom() - row(1).top()).abs() < 0.5);
    }
}

#[test]
fn hovering_a_commit_subject_only_enlarges_its_own_node() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    let mut snapshot = fixture();
    let mut older = snapshot.commits[0].clone();
    older.id = "b".repeat(40);
    older.subject = "Second subject".into();
    snapshot.commits[0].parents.push(older.id.clone());
    snapshot.commits.push(older);
    let mut view = GitView::default();
    view.set_history(true);
    let mut frame = |event| {
        ctx.run_ui(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ui| {
                let actions = view.contents(ui, Some(&snapshot), None, false, false, 50);
                assert!(!actions.close && actions.file.is_none());
            },
        )
    };
    let nodes = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c)
                    if c.fill == egui::Color32::from_rgb(42, 219, 92) && c.radius >= 4.0 =>
                {
                    Some((c.center, c.radius))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    frame(Event::PointerGone);
    let start = frame(Event::PointerGone);
    let label = text_rect(&start, "Second subject").unwrap();
    let before = nodes(&start);
    assert_eq!(before.len(), 2);
    let hover = frame(Event::PointerMoved(label.center()));
    assert_eq!(text_rect(&hover, "Second subject").unwrap(), label);
    assert_eq!(nodes(&hover), [before[0], (before[1].0, before[1].1 + 1.0)]);
    let head = frame(Event::PointerMoved(before[0].0));
    assert_eq!(nodes(&head), [(before[0].0, before[0].1 + 1.0), before[1]]);
    assert_eq!(
        nodes(&frame(Event::PointerMoved(Pos2::new(120.0, 260.0)))),
        before
    );

    // Expand the lower row so the upper row should not move. Hovering the
    // upper row must not make it look like a second expanded commit.
    let row_fill = |out: &egui::FullOutput, pos| {
        out.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.rect.contains(pos) && r.rect.height() < 30. => Some(r.fill),
            _ => None,
        })
    };
    let pos = label.center();
    let hover_fill = row_fill(&hover, pos).unwrap();
    frame(Event::PointerMoved(pos));
    for pressed in [true, false] {
        let out = frame(Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        });
        assert_eq!(text_rect(&out, "Second subject").unwrap(), label);
        if pressed {
            assert_ne!(row_fill(&out, pos).unwrap(), hover_fill);
        }
    }
    let first = before[0].0;
    let expanded = frame(Event::PointerMoved(first));
    assert_eq!(text_rect(&expanded, "Second subject").unwrap(), label);
    assert_eq!(row_fill(&expanded, first), Some(hover_fill));
    assert_eq!(
        row_fill(&expanded, pos),
        Some(ai_terminal::chrome::SELECTED)
    );
    assert_ne!(hover_fill, ai_terminal::chrome::SELECTED);
}

#[test]
fn history_hover_copy_and_expansion_use_real_widgets_without_changing_selection() {
    use ai_terminal::git::{CommitDetails, CommitFile, GitClient, Inspection};
    use std::sync::Arc;
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let mut snapshot = fixture();
    snapshot.commits[0].parents = vec!["a".repeat(40), "b".repeat(40)];
    let commit = snapshot.commits[0].clone();
    let mut client = GitClient::new(ctx.clone());
    client.snapshot = Some(Arc::new(snapshot));
    client.watching = true;
    client.inspection = Some(Inspection {
        id: commit.id.clone(),
        data: Some(Arc::new(CommitDetails {
            id: commit.id.clone(),
            message: "feat: local Git panel\n\nComplete message body".into(),
            parents: commit.parents.clone(),
            files: vec![CommitFile {
                path: "past/changed.txt".into(),
                status: 'M',
                added: 13,
                deleted: 3,
                binary: false,
            }],
            total_files: 1,
            added: 13,
            deleted: 3,
            partial: false,
        })),
        error: None,
        loading: false,
    });
    let mut view = GitView::default();
    view.set_history(true);
    let mut tick = 0;
    let mut frame = |events| {
        tick += 1;
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                time: Some(tick as f64 * 0.2),
                events,
                ..Default::default()
            },
            |ui| {
                view.panel(ui, Some(&client), &mut true);
            },
        )
    };
    frame(vec![]);
    let baseline = frame(vec![]);
    assert!(
        text_rect(&baseline, "\u{ebcc}").is_none(),
        "History rows should not repeat copy controls"
    );
    let row = ctx
        .read_response(egui::Id::new(("git-commit-row", &commit.id)))
        .unwrap()
        .rect;
    let mut out = frame(vec![Event::PointerMoved(row.center())]);
    for _ in 0..8 {
        out = frame(vec![]);
    }
    assert!(text_rect(&out, "1970-01-01 00:00:00 UTC").is_some());
    assert!(text_rect(&out, "feat: local Git panel\n\nComplete message body").is_some());
    assert!(text_rect(&out, "past/changed.txt").is_none());
    let short = text_rect(&out, "1234567").expect("Seven-character commit ID");
    let symbol = text_rect(&out, "\u{eafc}").expect("Official Codicons commit symbol");
    // Wrapped horizontal labels carry first-row indentation inside the galley.
    let short_glyph_left = out
        .shapes
        .iter()
        .find_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            if t.galley.job.text != "1234567" {
                return None;
            }
            let row = t.galley.rows.first()?;
            Some(t.pos.x + row.pos.x + row.row.glyphs.first()?.pos.x)
        })
        .unwrap();
    assert!(
        symbol.right() <= short_glyph_left && (symbol.center().y - short.center().y).abs() < 1.0,
        "Commit icon must precede the abbreviated ID: icon={symbol:?}, id={short:?}"
    );
    assert!(
        text_rect(&out, &commit.id).is_none(),
        "Full hash should not occupy the hover card"
    );
    // The last copy glyph belongs to the hover card, not the list row.
    let copy = out
        .shapes
        .iter()
        .rev()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                (t.galley.job.text == "\u{ebcc}")
                    .then(|| Rect::from_min_size(t.pos, t.galley.size()).center())
            } else {
                None
            }
        })
        .expect("Hover card copy control");
    frame(vec![Event::PointerMoved(copy)]);
    frame(pointer(copy, true));
    let out = frame(pointer(copy, false));
    assert!(
        out.platform_output.commands.iter().any(
            |command| matches!(command,egui::OutputCommand::CopyText(text) if text==&commit.id)
        )
    );
    assert!(
        text_rect(&out, "past/changed.txt").is_none(),
        "Copy must not expand the commit"
    );
    frame(vec![Event::PointerGone]);
    frame(pointer(row.center(), true));
    frame(pointer(row.center(), false));
    let out = frame(vec![Event::PointerGone]);
    assert!(text_rect(&out, "past/changed.txt").is_some());
    assert!(text_rect(&out, "Against first parent").is_none());
    assert!(text_rect(&out, "+13").is_some());
    assert!(text_rect(&out, "−3").is_some());
    frame(pointer(row.center(), true));
    frame(pointer(row.center(), false));
    let out = frame(vec![Event::PointerGone]);
    assert!(text_rect(&out, "past/changed.txt").is_none());
}

#[test]
fn file_icons_are_shared_by_both_views_align_with_commit_text_and_loading_does_not_reflow() {
    use ai_terminal::git::{CommitDetails, CommitFile, GitClient, Inspection};
    use std::sync::Arc;
    for scale in [1.0, 1.14, 2.0] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, Language::En);
        ctx.set_zoom_factor(scale);
        let mut snapshot = fixture();
        let examples = [
            ("README.md", "\u{e060}"),
            ("src/app.rs", "\u{e082}"),
            ("src/app.py", "\u{e07b}"),
            ("index.html", "\u{e048}"),
            ("settings.json", "\u{e055}"),
            (".gitignore", "\u{e036}"),
            ("build.ps1", "\u{e074}"),
            ("icon.png", "\u{e04c}"),
            ("blob.dat", "\u{e047}"),
        ];
        snapshot.files = examples
            .iter()
            .map(|(path, _)| FileChange {
                path: (*path).into(),
                index: ' ',
                worktree: 'M',
                added: 1,
                deleted: 0,
                binary: path.ends_with(".dat"),
                omitted: false,
            })
            .collect();
        snapshot.total_files = examples.len();
        let commit = snapshot.commits[0].clone();
        let details = CommitDetails {
            id: commit.id.clone(),
            message: commit.subject.clone(),
            parents: vec![],
            files: snapshot
                .files
                .iter()
                .map(|f| CommitFile {
                    path: f.path.clone(),
                    status: 'M',
                    added: f.added,
                    deleted: f.deleted,
                    binary: f.binary,
                })
                .collect(),
            total_files: examples.len(),
            added: examples.len() as u64,
            deleted: 0,
            partial: false,
        };
        let mut client = GitClient::new(ctx.clone());
        client.snapshot = Some(Arc::new(snapshot));
        client.watching = true;
        client.inspection = Some(Inspection {
            id: commit.id.clone(),
            data: Some(Arc::new(details)),
            error: None,
            loading: false,
        });
        let mut view = GitView::default();
        let mut tick = 0;
        let mut frame = |events, loading, history| {
            tick += 1;
            client.loading = loading;
            view.set_history(history);
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 900.0))),
                    time: Some(tick as f64 * 0.2),
                    events,
                    ..Default::default()
                },
                |ui| {
                    view.panel(ui, Some(&client), &mut true);
                },
            )
        };
        frame(vec![], false, false);
        let out = frame(vec![], false, false);
        let normal_y = text_rect(&out, "README.md").unwrap().top();
        for (path, _) in examples {
            let label = text_rect(&out, path).unwrap();
            assert!(
                file_icon_before(&out, label).is_some(),
                "Missing aligned Changes icon for {path}"
            );
        }
        let out = frame(vec![], true, false);
        assert_eq!(
            text_rect(&out, "README.md").unwrap().top(),
            normal_y,
            "Loading inserted a row"
        );
        assert!(text_rect(&out, "Reading…").is_some());
        assert!(text_rect(&out, "Reading local repository…").is_none());
        frame(vec![], false, true);
        let out = frame(vec![], false, true);
        let pos = text_rect(&out, &commit.subject).unwrap().center();
        frame(pointer(pos, true), false, true);
        frame(pointer(pos, false), false, true);
        let out = frame(vec![Event::PointerGone], false, true);
        let subject = text_rect(&out, &commit.subject).unwrap();
        for (path, _) in examples {
            let label = text_rect(&out, path).unwrap();
            let icon = file_icon_before(&out, label).expect("Shared expanded-file icon");
            let font_size = icon.galley.job.sections[0].format.font_id.size;
            let slot_width = if icon.galley.job.text == "\u{eae8}" {
                font_size
            } else {
                font_size / 1.5
            };
            let slot_left = icon.visual_bounding_rect().center().x - slot_width * 0.5;
            assert!(
                (slot_left - subject.left()).abs() < 1.0,
                "Icon not aligned to commit text at {scale}"
            );
        }
    }
}

#[test]
fn header_shares_one_row_and_inherits_the_selected_font_and_ui_size() {
    use ai_terminal::{font_choice::FontChoice, git::GitClient, git_ui};
    for choice in [FontChoice::JetBrainsMono, FontChoice::Hack] {
        for scale in [1.0, 1.14, 2.0] {
            let ctx = egui::Context::default();
            appearance::setup(&ctx);
            appearance::set_terminal_font(&ctx, choice);
            ctx.style_mut_of(egui::Theme::Dark, |style| {
                style
                    .text_styles
                    .insert(egui::TextStyle::Body, egui::FontId::proportional(17.0));
            });
            ctx.set_zoom_factor(scale);
            let mut client = GitClient::new(ctx.clone());
            client.snapshot = Some(std::sync::Arc::new(fixture()));
            let mut status = ai_terminal::status::Status::default();
            status.activity = ai_terminal::status::Activity::Working;
            let status_label = i18n::activity(i18n::locale(&ctx), status.activity);
            let mut open = false;
            let mut last = None;
            for _ in 0..3 {
                last = Some(ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(1100.0, 180.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        git_ui::header(
                            ui,
                            git_ui::Header {
                                name: "Session",
                                directory: std::path::Path::new("C:/Projects/demo"),
                                scale,
                                connection: Some((ai_terminal::model::Agent::Codex, &status)),
                            },
                            Some(&client),
                            &mut open,
                        );
                        ui.label("terminal-content");
                    },
                ));
            }
            let output = last.unwrap();
            let mut centers = vec![];
            for text in [
                "Session",
                "C:/Projects/demo",
                "feature/native-git *",
                "+3",
                "−1",
                status_label,
            ] {
                let rect =
                    text_rect(&output, text).unwrap_or_else(|| panic!("Header omitted {text}"));
                centers.push(rect.center().y);
                let shape = output
                    .shapes
                    .iter()
                    .find_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape {
                            (t.galley.job.text == text).then_some(t)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                assert!(
                    shape
                        .galley
                        .job
                        .sections
                        .iter()
                        .all(|s| s.format.font_id.family == egui::FontFamily::Monospace
                            && s.format.font_id.size == 17.0),
                    "{text} did not inherit the app font/style"
                );
            }
            assert!(
                centers.iter().all(|y| (*y - centers[0]).abs() < 4.0),
                "Header split across rows: {centers:?}"
            );
            let icon = text_rect(&output, "\u{ec6f}").expect("Official Codicons branch glyph");
            assert!(
                icon.height() <= 24.0,
                "Icon grew beyond inherited text size"
            );
            assert!(
                text_rect(&output, "terminal-content").unwrap().top() < 55.0,
                "Header consumed an extra row"
            );
        }
    }
}

#[test]
fn narrow_headers_shorten_metadata_instead_of_overlapping_or_wrapping() {
    use ai_terminal::{git::GitClient, git_ui};
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    let mut client = GitClient::new(ctx.clone());
    client.snapshot = Some(std::sync::Arc::new(fixture()));
    for width in [240.0, 360.0, 540.0] {
        let mut open = false;
        let mut last = None;
        for _ in 0..3 {
            last = Some(ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 180.0))),
                    ..Default::default()
                },
                |ui| {
                    git_ui::header(
                        ui,
                        git_ui::Header {
                            name: "Long session title",
                            directory: std::path::Path::new(
                                "C:/Projects/long-directory-name/workspace",
                            ),
                            scale: 1.14,
                            connection: None,
                        },
                        Some(&client),
                        &mut open,
                    );
                    ui.label("terminal-content");
                },
            ));
        }
        let output = last.unwrap();
        let name = text_rect(&output, "Long session title").unwrap();
        let branch = text_rect(&output, "feature/native-git *").unwrap();
        let scale = text_rect(&output, "114%").unwrap();
        assert!(name.right() <= branch.left());
        assert!(branch.right() <= scale.left());
        assert!(text_rect(&output, "terminal-content").unwrap().top() < 50.0);
    }
}

#[test]
fn working_file_clicks_open_read_only_source_and_keep_the_current_file_marked() {
    use ai_terminal::git::{GitClient, PatchResult, PatchSource};
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let mut snapshot = fixture();
    snapshot.files[0].index = '?';
    snapshot.files[0].worktree = '?';
    let path = snapshot.files[0].path.clone();
    let mut client = GitClient::new(ctx.clone());
    client.snapshot = Some(std::sync::Arc::new(snapshot));
    let mut view = GitView::default();
    let tick = std::cell::Cell::new(0.0);
    let frame = |view: &mut GitView, client: &GitClient, events| {
        tick.set(tick.get() + 0.25);
        let mut actions = Actions::default();
        let out = ctx.run_ui(
            egui::RawInput {
                time: Some(tick.get()),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| {
                actions = view.panel(ui, Some(client), &mut true);
            },
        );
        (out, actions)
    };
    frame(&mut view, &client, vec![]);
    let (out, _) = frame(&mut view, &client, vec![]);
    assert!(text_rect(&out, "U").is_some());
    assert!(text_rect(&out, "??").is_none());
    let row = ctx
        .read_response(egui::Id::new(("git-working-file", &path)))
        .unwrap()
        .rect;
    frame(&mut view, &client, pointer(row.center(), true));
    let (_, actions) = frame(&mut view, &client, pointer(row.center(), false));
    assert_eq!(actions.file, Some((PatchSource::WorkingTree, path.clone())));
    client.patch = Some(PatchResult {
        source: PatchSource::WorkingTree,
        path: path.clone(),
        data: None,
        error: None,
        loading: true,
    });
    let (out, _) = frame(&mut view, &client, vec![Event::PointerGone]);
    let marked = |out: &egui::FullOutput| {
        out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Rect(r) if r.fill==ai_terminal::chrome::WORKING && r.rect.width()==2.0))
    };
    assert!(marked(&out));
    client.patch.as_mut().unwrap().source = PatchSource::Commit("a".repeat(40));
    let (out, _) = frame(&mut view, &client, vec![]);
    assert!(
        !marked(&out),
        "A historical file is a separate selection from its working copy"
    );
    client.patch = None;
    let (out, _) = frame(&mut view, &client, vec![]);
    assert!(!marked(&out));
    frame(&mut view, &client, vec![Event::PointerMoved(row.center())]);
    let mut out = frame(&mut view, &client, vec![]).0;
    for _ in 0..8 {
        out = frame(&mut view, &client, vec![]).0;
    }
    assert!(text_rect(&out, "Status: Untracked (not added to Git)").is_some());
}

#[test]
fn panel_has_one_repository_header_and_non_repository_headers_have_no_git_placeholder() {
    use ai_terminal::{git::GitClient, git_ui};
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let mut client = GitClient::new(ctx.clone());
    let mut view = GitView::default();
    let out = ctx.run_ui(Default::default(), |ui| {
        view.contents(ui, Some(&fixture()), None, false, false, 50);
    });
    assert!(text_rect(&out, "Git").is_none());
    assert!(text_rect(&out, "feature/native-git").is_none());
    assert!(text_rect(&out, "+3").is_none());
    assert!(text_rect(&out, "−1").is_none());
    let repository = text_rect(&out, "demo").unwrap();
    let refresh = text_rect(&out, "Refresh").unwrap();
    assert!((repository.center().y - refresh.center().y).abs() < 4.0);
    for error in [None, Some(GitError::Missing)] {
        client.not_repository = error.is_none();
        client.error = error;
        let out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                git_ui::header(
                    ui,
                    git_ui::Header {
                        name: "Shell",
                        directory: std::path::Path::new("C:/Plain-folder"),
                        scale: 1.0,
                        connection: None,
                    },
                    Some(&client),
                    &mut false,
                );
            },
        );
        assert!(text_rect(&out, "Git repository").is_none());
        assert!(text_rect(&out, "\u{ec6f}").is_none());
        assert!(text_rect(&out, "C:/Plain-folder").is_some());
    }
}

#[test]
fn ten_thousand_file_rows_are_virtualized_and_display_limits_do_not_mark_totals_partial() {
    let ctx = egui::Context::default();
    appearance::setup(&ctx);
    i18n::apply(&ctx, Language::En);
    let mut snapshot = fixture();
    snapshot.files = (0..10_000)
        .map(|n| FileChange {
            path: format!("files/{n:05}.txt"),
            index: '?',
            worktree: '?',
            added: 1,
            deleted: 0,
            binary: false,
            omitted: false,
        })
        .collect();
    snapshot.total_files = 10_001;
    snapshot.added = 10_001;
    snapshot.deleted = 0;
    let mut client = ai_terminal::git::GitClient::new(ctx.clone());
    client.snapshot = Some(std::sync::Arc::new(snapshot));
    let mut view = GitView::default();
    let mut frame = |events, time| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(640.0, 480.0))),
                events,
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                ai_terminal::git_ui::summary(ui, Some(&client), &mut false);
                view.contents(ui, client.snapshot.as_deref(), None, false, false, 50);
            },
        )
    };
    frame(vec![], 0.0);
    let output = frame(vec![], 1.0);
    assert!(text_rect(&output, "Files shown 10000 / 10001").is_some());
    assert!(text_rect(&output, "≈").is_none());
    assert!(text_rect(&output, "+10001").is_some());
    assert!(
        output.shapes.len() < 1000,
        "10,000 rows must not all be painted"
    );
    assert!(
        ctx.read_response(egui::Id::new(("git-working-file", "files/00000.txt")))
            .is_some()
    );
    assert!(
        ctx.read_response(egui::Id::new(("git-working-file", "files/09999.txt")))
            .is_none()
    );
    frame(vec![Event::PointerMoved(egui::pos2(300.0, 300.0))], 2.0);
    frame(
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1_000_000.0),
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        }],
        3.0,
    );
    for n in 4..8 {
        frame(vec![], n as f64);
    }
    assert!(
        ctx.read_response(egui::Id::new(("git-working-file", "files/09999.txt")))
            .is_some(),
        "the final displayed row must remain reachable"
    );
}

#[test]
fn header_name_and_directory_hover_keep_native_color_emoji() {
    for zoom in [1.0, 1.14, 2.0] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        ctx.set_zoom_factor(zoom);
        let _renderer = egui_term::TextRendererSession::new(&ctx);
        let mut tick = 0;
        let mut frame = |events| {
            tick += 1;
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 600.0))),
                    events,
                    time: Some(tick as f64 * 0.2),
                    ..Default::default()
                },
                |ui| {
                    ai_terminal::git_ui::header(
                        ui,
                        ai_terminal::git_ui::Header {
                            name: "AI终端 ❤️ 👩🏽‍💻",
                            directory: std::path::Path::new("C:/项目/🚀/文件"),
                            scale: zoom,
                            connection: None,
                        },
                        None,
                        &mut false,
                    );
                },
            )
        };
        frame(vec![]);
        let baseline = frame(vec![]);
        let title = text_rect(&baseline, "AI终端 ❤️ 👩🏽‍💻").unwrap();
        frame(vec![Event::PointerMoved(title.center())]);
        let mut output = frame(vec![]);
        for _ in 0..10 {
            output = frame(vec![]);
        }
        let text = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text.contains("\nC:/项目/🚀/文件") => {
                    Some(t)
                }
                _ => None,
            })
            .expect("Header tooltip");
        assert!(text.galley.rows.len() >= 2);
        let bounds = Rect::from_min_size(text.pos, text.galley.size());
        assert!(output.shapes.iter().filter(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id!=egui::TextureId::default() && bounds.intersects(m.calc_bounds()))).count()>=3);
    }
}

#[test]
fn git_navigation_lines_up_with_the_editor_tab_strip() {
    use ai_terminal::{
        chrome,
        git::GitClient,
        git_ui::{self, Header},
        model::{Agent, SessionAvatar},
        project_files::FileClient,
        project_ui::{self, FileView, SessionTab},
        sidebar::Icons,
    };
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("notes.txt"), "test").unwrap();
    for (language, history) in [(Language::ZhCn, "提交历史"), (Language::En, "History")] {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        i18n::apply(&ctx, language);
        let mut git = GitClient::new(ctx.clone());
        git.snapshot = Some(std::sync::Arc::new(fixture()));
        let mut git_view = GitView::default();
        let mut files = FileClient::new(ctx.clone());
        files.set_root(Some(root.path()));
        let mut view = FileView::default();
        let icons = Icons::new(&ctx);
        view.open_document(&ctx, &mut files, None, std::path::Path::new("notes.txt"));
        for scale in [1., 1.07, 1.33, 2.] {
            ctx.set_zoom_factor(scale);
            let mut frame = || {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1440., 700.))),
                        ..Default::default()
                    },
                    |ui| {
                        let (mut show_git, mut show_files) = (true, false);
                        project_ui::panel(
                            ui,
                            &mut files,
                            &mut view,
                            Some(&git),
                            &mut git_view,
                            &mut show_git,
                            &mut show_files,
                        );
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new().inner_margin(egui::Margin {
                                top: chrome::WORKSPACE_INSET,
                                ..egui::Margin::ZERO
                            }))
                            .show(ui, |ui| {
                                egui::Frame::new().show(ui, |ui| {
                                    git_ui::session_header(
                                        ui,
                                        Header {
                                            name: "Codex",
                                            directory: root.path(),
                                            scale,
                                            connection: None,
                                        },
                                        Some(&git),
                                        &mut show_git,
                                        &mut show_files,
                                        Some(root.path()),
                                        "test",
                                    );
                                });
                                ui.add_space(chrome::TAB_GAP);
                                view.workspace(
                                    ui,
                                    &mut files,
                                    Some(&mut git),
                                    Some(SessionTab {
                                        id: "test",
                                        name: "Codex",
                                        agent: Agent::Codex,
                                        avatar: SessionAvatar::Sunny,
                                        icons: &icons,
                                    }),
                                );
                            });
                    },
                )
            };
            frame();
            let out = frame();
            let tabs = ctx
                .read_response(egui::Id::new("project-session-tab"))
                .unwrap()
                .rect;
            let label = text_rect(&out, history).unwrap();
            let lines: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::LineSegment { points, .. } = &s.shape
                        && points[0].y == points[1].y
                        && points[0].x <= label.center().x
                        && points[1].x >= label.center().x
                    {
                        Some(points[0].y)
                    } else {
                        None
                    }
                })
                .collect();
            let pp = ctx.pixels_per_point();
            assert!(
                lines.iter().any(|y| (tabs.bottom() - y).abs() * pp <= 1.),
                "{scale}× {history} {tabs:?} {label:?} {lines:?}"
            );
            assert!(
                (tabs.center().y - label.center().y).abs() * pp <= 1.1,
                "{scale}× {history} {tabs:?} {label:?}"
            );
        }
    }
}
