//! Subscribe through the user's configured official lark-cli. Credentials
//! remain with the CLI. Launch its native executable directly, without a shell.
use super::{Error, Guard, Result, Stage, Worker, media, media::Kind, routing};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const EVENT: &str = "im.message.receive_v1";
const READY: &str = "[event] ready event_key=im.message.receive_v1";
const LIMIT: usize = 128 * 1024;
fn cli() -> Result<PathBuf> {
    let npm = PathBuf::from(env::var_os("APPDATA").unwrap_or_default())
        .join("npm/node_modules/@larksuite/cli/bin/lark-cli.exe");
    std::iter::once(npm)
        .chain(
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .map(|dir| dir.join("lark-cli.exe")),
        )
        .find(|path| path.is_absolute() && path.is_file())
        .ok_or(Error::Feishu)
}
fn command(exe: &Path, args: &[&str], dir: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000)
        .current_dir(dir)
        .args(args)
        .args(["--as", "bot"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        self.0.stdin.take();
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn call(
    exe: &Path,
    dir: &Path,
    guard: &Guard,
    args: &[&str],
    input: Option<Value>,
) -> Result<Value> {
    guard.check()?;
    let mut proc = Process(command(exe, args, dir).spawn().map_err(|_| Error::Feishu)?);
    let stdout = proc.0.stdout.take().ok_or(Error::Feishu)?;
    let mut stdin = proc.0.stdin.take().ok_or(Error::Feishu)?;
    let reader = std::thread::Builder::new()
        .spawn(move || -> Result<Vec<u8>> {
            if let Some(value) = input {
                stdin
                    .write_all(value.to_string().as_bytes())
                    .map_err(|_| Error::Feishu)?;
            }
            drop(stdin);
            let mut buf = Vec::new();
            stdout
                .take((LIMIT + 1) as u64)
                .read_to_end(&mut buf)
                .map_err(|_| Error::Feishu)?;
            Ok(buf)
        })
        .map_err(|_| Error::Feishu)?;
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        guard.check()?;
        if args.get(1) == Some(&"+messages-resources-download")
            && fs::metadata(dir.join("received.bin"))
                .is_ok_and(|m| m.len() > media::MAX_ATTACHMENT as u64)
        {
            return Err(Error::Attachment);
        }
        if let Some(status) = proc.0.try_wait().map_err(|_| Error::Feishu)? {
            if !status.success() {
                return Err(Error::Feishu);
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        guard.sleep(Duration::from_millis(80))?;
    }
    let result = reader.join().map_err(|_| Error::Feishu)??;
    if result.len() > LIMIT {
        return Err(Error::Feishu);
    }
    let v: Value = serde_json::from_slice(&result).map_err(|_| Error::Feishu)?;
    if !v.is_object() || v["ok"] == false || (v.get("code").is_some() && v["code"] != 0) {
        return Err(Error::Feishu);
    }
    Ok(v)
}

fn lines(reader: impl Read, mut emit: impl FnMut(&[u8]) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader
            .by_ref()
            .take(LIMIT as u64 + 1)
            .read_until(b'\n', &mut line)
        {
            Ok(n) if (1..=LIMIT).contains(&n) && line.ends_with(b"\n") => {
                if !emit(&line) {
                    break;
                }
            }
            _ => break,
        }
    }
}
struct Subscription {
    process: Process,
    events: Receiver<Value>,
}

// lark-cli event consume reports network/internal failures as 4/5.
// Configuration, permission and login errors need user action.
fn subscription_error(code: Option<i32>) -> Error {
    match code {
        Some(1..=3) => Error::Feishu,
        _ => Error::Network,
    }
}

impl Subscription {
    fn open(exe: &Path, dir: &Path, guard: &Guard) -> Result<Self> {
        guard.check()?;
        let mut process = Process(
            command(exe, &["event", "consume", EVENT], dir)
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|_| Error::Feishu)?,
        );
        let out = process.0.stdout.take().ok_or(Error::Feishu)?;
        let err = process.0.stderr.take().ok_or(Error::Feishu)?;
        let (ready, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .spawn(move || {
                lines(err, |line| {
                    if std::str::from_utf8(line).is_ok_and(|s| {
                        s.trim() == READY
                            || s.trim()
                                .strip_prefix(READY)
                                .is_some_and(|tail| tail.starts_with(char::is_whitespace))
                    }) {
                        let _ = ready.try_send(());
                    }
                    true
                })
            })
            .map_err(|_| Error::Feishu)?;
        let (send, events) = mpsc::sync_channel(16);
        std::thread::Builder::new()
            .spawn(move || {
                lines(out, |line| {
                    if let Ok(v) = serde_json::from_slice::<Value>(line)
                        && v["type"] == EVENT
                        && v["chat_type"] == "p2p"
                    {
                        return send.send(v).is_ok();
                    }
                    true
                })
            })
            .map_err(|_| Error::Feishu)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            guard.check()?;
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(()) => return Ok(Self { process, events }),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                _ => return Err(Self::failure(&mut process, guard)?),
            }
        }
    }
    fn failure(process: &mut Process, guard: &Guard) -> Result<Error> {
        // EOF can precede the Windows process exit by a few milliseconds.
        for _ in 0..10 {
            guard.check()?;
            if let Some(exit) = process.0.try_wait().map_err(|_| Error::Feishu)? {
                return Ok(subscription_error(exit.code()));
            }
            guard.sleep(Duration::from_millis(25))?;
        }
        Ok(Error::Network)
    }
    fn next(&mut self, guard: &Guard, until: Option<Instant>) -> Result<Value> {
        loop {
            guard.check()?;
            if until.is_some_and(|deadline| Instant::now() >= deadline) {
                return Err(Error::PairTimeout);
            }
            if let Some(exit) = self.process.0.try_wait().map_err(|_| Error::Feishu)? {
                return Err(subscription_error(exit.code()));
            }
            match self.events.recv_timeout(Duration::from_millis(250)) {
                Ok(v) => return Ok(v),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(Self::failure(&mut self.process, guard)?),
            }
        }
    }
}

