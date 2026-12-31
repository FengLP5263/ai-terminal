use ai_terminal::{
    bridge::Bridge,
    chrome,
    i18n::{self, tr},
    launch,
    model::{self, Agent, SessionSpec, Workspace},
    status::{Activity, HookEvent, Status},
};
use egui::{Color32, RichText};
use egui_term::{
    BackendCommand, PtyEvent, TerminalBackend, TerminalFont, TerminalTheme, TerminalView,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

const BG: Color32 = ai_terminal::appearance::TERMINAL_BG;
#[path = "app/avatar.rs"]
mod avatar;
#[path = "app/control.rs"]
mod control;
#[path = "app/diagnostics.rs"]
mod diagnostics;
#[path = "app/directory_recovery.rs"]
mod directory_recovery;
#[path = "app/gateway.rs"]
mod gateway;
#[allow(
    dead_code,
    reason = "Native probes embed App without the preview launcher in main.rs"
)]
#[path = "app/preview_reload.rs"]
pub(crate) mod preview_reload;
#[path = "app/session_titles.rs"]
mod session_titles;
#[path = "app/terminal_links.rs"]
mod terminal_links;
#[path = "app/terminal_tabs.rs"]
mod terminal_tabs;
#[path = "app/update_ui.rs"]
mod update_ui;
enum ShutdownPhase {
    Saving(crate::shutdown::SaveTask),
    Closing(crate::shutdown::ShutdownTask),
}

const MUTED: Color32 = ai_terminal::chrome::SECONDARY;
const YELLOW: Color32 = Color32::from_rgb(235, 184, 82);

fn empty_terminal(ui: &mut egui::Ui) -> Option<Agent> {
    let area = ui.available_rect_before_wrap();
    let width = area.width().min(400.0);
    let ctx = ui.ctx();
    let title = tr(ctx, "打开一个终端", "Open a terminal");
    let description = tr(
        ctx,
        "选择 PowerShell、CMD 或 Git Bash 开始。",
        "Choose PowerShell, CMD, or Git Bash to get started.",
    );
    let button_label = tr(ctx, "新建终端", "New terminal");
    let layout_text = |text: &str, size, color| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            egui::FontId::proportional(size),
            color,
            width,
        );
        job.halign = egui::Align::Center;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let title = layout_text(title, 20.0, ui.visuals().strong_text_color());
    let description = layout_text(description, 14.0, MUTED);
    let button_height = chrome::CONTROL;
    let height = title.size().y + description.size().y + 3.0 * chrome::GAP + button_height;
    let top = (area.center().y - height / 2.0).max(area.top());
    let content = egui::Rect::from_min_size(
        egui::pos2(area.center().x - width / 2.0, top),
        egui::vec2(width, height),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt("empty-terminal")
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Center)),
        |ui| {
            ai_terminal::dialogs::body(ui);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(title);
            ui.add_space(chrome::GAP);
            ui.label(description);
            ui.add_space(2.0 * chrome::GAP);
            let trigger = ui.add_sized(
                [132.0f32.min(width), button_height],
                chrome::primary_button(button_label),
            );
            ai_terminal::sidebar::shell_menu(&trigger)
        },
    )
    .inner
}

struct Session {
    terminal_id: u64,
    spec: SessionSpec,
    unnamed: bool,
    project_panel: model::ProjectPanel,
    avatar: model::SessionAvatar,
    document_tabs: Option<ai_terminal::project_ui::DocumentTabs>,
    terminals: Vec<terminal_tabs::ManualTerminal>,
    terminal_error: Option<String>,
    pasted_images: ai_terminal::pasted_images::Previews,
    status: Status,
    backend: Option<TerminalBackend>,
    job: Option<crate::platform::ProcessJob>,
    generation: String,
    error: Option<String>,
    fallback_shell: Option<Agent>,
    directory_issue: Option<directory_recovery::Issue>,
    last_event: Option<Instant>,
    seen: VecDeque<String>,
    detected_agent: Option<Agent>,
    invocation: Option<String>,
    agent_process: Option<crate::platform::ProcessWatch>,
    shells: Vec<ShellFrame>,
    title_attempt: Option<(session_titles::Target, bool)>,
    codex_name: Option<String>,
    codex_thread: Option<String>,
    remote_turn: std::sync::Arc<gateway::RemoteTurn>,
}
struct ShellFrame {
    agent: Agent,
    invocation: String,
    process: crate::platform::ProcessWatch,
}
impl Session {
    fn new(spec: SessionSpec) -> Self {
        Self {
            terminal_id: 0,
            spec,
            unnamed: false,
            project_panel: Default::default(),
            avatar: Default::default(),
            document_tabs: None,
            terminals: Vec::new(),
            terminal_error: None,
            pasted_images: Default::default(),
            status: Status::default(),
            backend: None,
            job: None,
            generation: String::new(),
            error: None,
            fallback_shell: None,
            directory_issue: None,
            last_event: None,
            seen: VecDeque::new(),
            detected_agent: None,
            invocation: None,
            agent_process: None,
            shells: Vec::new(),
            title_attempt: None,
            codex_name: None,
            codex_thread: None,
            remote_turn: Default::default(),
        }
    }
    fn display_agent(&self) -> Agent {
        self.detected_agent.unwrap_or_else(|| {
            self.shells
                .last()
                .map_or(self.spec.agent, |shell| shell.agent)
        })
    }
    fn adopt_codex_title(&mut self, title: &str) -> bool {
        if !self.unnamed || self.display_agent() != Agent::Codex || !self.status.native_lifecycle {
            return false;
        }
        let Some((name, project)) = title.split_once(" | ") else {
            return false;
        };
        // Codex's default idle terminal title is "<thread-name> | <project-name>".
        // The project can be the current directory or its repository root.
        if !self.spec.directory.ancestors().any(|dir| {
            dir.file_name().is_some_and(|part| {
                part.to_string_lossy()
                    .split_whitespace()
                    .eq(project.split_whitespace())
            })
        }) {
            return false;
        }
        self.adopt_agent_title(name)
    }
    fn adopt_agent_title(&mut self, name: &str) -> bool {
        let name = name.trim();
        if !self.unnamed
            || name.is_empty()
            || name.chars().count() > 128
            || name.chars().any(char::is_control)
            || uuid::Uuid::parse_str(name).is_ok()
        {
            return false;
        }
        self.spec.name = name.to_owned();
        self.unnamed = false;
        true
    }
    fn title_lookup_target(&self) -> Option<session_titles::Target> {
        let agent = self.display_agent();
        if !self.unnamed
            || !matches!(
                agent,
                Agent::Qoder | Agent::QoderCn | Agent::Trae | Agent::ZCode
            )
        {
            return None;
        }
        Some(session_titles::Target {
            local_id: self.spec.id.clone(),
            generation: self.generation.clone(),
            invocation: self.invocation.clone(),
            agent,
            conversation_id: self.status.session_id.clone()?,
        })
    }
    fn request_session_title(&mut self, event: &HookEvent, lookup: &mut session_titles::Lookup) {
        let after_turn = match event.name.as_str() {
            "SessionStart" if event.source.as_deref() != Some("compact") => false,
            "Stop" => true,
            _ => return,
        };
        let Some(target) = self.title_lookup_target() else {
            return;
        };
        if self
            .title_attempt
            .as_ref()
            .is_some_and(|(previous, tried_after_turn)| {
                previous == &target && (*tried_after_turn || !after_turn)
            })
        {
            return;
        }
        if lookup.request(target.clone(), self.spec.directory.clone()) {
            self.title_attempt = Some((target, after_turn));
        }
    }
    fn adopt_lookup_title(&mut self, target: &session_titles::Target, title: &str) -> bool {
        self.title_lookup_target().as_ref() == Some(target) && self.adopt_agent_title(title)
    }
    fn adopt_hook_title(&mut self, event: &HookEvent) -> bool {
        if !matches!(
            (self.display_agent(), event.name.as_str()),
            (Agent::Claude, "SessionStart" | "UserPromptSubmit")
                | (Agent::Antigravity, "AntigravityStatus")
        ) || self.status.session_id.as_deref() != Some(event.session_id.as_str())
        {
            return false;
        }
        event
            .session_title
            .as_deref()
            .is_some_and(|title| self.adopt_agent_title(title))
    }
    fn adopt_terminal_title(&mut self, app: egui_term::ProgramApp, title: &str) -> bool {
        match app {
            egui_term::ProgramApp::Codex => {
                let identity = egui_term::split_codex_thread_title(title);
                let title = identity.map_or(title, |(_, rest)| rest);
                if self.display_agent() == Agent::Codex && self.status.native_lifecycle {
                    self.codex_thread = identity.map(|(id, _)| id.to_ascii_lowercase());
                    self.codex_name = title
                        .split_once(" | ")
                        .map(|(name, _)| name.trim())
                        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("codex"))
                        .map(str::to_owned);
                }
                self.adopt_codex_title(title)
            }
            egui_term::ProgramApp::Kimi => {
                self.display_agent() == Agent::Kimi
                    && self.status.native_lifecycle
                    && self.adopt_agent_title(title)
            }
        }
    }
    fn prune_shells(&mut self) {
        if let Some(index) = self.shells.iter().position(|shell| shell.process.exited()) {
            self.shells.truncate(index);
        }
    }
    fn agent_ended(&mut self) {
        self.pasted_images.clear();
        self.detected_agent = None;
        self.codex_name = None;
        self.codex_thread = None;
        if let Some(backend) = &self.backend {
            backend.set_codex_notifications(self.spec.agent.is_shell());
        }
        self.invocation = None;
        self.agent_process.take();
        let unread = self.status.unread;
        let failed = self.status.activity == Activity::Failed;
        self.status = Status::default();
        self.status.activity = if failed {
            Activity::Failed
        } else {
            Activity::Idle
        };
        self.status.unread = unread;
    }
    #[cfg(test)]
    fn codex_program(&mut self, state: egui_term::CodexProgramStatus, viewing: bool) {
        self.program_event(state.into(), viewing);
    }
    fn program_event(&mut self, event: egui_term::ProgramEvent, viewing: bool) {
        if event.state == egui_term::CodexProgramStatus::Clear && !self.status.native_lifecycle {
            return;
        }
        let agent = match event.app {
            Some(egui_term::ProgramApp::Codex) => Agent::Codex,
            Some(egui_term::ProgramApp::Kimi) => Agent::Kimi,
            None if self.status.native_lifecycle => self.display_agent(),
            None => return,
        };
        if !self.display_agent().is_shell() && self.display_agent() != agent {
            return;
        }
        if self.detected_agent.is_none() && self.spec.agent.is_shell() {
            self.detected_agent = Some(agent);
            self.status = Status::default();
        }
        // Native Working/Clear describe the Agent's status, not whether
        // the user submitted this draft. Codex can report Working during
        // cold startup with an accepted first attachment still in the input.
        // Actual composer acknowledgement/removal owns preview lifetime.
        self.status.codex_program(event.state, viewing);
        self.last_event = Some(Instant::now());
    }
    fn event(&mut self, event: &HookEvent, viewing: bool) -> bool {
        if self.spec.agent.is_shell() {
            self.prune_shells();
            if event.name == "ShellStarted" {
                let agent = match event.source.as_deref() {
                    Some("powershell") => Agent::Shell,
                    Some("cmd") => Agent::Cmd,
                    Some("bash") => Agent::Bash,
                    _ => return false,
                };
                if self.detected_agent.is_some()
                    || self.shells.len() >= 32
                    || event.parent_invocation.as_deref()
                        != self.shells.last().map(|shell| shell.invocation.as_str())
                    || !self.backend.as_ref().is_some_and(|backend| {
                        event
                            .console_processes
                            .as_ref()
                            .is_some_and(|pids| pids.contains(&backend.pty_id()))
                    })
                {
                    return false;
                }
                let Some(invocation) = event.invocation.clone() else {
                    return false;
                };
                if invocation.is_empty()
                    || self
                        .shells
                        .iter()
                        .any(|shell| shell.invocation == invocation)
                {
                    return false;
                }
                let Some(process) = event
                    .process_id
                    .and_then(crate::platform::ProcessWatch::open)
                    .filter(|p| !p.exited())
                else {
                    return false;
                };
                self.shells.push(ShellFrame {
                    agent,
                    invocation,
                    process,
                });
                return true;
            }
            if event.name == "ShellEnded" {
                let Some(index) = self
                    .shells
                    .iter()
                    .position(|shell| Some(&shell.invocation) == event.invocation.as_ref())
                else {
                    return false;
                };
                self.shells.truncate(index);
                return true;
            }
            if event.name == "ShellAgentStarted" {
                if event.parent_invocation.as_deref()
                    != self.shells.last().map(|shell| shell.invocation.as_str())
                    || event.console_processes.as_ref().is_some_and(|pids| {
                        !self
                            .backend
                            .as_ref()
                            .is_some_and(|backend| pids.contains(&backend.pty_id()))
                    })
                {
                    return false;
                }
                let agent = match event.source.as_deref() {
                    Some("codex") => Agent::Codex,
                    Some("claude") => Agent::Claude,
                    Some("qodercn") => Agent::QoderCn,
                    Some("qoder" | "qodercli") => Agent::Qoder,
                    Some("kimi") => Agent::Kimi,
                    Some("zcode") => Agent::ZCode,
                    Some("traecli") => Agent::Trae,
                    Some("agy") => Agent::Antigravity,
                    _ => return false,
                };
                let Some(invocation) = event.invocation.clone() else {
                    return false;
                };
                let Some(process) = event
                    .process_id
                    .and_then(crate::platform::ProcessWatch::open)
                else {
                    return false;
                };
                if process.exited() {
                    return false;
                }
                let native = matches!(agent, Agent::Codex | Agent::Kimi);
                let native_connected = native
                    && self.detected_agent == Some(agent)
                    && self.invocation.is_none()
                    && self.status.native_lifecycle;
                // The Shell observer is already armed. The child can publish its
                // first lifecycle frame before this start receipt is consumed.
                let keep_observer = native
                    && self.invocation.is_none()
                    && (self.detected_agent.is_none() || native_connected);
                // A late start receipt for the same already-connected native
                // invocation must not erase the first pasted draft.
                if !native_connected {
                    self.pasted_images.clear();
                }
                self.detected_agent = Some(agent);
                if let Some(backend) = &self.backend {
                    if !keep_observer {
                        backend.set_codex_notifications(native);
                    }
                    if agent == Agent::Kimi && self.unnamed {
                        backend.expect_kimi_titles();
                    }
                }
                self.invocation = Some(invocation);
                self.agent_process = Some(process);
                if !native_connected {
                    self.status = Status::default();
                }
                return true;
            }
            if self.invocation.is_none() || self.invocation != event.invocation {
                return false;
            }
            if event.name == "ShellAgentEnded" {
                if event
                    .exit_code
                    .is_some_and(ai_terminal::status::failed_exit)
                {
                    self.status.activity = Activity::Failed;
                    self.status.unread = !viewing;
                }
                self.agent_ended();
                return true;
            }
        }
        if self.display_agent() == Agent::Antigravity {
            let previous = self.status.session_id.clone();
            let accepted = self.status.apply_antigravity(event, viewing);
            if accepted && previous.is_some() && self.status.session_id != previous {
                self.pasted_images.clear();
            }
            return accepted;
        }
        if event.name == "AntigravityStatus" {
            return false;
        }
        let previously_observed_conversation = self.status.last_event.is_some();
        let accepted = if matches!(self.display_agent(), Agent::QoderCn | Agent::Qoder) {
            self.status.apply_qoder(event, viewing)
        } else {
            self.status.apply(event, viewing)
        };
        if accepted
            && (event.name == "UserPromptSubmit"
                || (event.name == "SessionStart"
                    && (previously_observed_conversation
                        || event.source.as_deref() == Some("clear"))
                    && matches!(
                        event.source.as_deref(),
                        Some("resume" | "clear" | "fork" | "new")
                    )))
        {
            self.pasted_images.clear();
        }
        accepted
    }
    fn take_resources(&mut self) -> Option<SessionResources> {
        self.pasted_images.clear();
        self.shells.clear();
        self.detected_agent = None;
        self.invocation = None;
        self.agent_process.take();
        if let Some(backend) = &self.backend {
            backend.set_visible(false);
        }
        let resources = SessionResources {
            job: self.job.take(),
            backend: self.backend.take(),
        };
        self.status.activity = Activity::Exited;
        (resources.job.is_some() || resources.backend.is_some()).then_some(resources)
    }
    fn shutdown(&mut self) {
        drop(self.take_all_resources());
    }
}

