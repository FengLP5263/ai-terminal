//! App-owned remote chat gateway. Pairing and session routing are independent.
use super::{Agent, Session, chrome, tr};
use ai_terminal::dialogs;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[path = "wechat/cng.rs"]
mod cng;
#[path = "wechat/codex.rs"]
mod codex;
#[path = "wechat/enterprise.rs"]
mod enterprise;
#[path = "wechat/feishu.rs"]
mod feishu;
#[path = "wechat/https.rs"]
mod https;
#[path = "wechat/ilink.rs"]
mod ilink;
#[path = "wechat/live.rs"]
mod live;
#[path = "wechat/media.rs"]
mod media;

use ai_terminal::{
    bridge::Bridge,
    sidebar::RemoteChannel as Channel,
    status::{Activity, HookEvent},
};

#[path = "wechat/control.rs"]
mod control;
#[path = "wechat/routing.rs"]
mod routing;
#[path = "wechat/threads.rs"]
mod threads;
use routing::{Binding, Pending, Routing};

#[derive(Clone)]
enum Target {
    Codex(codex::Target),
    Composer(std::path::PathBuf),
}
impl Target {
    fn validate(&self, guard: &Guard, name: Option<&str>) -> Result<()> {
        match self {
            Self::Codex(target) => codex::validate(target, guard, name),
            Self::Composer(_) => guard.check(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Error {
    Stopped,
    Codex,
    Target,
    Login,
    Expired,
    Network,
    Timeout,
    Rejected,
    Busy,
    Occupied,
    Waiting,
    TaskFailed,
    Draft,
    Scrolled,
    Selection,
    PasteUnavailable,
    PasteMismatch,
    InvalidInput,
    Unconfirmed,
    Media,
    Attachment,
    Bot,
    FeishuCli,
    PairTimeout,
    Feishu,
}
type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn label(self, ctx: &egui::Context) -> &'static str {
        match self {
            Self::Bot => tr(
                ctx,
                "机器人连接失败，请检查凭据、长连接配置和收发权限。",
                "Check the bot credentials, long connection settings and messaging permissions.",
            ),
            Self::FeishuCli => tr(
                ctx,
                "未找到 lark-cli。请安装并配置飞书官方 CLI 后重试。",
                "Install and configure the official lark-cli, then retry.",
            ),
            Self::PairTimeout => tr(
                ctx,
                "配对码已过期，请重新连接。",
                "Pairing code expired. Connect again.",
            ),
            Self::Feishu => tr(
                ctx,
                "飞书连接失败。请检查 lark-cli、机器人权限和消息事件订阅。",
                "Check lark-cli, bot permissions and the Feishu message subscription.",
            ),
            Self::Codex => tr(
                ctx,
                "无法连接本机 Codex 共享服务。请检查会话是否仍在运行。",
                "Check that the local Codex shared session is running.",
            ),
            Self::Target => tr(
                ctx,
                "会话未运行，或工作目录与所选终端不一致。",
                "The thread is unavailable or belongs to a different folder.",
            ),
            Self::Expired => tr(
                ctx,
                "二维码或连接已过期，请重新扫码。",
                "The code or connection expired. Scan again.",
            ),
            Self::Login | Self::Rejected => tr(
                ctx,
                "微信未能完成请求，请在手机上检查 ClawBot 连接。",
                "WeChat declined the request. Check ClawBot on your phone.",
            ),
            Self::Network | Self::Timeout => tr(
                ctx,
                "微信连接中断，请检查网络后重试。",
                "WeChat connection failed. Check the network and retry.",
            ),
            _ => tr(ctx, "连接已结束。", "Connection ended."),
        }
    }
}

#[derive(Default, Clone)]
struct Guard(Arc<AtomicBool>);
impl Guard {
    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Acquire) {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }
    fn sleep(&self, duration: Duration) -> Result<()> {
        let deadline = Instant::now() + duration;
        loop {
            self.check()?;
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(Duration::from_millis(200)));
        }
    }
}

#[derive(Default)]
enum Stage {
    #[default]
    Setup,
    Qr(qrcode::QrCode),
    Scanned,
    Pair(String),
    Pin(bool),
    Confirm(String),
    WechatOnline(String),
    Reconnecting(bool),
    DeliveryFailed,
    Online,
    Working,
    Message(Guard, live::Request),
    Steer(Guard, live::Request),
    Failed(Error),
}

struct Worker {
    routing: Routing,
    guard: Guard,
    updates: SyncSender<Stage>,
    input: Receiver<String>,
    ctx: egui::Context,
}
impl Worker {
    fn update(&self, state: Stage) -> Result<()> {
        self.notifier()(state)
    }
    // The receive thread may report connectivity, but never takes ownership
    // of desktop pairing input.
    fn notifier(&self) -> impl Fn(Stage) -> Result<()> + Send + Sync + '_ {
        let (guard, updates, ctx) = (&self.guard, &self.updates, &self.ctx);
        move |state| {
            guard.check()?;
            updates.send(state).map_err(|_| Error::Stopped)?;
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            Ok(())
        }
    }
    fn confirm(&self, owner: String) -> Result<()> {
        self.update(Stage::Confirm(owner))?;
        // The provider has verified the peer. Wait for local consent, even when
        // there is no Agent yet. Closing an unconfirmed dialog drops the sender.
        match self.input.recv() {
            Ok(value) if value == "connect" => self.guard.check(),
            _ => Err(Error::Stopped),
        }
    }
    fn input(&self, deadline: Instant) -> Result<String> {
        let wait = deadline.saturating_duration_since(Instant::now());
        self.input.recv_timeout(wait).map_err(|_| Error::Expired)
    }
}

// Recover only the receive transport after pairing. Keep the approved peer,
// replay filter and route outside this loop. Never retry a send or Agent input.
fn reconnect<T>(
    guard: &Guard,
    notify: impl Fn(Stage) -> Result<()>,
    mut connect: impl FnMut() -> Result<T>,
    mut wait: impl FnMut(Duration) -> Result<()>,
) -> Result<T> {
    notify(Stage::Reconnecting(true))?;
    let mut delay = 2;
    loop {
        wait(Duration::from_secs(delay))?;
        guard.check()?;
        match connect() {
            Err(Error::Network | Error::Timeout) => delay = (delay * 2).min(30),
            result => {
                let transport = result?;
                guard.check()?;
                notify(Stage::Reconnecting(false))?;
                return Ok(transport);
            }
        }
    }
}

struct Connection {
    guard: Guard,
    updates: Receiver<Stage>,
    input: SyncSender<String>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.guard.0.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Chat {
    credentials: enterprise::Credentials,
    pin: String,
    stage: Stage,
    reconnecting: bool,
    // Keep the current step mounted during the request, including PIN and consent.
    waiting_since: Option<f64>,
    step_since: Option<f64>,
    link: Option<Connection>,
    routing: Routing,
    turn: Option<live::Turn>,
    pending: Option<Pending>,
    recheck: Option<Pending>,
    refresh: bool,
    checked_name: Option<String>,
    route_error: bool,
}
impl Drop for Chat {
    fn drop(&mut self) {
        self.routing.clear()
    }
}
impl Chat {
    fn pause(&mut self) {
        self.routing.clear();
        self.pending = None;
        self.recheck = None;
        self.refresh = false;
        self.checked_name = None;
        self.turn = None;
        self.route_error = false;
    }
    fn online(&self) -> bool {
        matches!(
            self.stage,
            Stage::WechatOnline(_) | Stage::Online | Stage::Working | Stage::DeliveryFailed
        )
    }
    fn awaiting_phone(&self) -> bool {
        matches!(self.stage, Stage::Qr(_) | Stage::Scanned | Stage::Pin(_))
    }
    fn observe(&mut self, session: &Session, event: Option<&HookEvent>) {
        let Some(route) = self.routing.current() else {
            return;
        };
        if route.binding.id != session.spec.id {
            return;
        }
        if !route.binding.ready(session) {
            self.pause();
        } else if route.binding.agent == Agent::Codex && session.status.activity == Activity::Idle {
            self.refresh = true;
        } else if let Some(turn) = &mut self.turn {
            if route.binding.agent == Agent::Kimi {
                turn.observe(session.status.activity, turn.awaiting_start());
            } else if let Some(event) = event {
                turn.hook(session.status.activity, event);
            }
        }
    }
    fn tick(&mut self, sessions: &mut [Session], ctx: &egui::Context, bridge: Option<&Bridge>) {
        if self.link.is_none() {
            return;
        }
        if let Some(route) = self.routing.current()
            && !self.check_route(&route, sessions, ctx)
        {
            self.pause();
            // Closing the destination normally leaves an idle, paired account.
            self.route_error = sessions.iter().any(|s| route.binding.same_instance(s));
        }
        while let Some(link) = &self.link {
            let stage = match link.updates.try_recv() {
                Ok(stage) => stage,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Stage::Failed(Error::Stopped),
            };
            // Transport health is independent of the current task and route.
            if let Stage::Reconnecting(retrying) = stage {
                self.reconnecting = retrying;
                continue;
            }
            if let Stage::Steer(guard, request) = stage {
                if guard.check().is_ok()
                    && let Some(route) = self.routing.current()
                    && route.active()
                    && Arc::ptr_eq(&guard.0, &route.guard.0)
                    && let Some(turn) = &mut self.turn
                {
                    turn.steer(request, route.binding.agent);
                }
                continue;
            }
            if let Stage::Message(guard, request) = stage {
                if guard.check().is_ok()
                    && let Some(route) = self.routing.current()
                    && Arc::ptr_eq(&guard.0, &route.guard.0)
                {
                    self.turn = Some(live::Turn::new(request, route.binding.agent));
                }
                continue;
            }
            self.waiting_since = None;
            if !self.online() {
                let same_form = matches!(
                    (&self.stage, &stage),
                    (Stage::Setup, Stage::Failed(_)) | (Stage::Pin(_), Stage::Pin(_))
                );
                self.step_since = (!same_form).then(|| ctx.input(|i| i.time));
            }
            if matches!(stage, Stage::Pair(_)) {
                self.credentials = Default::default();
            }
            self.stage = stage;
            if matches!(self.stage, Stage::Failed(_)) {
                self.pause();
                self.reconnecting = false;
                self.link = None;
                break;
            }
        }
        // Validation may finish before the account handshake. The worker
        // must never see a route until both have succeeded.
        if self.online()
            && let Some(p) = &self.pending
        {
            match p.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                Ok(Ok(target)) => {
                    let session = sessions
                        .iter()
                        .find(|s| p.binding.ready(s) && s.codex_name == p.binding.codex_name);
                    if let Some(s) = session {
                        self.checked_name.clone_from(&p.binding.codex_name);
                        self.routing.bind(s, target);
                    }
                    self.pending = None;
                    self.route_error = session.is_none();
                }
                _ => {
                    self.pending = None;
                    self.route_error = true;
                }
            }
        }
        if let Some(turn) = &mut self.turn
            && let Some(route) = self.routing.current()
            && let Some(session) = sessions.iter_mut().find(|s| route.binding.ready(s))
            && let Some(result) = turn.advance(session, ctx, bridge)
        {
            turn.finish(result);
            self.turn = None;
        }
    }

