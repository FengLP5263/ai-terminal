use super::*;
use ai_terminal::control::{ApiError, ApiResult, ImCommand};
use serde_json::{Value, json};

impl Gateway {
    pub(in crate::app) fn codex_caller(
        &self,
        thread: &str,
        sessions: &[Session],
    ) -> ApiResult<usize> {
        let mut matches = sessions.iter().enumerate().filter(|(_, session)| {
            self.channels.iter().any(|chat| {
                chat.online()
                    && !chat.reconnecting
                    && chat.routing.current().is_some_and(|route| {
                        route.active()
                            && route.target.thread() == Some(thread)
                            && route.binding.matches(session)
                    })
            })
        });
        match (matches.next(), matches.next()) {
            (Some((index, _)), None) => Ok(index),
            _ => Err(ApiError::new(
                "no_current_session",
                "No unique live binding for this Codex thread",
            )),
        }
    }

    fn active_file_turn(
        &self,
        session: &Session,
    ) -> Option<(Channel, std::sync::Arc<routing::delivery::FileTurn>)> {
        let mut turns = Channel::ALL.into_iter().filter_map(|channel| {
            let chat = &self.channels[Self::index(channel)];
            if !chat.online() || chat.reconnecting {
                return None;
            }
            let route = chat.routing.current()?;
            if !route.binding.matches(session) {
                return None;
            }
            Some((channel, route.file_turn()?))
        });
        let first = turns.next()?;
        turns.next().is_none().then_some(first)
    }

