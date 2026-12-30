//! App-owned remote chat gateway. Connections and session routing are independent.
use super::{Agent, Session, chrome, tr};
use ai_terminal::{
    bridge::Bridge,
    dialogs,
    sidebar::RemoteChannel as Channel,
    status::{Activity, HookEvent},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[path = "gateway/control.rs"]
mod control;
#[path = "gateway/media.rs"]
mod media;
#[path = "gateway/routing.rs"]
mod routing;

#[path = "gateway/channels/cng.rs"]
mod cng;
#[path = "gateway/channels/enterprise/mod.rs"]
mod enterprise;
#[path = "gateway/channels/https.rs"]
mod https;
#[path = "gateway/channels/wechat/mod.rs"]
mod wechat;

#[path = "gateway/agents/codex.rs"]
mod codex;
#[path = "gateway/agents/live.rs"]
mod live;
#[path = "gateway/agents/threads.rs"]
mod threads;

pub(super) use routing::RemoteTurn;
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
    ChannelLimit,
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
    Storage,
}
type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn label(self, ctx: &egui::Context) -> &'static str {
        match self {
            Self::Storage => tr(
                ctx,
                "凭据读写失败，请检查本机数据目录或重新输入。",
                "Could not access saved credentials. Check the data folder or re-enter them.",
            ),
            Self::Bot => tr(
                ctx,
                "机器人连接失败，请检查凭据、长连接配置和收发权限。",
                "Check the bot credentials, long connection settings and messaging permissions.",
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
    ClosingQr,
    Pin(bool),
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
    // of WeChat PIN input.
    fn notifier(&self) -> impl Fn(Stage) -> Result<()> + Send + Sync + '_ {
        let (guard, updates, ctx) = (&self.guard, &self.updates, &self.ctx);
        move |state| {
            guard.check()?;
            updates.send(state).map_err(|_| Error::Stopped)?;
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            Ok(())
        }
    }
    fn input(&self, deadline: Instant) -> Result<String> {
        let wait = deadline.saturating_duration_since(Instant::now());
        self.input.recv_timeout(wait).map_err(|_| Error::Expired)
    }
}

