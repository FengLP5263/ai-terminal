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
            ctx,
            egui::Id::new("quick-session-search"),
            locale.text("快速切换会话", "Switch session"),
            &mut open,
            width,
        )
        .show(ctx, |ui| {
            dialogs::body(ui);
            ui.set_width(width);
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
            let input = ui_text::edit_sized(
                ui,
                &mut self.query,
                egui::Id::new("quick-session-query"),
                width,
            )
            .response;
            if std::mem::take(&mut self.focus) {
                input.request_focus();
            }
            ui.label(
                egui::RichText::new(locale.text(
                    "搜索名称、项目、分组或 Agent",
                    "Search name, project, group or Agent",
                ))
                .small()
                .color(chrome::SECONDARY),
            );
            let prior_filter = self.filter;
            ui.horizontal_wrapped(|ui| {
                // Keep the frame in the layout in every state, including idle.
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                widgets.inactive.bg_stroke.color = egui::Color32::TRANSPARENT;
                for visuals in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                ] {
                    visuals.expansion = 0.0;
                }
                for (filter, label) in [
                    (Filter::All, locale.text("全部", "All")),
                    (
                        Filter::Attention,
                        locale.text("需要处理", "Needs attention"),
                    ),
                    (Filter::Unread, locale.text("未读", "Unread")),
                    (Filter::Working, locale.text("运行中", "Working")),
                ] {
                    let button = egui::Button::selectable(self.filter == filter, label)
                        .frame_when_inactive(true);
                    if ui.add(button).clicked() {
                        self.filter = filter;
                    }
                }
            });
            let query = self.query.to_lowercase();
            let results = entries
                .iter()
                .filter(|entry| entry.matches(&query, self.filter))
                .collect::<Vec<_>>();
            let reset_results = input.changed() || prior_filter != self.filter;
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
            scroll.show(ui, |ui| {
                ui.set_min_height(result_height);
                if results.is_empty() {
                    ui.label(locale.text("没有匹配的会话", "No matching sessions"));
                }
                for (index, item) in results.iter().enumerate() {
                    let state = i18n::activity(locale, item.activity);
                    let response = ui
                        .push_id(item.id, |ui| {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 45.0),
                                egui::Sense::click(),
                            );
                            if index == self.selected || response.hovered() {
                                ui.painter().rect_filled(rect, 5, chrome::SELECTED);
                            }
                            let mut row = ui.new_child(
                                egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(8.0, 3.0))),
                            );
                            row.set_clip_rect(rect.intersect(ui.clip_rect()));
                            ui_text::label_with_width(
                                &mut row,
                                item.name,
                                14.0,
                                chrome::TEXT,
                                rect.width() - 16.0,
                            );
                            let details = format!(
                                "{} · {} · {}{}",
                                item.project,
                                item.agent.label(),
                                state,
                                if item.group.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", item.group)
                                }
                            );
                            ui_text::label_with_width(
                                &mut row,
                                &details,
                                12.0,
                                chrome::SECONDARY,
                                rect.width() - 16.0,
                            );
                            response.on_hover_text(format!("{}\n{}", item.name, details))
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
            ui.label(
                egui::RichText::new(locale.text(
                    "↑ ↓ 选择 · Enter 切换 · Esc 取消",
                    "↑ ↓ Select · Enter Switch · Esc Cancel",
                ))
                .small()
                .color(chrome::SECONDARY),
            );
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
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_gray(48) => {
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
