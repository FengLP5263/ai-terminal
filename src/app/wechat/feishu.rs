//! Subscribe through the user's configured official lark-cli. Credentials
//! remain with the CLI. Launch its native executable directly, without a shell.
use super::{Error, Guard, Result, Stage, Target, Worker, ilink, media};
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
                _ => return Err(Error::Feishu),
            }
        }
    }
    fn next(&mut self, guard: &Guard, until: Option<Instant>) -> Result<Value> {
        loop {
            guard.check()?;
            if until.is_some_and(|deadline| Instant::now() >= deadline) {
                return Err(Error::PairTimeout);
            }
            if self
                .process
                .0
                .try_wait()
                .map_err(|_| Error::Feishu)?
                .is_some()
            {
                return Err(Error::Feishu);
            }
            match self.events.recv_timeout(Duration::from_millis(250)) {
                Ok(v) => return Ok(v),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(Error::Feishu),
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

#[derive(PartialEq, Debug)]
struct Peer {
    sender: String,
    chat: String,
}
struct Message<'a> {
    peer: Peer,
    id: &'a str,
    created: u64,
    text: &'a str,
    image: bool,
}

fn parse(v: &Value, since: u64, now: u64) -> Option<Message<'_>> {
    if v["type"] != EVENT || v["chat_type"] != "p2p" {
        return None;
    }
    let created = v["create_time"].as_str()?.parse::<u64>().ok()?;
    if created < since || created > now + 60_000 || now.saturating_sub(created) > 300_000 {
        return None;
    }
    let (text, image) = match v["message_type"].as_str()? {
        "text" => (v["content"].as_str()?.trim(), false),
        "image" => ("", true),
        _ => return None,
    };
    if !image && (text.is_empty() || text.len() > 16384) {
        return None;
    }
    Some(Message {
        peer: Peer {
            sender: id(v, "sender_id", "ou_")?.into(),
            chat: id(v, "chat_id", "oc_")?.into(),
        },
        id: id(v, "message_id", "om_")?,
        created,
        text,
        image,
    })
}
struct Inbox {
    peer: Peer,
    since: u64,
    seen: VecDeque<(String, u64)>,
}
impl Inbox {
    fn take<'a>(&mut self, v: &'a Value, now: u64) -> Option<Message<'a>> {
        let msg = parse(v, self.since, now)?;
        if msg.peer != self.peer || self.seen.iter().any(|(id, _)| id == msg.id) {
            return None;
        }
        if self.seen.len() >= 256
            && let Some((_, time)) = self.seen.pop_front()
        {
            self.since = self.since.max(time + 1)
        }
        self.seen.push_back((msg.id.into(), msg.created));
        Some(msg)
    }
}

struct Bot<'a> {
    exe: PathBuf,
    guard: &'a Guard,
    dir: tempfile::TempDir,
}
impl Bot<'_> {
    fn text(&self, msg: &Message<'_>, text: &str) -> Result<()> {
        let path = format!("/open-apis/im/v1/messages/{}/reply", msg.id);
        let body = json!({"msg_type":"text","content":json!({"text":text}).to_string(),"uuid":uuid::Uuid::new_v4().to_string()});
        // Send message content through stdin, never in the process command line.
        let v = call(
            &self.exe,
            self.dir.path(),
            self.guard,
            &["api", "POST", &path, "--data", "-"],
            Some(body),
        )?;
        if v["code"] != 0 && v["ok"] != true {
            return Err(Error::Feishu);
        }
        Ok(())
    }

    fn image(&self, msg: &Message<'_>, bytes: &[u8]) -> Result<()> {
        let dir = tempfile::tempdir().map_err(|_| Error::Media)?;
        fs::write(dir.path().join("reply.png"), bytes).map_err(|_| Error::Media)?;
        call(
            &self.exe,
            dir.path(),
            self.guard,
            &[
                "im",
                "+messages-reply",
                "--message-id",
                msg.id,
                "--image",
                "reply.png",
                "--idempotency-key",
                &uuid::Uuid::new_v4().to_string(),
            ],
            None,
        )?;
        Ok(())
    }

    fn download(&self, msg: &Message<'_>) -> Result<Vec<u8>> {
        // event consume renders the content field. Read just this previously
        // authenticated image message to obtain the original resource key.
        let path = format!("/open-apis/im/v1/messages/{}", msg.id);
        let v = call(
            &self.exe,
            self.dir.path(),
            self.guard,
            &["api", "GET", &path],
            None,
        )?;
        let image_key = resource(&v, msg)?;
        let dir = tempfile::tempdir().map_err(|_| Error::Media)?;
        call(
            &self.exe,
            dir.path(),
            self.guard,
            &[
                "im",
                "+messages-resources-download",
                "--message-id",
                msg.id,
                "--file-key",
                &image_key,
                "--type",
                "image",
                "--output",
                "received.png",
            ],
            None,
        )?;
        let file = fs::File::open(dir.path().join("received.png")).map_err(|_| Error::Media)?;
        let mut data = Vec::new();
        file.take(media::MAX_IMAGE as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| Error::Media)?;
        Ok(data)
    }
}

