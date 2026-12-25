//! A single cancellable metadata lookup shared by the menu and /resume handoffs.
use super::{Binding, Guard, Result, Target, codex, mpsc};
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

type Results = Vec<Vec<codex::Candidate>>;

struct Lookup {
    guard: Guard,
    result: mpsc::Receiver<Result<Results>>,
}
impl Drop for Lookup {
    fn drop(&mut self) {
        self.guard.cancel();
    }
}

#[derive(Default)]
pub(super) struct Picker {
    bindings: Vec<Binding>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Loading(Lookup),
    Ready(Results),
    Failed,
}

impl Picker {
    pub fn loading(&self) -> bool {
        matches!(self.state, State::Loading(_))
    }
    pub fn failed(&self) -> bool {
        matches!(self.state, State::Failed)
    }
    pub fn update(&mut self, bindings: Vec<Binding>, ctx: &egui::Context) {
        if bindings != self.bindings {
            self.state = State::Idle;
            self.bindings = bindings;
            if !self.bindings.is_empty() {
                self.state = self.start(ctx);
            }
        }
        if let State::Loading(lookup) = &self.state {
            self.state = match lookup.result.try_recv() {
                Ok(Ok(items)) => State::Ready(items),
                Err(mpsc::TryRecvError::Empty) => return,
                _ => State::Failed,
            };
        }
    }

    fn start(&self, ctx: &egui::Context) -> State {
        let bindings = self.bindings.clone();
        let guard = Guard::default();
        let cancel = guard.clone();
        let ctx = ctx.clone();
        let (tx, result) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("im-codex-lookup".into())
            .spawn(move || {
                let options = codex::discover(&bindings, &cancel);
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

    pub fn items(&self, binding: &Binding) -> &[codex::Candidate] {
        if let State::Ready(results) = &self.state
            && let Some(i) = self.bindings.iter().position(|b| b == binding)
            && let Some(items) = results.get(i)
        {
            return items;
        }
        &[]
    }

    #[cfg(test)]
    pub fn fixture(bindings: Vec<Binding>, items: Results) -> Self {
        Self {
            bindings,
            state: State::Ready(items),
        }
    }
}

impl codex::Candidate {
    pub(super) fn target(&self, binding: &Binding) -> Option<Target> {
        // A resolved native ID survives renames. Older clients can only
        // suggest candidates and require an explicit click in the list.
        if binding.codex_thread.is_none()
            && self.name.is_some()
            && !codex::title_matches(binding.codex_name.as_deref(), self.name.as_deref())
        {
            return None;
        }
        let Target::Codex(mut t) = binding.target(&self.id)? else {
            return None;
        };
        if let Some(cwd) = &self.resumed_in {
            t.directory.clone_from(cwd);
        }
        if self.name.is_none() {
            t.unnamed_for.clone_from(&binding.codex_name);
        }
        Some(Target::Codex(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::gateway::tests::session;

    fn fixture(name: Option<&str>) -> codex::Candidate {
        codex::Candidate {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.map(str::to_owned),
            resumed_in: Some(r"C:\old\preview\project".into()),
        }
    }

    #[test]
    fn terminal_and_loaded_root_are_distinct_even_when_they_share_a_folder_name() {
        let mut s = session("codex");
        s.spec.directory = r"C:\new\preview\project".into();
        s.status.native_lifecycle = true;
        s.adopt_terminal_title(egui_term::ProgramApp::Codex, "Previous | project");
        let old = Binding::new(&s);
        let item = fixture(None);
        let Some(Target::Codex(target)) = item.target(&old) else {
            panic!()
        };
        assert_eq!(target.directory, item.resumed_in.unwrap());
        assert_eq!(target.unnamed_for.as_deref(), Some("Previous"));
        assert_eq!(project_label(&old.directory, &target.directory), "old");
        assert!(fixture(Some("unrelated")).target(&old).is_none());
        let title = format!("{}... | Next | project", &item.id[..29]);
        s.adopt_terminal_title(egui_term::ProgramApp::Codex, &title);
        let new = Binding::new(&s);
        assert!(new.target(&item.id).is_some());
        assert!(fixture(Some("Next")).target(&new).is_none());
        assert_eq!(s.codex_name.as_deref(), Some("Next"));
        assert_eq!(s.spec.directory, old.directory);
    }

    #[test]
    fn launch_id_does_not_override_a_native_switch() {
        let mut s = session("codex");
        let old = uuid::Uuid::new_v4().to_string();
        s.spec.agent_session_id = Some(old.clone());
        s.status.session_id = Some(old.clone());
        assert_eq!(Binding::new(&s).known_thread(), Some(old.clone()));
        s.status.native_lifecycle = true;
        let item = fixture(None);
        s.adopt_terminal_title(
            egui_term::ProgramApp::Codex,
            &format!("{}... | project", &item.id[..29]),
        );
        assert!(item.target(&Binding::new(&s)).is_some());
        assert!(Binding::new(&s).target(&old).is_none());
        assert_eq!(s.spec.agent_session_id, Some(old));
    }

    #[test]
    fn obsolete_metadata_is_cancelled_and_cannot_populate_other_sessions() {
        let b = Binding::new(&session("one"));
        let guard = Guard::default();
        let (tx, result) = mpsc::sync_channel(1);
        let mut picker = Picker {
            bindings: vec![b.clone()],
            state: State::Loading(Lookup {
                guard: guard.clone(),
                result,
            }),
        };
        picker.update(vec![], &egui::Context::default());
        assert!(guard.check().is_err());
        assert!(tx.send(Ok(vec![vec![fixture(None)]])).is_err());
        assert!(picker.items(&b).is_empty());
    }
}
