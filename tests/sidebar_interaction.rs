use ai_terminal::{
    appearance,
    model::{Agent, SessionColor},
    sidebar::{self, Actions, Entry, Icons},
    status::Activity,
};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

struct Harness {
    ctx: egui::Context,
    icons: Icons,
    tick: usize,
    output: Option<egui::FullOutput>,
    color: Option<SessionColor>,
    activity: Activity,
    unread: bool,
    question_unread: bool,
    remote: Vec<sidebar::RemoteChannel>,
    directory: &'static str,
    extra: Vec<String>,
    width: f32,
    height: f32,
    active: &'static str,
    groups: Vec<ai_terminal::model::SessionGroup>,
}

#[test]
fn session_tooltips_keep_multiline_unicode_and_use_native_color_emoji() {
    use unicode_segmentation::UnicodeSegmentation;
    for collapsed in [false, true] {
        for zoom in [1.0, 1.14, 2.0] {
            let ctx = egui::Context::default();
            appearance::setup(&ctx);
            ctx.set_zoom_factor(zoom);
            let _renderer = egui_term::TextRendererSession::new(&ctx);
            let icons = Icons::new(&ctx);
            let entries = [Entry {
                avatar: Default::default(),
                id: "a",
                name: "大管家 ❤️ 👩🏽‍💻",
                directory: std::path::Path::new("C:/项目/🚀"),
                agent: Agent::Codex,
                color: None,
                activity: Activity::Idle,
                unread: false,
                question_unread: false,
                remote: Vec::new(),
                hint: "就绪 · 最近事件 OSC701".into(),
            }];
            let groups = [ai_terminal::model::SessionGroup {
                id: "team".into(),
                name: "小队 🇨🇳 1️⃣".into(),
                members: vec!["a".into()],
            }];
            let mut time = 0.0;
            let mut frame = |events| {
                time += 0.2;
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(900.0, 600.0),
                        )),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let actions = sidebar::show_with_groups(
                            ui,
                            &entries,
                            Some("a"),
                            collapsed,
                            238.0,
                            &icons,
                            &groups,
                        );
                        assert!(
                            actions.select.is_none()
                                && actions.rename.is_none()
                                && actions.reorder.is_none()
                        );
                    },
                )
            };
            for _ in 0..3 {
                frame(vec![]);
            }
            let row = ctx
                .read_response(egui::Id::new(("session-row", "a")))
                .unwrap()
                .rect;
            frame(vec![Event::PointerMoved(row.center())]);
            let mut output = frame(vec![]);
            for _ in 0..10 {
                output = frame(vec![]);
            }
            fn tooltip(shape: &egui::Shape) -> Option<&egui::epaint::TextShape> {
                match shape {
                    egui::Shape::Text(t) if t.galley.job.text.contains("C:/项目/🚀") => Some(t),
                    egui::Shape::Vec(v) => v.iter().find_map(tooltip),
                    _ => None,
                }
            }
            let text = output
                .shapes
                .iter()
                .find_map(|s| tooltip(&s.shape))
                .expect("session tooltip must be visible");
            let source = &text.galley.job.text;
            assert!(
                source.contains("大管家 ❤️ 👩🏽‍💻 · Codex")
                    && source.contains("小队 🇨🇳 1️⃣")
                    && source.contains("OSC701")
            );
            assert!(
                text.galley.rows.len() >= 4,
                "name, path, group and status must stay on separate lines"
            );
            for (start, cluster) in source
                .grapheme_indices(true)
                .filter(|(_, c)| ["❤️", "👩🏽‍💻", "🚀", "🇨🇳", "1️⃣"].contains(c))
            {
                let span = text
                    .galley
                    .job
                    .sections
                    .iter()
                    .find(|s| s.byte_range.contains(&egui::text::ByteIndex(start)))
                    .unwrap();
                assert!(span.byte_range.end.0 >= start + cluster.len());
                assert_eq!(
                    span.format.color,
                    egui::Color32::TRANSPARENT,
                    "emoji must not use a monochrome font outline"
                );
            }
            let bounds = Rect::from_min_size(text.pos, text.galley.size());
            fn images(shape: &egui::Shape, bounds: Rect) -> usize {
                match shape {
                    egui::Shape::Mesh(m)
                        if m.texture_id != egui::TextureId::default()
                            && bounds.intersects(m.calc_bounds()) =>
                    {
                        1
                    }
                    egui::Shape::Vec(v) => v.iter().map(|s| images(s, bounds)).sum(),
                    _ => 0,
                }
            }
            assert!(
                output
                    .shapes
                    .iter()
                    .map(|s| images(&s.shape, bounds))
                    .sum::<usize>()
                    >= 5,
                "tooltip emoji must use native bitmap meshes"
            );
        }
    }
}

#[test]
fn unread_question_uses_the_existing_status_slot_without_changing_working() {
    fn yellow_dots(shape: &egui::Shape) -> Vec<Pos2> {
        match shape {
            egui::Shape::Circle(c) if c.fill == ai_terminal::chrome::WAITING => vec![c.center],
            egui::Shape::Vec(shapes) => shapes.iter().flat_map(yellow_dots).collect(),
            _ => vec![],
        }
    }
    for scale in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        let avatar = Rect::from_min_size(
            Pos2::new(40.0, 40.0),
            egui::Vec2::splat(ai_terminal::chrome::AVATAR * scale),
        );
        let activity = Activity::Working;
        for question_unread in [true, false] {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                sidebar::paint_status_with_attention(
                    ui,
                    avatar,
                    activity,
                    false,
                    question_unread,
                    egui::Color32::BLACK,
                );
            });
            let dots: Vec<_> = output
                .shapes
                .iter()
                .flat_map(|s| yellow_dots(&s.shape))
                .collect();
            assert_eq!(
                dots,
                if question_unread {
                    vec![avatar.right_bottom() - egui::vec2(2.0, 2.0) * scale]
                } else {
                    vec![]
                }
            );
            assert_eq!(activity, Activity::Working);
        }
    }
}
impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        appearance::setup(&ctx);
        let icons = Icons::new(&ctx);
        Self {
            ctx,
            icons,
            tick: 0,
            output: None,
            color: None,
            activity: Activity::Idle,
            unread: false,
            question_unread: false,
            remote: Vec::new(),
            directory: "C:/项目",
            extra: Vec::new(),
            width: 238.0,
            height: 600.0,
            active: "a",
            groups: Vec::new(),
        }
    }
    fn frame(&mut self, events: Vec<Event>, collapsed: bool) -> Actions {
        self.tick += 1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(900.0, self.height),
            )),
            events,
            time: Some(self.tick as f64 * 0.1),
            ..Default::default()
        };
        let mut entries: Vec<_> = [
            ("a", "一号", Agent::Codex),
            ("b", "二号", Agent::Claude),
            ("c", "三号", Agent::Shell),
        ]
        .into_iter()
        .map(|(id, name, agent)| Entry {
            avatar: Default::default(),
            id,
            name,
            directory: std::path::Path::new(self.directory),
            agent,
            color: if id == "b" { self.color } else { None },
            activity: if id == "a" {
                self.activity
            } else {
                Activity::Idle
            },
            unread: id == "a" && self.unread,
            question_unread: id == "a" && self.question_unread,
            remote: if id == "b" {
                self.remote.clone()
            } else {
                Vec::new()
            },
            hint: String::new(),
        })
        .collect();
        entries.extend(self.extra.iter().map(|id| Entry {
            avatar: Default::default(),
            id,
            name: id,
            directory: std::path::Path::new("C:/Projects"),
            agent: Agent::Shell,
            color: None,
            activity: Activity::Idle,
            unread: false,
            question_unread: false,
            remote: Vec::new(),
            hint: String::new(),
        }));
        let mut actions = Actions::default();
        let output = self.ctx.run_ui(input, |ui| {
            actions = sidebar::show_with_groups(
                ui,
                &entries,
                Some(self.active),
                collapsed,
                self.width,
                &self.icons,
                &self.groups,
            );
        });
        self.output = Some(output);
        if let Some(width) = actions.resize_width {
            self.width = width;
        }
        actions
    }
    fn row(&self, id: &str) -> Rect {
        self.ctx
            .read_response(egui::Id::new(("session-row", id)))
            .expect("row drawn")
            .rect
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
    fn click(&mut self, pos: Pos2, collapsed: bool) -> Actions {
        self.frame(Self::pointer(pos, true), collapsed);
        self.frame(Self::pointer(pos, false), collapsed)
    }
}