fn resource(v: &Value, msg: &Message<'_>) -> Result<String> {
    let item = &v["data"]["items"][0];
    if !msg.image
        || item["message_id"] != msg.id
        || item["chat_id"] != msg.peer.chat
        || item["msg_type"] != "image"
        || item["deleted"] == true
    {
        return Err(Error::Media);
    }
    let body: Value = serde_json::from_str(item["body"]["content"].as_str().ok_or(Error::Media)?)
        .map_err(|_| Error::Media)?;
    id(&body, "image_key", "img_")
        .map(String::from)
        .ok_or(Error::Media)
}

pub(super) fn run(worker: &Worker, target: &Target) -> Result<()> {
    let guard = &worker.guard;
    target.validate(guard)?;
    let bot = Bot {
        exe: cli().map_err(|_| Error::FeishuCli)?,
        guard,
        dir: tempfile::tempdir().map_err(|_| Error::Feishu)?,
    };
    let mut sub = Subscription::open(&bot.exe, bot.dir.path(), guard)?;
    let since = ilink::now_ms();
    let code = format!("AT-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    worker.update(Stage::Pair(code.clone()))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    let (peer, pair_id) = loop {
        let v = sub.next(guard, Some(deadline))?;
        if let Some(message) = parse(&v, since, ilink::now_ms())
            && !message.image
            && message.text == code
        {
            break (message.peer, message.id.to_owned());
        }
    };
    worker.update(Stage::Confirm(
        peer.sender[peer.sender.len().saturating_sub(6)..].to_owned(),
    ))?;
    if worker.input(Instant::now() + Duration::from_secs(120))? != "connect" {
        return Err(Error::Stopped);
    }
    target.validate(guard)?;
    let mut inbox = Inbox {
        peer,
        since: ilink::now_ms(),
        seen: VecDeque::new(),
    };
    worker.update(Stage::Online)?;
    loop {
        let v = sub.next(guard, None)?;
        let Some(msg) = inbox.take(&v, ilink::now_ms()) else {
            continue;
        };
        if msg.id == pair_id || msg.text == code {
            continue;
        }
        worker.update(Stage::Working)?;
        let result = if msg.image {
            bot.download(&msg)
                .map_err(|_| Error::Media)
                .and_then(|bytes| target.ask(worker, "", Some(&bytes)))
        } else {
            target.ask(worker, msg.text, None)
        };
        let reply = ilink::answer(result)?;
        for chunk in ilink::chunks(&reply.text) {
            bot.text(&msg, &chunk)?;
        }
        for image in reply.images {
            if bot.image(&msg, &image).is_err() {
                bot.text(&msg, "图片发送失败，请在电脑上查看。")?;
            }
        }
        worker.update(Stage::Online)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"type":EVENT,"chat_type":"p2p","sender_id":"ou_a","chat_id":"oc_b","message_id":"om_c",
            "create_time":"100","message_type":"text","content":"你好"})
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
            ("message_type", "file"),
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
        assert_eq!(resource(&image, &m).unwrap(), "img_1-a");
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
}
