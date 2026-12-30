//! Local session metadata search; no terminal-history reads or disk access.
use crate::{chrome, dialogs, i18n, model::Agent, status::Activity, ui_text};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Attention,
    Unread,
    Working,
}

pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub project: &'a str,
    pub group: &'a str,
    pub agent: Agent,
    pub activity: Activity,
    pub live: bool,
    pub unread: bool,
    pub question: bool,
}

impl Entry<'_> {
    fn matches(&self, query: &str, filter: Filter) -> bool {
        let state = match filter {
            Filter::All => true,
            Filter::Attention => {
                self.live && self.activity == Activity::Waiting
                    || self.question
                    || self.unread && self.activity == Activity::Failed
            }
            Filter::Unread => self.unread || self.question,
            Filter::Working => self.live && self.activity == Activity::Working,
        };
        if !state {
            return false;
        }
        let text = [self.name, self.project, self.group, self.agent.label()]
            .join(" ")
            .to_lowercase();
        query.split_whitespace().all(|word| {
            if text.contains(word) {
                return true;
            }
            // Ordered subsequence permits compact name abbreviations.
            let mut remaining = text.chars();
            word.chars()
                .all(|needle| remaining.by_ref().any(|c| c == needle))
        })
    }
}

fn result_row(
    ui: &mut egui::Ui,
    item: &Entry<'_>,
    selected: bool,
    locale: i18n::Locale,
) -> egui::Response {
    let mut details = format!(
        "{} · {} · {}",
        item.project,
        item.agent.label(),
        i18n::activity(locale, item.activity)
    );
    if !item.group.is_empty() {
        details.push_str(" · ");
        details.push_str(item.group);
    }
    let width = ui.available_width();
    let text_width = width - 2. * chrome::GAP;
    let title = ui_text::layout(ui, item.name, dialogs::BODY_SIZE, chrome::TEXT, text_width);
    let subtitle = ui_text::layout(
        ui,
        &details,
        dialogs::SMALL_SIZE,
        chrome::SECONDARY,
        text_width,
    );
    // The form's normal button spacing is too tall between the two lines.
    let lines_height = title.size().y + chrome::TAB_GAP + subtitle.size().y;
    let size = egui::vec2(width, lines_height + 2. * chrome::TOOL_GAP);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            selected,
            item.name,
        )
    });
    chrome::marked_row(ui, rect, &response, selected);
    let clipped = title.elided || subtitle.elided;
    let mut pos = rect.left_top() + egui::vec2(chrome::GAP, chrome::TOOL_GAP);
    for (line, size, color) in [
        (title, dialogs::BODY_SIZE, chrome::TEXT),
        (subtitle, dialogs::SMALL_SIZE, chrome::SECONDARY),
    ] {
        ui.painter().galley(pos, line.clone(), color);
        ui_text::paint_emoji(ui.painter(), pos, &line, size, color);
        pos.y += line.size().y + chrome::TAB_GAP;
    }
    if clipped {
        response.on_hover_ui(|ui| {
            ui_text::multiline_label(ui, &format!("{}\n{details}", item.name));
        })
    } else {
        response
    }
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    query: String,
    filter: Filter,
    selected: usize,
    selected_id: Option<String>,
    focus: bool,
    ime_active: bool,
}