#[test]
fn channel_badge_belongs_to_one_row_without_moving_or_stealing_its_click() {
    use ai_terminal::i18n::{self, Language};
    for (language, zoom) in [(Language::ZhCn, 0.94), (Language::En, 1.25)] {
        for (collapsed, grouped) in [(false, true), (false, false), (true, true), (true, false)] {
            let mut h = Harness::new();
            i18n::apply(&h.ctx, language);
            h.ctx.set_zoom_factor(zoom);
            h.width = ai_terminal::model::UiSettings::MIN_SIDEBAR_WIDTH;
            h.directory = "C:/很长的项目目录名-long-project-directory";
            if grouped {
                h.groups.push(ai_terminal::model::SessionGroup {
                    id: "team".into(),
                    name: "远程对话".into(),
                    members: vec!["b".into()],
                });
            }
            for _ in 0..5 {
                h.frame(vec![], collapsed);
            }
            let rows = |h: &Harness| [h.row("a"), h.row("b"), h.row("c")];
            let before = rows(&h);
            let avatar_corner = |h: &Harness| {
                let row = h.row("b");
                assert!(
                    !h.output
                        .as_ref()
                        .unwrap()
                        .shapes
                        .iter()
                        .any(|s| match &s.shape {
                            egui::Shape::Circle(c) =>
                                row.contains(c.center)
                                    && c.center.x < row.center().x
                                    && c.center.y > row.center().y,
                            egui::Shape::Text(t) =>
                                row.contains(t.pos)
                                    && t.galley.job.text == h.remote.len().to_string(),
                            _ => false,
                        })
                );
                row.center() + egui::vec2(-12., 12.)
            };
            for channel in sidebar::RemoteChannel::ALL {
                h.remote = vec![channel];
                let (image, _) = channel.item(&h.ctx);
                let egui::ImageSource::Texture(texture) = image.source(&h.ctx) else {
                    panic!()
                };
                let badges = |h: &Harness| {
                    h.output
                        .as_ref()
                        .unwrap()
                        .shapes
                        .iter()
                        .filter(|s| s.shape.texture_id() == texture.id)
                        .map(|s| s.shape.visual_bounding_rect())
                        .collect::<Vec<_>>()
                };
                h.frame(vec![], collapsed);
                let marks = badges(&h);
                assert_eq!(marks.len(), usize::from(!collapsed));
                let row = before[1];
                let pos = if collapsed {
                    avatar_corner(&h)
                } else {
                    let pos = marks[0].center();
                    assert!(row.contains(pos));
                    let output = h.output.as_ref().unwrap();
                    let group = output.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.fill == egui::Color32::WHITE && row.contains(r.rect.center()) =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    });
                    assert_eq!(group.is_some(), grouped);
                    let right = group.map_or(row.right() - 8., |badge| badge.left() - 6.);
                    assert!((pos.x + 9. - right).abs() < 1.);
                    assert!((pos.y - row.center().y - 12.).abs() < 1.);
                    let project = output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t)
                                if row.contains(t.pos)
                                    && t.galley.job.text.contains("long-project") =>
                            {
                                Some(t)
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!(project.galley.elided);
                    assert!(project.pos.x + project.galley.size().x <= pos.x - 9.);
                    pos
                };
                for (step, events) in [
                    vec![Event::PointerMoved(pos)],
                    Harness::pointer(pos, true),
                    Harness::pointer(pos, false),
                    vec![Event::PointerGone],
                ]
                .into_iter()
                .enumerate()
                {
                    let action = h.frame(events, collapsed);
                    assert!(action.rename.is_none());
                    assert_eq!(action.select.as_deref(), (step == 2).then_some("b"));
                    if !collapsed && step == 0 {
                        let edit = h
                            .ctx
                            .read_response(egui::Id::new(("edit-session", "b")))
                            .unwrap();
                        assert!(!edit.rect.intersects(marks[0]));
                    }
                    assert_eq!(rows(&h), before);
                    assert_eq!(badges(&h), marks);
                }
                h.remote.clear();
                h.frame(vec![], collapsed);
                assert!(badges(&h).is_empty());
            }
            for count in [2, 3, 4] {
                h.remote = sidebar::RemoteChannel::ALL[..count].to_vec();
                for width in [
                    ai_terminal::model::UiSettings::MIN_SIDEBAR_WIDTH,
                    238.,
                    320.,
                ] {
                    h.width = width;
                    for _ in 0..5 {
                        h.frame(vec![], collapsed);
                    }
                    let before = rows(&h);
                    let icons = |h: &Harness| {
                        h.remote
                            .iter()
                            .filter_map(|c| {
                                let (image, _) = c.item(&h.ctx);
                                let egui::ImageSource::Texture(texture) = image.source(&h.ctx)
                                else {
                                    panic!()
                                };
                                h.output
                                    .as_ref()
                                    .unwrap()
                                    .shapes
                                    .iter()
                                    .find(|s| s.shape.texture_id() == texture.id)
                                    .map(|s| s.shape.visual_bounding_rect())
                            })
                            .collect::<Vec<_>>()
                    };
                    let marks = icons(&h);
                    let pos = if collapsed {
                        assert!(marks.is_empty());
                        avatar_corner(&h)
                    } else {
                        let expected = if grouped && width < 238. && count > 2 {
                            1
                        } else {
                            2
                        };
                        assert_eq!(marks.len(), expected);
                        let extra =
                            |h: &Harness| {
                                h.output.as_ref().unwrap().shapes.iter().find_map(|s| {
                                    match &s.shape {
                                        egui::Shape::Text(t)
                                            if t.galley.job.text.starts_with('+')
                                                && before[1].contains(t.pos) =>
                                        {
                                            Some((t.galley.job.text.clone(), t.pos))
                                        }
                                        _ => None,
                                    }
                                })
                            };
                        let summary = extra(&h);
                        assert_eq!(
                            summary.as_ref().map(|(label, _)| label.clone()),
                            (count > expected).then(|| format!("+{}", count - expected))
                        );

                        assert!(marks.windows(2).all(|p| p[0].right() < p[1].left()));
                        assert!(marks.iter().all(|r| before[1].contains_rect(*r)));
                        summary.map_or(marks[0].center(), |(_, pos)| pos)
                    };
                    for (step, events) in [
                        vec![Event::PointerMoved(pos)],
                        Harness::pointer(pos, true),
                        Harness::pointer(pos, false),
                        vec![Event::PointerGone],
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let action = h.frame(events, collapsed);
                        assert_eq!(rows(&h), before);
                        assert_eq!(action.select.as_deref(), (step == 2).then_some("b"));
                        assert_eq!(icons(&h), marks);
                    }
                }
            }
        }
    }
}

