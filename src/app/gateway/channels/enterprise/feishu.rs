//! Feishu bot connection via WebSocket events and HTTPS replies.
//! Frame schema and acknowledgements follow larksuite/oapi-sdk-go/ws.
use super::*;
use prost::Message as Proto;
use std::collections::HashMap;

const HOST: &str = "open.feishu.cn";

fn auth(token: &str) -> Result<String> {
    if token.is_empty() || token.len() > 8192 || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(Error::Bot);
    }
    Ok(format!("Authorization: Bearer {token}\r\n"))
}

fn checked(bytes: &[u8]) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::Network)?;
    match value["code"].as_i64() {
        Some(0) => Ok(value),
        Some(1) => Err(Error::Network),
        Some(234006) => Err(Error::ChannelLimit),
        _ => Err(Error::Bot),
    }
}
fn post(guard: &Guard, path: &str, token: Option<&str>, body: Value) -> Result<Value> {
    let mut headers = "Content-Type: application/json; charset=utf-8\r\n".to_owned();
    if let Some(t) = token {
        headers.push_str(&auth(t)?);
    }
    let bytes = https::exchange(
        guard,
        HOST,
        path,
        &headers,
        Some(body.to_string().as_bytes()),
        256 * 1024,
    )?;
    checked(&bytes)
}
pub(super) fn open(guard: &Guard, c: &Credentials) -> Result<String> {
    let v = post(
        guard,
        "/callback/ws/endpoint",
        None,
        json!({"AppID":c.id,"AppSecret":c.secret}),
    )?;
    let raw = field(&v["data"], "URL").ok_or(Error::Bot)?;
    endpoint(raw, "wss", &["feishu.cn", "larksuite.com"])?;
    Ok(raw.into())
}
pub(super) fn token(guard: &Guard, c: &Credentials) -> Result<String> {
    let v = post(
        guard,
        "/open-apis/auth/v3/tenant_access_token/internal",
        None,
        json!({"app_id":c.id,"app_secret":c.secret}),
    )?;
    field(&v, "tenant_access_token")
        .map(str::to_owned)
        .ok_or(Error::Bot)
}

fn key(s: &str, prefix: &str) -> bool {
    s.starts_with(prefix)
        && s.len() > prefix.len()
        && s.len() <= 512
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn receive(guard: &Guard, c: &Credentials, id: &str, r: &Resource) -> Result<Payload> {
    let image = r.kind == Kind::Image;
    if !key(id, "om_") || !key(&r.location, if image { "img_" } else { "file_" }) {
        return Err(Error::Media);
    }
    let typ = if image { "image" } else { "file" };
    let path = format!(
        "/open-apis/im/v1/messages/{id}/resources/{}?type={typ}",
        r.location
    );
    https::download(guard, HOST, &path, &auth(&token(guard, c)?)?)
}

fn upload(
    access: &str,
    a: &Attachment,
    exchange: impl FnOnce(&str, &str, https::Body<'_>) -> Result<Vec<u8>>,
) -> Result<(&'static str, Value)> {
    if a.data.is_empty() {
        return Err(Error::Media);
    }
    let image = a.kind == Kind::Image;
    let (path, typ, param, value) = if image {
        ("/open-apis/im/v1/images", "image", "image_type", "message")
    } else {
        ("/open-apis/im/v1/files", "file", "file_type", "stream")
    };
    let boundary = format!("AT{}", uuid::Uuid::new_v4().simple());
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{param}\"\r\n\r\n{value}\r\n"
    );
    let name = a.name.replace(['\r', '\n', '"', '\\', '/', '\0'], "_");
    if !image {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file_name\"\r\n\r\n{name}\r\n"
        ));
    }
    let head = format!(
        "{body}--{boundary}\r\nContent-Disposition: form-data; name=\"{typ}\"; \
         filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    let body = https::Body::Multipart {
        head,
        file: &a.data,
        tail: format!("\r\n--{boundary}--\r\n").into_bytes(),
    };
    let headers = format!(
        "{}Content-Type: multipart/form-data; boundary={boundary}\r\n",
        auth(access)?
    );
    let bytes = exchange(path, &headers, body)?;
    let v = checked(&bytes)?;
    let k = if image { "image_key" } else { "file_key" };
    Ok((
        typ,
        json!({(k):identifier(&v["data"],k).ok_or(Error::Media)?}),
    ))
}

