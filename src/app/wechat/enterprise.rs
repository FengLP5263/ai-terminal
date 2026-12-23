//! Desktop-only bot credentials, pairing and remote-only turn delivery.
use super::{
    Channel, Error, Guard, Result, Stage, Worker, chrome, cng, https,
    media::{Attachment, Kind},
    routing::{self, now_ms},
    tr,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

#[path = "dingtalk.rs"]
mod ding;
#[path = "bot_socket.rs"]
mod socket;
#[path = "wecom.rs"]
mod wecom;

#[derive(Default)]
pub(super) struct Credentials {
    id: String,
    secret: String,
}
impl Credentials {
    #[cfg(test)]
    pub(super) fn sample() -> Self {
        Self {
            id: "private-code".into(),
            secret: "private-code".into(),
        }
    }

    // Keep the visible identifier in place. Only the worker owns the secret.
    pub(super) fn take_for_connection(&mut self) -> Self {
        Self {
            id: self.id.clone(),
            secret: std::mem::take(&mut self.secret),
        }
    }

    pub fn form(
        &mut self,
        channel: Channel,
        ui: &mut egui::Ui,
        width: f32,
        busy: bool,
        error: Option<Error>,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let (id, secret, help) = match channel {
            Channel::DingTalk => (
                "Client ID (AppKey)",
                "Client Secret (AppSecret)",
                tr(
                    &ctx,
                    "使用已开启 Stream 模式的企业内部机器人。",
                    "Use an internal DingTalk bot in Stream mode.",
                ),
            ),
            Channel::WeCom => (
                "Bot ID",
                "Secret",
                tr(
                    &ctx,
                    "请在智能机器人 API 模式下选择长连接。",
                    "Use API mode with a long connection.",
                ),
            ),
            _ => return true,
        };
        ui.add_space(12.);
        ui.push_id(channel, |ui| {
            for (value, hint, password) in
                [(&mut self.id, id, false), (&mut self.secret, secret, true)]
            {
                ui.add_sized(
                    [width, chrome::CONTROL],
                    egui::TextEdit::singleline(value)
                        .margin(egui::Margin::symmetric(9, 4))
                        .vertical_align(egui::Align::Center)
                        .id_salt(hint)
                        .interactive(!busy)
                        .hint_text(if busy && password {
                            "••••••••"
                        } else {
                            hint
                        })
                        .password(password)
                        .char_limit(512),
                )
                .on_hover_text(help);
            }
        });
        if let Some(error) = error {
            ui.colored_label(chrome::FAILED, error.label(&ctx));
        }
        [&self.id, &self.secret]
            .into_iter()
            .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_graphic()))
    }
}

