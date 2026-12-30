//! Manual terminals belong to a sidebar session but never become its Agent.
//! Only the tab strip knows their order. PTY events use immutable terminal IDs.
use super::{Agent, App, Session, SessionResources, TerminalBackend, TerminalView, tr};
use ai_terminal::{discovery::CliSearch, launch, project_ui::TerminalAction};
use std::{collections::HashMap, path::Path};

pub(super) struct ManualTerminal {
    pub id: u64,
    directory: std::path::PathBuf,
    // Close the job before dropping the ConPTY handles.
    job: crate::platform::ProcessJob,
    pub backend: TerminalBackend,
}

impl ManualTerminal {
    fn into_resources(self) -> SessionResources {
        self.backend.set_visible(false);
        SessionResources {
            job: Some(self.job),
            backend: Some(self.backend),
        }
    }
}

impl Session {
    pub(super) fn has_live_terminals(&self) -> bool {
        self.backend.is_some() || !self.terminals.is_empty()
    }

    pub(super) fn take_all_resources(&mut self) -> Vec<SessionResources> {
        let primary = self.take_resources();
        primary
            .into_iter()
            .chain(self.terminals.drain(..).map(ManualTerminal::into_resources))
            .collect()
    }
}

// Start an ordinary interactive shell, with no session bridge, Agent wrapper,
// remote input or title/cwd tracking. Never interpolate a working directory into a command.
fn settings(
    shell: Agent,
    directory: &Path,
    helper: &Path,
) -> Result<egui_term::BackendSettings, String> {
    let search = CliSearch::current();
    let binary = search.resolve(shell)?;
    let mut env = HashMap::from([
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "ai-terminal".into()),
    ]);
    let args = match shell {
        Agent::Shell => vec![
            "-NoLogo".into(), "-NoProfile".into(), "-NoExit".into(), "-Command".into(),
            "[Console]::InputEncoding=[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $OutputEncoding=[Console]::OutputEncoding; Clear-Host".into(),
        ],
        Agent::Cmd => vec!["/D".into()],
        Agent::Bash => {
            env.insert("CHERE_INVOKING".into(), "1".into());
            vec!["--login".into(), "-i".into()]
        }
        _ => return Err("Only interactive shells can be opened in a terminal tab.".into()),
    };
    ai_terminal::shell::configure_path(&search, shell, &binary, Vec::new(), &mut env)?;
    let (shell, args) = launch::pty_command(&binary, args, helper)?;
    Ok(egui_term::BackendSettings {
        shell,
        args,
        working_directory: Some(directory.into()),
        env,
    })
}

impl App {
    fn start_manual(
        &mut self,
        index: usize,
        shell: Agent,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        ai_terminal::native_console::validate_installation()?;
        let session = &mut self.sessions[index];
        let directory = session.spec.directory.clone();
        if !directory.is_dir() {
            return Err(tr(
                ctx,
                "会话目录不存在。",
                "The session directory no longer exists.",
            )
            .into());
        }
        let id = uuid::Uuid::new_v4().as_u128() as u64;
        let config = settings(
            shell,
            &directory,
            self.helper.as_ref().map_err(Clone::clone)?,
        )?;
        let backend = TerminalBackend::new(id, ctx.clone(), self.pty_sender.clone(), config)
            .map_err(|e| e.to_string())?;
        let job =
            crate::platform::ProcessJob::attach(backend.pty_id()).map_err(|e| e.to_string())?;
        session.terminals.push(ManualTerminal {
            id,
            job,
            backend,
            directory: directory.clone(),
        });
        self.project_view.open_terminal(
            ctx,
            &mut self.project_files,
            self.git.as_mut(),
            id,
            shell,
            directory,
        );
        self.terminal_focus_pending = true;
        self.sync_visibility();
        ctx.request_repaint();
        Ok(())
    }

    pub(super) fn terminal_action(
        &mut self,
        index: usize,
        action: TerminalAction,
        ctx: &egui::Context,
    ) {
        match action {
            TerminalAction::New(shell) => {
                self.sessions[index].terminal_error = self.start_manual(index, shell, ctx).err();
            }
            TerminalAction::Close(id) => self.close_terminal = Some(id),
        }
    }

