//! Keep the original session intact until a replacement directory is explicitly chosen.
use super::*;
use ai_terminal::control::{ApiError, ApiResult};

pub(super) struct Issue {
    pub(super) default: PathBuf,
    message: Option<String>,
    picker: Option<Receiver<Result<Option<PathBuf>, ()>>>,
}

impl Issue {
    pub(super) fn new() -> Self {
        Self {
            // Do not silently redirect a broken session into a different project.
            default: model::default_directory(None, None),
            message: None,
            picker: None,
        }
    }

    fn choose(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            use ai_terminal::file_picker::{self, Kind};
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
            let owner = unsafe { GetActiveWindow() } as isize;
            let english = i18n::locale(ctx) == i18n::Locale::En;
            let (tx, rx) = mpsc::sync_channel(1);
            let wake = ctx.clone();
            if std::thread::Builder::new()
                .name("session-directory-picker".into())
                .spawn(move || {
                    let result = file_picker::pick(owner, english, Kind::Directory).map_err(|_| ());
                    let _ = tx.send(result);
                    wake.request_repaint_of(egui::ViewportId::ROOT);
                })
                .is_ok()
            {
                self.message = None;
                self.picker = Some(rx);
                return;
            }
        }
        self.picker_error(ctx);
    }

    fn picker_error(&mut self, ctx: &egui::Context) {
        self.message = Some(
            tr(
                ctx,
                "无法打开目录选择窗口。",
                "Could not open the folder picker.",
            )
            .into(),
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Default,
    Browse,
    Retry,
}

impl App {
    pub(super) fn recover_directory(
        &mut self,
        index: usize,
        directory: Option<PathBuf>,
        ctx: &egui::Context,
    ) -> ApiResult<()> {
        let session = &self.sessions[index];
        if session.backend.is_some() {
            return Err(ApiError::new(
                "session_running",
                tr(ctx, "会话正在运行。", "The session is running."),
            ));
        }
        if session.spec.directory.is_dir() {
            return Err(ApiError::new(
                "directory_available",
                tr(
                    ctx,
                    "原目录已可用，请点击重试。",
                    "The original folder is available. Choose Retry.",
                ),
            ));
        }
        let target = directory.unwrap_or_else(|| {
            session.directory_issue.as_ref().map_or_else(
                || model::default_directory(None, None),
                |issue| issue.default.clone(),
            )
        });
        if !target.is_absolute() || !target.is_dir() {
            return Err(ApiError::new(
                "invalid_directory",
                tr(
                    ctx,
                    "所选目录不可用，请选择其他目录。",
                    "That folder is unavailable. Choose another folder.",
                ),
            ));
        }
        let mut next = self.workspace_snapshot();
        next.sessions[index].directory = target.clone();
        if self.active.as_ref() == Some(&session.spec.id) {
            next.last_directory = Some(target.clone());
        }
        self.control_save(&next)?;
        self.sessions[index].spec.directory = target;
        self.last_directory = next.last_directory;
        self.dirty = false;
        self.save_error = None;
        self.start_session(index, ctx);
        ctx.request_repaint();
        let session = &self.sessions[index];
        if session.backend.is_none() {
            return Err(ApiError::new(
                "launch_failed",
                session
                    .error
                    .clone()
                    .unwrap_or_else(|| tr(ctx, "无法启动终端。", "Terminal launch failed.").into()),
            ));
        }
        Ok(())
    }

    fn use_directory(&mut self, index: usize, directory: Option<PathBuf>, ctx: &egui::Context) {
        if let Err(error) = self.recover_directory(index, directory, ctx)
            && let Some(issue) = &mut self.sessions[index].directory_issue
        {
            issue.message = Some(error.message);
        }
    }

    // The receiver belongs to this launch failure. Retrying or deleting the
    // session drops it, so a late dialog result cannot redirect another shell.
    pub(super) fn poll_directory_picker(&mut self, index: usize, ctx: &egui::Context) {
        let Some(issue) = &mut self.sessions[index].directory_issue else {
            return;
        };
        let Some(rx) = &issue.picker else { return };
        let result = rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        issue.picker = None;
        match result {
            Ok(Ok(Some(path))) => self.use_directory(index, Some(path), ctx),
            Ok(Ok(None)) => (),
            _ => issue.picker_error(ctx),
        }
    }

    pub(super) fn directory_recovery_ui(&mut self, ui: &mut egui::Ui, index: usize) {
        let session = &mut self.sessions[index];
        let Some(issue) = &mut session.directory_issue else {
            return;
        };
        let ctx = ui.ctx().clone();
        let buttons = [
            (
                Choice::Default,
                tr(&ctx, "返回默认目录", "Use default folder"),
                148.0,
            ),
            (
                Choice::Browse,
                tr(&ctx, "选择目录…", "Choose folder…"),
                136.0,
            ),
            (Choice::Retry, tr(&ctx, "重试", "Retry"), 76.0),
        ];
        let row_width = buttons.iter().map(|(_, _, width)| width).sum::<f32>()
            + chrome::GAP * (buttons.len() - 1) as f32;
        let mut choice = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let stacked = ui.available_width() < row_width + 2.0 * chrome::GAP;
                let height = if stacked { 260.0 } else { 176.0 };
                ui.add_space(((ui.available_height() - height) * 0.5).max(0.0));
                ui.vertical_centered(|ui| {
                    ui.set_max_width(ui.available_width().min(640.0));
                    ui.label(
                        RichText::new(tr(&ctx, "项目目录不可用", "Project folder unavailable"))
                            .size(20.0)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new(session.spec.directory.to_string_lossy()).color(MUTED));
                    ui.add_space(12.0);
                    ui.label(format!(
                        "{}  {}",
                        tr(&ctx, "默认目录", "Default folder"),
                        issue.default.display()
                    ));
                    ui.add_space(10.0);
                    ui.add_enabled_ui(issue.picker.is_none(), |ui| {
                        let mut actions = |ui: &mut egui::Ui| {
                            ai_terminal::dialogs::body(ui);
                            for (action, label, width) in buttons {
                                let width = if stacked {
                                    ui.available_width().min(200.0)
                                } else {
                                    width
                                };
                                let size = [width, chrome::CONTROL];
                                let response = if action == Choice::Default {
                                    ui.add_sized(size, chrome::primary_button(label))
                                } else {
                                    ui.add_sized(size, egui::Button::new(label))
                                };
                                if response.clicked() {
                                    choice = Some(action);
                                }
                            }
                        };
                        if stacked {
                            actions(ui);
                        } else {
                            ui.allocate_ui_with_layout(
                                egui::vec2(row_width, chrome::CONTROL),
                                egui::Layout::left_to_right(egui::Align::Center),
                                actions,
                            );
                        }
                    });
                    if let Some(message) = &issue.message {
                        ui.add_space(6.0);
                        ui.colored_label(YELLOW, message);
                    }
                });
            });
        match choice {
            Some(Choice::Browse) => issue.choose(&ctx),
            Some(Choice::Default) => self.use_directory(index, None, &ctx),
            Some(Choice::Retry) => {
                let id = session.spec.id.clone();
                self.activate(id, &ctx);
                if let Some(issue) = &mut self.sessions[index].directory_issue {
                    issue.message = Some(
                        tr(
                            &ctx,
                            "仍然无法访问原目录。",
                            "The original folder is still unavailable.",
                        )
                        .into(),
                    );
                }
            }
            None => return,
        }
        ctx.request_repaint();
    }
}

#[cfg(all(test, windows))]
#[test]
fn directory_recovery_accepts_only_a_completed_selection_for_the_same_failure() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut app = super::tests::missing_project(root.path(), &ctx);
    let attach = |app: &mut App| {
        let (tx, rx) = mpsc::sync_channel(1);
        app.sessions[0].directory_issue.as_mut().unwrap().picker = Some(rx);
        tx
    };
    let stale = attach(&mut app);
    app.activate("moved".into(), &ctx);
    assert!(stale.send(Ok(Some(root.path().into()))).is_err());
    let cancel = attach(&mut app);
    cancel.send(Ok(None)).unwrap();
    app.poll_directory_picker(0, &ctx);
    assert_eq!(app.sessions[0].spec.directory, root.path().join("missing"));
    assert!(app.sessions[0].backend.is_none());
    let selected = attach(&mut app);
    selected.send(Ok(Some(root.path().into()))).unwrap();
    app.poll_directory_picker(0, &ctx);
    assert_eq!(app.sessions[0].spec.directory, root.path());
    assert!(app.sessions[0].backend.is_some());
}