fn valid_id(s: &str, prefix: &str) -> bool {
    s.len() > prefix.len()
        && s.len() <= 128
        && s.starts_with(prefix)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn id<'a>(v: &'a Value, key: &str, prefix: &str) -> Option<&'a str> {
    v[key].as_str().filter(|s| valid_id(s, prefix))
}

#[derive(PartialEq, Debug, Clone)]
struct Peer {
    sender: String,
    chat: String,
}
#[derive(Clone)]
struct Message {
    peer: Peer,
    id: String,
    created: u64,
    text: String,
    kind: Option<Kind>,
}

fn parse(v: &Value, since: u64, now: u64) -> Option<Message> {
    if v["type"] != EVENT || v["chat_type"] != "p2p" {
        return None;
    }
    let created = v["create_time"].as_str()?.parse::<u64>().ok()?;
    if created < since || created > now + 60_000 || now.saturating_sub(created) > 300_000 {
        return None;
    }
    let (text, kind) = match v["message_type"].as_str()? {
        "text" => (v["content"].as_str()?.trim(), None),
        "image" => ("", Some(Kind::Image)),
        "file" => ("", Some(Kind::File)),
        "audio" => ("", Some(Kind::Voice)),
        "media" | "video" => ("", Some(Kind::Video)),
        _ => return None,
    };
    if kind.is_none() && (text.is_empty() || text.len() > 16384) {
        return None;
    }
    Some(Message {
        peer: Peer {
            sender: id(v, "sender_id", "ou_")?.into(),
            chat: id(v, "chat_id", "oc_")?.into(),
        },
        id: id(v, "message_id", "om_")?.into(),
        created,
        text: text.into(),
        kind,
    })
}
struct Inbox {
    peer: Peer,
    since: u64,
    seen: VecDeque<(String, u64)>,
}
impl Inbox {
    fn take(&mut self, v: &Value, now: u64) -> Option<Message> {
        let msg = parse(v, self.since, now)?;
        if msg.peer != self.peer || self.seen.iter().any(|(id, _)| id == &msg.id) {
            return None;
        }
        if self.seen.len() >= 256
            && let Some((_, time)) = self.seen.pop_front()
        {
            self.since = self.since.max(time + 1)
        }
        self.seen.push_back((msg.id.clone(), msg.created));
        Some(msg)
    }
}

