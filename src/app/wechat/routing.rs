//! A channel owns only its account. A route is an independently revocable
//! lease on one running Agent. Never hold the routing lock across I/O.
use super::media::Reply;
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
pub(super) fn chunks(text: &str) -> Vec<String> {
    const LIMIT: usize = 3500;
    const TRUNCATED: &str = "\n…（请在电脑上查看全文）";
    let mut chunks = Vec::new();
    let mut rest = text;
    while !rest.is_empty() && chunks.len() < 8 {
        let budget = if chunks.len() == 7 && rest.len() > LIMIT {
            LIMIT - TRUNCATED.len()
        } else {
            LIMIT
        };
        let end = rest.floor_char_boundary(budget);
        let (head, tail) = rest.split_at(end);
        chunks.push(head.to_owned());
        rest = tail;
    }
    if !rest.is_empty() {
        chunks.last_mut().unwrap().push_str(TRUNCATED);
    }
    chunks
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(super) fn answer(result: Result<Reply>) -> Result<Reply> {
    let message: String = match result {
        Ok(reply) => return Ok(reply),
        Err(Error::Attachment) => "附件不可用或超过 20 MiB，未提交。".into(),
        Err(Error::Media) => {
            "图片读取失败或超过限制，未提交。请发送 8 MiB 以内的 PNG、JPEG、WebP 或 GIF 图片。"
                .into()
        }
        Err(Error::Busy) => "会话正忙或等待确认，请稍后再发。".into(),
        Err(Error::Occupied) => "未提交。会话正忙，请等当前任务结束后再发。".into(),
        Err(Error::Waiting) => "未提交。会话正在等待确认，请先在电脑上处理。".into(),
        Err(Error::TaskFailed) => "未提交。上次任务失败，请先在电脑上检查会话。".into(),
        Err(Error::Draft) => "未提交。请检查电脑上的对话输入框是否已就绪且为空。".into(),
        Err(Error::Selection) => "未提交。终端里有选中的文字，请取消选择后重发。".into(),
        Err(Error::PasteUnavailable) => {
            "未提交。当前终端未开启安全粘贴，请确认已进入 Agent 对话界面。".into()
        }
        Err(Error::Scrolled) => "未提交。终端正在查看历史记录，请滚动到底部后重发。".into(),
        Err(Error::PasteMismatch) => {
            "未提交。粘贴后未能核对完整消息，请先在电脑上检查草稿，避免重复发送。".into()
        }
        Err(Error::InvalidInput) => "未提交。请发送简短的纯文字消息，勿发送命令或控制字符。".into(),
        Err(Error::Unconfirmed) => "未能确认本轮回复，请在电脑上查看。".into(),
        Err(e) => return Err(e),
    };
    Ok(message.into())
}

use std::{path::PathBuf, sync::Mutex};

#[derive(Clone, PartialEq)]
pub(super) struct Binding {
    pub id: String,
    generation: String,
    invocation: Option<String>,
    pub agent: Agent,
    pub(super) conversation: Option<String>,
    pub(super) codex_name: Option<String>,
    pub directory: PathBuf,
}
impl Binding {
    pub fn new(s: &Session) -> Self {
        Self {
            id: s.spec.id.clone(),
            generation: s.generation.clone(),
            invocation: s.invocation.clone(),
            agent: s.display_agent(),
            conversation: s.status.session_id.clone(),
            codex_name: s.codex_name.clone(),
            directory: s.spec.directory.clone(),
        }
    }
    pub fn running(s: &Session) -> bool {
        !s.display_agent().is_shell()
            && s.backend.is_some()
            && s.status.activity != Activity::Exited
            && !s.agent_process.as_ref().is_some_and(|p| p.exited())
    }
    pub fn same_instance(&self, s: &Session) -> bool {
        self.id == s.spec.id
            && self.generation == s.generation
            && self.invocation == s.invocation
            && self.agent == s.display_agent()
            && self.directory == s.spec.directory
            && Self::running(s)
    }
    pub fn matches(&self, s: &Session) -> bool {
        self.same_instance(s) && self.conversation == s.status.session_id
    }
    pub fn conflicts(&self, other: &Self) -> bool {
        self.id != other.id
            && self.agent == other.agent
            && self.conversation.is_some()
            && self.conversation == other.conversation
    }
    pub fn ready(&self, s: &Session) -> bool {
        self.matches(s) && (self.agent == Agent::Codex || live::connected(s))
    }
    pub fn known_thread(&self) -> Option<String> {
        if self.agent != Agent::Codex {
            return None;
        }
        self.conversation
            .as_deref()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .map(|id| id.to_string())
    }
    pub fn target(&self, thread: &str) -> Option<Target> {
        if self.agent == Agent::Codex {
            let thread = uuid::Uuid::parse_str(thread.trim()).ok()?.to_string();
            if self.known_thread().is_some_and(|id| id != thread) {
                return None;
            }
            Some(Target::Codex(codex::Target {
                directory: self.directory.clone(),
                thread,
            }))
        } else {
            Some(Target::Composer(self.directory.clone()))
        }
    }
}

pub(super) struct Route {
    pub binding: Binding,
    pub guard: Guard,
    pub target: Target,
    remote_turn: Arc<Mutex<()>>,
    since: u64,
    pub(super) checking_title: AtomicBool,
}
impl Route {
    pub(super) fn active(&self) -> bool {
        self.guard.check().is_ok() && !self.checking_title.load(Ordering::Acquire)
    }
}
#[derive(Clone, Default)]
pub(super) struct Routing(Arc<Mutex<Option<Arc<Route>>>>);
impl Routing {
    pub fn current(&self) -> Option<Arc<Route>> {
        self.0.lock().unwrap().clone()
    }
    pub fn clear(&self) {
        if let Some(old) = self.0.lock().unwrap().take() {
            old.guard.cancel()
        }
    }
    pub fn bind(&self, session: &Session, target: Target) {
        let mut slot = self.0.lock().unwrap();
        if let Some(old) = slot.take() {
            old.guard.cancel()
        }
        *slot = Some(Arc::new(Route {
            binding: Binding::new(session),
            remote_turn: session.remote_turn.clone(),
            target,
            since: now_ms(),
            checking_title: AtomicBool::new(false),
            guard: Guard::default(),
        }));
    }
    // Never replay buffered messages from a previous session into a new one.
    fn resolve(&self, created: u64) -> Option<Arc<Route>> {
        self.current().filter(|r| created > r.since && r.active())
    }
}

// The transport keeps receiving while one consumer owns the active turn.
// Capture the lease at arrival, before buffering; never move input to a new target.
type Receive<'a> = Box<dyn FnOnce(&Guard) -> Result<Option<media::Attachment>> + Send + 'a>;
type Deliver<'a> = Box<dyn FnOnce(Reply, &Guard) -> Result<()> + Send + 'a>;
struct Message<'a> {
    route: Option<Arc<Route>>,
    text: String,
    receive: Receive<'a>,
    send: Deliver<'a>,
}

