//! Talk only to the existing, local Codex app-server. Never start/resume a
//! thread or write into the PTY (which might already be back in a shell).
use super::{Error, Guard, Result, media::Reply, routing::Inbox};
use serde_json::{Value, json};
use std::{
    path::{Component, Path, PathBuf, Prefix},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::client_with_config, protocol::WebSocketConfig};
use uds_windows::UnixStream;
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Target {
    pub directory: PathBuf,
    pub thread: String,
}

fn socket() -> Result<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".codex")))
        .filter(|p| p.is_absolute())
        .ok_or(Error::Codex)?;
    Ok(home.join("app-server-control/app-server-control.sock"))
}

struct Client {
    ws: WebSocket<UnixStream>,
    seq: u64,
    blocked: bool,
}

impl Client {
    fn connect(path: &Path, guard: &Guard) -> Result<Self> {
        guard.check()?;
        let pipe = UnixStream::connect(path).map_err(|_| Error::Codex)?;
        let timeout = Some(Duration::from_secs(8));
        pipe.set_read_timeout(timeout).map_err(|_| Error::Codex)?;
        pipe.set_write_timeout(timeout).map_err(|_| Error::Codex)?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 * 1024 * 1024))
            .max_frame_size(Some(2 * 1024 * 1024));
        // The handshake uses the already connected local socket, never TCP.
        let (ws, _) =
            client_with_config("ws://localhost/", pipe, Some(config)).map_err(|_| Error::Codex)?;
        let mut client = Self {
            ws,
            seq: 0,
            blocked: false,
        };
        client.rpc(
            "initialize",
            json!({"clientInfo":{"name":"ai_terminal","version":env!("CARGO_PKG_VERSION")}}),
            guard,
        )?;
        client.send(json!({"method":"initialized","params":{}}), guard)?;
        Ok(client)
    }

    fn send(&mut self, message: Value, guard: &Guard) -> Result<()> {
        let text = message.to_string();
        guard.check()?;
        self.ws.send(Message::text(text)).map_err(|_| Error::Codex)
    }

    fn rpc(&mut self, method: &str, params: Value, guard: &Guard) -> Result<Value> {
        self.seq += 1;
        self.send(
            json!({"id":self.seq,"method":method,"params":params}),
            guard,
        )?;
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            guard.check()?;
            match self.ws.read().map_err(|_| Error::Codex)? {
                Message::Text(text) => {
                    let mut frame: Value = serde_json::from_str(&text).map_err(|_| Error::Codex)?;
                    // Never answer a server request, including a tool or trust prompt.
                    if frame.get("method").is_none() && frame["id"] == self.seq {
                        return frame.get_mut("result").map(Value::take).ok_or(Error::Codex);
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        Err(Error::Codex)
    }

    fn state(&mut self, target: &Target, guard: &Guard, name: Option<&str>) -> Result<bool> {
        let result = self.rpc(
            "thread/read",
            json!({"threadId":target.thread,"includeTurns":false}),
            guard,
        )?;
        let thread = &result["thread"];
        let cwd = thread["cwd"].as_str().ok_or(Error::Target)?;
        if thread["id"] != target.thread
            || !title_matches(name, thread["name"].as_str())
            || !same_directory(&target.directory, Path::new(cwd))
            || thread["canAcceptDirectInput"] == false
            || !thread["parentThreadId"].is_null()
            || !thread["attachedToThreadId"].is_null()
        {
            return Err(Error::Target);
        }
        self.blocked = thread["status"]["activeFlags"]
            .as_array()
            .is_some_and(|flags| !flags.is_empty());
        match thread["status"]["type"].as_str() {
            Some("idle") => Ok(true),
            Some("active") => Ok(false),
            _ => Err(Error::Target),
        }
    }
}

// The native title is only negative evidence. It cannot authorize a thread,
// replace the ID/folder checks or trigger a resume.
pub(super) fn title_matches(expected: Option<&str>, actual: Option<&str>) -> bool {
    expected.is_none_or(|name| {
        actual.is_some_and(|title| name.split_whitespace().eq(title.split_whitespace()))
    })
}

fn same_directory(a: &Path, b: &Path) -> bool {
    a.is_absolute()
        && b.is_absolute()
        && (a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x),Ok(y)) if x==y))
}