// A private message is tied to both the sender and their conversation.
// Never accept a destination (e.g. a webhook) supplied by the sender.
#[derive(PartialEq)]
struct Peer {
    user: String,
    chat: String,
}
struct Message {
    peer: Peer,
    id: String,
    created: u64,
    text: String,
    resource: Option<Resource>,
}
struct Resource {
    kind: Kind,
    location: String,
    key: Option<String>,
    name: String,
}
fn field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 8192)
}
fn identifier(v: &Value, k: &str) -> Option<String> {
    let id = field(v, k)?;
    (id.len() <= 512 && id.bytes().all(|b| b.is_ascii_graphic())).then(|| id.to_owned())
}
fn timestamp(value: &Value, received: u64) -> Option<u64> {
    let t = value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())?;
    let t = if t < 10_000_000_000 { t * 1000 } else { t };
    (t <= received.saturating_add(60000) && received.saturating_sub(t) <= 300000)
        .then_some(t.min(received))
}
fn parse(channel: Channel, v: &Value, received: u64) -> Option<Message> {
    let (peer, id, created, kind, part) = match channel {
        Channel::DingTalk if v["conversationType"] == "1" => {
            if let (Some(sender), Some(bot)) = (field(v, "senderCorpId"), field(v, "chatbotCorpId"))
                && sender != bot
            {
                return None;
            }
            let user = identifier(v, "senderStaffId")?;
            let chat = identifier(v, "conversationId")?;
            let k = field(v, "msgtype")?;
            (
                Peer { user, chat },
                identifier(v, "msgId")?,
                timestamp(&v["createAt"], received)?,
                k,
                if k == "text" {
                    &v["text"]
                } else {
                    &v["content"]
                },
            )
        }
        Channel::WeCom if v["chattype"] == "single" => {
            let user = identifier(&v["from"], "userid")?;
            let chat = identifier(v, "aibotid")?;
            let k = field(v, "msgtype")?;
            let created = if v.get("create_time").is_some() {
                timestamp(&v["create_time"], received)?
            } else {
                received
            };
            (
                Peer { user, chat },
                identifier(v, "msgid")?,
                created,
                k,
                &v[k],
            )
        }
        _ => return None,
    };
    let mut text = String::new();
    let resource = match kind {
        "text" | "voice" => {
            text = field(part, "content")?.trim().to_owned();
            if text.is_empty() {
                return None;
            }
            None
        }
        "picture" | "image" | "file" | "video" | "audio" => {
            let (kind, default) = match kind {
                "image" | "picture" => (Kind::Image, "image.png"),
                "audio" => (Kind::Voice, "audio.amr"),
                "video" => (Kind::Video, "video.mp4"),
                _ => (Kind::File, "attachment.bin"),
            };
            let name = field(part, "fileName").unwrap_or(default).to_owned();
            let location = field(
                part,
                if channel == Channel::DingTalk {
                    "downloadCode"
                } else {
                    "url"
                },
            )?
            .to_owned();
            let key = field(part, "aeskey").map(str::to_owned);
            Some(Resource {
                kind,
                location,
                key,
                name,
            })
        }
        _ => return None,
    };
    Some(Message {
        peer,
        id,
        created,
        text,
        resource,
    })
}

struct Inbox {
    peer: Peer,
    since: u64,
    seen: VecDeque<String>,
}
impl Inbox {
    fn accept(&mut self, msg: &Message, now: u64) -> bool {
        if msg.peer != self.peer
            || msg.created <= self.since
            || now.saturating_sub(msg.created) > 300000
            || self.seen.contains(&msg.id)
        {
            return false;
        }
        if self.seen.len() >= 512 {
            self.seen.pop_front();
        }
        self.seen.push_back(msg.id.clone());
        true
    }
}

