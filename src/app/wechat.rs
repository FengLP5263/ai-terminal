//! Opt-in, in-memory link between one paired IM account and one live Agent session.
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

    fn ask(&self, worker: &Worker, text: &str, bytes: Option<&[u8]>) -> Result<media::Reply> {
        worker.guard.check()?;
        let file = bytes.map(media::incoming).transpose()?;
        let path = file.as_ref().map(|file| file.path());
        worker.guard.check()?;
        match self {
            Self::Codex(target) => codex::ask(target, text, path, &worker.guard),
            Self::Composer(directory) => {
                let prompt;
                let question = if let Some(path) = path {
                    let name = path.to_str().ok_or(Error::Media)?;
                    let caption = if text.is_empty() {
                        "请查看这张图片。"
                    } else {
                        text
                    };
                    prompt = format!("{caption} 图片文件：\"{name}\"");
                    &prompt
                } else {
                    text
                };
                let answer = live::ask(worker, question)?;
                media::Reply::collect(answer, directory, Vec::new(), None, &worker.guard)
            }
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
    Message(live::Request),
    Failed(Error),
}

struct Worker {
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
pub(super) struct Chat {
    pub open: bool,
    channel: Channel,
    local_id: String,
    generation: String,
    invocation: Option<String>,
    agent: Agent,
    conversation: Option<String>,
    turn: Option<live::Turn>,
    thread: String,
    pin: String,
    stage: Stage,
    link: Option<Connection>,
}

impl Chat {
    pub fn select(&mut self, session: &Session, channel: Channel) {
        if self.link.is_none() {
            *self = Self {
                channel,
                local_id: session.spec.id.clone(),
                generation: session.generation.clone(),
                invocation: session.invocation.clone(),
                agent: session.display_agent(),
                conversation: session.status.session_id.clone(),
                ..Self::default()
            };
        }
        self.open = true;
    }

    fn bound<'a>(&self, sessions: &'a [Session]) -> Option<&'a Session> {
        sessions.iter().find(|s| {
            s.spec.id == self.local_id
                && s.generation == self.generation
                && s.invocation == self.invocation
                && s.backend.is_some()
                && s.display_agent() == self.agent
                && !self.agent.is_shell()
                && s.status.activity != Activity::Exited
                && (self.agent == Agent::Codex
                    || self.link.is_none()
                    || (s.status.session_id == self.conversation && live::connected(s)))
                && !s.agent_process.as_ref().is_some_and(|p| p.exited())
        })
    }

    // Observe accepted events in order, including a start and stop in one UI pass.
    pub fn observe(&mut self, session: &Session, event: Option<&HookEvent>) {
        if self.agent != Agent::Codex && self.link.is_some() && session.spec.id == self.local_id {
            if self.bound(std::slice::from_ref(session)).is_none() {
                *self = Self::default();
            } else if let Some(turn) = &mut self.turn {
                if self.agent == Agent::Kimi {
                    turn.observe(session.status.activity, turn.awaiting_start());
                } else if let Some(event) = event {
                    turn.hook(session.status.activity, event);
                }
            }
        }
    }

    pub fn tick(&mut self, sessions: &mut [Session], ctx: &egui::Context, bridge: Option<&Bridge>) {
        if !self.open && self.link.is_none() {
            return;
        }
        if self.bound(sessions).is_none() {
            *self = Self::default();
            return;
        }
        if let Some(link) = &self.link {
            while let Ok(stage) = link.updates.try_recv() {
                if let Stage::Message(request) = stage {
                    self.turn = Some(live::Turn::new(request, self.agent));
                    continue;
                }
                self.stage = stage;
                if matches!(self.stage, Stage::Failed(_)) {
                    self.link = None;
                    self.open = true;
                    break;
                }
            }
        }
        if let Some(turn) = &mut self.turn
            && let Some(session) = sessions.iter_mut().find(|s| s.spec.id == self.local_id)
            && let Some(result) = turn.advance(session, ctx, bridge)
        {
            turn.finish(result);
            self.turn = None;
        }
    }
    pub fn online(&self) -> bool {
        matches!(self.stage, Stage::Online | Stage::Working)
    }
    pub fn status_button(&mut self, ui: &mut egui::Ui) {
        let text = self.channel.label(ui.ctx());
        if ui
            .add_sized(
                [64., chrome::CONTROL],
                egui::Button::new(egui::RichText::new(text).color(chrome::COMPLETED)).frame(false),
            )
            .on_hover_text(tr(ui.ctx(), "查看或断开对话连接", "Manage chat connection"))
            .clicked()
        {
            self.open = true;
        }
    }

    fn start(&mut self, ctx: &egui::Context, session: &Session) {
        let target = if self.agent == Agent::Codex {
            let Ok(id) = uuid::Uuid::parse_str(self.thread.trim()) else {
                return;
            };
            self.thread = id.to_string();
            Target::Codex(codex::Target {
                directory: session.spec.directory.clone(),
                thread: self.thread.clone(),
            })
        } else if live::connected(session) {
            self.conversation = session.status.session_id.clone();
            self.thread = self.agent.label().to_owned();
            Target::Composer(session.spec.directory.clone())
        } else {
            return;
        };
        let (tx, updates) = mpsc::sync_channel(8);
        let (input, rx) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let worker = Worker {
            guard: guard.clone(),
            updates: tx,
            input: rx,
            ctx: ctx.clone(),
        };
        self.stage = Stage::Checking;
        self.link = Some(Connection {
            guard,
            updates,
            input,
        });
        let channel = self.channel;
        if std::thread::Builder::new()
            .name("im-agent".into())
            .spawn(move || {
                let run = match channel {
                    Channel::Wechat => ilink::run(&worker, &target),
                    Channel::Feishu => feishu::run(&worker, &target).map_err(|e| match e {
                        Error::Codex
                        | Error::Target
                        | Error::Stopped
                        | Error::FeishuCli
                        | Error::PairTimeout => e,
                        _ => Error::Feishu,
                    }),
                };
                if let Err(e) = run {
                    let _ = worker.update(Stage::Failed(e));
                }
            })
            .is_err()
        {
            self.link = None;
            self.stage = Stage::Failed(Error::Stopped);
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, sessions: &[Session]) {
        if !self.open {
            return;
        }
        let Some(session) = self.bound(sessions) else {
            *self = Self::default();
            return;
        };
        let mut open = true;
        let mut disconnect = false;
        let width = dialogs::content_width(ctx);
        dialogs::window(
            egui::Id::new("wechat-dialog"),
            Channel::menu_title(ctx),
            &mut open,
            width,
        )
        .modal()
        .show(ctx, |ui| disconnect = self.content(ui, ctx, session, width));
        self.open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if disconnect || (!self.open && !self.online()) {
            *self = Self::default();
        }
    }

    fn content(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        session: &Session,
        width: f32,
    ) -> bool {
        dialogs::body(ui);
        ui.add(egui::Label::new(egui::RichText::new(&session.spec.name).strong()).truncate());
        ui.add(
            egui::Label::new(
                egui::RichText::new(session.spec.directory.to_string_lossy())
                    .small()
                    .weak(),
            )
            .truncate(),
        );
        ui.add_space(6.);
        ui.separator();
        ui.add_space(6.);
        match &self.stage {
            Stage::Setup | Stage::Failed(_) => {
                ui.horizontal(|ui| {
                    for channel in Channel::ALL {
                        let button = chrome::tab_button(
                            self.channel == channel,
                            egui::Button::new(channel.item(ctx)),
                        );
                        if ui.add(button).clicked() && self.channel != channel {
                            self.channel = channel;
                            self.stage = Stage::Setup;
                            self.pin.clear();
                        }
                    }
                });
                ui.add_space(6.);
                if self.channel == Channel::Feishu {
                    ui.label(tr(ctx,"用 lark-cli 连接已订阅「接收消息」的机器人。","Use a configured lark-cli bot subscribed to Receive message over a persistent connection."));
                }
                let valid = if self.agent == Agent::Codex {
                    ui.label(tr(
                        ctx,
                        "在此 Codex 会话中输入 /status，复制会话 ID。",
                        "Run /status in this Codex session and copy its session ID.",
                    ));
                    ui.add_sized(
                        [width, chrome::CONTROL],
                        egui::TextEdit::singleline(&mut self.thread)
                            .hint_text(tr(ctx, "Codex 会话 ID", "Codex session ID"))
                            .char_limit(64),
                    );
                    ui.weak(tr(
                        ctx,
                        "连接固定到这个 ID。退出应用后需重新连接。",
                        "The link stays with this ID. Reconnect after restarting the app.",
                    ));
                    uuid::Uuid::parse_str(self.thread.trim()).is_ok()
                } else {
                    ui.strong(self.agent.label());
                    let ready = live::connected(session);
                    if ready {
                        ui.label(tr(
                            ctx,
                            "请保持输入框为空，并将终端滚动到底部。",
                            "Leave the prompt empty and scroll to the bottom.",
                        ));
                        ui.weak(if self.agent == Agent::Kimi {
                            tr(ctx,"只回传远程提问的答复。切换对话前请先断开。","Only remote questions receive replies. Disconnect before switching chats.")
                        } else {
                            tr(ctx,"只回传远程提问的答复。切换对话后需重新连接。","Only remote questions receive replies. Reconnect after switching chats.")
                        });
                    } else {
                        ui.label(tr(ctx, "等待会话状态连接。请先在电脑上完成登录和启动设置。", "Waiting for session status. Finish sign-in and setup on this computer."));
                    }
                    ready
                };
                if let Stage::Failed(e) = self.stage {
                    ui.colored_label(chrome::FAILED, e.label(ctx));
                }
                ui.add_space(6.);
                if primary(
                    ui,
                    match self.channel {
                        Channel::Wechat => tr(ctx, "获取微信二维码", "Get WeChat QR code"),
                        Channel::Feishu => tr(ctx, "连接飞书机器人", "Connect Feishu bot"),
                    },
                    width,
                    valid,
                ) {
                    self.start(ctx, session);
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
                    egui::TextEdit::singleline(&mut self.pin)
                        .password(true)
                        .char_limit(12),
                );
                let valid = !self.pin.is_empty() && self.pin.bytes().all(|b| b.is_ascii_digit());
                if primary(ui, tr(ctx, "验证", "Verify"), width, valid) {
                    let pin = std::mem::take(&mut self.pin);
                    self.submit(pin);
                }
            }
            Stage::Confirm(owner) => {
                ui.label(format!("{}  ·  …{owner}", self.channel.label(ctx)));
                ui.monospace(&self.thread);
                ui.label(tr(
                    ctx,
                    "请核对配对账号。它可以发起任务并接收回复。授权仍需在电脑上处理。",
                    "Confirm you initiated pairing. This account can send tasks and receive replies. The agent retains its current permissions. Handle approvals on this computer.",
                ));
                ui.weak(tr(
                    ctx,
                    "允许收发图片，包括答复中引用的项目内图片。",
                    "Allows images, including project images referenced by replies.",
                ));
                ui.add_space(6.);
                if primary(ui, tr(ctx, "允许连接", "Allow connection"), width, true) {
                    self.submit("connect".into());
                }
            }
            Stage::Online | Stage::Working | Stage::Message(_) => {
                ui.colored_label(
                    chrome::COMPLETED,
                    if matches!(self.stage, Stage::Working) {
                        tr(ctx, "正在处理消息", "Processing a message")
                    } else {
                        match self.channel {
                            Channel::Wechat => tr(ctx, "微信已连接", "WeChat connected"),
                            Channel::Feishu => tr(ctx, "飞书已连接", "Feishu connected"),
                        }
                    },
                );
                ui.monospace(&self.thread);
                ui.label(tr(
                    ctx,
                    "在机器人私聊中发送文字或图片。关闭窗口仍保持连接。",
                    "Send text or an image in the private bot chat. Closing this dialog keeps the connection active.",
                ));
                ui.add_space(6.);
                if ui
                    .add_sized(
                        [width, chrome::CONTROL],
                        egui::Button::new(
                            egui::RichText::new(tr(ctx, "断开连接", "Disconnect"))
                                .color(chrome::FAILED),
                        ),
                    )
                    .clicked()
                {
                    return true;
                }
            }
        }
        false
    }

    fn submit(&mut self, value: String) {
        if self
            .link
            .as_ref()
            .is_some_and(|l| l.input.try_send(value).is_ok())
        {
            self.stage = Stage::Checking;
        }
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
                let mut chat = Chat::default();
                chat.select(&session, Channel::Feishu);
                let mut frame = |events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.set_width(360.0);
                            chat.content(ui, &ctx, &session, 360.0);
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
                    ((labels, icons), chat.channel)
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
    fn selecting_another_session_does_not_retarget_an_existing_link() {
        let mut chat = Chat::default();
        chat.select(&session("first"), Channel::Feishu);
        assert_eq!(chat.channel, Channel::Feishu);
        let guard = Guard::default();
        let (_, updates) = mpsc::sync_channel(1);
        let (input, _) = mpsc::sync_channel(1);
        chat.link = Some(Connection {
            guard: guard.clone(),
            updates,
            input,
        });
        chat.stage = Stage::Online;
        chat.select(&session("second"), Channel::Wechat);
        assert_eq!(chat.channel, Channel::Feishu);
        assert_eq!(chat.local_id, "first");
        chat.tick(&mut [session("second")], &egui::Context::default(), None);
        assert!(!chat.online());
        assert!(matches!(guard.check(), Err(Error::Stopped)));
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
}
