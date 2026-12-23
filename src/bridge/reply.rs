//! A transient, opt-in side channel. HookEvent and its queue stay metadata-only.
//! Only the owner of Pending can consume a result, after accepting both events.
use crate::{control::actions::fingerprint, status::HookEvent};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{Arc, Mutex, Weak},
};

const LIMIT: usize = 64 * 1024;
const VERIFY: &[u8; 3] = b"ASK";
const RESULT: &[u8; 3] = b"TXT";

#[derive(Clone, Default)]
pub(super) struct Replies(Arc<Mutex<Weak<Exchange>>>);

pub struct Pending(Arc<Exchange>);

struct Exchange {
    local_id: String,
    generation: String,
    invocation: Option<String>,
    session: String,
    digest: Vec<u8>,
    state: Mutex<State>,
    follow: Mutex<std::collections::VecDeque<Vec<u8>>>,
}

enum State {
    Armed,
    Started {
        prompt: String,
        turn: Option<String>,
    },
    Done {
        prompt: String,
        stop: String,
        text: Option<String>,
    },
    Closed,
}

impl super::Bridge {
    pub fn expect_reply(
        &self,
        local_id: &str,
        generation: &str,
        invocation: Option<&str>,
        session: &str,
        prompt: &str,
    ) -> Option<Pending> {
        if session.is_empty() || generation.is_empty() || prompt.is_empty() {
            return None;
        }
        let pending = Pending(Arc::new(Exchange {
            local_id: local_id.into(),
            generation: generation.into(),
            invocation: invocation.map(str::to_owned),
            session: session.into(),
            digest: fingerprint(prompt.as_bytes()).ok()?,
            state: Mutex::new(State::Armed),
            follow: Default::default(),
        }));
        *self.replies.0.lock().ok()? = Arc::downgrade(&pending.0);
        Some(pending)
    }
}

impl Pending {
    pub fn expect_follow_up(&self, text: &str) -> bool {
        let Ok(digest) = fingerprint(text.as_bytes()) else {
            return false;
        };
        let Ok(state) = self.0.state.lock() else {
            return false;
        };
        if !matches!(*state, State::Started { .. }) {
            return false;
        }
        let Ok(mut queue) = self.0.follow.lock() else {
            return false;
        };
        if queue.len() >= 128 {
            return false;
        }
        queue.push_back(digest);
        true
    }

    pub fn matches_prompt(&self, id: &str) -> bool {
        self.0.state.lock().is_ok_and(|state| {
            matches!(&*state, State::Started { prompt, .. } | State::Done { prompt, .. } if prompt == id)
        })
    }

    pub fn take(self, id: &str) -> Option<String> {
        let mut state = self.0.state.lock().ok()?;
        match std::mem::replace(&mut *state, State::Closed) {
            State::Done { stop, text, .. } if stop == id => text,
            _ => None,
        }
    }
}

impl Replies {
    pub(super) fn receive(
        &self,
        stream: &mut TcpStream,
        key: &str,
        event: &HookEvent,
        capable: bool,
    ) -> io::Result<()> {
        if !matches!(
            event.name.as_str(),
            "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt" | "SessionEnd"
        ) {
            return Ok(());
        }
        let Some(slot) = self.0.lock().ok().and_then(|weak| weak.upgrade()) else {
            return Ok(());
        };
        if event.local_id != slot.local_id
            || event.generation != slot.generation
            || event.invocation != slot.invocation
            || event.session_id != slot.session
        {
            return Ok(());
        }
        // The listener is serial. Never hold a lock across socket I/O. Treat
        // missing data and partial exchanges as a permanent cancellation.
        let (action, digest) = {
            let Ok(mut state) = slot.state.lock() else {
                return Ok(());
            };
            match (&*state, event.name.as_str()) {
                (
                    State::Started { prompt, .. } | State::Done { prompt, .. },
                    "UserPromptSubmit",
                ) if prompt == &event.event_id => return Ok(()),
                (State::Done { .. }, _) | (State::Closed, _) => return Ok(()),
                (State::Armed, "UserPromptSubmit") if capable => (None, slot.digest.clone()),
                (State::Started { .. }, "UserPromptSubmit") if capable => {
                    let Some(digest) = slot.follow.lock().ok().and_then(|mut q| q.pop_front())
                    else {
                        *state = State::Closed;
                        return Ok(());
                    };
                    (None, digest)
                }
                (State::Started { prompt, turn }, "Stop") if capable && turn == &event.turn_id => {
                    (Some(prompt.clone()), Vec::new())
                }
                _ => {
                    *state = State::Closed;
                    return Ok(());
                }
            }
        };
        // The UI may still be consuming UserPromptSubmit while Stop arrives.
        // Keep the verified prompt visible until the body is fully received.
        let result = Self::exchange(stream, key, event, &digest, action);
        let Ok(mut state) = slot.state.lock() else {
            return Ok(());
        };
        match result {
            Ok(next) => *state = next,
            Err(error) => {
                *state = State::Closed;
                return Err(error);
            }
        }
        Ok(())
    }