#[test]
fn collapsed_sidebar_geometry_settles_near_the_scrollbar_threshold() {
    for (count, height, zoom) in [
        (7, 550.0, 1.0),
        (8, 600.0, 0.71),
        (10, 720.0, 1.21),
        (12, 840.0, 1.42),
    ] {
        let mut h = Harness::new();
        h.ctx.set_zoom_factor(zoom);
        h.height = height * zoom;
        h.extra = (3..count).map(|i| format!("session-{i}")).collect();
        for _ in 0..8 {
            h.frame(vec![], true);
        }
        let expected = h.row("a");
        for frame in 0..24 {
            h.frame(vec![], true);
            assert_eq!(
                h.row("a"),
                expected,
                "idle layout oscillation: sessions={count}, height={height}, frame={frame}"
            );
            assert!(
                h.output
                    .as_ref()
                    .unwrap()
                    .viewport_output
                    .values()
                    .all(|v| !v.repaint_delay.is_zero()),
                "idle scrollbar must not create a continuous repaint loop"
            );
        }
        for pointer in [egui::pos2(58.0, 200.0), egui::pos2(400.0, 200.0)] {
            for _ in 0..12 {
                h.frame(vec![Event::PointerMoved(pointer)], true);
                assert_eq!(h.row("a"), expected, "hover must not change rail geometry");
            }
        }
    }
}

#[test]
fn sidebar_scrollbar_stays_thin_and_clear_of_rows_during_hover_wheel_and_drag() {
    fn handle(shape: &egui::Shape, row_right: f32, panel_right: f32) -> Option<Rect> {
        match shape {
            egui::Shape::Rect(shape)
                if shape.rect.left() >= row_right - 0.1
                    && shape.rect.right() <= panel_right
                    && shape.rect.width() < 18.0
                    && shape.rect.height() > 24.0
                    && shape.fill != egui::Color32::TRANSPARENT =>
            {
                assert_eq!(shape.corner_radius, egui::CornerRadius::same(1));
                assert_eq!(
                    shape.fill,
                    egui::Color32::from_gray(180).gamma_multiply(0.55)
                );
                Some(shape.rect)
            }
            egui::Shape::Vec(shapes) => shapes
                .iter()
                .find_map(|shape| handle(shape, row_right, panel_right)),
            _ => None,
        }
    }
    fn bar(h: &Harness, width: f32) -> Rect {
        h.output
            .as_ref()
            .unwrap()
            .shapes
            .iter()
            .find_map(|shape| handle(&shape.shape, h.row("a").right(), width))
            .expect("visible scrollbar")
    }
    for collapsed in [false, true] {
        for zoom in [1.0, 1.29] {
            let mut h = Harness::new();
            h.ctx.set_zoom_factor(zoom);
            h.extra = (0..30).map(|i| format!("session-{i}")).collect();
            let mut width = 0.0;
            for _ in 0..4 {
                width = h.frame(vec![], collapsed).width;
            }
            let first = h.row("a");
            if collapsed {
                assert!((first.width() - first.height()).abs() < 0.01, "{first:?}");
            }
            assert!(
                !h.output.as_ref().unwrap().shapes.iter().any(|shape| handle(
                    &shape.shape,
                    first.right(),
                    width
                )
                .is_some()),
                "idle scrollbar must be hidden"
            );
            let pointer = egui::pos2(width - 2.5, first.top() + 20.0);
            for _ in 0..6 {
                h.frame(vec![Event::PointerMoved(pointer)], collapsed);
            }
            let idle = bar(&h, width);
            assert!(
                idle.left() > first.right(),
                "scrollbar must have its own gutter"
            );
            assert!(
                (width - idle.right()).abs() <= 1.6,
                "bar must sit beside the divider: {idle:?}, divider={width}"
            );
            let pointer = idle.center();
            for _ in 0..6 {
                h.frame(vec![Event::PointerMoved(pointer)], collapsed);
            }
            assert!(
                bar(&h, width).width() <= 3.01,
                "hover must not expand the scrollbar"
            );
            h.frame(
                vec![
                    Event::PointerMoved(first.center()),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, -3.0),
                        modifiers: Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                    },
                ],
                collapsed,
            );
            for _ in 0..4 {
                h.frame(vec![], collapsed);
            }
            assert!(
                h.row("a").top() < first.top(),
                "wheel must scroll: collapsed={collapsed} zoom={zoom} first={first:?} now={:?} pointer={:?}",
                h.row("a"),
                h.ctx.input(|i| i.pointer.hover_pos())
            );
            let scrolled = h.row("a").top();
            let thumb = bar(&h, width);
            assert!(thumb.width() <= 3.01);
            h.frame(Harness::pointer(thumb.center(), true), collapsed);
            h.frame(
                vec![Event::PointerMoved(thumb.center() + egui::vec2(0.0, 70.0))],
                collapsed,
            );
            assert!(bar(&h, width).width() <= 3.01);
            let action = h.frame(
                Harness::pointer(thumb.center() + egui::vec2(0.0, 70.0), false),
                collapsed,
            );
            h.frame(vec![], collapsed);
            assert!(
                h.row("a").top() < scrolled,
                "thumb drag: collapsed={collapsed} zoom={zoom} thumb={thumb:?} before={scrolled} now={:?} width={} action={:?}",
                h.row("a"),
                action.width,
                action.select
            );
            assert!(action.select.is_none() && action.reorder.is_none());
            assert!(bar(&h, width).width() <= 3.01);
            for _ in 0..6 {
                h.frame(
                    vec![Event::PointerMoved(egui::pos2(width + 80.0, 300.0))],
                    collapsed,
                );
            }
            assert!(
                !h.output.as_ref().unwrap().shapes.iter().any(|shape| handle(
                    &shape.shape,
                    h.row("a").right(),
                    width
                )
                .is_some()),
                "scrollbar must disappear after pointer leaves"
            );
            assert_ne!(
                h.ctx.style_of(egui::Theme::Dark).spacing.scroll.bar_width,
                3.0,
                "sidebar style must remain local"
            );
        }
    }
}

#[test]
fn sidebar_divider_uses_panel_strokes_and_drags_between_both_layouts() {
    let mut h = Harness::new();
    for collapsed in [false, true] {
        for _ in 0..3 {
            h.frame(vec![Event::PointerGone], collapsed);
        }
        let edge = h
            .ctx
            .read_response(egui::Id::new("sidebar-resize"))
            .unwrap()
            .rect;
        let divider = |h: &Harness, stroke: egui::Stroke| {
            h.output.as_ref().unwrap().shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::LineSegment { points, stroke: painted }
                    if *painted == stroke
                        && points[0].x == points[1].x
                        && (points[0].x - edge.left()).abs() <= stroke.width
                        && points[1].y - points[0].y > h.height - 2.0)
            })
        };
        let style = h.ctx.style_of(egui::Theme::Dark);
        assert!(divider(&h, style.visuals.widgets.noninteractive.bg_stroke));
        h.frame(vec![Event::PointerMoved(edge.center())], collapsed);
        assert!(divider(&h, style.visuals.widgets.hovered.fg_stroke));
        assert_eq!(
            h.output.as_ref().unwrap().platform_output.cursor_icon,
            egui::CursorIcon::ResizeHorizontal
        );
        h.frame(Harness::pointer(edge.center(), true), collapsed);
        assert!(divider(&h, style.visuals.widgets.active.fg_stroke));

        let target = egui::pos2(if collapsed { 303.0 } else { 3.0 }, edge.center().y);
        h.frame(vec![Event::PointerMoved(target)], collapsed);
        h.frame(vec![], collapsed);
        let preview = h.frame(vec![], collapsed);
        assert_eq!(preview.width < 100.0, !collapsed);
        assert!(!preview.toggle && preview.resize_width.is_none());

        // Crossing the snap point twice in the same drag keeps the grip captured.
        h.frame(vec![Event::PointerMoved(edge.center())], collapsed);
        h.frame(vec![], collapsed);
        let preview = h.frame(vec![], collapsed);
        assert_eq!(preview.width < 100.0, collapsed);
        assert!(!preview.toggle && preview.resize_width.is_none());
        let updated = h.frame(Harness::pointer(target, false), collapsed);
        assert!(updated.toggle);
        assert_eq!(updated.resize_width, collapsed.then_some(300.0));
        assert_eq!(h.width, if collapsed { 300.0 } else { 238.0 });
    }
}