    pub(in crate::app) fn control(
        &mut self,
        cmd: &ImCommand,
        sessions: &[Session],
        ctx: &egui::Context,
    ) -> ApiResult<Value> {
        let session = sessions.first();
        let channel = match cmd {
            ImCommand::Targets { channel } => {
                let bindings = sessions
                    .iter()
                    .filter(|s| s.display_agent() == Agent::Codex && Binding::running(s))
                    .map(Binding::new)
                    .collect();
                // Do not extend the lifetime of completed results on every read.
                if !self.cli_threads.loading()
                    && self
                        .cli_lookup
                        .is_some_and(|at| at.elapsed() > Duration::from_secs(2))
                {
                    self.cli_threads = Default::default();
                    self.cli_lookup = None;
                }
                self.cli_lookup.get_or_insert_with(Instant::now);
                let loading = self.cli_threads.loading();
                self.cli_threads.update(bindings, ctx);
                if self.cli_threads.loading() {
                    return Ok(json!({"channel":channel,"state":"loading"}));
                }
                if loading {
                    self.cli_lookup = Some(Instant::now());
                }
                let i = Self::index(*channel);
                let (options, _) = self.route_options(ctx, sessions, i, &self.cli_threads, false);
                let targets: Vec<_> = options
                    .into_iter()
                    .map(|(binding, target, label, _)| {
                        let directory = match &target {
                            Target::Codex(c) => &c.directory,
                            Target::Composer(path) => path,
                        };
                        json!({
                            "session_id": binding.id, "agent": binding.agent, "label": label,
                            "directory": directory, "thread_id": target.thread()
                        })
                    })
                    .collect();
                let failed = self.cli_threads.failed();
                return Ok(
                    json!({"channel":channel,"state":"ready","targets":targets,"codex_lookup_failed":failed}),
                );
            }
            ImCommand::SendFile {
                path,
                turn,
                as_file,
            } => {
                let session = session.ok_or_else(|| {
                    ApiError::new(
                        "no_current_session",
                        "Run from the requesting Agent session",
                    )
                })?;
                let (channel, active) = self.active_file_turn(session).ok_or_else(|| {
                    ApiError::new("no_active_turn", "No submitted IM request in this session")
                })?;
                if turn != &active.id {
                    return Err(ApiError::new(
                        "stale_turn",
                        "This request is no longer active",
                    ));
                }
                if path.is_empty() || path.len() > 32768 {
                    return Err(ApiError::new(
                        "invalid_argument",
                        "Expected a local file path",
                    ));
                }
                if self.deliveries.len() >= 64 {
                    let Some(i) = self.deliveries.iter_mut().position(|d| d.finished()) else {
                        return Err(ApiError::new("busy", "Too many pending deliveries"));
                    };
                    self.deliveries.remove(i);
                }
                let mut delivery = active.enqueue(channel, path.clone(), *as_file)?;
                let status = delivery.status();
                self.deliveries.push_back(delivery);
                return status;
            }
            ImCommand::Delivery { id } => {
                let session = session
                    .ok_or_else(|| ApiError::new("no_current_session", "Missing caller session"))?;
                return self
                    .deliveries
                    .iter_mut()
                    .find(|d| d.id == *id && d.session == session.spec.id)
                    .ok_or_else(|| ApiError::new("not_found", "No such delivery in this session"))?
                    .status();
            }
            ImCommand::Session { .. } => {
                let s =
                    session.ok_or_else(|| ApiError::new("not_found", "Missing caller session"))?;
                // Use the same live lease checks as the sidebar. A disconnected or
                // paused channel is not a destination for this session.
                let channels = self.channels_for(s);
                let active = self.active_file_turn(s);
                let working = channels.iter().find(|&&channel| {
                    matches!(self.channels[Self::index(channel)].stage, Stage::Working)
                });
                return Ok(json!({
                    "session_id": s.spec.id,
                    "bound": !channels.is_empty(),
                    "channels":channels,
                    "working_channel":working,
                    "can_send_file":active.is_some(),
                    "turn_id":active.map(|(_,t)|t.id.clone()),
                    "attachments":{
                        "command":"ai-terminal-cli im send-file PATH --turn TURN_ID",
                        "instructions":"Send only a file explicitly requested in this IM turn. Use the current turn_id. Links and generated images never trigger uploads.",
                        "paths":["relative","absolute_local"],"empty_file":"original",
                        "limits":"channel", "streaming":true
                    }
                }));
            }
            ImCommand::Status => {
                let channels = Channel::ALL.map(|channel| {
                    let chat = &self.channels[Self::index(channel)];
                    let route = chat.routing.current();
                    let state = match chat.stage {
                        Stage::Setup | Stage::ClosingQr if chat.waiting_since.is_none() => "disconnected",
                        Stage::Failed(_) => "failed",
                        _ if !chat.online() && channel == Channel::Wechat => "pairing",
                        _ if !chat.online() => "connecting",
                        _ if chat.reconnecting => "reconnecting",
                        _ if chat.pending.is_some() || chat.follow.is_some()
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
                        "saved":chat.profile.id().is_some_and(|id|!id.is_empty()),
                        "route_error":chat.route_error,
                        "thread_id":route.as_ref().filter(|r|r.active()).and_then(|r|r.target.thread()),
                        "session_id":route.filter(|r|r.active()).map(|r|r.binding.id.clone())})
                });
                return Ok(
                    json!({"channels":channels,"media":["image","file","voice","video"],"attachment_limits":"channel"}),
                );
            }
            ImCommand::Attachment { path } => {
                let marker = media::marker(path).ok_or_else(|| {
                    ApiError::new("invalid_argument", "Use a supported local attachment path")
                })?;
                // Preserve the original file marker for existing CLI callers.
                let reply_markdown = if media::image_name(path) {
                    format!("!{marker}")
                } else {
                    marker.clone()
                };
                return Ok(
                    json!({"markdown":marker,"reply_markdown":reply_markdown,"sent":false,
                    "instructions":"Formatting only. No link triggers an upload. Use im current and im send-file for a requested IM delivery."}),
                );
            }
            ImCommand::Connect { channel }
            | ImCommand::Configure { channel, .. }
            | ImCommand::Reconnect { channel }
            | ImCommand::Forget { channel }
            | ImCommand::Bind { channel, .. }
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
            ImCommand::Configure { .. }
            | ImCommand::Reconnect { .. }
            | ImCommand::Forget { .. } => {
                let chat = &mut self.channels[i];
                if chat.online() || chat.link.is_some() || chat.waiting_since.is_some() {
                    return Err(ApiError::new("busy", "Disconnect this channel first"));
                }
                if chat.credentials.editing(&chat.profile) {
                    return Err(ApiError::new(
                        "conflict",
                        "There are unsaved credential edits",
                    ));
                }
                if matches!(cmd, ImCommand::Forget { .. }) {
                    if channel == Channel::Wechat {
                        return Err(ApiError::new(
                            "invalid_argument",
                            "No saved WeChat credentials",
                        ));
                    }
                    chat.profile.clear().map_err(|_| {
                        ApiError::new("storage", "Could not remove bot credentials")
                    })?;
                    chat.reset();
                    "forgotten"
                } else {
                    if let ImCommand::Configure { sealed, .. } = cmd {
                        let credentials = enterprise::Credentials::from_cli(channel, sealed)
                            .ok_or_else(|| {
                                ApiError::new("invalid_argument", "Invalid bot input for channel")
                            })?;
                        chat.start_worker(ctx, channel, None, credentials);
                    } else {
                        if channel == Channel::Wechat {
                            self.manage(channel);
                        } else if !chat.credentials.saved_id(&chat.profile) {
                            return Err(ApiError::new("not_found", "No saved bot credentials"));
                        }
                        self.channels[i].start(ctx, channel, None);
                    }
                    let chat = &self.channels[i];
                    if chat.link.is_none() {
                        return Err(ApiError::new("unavailable", "Could not start the channel"));
                    }
                    "connecting"
                }
            }
            ImCommand::Bind { thread, .. } => {
                let chat = &self.channels[i];
                if !chat.online() {
                    return Err(ApiError::new("not_connected", "Connect the channel first"));
                }
                if chat.reconnecting
                    || chat.pending.is_some()
                    || chat.follow.is_some()
                    || chat.waiting_since.is_some()
                {
                    return Err(ApiError::new(
                        "busy",
                        "Channel is changing routes or reconnecting",
                    ));
                }
                let s = session.ok_or_else(|| ApiError::new("not_found", "Missing session"))?;
                if (s.display_agent() == Agent::Codex) != thread.is_some() {
                    return Err(ApiError::new(
                        "invalid_argument",
                        "Use --thread for Codex and omit it for other Agents",
                    ));
                }
                let (options, _) = self.route_options(ctx, sessions, i, &self.cli_threads, false);
                let (binding, target, _, _) = options
                    .into_iter()
                    .find(|(_, t, _, _)| t.thread() == thread.as_deref())
                    .ok_or_else(|| {
                        ApiError::new(
                            "not_ready",
                            "Target unavailable. Check im targets and the Codex thread ID",
                        )
                    })?;
                if chat.routing.current().is_some_and(|r| {
                    r.active() && r.binding == binding && r.target.thread() == target.thread()
                }) {
                    "already_bound"
                } else {
                    self.channels[i].start_route(ctx, binding, target);
                    if self.channels[i].pending.is_none() {
                        return Err(ApiError::new(
                            "unavailable",
                            "Could not start route validation",
                        ));
                    }
                    if self.selected == channel {
                        self.choose(None);
                    }
                    "validating"
                }
            }
            ImCommand::Route { thread, .. } => {
                if !self.channels[i].online() {
                    return Err(ApiError::new("not_connected", "Connect the channel first"));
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
                    self.cli_pin = Some(id);
                }
                "confirmation_required"
            }
            ImCommand::Pause { .. } => {
                if !self.channels[i].online() {
                    return Err(ApiError::new("not_connected", "No connected channel"));
                }
                self.channels[i].pause();
                if self.selected == channel {
                    self.choose(None)
                }
                "paused"
            }
            ImCommand::Disconnect { .. } => {
                self.channels[i].reset();
                if self.selected == channel {
                    self.choose(None)
                }
                "disconnected"
            }
            _ => unreachable!(),
        };
        if self.open
            && matches!(
                cmd,
                ImCommand::Connect { .. }
                    | ImCommand::Route { .. }
                    | ImCommand::Reconnect {
                        channel: Channel::Wechat
                    }
            )
        {
            ai_terminal::floating::restore_main(ctx);
        }
        ctx.request_repaint();
        Ok(json!({"channel":channel,"state":result}))
    }
}
