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
        Err(Error::Attachment) => "附件不可用，未提交。".into(),
        Err(Error::Media) => "图片读取失败，未提交。请检查图片格式和分辨率。".into(),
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

use std::{
    path::PathBuf,
    sync::{Mutex, Weak},
};

#[derive(Clone, PartialEq)]
pub(super) struct Binding {
    pub id: String,
    generation: String,
    invocation: Option<String>,
    pub agent: Agent,
    pub(super) conversation: Option<String>,
    pub(super) codex_name: Option<String>,
    pub(super) codex_thread: Option<String>,
    pub directory: PathBuf,
}
impl Binding {
    // A native Codex TUI can /resume without emitting a new SessionStart.
    // The saved launch argument is not a live hook or a channel pin.
    fn live_conversation(s: &Session) -> Option<&str> {
        if s.display_agent() == Agent::Codex
            && s.status.native_lifecycle
            && (s.codex_thread.is_some() || s.status.session_id == s.spec.agent_session_id)
        {
            return None;
        }
        s.status.session_id.as_deref()
    }
    pub fn new(s: &Session) -> Self {
        Self {
            id: s.spec.id.clone(),
            generation: s.generation.clone(),
            invocation: s.invocation.clone(),
            agent: s.display_agent(),
            conversation: Self::live_conversation(s).map(str::to_owned),
            codex_name: if s.codex_thread.is_none() {
                s.codex_name.clone()
            } else {
                None
            },
            codex_thread: s.codex_thread.clone(),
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
        self.same_instance(s)
            && self.conversation.as_deref() == Self::live_conversation(s)
            && self.codex_thread == s.codex_thread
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
            if self.known_thread().is_some_and(|id| id != thread)
                || self
                    .codex_thread
                    .as_ref()
                    .is_some_and(|prefix| !thread.starts_with(prefix))
            {
                return None;
            }
            Some(Target::Codex(codex::Target {
                unnamed_for: None,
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
    remote_turn: Arc<RemoteTurn>,
    files: Mutex<Weak<FileTurn>>,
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
        let route = Arc::new(Route {
            binding: Binding::new(session),
            remote_turn: session.remote_turn.clone(),
            files: Mutex::default(),
            target,
            since: now_ms(),
            checking_title: AtomicBool::new(false),
            guard: Guard::default(),
        });
        *slot = Some(route);
    }
    // Never replay buffered messages from a previous session into a new one.
    fn resolve(&self, created: u64) -> Option<Arc<Route>> {
        self.current().filter(|r| created > r.since && r.active())
    }
}

// The transport keeps receiving while one consumer owns the active turn.
// Capture the lease at arrival, before buffering; never move input to a new target.
type Receive = Box<dyn FnOnce(&Guard) -> Result<Option<media::Attachment>> + Send>;
type Deliver = Arc<dyn Fn(&Reply, &Guard) -> Result<()> + Send + Sync>;
pub(super) type Reaction = Box<dyn FnOnce(&Guard) -> Result<()> + Send>;
type Job = Box<dyn FnOnce() + Send>;

#[path = "delivery.rs"]
pub(super) mod delivery;
pub(super) use delivery::Delivery;
use delivery::FileTurn;

// Reserve at arrival, before queueing or downloading. Only the same route
// and private sender can add input. A busy decision can never be replayed.
#[derive(Default)]
pub(in crate::app) struct RemoteTurn(Mutex<Weak<Owner>>);
struct Owner {
    route: Arc<Route>,
    peer: Option<super::enterprise::Peer>,
}
enum Admission {
    Paused,
    Busy(Arc<Route>),
    Owned(Arc<Owner>),
}
impl Admission {
    fn at(route: Option<Arc<Route>>, peer: Option<super::enterprise::Peer>) -> Self {
        let Some(route) = route else {
            return Self::Paused;
        };
        let mut active = route.remote_turn.0.lock().unwrap();
        if let Some(owner) = active.upgrade() {
            return if Arc::ptr_eq(&owner.route, &route) && owner.peer == peer {
                Self::Owned(owner)
            } else {
                Self::Busy(route.clone())
            };
        }
        let owner = Arc::new(Owner {
            route: route.clone(),
            peer,
        });
        *active = Arc::downgrade(&owner);
        Self::Owned(owner)
    }
}

struct Message {
    admission: Admission,
    text: String,
    receive: Receive,
    send: Deliver,
    reaction: Option<Reaction>,
}

impl Message {
    fn receipt(&mut self, route: &Arc<Route>) -> Job {
        let route = route.clone();
        let send = self.send.clone();
        let reaction = self.reaction.take();
        Box::new(move || {
            if !route.active() {
                return;
            }
            // A failed reaction never invalidates a submitted turn. Only fall
            // back on explicit rejection, not after an ambiguous network send.
            if let Some(react) = reaction {
                match react(&route.guard) {
                    Err(Error::Rejected | Error::Bot) if route.active() => {}
                    _ => return,
                }
            }
            let _ = send(&"👌".to_owned().into(), &route.guard);
        })
    }
}

pub(super) struct Dispatch {
    routing: Routing,
    tx: SyncSender<Message>,
}
impl Dispatch {
    pub fn push(
        &self,
        peer: Option<super::enterprise::Peer>,
        created: u64,
        text: &str,
        reaction: Option<Reaction>,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>> + Send + 'static,
        send: impl Fn(&Reply, &Guard) -> Result<()> + Send + Sync + 'static,
    ) -> Result<()> {
        self.tx
            .send(Message {
                admission: Admission::at(self.routing.resolve(created), peer),
                send: Arc::new(send),
                reaction,
                text: text.to_owned(),
                receive: Box::new(receive),
            })
            .map_err(|_| Error::Stopped)
    }
}

#[derive(Default)]
pub(super) struct Inbox {
    outbox: Option<SyncSender<Job>>,
    receipt: Option<Job>,
    file_turn: Option<Arc<FileTurn>>,
    rx: Option<Receiver<Message>>,
    next: Option<Message>,
    files: Vec<tempfile::NamedTempFile>,
    accepted: usize,
}
#[cfg(test)]
impl Routing {
    pub(super) fn test_inbox(&self) -> (Dispatch, Inbox) {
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
impl Inbox {
    #[cfg(test)]
    pub(super) fn capture_receipts(
        &mut self,
        first: impl FnOnce() + Send + 'static,
    ) -> Receiver<Job> {
        let (jobs, events) = mpsc::sync_channel(8);
        self.outbox = Some(jobs);
        self.receipt = Some(Box::new(first));
        events
    }

    // Leave a late arrival for the normal start path if the turn has just ended.
    pub fn wait(&mut self, guard: &Guard, timeout: Duration) -> Result<bool> {
        guard.check()?;
        if self.next.is_some() {
            return Ok(true);
        }
        let end = Instant::now() + timeout;
        loop {
            let remaining = end.saturating_duration_since(Instant::now());
            let delay = remaining.min(Duration::from_millis(100));
            let Some(rx) = &self.rx else {
                guard.sleep(delay)?;
                if Instant::now() >= end {
                    return Ok(false);
                }
                continue;
            };
            match rx.recv_timeout(delay) {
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

    // Serial per-channel output keeps receipts ahead of the answer. The
    // network never blocks a terminal callback or a subsequent steer.
    pub fn submitted(&mut self) {
        if let Some(job) = self.receipt.take() {
            self.acknowledge(job);
        }
        if let Some(turn) = &self.file_turn {
            *turn.route.files.lock().unwrap() = Arc::downgrade(turn);
        }
    }
    fn acknowledge(&self, job: Job) {
        if let Some(outbox) = &self.outbox {
            let _ = outbox.try_send(job);
        }
    }
    fn deliver(&self, send: Deliver, route: Arc<Route>, reply: Reply) -> Result<()> {
        let Some(outbox) = &self.outbox else {
            return if route.active() {
                send(&reply, &route.guard)
            } else {
                Ok(())
            };
        };
        let (done, result) = mpsc::sync_channel(1);
        outbox
            .send(Box::new(move || {
                let _ = done.send(if route.active() {
                    send(&reply, &route.guard)
                } else {
                    Ok(())
                });
            }))
            .map_err(|_| Error::Stopped)?;
        result.recv().unwrap_or(Err(Error::Stopped))
    }
    pub fn steer(
        &mut self,
        guard: &Guard,
        apply: impl FnOnce(&str, Option<&std::path::Path>) -> Result<()>,
    ) -> Result<()> {
        guard.check()?;
        let Some(mut msg) = self.next.take() else {
            return Ok(());
        };
        let route = match &msg.admission {
            Admission::Owned(owner) => owner.route.clone(),
            Admission::Busy(route) => {
                let _ = self.deliver(msg.send, route.clone(), answer(Err(Error::Occupied))?);
                return guard.check();
            }
            Admission::Paused => {
                let _ = (msg.send)(&answer(Err(Error::Busy))?, guard);
                return guard.check();
            }
        };
        if !Arc::ptr_eq(&route.guard.0, &guard.0) {
            self.next = Some(msg);
            return Err(Error::Stopped);
        }
        let receipt = msg.receipt(&route);
        let result = (|| {
            if !route.active() || self.accepted >= 128 {
                return Err(Error::Busy);
            }
            let attachment = (msg.receive)(&route.guard)?;
            let input = route.target.prepare(&msg.text, attachment, guard)?;
            guard.check()?;
            if !route.active() {
                return Err(Error::Busy);
            }
            apply(&input.text, input.image())?;
            self.acknowledge(receipt);
            self.accepted += 1;
            if let Some(file) = input.file {
                self.files.push(file);
            }
            Ok(())
        })();
        if let Err(e) = result {
            guard.check()?;
            if route.active() {
                let _ = self.deliver(msg.send, route, answer(Err(e))?);
            }
        }
        Ok(())
    }
}

impl Worker {
    pub(super) fn listen(&self, read: impl FnOnce(&Dispatch) -> Result<()> + Send) -> Result<()> {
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
            let (outbox, jobs) = mpsc::sync_channel::<Job>(16);
            let writer = std::thread::Builder::new()
                .name("im-send".into())
                .spawn_scoped(scope, move || {
                    for job in jobs {
                        job();
                    }
                })
                .map_err(|_| {
                    self.guard.cancel();
                    Error::Network
                })?;
            let mut inbox = Inbox {
                outbox: Some(outbox),
                rx: Some(rx),
                ..Default::default()
            };
            let result = (|| {
                while let Some(msg) = inbox.next.take().or_else(|| inbox.rx.as_ref()?.recv().ok()) {
                    match self.exchange_with(msg, &mut inbox) {
                        // A failed outbound request must not kill the independent
                        // receive loop (which may already have reconnected).
                        Err(Error::Network | Error::Timeout | Error::Bot | Error::Rejected) => {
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
            result
                .and(writer.join().map_err(|_| Error::Network))
                .and(reader.join().unwrap_or(Err(Error::Network)))
        })
    }

    #[cfg(test)]
    pub(super) fn exchange_burst(&self, text: &str) -> Result<String> {
        let (dispatch, mut inbox) = self.routing.test_inbox();
        dispatch.push(
            None,
            now_ms() + 1,
            "add-detail",
            None,
            |_| Ok(None),
            |_, _| panic!("steer rejected"),
        )?;
        let (tx, rx) = mpsc::sync_channel(1);
        self.exchange_with(
            Message {
                admission: Admission::at(self.routing.current(), None),
                text: text.into(),
                receive: Box::new(|_| Ok(None)),
                reaction: None,
                send: Arc::new(move |reply, _| {
                    tx.send(reply.text.clone()).map_err(|_| Error::Stopped)
                }),
            },
            &mut inbox,
        )?;
        rx.try_recv().map_err(|_| Error::Unconfirmed)
    }

    #[cfg(test)]
    pub(super) fn exchange(
        &self,
        created: u64,
        text: &str,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>> + Send + 'static,
        send: impl Fn(&Reply, &Guard) -> Result<()> + Send + Sync + 'static,
    ) -> Result<()> {
        self.exchange_with(
            Message {
                admission: Admission::at(self.routing.resolve(created), None),
                text: text.into(),
                receive: Box::new(receive),
                reaction: None,
                send: Arc::new(send),
            },
            &mut Inbox::default(),
        )
    }
    // An undeliverable "not forwarded" notice must not end the account's
    // receive loop. Never retry a send or reassign this message to a later route.
    fn paused_notice(&self, text: &str, send: &Deliver) -> Result<()> {
        match send(&text.to_owned().into(), &self.guard) {
            Err(e @ (Error::Expired | Error::Login | Error::Stopped)) => Err(e),
            _ => self.guard.check(),
        }
    }

    fn exchange_with(&self, mut msg: Message, inbox: &mut Inbox) -> Result<()> {
        self.guard.check()?;
        let route = match &msg.admission {
            Admission::Paused => {
                return self.paused_notice(
                    "这条消息未转发。请在 AI Terminal 选择目标会话后重新发送。",
                    &msg.send,
                );
            }
            Admission::Busy(route) => {
                return inbox.deliver(msg.send, route.clone(), answer(Err(Error::Occupied))?);
            }
            Admission::Owned(owner) => owner.route.clone(),
        };
        if !route.active() {
            return Ok(());
        }
        let guard = &route.guard;
        self.update(Stage::Working)?;
        inbox.receipt = Some(msg.receipt(&route));
        // A queued or rejected input never opens the file endpoint. Only
        // submitted() publishes it, and only this exchange owns its lifetime.
        inbox.file_turn = inbox
            .outbox
            .as_ref()
            .map(|outbox| FileTurn::new(route.clone(), msg.send.clone(), outbox.clone()));
        let result = (msg.receive)(guard).and_then(|attachment| {
            if !route.active() {
                return Err(Error::Target);
            }
            route.target.ask(self, guard, &msg.text, attachment, inbox)
        });
        *route.files.lock().unwrap() = Weak::new();
        inbox.file_turn = None;
        inbox.receipt = None;
        drop(msg.admission);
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
                    &msg.send,
                );
            }
            result => inbox.deliver(msg.send, route.clone(), answer(result)?),
        };
        self.update(Stage::Online)?;
        if guard.check().is_err() {
            Ok(())
        } else {
            delivered
        }
    }
}

// Only final text crosses the adapter boundary. Attachments require the CLI.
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
        inbox: &mut Inbox,
    ) -> Result<media::Reply> {
        let input = self.prepare(text, attachment, guard)?;
        guard.check()?;
        let text = match self {
            Self::Codex(target) => codex::ask(target, &input.text, input.image(), guard, inbox)?,
            Self::Composer(_) => live::ask(worker, guard, &input.text, inbox)?,
        };
        Ok(text.into())
    }

    fn prepare(
        &self,
        text: &str,
        attachment: Option<media::Attachment>,
        guard: &Guard,
    ) -> Result<Prepared> {
        let file = attachment.as_ref().map(|a| a.stage(guard)).transpose()?;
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

#[cfg(test)]
mod shared_tests {
    use super::*;
    const LIMIT: Duration = Duration::from_secs(5);

    #[test]
    fn only_an_accepted_turn_can_send_and_observe_its_own_file() {
        use ai_terminal::control::ImCommand;
        let ctx = egui::Context::default();
        let mut session = super::super::tests::running_session(&ctx, "caller");
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("文 档.txt"), b"raw").unwrap();
        std::fs::write(root.path().join("empty.txt"), []).unwrap();
        let mut gateway = Gateway::default();
        let i = Gateway::index(Channel::Feishu);
        for chat in &mut gateway.channels {
            chat.stage = Stage::Online;
            chat.routing
                .bind(&session, Target::Composer(root.path().into()));
        }
        let route = gateway.channels[i].routing.current().unwrap();
        let (outbox, jobs) = mpsc::sync_channel::<Job>(8);
        std::fs::write(root.path().join("rejected.txt"), b"reject").unwrap();
        // Exercise the real send command across both former per-turn limits.
        let size = 9 * 1024 * 1024 + 1;
        std::fs::File::create(root.path().join("large.png"))
            .unwrap()
            .set_len(size)
            .unwrap();
        let (tx, received) = mpsc::channel();
        let send: Deliver = Arc::new(move |reply, guard| {
            assert!(reply.text.is_empty());
            assert_eq!(reply.attachments.len(), 1);
            let file = &reply.attachments[0];
            if file.name == "large.png" {
                assert_eq!(file.kind, media::Kind::Image);
                let mut n = 0;
                file.data.chunks(guard, 256 * 1024, |part, _| {
                    assert!(part.len() <= 256 * 1024);
                    n += part.len() as u64;
                    Ok(())
                })?;
                assert_eq!(n, size);
                return Ok(());
            }
            if file.name == "rejected.txt" {
                return Err(Error::Rejected);
            }
            tx.send((file.name.clone(), file.data.bytes())).unwrap();
            Ok(())
        });
        let mut inbox = Inbox {
            file_turn: Some(FileTurn::new(route, send, outbox)),
            ..Default::default()
        };
        let call = |g: &mut Gateway, cmd| g.control(&cmd, std::slice::from_ref(&session), &ctx);
        let current = || ImCommand::Session {
            id: "current".into(),
        };
        let send = |path: &str, turn| ImCommand::SendFile {
            path: path.into(),
            turn,
            as_file: false,
        };
        let before = call(&mut gateway, current()).unwrap();
        assert_eq!(before["bound"], true);
        assert_eq!(before["can_send_file"], false);
        assert_eq!(
            call(
                &mut gateway,
                send("文 档.txt", uuid::Uuid::new_v4().to_string())
            )
            .unwrap_err()
            .code,
            "no_active_turn"
        );
        inbox.submitted();
        let after = call(&mut gateway, current()).unwrap();
        assert_eq!(after["can_send_file"], true);
        let turn = after["turn_id"].as_str().unwrap().to_owned();
        assert_eq!(
            call(
                &mut gateway,
                send("文 档.txt", uuid::Uuid::new_v4().to_string())
            )
            .unwrap_err()
            .code,
            "stale_turn"
        );
        assert_eq!(after["attachments"]["limits"], "channel");
        assert_eq!(after["attachments"]["streaming"], true);
        for field in [
            "max_items",
            "max_total_bytes",
            "max_image_bytes",
            "max_attachment_bytes",
        ] {
            assert!(after["attachments"].get(field).is_none());
        }
        for _ in 0..6 {
            let queued = call(&mut gateway, send("large.png", turn.clone())).unwrap();
            jobs.recv_timeout(LIMIT).unwrap()();
            let status = call(
                &mut gateway,
                ImCommand::Delivery {
                    id: queued["delivery_id"].as_str().unwrap().into(),
                },
            )
            .unwrap();
            assert_eq!(status["sent"], true);
            assert_eq!(status["bytes"], size);
        }
        for (path, expected) in [
            ("文 档.txt", None),
            ("empty.txt", Some("empty_file")),
            ("rejected.txt", Some("delivery_failed")),
            ("missing.txt", Some("invalid_attachment")),
            ("文 档.txt", Some("stale_turn")),
        ] {
            let result = call(&mut gateway, send(path, turn.clone())).unwrap();
            assert_eq!(result["sent"], false);
            let id = result["delivery_id"].as_str().unwrap();
            let lookup = || ImCommand::Delivery { id: id.into() };
            if expected == Some("stale_turn") {
                gateway.channels[i].pause();
            }
            jobs.recv_timeout(LIMIT).unwrap()();
            for _ in 0..2 {
                let result = call(&mut gateway, lookup());
                if let Some(code) = expected {
                    assert_eq!(result.unwrap_err().code, code);
                } else {
                    let value = result.unwrap();
                    assert_eq!(value["sent"], true);
                    assert_eq!(value["bytes"], 3);
                }
            }
        }
        assert_eq!(
            received.try_recv().unwrap(),
            ("文 档.txt".into(), b"raw".to_vec())
        );
        assert!(received.try_recv().is_err());
        assert_eq!(
            call(&mut gateway, current()).unwrap()["can_send_file"],
            false
        );
        session.shutdown();
    }

    fn channel(session: &Session) -> (Worker, Receiver<Stage>) {
        let (updates, events) = mpsc::sync_channel(8);
        let worker = Worker {
            routing: Routing::default(),
            guard: Guard::default(),
            input: mpsc::sync_channel(1).1,
            updates,
            ctx: egui::Context::default(),
        };
        worker
            .routing
            .bind(session, Target::Composer(session.spec.directory.clone()));
        (worker, events)
    }

    fn start(events: &Receiver<Stage>) -> live::Turn {
        assert!(matches!(events.recv_timeout(LIMIT), Ok(Stage::Working)));
        let Stage::Message(_, req) = events.recv_timeout(LIMIT).unwrap() else {
            panic!()
        };
        live::Turn::new(req, Agent::Claude)
    }

    #[test]
    fn only_the_origin_receives_results_and_other_channels_must_retry_when_idle() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("note.txt"), b"sample").unwrap();
        let mut session = super::super::tests::session("shared");
        session.spec.agent = Agent::Claude;
        session.spec.directory = tmp.path().into();
        let (wechat, first) = channel(&session);
        let (feishu, second) = channel(&session);
        let (tx, replies) = mpsc::channel();
        let send = |name: &'static str| {
            let tx = tx.clone();
            move |reply: &Reply, _: &Guard| {
                let files = reply
                    .attachments
                    .iter()
                    .map(|a| a.data.bytes())
                    .collect::<Vec<_>>();
                tx.send((name, reply.text.clone(), files)).unwrap();
                Ok(())
            }
        };
        let now = now_ms() + 1;
        let wechat = std::thread::spawn({
            let deliver = send("wechat");
            move || {
                wechat
                    .exchange(now, "generate", |_| Ok(None), deliver)
                    .unwrap();
                wechat
            }
        });
        let owner = start(&first);
        feishu
            .exchange(
                now,
                "more detail",
                |_| panic!("busy download"),
                send("feishu"),
            )
            .unwrap();
        assert!(second.try_recv().is_err());
        let (name, text, files) = replies.recv_timeout(LIMIT).unwrap();
        assert_eq!(name, "feishu");
        assert!(text.contains("忙"));
        assert!(files.is_empty());
        assert!(first.try_recv().is_err());
        owner.finish(Ok("done\n\n[note.txt](note.txt)".into()));
        let wechat = wechat.join().unwrap();
        assert!(matches!(first.recv_timeout(LIMIT), Ok(Stage::Online)));
        let (name, text, files) = replies.recv_timeout(LIMIT).unwrap();
        assert_eq!(
            (name, text.as_str()),
            ("wechat", "done\n\n[note.txt](note.txt)")
        );
        assert!(files.is_empty());
        assert!(replies.try_recv().is_err());

        let job = std::thread::spawn({
            let send = send("feishu");
            move || {
                feishu
                    .exchange(now, "new task", |_| Ok(None), send)
                    .unwrap()
            }
        });
        let turn = start(&second);
        wechat
            .exchange(now, "competing", |_| panic!("busy"), send("wechat"))
            .unwrap();
        let (name, text, _) = replies.recv_timeout(LIMIT).unwrap();
        assert_eq!(name, "wechat");
        assert!(text.contains("忙"));
        turn.finish(Ok("second answer".into()));
        job.join().unwrap();
        let (name, text, _) = replies.recv_timeout(LIMIT).unwrap();
        assert_eq!((name, text.as_str()), ("feishu", "second answer"));
        assert!(replies.try_recv().is_err());
    }

    #[test]
    fn simultaneous_channels_choose_one_owner_per_session() {
        let shared = super::super::tests::session("shared");
        let (a, _) = channel(&shared);
        let (b, _) = channel(&shared);
        let (other, _) = channel(&super::super::tests::session("other"));
        let barrier = std::sync::Barrier::new(2);
        let enter = |routing: &Routing| {
            barrier.wait();
            Admission::at(routing.current(), None)
        };
        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(|| enter(&a.routing));
            let second = enter(&b.routing);
            (first.join().unwrap(), second)
        });
        assert!(matches!(
            (&first, &second),
            (Admission::Owned(_), Admission::Busy(_)) | (Admission::Busy(_), Admission::Owned(_))
        ));
        assert!(matches!(
            Admission::at(other.routing.current(), None),
            Admission::Owned(_)
        ));
        drop((first, second));
        assert!(matches!(
            Admission::at(b.routing.current(), None),
            Admission::Owned(_)
        ));
    }

    #[test]
    fn busy_at_arrival_cannot_start_after_completion_or_rebind() {
        let session = super::super::tests::session("race");
        let (a, _) = channel(&session);
        let (b, events) = channel(&session);
        let owner = Admission::at(a.routing.current(), None);
        let (tx, mut inbox) = b.routing.test_inbox();
        let (sent, rx) = mpsc::channel();
        tx.push(
            None,
            now_ms() + 1,
            "other",
            Some(Box::new(|_| panic!("busy reaction"))),
            |_| panic!("busy download"),
            move |reply, _| {
                sent.send(reply.text.clone()).unwrap();
                Ok(())
            },
        )
        .unwrap();
        drop(owner);
        let msg = inbox.rx.as_ref().unwrap().recv().unwrap();
        b.exchange_with(msg, &mut inbox).unwrap();
        assert!(rx.try_recv().unwrap().contains("忙"));
        assert!(events.try_recv().is_err());
        let held = Admission::at(a.routing.current(), None);
        assert!(matches!(
            Admission::at(a.routing.current(), None),
            Admission::Owned(_)
        ));
        a.routing.bind(&session, Target::Composer(".".into()));
        assert!(matches!(
            Admission::at(a.routing.current(), None),
            Admission::Busy(_)
        ));
        drop(held);
        assert!(matches!(
            Admission::at(a.routing.current(), None),
            Admission::Owned(_)
        ));
    }

    #[test]
    fn receipt_only_after_submission_and_only_once_with_explicit_rejection_fallback() {
        let session = super::super::tests::session("receipt");
        let (worker, _) = channel(&session);
        let route = worker.routing.current().unwrap();
        let (tx, rx) = mpsc::channel();
        let (jobs, events) = mpsc::sync_channel::<Job>(8);
        let mut inbox = Inbox {
            outbox: Some(jobs),
            ..Default::default()
        };
        let mut msg = Message {
            admission: Admission::at(Some(route.clone()), None),
            text: "private".into(),
            receive: Box::new(|_| Ok(None)),
            send: Arc::new(move |r, _| {
                tx.send(r.text.clone()).unwrap();
                Ok(())
            }),
            reaction: None,
        };
        for (result, fallback) in [
            (Ok(()), false),
            (Err(Error::Rejected), true),
            (Err(Error::Network), false),
        ] {
            msg.reaction = Some(Box::new(move |_| result));
            inbox.receipt = Some(msg.receipt(&route));
            assert!(events.try_recv().is_err());
            inbox.submitted();
            inbox.submitted();
            events.try_recv().unwrap()();
            assert!(events.try_recv().is_err());
            assert_eq!(rx.try_recv().ok().as_deref(), fallback.then_some("👌"));
        }
        inbox.receipt = Some(msg.receipt(&route));
        inbox.submitted();
        worker.routing.clear();
        events.try_recv().unwrap()();
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn attachment_requests_and_steers_do_not_inject_instructions() {
    let dir = tempfile::tempdir().unwrap();
    for target in [
        Target::Codex(codex::Target {
            unnamed_for: None,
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
            assert_eq!(
                target.prepare(text, None, &Guard::default()).unwrap().text,
                text
            );
        }
        let file = media::Attachment {
            kind: media::Kind::File,
            name: "sample.txt".into(),
            data: b"fixture".to_vec().into(),
        };
        let input = target
            .prepare("给我发个文件", Some(file), &Guard::default())
            .unwrap();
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
            None,
            now_ms() + 1,
            follow_up,
            None,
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
            binding,
            guard,
            result,
        })
    }
}
