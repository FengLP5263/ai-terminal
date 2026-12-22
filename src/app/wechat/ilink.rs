//! Personal WeChat, self-bind only. See Tencent/openclaw-weixin docs/protocol.md.
use super::{Error, Guard, Result, Stage, Target, Worker, https, media::Reply};
#[path = "wxmedia.rs"]
mod wxmedia;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const HOST: &str = "ilinkai.weixin.qq.com";
const AGENT: &str = concat!("AI-Terminal/", env!("CARGO_PKG_VERSION"));
const CHANNEL: &str = concat!("3.0.0/ai-terminal-", env!("CARGO_PKG_VERSION"));

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .ok_or(Error::Login)
}
fn trusted_host(value: &str) -> Result<String> {
    let host = value
        .strip_prefix("https://")
        .unwrap_or(value)
        .trim_end_matches('/');
    if host.len() <= 253
        && (host == HOST || host.ends_with(".ilinkai.weixin.qq.com"))
        && host.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        Ok(host.to_owned())
    } else {
        Err(Error::Login)
    }
}
fn checked(v: Value) -> Result<Value> {
    if !v.is_object() {
        return Err(Error::Rejected);
    }
    for name in ["ret", "errcode"] {
        if let Some(code) = v.get(name) {
            match code.as_i64() {
                Some(0) => {}
                Some(-14) => return Err(Error::Expired),
                _ => return Err(Error::Rejected),
            }
        }
    }
    Ok(v)
}

fn qr(guard: &Guard) -> Result<(String, String)> {
    let v = checked(https::request(
        guard,
        HOST,
        "/ilink/bot/get_bot_qrcode?bot_type=3",
        Some(json!({"local_token_list":[]})),
        None,
    )?)?;
    Ok((
        field(&v, "qrcode")?.into(),
        field(&v, "qrcode_img_content")?.into(),
    ))
}

struct Account {
    host: String,
    token: String,
    owner: String,
    bot: String,
}

fn login(worker: &Worker) -> Result<Account> {
    let guard = &worker.guard;
    let (key, content) = qr(guard)?;
    let image = qrcode::QrCode::new(content.as_bytes()).map_err(|_| Error::Login)?;
    worker.update(Stage::Qr(image))?;
    let mut host = HOST.to_owned();
    let mut pin: Option<String> = None;
    let mut scanned = false;
    let deadline = Instant::now() + Duration::from_secs(240);
    while Instant::now() < deadline {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("qrcode", &key);
        if let Some(value) = pin.as_ref() {
            query.append_pair("verify_code", value);
        }
        let path = format!("/ilink/bot/get_qrcode_status?{}", query.finish());
        let reply = match https::request(guard, &host, &path, None, None) {
            Err(Error::Timeout) => continue,
            other => checked(other?)?,
        };
        match field(&reply, "status")? {
            "wait" => {}
            "scaned" => {
                pin = None;
                if !scanned {
                    worker.update(Stage::Scanned)?;
                    scanned = true;
                }
            }
            "scaned_but_redirect" => host = trusted_host(field(&reply, "redirect_host")?)?,
            "confirmed" => {
                return Ok(Account {
                    host: trusted_host(reply["baseurl"].as_str().unwrap_or(HOST))?,
                    token: field(&reply, "bot_token")?.into(),
                    bot: field(&reply, "ilink_bot_id")?.into(),
                    owner: field(&reply, "ilink_user_id")?.into(),
                });
            }
            "expired" | "verify_code_blocked" => return Err(Error::Expired),
            s if s.contains("need_verifycode") => {
                worker.update(Stage::Pin(pin.is_some()))?;
                pin = Some(worker.input(deadline)?);
                scanned = false;
            }
            _ => return Err(Error::Login),
        }
        guard.sleep(Duration::from_millis(500))?;
    }
    Err(Error::Expired)
}

impl Account {
    fn post(&self, guard: &Guard, path: &str, mut body: Value) -> Result<Value> {
        body["base_info"] = json!({"bot_agent":AGENT,"channel_version":CHANNEL});
        checked(https::request(
            guard,
            &self.host,
            path,
            Some(body),
            Some(&self.token),
        )?)
    }
    fn reply_body(&self, context: &str, item: Value) -> Value {
        json!({"msg":{
            "from_user_id":"",
            "to_user_id":self.owner,
            "client_id":uuid::Uuid::new_v4().to_string(),
            "message_type":2,
            "message_state":2,
            "context_token":context,
            "item_list":[item]
        }})
    }
}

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