pub(super) struct Candidate {
    pub id: String,
    pub name: Option<String>,
    // A TUI /resume may keep the loaded thread's original project. Keep it
    // separate from the terminal launch directory used to identify the PTY.
    pub resumed_in: Option<PathBuf>,
}

// A fresh TUI thread can be loaded before it has any indexed history.
// Never use the latest historical thread, the preview text, or the session tree ID.
fn candidate(directory: &Path, id: &str, thread: &Value, title: Option<&str>) -> Option<Candidate> {
    let cwd = Path::new(thread["cwd"].as_str()?);
    if thread["id"] != id
        || !matches!(thread["status"]["type"].as_str(), Some("active" | "idle"))
        || thread["canAcceptDirectInput"] == false
        || !thread["parentThreadId"].is_null()
        || !thread["attachedToThreadId"].is_null()
        || !(thread["source"] == "cli" || thread["originator"] == "codex-tui")
        || !cwd.is_absolute()
    {
        return None;
    }
    let name: Option<String> = thread["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .map(|s| s.chars().take(512).collect());
    // Only a matching native title can expose an alternate project for
    // manual selection. Do not offer network or device paths as new roots.
    let local = |p: &Path| {
        matches!(p.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    };
    if cwd != directory && !local(cwd) {
        return None;
    }
    let resumed_in = if same_directory(directory, cwd) {
        None
    } else {
        if title.is_none()
            || !title_matches(title, name.as_deref())
            || !cwd.is_dir()
            || !local(&cwd.canonicalize().ok()?)
        {
            return None;
        }
        Some(cwd.to_owned())
    };
    Some(Candidate {
        id: id.to_owned(),
        name,
        resumed_in,
    })
}

fn loaded_ids(client: &mut Client, guard: &Guard, deadline: Instant) -> Result<Vec<Uuid>> {
    const MAX_LOADED: usize = 64;
    let mut ids = Vec::new();
    let mut cursor = None;
    loop {
        let page = client.rpc(
            "thread/loaded/list",
            json!({"limit":MAX_LOADED, "cursor":cursor}),
            guard,
        )?;
        let data = page["data"].as_array().ok_or(Error::Codex)?;
        if ids.len() + data.len() > MAX_LOADED || Instant::now() >= deadline {
            return Err(Error::Codex);
        }
        for id in data {
            let id = Uuid::parse_str(id.as_str().ok_or(Error::Codex)?).map_err(|_| Error::Codex)?;
            if ids.contains(&id) {
                return Err(Error::Codex);
            }
            ids.push(id);
        }
        if page["nextCursor"].is_null() {
            break;
        }
        // A truncated result must never turn an ambiguous choice into an automatic match.
        if data.is_empty() || ids.len() == MAX_LOADED {
            return Err(Error::Codex);
        }
        cursor = Some(page["nextCursor"].as_str().ok_or(Error::Codex)?.to_owned());
    }
    Ok(ids)
}

pub(super) fn discover(
    directory: &Path,
    pin: Option<&str>,
    title: Option<&str>,
    guard: &Guard,
) -> Result<Vec<Candidate>> {
    discover_at(&socket()?, directory, pin, title, guard)
}

fn discover_at(
    path: &Path,
    directory: &Path,
    pin: Option<&str>,
    title: Option<&str>,
    guard: &Guard,
) -> Result<Vec<Candidate>> {
    let mut client = Client::connect(path, guard)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let ids = if let Some(id) = pin {
        // Reuse an exact hook/CLI/channel ID without enumerating other threads.
        vec![Uuid::parse_str(id).map_err(|_| Error::Target)?]
    } else {
        loaded_ids(&mut client, guard, deadline)?
    };
    let mut options = Vec::new();
    for id in ids {
        if Instant::now() >= deadline {
            return Err(Error::Codex);
        }
        let id = id.to_string();
        let result = client.rpc(
            "thread/read",
            json!({"threadId":id,"includeTurns":false}),
            guard,
        )?;
        if let Some(item) = candidate(directory, &id, &result["thread"], title) {
            options.push(item);
        }
    }
    Ok(options)
}

pub(super) fn validate(target: &Target, guard: &Guard, name: Option<&str>) -> Result<()> {
    Client::connect(&socket()?, guard)?.state(target, guard, name)?;
    Ok(())
}

pub(super) fn ask(
    target: &Target,
    text: &str,
    image: Option<&Path>,
    guard: &Guard,
    inbox: &mut Inbox<'_>,
) -> Result<Reply> {
    run_turn(&socket()?, target, text, image, guard, inbox)
}

fn inputs(text: &str, image: Option<&Path>) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    if !text.is_empty() {
        items.push(json!({"type":"text","text":text}));
    }
    if let Some(path) = image {
        items.push(json!({"type":"localImage","path":path.to_str().ok_or(Error::Media)?}));
    }
    if items.is_empty() {
        return Err(Error::InvalidInput);
    }
    Ok(items)
}

#[cfg(test)]
fn ask_at(
    path: &Path,
    target: &Target,
    text: &str,
    image: Option<&Path>,
    guard: &Guard,
) -> Result<Reply> {
    run_turn(path, target, text, image, guard, &mut Inbox::default())
}

fn run_turn(
    path: &Path,
    target: &Target,
    text: &str,
    image: Option<&Path>,
    guard: &Guard,
    inbox: &mut Inbox<'_>,
) -> Result<Reply> {
    let mut c = Client::connect(path, guard)?;
    if !c.state(target, guard, None)? {
        return Err(Error::Busy);
    }
    let request = Uuid::new_v4().to_string();
    let start = c.rpc(
        "turn/start",
        json!({
            "threadId":target.thread, "clientUserMessageId":request,
            "input":inputs(text,image)?
        }),
        guard,
    )?;
    let turn = start["turn"]["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Codex)?;
    let deadline = Instant::now() + Duration::from_secs(1800);
    // The desktop owns the subscription and can start its next turn before
    // we collect ours. Only a completed turn with both IDs can be returned.
    let mut requests = vec![request];
    // turn/start can acknowledge before thread/read and the turn index
    // agree. Keep a burst in the inbox during this transition.
    let starting = Instant::now() + Duration::from_secs(2);
    let mut active = false;
    let mut wait = Duration::from_millis(600);
    while Instant::now() < deadline {
        let follow = inbox.wait(guard, wait)?;
        let idle = c.state(target, guard, None)?;
        active |= !idle;
        if follow && idle && !active && Instant::now() < starting {
            guard.sleep(Duration::from_millis(50))?;
            continue;
        }
        if follow && !idle {
            inbox.steer(guard, |text, image| {
                if c.blocked {
                    return Err(Error::Busy);
                }
                let id = Uuid::new_v4().to_string();
                // expectedTurnId is the atomic precondition. Never retry a failed steer
                // as a new turn or unconditionally inject it into the next task.
                let accepted = c
                    .rpc(
                        "turn/steer",
                        json!({
                            "threadId":target.thread,"expectedTurnId":turn,
                            "clientUserMessageId":id,"input":inputs(text,image)?
                        }),
                        guard,
                    )
                    .map_err(|_| Error::Unconfirmed)?;
                if accepted["turnId"] != turn {
                    return Err(Error::Unconfirmed);
                }
                requests.push(id);
                Ok(())
            })?;
            wait = Duration::from_millis(600);
            continue;
        }
        wait = (wait * 2).min(Duration::from_secs(3));
        let mut page = |cursor: Option<&str>, view: &str| {
            c.rpc(
                "thread/turns/list",
                json!({
                    "threadId": target.thread, "cursor": cursor, "limit": 1,
                    "sortDirection": "desc", "itemsView": view
                }),
                guard,
            )
        };
        let mut summary = page(None, if idle { "summary" } else { "notLoaded" })?;
        let latest = &summary["data"][0];
        if !idle && (latest["id"] == turn || latest["id"].is_null()) {
            continue;
        }
        if latest["id"] != turn {
            // One immediate follow-up only. Never scan the session history.
            let cursor = summary["nextCursor"].as_str().ok_or(Error::Unconfirmed)?;
            summary = page(Some(cursor), "summary")?;
        }
        let item = &summary["data"][0];
        if item["id"] == turn && item["status"] == "inProgress" {
            if follow {
                guard.sleep(Duration::from_millis(100))?;
            }
            continue;
        }
        let items = confirmed_items(item, turn, &requests)?;
        let paths = verify_inputs(&mut c, target, turn, &requests, guard)?;
        let (text, paths) = answer_parts(items, paths)?;
        let generated = path
            .parent()
            .and_then(Path::parent)
            .map(|home| home.join("generated_images").join(&target.thread));
        return Reply::collect(text, &target.directory, paths, generated.as_deref(), guard);
    }
    Err(Error::Unconfirmed)
}

// Summaries can omit all steers, including a local user's. Inspect only the
// completed turn, discard each page after verifying its IDs and image paths.
fn verify_inputs(
    c: &mut Client,
    target: &Target,
    turn: &str,
    requests: &[String],
    guard: &Guard,
) -> Result<Vec<PathBuf>> {
    let mut expected = requests.iter();
    let mut paths = Vec::new();
    let mut cursor = None::<String>;
    for _ in 0..32 {
        let page=c.rpc("thread/items/list",json!({
            "threadId":target.thread,"turnId":turn,"limit":32,"sortDirection":"asc","cursor":cursor
        }),guard).map_err(|_|Error::Unconfirmed)?;
        let items = page["data"].as_array().ok_or(Error::Unconfirmed)?;
        let entries = items
            .iter()
            .filter(|entry| entry["turnId"] == turn)
            .map(|entry| &entry["item"]);
        for message in entries.clone().filter(|i| i["type"] == "userMessage") {
            if !expected
                .next()
                .is_some_and(|id| message["clientId"] == id.as_str())
            {
                return Err(Error::Unconfirmed);
            }
        }
        paths.extend(generated_images(entries).into_iter().take(4 - paths.len()));
        if page["nextCursor"].is_null() {
            return if expected.next().is_none() {
                Ok(paths)
            } else {
                Err(Error::Unconfirmed)
            };
        }
        let next = page["nextCursor"].as_str().ok_or(Error::Unconfirmed)?;
        if items.is_empty() || cursor.as_deref() == Some(next) {
            break;
        }
        cursor = Some(next.to_owned());
    }
    Err(Error::Unconfirmed)
}

fn confirmed_items<'a>(turn: &'a Value, id: &str, requests: &[String]) -> Result<&'a [Value]> {
    if turn["id"] != id || turn["status"] != "completed" {
        return Err(Error::Unconfirmed);
    }
    let items = turn["items"].as_array().ok_or(Error::Unconfirmed)?;
    let mut users = items.iter().filter(|i| i["type"] == "userMessage");
    if !users.next().is_some_and(|i| {
        requests
            .first()
            .is_some_and(|r| i["clientId"] == r.as_str())
    }) || users.any(|i| !requests.iter().any(|r| i["clientId"] == r.as_str()))
    {
        return Err(Error::Unconfirmed);
    }
    Ok(items)
}

