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
            ImCommand::Session { .. } => {
                let s =
                    session.ok_or_else(|| ApiError::new("not_found", "Missing caller session"))?;
                // Use the same live lease checks as the sidebar. A paired or
                // paused channel is not a destination for this session.
                let channels = self.channels_for(s);
                let working = channels.iter().find(|&&channel| {
                    matches!(self.channels[Self::index(channel)].stage, Stage::Working)
                });
                return Ok(json!({
                    "session_id": s.spec.id,
                    "bound": !channels.is_empty(),
                    "channels":channels,
                    "working_channel":working,
                    "attachments":{
                        "command":"ai-terminal-cli im attachment RELATIVE_PATH",
                        "instructions":"For requested project files or images, paste reply_markdown verbatim in the final answer outside code. Only replies to incoming IM tasks go to the originating chat. Binding alone does not send a desktop reply.",
                        "max_items":media::MAX_FILES,"max_total_bytes":media::MAX_TOTAL,
                        "max_attachment_bytes":media::MAX_ATTACHMENT,"max_image_bytes":media::MAX_IMAGE
                    }
                }));
            }
            ImCommand::Status => {
                let channels = Channel::ALL.map(|channel| {
                    let chat = &self.channels[Self::index(channel)];
                    let route = chat.routing.current();
                    let state = match chat.stage {
                        Stage::Setup if chat.waiting_since.is_none() => "disconnected",
                        Stage::Failed(_) => "failed",
                        _ if !chat.online() => "pairing",
                        _ if chat.reconnecting => "reconnecting",
                        _ if chat.pending.is_some()
                            || route
                                .as_ref()
                                .is_some_and(|r| r.checking_title.load(Ordering::Acquire)) =>
                        {
                            "validating"
                        }
                        _ if route.as_ref().is_none_or(|r| !r.active()) => "paused",
                        Stage::Working => "working",
                        _ => "forwarding",
                    };
                    json!({"channel":channel,"state":state,"connected":chat.online() && !chat.reconnecting,
                        "session_id":route.filter(|r|r.active()).map(|r|r.binding.id.clone())})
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
                // Preserve the original file marker for existing CLI callers.
                let reply_markdown = if media::image_name(path) {
                    format!("!{marker}")
                } else {
                    marker.clone()
                };
                return Ok(
                    json!({"markdown":marker,"reply_markdown":reply_markdown,"sent":false,
                    "instructions":"Paste reply_markdown verbatim in the final answer outside code. The gateway validates the file and sends it only for the originating IM task. Check bindings with ai-terminal-cli im current."}),
                );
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
                if self.occupied(i, &binding) {
                    return Err(ApiError::new(
                        "busy",
                        "Conversation belongs to a different terminal",
                    ));
                }
                let pinned = if let Some(id) = thread {
                    let Some(Target::Codex(target)) = binding.target(id) else {
                        return Err(ApiError::new(
                            "invalid_argument",
                            "Expected a matching Codex thread UUID",
                        ));
                    };
                    if self.thread_conflict(i, &binding.id, &target.thread) {
                        return Err(ApiError::new(
                            "busy",
                            "Codex thread does not match the linked terminal",
                        ));
                    }
                    Some(target.thread)
                } else {
                    None
                };
                self.select(s, channel);
                if let Some(id) = pinned {
                    self.threads = threads::Picker::pinned(id);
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
