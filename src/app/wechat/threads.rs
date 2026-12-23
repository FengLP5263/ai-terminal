//! One on-demand, cancellable Codex lookup for the selected running terminal.
use super::{Binding, Guard, Result, Target, chrome, codex, mpsc, tr};
use std::path::Path;

// /resume may switch between projects with identical directory names.
// Prefer the first different folder, with the full path available on hover.
pub(super) fn project_label<'a>(launch: &Path, cwd: &'a Path) -> std::borrow::Cow<'a, str> {
    launch
        .ancestors()
        .find_map(|base| cwd.strip_prefix(base).ok())
        .and_then(|tail| tail.iter().next())
        .or_else(|| cwd.file_name())
        .unwrap_or(cwd.as_os_str())
        .to_string_lossy()
}

struct Lookup {
    guard: Guard,
    result: mpsc::Receiver<Result<Vec<codex::Candidate>>>,
}

impl Drop for Lookup {
    fn drop(&mut self) {
        self.guard.cancel();
    }
}

#[derive(Default)]
pub(super) struct Picker {
    pin: Option<String>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Loading(Lookup),
    Ready {
        items: Vec<codex::Candidate>,
        selected: Option<usize>,
    },
    Failed,
}
impl Picker {
    pub fn pinned(id: String) -> Self {
        Self {
            pin: Some(id),
            state: State::Idle,
        }
    }

    pub fn loading(&self) -> bool {
        matches!(self.state, State::Loading(_))
    }