#[test]
fn sidebar_rail_drag_hides_only_on_release_at_the_left_edge() {
    let mut h = Harness::new();
    h.frame(vec![], true);
    let edge = h
        .ctx
        .read_response(egui::Id::new("sidebar-resize"))
        .unwrap()
        .rect
        .center();
    let left = egui::pos2(4., edge.y);
    h.frame(Harness::pointer(edge, true), true);
    assert!(!h.frame(vec![Event::PointerMoved(left)], true).hide);
    assert!(!h.frame(vec![Event::PointerMoved(edge)], true).hide);
    assert!(!h.frame(Harness::pointer(edge, false), true).hide);
    h.frame(Harness::pointer(edge, true), true);
    h.frame(vec![Event::PointerMoved(left)], true);
    let actions = h.frame(Harness::pointer(left, false), true);
    assert!(actions.hide && !actions.toggle && actions.resize_width.is_none());
}

#[test]
fn sidebar_never_settles_at_an_intermediate_rail_width() {
    let mut h = Harness::new();
    let expanded = h.frame(vec![], false).width;
    let grab = egui::pos2(expanded + 3.0, 350.0);
    h.frame(Harness::pointer(grab, true), false);
    let middle = h.frame(vec![Event::PointerMoved(egui::pos2(153.0, grab.y))], false);
    assert_eq!(
        middle.width,
        ai_terminal::model::UiSettings::MIN_SIDEBAR_WIDTH
    );
    assert!(!middle.toggle && middle.resize_width.is_none());

    // Holding the divider in the gap still settles on a full-width rail.
    let snap = egui::pos2(123.0, grab.y);
    let start = h.frame(vec![Event::PointerMoved(snap)], false).width;
    let easing = h.frame(vec![], false).width;
    assert!(easing < start && easing > 60.0);
    let rail = h.frame(vec![], false);
    assert_eq!(rail.width, 60.0);
    assert!(!rail.toggle && rail.resize_width.is_none());
    let release = h.frame(Harness::pointer(snap, false), false);
    assert!(release.toggle && release.resize_width.is_none());
    assert_eq!(release.width, 60.0);
    assert_eq!(h.frame(vec![], true).width, 60.0);
    assert_eq!(h.width, expanded);

    let button = h
        .ctx
        .read_response(egui::Id::new("sidebar-toggle"))
        .unwrap();
    assert!(h.click(button.rect.center(), true).toggle);
    let start = h.frame(vec![], false).width;
    let easing = h.frame(vec![], false).width;
    assert!(start < easing && easing < expanded);
    assert_eq!(h.frame(vec![], false).width, expanded);
}

#[test]
fn sidebar_toolbar_glyphs_match_in_both_orientations() {
    for zoom in [0.88, 1.14] {
        let mut h = Harness::new();
        h.ctx.set_zoom_factor(zoom);
        let [horizontal, vertical] = [false, true].map(|collapsed| {
            for _ in 0..3 {
                h.frame(vec![], collapsed);
            }
            let widths =
                [
                    "settings-button",
                    "session-search",
                    "remote-chat",
                    ai_terminal::chrome::NEW_TERMINAL_ID,
                    "sidebar-toggle",
                ]
                .map(|id| {
                    let button = h.ctx.read_response(egui::Id::new(id)).unwrap().rect;
                    let area = Rect::from_center_size(button.center(), egui::Vec2::splat(26.0));
                    let ink = h.output.as_ref().unwrap().shapes.iter().fold(
                        Rect::NOTHING,
                        |ink, shape| {
                            let bounds = shape.shape.visual_bounding_rect();
                            if bounds.is_positive() && area.contains_rect(bounds) {
                                ink.union(bounds)
                            } else {
                                ink
                            }
                        },
                    );
                    assert!(
                        ink.width() >= 10.0,
                        "zoom {zoom}, rail {collapsed}, {id}: {ink:?} within {area:?}"
                    );
                    ink.size()
                });
            let min = widths
                .into_iter()
                .map(|size| size.x)
                .fold(f32::INFINITY, f32::min);
            let max = widths.into_iter().map(|size| size.x).fold(0.0, f32::max);
            assert!(max <= min * 1.16, "zoom {zoom}: {widths:?}");
            widths
        });
        let pixel = 1.0 / h.ctx.pixels_per_point();
        for (wide, tall) in horizontal.into_iter().zip(vertical) {
            assert!(
                (wide - tall).abs().max_elem() <= pixel,
                "zoom {zoom}: {wide:?} vs {tall:?}"
            );
        }
    }
}

#[test]
fn sidebar_resize_uses_the_divider_outside_the_scrollbar_and_preserves_limits() {
    let mut h = Harness::new();
    h.extra = (0..30).map(|i| format!("session-{i}")).collect();
    h.frame(vec![], false);
    let before = h.row("a").width();
    let grab = egui::pos2(h.width + 2.0, 350.0);
    h.frame(Harness::pointer(grab, true), false);
    h.frame(
        vec![Event::PointerMoved(grab + egui::vec2(60.0, 0.0))],
        false,
    );
    h.frame(Harness::pointer(grab + egui::vec2(60.0, 0.0), false), false);
    h.frame(vec![], false);
    assert!(h.width > 290.0 && h.row("a").width() > before + 50.0);
    let grab = egui::pos2(h.width + 2.0, 350.0);
    h.frame(Harness::pointer(grab, true), false);
    h.frame(
        vec![Event::PointerMoved(grab + egui::vec2(700.0, 0.0))],
        false,
    );
    h.frame(
        Harness::pointer(grab + egui::vec2(700.0, 0.0), false),
        false,
    );
    assert_eq!(h.width, ai_terminal::model::UiSettings::MAX_SIDEBAR_WIDTH);
}

#[test]
fn card_click_edit_and_drag_produce_distinct_actions() {
    let mut h = Harness::new();
    h.frame(vec![], false);
    let b = h.row("b");
    assert_eq!(h.click(b.center(), false).select.as_deref(), Some("b"));
    let a = h.row("a");
    let edit = h.click(egui::pos2(a.right() - 15.0, a.center().y), false);
    assert_eq!(edit.rename.as_deref(), Some("a"));
    assert!(edit.select.is_none(), "edit must not also activate the row");
    let c = h.row("c");
    h.frame(Harness::pointer(a.center(), true), false);
    h.frame(
        vec![Event::PointerMoved(a.center() + egui::vec2(0.0, 12.0))],
        false,
    );
    let destination = egui::pos2(c.center().x, c.bottom() - 8.0);
    h.frame(vec![Event::PointerMoved(destination)], false);
    let dropped = h.frame(Harness::pointer(destination, false), false);
    assert_eq!(dropped.reorder, Some(("a".into(), "c".into(), true)));
}