fn endpoint(raw: &str, scheme: &str, domains: &[&str]) -> Result<url::Url> {
    let u = url::Url::parse(raw).map_err(|_| Error::Network)?;
    let host = u.domain().ok_or(Error::Network)?;
    if u.scheme() != scheme
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || !domains
            .iter()
            .any(|d| host == *d || host.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
    {
        return Err(Error::Network);
    }
    Ok(u)
}

fn download(guard: &Guard, url: &str, domains: &[&str], limit: usize) -> Result<Vec<u8>> {
    let u = endpoint(url, "https", domains)?;
    let (data, _) = https::exchange(
        guard,
        u.domain().ok_or(Error::Media)?,
        &u[url::Position::BeforePath..],
        "",
        None,
        limit,
        false,
    )?;
    if data.is_empty() {
        return Err(Error::Attachment);
    }
    Ok(data)
}

pub(super) fn run(worker: &Worker, channel: Channel, credentials: Credentials) -> Result<()> {
    let guard = &worker.guard;
    let credentials = std::sync::Arc::new(credentials);
    serve(worker, channel, &credentials, || {
        // Stream tickets are single-use. A new socket must authenticate again.
        socket::Stream::open(channel, &credentials, guard)
    })
}

fn serve(
    worker: &Worker,
    channel: Channel,
    credentials: &Credentials,
    mut open: impl FnMut() -> Result<socket::Stream> + Send,
) -> Result<()> {
    let guard = &worker.guard;
    let mut transport = std::sync::Arc::new(open()?);
    let code = format!("AT-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let since = now_ms();
    worker.update(Stage::Pair(code.clone()))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let pair = loop {
        let msg = transport.next(guard, Some(deadline))?;
        if msg.created >= since && msg.resource.is_none() && msg.text == code {
            break msg;
        }
    };
    let id = &pair.peer.user;
    worker.confirm(id[id.len().saturating_sub(6)..].to_owned())?;
    let mut inbox = Inbox {
        peer: pair.peer,
        since: now_ms(),
        seen: VecDeque::new(),
    };
    worker.update(Stage::Online)?;
    let notify = worker.notifier();
    worker.listen(move |dispatch| {
        loop {
            let msg = match transport.next(guard, None) {
                Err(Error::Network) => {
                    drop(transport);
                    transport = std::sync::Arc::new(super::reconnect(
                        guard,
                        &notify,
                        &mut open,
                        |delay| guard.sleep(delay),
                    )?);
                    continue;
                }
                result => result?,
            };
            if msg.id == pair.id || msg.text == code || !inbox.accept(&msg, now_ms()) {
                continue;
            }
            let user = msg.peer.user;
            let reply_socket = transport.clone();
            dispatch.push(
                msg.created,
                &msg.text,
                move |guard| {
                    let Some(r) = &msg.resource else {
                        return Ok(None);
                    };
                    let data = match channel {
                        Channel::DingTalk => ding::receive(guard, credentials, r),
                        _ => wecom::receive(guard, r),
                    }
                    .map_err(|_| {
                        if r.kind == Kind::Image {
                            Error::Media
                        } else {
                            Error::Attachment
                        }
                    })?;
                    Ok(Some(Attachment {
                        kind: r.kind,
                        name: r.name.clone(),
                        data,
                    }))
                },
                move |reply, guard| {
                    // A remote turn may produce several text chunks and files.
                    // Acquire the DingTalk token once, after the Agent returns.
                    let token = if channel == Channel::DingTalk {
                        Some(ding::token(guard, credentials)?)
                    } else {
                        None
                    };
                    let deliver = |text: &str, a: Option<&Attachment>| {
                        guard.check()?;
                        match &token {
                            Some(t) => ding::send(guard, credentials, t, &user, text, a),
                            None => wecom::send(guard, &reply_socket, &user, text, a),
                        }
                    };
                    for part in routing::chunks(&reply.text) {
                        deliver(&part, None)?
                    }
                    for a in reply.attachments {
                        if deliver("", Some(&a)).is_err() {
                            deliver("附件发送失败，请在电脑上查看。", None)?;
                        }
                    }
                    Ok(())
                },
            )?;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_channels_reject_groups_wrong_peers_duplicates_and_stale_turns() {
        let now = 1_800_000_000_001;
        for (channel, mut body, key) in [
            (
                Channel::DingTalk,
                json!({"conversationType":"1","conversationId":"cid","senderStaffId":"staff","msgId":"id","createAt":now,"msgtype":"file","content":{"downloadCode":"code","fileName":"report.pdf"}}),
                "conversationType",
            ),
            (
                Channel::WeCom,
                json!({"chattype":"single","aibotid":"bot","from":{"userid":"staff"},"msgid":"id","create_time":now/1000,"msgtype":"file","file":{"url":"https://work.weixin.qq.com/file","aeskey":"fake"}}),
                "chattype",
            ),
        ] {
            let mut m = parse(channel, &body, now).unwrap();
            assert!(m.resource.as_ref().is_some_and(|r| r.kind == Kind::File));
            let mut inbox = Inbox {
                peer: Peer {
                    user: "staff".into(),
                    chat: m.peer.chat.clone(),
                },
                since: now - 3,
                seen: VecDeque::new(),
            };
            m.peer.user = "other".into();
            assert!(!inbox.accept(&m, now));
            m.peer.user = "staff".into();
            assert!(!inbox.accept(&m, now + 300001));
            assert!(inbox.accept(&m, now));
            assert!(!inbox.accept(&m, now));
            body[key] = json!("group");
            assert!(parse(channel, &body, now).is_none());
        }
    }
    #[test]
    fn media_stays_on_vendor_domains_without_redirects_or_embedded_credentials() {
        for url in [
            "https://fakeweixin.qq.com/file",
            "https://wx.weixin.qq.com.other.test/",
            "http://weixin.qq.com/a",
            "https://name@weixin.qq.com/",
            "https://weixin.qq.com:1234/file",
        ] {
            assert!(endpoint(url, "https", &["weixin.qq.com"]).is_err());
        }
        assert!(
            endpoint(
                "https://wwcdn.weixin.qq.com/a?b=1",
                "https",
                &["weixin.qq.com"]
            )
            .is_ok()
        );
    }
}