fn reaction(id: &str) -> Result<(String, Value)> {
    if !key(id, "om_") {
        return Err(Error::Bot);
    }
    Ok((
        format!("/open-apis/im/v1/messages/{id}/reactions"),
        json!({"reaction_type":{"emoji_type":"OK"}}),
    ))
}

pub(super) fn acknowledge(guard: &Guard, c: &Credentials, id: &str) -> Result<()> {
    let (path, body) = reaction(id)?;
    let access = token(guard, c)?;
    post(guard, &path, Some(&access), body)?;
    Ok(())
}

// Send the answer as a new message. Only the receipt targets the incoming ID.
fn direct_message(user: &str, typ: &str, content: Value) -> (&'static str, Value) {
    (
        "/open-apis/im/v1/messages?receive_id_type=open_id",
        json!({
            "receive_id":user,
            "msg_type":typ,
            "content":content.to_string(),
            "uuid":uuid::Uuid::new_v4().to_string()
        }),
    )
}

pub(super) fn send(
    guard: &Guard,
    access: &str,
    user: &str,
    text: &str,
    attachment: Option<&Attachment>,
) -> Result<()> {
    if !key(user, "ou_") {
        return Err(Error::Bot);
    }
    let (typ, content) = match attachment {
        Some(a) => upload(access, a, |path, headers, body| {
            https::multipart(guard, HOST, path, headers, body)
        })?,
        None => ("text", json!({"text":text})),
    };
    let (path, body) = direct_message(user, typ, content);
    post(guard, path, Some(access), body)?;
    Ok(())
}

fn private_message(v: &Value, received: u64, app: &str) -> Option<Message> {
    let h = &v["header"];
    let e = &v["event"];
    let m = &e["message"];
    if h["event_type"] != "im.message.receive_v1"
        || h["app_id"] != app
        || e["sender"]["sender_type"] != "user"
        || m["chat_type"] != "p2p"
    {
        return None;
    }
    let user = identifier(&e["sender"]["sender_id"], "open_id")?;
    let chat = identifier(m, "chat_id")?;
    let id = identifier(m, "message_id")?;
    if !key(&user, "ou_") || !key(&chat, "oc_") || !key(&id, "om_") {
        return None;
    }
    let created = timestamp(&m["create_time"], received)?;
    let body: Value = serde_json::from_str(m["content"].as_str()?).ok()?;
    let mut text = String::new();
    let resource = match field(m, "message_type")? {
        "text" => {
            let t = body["text"].as_str()?.trim();
            if t.is_empty() || t.len() > 16384 {
                return None;
            }
            text = t.into();
            None
        }
        t => {
            let (kind, k, default) = match t {
                "image" => (Kind::Image, "image_key", "image.png"),
                "audio" => (Kind::Voice, "file_key", "voice.opus"),
                "file" => (Kind::File, "file_key", "attachment.bin"),
                "media" => (Kind::Video, "file_key", "video.mp4"),
                _ => return None,
            };
            let location = identifier(&body, k)?;
            if !key(
                &location,
                if kind == Kind::Image { "img_" } else { "file_" },
            ) {
                return None;
            }
            Some(Resource {
                kind,
                location,
                key: None,
                name: field(&body, "file_name").unwrap_or(default).into(),
            })
        }
    };
    Some(Message {
        peer: Peer { user, chat },
        id,
        created,
        text,
        resource,
    })
}

