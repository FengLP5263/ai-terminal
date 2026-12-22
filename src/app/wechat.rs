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

#[path = "wechat/codex.rs"]
mod codex;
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
use routing::{Binding, Pending, Routing};

enum Target {
    Codex(codex::Target),
    Composer(std::path::PathBuf),
}
impl Target {
    fn validate(&self, guard: &Guard) -> Result<()> {
        match self {
            Self::Codex(target) => codex::validate(target, guard),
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
    Draft,
    Scrolled,
    Selection,
    PasteUnavailable,
    PasteMismatch,
    InvalidInput,
    Unconfirmed,
    Media,
    Attachment,
    FeishuCli,
    PairTimeout,
    Feishu,
}
type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn label(self, ctx: &egui::Context) -> &'static str {
        match self {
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
                "无法连接本机 Codex 共享服务。请确认会话 ID 正确，且未使用 --no-daemon。",
                "Check the session ID and the local Codex daemon. Standalone sessions are unsupported.",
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
    Checking,
    Qr(qrcode::QrCode),
    Scanned,
    Pair(String),
    Pin(bool),
    Confirm(String),
    Online,
    Working,
    Message(Guard, live::Request),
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
        self.guard.check()?;
        self.updates.send(state).map_err(|_| Error::Stopped)?;
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
        Ok(())
    }
    fn input(&self, deadline: Instant) -> Result<String> {
        let wait = deadline.saturating_duration_since(Instant::now());
        self.input.recv_timeout(wait).map_err(|_| Error::Expired)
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
    pin: String,
    stage: Stage,
    link: Option<Connection>,
    routing: Routing,
    turn: Option<live::Turn>,
    pending: Option<Pending>,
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
        self.turn = None;
        self.route_error = false;
    }
    fn online(&self) -> bool {
        matches!(self.stage, Stage::Online | Stage::Working)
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
            && (route.guard.check().is_err() || !sessions.iter().any(|s| route.binding.ready(s)))
        {
            self.routing.clear();
            self.turn = None;
            self.route_error = true;
        }
        if let Some(p) = &self.pending {
            match p.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                Ok(Ok(target)) if sessions.iter().any(|s| p.binding.ready(s)) => {
                    self.routing.bind(p.binding.clone(), target);
                    self.pending = None;
                    self.route_error = false;
                }
                _ => {
                    self.pending = None;
                    self.route_error = true;
                }
            }
        }
        while let Some(link) = &self.link {
            let stage = match link.updates.try_recv() {
                Ok(stage) => stage,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Stage::Failed(Error::Stopped),
            };
            if let Stage::Message(guard, request) = stage {
                if guard.check().is_ok()
                    && let Some(route) = self.routing.current()
                    && Arc::ptr_eq(&guard.0, &route.guard.0)
                {
                    self.turn = Some(live::Turn::new(request, route.binding.agent));
                }
                continue;
            }
            self.stage = stage;
            if matches!(self.stage, Stage::Failed(_)) {
                self.pause();
                self.link = None;
                break;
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

    fn start(&mut self, ctx: &egui::Context, channel: Channel) {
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
        self.stage = Stage::Checking;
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
            self.stage = Stage::Failed(Error::Stopped);
        }
    }
    fn submit(&mut self, value: String) {
        if self
            .link
            .as_ref()
            .is_some_and(|link| link.input.try_send(value).is_ok())
        {
            self.stage = Stage::Checking;
        }
    }
}

#[derive(Default)]
pub(super) struct Gateway {
    pub open: bool,
    selected: Channel,
    channels: [Chat; 2],
    choice: Option<Binding>,
    thread: String,
}
impl Gateway {
    fn index(channel: Channel) -> usize {
        match channel {
            Channel::Wechat => 0,
            Channel::Feishu => 1,
        }
    }
    fn chat(&self) -> &Chat {
        &self.channels[Self::index(self.selected)]
    }
    fn choose(&mut self, choice: Option<Binding>) {
        self.thread = choice
            .as_ref()
            .and_then(Binding::known_thread)
            .unwrap_or_default();
        self.choice = choice;
    }
    pub fn manage(&mut self, channel: Channel) {
        self.selected = channel;
        self.choose(None);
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
        for (i, c) in self.channels.iter_mut().enumerate() {
            let connected = c.link.is_some();
            c.tick(sessions, ctx, bridge);
            if connected && c.link.is_none() && !self.open {
                self.open = true;
                self.selected = Channel::ALL[i];
            }
        }
        if self
            .choice
            .as_ref()
            .is_some_and(|b| !sessions.iter().any(|s| b.matches(s)))
        {
            self.choose(None);
        }
    }
    pub fn online(&self) -> bool {
        self.channels.iter().any(Chat::online)
    }
    pub fn status_button(&mut self, ui: &mut egui::Ui) {
        let mut online = Channel::ALL
            .into_iter()
            .filter(|&c| self.channels[Self::index(c)].online());
        let Some(first) = online.next() else { return };
        let label = if online.next().is_some() {
            "IM ×2"
        } else {
            first.label(ui.ctx())
        };
        let paused = self
            .channels
            .iter()
            .any(|c| c.online() && c.routing.current().is_none());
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
    pub fn show(&mut self, ctx: &egui::Context, sessions: &[Session]) {
        if !self.open {
            return;
        }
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
            for c in &mut self.channels {
                if !c.online() {
                    *c = Chat::default();
                }
            }
            self.choose(None);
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
        ui.horizontal(|ui| {
            for channel in Channel::ALL {
                let button = chrome::tab_button(
                    self.selected == channel,
                    egui::Button::new(channel.item(ctx)),
                );
                if ui.add(button).clicked() && self.selected != channel {
                    self.manage(channel);
                }
            }
        });
        ui.add_space(6.);
        let channel = self.selected;
        let i = Self::index(channel);
        let chat = &mut self.channels[i];
        match &chat.stage {
            Stage::Setup | Stage::Failed(_) => {
                if channel == Channel::Feishu {
                    ui.label(tr(ctx,"用 lark-cli 连接已订阅「接收消息」的机器人。","Use a configured lark-cli bot subscribed to Receive message over a persistent connection."));
                }
                ui.weak(tr(
                    ctx,
                    "先配对账号，再选择接收消息的会话。",
                    "Pair your account, then choose a session.",
                ));
                if let Stage::Failed(e) = chat.stage {
                    ui.colored_label(chrome::FAILED, e.label(ctx));
                }
                ui.add_space(6.);
                if primary(
                    ui,
                    match channel {
                        Channel::Wechat => tr(ctx, "获取微信二维码", "Get WeChat QR code"),
                        Channel::Feishu => tr(ctx, "连接飞书机器人", "Connect Feishu bot"),
                    },
                    width,
                    true,
                ) {
                    chat.start(ctx, channel);
                }
            }
            Stage::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr(ctx, "正在连接…", "Connecting…"));
                });
            }
            Stage::Qr(code) => {
                ui.vertical_centered(|ui| {
                    paint_qr(ui, code);
                    ui.add_space(6.);
                    ui.label(tr(
                        ctx,
                        "用个人微信扫码，在手机上确认连接",
                        "Scan with WeChat and confirm on your phone",
                    ));
                });
            }
            Stage::Pair(code) => {
                ui.label(tr(ctx,"请在 3 分钟内将配对码私聊发给飞书机器人。","Send this code privately to the Feishu bot within three minutes. Keep it private."));
                ui.horizontal(|ui| {
                    ui.monospace(code);
                    if ui.button(tr(ctx, "复制", "Copy")).clicked() {
                        ctx.copy_text(code.clone());
                    }
                });
            }
            Stage::Scanned => {
                ui.label(tr(
                    ctx,
                    "已扫码，请在微信中确认。",
                    "Scanned. Confirm in WeChat.",
                ));
            }
            Stage::Pin(retry) => {
                if *retry {
                    ui.colored_label(
                        chrome::FAILED,
                        tr(ctx, "验证码不正确，请重试。", "Incorrect code. Try again."),
                    );
                }
                ui.label(tr(
                    ctx,
                    "请输入微信显示的验证码",
                    "Enter the code shown in WeChat",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut chat.pin)
                        .password(true)
                        .char_limit(12),
                );
                let valid = !chat.pin.is_empty() && chat.pin.bytes().all(|b| b.is_ascii_digit());
                if primary(ui, tr(ctx, "验证", "Verify"), width, valid) {
                    let pin = std::mem::take(&mut chat.pin);
                    chat.submit(pin);
                }
            }
            Stage::Confirm(owner) => {
                ui.label(format!("{}  ·  …{owner}", channel.label(ctx)));

                ui.label(tr(
                    ctx,
                    "请核对配对账号。它可以发起任务并接收回复。授权仍需在电脑上处理。",
                    "Confirm you initiated pairing. This account can send tasks and receive replies. The agent retains its current permissions. Handle approvals on this computer.",
                ));
                ui.weak(tr(
                    ctx,
                    "允许收发图片、文件、语音和视频，含答复明确标记的项目附件。",
                    "Allows images, files, voice and video, including designated project attachments.",
                ));
                ui.add_space(6.);
                if primary(ui, tr(ctx, "允许连接", "Allow connection"), width, true) {
                    chat.submit("connect".into());
                }
            }

            Stage::Online | Stage::Working | Stage::Message(..) => {
                self.route_controls(ui, ctx, sessions, width);
            }
        }
    }
    fn route_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        sessions: &[Session],
        width: f32,
    ) {
        let i = Self::index(self.selected);
        let route = self.chat().routing.current();
        let current = route
            .as_ref()
            .and_then(|r| sessions.iter().find(|s| r.binding.matches(s)));
        let status = if current.is_none() {
            tr(ctx, "已连接 · 转发已暂停", "Connected · forwarding paused")
        } else if matches!(self.chat().stage, Stage::Working) {
            tr(ctx, "已连接 · 正在处理消息", "Connected · processing")
        } else {
            tr(ctx, "已连接 · 正在转发", "Connected · forwarding")
        };
        ui.colored_label(
            if current.is_some() {
                chrome::COMPLETED
            } else {
                ui.visuals().warn_fg_color
            },
            status,
        );
        if let Some(s) = current {
            ui.add(egui::Label::new(egui::RichText::new(&s.spec.name).strong()).truncate());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(s.spec.directory.to_string_lossy())
                        .small()
                        .weak(),
                )
                .truncate(),
            );
        }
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
        ui.add_space(5.);
        ui.separator();
        let other = &self.channels[1 - i];
        let unavailable = other
            .routing
            .current()
            .map(|r| r.binding.id.clone())
            .or_else(|| other.pending.as_ref().map(|p| p.binding.id.clone()));
        let choice = self
            .choice
            .as_ref()
            .and_then(|b| sessions.iter().find(|s| b.matches(s)));
        let mut next = None;
        egui::ComboBox::from_id_salt(("im-target", i))
            .width(width)
            .truncate()
            .selected_text(choice.map_or(
                tr(ctx, "选择运行中的会话", "Choose a running session"),
                |s| s.spec.name.as_str(),
            ))
            .show_ui(ui, |ui| {
                for s in sessions.iter().filter(|s| Binding::running(s)) {
                    let available = unavailable.as_ref() != Some(&s.spec.id);
                    let title = format!("{} · {}", s.spec.name, s.display_agent().label());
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
                        next = Some(Binding::new(s))
                    }
                }
            });
        if let Some(next) = next {
            self.choose(Some(next))
        }
        if let Some(b) = self.choice.as_ref() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(b.directory.to_string_lossy())
                        .small()
                        .weak(),
                )
                .truncate(),
            );
            if b.agent == Agent::Codex && b.known_thread().is_none() {
                ui.add_sized(
                    [width, chrome::CONTROL],
                    egui::TextEdit::singleline(&mut self.thread)
                        .hint_text(tr(
                            ctx,
                            "从 Codex /status 复制会话 ID",
                            "Session ID from Codex /status",
                        ))
                        .char_limit(64),
                );
            }
            if let Some(id) = b.known_thread() {
                ui.add(egui::Label::new(egui::RichText::new(id).small().weak()).truncate());
            }
            let valid = b.target(&self.thread);
            let ready = sessions.iter().any(|s| b.ready(s));
            let occupied = unavailable.as_ref() == Some(&b.id);
            if occupied {
                ui.weak(tr(
                    ctx,
                    "此会话正被另一渠道使用。",
                    "Another channel is using this session.",
                ));
            } else if !ready {
                ui.weak(tr(ctx, "等待会话状态连接。", "Waiting for session status."));
            } else if b.agent != Agent::Codex {
                ui.weak(tr(
                    ctx,
                    "请清空输入框并滚动到底部。",
                    "Leave the prompt empty and scroll to the bottom.",
                ));
            }
            let enabled = ready && !occupied && valid.is_some() && self.chat().pending.is_none();
            if primary(
                ui,
                tr(ctx, "确认转发到此会话", "Forward to this session"),
                width,
                enabled,
            ) && let Some(target) = valid
            {
                let binding = b.clone();
                self.channels[i].pause();
                match Pending::validate(binding, target, ctx) {
                    Ok(p) => self.channels[i].pending = Some(p),
                    Err(_) => self.channels[i].route_error = true,
                }
                self.choose(None);
            }
        }
        if self.chat().pending.is_some() {
            ui.spinner();
        }
        ui.weak(tr(
            ctx,
            "切换或暂停会停止回传，不会撤销已提交的任务。",
            "Switching or pausing stops replies. Submitted tasks can still run.",
        ));
        ui.add_space(6.);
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
}
fn primary(ui: &mut egui::Ui, text: &str, width: f32, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.hovered.bg_stroke = egui::Stroke::NONE;
        widgets.active.bg_stroke = egui::Stroke::NONE;
        ui.add_sized(
            [width, chrome::CONTROL],
            egui::Button::new(egui::RichText::new(text).color(egui::Color32::WHITE))
                .fill(egui::Color32::from_rgb(24, 92, 156))
                .stroke(egui::Stroke::NONE),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    })
    .inner
}