struct SessionResources {
    job: Option<crate::platform::ProcessJob>,
    backend: Option<TerminalBackend>,
}
impl Drop for SessionResources {
    fn drop(&mut self) {
        // Preserve the existing ownership order: close the job before PTY teardown.
        self.job.take();
        self.backend.take();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub struct App {
    renderer: egui_term::TextRendererSession,
    helper: Result<PathBuf, String>,
    sessions: Vec<Session>,
    groups: Vec<model::SessionGroup>,
    group_edit: Option<(bool, String)>,
    group_name: String,
    active: Option<String>,
    last_directory: Option<PathBuf>,
    can_draw: bool,
    monitor_transition: crate::window_geometry::MonitorTransition,
    terminal_focus_pending: bool,
    terminal_rect: Option<egui::Rect>,
    sidebar_right: f32,
    bridge: Option<Bridge>,
    session_titles: session_titles::Lookup,
    control: Option<ai_terminal::control::ControlServer>,
    control_receipts: VecDeque<(String, Vec<u8>, ai_terminal::control::Response)>,
    control_closers: Vec<crate::shutdown::ShutdownTask>,
    control_capture: control::native::CaptureState,
    control_floating_position: Option<[f32; 2]>,
    pty_sender: Sender<(u64, PtyEvent)>,
    pty_receiver: Receiver<(u64, PtyEvent)>,
    directory: PathBuf,
    save_error: Option<String>,
    avatar_picker: avatar::Picker,
    delete_avatar: Option<uuid::Uuid>,
    load_failed: bool,
    dirty: bool,
    rename: Option<String>,
    rename_text: String,
    close_session: Option<String>,
    close_terminal: Option<u64>,
    script_prompt: Option<terminal_links::ScriptPrompt>,
    confirm_exit: bool,
    confirm_file_exit: bool,
    allow_exit: bool,
    closing: Option<ShutdownPhase>,
    shutdown_saved: bool,
    theme: TerminalTheme,
    font: TerminalFont,
    preferences: model::UiSettings,
    preview_launch: Option<ai_terminal::window_frame::PreviewLaunch>,
    preview_reload: Option<preview_reload::Preview>,
    settings_open: bool,
    gateway: gateway::Gateway,
    search: ai_terminal::session_search::Search,
    diagnostics: diagnostics::Panel,
    pub(crate) updater: Option<ai_terminal::updater::Updater>,
    git: Option<ai_terminal::git::GitClient>,
    git_view: ai_terminal::git_ui::GitView,
    git_focused: bool,
    project_files: ai_terminal::project_files::FileClient,
    project_view: ai_terminal::project_ui::FileView,
    project_session: Option<String>,
    floating_session_count: Option<usize>,
    floating_zoom: Option<f32>,
    floating: ai_terminal::floating::FloatingBar,
    preferences_save_at: Option<Instant>,
    icons: ai_terminal::sidebar::Icons,
    started: Instant,
    frames: u64,
    ui_micros: u128,
    smoke: bool,
    idle_benchmark: bool,
    gpu_info: serde_json::Value,
    smoke_setup: bool,
    smoke_ready_at: Option<Instant>,
    smoke_capture_received: bool,
    startup_pending: bool,
    screenshot_requested: bool,
}

fn apply_interface_preferences(
    ctx: &egui::Context,
    preferences: &model::UiSettings,
    preview: Option<&ai_terminal::window_frame::PreviewLaunch>,
) {
    let language = preferences.language;
    i18n::apply(ctx, language);
    ai_terminal::git_ui::diff::apply_layout(ctx, preferences.git_diff_layout);
    if let Some(launch) = preview {
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Title(launch.title(language.resolve())),
        );
    }
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        directory: PathBuf,
        smoke: bool,
        idle_benchmark: bool,
    ) -> Self {
        let preview_launch = ai_terminal::window_frame::PreviewLaunch::detect(&directory);
        ai_terminal::appearance::setup(&cc.egui_ctx);
        if smoke {
            // Keep the capture free of incidental hover overlays from the OS cursor.
            cc.egui_ctx
                .all_styles_mut(|style| style.interaction.tooltip_delay = 3600.0);
        }
        ai_terminal::window_frame::apply_dark(cc);
        ai_terminal::floating::register_main_window(&cc.egui_ctx, cc);
        ai_terminal::floating::enable_diagnostics(&cc.egui_ctx, &directory);
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
        let mut error = None;
        let mut workspace = match model::load(&directory.join("sessions.json")) {
            Ok(w) => w,
            Err(e) => {
                error = Some(e);
                Workspace::default()
            }
        };
        // Old direct-Agent tabs become ordinary PowerShell tabs. Keep their names,
        // directories and historical IDs, but never auto-run an Agent command.
        let mut migrated = false;
        for spec in &mut workspace.sessions {
            if !spec.agent.is_shell() {
                spec.agent = Agent::Shell;
                migrated = true;
            }
        }
        let mut preferences = workspace.ui.normalize();
        workspace
            .session_panels
            .get(workspace.active.as_deref().unwrap_or_default())
            .copied()
            .unwrap_or_default()
            .apply(&mut preferences);
        let actual_font =
            ai_terminal::appearance::set_terminal_font(&cc.egui_ctx, preferences.terminal_font);
        let shortcut_attempted = ai_terminal::shortcut::ensure_first_run(
            &mut preferences,
            smoke || idle_benchmark || error.is_some(),
            &directory,
        );
        ai_terminal::zoom::initialize(&cc.egui_ctx, preferences.ui_scale);
        apply_interface_preferences(&cc.egui_ctx, &preferences, preview_launch.as_ref());
        let icons =
            ai_terminal::sidebar::Icons::new(&cc.egui_ctx).with_custom_avatars(directory.clone());
        let floating = ai_terminal::floating::FloatingBar::new(icons.clone());
        let context = cc.egui_ctx.clone();
        let bridge = match Bridge::start(Arc::new(move || {
            context.request_repaint_of(egui::ViewportId::ROOT)
        })) {
            Ok(b) => Some(b),
            Err(e) => {
                error = Some(format!(
                    "{}: {e}",
                    tr(
                        &cc.egui_ctx,
                        "状态服务无法启动",
                        "Unable to start the status service"
                    )
                ));
                None
            }
        };
        let (pty_sender, pty_receiver) = mpsc::channel();
        let load_failed = error.is_some();
        let context = cc.egui_ctx.clone();
        let control = match ai_terminal::control::ControlServer::start(
            &directory,
            Arc::new(move || context.request_repaint_of(egui::ViewportId::ROOT)),
        ) {
            Ok(server) => Some(server),
            Err(e) => {
                error = Some(format!(
                    "{}: {e}",
                    tr(
                        &cc.egui_ctx,
                        "会话管理 CLI 无法启动",
                        "Unable to start session management CLI"
                    )
                ));
                None
            }
        };
        Self {
            renderer: egui_term::TextRendererSession::new(&cc.egui_ctx),
            helper: std::env::current_exe()
                .map(|p| p.with_file_name("ai-terminal-hook.exe"))
                .map_err(|e| e.to_string()),
            sessions: workspace
                .sessions
                .into_iter()
                .map(|spec| {
                    let unnamed = workspace.unnamed_sessions.contains(&spec.id);
                    let panel = workspace
                        .session_panels
                        .get(&spec.id)
                        .copied()
                        .unwrap_or_default();
                    let avatar = workspace
                        .session_avatars
                        .get(&spec.id)
                        .copied()
                        .unwrap_or_default();
                    let mut session = Session::new(spec);
                    session.avatar = avatar;
                    session.unnamed = unnamed;
                    session.project_panel = panel;
                    session
                })
                .collect(),
            groups: workspace.groups,
            group_edit: None,
            group_name: String::new(),
            active: workspace.active,
            last_directory: workspace.last_directory,
            can_draw: true,
            monitor_transition: Default::default(),
            terminal_focus_pending: true,
            terminal_rect: None,
            sidebar_right: 0.0,
            bridge,
            session_titles: session_titles::Lookup::new(cc.egui_ctx.clone()),
            control,
            control_receipts: VecDeque::new(),
            gateway: gateway::Gateway::new(&directory),
            control_closers: Vec::new(),
            control_capture: Default::default(),
            control_floating_position: None,
            pty_sender,
            pty_receiver,
            directory,
            save_error: error,
            avatar_picker: Default::default(),
            delete_avatar: None,
            load_failed,
            dirty: migrated || shortcut_attempted,
            rename: None,
            rename_text: String::new(),
            close_session: None,
            close_terminal: None,
            script_prompt: None,
            confirm_exit: false,
            confirm_file_exit: false,
            allow_exit: false,
            closing: None,
            shutdown_saved: false,
            theme: TerminalTheme::default(),
            font: ai_terminal::appearance::terminal_font_for(actual_font, 14.0),
            preferences,
            preview_launch,
            preview_reload: None,
            updater: None,
            search: Default::default(),
            diagnostics: Default::default(),
            settings_open: !smoke
                && !idle_benchmark
                && std::env::args_os().any(|a| a == "--settings"),
            git: if !cfg!(test) && !smoke && !idle_benchmark {
                Some(ai_terminal::git::GitClient::new(cc.egui_ctx.clone()))
            } else {
                None
            },
            git_view: Default::default(),
            git_focused: false,
            project_files: ai_terminal::project_files::FileClient::new(cc.egui_ctx.clone()),
            project_view: Default::default(),
            project_session: None,
            floating_session_count: None,
            floating_zoom: None,
            floating,
            preferences_save_at: None,
            icons,
            started: Instant::now(),
            frames: 0,
            ui_micros: 0,
            smoke,
            idle_benchmark,
            gpu_info: renderer_info(cc),
            smoke_setup: false,
            smoke_ready_at: None,
            smoke_capture_received: false,
            startup_pending: !smoke && !idle_benchmark,
            screenshot_requested: false,
        }
    }
    fn workspace_snapshot(&self) -> Workspace {
        Workspace {
            sessions: self.sessions.iter().map(|s| s.spec.clone()).collect(),
            groups: self.groups.clone(),
            session_panels: self.session_panel_states(),
            session_avatars: self
                .sessions
                .iter()
                .filter(|s| s.avatar != model::SessionAvatar::Agent)
                .map(|s| (s.spec.id.clone(), s.avatar))
                .collect(),
            unnamed_sessions: self
                .sessions
                .iter()
                .filter(|s| s.unnamed)
                .map(|s| s.spec.id.clone())
                .collect(),
            active: self.active.clone(),
            last_directory: self.last_directory.clone(),
            ui: self.preferences,
        }
    }
    fn persist(&mut self) {
        if !self.dirty || self.load_failed || self.smoke {
            return;
        }
        let workspace = self.workspace_snapshot();
        match model::save(&self.directory.join("sessions.json"), &workspace) {
            Ok(()) => {
                self.dirty = false;
                self.save_error = None;
            }
            Err(e) => self.save_error = Some(e),
        }
    }
    fn start_session(&mut self, index: usize, ctx: &egui::Context) {
        self.start_session_with_agent(index, ctx, None);
    }
    fn start_session_with_agent(
        &mut self,
        index: usize,
        ctx: &egui::Context,
        agent: Option<Agent>,
    ) {
        self.start_session_with_agent_arguments(index, ctx, agent, Vec::new());
    }
    fn start_session_with_agent_arguments(
        &mut self,
        index: usize,
        ctx: &egui::Context,
        agent: Option<Agent>,
        arguments: Vec<String>,
    ) {
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        let session = &mut self.sessions[index];
        if session.backend.is_some() {
            return;
        }
        session.fallback_shell = None;
        session.directory_issue = None;
        session.terminal_id = uuid::Uuid::new_v4().as_u128() as u64;
        let result =
            (|| -> Result<(TerminalBackend, crate::platform::ProcessJob, String), String> {
                ai_terminal::native_console::validate_installation()?;
                let helper = self.helper.as_ref().map_err(Clone::clone)?;
                if !helper.is_file() {
                    return Err(tr(
                        ctx,
                        "缺少 ai-terminal-hook.exe，请完整构建项目",
                        "Missing ai-terminal-hook.exe. Keep both executables together.",
                    )
                    .into());
                }
                let mut launch = if let Some(agent) = agent {
                    ai_terminal::shell::build_agent_with_arguments(
                        &session.spec,
                        agent,
                        arguments,
                        bridge,
                        &self.directory.join("runtime"),
                        helper,
                    )?
                } else {
                    launch::build(
                        &session.spec,
                        bridge,
                        &self.directory.join("runtime"),
                        helper,
                    )?
                };
                if let Some(control) = &self.control {
                    launch.environment.extend(control.environment());
                }
                if let Ok(exe) = std::env::current_exe()
                    && let Some(parent) = exe.parent()
                {
                    let cli = parent.join("ai-terminal-cli.exe");
                    if cli.is_file() {
                        launch
                            .environment
                            .insert("AI_TERMINAL_CLI".into(), cli.to_string_lossy().into_owned());
                        let mut paths: Vec<_> = launch
                            .environment
                            .get("PATH")
                            .map(|path| std::env::split_paths(path).collect())
                            .unwrap_or_default();
                        // Keep the prepared session shim directory first. The
                        // management CLI must not bypass Agent lifecycle shims.
                        paths.insert(usize::from(!paths.is_empty()), parent.to_owned());
                        launch.environment.insert(
                            "PATH".into(),
                            std::env::join_paths(paths)
                                .map_err(|e| e.to_string())?
                                .to_string_lossy()
                                .into_owned(),
                        );
                    }
                }
                let backend = TerminalBackend::new(
                    session.terminal_id,
                    ctx.clone(),
                    self.pty_sender.clone(),
                    egui_term::BackendSettings {
                        shell: launch.executable,
                        args: launch.arguments,
                        working_directory: Some(session.spec.directory.clone()),
                        env: launch.environment,
                    },
                )
                .map_err(|e| e.to_string())?;
                let job = crate::platform::ProcessJob::attach(backend.pty_id()).map_err(|e| {
                    format!(
                        "{}: {e}",
                        tr(
                            ctx,
                            "无法管理会话进程",
                            "Unable to manage the session process"
                        )
                    )
                })?;
                Ok((backend, job, launch.generation))
            })();
        match result {
            Ok((backend, job, generation)) => {
                backend.set_codex_notifications(
                    session.spec.agent.is_shell()
                        || matches!(session.spec.agent, Agent::Codex | Agent::Kimi),
                );
                session.backend = Some(backend);
                session.job = Some(job);
                session.generation = generation;
                session.codex_name = None;
                session.codex_thread = None;
                session.status = Status::default();
                if !session.spec.agent.is_shell() {
                    session.status.session_id = session.spec.agent_session_id.clone();
                }
                if session.spec.agent.is_shell() {
                    session.status.activity = Activity::Idle;
                }
                session.error = None;
                session.seen.clear();
                self.terminal_focus_pending = true;
                ctx.request_repaint_after(Duration::from_secs(2));
            }
            Err(mut error) => {
                session.status.activity = Activity::Failed;
                session.status.unread = !(ctx.input(|i| i.viewport().focused.unwrap_or(false))
                    && self.active.as_deref() == Some(&session.spec.id));
                if !session.spec.directory.is_dir() {
                    session.directory_issue = Some(directory_recovery::Issue::new());
                    error = tr(ctx, "项目目录不可用", "Project folder unavailable").to_owned();
                } else if session.spec.agent == Agent::Bash
                    && self.helper.as_ref().is_ok_and(|helper| helper.is_file())
                {
                    let search = ai_terminal::discovery::CliSearch::current();
                    if search.find(Agent::Bash).is_none() {
                        session.fallback_shell = search.bash_fallback();
                        error = tr(ctx,
                            "未找到 Git Bash。请安装 Git for Windows，或改用可用的终端。",
                            "Git Bash was not found. Install Git for Windows or use an available shell.",
                        ).into();
                    }
                }
                session.error = Some(error);
            }
        }
        self.sync_visibility();
    }
    fn terminal_surface_visible(&self) -> bool {
        self.can_draw
            && !self.confirm_exit
            && !self.confirm_file_exit
            && self.git.as_ref().is_none_or(|g| g.patch.is_none())
            && self.project_files.file.is_none()
            && !self.project_view.document_active()
            && self.closing.is_none()
    }
    fn sync_visibility(&self) {
        let visible = self.terminal_surface_visible();
        let manual = self.project_view.active_terminal();
        for s in &self.sessions {
            let selected = visible && self.active.as_ref() == Some(&s.spec.id);
            if let Some(b) = &s.backend {
                b.set_visible(selected && manual.is_none());
            }
            for terminal in &s.terminals {
                terminal
                    .backend
                    .set_visible(selected && manual == Some(terminal.id));
            }
        }
    }
    fn clear_project_preview(&mut self, ctx: &egui::Context) {
        self.project_view.release_document(ctx);
        self.project_files.set_root(None);
        if let Some(git) = &mut self.git {
            git.close_patch();
        }
    }
    fn open_project_file(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        self.project_view
            .open_document(ctx, &mut self.project_files, self.git.as_mut(), path);
        self.sync_visibility();
    }

    fn close_project_document(&mut self, ctx: &egui::Context, diff: bool) -> bool {
        let closed =
            self.project_view
                .close_document(ctx, &mut self.project_files, self.git.as_mut(), diff);
        self.terminal_focus_pending |= closed;
        self.sync_visibility();
        ctx.request_repaint();
        closed
    }

    fn activate(&mut self, id: String, ctx: &egui::Context) {
        let Some(index) = self.sessions.iter().position(|s| s.spec.id == id) else {
            return;
        };
        let switching = self.active.as_deref() != Some(&id);
        if switching {
            let bookmark =
                self.project_view
                    .take_documents(ctx, &mut self.project_files, self.git.as_mut());
            if let Some(previous) = self
                .sessions
                .iter_mut()
                .find(|s| Some(&s.spec.id) == self.active.as_ref())
            {
                previous.project_panel = model::ProjectPanel::from_settings(self.preferences);
                previous.document_tabs = bookmark;
            }
            self.clear_project_preview(ctx);
            self.sessions[index]
                .project_panel
                .apply(&mut self.preferences);
        }
        self.terminal_focus_pending = true;
        self.active = Some(id.clone());
        self.sessions[index].status.acknowledge();
        self.start_session(index, ctx);
        let session = &mut self.sessions[index];
        let available = session.directory_issue.is_none();
        if available {
            self.last_directory = Some(session.spec.directory.clone());
        }
        if switching {
            let directory = &session.spec.directory;
            let bookmark = session.document_tabs.take();
            let root = bookmark
                .as_ref()
                .filter(|preview| {
                    !preview.root.as_os_str().is_empty() && directory.starts_with(&preview.root)
                })
                .map_or(directory, |preview| &preview.root);
            self.project_files.set_root(available.then_some(root));
            if let Some(git) = &mut self.git
                && git.set_directory(available.then_some(directory))
            {
                self.git_view.reset();
            }
            self.project_session = Some(id);
            if let Some(bookmark) = bookmark {
                self.project_view.restore_documents(
                    bookmark,
                    &mut self.project_files,
                    self.git.as_mut(),
                );
            }
        }
        self.sync_visibility();
        // Selection is persisted on exit; switching terminals never writes to disk.
    }
    fn begin_shutdown(&mut self, ctx: &egui::Context) {
        if self.closing.is_some() || self.confirm_file_exit {
            return;
        }
        if self.project_view.has_unsaved_edits() {
            self.confirm_exit = false;
            self.confirm_file_exit = true;
            self.project_view.suspend_tab_prompts();
            if !self.can_draw || ctx.input(|input| input.viewport().minimized == Some(true)) {
                ai_terminal::floating::restore_main(ctx);
            }
            self.sync_visibility();
            ctx.request_repaint();
            return;
        }
        self.start_shutdown(ctx);
    }

    fn start_shutdown(&mut self, ctx: &egui::Context) {
        let workspace = self.workspace_snapshot();
        let path = self.directory.join("sessions.json");
        let skip_save = self.load_failed || self.smoke;
        let wake_context = ctx.clone();
        let wake = Arc::new(move || wake_context.request_repaint_of(egui::ViewportId::ROOT));
        let save = move || {
            if skip_save {
                Ok(())
            } else {
                model::save(&path, &workspace)
            }
        };
        match crate::shutdown::SaveTask::start(save, wake) {
            Ok(task) => {
                self.confirm_exit = false;
                self.closing = Some(ShutdownPhase::Saving(task));
                self.sync_visibility();
                ctx.request_repaint();
            }
            Err(error) => self.shutdown_error(ctx, error.to_string()),
        }
    }

    fn shutdown_error(&mut self, ctx: &egui::Context, error: String) {
        self.closing = None;
        self.save_error = Some(error);
        // Keep a verified update available, but never apply it from a later
        // ordinary Quit. A failed save leaves every live terminal owned by App.
        let updating = self
            .updater
            .as_mut()
            .is_some_and(|updater| updater.cancel_shutdown());
        self.confirm_exit = !updating && !self.reload_pending();
        self.cancel_reload();
        self.terminal_focus_pending = true;
        self.sync_visibility();
        ctx.request_repaint();
    }

    fn poll_shutdown(&mut self, ctx: &egui::Context) -> bool {
        let Some(task) = &self.closing else {
            return false;
        };
        match task {
            ShutdownPhase::Saving(task) => {
                if let Some(result) = task.poll() {
                    match result {
                        Ok(()) => {
                            self.dirty = false;
                            // The window and its live connections survive a failed save.
                            self.snapshot_reload();
                            self.gateway = gateway::Gateway::default();
                            self.project_view.release_document(ctx);
                            let resources: Vec<_> = self
                                .sessions
                                .iter_mut()
                                .flat_map(Session::take_all_resources)
                                .collect();
                            let wake_context = ctx.clone();
                            let wake = Arc::new(move || {
                                wake_context.request_repaint_of(egui::ViewportId::ROOT)
                            });
                            match crate::shutdown::ShutdownTask::start(resources, wake) {
                                Ok(task) => self.closing = Some(ShutdownPhase::Closing(task)),
                                Err(error) => self.shutdown_error(ctx, error.to_string()),
                            }
                        }
                        Err(error) => self.shutdown_error(ctx, error),
                    }
                }
            }
            ShutdownPhase::Closing(task) => {
                if let Some(result) = task.poll() {
                    match result {
                        Ok(()) => {
                            self.closing = None;
                            if let Some(updater) = &mut self.updater {
                                updater.complete_shutdown();
                            }
                            self.complete_reload();
                            self.shutdown_saved = true;
                            self.dirty = false;
                            self.allow_exit = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(error) => self.shutdown_error(ctx, error),
                    }
                }
            }
        }
        true
    }

    fn background_tick(&mut self, ctx: &egui::Context) {
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        if self.poll_shutdown(ctx) || self.shutdown_saved {
            return;
        }
        if !self.load_failed
            && !self.confirm_exit
            && !self.confirm_file_exit
            && self
                .updater
                .as_mut()
                .is_some_and(|updater| updater.poll(ctx))
        {
            self.begin_shutdown(ctx);
            return;
        }
        let can_draw = !ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        if self.can_draw != can_draw {
            self.can_draw = can_draw;
            self.sync_visibility();
        }
        if self.startup_pending {
            self.startup_pending = false;
            let active = self
                .active
                .as_ref()
                .filter(|id| self.sessions.iter().any(|s| &s.spec.id == *id))
                .cloned()
                .or_else(|| self.sessions.first().map(|s| s.spec.id.clone()));
            if let Some(id) = active {
                self.activate(id, ctx);
            } else if !self.load_failed {
                self.new_shell(Agent::Shell, ctx);
            }
        }
        if let Some((id, image)) = self.avatar_picker.poll(ctx)
            && !self.load_failed
        {
            match self.icons.import_custom_avatar(image) {
                Ok(key) => self.set_session_avatar(&id, model::SessionAvatar::Custom(key), ctx),
                Err(_) => {
                    self.avatar_picker.error = Some(
                        tr(
                            ctx,
                            "无法保存自定义头像。",
                            "Could not save the custom avatar.",
                        )
                        .into(),
                    );
                }
            }
        }
        self.receive_events(ctx);
        self.project_view.poll_editors(ctx, &mut self.project_files);
        self.poll_control(ctx);
        self.gateway
            .tick(&mut self.sessions, ctx, self.bridge.as_ref());
        if self.closing.is_some() {
            return;
        }
        self.receive_floating_actions(ctx);
        let active_index = self
            .sessions
            .iter()
            .position(|s| Some(&s.spec.id) == self.active.as_ref());
        if let Some(index) = active_index {
            self.poll_directory_picker(index, ctx);
        }
        let active_directory = active_index
            .map(|index| &self.sessions[index])
            .filter(|s| s.directory_issue.is_none())
            .map(|s| s.spec.directory.as_path());
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        let was_document_active = self.project_view.document_active();
        let had_diff = self.git.as_ref().is_some_and(|g| g.patch.is_some());
        if let Some(git) = &mut self.git {
            if git.set_directory(active_directory) {
                self.git_view.reset();
            } else if focused && !self.git_focused {
                git.refresh_if_needed();
            }
            git.poll();
        }
        let session_changed = self.project_session != self.active;
        let had_document = self.project_files.file.is_some();
        if session_changed {
            self.project_files.set_root(None);
            self.project_session = self.active.clone();
        }
        let project_root = self
            .git
            .as_ref()
            .and_then(|g| g.snapshot.as_ref())
            .map(|s| s.root.clone())
            .or_else(|| {
                if self.git.as_ref().is_some_and(|g| g.loading) && !session_changed {
                    self.project_files
                        .root
                        .as_ref()
                        .filter(|root| active_directory.is_some_and(|cwd| cwd.starts_with(root)))
                        .cloned()
                } else {
                    None
                }
            })
            .or_else(|| active_directory.map(std::path::Path::to_owned));
        let root_changed = self.project_files.set_root(project_root.as_deref());
        if session_changed {
            self.project_view.release_document(ctx);
        } else if root_changed {
            self.project_view.release_project(ctx);
        }
        self.project_files.poll();
        self.project_view
            .update_documents(&mut self.project_files, self.git.as_mut());
        if focused && !self.git_focused && !root_changed {
            self.project_files
                .refresh_on_focus(self.preferences.project_files_open);
        }
        if self.preferences.project_files_open {
            self.project_files
                .ensure_directory(std::path::Path::new(""));
        }
        if had_document != self.project_files.file.is_some()
            || was_document_active != self.project_view.document_active()
        {
            self.sync_visibility();
        }
        self.git_focused = focused;
        if had_diff != self.git.as_ref().is_some_and(|g| g.patch.is_some()) {
            self.sync_visibility();
        }
        if self
            .preferences_save_at
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.preferences_save_at = None;
            self.dirty = true;
        }
        self.manage_floating(ctx);
        self.persist();
    }
    fn receive_floating_actions(&mut self, ctx: &egui::Context) {
        let zoom_changed = self
            .floating_zoom
            .is_some_and(|old| old != self.preferences.floating_scale);
        for action in self.floating.actions() {
            // An old child-frame position can be queued while the point scale changes.
            if zoom_changed && matches!(action, ai_terminal::floating::Action::Position(_)) {
                continue;
            }
            self.floating_action(action, ctx);
        }
    }

