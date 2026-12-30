//! Resolve only visible paths within the active project. Terminal output never
//! supplies commands, arguments or a hidden launch target.
use super::{App, tr};
use ai_terminal::{
    dialogs,
    project_files::{self, FileError},
    project_ui,
};
use std::{
    path::{Component, Path, PathBuf},
    sync::mpsc,
};

pub(super) struct ScriptPrompt {
    session: String,
    root: PathBuf,
    path: PathBuf,
    launching: Option<mpsc::Receiver<Result<(), FileError>>>,
}

fn project_path(root: &Path, directory: &Path, target: &str) -> Option<PathBuf> {
    let full = directory.join(target);
    let mut relative = PathBuf::new();
    for part in full.strip_prefix(root).ok()?.components() {
        match part {
            Component::Normal(name) => {
                let text = name.to_str()?;
                if text.contains([':', '"', '<', '>', '|', '?', '*'])
                    || text.ends_with([' ', '.'])
                    || text.chars().any(|c| {
                        c.is_control()
                            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                    })
                {
                    return None;
                }
                relative.push(name);
            }
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return None,
        }
    }
    relative.file_name()?;
    Some(relative)
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

#[cfg(windows)]
fn launch_script(root: &Path, relative: &Path) -> Result<(), FileError> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let script = project_files::resolve(root, relative)?;
    if !is_script(relative) || !script.is_file() {
        return Err(FileError::Unsupported);
    }
    let windows = std::env::var_os("SystemRoot").ok_or(FileError::Unsupported)?;
    let folder = root
        .join(relative)
        .parent()
        .ok_or(FileError::OutsideProject)?
        .to_owned();
    // Keep the command line constant. Expand the basename once inside quotes,
    // with autorun and delayed expansion disabled. Never write into the PTY.
    Command::new(PathBuf::from(windows).join("System32").join("cmd.exe"))
        .current_dir(folder)
        .env(
            "AI_TERMINAL_SCRIPT",
            relative.file_name().ok_or(FileError::Unsupported)?,
        )
        .args(["/d", "/v:off", "/s", "/c"])
        .raw_arg(r#""".\%AI_TERMINAL_SCRIPT%"""#)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn launch_script(_: &Path, _: &Path) -> Result<(), FileError> {
    Err(FileError::Unsupported)
}

impl App {
    pub(super) fn open_web_tab(&mut self, index: usize, url: Option<String>, ctx: &egui::Context) {
        use ai_terminal::control::actions::WebAction;
        if self
            .project_view
            .web_action(
                ctx,
                &mut self.project_files,
                self.git.as_mut(),
                &WebAction::Open { url },
            )
            .is_err()
        {
            self.sessions[index].terminal_error =
                Some(tr(ctx, "网页地址无效", "Invalid web address").to_owned());
        } else {
            self.terminal_focus_pending = false;
            self.sync_visibility();
        }
        ctx.request_repaint();
    }

    pub(super) fn open_terminal_link(
        &mut self,
        index: usize,
        directory: &Path,
        target: &str,
        ctx: &egui::Context,
    ) {
        if target.starts_with("https://") || target.starts_with("http://") {
            self.open_web_tab(index, Some(target.to_owned()), ctx);
            return;
        }
        let Some(root) = self.project_files.root.as_deref() else {
            return;
        };
        let Some(path) = project_path(root, directory, target) else {
            self.sessions[index].terminal_error = Some(project_ui::error_message(
                &FileError::OutsideProject,
                ai_terminal::i18n::locale(ctx),
            ));
            return;
        };
        if is_script(&path) {
            self.script_prompt = Some(ScriptPrompt {
                session: self.sessions[index].spec.id.clone(),
                root: root.to_owned(),
                path,
                launching: None,
            });
        } else {
            self.open_project_file(&path, ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn show_script_prompt(&mut self, ctx: &egui::Context) {
        #[derive(Clone, Copy)]
        enum Action {
            Cancel,
            View,
            Run,
        }
        let Some(prompt) = &mut self.script_prompt else {
            return;
        };
        if self.active.as_ref() != Some(&prompt.session)
            || self.project_files.root.as_ref() != Some(&prompt.root)
        {
            self.script_prompt = None;
            return;
        }
        let mut open = true;
        let mut choice = None;
        let mut failure = None;
        if let Some(receiver) = &prompt.launching {
            match receiver.try_recv() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => failure = Some(error),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => failure = Some(FileError::Unsupported),
            }
        } else {
            dialogs::window(
                egui::Id::new("terminal-script"),
                tr(ctx, "运行本地脚本？", "Run local script?"),
                &mut open,
                dialogs::content_width(ctx),
            )
            .modal()
            .show(ctx, |ui| {
                dialogs::body(ui);
                ui.label(tr(
                    ctx,
                    "脚本会在电脑上执行命令。请确认你信任这个文件。",
                    "This script can run commands on your computer. Only run files you trust.",
                ));
                ui.add_space(dialogs::GAP);
                ui.add(egui::Label::new(prompt.root.join(&prompt.path).to_string_lossy()).wrap());
                ui.add_space(dialogs::GAP);
                choice = dialogs::actions(
                    ui,
                    [
                        (
                            dialogs::ActionLabel::Normal(tr(ctx, "取消", "Cancel")),
                            Action::Cancel,
                        ),
                        (
                            dialogs::ActionLabel::Normal(tr(ctx, "查看源码", "View source")),
                            Action::View,
                        ),
                        (
                            dialogs::ActionLabel::Danger(tr(ctx, "运行脚本", "Run script")),
                            Action::Run,
                        ),
                    ],
                );
            });
            if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                choice = Some(Action::Cancel);
            }
            match choice {
                None => return,
                Some(Action::Run) => {
                    let root = prompt.root.clone();
                    let path = prompt.path.clone();
                    let repaint = ctx.clone();
                    let (sender, receiver) = mpsc::sync_channel(1);
                    match std::thread::Builder::new()
                        .name("terminal-script".into())
                        .spawn(move || {
                            let _ = sender.send(launch_script(&root, &path));
                            repaint.request_repaint();
                        }) {
                        Ok(_) => {
                            prompt.launching = Some(receiver);
                            return;
                        }
                        Err(error) => failure = Some(error.into()),
                    }
                }
                Some(Action::View) => {
                    let path = prompt.path.clone();
                    self.open_project_file(&path, ctx);
                }
                Some(Action::Cancel) => {}
            }
        }
        if let Some(error) = failure
            && let Some(session) = self
                .sessions
                .iter_mut()
                .find(|s| Some(&s.spec.id) == self.active.as_ref())
        {
            session.terminal_error = Some(project_ui::error_message(
                &error,
                ai_terminal::i18n::locale(ctx),
            ));
        }
        self.script_prompt = None;
        self.terminal_focus_pending = true;
        ctx.request_repaint();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn terminal_links_resolve_relative_to_session_and_stay_inside_project() {
        let root = Path::new(r"C:\work");
        let cwd = root.join("sub");
        for path in [
            "output/im-menu/preview/Start-Preview.cmd",
            "output/git-view-tabs/preview/Start-Preview.cmd",
        ] {
            assert_eq!(
                project_path(root, &cwd, path).unwrap(),
                Path::new("sub").join(path)
            );
        }
        assert_eq!(
            project_path(root, &cwd, "../docs/中文 指南.md").unwrap(),
            Path::new("docs/中文 指南.md")
        );
        assert_eq!(
            project_path(root, &cwd, r"C:\work\example.md").unwrap(),
            Path::new("example.md")
        );
        for path in [
            r"..\..\outside.cmd",
            r"C:\other\test.cmd",
            r"\\server\file.cmd",
            "a.txt:stream.cmd",
            "foo.cmd\" & bar.cmd",
            "foo\u{202e}bar.cmd",
        ] {
            assert!(project_path(root, &cwd, path).is_none(), "{path}");
        }
    }

    #[test]
    fn terminal_links_launch_batch_file_in_its_own_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let rel = Path::new("中文 & preview").join("test & 100% !.cmd");
        let path = tmp.path().join(&rel);
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"@echo off\r\necho WORKED>link-ok.txt\r\n").unwrap();
        assert!(launch_script(tmp.path(), Path::new("../outside.cmd")).is_err());
        assert!(launch_script(tmp.path(), Path::new("missing.cmd")).is_err());
        launch_script(tmp.path(), &rel).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(6);
        while std::time::Instant::now() < until {
            if std::fs::read_to_string(path.with_file_name("link-ok.txt"))
                .is_ok_and(|s| s.trim() == "WORKED")
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        panic!("temporary script did not run");
    }
}
