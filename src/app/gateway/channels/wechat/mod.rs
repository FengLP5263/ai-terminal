//! Personal WeChat, self-bind only. See Tencent/openclaw-weixin docs/protocol.md.
use super::{
    Error, Guard, Result, Stage, Worker, https,
    media::{Attachment, Kind, Reply},
    routing::{chunks, now_ms},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

mod media;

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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Account {
    host: String,
    token: String,
    owner: String,
    bot: String,
}

// PINs are consumed synchronously below. Between polls the only input
// change is the dialog dropping its sender. Finish the outstanding status
// check before stopping, so a confirmed phone login still reaches the UI.
fn continue_login(worker: &Worker) -> Result<()> {
    match worker.input.try_recv() {
        Err(std::sync::mpsc::TryRecvError::Empty) => Ok(()),
        _ => Err(Error::Stopped),
    }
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
            Err(Error::Timeout) => {
                continue_login(worker)?;
                continue;
            }
            Err(Error::Network) => {
                continue_login(worker)?;
                guard.sleep(Duration::from_secs(2))?;
                continue;
            }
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
            "confirmed" => return Account::confirmed(worker, &reply),
            "expired" | "verify_code_blocked" => return Err(Error::Expired),
            s if s.contains("need_verifycode") => {
                worker.update(Stage::Pin(pin.is_some()))?;
                pin = Some(worker.input(deadline)?);
                scanned = false;
            }
            _ => return Err(Error::Login),
        }
        continue_login(worker)?;
        guard.sleep(Duration::from_millis(500))?;
    }
    Err(Error::Expired)
}