    pub(super) fn remove_manual(&mut self, id: u64, ctx: &egui::Context) {
        let Some((session, index)) = self.sessions.iter_mut().find_map(|session| {
            let index = session.terminals.iter().position(|t| t.id == id)?;
            Some((session, index))
        }) else {
            return;
        };
        if self.close_terminal == Some(id) {
            self.close_terminal = None;
        }
        let terminal = session.terminals.remove(index);
        if self.active.as_ref() == Some(&session.spec.id) {
            let selected = self.project_view.active_terminal() == Some(id);
            self.project_view
                .remove_terminal(id, &mut self.project_files, self.git.as_mut());
            self.terminal_focus_pending |= selected && !self.project_view.document_active();
        } else if let Some(saved) = &mut session.document_tabs {
            saved.remove_terminal(id);
        }
        let wake = ctx.clone();
        if let Ok(task) = crate::shutdown::ShutdownTask::start(
            vec![terminal.into_resources()],
            std::sync::Arc::new(move || wake.request_repaint_of(egui::ViewportId::ROOT)),
        ) {
            self.control_closers.push(task);
        }
        self.sync_visibility();
        ctx.request_repaint();
    }

    pub(super) fn confirm_manual_close(&mut self, ctx: &egui::Context) {
        let Some(id) = self.close_terminal else {
            return;
        };
        // The user can close an inactive tab. Name the actual target and
        // dismiss the dialog if it has exited or its owner is no longer active.
        let Some(name) = self.project_view.terminal_label(id) else {
            self.close_terminal = None;
            return;
        };
        let title = tr(ctx, "关闭「{name}」？", "Close {name}?").replace("{name}", &name);
        if let Some(confirmed) = ai_terminal::dialogs::confirm(
            ctx,
            "close-terminal-tab",
            &title,
            tr(
                ctx,
                "仅结束此终端中的命令，其他标签继续运行。",
                "Commands in this terminal will stop. Other tabs will keep running.",
            ),
            ai_terminal::dialogs::ActionLabel::Danger(tr(ctx, "关闭终端", "Close terminal")),
        ) {
            self.close_terminal = None;
            if confirmed {
                self.remove_manual(id, ctx);
            }
            self.terminal_focus_pending = true;
            ctx.request_repaint();
        }
    }