#[derive(Debug, PartialEq)]
struct Incoming<'a> {
    text: &'a str,
    image: Option<&'a Value>,
    context: &'a str,
}

fn content(msg: &Value) -> Option<Incoming<'_>> {
    let items = msg["item_list"].as_array()?;
    if !(1..=2).contains(&items.len()) {
        return None;
    }
    let mut text = None;
    let mut image = None;
    for item in items {
        match item["type"].as_u64()? {
            1 if text.is_none() => text = Some(item["text_item"]["text"].as_str()?.trim()),
            2 if image.is_none() && item["image_item"]["media"].is_object() => {
                image = Some(&item["image_item"])
            }
            _ => return None,
        }
    }
    let text = text.unwrap_or_default();
    if (text.is_empty() && image.is_none()) || text.len() > 16384 {
        return None;
    }
    Some(Incoming {
        text,
        image,
        context: field(msg, "context_token").ok()?,
    })
}

struct Inbox {
    since: u64,
    seen: VecDeque<(String, u64)>,
}

impl Inbox {
    fn take<'a>(&mut self, account: &Account, msg: &'a Value, now: u64) -> Option<Incoming<'a>> {
        // Incoming content must be a direct, recent message from the QR owner.
        if msg["message_type"] != 1
            || msg["from_user_id"] != account.owner
            || !(msg["group_id"].is_null() || msg["group_id"] == "")
            || !(msg["to_user_id"].is_null()
                || msg["to_user_id"] == ""
                || msg["to_user_id"] == account.bot)
            || !(msg["message_state"].is_null()
                || msg["message_state"] == 2
                || msg["message_state"] == 0)
        {
            return None;
        }
        let time = msg["create_time_ms"].as_u64()?;
        if time < self.since || time > now + 60000 || now.saturating_sub(time) > 300000 {
            return None;
        }
        let id = match &msg["message_id"] {
            Value::String(s) if !s.is_empty() && s.len() <= 128 => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        if self.seen.iter().any(|(key, _)| key == &id) {
            return None;
        }
        let incoming = content(msg)?;
        if self.seen.len() >= 256
            && let Some((_, age)) = self.seen.pop_front()
        {
            self.since = self.since.max(age + 1);
        }
        self.seen.push_back((id, time));
        Some(incoming)
    }

    fn dispatch(
        &mut self,
        account: &Account,
        message: &Value,
        now: u64,
        ask: impl FnOnce(&str, Option<&Value>) -> Result<Reply>,
        mut send: impl FnMut(Value) -> Result<()>,
        upload: impl FnMut(&[u8]) -> Result<Value>,
    ) -> Result<bool> {
        let Some(request) = self.take(account, message, now) else {
            return Ok(false);
        };
        let result = ask(request.text, request.image);
        deliver(
            result,
            |item| send(account.reply_body(request.context, item)),
            upload,
        )?;
        Ok(true)
    }
}

fn deliver(
    result: Result<Reply>,
    mut send: impl FnMut(Value) -> Result<()>,
    mut upload: impl FnMut(&[u8]) -> Result<Value>,
) -> Result<()> {
    let reply = answer(result)?;
    for chunk in chunks(&reply.text) {
        send(json!({"type":1,"text_item":{"text":chunk}}))?;
    }
    for image in reply.images {
        let item = match upload(&image) {
            Ok(item) => item,
            Err(Error::Stopped) => return Err(Error::Stopped),
            Err(_) => json!({"type":1,"text_item":{"text":"图片上传失败，请在电脑上查看。"}}),
        };
        send(item)?;
    }
    Ok(())
}