impl Search {
    pub fn show(&mut self, ctx: &egui::Context, entries: &[Entry<'_>]) -> Option<String> {
        if !self.open {
            return None;
        }
        let locale = i18n::locale(ctx);
        let width = (ctx.content_rect().width() - 64.0).clamp(210.0, 520.0);
        // Reserve a viewport-dependent but query-independent results area.
        // The centering anchor must never react to result count or empty-state text.
        let reserve = if width < 320.0 { 250.0 } else { 210.0 };
        let result_height = (ctx.content_rect().height() - reserve).clamp(60.0, 300.0);
        let mut open = self.open;
        let mut choice = None;
        dialogs::window(
            egui::Id::new("quick-session-search"),
            locale.text("快速切换会话", "Switch session"),
            &mut open,
            width,
        )
        .show(ctx, |ui| {
            // Let IME consume candidate keys/Enter when a composition is in
            // progress. Otherwise reserve navigation before TextEdit sees it.
            let (up, down, enter, escape) = ctx.input_mut(|i| {
                let mut composing = self.ime_active;
                for event in &i.events {
                    match event {
                        egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                            self.ime_active = !text.is_empty();
                            composing = true;
                        }
                        egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                            composing |= self.ime_active;
                            self.ime_active = false;
                        }
                        _ => {}
                    }
                }
                if composing {
                    return (false, false, false, false);
                }
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            let input = ui_text::search_edit(
                ui,
                &mut self.query,
                egui::Id::new("quick-session-query"),
                locale.text(
                    "搜索名称、项目、分组或 Agent",
                    "Search by name, project, group or agent",
                ),
                usize::MAX,
            );
            let opened = std::mem::take(&mut self.focus);
            if opened {
                input.request_focus();
            }
            let prior_filter = self.filter;
            ui.horizontal_wrapped(|ui| {
                for (filter, label) in [
                    (Filter::All, locale.text("全部", "All")),
                    (
                        Filter::Attention,
                        locale.text("需要处理", "Needs attention"),
                    ),
                    (Filter::Unread, locale.text("未读", "Unread")),
                    (Filter::Working, locale.text("运行中", "Working")),
                ] {
                    let button =
                        chrome::tab_button(self.filter == filter, egui::Button::new(label));
                    if ui.add(button).clicked() {
                        self.filter = filter;
                        input.request_focus();
                    }
                }
            });
            let query = self.query.to_lowercase();
            let results = entries
                .iter()
                .filter(|entry| entry.matches(&query, self.filter))
                .collect::<Vec<_>>();
            let reset_results = opened || input.changed() || prior_filter != self.filter;
            if reset_results {
                self.selected = 0;
                self.selected_id = None;
            } else if let Some(index) = results
                .iter()
                .position(|e| Some(e.id) == self.selected_id.as_deref())
            {
                self.selected = index;
            }
            self.selected = self.selected.min(results.len().saturating_sub(1));
            if escape {
                self.open = false;
                return;
            }
            if up {
                self.selected = self.selected.saturating_sub(1);
            }
            if down {
                self.selected = (self.selected + 1).min(results.len().saturating_sub(1));
            }
            self.selected_id = results.get(self.selected).map(|e| e.id.to_owned());
            if enter {
                choice = self.selected_id.clone();
            }
            ui.separator();
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("quick-session-results")
                .max_height(result_height)
                .auto_shrink([false, false]);
            if reset_results {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            chrome::scroll(ui, scroll, |ui| {
                ui.set_min_height(result_height);
                if results.is_empty() {
                    chrome::list_message(ui, locale.text("没有匹配的会话", "No matching sessions"));
                }
                ui.spacing_mut().item_spacing.y = chrome::TOOL_GAP;
                for (index, item) in results.iter().enumerate() {
                    let response = ui
                        .push_id(item.id, |ui| {
                            result_row(ui, item, index == self.selected, locale)
                        })
                        .inner;
                    if (up || down) && index == self.selected {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    if response.clicked() {
                        choice = Some(item.id.to_owned());
                    }
                }
            });
        });
        self.open &= open && choice.is_none();
        choice
    }

    pub fn begin(&mut self) {
        self.open = true;
        self.query.clear();
        self.filter = Filter::All;
        self.selected = 0;
        self.selected_id = None;
        self.focus = true;
        self.ime_active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hovering_filters_keeps_every_label_in_place() {
        for (language, zoom, size, labels) in [
            (
                i18n::Language::ZhCn,
                1.14,
                egui::vec2(1160.0, 760.0),
                ["全部", "需要处理", "未读", "运行中"],
            ),
            (
                i18n::Language::En,
                1.42,
                egui::vec2(470.0, 600.0),
                ["All", "Needs attention", "Unread", "Working"],
            ),
        ] {
            let ctx = egui::Context::default();
            crate::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(zoom);
            let _renderer = egui_term::TextRendererSession::new(&ctx);
            let mut search = Search::default();
            search.begin();
            let mut frame = |event: egui::Event| {
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        events: vec![event],
                        ..Default::default()
                    },
                    |_| {
                        assert!(search.show(&ctx, &[]).is_none());
                    },
                );
                let positions = labels.map(|label| {
                    output
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if text.galley.text() == label => {
                                Some(text.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .unwrap_or(egui::Rect::NOTHING)
                });
                let hovered = output.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == egui::Color32::from_gray(crate::chrome::BUTTON_HOVER) =>
                    {
                        positions
                            .iter()
                            .any(|label| rect.rect.contains(label.center()))
                    }
                    _ => false,
                });
                (positions, hovered)
            };
            for _ in 0..5 {
                frame(egui::Event::PointerGone);
            }
            let (baseline, _) = frame(egui::Event::PointerGone);
            assert!(
                baseline.iter().all(|rect| rect.is_finite()),
                "missing filters: {baseline:?}"
            );
            for target in [1, 2, 3] {
                let mut hovered = false;
                for _ in 0..4 {
                    let (positions, active) =
                        frame(egui::Event::PointerMoved(baseline[target].center()));
                    assert_eq!(
                        positions, baseline,
                        "hovering {:?} at {zoom}",
                        labels[target]
                    );
                    hovered |= active;
                }
                assert!(hovered, "hover did not paint for {:?}", labels[target]);
                assert_eq!(frame(egui::Event::PointerGone).0, baseline);
            }
        }
    }

    #[test]
    fn query_and_filter_changes_keep_the_search_field_in_place() {
        for (language, zoom, size) in [
            (i18n::Language::ZhCn, 1.0, egui::vec2(1160.0, 760.0)),
            (i18n::Language::En, 1.42, egui::vec2(900.0, 600.0)),
            (i18n::Language::ZhCn, 2.0, egui::vec2(720.0, 460.0)),
        ] {
            let ctx = egui::Context::default();
            crate::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(zoom);
            let _renderer = egui_term::TextRendererSession::new(&ctx);
            let ids: Vec<_> = (0..20).map(|i| format!("fixture-{i:02}")).collect();
            let entries: Vec<_> = ids
                .iter()
                .map(|id| Entry {
                    id,
                    name: id,
                    project: "sample-project",
                    group: "test group",
                    agent: Agent::Shell,
                    activity: Activity::Working,
                    live: true,
                    unread: false,
                    question: false,
                })
                .collect();
            let mut search = Search::default();
            search.begin();
            let frame = |search: &mut Search, entries: &[Entry<'_>]| {
                let _ = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |_| {
                        assert!(search.show(&ctx, entries).is_none());
                    },
                );
                ctx.read_response(egui::Id::new("quick-session-query"))
                    .expect("search field is present")
                    .rect
            };
            for _ in 0..5 {
                frame(&mut search, &entries);
            }
            let baseline = frame(&mut search, &entries);
            for (query, filter) in [
                ("fixture-00", Filter::All),
                ("no-match", Filter::All),
                ("", Filter::Unread),
                ("", Filter::Working),
                ("", Filter::All),
            ] {
                search.query = query.into();
                search.filter = filter;
                for _ in 0..4 {
                    let rect = frame(&mut search, &entries);
                    let tolerance = 1.0 / ctx.pixels_per_point() + 0.02;
                    assert!(
                        (rect.min - baseline.min).length() <= tolerance,
                        "search field moved at zoom {zoom}, query {query:?}: {baseline:?} -> {rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn clear_search_keeps_layout_and_returns_focus_only_on_click() {
        use egui::Event::{PointerButton, PointerGone, PointerMoved, Text};
        for (language, zoom, all) in [
            (i18n::Language::ZhCn, 1., "全部"),
            (i18n::Language::En, 1.33, "All"),
        ] {
            let ctx = egui::Context::default();
            crate::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(zoom);
            let _renderer = egui_term::TextRendererSession::new(&ctx);
            let mut search = Search::default();
            search.begin();
            let id = egui::Id::new("quick-session-query");
            let mut frame = |event| {
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(720., 640.),
                        )),
                        events: vec![event],
                        ..Default::default()
                    },
                    |_| assert!(search.show(&ctx, &[]).is_none()),
                );
                (output, search.query.clone())
            };
            // Reading the input response again on a clear click reprocesses
            // that click as a click outside the text editor and drops focus.
            let layout = |output: &egui::FullOutput| {
                let filter = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == all => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap();
                (ctx.read_response(id).unwrap().rect, filter)
            };
            let clear_rect = || ctx.read_response(id.with("clear")).map(|r| r.rect);
            for _ in 0..5 {
                frame(PointerGone);
            }
            let baseline = layout(&frame(PointerGone).0);
            assert!(clear_rect().is_none());
            frame(Text("project".into()));
            let clear = clear_rect().unwrap();
            let inside = clear.center();
            let outside = baseline.0.right_center() + egui::vec2(8., 0.);
            let button = |pos, pressed| PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [
                PointerMoved(inside),
                button(inside, true),
                PointerMoved(outside),
                button(outside, false),
                PointerGone,
                PointerMoved(inside),
                button(inside, true),
            ] {
                let (output, query) = frame(event);
                assert_eq!(layout(&output), baseline);
                assert_eq!(clear_rect(), Some(clear));
                assert_eq!(query, "project");
            }
            assert_eq!(frame(button(inside, false)).1, "");
            assert!(ctx.memory(|m| m.has_focus(id)));
            assert_eq!(layout(&frame(PointerGone).0), baseline);
            assert!(!ctx.interactive_rects_last_pass().contains(&clear));
            assert_eq!(frame(Text("文档".into())).1, "文档");
        }
    }

    #[test]
    fn searches_names_projects_groups_and_filters_explicit_status() {
        let e = Entry {
            id: "fixture",
            name: "文档检查",
            project: "sample-project",
            group: "开发组",
            agent: Agent::Shell,
            activity: Activity::Working,
            live: true,
            unread: false,
            question: true,
        };
        assert!(e.matches("文检 sample 开发", Filter::All));
        assert!(e.matches("文档", Filter::Attention));
        assert!(e.matches("", Filter::Unread));
        assert!(e.matches("", Filter::Working));
        assert!(!e.matches("missing", Filter::All));
        let e = Entry {
            question: false,
            live: false,
            ..e
        };
        assert!(!e.matches("", Filter::Attention));
        assert!(!e.matches("", Filter::Working));
    }
}