    fn manage_floating(&mut self, ctx: &egui::Context) {
        use ai_terminal::floating::{Item, Snapshot};
        let zoom = self.preferences.floating_scale;
        self.floating.set_scale(ctx, zoom);
        self.floating
            .set_opacity(ctx, self.preferences.floating_opacity);
        self.floating
            .set_border(ctx, self.preferences.floating_border);
        let zoom_changed = self.floating_zoom.is_some_and(|old| old != zoom);
        let snapshot = Snapshot {
            groups: self.groups.clone(),
            items: self
                .sessions
                .iter()
                .map(|s| Item {
                    id: s.spec.id.clone(),
                    name: s.spec.name.clone(),
                    agent: s.display_agent(),
                    avatar: s.avatar,
                    color: s.spec.color,
                    activity: s.status.activity,
                    unread: s.status.unread,
                    question_unread: s.status.question_unread,
                })
                .collect(),
            active: self.active.clone(),
            locale: i18n::locale(ctx),
        };
        let count = snapshot.entry_count();
        let visible = self.preferences.floating_enabled && count > 0;
        let migrate_position = self.preferences.floating_enabled
            && self.preferences.floating_position_pixels.is_none()
            && self.preferences.floating_position.is_some();
        if migrate_position
            || visible && (self.floating_session_count != Some(count) || zoom_changed)
        {
            // Older workspaces stored egui points. Migrate once using the main viewport scale.
            let saved = self.preferences.floating_position_pixels.or_else(|| {
                self.preferences.floating_position.map(|p| {
                    let scale = ctx.pixels_per_point();
                    [p[0] * scale, p[1] * scale]
                })
            });
            let position =
                Some(ai_terminal::floating::centered_geometry_at_scale(ctx, count, saved, zoom).0);
            if self.preferences.floating_position_pixels != position {
                self.preferences.floating_position_pixels = position;
                self.preferences_changed(ctx);
            }
        }
        if visible {
            self.floating.update(snapshot, ctx);
            self.floating
                .show(ctx, self.preferences.floating_position_pixels);
        } else {
            self.floating.dismiss(ctx);
        }
        self.floating_session_count = visible.then_some(count);
        self.floating_zoom = visible.then_some(zoom);
        if visible && let Some(position) = self.control_floating_position.take() {
            self.preferences.floating_position_pixels = Some(position);
            self.floating.reposition(ctx, position);
        }
    }
    fn floating_action(&mut self, action: ai_terminal::floating::Action, ctx: &egui::Context) {
        use ai_terminal::floating::Action;
        match action {
            Action::Activate(id) => {
                // Avatars target the main terminal. Sidebar navigation still restores the last tab.
                if self.active.as_ref() == Some(&id) {
                    self.project_view.select_session_tab(
                        ctx,
                        &mut self.project_files,
                        self.git.as_mut(),
                    );
                } else if let Some(tabs) = self
                    .sessions
                    .iter_mut()
                    .find(|session| session.spec.id == id)
                    .and_then(|session| session.document_tabs.as_mut())
                {
                    tabs.select_session();
                }
                self.activate(id, ctx);
            }
            Action::Disable => {
                self.preferences.floating_enabled = false;
                self.preferences_changed(ctx);
            }
            Action::Position(position)
                if position.iter().all(|v| v.is_finite())
                    && self.preferences.floating_position_pixels != Some(position) =>
            {
                self.preferences.floating_position_pixels = Some(position);
                self.preferences_changed(ctx);
            }
            _ => {}
        }
    }
    fn receive_events(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        let main_viewed = focused && self.project_view.active_terminal().is_none();
        let question_viewed = main_viewed && self.terminal_surface_visible();
        let mut git_prompt = false;
        if let Some(bridge) = &self.bridge {
            for event in bridge.receiver.try_iter().take(256) {
                let Some(session) = self
                    .sessions
                    .iter_mut()
                    .find(|s| s.spec.id == event.local_id)
                else {
                    continue;
                };
                if session.generation != event.generation
                    || session.backend.is_none()
                    || session.seen.contains(&event.event_id)
                {
                    continue;
                }
                let viewing = main_viewed && self.active.as_deref() == Some(&session.spec.id);
                if session.event(&event, viewing) {
                    self.gateway.observe(session, Some(&event));
                    self.dirty |= session.adopt_hook_title(&event);
                    session.request_session_title(&event, &mut self.session_titles);
                    session.last_event = Some(Instant::now());
                    if session.status.session_id.is_some()
                        && session.spec.agent_session_id != session.status.session_id
                    {
                        session.spec.agent_session_id = session.status.session_id.clone();
                        self.dirty = true;
                    }
                    if session.seen.len() >= 128 {
                        session.seen.pop_front();
                    }
                    session.seen.push_back(event.event_id);
                }
            }
        }
        let mut exited_terminals = Vec::new();
        for (terminal_id, event) in self.pty_receiver.try_iter().take(256) {
            let Some(session) = self
                .sessions
                .iter_mut()
                .find(|s| s.terminal_id == terminal_id)
            else {
                // No shell title or Agent state from a manual tab belongs to its parent.
                if matches!(event, PtyEvent::Exit) {
                    exited_terminals.push(terminal_id);
                }
                continue;
            };
            match event {
                PtyEvent::Title(title) if title.starts_with(egui_term::CODEX_PROGRAM_EVENT) => {
                    let viewing = main_viewed && self.active.as_deref() == Some(&session.spec.id);
                    if let Some(backend) = &session.backend {
                        let (states, terminal_title) = backend.take_program_update(&title);
                        for state in states {
                            session.program_event(state, viewing);
                            self.gateway.observe(session, None);
                        }
                        if let Some((app, title)) = terminal_title {
                            self.dirty |= session.adopt_terminal_title(app, &title);
                            if app == egui_term::ProgramApp::Codex {
                                self.gateway.observe(session, None);
                            }
                        }
                    }
                }
                PtyEvent::Title(title) if title.starts_with(egui_term::CODEX_ATTENTION_EVENT) => {
                    if session.detected_agent == Some(Agent::Codex)
                        && let Some(question) = session
                            .backend
                            .as_ref()
                            .and_then(|b| b.take_codex_attention(&title))
                    {
                        let viewing =
                            question_viewed && self.active.as_deref() == Some(&session.spec.id);
                        session
                            .status
                            .codex_attention_when_viewing(question, viewing);
                    }
                }
                PtyEvent::Title(title) if session.spec.agent.is_shell() => {
                    session.prune_shells();
                    if let Some(path) =
                        ai_terminal::shell::directory_from_title(&title, &session.generation)
                    {
                        git_prompt |= self.active.as_deref() == Some(&session.spec.id);
                        if (session.status.native_lifecycle && session.invocation.is_none())
                            || session.agent_process.as_ref().is_some_and(|p| p.exited())
                        {
                            session.agent_ended();
                        }
                        if session.spec.directory != path {
                            session.spec.directory = path.clone();
                            self.dirty = true;
                        }
                        if self.active.as_deref() == Some(&session.spec.id)
                            && self.last_directory.as_ref() != Some(&path)
                        {
                            self.last_directory = Some(path);
                            self.dirty = true;
                        }
                    }
                }
                PtyEvent::ChildExit(status) => {
                    if !status.success() {
                        session.error = Some(format!(
                            "{}: {status}",
                            tr(ctx, "会话进程已退出", "Session process exited")
                        ));
                    }
                }
                PtyEvent::Exit => {
                    session.shells.clear();
                    session.agent_ended();
                    session.status.activity = if session.error.is_some() {
                        session.status.unread =
                            !(main_viewed && self.active.as_deref() == Some(&session.spec.id));
                        Activity::Failed
                    } else {
                        Activity::Exited
                    };
                    session.backend.take();
                    session.job.take();
                }
                PtyEvent::Bell => {} // Agent lifecycle events own status; terminal bells are not completion.
                _ => {}
            }
        }
        for id in exited_terminals {
            self.remove_manual(id, ctx);
        }
        for (target, title) in self.session_titles.titles() {
            if let Some(session) = self
                .sessions
                .iter_mut()
                .find(|s| s.spec.id == target.local_id)
            {
                self.dirty |= session.adopt_lookup_title(&target, &title);
            }
        }
        if git_prompt && let Some(git) = &mut self.git {
            git.refresh_if_needed();
        }
        if main_viewed
            && let Some(session) = self
                .sessions
                .iter_mut()
                .find(|s| Some(&s.spec.id) == self.active.as_ref())
        {
            session.status.unread = false;
            if question_viewed {
                session.status.question_unread = false;
            }
        }
    }
    fn clear_disabled_image_previews(&mut self) {
        if !self.preferences.pasted_image_preview {
            for session in &mut self.sessions {
                session.pasted_images.clear();
            }
        }
    }
    fn preferences_changed(&mut self, ctx: &egui::Context) {
        self.preferences_save_at = Some(Instant::now() + Duration::from_millis(400));
        ctx.request_repaint_after(Duration::from_millis(420));
    }
    fn set_ui_scale(&mut self, scale: f32, ctx: &egui::Context) {
        if self.preferences.ui_scale != scale {
            self.preferences.ui_scale = scale;
            ctx.set_zoom_factor(scale);
            self.preferences_changed(ctx);
        }
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if self.preferences.sidebar_hidden {
            self.sidebar_right = ui.cursor().min.x;
            return;
        }
        let locale = i18n::locale(ui.ctx());
        let entries: Vec<_> = self
            .sessions
            .iter()
            .map(|s| ai_terminal::sidebar::Entry {
                id: &s.spec.id,
                name: &s.spec.name,
                directory: &s.spec.directory,
                agent: s.display_agent(),
                avatar: s.avatar,
                color: s.spec.color,
                activity: s.status.activity,
                unread: s.status.unread,
                question_unread: s.status.question_unread,
                remote: self.gateway.channels_for(s),
                hint: format!(
                    "{}{}{}",
                    if s.backend.is_some() || s.status.activity != Activity::Unknown {
                        i18n::activity(locale, s.status.activity)
                    } else {
                        ""
                    },
                    s.last_event
                        .map(|t| format!(
                            " · {} {} · {} {}",
                            locale.text("最近事件", "Last event"),
                            s.status.last_event.as_deref().unwrap_or(""),
                            t.elapsed().as_secs(),
                            locale.text("秒前", "seconds ago")
                        ))
                        .unwrap_or_default(),
                    if s.status.question_unread {
                        locale.text(" · 有未查看的提问", " · Unread question")
                    } else {
                        ""
                    }
                ),
            })
            .collect();
        let actions = ai_terminal::sidebar::show_with_groups(
            ui,
            &entries,
            self.active.as_deref(),
            self.preferences.sidebar_collapsed,
            self.preferences.sidebar_width,
            &self.icons,
            &self.groups,
        );
        self.sidebar_right = ui.cursor().min.x;
        let ctx = ui.ctx();
        if actions.settings {
            self.settings_open = !self.settings_open;
        }
        if actions.search {
            self.search.begin();
        }
        if let Some(shell) = actions.create {
            self.new_shell(shell, ctx);
        }
        if let Some(width) = actions.resize_width {
            self.preferences.sidebar_width = width;
        }
        if actions.toggle {
            self.preferences.sidebar_collapsed = !self.preferences.sidebar_collapsed;
            self.terminal_focus_pending = true;
        }
        if actions.hide {
            self.preferences.sidebar_hidden = true;
            self.terminal_focus_pending = true;
        }
        if actions.hide || actions.toggle || actions.resize_width.is_some() {
            self.preferences_changed(ctx);
        }
        if let Some(id) = actions.select {
            self.activate(id, ctx);
        }
        if let Some(action) = actions.group {
            self.group_action(action, ctx);
        }
        if let Some((id, avatar)) = actions.avatar {
            self.set_session_avatar(&id, avatar, ctx);
        }
        if let Some(id) = actions.upload_avatar
            && !self.load_failed
        {
            self.avatar_picker.open(id, ctx);
        }
        if !self.load_failed
            && let Some(key) = actions.delete_avatar
        {
            self.delete_avatar = Some(key);
        }
        if let Some((id, color)) = actions.color {
            self.set_session_color(&id, color);
        }
        if actions.gateway {
            self.gateway
                .manage(ai_terminal::sidebar::RemoteChannel::Wechat);
        }
        if let Some((id, channel)) = actions.remote_chat
            && let Some(session) = self.sessions.iter().find(|s| s.spec.id == id)
        {
            self.gateway.select(session, channel);
        }
        if let Some(id) = actions.rename
            && let Some(session) = self.sessions.iter().find(|s| s.spec.id == id)
        {
            self.rename_text = session.spec.name.clone();
            self.rename = Some(id);
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("session-rename-input")));
        }
        if actions.close.is_some() {
            self.close_session = actions.close;
        }
        if let Some((from, to, after)) = actions.reorder
            && let Some(source) = self.sessions.iter().position(|s| s.spec.id == from)
            && let Some(target) = self.sessions.iter().position(|s| s.spec.id == to)
            && model::reorder(&mut self.sessions, source, target, after)
        {
            self.dirty = true;
        }
    }
    fn set_session_avatar(&mut self, id: &str, avatar: model::SessionAvatar, ctx: &egui::Context) {
        if let Some(session) = self.sessions.iter_mut().find(|s| s.spec.id == id)
            && session.avatar != avatar
        {
            session.avatar = avatar;
            self.dirty = true;
            ctx.request_repaint();
        }
    }
    fn remove_custom_avatar(&mut self, key: uuid::Uuid, ctx: &egui::Context) {
        if self.icons.remove_custom_avatar(key).is_err() {
            self.avatar_picker.error = Some(
                tr(
                    ctx,
                    "无法删除自定义头像。",
                    "Could not delete the custom avatar.",
                )
                .into(),
            );
            return;
        }
        for session in &mut self.sessions {
            if session.avatar == model::SessionAvatar::Custom(key) {
                session.avatar = model::SessionAvatar::Agent;
                self.dirty = true;
            }
        }
        self.persist();
        ctx.request_repaint();
    }
    fn set_session_color(&mut self, id: &str, color: Option<model::SessionColor>) {
        if let Some(session) = self.sessions.iter_mut().find(|s| s.spec.id == id)
            && session.spec.color != color
        {
            session.spec.color = color;
            self.dirty = true;
        }
    }
    fn group_action(&mut self, action: ai_terminal::sidebar::GroupAction, ctx: &egui::Context) {
        use ai_terminal::sidebar::GroupAction;
        match action {
            GroupAction::Create(id) if self.sessions.iter().any(|s| s.spec.id == id) => {
                self.group_name.clear();
                self.group_edit = Some((true, id));
            }
            GroupAction::Rename(id) => {
                if let Some(group) = self.groups.iter().find(|g| g.id == id) {
                    self.group_name = group.name.clone();
                    self.group_edit = Some((false, id));
                }
            }
            GroupAction::Assign(id, target) => {
                if self.sessions.iter().any(|s| s.spec.id == id) {
                    self.dirty |= model::assign_group(&mut self.groups, &id, target.as_deref());
                }
            }
            GroupAction::Dissolve(id) => {
                let count = self.groups.len();
                self.groups.retain(|g| g.id != id);
                self.dirty |= count != self.groups.len();
            }
            _ => {}
        }
        if self.group_edit.is_some() {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("group-name-input")));
        }
    }
    fn restore_sidebar_button(ui: &mut egui::Ui) -> bool {
        // Put the left padding of the full hit target in the workspace gutter.
        let gutter = ui.available_rect_before_wrap().left() - ui.ctx().content_rect().left();
        let inset = ((chrome::CONTROL - chrome::SIDEBAR_ICON_WIDTH) * 0.5).min(gutter.max(0.));
        let (slot, _) = ui.allocate_exact_size(
            egui::vec2(chrome::CONTROL - inset, chrome::CONTROL),
            egui::Sense::hover(),
        );
        chrome::icon_at(
            ui,
            slot.with_min_x(slot.left() - inset),
            egui::Id::new("sidebar-restore"),
            chrome::ActionIcon::Expand,
            tr(ui.ctx(), "显示会话面板", "Show sidebar"),
        )
        .clicked()
    }

    fn terminal(&mut self, ui: &mut egui::Ui) {
        self.terminal_rect = None;
        let ctx = ui.ctx().clone();
        let selected = self
            .sessions
            .iter()
            .position(|s| Some(&s.spec.id) == self.active.as_ref());
        let mut fallback = None;
        // egui hit rectangles include both edges. Give the right divider
        // ownership of its boundary pixel, even next to a live scrollbar.
        let divider = if ui.available_rect_before_wrap().right() < ui.ctx().content_rect().right() {
            (1.0 / ui.pixels_per_point()).min(1.0)
        } else {
            0.0
        };
        let mut restore_sidebar = false;
        let document = self.project_view.document_active();
        let manual = self.project_view.active_terminal();
        let tabs = self.project_view.has_documents();
        let surface = if document {
            ai_terminal::chrome::DOCUMENT_BG
        } else {
            BG
        };
        let workspace_margin = egui::Margin::same(chrome::WORKSPACE_INSET);
        // File tabs and scrollbars reach the pane edges. Keep the session header
        // inset independently, including when the terminal owns its right gutter.
        let terminal = selected.is_some_and(|index| self.sessions[index].backend.is_some());
        let margin = egui::Margin {
            left: if tabs { 0 } else { workspace_margin.left },
            bottom: if document { 0 } else { workspace_margin.bottom },
            right: if tabs || terminal {
                0
            } else {
                workspace_margin.right
            },
            ..workspace_margin
        };
        let header_margin = egui::Margin {
            left: workspace_margin.left - margin.left,
            right: workspace_margin.right - margin.right,
            ..egui::Margin::ZERO
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(surface).inner_margin(margin))
            .show(ui, |ui| {
                if divider > 0.0 {
                    ui.shrink_clip_rect(ui.clip_rect().with_max_x(ui.clip_rect().right() - divider));
                }
                let Some(index) = selected else {
                    let update = self.updater.as_mut().filter(|u| u.offer.is_some());
                    let linked = self.gateway.online();
                    if self.preferences.sidebar_hidden || linked || update.is_some() {
                        ui.horizontal(|ui| {
                            if self.preferences.sidebar_hidden {
                                restore_sidebar = Self::restore_sidebar_button(ui);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if let Some(updater) = update {
                                    update_ui::button(ui, updater, 0, 0);
                                }
                                if linked {
                                    self.gateway.status_button(ui);
                                }
                            });
                        });
                    }
                    if self.project_view.document_active()
                        && self.project_view.document(ui, &mut self.project_files, self.git.as_mut())
                    {
                        return;
                    }
                    if let Some(shell) = empty_terminal(ui) {
                        self.new_shell(shell, &ctx);
                    }
                    return;
                };
                let editor_focus = self.rename.is_none()
                    && self.group_edit.is_none()
                    && self.close_session.is_none()
                    && self.close_terminal.is_none()
                    && self.script_prompt.is_none()
                    && self.delete_avatar.is_none()
                    && !self.confirm_exit
                    && !self.confirm_file_exit
                    && !self.settings_open
                    && !self.gateway.open
                    && !self.search.open
                    && !self.diagnostics.open
                    && !ai_terminal::project_ui::search_has_focus(&ctx)
                    && !egui::Popup::is_any_open(&ctx);
                let session = &self.sessions[index];
                let was_git_open = self.preferences.git_panel_open;
                let was_files_open = self.preferences.project_files_open;
                let mut header = |ui: &mut egui::Ui| ai_terminal::git_ui::session_header(ui, ai_terminal::git_ui::Header {
                    name: &session.spec.name,
                    directory: &session.spec.directory,
                    scale: self.preferences.ui_scale,
                    connection: (session.backend.is_some() && !session.display_agent().is_shell()).then_some((session.display_agent(), &session.status)),
                }, self.git.as_ref(), &mut self.preferences.git_panel_open, &mut self.preferences.project_files_open, self.project_files.root.as_deref(), &session.spec.id);
                let live = self.sessions.iter().filter(|s| s.has_live_terminals()).count();
                let busy = self.sessions.iter().filter(|s| s.backend.is_some() && matches!(s.status.activity, Activity::Working | Activity::Waiting)).count();
                let header_actions = egui::Frame::new().inner_margin(header_margin).show(ui, |ui| {
                    let update = self.updater.as_mut().filter(|updater| updater.offer.is_some());
                    let linked = self.gateway.online();
                    if self.preferences.sidebar_hidden || linked || update.is_some() {
                        ui.horizontal(|ui| {
                            if self.preferences.sidebar_hidden {
                                restore_sidebar = Self::restore_sidebar_button(ui);
                            }
                            let gap = ui.spacing().item_spacing.x;
                            let action_width = if linked { 64.0 + gap } else { 0.0 }
                                + if update.is_some() { chrome::CONTROL + gap } else { 0.0 };
                            let header_width = (ui.available_width() - action_width).max(0.0);
                            let actions = ui.allocate_ui_with_layout(
                                egui::vec2(header_width, ai_terminal::chrome::CONTROL),
                                egui::Layout::top_down(egui::Align::Min),
                                header,
                            ).inner;
                            if linked {
                                self.gateway.status_button(ui);
                            }
                            if let Some(updater) = update {
                                update_ui::button(ui, updater, live, busy);
                            }
                            actions
                        }).inner
                    } else {
                        header(ui)
                    }
                }).inner;
                let focus = editor_focus && self.updater.as_ref().is_none_or(|updater| !updater.open);
                if !was_git_open && self.preferences.git_panel_open {self.preferences.project_files_open=false;}
                if was_git_open != self.preferences.git_panel_open || was_files_open != self.preferences.project_files_open {
                    if self.preferences.git_panel_open && let Some(git) = &mut self.git { git.refresh_if_needed(); }
                    self.preferences_changed(&ctx);
                    ctx.request_repaint();
                }
                ui.add_space(if tabs { chrome::TAB_GAP } else { 8.0 });
                if header_actions.reset_scale {
                    self.set_ui_scale(1.0, &ctx);
                    self.terminal_focus_pending = true;
                }
                if let Some(error) = &self.sessions[index].terminal_error
                    && ui.horizontal_wrapped(|ui| {
                        ui.colored_label(YELLOW, error);
                        ui.small_button(tr(&ctx, "关闭", "Dismiss")).clicked()
                    }).inner {
                    self.sessions[index].terminal_error = None;
                }
                let session = &self.sessions[index];
                let occupied = self.project_view.workspace(
                    ui, &mut self.project_files, self.git.as_mut(),
                    Some(ai_terminal::project_ui::SessionTab {
                        id: &session.spec.id,
                        name: &session.spec.name,
                        agent: session.display_agent(),
                        avatar: session.avatar,
                        icons: &self.icons,
                    }),
                );
                if header_actions.new_web {
                    self.open_web_tab(index, None, &ctx);
                } else if let Some(shell) = header_actions.new_terminal {
                    self.terminal_action(index, ai_terminal::project_ui::TerminalAction::New(shell), &ctx);
                } else if let Some(action) = self.project_view.take_terminal_action() {
                    self.terminal_action(index, action, &ctx);
                }
                let selected_terminal = self.project_view.active_terminal();
                if tabs != self.project_view.has_documents() || document != self.project_view.document_active() || manual != selected_terminal {
                    self.sync_visibility();
                    self.terminal_focus_pending = !self.project_view.document_active();
                    ctx.request_discard("Switched workspace tabs");
                }
                if occupied {
                    return;
                }
                // Only the tab strip runs edge-to-edge. Preserve the terminal
                // grid's horizontal insets when returning from a document.
                let mut rect = ui.available_rect_before_wrap();
                rect.min.x += f32::from(header_margin.left);
                let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt("terminal-body").max_rect(rect));
                if let Some(id) = selected_terminal {
                    self.manual_view(ui, index, id, focus && self.close_terminal.is_none(), divider);
                    return;
                }
                if self.sessions[index].directory_issue.is_some() {
                    self.directory_recovery_ui(ui, index);
                    return;
                }
                let session = &mut self.sessions[index];
                if let Some(error) = &session.error {
                    ui.colored_label(YELLOW, error);
                    if let Some(shell) = session.fallback_shell {
                        ui.add_space(8.0);
                        if ui.button(format!("{} {}", tr(&ctx, "改用", "Use"), shell.label())).clicked() {
                            fallback = Some((index, shell));
                        }
                        ui.hyperlink_to("Git for Windows", "https://gitforwindows.org/");
                    }
                }
                let agent = session.display_agent();
                let coding_cli = !agent.is_shell();
                if let Some(backend) = &mut session.backend {
                    let previews_enabled = coding_cli && self.preferences.pasted_image_preview;
                    let previews = &mut session.pasted_images;
                    // Reserve the strip only when it contains images. The first paste
                    // requests another frame; disabled mode retains identical geometry.
                    let show_previews = previews_enabled && previews.has_visible()
                        && ui.available_height() > ai_terminal::pasted_images::ROW_HEIGHT + 80.0;
                    previews.set_layout_reserved(show_previews);
                    let mut size = ui.available_size();
                    size.x = (size.x - divider).max(0.0);
                    if show_previews {
                        size.y -= ai_terminal::pasted_images::ROW_HEIGHT;
                    }
                    let focus = focus && !(show_previews && previews.expanded());
                    let mut observer = |content: &egui_term::RenderableContent, source: egui_term::ImagePasteSource<'_>| {
                        previews.observe_paste(&ctx, agent, content, source);
                    };
                    let mut link = None;
                    let mut view = TerminalView::new(ui, backend)
                        .capture_path_link(&mut link)
                        .set_native_image_paste(coding_cli)
                        .set_native_image_ctrl_v(agent == Agent::ZCode)
                        .set_drag_selection(coding_cli)
                        .set_theme(self.theme.clone())
                        .set_font(self.font.clone())
                        .set_snapshot_only(self.confirm_exit || self.confirm_file_exit)
                        .set_focus(focus)
                        .request_focus(focus && std::mem::take(&mut self.terminal_focus_pending))
                        .set_size(size);
                    if previews_enabled {
                        view = view.observe_image_paste(&mut observer);
                    }
                    self.terminal_rect = Some(ui.add(view).rect);
                    if previews_enabled && !self.confirm_exit && !self.confirm_file_exit {
                        let was_expanded = previews.expanded();
                        previews.reconcile(&ctx, agent, backend.last_content());
                        if was_expanded && !previews.expanded() {
                            self.terminal_focus_pending = true;
                        }
                    }
                    if show_previews {
                        previews.show(ui);
                        if previews.show_expanded(&ctx) || !previews.has_visible() {
                            self.terminal_focus_pending = true;
                        }
                    }
                    if let Some(path) = link {
                        let directory = session.spec.directory.clone();
                        self.open_terminal_link(index, &directory, &path, &ctx);
                    }
                } else if session.error.is_none() {
                    ui.label(
                        RichText::new(
                            tr(&ctx,"终端已退出。点击左侧会话重新打开，或按 Ctrl＋Shift＋N 新建终端。","Terminal exited. Select it in the sidebar to reopen, or press Ctrl+Shift+N for a new terminal."),
                        )
                        .color(MUTED),
                    );
                }
            });
        if restore_sidebar {
            self.preferences.sidebar_hidden = false;
            self.terminal_focus_pending = true;
            self.preferences_changed(&ctx);
            ctx.request_repaint();
        }
        if let Some((index, shell)) = fallback {
            self.use_fallback_shell(index, shell, &ctx);
        }
    }
    fn use_fallback_shell(&mut self, index: usize, shell: Agent, ctx: &egui::Context) {
        let session = &mut self.sessions[index];
        if session.backend.is_some() || session.fallback_shell != Some(shell) {
            return;
        }
        if matches!(session.spec.name.as_str(), "Bash" | "Git Bash") {
            session.spec.name = shell.label().into();
        }
        session.spec.agent = shell;
        session.fallback_shell = None;
        session.error = None;
        self.dirty = true;
        self.start_session(index, ctx);
    }
    fn new_shell(&mut self, shell: Agent, ctx: &egui::Context) {
        if !shell.is_shell() {
            return;
        }
        let active = self
            .sessions
            .iter()
            .find(|s| Some(&s.spec.id) == self.active.as_ref())
            .map(|s| s.spec.directory.as_path());
        let directory = model::default_directory(active, self.last_directory.as_deref());
        let spec = SessionSpec {
            id: uuid::Uuid::new_v4().to_string(),
            name: shell.label().into(),
            directory: directory.clone(),
            agent: shell,
            agent_session_id: None,
            color: None,
        };
        let id = spec.id.clone();
        let mut session = Session::new(spec);
        session.unnamed = true;
        self.sessions.push(session);
        self.last_directory = Some(directory);
        self.dirty = true;
        self.activate(id, ctx);
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.confirm_file_exit {
            use ai_terminal::project_ui::ExitSaveStatus;
            match self
                .project_view
                .confirm_exit_edits(ctx, &self.project_files)
            {
                ExitSaveStatus::Pending => {}
                ExitSaveStatus::Ready => {
                    self.confirm_file_exit = false;
                    self.start_shutdown(ctx);
                }
                ExitSaveStatus::Cancelled => {
                    self.cancel_reload();
                    self.confirm_file_exit = false;
                    if let Some(updater) = &mut self.updater {
                        updater.cancel_shutdown();
                    }
                    self.terminal_focus_pending = true;
                    self.sync_visibility();
                    ctx.request_repaint();
                }
            }
            return;
        }
        if self.script_prompt.is_some() && !self.confirm_exit {
            self.show_script_prompt(ctx);
            return;
        }
        if let Some((create, id)) = self.group_edit.clone() {
            let mut open = true;
            let done = ai_terminal::dialogs::name_input(
                ctx,
                &mut open,
                &mut self.group_name,
                "group-name",
                if create {
                    tr(ctx, "新建分组", "New group")
                } else {
                    tr(ctx, "重命名分组", "Rename group")
                },
                tr(ctx, "分组名称", "Group name"),
            );
            if done {
                let name = self.group_name.trim().to_owned();
                if create && self.sessions.iter().any(|s| s.spec.id == id) {
                    model::assign_group(&mut self.groups, &id, None);
                    self.groups.push(model::SessionGroup {
                        id: uuid::Uuid::new_v4().to_string(),
                        name,
                        members: vec![id],
                    });
                    self.dirty = true;
                } else if !create && let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                    group.name = name;
                    self.dirty = true;
                }
            }
            if done || !open {
                self.group_edit = None;
                self.terminal_focus_pending = true;
            }
        }
        let previous_font = self.preferences.terminal_font;
        let previous_image_preview = self.preferences.pasted_image_preview;
        if ai_terminal::settings::show_with_diagnostics(
            ctx,
            &mut self.settings_open,
            &mut self.preferences,
            Some(&mut self.diagnostics.open),
        ) {
            if previous_image_preview != self.preferences.pasted_image_preview {
                self.clear_disabled_image_previews();
            }
            apply_interface_preferences(ctx, &self.preferences, self.preview_launch.as_ref());
            if previous_font != self.preferences.terminal_font {
                let actual =
                    ai_terminal::appearance::set_terminal_font(ctx, self.preferences.terminal_font);
                self.font = ai_terminal::appearance::terminal_font_for(actual, 14.0);
            }
            self.preferences_changed(ctx);
            ctx.request_repaint();
        }
        if self.diagnostics.open {
            self.settings_open = false;
            self.show_diagnostics(ctx);
        }
        if self.search.open {
            let entries = self
                .sessions
                .iter()
                .map(|s| ai_terminal::session_search::Entry {
                    id: &s.spec.id,
                    name: &s.spec.name,
                    project: s
                        .spec
                        .directory
                        .file_name()
                        .and_then(|p| p.to_str())
                        .unwrap_or(""),
                    group: model::session_group(&self.groups, &s.spec.id)
                        .map_or("", |g| g.name.as_str()),
                    agent: s.display_agent(),
                    activity: s.status.activity,
                    live: s.backend.is_some(),
                    unread: s.status.unread,
                    question: s.status.question_unread,
                })
                .collect::<Vec<_>>();
            let chosen = self.search.show(ctx, &entries);
            if let Some(id) = chosen {
                self.activate(id, ctx);
            } else if !self.search.open {
                self.terminal_focus_pending = true;
            }
        }
        if let Some(id) = self.rename.clone() {
            let mut open = true;
            let done = ai_terminal::dialogs::rename(ctx, &mut open, &mut self.rename_text);
            if done {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.spec.id == id) {
                    s.spec.name = self.rename_text.trim().into();
                    s.unnamed = false;
                }
                self.dirty = true;
                self.rename = None;
                self.terminal_focus_pending = true;
            }
            if !open {
                self.rename = None;
                self.terminal_focus_pending = true;
            }
        }
        if let Some(key) = self.delete_avatar {
            let choice = ai_terminal::dialogs::confirm(
                ctx,
                "delete-custom-avatar",
                tr(ctx, "删除自定义头像？", "Delete custom avatar?"),
                tr(
                    ctx,
                    "使用此头像的会话将恢复为 Agent 图标。",
                    "Sessions using this avatar will return to their agent icon.",
                ),
                ai_terminal::dialogs::ActionLabel::Danger(tr(ctx, "删除", "Delete")),
            );
            if let Some(confirmed) = choice {
                self.delete_avatar = None;
                if confirmed {
                    self.remove_custom_avatar(key, ctx);
                }
            }
        }
        self.confirm_manual_close(ctx);
        if let Some(id) = self.close_session.clone() {
            let choice = ai_terminal::dialogs::confirm(
                ctx,
                "close-session-confirm",
                tr(ctx, "关闭会话？", "Close session?"),
                tr(
                    ctx,
                    "主会话及其所有终端标签中的进程将结束，对话历史仍由 Agent 保留。",
                    "The main session and all its terminal tabs will stop. The agent keeps the conversation history.",
                ),
                ai_terminal::dialogs::ActionLabel::Danger(tr(ctx, "关闭会话", "Close session")),
            );
            if choice == Some(true) {
                if let Some(index) = self.sessions.iter().position(|s| s.spec.id == id) {
                    self.sessions[index].shutdown();
                    self.sessions.remove(index);
                    model::assign_group(&mut self.groups, &id, None);
                }
                if self.active.as_deref() == Some(&id) {
                    if let Some(next) = self.sessions.first().map(|s| s.spec.id.clone()) {
                        self.activate(next, ctx);
                    } else {
                        self.clear_project_preview(ctx);
                        self.active = None;
                    }
                }
                self.close_session = None;
                self.dirty = true;
                self.sync_visibility();
            }
            if choice == Some(false) {
                self.close_session = None;
            }
        }
        if self.confirm_exit {
            let choice = if self.reload_pending() {
                ai_terminal::dialogs::confirm(
                    ctx,
                    "preview-reload",
                    tr(ctx, "更新预览版？", "Update preview?"),
                    tr(
                        ctx,
                        "重启将结束预览中的终端进程。新版会尝试重连 IM，需重新选择转发会话。",
                        "Restarting stops the preview terminals. The new build will try to reconnect IM. Select forwarding targets again.",
                    ),
                    ai_terminal::dialogs::ActionLabel::Primary(tr(ctx, "重启更新", "Restart")),
                )
            } else {
                ai_terminal::dialogs::confirm(
                    ctx,
                    "quit-confirm",
                    tr(ctx, "退出 ai-terminal？", "Quit ai-terminal?"),
                    tr(
                        ctx,
                        "所有会话和终端标签中的进程将结束。下次可以恢复对话历史。",
                        "All sessions and their terminal tabs will stop. You can resume conversations next time.",
                    ),
                    ai_terminal::dialogs::ActionLabel::Danger(tr(ctx, "退出", "Quit")),
                )
            };
            if choice == Some(true) {
                self.begin_shutdown(ctx);
            }
            if choice == Some(false) {
                self.cancel_reload();
                self.confirm_exit = false;
                self.terminal_focus_pending = true;
                self.sync_visibility();
                ctx.request_repaint();
            }
        }
    }
    fn smoke_step(&mut self, ctx: &egui::Context) {
        if self.idle_benchmark {
            let elapsed = self.started.elapsed();
            if self.frames == 1 {
                let _ = std::fs::create_dir_all(&self.directory);
                let _ = std::fs::write(self.directory.join("ready.json"), b"{}");
            }
            if elapsed >= Duration::from_secs(8) {
                let report = serde_json::json!({"manager_resident_bytes":crate::platform::resident_bytes(),"frames":self.frames,"ui_cpu_micros":self.ui_micros,"gpu":self.gpu_info,"elapsed_ms":elapsed.as_millis()});
                let _ = std::fs::write(
                    self.directory.join("idle.json"),
                    serde_json::to_vec_pretty(&report).unwrap_or_default(),
                );
                self.allow_exit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_secs(8).saturating_sub(elapsed));
            }
            return;
        }
        if !self.smoke {
            return;
        }
        if !self.smoke_setup {
            self.smoke_setup = true;
            for (index, name) in [
                "接口联调 🚀",
                "桌宠修复 👋🏽",
                "AI 终端 ❤️",
                "Kimi Code",
                "ZCode",
                "TRAE",
            ]
            .into_iter()
            .enumerate()
            {
                let spec = SessionSpec {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: name.into(),
                    directory: std::env::current_dir().unwrap_or_default(),
                    agent: Agent::Shell,
                    agent_session_id: None,
                    color: Some(
                        [
                            model::SessionColor::Blue,
                            model::SessionColor::Pink,
                            model::SessionColor::Purple,
                            model::SessionColor::Teal,
                            model::SessionColor::Amber,
                            model::SessionColor::Green,
                        ][index],
                    ),
                };
                self.sessions.push(Session::new(spec));
                let index = self.sessions.len() - 1;
                self.active = Some(self.sessions[index].spec.id.clone());
                self.start_session(index, ctx);
                if let Some(backend) = &mut self.sessions[index].backend {
                    backend.process_command(BackendCommand::Write("Write-Output 'ai-terminal · 原生终端已连接'; Write-Output 'UTF-8 / ANSI / 多会话'; Write-Output '后台任务完成后，左侧会话会显示绿点。'; Write-Output ('SMOKE_' + 'READY')\r".as_bytes().to_vec()));
                }
            }
            if let Some(bridge) = &self.bridge {
                let endpoint = bridge.endpoint.clone();
                let token = bridge.token.clone();
                let sessions: Vec<_> = self
                    .sessions
                    .iter()
                    .map(|s| (s.spec.id.clone(), s.generation.clone()))
                    .collect();
                std::thread::spawn(move || {
                    for (index, (local_id, generation)) in sessions.into_iter().enumerate() {
                        for name in [
                            "ShellAgentStarted",
                            "SessionStart",
                            "UserPromptSubmit",
                            match index {
                                0 => "Stop",
                                1 => "Notification",
                                _ => "PreToolUse",
                            },
                        ] {
                            let event = HookEvent {
                                invocation: Some(format!("fixture-run-{index}")),
                                process_id: Some(std::process::id()),
                                parent_invocation: None,
                                console_processes: None,
                                event_id: uuid::Uuid::new_v4().to_string(),
                                local_id: local_id.clone(),
                                generation: generation.clone(),
                                name: name.into(),
                                session_id: format!("fixture-{index}"),
                                session_title: None,
                                turn_id: Some("one".into()),
                                tool_name: None,
                                tool_use_id: None,
                                notification_type: (name == "Notification")
                                    .then(|| "permission_prompt".into()),
                                permission_mode: None,
                                source: if name == "ShellAgentStarted" {
                                    Some(
                                        ["codex", "claude", "qodercn", "kimi", "zcode", "traecli"]
                                            [index]
                                            .into(),
                                    )
                                } else {
                                    None
                                },
                                background_running: false,
                                exit_code: None,
                            };
                            let _ = ai_terminal::bridge::send(&endpoint, &token, event);
                        }
                    }
                });
            }
            ctx.request_repaint_after(Duration::from_secs(5));
        }
        // A fixed five-second capture can precede the last PowerShell startup.
        // Only this isolated fixture inspects its own marker; production status never does.
        if self.smoke_ready_at.is_none()
            && self.sessions.len() == 6
            && self.sessions.iter_mut().all(|session| {
                session.backend.as_mut().is_some_and(|backend| {
                    backend
                        .plain_text()
                        .lines()
                        .any(|line| line.trim() == "SMOKE_READY")
                })
            })
        {
            self.smoke_ready_at = Some(Instant::now());
        }
        if self
            .smoke_ready_at
            .is_some_and(|ready| ready.elapsed() > Duration::from_millis(650))
            && !self.screenshot_requested
        {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let screenshot = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(image) = screenshot {
            self.smoke_capture_received = true;
            let _ = std::fs::create_dir_all(&self.directory);
            if let Ok(file) = std::fs::File::create(self.directory.join("smoke.png")) {
                let mut encoder = png::Encoder::new(
                    std::io::BufWriter::new(file),
                    image.width() as u32,
                    image.height() as u32,
                );
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                if let Ok(mut writer) = encoder.write_header() {
                    let bytes: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let _ = writer.write_image_data(&bytes);
                }
            }
        }
        let timed_out = self.started.elapsed() > Duration::from_secs(25);
        let captured_ready = self.smoke_capture_received
            && self
                .smoke_ready_at
                .is_some_and(|ready| ready.elapsed() > Duration::from_millis(1300));
        if timed_out || captured_ready {
            let sessions:Vec<_>=self.sessions.iter_mut().map(|s|serde_json::json!({"name":s.spec.name,"activity":format!("{:?}",s.status.activity),"unread":s.status.unread,"pty_pid":s.backend.as_ref().map(|b|b.pty_id()),"terminal_text":s.backend.as_mut().map(|b|b.plain_text())})).collect();
            let pass = !timed_out
                && captured_ready
                && self.sessions.len() == 6
                && self.sessions[0].status.unread
                && self.sessions[0].status.activity == Activity::Completed
                && self.sessions[1].status.activity == Activity::Waiting
                && self.sessions[2].status.activity == Activity::Working
                && self.sessions[3..]
                    .iter()
                    .all(|s| s.status.activity == Activity::Working)
                && self.sessions.iter().all(|s| s.backend.is_some());
            let report = serde_json::json!({"ok":pass,"fixture_events":true,"capture_after_fixture_ready":captured_ready,"timed_out":timed_out,"gpu":self.gpu_info,"sessions":sessions,"manager_resident_bytes":crate::platform::resident_bytes(),"frames":self.frames,"ui_cpu_micros":self.ui_micros,"elapsed_ms":self.started.elapsed().as_millis()});
            let _ = std::fs::create_dir_all(&self.directory);
            let _ = std::fs::write(
                self.directory.join("smoke.json"),
                serde_json::to_vec_pretty(&report).unwrap_or_default(),
            );
            self.allow_exit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
    #[cfg(feature = "renderer-glow")]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.renderer.release();
    }
    #[cfg(not(feature = "renderer-glow"))]
    fn on_exit(&mut self) {
        self.renderer.release();
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if (input.viewport_id == ai_terminal::floating::viewport_id()
            || input.viewport_id == ai_terminal::floating::group_viewport_id())
            && let Some(scale) = ai_terminal::zoom::input(input, self.preferences.floating_scale)
        {
            self.preferences.floating_scale = scale;
            self.floating.set_scale(ctx, scale);
            self.preferences_changed(ctx);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        if input.viewport_id == egui::ViewportId::ROOT {
            self.project_view.web_shortcuts(ctx, input);
            if let Some(scale) = ai_terminal::zoom::input(input, self.preferences.ui_scale) {
                self.set_ui_scale(scale, ctx);
            }
        }
    }
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe calls logic even when painting is suspended (e.g. minimized).
        self.background_tick(ctx);
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // A temporarily missing deferred callback must never render the main
        // terminal into a floating/hint viewport and resize its live ConPTY.
        if ui.ctx().viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let began = Instant::now();
        let ctx = ui.ctx().clone();
        if let Some(task) = &self.closing {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            let label = match task {
                ShutdownPhase::Saving(_) => {
                    tr(&ctx, "正在保存会话设置", "Saving session settings").to_owned()
                }
                ShutdownPhase::Closing(task) => {
                    let (done, total) = task.progress();
                    format!(
                        "{} {done}/{total}",
                        tr(&ctx, "正在关闭会话", "Closing sessions")
                    )
                }
            };
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.label(label);
                        });
                    });
                });
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if self.shutdown_saved {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.reload_pending() {
                return;
            }
            if self.confirm_file_exit || self.project_view.has_unsaved_edits() {
                self.begin_shutdown(&ctx);
            } else if self.sessions.iter().any(Session::has_live_terminals) {
                self.confirm_exit = true;
                self.sync_visibility();
            } else {
                self.begin_shutdown(&ctx);
                return;
            }
            if !self.can_draw {
                ai_terminal::floating::restore_main(&ctx);
            }
        }
        if !self.can_draw {
            return;
        }
        self.monitor_transition.update(&ctx);
        self.frames += 1;
        self.smoke_step(&ctx);
        if !self.confirm_exit
            && !self.confirm_file_exit
            && !self.settings_open
            && !self.gateway.open
            && !self.diagnostics.open
            && self.rename.is_none()
            && self.group_edit.is_none()
            && self.close_session.is_none()
            && self.close_terminal.is_none()
            && self.script_prompt.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::K)
            })
        {
            self.search.begin();
        }
        if !self.search.open
            && !self.gateway.open
            && !self.diagnostics.open
            && !self.confirm_file_exit
            && self.close_terminal.is_none()
            && self.script_prompt.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::N)
            })
        {
            self.new_shell(Agent::Shell, &ctx);
        }
        if let Some(error) = self.avatar_picker.error.as_deref() {
            let mut dismiss = false;
            egui::Panel::top("avatar-import-error").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(YELLOW, error);
                    dismiss = ui.small_button(tr(&ctx, "关闭", "Dismiss")).clicked();
                });
            });
            if dismiss {
                self.avatar_picker.error = None;
            }
        }
        if let Some(error) = &self.save_error {
            egui::Panel::top("save_error").show(ui, |ui| {
                ui.colored_label(YELLOW, error);
            });
        }
        self.sidebar(ui);
        let was_git_open = self.preferences.git_panel_open;
        let was_files_open = self.preferences.project_files_open;
        let actions = ai_terminal::project_ui::panel(
            ui,
            &mut self.project_files,
            &mut self.project_view,
            self.git.as_ref(),
            &mut self.git_view,
            &mut self.preferences.git_panel_open,
            &mut self.preferences.project_files_open,
        );
        if let Some(path) = actions.file {
            self.open_project_file(&path, &ctx);
        }
        let git_actions = actions.git;
        if git_actions.refresh
            && let Some(git) = &mut self.git
        {
            git.refresh();
        }
        if git_actions.more
            && let Some(git) = &mut self.git
        {
            git.more();
        }
        if let Some(id) = git_actions.inspect
            && let Some(git) = &mut self.git
        {
            git.inspect(&id);
        }
        if let Some((source, path)) = git_actions.file
            && let Some(git) = &mut self.git
        {
            self.project_view
                .open_diff(&ctx, &mut self.project_files, git, source, &path);
            self.sync_visibility();
        }
        if !was_git_open
            && self.preferences.git_panel_open
            && let Some(git) = &mut self.git
        {
            git.refresh_if_needed();
        }
        if was_git_open != self.preferences.git_panel_open
            || was_files_open != self.preferences.project_files_open
        {
            self.preferences_changed(&ctx);
        }
        self.terminal(ui);
        self.dialogs(&ctx);
        if !self.confirm_exit && !self.confirm_file_exit {
            self.gateway
                .show(&ctx, &self.sessions, self.active.as_deref());
        }
        self.project_view
            .preview_mut()
            .finish_interactive(&ctx, frame);
        self.project_view.finish_web(&ctx, frame);
        if self.closing.is_none() {
            self.persist();
            if !self.load_failed
                && let Some(updater) = &mut self.updater
                && let Err(error) = updater.first_frame(&ctx, self.frames)
            {
                self.save_error = Some(format!(
                    "{} {error}",
                    tr(
                        &ctx,
                        "未能激活新版本。",
                        "Could not activate the new version."
                    )
                ));
                ctx.request_repaint();
            }
        }
        self.ui_micros += began.elapsed().as_micros();
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.gateway = gateway::Gateway::default();
        if !self.shutdown_saved && self.closing.is_none() {
            self.dirty = true;
            self.persist();
        }
        for session in &mut self.sessions {
            session.shutdown();
        }
    }
}