pub(super) struct Dispatch<'a> {
    routing: Routing,
    tx: SyncSender<Message<'a>>,
}
impl<'a> Dispatch<'a> {
    pub fn push(
        &self,
        created: u64,
        text: &str,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>> + Send + 'a,
        send: impl FnOnce(Reply, &Guard) -> Result<()> + Send + 'a,
    ) -> Result<()> {
        self.tx
            .send(Message {
                route: self.routing.resolve(created),
                text: text.to_owned(),
                receive: Box::new(receive),
                send: Box::new(send),
            })
            .map_err(|_| Error::Stopped)
    }
}

#[derive(Default)]
pub(super) struct Inbox<'a> {
    rx: Option<Receiver<Message<'a>>>,
    next: Option<Message<'a>>,
    files: Vec<tempfile::NamedTempFile>,
    accepted: usize,
}
#[cfg(test)]
impl Routing {
    pub(super) fn test_inbox(&self) -> (Dispatch<'static>, Inbox<'static>) {
        let (tx, rx) = mpsc::sync_channel(16);
        (
            Dispatch {
                routing: self.clone(),
                tx,
            },
            Inbox {
                rx: Some(rx),
                ..Default::default()
            },
        )
    }
}
impl Inbox<'_> {
    // Leave a late arrival for the normal start path if the turn has just ended.
    pub fn wait(&mut self, guard: &Guard, timeout: Duration) -> Result<bool> {
        guard.check()?;
        if self.next.is_some() {
            return Ok(true);
        }
        let Some(rx) = &self.rx else {
            guard.sleep(timeout)?;
            return Ok(false);
        };
        let end = Instant::now() + timeout;
        loop {
            let remaining = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining.min(Duration::from_millis(150))) {
                Ok(msg) => {
                    self.next = Some(msg);
                    return Ok(true);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Stopped),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    guard.check()?;
                    if Instant::now() >= end {
                        return Ok(false);
                    }
                }
            }
        }
    }

    pub fn steer(
        &mut self,
        guard: &Guard,
        apply: impl FnOnce(&str, Option<&std::path::Path>) -> Result<()>,
    ) -> Result<()> {
        guard.check()?;
        let Some(msg) = self.next.take() else {
            return Ok(());
        };
        let Some(route) = &msg.route else {
            return (msg.send)(answer(Err(Error::Busy))?, guard);
        };
        if !Arc::ptr_eq(&route.guard.0, &guard.0) {
            self.next = Some(msg);
            return Err(Error::Stopped);
        }
        let result = (|| {
            if !route.active() || self.accepted >= 128 {
                return Err(Error::Busy);
            }
            let attachment = (msg.receive)(guard)?;
            if attachment.is_some() && self.files.len() >= 8 {
                return Err(Error::Attachment);
            }
            let input = route.target.prepare(&msg.text, attachment)?;
            guard.check()?;
            if !route.active() {
                return Err(Error::Busy);
            }
            apply(&input.text, input.image())?;
            self.accepted += 1;
            if let Some(file) = input.file {
                self.files.push(file);
            }
            Ok(())
        })();
        if let Err(e) = result {
            guard.check()?;
            (msg.send)(answer(Err(e))?, guard)?;
        }
        Ok(())
    }
}