struct Bot {
    exe: PathBuf,
    dir: tempfile::TempDir,
}
impl Bot {
    fn text(&self, msg: &Message, text: &str, guard: &Guard) -> Result<()> {
        let path = format!("/open-apis/im/v1/messages/{}/reply", msg.id);
        let body = json!({"msg_type":"text","content":json!({"text":text}).to_string(),"uuid":uuid::Uuid::new_v4().to_string()});
        // Send message content through stdin, never in the process command line.
        let v = call(
            &self.exe,
            self.dir.path(),
            guard,
            &["api", "POST", &path, "--data", "-"],
            Some(body),
        )?;
        if v["code"] != 0 && v["ok"] != true {
            return Err(Error::Feishu);
        }
        Ok(())
    }

    fn send_attachment(&self, msg: &Message, a: &media::Attachment, guard: &Guard) -> Result<()> {
        let dir = tempfile::tempdir().map_err(|_| Error::Media)?;
        fs::write(dir.path().join(&a.name), &a.data).map_err(|_| Error::Media)?;
        let path = format!("./{}", a.name);
        let key = uuid::Uuid::new_v4().to_string();
        let mut args = vec![
            "im",
            "+messages-reply",
            "--message-id",
            &msg.id,
            "--idempotency-key",
            &key,
        ];
        let flag = upload_flag(a);
        if flag == "--video" {
            fs::write(
                dir.path().join("cover.png"),
                include_bytes!("../../../assets/branding/ai-terminal.png"),
            )
            .map_err(|_| Error::Media)?;
            args.extend(["--video-cover", "cover.png"]);
        }
        args.extend([flag, &path]);
        call(&self.exe, dir.path(), guard, &args, None)?;
        Ok(())
    }

    fn download(&self, msg: &Message, guard: &Guard) -> Result<media::Attachment> {
        let kind = msg.kind.ok_or(Error::Attachment)?;
        let path = format!("/open-apis/im/v1/messages/{}", msg.id);
        let v = call(
            &self.exe,
            self.dir.path(),
            guard,
            &["api", "GET", &path],
            None,
        )?;
        let (key, name) = resource(&v, msg)?;
        let dir = tempfile::tempdir().map_err(|_| Error::Media)?;
        call(
            &self.exe,
            dir.path(),
            guard,
            &[
                "im",
                "+messages-resources-download",
                "--message-id",
                &msg.id,
                "--file-key",
                &key,
                "--type",
                if kind == Kind::Image { "image" } else { "file" },
                "--output",
                "received.bin",
            ],
            None,
        )?;
        let file = fs::File::open(dir.path().join("received.bin")).map_err(|_| Error::Media)?;
        let mut data = Vec::new();
        file.take(kind.limit() as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| Error::Media)?;
        if data.is_empty() || data.len() > kind.limit() {
            return Err(Error::Attachment);
        }
        Ok(media::Attachment { kind, name, data })
    }
}

fn upload_flag(a: &media::Attachment) -> &'static str {
    match a.kind {
        Kind::Image => "--image",
        Kind::Voice if a.opus() => "--audio",
        Kind::Video
            if a.name.to_ascii_lowercase().ends_with(".mp4")
                && a.data.get(4..8) == Some(b"ftyp") =>
        {
            "--video"
        }
        _ => "--file",
    }
}