#[test]
fn collapsed_rail_keeps_clickable_agent_rows_and_expands_again() {
    let mut h = Harness::new();
    h.frame(vec![], false);
    h.frame(vec![], false);
    assert!(h.row("a").width() > 180.0);
    for _ in 0..3 {
        h.frame(vec![], true);
    }
    let collapsed = h.frame(vec![], true);
    assert!(
        h.row("a").width() < 55.0,
        "row {:?}, panel {}",
        h.row("a"),
        collapsed.width
    );
    let b = h.row("b");
    assert_eq!(h.click(b.center(), true).select.as_deref(), Some("b"));
    assert!(
        (b.width() - b.height()).abs() < 0.01,
        "collapsed session must be square: {b:?}"
    );
    for _ in 0..4 {
        h.frame(vec![], false);
    }
    assert!(h.row("a").width() > 180.0);
}

#[test]
fn expanded_cards_keep_equal_side_insets_with_and_without_overflow() {
    for zoom in [0.71, 1.0, 1.42, 2.0] {
        for count in [0, 30] {
            let mut h = Harness::new();
            h.ctx.set_zoom_factor(zoom);
            h.extra = (0..count).map(|i| format!("extra-{i}")).collect();
            for _ in 0..6 {
                h.frame(vec![], false);
            }
            let row = h.row("a");
            let tolerance = 1.0 / h.ctx.pixels_per_point() + 0.01;
            assert!((row.left() - 8.0).abs() <= tolerance);
            assert!(
                (h.width - row.right() - 8.0).abs() <= tolerance,
                "zoom {zoom}, extra {count}: row {row:?}, panel {}",
                h.width
            );
        }
    }
}

#[test]
fn collapsed_toolbar_matches_session_tiles_and_keeps_a_compact_pitch() {
    for zoom in [0.71, 1.0, 1.42, 2.0] {
        let mut h = Harness::new();
        h.ctx.set_zoom_factor(zoom);
        h.frame(vec![], true);
        h.frame(vec![], true);
        let session = h.row("a");
        let tolerance = 1.0 / h.ctx.pixels_per_point() + 0.01;
        let controls = [
            "settings-button",
            "session-search",
            "remote-chat",
            ai_terminal::chrome::NEW_TERMINAL_ID,
            "sidebar-toggle",
        ]
        .map(|id| h.ctx.read_response(egui::Id::new(id)).unwrap().rect);
        let output = h.output.as_ref().unwrap();
        let disc = |rect: Rect| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle)
                    if circle.fill == egui::Color32::from_gray(29)
                        && rect.contains(circle.center) =>
                {
                    Some(circle.radius)
                }
                _ => None,
            })
        };
        let header_y =
            f32::from(ai_terminal::chrome::WORKSPACE_INSET) + ai_terminal::chrome::CONTROL * 0.5;
        assert!((controls[0].center().y - header_y).abs() <= tolerance);
        let avatar_radius = disc(session).expect("session avatar disc");
        for rect in controls {
            assert!(output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(tile) if tile.rect == rect)
            }));
            assert!((disc(rect).expect("tool disc") - avatar_radius).abs() < 0.01);
            assert_eq!(rect.size(), session.size());
            assert!(
                (rect.center().x - session.center().x).abs() <= tolerance,
                "zoom {zoom}: control {rect:?}, session {session:?}"
            );
        }
        for pair in controls.windows(2) {
            assert!((pair[1].top() - pair[0].bottom() - 4.0).abs() <= tolerance);
        }
        assert!(h.click(controls[1].center(), true).search);
        assert!(h.click(controls[2].center(), true).gateway);
        assert!((h.row("b").top() - session.bottom() - 4.0).abs() <= tolerance);
    }
}

fn text_rect(output: &egui::FullOutput, wanted: &str) -> Option<Rect> {
    text_shape(output, wanted).map(|text| Rect::from_min_size(text.pos, text.galley.size()))
}

fn text_shape<'a>(
    output: &'a egui::FullOutput,
    wanted: &str,
) -> Option<&'a egui::epaint::TextShape> {
    fn find<'a>(shape: &'a egui::Shape, wanted: &str) -> Option<&'a egui::epaint::TextShape> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == wanted => Some(text),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, wanted)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .rev()
        .find_map(|s| find(&s.shape, wanted))
}
#[test]
fn new_session_is_a_shell_menu_without_directory_or_agent_selection() {
    for collapsed in [false, true] {
        let mut h = Harness::new();
        h.frame(vec![], collapsed);
        let button = h
            .ctx
            .read_response(egui::Id::new(ai_terminal::chrome::NEW_TERMINAL_ID))
            .expect("new terminal control")
            .rect;
        h.click(button.center(), collapsed);
        h.frame(vec![], collapsed);
        let output = h.output.as_ref().unwrap();
        for label in ["PowerShell", "CMD", "Git Bash"] {
            assert!(text_rect(output, label).is_some(), "missing shell {label}");
        }
        assert!(text_rect(output, "工作目录").is_none());
        assert!(text_rect(output, "Agent").is_none());
        let cmd = text_rect(output, "CMD").unwrap();
        assert_eq!(h.click(cmd.center(), collapsed).create, Some(Agent::Cmd));
    }
}

#[test]
fn shell_menu_icons_share_stable_click_targets_with_their_labels() {
    use ai_terminal::i18n::{self, Language};
    let shells = [
        (Agent::Shell, "\u{ebc7}"),
        (Agent::Cmd, "\u{ebc4}"),
        (Agent::Bash, "\u{ebca}"),
    ];
    let layout = |h: &Harness| {
        let output = h.output.as_ref().unwrap();
        let bounds = |text| text_shape(output, text).unwrap().visual_bounding_rect();
        shells.map(|(shell, glyph)| (bounds(glyph), bounds(shell.label())))
    };
    for (language, zoom, collapsed) in [(Language::ZhCn, 1.33, false), (Language::En, 0.97, true)] {
        let mut h = Harness::new();
        i18n::apply(&h.ctx, language);
        h.ctx.set_zoom_factor(zoom);
        for _ in 0..3 {
            h.frame(vec![], collapsed);
        }
        let trigger = h
            .ctx
            .read_response(egui::Id::new(ai_terminal::chrome::NEW_TERMINAL_ID))
            .unwrap()
            .rect;
        for (index, (shell, _)) in shells.into_iter().enumerate() {
            h.click(trigger.center(), collapsed);
            h.frame(vec![], collapsed);
            let rows = layout(&h);
            let (icon, label) = rows[index];
            assert!((icon.center().y - label.center().y).abs() < 1.5);
            assert!(icon.right() < label.left());
            assert!((icon.center().x - rows[0].0.center().x).abs() < 1.0);
            assert!((label.left() - rows[0].1.left()).abs() < 1.5);
            let pos = if collapsed {
                label.center()
            } else {
                icon.center()
            };
            for events in [
                vec![Event::PointerMoved(pos)],
                vec![],
                vec![Event::PointerMoved(trigger.center())],
                vec![],
                Harness::pointer(pos, true),
                vec![],
            ] {
                assert!(h.frame(events, collapsed).create.is_none());
                assert_eq!(layout(&h), rows);
            }
            assert_eq!(
                h.frame(Harness::pointer(pos, false), collapsed).create,
                Some(shell)
            );
            h.frame(vec![], collapsed);
        }
    }
}

