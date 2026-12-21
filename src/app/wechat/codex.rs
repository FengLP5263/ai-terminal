//! Talk only to the existing, local Codex app-server. Never start/resume a
//! thread or write into the PTY (which might already be back in a shell).
use super::{Error, Guard, Result};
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

pub(super) fn ask(target: &Target, text: &str, guard: &Guard) -> Result<String> {
    ask_at(&socket()?, target, text, guard)
}

fn ask_at(path: &Path, target: &Target, text: &str, guard: &Guard) -> Result<String> {
    let mut c = Client::connect(path, guard)?;
    if !c.state(target, guard)? {
        return Err(Error::Busy);
    }
    let request = Uuid::new_v4().to_string();
    let start = c.rpc(
        "turn/start",
        json!({
            "threadId":target.thread, "clientUserMessageId":request,
            "input":[{"type":"text","text":text}]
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
        return final_answer(item, turn, &request);
    }
    Err(Error::Unconfirmed)
}

fn final_answer(turn: &Value, id: &str, request: &str) -> Result<String> {
    if turn["id"] != id || turn["status"] != "completed" {
        return Err(Error::Unconfirmed);
    }
    let items = turn["items"].as_array().ok_or(Error::Unconfirmed)?;
    let mut users = items.iter().filter(|i| i["type"] == "userMessage");
    if !users.next().is_some_and(|i| i["clientId"] == request) || users.next().is_some() {
        return Err(Error::Unconfirmed);
    }
    items
        .iter()
        .rev()
        .find(|i| i["type"] == "agentMessage" && i["phase"] == "final_answer")
        .and_then(|i| i["text"].as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .ok_or(Error::Unconfirmed)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(final_answer(&t, "t", "r").unwrap(), "valid");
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
            ask_at(&socket, &wrong, "must-not-send", &guard),
            Err(Error::Target)
        ));
        super::super::ilink::exercise_exchange(|text| ask_at(&socket, &target, text, &guard));
    }
}