impl Worker {
    pub(super) fn listen<'a>(
        &self,
        read: impl FnOnce(&Dispatch<'a>) -> Result<()> + Send,
    ) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(16);
        let dispatch = Dispatch {
            routing: self.routing.clone(),
            tx,
        };
        std::thread::scope(|scope| {
            let reader = std::thread::Builder::new()
                .name("im-receive".into())
                .spawn_scoped(scope, move || {
                    let result = read(&dispatch);
                    dispatch.routing.clear();
                    result
                })
                .map_err(|_| Error::Network)?;
            let mut inbox = Inbox {
                rx: Some(rx),
                ..Default::default()
            };
            let result = (|| {
                while let Some(msg) = inbox.next.take().or_else(|| inbox.rx.as_ref()?.recv().ok()) {
                    match self.exchange_with(
                        msg.route,
                        &msg.text,
                        msg.receive,
                        msg.send,
                        &mut inbox,
                    ) {
                        // A failed outbound request must not kill the independent
                        // receive loop (which may already have reconnected).
                        Err(Error::Network | Error::Timeout | Error::Bot | Error::Feishu) => {
                            self.update(Stage::DeliveryFailed)?;
                        }
                        result => result?,
                    }
                    inbox.files.clear();
                    inbox.accepted = 0;
                }
                Ok(())
            })();
            drop(inbox);
            if let Err(error) = result {
                let _ = self.update(Stage::Failed(error));
                self.guard.cancel();
            }
            result.and(reader.join().unwrap_or(Err(Error::Network)))
        })
    }

    #[cfg(test)]
    pub(super) fn exchange_burst(&self, text: &str) -> Result<String> {
        let (dispatch, mut inbox) = self.routing.test_inbox();
        dispatch.push(
            now_ms() + 1,
            "add-detail",
            |_| Ok(None),
            |_, _| panic!("steer rejected"),
        )?;
        let mut result = None;
        self.exchange_with(
            self.routing.current(),
            text,
            |_| Ok(None),
            |reply, _| {
                result = Some(reply.text);
                Ok(())
            },
            &mut inbox,
        )?;
        result.ok_or(Error::Unconfirmed)
    }

    #[cfg(test)]
    pub(super) fn exchange(
        &self,
        created: u64,
        text: &str,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>>,
        send: impl FnOnce(media::Reply, &Guard) -> Result<()>,
    ) -> Result<()> {
        self.exchange_with(
            self.routing.resolve(created),
            text,
            receive,
            send,
            &mut Inbox::default(),
        )
    }
    // An undeliverable "not forwarded" notice must not end the account's
    // receive loop. Never retry a send or reassign this message to a later route.
    fn paused_notice(
        &self,
        text: &str,
        send: impl FnOnce(Reply, &Guard) -> Result<()>,
    ) -> Result<()> {
        match send(text.to_owned().into(), &self.guard) {
            Err(e @ (Error::Expired | Error::Login | Error::Stopped)) => Err(e),
            _ => self.guard.check(),
        }
    }

    fn exchange_with(
        &self,
        route: Option<Arc<Route>>,
        text: &str,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>>,
        send: impl FnOnce(media::Reply, &Guard) -> Result<()>,
        inbox: &mut Inbox<'_>,
    ) -> Result<()> {
        self.guard.check()?;
        let Some(route) = route else {
            return self.paused_notice(
                "这条消息未转发。请在 AI Terminal 确认目标会话后重新发送。",
                send,
            );
        };
        // All channels targeting this live session share its input, never its replies.
        // Reserve it before downloading an attachment or checking Codex's idle state.
        let guard = &route.guard;
        if guard.check().is_err() {
            return Ok(());
        }
        let Ok(turn) = route.remote_turn.try_lock() else {
            return send(answer(Err(Error::Occupied))?, guard);
        };
        self.update(Stage::Working)?;
        let result = receive(guard).and_then(|attachment| {
            // A title change can arrive during an attachment download.
            if !route.active() {
                return Err(Error::Target);
            }
            route.target.ask(self, guard, text, attachment, inbox)
        });
        drop(turn);
        self.guard.check()?;
        if guard.check().is_err() {
            self.update(Stage::Online)?;
            return Ok(());
        }
        let delivered = match result {
            Err(
                Error::Target | Error::Codex | Error::Network | Error::Timeout | Error::Stopped,
            ) => {
                // A target error is never a transport failure. Only invalidate this lease.
                guard.cancel();
                self.update(Stage::Online)?;
                return self.paused_notice(
                    "原会话不可用，转发已暂停。请在 AI Terminal 选择其他会话。",
                    send,
                );
            }
            outcome => send(answer(outcome)?, guard),
        };
        self.update(Stage::Online)?;
        if guard.check().is_err() {
            Ok(())
        } else {
            delivered
        }
    }
}

