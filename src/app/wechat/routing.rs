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
    conversation: Option<String>,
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
            directory: s.spec.directory.clone(),
        }
    }
    pub fn running(s: &Session) -> bool {
        !s.display_agent().is_shell()
            && s.backend.is_some()
            && s.status.activity != Activity::Exited
            && !s.agent_process.as_ref().is_some_and(|p| p.exited())
    }
    pub fn matches(&self, s: &Session) -> bool {
        self.id == s.spec.id
            && self.generation == s.generation
            && self.invocation == s.invocation
            && self.agent == s.display_agent()
            && self.directory == s.spec.directory
            && self.conversation == s.status.session_id
            && Self::running(s)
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
    target: Target,
    since: u64,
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
    pub fn bind(&self, binding: Binding, target: Target) {
        let mut slot = self.0.lock().unwrap();
        if let Some(old) = slot.take() {
            old.guard.cancel()
        }
        *slot = Some(Arc::new(Route {
            binding,
            target,
            since: now_ms(),
            guard: Guard::default(),
        }));
    }
    // Never replay buffered messages from a previous session into a new one.
    fn resolve(&self, created: u64) -> Option<Arc<Route>> {
        self.current()
            .filter(|r| created > r.since && r.guard.check().is_ok())
    }
}

impl Worker {
    pub(super) fn exchange(
        &self,
        created: u64,
        text: &str,
        receive: impl FnOnce(&Guard) -> Result<Option<media::Attachment>>,
        send: impl FnOnce(media::Reply, &Guard) -> Result<()>,
    ) -> Result<()> {
        self.guard.check()?;
        let Some(route) = self.routing.resolve(created) else {
            return send(
                "这条消息未转发。请在 AI Terminal 确认目标会话后重新发送。"
                    .to_string()
                    .into(),
                &self.guard,
            );
        };
        self.update(Stage::Working)?;
        let guard = &route.guard;
        let result =
            receive(guard).and_then(|attachment| route.target.ask(self, guard, text, attachment));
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
                return send(
                    "原会话不可用，转发已暂停。请在 AI Terminal 选择其他会话。"
                        .to_string()
                        .into(),
                    &self.guard,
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
    fn ask(
        &self,
        worker: &Worker,
        guard: &Guard,
        text: &str,
        attachment: Option<media::Attachment>,
    ) -> Result<media::Reply> {
        guard.check()?;
        let file = attachment
            .as_ref()
            .map(media::Attachment::stage)
            .transpose()?;
        let path = file.as_ref().map(|f| f.path());
        let image = attachment
            .as_ref()
            .is_some_and(|a| a.kind == media::Kind::Image);
        let native = image && matches!(self, Self::Codex(_));
        let prompt;
        let question = if let Some(path) = path.filter(|_| !native) {
            let label = if image { "图片" } else { "附件" };
            let caption = if text.trim().is_empty() {
                "请查看这个附件。"
            } else {
                text
            };
            let name = path.to_str().ok_or(Error::Media)?;
            prompt = format!("{caption} {label}文件：\"{name}\"");
            &prompt
        } else {
            text
        };
        guard.check()?;
        match self {
            Self::Codex(target) => codex::ask(target, question, path.filter(|_| native), guard),
            Self::Composer(directory) => {
                let answer = live::ask(worker, guard, question)?;
                media::Reply::collect(answer, directory, Vec::new(), None, guard)
            }
        }
    }
}

pub(super) struct Pending {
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
        let checking = guard.clone();
        let (tx, result) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("im-validate".into())
            .spawn(move || {
                let outcome = target.validate(&checking).map(|()| target);
                let _ = tx.send(outcome);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            })
            .map_err(|_| Error::Target)?;
        Ok(Self {
            binding,
            guard,
            result,
        })
    }
}