#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct Header {
    #[prost(string, required, tag = "1")]
    pub key: String,
    #[prost(string, required, tag = "2")]
    pub value: String,
}
#[derive(Clone, PartialEq, prost::Message)]
pub(super) struct Frame {
    #[prost(uint64, required, tag = "1")]
    pub seq_id: u64,
    #[prost(uint64, required, tag = "2")]
    pub log_id: u64,
    #[prost(int32, required, tag = "3")]
    pub service: i32,
    #[prost(int32, required, tag = "4")]
    pub method: i32,
    #[prost(message, repeated, tag = "5")]
    pub headers: Vec<Header>,
    #[prost(string, tag = "6")]
    pub encoding: String,
    #[prost(string, tag = "7")]
    pub payload_type: String,
    #[prost(bytes = "vec", tag = "8")]
    pub payload: Vec<u8>,
    #[prost(string, tag = "9")]
    pub log_id_new: String,
}
impl Frame {
    fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.key == k)
            .map(|h| h.value.as_str())
    }
}
struct Parts {
    created: Instant,
    chunks: Vec<Option<Vec<u8>>>,
    size: usize,
}
pub(super) struct Client {
    service: i32,
    last: Option<Instant>,
    interval: Duration,
    pending: bool,
    fragments: HashMap<String, Parts>,
}
impl Client {
    pub fn new(url: &str) -> Result<Self> {
        let service = url::Url::parse(url)
            .ok()
            .and_then(|u| {
                u.query_pairs()
                    .find(|(k, _)| k == "service_id")?
                    .1
                    .parse()
                    .ok()
            })
            .ok_or(Error::Bot)?;
        let interval = Duration::from_secs(120);
        Ok(Self {
            service,
            last: None,
            interval,
            pending: false,
            fragments: HashMap::new(),
        })
    }
    pub fn heartbeat(&mut self) -> Result<Option<Vec<u8>>> {
        if self.last.is_some_and(|last| last.elapsed() < self.interval) {
            return Ok(None);
        }
        if self.pending {
            return Err(Error::Network);
        }
        self.last = Some(Instant::now());
        self.pending = true;
        Ok(Some(
            Frame {
                service: self.service,
                headers: vec![Header {
                    key: "type".into(),
                    value: "ping".into(),
                }],
                ..Default::default()
            }
            .encode_to_vec(),
        ))
    }
    fn combine(&mut self, f: &mut Frame) -> Result<bool> {
        let total = f
            .header("sum")
            .unwrap_or("1")
            .parse::<usize>()
            .map_err(|_| Error::Network)?;
        if total == 1 {
            return Ok(true);
        }
        let seq = f
            .header("seq")
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or(Error::Network)?;
        let id = f
            .header("message_id")
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .ok_or(Error::Network)?
            .to_owned();
        self.fragments
            .retain(|_, p| p.created.elapsed() < Duration::from_secs(10));
        if total > 32
            || seq >= total
            || (self.fragments.len() >= 8 && !self.fragments.contains_key(&id))
        {
            return Err(Error::Network);
        }
        let entry = self.fragments.entry(id.clone()).or_insert_with(|| Parts {
            created: Instant::now(),
            chunks: vec![None; total],
            size: 0,
        });
        if total != entry.chunks.len() {
            return Err(Error::Network);
        }
        if entry.chunks[seq].is_none() {
            entry.size += f.payload.len();
            if entry.size > 256 * 1024 {
                return Err(Error::Network);
            }
            entry.chunks[seq] = Some(std::mem::take(&mut f.payload));
        }
        if entry.chunks.iter().any(Option::is_none) {
            return Ok(false);
        }
        let parts = self.fragments.remove(&id).ok_or(Error::Network)?;
        f.payload = parts.chunks.into_iter().flatten().flatten().collect();
        Ok(true)
    }
    pub fn accept(
        &mut self,
        bytes: &[u8],
        received: u64,
        app: &str,
    ) -> Result<(Option<Vec<u8>>, Option<Message>)> {
        let mut f = Frame::decode(bytes).map_err(|_| Error::Network)?;
        if f.method == 0 {
            if f.header("type") == Some("pong") {
                self.pending = false;
                if let Ok(conf) = serde_json::from_slice::<Value>(&f.payload)
                    && let Some(secs) = conf["PingInterval"].as_u64()
                {
                    self.interval = Duration::from_secs(secs.clamp(1, 300));
                }
            }
            return Ok((None, None));
        }
        if f.method != 1 || f.header("type") != Some("event") || !self.combine(&mut f)? {
            return Ok((None, None));
        }
        let msg = serde_json::from_slice(&f.payload)
            .ok()
            .and_then(|v| private_message(&v, received, app));
        f.headers.push(Header {
            key: "biz_rt".into(),
            value: "0".into(),
        });
        f.payload = br#"{"code":200}"#.to_vec();
        Ok((Some(f.encode_to_vec()), msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_accepts_this_bots_direct_private_messages() {
        let now = now_ms();
        let mut e = json!({"header":{"event_type":"im.message.receive_v1","app_id":"test"},"event":{"sender":{"sender_type":"user","sender_id":{"open_id":"ou_user"}},"message":{"chat_id":"oc_dm","chat_type":"p2p","message_id":"om_msg","message_type":"text","content":json!({"text":"hello"}).to_string(),"create_time":now.to_string()}}});
        assert_eq!(private_message(&e, now, "test").unwrap().text, "hello");
        assert!(private_message(&e, now, "other").is_none());
        e["event"]["message"]["chat_type"] = json!("group");
        assert!(private_message(&e, now, "test").is_none());
        let m = &mut e["event"]["message"];
        m["chat_type"] = json!("p2p");
        m["message_type"] = json!("file");
        m["content"] = json!(json!({"file_key":"file_1","file_name":"demo.txt"}).to_string());
        assert_eq!(
            private_message(&e, now, "test")
                .unwrap()
                .resource
                .unwrap()
                .location,
            "file_1"
        );
        e["event"]["message"]["content"] = json!(json!({"file_key":"file_../bad"}).to_string());
        assert!(private_message(&e, now, "test").is_none());
        assert!(auth("x\r\nbad").is_err());
    }

    #[test]
    fn multipart_streams_large_original_and_reports_platform_limit() {
        let dir = tempfile::tempdir().unwrap();
        let size = 21 * 1024 * 1024 + 19;
        let file = std::fs::File::create(dir.path().join("report.pdf")).unwrap();
        file.set_len(size).unwrap();
        drop(file);
        let a = crate::app::gateway::media::outgoing(dir.path(), "report.pdf", false).unwrap();
        let result = upload("test", &a, |_, _, body| {
            let mut count = 0;
            let mut sent = 0;
            body.send(&Guard::default(), |buf| {
                assert!(buf.len() <= 256 * 1024);
                count += 1;
                sent += buf.len() as u64;
                Ok(())
            })?;
            assert!(count > 80);
            assert_eq!(sent, body.len());
            assert!(sent > size);
            Ok(br#"{"code":234006}"#.to_vec())
        });
        assert!(matches!(result, Err(Error::ChannelLimit)));
    }

    #[test]
    fn explicit_upload_preserves_bytes_and_never_sends_an_empty_archive() {
        use crate::app::gateway::media::outgoing;
        let dir = tempfile::Builder::new()
            .prefix("im-external-")
            .tempdir()
            .unwrap();
        let project = tempfile::tempdir().unwrap();
        for (expected, contents) in [("empty.txt", ""), ("报告.txt", "内容")] {
            let path = dir.path().join(expected);
            std::fs::write(&path, contents).unwrap();
            let url = path.to_str().unwrap().replace('\\', "/");
            let file = &outgoing(project.path(), &url, false).unwrap();
            assert_eq!(file.data.bytes(), contents.as_bytes());
            if contents.is_empty() {
                assert_eq!(file.name, expected);
                assert!(upload("test", file, |_, _, _| panic!("empty upload")).is_err());
                continue;
            }
            assert_eq!(file.name, expected);
            let (kind, key) = upload("test", file, |path, headers, body| {
                assert_eq!(path, "/open-apis/im/v1/files");
                assert!(headers.contains("multipart/form-data; boundary="));
                let mut stream = Vec::new();
                body.send(&Guard::default(), |part| {
                    stream.extend_from_slice(part);
                    Ok(())
                })?;
                assert_eq!(stream.len() as u64, body.len());
                let body = stream.as_slice();
                let text = String::from_utf8_lossy(body);
                assert!(text.contains(&format!("name=\"file_name\"\r\n\r\n{expected}\r\n")));
                assert!(text.contains(&format!("name=\"file\"; filename=\"{expected}\"")));
                assert!(!text.contains(&url));
                assert!(!file.data.is_empty());
                assert!(
                    body.windows(contents.len())
                        .any(|part| part == contents.as_bytes())
                );
                Ok(br#"{"code":0,"data":{"file_key":"file_test"}}"#.to_vec())
            })
            .unwrap();
            let (_, message) = direct_message("ou_sender", kind, key);
            assert_eq!(message["msg_type"], "file");
            assert_eq!(message["content"], r#"{"file_key":"file_test"}"#);
        }
    }

    #[test]
    fn text_and_uploads_are_new_direct_messages_without_a_quoted_parent() {
        let (path, body) = reaction("om_original").unwrap();
        assert_eq!(path, "/open-apis/im/v1/messages/om_original/reactions");
        assert_eq!(body, json!({"reaction_type":{"emoji_type":"OK"}}));
        assert!(reaction("ou_user").is_err());
        assert!(reaction("om_../bad").is_err());
        for (kind, content) in [
            ("text", json!({"text":"你好呀，我在呢！"})),
            ("image", json!({"image_key":"img_123"})),
            ("file", json!({"file_key":"file_123"})),
        ] {
            let (path, body) = direct_message("ou_sender", kind, content.clone());
            assert_eq!(path, "/open-apis/im/v1/messages?receive_id_type=open_id");
            assert_eq!(body["receive_id"], "ou_sender");
            assert_eq!(body["msg_type"], kind);
            assert_eq!(
                serde_json::from_str::<Value>(body["content"].as_str().unwrap()).unwrap(),
                content
            );
            assert!(body.get("message_id").is_none() && body.get("reply_in_thread").is_none());
        }
        for invalid in ["om_original", "oc_group", ""] {
            assert!(matches!(
                send(&Guard::default(), "test", invalid, "x", None),
                Err(Error::Bot)
            ));
        }
    }

    #[test]
    fn ping_pong_and_bounded_fragments() {
        let mut c = Client::new("wss://test.invalid/?service_id=42").unwrap();
        let mut frame = Frame::decode(c.heartbeat().unwrap().unwrap().as_slice()).unwrap();
        assert_eq!(frame.service, 42);
        assert_eq!(frame.header("type"), Some("ping"));
        frame.headers[0].value = "pong".into();
        frame.payload = br#"{"PingInterval":22}"#.to_vec();
        c.accept(&frame.encode_to_vec(), 0, "bot").unwrap();
        assert!(!c.pending);
        assert_eq!(c.interval, Duration::from_secs(22));
        frame.method = 1;
        frame.headers = [
            ("type", "event"),
            ("message_id", "a"),
            ("sum", "2"),
            ("seq", "1"),
        ]
        .map(|(k, v)| Header {
            key: k.into(),
            value: v.into(),
        })
        .to_vec();
        frame.payload = b"}".to_vec();
        assert!(
            c.accept(&frame.encode_to_vec(), 0, "bot")
                .unwrap()
                .0
                .is_none()
        );
        frame.headers[3].value = "0".into();
        frame.payload = b"{".to_vec();
        let ack = c
            .accept(&frame.encode_to_vec(), 0, "bot")
            .unwrap()
            .0
            .unwrap();
        assert_eq!(
            Frame::decode(ack.as_slice()).unwrap().payload,
            br#"{"code":200}"#
        );
        assert!(c.fragments.is_empty());
        frame.headers[2].value = "999999".into();
        assert!(c.accept(&frame.encode_to_vec(), 0, "bot").is_err());
        c.last = None;
        c.pending = true;
        assert!(matches!(c.heartbeat(), Err(Error::Network)));
    }
}