    pub(super) fn manual_view(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        id: u64,
        focus: bool,
        divider: f32,
    ) {
        let Some(terminal) = self.sessions[index]
            .terminals
            .iter_mut()
            .find(|t| t.id == id)
        else {
            return;
        };
        let mut size = ui.available_size();
        size.x = (size.x - divider).max(0.);
        let mut link = None;
        let view = TerminalView::new(ui, &mut terminal.backend)
            .capture_path_link(&mut link)
            .set_theme(self.theme.clone())
            .set_font(self.font.clone())
            .set_snapshot_only(self.confirm_exit || self.confirm_file_exit)
            .set_focus(focus)
            .request_focus(focus && std::mem::take(&mut self.terminal_focus_pending))
            .set_size(size);
        self.terminal_rect = Some(ui.add(view).rect);
        if let Some(path) = link {
            let directory = terminal.directory.clone();
            self.open_terminal_link(index, &directory, &path, ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ProcessWatch;
    use egui_term::BackendCommand;
    use std::time::{Duration, Instant};

    fn wait(mut condition: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(12);
        while !condition() {
            assert!(Instant::now() < until, "terminal tab timed out");
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    #[test]
    fn manual_tabs_keep_real_shells_separate_across_sessions_and_exit() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("tab workspace");
        std::fs::create_dir_all(directory.join("sub")).unwrap();
        std::fs::write(directory.join("location.txt"), "MANUAL_DIRECTORY_OK").unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, root.path().to_owned(), false, false);
        app.helper = Ok(std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("ai-terminal-hook.exe"));
        app.last_directory = Some(directory.clone());
        app.new_shell(Agent::Cmd, &ctx);
        let owner = app.active.clone().unwrap();
        let primary = app.sessions[0].backend.as_ref().unwrap().pty_id();
        let frame = |app: &mut App, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(950., 550.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.terminal(ui),
            )
        };
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        let pinned = egui::Id::new("project-session-tab");
        let add_id = egui::Id::new(("new-terminal-tab", owner.as_str()));
        frame(&mut app, vec![]);
        let solo = app.terminal_rect.unwrap();
        assert!(ctx.read_response(pinned).is_none());
        let add = ctx.read_response(add_id).unwrap().rect;
        click(&mut app, add.center());
        let menu = frame(&mut app, vec![]);
        let choice = |shell: Agent| {
            menu.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t)
                        if t.galley.text() == shell.label() && t.pos.y >= add.bottom() =>
                    {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .expect("header shell menu")
        };
        choice(Agent::Shell);
        choice(Agent::Bash);
        click(&mut app, choice(Agent::Cmd));
        frame(&mut app, vec![]);
        let tab = app.project_view.active_terminal().unwrap();
        assert_eq!(app.sessions.len(), 1);
        assert!(ctx.read_response(pinned).is_some());
        assert_eq!(ctx.read_response(add_id).unwrap().rect, add);
        assert!(app.terminal_rect.unwrap().top() > solo.top() + 20.);
        let manual_pid = app.sessions[0].terminals[0].backend.pty_id();
        assert_ne!(manual_pid, primary);
        frame(
            &mut app,
            vec![egui::Event::Text("type location.txt".into())],
        );
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        wait(|| {
            app.sessions[0].terminals[0]
                .backend
                .plain_text()
                .contains("MANUAL_DIRECTORY_OK")
        });
        assert!(
            !app.sessions[0]
                .backend
                .as_mut()
                .unwrap()
                .plain_text()
                .contains("location.txt")
        );
        app.sessions[0].terminals[0]
            .backend
            .process_command(BackendCommand::Write(b"cd sub\r".to_vec()));
        app.start_manual(0, Agent::Shell, &ctx).unwrap();
        let ps_tab = app.project_view.active_terminal().unwrap();
        let ps_pid = app.sessions[0].terminals[1].backend.pty_id();
        let ps = ProcessWatch::open(ps_pid).unwrap();
        wait(|| {
            app.sessions[0].terminals[1]
                .backend
                .plain_text()
                .contains("PS ")
        });
        app.sessions[0].terminals[1]
            .backend
            .process_command(BackendCommand::Write(
                b"Get-Content location.txt\r".to_vec(),
            ));
        app.new_shell(Agent::Cmd, &ctx);
        assert_eq!(app.sessions.len(), 2);
        assert!(app.project_view.active_terminal().is_none());
        app.start_manual(1, Agent::Cmd, &ctx).unwrap();
        let other = app.project_view.active_terminal().unwrap();
        wait(|| {
            app.sessions[0].terminals[1]
                .backend
                .plain_text()
                .contains("MANUAL_DIRECTORY_OK")
        });
        assert_eq!(app.sessions[0].spec.directory, directory);
        app.activate(owner.clone(), &ctx);
        assert_eq!(app.project_view.active_terminal(), Some(ps_tab));
        assert_eq!(app.sessions[0].terminals[1].backend.pty_id(), ps_pid);
        app.remove_manual(ps_tab, &ctx);
        wait(|| ps.exited());
        assert_eq!(app.project_view.active_terminal(), Some(tab));
        assert_eq!(app.sessions[0].terminals[0].backend.pty_id(), manual_pid);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), primary);
        app.activate(app.sessions[1].spec.id.clone(), &ctx);
        assert_eq!(app.project_view.active_terminal(), Some(other));
        app.sessions[0].terminals[0]
            .backend
            .process_command(BackendCommand::Write(b"exit\r".to_vec()));
        wait(|| {
            app.receive_events(&ctx);
            app.sessions[0].terminals.is_empty()
        });
        assert_eq!(app.project_view.active_terminal(), Some(other));
        app.activate(owner, &ctx);
        frame(&mut app, vec![]);
        assert!(!app.project_view.has_documents());
        assert_eq!(app.terminal_rect.unwrap(), solo);
        // read_response also consults the previous pass for missing widgets.
        frame(&mut app, vec![]);
        assert!(ctx.read_response(pinned).is_none());
        assert_eq!(ctx.read_response(add_id).unwrap().rect, add);
        assert!(app.project_view.active_terminal().is_none());
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), primary);
        let child = ProcessWatch::open(app.sessions[1].terminals[0].backend.pty_id()).unwrap();
        // Stopping just the main shells must leave manual tabs running. Even
        // a background terminal on its own is enough to require confirmation.
        for session in &mut app.sessions {
            drop(session.take_resources());
        }
        app.can_draw = true;
        let mut raw = egui::RawInput::default();
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        assert!(app.confirm_exit && app.closing.is_none());
        assert!(!child.exited());
        app.sessions.remove(1);
        wait(|| child.exited());
    }

    #[test]
    fn manual_git_bash_uses_workspace_and_isolated_login_profile() {
        if launch::executable(Agent::Bash).is_none() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let ws = root.path().join("work dir");
        std::fs::create_dir(&ws).unwrap();
        std::fs::write(ws.join("probe.txt"), "TAB_WORKSPACE_OK\n").unwrap();
        std::fs::write(root.path().join(".bash_profile"), "echo TAB_PROFILE_OK\n").unwrap();
        let mut config = settings(Agent::Bash, &ws, Path::new("unused")).unwrap();
        config
            .env
            .insert("HOME".into(), root.path().to_string_lossy().into_owned());
        let (sender, _rx) = std::sync::mpsc::channel();
        let mut backend =
            TerminalBackend::new(7, egui::Context::default(), sender, config).unwrap();
        let _job = crate::platform::ProcessJob::attach(backend.pty_id()).unwrap();
        wait(|| backend.plain_text().contains("TAB_PROFILE_OK"));
        backend.process_command(BackendCommand::Write(b"cat probe.txt\r".to_vec()));
        wait(|| backend.plain_text().contains("TAB_WORKSPACE_OK"));
    }
}