    // Check just this loaded thread on a native conversation change, focus
    // return or opening the manager. No idle timer or history scan.
    fn check_route(
        &mut self,
        route: &routing::Route,
        sessions: &[Session],
        ctx: &egui::Context,
    ) -> bool {
        let Some(s) = sessions.iter().find(|s| route.binding.ready(s)) else {
            return false;
        };
        if route.guard.check().is_err() {
            return false;
        }
        if !matches!(route.target, Target::Codex(_)) {
            return true;
        }
        if self.checked_name != s.codex_name {
            route.checking_title.store(true, Ordering::Release);
        }
        if let Some(check) = &self.recheck {
            match check.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(Ok(_)) => self.checked_name.clone_from(&check.binding.codex_name),
                _ => return false,
            }
            self.recheck = None;
        }
        let changed = self.checked_name != s.codex_name;
        route.checking_title.store(changed, Ordering::Release);
        if changed || self.refresh {
            self.refresh = false;
            let Ok(p) = Pending::validate(Binding::new(s), route.target.clone(), ctx) else {
                return false;
            };
            self.recheck = Some(p);
        }
        true
    }

    fn start_route(&mut self, ctx: &egui::Context, binding: Binding, target: Target) {
        if self.pending.is_some() || self.waiting_since.is_some() {
            return;
        }
        let pairing = matches!(self.stage, Stage::Confirm(_));
        if !pairing && !self.online() {
            return;
        }
        let Ok(pending) = Pending::validate(binding, target, ctx) else {
            self.route_error = true;
            return;
        };
        if pairing && !self.submit(ctx, "connect".into()) {
            return;
        }
        self.pause();
        self.pending = Some(pending);
    }

    fn start(&mut self, ctx: &egui::Context, channel: Channel) {
        if self.link.is_some() {
            return;
        }
        let credentials = self.credentials.take_for_connection();
        let (tx, updates) = mpsc::sync_channel(8);
        let (input, rx) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let worker = Worker {
            guard: guard.clone(),
            updates: tx,
            input: rx,
            ctx: ctx.clone(),
            routing: self.routing.clone(),
        };
        self.stage = Stage::Setup;
        self.waiting_since = Some(ctx.input(|i| i.time));
        ctx.request_repaint();
        self.link = Some(Connection {
            guard,
            updates,
            input,
        });
        if std::thread::Builder::new()
            .name("im-channel".into())
            .spawn(move || {
                let result = match channel {
                    Channel::Wechat => ilink::run(&worker),
                    Channel::DingTalk | Channel::WeCom => {
                        enterprise::run(&worker, channel, credentials).map_err(|e| match e {
                            Error::Stopped | Error::PairTimeout => e,
                            _ => Error::Bot,
                        })
                    }
                    Channel::Feishu => feishu::run(&worker).map_err(|e| match e {
                        Error::Stopped | Error::FeishuCli | Error::PairTimeout => e,
                        _ => Error::Feishu,
                    }),
                };
                if let Err(e) = result {
                    let _ = worker.update(Stage::Failed(e));
                }
            })
            .is_err()
        {
            self.link = None;
            self.waiting_since = None;
            self.stage = Stage::Failed(Error::Stopped);
        }
    }
    fn submit(&mut self, ctx: &egui::Context, value: String) -> bool {
        if self.waiting_since.is_none()
            && self
                .link
                .as_ref()
                .is_some_and(|link| link.input.try_send(value).is_ok())
        {
            self.waiting_since = Some(ctx.input(|i| i.time));
            ctx.request_repaint();
            return true;
        }
        false
    }
}