fn resource(v: &Value, msg: &Message) -> Result<(String, String)> {
    let item = &v["data"]["items"][0];
    let kind = msg.kind.ok_or(Error::Media)?;
    let (typ, key, prefix, name) = match kind {
        Kind::Image => ("image", "image_key", "img_", "image.png"),
        Kind::Voice => ("audio", "file_key", "file_", "voice.opus"),
        Kind::Video => ("media", "file_key", "file_", "video.mp4"),
        Kind::File => ("file", "file_key", "file_", "file.bin"),
    };
    if item["message_id"] != msg.id
        || item["chat_id"] != msg.peer.chat
        || item["msg_type"] != typ
        || item["deleted"] == true
        || item["sender"]["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("ou_") && id != msg.peer.sender)
    {
        return Err(Error::Media);
    }
    let body: Value = serde_json::from_str(item["body"]["content"].as_str().ok_or(Error::Media)?)
        .map_err(|_| Error::Media)?;
    if body["file_size"]
        .as_u64()
        .or_else(|| body["file_size"].as_str()?.parse().ok())
        .is_some_and(|n| n > kind.limit() as u64)
    {
        return Err(Error::Attachment);
    }
    let name = body["file_name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    Ok((
        id(&body, key, prefix).ok_or(Error::Media)?.to_owned(),
        name.to_owned(),
    ))
}
pub(super) fn run(worker: &Worker) -> Result<()> {
    let guard = &worker.guard;
    let bot = &Bot {
        exe: cli().map_err(|_| Error::FeishuCli)?,
        dir: tempfile::tempdir().map_err(|_| Error::Feishu)?,
    };
    let mut sub = Subscription::open(&bot.exe, bot.dir.path(), guard)?;
    let since = routing::now_ms();
    let code = format!("AT-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    worker.update(Stage::Pair(code.clone()))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let (peer, pair_id) = loop {
        let v = sub.next(guard, Some(deadline))?;
        if let Some(message) = parse(&v, since, routing::now_ms())
            && message.kind.is_none()
            && message.text == code
        {
            break (message.peer, message.id);
        }
    };
    worker.confirm(peer.sender[peer.sender.len().saturating_sub(6)..].to_owned())?;
    let mut inbox = Inbox {
        peer,
        since: routing::now_ms(),
        seen: VecDeque::new(),
    };
    worker.update(Stage::Online)?;
    let notify = worker.notifier();
    worker.listen(move |dispatch| {
        loop {
            let v = match sub.next(guard, None) {
                Err(Error::Network) => {
                    // Retire the old consumer before opening another subscription.
                    drop(sub);
                    sub = super::reconnect(
                        guard,
                        &notify,
                        || Subscription::open(&bot.exe, bot.dir.path(), guard),
                        |delay| guard.sleep(delay),
                    )?;
                    continue;
                }
                result => result?,
            };
            let Some(mut msg) = inbox.take(&v, routing::now_ms()) else {
                continue;
            };
            if msg.id == pair_id || msg.text == code {
                continue;
            }
            let text = std::mem::take(&mut msg.text);
            let download = msg.clone();
            dispatch.push(
                msg.created,
                &text,
                move |guard| {
                    download
                        .kind
                        .map(|kind| {
                            bot.download(&download, guard).map_err(|_| {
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
                    for chunk in routing::chunks(&reply.text) {
                        guard.check()?;
                        bot.text(&msg, &chunk, guard)?;
                    }
                    for a in reply.attachments {
                        guard.check()?;
                        if bot.send_attachment(&msg, &a, guard).is_err() {
                            guard.check()?;
                            bot.text(&msg, "附件发送失败，请在电脑上查看。", guard)?;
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
    fn sample() -> Value {
        json!({"type":EVENT,"chat_type":"p2p","sender_id":"ou_a","chat_id":"oc_b","message_id":"om_c",
            "create_time":"100","message_type":"text","content":"你好"})
    }
    #[test]
    fn subscription_exit_retries_network_failures_but_not_auth_or_setup_errors() {
        for code in [1, 2, 3, 4, 5] {
            let child = Command::new("cmd.exe")
                .creation_flags(0x08000000)
                .args(["/d", "/c", "exit", &code.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let (_, events) = mpsc::sync_channel(1);
            let mut sub = Subscription {
                process: Process(child),
                events,
            };
            let error = sub.next(&Guard::default(), None).unwrap_err();
            assert_eq!(matches!(error, Error::Network), code >= 4);
        }
    }

    #[test]
    fn only_paired_direct_messages_after_confirmation_once() {
        let v = sample();
        let peer = parse(&v, 90, 101).unwrap().peer;
        let mut inbox = Inbox {
            peer,
            since: 99,
            seen: VecDeque::new(),
        };
        for (key, val) in [
            ("type", "other"),
            ("chat_type", "group"),
            ("sender_id", "ou_other"),
            ("chat_id", "oc_other"),
            ("message_type", "interactive"),
            ("create_time", "98"),
            ("message_id", "om_a/../b"),
            ("message_id", "om_a&bad"),
        ] {
            let mut bad = v.clone();
            bad[key] = json!(val);
            assert!(inbox.take(&bad, 102).is_none());
        }
        assert!(inbox.take(&v, 300_101).is_none());
        assert_eq!(inbox.take(&v, 103).unwrap().text, "你好");
        assert!(inbox.take(&v, 104).is_none());
    }
    #[test]
    fn image_resource_must_match_the_event() {
        let mut v = sample();
        v["message_type"] = json!("image");
        let m = parse(&v, 80, 123).unwrap();
        let mut image = json!({"data":{"items":[{"msg_type":"image","chat_id":"oc_b","message_id":"om_c","body":{"content":"{\"image_key\":\"img_1-a\"}"}}]}});
        assert_eq!(resource(&image, &m).unwrap().0, "img_1-a");
        image["data"]["items"][0]["message_id"] = json!("om_wrong");
        assert!(resource(&image, &m).is_err());
    }
    #[test]
    fn rejects_oversize_or_incomplete_event_streams() {
        let mut count = 0;
        lines(&b"ok\npartial"[..], |_| {
            count += 1;
            true
        });
        assert_eq!(count, 1);
        lines(&vec![b'x'; LIMIT + 2][..], |_| panic!());
    }

    #[test]
    fn feishu_file_audio_and_video_check_resource_ownership_and_format() {
        for (typ, kind) in [
            ("file", Kind::File),
            ("audio", Kind::Voice),
            ("media", Kind::Video),
        ] {
            let mut v = sample();
            v["message_type"] = json!(typ);
            let m = parse(&v, 80, 123).unwrap();
            assert_eq!(m.kind, Some(kind));
            let mut r = json!({"data":{"items":[{"msg_type":typ,"message_id":"om_c","chat_id":"oc_b","sender":{"id":"ou_a"},"body":{"content":json!({"file_key":"file_abc"}).to_string()}}]}});
            assert_eq!(resource(&r, &m).unwrap().0, "file_abc");
            r["data"]["items"][0]["sender"]["id"] = json!("ou_other");
            assert!(resource(&r, &m).is_err());
        }
        let mut a = media::Attachment {
            kind: Kind::Voice,
            name: "audio.ogg".into(),
            data: b"OggS".to_vec(),
        };
        assert_eq!(upload_flag(&a), "--file");
        a.data.resize(28, 0);
        a.data.extend_from_slice(b"OpusHead");
        assert_eq!(upload_flag(&a), "--audio");
        a.kind = Kind::Video;
        a.name = "video.mp4".into();
        assert_eq!(upload_flag(&a), "--file");
        a.data = b"1234ftyp".to_vec();
        assert_eq!(upload_flag(&a), "--video");
    }
}