#[test]
fn settings_replaces_title_and_aligns_with_header_controls_at_all_zoom_levels() {
    use ai_terminal::i18n::{self, Language};
    for (zoom, language) in [
        (0.97, Language::ZhCn),
        (1.0, Language::En),
        (1.33, Language::En),
        (1.5, Language::ZhCn),
        (2.0, Language::En),
    ] {
        let mut h = Harness::new();
        i18n::apply(&h.ctx, language);
        h.ctx.set_zoom_factor(zoom);
        h.frame(vec![], false);
        h.frame(vec![], false);
        let rects = [
            "settings-button",
            "session-search",
            "remote-chat",
            ai_terminal::chrome::NEW_TERMINAL_ID,
            "sidebar-toggle",
        ]
        .map(|id| h.ctx.read_response(egui::Id::new(id)).unwrap().rect);
        assert!(text_rect(h.output.as_ref().unwrap(), "AI终端").is_none());
        assert!(h.click(rects[0].center(), false).settings);
        assert!(h.click(rects[1].center(), false).search);
        assert!(h.click(rects[2].center(), false).gateway);
        for pair in rects.windows(2) {
            assert!(pair[0].right() <= pair[1].left());
        }
        for rect in rects {
            assert!((rect.center().y - rects[0].center().y).abs() < 0.1);
            assert!((rect.height() - rects[0].height()).abs() < 0.1);
        }
    }
}

#[test]
fn hovered_and_selected_cards_use_distinct_fills_without_a_separate_outline() {
    fn card(h: &Harness) -> egui::epaint::RectShape {
        fn find(shape: &egui::Shape, rect: Rect) -> Option<egui::epaint::RectShape> {
            match shape {
                egui::Shape::Rect(shape) if shape.rect == rect => Some(shape.clone()),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, rect)),
                _ => None,
            }
        }
        h.output
            .as_ref()
            .unwrap()
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape, h.row("b")))
            .expect("card background")
    }
    fn outlined(h: &Harness) -> bool {
        fn find(shape: &egui::Shape, rect: Rect) -> bool {
            match shape {
                egui::Shape::Rect(shape) => {
                    shape.rect.center().distance(rect.center()) < 0.1
                        && (shape.rect.width() - rect.width()).abs() < 2.0
                        && shape.stroke != egui::Stroke::NONE
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| find(shape, rect)),
                _ => false,
            }
        }
        h.output
            .as_ref()
            .unwrap()
            .shapes
            .iter()
            .any(|shape| find(&shape.shape, h.row("b")))
    }
    for collapsed in [false, true] {
        for color in std::iter::once(None).chain(SessionColor::ALL.into_iter().map(Some)) {
            let mut h = Harness::new();
            h.color = color;
            h.frame(
                vec![Event::PointerMoved(egui::pos2(800.0, 500.0))],
                collapsed,
            );
            let normal = card(&h);
            h.active = "b";
            h.frame(vec![], collapsed);
            let selected = card(&h);
            assert!(!outlined(&h), "selected card has no separate outline");
            h.active = "a";
            let pos = h.row("b").center();
            h.frame(vec![Event::PointerMoved(pos)], collapsed);
            let hovered = card(&h);
            assert!(!outlined(&h), "hovered card has no separate outline");
            assert_ne!(hovered.fill, selected.fill, "hover and selected: {color:?}");
            assert_ne!(hovered.fill, normal.fill, "hover and idle: {color:?}");
            assert_eq!(hovered.rect, selected.rect);
            assert_eq!(hovered.rect, normal.rect);
            assert_ne!(
                normal.fill, selected.fill,
                "normal remains subdued: {color:?}"
            );
            for state in [normal, selected, hovered] {
                assert_eq!(
                    state.stroke,
                    egui::Stroke::NONE,
                    "no contrasting card outline"
                );
            }
        }
    }
}

#[test]
fn right_click_palette_sets_and_resets_color_without_selecting_another_tab() {
    for collapsed in [false, true] {
        let mut h = Harness::new();
        for wanted in SessionColor::ALL.into_iter().map(Some).chain([None]) {
            h.frame(vec![], collapsed);
            let pos = h.row("b").center();
            for pressed in [true, false] {
                h.frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    collapsed,
                );
            }
            h.frame(vec![], collapsed);
            let menu = text_rect(h.output.as_ref().unwrap(), "会话颜色").unwrap();
            h.click(menu.center(), collapsed);
            h.frame(vec![], collapsed);
            let swatches: Vec<_> = std::iter::once(None)
                .chain(SessionColor::ALL.into_iter().map(Some))
                .map(|color| {
                    h.ctx
                        .read_response(egui::Id::new(("session-color", "b", color)))
                        .unwrap()
                        .rect
                })
                .collect();
            assert!(
                swatches
                    .iter()
                    .all(|rect| (rect.center().y - swatches[0].center().y).abs() < 0.1),
                "all seven choices must stay on one row"
            );
            let swatch = h
                .ctx
                .read_response(egui::Id::new(("session-color", "b", wanted)))
                .expect("palette swatch available")
                .rect;
            let actions = h.click(swatch.center(), collapsed);
            assert_eq!(actions.color, Some(("b".into(), wanted)));
            assert!(
                actions.select.is_none(),
                "color changes must not activate the tab"
            );
            h.color = wanted;
            h.frame(
                vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                collapsed,
            );
        }
    }
}

#[test]
fn result_indicator_disappears_after_reading_in_both_sidebar_sizes() {
    fn result_dot(shape: &egui::Shape, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Circle(circle) => circle.fill == color,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| result_dot(shape, color)),
            _ => false,
        }
    }
    for collapsed in [false, true] {
        for (activity, color) in [
            (Activity::Completed, ai_terminal::chrome::COMPLETED),
            (Activity::Failed, ai_terminal::chrome::FAILED),
        ] {
            let mut h = Harness::new();
            h.activity = activity;
            h.unread = true;
            h.frame(vec![], collapsed);
            assert!(
                h.output
                    .as_ref()
                    .unwrap()
                    .shapes
                    .iter()
                    .any(|s| result_dot(&s.shape, color))
            );
            h.unread = false;
            h.frame(vec![], collapsed);
            assert!(
                !h.output
                    .as_ref()
                    .unwrap()
                    .shapes
                    .iter()
                    .any(|s| result_dot(&s.shape, color)),
                "a viewed {activity:?} must not retain an unread dot"
            );
            assert_eq!(h.activity, activity);
        }
    }
}

#[test]
fn drag_card_follows_grab_point_and_rows_make_space_without_committing_early() {
    for collapsed in [false, true] {
        for zoom in [0.71, 1.0, 1.42, 2.0] {
            let mut h = Harness::new();
            h.ctx.set_zoom_factor(zoom);
            for _ in 0..3 {
                h.frame(vec![], collapsed);
            }
            let a = h.row("a");
            let b = h.row("b");
            let c = h.row("c");
            let grab = egui::vec2(12.0, 11.0);
            let press = a.min + grab;
            h.frame(Harness::pointer(press, true), collapsed);
            h.frame(
                vec![Event::PointerMoved(press + egui::vec2(0.0, 15.0))],
                collapsed,
            );
            let pointer = c.min + grab;
            let actions = h.frame(vec![Event::PointerMoved(pointer)], collapsed);
            assert!(
                egui::DragAndDrop::has_any_payload(&h.ctx),
                "drag not started"
            );
            h.frame(vec![], collapsed);
            assert!(actions.reorder.is_none());
            assert!(actions.select.is_none());
            assert_eq!(
                h.row("a"),
                c,
                "the source leaves a full-size destination gap"
            );
            assert_eq!(h.row("b"), a);
            assert_eq!(h.row("c"), b);
            let ghost = Rect::from_min_size(pointer - grab, a.size());
            assert!(
                h.output.as_ref().unwrap().shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Rect(card) if card.rect == ghost
                    && card.fill == ai_terminal::chrome::SELECTED)
                }),
                "full card must follow the pointer at its original grab point: {ghost:?}"
            );
            // A stationary pointer must not feed the shifted card geometry back into ordering.
            for _ in 0..8 {
                h.frame(vec![], collapsed);
                assert_eq!(h.row("a"), c);
                assert_eq!(h.row("b"), a);
            }
            assert!(!h.output.as_ref().unwrap().shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("C:/项目"))
            }), "a hover tooltip must not cover the card during dragging");
            let actions = h.frame(Harness::pointer(pointer, false), collapsed);
            assert_eq!(actions.reorder, Some(("a".into(), "c".into(), true)));
            assert!(actions.select.is_none() && actions.rename.is_none());
        }
    }
}