impl Target {
    pub(super) fn thread(&self) -> Option<&str> {
        match self {
            Self::Codex(c) => Some(&c.thread),
            Self::Composer(_) => None,
        }
    }

    fn ask(
        &self,
        worker: &Worker,
        guard: &Guard,
        text: &str,
        attachment: Option<media::Attachment>,
        inbox: &mut Inbox<'_>,
    ) -> Result<media::Reply> {
        let input = self.prepare(text, attachment)?;
        guard.check()?;
        match self {
            Self::Codex(target) => codex::ask(target, &input.text, input.image(), guard, inbox),
            Self::Composer(directory) => {
                let answer = live::ask(worker, guard, &input.text, inbox)?;
                media::Reply::collect(answer, directory, Vec::new(), None, guard)
            }
        }
    }

    fn prepare(&self, text: &str, attachment: Option<media::Attachment>) -> Result<Prepared> {
        let file = attachment
            .as_ref()
            .map(media::Attachment::stage)
            .transpose()?;
        let path = file.as_ref().map(|f| f.path());
        let image = attachment
            .as_ref()
            .is_some_and(|a| a.kind == media::Kind::Image);
        let native = image && matches!(self, Self::Codex(_));
        // Preserve the message, including follow-ups. Only a received file
        // without a native input type needs a local path in the composer.
        let text = if let Some(path) = path.filter(|_| !native) {
            let label = if image { "图片" } else { "附件" };
            let caption = if text.trim().is_empty() {
                "请查看这个附件。"
            } else {
                text
            };
            let name = path.to_str().ok_or(Error::Media)?;
            format!("{caption} {label}文件：\"{name}\"")
        } else {
            text.to_owned()
        };
        Ok(Prepared { text, file, native })
    }
}