fn generated_images<'a>(items: impl Iterator<Item = &'a Value>) -> Vec<PathBuf> {
    items
        .filter(|i| i["type"] == "imageGeneration" && i["status"] == "completed")
        .filter_map(|i| i["savedPath"].as_str())
        .take(4)
        .map(PathBuf::from)
        .collect()
}

fn answer_parts(items: &[Value], generated: Vec<PathBuf>) -> Result<(String, Vec<PathBuf>)> {
    let text = items
        .iter()
        .rev()
        .find(|i| i["type"] == "agentMessage" && i["phase"] == "final_answer")
        .and_then(|i| i["text"].as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_default();
    if text.is_empty() && generated.is_empty() {
        return Err(Error::Unconfirmed);
    }
    Ok((text.to_owned(), generated))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn final_answer(turn: &Value, id: &str, request: &str) -> Result<(String, Vec<PathBuf>)> {
        let items = confirmed_items(turn, id, &[request.to_owned()])?;
        answer_parts(items, generated_images(items.iter()))
    }

    #[test]
    fn discovery_reads_only_loaded_metadata_including_fresh_tui_threads() {
        let tmp = tempfile::tempdir().unwrap();
        let socket = tmp.path().join("discovery.sock");
        let listener = uds_windows::UnixListener::bind(&socket).unwrap();
        let dir = tmp.path().to_owned();
        let ids = [
            Uuid::new_v4().to_string(),
            Uuid::new_v4().to_string(),
            Uuid::new_v4().to_string(),
        ];
        let expected = ids.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mut reads = 0;
            while reads < 3 {
                let request: Value =
                    serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                let params = &request["params"];
                let reply = match request["method"].as_str().unwrap() {
                    "initialize" => json!({}),
                    "initialized" => continue,
                    "thread/loaded/list" if params["cursor"].is_null() => {
                        json!({"data":[ids[0]],"nextCursor":"next"})
                    }
                    "thread/loaded/list" => {
                        assert_eq!(params["cursor"], "next");
                        json!({"data":[ids[1],ids[2]],"nextCursor":null})
                    }
                    "thread/read" => {
                        assert_eq!(params, &json!({"threadId":ids[reads],"includeTurns":false}));
                        let mut thread = json!({"id":ids[reads],"source":"vscode","originator":"codex-tui","cwd":dir,
                            "status":{"type":"idle"},"preview":"not a title","canAcceptDirectInput":true});
                        if reads == 1 {
                            thread["cwd"] = json!(dir.join("other"));
                        }
                        if reads == 2 {
                            thread["status"]["type"] = json!("active");
                            thread["name"] = json!("Second");
                        }
                        reads += 1;
                        json!({"thread":thread})
                    }
                    method => panic!("unexpected request {method}"),
                };
                ws.send(Message::text(
                    json!({"id":request["id"],"result":reply}).to_string(),
                ))
                .unwrap();
            }
        });
        let items = discover_at(&socket, tmp.path(), None, None, &Guard::default()).unwrap();
        server.join().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, expected[0]);
        assert_eq!(items[0].name, None);
        assert_eq!(items[1].id, expected[2]);
        assert_eq!(items[1].name.as_deref(), Some("Second"));
    }

    #[test]
    fn resumed_thread_needs_matching_native_title_and_a_live_local_project() {
        let tmp = tempfile::tempdir().unwrap();
        let launch = tmp.path().join("new");
        let original = tmp.path().join("original");
        std::fs::create_dir(&launch).unwrap();
        std::fs::create_dir(&original).unwrap();
        let mut thread = json!({"id":"resumed", "name":"回应问候","source":"vscode",
            "originator":"codex-tui","cwd":original,"status":{"type":"idle"},
            "canAcceptDirectInput":true});
        for name in [None, Some("different")] {
            assert!(candidate(&launch, "resumed", &thread, name).is_none());
        }
        let name = Some("回应问候");
        let item = candidate(&launch, "resumed", &thread, name).unwrap();
        assert_eq!(item.resumed_in.as_ref(), Some(&original));
        assert!(
            candidate(&original, "resumed", &thread, name)
                .unwrap()
                .resumed_in
                .is_none()
        );
        for (field, invalid) in [
            ("id", json!("other")),
            ("name", Value::Null),
            ("cwd", json!("relative")),
            ("cwd", json!(tmp.path().join("missing"))),
            ("cwd", json!(r"\\server\share\project")),
            ("parentThreadId", json!("parent")),
            ("attachedToThreadId", json!("owner")),
            ("canAcceptDirectInput", json!(false)),
            ("status", json!({"type":"notLoaded"})),
        ] {
            let saved = thread[field].take();
            thread[field] = invalid;
            assert!(
                candidate(&launch, "resumed", &thread, name).is_none(),
                "{field}"
            );
            thread[field] = saved;
        }
    }

    #[test]
    fn resume_rechecks_the_same_id_and_actual_directory_including_pinned_channels() {
        let tmp = tempfile::tempdir().unwrap();
        let socket = tmp.path().join("resume.sock");
        let listener = uds_windows::UnixListener::bind(&socket).unwrap();
        let launch = tmp.path().join("new");
        let cwd = tmp.path().to_owned();
        let thread = Uuid::new_v4().to_string();
        let expected = thread.clone();
        let server = std::thread::spawn(move || {
            for read in 0..3 {
                let (stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(6)))
                    .unwrap();
                let mut ws = tungstenite::accept(stream).unwrap();
                loop {
                    let req: Value =
                        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                    let method = req["method"].as_str().unwrap();
                    let result = match method {
                        "initialize" => json!({}),
                        "initialized" => continue,
                        "thread/read" => {
                            assert_eq!(
                                req["params"],
                                json!({"threadId":expected,"includeTurns":false})
                            );
                            let dir = if read == 2 {
                                cwd.join("changed")
                            } else {
                                cwd.clone()
                            };
                            json!({"thread":{"id":expected,"name":"resumed","source":"cli","cwd":dir,
                                "status":{"type":"active"},"canAcceptDirectInput":true}})
                        }
                        _ => panic!("unexpected call {method}"),
                    };
                    ws.send(Message::text(
                        json!({"id":req["id"],"result":result}).to_string(),
                    ))
                    .unwrap();
                    if method == "thread/read" {
                        break;
                    }
                }
            }
        });
        let guard = Guard::default();
        let name = Some("resumed");
        let mut items = discover_at(&socket, &launch, Some(&thread), name, &guard).unwrap();
        let item = items.pop().unwrap();
        let target = Target {
            thread: item.id,
            directory: item.resumed_in.unwrap(),
        };
        assert_eq!(target.thread, thread);
        assert_eq!(target.directory, tmp.path());
        let check = || {
            Client::connect(&socket, &guard)
                .unwrap()
                .state(&target, &guard, name)
        };
        assert!(matches!(check(), Ok(false)));
        assert!(matches!(check(), Err(Error::Target)));
        server.join().unwrap();
    }

    #[test]
    fn discovery_excludes_wrong_identity_history_children_and_non_interactive_clients() {
        let dir = std::env::current_dir().unwrap();
        let mut item = json!({"id":"current","cwd":dir,"source":"cli","status":{"type":"active"}});
        assert!(candidate(&dir, "current", &item, None).is_some());
        for (field, value) in [
            ("id", json!("other")),
            ("status", json!({"type":"notLoaded"})),
            ("parentThreadId", json!("parent")),
            ("attachedToThreadId", json!("owner")),
            ("source", json!("exec")),
            ("source", json!("vscode")),
            ("canAcceptDirectInput", json!(false)),
        ] {
            let saved = item[field].take();
            item[field] = value;
            assert!(candidate(&dir, "current", &item, None).is_none(), "{field}");
            item[field] = saved;
        }
    }

    #[test]
    fn image_task_round_trip_uses_only_the_matched_turn() {
        image_round_trip(None);
    }

    #[test]
    fn desktop_follow_up_cannot_displace_the_remote_reply() {
        image_round_trip(Some("active"));
        image_round_trip(Some("idle"));
    }

    fn image_round_trip(follow_up: Option<&'static str>) {
        use uds_windows::UnixListener;
        let tmp = tempfile::tempdir().unwrap();
        let socket = tmp.path().join("test.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let dir = tmp.path().to_path_buf();
        let source = dir.join("sample.png");
        image::RgbaImage::new(4, 3).save(&source).unwrap();
        let target = Target {
            directory: dir.clone(),
            thread: "thread".into(),
        };
        let incoming = super::super::media::incoming(&std::fs::read(&source).unwrap()).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mut client_id = Value::Null;
            loop {
                let request: Value =
                    serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                let params = &request["params"];
                let method = request["method"].as_str().unwrap();
                let response = match method {
                    "initialize" => json!({}),
                    "initialized" => continue,
                    "thread/read" => {
                        let status = if client_id.is_null() {
                            "idle"
                        } else {
                            follow_up.unwrap_or("idle")
                        };
                        json!({"thread":{"id":"thread","cwd":dir,"status":{"type":status}}})
                    }
                    "turn/start" => {
                        assert!(client_id.is_null(), "must not submit twice");
                        assert_eq!(params["threadId"], "thread");
                        client_id = params["clientUserMessageId"].clone();
                        assert_eq!(params["input"][0]["type"], "localImage");
                        let path = params["input"][0]["path"].as_str().unwrap();
                        assert_eq!(image::image_dimensions(path).unwrap(), (4, 3));
                        json!({"turn":{"id":"turn"}})
                    }
                    "thread/turns/list" if follow_up.is_some() && params["cursor"].is_null() => {
                        assert_eq!(params["limit"], 1);
                        if follow_up == Some("active") {
                            assert_eq!(params["itemsView"], "notLoaded");
                        }
                        json!({"nextCursor":"previous","data":[{"id":"desktop","items":[
                            {"type":"userMessage","clientId":"desktop-input"},
                            {"type":"agentMessage","phase":"final_answer","text":"local only"}]}]})
                    }
                    "thread/turns/list" => {
                        assert_eq!(params["cursor"].as_str(), follow_up.map(|_| "previous"));
                        assert_eq!(params["itemsView"], "summary");
                        json!({"data":[{"id":"turn","status":"completed","items":[
                        {"type":"userMessage","clientId":client_id},
                        {"type":"agentMessage","phase":"commentary","text":"unrelated"}]}]})
                    }
                    "thread/items/list" => {
                        assert_eq!(params["turnId"], "turn");
                        assert_eq!(params["threadId"], "thread");
                        json!({"data":[
                            {"turnId":"turn","item":{"type":"userMessage","clientId":client_id}},
                            {"turnId":"other","item":{"type":"imageGeneration","status":"completed","savedPath":"not-ours.png"}},
                            {"turnId":"turn","item":{"type":"imageGeneration","status":"completed","savedPath":source}}
                        ]})
                    }
                    _ => panic!("unexpected method"),
                };
                ws.send(Message::text(
                    json!({"id":request["id"],"result":response}).to_string(),
                ))
                .unwrap();
                if method == "thread/items/list" {
                    break;
                }
            }
        });
        let reply = ask_at(
            &socket,
            &target,
            "",
            Some(incoming.path()),
            &Guard::default(),
        )
        .unwrap();
        server.join().unwrap();
        assert!(reply.text.is_empty());
        assert_eq!(reply.attachments.len(), 1);
        assert_eq!(
            image::load_from_memory(&reply.attachments[0].data)
                .unwrap()
                .width(),
            4
        );
    }
    fn burst(socket: &Path, target: &Target) -> Result<Reply> {
        use super::super::{routing, tests::session};
        let routing = routing::Routing::default();
        routing.bind(
            &session("sample"),
            super::super::Target::Codex(target.clone()),
        );
        let guard = routing.current().unwrap().guard.clone();
        let (tx, mut inbox) = routing.test_inbox();
        for text in ["input 2", "input 3"] {
            tx.push(
                routing::now_ms() + 1,
                text,
                |_| Ok(None),
                |_, _| panic!("follow-up rejected"),
            )?;
        }
        run_turn(socket, target, "input 1", None, &guard, &mut inbox)
    }

    #[test]
    fn burst_steers_the_same_turn_and_rejects_unrelated_desktop_input() {
        for desktop in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let socket = tmp.path().join("test.sock");
            let listener = uds_windows::UnixListener::bind(&socket).unwrap();
            let target = Target {
                directory: tmp.path().to_owned(),
                thread: "thread".into(),
            };
            let dir = target.directory.clone();
            std::fs::write(dir.join("第九秒.html"), b"offline story").unwrap();
            let server = std::thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(6)))
                    .unwrap();
                let mut ws = tungstenite::accept(stream).unwrap();
                let mut ids = Vec::<Value>::new();
                loop {
                    let request: Value =
                        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                    let method = request["method"].as_str().unwrap();
                    let params = &request["params"];
                    let response = match method {
                        "initialize" => json!({}),
                        "initialized" => continue,
                        "thread/read" => {
                            let status = if ids.is_empty() || ids.len() == 3 {
                                "idle"
                            } else {
                                "active"
                            };
                            json!({"thread":{"id":"thread","cwd":dir,"status":{"type":status}}})
                        }
                        "turn/start" | "turn/steer" => {
                            assert_eq!(params["threadId"], "thread");
                            assert_eq!(
                                params["input"][0]["text"],
                                format!("input {}", ids.len() + 1)
                            );
                            assert!(!ids.contains(&params["clientUserMessageId"]));
                            ids.push(params["clientUserMessageId"].clone());
                            if ids.len() == 1 {
                                assert_eq!(method, "turn/start");
                                json!({"turn":{"id":"active-id"}})
                            } else {
                                assert_eq!(method, "turn/steer");
                                assert_eq!(params["expectedTurnId"], "active-id");
                                json!({"turnId":"active-id"})
                            }
                        }
                        "thread/turns/list" => {
                            json!({"data":[{"id":"active-id","status":"completed","items":[
                            {"type":"userMessage","clientId":ids[0]},
                            {"type":"agentMessage","phase":"final_answer","text":"📄 [第九秒.html](第九秒.html)\n\nall received"}]}]})
                        }
                        "thread/items/list" => {
                            assert_eq!(ids.len(), 3);
                            if desktop {
                                ids.push(json!("desktop"));
                            }
                            let data:Vec<_>=ids.iter().map(|id|json!({"turnId":"active-id","item":{"type":"userMessage","clientId":id}})).collect();
                            json!({"data":data})
                        }
                        _ => panic!("unexpected {method}"),
                    };
                    ws.send(Message::text(
                        json!({"id":request["id"],"result":response}).to_string(),
                    ))
                    .unwrap();
                    if method == "thread/items/list" {
                        break;
                    }
                }
            });
            let result = burst(&socket, &target);
            server.join().unwrap();
            if desktop {
                assert!(matches!(result, Err(Error::Unconfirmed)));
            } else {
                let reply = result.unwrap();
                assert_eq!(reply.text, "all received");
                assert_eq!(reply.attachments.len(), 1);
                assert_eq!(reply.attachments[0].name, "第九秒.html");
                assert_eq!(reply.attachments[0].data, b"offline story");
            }
        }
    }

    #[test]
    #[ignore = "requires isolated Codex app-server with a delayed local mock Responses endpoint"]
    fn isolated_steer() {
        let socket = socket().unwrap();
        assert!(
            socket
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .canonicalize()
                .unwrap()
                .starts_with(Path::new("output").canonicalize().unwrap())
        );
        let target = Target {
            directory: std::env::current_dir().unwrap(),
            thread: std::env::var("AI_TERMINAL_TEST_CODEX_THREAD").unwrap(),
        };
        assert_eq!(burst(&socket, &target).unwrap().text, "all received");
    }

    #[test]
    fn native_image_inputs_and_generated_images_are_turn_scoped() {
        let path = Path::new("received.png");
        assert_eq!(
            inputs("图", Some(path)).unwrap(),
            vec![
                json!({"type":"text","text":"图"}),
                json!({"type":"localImage","path":"received.png"})
            ]
        );
        assert_eq!(inputs("", Some(path)).unwrap().len(), 1);
        let t = json!({"id":"t","status":"completed","items":[
            {"type":"userMessage","clientId":"r"},
            {"type":"commandExecution","savedPath":"other.png"},
            {"type":"imageGeneration","status":"failed","savedPath":"bad.png"},
            {"type":"imageGeneration","status":"completed","savedPath":"ok.png"}]});
        assert_eq!(
            final_answer(&t, "t", "r").unwrap().1,
            vec![PathBuf::from("ok.png")]
        );
        assert!(final_answer(&t, "t", "other").is_err());
    }

    #[test]
    fn exact_turn_and_message_only() {
        let mut t = json!({"id":"t","status":"completed","items":[
            {"type":"userMessage","clientId":"r"},
            {"type":"agentMessage","phase":"commentary","text":"private"},
            {"type":"commandExecution","text":"secret"}]});
        assert!(final_answer(&t, "t", "r").is_err());
        t["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"agentMessage","phase":"final_answer","text":"valid"}));
        assert_eq!(final_answer(&t, "t", "r").unwrap().0, "valid");
        assert!(final_answer(&t, "other", "r").is_err());
        assert!(final_answer(&t, "t", "somebody").is_err());
        t["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"userMessage","clientId":"other"}));
        assert!(final_answer(&t, "t", "r").is_err());
    }

    #[test]
    #[ignore = "requires an isolated Codex app server with a local mock Responses endpoint"]
    fn isolated_live_thread() {
        let path = PathBuf::from(std::env::var_os("AI_TERMINAL_TEST_CODEX_DIR").unwrap());
        assert!(
            path.canonicalize()
                .unwrap()
                .starts_with(Path::new("output").canonicalize().unwrap())
        );
        let socket = path.join("app-server-control/app-server-control.sock");
        let target = Target {
            directory: path,
            thread: std::env::var("AI_TERMINAL_TEST_CODEX_THREAD").unwrap(),
        };
        let guard = Guard::default();
        let wrong = Target {
            directory: target.directory.join("other"),
            thread: target.thread.clone(),
        };
        assert!(matches!(
            ask_at(&socket, &wrong, "must-not-send", None, &guard),
            Err(Error::Target)
        ));
        super::super::ilink::exercise_exchange(|text| {
            ask_at(&socket, &target, text, None, &guard).map(|r| r.text)
        });
    }
}