impl Account {
    fn confirmed(worker: &Worker, reply: &Value) -> Result<Self> {
        let account = Self {
            host: trusted_host(reply["baseurl"].as_str().unwrap_or(HOST))?,
            token: field(reply, "bot_token")?.into(),
            bot: field(reply, "ilink_bot_id")?.into(),
            owner: field(reply, "ilink_user_id")?.into(),
        };
        // Keep the platform identity inside the transport for filtering and replies.
        worker.update(Stage::Online)?;
        Ok(account)
    }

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

#[derive(Debug, PartialEq)]
struct Incoming<'a> {
    text: &'a str,
    attachment: Option<(Kind, &'a Value)>,
    context: &'a str,
    created: u64,
}
fn content(msg: &Value) -> Option<Incoming<'_>> {
    let items = msg["item_list"].as_array()?;
    if !(1..=2).contains(&items.len()) {
        return None;
    }
    let mut text = None;
    let mut attachment = None;
    for item in items {
        let (kind, value) = match item["type"].as_u64()? {
            1 if text.is_none() => {
                text = Some(item["text_item"]["text"].as_str()?.trim());
                continue;
            }
            2 => (Kind::Image, &item["image_item"]),
            3 => (Kind::Voice, &item["voice_item"]),
            4 => (Kind::File, &item["file_item"]),
            5 => (Kind::Video, &item["video_item"]),
            _ => return None,
        };
        if attachment.is_some() {
            return None;
        }
        if kind == Kind::Voice
            && items.len() == 1
            && let Some(transcript) = value["text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            text = Some(transcript);
            continue;
        }
        if !value["media"].is_object() {
            return None;
        }
        attachment = Some((kind, value));
    }
    let text = text.unwrap_or_default();
    if (text.is_empty() && attachment.is_none()) || text.len() > 16384 {
        return None;
    }
    Some(Incoming {
        text,
        attachment,
        context: field(msg, "context_token").ok()?,
        created: msg["create_time_ms"].as_u64()?,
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

    #[cfg(test)]
    fn dispatch(
        &mut self,
        account: &Account,
        message: &Value,
        now: u64,
        ask: impl FnOnce(&str, Option<&Value>) -> Result<Reply>,
        mut send: impl FnMut(Value) -> Result<()>,
        upload: impl FnMut(&Attachment) -> Result<Value>,
    ) -> Result<bool> {
        let Some(request) = self.take(account, message, now) else {
            return Ok(false);
        };
        let result = ask(request.text, request.attachment.map(|(_, v)| v));
        deliver(
            result,
            |item| send(account.reply_body(request.context, item)),
            upload,
        )?;
        Ok(true)
    }
}

#[cfg(test)]
fn deliver(
    result: Result<Reply>,
    send: impl FnMut(Value) -> Result<()>,
    upload: impl FnMut(&Attachment) -> Result<Value>,
) -> Result<()> {
    send_reply(&super::routing::answer(result)?, send, upload)
}

fn send_reply(
    reply: &Reply,
    mut send: impl FnMut(Value) -> Result<()>,
    mut upload: impl FnMut(&Attachment) -> Result<Value>,
) -> Result<()> {
    for chunk in chunks(&reply.text) {
        send(json!({"type":1,"text_item":{"text":chunk}}))?;
    }
    for attachment in &reply.attachments {
        // Some accounts only accept audio/video as files. A negative
        // acknowledgement is safe to retry. Never repeat an ambiguous send.
        let mut result = upload(attachment).and_then(&mut send);
        if matches!(result, Err(Error::Rejected)) && matches!(media::media_type(attachment), 2 | 4)
        {
            let mut attachment = attachment.clone();
            attachment.kind = Kind::File;
            result = upload(&attachment).and_then(&mut send);
        }
        result?;
    }
    Ok(())
}

// Only retry the receive request. Keep the cursor and the account, never
// re-submit a message or repeat an upload after an uncertain result.
fn poll_updates(
    guard: &Guard,
    notify: impl Fn(Stage) -> Result<()>,
    mut request: impl FnMut() -> Result<Value>,
    wait: impl FnMut(Duration) -> Result<()>,
) -> Result<Value> {
    let mut poll = || loop {
        guard.check()?;
        match request() {
            // Idle long polls time out normally. No separate heartbeat is needed.
            Err(Error::Timeout) => continue,
            result => return result,
        }
    };
    match poll() {
        Err(Error::Network) => super::reconnect(guard, notify, poll, wait),
        result => result,
    }
}

pub(super) fn run(
    worker: &Worker,
    resume: Option<Account>,
    login_ref: &std::sync::Mutex<std::sync::Weak<Account>>,
) -> Result<()> {
    let guard = &worker.guard;
    let account = std::sync::Arc::new(if let Some(account) = resume {
        if trusted_host(&account.host)? != account.host
            || account.owner.is_empty()
            || account.token.is_empty()
            || account.bot.is_empty()
        {
            return Err(Error::Login);
        }
        worker.update(Stage::Online)?;
        account
    } else {
        login(worker)?
    });
    *login_ref.lock().unwrap() = std::sync::Arc::downgrade(&account);
    let mut inbox = Inbox {
        since: now_ms(),
        seen: VecDeque::new(),
    };
    let mut cursor = String::new();
    let notify = worker.notifier();
    worker.listen(|dispatch| {
        loop {
            let started = Instant::now();
            let batch = poll_updates(
                guard,
                &notify,
                || {
                    account.post(
                        guard,
                        "/ilink/bot/getupdates",
                        json!({"get_updates_buf":cursor}),
                    )
                },
                |delay| guard.sleep(delay),
            )?;
            if let Some(next) = batch["get_updates_buf"].as_str().filter(|s| !s.is_empty()) {
                cursor = next.to_owned();
            }
            if let Some(messages) = batch["msgs"].as_array() {
                for message in messages {
                    let Some(request) = inbox.take(&account, message, now_ms()) else {
                        continue;
                    };
                    let attachment = request.attachment.map(|(kind, v)| (kind, v.clone()));
                    let context = request.context.to_owned();
                    let account = account.clone();
                    dispatch.push(
                        None,
                        request.created,
                        request.text,
                        None,
                        move |guard| {
                            attachment
                                .map(|(kind, v)| {
                                    media::download(guard, kind, &v).map_err(|_| {
                                        if kind == Kind::Image {
                                            Error::Media
                                        } else {
                                            Error::Attachment
                                        }
                                    })
                                })
                                .transpose()
                        },
                        move |reply, guard| {
                            send_reply(
                                reply,
                                |item| {
                                    guard.check()?;
                                    account.post(
                                        guard,
                                        "/ilink/bot/sendmessage",
                                        account.reply_body(&context, item),
                                    )?;
                                    Ok(())
                                },
                                |file| media::upload(guard, &account, file),
                            )
                        },
                    )?;
                }
            }
            // Avoid spinning even if the server returns an empty batch immediately.
            guard.sleep(Duration::from_secs(1).saturating_sub(started.elapsed()))?;
        }
    })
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
    use super::super::{Channel, Connection, Gateway};
    use super::*;
    use ai_terminal::control::ImCommand;
    use std::sync::mpsc;

    fn pairing(ctx: &egui::Context) -> (Gateway, Worker) {
        let mut gateway = Gateway::default();
        gateway.manage(Channel::Wechat);
        let (updates, events) = mpsc::sync_channel(8);
        let (input, commands) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let chat = &mut gateway.channels[Gateway::index(Channel::Wechat)];
        chat.link = Some(Connection {
            guard: guard.clone(),
            updates: events,
            input: Some(input),
        });
        let worker = Worker {
            guard,
            routing: chat.routing.clone(),
            updates,
            input: commands,
            ctx: ctx.clone(),
        };
        (gateway, worker)
    }

    fn phone_approval(worker: &Worker) -> Account {
        Account::confirmed(
            worker,
            &json!({
                "status":"confirmed", "ilink_bot_id":"bot", "bot_token":"offline",
                "ilink_user_id":"user123456@example"
            }),
        )
        .unwrap()
    }

    #[test]
    fn closing_before_during_or_after_phone_approval_keeps_receiving_without_an_agent() {
        use egui::Event;
        for escape in [true, false] {
            for timing in 0..3 {
                let ctx = egui::Context::default();
                ai_terminal::appearance::setup(&ctx);
                let (mut gateway, worker) = pairing(&ctx);
                worker
                    .update(Stage::Qr(qrcode::QrCode::new(b"offline").unwrap()))
                    .unwrap();
                if timing != 0 {
                    worker.update(Stage::Scanned).unwrap();
                }
                if timing == 2 {
                    phone_approval(&worker);
                }
                gateway.tick(&mut [], &ctx, None);
                let frame = |g: &mut Gateway, events| {
                    let out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(800., 600.),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ui| g.show(ui.ctx(), &[], None),
                    );
                    assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Text(t) if t.galley.job.text.contains("123456")
                    )));
                };
                for _ in 0..4 {
                    frame(&mut gateway, vec![]);
                }
                if timing == 1 {
                    phone_approval(&worker); // queued, not consumed by the UI yet
                }
                if escape {
                    frame(
                        &mut gateway,
                        vec![Event::Key {
                            key: egui::Key::Escape,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                    );
                } else {
                    let pos = ctx
                        .read_response(egui::Id::new("im-gateway").with("close"))
                        .unwrap()
                        .rect
                        .center();
                    frame(&mut gateway, vec![Event::PointerMoved(pos)]);
                    for pressed in [true, false] {
                        frame(
                            &mut gateway,
                            vec![Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            }],
                        );
                    }
                }
                assert!(!gateway.open);
                if timing == 0 {
                    phone_approval(&worker);
                }
                gateway.tick(&mut [], &ctx, None);
                assert!(matches!(&gateway.chat().stage, Stage::Online));
                assert_eq!(continue_login(&worker).is_ok(), timing == 2);
                let status = gateway.control(&ImCommand::Status, &[], &ctx).unwrap();
                assert_eq!(status["channels"][0]["state"], "paused");
                assert_eq!(status["channels"][0]["connected"], true);
                assert!(status["channels"][0]["session_id"].is_null());
                assert!(!status.to_string().contains("123456"));
                worker
                    .exchange(
                        now_ms(),
                        "test",
                        |_| panic!("download without a route"),
                        |notice, _| {
                            assert!(notice.text.contains("未转发"));
                            Ok(())
                        },
                    )
                    .unwrap();
                gateway.manage(Channel::Wechat);
                frame(&mut gateway, vec![]);
                assert!(gateway.chat().online() && gateway.chat().routing.current().is_none());
                gateway
                    .control(
                        &ImCommand::Disconnect {
                            channel: Channel::Wechat,
                        },
                        &[],
                        &ctx,
                    )
                    .unwrap();
                assert!(worker.guard.check().is_err());
            }
        }
    }

    #[test]
    fn preview_handoff_includes_only_an_online_login_and_no_private_route() {
        let ctx = egui::Context::default();
        let (mut gateway, worker) = pairing(&ctx);
        let account = std::sync::Arc::new(phone_approval(&worker));
        gateway.tick(&mut [], &ctx, None);
        let chat = &mut gateway.channels[0];
        *chat.wechat_login.lock().unwrap() = std::sync::Arc::downgrade(&account);
        let session = super::super::tests::session("private-session");
        chat.routing
            .bind(&session, super::super::Target::Composer(".".into()));
        let packet = serde_json::to_vec(&gateway.preview_login()).unwrap();
        assert!(!String::from_utf8_lossy(&packet).contains("private-session"));
        let restored: super::super::PreviewLogin = serde_json::from_slice(&packet).unwrap();
        assert!(restored.bots.is_empty());
        let login = restored.wechat.unwrap();
        assert!(login.token == account.token && login.owner == account.owner);
        gateway.channels[0].reset();
        assert!(gateway.preview_login().wechat.is_none());
    }

    #[test]
    fn idle_polls_survive_timeouts_and_network_loss_until_logout_or_expiry() {
        let ctx = egui::Context::default();
        let (mut gateway, worker) = pairing(&ctx);
        phone_approval(&worker);
        gateway.tick(&mut [], &ctx, None);
        gateway.dismiss();
        let mut attempts = 0;
        let mut delays = Vec::new();
        let batch = poll_updates(
            &worker.guard,
            worker.notifier(),
            || {
                attempts += 1;
                match attempts {
                    1..=8 => Err(Error::Timeout),
                    9..=16 => Err(Error::Network),
                    _ => Ok(json!({"msgs":[],"get_updates_buf":"next"})),
                }
            },
            |delay| {
                delays.push(delay.as_secs());
                gateway.tick(&mut [], &ctx, None);
                assert!(!gateway.open && gateway.chat().reconnecting);
                let status = gateway.control(&ImCommand::Status, &[], &ctx).unwrap();
                assert_eq!(status["channels"][0]["state"], "reconnecting");
                assert_eq!(status["channels"][0]["connected"], false);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(batch["get_updates_buf"], "next");
        assert_eq!(delays, [2, 4, 8, 16, 30, 30, 30, 30]);
        gateway.tick(&mut [], &ctx, None);
        assert!(!gateway.open && !gateway.chat().reconnecting && gateway.online());
        assert!(gateway.chat().routing.current().is_none());
        assert!(matches!(
            poll_updates(
                &worker.guard,
                worker.notifier(),
                || checked(json!({"ret":-14})),
                |_| panic!()
            ),
            Err(Error::Expired)
        ));
        let result = poll_updates(
            &worker.guard,
            worker.notifier(),
            || Err(Error::Network),
            |_| {
                gateway
                    .control(
                        &ImCommand::Disconnect {
                            channel: Channel::Wechat,
                        },
                        &[],
                        &ctx,
                    )
                    .unwrap();
                Ok(())
            },
        );
        assert!(matches!(result, Err(Error::Stopped)));
    }

    #[test]
    fn closing_unapproved_wechat_login_stops_polls_and_pin_input() {
        let ctx = egui::Context::default();
        for stage in [
            Stage::Qr(qrcode::QrCode::new(b"offline").unwrap()),
            Stage::Scanned,
            Stage::Pin(false),
        ] {
            let (mut gateway, worker) = pairing(&ctx);
            worker.update(stage).unwrap();
            gateway.tick(&mut [], &ctx, None);
            assert!(continue_login(&worker).is_ok());
            gateway.dismiss();
            assert!(matches!(continue_login(&worker), Err(Error::Stopped)));
            assert!(
                worker
                    .input(Instant::now() + Duration::from_secs(1))
                    .is_err()
            );
            worker.update(Stage::Scanned).unwrap();
            gateway.tick(&mut [], &ctx, None);
            assert!(matches!(gateway.chat().stage, Stage::ClosingQr));
            worker.update(Stage::Failed(Error::Stopped)).unwrap();
            gateway.tick(&mut [], &ctx, None);
            assert!(!gateway.open && gateway.chat().link.is_none());
            assert!(matches!(gateway.chat().stage, Stage::Setup));
            assert!(worker.update(Stage::Online).is_err());
        }
    }

    #[test]
    fn hidden_qr_expiry_does_not_reopen_the_dialog_or_allow_a_late_login() {
        let ctx = egui::Context::default();
        let (mut gateway, worker) = pairing(&ctx);
        worker.update(Stage::Scanned).unwrap();
        gateway.tick(&mut [], &ctx, None);
        gateway.dismiss();
        worker.update(Stage::Failed(Error::Expired)).unwrap();
        gateway.tick(&mut [], &ctx, None);
        assert!(!gateway.open && !gateway.online() && gateway.chat().link.is_none());
        assert!(worker.update(Stage::Online).is_err());
    }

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
                attachment: None,
                created: 101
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
                            attachments: vec![Attachment::image(vec![1, 2, 3])],
                        })
                    },
                    |body| {
                        sent.push(body);
                        Ok(())
                    },
                    |bytes| {
                        assert_eq!(bytes.data.bytes(), [1, 2, 3]);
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
                attachments: vec![Attachment::image(vec![1])],
            }),
            |body| {
                sent.push(body);
                Ok(())
            },
            |_| Err(Error::Media),
        )
        .unwrap_err();
        assert!(sent.is_empty());
    }

    #[test]
    fn file_voice_and_video_are_dispatched_with_a_caption_or_transcription() {
        for (id, key, kind) in [
            (3, "voice_item", Kind::Voice),
            (4, "file_item", Kind::File),
            (5, "video_item", Kind::Video),
        ] {
            let mut msg = json!({"context_token":"original","create_time_ms":123,"item_list":[{"type":id,(key):{"media":{}}},{"type":1,"text_item":{"text":"说明"}}]});
            let inbound = content(&msg).unwrap();
            assert_eq!(inbound.text, "说明");
            assert_eq!(inbound.attachment.unwrap().0, kind);
            msg["item_list"][1] = json!({"type":2,"image_item":{"media":{}}});
            assert!(content(&msg).is_none());
        }
        let msg = json!({"context_token":"original","create_time_ms":123,"item_list":[{"type":3,"voice_item":{"text":"你好"}}]});
        let inbound = content(&msg).unwrap();
        assert_eq!(inbound.text, "你好");
        assert!(inbound.attachment.is_none());
    }

    #[test]
    fn delivers_named_project_files_and_original_images_to_wechat() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("霓虹夜班.txt");
        std::fs::write(&file, "测试内容").unwrap();
        image::RgbaImage::new(3, 2)
            .save(dir.path().join("原图.png"))
            .unwrap();
        let reply = Ok(Reply {
            text: "[参考](notes.txt)".into(),
            attachments: vec![
                crate::app::gateway::media::outgoing(dir.path(), "霓虹夜班.txt", false).unwrap(),
                crate::app::gateway::media::outgoing(dir.path(), "原图.png", false).unwrap(),
            ],
        });
        let mut sent = Vec::new();
        let mut uploads = Vec::new();
        deliver(
            reply,
            |item| {
                sent.push(item["type"].as_u64().unwrap());
                Ok(())
            },
            |a| {
                uploads.push(media::media_type(a));
                if a.kind == Kind::File {
                    assert_eq!(a.name, "霓虹夜班.txt");
                    assert_eq!(a.data.bytes(), "测试内容".as_bytes());
                    Ok(json!({"type":4}))
                } else {
                    assert_eq!(image::load_from_memory(&a.data.bytes()).unwrap().width(), 3);
                    Ok(json!({"type":2}))
                }
            },
        )
        .unwrap();
        assert_eq!(uploads, [3, 1]);
        assert_eq!(sent, [1, 4, 2]);
    }

    #[test]
    fn only_explicit_voice_rejection_retries_as_file() {
        for (error, expected) in [(Error::Rejected, vec![4, 3]), (Error::Timeout, vec![4])] {
            let mut uploads = Vec::new();
            let reply = Reply {
                text: String::new(),
                attachments: vec![Attachment {
                    kind: Kind::Voice,
                    name: "voice.silk".into(),
                    data: b"#!SILK_V3".to_vec().into(),
                }],
            };
            let result = deliver(
                Ok(reply),
                |v| if v["type"] == 3 { Err(error) } else { Ok(()) },
                |a| {
                    uploads.push(media::media_type(a));
                    Ok(json!({"type":if a.kind==Kind::Voice {3}else{4}}))
                },
            );
            assert_eq!(result.is_ok(), matches!(error, Error::Rejected));
            assert_eq!(uploads, expected);
        }
    }
}