#[test]
fn attachment_requests_and_steers_do_not_inject_instructions() {
    let dir = tempfile::tempdir().unwrap();
    for target in [
        Target::Codex(codex::Target {
            directory: dir.path().into(),
            thread: "test".into(),
        }),
        Target::Composer(dir.path().into()),
    ] {
        for text in [
            "给我发个文件",
            "好的，你随便给我发送一个图片吧",
            "Send me an HTML file",
        ] {
            assert_eq!(target.prepare(text, None).unwrap().text, text);
        }
        let file = media::Attachment {
            kind: media::Kind::File,
            name: "sample.txt".into(),
            data: b"fixture".to_vec(),
        };
        let input = target.prepare("给我发个文件", Some(file)).unwrap();
        let path = input.file.as_ref().unwrap().path();
        assert_eq!(
            input.text,
            format!("给我发个文件 附件文件：\"{}\"", path.display())
        );

        let routing = Routing::default();
        routing.bind(&super::tests::session("input"), target);
        let guard = routing.current().unwrap().guard.clone();
        let (tx, mut inbox) = routing.test_inbox();
        let follow_up = "再来一个文件";
        tx.push(
            now_ms() + 1,
            follow_up,
            |_| Ok(None),
            |_, _| panic!("unexpected rejection"),
        )
        .unwrap();
        assert!(inbox.wait(&guard, Duration::ZERO).unwrap());
        let mut submitted = None;
        inbox
            .steer(&guard, |text, _| {
                submitted = Some(text.to_owned());
                Ok(())
            })
            .unwrap();
        assert_eq!(submitted.as_deref(), Some(follow_up));
    }
}

struct Prepared {
    text: String,
    file: Option<tempfile::NamedTempFile>,
    native: bool,
}
impl Prepared {
    fn image(&self) -> Option<&std::path::Path> {
        self.file.as_ref().filter(|_| self.native).map(|f| f.path())
    }
}

pub(super) struct Pending {
    pub thread: Option<String>,
    pub started: f64,
    pub binding: Binding,
    pub guard: Guard,
    pub result: Receiver<Result<Target>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.guard.cancel()
    }
}
impl Pending {
    pub fn validate(binding: Binding, target: Target, ctx: &egui::Context) -> Result<Self> {
        let guard = Guard::default();
        let started = ctx.input(|i| i.time);
        let thread = target.thread().map(str::to_owned);
        let checking = guard.clone();
        let name = binding.codex_name.clone();
        let (tx, result) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("im-validate".into())
            .spawn(move || {
                let outcome = target.validate(&checking, name.as_deref()).map(|()| target);
                let _ = tx.send(outcome);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            })
            .map_err(|_| Error::Target)?;
        Ok(Self {
            thread,
            started,
            binding,
            guard,
            result,
        })
    }
}