// Recover only the receive transport after login. Keep the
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
    input: Option<SyncSender<String>>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.guard.0.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Chat {
    wechat_login: Arc<std::sync::Mutex<std::sync::Weak<wechat::Account>>>,
    credentials: enterprise::Credentials,
    profile: enterprise::Profile,
    pin: String,
    stage: Stage,
    reconnecting: bool,
    // Keep the current step mounted during the request, including PIN entry.
    waiting_since: Option<f64>,
    step_since: Option<f64>,
    link: Option<Connection>,
    routing: Routing,
    turn: Option<live::Turn>,
    pending: Option<Pending>,
    recheck: Option<Pending>,
    follow: Option<Binding>,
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
    fn reset(&mut self) {
        let profile = std::mem::take(&mut self.profile);
        *self = Self::default();
        self.profile = profile;
        self.credentials.reset(&self.profile);
    }

    fn pause(&mut self) {
        self.routing.clear();
        self.pending = None;
        self.follow = None;
        self.recheck = None;
        self.refresh = false;
        self.checked_name = None;
        self.turn = None;
        self.route_error = false;
    }
    fn online(&self) -> bool {
        matches!(
            self.stage,
            Stage::Online | Stage::Working | Stage::DeliveryFailed
        )
    }
    fn awaiting_phone(&self) -> bool {
        matches!(
            self.stage,
            Stage::Qr(_) | Stage::Scanned | Stage::Pin(_) | Stage::ClosingQr
        )
    }
    // Revoke the old lease before another inbound message can acquire it.
    // No queued inputs, receipts or unfinished replies migrate across threads.
    fn follow_switch(&mut self, s: &Session) {
        let route = self.routing.current();
        let previous = self
            .follow
            .as_ref()
            .or_else(|| self.pending.as_ref().map(|p| &p.binding))
            .or_else(|| route.as_ref().map(|r| &r.binding));
        let Some(b) = previous else { return };
        if b.agent != Agent::Codex || b.id != s.spec.id || b.codex_thread == s.codex_thread {
            return;
        }
        let follow = b.same_instance(s) && s.codex_thread.is_some();
        self.pause();
        if follow {
            self.follow = Some(Binding::new(s));
        } else {
            self.route_error = true;
        }
    }
    fn observe(&mut self, session: &Session, event: Option<&HookEvent>) {
        if session.display_agent() == Agent::Codex {
            self.follow_switch(session);
        }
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
            // Closing the destination leaves the channel online.
            self.route_error = sessions.iter().any(|s| route.binding.same_instance(s));
        }
        while let Some(link) = &self.link {
            let stage = match link.updates.try_recv() {
                Ok(stage) => stage,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Stage::Failed(Error::Stopped),
            };
            if matches!(self.stage, Stage::ClosingQr) {
                match stage {
                    Stage::Online => {}
                    Stage::Failed(_) => {
                        *self = Self::default();
                        return;
                    }
                    _ => continue,
                }
            }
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
            if !self.online() && matches!(stage, Stage::Online) {
                self.credentials.reset(&self.profile);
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
                    let session = sessions.iter().find(|s| {
                        p.binding.ready(s)
                            && (p.binding.codex_thread.is_some()
                                || s.codex_name == p.binding.codex_name)
                    });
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
        if s.codex_thread.is_none() && self.checked_name != s.codex_name {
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
        let changed = s.codex_thread.is_none() && self.checked_name != s.codex_name;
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
        if !self.online() || self.reconnecting {
            return;
        }
        let Ok(pending) = Pending::validate(binding, target, ctx) else {
            self.route_error = true;
            return;
        };
        self.pause();
        self.pending = Some(pending);
    }

    fn start(&mut self, ctx: &egui::Context, channel: Channel, resume: Option<wechat::Account>) {
        if matches!(self.stage, Stage::ClosingQr) {
            *self = Self::default();
        }
        if self.link.is_some() {
            return;
        }
        let credentials = self.credentials.take_for_connection();
        self.start_worker(ctx, channel, resume, credentials);
    }

    fn start_worker(
        &mut self,
        ctx: &egui::Context,
        channel: Channel,
        resume: Option<wechat::Account>,
        credentials: enterprise::Credentials,
    ) {
        let profile = self.profile.clone();
        let login_ref = self.wechat_login.clone();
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
            input: Some(input),
        });
        if std::thread::Builder::new()
            .name("im-channel".into())
            .spawn(move || {
                let result = match channel {
                    Channel::Wechat => wechat::run(&worker, resume, &login_ref),
                    _ => {
                        enterprise::run(&worker, channel, credentials, profile).map_err(|e| match e
                        {
                            Error::Stopped | Error::Storage => e,
                            _ => Error::Bot,
                        })
                    }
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
                .and_then(|link| link.input.as_ref())
                .is_some_and(|input| input.try_send(value).is_ok())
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
    // Legacy im route only suggests a choice. im bind explicitly applies one.
    cli_pin: Option<String>,
    threads: threads::Picker,
    // A CLI read must not change a desktop suggestion or cancel /resume.
    cli_threads: threads::Picker,
    cli_lookup: Option<Instant>,
    deliveries: std::collections::VecDeque<routing::Delivery>,
}

type RouteOption = (Binding, Target, String, String);
// Passed through a private, inherited pipe only during a confirmed preview restart.
// Never serialize routes, private destinations, input queues or pending tasks.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct PreviewLogin {
    wechat: Option<wechat::Account>,
    bots: Vec<Channel>,
}
impl Gateway {
    pub(super) fn preview_login(&self) -> PreviewLogin {
        let mut login = PreviewLogin::default();
        for channel in Channel::ALL {
            let chat = &self.channels[Self::index(channel)];
            if !chat.online() {
                continue;
            }
            if channel == Channel::Wechat {
                login.wechat = chat
                    .wechat_login
                    .lock()
                    .ok()
                    .and_then(|w| w.upgrade())
                    .map(|a| (*a).clone());
            } else if chat.profile.id().is_some() {
                login.bots.push(channel);
            }
        }
        login
    }
    #[allow(
        dead_code,
        reason = "Only the main executable restores a preview handoff"
    )]
    pub(super) fn resume_preview(&mut self, ctx: &egui::Context, login: PreviewLogin) {
        if let Some(wechat) = login.wechat {
            self.channels[Self::index(Channel::Wechat)].start(ctx, Channel::Wechat, Some(wechat));
        }
        for channel in login.bots {
            let chat = &mut self.channels[Self::index(channel)];
            if channel != Channel::Wechat && chat.credentials.saved_id(&chat.profile) {
                chat.start(ctx, channel, None);
            }
        }
    }
    pub(super) fn new(directory: &std::path::Path) -> Self {
        let mut gateway = Self::default();
        for channel in Channel::ALL {
            let chat = &mut gateway.channels[Self::index(channel)];
            chat.profile = enterprise::Profile::open(directory, channel);
            chat.credentials.reset(&chat.profile);
        }
        gateway
    }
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
    // consistent across them. Include pending routes to cover simultaneous selections.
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
        self.cli_pin = None;
        self.choice = choice;
    }
    pub fn manage(&mut self, channel: Channel) {
        self.selected = channel;
        self.threads = Default::default();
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
            if c.follow
                .as_ref()
                .is_some_and(|b| !sessions.iter().any(|s| b.ready(s)))
            {
                c.pause();
            }
            c.tick(sessions, ctx, bridge);
            if notify_on_failure && c.link.is_none() && !self.open {
                self.open = true;
                self.selected = Channel::ALL[i];
            }
        }
        if let Some(b) = self.choice.as_ref() {
            match sessions.iter().find(|s| b.same_instance(s)) {
                Some(s) if b.matches(s) => {}
                Some(s)
                    if b.conversation.is_none()
                        && self.chat().pending.is_none()
                        && self
                            .cli_pin
                            .as_ref()
                            .is_none_or(|id| Binding::new(s).target(id).is_some()) =>
                {
                    self.choose(Some(Binding::new(s)));
                }
                _ => self.choose(None),
            }
        }
        if self
            .cli_lookup
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(20))
        {
            self.cli_lookup = None;
            self.cli_threads = Default::default();
        }
        self.update_threads(sessions, ctx);
    }

    fn update_threads(&mut self, sessions: &[Session], ctx: &egui::Context) {
        let visible = self.open && self.chat().online();
        if !visible && !self.channels.iter().any(|c| c.follow.is_some()) {
            self.threads = Default::default();
            return;
        }
        let bindings = sessions
            .iter()
            .filter(|s| s.display_agent() == Agent::Codex && Binding::running(s))
            .filter(|s| {
                visible
                    || self
                        .channels
                        .iter()
                        .any(|c| c.follow.as_ref().is_some_and(|b| b.matches(s)))
            })
            .map(Binding::new)
            .collect();
        self.threads.update(bindings, ctx);
        if !self.threads.loading() {
            self.finish_switches(|c, binding, target| c.start_route(ctx, binding, target));
        }
    }

    fn finish_switches(&mut self, mut validate: impl FnMut(&mut Chat, Binding, Target)) {
        for i in 0..self.channels.len() {
            let c = &self.channels[i];
            if c.reconnecting || !c.online() {
                continue;
            }
            let Some(b) = c.follow.clone() else { continue };
            let items = self.threads.items(&b);
            let next = match items {
                [item]
                    if b.codex_thread.is_some()
                        && !self.occupied(i, &b)
                        && !self.thread_conflict(i, &b.id, &item.id) =>
                {
                    item.target(&b)
                }
                _ => None,
            };
            let c = &mut self.channels[i];
            c.follow = None;
            if let Some(target) = next {
                validate(c, b, target);
            } else {
                c.route_error = true;
            }
        }
    }
    fn pinned_thread(&self, b: &Binding) -> Option<String> {
        b.known_thread()
            .or_else(|| {
                self.other_threads(Self::index(self.selected))
                    .find(|(id, _)| *id == b.id)
                    .map(|(_, thread)| thread)
            })
            .or_else(|| {
                self.cli_pin
                    .clone()
                    .filter(|_| self.choice.as_ref() == Some(b))
            })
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
        let retrying = self.channels.iter().any(|c| c.online() && c.reconnecting);
        let color = if retrying {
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
            || !chat.online()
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
            chat.pin.clear();
            if chat.awaiting_phone()
                && let Some(link) = &mut chat.link
            {
                // End QR polling and PIN entry, but keep the result channel open
                // for an approval already on its way from the phone.
                link.input = None;
                chat.stage = Stage::ClosingQr;
                chat.waiting_since = None;
            } else if !chat.online() {
                chat.reset();
            }
        }
        self.choose(None);
    }
    fn channel_tabs(&mut self, ui: &mut egui::Ui, width: f32) {
        let items = Channel::ALL.map(|channel| {
            let (icon, label) = channel.item(ui.ctx());
            let text = ui.painter().layout_no_wrap(
                label.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                egui::Color32::PLACEHOLDER,
            );
            (channel, icon, text)
        });
        let icon_slot = Channel::ICON_SIZE + chrome::TOOL_GAP;
        let single_row = items.len() <= 4
            && items
                .iter()
                .all(|(_, _, text)| icon_slot + text.size().x + 10.0 <= width / items.len() as f32);
        let columns = if single_row { items.len() } else { 2 };
        let cell = egui::vec2(width / columns as f32, chrome::TAB_HEIGHT);
        let (strip, _) = ui.allocate_exact_size(
            egui::vec2(
                width,
                chrome::TAB_HEIGHT * items.len().div_ceil(columns) as f32,
            ),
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
            let fill = chrome::tool_fill(&response);
            if fill != egui::Color32::TRANSPARENT {
                painter.rect_filled(
                    rect.shrink2(egui::vec2(1.0, 3.0)),
                    chrome::TOOL_RADIUS,
                    fill,
                );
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
                rect.left() + chrome::GAP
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
                if selected || fill != egui::Color32::TRANSPARENT {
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
        ui.add_space(dialogs::GAP);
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
        // Center the two fields with room for a full footer row on either side.
        let form_height =
            4. * chrome::CONTROL + 3. * dialogs::GAP + if width < 320. { 44. } else { 0. };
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
            Stage::Setup | Stage::ClosingQr | Stage::Failed(_) => {
                let error = match chat.stage {
                    Stage::Failed(e) => Some(e),
                    _ => None,
                };
                let ready = ui
                    .vertical(|ui| {
                        ui.set_min_height(form_height);
                        if channel == Channel::Wechat {
                            ui.add_space((form_height - 28.) * 0.5);
                            ui.vertical_centered(|ui| {
                                if let Some(error) = error {
                                    ui.colored_label(chrome::FAILED, error.label(ctx));
                                } else {
                                    ui.label(tr(
                                        ctx,
                                        "微信扫码连接 ClawBot",
                                        "Scan with WeChat to connect ClawBot",
                                    ));
                                }
                            });
                            return true;
                        }
                        // Center the two fields independently of the optional footer.
                        let fields_height = 2. * chrome::CONTROL + dialogs::GAP;
                        ui.add_space((form_height - fields_height) * 0.5);
                        let ready = chat.credentials.form(
                            channel,
                            &chat.profile,
                            ui,
                            width,
                            waiting.is_some(),
                        );
                        let saved = chat.profile.id();
                        let error = error.or_else(|| {
                            saved
                                .as_deref()
                                .is_some_and(str::is_empty)
                                .then_some(Error::Storage)
                        });
                        if saved.is_some() || error.is_some() {
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, chrome::CONTROL),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if waiting.is_some() {
                                        ui.disable();
                                    }
                                    if saved.is_some() {
                                        let clear = ui
                                            .link(tr(ctx, "清除凭据", "Forget"))
                                            .on_hover_text(tr(
                                                ctx,
                                                "删除本机保存的机器人凭据",
                                                "Remove saved bot credentials",
                                            ));
                                        if clear.clicked() {
                                            match chat.profile.clear() {
                                                Ok(()) => chat.reset(),
                                                Err(e) => chat.stage = Stage::Failed(e),
                                            }
                                        }
                                    }
                                    if let Some(e) = error {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(e.label(ctx))
                                                            .color(chrome::FAILED),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(e.label(ctx));
                                            },
                                        );
                                    }
                                },
                            );
                        }
                        ready
                    })
                    .inner;
                let label = if channel == Channel::Wechat {
                    tr(ctx, "获取微信二维码", "Get WeChat QR code")
                } else if chat.credentials.saved_id(&chat.profile) {
                    tr(ctx, "重新连接", "Reconnect")
                } else {
                    tr(ctx, "连接", "Connect")
                };
                let progress = if channel == Channel::Wechat {
                    tr(ctx, "正在获取二维码…", "Getting QR code…")
                } else {
                    tr(ctx, "正在连接…", "Connecting…")
                };
                ui.add_space(dialogs::GAP);
                if primary(ui, label, width, ready, waiting.map(|t| (t, progress))) {
                    chat.start(ctx, channel, None);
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
                ui.add_sized([width, chrome::CONTROL], egui::Label::new(hint).truncate());
            }
            Stage::Pin(retry) => {
                ui.vertical(|ui| {
                    ui.set_min_height(form_height);
                    ui.label(tr(
                        ctx,
                        "请输入微信显示的验证码",
                        "Enter the code shown in WeChat",
                    ));
                    ai_terminal::appearance::text_input_style(ui);
                    ui.add_sized(
                        [width, chrome::CONTROL],
                        egui::TextEdit::singleline(&mut chat.pin)
                            .margin(egui::Margin::symmetric(9, 4))
                            .vertical_align(egui::Align::Center)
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
                if primary(
                    ui,
                    tr(ctx, "验证", "Verify"),
                    width,
                    valid,
                    waiting.map(|t| (t, tr(ctx, "正在验证…", "Verifying…"))),
                ) {
                    let pin = std::mem::take(&mut chat.pin);
                    chat.submit(ctx, pin);
                }
            }
            Stage::Reconnecting(_)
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
        let retrying = self.chat().reconnecting;
        ui.vertical(|ui| {
            ui.set_min_height(form_height);
            ui.horizontal_wrapped(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::Vec2::splat(8.), egui::Sense::hover());
                let (color, label) = if retrying {
                    (
                        ui.visuals().warn_fg_color,
                        tr(ctx, "正在重连…", "Reconnecting…"),
                    )
                } else {
                    (chrome::COMPLETED, tr(ctx, "已连接", "Connected"))
                };
                ui.painter().circle_filled(dot.center(), 3., color);
                ui.add(egui::Label::new(label).extend());
                if let Stage::DeliveryFailed = self.chat().stage {
                    let warning =
                        egui::RichText::new(tr(ctx, "上次回复发送失败", "Last reply failed"))
                            .color(ui.visuals().warn_fg_color);
                    // Move the whole warning below the connection state when space is tight.
                    ui.add(egui::Label::new(warning).extend());
                }
            });
            if let Some((binding, target)) = self.target_picker(ui, ctx, sessions, width) {
                self.channels[i].start_route(ctx, binding, target);
            }
            if self.chat().route_error {
                ui.colored_label(
                    chrome::FAILED,
                    tr(
                        ctx,
                        "无法确认当前对话，已暂停转发。",
                        "Cannot verify the conversation. Forwarding paused.",
                    ),
                );
            }
        });
        ui.add_space(dialogs::GAP);
        if ui
            .add_sized(
                [width, chrome::CONTROL],
                egui::Button::new(
                    egui::RichText::new(tr(ctx, "断开连接", "Disconnect")).color(chrome::FAILED),
                ),
            )
            .clicked()
        {
            self.channels[i].reset();
            self.choose(None);
        }
    }
    fn route_options(
        &self,
        ctx: &egui::Context,
        sessions: &[Session],
        i: usize,
        picker: &threads::Picker,
        desktop: bool,
    ) -> (Vec<RouteOption>, bool) {
        let suggested =
            |s: &&Session| desktop && self.choice.as_ref().is_some_and(|b| b.matches(s));
        let running = sessions.iter().filter(|s| Binding::running(s));
        let mut options = Vec::new();
        let mut codex = false;
        for s in running
            .clone()
            .filter(suggested)
            .chain(running.filter(|s| !suggested(s)))
        {
            let b = Binding::new(s);
            if !b.ready(s) || self.occupied(i, &b) {
                continue;
            }
            let label = session_label(s);
            if b.agent != Agent::Codex {
                if let Some(target) = b.target("") {
                    options.push((b, target, label, s.spec.directory.display().to_string()));
                }
                continue;
            }
            codex = true;
            let pinned = if desktop {
                self.pinned_thread(&b)
            } else {
                b.known_thread()
            };
            let items = picker.items(&b);
            for item in items {
                if pinned.as_ref().is_some_and(|id| *id != item.id)
                    || self.thread_conflict(i, &b.id, &item.id)
                {
                    continue;
                }
                let Some(target) = item.target(&b) else {
                    continue;
                };
                let name = item
                    .name
                    .as_deref()
                    .or_else(|| s.codex_thread.as_ref().and(s.codex_name.as_deref()))
                    .unwrap_or_else(|| tr(ctx, "未命名对话", "Untitled"));
                let cwd = item.resumed_in.as_deref().unwrap_or(&b.directory);
                let folder = threads::project_label(&b.directory, cwd);
                let title = if items.len() > 1 {
                    format!(
                        "{name} · …{} · {label} · {folder}",
                        &item.id[item.id.len() - 6..]
                    )
                } else {
                    format!("{name} · {label} · {folder}")
                };
                options.push((
                    b.clone(),
                    target,
                    title,
                    format!("{name}\n{label}\n{}\n{}", cwd.display(), item.id),
                ));
            }
        }
        (options, codex)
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
        let (options, codex) = self.route_options(ctx, sessions, i, &self.threads, true);
        let active = |b: &Binding, t: &Target| {
            route
                .as_ref()
                .is_some_and(|r| r.binding == *b && r.target.thread() == t.thread())
        };
        let current = options.iter().find(|(b, t, _, _)| active(b, t));
        let checking = self.chat().pending.is_some() || self.chat().follow.is_some();
        let label = if let Some((_, _, label, _)) = current {
            label.clone()
        } else if let Some(s) = route
            .as_ref()
            .and_then(|r| sessions.iter().find(|s| r.binding.matches(s)))
        {
            session_label(s)
        } else {
            if checking || (self.threads.loading() && options.is_empty()) {
                tr(ctx, "正在识别会话…", "Finding sessions…")
            } else if !options.is_empty() {
                tr(ctx, "选择会话", "Choose a session")
            } else if !sessions.iter().any(Binding::running) {
                tr(ctx, "暂无运行中的会话", "No running sessions")
            } else if self.threads.failed() {
                tr(
                    ctx,
                    "无法获取会话，请刷新",
                    "Cannot load sessions. Refresh to retry.",
                )
            } else {
                tr(ctx, "暂无可用会话", "No available sessions")
            }
            .to_owned()
        };
        let mut next = None;
        let mut clear = false;
        ui.horizontal(|ui| {
            let list_width = if codex {
                width - chrome::CONTROL - ui.spacing().item_spacing.x
            } else {
                width
            };
            ui.add_enabled_ui(
                !self.chat().reconnecting && (!options.is_empty() || route.is_some() || checking),
                |ui| {
                    // ComboBox::width is a minimum. Reserve space for refresh before truncating.
                    ui.set_max_width(list_width);
                    let combo = egui::ComboBox::from_id_salt(("im-target", i))
                        .width(list_width)
                        .truncate()
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.set_max_width(list_width - 2. * ui.spacing().menu_margin.leftf());
                            if route.is_some() || checking {
                                clear = ui.button(tr(ctx, "不转发", "No forwarding")).clicked();
                            }
                            for (binding, target, title, tip) in &options {
                                let selected = active(binding, target);
                                let row = chrome::tab_button(
                                    selected,
                                    egui::Button::new(title).truncate(),
                                );
                                if ui.add_enabled(!checking, row).on_hover_text(tip).clicked()
                                    && !selected
                                {
                                    next = Some((binding.clone(), target.clone()));
                                }
                            }
                        });
                    if let Some((_, _, _, tip)) = current {
                        combo.response.on_hover_text(tip);
                    }
                },
            );
            if codex {
                let icon = egui::RichText::new("\u{eb37}").font(egui::FontId::new(
                    15.,
                    egui::FontFamily::Name("codicons".into()),
                ));
                let refresh = egui::Button::new(icon)
                    .frame(false)
                    .min_size(egui::Vec2::splat(chrome::CONTROL));
                if ui
                    .add_enabled(!checking && !self.threads.loading(), refresh)
                    .on_hover_text(tr(ctx, "刷新会话", "Refresh sessions"))
                    .clicked()
                {
                    self.threads = Default::default();
                    ctx.request_repaint();
                }
            }
        });
        if clear {
            self.channels[i].pause();
            self.choose(None);
            return None;
        }
        if let Some((binding, _)) = &next {
            self.choose(Some(binding.clone()));
        }
        next
    }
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
    let fill = chrome::primary_fill(&response, interactive);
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
#[path = "gateway/tests.rs"]
mod tests;