    fn selected(&self) -> Option<&codex::Candidate> {
        match &self.state {
            State::Ready {
                items,
                selected: Some(i),
            } => items.get(*i),
            _ => None,
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.selected()
            .map(|item| item.id.as_str())
            .or(self.pin.as_deref())
    }

    pub fn target(&self, binding: &Binding) -> Option<Target> {
        let item = self.selected()?;
        let mut target = binding.target(&item.id)?;
        if let (Target::Codex(t), Some(cwd)) = (&mut target, &item.resumed_in) {
            t.directory.clone_from(cwd);
        }
        Some(target)
    }

    fn start(&self, directory: &Path, name: Option<&str>, ctx: &egui::Context) -> State {
        let pin = self.pin.clone();
        let title = name.map(str::to_owned);
        let directory = directory.to_owned();
        let guard = Guard::default();
        let cancel = guard.clone();
        let ctx = ctx.clone();
        let (tx, result) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("im-codex-lookup".into())
            .spawn(move || {
                let options =
                    codex::discover(&directory, pin.as_deref(), title.as_deref(), &cancel);
                if cancel.check().is_ok() && tx.send(options).is_ok() {
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            })
            .is_err()
        {
            return State::Failed;
        }
        State::Loading(Lookup { guard, result })
    }

    pub fn poll(&mut self, unique_terminal: bool, name: Option<&str>) {
        if let State::Loading(lookup) = &self.state {
            self.state = match lookup.result.try_recv() {
                Ok(Ok(mut items)) => {
                    // Reject conflicting titles. Filtering must never resolve ambiguity automatically.
                    let unique = items.len() == 1
                        && (self.pin.is_some()
                            || (unique_terminal && items[0].resumed_in.is_none()));
                    items.retain(|item| codex::title_matches(name, item.name.as_deref()));
                    State::Ready {
                        selected: (unique && !items.is_empty()).then_some(0),
                        items,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                _ => State::Failed,
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, directory: &Path, name: Option<&str>, width: f32) {
        let ctx = ui.ctx().clone();
        if matches!(self.state, State::Idle) {
            self.state = self.start(directory, name, &ctx);
        }
        let refresh = tr(&ctx, "重新识别 Codex 对话", "Refresh Codex conversations");
        let details = |item: &codex::Candidate| {
            let title = item
                .name
                .as_deref()
                .unwrap_or(tr(&ctx, "未命名对话", "Untitled"));
            let suffix = &item.id[item.id.len() - 6..];
            if let Some(cwd) = &item.resumed_in {
                let distinct = project_label(directory, cwd);
                format!("{title}  ·  {distinct}  ·  …{suffix}")
            } else {
                format!("{title}  ·  …{suffix}")
            }
        };
        let tooltip = |item: &codex::Candidate| {
            let cwd = item.resumed_in.as_deref().unwrap_or(directory);
            format!("{}\n{}", cwd.display(), item.id)
        };
        ui.horizontal(|ui| {
            let row_width = width - chrome::CONTROL - ui.spacing().item_spacing.x;
            ui.allocate_ui_with_layout(
                egui::vec2(row_width, chrome::CONTROL),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(row_width);
                    let hint = match &mut self.state {
                        State::Ready { items, selected }
                            if items.len() > 1 || (!items.is_empty() && selected.is_none()) =>
                        {
                            let choose = tr(&ctx, "选择 Codex 对话", "Choose a Codex conversation");
                            let label = match *selected {
                                Some(i) => details(&items[i]),
                                None if items.len() == 1 && items[0].resumed_in.is_some() => {
                                    format!(
                                        "{}  {}",
                                        tr(&ctx, "选择", "Choose"),
                                        details(&items[0])
                                    )
                                }
                                None => choose.to_owned(),
                            };
                            let combo = egui::ComboBox::from_id_salt("im-threads")
                                .width(row_width)
                                .truncate()
                                .selected_text(label)
                                .show_ui(ui, |ui| {
                                    for (index, item) in items.iter().enumerate() {
                                        let response = ui.add(chrome::tab_button(
                                            *selected == Some(index),
                                            egui::Button::new(details(item)).truncate(),
                                        ));
                                        if response.on_hover_text(tooltip(item)).clicked() {
                                            *selected = Some(index);
                                        }
                                    }
                                });
                            if let Some(i) = selected.or((items.len() == 1).then_some(0)) {
                                combo.response.on_hover_text(tooltip(&items[i]));
                            }
                            return;
                        }
                        State::Ready { items, .. } if !items.is_empty() => {
                            let item = &items[0];
                            let name = if item.resumed_in.is_some() || self.pin.is_some() {
                                details(item)
                            } else {
                                item.name
                                    .as_deref()
                                    .unwrap_or(tr(&ctx, "已识别当前对话", "Conversation detected"))
                                    .to_owned()
                            };
                            ui.label(
                                egui::RichText::new("\u{eab2}")
                                    .font(egui::FontId::new(
                                        15.,
                                        egui::FontFamily::Name("codicons".into()),
                                    ))
                                    .color(chrome::COMPLETED),
                            );
                            ui.add(egui::Label::new(name).truncate())
                                .on_hover_text(tooltip(item));
                            return;
                        }
                        State::Ready { .. } => tr(
                            &ctx,
                            "未找到匹配的共享对话",
                            "No matching shared conversation",
                        ),
                        State::Failed => tr(
                            &ctx,
                            "未能读取 Codex 共享对话",
                            "Could not load Codex conversations",
                        ),
                        _ => tr(&ctx, "正在识别 Codex 对话…", "Finding Codex conversations…"),
                    };
                    ui.add(egui::Label::new(egui::RichText::new(hint).weak()).truncate())
                        .on_hover_text(tr(
                            &ctx,
                            "请确认 Codex 已打开目标对话，再刷新。",
                            "Open the conversation in a shared Codex session and refresh.",
                        ));
                },
            );
            {
                let icon = egui::RichText::new("\u{eb37}").font(egui::FontId::new(
                    15.,
                    egui::FontFamily::Name("codicons".into()),
                ));
                let loading = self.loading();
                ui.spacing_mut().button_padding.x = 0.;
                let button = egui::Button::new(icon)
                    .frame(false)
                    .min_size(egui::Vec2::splat(chrome::CONTROL));
                if ui
                    .add_enabled(!loading, chrome::tab_button(false, button))
                    .on_hover_text(refresh)
                    .clicked()
                {
                    self.state = self.start(directory, name, &ctx);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};

    fn options(n: usize) -> Vec<codex::Candidate> {
        (0..n)
            .map(|i| codex::Candidate {
                id: uuid::Uuid::new_v4().to_string(),
                name: Some(format!("Conversation {i}")),
                resumed_in: None,
            })
            .collect()
    }

    fn lookup() -> (
        Picker,
        mpsc::SyncSender<Result<Vec<codex::Candidate>>>,
        Guard,
    ) {
        let guard = Guard::default();
        let (tx, result) = mpsc::sync_channel(1);
        (
            Picker {
                pin: None,
                state: State::Loading(Lookup {
                    guard: guard.clone(),
                    result,
                }),
            },
            tx,
            guard,
        )
    }

    #[test]
    fn native_name_vetoes_unrelated_choices_but_cannot_resolve_ambiguous_threads() {
        for (count, name, expected) in [(1, "Other", 0), (2, "Conversation 0", 1)] {
            let (mut picker, tx, _) = lookup();
            tx.send(Ok(options(count))).unwrap();
            picker.poll(true, Some(name));
            assert!(picker.id().is_none());
            assert!(matches!(picker.state, State::Ready { items, .. } if items.len() == expected));
        }
    }

    #[test]
    fn cross_directory_resume_preserves_pty_identity_and_waits_for_selection() {
        let mut s = super::super::tests::session("codex");
        s.spec.directory = r"C:\new\preview\project".into();
        s.status.native_lifecycle = true;
        s.adopt_terminal_title(egui_term::ProgramApp::Codex, "回应问候 | project");
        let b = Binding::new(&s);
        assert_eq!(b.codex_name.as_deref(), Some("回应问候"));
        let cwd = std::path::PathBuf::from(r"C:\old\preview\project");
        let id = uuid::Uuid::new_v4().to_string();
        for pinned in [false, true] {
            let (mut picker, tx, _) = lookup();
            picker.pin = pinned.then(|| id.clone());
            assert!(picker.target(&b).is_none());
            tx.send(Ok(vec![codex::Candidate {
                id: id.clone(),
                name: b.codex_name.clone(),
                resumed_in: Some(cwd.clone()),
            }]))
            .unwrap();
            picker.poll(true, b.codex_name.as_deref());
            assert_eq!(picker.target(&b).is_some(), pinned);
            if !pinned {
                let State::Ready { selected, .. } = &mut picker.state else {
                    panic!()
                };
                *selected = Some(0);
            }
            let Some(Target::Codex(target)) = picker.target(&b) else {
                panic!()
            };
            assert_eq!(target.thread, id);
            assert_eq!(target.directory, cwd);
            assert_eq!(b.directory, s.spec.directory);
        }
    }

    #[test]
    fn selection_requires_a_unique_terminal_and_thread_and_discards_late_results() {
        for (count, unique) in [(0, true), (1, true), (1, false), (2, true)] {
            let (mut picker, tx, _) = lookup();
            tx.send(Ok(options(count))).unwrap();
            picker.poll(unique, None);
            assert_eq!(picker.id().is_some(), count == 1 && unique);
        }
        let (mut picker, tx, guard) = lookup();
        picker.poll(true, None);
        assert!(picker.id().is_none());
        drop(picker);
        assert!(guard.check().is_err());
        assert!(tx.send(Ok(options(1))).is_err());
    }

    #[test]
    fn picker_keeps_refresh_and_next_action_fixed_and_chooses_only_on_release() {
        for language in [Language::En, Language::ZhCn] {
            let ctx = egui::Context::default();
            ai_terminal::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(1.33);
            let mut tick = 0;
            for width in [360., 200.] {
                let mut frame = |picker: &mut Picker, events| {
                    tick += 1;
                    let mut rect = Rect::NOTHING;
                    let out = ctx.run_ui(
                        egui::RawInput {
                            time: Some(tick as f64 * 0.1),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(width);
                            ai_terminal::dialogs::body(ui);
                            picker.show(ui, Path::new("."), None, width);
                            rect = ui.allocate_space(egui::vec2(width, chrome::CONTROL)).1;
                        },
                    );
                    let text = |needle: &str| {
                        out.shapes.iter().find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text.contains(needle) => {
                                Some(Rect::from_min_size(t.pos, t.galley.size()))
                            }
                            _ => None,
                        })
                    };
                    ((rect, text("\u{eb37}").unwrap()), text("Conversation 1"))
                };
                let mut picker = Picker {
                    pin: None,
                    state: State::Failed,
                };
                frame(&mut picker, vec![]);
                let (layout, _) = frame(&mut picker, vec![]);
                let pos = layout.1.center();
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for event in [
                    Event::PointerMoved(pos),
                    button(pos, true),
                    Event::PointerGone,
                    button(egui::pos2(width + 10., 55.), false),
                ] {
                    assert_eq!(frame(&mut picker, vec![event]).0, layout);
                }
                let (mut loading, _tx, _) = lookup();
                assert_eq!(frame(&mut loading, vec![]).0, layout);
                picker.state = State::Ready {
                    items: options(1),
                    selected: Some(0),
                };
                assert_eq!(frame(&mut picker, vec![]).0, layout);
                let mut items = options(2);
                items[1].resumed_in = Some(r"C:\other\preview\project".into());
                let id = items[1].id.clone();
                picker.state = State::Ready {
                    items,
                    selected: None,
                };
                assert_eq!(frame(&mut picker, vec![]).0, layout);
                let pos = egui::pos2(55., pos.y);
                for e in [
                    Event::PointerMoved(pos),
                    button(pos, true),
                    button(pos, false),
                ] {
                    assert_eq!(frame(&mut picker, vec![e]).0, layout);
                }
                frame(&mut picker, vec![]);
                let pos = frame(&mut picker, vec![])
                    .1
                    .expect("second conversation")
                    .center();
                frame(&mut picker, vec![Event::PointerMoved(pos)]);
                frame(&mut picker, vec![button(pos, true)]);
                assert!(picker.id().is_none());
                assert_eq!(frame(&mut picker, vec![button(pos, false)]).0, layout);
                assert_eq!(picker.id(), Some(id.as_str()));
            }
        }
    }
}
