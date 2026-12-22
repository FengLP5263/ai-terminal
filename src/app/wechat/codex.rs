//! Talk only to the existing, local Codex app-server. Never start/resume a
//! thread or write into the PTY (which might already be back in a shell).
use super::{Error, Guard, Result, media::Reply};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::client_with_config, protocol::WebSocketConfig};
use uds_windows::UnixStream;
use uuid::Uuid;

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
        let mut client = Self { ws, seq: 0 };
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

    fn state(&mut self, target: &Target, guard: &Guard) -> Result<bool> {
        let result = self.rpc(
            "thread/read",
            json!({"threadId":target.thread,"includeTurns":false}),
            guard,
        )?;
        let thread = &result["thread"];
        let cwd = thread["cwd"].as_str().ok_or(Error::Target)?;
        if thread["id"] != target.thread || !same_directory(&target.directory, Path::new(cwd)) {
            return Err(Error::Target);
        }
        match thread["status"]["type"].as_str() {
            Some("idle") => Ok(true),
            Some("active") => Ok(false),
            _ => Err(Error::Target),
        }
    }
}

fn same_directory(a: &Path, b: &Path) -> bool {
    a.is_absolute()
        && b.is_absolute()
        && (a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x),Ok(y)) if x==y))
}

pub(super) fn validate(target: &Target, guard: &Guard) -> Result<()> {
    Client::connect(&socket()?, guard)?.state(target, guard)?;
    Ok(())
}

pub(super) fn ask(
    target: &Target,
    text: &str,
    image: Option<&Path>,
    guard: &Guard,
) -> Result<Reply> {
    ask_at(&socket()?, target, text, image, guard)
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

fn ask_at(
    path: &Path,
    target: &Target,
    text: &str,
    image: Option<&Path>,
    guard: &Guard,
) -> Result<Reply> {
    let mut c = Client::connect(path, guard)?;
    if !c.state(target, guard)? {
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
    // A second client does not own the TUI's subscription. Read only the
    // latest summary when idle, never subscribe to unrelated conversations.
    let mut wait = Duration::from_millis(600);
    while Instant::now() < deadline {
        guard.sleep(wait)?;
        wait = (wait * 2).min(Duration::from_secs(3));
        if !c.state(target, guard)? {
            continue;
        }
        let summary = c.rpc(
            "thread/turns/list",
            json!({
                "threadId":target.thread, "limit":1,"sortDirection":"desc","itemsView":"summary"
            }),
            guard,
        )?;
        let item = &summary["data"][0];
        if item["id"] == turn && item["status"] == "inProgress" {
            continue;
        }
        // A summary may omit imageGeneration entirely. Only after proving
        // ownership may we look for image metadata on this exact turn.
        let items = confirmed_items(item, turn, &request)?;
        let mut paths = generated_images(items.iter());
        if paths.is_empty() {
            let page = c.rpc(
                "thread/items/list",
                json!({
                    "threadId":target.thread,"turnId":turn,"limit":12,"sortDirection":"desc"
                }),
                guard,
            );
            guard.check()?;
            // Older servers may not expose this method. Keep a verified text answer.
            if let Ok(page) = page
                && let Some(entries) = page["data"].as_array()
            {
                paths = generated_images(
                    entries
                        .iter()
                        .filter(|entry| entry["turnId"] == turn)
                        .map(|entry| &entry["item"]),
                );
                paths.reverse();
            }
        }
        let (text, paths) = answer_parts(items, paths)?;
        let generated = path
            .parent()
            .and_then(Path::parent)
            .map(|home| home.join("generated_images").join(&target.thread));
        return Reply::collect(text, &target.directory, paths, generated.as_deref(), guard);
    }
    Err(Error::Unconfirmed)
}

fn confirmed_items<'a>(turn: &'a Value, id: &str, request: &str) -> Result<&'a [Value]> {
    if turn["id"] != id || turn["status"] != "completed" {
        return Err(Error::Unconfirmed);
    }
    let items = turn["items"].as_array().ok_or(Error::Unconfirmed)?;
    let mut users = items.iter().filter(|i| i["type"] == "userMessage");
    if !users.next().is_some_and(|i| i["clientId"] == request) || users.next().is_some() {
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
        let items = confirmed_items(turn, id, request)?;
        answer_parts(items, generated_images(items.iter()))
    }

    #[test]
    fn image_task_round_trip_uses_only_the_matched_turn() {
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
                        json!({"thread":{"id":"thread","cwd":dir,"status":{"type":"idle"}}})
                    }
                    "turn/start" => {
                        client_id = params["clientUserMessageId"].clone();
                        assert_eq!(params["input"][0]["type"], "localImage");
                        let path = params["input"][0]["path"].as_str().unwrap();
                        assert_eq!(image::image_dimensions(path).unwrap(), (4, 3));
                        json!({"turn":{"id":"turn"}})
                    }
                    "thread/turns/list" => {
                        json!({"data":[{"id":"turn","status":"completed","items":[
                        {"type":"userMessage","clientId":client_id},
                        {"type":"agentMessage","phase":"commentary","text":"unrelated"}]}]})
                    }
                    "thread/items/list" => {
                        assert_eq!(params["turnId"], "turn");
                        assert_eq!(params["threadId"], "thread");
                        json!({"data":[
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