#[test]
fn drag_can_move_up_or_cancel_without_opening_a_session() {
    for collapsed in [false, true] {
        for cancel in ["escape", "outside", "none"] {
            let mut h = Harness::new();
            h.frame(vec![], collapsed);
            let a = h.row("a");
            let c = h.row("c");
            h.frame(Harness::pointer(c.center(), true), collapsed);
            h.frame(
                vec![Event::PointerMoved(c.center() - egui::vec2(0.0, 15.0))],
                collapsed,
            );
            h.frame(vec![Event::PointerMoved(a.center())], collapsed);
            h.frame(vec![], collapsed);
            assert_eq!(h.row("c"), a);
            let pointer = if cancel == "outside" {
                egui::pos2(600.0, 250.0)
            } else {
                a.center()
            };
            if cancel == "escape" {
                h.frame(
                    vec![Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    collapsed,
                );
            }
            let actions = h.frame(Harness::pointer(pointer, false), collapsed);
            assert_eq!(
                actions.reorder,
                (cancel == "none").then(|| ("c".into(), "a".into(), false))
            );
            assert!(actions.select.is_none() && actions.rename.is_none());
            h.frame(vec![], collapsed);
            h.frame(vec![], collapsed);
            assert_eq!(h.row("a"), a);
            assert_eq!(h.row("c"), c);
            assert!(!egui::DragAndDrop::has_any_payload(&h.ctx));
        }
    }
}

#[test]
fn held_card_released_over_the_rail_footer_does_not_hide_or_reorder() {
    let mut h = Harness::new();
    h.extra = (0..30).map(|i| format!("extra-{i}")).collect();
    h.frame(vec![], true);
    let card = h.row("a").center();
    let footer = h
        .ctx
        .read_response(egui::Id::new("sidebar-hide"))
        .unwrap()
        .rect
        .center();
    h.frame(Harness::pointer(card, true), true);
    h.frame(vec![Event::PointerMoved(card + egui::vec2(0., 15.))], true);
    h.frame(vec![Event::PointerMoved(footer)], true);
    let result = h.frame(Harness::pointer(footer, false), true);
    assert!(!result.hide && result.reorder.is_none());
    assert!(h.click(footer, true).hide);
}

#[test]
fn held_card_scrolls_long_lists_at_the_edge_and_stops_after_cancel() {
    for collapsed in [false, true] {
        let mut h = Harness::new();
        h.extra = (0..30).map(|i| format!("extra-{i}")).collect();
        for _ in 0..4 {
            h.frame(vec![], collapsed);
        }
        let a = h.row("a");
        h.frame(Harness::pointer(a.center(), true), collapsed);
        h.frame(
            vec![Event::PointerMoved(a.center() + egui::vec2(0.0, 15.0))],
            collapsed,
        );
        let edge = egui::pos2(a.center().x, h.height - 15.0);
        h.frame(vec![Event::PointerMoved(edge)], collapsed);
        let before = h.row("extra-0").top();
        for _ in 0..24 {
            h.frame(vec![], collapsed);
        }
        assert!(
            h.row("extra-0").top() < before - 10.0,
            "held card should scroll the overflowing list"
        );
        let outside = egui::pos2(600.0, 250.0);
        assert!(
            h.frame(Harness::pointer(outside, false), collapsed)
                .reorder
                .is_none()
        );
        for _ in 0..8 {
            h.frame(vec![], collapsed);
        }
        let settled = h.row("extra-0");
        for _ in 0..8 {
            h.frame(vec![], collapsed);
            assert_eq!(h.row("extra-0"), settled);
            assert!(
                h.output
                    .as_ref()
                    .unwrap()
                    .viewport_output
                    .values()
                    .all(|v| !v.repaint_delay.is_zero()),
                "a cancelled drag must not leave an idle repaint loop"
            );
        }
    }
}

#[test]
fn remote_chat_submenu_targets_the_clicked_agent_and_channel() {
    use ai_terminal::i18n::{self, Language};
    use sidebar::RemoteChannel;
    for (collapsed, language, title) in [
        (false, Language::ZhCn, "远程对话"),
        (true, Language::En, "Remote chat"),
    ] {
        for (id, choice) in [
            ("b", Some(RemoteChannel::Wechat)),
            ("b", Some(RemoteChannel::Feishu)),
            ("b", Some(RemoteChannel::DingTalk)),
            ("b", Some(RemoteChannel::WeCom)),
            ("a", None),
            ("c", None),
        ] {
            let mut h = Harness::new();
            h.activity = Activity::Exited;
            i18n::apply(&h.ctx, language);
            h.frame(vec![], collapsed);
            let pos = h.row(id).center();
            for pressed in [true, false] {
                h.frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    collapsed,
                );
            }
            h.frame(vec![], collapsed);
            let menu = text_rect(h.output.as_ref().unwrap(), title);
            let Some(channel) = choice else {
                assert!(menu.is_none());
                continue;
            };
            let actions = h.click(menu.unwrap().center(), collapsed);
            assert!(actions.remote_chat.is_none());
            h.frame(vec![], collapsed);
            let item = text_rect(h.output.as_ref().unwrap(), channel.label(&h.ctx)).unwrap();
            let actions = h.click(item.center(), collapsed);
            assert_eq!(actions.remote_chat, Some((id.to_owned(), channel)));
            assert!(
                actions.select.is_none() && actions.close.is_none() && actions.rename.is_none()
            );
        }
    }
}

#[test]
fn session_context_menu_groups_without_selecting_or_closing_a_terminal() {
    use sidebar::GroupAction;
    for collapsed in [false, true] {
        for choice in ["新建分组…", "开发队", "移出分组", "重命名分组…", "解散分组"]
        {
            let mut h = Harness::new();
            h.groups.push(ai_terminal::model::SessionGroup {
                id: "team".into(),
                name: "开发队".into(),
                members: vec!["b".into(), "c".into()],
            });
            h.frame(vec![], collapsed);
            let pos = h.row("b").center();
            for pressed in [true, false] {
                h.frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    collapsed,
                );
            }
            h.frame(vec![], collapsed);
            let menu = text_rect(h.output.as_ref().unwrap(), "分组").unwrap();
            h.click(menu.center(), collapsed);
            h.frame(vec![], collapsed);
            let item = text_rect(h.output.as_ref().unwrap(), choice).unwrap();
            let actions = h.click(item.center(), collapsed);
            assert!(
                actions.select.is_none() && actions.close.is_none() && actions.rename.is_none()
            );
            match (choice, actions.group.unwrap()) {
                ("新建分组…", GroupAction::Create(id)) => assert_eq!(id, "b"),
                ("开发队", GroupAction::Assign(id, target)) => {
                    assert_eq!(id, "b");
                    assert_eq!(target.as_deref(), Some("team"));
                }
                ("移出分组", GroupAction::Assign(id, target)) => {
                    assert_eq!(id, "b");
                    assert_eq!(target, None);
                }
                ("重命名分组…", GroupAction::Rename(id))
                | ("解散分组", GroupAction::Dissolve(id)) => {
                    assert_eq!(id, "team")
                }
                _ => panic!("unexpected group menu action"),
            }
        }
    }
}