#[derive(Default)]
pub(super) struct Gateway {
    pub open: bool,
    selected: Channel,
    channels: [Chat; Channel::ALL.len()],
    choice: Option<Binding>,
    suggest_target: bool,
    threads: threads::Picker,
}
impl Gateway {
    fn index(channel: Channel) -> usize {
        channel as usize
    }
    fn occupied(&self, index: usize, binding: &Binding) -> bool {
        self.channels.iter().enumerate().any(|(i, c)| {
            i != index
                && (c
                    .routing
                    .current()
                    .is_some_and(|r| r.binding.conflicts(binding))
                    || c.pending
                        .as_ref()
                        .is_some_and(|p| p.binding.conflicts(binding)))
        })
    }
    // A terminal may serve many channels, but its Codex thread must be
    // consistent across them. Include pending routes to cover simultaneous pairing.
    fn other_threads(&self, index: usize) -> impl Iterator<Item = (String, String)> + '_ {
        self.channels
            .iter()
            .enumerate()
            .filter(move |(i, _)| *i != index)
            .flat_map(|(_, chat)| {
                let current = chat.routing.current().and_then(|route| {
                    Some((route.binding.id.clone(), route.target.thread()?.to_owned()))
                });
                let pending = chat
                    .pending
                    .as_ref()
                    .and_then(|p| Some((p.binding.id.clone(), p.thread.clone()?)));
                current.into_iter().chain(pending)
            })
    }
    fn thread_conflict(&self, index: usize, id: &str, thread: &str) -> bool {
        self.other_threads(index)
            .any(|(other_id, other_thread)| (id == other_id) != (thread == other_thread))
    }
    fn chat(&self) -> &Chat {
        &self.channels[Self::index(self.selected)]
    }
    fn choose(&mut self, choice: Option<Binding>) {
        self.suggest_target = false;
        self.threads = choice
            .as_ref()
            .and_then(|b| {
                b.known_thread().or_else(|| {
                    self.other_threads(Self::index(self.selected))
                        .find(|(id, _)| b.agent == Agent::Codex && *id == b.id)
                        .map(|(_, thread)| thread)
                })
            })
            .map(threads::Picker::pinned)
            .unwrap_or_default();
        self.choice = choice;
    }
    pub fn manage(&mut self, channel: Channel) {
        self.selected = channel;
        self.channels[Self::index(channel)].refresh = true;
        self.choose(None);
        self.suggest_target = true;
        self.open = true;
    }
    pub fn select(&mut self, session: &Session, channel: Channel) {
        self.manage(channel);
        self.choose(Some(Binding::new(session)));
    }
    pub fn observe(&mut self, s: &Session, event: Option<&HookEvent>) {
        for c in &mut self.channels {
            c.observe(s, event)
        }
    }
    pub fn tick(&mut self, sessions: &mut [Session], ctx: &egui::Context, bridge: Option<&Bridge>) {
        let focused = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        for (i, c) in self.channels.iter_mut().enumerate() {
            c.refresh |= focused && c.routing.current().is_some();
            let notify_on_failure = c.link.is_some() && !c.awaiting_phone();
            let validating = c.pending.as_ref().is_some_and(|p| {
                self.selected == Channel::ALL[i] && self.choice.as_ref() == Some(&p.binding)
            });
            c.tick(sessions, ctx, bridge);
            if validating && c.pending.is_none() && !c.route_error {
                self.choice = None;
                self.threads = Default::default();
            }
            if notify_on_failure && c.link.is_none() && !self.open {
                self.open = true;
                self.selected = Channel::ALL[i];
            }
        }
        let Some(b) = self.choice.as_ref() else {
            return;
        };
        let Some(session) = sessions.iter().find(|s| b.same_instance(s)) else {
            self.choose(None);
            return;
        };
        if !b.matches(session) {
            // A right-click can precede SessionStart. Only learn the first
            // identity for that launch. Never follow a conversation switch.
            let first = b.conversation.is_none()
                && self.chat().pending.is_none()
                && self
                    .threads
                    .id()
                    .is_none_or(|id| Some(id) == session.status.session_id.as_deref());
            self.choose(first.then(|| Binding::new(session)));
        } else if b.codex_name != session.codex_name {
            self.choose(Some(Binding::new(session)));
        } else if self.threads.loading() {
            let unique_terminal = !sessions.iter().any(|s| {
                s.spec.id != b.id
                    && s.display_agent() == Agent::Codex
                    && s.spec.directory == b.directory
                    && Binding::running(s)
            });
            self.threads.poll(unique_terminal, b.codex_name.as_deref());
        }
    }
    pub fn channels_for(&self, session: &Session) -> Vec<Channel> {
        Channel::ALL
            .into_iter()
            .filter(|&channel| {
                let chat = &self.channels[Self::index(channel)];
                chat.online()
                    && chat
                        .routing
                        .current()
                        .is_some_and(|route| route.active() && route.binding.matches(session))
            })
            .collect()
    }

    pub fn online(&self) -> bool {
        self.channels.iter().any(Chat::online)
    }
    pub fn status_button(&mut self, ui: &mut egui::Ui) {
        let mut online = Channel::ALL
            .into_iter()
            .filter(|&c| self.channels[Self::index(c)].online());
        let Some(first) = online.next() else { return };
        let label = match online.count() {
            0 => first.label(ui.ctx()).to_owned(),
            rest => format!("IM ×{}", rest + 1),
        };
        let paused = self.channels.iter().any(|c| {
            c.online()
                && (c.reconnecting
                    || matches!(c.stage, Stage::DeliveryFailed)
                    || c.routing.current().is_none_or(|r| !r.active()))
        });
        let color = if paused {
            ui.visuals().warn_fg_color
        } else {
            chrome::COMPLETED
        };
        if ui
            .add_sized(
                [64., chrome::CONTROL],
                egui::Button::new(egui::RichText::new(label).color(color)).frame(false),
            )
            .on_hover_text(tr(
                ui.ctx(),
                "管理远程对话与目标会话",
                "Manage remote chat and routing",
            ))
            .clicked()
        {
            self.manage(first)
        }
    }
    fn suggest(&mut self, sessions: &[Session], active: Option<&str>) {
        let chat = self.chat();
        if !self.suggest_target
            || !(chat.online() || matches!(chat.stage, Stage::Confirm(_)))
            || chat.waiting_since.is_some()
            || chat.pending.is_some()
            || chat.routing.current().is_some()
        {
            return;
        }
        let i = Self::index(self.selected);
        let candidates = sessions
            .iter()
            .filter(|s| Binding::running(s))
            .filter_map(|s| {
                let b = Binding::new(s);
                (b.ready(s)
                    && !self.occupied(i, &b)
                    && !b
                        .known_thread()
                        .is_some_and(|id| self.thread_conflict(i, &b.id, &id)))
                .then_some(b)
            });
        let mut unique = None;
        for (index, binding) in candidates.enumerate() {
            if active == Some(binding.id.as_str()) {
                self.choose(Some(binding));
                return;
            }
            unique = (index == 0).then_some(binding);
        }
        if unique.is_some() {
            self.choose(unique);
        }
    }
    pub fn show(&mut self, ctx: &egui::Context, sessions: &[Session], active: Option<&str>) {
        if !self.open {
            return;
        }
        self.suggest(sessions, active);
        let width = dialogs::content_width(ctx);
        let mut open = true;
        dialogs::window(
            egui::Id::new("im-gateway"),
            Channel::menu_title(ctx),
            &mut open,
            width,
        )
        .modal()
        .show(ctx, |ui| self.content(ui, ctx, sessions, width));
        self.open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !self.open {
            self.dismiss();
        }
    }
    fn dismiss(&mut self) {
        self.open = false;
        for chat in &mut self.channels {
            // The phone can approve a QR before the polling worker publishes
            // the result. Dismissing the view must not revoke that login.
            chat.pin.clear();
            let approved = matches!(chat.stage, Stage::Confirm(_)) && chat.waiting_since.is_some();
            if !chat.online() && !chat.awaiting_phone() && !approved {
                *chat = Chat::default();
            }
        }
        self.choose(None);
    }
    fn channel_tabs(&mut self, ui: &mut egui::Ui, width: f32) {
        const GAP: f32 = 4.0;
        const HEIGHT: f32 = 36.0;
        let items = Channel::ALL.map(|channel| {
            let (icon, label) = channel.item(ui.ctx());
            let text = ui.painter().layout_no_wrap(
                label.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                egui::Color32::PLACEHOLDER,
            );
            (channel, icon, text)
        });
        let icon_slot = Channel::ICON_SIZE + GAP;
        let single_row = items.len() <= 4
            && items
                .iter()
                .all(|(_, _, text)| icon_slot + text.size().x + 10.0 <= width / items.len() as f32);
        let columns = if single_row { items.len() } else { 2 };
        let cell = egui::vec2(width / columns as f32, HEIGHT);
        let (strip, _) = ui.allocate_exact_size(
            egui::vec2(width, HEIGHT * items.len().div_ceil(columns) as f32),
            egui::Sense::hover(),
        );

        // Resolve clicks before painting so only one indicator is visible on the release frame.
        let responses = Channel::ALL.map(|channel| {
            let index = Self::index(channel);
            let offset = egui::vec2((index % columns) as f32, (index / columns) as f32) * cell;
            let rect = egui::Rect::from_min_size(strip.min + offset, cell);
            let id = ui.make_persistent_id(("im-channel", channel));
            let response = ui.interact(rect, id, egui::Sense::click());
            if response.clicked() && self.selected != channel {
                self.manage(channel);
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        });
        let pixel = 1.0 / ui.pixels_per_point();
        for ((channel, icon, text), response) in items.into_iter().zip(responses) {
            let selected = channel == self.selected;
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    selected,
                    channel.label(ui.ctx()),
                )
            });
            let rect = response.rect;
            let painter = ui.painter();
            if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
                let fill = if response.is_pointer_button_down_on() {
                    ui.visuals().widgets.active.bg_fill
                } else {
                    chrome::SELECTED
                };
                painter.rect_filled(rect.shrink2(egui::vec2(1.0, 3.0)), 4.0, fill);
            }
            let (thickness, color) = if selected {
                (2.0, chrome::WORKING)
            } else {
                (pixel, chrome::BORDER)
            };
            painter.rect_filled(
                egui::Rect::from_min_max(
                    rect.left_bottom() - egui::vec2(0.0, thickness),
                    rect.right_bottom(),
                ),
                0.0,
                color,
            );
            let x = if single_row {
                rect.center().x - (icon_slot + text.size().x) * 0.5
            } else {
                rect.left() + 8.0
            };
            let y = rect.center().y - 1.0;
            icon.paint_at(
                ui,
                egui::Rect::from_center_size(
                    egui::pos2(x + Channel::ICON_SIZE * 0.5, y),
                    egui::Vec2::splat(Channel::ICON_SIZE),
                ),
            );
            let pos = egui::pos2(x + icon_slot, y - text.size().y * 0.5);
            painter.galley(
                pos,
                text,
                if selected {
                    egui::Color32::WHITE
                } else {
                    ui.visuals().weak_text_color()
                },
            );
        }
    }
    fn content(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        sessions: &[Session],
        width: f32,
    ) {
        dialogs::body(ui);
        self.channel_tabs(ui, width);
        ui.add_space(6.);
        let channel = self.selected;
        ui.scope_builder(egui::UiBuilder::new().id_salt(("im-step", channel)), |ui| {
            self.channel_body(ui, ctx, sessions, width)
        });
    }

    fn channel_body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        sessions: &[Session],
        width: f32,
    ) {
        let channel = self.selected;
        let form_height = if width < 320. { 190. } else { 146. };
        let body_height = form_height + chrome::CONTROL + 2. * dialogs::GAP;
        // A stable body keeps the centered window and channel tabs anchored.
        // Only the incoming step fades in; never hide the whole window.
        let chat = &mut self.channels[Self::index(channel)];
        let waiting = chat.waiting_since;
        ui.set_min_height(body_height);
        if let Some(start) = chat.step_since.take() {
            let t = ((ctx.input(|i| i.time) - start) / 0.16).clamp(0., 1.) as f32;
            if t < 1. {
                ui.multiply_opacity(1. - 0.45 * (1. - t).powi(2));
                chat.step_since = Some(start);
                ctx.request_repaint();
            }
        }

        match &chat.stage {
            Stage::Setup | Stage::Failed(_) => {
                let error = match chat.stage {
                    Stage::Failed(e) => Some(e),
                    _ => None,
                };
                let ready = ui.vertical(|ui| {
                    ui.set_min_height(form_height);
                    if matches!(channel, Channel::Wechat | Channel::Feishu) {
                        ui.add_space((form_height - 28.) * 0.5);
                        ui.vertical_centered(|ui| {
                            if let Some(error) = error {
                                ui.colored_label(chrome::FAILED, error.label(ctx));
                            } else if channel == Channel::Wechat {
                                ui.label(tr(ctx,"微信扫码连接 ClawBot","Scan with WeChat to connect ClawBot"));
                            } else {
                                ui.label(tr(ctx,"飞书机器人","Feishu bot")).on_hover_text(tr(ctx,"使用已订阅「接收消息」的 lark-cli 机器人。","Use lark-cli with a bot subscribed to Receive message."));
                            }
                        });
                        true
                    } else {
                        chat.credentials.form(channel, ui, width, waiting.is_some(), error)
                    }
                }).inner;
                let label = match channel {
                    Channel::Wechat => tr(ctx, "获取微信二维码", "Get WeChat QR code"),
                    Channel::Feishu => tr(ctx, "连接飞书机器人", "Connect Feishu bot"),
                    Channel::DingTalk => tr(ctx, "连接钉钉机器人", "Connect DingTalk bot"),
                    Channel::WeCom => tr(ctx, "连接企业微信机器人", "Connect WeCom bot"),
                };
                let progress = if channel == Channel::Wechat {
                    tr(ctx, "正在获取二维码…", "Getting QR code…")
                } else {
                    tr(ctx, "正在连接…", "Connecting…")
                };
                ui.add_space(dialogs::GAP);
                if primary(ui, label, width, ready, waiting.map(|t| (t, progress))) {
                    chat.start(ctx, channel);
                }
            }
            Stage::Qr(_) | Stage::Scanned => {
                let side = (body_height - chrome::CONTROL - dialogs::GAP).min(width);
                let hint = if let Stage::Qr(code) = &chat.stage {
                    ui.vertical_centered(|ui| paint_qr(ui, code, side));
                    tr(ctx, "微信扫码并确认", "Scan in WeChat")
                } else {
                    ui.vertical_centered(|ui| {
                        ui.set_min_height(side);
                        ui.add_space((side - chrome::CONTROL) * 0.5);
                        ui.label(tr(ctx, "请在微信中确认", "Confirm in WeChat"));
                    });
                    tr(ctx, "已扫码", "Scanned")
                };
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [width - CANCEL_WIDTH - dialogs::GAP, chrome::CONTROL],
                        egui::Label::new(hint).truncate(),
                    );
                    if cancel_login(ui) {
                        *chat = Chat::default();
                    }
                });
            }
            Stage::Pair(code) => {
                ui.add_space(36.);
                ui.vertical_centered(|ui| {
                    ui.label(tr(
                        ctx,
                        "3 分钟内私聊机器人发送配对码",
                        "Send this code privately to the bot within 3 minutes.",
                    ));
                    ui.add_space(dialogs::GAP);
                    ui.monospace(code);
                    if ui
                        .button(tr(ctx, "复制配对码", "Copy pairing code"))
                        .clicked()
                    {
                        ctx.copy_text(code.clone());
                    }
                });
            }
            Stage::Pin(retry) => {
                ui.vertical(|ui| {
                    ui.set_min_height(form_height);
                    ui.label(tr(
                        ctx,
                        "请输入微信显示的验证码",
                        "Enter the code shown in WeChat",
                    ));
                    ui.add_sized(
                        [width, chrome::CONTROL],
                        egui::TextEdit::singleline(&mut chat.pin)
                            .interactive(waiting.is_none())
                            .hint_text(if waiting.is_some() {
                                "••••••"
                            } else {
                                ""
                            })
                            .password(true)
                            .char_limit(12),
                    );
                    if *retry && waiting.is_none() {
                        ui.colored_label(
                            chrome::FAILED,
                            tr(ctx, "验证码不正确，请重试。", "Incorrect code. Try again."),
                        );
                    }
                });
                ui.add_space(dialogs::GAP);
                let valid = !chat.pin.is_empty() && chat.pin.bytes().all(|b| b.is_ascii_digit());
                ui.horizontal(|ui| {
                    if primary(
                        ui,
                        tr(ctx, "验证", "Verify"),
                        width - CANCEL_WIDTH - dialogs::GAP,
                        valid,
                        waiting.map(|t| (t, tr(ctx, "正在验证…", "Verifying…"))),
                    ) {
                        let pin = std::mem::take(&mut chat.pin);
                        chat.submit(ctx, pin);
                    }
                    if cancel_login(ui) {
                        *chat = Chat::default();
                    }
                });
            }
            Stage::Confirm(_)
            | Stage::WechatOnline(_)
            | Stage::Reconnecting(_)
            | Stage::DeliveryFailed
            | Stage::Online
            | Stage::Working
            | Stage::Message(..)
            | Stage::Steer(..) => {
                self.route_controls(ui, ctx, sessions, width, form_height);
            }
        }
    }
    fn route_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        sessions: &[Session],
        width: f32,
        form_height: f32,
    ) {
        let i = Self::index(self.selected);
        if let Stage::Confirm(owner) = &self.chat().stage {
            let label = format!("{}  ·  …{owner}", self.selected.label(ctx));
            let waiting = self.chat().waiting_since;
            let target = ui
                .vertical(|ui| {
                    ui.set_min_height(form_height);
                    ui.label(egui::RichText::new(label).strong());
                    ui.label(tr(
                        ctx,
                        "允许该账号发起任务、接收回复和收发附件？",
                        "Allow tasks, replies and attachments for this account?",
                    ));
                    self.target_picker(ui, ctx, sessions, width)
                })
                .inner;
            ui.add_space(dialogs::GAP);
            let only = tr(ctx, "仅连接", "Pair only");
            if !sessions.iter().any(Binding::running) {
                if primary(
                    ui,
                    only,
                    width,
                    true,
                    waiting.map(|t| (t, tr(ctx, "连接中…", "Pairing…"))),
                ) {
                    self.channels[i].submit(ctx, "connect".into());
                }
                return;
            }
            ui.horizontal(|ui| {
                let pair_width = (width * 0.35).max(74.);
                let forward_width = width - pair_width - ui.spacing().item_spacing.x;
                if ui
                    .add_enabled_ui(waiting.is_none(), |ui| {
                        ui.add_sized(
                            [pair_width, chrome::CONTROL],
                            egui::Button::new(only).truncate(),
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.channels[i].submit(ctx, "connect".into());
                }
                let label = if width < 280. {
                    tr(ctx, "连接并转发", "Pair & route")
                } else {
                    tr(ctx, "连接并转发", "Connect & forward")
                };
                if primary(
                    ui,
                    label,
                    forward_width,
                    target.is_some(),
                    waiting
                        .filter(|_| self.channels[i].pending.is_some())
                        .map(|t| (t, tr(ctx, "连接中…", "Pairing…"))),
                ) && let Some((binding, target)) = target
                {
                    self.channels[i].start_route(ctx, binding, target);
                }
            });
            return;
        }
        let route = self.chat().routing.current();
        let current = route
            .as_ref()
            .and_then(|r| sessions.iter().find(|s| r.binding.matches(s)));
        let retrying = self.chat().reconnecting;
        let undelivered = matches!(self.chat().stage, Stage::DeliveryFailed);
        let status = if retrying {
            tr(ctx, "正在重连…", "Reconnecting…")
        } else if route.as_ref().is_some_and(|r| !r.active()) {
            tr(ctx, "正在核对会话…", "Checking conversation…")
        } else if current.is_none() {
            tr(
                ctx,
                "已连接 · 等待选择会话",
                "Connected · no session selected",
            )
        } else if undelivered {
            tr(
                ctx,
                "已连接 · 上次回复发送失败",
                "Connected · last reply failed",
            )
        } else if matches!(self.chat().stage, Stage::Working) {
            tr(ctx, "已连接 · 正在处理消息", "Connected · processing")
        } else {
            tr(ctx, "已连接 · 正在转发", "Connected · forwarding")
        };
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(8.), egui::Sense::hover());
            ui.painter().circle_filled(
                dot.center(),
                3.,
                if retrying || undelivered {
                    ui.visuals().warn_fg_color
                } else {
                    chrome::COMPLETED
                },
            );
            if !retrying
                && let Stage::WechatOnline(suffix) = &self.chat().stage
                && current.is_none()
            {
                ui.label(format!(
                    "{} · …{suffix}",
                    tr(ctx, "微信已连接", "WeChat connected")
                ));
            } else {
                ui.label(status);
            }
            if let Some(s) = current
                && self.choice.is_some()
            {
                ui.add(egui::Label::new(egui::RichText::new(&s.spec.name).strong()).truncate())
                    .on_hover_text(s.spec.directory.to_string_lossy());
            }
        });
        if self.chat().route_error {
            ui.colored_label(
                chrome::FAILED,
                tr(
                    ctx,
                    "会话不可用，请重新选择。",
                    "Session unavailable. Choose again.",
                ),
            );
        }
        ui.add(egui::Separator::default().spacing(0.));
        let target = self.target_picker(ui, ctx, sessions, width);
        let label = if route.is_some() {
            tr(ctx, "切换会话", "Switch target")
        } else if matches!(self.chat().stage, Stage::WechatOnline(_)) {
            tr(ctx, "授权并转发", "Allow forwarding")
        } else {
            tr(ctx, "开始转发", "Start forwarding")
        };
        if primary(
            ui,
            label,
            width,
            target.is_some() && !retrying,
            self.chat()
                .pending
                .as_ref()
                .map(|p| (p.started, tr(ctx, "正在验证会话…", "Checking session…"))),
        ) && let Some((binding, target)) = target
        {
            self.channels[i].start_route(ctx, binding, target);
        }
        ui.horizontal(|ui| {
            let w = (width - ui.spacing().item_spacing.x) / 2.;
            if ui
                .add_enabled_ui(
                    route.is_some() || self.channels[i].pending.is_some(),
                    |ui| {
                        ui.add_sized(
                            [w, chrome::CONTROL],
                            egui::Button::new(tr(ctx, "暂停转发", "Pause")),
                        )
                    },
                )
                .inner
                .clicked()
            {
                if self.choice.is_none()
                    && let Some(r) = &route
                {
                    self.choose(Some(r.binding.clone()));
                    if let Some(id) = r.target.thread() {
                        self.threads = threads::Picker::pinned(id.to_owned());
                    }
                }
                self.channels[i].pause()
            }
            if ui
                .add_sized(
                    [w, chrome::CONTROL],
                    egui::Button::new(
                        egui::RichText::new(tr(ctx, "断开连接", "Disconnect"))
                            .color(chrome::FAILED),
                    ),
                )
                .clicked()
            {
                self.channels[i] = Chat::default();
                self.choose(None);
            }
        });
    }
    fn target_picker(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        sessions: &[Session],
        width: f32,
    ) -> Option<(Binding, Target)> {
        let i = Self::index(self.selected);
        let route = self.chat().routing.current();
        let choice = self
            .choice
            .as_ref()
            .or_else(|| route.as_ref().map(|r| &r.binding))
            .and_then(|b| sessions.iter().find(|s| b.matches(s)));
        let mut next = None;
        let validating = self.chat().pending.is_some() || self.chat().waiting_since.is_some();
        let running = sessions.iter().any(Binding::running);
        ui.add_enabled_ui(!validating && running, |ui| {
            let combo = egui::ComboBox::from_id_salt(("im-target", i))
                .width(width)
                .truncate()
                .selected_text(choice.map(session_label).unwrap_or_else(|| {
                    if running {
                        tr(ctx, "选择运行中的会话", "Choose a running session")
                    } else {
                        tr(ctx, "暂无运行中的会话", "No running sessions")
                    }
                    .to_owned()
                }))
                .show_ui(ui, |ui| {
                    for s in sessions.iter().filter(|s| Binding::running(s)) {
                        let binding = Binding::new(s);
                        let available = !self.occupied(i, &binding);
                        let title = session_label(s);
                        let r = ui.add_enabled(
                            available,
                            chrome::tab_button(
                                choice.is_some_and(|c| c.spec.id == s.spec.id),
                                egui::Button::new(title).truncate(),
                            ),
                        );
                        if r.on_hover_text(s.spec.directory.to_string_lossy())
                            .clicked()
                        {
                            next = Some(binding)
                        }
                    }
                });
            if let Some(s) = choice {
                combo
                    .response
                    .on_hover_text(s.spec.directory.to_string_lossy());
            }
        });
        if let Some(next) = next {
            self.choose(Some(next))
        }
        let mut target = None;
        ui.vertical(|ui| {
            // Keep the action anchored while a conversation is discovered or selected.
            ui.set_min_height(chrome::CONTROL);
            let Some(b) = self
                .choice
                .as_ref()
                .or_else(|| route.as_ref().map(|r| &r.binding))
            else {
                return;
            };
            if b.agent == Agent::Codex && self.choice.is_some() {
                ui.add_enabled_ui(!validating, |ui| {
                    self.threads
                        .show(ui, &b.directory, b.codex_name.as_deref(), width)
                });
            }
            let thread = self.threads.id();
            let valid = if b.agent == Agent::Codex {
                self.threads.target(b)
            } else {
                b.target("")
            };
            let ready = sessions.iter().any(|s| b.ready(s));
            let occupied =
                self.occupied(i, b) || thread.is_some_and(|id| self.thread_conflict(i, &b.id, id));
            if occupied {
                ui.weak(tr(
                    ctx,
                    "对话与已连接的终端不一致。",
                    "Conversation does not match the linked terminal.",
                ));
            } else if !ready {
                ui.weak(tr(ctx, "等待会话状态连接。", "Waiting for session status."));
            }
            if ready && !occupied && (b.agent != Agent::Codex || self.choice.is_none()) {
                let cwd = match route.as_ref().map(|r| &r.target) {
                    Some(Target::Codex(t)) if self.choice.is_none() => &t.directory,
                    _ => &b.directory,
                };
                let folder = threads::project_label(&b.directory, cwd);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("\u{eab2}")
                            .font(egui::FontId::new(
                                15.,
                                egui::FontFamily::Name("codicons".into()),
                            ))
                            .color(chrome::COMPLETED),
                    );
                    ui.add(egui::Label::new(folder).truncate())
                        .on_hover_text(cwd.to_string_lossy());
                });
            }
            if ready
                && !occupied
                && !validating
                && self.choice.is_some()
                && !route
                    .as_ref()
                    .is_some_and(|r| r.binding == *b && r.target.thread() == thread)
            {
                target = valid.map(|t| (b.clone(), t));
            }
        });
        target
    }
}
const CANCEL_WIDTH: f32 = 72.;
fn cancel_login(ui: &mut egui::Ui) -> bool {
    let label = tr(ui.ctx(), "取消", "Cancel");
    ui.add_sized(
        [CANCEL_WIDTH, chrome::CONTROL],
        chrome::tab_button(false, egui::Button::new(label).truncate()),
    )
    .clicked()
}

