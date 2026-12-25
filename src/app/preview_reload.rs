//! Local development only. The preview launcher stages a complete build in the
//! inactive slot. A desktop confirmation uses the normal save and shutdown path.
use super::{App, gateway::PreviewLogin};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::SyncSender,
};

pub(crate) struct Restart {
    exe: PathBuf,
    data: PathBuf,
    login: PreviewLogin,
}

impl Restart {
    pub(crate) fn launch(self) -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        let mut child = Command::new(self.exe)
            .current_dir(self.data.parent().unwrap())
            .args(["--preview-hot", "--preview-handoff", "--data-dir"])
            .arg(self.data)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        serde_json::to_writer(&mut pipe, &self.login)?;
        pipe.flush()
    }
}

pub(super) struct Preview {
    next: PathBuf,
    signal: PathBuf,
    pending: bool,
    login: Option<PreviewLogin>,
    sender: SyncSender<Restart>,
}

fn slots(data: &Path, exe: &Path) -> Option<(&'static str, PathBuf)> {
    let root = data.parent()?;
    if !root.ends_with("output/preview-current")
        || !data.ends_with("data")
        || !data.join(".ai-terminal-preview").is_file()
    {
        return None;
    }
    for (current, next) in [("bin-a", "bin-b"), ("bin-b", "bin-a")] {
        if exe == root.join(current).join("ai-terminal.exe") {
            return Some((current, root.join(next).join("ai-terminal.exe")));
        }
    }
    None
}

impl App {
    pub(crate) fn enable_preview_reload(
        &mut self,
        ctx: &egui::Context,
        handoff: bool,
        sender: SyncSender<Restart>,
    ) {
        let Ok(data) = self.directory.canonicalize() else {
            return;
        };
        let Ok(exe) = std::env::current_exe().and_then(fs::canonicalize) else {
            return;
        };
        let Some((slot, next)) = slots(&data, &exe) else {
            return;
        };
        let root = data.parent().unwrap();
        let pid = std::process::id();
        if fs::write(root.join("preview-host"), format!("{pid} {slot}")).is_err() {
            return;
        }
        self.preview_reload = Some(Preview {
            next,
            signal: root.join(format!("reload-{pid}")),
            pending: false,
            login: None,
            sender,
        });
        if handoff && let Ok(login) = serde_json::from_reader(io::stdin().lock().take(64 * 1024)) {
            self.gateway.resume_preview(ctx, login);
        }
    }

    // Check the signal only on an explicit focus request from the preview
    // launcher, never on an idle timer. The signal cannot name an executable.
    pub(super) fn offer_preview_reload(&mut self) {
        if self.closing.is_some() || self.confirm_file_exit || self.confirm_exit || self.load_failed
        {
            return;
        }
        if let Some(preview) = &mut self.preview_reload
            && preview.next.is_file()
            && preview
                .next
                .canonicalize()
                .is_ok_and(|path| path == preview.next)
            && fs::remove_file(&preview.signal).is_ok()
        {
            preview.pending = true;
            self.confirm_exit = true;
            self.sync_visibility();
        }
    }

    pub(super) fn reload_pending(&self) -> bool {
        self.preview_reload.as_ref().is_some_and(|p| p.pending)
    }

    pub(super) fn cancel_reload(&mut self) {
        if let Some(preview) = &mut self.preview_reload {
            preview.pending = false;
            preview.login = None;
        }
    }

    pub(super) fn snapshot_reload(&mut self) {
        if let Some(preview) = &mut self.preview_reload
            && preview.pending
        {
            preview.login = Some(self.gateway.preview_login());
        }
    }

    pub(super) fn complete_reload(&mut self) {
        if let Some(preview) = &mut self.preview_reload
            && preview.pending
            && let Some(login) = preview.login.take()
        {
            let _ = preview.sender.try_send(Restart {
                exe: preview.next.clone(),
                data: self.directory.clone(),
                login,
            });
        }
    }
}

#[test]
fn preview_reload_requires_a_marked_workspace_and_two_fixed_slots() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("output/preview-current");
    let data = root.join("data");
    fs::create_dir_all(&data).unwrap();
    let a = root.join("bin-a/ai-terminal.exe");
    let b = root.join("bin-b/ai-terminal.exe");
    assert!(slots(&data, &a).is_none());
    fs::write(data.join(".ai-terminal-preview"), []).unwrap();
    assert_eq!(slots(&data, &a), Some(("bin-a", b.clone())));
    assert_eq!(slots(&data, &b), Some(("bin-b", a)));
    assert!(slots(&data, &root.join("project/ai-terminal.exe")).is_none());
    assert!(slots(&tmp.path().join("data"), &b).is_none());
}

#[test]
fn update_confirmation_keeps_layout_and_requires_an_explicit_restart() {
    use ai_terminal::i18n::{self, Language};
    use egui::{Event, Rect};
    for (language, zoom) in [(Language::ZhCn, 2.5), (Language::En, 1.33)] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, dir.path().into(), false, false);
        app.startup_pending = false;
        i18n::apply(&ctx, language);
        ctx.set_zoom_factor(zoom);
        let next = dir.path().join("future.exe");
        fs::write(&next, []).unwrap();
        let signal = dir.path().join("signal");
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        app.preview_reload = Some(Preview {
            next: next.canonicalize().unwrap(),
            signal: signal.clone(),
            pending: false,
            login: None,
            sender,
        });
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1160., 760.),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run_ui(input, |_| app.dialogs(&ctx));
            let mut labels = [Rect::NOTHING; 2];
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    let i = match t.galley.job.text.as_str() {
                        "取消" | "Cancel" => 0,
                        "重启更新" | "Restart" => 1,
                        _ => continue,
                    };
                    labels[i] = Rect::from_min_size(t.pos, t.galley.size());
                }
            }
            labels
        };
        for choice in 0..2 {
            fs::write(&signal, []).unwrap();
            app.offer_preview_reload();
            assert!(app.confirm_exit && app.reload_pending());
            for _ in 0..4 {
                frame(&mut app, vec![]);
            }
            let labels = frame(&mut app, vec![]);
            assert!(labels.iter().all(Rect::is_positive));
            let pos = labels[choice].center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for event in [
                Event::PointerMoved(pos),
                Event::PointerGone,
                Event::PointerMoved(pos),
                button(true),
                button(false),
            ] {
                assert_eq!(frame(&mut app, vec![event]), labels);
            }
            assert_eq!(app.closing.is_some(), choice == 1);
            assert_eq!(app.reload_pending(), choice == 1);
            assert!(receiver.try_recv().is_err());
            frame(&mut app, vec![]);
        }
    }
}