#[test]
fn group_submenus_keep_one_line_at_each_zoom_and_language() {
    use ai_terminal::i18n::{self, Language};
    for language in [Language::ZhCn, Language::En] {
        for zoom in [0.75, 1.0, 1.33, 2.0] {
            let mut h = Harness::new();
            h.ctx.set_zoom_factor(zoom);
            i18n::apply(&h.ctx, language);
            let long_name = "很长的项目队伍名称 / A very long project team name ".repeat(8);
            h.groups = vec![
                ai_terminal::model::SessionGroup {
                    id: "team".into(),
                    name: "聚合团队".into(),
                    members: vec!["b".into()],
                },
                ai_terminal::model::SessionGroup {
                    id: "long".into(),
                    name: long_name.clone(),
                    members: vec!["c".into()],
                },
            ];
            for _ in 0..3 {
                h.frame(vec![], false);
            }
            let pos = h.row("b").center();
            for pressed in [true, false] {
                h.frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    false,
                );
            }
            h.frame(vec![], false);
            let menu = text_rect(
                h.output.as_ref().unwrap(),
                if language == Language::En {
                    "Group"
                } else {
                    "分组"
                },
            )
            .unwrap();
            h.click(menu.center(), false);
            h.frame(vec![], false);
            let commands = if language == Language::En {
                [
                    "New group…",
                    "Remove from group",
                    "Rename group…",
                    "Ungroup sessions",
                ]
            } else {
                ["新建分组…", "移出分组", "重命名分组…", "解散分组"]
            };
            fn find<'a>(
                shape: &'a egui::Shape,
                wanted: &str,
            ) -> Option<&'a egui::epaint::TextShape> {
                match shape {
                    egui::Shape::Text(t) if t.galley.job.text == wanted => Some(t),
                    egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, wanted)),
                    _ => None,
                }
            }
            let parent_commands = if language == Language::En {
                ["Rename", "Session color", "Close session"]
            } else {
                ["编辑名称", "会话颜色", "关闭会话"]
            };
            for label in commands
                .into_iter()
                .chain(parent_commands)
                .chain(["聚合团队", long_name.as_str()])
            {
                let text = h
                    .output
                    .as_ref()
                    .unwrap()
                    .shapes
                    .iter()
                    .find_map(|shape| find(&shape.shape, label))
                    .unwrap_or_else(|| panic!("missing {label} at {zoom:?}"));
                assert_eq!(text.galley.rows.len(), 1, "wrapped {label} at {zoom:?}");
                assert!(
                    text.galley.size().x <= 200.0,
                    "menu text exceeded fixed width"
                );
            }
        }
    }
}

#[test]
fn group_badges_are_monochrome_and_do_not_label_session_roles() {
    let mut h = Harness::new();
    h.groups.push(ai_terminal::model::SessionGroup {
        id: "team".into(),
        name: "聚合团队".into(),
        members: vec!["b".into(), "a".into()],
    });
    h.frame(vec![], false);
    h.frame(vec![], false);
    let output = h.output.as_ref().unwrap();
    let names: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.job.text == "聚合团队" => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(names.len(), 2);
    assert_eq!(
        names[0].galley.job.sections[0].format.color,
        names[1].galley.job.sections[0].format.color
    );
    assert!(text_rect(output, "主").is_none());
    assert!(text_rect(output, "L").is_none());
    assert_eq!(
        names[0].galley.job.sections[0].format.color,
        egui::Color32::BLACK
    );
    let white_badges=output.shapes.iter().filter(|shape| matches!(&shape.shape,egui::Shape::Rect(r) if r.fill==egui::Color32::WHITE && r.rect.height()<=20.0)).count();
    assert_eq!(white_badges, 2);
    for text in &names {
        assert_eq!(text.galley.rows.len(), 1);
        assert!(text.galley.size().x < 100.0);
        let badge = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r)
                    if r.fill == egui::Color32::WHITE && r.rect.contains(text.pos) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("white name badge");
        assert!((text.pos.x - badge.left() - 6.0).abs() < 0.1);
        assert!((badge.right() - text.pos.x - text.galley.size().x - 6.0).abs() < 0.1);
    }
    let badge_color = names[0].galley.job.sections[0].format.color;
    h.groups[0].name = "重命名队伍".into();
    h.frame(vec![], false);
    let renamed = h
        .output
        .as_ref()
        .unwrap()
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "重命名队伍" => {
                Some(t.galley.job.sections[0].format.color)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(renamed, badge_color);
    h.frame(vec![], true);
    h.frame(vec![], true);
    assert!(text_rect(h.output.as_ref().unwrap(), "主").is_none());
    assert!(text_rect(h.output.as_ref().unwrap(), "重").is_some());
    assert!(text_rect(h.output.as_ref().unwrap(), "重命名队伍").is_none());
}

#[test]
fn edit_highlight_stays_inset_and_keeps_the_original_hit_target() {
    use ai_terminal::{
        chrome,
        i18n::{self, Language},
        model::SessionGroup,
    };
    for (language, scale, grouped, remote) in [
        (Language::ZhCn, 1.75, true, false),
        (Language::En, 1.33, false, false),
        (Language::ZhCn, 1.07, false, true),
        (Language::En, 1.33, true, true),
    ] {
        let mut h = Harness::new();
        h.ctx.set_zoom_factor(scale);
        i18n::apply(&h.ctx, language);
        h.active = "b";
        h.width = 190.;
        if grouped {
            h.groups.push(SessionGroup {
                id: "git".into(),
                name: "Git 场景".into(),
                members: vec!["b".into()],
            });
            h.color = Some(SessionColor::Amber);
        }
        if remote {
            h.remote = sidebar::RemoteChannel::ALL[..2].to_vec();
        }
        for _ in 0..4 {
            h.frame(vec![], false);
        }
        let row = h.row("b");
        let hit = |h: &Harness| {
            h.ctx
                .read_response(egui::Id::new(("edit-session", "b")))
                .unwrap()
                .rect
        };
        let target = hit(&h);
        assert_eq!(target.size(), egui::Vec2::splat(chrome::CONTROL));
        let expected_y = if grouped || remote {
            row.top() + 16.
        } else {
            row.center().y
        };
        assert_eq!(target.center(), egui::pos2(row.right() - 18., expected_y));
        let name = |h: &Harness| text_rect(h.output.as_ref().unwrap(), "二号").unwrap();
        let before = name(&h);
        let pos = target.center();
        for (step, events) in [
            vec![Event::PointerMoved(pos)],
            vec![],
            Harness::pointer(pos, true),
            Harness::pointer(pos, false),
            vec![Event::PointerGone],
        ]
        .into_iter()
        .enumerate()
        {
            let a = h.frame(events, false);
            assert_eq!(a.rename.as_deref(), (step == 3).then_some("b"));
            assert!(a.select.is_none());
            assert_eq!((h.row("b"), name(&h), hit(&h)), (row, before, target));
            if step == 4 {
                continue;
            }
            let highlight = h
                .output
                .as_ref()
                .unwrap()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if target.contains_rect(r.rect) && r.rect.contains(pos) =>
                    {
                        Some(r)
                    }
                    _ => None,
                })
                .unwrap();
            assert!(highlight.fill.a() > 0 && highlight.fill.a() < 255);
            assert_eq!(highlight.rect.right(), row.right() - 8.);
            assert!(!highlight.rect.intersects(before));
            if grouped || remote {
                assert_eq!(highlight.rect.top(), row.top() + 8.);
                assert!(highlight.rect.bottom() < row.center().y + 3.);
            } else {
                assert_eq!(highlight.rect.center().y, row.center().y);
            }
        }
        // The padding around the visible pencil still belongs to the edit button.
        let action = h.click(target.left_top() + egui::vec2(2., 2.), false);
        assert_eq!(action.rename.as_deref(), Some("b"));
        assert!(action.select.is_none());
    }
}
