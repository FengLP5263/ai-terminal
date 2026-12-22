//! Opt-in delivery to the existing foreground Agent in the pinned PTY.
//! Only accepted lifecycle events advance a submitted turn. Editor snapshots
//! verify input. Remote messages carry no transport tags or model instructions.
use super::{
    Activity, Agent, Duration, Error, Guard, Instant, Result, Session, Stage, SyncSender, Worker,
    mpsc,
};
use ai_terminal::{
    bridge::{Bridge, reply::Pending},
    pasted_images::composer_matches,
    status::HookEvent,
};
use egui_term::{BackendCommand, TerminalMode};

const POLL: Duration = Duration::from_millis(100);
const RENDER: Duration = Duration::from_secs(3);
const MAX_TURN: Duration = Duration::from_secs(15 * 60);

pub(super) fn connected(s: &Session) -> bool {
    let agent = s.display_agent();
    let tracked = if s.spec.agent.is_shell() {
        s.invocation.is_some() && s.agent_process.as_ref().is_some_and(|p| !p.exited())
    } else {
        s.spec.agent == agent
    };
    tracked
        && s.backend.is_some()
        && !matches!(s.status.activity, Activity::Unknown | Activity::Exited)
        && match agent {
            Agent::Kimi => s.status.native_lifecycle,
            Agent::Claude | Agent::Qoder | Agent::QoderCn | Agent::Trae | Agent::ZCode => {
                s.status.last_event.is_some() && s.status.session_id.is_some()
            }
            _ => false,
        }
}

pub(super) struct Request {
    text: String,
    created: Instant,
    result: SyncSender<Result<String>>,
}

pub(super) fn ask(worker: &Worker, guard: &Guard, text: &str) -> Result<String> {
    let text = literal(text)?;
    let (result, response) = mpsc::sync_channel(1);
    worker.update(Stage::Message(
        guard.clone(),
        Request {
            text,
            created: Instant::now(),
            result,
        },
    ))?;
    // Revoking the connection drops the pending request and wakes this receiver.
    let answer = response.recv().map_err(|_| Error::Stopped)?;
    worker.guard.check()?;
    answer
}