    fn exchange(
        stream: &mut TcpStream,
        key: &str,
        event: &HookEvent,
        digest: &[u8],
        action: Option<String>,
    ) -> io::Result<State> {
        let next = if let Some(prompt) = action {
            stream.write_all(RESULT)?;
            stream.write_all(key.as_bytes())?;
            let mut length = [0; 4];
            stream.read_exact(&mut length)?;
            let len = u32::from_le_bytes(length) as usize;
            if len > LIMIT {
                return Err(io::Error::other("oversized reply"));
            }
            let mut bytes = vec![0; len];
            stream.read_exact(&mut bytes)?;
            let text = String::from_utf8(bytes)
                .ok()
                .filter(|s| !s.trim().is_empty());
            State::Done {
                prompt,
                stop: event.event_id.clone(),
                text,
            }
        } else {
            stream.write_all(VERIFY)?;
            stream.write_all(key.as_bytes())?;
            stream.write_all(digest)?;
            let mut verified = [0];
            stream.read_exact(&mut verified)?;
            if verified == [1] {
                State::Started {
                    prompt: event.event_id.clone(),
                    turn: event.turn_id.clone(),
                }
            } else {
                State::Closed
            }
        };
        Ok(next)
    }
}

// The status token goes to the listener. This independent secret only flows
// in reverse, so a reused loopback port cannot request assistant messages.
pub(super) fn respond(
    stream: &mut TcpStream,
    key: &str,
    input: &Value,
    request: &[u8; 3],
) -> io::Result<()> {
    let mut proof = [0; 32];
    stream.read_exact(&mut proof)?;
    if proof != key.as_bytes() {
        return Err(io::Error::other("unknown reply receiver"));
    }
    match (request, input["hook_event_name"].as_str()) {
        (VERIFY, Some("UserPromptSubmit")) => {
            let mut expected = [0; 32];
            stream.read_exact(&mut expected)?;
            let matched = input["prompt"]
                .as_str()
                .and_then(|s| fingerprint(s.as_bytes()).ok())
                .is_some_and(|digest| digest == expected);
            stream.write_all(&[u8::from(matched)])
        }
        (RESULT, Some("Stop")) => {
            let text = input["last_assistant_message"]
                .as_str()
                .or_else(|| input["response_text"].as_str())
                .filter(|s| s.len() <= LIMIT)
                .unwrap_or_default();
            stream.write_all(&(text.len() as u32).to_le_bytes())?;
            stream.write_all(text.as_bytes())
        }
        _ => Err(io::Error::other("unexpected reply request")),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::bridge::{Bridge, send_inner};
    use serde_json::json;

    const QUESTION: &str = "offline";
    fn arm(bridge: &Bridge) -> Pending {
        bridge
            .expect_reply("local", "launch", Some("call"), "bound", QUESTION)
            .unwrap()
    }

    fn emit(bridge: &Bridge, id: &str, name: &str, turn: Option<&str>, body: Value) {
        let mut input = body;
        input["hook_event_name"] = json!(name);
        let event: HookEvent = serde_json::from_value(json!({
            "event_id":id, "name":name, "local_id":"local", "generation":"launch",
            "invocation":"call", "session_id":"bound", "turn_id":turn,"background_running":false
        }))
        .unwrap();
        send_inner(
            &bridge.endpoint,
            &bridge.token,
            event,
            Some((&bridge.reply_key, &input)),
        )
        .unwrap();
        let metadata = bridge
            .receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert_eq!(metadata.event_id, id);
        let wire = serde_json::to_string(&metadata).unwrap();
        assert!(!wire.contains("offline") && !wire.contains("private"));
    }
    fn start(bridge: &Bridge, turn: Option<&str>) {
        emit(
            bridge,
            "phone",
            "UserPromptSubmit",
            turn,
            json!({"prompt":QUESTION}),
        );
    }
    fn stop(bridge: &Bridge, turn: Option<&str>) {
        emit(
            bridge,
            "end",
            "Stop",
            turn,
            json!({"last_assistant_message":"private"}),
        );
    }

    #[test]
    fn other_prompts_and_interrupted_turns_cannot_supply_a_reply() {
        let bridge = Bridge::start(Arc::new(|| {})).unwrap();
        for turn in [None, Some("first")] {
            for first in [true, false] {
                let pending = arm(&bridge);
                if first {
                    start(&bridge, turn);
                }
                emit(
                    &bridge,
                    "desktop",
                    "UserPromptSubmit",
                    turn,
                    json!({"prompt":"desktop question"}),
                );
                stop(&bridge, turn);
                assert!(!pending.matches_prompt("desktop"));
                assert!(pending.take("end").is_none());
            }
            for name in ["StopFailure", "Interrupt", "SessionEnd"] {
                let pending = arm(&bridge);
                start(&bridge, turn);
                emit(
                    &bridge,
                    "cancel",
                    name,
                    turn,
                    json!({"last_assistant_message":"error"}),
                );
                stop(&bridge, turn);
                assert!(pending.take("end").is_none());
            }
            let pending = arm(&bridge);
            stop(&bridge, turn);
            assert!(pending.take("end").is_none());
        }
    }

    #[test]
    fn verified_prompt_stays_visible_while_stop_body_is_in_flight() {
        let bridge = Bridge::start(Arc::new(|| {})).unwrap();
        let pending = arm(&bridge);
        start(&bridge, Some("current"));
        let mut stream = TcpStream::connect(&bridge.endpoint).unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let envelope = json!({
            "token": bridge.token, "reply_capable": true,
            "event": {
                "event_id":"end", "name":"Stop", "local_id":"local", "generation":"launch",
                "invocation":"call", "session_id":"bound", "turn_id":"current","background_running":false
            }
        });
        writeln!(stream, "{envelope}").unwrap();
        let mut request = [0; 3];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request, RESULT);
        // Simulate the UI consuming the queued submit event before the helper
        // has finished sending its reply. No sleeps or timing assumptions.
        assert!(pending.matches_prompt("phone"));
        assert!(!pending.matches_prompt("other"));
        let body = json!({"hook_event_name":"Stop","last_assistant_message":"private"});
        respond(&mut stream, &bridge.reply_key, &body, &request).unwrap();
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"OK\n");
        assert_eq!(pending.take("end").as_deref(), Some("private"));
    }

    #[test]
    fn matching_prompt_and_exact_accepted_stop_are_both_required() {
        let bridge = Bridge::start(Arc::new(|| {})).unwrap();
        for mismatch in [None, Some("stale")] {
            let pending = arm(&bridge);
            start(&bridge, Some("current"));
            stop(&bridge, mismatch);
            assert!(pending.take("end").is_none());
        }
        for value in [
            Value::Null,
            json!({"details":{"message":"secret"}}),
            json!({"last_assistant_message":"  "}),
            json!({"last_assistant_message":"x".repeat(LIMIT+1)}),
        ] {
            let pending = arm(&bridge);
            start(&bridge, None);
            emit(&bridge, "end", "Stop", None, value);
            assert!(pending.take("end").is_none());
        }
        let pending = arm(&bridge);
        start(&bridge, None);
        stop(&bridge, None);
        assert!(pending.take("another-stop").is_none());
        let pending = arm(&bridge);
        start(&bridge, None);
        start(&bridge, None); // metadata retry
        emit(
            &bridge,
            "end",
            "Stop",
            None,
            json!({"response_text":"offline answer"}),
        );
        stop(&bridge, None);
        assert!(pending.matches_prompt("phone"));
        assert!(!pending.matches_prompt("desktop"));
        assert_eq!(pending.take("end").as_deref(), Some("offline answer"));
    }

    // An incorrect reverse key causes an exchange to fail. Successful delivery
    // with it proves a metadata-only sender was never asked for a body.
    #[test]
    fn no_body_requested_outside_the_bound_turn_even_with_a_live_link() {
        let mut bridge = Bridge::start(Arc::new(|| {})).unwrap();
        let key = std::mem::replace(&mut bridge.reply_key, "0".repeat(32));
        start(&bridge, None);
        stop(&bridge, None);
        for binding in [
            ("other", "launch", Some("call"), "bound"),
            ("local", "previous", Some("call"), "bound"),
            ("local", "launch", None, "bound"),
            ("local", "launch", Some("call"), "elsewhere"),
        ] {
            let pending = bridge
                .expect_reply(binding.0, binding.1, binding.2, binding.3, QUESTION)
                .unwrap();
            start(&bridge, None);
            stop(&bridge, None);
            assert!(pending.take("end").is_none());
        }
        bridge.reply_key = key;
        let pending = arm(&bridge);
        start(&bridge, None);
        assert!(pending.matches_prompt("phone"));
        drop(pending);
        bridge.reply_key = "0".repeat(32);
        stop(&bridge, None);
    }
}