fn session_label(session: &Session) -> String {
    let agent = session.display_agent().label();
    if session.spec.name.eq_ignore_ascii_case(agent) {
        agent.to_owned()
    } else {
        format!("{} · {agent}", session.spec.name)
    }
}

fn primary(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    enabled: bool,
    pending: Option<(f64, &str)>,
) -> bool {
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    // Disable immediately. Fast replies never show a one-frame spinner.
    let progress = pending.and_then(|(start, text)| {
        let left = 0.15 - (now - start);
        if left > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
            None
        } else {
            Some((text, (-left / 0.1).min(1.) as f32))
        }
    });
    let interactive = enabled && pending.is_none();
    let (_, rect) = ui.allocate_space(egui::vec2(width, chrome::CONTROL));
    let sense = if interactive {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let response = ui.interact(rect, ui.make_persistent_id(("im-primary", label)), sense);
    let text = progress.map_or(label, |(text, _)| text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, interactive, text));
    let fill = if interactive && response.is_pointer_button_down_on() {
        egui::Color32::from_rgb(20, 78, 131)
    } else if interactive && response.hovered() {
        egui::Color32::from_rgb(28, 105, 176)
    } else {
        egui::Color32::from_rgb(24, 92, 156)
    };
    let strength = if enabled || pending.is_some() {
        1.
    } else {
        0.5
    };
    ui.painter()
        .rect_filled(rect, chrome::PANEL_RADIUS, fill.gamma_multiply(strength));
    let color = egui::Color32::WHITE.gamma_multiply(strength);
    let text = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        color,
    );
    let gap = if progress.is_some() { 22. } else { 0. };
    let pos = rect.center() - text.size() * 0.5 + egui::vec2(gap * 0.5, 0.);
    if let Some((_, opacity)) = progress
        && ui.is_rect_visible(rect)
    {
        // A constant-length arc stays visible at every angle.
        let center = egui::pos2(pos.x - 15., rect.center().y);
        let tau = std::f32::consts::TAU;
        let phase = now.fract() as f32 * tau;
        let points = (0..=22)
            .map(|i| center + egui::Vec2::angled(phase + tau * i as f32 / 30.) * 6.)
            .collect();
        ui.painter().add(egui::Shape::line(
            points,
            egui::Stroke::new(1.7, color.gamma_multiply(opacity)),
        ));
        ui.ctx().request_repaint_after(Duration::from_millis(32));
    }
    ui.painter().galley(pos, text, color);
    interactive
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
}