fn renderer_info(cc: &eframe::CreationContext<'_>) -> serde_json::Value {
    #[cfg(feature = "renderer-glow")]
    {
        use eframe::glow::HasContext;
        cc.gl.as_ref().map(|gl|unsafe{
            // The creation callback owns the current OpenGL context.
            serde_json::json!({"backend":"OpenGL","name":gl.get_parameter_string(eframe::glow::RENDERER),"version":gl.get_parameter_string(eframe::glow::VERSION)})
        }).unwrap_or_default()
    }
    #[cfg(all(not(feature = "renderer-glow"), feature = "renderer-wgpu"))]
    {
        cc.wgpu_render_state.as_ref().map(|render|{
            let info=render.adapter.get_info();
            serde_json::json!({"name":info.name,"backend":format!("{:?}",info.backend),"device_type":format!("{:?}",info.device_type)})
        }).unwrap_or_default()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 760.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                app.terminal(ui);
                app.dialogs(ctx);
            },
        )
    }

    fn click(app: &mut App, ctx: &egui::Context, pos: egui::Pos2) {
        for pressed in [true, false] {
            let _ = frame(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn globe_opens_one_tab_and_routes_keyboard_input_to_its_address_bar() {
        use ai_terminal::control::actions::WebAction;
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.project_files.set_root(Some(directory.path()));
        let _ = frame(&mut app, &ctx, vec![]);
        let id = egui::Id::new(("new-web-tab", &app.sessions[0].spec.id));
        let globe = ctx.read_response(id).unwrap().rect.center();
        click(&mut app, &ctx, globe);
        let _ = frame(&mut app, &ctx, vec![]);
        let _ = frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("localhost:3000".into())],
        );
        let go = ctx
            .read_response(egui::Id::new("web-go"))
            .expect("address accepts typing")
            .rect
            .center();
        click(&mut app, &ctx, go);
        let mut action = |command| {
            app.project_view
                .web_action(&ctx, &mut app.project_files, app.git.as_mut(), &command)
                .unwrap()
        };
        assert_eq!(action(WebAction::List)["tabs"].as_array().unwrap().len(), 1);
        assert_eq!(action(WebAction::Show)["url"], "http://localhost:3000/");
        assert_eq!(action(WebAction::ClearAddress)["address_empty"], true);
        assert_eq!(action(WebAction::Show)["url"], "http://localhost:3000/");
        assert_eq!(
            action(WebAction::Zoom { percent: 125 })["zoom_percent"],
            125
        );
        assert_eq!(action(WebAction::Show)["zoom_percent"], 125);
        assert!(
            app.project_view
                .web_action(
                    &ctx,
                    &mut app.project_files,
                    app.git.as_mut(),
                    &WebAction::Zoom { percent: 0 }
                )
                .is_err()
        );
        let close = ctx
            .read_response(egui::Id::new("project-web-close"))
            .unwrap()
            .rect
            .center();
        click(&mut app, &ctx, close);
        let _ = frame(&mut app, &ctx, vec![]);
        assert!(!app.project_view.has_documents() && app.terminal_rect.is_some());
    }

    #[test]
    fn local_html_web_actions_reuse_the_active_tab_and_preserve_it_on_bad_input() {
        use ai_terminal::control::actions::WebAction;
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        let mut action = |command| {
            app.project_view
                .web_action(&ctx, &mut app.project_files, app.git.as_mut(), &command)
        };
        let tab = action(WebAction::Open {
            url: Some(r"C:\demo\聚合.html".into()),
        })
        .unwrap();
        let page = action(WebAction::Show).unwrap();
        assert_eq!(page["url"], "file:///C:/demo/%E8%81%9A%E5%90%88.html");
        assert_eq!(page["title"], "聚合.html");
        assert!(
            action(WebAction::Navigate {
                url: r"C:\demo\test.txt".into()
            })
            .is_err()
        );
        assert_eq!(action(WebAction::Show).unwrap(), page);
        let next = action(WebAction::Navigate {
            url: "C:/demo/%E9%A1%B5.htm".into(),
        })
        .unwrap();
        assert_eq!(next["id"], tab["id"]);
        assert_eq!(action(WebAction::Show).unwrap()["title"], "页.htm");
        assert_eq!(
            action(WebAction::List).unwrap()["tabs"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn ctrl_click_web_link_keeps_the_live_terminal() {
        use ai_terminal::control::actions::WebAction;
        const TARGET: &str = "http://127.0.0.1:8765/demo";
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.project_files.set_root(Some(directory.path()));
        let _ = frame(&mut app, &ctx, vec![]);
        let backend = app.sessions[0].backend.as_mut().unwrap();
        let pid = backend.pty_id();
        backend.process_command(egui_term::BackendCommand::Write(
            format!("echo {TARGET}\r").into_bytes(),
        ));
        let until = Instant::now() + Duration::from_secs(8);
        while !backend.plain_text().contains(TARGET) {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = frame(&mut app, &ctx, vec![]);
        let content = app.sessions[0].backend.as_ref().unwrap().last_content();
        let point = content
            .cells
            .windows(TARGET.len())
            .rfind(|cells| cells.iter().map(|c| c.cell.c).eq(TARGET.chars()))
            .unwrap()[0]
            .point;
        let size = content.terminal_size;
        let pos = app.terminal_rect.unwrap().min
            + egui::vec2(
                (point.column.0 as f32 + 5.5) * size.cell_width,
                (point.line.0 as f32 + 0.5) * size.cell_height,
            );
        let modifiers = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
        for press in [None, None, Some(true), Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                });
            }
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 760.),
                    )),
                    modifiers,
                    events,
                    ..Default::default()
                },
                |ui| app.terminal(ui),
            );
        }
        let mut action = |command| {
            app.project_view
                .web_action(&ctx, &mut app.project_files, app.git.as_mut(), &command)
                .unwrap()
        };
        assert_eq!(action(WebAction::Show)["url"], TARGET);
        action(WebAction::Close { id: None });
        let _ = frame(&mut app, &ctx, vec![]);
        assert!(app.terminal_rect.is_some());
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
    }

    #[test]
    fn terminal_links_open_a_png_tab_in_the_same_live_session() {
        const TARGET: &str = "output/im-brand/narrow-wecom.png";
        let directory = tempfile::tempdir().unwrap();
        let image = directory.path().join(TARGET);
        std::fs::create_dir_all(image.parent().unwrap()).unwrap();
        std::fs::write(&image, include_bytes!("../assets/icons/wecom.png")).unwrap();
        std::fs::write(
            directory.path().join("links.ansi"),
            format!("\r\nView (\x1b[4;94m{TARGET}\x1b[0m)\r\n"),
        )
        .unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.project_files.set_root(Some(directory.path()));
        let _ = frame(&mut app, &ctx, vec![]);
        let backend = app.sessions[0].backend.as_mut().unwrap();
        let pid = backend.pty_id();
        backend.process_command(egui_term::BackendCommand::Write(
            b"type links.ansi\r".to_vec(),
        ));
        let until = Instant::now() + Duration::from_secs(8);
        while !backend.plain_text().contains(TARGET) {
            assert!(Instant::now() < until, "CMD did not display the link");
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = frame(&mut app, &ctx, vec![]);
        let content = app.sessions[0].backend.as_ref().unwrap().last_content();
        let point = content
            .cells
            .windows(TARGET.len())
            .find(|cells| cells.iter().map(|cell| cell.cell.c).eq(TARGET.chars()))
            .expect("visible image path")[0]
            .point;
        let size = content.terminal_size;
        let pos = app.terminal_rect.unwrap().min
            + egui::vec2(
                (point.column.0 as f32 + 4.5) * size.cell_width,
                (point.line.0 as f32 + 0.5) * size.cell_height,
            );
        click(&mut app, &ctx, pos);
        assert!(app.script_prompt.is_none() && app.project_view.document_active());
        let until = Instant::now() + Duration::from_secs(8);
        while app.project_files.file.as_ref().unwrap().loading {
            app.project_files.poll();
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        let file = app.project_files.file.as_ref().unwrap();
        assert_eq!(file.path, std::path::Path::new(TARGET));
        assert!(file.data.as_ref().unwrap().image.is_some());
        let _ = frame(&mut app, &ctx, vec![]);
        assert!(
            ctx.read_response(egui::Id::new("project-session-tab"))
                .is_some()
        );
        assert!(app.terminal_rect.is_none());
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
    }

    #[test]
    fn font_dropdown_keeps_the_live_pty_and_restores_the_saved_choice() {
        use ai_terminal::font_choice::FontChoice;
        fn position(output: &egui::FullOutput, text: &str) -> egui::Pos2 {
            fn find(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(t) if t.galley.job.text == text => {
                        Some(t.pos + t.galley.size() / 2.0)
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
                    _ => None,
                }
            }
            output
                .shapes
                .iter()
                .find_map(|shape| find(&shape.shape, text))
                .expect("font control is visible")
        }
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, data.clone(), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.preferences.language = ai_terminal::i18n::Language::En;
        i18n::apply(&ctx, app.preferences.language);
        app.sessions.push(Session::new(SessionSpec {
            id: "kept".into(),
            name: "Example ❤️".into(),
            directory: root.path().into(),
            agent: Agent::Cmd,
            agent_session_id: None,
            color: None,
        }));
        app.active = Some("kept".into());
        app.start_session(0, &ctx);
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        app.settings_open = true;
        let _ = frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, position(&output, "JetBrains Mono"));
        let output = frame(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, position(&output, "Hack"));
        let _ = frame(&mut app, &ctx, vec![]);
        assert_eq!(app.preferences.terminal_font, FontChoice::Hack);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert_eq!(app.sessions[0].spec.id, "kept");
        assert_eq!(app.sessions[0].spec.name, "Example ❤️");
        app.preferences_save_at = Some(Instant::now());
        app.background_tick(&ctx);
        assert_eq!(
            model::load(&data.join("sessions.json"))
                .unwrap()
                .ui
                .terminal_font,
            FontChoice::Hack
        );
        let restored = App::new(&creation, data, false, false);
        assert_eq!(restored.preferences.terminal_font, FontChoice::Hack);
        assert_eq!(restored.sessions[0].spec.id, "kept");
    }

    #[test]
    fn secondary_viewports_cannot_relayout_the_main_terminal() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().join("data"), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.preferences.sidebar_collapsed = true;
        app.sessions.push(Session::new(SessionSpec {
            id: "owner".into(),
            name: "owner".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        }));
        app.active = Some("owner".into());
        app.start_session(0, &ctx);
        app.can_draw = true;
        let mut frame = eframe::Frame::_new_kittest();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
        let before: egui_term::WindowSize = app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .sync()
            .terminal_size
            .into();
        for id in [
            ai_terminal::floating::viewport_id(),
            ai_terminal::floating::hint_viewport_id(),
        ] {
            let mut raw = egui::RawInput {
                viewport_id: id,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(488.0, 240.0),
                )),
                ..Default::default()
            };
            raw.viewports.insert(id, Default::default());
            let _ = ctx.run_ui(raw, |ui| eframe::App::ui(&mut app, ui, &mut frame));
            let after: egui_term::WindowSize = app.sessions[0]
                .backend
                .as_mut()
                .unwrap()
                .sync()
                .terminal_size
                .into();
            assert_eq!(
                (after.num_cols, after.num_lines),
                (before.num_cols, before.num_lines),
                "a child viewport changed the main ConPTY dimensions"
            );
        }
        let id = ai_terminal::floating::viewport_id();
        let mut raw = egui::RawInput {
            viewport_id: id,
            ..Default::default()
        };
        raw.viewports.insert(
            id,
            egui::ViewportInfo {
                minimized: Some(true),
                ..Default::default()
            },
        );
        let _ = ctx.run_ui(raw, |ui| app.background_tick(ui.ctx()));
        assert!(
            app.can_draw,
            "a minimized child cannot hide the main terminal"
        );
    }
    fn wait_for_app(app: &mut App, ctx: &egui::Context, mut ready: impl FnMut(&mut App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.receive_events(ctx);
            if ready(app) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "terminal fixture did not reach its next state"
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    #[test]
    fn absolute_codex_launcher_reports_native_states_without_the_session_shim() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().join("data"), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.can_draw = false;
        app.sessions.push(Session::new(SessionSpec {
            id: "bypassed".into(),
            name: "Custom name".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: Some("saved-history".into()),
            color: None,
        }));
        app.start_session(0, &ctx);
        assert!(
            app.sessions[0].backend.is_some(),
            "{:?}",
            app.sessions[0].error
        );
        app.sessions[0].backend.as_ref().unwrap().set_visible(false);
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        std::fs::write(
            root.path().join("lifecycle.ps1"),
            r#"
function Send-State($value) { [Console]::Write(([char]27).ToString()+']7501;'+$value+[char]7) }
function Wait-Step($step) {
    $deadline=[DateTime]::UtcNow.AddSeconds(15)
    while (!(Test-Path -LiteralPath (Join-Path $PSScriptRoot ('step'+$step)))) {
        if ([DateTime]::UtcNow -gt $deadline) { exit 9 }; Start-Sleep -Milliseconds 20
    }
}
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'args.txt'), ($args -join '|'))
Send-State 'state=clear'
[Console]::Write(([char]27).ToString()+']9;Approval requested: fixture'+[char]7)
[Console]::WriteLine('BYPASS_READY plain state=done:app=codex')
Wait-Step 0
Send-State 'state=idle:app=codex'; Wait-Step 1
Send-State 'state=working:app=codex'; Wait-Step 2
Send-State 'state=blocked:app=codex:kind=permission'; Wait-Step 3
Send-State 'state=done:app=codex'; Wait-Step 4
Send-State 'state=clear'; Wait-Step 5
"#,
        )
        .unwrap();
        let launcher = root.path().join("codex.cmd");
        std::fs::write(&launcher, "@echo off\r\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoLogo -NoProfile -File \"%~dp0lifecycle.ps1\" %*\r\n").unwrap();
        for _ in 0..2 {
            let command = format!(
                "& '{}' --remote unix:// -C '{}' resume fixture-history\r",
                launcher.display(),
                root.path().display()
            );
            app.sessions[0]
                .backend
                .as_mut()
                .unwrap()
                .process_command(BackendCommand::Write(command.into_bytes()));
            wait_for_app(&mut app, &ctx, |_| root.path().join("args.txt").is_file());
            wait_for_app(&mut app, &ctx, |app| {
                app.sessions[0]
                    .backend
                    .as_mut()
                    .unwrap()
                    .plain_text()
                    .contains("BYPASS_READY")
            });
            assert_eq!(app.sessions[0].display_agent(), Agent::Shell);
            assert!(!app.sessions[0].status.native_lifecycle);
            let arguments = std::fs::read_to_string(root.path().join("args.txt")).unwrap();
            assert!(arguments.starts_with("--remote|unix://|-C|"));
            assert!(arguments.ends_with("|resume|fixture-history"));
            let mut gateway = gateway::Gateway::default();
            for (step, activity) in [
                Activity::Idle,
                Activity::Working,
                Activity::Waiting,
                Activity::Completed,
                Activity::Idle,
            ]
            .into_iter()
            .enumerate()
            {
                std::fs::write(root.path().join(format!("step{step}")), "").unwrap();
                wait_for_app(&mut app, &ctx, |app| {
                    app.sessions[0].status.native_lifecycle
                        && app.sessions[0].status.activity == activity
                });
                assert_eq!(app.sessions[0].display_agent(), Agent::Codex);
                assert!(app.sessions[0].invocation.is_none());
                if step == 0 {
                    gateway.select(
                        &app.sessions[0],
                        ai_terminal::sidebar::RemoteChannel::Wechat,
                    );
                }
                gateway.tick(&mut app.sessions, &ctx, app.bridge.as_ref());
                assert!(gateway.open);
                if activity == Activity::Completed {
                    assert!(app.sessions[0].status.unread);
                }
            }
            std::fs::write(root.path().join("step5"), "").unwrap();
            wait_for_app(&mut app, &ctx, |app| {
                app.sessions[0].display_agent() == Agent::Shell
            });
            gateway.tick(&mut app.sessions, &ctx, app.bridge.as_ref());
            assert!(gateway.open);
            assert!(!app.sessions[0].status.native_lifecycle);
            assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
            assert_eq!(app.sessions[0].spec.name, "Custom name");
            assert_eq!(
                app.sessions[0].spec.agent_session_id.as_deref(),
                Some("saved-history")
            );
            for step in 0..6 {
                std::fs::remove_file(root.path().join(format!("step{step}"))).unwrap();
            }
            std::fs::remove_file(root.path().join("args.txt")).unwrap();
        }
    }
    #[test]
    fn native_codex_identity_does_not_replace_another_managed_agent_or_start_from_clear() {
        let mut session = Session::new(SessionSpec {
            id: "identity".into(),
            name: "identity".into(),
            directory: PathBuf::new(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.codex_program(egui_term::CodexProgramStatus::Clear, false);
        assert_eq!(session.display_agent(), Agent::Shell);
        assert!(!session.status.native_lifecycle);
        for agent in [Agent::Claude, Agent::QoderCn, Agent::Qoder] {
            session.detected_agent = Some(agent);
            session.codex_program(egui_term::CodexProgramStatus::Working, false);
            assert_eq!(session.display_agent(), agent);
            assert!(!session.status.native_lifecycle);
        }
    }
    #[test]
    fn unnamed_shell_adopts_one_codex_thread_title_after_connecting() {
        let mut session = Session::new(SessionSpec {
            id: "first-chat".into(),
            name: "PowerShell".into(),
            directory: PathBuf::from(r"C:\work\project\src"),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.unnamed = true;
        assert!(!session.adopt_codex_title("Shell title | project"));
        session.codex_program(egui_term::CodexProgramStatus::Idle, true);
        assert!(!session.adopt_codex_title("project"));
        assert!(!session.adopt_codex_title("Unrelated | other"));
        assert!(session.adopt_codex_title("中文输入排查 📝 | project"));
        assert!(!session.adopt_codex_title("Second chat | project"));
        assert_eq!(session.spec.name, "中文输入排查 📝");
    }

    #[test]
    fn lookup_title_requires_the_current_unnamed_conversation() {
        for agent in [Agent::Qoder, Agent::QoderCn, Agent::Trae, Agent::ZCode] {
            let mut session = Session::new(SessionSpec {
                id: "terminal".into(),
                name: "PowerShell".into(),
                directory: PathBuf::new(),
                agent: Agent::Shell,
                agent_session_id: None,
                color: None,
            });
            session.unnamed = true;
            session.detected_agent = Some(agent);
            session.status.session_id = Some("original".into());
            session.invocation = Some("invocation".into());
            let original = session.title_lookup_target().unwrap();
            session.status.session_id = Some("current".into());
            let current = session.title_lookup_target().unwrap();
            assert!(!session.adopt_lookup_title(&original, "Other title"));
            assert!(!session.adopt_lookup_title(&current, "First line\nSecond line"));
            assert!(session.adopt_lookup_title(&current, "界面验收 🧪"));
            assert!(!session.adopt_lookup_title(&current, "Late update"));
            assert_eq!(session.spec.name, "界面验收 🧪");
        }
    }

    #[test]
    fn claude_custom_title_requires_a_matching_session_start_or_prompt_event() {
        let mut session = Session::new(SessionSpec {
            id: "terminal".into(),
            name: "PowerShell".into(),
            directory: PathBuf::new(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.unnamed = true;
        session.detected_agent = Some(Agent::Claude);
        session.status.session_id = Some("current".into());
        let mut event = shell_metadata("SessionStart", "invocation", "resume");
        event.session_id = "old".into();
        event.session_title = Some("Session title".into());
        assert!(!session.adopt_hook_title(&event));
        event.session_id = "current".into();
        event.name = "Stop".into();
        assert!(!session.adopt_hook_title(&event));
        event.name = "SessionStart".into();
        assert!(session.adopt_hook_title(&event));
        assert!(!session.adopt_hook_title(&event));
        assert_eq!(session.spec.name, "Session title");
    }

    #[test]
    fn kimi_root_lifecycle_drives_identity_unread_and_cannot_steal_codex() {
        let mut session = Session::new(SessionSpec {
            id: "kimi".into(),
            name: "custom".into(),
            directory: PathBuf::new(),
            agent: Agent::Shell,
            agent_session_id: Some("saved".into()),
            color: None,
        });
        let event = |state| egui_term::ProgramEvent {
            app: Some(egui_term::ProgramApp::Kimi),
            state,
        };
        session.program_event(event(egui_term::CodexProgramStatus::Clear), false);
        assert_eq!(session.display_agent(), Agent::Shell);
        session.program_event(event(egui_term::CodexProgramStatus::Working), false);
        assert_eq!(session.display_agent(), Agent::Kimi);
        session.program_event(event(egui_term::CodexProgramStatus::Done), false);
        assert_eq!(session.status.activity, Activity::Completed);
        assert!(session.status.unread);
        session.codex_program(egui_term::CodexProgramStatus::Working, false);
        assert_eq!(session.display_agent(), Agent::Kimi);
        assert_eq!(session.status.activity, Activity::Completed);
        assert_eq!(session.spec.agent_session_id.as_deref(), Some("saved"));
        session.status.acknowledge();
        assert!(!session.status.unread);
        session.agent_ended();
        assert_eq!(session.display_agent(), Agent::Shell);
        assert!(!session.status.native_lifecycle);
    }
    #[test]
    fn foreground_hook_agents_follow_events_and_reject_stale_invocations() {
        for agent in [
            Agent::ZCode,
            Agent::Claude,
            Agent::QoderCn,
            Agent::Qoder,
            Agent::Trae,
        ] {
            let mut session = Session::new(SessionSpec {
                id: "one".into(),
                name: "one".into(),
                directory: PathBuf::new(),
                agent: Agent::Shell,
                agent_session_id: None,
                color: None,
            });
            session.detected_agent = Some(agent);
            session.invocation = Some("current".into());
            let mut event: HookEvent = serde_json::from_value(serde_json::json!({
                "event_id":"start", "local_id":"one", "generation":"g",
                "name":"UserPromptSubmit", "session_id":"root", "turn_id":"turn",
                "background_running":false, "invocation":"stale"
            }))
            .unwrap();
            assert!(!session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Unknown);
            event.invocation = Some("current".into());
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Working);
            assert!(!session.status.unread);
            event.name = "Notification".into();
            event.notification_type = Some("permission_prompt".into());
            event.permission_mode = Some("auto".into());
            assert_eq!(
                session.event(&event, false),
                !matches!(agent, Agent::QoderCn | Agent::Qoder)
            );
            assert_eq!(
                session.status.activity,
                if matches!(agent, Agent::QoderCn | Agent::Qoder) {
                    Activity::Working
                } else {
                    Activity::Waiting
                }
            );
            event.name = "PostToolUse".into();
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Working);
            event.name = "PreToolUse".into();
            event.tool_name = Some("AskUserQuestion".into());
            event.tool_use_id = Some("question".into());
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Waiting);
            event.name = "PostToolUse".into();
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Working);
            event.name = "Stop".into();
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Completed);
            assert!(session.status.unread);
            event.name = "UserPromptSubmit".into();
            event.turn_id = Some("next".into());
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Working);
            assert!(!session.status.unread);
            event.name = "StopFailure".into();
            assert!(session.event(&event, false));
            assert_eq!(session.status.activity, Activity::Failed);
            assert!(session.status.unread);
        }
    }
    #[test]
    fn startup_and_process_failures_mark_only_unviewed_sessions_unread() {
        use std::os::windows::process::ExitStatusExt;
        for viewing in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let creation = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = App::new(&creation, root.path().into(), false, false);
            app.startup_pending = false;
            app.helper = Err("synthetic missing helper".into());
            app.sessions = vec![Session::new(SessionSpec {
                id: "failure".into(),
                name: "failure".into(),
                directory: root.path().into(),
                agent: Agent::Shell,
                agent_session_id: None,
                color: None,
            })];
            app.active = Some(if viewing { "failure" } else { "other" }.into());
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .focused = Some(true);
            ctx.begin_pass(input);
            app.start_session(0, &ctx);
            assert_eq!(app.sessions[0].status.activity, Activity::Failed);
            assert_eq!(app.sessions[0].status.unread, !viewing);
            app.sessions[0].status.acknowledge();
            let id = app.sessions[0].terminal_id;
            app.pty_sender
                .send((
                    id,
                    PtyEvent::ChildExit(std::process::ExitStatus::from_raw(7)),
                ))
                .unwrap();
            app.pty_sender.send((id, PtyEvent::Exit)).unwrap();
            app.receive_events(&ctx);
            assert_eq!(app.sessions[0].status.activity, Activity::Failed);
            assert_eq!(app.sessions[0].status.unread, !viewing);
            app.sessions[0].status.acknowledge();
            assert_eq!(app.sessions[0].status.activity, Activity::Failed);
            assert!(!app.sessions[0].status.unread);
            let _ = ctx.end_pass();
        }
    }
    #[test]
    fn native_codex_events_update_only_their_hidden_session_without_drawing() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        app.startup_pending = false;
        app.can_draw = false;
        let mut session = Session::new(SessionSpec {
            id: "native-hidden".into(),
            name: "native".into(),
            directory: root.path().join("project"),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.terminal_id = 981;
        session.unnamed = true;
        let backend = TerminalBackend::new(981, ctx.clone(), app.pty_sender.clone(), egui_term::BackendSettings {
            shell: "powershell.exe".into(),
            args: vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-Command".into(),
                "while (-not [IO.File]::Exists('emit-codex-fixture')) { Start-Sleep -Milliseconds 25 }; $e=[char]27; [Console]::Write($e.ToString()+']7501;state=working:app=codex'+[char]7+$e+']0;Recovered thread | project'+[char]7+$e+']7501;state=done:app=codex'+[char]7); Start-Sleep -Seconds 15".into()],
            working_directory: Some(root.path().into()),
            ..Default::default()
        }).unwrap();
        backend.set_visible(false);
        backend.set_codex_notifications(true);
        let pid = backend.pty_id();
        session.job = Some(crate::platform::ProcessJob::attach(pid).unwrap());
        session.backend = Some(backend);
        // Release the fixture once notifications are enabled and the child is owned.
        std::fs::write(root.path().join("emit-codex-fixture"), []).unwrap();
        // Let ConPTY queue its native event before applying a delayed start receipt.
        let deadline = Instant::now() + Duration::from_secs(20);
        let notice = loop {
            let (id, event) = app
                .pty_receiver
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("hidden ConPTY did not report the native lifecycle fixture");
            if id == 981
                && matches!(&event, PtyEvent::Title(title) if title.starts_with(egui_term::CODEX_PROGRAM_EVENT))
            {
                break event;
            }
        };
        assert!(session.event(
            &shell_metadata("ShellAgentStarted", "native", "codex"),
            false
        ));
        app.pty_sender.send((981, notice)).unwrap();
        app.sessions.push(session);
        app.sessions.push(Session::new(SessionSpec {
            id: "other".into(),
            name: "other".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        }));
        app.active = Some("other".into());
        let deadline = Instant::now() + Duration::from_secs(8);
        while app.sessions[0].status.activity != Activity::Completed {
            assert!(
                Instant::now() < deadline,
                "background logic did not consume native lifecycle"
            );
            app.receive_events(&ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.sessions[0].status.native_lifecycle);
        assert!(app.sessions[0].status.unread);
        assert_eq!(app.sessions[0].spec.name, "Recovered thread");
        assert!(!app.sessions[0].unnamed);
        assert_eq!(app.sessions[1].status.activity, Activity::Unknown);
        app.floating_action(
            ai_terminal::floating::Action::Activate("native-hidden".into()),
            &ctx,
        );
        assert!(!app.sessions[0].status.unread);
        assert_eq!(app.sessions[0].status.activity, Activity::Completed);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
    }
    #[test]
    fn confirmed_shutdown_closes_only_owned_terminals_and_saves_workspace() {
        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        use std::os::windows::process::CommandExt;
        let mut unrelated = ChildGuard(
            std::process::Command::new("powershell.exe")
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-Command",
                    "Start-Sleep -Seconds 30",
                ])
                .creation_flags(0x08000000)
                .spawn()
                .unwrap(),
        );
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        app.startup_pending = false;
        let mut watches = Vec::new();
        for index in 0..6 {
            let mut session = Session::new(SessionSpec {
                id: format!("owned-{index}"),
                name: format!("Session {index}"),
                directory: directory.path().into(),
                agent: Agent::Shell,
                agent_session_id: None,
                color: None,
            });
            let backend = TerminalBackend::new(
                30_000 + index,
                ctx.clone(),
                app.pty_sender.clone(),
                egui_term::BackendSettings {
                    shell: "cmd.exe".into(),
                    args: vec!["/D".into(), "/Q".into()],
                    ..Default::default()
                },
            )
            .unwrap();
            watches.push(crate::platform::ProcessWatch::open(backend.pty_id()).unwrap());
            session.job = Some(crate::platform::ProcessJob::attach(backend.pty_id()).unwrap());
            session.backend = Some(backend);
            app.sessions.push(session);
        }
        app.active = Some("owned-3".into());
        app.confirm_exit = true;
        app.begin_shutdown(&ctx);
        assert!(app.closing.is_some());
        assert!(
            app.sessions
                .iter()
                .all(|s| s.backend.is_some() && s.job.is_some())
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.closing.is_some() {
            let _ = ctx.run_ui(egui::RawInput::default(), |_| app.background_tick(&ctx));
            assert!(Instant::now() < deadline, "shutdown did not finish");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.allow_exit && app.shutdown_saved);
        let restored = model::load(&directory.path().join("sessions.json")).unwrap();
        assert_eq!(restored.sessions.len(), 6);
        assert_eq!(restored.active.as_deref(), Some("owned-3"));
        while watches.iter().any(|watch| !watch.exited()) {
            assert!(Instant::now() < deadline, "an owned session remained alive");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            unrelated.0.try_wait().unwrap().is_none(),
            "unrelated process was stopped"
        );
    }

    #[test]
    fn failed_shutdown_save_keeps_the_window_open_for_retry() {
        let directory = tempfile::tempdir().unwrap();
        let invalid = directory.path().join("not-a-directory");
        std::fs::write(&invalid, b"keep").unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        app.startup_pending = false;
        let mut session = Session::new(SessionSpec {
            id: "save-failure".into(),
            name: "Fixture".into(),
            directory: directory.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        let backend = TerminalBackend::new(
            99_000,
            ctx.clone(),
            app.pty_sender.clone(),
            egui_term::BackendSettings {
                shell: "cmd.exe".into(),
                args: vec!["/D".into(), "/Q".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let pid = backend.pty_id();
        let watch = crate::platform::ProcessWatch::open(pid).unwrap();
        session.job = Some(crate::platform::ProcessJob::attach(pid).unwrap());
        session.backend = Some(backend);
        app.sessions.push(session);
        app.directory = invalid.clone();
        app.gateway.open = true;
        app.dirty = true;
        app.confirm_exit = true;
        app.begin_shutdown(&ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.closing.is_some() {
            let _ = ctx.run_ui(egui::RawInput::default(), |_| app.background_tick(&ctx));
            assert!(Instant::now() < deadline, "save failure was not reported");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!app.allow_exit && !app.shutdown_saved);
        assert!(app.confirm_exit && app.save_error.is_some());
        assert!(app.gateway.open);
        assert_eq!(std::fs::read(&invalid).unwrap(), b"keep");
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert!(app.sessions[0].job.is_some() && !watch.exited());
        assert!(app.dirty);
        app.directory = directory.path().to_owned();
        app.begin_shutdown(&ctx);
        while app.closing.is_some() {
            let _ = ctx.run_ui(egui::RawInput::default(), |_| app.background_tick(&ctx));
            assert!(Instant::now() < deadline + Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.shutdown_saved && app.allow_exit);
        assert_eq!(
            model::load(&directory.path().join("sessions.json"))
                .unwrap()
                .sessions
                .len(),
            1
        );
    }

    #[test]
    fn completion_updates_while_minimized_without_any_paint() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        let id = uuid::Uuid::new_v4().to_string();
        let mut session = Session::new(SessionSpec {
            id: id.clone(),
            name: "background".into(),
            directory: directory.path().into(),
            agent: Agent::Codex,
            agent_session_id: None,
            color: None,
        });
        session.terminal_id = 99;
        session.generation = "background-generation".into();
        let backend = TerminalBackend::new(
            99,
            ctx.clone(),
            app.pty_sender.clone(),
            egui_term::BackendSettings {
                shell: "cmd.exe".into(),
                args: vec!["/Q".into()],
                ..Default::default()
            },
        )
        .unwrap();
        session.job = Some(crate::platform::ProcessJob::attach(backend.pty_id()).unwrap());
        session.backend = Some(backend);
        session.status.activity = Activity::Working;
        app.sessions.push(session);
        let bridge = app.bridge.as_ref().unwrap();
        ai_terminal::bridge::send(
            &bridge.endpoint,
            &bridge.token,
            HookEvent {
                invocation: None,
                process_id: None,
                parent_invocation: None,
                console_processes: None,
                event_id: "completion".into(),
                local_id: id,
                generation: "background-generation".into(),
                name: "Stop".into(),
                session_id: "main".into(),
                session_title: None,
                turn_id: None,
                tool_name: None,
                tool_use_id: None,
                notification_type: None,
                permission_mode: None,
                source: None,
                background_running: false,
                exit_code: None,
            },
        )
        .unwrap();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.minimized = Some(true);
        viewport.focused = Some(false);
        ctx.begin_pass(input);
        app.background_tick(&ctx);
        let _ = ctx.end_pass();
        assert_eq!(app.frames, 0, "status must not depend on a paint");
        assert_eq!(app.sessions[0].status.activity, Activity::Completed);
        assert!(app.sessions[0].status.unread);
        assert!(!app.can_draw);
    }

    #[test]
    fn switching_session_restores_focus_once_without_interrupting_composition() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        let id = uuid::Uuid::new_v4().to_string();
        let mut session = Session::new(SessionSpec {
            id: id.clone(),
            name: "focus".into(),
            directory: directory.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.backend = Some(
            TerminalBackend::new(
                771,
                ctx.clone(),
                app.pty_sender.clone(),
                egui_term::BackendSettings {
                    shell: "cmd.exe".into(),
                    args: vec!["/D".into(), "/Q".into()],
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        app.sessions.push(session);
        app.activate(id.clone(), &ctx);
        let raw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw(), |ui| app.terminal(ui));
        let _ = ctx.run_ui(raw(), |ui| app.terminal(ui));
        let mut button_id = egui::Id::NULL;
        let output = ctx.run_ui(raw(), |ui| {
            let button = ui.button("session switch");
            button_id = button.id;
            button.request_focus();
            app.activate(id.clone(), &ctx);
            app.terminal(ui);
        });
        assert!(
            output.platform_output.ime.is_some(),
            "session activation must focus the terminal"
        );
        assert_ne!(ctx.memory(|m| m.focused()), Some(button_id));
        let mut input = raw();
        input.events.push(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "nihao".into(),
            active_range_chars: None,
        }));
        let output = ctx.run_ui(input, |ui| app.terminal(ui));
        assert!(
            !output
                .platform_output
                .ime
                .unwrap()
                .should_interrupt_composition,
            "focus restoration must not repeat on the next repaint"
        );
    }

    #[test]
    fn project_document_keeps_the_original_pty_draining_and_restores_terminal_input() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("readme.md"), "# 文件查看 ❤️\n").unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        let divider = std::cell::Cell::new(egui::Pos2::ZERO);
        let frame = |app: &mut App, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ai_terminal::project_ui::panel(
                        ui,
                        &mut app.project_files,
                        &mut app.project_view,
                        app.git.as_ref(),
                        &mut app.git_view,
                        &mut app.preferences.git_panel_open,
                        &mut app.preferences.project_files_open,
                    );
                    divider.set(ui.available_rect_before_wrap().right_center());
                    app.terminal(ui);
                },
            )
        };
        frame(&mut app, vec![]);
        let solo = app.terminal_rect.unwrap();
        let session_tab = egui::Id::new("project-session-tab");
        assert!(ctx.read_response(session_tab).is_none());
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        let id = app.active.clone();
        app.project_files.set_root(Some(directory.path()));
        app.project_files
            .open_file(std::path::Path::new("readme.md"));
        let until = Instant::now() + Duration::from_secs(8);
        while app.project_files.file.as_ref().unwrap().loading {
            app.project_files.poll();
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        app.sync_visibility();
        frame(
            &mut app,
            vec![egui::Event::Text("SHOULD_NOT_REACH_PROJECT_PTY".into())],
        );
        assert!(app.terminal_rect.is_none());
        app.sessions[0].backend.as_mut().unwrap().process_command(
            egui_term::BackendCommand::Write(b"echo PROJECT_HIDDEN_OUTPUT\r".to_vec()),
        );
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let text = app.sessions[0].backend.as_mut().unwrap().plain_text();
            if text.contains("PROJECT_HIDDEN_OUTPUT") {
                assert!(!text.contains("SHOULD_NOT_REACH_PROJECT_PTY"));
                break;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        let session = ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect;
        click(&mut app, session.center());
        let output = frame(&mut app, vec![]);
        let terminal = app.terminal_rect.unwrap();
        let selected_tab = ctx
            .read_response(egui::Id::new("project-session-tab"))
            .unwrap()
            .rect;
        assert!(
            terminal.top() >= selected_tab.bottom(),
            "{terminal:?}, {selected_tab:?} from {session:?}"
        );
        assert!(app.project_view.has_documents() && !app.project_view.document_active());
        assert!(
            output.platform_output.ime.is_some(),
            "the session tab restores terminal focus"
        );
        let tab = output
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                egui::Shape::Text(text) if text.galley.text() == "readme.md" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("document still in the strip");
        frame(
            &mut app,
            vec![egui::Event::Text("echo SESSION_TAB_OK\r".into())],
        );
        let until = Instant::now() + Duration::from_secs(8);
        while !app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .plain_text()
            .contains("SESSION_TAB_OK")
        {
            assert!(Instant::now() < until, "session tab lost terminal input");
            std::thread::sleep(Duration::from_millis(20));
        }
        click(&mut app, tab);
        frame(&mut app, vec![]);
        assert!(app.project_view.document_active() && app.terminal_rect.is_none());
        let close = ctx
            .read_response(egui::Id::new("project-document-close"))
            .expect("Document close control")
            .rect
            .center();
        click(&mut app, close);
        assert!(!app.project_view.has_documents());
        assert!(app.project_files.file.is_none());
        frame(&mut app, vec![]);
        assert!(ctx.read_response(session_tab).is_none());
        assert_eq!(app.terminal_rect.unwrap(), solo);
        frame(
            &mut app,
            vec![
                egui::Event::Text("echo PROJECT_RETURN_OK".into()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let until = Instant::now() + Duration::from_secs(8);
        while !app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .plain_text()
            .contains("PROJECT_RETURN_OK")
        {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        // A press on the divider itself must beat the terminal scrollbar
        // even when both end at exactly the same logical x coordinate.
        app.preferences.project_files_open = true;
        frame(&mut app, vec![]);
        let start = divider.get();
        let edge = egui::pos2(1180.0, start.y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut app,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut app, vec![egui::Event::PointerMoved(edge)]);
        assert!(app.preferences.project_files_open);
        assert_eq!(divider.get().x, 1200.0);
        let back = egui::pos2(1100.0, start.y);
        frame(&mut app, vec![egui::Event::PointerMoved(back)]);
        assert!(app.preferences.project_files_open);
        assert_eq!(divider.get().x, back.x);
        frame(&mut app, vec![button(edge, false)]);
        assert!(!app.preferences.project_files_open && !app.preferences.git_panel_open);
        assert_eq!(app.active, id);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert_eq!(
            std::fs::read_to_string(directory.path().join("readme.md")).unwrap(),
            "# 文件查看 ❤️\n"
        );
    }

    #[test]
    fn viewing_and_closing_file_diff_keeps_the_original_live_terminal_and_input() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.git = Some(ai_terminal::git::GitClient::new(ctx.clone()));
        fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.terminal(ui),
            );
        }
        frame(&mut app, &ctx, vec![]);
        let id = app.active.clone();
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        let before: egui_term::WindowSize = app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .sync()
            .terminal_size
            .into();
        app.git.as_mut().unwrap().patch = Some(ai_terminal::git::PatchResult {
            source: ai_terminal::git::PatchSource::Commit("1".repeat(40)),
            path: "fixture.txt".into(),
            data: None,
            error: None,
            loading: true,
        });
        app.sync_visibility();
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Text("SHOULD_NOT_REACH_PTY".into())],
        );
        assert!(
            app.terminal_rect.is_none(),
            "the terminal must not route input under a diff"
        );
        app.sessions[0].backend.as_mut().unwrap().process_command(
            egui_term::BackendCommand::Write(b"echo DIFF_HIDDEN_OUTPUT\r".to_vec()),
        );
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let text = app.sessions[0].backend.as_mut().unwrap().plain_text();
            if text.contains("DIFF_HIDDEN_OUTPUT") {
                assert!(!text.contains("SHOULD_NOT_REACH_PTY"));
                break;
            }
            assert!(Instant::now() < until, "hidden terminal stopped draining");
            std::thread::sleep(Duration::from_millis(20));
        }
        let pos = ctx
            .read_response(egui::Id::new("git-diff-close"))
            .unwrap()
            .rect
            .center();
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        frame(&mut app, &ctx, vec![]);
        assert!(app.git.as_ref().unwrap().patch.is_none() && app.terminal_rect.is_some());
        assert_eq!(app.active, id);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        let after: egui_term::WindowSize = app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .sync()
            .terminal_size
            .into();
        assert_eq!(
            (before.num_cols, before.num_lines),
            (after.num_cols, after.num_lines)
        );
    }

    #[test]
    fn sidebar_hide_and_restore_preserve_the_live_terminal_and_work_without_sessions() {
        for (language, zoom) in [(i18n::Language::ZhCn, 0.94), (i18n::Language::En, 1.25)] {
            check_sidebar_restore(language, zoom);
        }
    }

    fn check_sidebar_restore(language: i18n::Language, zoom: f32) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, dir.path().join("data"), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.preferences.sidebar_collapsed = true;
        app.preferences.sidebar_width = 276.;
        i18n::apply(&ctx, language);
        ctx.set_zoom_factor(zoom);
        let frame = |app: &mut App, events| {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.sidebar(ui);
                    app.terminal(ui);
                },
            );
        };
        let rect = |id| ctx.read_response(egui::Id::new(id)).unwrap().rect;
        let click = |app: &mut App, id| {
            let initial = rect(id);
            let pos = initial.center();
            frame(app, vec![egui::Event::PointerMoved(pos)]);
            assert_eq!(rect(id), initial);
            frame(app, vec![egui::Event::PointerGone]);
            assert_eq!(rect(id), initial);
            frame(app, vec![egui::Event::PointerMoved(pos)]);
            let hidden = app.preferences.sidebar_hidden;
            for pressed in [true, false] {
                frame(
                    app,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                assert_eq!(rect(id), initial);
                assert_eq!(
                    app.preferences.sidebar_hidden,
                    if pressed { hidden } else { !hidden }
                );
            }
            frame(app, vec![]);
            frame(app, vec![]);
        };
        // Let the viewport settle at the requested fractional zoom before measuring.
        for _ in 0..3 {
            frame(&mut app, vec![]);
        }
        click(&mut app, "sidebar-hide");
        assert_eq!(app.sidebar_right, 0.);
        click(&mut app, "sidebar-restore");
        app.last_directory = Some(dir.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        frame(&mut app, vec![]);
        let before = app.terminal_rect.unwrap();
        click(&mut app, "sidebar-hide");
        assert_eq!(app.sidebar_right, 0.);
        assert!(app.terminal_rect.unwrap().width() > before.width());
        assert!(ctx.read_response(egui::Id::new("sidebar-resize")).is_none());
        let button = rect("sidebar-restore");
        let hit = ctx
            .read_response(egui::Id::new("sidebar-restore"))
            .unwrap()
            .interact_rect;
        let first_column = app.terminal_rect.unwrap().left();
        let icon_left = button.center().x - chrome::SIDEBAR_ICON_WIDTH * 0.5;
        assert!(
            (icon_left - first_column).abs() < 1.,
            "{button:?} {first_column}"
        );
        assert!(
            (hit.width() - chrome::CONTROL).abs() < 1.,
            "{hit:?} {button:?}"
        );
        assert!(button.right() < before.left() && button.bottom() <= before.top());
        click(&mut app, "sidebar-restore");
        assert!(app.preferences.sidebar_collapsed);
        assert_eq!(app.preferences.sidebar_width, 276.);
        assert_eq!(app.terminal_rect.unwrap(), before);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
    }

    #[test]
    fn sidebar_switch_closes_diff_even_when_sessions_share_a_directory() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.new_shell(Agent::Cmd, &ctx);
        let target = app.sessions[0].spec.id.clone();
        let pids: Vec<_> = app
            .sessions
            .iter()
            .map(|s| s.backend.as_ref().unwrap().pty_id())
            .collect();
        assert_eq!(
            app.sessions[0].spec.directory,
            app.sessions[1].spec.directory
        );
        let mut git = ai_terminal::git::GitClient::new(ctx.clone());
        git.patch = Some(ai_terminal::git::PatchResult {
            source: ai_terminal::git::PatchSource::WorkingTree,
            path: "fixture.txt".into(),
            data: None,
            error: None,
            loading: true,
        });
        app.git = Some(git);
        app.sync_visibility();
        let mut frame = |events| {
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.sidebar(ui);
                    app.terminal(ui);
                },
            );
        };
        frame(vec![]);
        let pos = ctx
            .read_response(egui::Id::new(("session-row", target.as_str())))
            .unwrap()
            .rect
            .center();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(app.active.as_deref(), Some(target.as_str()));
        assert!(app.git.as_ref().unwrap().patch.is_none());
        assert!(app.terminal_rect.is_some());
        assert!(
            app.sessions
                .iter()
                .zip(pids)
                .all(|(s, pid)| s.backend.as_ref().unwrap().pty_id() == pid)
        );
    }

    #[test]
    fn git_panel_and_refresh_preserve_live_terminal_identity_and_saved_preference() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().to_owned());
        app.new_shell(Agent::Cmd, &ctx);
        app.git = Some(ai_terminal::git::GitClient::new(ctx.clone()));
        let id = app.active.clone();
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        for open in [false, true, true, false, true] {
            app.preferences.git_panel_open = open;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    app.sidebar(ui);
                    app.git_view
                        .panel(ui, app.git.as_ref(), &mut app.preferences.git_panel_open);
                    app.terminal(ui);
                },
            );
            app.git.as_mut().unwrap().refresh();
            assert_eq!(app.active, id);
            assert_eq!(app.sessions.len(), 1);
            assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        }
        app.preferences_changed(&ctx);
        app.preferences_save_at = Some(Instant::now());
        app.background_tick(&ctx);
        assert!(
            model::load(&directory.path().join("sessions.json"))
                .unwrap()
                .ui
                .git_panel_open
        );
    }

    #[test]
    fn zoom_resizes_live_grid_without_restarting_or_interrupting_ime() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        let mut session = Session::new(SessionSpec {
            id: "zoom".into(),
            name: "zoom".into(),
            directory: directory.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.backend = Some(
            TerminalBackend::new(
                918,
                ctx.clone(),
                app.pty_sender.clone(),
                egui_term::BackendSettings {
                    shell: "cmd.exe".into(),
                    args: vec!["/D".into(), "/Q".into()],
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        let pid = session.backend.as_ref().unwrap().pty_id();
        app.sessions.push(session);
        app.activate("zoom".into(), &ctx);
        let raw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw(), |ui| app.terminal(ui));
        let mut input = raw();
        input.events = vec![
            egui::Event::PointerMoved(egui::pos2(400.0, 350.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, 3.0),
                modifiers: egui::Modifiers::CTRL,
                phase: egui::TouchPhase::Move,
            },
            egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "nihao".into(),
                active_range_chars: None,
            }),
        ];
        eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
        let output = ctx.run_ui(input, |ui| app.terminal(ui));
        assert!((app.preferences.ui_scale - 1.1).abs() < 0.0001);
        assert_eq!(app.font.font_type().size, 14.0);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert!(
            !output
                .platform_output
                .ime
                .unwrap()
                .should_interrupt_composition
        );
        assert!(app.preferences_save_at.is_some());
        app.preferences_save_at = Some(Instant::now());
        app.background_tick(&ctx);
        assert_eq!(
            model::load(&directory.path().join("sessions.json"))
                .unwrap()
                .ui
                .ui_scale,
            1.1
        );
    }

    #[test]
    fn floating_zoom_keeps_root_scale_and_live_terminal_geometry() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().to_owned(), false, false);
        use_built_helper(&mut app);
        app.last_directory = Some(directory.path().into());
        app.new_shell(Agent::Cmd, &ctx);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(input(), |ui| app.terminal(ui));
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        let before: egui_term::WindowSize = app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .sync()
            .terminal_size
            .into();
        let mut child = input();
        child.viewport_id = ai_terminal::floating::viewport_id();
        child.events = vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 3.0),
            modifiers: egui::Modifiers::CTRL,
            phase: egui::TouchPhase::Move,
        }];
        eframe::App::raw_input_hook(&mut app, &ctx, &mut child);
        assert!(child.events.is_empty());
        assert!((app.preferences.floating_scale - 1.1).abs() < 0.0001);
        assert_eq!(app.preferences.ui_scale, 1.0);
        assert_eq!(ctx.zoom_factor(), 1.0);
        let _ = ctx.run_ui(input(), |ui| app.terminal(ui));
        let after: egui_term::WindowSize = app.sessions[0]
            .backend
            .as_mut()
            .unwrap()
            .sync()
            .terminal_size
            .into();
        assert_eq!(
            (before.num_cols, before.num_lines),
            (after.num_cols, after.num_lines)
        );
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        app.set_ui_scale(1.5, &ctx);
        assert!((app.preferences.floating_scale - 1.1).abs() < 0.0001);
        app.preferences_save_at = Some(Instant::now());
        app.background_tick(&ctx);
        let saved = model::load(&directory.path().join("sessions.json"))
            .unwrap()
            .ui
            .normalize();
        assert_eq!(saved.ui_scale, 1.5);
        assert!((saved.floating_scale - 1.1).abs() < 0.0001);
    }

    #[test]
    fn entire_window_zoom_keeps_document_flush_with_both_dividers() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().into(), false, false);
        app.project_files.set_root(Some(directory.path()));
        for path in ["first.md", "second.md"] {
            std::fs::write(directory.path().join(path), "Content").unwrap();
            app.project_view.open_document(
                &ctx,
                &mut app.project_files,
                None,
                std::path::Path::new(path),
            );
            assert!(app.project_view.pin_document(&ctx, &app.project_files));
        }
        for scale in [0.97, 1.33] {
            app.set_ui_scale(scale, &ctx);
            for files in [true, false] {
                app.preferences.project_files_open = files;
                app.preferences.git_panel_open = false;
                let mut pane = egui::Rect::NOTHING;
                let output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1400.0, 800.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        app.sidebar(ui);
                        ai_terminal::project_ui::panel(
                            ui,
                            &mut app.project_files,
                            &mut app.project_view,
                            app.git.as_ref(),
                            &mut app.git_view,
                            &mut app.preferences.git_panel_open,
                            &mut app.preferences.project_files_open,
                        );
                        pane = ui.available_rect_before_wrap();
                        app.terminal(ui);
                    },
                );
                let strip = output
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        egui::Shape::Rect(r)
                            if r.fill == egui::Color32::from_rgb(23, 23, 22)
                                && r.rect.width() > pane.width() * 0.5 =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .expect("document tab strip");
                assert!(
                    (strip.left() - pane.left()).abs() * scale <= 0.51,
                    "{strip:?} / {pane:?}"
                );
                assert!(
                    (strip.right() - pane.right()).abs() * scale <= 0.51,
                    "{strip:?} / {pane:?}"
                );
            }
        }
    }

    #[test]
    fn long_source_scrollbar_reaches_the_bottom_without_changing_color() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().into(), false, false);
        app.project_files.set_root(Some(directory.path()));
        let path = std::path::Path::new("long.json");
        std::fs::write(
            directory.path().join(path),
            format!("[\"{}\"]", "text".repeat(200)),
        )
        .unwrap();
        app.project_view
            .open_document(&ctx, &mut app.project_files, None, path);
        assert!(app.project_view.pin_document(&ctx, &app.project_files));
        let mut frame = |events| {
            app.project_files.poll();
            app.project_view.poll_editors(&ctx, &mut app.project_files);
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.terminal(ui),
            )
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Rect(r)
                    if r.rect.top() > 550.0
                        && (40.0..300.0).contains(&r.rect.width())
                        && r.rect.height() <= 10.0 =>
                {
                    Some(r)
                }
                _ => None,
            })
        };
        let until = Instant::now() + Duration::from_secs(8);
        while frame(vec![egui::Event::PointerMoved(egui::pos2(320., 240.))]).is_none() {
            assert!(Instant::now() < until, "missing horizontal scrollbar");
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut settle = |pos| {
            frame(vec![egui::Event::PointerMoved(pos)]);
            for _ in 0..16 {
                frame(vec![]);
            }
            frame(vec![]).unwrap()
        };
        let idle = settle(egui::pos2(320., 240.));
        let hovered = settle(idle.rect.center());
        assert_eq!(idle.rect.height(), 2.);
        assert!(hovered.rect.height() > idle.rect.height());
        assert_eq!(idle.fill, hovered.fill);
        for thumb in [idle, hovered] {
            assert_eq!(thumb.corner_radius, egui::CornerRadius::same(1));
            assert_eq!(thumb.rect.bottom(), ctx.content_rect().bottom());
        }
    }

    #[test]
    fn entire_window_zoom_keeps_terminal_attached_to_sidebar_and_right_edge() {
        let directory = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, directory.path().into(), false, false);
        let mut session = Session::new(SessionSpec {
            id: "geometry".into(),
            name: "geometry".into(),
            directory: directory.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.backend = Some(
            TerminalBackend::new(
                933,
                ctx.clone(),
                app.pty_sender.clone(),
                egui_term::BackendSettings {
                    shell: "cmd.exe".into(),
                    args: vec!["/D".into(), "/Q".into()],
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        let pid = session.backend.as_ref().unwrap().pty_id();
        app.sessions.push(session);
        app.activate("geometry".into(), &ctx);
        let mut sidebar_physical = Vec::new();
        use model::ProjectPanel;
        for scale in [0.75, 0.97, 1.0, 1.07, 1.33, 1.5, 2.0] {
            app.set_ui_scale(scale, &ctx);
            for panel in [
                ProjectPanel::Closed,
                ProjectPanel::Files,
                ProjectPanel::Git,
                ProjectPanel::Closed,
            ] {
                app.preferences.project_files_open = panel == ProjectPanel::Files;
                app.preferences.git_panel_open = panel == ProjectPanel::Git;
                let mut pane_right = 0.0;
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1160.0 / scale, 760.0 / scale),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run_ui(input, |ui| {
                        app.sidebar(ui);
                        ai_terminal::project_ui::panel(
                            ui,
                            &mut app.project_files,
                            &mut app.project_view,
                            app.git.as_ref(),
                            &mut app.git_view,
                            &mut app.preferences.git_panel_open,
                            &mut app.preferences.project_files_open,
                        );
                        pane_right = ui.available_rect_before_wrap().right();
                        app.terminal(ui);
                    });
                }
                // At high zoom the narrow panes can hide individual header controls.
                if scale <= 1.33 {
                    let center_y = |id| ctx.read_response(id).unwrap().rect.center().y;
                    let header = center_y(egui::Id::new(("new-terminal-tab", "geometry")));
                    let check = |name| {
                        let y = center_y(egui::Id::new(name));
                        assert!(
                            (y - header).abs() * ctx.pixels_per_point() <= 1.0,
                            "{name} at {y} vs header at {header}, scale {scale}, {panel:?}"
                        );
                    };
                    check("settings-button");
                    check("sidebar-toggle");
                    if panel != ProjectPanel::Closed {
                        check("project-panel-refresh");
                    }
                }
                let rect = app.terminal_rect.unwrap();
                let screen = ctx.content_rect();
                if panel == ProjectPanel::Closed {
                    assert!((screen.right() - pane_right).abs() <= 1.0);
                } else {
                    assert!(pane_right < screen.right() - 100.0);
                }
                assert!(
                    (rect.left() - app.sidebar_right - 12.0).abs() <= 1.0,
                    "terminal detached from sidebar at {scale}: {rect:?}"
                );
                assert!(
                    (pane_right - rect.right()).abs() <= 1.0,
                    "terminal right inset at {scale} with {panel:?}: {rect:?} / {pane_right}"
                );
                assert!(
                    (screen.bottom() - rect.bottom() - 12.0).abs() <= 1.0,
                    "dead area below terminal"
                );
                assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
            }
            sidebar_physical.push(app.sidebar_right * ctx.pixels_per_point());
        }
        assert!(
            sidebar_physical.windows(2).all(|w| w[1] > w[0]),
            "sidebar did not participate in UI zoom"
        );
    }
    fn shell_metadata(name: &str, invocation: &str, source: &str) -> HookEvent {
        HookEvent {
            event_id: uuid::Uuid::new_v4().to_string(),
            local_id: "shell".into(),
            generation: "generation".into(),
            name: name.into(),
            session_id: String::new(),
            session_title: None,
            turn_id: None,
            tool_name: None,
            tool_use_id: None,
            notification_type: None,
            permission_mode: None,
            source: Some(source.into()),
            background_running: false,
            exit_code: None,
            invocation: Some(invocation.into()),
            process_id: Some(std::process::id()),
            parent_invocation: None,
            console_processes: None,
        }
    }
    #[test]
    fn pasted_preview_lifecycle_does_not_intercept_cli_input_or_mix_sessions() {
        let root = tempfile::tempdir().unwrap();
        let make = |agent| {
            Session::new(SessionSpec {
                id: "preview-fixture".into(),
                name: "Preview".into(),
                directory: root.path().into(),
                agent,
                agent_session_id: None,
                color: None,
            })
        };
        let ctx = egui::Context::default();
        let image = || egui::ColorImage::filled([16, 16], egui::Color32::GREEN);
        let mut qoder = make(Agent::QoderCn);
        let mut codex = make(Agent::Codex);
        qoder.pasted_images.push(&ctx, image());
        codex.pasted_images.push(&ctx, image());
        let mut prompt = shell_metadata("UserPromptSubmit", "fixture", "qodercn");
        prompt.session_id = "conversation".into();
        assert!(qoder.event(&prompt, false));
        assert!(qoder.pasted_images.is_empty());
        assert_eq!(codex.pasted_images.len(), 1);
        codex.codex_program(egui_term::CodexProgramStatus::Idle, false);
        assert_eq!(codex.pasted_images.len(), 1);
        codex.codex_program(egui_term::CodexProgramStatus::Working, false);
        assert_eq!(codex.pasted_images.len(), 1);
        codex.pasted_images.clear();
        codex.pasted_images.push(&ctx, image());
        codex.codex_program(egui_term::CodexProgramStatus::Question, false);
        codex.codex_program(egui_term::CodexProgramStatus::Working, false);
        assert_eq!(codex.pasted_images.len(), 1);
        codex.agent_ended();
        assert!(codex.pasted_images.is_empty());
    }

    #[test]
    fn first_image_survives_late_startup_status_but_not_genuine_conversation_switch() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let image = || egui::ColorImage::filled([8, 8], egui::Color32::GREEN);
        let make = |agent| {
            Session::new(SessionSpec {
                id: "preview-fixture".into(),
                name: "Preview".into(),
                directory: root.path().into(),
                agent,
                agent_session_id: None,
                color: None,
            })
        };
        let mut legacy = make(Agent::Codex);
        legacy.pasted_images.push(&ctx, image());
        let mut start = shell_metadata("SessionStart", "fixture", "new");
        start.session_id = "first".into();
        assert!(legacy.event(&start, false));
        assert_eq!(legacy.pasted_images.len(), 1);
        start.session_id = "second".into();
        assert!(legacy.event(&start, false));
        assert!(legacy.pasted_images.is_empty());
        let mut native = make(Agent::Codex);
        native.pasted_images.push(&ctx, image());
        native.codex_program(egui_term::CodexProgramStatus::Idle, false);
        native.codex_program(egui_term::CodexProgramStatus::Clear, false);
        assert_eq!(native.pasted_images.len(), 1);
        native.codex_program(egui_term::CodexProgramStatus::Working, false);
        assert_eq!(
            native.pasted_images.len(),
            1,
            "startup Working is not a draft submission"
        );
        native.agent_ended();
        assert!(native.pasted_images.is_empty());
        let mut shell = make(Agent::Shell);
        shell.codex_program(egui_term::CodexProgramStatus::Idle, false);
        shell.pasted_images.push(&ctx, image());
        assert!(shell.event(
            &shell_metadata("ShellAgentStarted", "fixture", "codex"),
            false
        ));
        assert_eq!(shell.pasted_images.len(), 1);
    }

    #[test]
    fn shell_icons_follow_agent_lifecycles_without_guessing_execution_status() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::new(SessionSpec {
            id: "shell".into(),
            name: "my terminal".into(),
            directory: root.path().into(),
            agent: Agent::Cmd,
            agent_session_id: None,
            color: None,
        });
        assert_eq!(session.display_agent(), Agent::Cmd);
        assert!(session.event(&shell_metadata("ShellAgentStarted", "one", "codex"), false));
        assert_eq!(session.display_agent(), Agent::Codex);
        assert_eq!(
            session.status.activity,
            Activity::Unknown,
            "a process is not proof that a turn is working"
        );
        let mut prompt = shell_metadata("UserPromptSubmit", "one", "codex");
        prompt.session_id = "actual-conversation".into();
        assert!(session.event(&prompt, false));
        assert_eq!(session.status.activity, Activity::Working);
        assert!(session.event(&shell_metadata("ShellAgentEnded", "one", "codex"), false));
        assert_eq!(session.display_agent(), Agent::Cmd);
        assert!(session.event(&shell_metadata("ShellAgentStarted", "two", "claude"), false));
        assert_eq!(session.display_agent(), Agent::Claude);
        assert!(
            !session.event(&prompt, false),
            "late previous-agent hooks must be ignored"
        );
        assert!(!session.event(&shell_metadata("ShellAgentEnded", "one", "codex"), false));
        assert_eq!(session.display_agent(), Agent::Claude);
        assert_eq!(
            session.spec.name, "my terminal",
            "automatic icons must not overwrite user names"
        );
        assert!(session.event(&shell_metadata("ShellAgentEnded", "two", "claude"), false));
        assert!(session.event(
            &shell_metadata("ShellAgentStarted", "three", "qodercn"),
            false
        ));
        assert_eq!(session.display_agent(), Agent::QoderCn);
        assert_eq!(session.status.activity, Activity::Unknown);
        let mut qoder = shell_metadata("UserPromptSubmit", "three", "qodercn");
        qoder.session_id = "qoder-history".into();
        assert!(session.event(&qoder, false));
        assert_eq!(session.status.activity, Activity::Working);
        qoder.name = "PreToolUse".into();
        qoder.tool_name = Some("AskUserQuestion".into());
        assert!(session.event(&qoder, false));
        assert_eq!(session.status.activity, Activity::Waiting);
        qoder.name = "Stop".into();
        assert!(session.event(&qoder, false));
        assert_eq!(session.status.activity, Activity::Completed);
        assert!(session.status.unread);
        session.status.acknowledge();
        assert!(!session.status.unread);
        assert!(session.event(
            &shell_metadata("ShellAgentEnded", "three", "qodercn"),
            false
        ));
        assert_eq!(session.display_agent(), Agent::Cmd);
    }

    #[test]
    fn agy_snapshots_follow_only_the_live_invocation_and_do_not_infer_completion() {
        let mut session = Session::new(SessionSpec {
            id: "agy".into(),
            name: "shell".into(),
            directory: PathBuf::new(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        session.unnamed = true;
        assert!(session.event(&shell_metadata("ShellAgentStarted", "live", "agy"), false));
        let mut frame = shell_metadata("AntigravityStatus", "previous", "agy");
        frame.session_id = "first".into();
        frame.notification_type = Some("working".into());
        assert!(!session.event(&frame, false));
        frame.invocation = Some("live".into());
        frame.session_title = Some("Notebook".into());
        assert!(session.event(&frame, false));
        assert!(session.adopt_hook_title(&frame));
        assert_eq!(session.spec.name, "Notebook");
        assert_eq!(session.status.activity, Activity::Working);
        for (name, expected) in [
            ("tool_use", Activity::Working),
            ("confirmation", Activity::Waiting),
            ("idle", Activity::Idle),
            ("error", Activity::Failed),
        ] {
            frame.notification_type = Some(name.into());
            assert!(session.event(&frame, false));
            assert_eq!(session.status.activity, expected);
            assert_eq!(session.status.unread, expected == Activity::Failed);
        }
        session.status.acknowledge();
        assert!(session.event(&frame, false));
        assert!(!session.status.unread);
        frame.session_id = "second".into();
        frame.notification_type = Some("idle".into());
        assert!(session.event(&frame, false));
        assert_eq!(session.status.session_id.as_deref(), Some("second"));
        assert!(session.event(&shell_metadata("ShellAgentEnded", "live", "agy"), false));
        assert!(!session.event(&frame, false));
        assert_eq!(session.display_agent(), Agent::Shell);
    }

    #[test]
    fn identity_only_agents_are_recognized_without_invented_status() {
        let mut session = Session::new(SessionSpec {
            id: "identity-only".into(),
            name: "my terminal".into(),
            directory: PathBuf::new(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        for (source, agent) in [
            ("kimi", Agent::Kimi),
            ("zcode", Agent::ZCode),
            ("traecli", Agent::Trae),
            ("agy", Agent::Antigravity),
            ("qoder", Agent::Qoder),
        ] {
            assert!(session.event(&shell_metadata("ShellAgentStarted", source, source), false));
            assert_eq!(session.display_agent(), agent);
            assert_eq!(session.status.activity, Activity::Unknown);
            assert!(session.event(&shell_metadata("ShellAgentEnded", source, source), false));
            assert_eq!(session.display_agent(), Agent::Shell);
            assert_eq!(session.status.activity, Activity::Idle);
        }
    }

    #[test]
    fn nested_shell_icons_restore_each_level_without_restarting_the_terminal() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().join("data"), false, false);
        use_built_helper(&mut app);
        app.new_shell(Agent::Cmd, &ctx);
        let session = &mut app.sessions[0];
        let pid = session.backend.as_ref().unwrap().pty_id();
        let mut powershell = shell_metadata("ShellStarted", "powershell-one", "powershell");
        powershell.console_processes = Some(vec![pid]);
        assert!(session.event(&powershell, true));
        assert_eq!(session.display_agent(), Agent::Shell);
        // A detached shell and an unrelated parent cannot steal the active icon.
        let mut detached = shell_metadata("ShellStarted", "detached", "bash");
        detached.parent_invocation = Some("powershell-one".into());
        detached.console_processes = Some(vec![0]);
        assert!(!session.event(&detached, true));
        let mut cmd = shell_metadata("ShellStarted", "cmd-two", "cmd");
        cmd.console_processes = Some(vec![pid]);
        assert!(!session.event(&cmd, true));
        cmd.parent_invocation = Some("powershell-one".into());
        assert!(session.event(&cmd, true));
        assert_eq!(session.display_agent(), Agent::Cmd);
        let mut agent = shell_metadata("ShellAgentStarted", "agent-one", "codex");
        assert!(!session.event(&agent, true));
        agent.parent_invocation = Some("cmd-two".into());
        assert!(session.event(&agent, true));
        assert_eq!(session.display_agent(), Agent::Codex);
        agent.name = "ShellAgentEnded".into();
        assert!(session.event(&agent, true));
        assert_eq!(session.display_agent(), Agent::Cmd);
        cmd.name = "ShellEnded".into();
        assert!(session.event(&cmd, true));
        assert_eq!(session.display_agent(), Agent::Shell);
        assert!(!session.event(&cmd, true));
        powershell.name = "ShellEnded".into();
        assert!(session.event(&powershell, true));
        assert_eq!(session.display_agent(), Agent::Cmd);
        assert_eq!(session.spec.agent, Agent::Cmd);
        assert_eq!(session.backend.as_ref().unwrap().pty_id(), pid);
        assert!(!session.status.unread);
    }
    #[test]
    fn shell_status_follows_in_process_resume_and_keeps_completion_after_selection() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::new(SessionSpec {
            id: "shell".into(),
            name: "terminal".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        });
        assert!(session.event(&shell_metadata("ShellAgentStarted", "run", "claude"), true));
        let mut e = shell_metadata("SessionStart", "run", "startup");
        e.session_id = "initial".into();
        assert!(session.event(&e, true));
        e.source = Some("resume".into());
        e.session_id = "restored".into();
        assert!(session.event(&e, true));
        e.name = "UserPromptSubmit".into();
        assert!(session.event(&e, true));
        assert_eq!(session.status.activity, Activity::Working);
        e.name = "Stop".into();
        assert!(session.event(&e, true));
        session.status.acknowledge();
        assert_eq!(session.status.activity, Activity::Completed);
        assert!(!session.status.unread);
        assert_eq!(session.display_agent(), Agent::Claude);
    }
    #[test]
    fn new_terminals_use_active_cwd_and_keep_existing_agent_sessions() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("recent project");
        std::fs::create_dir(&project).unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().join("data"), false, false);
        app.sessions.push(Session::new(SessionSpec {
            id: "legacy".into(),
            name: "saved Codex".into(),
            directory: project.clone(),
            agent: Agent::Codex,
            agent_session_id: Some("old-conversation".into()),
            color: None,
        }));
        app.active = Some("legacy".into());
        app.new_shell(Agent::Cmd, &ctx);
        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.sessions[1].spec.directory, project);
        assert_eq!(app.sessions[1].spec.agent, Agent::Cmd);
        assert_eq!(
            app.sessions[0].spec.agent_session_id.as_deref(),
            Some("old-conversation")
        );
        assert_eq!(app.last_directory, Some(project));
    }
    fn use_built_helper(app: &mut App) {
        let exe = std::env::current_exe().unwrap();
        let helper = exe
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("ai-terminal-hook.exe");
        assert!(helper.is_file(), "Cargo must build the companion binary");
        app.helper = Ok(helper);
    }

    pub(super) fn missing_project(root: &std::path::Path, ctx: &egui::Context) -> App {
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.join("data"), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.sessions.push(Session::new(SessionSpec {
            id: "moved".into(),
            name: "网站项目".into(),
            directory: root.join("missing"),
            agent: Agent::Cmd,
            agent_session_id: Some("saved-conversation".into()),
            color: Some(model::SessionColor::Blue),
        }));
        app.activate("moved".into(), ctx);
        assert!(app.sessions[0].backend.is_none());
        assert!(app.project_files.root.is_none());
        assert!(app.sessions[0].directory_issue.is_some());
        app
    }

    #[test]
    fn directory_recovery_preserves_identity_and_never_replaces_a_live_terminal() {
        for (language, scale, retry) in [
            (i18n::Language::ZhCn, 1.25, false),
            (i18n::Language::En, 1.5, true),
        ] {
            let root = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let mut app = missing_project(root.path(), &ctx);
            i18n::apply(&ctx, language);
            ctx.set_pixels_per_point(scale);
            let original = root.path().join("missing");
            let target = if retry {
                original.clone()
            } else {
                root.path().join("home")
            };
            std::fs::create_dir(&target).unwrap();
            app.sessions[0].directory_issue.as_mut().unwrap().default = root.path().join("home");
            let labels = if retry {
                ["Use default folder", "Choose folder…", "Retry"]
            } else {
                ["返回默认目录", "选择目录…", "重试"]
            };
            let bounds = |out: egui::FullOutput| {
                labels.map(|label| {
                    out.shapes
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            egui::Shape::Text(text) if text.galley.text() == label => {
                                Some(text.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label}"))
                })
            };
            let _ = frame(&mut app, &ctx, vec![]);
            let expected = bounds(frame(&mut app, &ctx, vec![]));
            let pos = expected[if retry { 2 } else { 0 }].center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for event in [
                egui::Event::PointerMoved(pos),
                egui::Event::PointerGone,
                egui::Event::PointerMoved(pos),
                pointer(true),
            ] {
                assert_eq!(bounds(frame(&mut app, &ctx, vec![event])), expected);
                assert_eq!(app.sessions[0].spec.directory, original);
            }
            let _ = frame(&mut app, &ctx, vec![pointer(false)]);
            let session = &app.sessions[0];
            assert!(session.directory_issue.is_none(), "{:?}", session.error);
            let pid = session.backend.as_ref().unwrap().pty_id();
            assert_eq!(session.spec.directory, target);
            assert_eq!(app.last_directory.as_ref(), Some(&target));
            assert_eq!(
                app.recover_directory(0, None, &ctx).unwrap_err().code,
                "session_running"
            );
            assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
            if !retry {
                let saved = model::load(&root.path().join("data/sessions.json")).unwrap();
                let [spec] = saved.sessions.as_slice() else {
                    panic!("expected one session")
                };
                assert_eq!(spec.id, "moved");
                assert_eq!(spec.name, "网站项目");
                assert_eq!(spec.directory, target);
                assert_eq!(spec.agent_session_id.as_deref(), Some("saved-conversation"));
                assert_eq!(spec.color, Some(model::SessionColor::Blue));
                assert!(!original.exists());
            }
        }
    }

    #[test]
    fn directory_recovery_rechecks_folders_and_saves_before_switching() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = missing_project(root.path(), &ctx);
        let original = root.path().join("missing");
        let file = root.path().join("regular-file");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(
            app.recover_directory(0, Some(file.clone()), &ctx)
                .unwrap_err()
                .code,
            "invalid_directory"
        );
        let data = std::mem::replace(&mut app.directory, file);
        assert_eq!(
            app.recover_directory(0, Some(root.path().into()), &ctx)
                .unwrap_err()
                .code,
            "save_failed"
        );
        app.directory = data;
        assert_eq!(app.sessions[0].spec.directory, original);
        assert!(app.sessions[0].backend.is_none());
        std::fs::create_dir(&original).unwrap();
        assert_eq!(
            app.recover_directory(0, None, &ctx).unwrap_err().code,
            "directory_available"
        );
        assert_eq!(app.sessions[0].spec.directory, original);
    }

    #[test]
    fn bash_fallback_preserves_session_identity_and_saves_the_actual_shell() {
        for name in ["Git Bash", "我的会话 👩🏽‍💻"] {
            let root = tempfile::tempdir().unwrap();
            let ctx = egui::Context::default();
            let creation = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = App::new(&creation, root.path().join("data"), false, false);
            use_built_helper(&mut app);
            app.startup_pending = false;
            let mut session = Session::new(SessionSpec {
                id: "missing-bash".into(),
                name: name.into(),
                directory: root.path().into(),
                agent: Agent::Bash,
                agent_session_id: Some("saved-conversation".into()),
                color: Some(model::SessionColor::Blue),
            });
            session.error = Some("Git Bash was not found".into());
            session.fallback_shell = Some(Agent::Cmd);
            app.sessions.push(session);
            app.active = Some("missing-bash".into());
            app.use_fallback_shell(0, Agent::Cmd, &ctx);
            let session = &app.sessions[0];
            assert!(
                session.backend.is_some(),
                "{}",
                session.error.as_deref().unwrap_or("")
            );
            assert_eq!(session.display_agent(), Agent::Cmd);
            assert_eq!(
                session.spec.name,
                if name == "Git Bash" { "CMD" } else { name }
            );
            assert_eq!(session.spec.id, "missing-bash");
            assert_eq!(session.spec.directory, root.path());
            assert_eq!(session.spec.color, Some(model::SessionColor::Blue));
            assert_eq!(
                session.spec.agent_session_id.as_deref(),
                Some("saved-conversation")
            );
            let pid = session.backend.as_ref().unwrap().pty_id();
            // A stale/double click must keep the existing shell process.
            app.use_fallback_shell(0, Agent::Cmd, &ctx);
            assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
            app.persist();
            assert_eq!(
                model::load(&root.path().join("data/sessions.json"))
                    .unwrap()
                    .sessions[0]
                    .agent,
                Agent::Cmd
            );
        }
    }

    #[test]
    fn restored_tabs_open_shells_on_selection_without_launching_saved_agents() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace {
            sessions: [Agent::Codex, Agent::Claude, Agent::Cmd]
                .into_iter()
                .enumerate()
                .map(|(i, agent)| SessionSpec {
                    id: format!("saved-{i}"),
                    name: format!("项目 👩🏽‍💻 {i}"),
                    directory: root.path().into(),
                    agent,
                    agent_session_id: Some(format!("history-{i}")),
                    color: None,
                })
                .collect(),
            active: Some("saved-1".into()),
            ..Default::default()
        };
        model::save(&root.path().join("sessions.json"), &workspace).unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, root.path().into(), false, false);
        use_built_helper(&mut app);
        assert!(app.sessions.iter().all(|s| s.backend.is_none()));
        assert_eq!(app.sessions[0].spec.agent, Agent::Shell);
        assert_eq!(app.sessions[1].spec.agent, Agent::Shell);
        assert_eq!(app.sessions[2].spec.agent, Agent::Cmd);
        assert_eq!(
            app.sessions[1].spec.agent_session_id.as_deref(),
            Some("history-1")
        );
        assert_eq!(app.sessions[1].spec.name, "项目 👩🏽‍💻 1");
        ctx.begin_pass(egui::RawInput::default());
        app.background_tick(&ctx);
        let _ = ctx.end_pass();
        assert!(
            app.sessions[0].backend.is_none(),
            "hidden tabs must not all launch at startup"
        );
        let pid = app.sessions[1]
            .backend
            .as_ref()
            .expect("selected shell starts immediately")
            .pty_id();
        assert!(app.sessions[1].detected_agent.is_none());
        assert_eq!(app.sessions[1].status.activity, Activity::Idle);
        app.set_session_color("saved-1", Some(model::SessionColor::Pink));
        app.persist();
        assert_eq!(
            model::load(&root.path().join("sessions.json"))
                .unwrap()
                .sessions[1]
                .color,
            Some(model::SessionColor::Pink)
        );
        app.activate("saved-0".into(), &ctx);
        assert!(app.sessions[0].backend.is_some());
        app.activate("saved-1".into(), &ctx);
        assert_eq!(app.sessions[1].spec.color, Some(model::SessionColor::Pink));
        assert_eq!(
            app.sessions[1].backend.as_ref().unwrap().pty_id(),
            pid,
            "switching keeps the live shell"
        );
    }

    #[test]
    fn empty_workspace_centers_the_new_terminal_button_and_opens_the_shell_menu() {
        for language in [i18n::Language::ZhCn, i18n::Language::En] {
            for width in [260.0, 900.0] {
                let ctx = egui::Context::default();
                ai_terminal::appearance::setup(&ctx);
                i18n::apply(&ctx, language);
                let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 510.0));
                let frame = |events| {
                    ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(area),
                            events,
                            focused: true,
                            ..Default::default()
                        },
                        |ui| {
                            egui::CentralPanel::default()
                                .frame(egui::Frame::NONE)
                                .show(ui, empty_terminal);
                        },
                    )
                };
                frame(vec![]);
                let output = frame(vec![]);
                let title_label = language.resolve().text("打开一个终端", "Open a terminal");
                let title = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == title_label => {
                            Some(text.galley.rect.translate(text.pos.to_vec2()))
                        }
                        _ => None,
                    })
                    .unwrap();
                let button = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect)
                            if rect.fill == chrome::PRIMARY
                                && rect.rect.height() == chrome::CONTROL =>
                        {
                            Some(rect.rect)
                        }
                        _ => None,
                    })
                    .unwrap();
                assert!((title.center().x - area.center().x).abs() <= 1.0);
                assert!((button.center().x - area.center().x).abs() <= 1.0);
                assert!((title.union(button).center().y - area.center().y).abs() <= 1.0);
                let pos = button.center();
                for pressed in [true, false] {
                    frame(vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]);
                }
                assert!(egui::Popup::is_any_open(&ctx));
            }
        }
    }

    #[test]
    fn empty_workspace_hides_the_floating_viewport_and_restores_it_when_populated() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, root.path().into(), false, false);
        ctx.set_embed_viewports(false);
        app.preferences.floating_enabled = true;
        let visible = |app: &mut App| {
            ctx.run_ui(egui::RawInput::default(), |_| app.manage_floating(&ctx))
                .viewport_output
                .contains_key(&ai_terminal::floating::viewport_id())
        };

        assert!(!visible(&mut app));
        app.sessions.push(Session::new(SessionSpec {
            id: "fixture".into(),
            name: "PowerShell".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        }));
        assert!(visible(&mut app));
        let position = app.preferences.floating_position_pixels;
        let session = app.sessions.pop().unwrap();
        assert!(!visible(&mut app));
        assert!(app.preferences.floating_enabled);
        assert_eq!(app.preferences.floating_position_pixels, position);
        app.sessions.push(session);
        assert!(visible(&mut app));
    }

    #[test]
    fn empty_workspace_opens_one_powershell_without_a_start_screen() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, root.path().into(), false, false);
        use_built_helper(&mut app);
        for _ in 0..2 {
            ctx.begin_pass(egui::RawInput::default());
            app.background_tick(&ctx);
            let _ = ctx.end_pass();
        }
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.sessions[0].spec.agent, Agent::Shell);
        assert!(app.sessions[0].backend.is_some());
        assert_eq!(
            app.active.as_deref(),
            Some(app.sessions[0].spec.id.as_str())
        );
    }
    #[test]
    fn floating_avatars_select_the_primary_tab_and_keep_files_and_shells() {
        use ai_terminal::{floating::Action, project_ui::TerminalAction};
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.last_directory = Some(root.path().into());
        app.new_shell(Agent::Cmd, &ctx);
        let owner = app.active.clone().unwrap();
        let primary = app.sessions[0].backend.as_ref().unwrap().pty_id();
        app.terminal_action(0, TerminalAction::New(Agent::Cmd), &ctx);
        let manual = app.project_view.active_terminal().unwrap();
        let child = app.sessions[0].terminals[0].backend.pty_id();
        app.new_shell(Agent::Cmd, &ctx);
        let other = app.active.clone().unwrap();
        let select = |app: &mut App| {
            app.terminal_focus_pending = false;
            app.floating_action(Action::Activate(owner.clone()), &ctx);
            assert_eq!(app.active.as_ref(), Some(&owner));
            assert!(app.terminal_focus_pending);
            assert!(app.project_view.active_terminal().is_none());
            assert!(!app.project_view.document_active());
            assert!(app.project_files.file.is_none());
            assert!(app.project_view.terminal_label(manual).is_some());
            assert_eq!(app.sessions[0].terminals[0].backend.pty_id(), child);
            assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), primary);
        };
        select(&mut app);
        let path = std::path::Path::new("notes.md");
        std::fs::write(root.path().join(path), "notes").unwrap();
        for switch in [false, true] {
            app.open_project_file(path, &ctx);
            assert!(app.project_view.document_active());
            if switch {
                app.activate(other.clone(), &ctx);
            }
            select(&mut app);
            app.open_project_file(path, &ctx);
            assert!(app.close_project_document(&ctx, false));
            assert_eq!(app.project_view.active_terminal(), Some(manual));
            app.floating_action(Action::Activate("missing".into()), &ctx);
            assert_eq!(app.project_view.active_terminal(), Some(manual));
            select(&mut app);
        }
    }

    #[test]
    fn island_selection_restores_existing_pty_and_position_and_disable_are_saved() {
        use ai_terminal::floating::Action;
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        use_built_helper(&mut app);
        app.startup_pending = false;
        app.new_shell(Agent::Cmd, &ctx);
        app.new_shell(Agent::Cmd, &ctx);
        let id = app.sessions[0].spec.id.clone();
        let pid = app.sessions[0].backend.as_ref().unwrap().pty_id();
        app.sessions[0].status.activity = Activity::Completed;
        app.sessions[0].status.unread = true;
        let second = app.sessions[1].spec.id.clone();
        app.sessions[1].status.unread = true;
        app.group_action(ai_terminal::sidebar::GroupAction::Create(id.clone()), &ctx);
        assert_eq!(app.group_edit, Some((true, id.clone())));
        app.group_edit = None;
        app.groups.push(model::SessionGroup {
            id: "team".into(),
            name: "开发队".into(),
            members: vec![id.clone()],
        });
        app.group_action(
            ai_terminal::sidebar::GroupAction::Assign(second.clone(), Some("team".into())),
            &ctx,
        );
        assert_eq!(app.groups[0].members.len(), 2);
        app.can_draw = false;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .minimized = Some(true);
        ctx.begin_pass(input);
        app.floating_action(Action::Activate(id.clone()), &ctx);
        let _ = ctx.end_pass();
        assert_eq!(app.active.as_deref(), Some(id.as_str()));
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert_eq!(app.sessions[0].status.activity, Activity::Completed);
        assert!(!app.sessions[0].status.unread);
        assert!(app.sessions[1].status.unread);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        app.preferences.floating_enabled = true;
        app.floating_action(Action::Position([-320.0, 80.0]), &ctx);
        assert_eq!(
            app.preferences.floating_position_pixels,
            Some([-320.0, 80.0])
        );
        app.preferences.floating_border = false;
        let _ = ctx.run_ui(egui::RawInput::default(), |_| app.manage_floating(&ctx));
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        let accepted_position = app.preferences.floating_position_pixels;
        app.floating_action(Action::Disable, &ctx);
        assert!(!app.preferences.floating_enabled);
        app.dirty = true;
        app.persist();
        let saved = model::load(&root.path().join("sessions.json")).unwrap();
        assert_eq!(saved.groups, app.groups);
        app.group_action(
            ai_terminal::sidebar::GroupAction::Dissolve("team".into()),
            &ctx,
        );
        assert!(app.groups.is_empty());
        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.sessions[0].backend.as_ref().unwrap().pty_id(), pid);
        assert!(!saved.ui.floating_border);
        assert!(!saved.ui.floating_enabled);
        assert_eq!(saved.ui.floating_position_pixels, accepted_position);
    }
    #[test]
    fn island_stays_on_screen_when_the_session_count_grows() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        app.startup_pending = false;
        app.preferences.floating_enabled = true;
        app.preferences.floating_position_pixels = Some([1_000_000.0, 30.0]);
        let make = |i| {
            Session::new(SessionSpec {
                id: format!("session-{i}"),
                name: format!("Session {i}"),
                directory: root.path().into(),
                agent: Agent::Shell,
                agent_session_id: None,
                color: None,
            })
        };
        app.sessions.push(make(0));
        let frame = |app: &mut App| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 800.0),
                    )),
                    ..Default::default()
                },
                |_| app.manage_floating(&ctx),
            )
        };
        frame(&mut app);
        let first = app.preferences.floating_position_pixels.unwrap();
        for i in 1..8 {
            app.sessions.push(make(i));
        }
        frame(&mut app);
        let second = app.preferences.floating_position_pixels.unwrap();
        let (_, first_width) = ai_terminal::floating::centered_geometry(&ctx, 1, Some(first));
        let (_, second_width) = ai_terminal::floating::centered_geometry(&ctx, 8, Some(second));
        assert!(
            (first[0] + first_width * ctx.pixels_per_point() / 2.0
                - second[0]
                - second_width * ctx.pixels_per_point() / 2.0)
                .abs()
                < 0.1,
            "changing session count must preserve the monitor's horizontal center"
        );
        assert_eq!(
            ai_terminal::floating::geometry(&ctx, app.sessions.len(), Some(second)).0,
            second
        );
    }
    #[test]
    fn island_migrates_legacy_logical_position_to_physical_pixels() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        app.startup_pending = false;
        app.preferences.floating_enabled = true;
        app.preferences.floating_position = Some([300.0, 80.0]);
        assert!(app.preferences.floating_position_pixels.is_none());
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                ..Default::default()
            },
            |_| app.manage_floating(&ctx),
        );
        let pos = app.preferences.floating_position_pixels.unwrap();
        assert!((pos[1] - 80.0 * ctx.pixels_per_point()).abs() < 0.1);
        assert_eq!(app.preferences.floating_position, Some([300.0, 80.0]));
        app.dirty = true;
        app.persist();
        let restored = model::load(&root.path().join("sessions.json")).unwrap();
        assert_eq!(restored.ui.floating_position_pixels, Some(pos));
    }

    #[test]
    fn main_zoom_keeps_floating_size_and_own_zoom_recenters() {
        let root = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let creation = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&creation, root.path().into(), false, false);
        app.startup_pending = false;
        app.preferences.floating_enabled = true;
        app.preferences.floating_position_pixels = Some([200.0, 80.0]);
        app.sessions.push(Session::new(SessionSpec {
            id: "zoom-test".into(),
            name: "Zoom test".into(),
            directory: root.path().into(),
            agent: Agent::Shell,
            agent_session_id: None,
            color: None,
        }));
        let frame = |app: &mut App| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 800.0),
                    )),
                    ..Default::default()
                },
                |_| app.manage_floating(&ctx),
            )
        };
        frame(&mut app);
        let initial = app.preferences.floating_position_pixels.unwrap();
        for zoom in [0.71_f32, 1.0, 1.5] {
            ctx.set_zoom_factor(zoom);
            let out = frame(&mut app);
            let current = app.preferences.floating_position_pixels.unwrap();
            assert_eq!(
                current, initial,
                "main zoom must preserve physical placement"
            );
            assert!(
                (current[1] - initial[1]).abs() < 0.1,
                "y position changed at {zoom}"
            );
            let child = &out.viewport_output[&ai_terminal::floating::viewport_id()];
            assert!((child.builder.inner_size.unwrap().y * ctx.zoom_factor() - 48.0).abs() < 0.01);
            assert_eq!(
                child.repaint_delay,
                Duration::ZERO,
                "zoom {zoom} must wake the child to apply its native geometry"
            );
            // Actual physical resizing is checked by island_zoom_probe on both
            // native monitors; this headless test cannot execute HWND events.
        }
        for scale in [0.71, 1.42, 2.0] {
            app.preferences.floating_scale = scale;
            let out = frame(&mut app);
            let position = app.preferences.floating_position_pixels.unwrap();
            let centered = ai_terminal::floating::centered_geometry_at_scale(
                &ctx,
                app.sessions.len(),
                Some(position),
                scale,
            )
            .0;
            assert!((position[0] - centered[0]).abs() < 0.1);
            assert!((position[1] - initial[1]).abs() < 0.1);
            let child = &out.viewport_output[&ai_terminal::floating::viewport_id()];
            assert!(
                (child.builder.inner_size.unwrap().y * ctx.zoom_factor() - 48.0 * scale).abs()
                    < 0.01
            );
        }
        app.preferences.floating_scale = 1.0;
        app.preferences.floating_position_pixels = Some([1_000_000.0, 80.0]);
        app.floating_session_count = None;
        frame(&mut app);
        ctx.set_zoom_factor(2.0);
        frame(&mut app);
        let edge = app.preferences.floating_position_pixels.unwrap();
        assert_eq!(
            ai_terminal::floating::geometry(&ctx, app.sessions.len(), Some(edge)).0,
            edge,
            "zooming near the edge keeps the floating window in the work area"
        );
    }
}