pub(super) fn answer(result: Result<Reply>) -> Result<Reply> {
    let message: String = match result {
        Ok(reply) => return Ok(reply),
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

pub(super) fn run(worker: &Worker, target: &Target) -> Result<()> {
    let guard = &worker.guard;
    target.validate(guard)?;
    let account = login(worker)?;
    let suffix = account
        .owner
        .split('@')
        .next()
        .unwrap_or("")
        .chars()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    worker.update(Stage::Confirm(suffix))?;
    if worker.input(Instant::now() + Duration::from_secs(120))? != "connect" {
        return Err(Error::Stopped);
    }
    target.validate(guard)?;
    let mut inbox = Inbox {
        since: now_ms(),
        seen: VecDeque::new(),
    };
    let mut cursor = String::new();
    let mut failures = 0;
    worker.update(Stage::Online)?;
    loop {
        let started = Instant::now();
        let batch = match account.post(
            guard,
            "/ilink/bot/getupdates",
            json!({"get_updates_buf":cursor}),
        ) {
            Err(Error::Timeout) => {
                continue;
            }
            Err(Error::Network) if failures < 4 => {
                failures += 1;
                guard.sleep(Duration::from_secs(1 << failures))?;
                continue;
            }
            result => result?,
        };
        failures = 0;
        if let Some(next) = batch["get_updates_buf"].as_str().filter(|s| !s.is_empty()) {
            cursor = next.to_owned();
        }
        if let Some(messages) = batch["msgs"].as_array() {
            for message in messages {
                let sent = inbox.dispatch(
                    &account,
                    message,
                    now_ms(),
                    |text, image| {
                        worker.update(Stage::Working)?;
                        let bytes = image
                            .map(|v| wxmedia::download(guard, v))
                            .transpose()
                            .map_err(|_| Error::Media)?;
                        target.ask(worker, text, bytes.as_deref())
                    },
                    |body| {
                        account.post(guard, "/ilink/bot/sendmessage", body)?;
                        Ok(())
                    },
                    |bytes| wxmedia::upload(guard, &account, bytes),
                )?;
                if sent {
                    worker.update(Stage::Online)?;
                }
            }
        }
        // Avoid spinning even if the server returns an empty batch immediately.
        guard.sleep(Duration::from_secs(1).saturating_sub(started.elapsed()))?;
    }
}

#[cfg(test)]
pub(super) fn exercise_exchange(ask: impl FnOnce(&str) -> Result<String>) {
    exercise_reply("offline-ok 你好", ask);
}

#[cfg(test)]
pub(super) fn exercise_reply(expected: &str, ask: impl FnOnce(&str) -> Result<String>) {
    let mut inbox = Inbox {
        since: 100,
        seen: VecDeque::new(),
    };
    let account = Account {
        owner: "owner".into(),
        bot: "bot".into(),
        token: String::new(),
        host: HOST.into(),
    };
    let inbound = json!({
        "from_user_id":"owner","to_user_id":"bot","message_id":"42","message_type":1,
        "context_token":"reply-to-42","create_time_ms":101,"message_state":2,
        "item_list":[{"type":1,"text_item":{"text":"offline-ping"}}]
    });
    let mut sent = Vec::new();
    assert!(
        inbox
            .dispatch(
                &account,
                &inbound,
                102,
                |text, image| {
                    assert!(image.is_none());
                    ask(text).map(Reply::from)
                },
                |body| {
                    sent.push(body);
                    Ok(())
                },
                |_| unreachable!()
            )
            .unwrap()
    );
    let mut actual = String::new();
    for body in sent {
        let msg = &body["msg"];
        assert_eq!(msg["to_user_id"], "owner");
        assert_eq!(msg["context_token"], "reply-to-42");
        actual.push_str(msg["item_list"][0]["text_item"]["text"].as_str().unwrap());
    }
    assert_eq!(actual, expected);
    assert!(
        !inbox
            .dispatch(
                &account,
                &inbound,
                103,
                |_, _| unreachable!(),
                |_| unreachable!(),
                |_| unreachable!()
            )
            .unwrap()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inbound_only_from_paired_direct_conversation() {
        let mut inbox = Inbox {
            since: 100,
            seen: VecDeque::new(),
        };
        let account = Account {
            owner: "self".into(),
            bot: "bot".into(),
            token: String::new(),
            host: HOST.into(),
        };
        let v = json!({"message_type":1,"from_user_id":"self","to_user_id":"bot","create_time_ms":101,
            "message_id":77,"context_token":"reply-here","item_list":[{"type":1,"text_item":{"text":"你好"}}]});
        for (key, value) in [
            ("from_user_id", json!("other")),
            ("to_user_id", json!("other")),
            ("message_type", json!(2)),
            ("group_id", json!("group")),
            ("create_time_ms", json!(99)),
            ("create_time_ms", json!(60103)),
            ("message_state", json!(1)),
            ("group_id", json!(32)),
            ("to_user_id", json!({})),
            ("context_token", json!("")),
            ("item_list", json!([{"type":2}])),
        ] {
            let mut invalid = v.clone();
            invalid[key] = value;
            assert!(inbox.take(&account, &invalid, 102).is_none());
        }
        assert!(inbox.take(&account, &v, 300102).is_none());
        assert_eq!(
            inbox.take(&account, &v, 102),
            Some(Incoming {
                text: "你好",
                context: "reply-here",
                image: None
            })
        );
        assert!(inbox.take(&account, &v, 103).is_none());
    }
    #[test]
    fn dispatch_uses_owner_and_original_context_exactly_once() {
        exercise_exchange(|text| {
            assert_eq!(text, "offline-ping");
            Ok("offline-ok 你好".into())
        });
    }

    #[test]
    fn handles_omitted_return_code_but_rejects_errors() {
        assert!(checked(json!({})).is_ok());
        assert!(checked(json!({"ret":0})).is_ok());
        assert!(checked(json!({"ret":0,"errcode":-2})).is_err());
        assert!(checked(json!(null)).is_err());
    }

    #[test]
    fn hosts_are_pinned_and_messages_bounded() {
        assert!(trusted_host("https://ilinkai.weixin.qq.com/").is_ok());
        for bad in [
            "evil.net",
            "https://ilinkai.weixin.qq.com@evil.net",
            "http://ilinkai.weixin.qq.com",
            "a.ilinkai.weixin.qq.com/abc",
        ] {
            assert!(trusted_host(bad).is_err());
        }
        let text = "中文❤️".repeat(800);
        assert_eq!(chunks(&text).concat(), text);
        let long = chunks(&"问".repeat(20000));
        assert_eq!(long.len(), 8);
        assert!(long.iter().all(|part| part.len() <= 3500));
        assert!(long.last().unwrap().ends_with("请在电脑上查看全文）"));
        assert!(matches!(
            checked(json!({"errcode":-14})),
            Err(Error::Expired)
        ));
    }
    #[test]
    #[ignore = "requests an anonymous, unused self-binding QR from Tencent, no account connection"]
    fn fetch_anonymous_qr() {
        let (_, payload) = qr(&Guard::default()).unwrap();
        assert!(qrcode::QrCode::new(payload.as_bytes()).is_ok());
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    #[test]
    fn photo_and_caption_are_dispatched_once_to_the_same_peer() {
        let mut inbox = Inbox {
            since: 100,
            seen: VecDeque::new(),
        };
        let account = Account {
            host: HOST.into(),
            bot: "bot".into(),
            owner: "owner".into(),
            token: String::new(),
        };
        let mut msg = json!({"message_type":1,"from_user_id":"owner","to_user_id":"bot","create_time_ms":101,"message_id":1,"context_token":"ctx","item_list":[
            {"type":2,"image_item":{"media":{"encrypt_query_param":"img"}}},
            {"type":1,"text_item":{"text":"看看"}}]});
        let mut sent = Vec::new();
        for key in ["from_user_id", "group_id", "to_user_id"] {
            let mut other = msg.clone();
            other[key] = json!("another");
            assert!(inbox.take(&account, &other, 102).is_none());
        }
        assert!(
            inbox
                .dispatch(
                    &account,
                    &msg,
                    102,
                    |text, image| {
                        assert_eq!(text, "看看");
                        assert_eq!(image.unwrap()["media"]["encrypt_query_param"], "img");
                        Ok(Reply {
                            text: "答复".into(),
                            images: vec![vec![1, 2, 3]],
                        })
                    },
                    |body| {
                        sent.push(body);
                        Ok(())
                    },
                    |bytes| {
                        assert_eq!(bytes, &[1, 2, 3]);
                        Ok(json!({"type":2}))
                    }
                )
                .unwrap()
        );
        assert_eq!(sent.len(), 2);
        for (n, body) in sent.iter().enumerate() {
            assert_eq!(body["msg"]["context_token"], "ctx");
            assert_eq!(body["msg"]["to_user_id"], "owner");
            assert_eq!(body["msg"]["item_list"][0]["type"], n + 1);
        }
        assert!(inbox.take(&account, &msg, 103).is_none());
        msg["message_id"] = json!(2);
        msg["item_list"].as_array_mut().unwrap().pop();
        assert!(inbox.take(&account, &msg, 104).unwrap().text.is_empty());
    }
    #[test]
    fn upload_error_does_not_repeat_a_task_or_leak_a_path() {
        let mut sent = Vec::new();
        deliver(
            Ok(Reply {
                text: String::new(),
                images: vec![vec![1]],
            }),
            |body| {
                sent.push(body);
                Ok(())
            },
            |_| Err(Error::Media),
        )
        .unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["type"], 1);
    }
}