fn paint_qr(ui: &mut egui::Ui, code: &qrcode::QrCode, side: f32) {
    let n = code.width();
    let ppp = ui.ctx().pixels_per_point();
    let side = side.min(212.);
    let pitch = ((side * ppp / (n + 8) as f32).floor().max(1.)) / ppp;
    let (slot, _) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
    let rect =
        egui::Rect::from_center_size(slot.center(), egui::Vec2::splat((n + 8) as f32 * pitch));
    ui.painter().rect_filled(rect, 4., egui::Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if code[(x, y)] == qrcode::Color::Dark {
                let pos = rect.min + egui::vec2((x + 4) as f32, (y + 4) as f32) * pitch;
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(pos, egui::Vec2::splat(pitch)),
                    0.,
                    egui::Color32::BLACK,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn session(id: &str) -> Session {
        Session::new(ai_terminal::model::SessionSpec {
            id: id.into(),
            name: "same name".into(),
            directory: "same-directory".into(),
            agent: Agent::Codex,
            agent_session_id: None,
            color: None,
        })
    }

    #[test]
    fn channel_labels_stay_put_on_hover_press_and_selection() {
        use ai_terminal::i18n::{self, Language};
        use egui::{Event, Rect};
        let session = session("codex");
        for language in [Language::ZhCn, Language::En] {
            let ctx = egui::Context::default();
            ai_terminal::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            for zoom in [0.88, 1.0, 1.33, 2.0] {
                ctx.set_zoom_factor(zoom);
                for width in [360., 344., 343., 280., 200.] {
                    let mut chat = Gateway::default();
                    chat.select(&session, Channel::Feishu);
                    let mut frame = |events: Vec<Event>| {
                        let mut hits = [Rect::NOTHING; Channel::ALL.len()];
                        let hover = events.iter().find_map(|event| match event {
                            Event::PointerMoved(pos) => Some(*pos),
                            _ => None,
                        });
                        let mut height = 0.;
                        let out = ctx.run_ui(
                            egui::RawInput {
                                events,
                                ..Default::default()
                            },
                            |ui| {
                                ui.set_width(width);
                                chat.content(ui, &ctx, std::slice::from_ref(&session), width);
                                hits = Channel::ALL.map(|channel| {
                                    ui.read_response(ui.make_persistent_id(("im-channel", channel)))
                                        .unwrap()
                                        .rect
                                });
                                height = ui.min_rect().height();
                            },
                        );
                        let labels = Channel::ALL.map(|channel| {
                            out.shapes
                                .iter()
                                .find_map(|s| match &s.shape {
                                    egui::Shape::Text(t)
                                        if t.galley.job.text == channel.label(&ctx) =>
                                    {
                                        Some(Rect::from_min_size(t.pos, t.galley.size()))
                                    }
                                    _ => None,
                                })
                                .unwrap()
                        });
                        let icons = Channel::ALL.map(|channel| {
                            let (image, _) = channel.item(&ctx);
                            let egui::ImageSource::Texture(texture) = image.source(&ctx) else {
                                panic!("missing channel texture");
                            };
                            out.shapes
                                .iter()
                                .find(|s| s.shape.texture_id() == texture.id)
                                .expect("channel icon")
                                .shape
                                .visual_bounding_rect()
                        });
                        if let Some(pos) = hover
                            && let Some(hit) = hits.iter().find(|rect| rect.contains(pos))
                        {
                            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                                egui::Shape::Rect(r) if r.fill == chrome::SELECTED && r.rect.contains(pos) && hit.contains_rect(r.rect))));
                        }
                        let indicators = out
                            .shapes
                            .iter()
                            .filter_map(|s| match &s.shape {
                                egui::Shape::Rect(r)
                                    if r.fill == chrome::WORKING && r.rect.height() == 2.0 =>
                                {
                                    Some(r.rect)
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        let active = hits[Gateway::index(chat.selected)];
                        assert_eq!(indicators.len(), 1);
                        assert_eq!(indicators[0].x_range(), active.x_range());
                        assert_eq!(indicators[0].bottom(), active.bottom());
                        ((labels, icons, hits, height), chat.selected)
                    };
                    frame(vec![]);
                    let (layout, _) = frame(vec![]);
                    let (labels, icons, hits, _) = layout;
                    let wide = hits[0].top() == hits[2].top();
                    if width == 360. || width <= 280. {
                        assert_eq!(wide, width == 360., "{language:?} {zoom} {width}");
                    }
                    for (i, rect) in hits.iter().enumerate() {
                        assert!(rect.contains_rect(icons[i]) && rect.contains_rect(labels[i]));
                        assert!(icons[i].right() < labels[i].left());
                        if wide {
                            assert!(
                                (rect.center().x - icons[i].union(labels[i]).center().x).abs()
                                    <= 1.
                            );
                        } else {
                            assert_eq!(icons[i].left(), icons[i % 2].left());
                            assert_eq!(labels[i].left(), labels[i % 2].left());
                        }
                    }
                    let mut selected = Channel::Feishu;
                    let targets = Channel::ALL.into_iter().zip(labels);
                    for (channel, label) in targets.clone().chain(targets.rev()) {
                        let pos = label.center();
                        let button = |pressed| Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        };
                        let outside = egui::pos2(width + 20., pos.y);
                        for event in [
                            Event::PointerMoved(pos),
                            button(true),
                            Event::PointerMoved(outside),
                            Event::PointerButton {
                                pos: outside,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers: egui::Modifiers::NONE,
                            },
                            Event::PointerGone,
                        ] {
                            assert_eq!(frame(vec![event]), (layout, selected));
                        }
                        for event in [
                            Event::PointerMoved(pos),
                            button(true),
                            button(false),
                            Event::PointerGone,
                        ] {
                            if matches!(event, Event::PointerButton { pressed: false, .. }) {
                                selected = channel;
                            }
                            assert_eq!(
                                frame(vec![event]),
                                (layout, selected),
                                "{language:?} {zoom} {width}"
                            );
                            assert_eq!(
                                frame(vec![]),
                                (layout, selected),
                                "{language:?} {zoom} {width}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wechat_cancel_and_forward_controls_are_stable_and_require_a_click() {
        use ai_terminal::i18n::{self, Language};
        use egui::{Event, Rect};
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        let mut session = running_session(&ctx, "chosen");
        for language in [Language::ZhCn, Language::En] {
            i18n::apply(&ctx, language);
            for (width, zoom) in [(360., 1.33), (200., 0.88)] {
                ctx.set_zoom_factor(zoom);
                for stage in [
                    Stage::Qr(qrcode::QrCode::new(b"offline").unwrap()),
                    Stage::Scanned,
                    Stage::Pin(false),
                    Stage::WechatOnline("123456".into()),
                ] {
                    let mut g = Gateway::default();
                    g.select(&session, Channel::Wechat);
                    let (_updates, events) = mpsc::sync_channel(1);
                    let (input, commands) = mpsc::sync_channel(1);
                    let guard = Guard::default();
                    g.channels[0].link = Some(Connection {
                        guard: guard.clone(),
                        updates: events,
                        input,
                    });
                    g.channels[0].stage = stage;
                    let forward = g.chat().online();
                    let label = if forward {
                        tr(&ctx, "授权并转发", "Allow forwarding")
                    } else {
                        tr(&ctx, "取消", "Cancel")
                    };
                    let frame = |g: &mut Gateway, events| {
                        let mut bounds = Rect::NOTHING;
                        let out = ctx.run_ui(
                            egui::RawInput {
                                events,
                                ..Default::default()
                            },
                            |ui| {
                                ui.set_width(width);
                                g.content(ui, &ctx, std::slice::from_ref(&session), width);
                                bounds = ui.min_rect();
                            },
                        );
                        let rect = out
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Text(t) if t.galley.job.text == label => {
                                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                                }
                                _ => None,
                            })
                            .unwrap();
                        (bounds, rect)
                    };
                    frame(&mut g, vec![]);
                    let layout = frame(&mut g, vec![]);
                    let pos = layout.1.center();
                    let press = |pressed| Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    for event in [
                        Event::PointerMoved(pos),
                        Event::PointerGone,
                        Event::PointerMoved(pos),
                        press(true),
                    ] {
                        assert_eq!(frame(&mut g, vec![event]), layout);
                        assert!(g.chat().pending.is_none() && guard.check().is_ok());
                    }
                    assert_eq!(frame(&mut g, vec![press(false)]), layout);
                    assert_eq!(g.chat().pending.is_some(), forward);
                    assert_eq!(guard.check().is_ok(), forward);
                    assert!(g.chat().routing.current().is_none());
                    assert!(commands.try_recv().is_err());
                }
            }
        }
        session.shutdown();
    }

    #[test]
    fn channel_loading_keeps_the_dialog_and_action_in_place() {
        use ai_terminal::i18n::{self, Language};
        for language in [Language::ZhCn, Language::En] {
            let ctx = egui::Context::default();
            ai_terminal::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            for zoom in [0.88, 1., 1.33] {
                ctx.set_zoom_factor(zoom);
                for width in [360., 320., 280., 200.] {
                    let mut gateway = Gateway::default();
                    let frame = |gateway: &mut Gateway| {
                        let mut bounds = egui::Rect::NOTHING;
                        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                            ui.set_width(width);
                            gateway.content(ui, &ctx, &[], width);
                            bounds = ui.min_rect();
                        });
                        let action = out.shapes.iter().find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if (r.rect.width() - width).abs() < 1.
                                    && (r.rect.height() - chrome::CONTROL).abs() < 1.
                                    && r.fill.b().saturating_sub(r.fill.r()) > 40 =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        });
                        (bounds, action)
                    };
                    frame(&mut gateway);
                    let setup = frame(&mut gateway);
                    assert!(setup.1.is_some());
                    for channel in Channel::ALL {
                        gateway.manage(channel);
                        let i = Gateway::index(channel);
                        gateway.channels[i].credentials = enterprise::Credentials::sample();
                        let detail = format!("{channel:?} {language:?} {zoom} {width}");
                        assert_eq!(frame(&mut gateway), setup, "{detail}");
                        let _ = gateway.channels[i].credentials.take_for_connection();
                        gateway.channels[i].waiting_since = Some(-1.);
                        assert_eq!(frame(&mut gateway), setup, "waiting {detail}");
                        gateway.channels[i].waiting_since = None;
                        let result = if channel == Channel::Wechat {
                            Stage::Qr(qrcode::QrCode::new(b"offline-demo").unwrap())
                        } else {
                            Stage::Pair("123456".into())
                        };
                        gateway.channels[i].stage = result;
                        assert_eq!(frame(&mut gateway).0, setup.0, "result {detail}");
                        for step in [Stage::Pin(true), Stage::Confirm("123456".into())] {
                            gateway.channels[i].stage = step;
                            let before = frame(&mut gateway);
                            gateway.channels[i].waiting_since = Some(-1.);
                            assert_eq!(frame(&mut gateway), before, "verifying {detail}");
                            gateway.channels[i].waiting_since = None;
                        }
                        gateway.channels[i].stage = Stage::Failed(if channel == Channel::Wechat {
                            Error::Network
                        } else {
                            Error::Bot
                        });
                        assert_eq!(frame(&mut gateway), setup, "retry {detail}");
                    }
                }
            }
        }
    }

    #[test]
    fn connection_feedback_delays_the_spinner_but_locks_the_button_immediately() {
        use ai_terminal::i18n::{self, Language};
        use egui::{Event, Rect};
        for language in [Language::ZhCn, Language::En] {
            let ctx = egui::Context::default();
            ai_terminal::appearance::setup(&ctx);
            i18n::apply(&ctx, language);
            ctx.set_zoom_factor(1.33);
            let label = tr(&ctx, "获取微信二维码", "Get WeChat QR code");
            let progress = tr(&ctx, "正在获取二维码…", "Getting QR code…");
            let frame = |time, events, pending| {
                let mut clicked = false;
                let mut hit = Rect::NOTHING;
                let out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        dialogs::body(ui);
                        clicked = primary(ui, label, 360., true, pending);
                        hit = ui
                            .read_response(ui.make_persistent_id(("im-primary", label)))
                            .unwrap()
                            .rect;
                    },
                );
                let caption = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos)),
                        _ => None,
                    })
                    .unwrap();
                let spinner = out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Path(_) if hit.contains_rect(s.shape.visual_bounding_rect())));
                (hit, caption, spinner, clicked)
            };
            frame(0., vec![], None);
            let idle = frame(0.01, vec![], None);
            let pos = idle.0.center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            assert_eq!(frame(0.02, vec![Event::PointerMoved(pos)], None), idle);
            assert_eq!(frame(0.03, vec![button(true)], None), idle);
            let mut release = idle.clone();
            release.3 = true;
            assert_eq!(frame(0.04, vec![button(false)], None), release);
            let busy = Some((0.04, progress));
            assert_eq!(frame(0.06, vec![button(true)], busy), idle);
            assert_eq!(frame(0.12, vec![button(false)], busy), idle);
            let (rect, (text, _), spinner, clicked) = frame(0.21, vec![], busy);
            assert_eq!(rect, idle.0);
            assert_eq!(text, progress);
            assert!(spinner && !clicked);
            assert_eq!(frame(0.4, vec![Event::PointerGone], None), idle);
        }
    }

    #[test]
    fn codex_channels_share_a_thread_only_on_the_same_terminal() {
        let mut gateway = Gateway::default();
        let mut s = session("one");
        let thread = uuid::Uuid::new_v4().to_string();
        s.status.session_id = Some(thread.clone());
        gateway.select(&s, Channel::Wechat);
        assert_eq!(gateway.threads.id(), Some(thread.as_str()));
        let binding = Binding::new(&s);
        assert!(binding.target(&uuid::Uuid::new_v4().to_string()).is_none());
        let target = binding.target(&thread).unwrap();
        gateway.channels[0].routing.bind(&s, target);
        s.status.session_id = None;
        gateway.select(&s, Channel::Feishu);
        assert_eq!(gateway.threads.id(), Some(thread.as_str()));
        assert!(!gateway.thread_conflict(1, "one", &thread));
        assert!(gateway.thread_conflict(1, "one", "different"));
        gateway.select(&session("two"), Channel::DingTalk);
        assert!(gateway.threads.id().is_none());
        assert!(gateway.thread_conflict(2, "two", &thread));
        assert!(!gateway.thread_conflict(2, "two", "different"));
        gateway.channels[0].pause();
        assert!(!gateway.thread_conflict(2, "two", &thread));
    }

    fn running_session(ctx: &egui::Context, id: &str) -> Session {
        let mut s = session(id);
        s.spec.agent = Agent::Claude;
        s.status.activity = Activity::Idle;
        s.status.session_id = Some(id.into());
        s.status.last_event = Some("SessionStart".into());
        s.backend = Some(
            egui_term::TerminalBackend::new(
                120,
                ctx.clone(),
                mpsc::channel().0,
                egui_term::BackendSettings {
                    shell: "cmd.exe".into(),
                    args: vec!["/d".into(), "/q".into()],
                    ..Default::default()
                },
            )
            .unwrap(),
        );
        s
    }

    #[test]
    fn only_the_live_forwarding_destination_has_a_channel_badge() {
        let ctx = egui::Context::default();
        let mut s = running_session(&ctx, "a");
        let other = running_session(&ctx, "b");
        let mut gateway = Gateway::default();
        for channel in Channel::ALL {
            s.spec.agent = Agent::Codex;
            s.status.session_id = None;
            let binding = Binding::new(&s);
            let target = binding.target(&uuid::Uuid::new_v4().to_string()).unwrap();
            let i = Gateway::index(channel);
            gateway.channels[i].stage = Stage::Online;
            assert!(gateway.channels_for(&s).is_empty());
            gateway.channels[i].routing.bind(&s, target);
            let route = gateway.channels[i].routing.current().unwrap();
            assert_eq!(gateway.channels_for(&s), [channel]);
            assert!(gateway.channels_for(&other).is_empty());
            s.generation.push('x');
            assert!(gateway.channels_for(&s).is_empty());
            gateway.channels[i].pause();
            assert!(!route.active());
            assert!(gateway.channels_for(&s).is_empty());
            gateway.channels[i]
                .routing
                .bind(&other, Target::Composer(".".into()));
            let local = gateway.channels[i].routing.current().unwrap();
            assert_eq!(gateway.channels_for(&other), [channel]);
            local.guard.cancel();
            assert!(gateway.channels_for(&other).is_empty());
            gateway.channels[i].pause();
        }
        s.shutdown();
        let mut other = other;
        other.shutdown();
    }

    #[test]
    fn channels_share_one_session_and_own_their_replies_and_pause_state() {
        use ai_terminal::control::ImCommand;
        let ctx = egui::Context::default();
        let mut session = running_session(&ctx, "shared");
        let mut gateway = Gateway::default();
        let mut workers = Vec::new();
        for channel in Channel::ALL {
            let i = Gateway::index(channel);
            gateway.channels[i].stage = Stage::Online;
            gateway
                .control(
                    &ImCommand::Route {
                        channel,
                        id: session.spec.id.clone(),
                        thread: None,
                    },
                    Some(&session),
                    &ctx,
                )
                .unwrap();
            let binding = gateway.choice.clone().unwrap();
            let chat = &mut gateway.channels[i];
            assert!(chat.routing.current().is_none());
            let (updates, rx) = mpsc::sync_channel(8);
            let (tx, input) = mpsc::sync_channel(1);
            chat.link = Some(Connection {
                guard: Guard::default(),
                updates: rx,
                input: tx,
            });
            chat.start_route(&ctx, binding.clone(), binding.target("").unwrap());
            let deadline = Instant::now() + Duration::from_secs(3);
            while chat.pending.is_some() {
                assert!(Instant::now() < deadline);
                chat.tick(std::slice::from_mut(&mut session), &ctx, None);
                std::thread::yield_now();
            }
            assert!(!chat.route_error);
            workers.push(Worker {
                routing: chat.routing.clone(),
                guard: Guard::default(),
                updates,
                input,
                ctx: ctx.clone(),
            });
        }
        assert_eq!(gateway.channels_for(&session), Channel::ALL);
        let query = ImCommand::Session {
            id: "current".into(),
        };
        assert!(!query.changes_state());
        let snapshot = gateway.control(&query, Some(&session), &ctx).unwrap();
        assert_eq!(snapshot["bound"], true);
        assert_eq!(snapshot["channels"], serde_json::json!(Channel::ALL));
        assert!(snapshot["working_channel"].is_null());
        assert!(
            snapshot["attachments"]["command"]
                .as_str()
                .unwrap()
                .contains("im attachment")
        );
        assert!(gateway.control(&query, None, &ctx).is_err());
        let mut other = running_session(&ctx, "other");
        let isolated = gateway.control(&query, Some(&other), &ctx).unwrap();
        assert_eq!(isolated["bound"], false);
        assert_eq!(isolated["channels"], serde_json::json!([]));
        other.shutdown();
        let state = gateway.control(&ImCommand::Status, None, &ctx).unwrap();
        for item in state["channels"].as_array().unwrap() {
            assert_eq!(item["state"], "forwarding");
            assert_eq!(item["session_id"], "shared");
        }
        let now = routing::now_ms() + 1;
        workers[0]
            .exchange(
                now,
                "first",
                |_| {
                    // A second arrival during the first attachment download must not
                    // download anything, paste input, or subscribe to the first reply.
                    workers[1]
                        .exchange(
                            now,
                            "second",
                            |_| panic!("busy"),
                            |r, _| {
                                assert!(r.text.contains("正忙"));
                                Ok(())
                            },
                        )
                        .unwrap();
                    Err(Error::Attachment)
                },
                |r, _| {
                    assert!(r.text.contains("附件不可用"));
                    Ok(())
                },
            )
            .unwrap();
        gateway
            .control(
                &ImCommand::Pause {
                    channel: Channel::Wechat,
                },
                None,
                &ctx,
            )
            .unwrap();
        assert_eq!(gateway.channels_for(&session), &Channel::ALL[1..]);
        gateway.channels[1].stage = Stage::Working;
        let snapshot = gateway.control(&query, Some(&session), &ctx).unwrap();
        assert_eq!(snapshot["channels"], serde_json::json!(Channel::ALL[1..]));
        assert_eq!(snapshot["working_channel"], "feishu");
        gateway.channels[1].stage = Stage::Online;
        for (i, worker) in workers.into_iter().enumerate().skip(1) {
            let chat = &mut gateway.channels[i];
            std::thread::scope(|scope| {
                let mut replies = Vec::new();
                let job = scope.spawn(move || {
                    worker
                        .exchange(
                            now,
                            "question",
                            |_| Ok(None),
                            |r, _| {
                                replies.push(r.text);
                                Ok(())
                            },
                        )
                        .unwrap();
                    replies
                });
                let updates = &chat.link.as_ref().unwrap().updates;
                let next = || updates.recv_timeout(Duration::from_secs(3)).unwrap();
                assert!(matches!(next(), Stage::Working));
                let Stage::Message(_, request) = next() else {
                    panic!()
                };
                live::Turn::new(request, Agent::Claude).finish(Ok(format!("answer {i}")));
                assert!(matches!(next(), Stage::Online));
                assert_eq!(job.join().unwrap(), [format!("answer {i}")]);
            });
        }
        session.shutdown();
    }

    #[test]
    fn title_change_blocks_old_target_and_failed_validation_leaves_channel_connected() {
        let ctx = egui::Context::default();
        let mut s = running_session(&ctx, "a");
        s.spec.agent = Agent::Codex;
        s.status.session_id = None;
        s.status.native_lifecycle = true;
        let binding = Binding::new(&s);
        let target = binding.target(&uuid::Uuid::new_v4().to_string()).unwrap();
        let (tx, result) = mpsc::sync_channel(1);
        let (_sender, updates) = mpsc::sync_channel(1);
        let mut chat = Chat::default();
        chat.link = Some(Connection {
            guard: Guard::default(),
            updates,
            input: mpsc::sync_channel(1).0,
        });
        chat.stage = Stage::Online;
        chat.routing.bind(&s, target);
        let route = chat.routing.current().unwrap();
        s.adopt_terminal_title(egui_term::ProgramApp::Codex, "Another | project");
        assert_eq!(s.codex_name.as_deref(), Some("Another"));
        chat.recheck = Some(Pending {
            binding: Binding::new(&s),
            guard: Guard::default(),
            started: 0.,
            thread: route.target.thread().map(str::to_owned),
            result,
        });
        chat.tick(std::slice::from_mut(&mut s), &ctx, None);
        assert!(!route.active());
        tx.send(Err(Error::Target)).unwrap();
        chat.tick(std::slice::from_mut(&mut s), &ctx, None);
        assert!(route.guard.check().is_err() && chat.routing.current().is_none());
        assert!(chat.online() && chat.route_error && chat.link.is_some());
        s.shutdown();
    }

    #[test]
    fn suggestion_respects_active_explicit_and_busy_sessions_and_first_identity() {
        let ctx = egui::Context::default();
        let mut sessions = [
            running_session(&ctx, "first"),
            running_session(&ctx, "second"),
        ];
        let mut g = Gateway::default();
        g.manage(Channel::Wechat);
        g.channels[0].stage = Stage::WechatOnline("123456".into());
        g.suggest(&sessions, Some("shell"));
        assert!(g.choice.is_none());
        g.suggest(&sessions, Some("second"));
        assert_eq!(g.choice.as_ref().unwrap().id, "second");
        g.suggest(&sessions, Some("first"));
        assert_eq!(g.choice.as_ref().unwrap().id, "second");
        assert!(g.channels[0].pending.is_none());
        assert!(g.channels[0].routing.current().is_none());
        g.channels[1]
            .routing
            .bind(&sessions[1], Target::Composer(".".into()));
        g.manage(Channel::Wechat);
        g.suggest(&sessions, None);
        assert!(g.choice.is_none());
        g.suggest(&sessions, Some("second"));
        assert_eq!(g.choice.as_ref().unwrap().id, "second");
        sessions[0].status.session_id = Some("second".into());
        g.manage(Channel::Wechat);
        g.suggest(&sessions, Some("first"));
        assert!(g.occupied(0, &Binding::new(&sessions[0])));
        assert_eq!(g.choice.as_ref().unwrap().id, "second");
        g.channels[1].pause();
        sessions[0].status.session_id = None;
        g.select(&sessions[0], Channel::Wechat);
        g.suggest(&sessions, Some("second"));
        sessions[0].status.session_id = Some("new".into());
        g.tick(&mut sessions, &ctx, None);
        assert!(g.choice.as_ref().unwrap().ready(&sessions[0]));
        sessions[0].status.session_id = Some("replaced".into());
        g.tick(&mut sessions, &ctx, None);
        g.suggest(&sessions, Some("second"));
        assert!(g.choice.is_none());
        for s in &mut sessions {
            s.shutdown();
        }
    }

    #[test]
    fn pairing_buttons_stay_fixed_and_only_the_combined_action_requests_a_route() {
        use ai_terminal::i18n::{self, Language};
        use egui::{Event, Rect};
        let ctx = egui::Context::default();
        ai_terminal::appearance::setup(&ctx);
        let mut s = running_session(&ctx, "chosen");
        let mut tick = 0;
        for language in [Language::ZhCn, Language::En] {
            i18n::apply(&ctx, language);
            for empty in [true, false] {
                for (index, channel) in Channel::ALL.into_iter().enumerate().skip(1) {
                    let sessions = if empty {
                        &[][..]
                    } else {
                        std::slice::from_ref(&s)
                    };
                    let width = if index < 2 { 360. } else { 200. };
                    ctx.set_zoom_factor(if index < 2 { 1.33 } else { 0.88 });
                    let forward = !empty && index % 2 == 0;
                    let mut g = Gateway::default();
                    g.manage(channel);
                    let (events, updates) = mpsc::sync_channel(2);
                    let (input, commands) = mpsc::sync_channel(2);
                    g.channels[index].link = Some(Connection {
                        guard: Guard::default(),
                        updates,
                        input,
                    });
                    g.channels[index].stage = Stage::Confirm("123456".into());
                    g.suggest(sessions, Some("chosen"));
                    let mut frame = |g: &mut Gateway, events| {
                        tick += 1;
                        let out = ctx.run_ui(
                            egui::RawInput {
                                events,
                                time: Some(tick as f64 * 0.04),
                                ..Default::default()
                            },
                            |ui| {
                                ui.set_width(width);
                                g.content(ui, &ctx, sessions, width);
                            },
                        );
                        let text = |label: &str| {
                            out.shapes
                                .iter()
                                .find_map(|s| match &s.shape {
                                    egui::Shape::Text(t) if t.galley.job.text == label => {
                                        Some(Rect::from_min_size(t.pos, t.galley.size()))
                                    }
                                    _ => None,
                                })
                                .unwrap_or_else(|| panic!("missing label {label}"))
                        };
                        let only = text(tr(&ctx, "仅连接", "Pair only"));
                        if empty {
                            return [
                                only,
                                text(channel.label(&ctx)),
                                text(tr(&ctx, "暂无运行中的会话", "No running sessions")),
                            ];
                        }
                        [
                            only,
                            text(tr(
                                &ctx,
                                "连接并转发",
                                if width < 280. {
                                    "Pair & route"
                                } else {
                                    "Connect & forward"
                                },
                            )),
                            text("same name · Claude Code"),
                        ]
                    };
                    frame(&mut g, vec![]);
                    let layout = frame(&mut g, vec![]);
                    let pos = layout[usize::from(forward)].center();
                    let press = |pressed| Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    for event in [
                        Event::PointerMoved(pos),
                        Event::PointerGone,
                        Event::PointerMoved(pos),
                        press(true),
                    ] {
                        assert_eq!(frame(&mut g, vec![event]), layout);
                        assert!(commands.try_recv().is_err());
                    }
                    assert_eq!(frame(&mut g, vec![press(false)]), layout);
                    assert_eq!(commands.try_recv().unwrap(), "connect");
                    assert_eq!(frame(&mut g, vec![]), layout);
                    assert!(commands.try_recv().is_err());
                    assert_eq!(g.chat().pending.is_some(), forward);
                    assert!(g.chat().routing.current().is_none());
                    // Close before the worker has acknowledged the user's choice.
                    g.dismiss();
                    events.send(Stage::Online).unwrap();
                    if empty {
                        g.tick(&mut [], &ctx, None);
                        assert!(g.online() && !g.open);
                        assert!(g.chat().routing.current().is_none());
                        continue;
                    }
                    s.generation.push('x');
                    let start = Instant::now();
                    loop {
                        g.tick(std::slice::from_mut(&mut s), &ctx, None);
                        if g.chat().pending.is_none() {
                            break;
                        }
                        assert!(start.elapsed() < Duration::from_secs(3));
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    assert!(g.chat().online() && g.chat().routing.current().is_none());
                    assert_eq!(g.chat().route_error, forward);
                }
            }
        }
        s.shutdown();
    }

    #[test]
    fn paired_channels_outlive_the_last_agent_without_following_a_new_one() {
        use ai_terminal::control::ImCommand;
        let ctx = egui::Context::default();
        let mut g = Gateway::default();
        let mut first = running_session(&ctx, "first");
        let mut workers = Vec::new();
        for chat in &mut g.channels {
            let (updates, events) = mpsc::sync_channel(8);
            let (input, commands) = mpsc::sync_channel(1);
            let guard = Guard::default();
            chat.link = Some(Connection {
                guard: guard.clone(),
                updates: events,
                input,
            });
            chat.stage = Stage::Online;
            chat.routing.bind(&first, Target::Composer(".".into()));
            workers.push(Worker {
                guard,
                routing: chat.routing.clone(),
                updates,
                input: commands,
                ctx: ctx.clone(),
            });
        }
        first.shutdown();
        g.tick(&mut [], &ctx, None);
        g.dismiss();
        let mut other = running_session(&ctx, "other");
        g.tick(std::slice::from_mut(&mut other), &ctx, None);
        assert!(g.channels_for(&other).is_empty());
        for (i, worker) in workers.iter().enumerate() {
            assert!(!g.channels[i].route_error);
            for error in [
                Error::Network,
                Error::Timeout,
                Error::Rejected,
                Error::Bot,
                Error::Feishu,
            ] {
                worker
                    .exchange(
                        routing::now_ms() + 1,
                        "paused",
                        |_| panic!("unexpected download"),
                        |notice, _| {
                            assert!(notice.text.contains("未转发"));
                            Err(error)
                        },
                    )
                    .unwrap();
            }
            worker.guard.check().unwrap();
            let status = g.control(&ImCommand::Status, None, &ctx).unwrap();
            let state = &status["channels"][i];
            assert_eq!(state["state"], "paused");
            assert_eq!(state["connected"], true);
            assert!(state["session_id"].is_null());
            assert!(matches!(
                worker.exchange(
                    routing::now_ms() + 1,
                    "expired",
                    |_| panic!(),
                    |_, _| Err(Error::Expired)
                ),
                Err(Error::Expired)
            ));
            g.control(
                &ImCommand::Disconnect {
                    channel: Channel::ALL[i],
                },
                None,
                &ctx,
            )
            .unwrap();
            assert!(worker.guard.check().is_err());
        }
        other.shutdown();
    }

    #[test]
    fn dismissing_unapproved_bot_pairing_still_cancels_it() {
        let mut g = Gateway::default();
        let (updates, events) = mpsc::sync_channel(1);
        let (input, commands) = mpsc::sync_channel(1);
        let guard = Guard::default();
        g.channels[Gateway::index(Channel::Feishu)].link = Some(Connection {
            guard: guard.clone(),
            updates: events,
            input,
        });
        let worker = Worker {
            guard,
            routing: g.channels[Gateway::index(Channel::Feishu)].routing.clone(),
            updates,
            input: commands,
            ctx: egui::Context::default(),
        };
        std::thread::scope(|scope| {
            let pending = scope.spawn(move || worker.confirm("123456".into()));
            let chat = &mut g.channels[Gateway::index(Channel::Feishu)];
            chat.stage = chat
                .link
                .as_ref()
                .unwrap()
                .updates
                .recv_timeout(Duration::from_secs(3))
                .unwrap();
            g.dismiss();
            assert!(matches!(pending.join().unwrap(), Err(Error::Stopped)));
        });
        assert!(g.channels[Gateway::index(Channel::Feishu)].link.is_none());
    }

    #[test]
    fn changing_the_candidate_does_not_change_an_online_route() {
        let mut gateway = Gateway::default();
        let first = session("first");
        let routing = &gateway.channels[1].routing;
        routing.bind(&first, Target::Composer(".".into()));
        let old = routing.current().unwrap();
        gateway.select(&session("second"), Channel::Feishu);
        assert_eq!(
            gateway.chat().routing.current().unwrap().binding.id,
            "first"
        );
        gateway.manage(Channel::Wechat);
        assert!(gateway.chat().routing.current().is_none());
        assert!(old.guard.check().is_ok());
        gateway.channels[1].pause();
        assert!(old.guard.check().is_err());
    }
    #[test]
    fn disconnect_revokes_worker_before_it_can_dispatch() {
        let guard = Guard::default();
        let (_, updates) = mpsc::sync_channel(1);
        let (input, _) = mpsc::sync_channel(1);
        drop(Connection {
            guard: guard.clone(),
            updates,
            input,
        });
        assert!(matches!(guard.check(), Err(Error::Stopped)));
    }

    #[test]
    fn rebind_revokes_in_flight_reply_without_replacing_the_channel() {
        let routing = Routing::default();
        let bind = |id| {
            let mut s = session(id);
            s.spec.agent = Agent::Claude;
            routing.bind(&s, Target::Composer(".".into()));
        };
        bind("first");
        let (updates, rx) = mpsc::sync_channel(8);
        let (_, input) = mpsc::sync_channel(1);
        let worker = Worker {
            routing: routing.clone(),
            guard: Guard::default(),
            updates,
            input,
            ctx: egui::Context::default(),
        };
        let exchange = |worker: Worker| {
            std::thread::spawn(move || {
                let mut sent = None;
                worker
                    .exchange(
                        routing::now_ms() + 1,
                        "hello",
                        |_| Ok(None),
                        |r, _| {
                            sent = Some(r.text);
                            Ok(())
                        },
                    )
                    .unwrap();
                (worker, sent)
            })
        };
        let receive = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let request = || {
            assert!(matches!(receive(), Stage::Working));
            let Stage::Message(guard, request) = receive() else {
                panic!()
            };
            (guard, live::Turn::new(request, Agent::Claude))
        };
        let start = exchange(worker);
        let (old, turn) = request();
        bind("second");
        assert!(old.check().is_err());
        turn.finish(Ok("late".into()));
        let (worker, sent) = start.join().unwrap();
        assert!(sent.is_none());
        assert!(matches!(receive(), Stage::Online));
        worker
            .exchange(
                1,
                "old",
                |_| panic!("stale attachment"),
                |r, _| {
                    assert!(r.text.contains("未转发"));
                    Ok(())
                },
            )
            .unwrap();
        let fresh = exchange(worker);
        let (current, turn) = request();
        assert!(current.check().is_ok());
        turn.finish(Ok("new".into()));
        let (worker, sent) = fresh.join().unwrap();
        assert_eq!(sent.as_deref(), Some("new"));
        routing.clear();
        assert!(current.check().is_err());
        worker
            .exchange(
                routing::now_ms() + 1,
                "paused",
                |_| panic!("paused attachment"),
                |r, _| {
                    assert!(r.text.contains("未转发"));
                    Ok(())
                },
            )
            .unwrap();
        assert!(worker.guard.check().is_ok());
    }

    #[test]
    fn gateway_control_is_redacted_and_channels_can_pause_independently() {
        use ai_terminal::control::ImCommand;
        let ctx = egui::Context::default();
        let mut g = Gateway::default();
        for (i, c) in g.channels.iter_mut().enumerate() {
            c.stage = Stage::Online;
            c.pin = "private-code".into();
            c.credentials = enterprise::Credentials::sample();
            c.routing
                .bind(&session(&i.to_string()), Target::Composer(".".into()));
        }
        let status = g.control(&ImCommand::Status, None, &ctx).unwrap();
        assert_eq!(status["channels"][0]["session_id"], "0");
        assert_eq!(status["channels"][2]["channel"], "dingtalk");
        assert_eq!(status["channels"][3]["channel"], "wecom");
        for (i, channel) in Channel::ALL.into_iter().enumerate() {
            assert_eq!(Gateway::index(channel), i);
            let test_binding = Binding::new(&session(&i.to_string()));
            assert!(!g.occupied(i, &test_binding));
            assert!(!g.occupied((i + 1) % 4, &test_binding));
        }
        for secret in ["private-code", "same-directory", "same name"] {
            assert!(!status.to_string().contains(secret))
        }
        g.control(
            &ImCommand::Pause {
                channel: Channel::Wechat,
            },
            None,
            &ctx,
        )
        .unwrap();
        let status = g.control(&ImCommand::Status, None, &ctx).unwrap();
        assert_eq!(status["channels"][0]["state"], "paused");
        assert_eq!(status["channels"][0]["connected"], true);
        assert!(status["channels"][0]["session_id"].is_null());
        assert_eq!(status["channels"][1]["session_id"], "1");
        g.control(
            &ImCommand::Disconnect {
                channel: Channel::Wechat,
            },
            None,
            &ctx,
        )
        .unwrap();
        assert!(!g.channels[0].online());
        assert!(g.channels[1].online());
        assert!(
            g.control(
                &ImCommand::Attachment {
                    path: "../x.pdf".into()
                },
                None,
                &ctx
            )
            .is_err()
        );
        let marker = g
            .control(
                &ImCommand::Attachment {
                    path: "新 文件.pdf".into(),
                },
                None,
                &ctx,
            )
            .unwrap();
        assert_eq!(marker["sent"], false);
        assert_eq!(marker["markdown"], "[附件](新%20文件.pdf)");
        assert_eq!(marker["reply_markdown"], marker["markdown"]);
        let image = g
            .control(
                &ImCommand::Attachment {
                    path: "海报 1.png".into(),
                },
                None,
                &ctx,
            )
            .unwrap();
        assert_eq!(image["reply_markdown"], "![附件](海报%201.png)");
        assert_eq!(image["sent"], false);
    }
}
