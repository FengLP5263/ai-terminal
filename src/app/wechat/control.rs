use super::*;
use ai_terminal::control::{ApiError, ApiResult, ImCommand};
use serde_json::{Value, json};

impl Gateway {
    pub(in crate::app) fn control(
        &mut self,
        cmd: &ImCommand,
        session: Option<&Session>,
        ctx: &egui::Context,
    ) -> ApiResult<Value> {
        let channel = match cmd {
            ImCommand::Status => {
                let channels = Channel::ALL.map(|channel| {
                    let chat = &self.channels[Self::index(channel)];
                    let route = chat.routing.current();
                    let state = match chat.stage {
                        Stage::Setup => "disconnected",
                        Stage::Failed(_) => "failed",
                        _ if !chat.online() => "pairing",
                        _ if chat.pending.is_some() => "validating",
                        _ if route.is_none() => "paused",
                        Stage::Working => "working",
                        _ => "forwarding",
                    };
                    json!({"channel":channel,"state":state,"connected":chat.online(),
                        "session_id":route.map(|r|r.binding.id.clone())})
                });
                return Ok(
                    json!({"channels":channels,"media":["image","file","voice","video"],"max_attachment_bytes":media::MAX_ATTACHMENT,"max_image_bytes":media::MAX_IMAGE}),
                );
            }
            ImCommand::Attachment { path } => {
                let marker = media::marker(path).ok_or_else(|| {
                    ApiError::new(
                        "invalid_argument",
                        "Use a supported project-relative attachment path",
                    )
                })?;
                return Ok(json!({"markdown":marker,"sent":false}));
            }
            ImCommand::Connect { channel }
            | ImCommand::Route { channel, .. }
            | ImCommand::Pause { channel }
            | ImCommand::Disconnect { channel } => *channel,
        };
        let i = Self::index(channel);
        let result = match cmd {
            ImCommand::Connect { .. } => {
                self.manage(channel);
                "dialog_open"
            }
            ImCommand::Route { thread, .. } => {
                if !self.channels[i].online() {
                    return Err(ApiError::new("not_connected", "Pair the channel first"));
                }
                let s = session
                    .ok_or_else(|| ApiError::new("not_found", "Choose a running Agent session"))?;
                let binding = Binding::new(s);
                if !binding.ready(s) {
                    return Err(ApiError::new(
                        "not_ready",
                        "Agent is not running or not connected",
                    ));
                }
                let other = &self.channels[1 - i];
                if other
                    .routing
                    .current()
                    .is_some_and(|r| r.binding.id == binding.id)
                    || other
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.binding.id == binding.id)
                {
                    return Err(ApiError::new(
                        "busy",
                        "Session is routed to another channel",
                    ));
                }
                if let Some(id) = thread
                    && (binding.agent != Agent::Codex || binding.target(id).is_none())
                {
                    return Err(ApiError::new(
                        "invalid_argument",
                        "Expected a matching Codex thread UUID",
                    ));
                }
                self.select(s, channel);
                if let Some(id) = thread {
                    self.thread = id.clone()
                }
                "confirmation_required"
            }
            ImCommand::Pause { .. } => {
                if !self.channels[i].online() {
                    return Err(ApiError::new("not_connected", "No paired channel"));
                }
                self.channels[i].pause();
                if self.selected == channel {
                    self.choose(None)
                }
                "paused"
            }
            ImCommand::Disconnect { .. } => {
                self.channels[i] = Chat::default();
                if self.selected == channel {
                    self.choose(None)
                }
                "disconnected"
            }
            _ => unreachable!(),
        };
        if self.open {
            ai_terminal::floating::restore_main(ctx);
        }
        ctx.request_repaint();
        Ok(json!({"channel":channel,"state":result}))
    }
}