fn paint_qr(ui: &mut egui::Ui, code: &qrcode::QrCode) {
    let n = code.width();
    let ppp = ui.ctx().pixels_per_point();
    let side = ui.available_width().min(212.);
    let pitch = ((side * ppp / (n + 8) as f32).floor().max(1.)) / ppp;
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::splat((n + 8) as f32 * pitch),
        egui::Sense::hover(),
    );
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
    fn session(id: &str) -> Session {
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
                let mut chat = Gateway::default();
                chat.select(&session, Channel::Feishu);
                let mut frame = |events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(360.0);
                            chat.content(ui, &ctx, std::slice::from_ref(&session), 360.0);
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
                    ((labels, icons), chat.selected)
                };
                frame(vec![]);
                let (layout, _) = frame(vec![]);
                let (labels, _) = layout;
                let mut selected = Channel::Feishu;
                for (channel, label) in Channel::ALL.into_iter().zip(labels) {
                    let pos = label.center();
                    let button = |pressed| Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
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
                            "{language:?} {zoom}"
                        );
                        assert_eq!(frame(vec![]), (layout, selected), "{language:?} {zoom}");
                    }
                }
            }
        }
    }

    #[test]
    fn changing_the_candidate_does_not_change_an_online_route() {
        let mut gateway = Gateway::default();
        let first = session("first");
        let binding = Binding::new(&first);
        let routing = &gateway.channels[1].routing;
        routing.bind(binding, Target::Composer(".".into()));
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
            routing.bind(Binding::new(&s), Target::Composer(".".into()));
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
            c.routing.bind(
                Binding::new(&session(&i.to_string())),
                Target::Composer(".".into()),
            );
        }
        let status = g.control(&ImCommand::Status, None, &ctx).unwrap();
        assert_eq!(status["channels"][0]["session_id"], "0");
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
    }
}