fn literal(text: &str) -> Result<String> {
    let text = text.trim();
    let unsafe_char = |c: char| {
        (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if text.is_empty()
        || text.len() > 2048
        || text.starts_with(['/', '!', '>'])
        || text.chars().any(unsafe_char)
    {
        return Err(Error::InvalidInput);
    }
    // A pasted message never contains a submit key or a VT sequence.
    Ok(text.replace("\r\n", "\n").replace(['\r', '\n', '\t'], " "))
}

#[derive(PartialEq)]
enum Phase {
    Ready,
    Pasted,
    Submitted,
    Running,
    Complete,
    Aborted,
}

pub(super) struct Turn {
    request: Request,
    kimi: bool,
    input_revision: Option<u64>,
    previous_turn: Option<u64>,
    pending: Option<Pending>,
    answer: Option<String>,
    phase: Phase,
    deadline: Instant,
    check_at: Instant,
}

impl Turn {
    pub(super) fn new(request: Request, agent: Agent) -> Self {
        let now = Instant::now();
        Self {
            deadline: request.created + RENDER,
            request,
            kimi: agent == Agent::Kimi,
            input_revision: None,
            previous_turn: None,
            pending: None,
            answer: None,
            phase: Phase::Ready,
            check_at: now,
        }
    }

    pub(super) fn awaiting_start(&self) -> bool {
        self.phase == Phase::Submitted
    }

    pub(super) fn hook(&mut self, activity: Activity, event: &HookEvent) {
        let prompt = event.name == "UserPromptSubmit";
        if prompt
            && !self
                .pending
                .as_ref()
                .is_some_and(|p| p.matches_prompt(&event.event_id))
        {
            self.phase = Phase::Aborted;
            return;
        }
        if self.phase == Phase::Running && event.name == "Stop" {
            self.answer = self.pending.take().and_then(|p| p.take(&event.event_id));
        }
        self.observe(activity, prompt);
    }

    pub(super) fn observe(&mut self, activity: Activity, prompt: bool) {
        use Phase::*;
        match (&self.phase, activity) {
            (Submitted, Activity::Working) if prompt => {
                self.phase = Running;
                self.deadline = Instant::now() + MAX_TURN;
            }
            (Running, Activity::Completed) => {
                self.phase = Complete;
                self.deadline = Instant::now() + RENDER;
                // Kimi may flush its final paint just after Done. Take one
                // bounded snapshot after that paint, never poll history.
                self.check_at = Instant::now()
                    + if self.kimi {
                        Duration::from_millis(200)
                    } else {
                        Duration::ZERO
                    };
            }
            (Complete, Activity::Idle | Activity::Completed) => {}
            (Ready | Pasted, _)
            | (_, Activity::Failed | Activity::Exited | Activity::Idle)
            | (Complete, _) => self.phase = Aborted,
            _ if prompt => self.phase = Aborted,
            _ => {}
        }
    }

    pub(super) fn finish(&self, result: Result<String>) {
        let _ = self.request.result.try_send(result);
    }

    pub(super) fn advance(
        &mut self,
        s: &mut Session,
        ctx: &egui::Context,
        bridge: Option<&Bridge>,
    ) -> Option<Result<String>> {
        use Phase::*;
        let now = Instant::now();
        if !connected(s) {
            return Some(Err(Error::Target));
        }
        // After the hook agent starts, its prompt/stop IDs identify the turn.
        // Kimi has no turn ID in OSC 7501, so check every input until Done.
        let changed = (self.kimi || matches!(self.phase, Ready | Pasted | Submitted))
            && self
                .input_revision
                .is_some_and(|rev| s.backend.as_ref().is_none_or(|b| b.input_revision() != rev));
        if changed || self.phase == Aborted || now >= self.deadline {
            return Some(Err(match self.phase {
                Ready => Error::Draft,
                Pasted => Error::PasteMismatch,
                _ => Error::Unconfirmed,
            }));
        }
        if matches!(self.phase, Submitted | Running) {
            ctx.request_repaint_after(self.deadline - now);
            return None;
        }
        if now < self.check_at {
            ctx.request_repaint_after(self.check_at - now);
            return None;
        }
        let agent = s.display_agent();
        let backend = s.backend.as_mut()?;
        if self.phase == Complete {
            if !self.kimi {
                return Some(self.answer.take().ok_or(Error::Unconfirmed));
            }
            let rows = backend.recent_rows();
            let result = kimi::reply(&rows, &self.request.text, self.previous_turn);
            return Some(result.ok_or(Error::Unconfirmed));
        }
        if !matches!(s.status.activity, Activity::Idle | Activity::Completed) {
            return Some(Err(Error::Busy));
        }
        if !self.kimi && bridge.is_none() {
            return Some(Err(Error::Target));
        }
        let revision = backend.input_revision();
        let view = backend.sync();
        let can_paste = view.terminal_mode.contains(TerminalMode::BRACKETED_PASTE);
        if self.phase == Ready {
            if view.display_offset != 0 {
                return Some(Err(Error::Scrolled));
            }
            if view.selectable_range.is_some() {
                return Some(Err(Error::Selection));
            }
            if !can_paste {
                return Some(Err(Error::PasteUnavailable));
            }
            if !composer_matches(agent, view, "") {
                // Ink can redraw its footer and prompt in separate PTY reads.
                // Wait for a complete frame, never for an edit by the user.
                self.input_revision = Some(revision);
                self.check_at = now + POLL;
                ctx.request_repaint_after(POLL);
                return None;
            }
            let paste = format!("\x1b[200~{}\x1b[201~", self.request.text);
            backend.process_command(BackendCommand::Write(paste.into_bytes()));
            self.input_revision = Some(backend.input_revision());
            self.phase = Pasted;
            self.deadline = now + RENDER;
        } else if !can_paste || view.display_offset != 0 {
            return Some(Err(Error::PasteMismatch));
        } else if composer_matches(agent, view, &self.request.text) {
            if self.kimi {
                self.previous_turn = kimi::last_turn(&backend.recent_rows());
            } else {
                self.pending = bridge.and_then(|bridge| {
                    bridge.expect_reply(
                        &s.spec.id,
                        &s.generation,
                        s.invocation.as_deref(),
                        s.status.session_id.as_deref()?,
                        &self.request.text,
                    )
                });
                if self.pending.is_none() {
                    return Some(Err(Error::PasteMismatch));
                }
            }
            backend.process_command(BackendCommand::Write(vec![b'\r']));
            self.input_revision = Some(backend.input_revision());
            if !self.kimi {
                self.request.text = String::new();
            }
            self.phase = Submitted;
            self.deadline = now + Duration::from_secs(30);
            ctx.request_repaint_after(self.deadline - now);
            return None;
        }
        self.check_at = now + POLL;
        ctx.request_repaint_after(POLL);
        None
    }
}

#[path = "kimi.rs"]
mod kimi;

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
