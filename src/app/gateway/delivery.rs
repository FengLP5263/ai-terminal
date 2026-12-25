//! Explicit file requests use the original private reply callback. Neither a
//! bound channel nor an Agent's text or image metadata authorizes an upload.
use super::{Arc, Deliver, Job, Reply, Route, SyncSender, Target, media, mpsc};
use ai_terminal::{
    control::{ApiError, ApiResult},
    sidebar::RemoteChannel as Channel,
};
use serde_json::{Value, json};

pub(in crate::app::gateway) struct FileTurn {
    pub(in crate::app::gateway) id: String,
    pub(super) route: Arc<Route>,
    send: Deliver,
    outbox: SyncSender<Job>,
}

pub(in crate::app::gateway) struct Delivery {
    pub id: String,
    pub session: String,
    result: mpsc::Receiver<ApiResult<Value>>,
    finished: Option<ApiResult<Value>>,
}

impl Delivery {
    pub fn status(&mut self) -> ApiResult<Value> {
        if self.finished.is_none() {
            self.finished = Some(match self.result.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => {
                    return Ok(json!({"delivery_id":self.id,"state":"sending","sent":false}));
                }
                Err(mpsc::TryRecvError::Disconnected) => Err(ApiError::new(
                    "delivery_unknown",
                    "Delivery interrupted. Check the original chat before retrying.",
                )),
            });
        }
        self.finished.clone().unwrap()
    }
    pub fn finished(&mut self) -> bool {
        let _ = self.status();
        self.finished.is_some()
    }
}

impl Route {
    pub(in crate::app::gateway) fn file_turn(&self) -> Option<Arc<FileTurn>> {
        if !self.active() {
            return None;
        }
        self.files.lock().unwrap().upgrade()
    }
}

impl FileTurn {
    pub(super) fn new(route: Arc<Route>, send: Deliver, outbox: SyncSender<Job>) -> Arc<Self> {
        Arc::new(Self {
            id: uuid::Uuid::new_v4().to_string(),
            route,
            send,
            outbox,
        })
    }
    pub(in crate::app::gateway) fn enqueue(
        self: &Arc<Self>,
        channel: Channel,
        path: String,
        as_file: bool,
    ) -> ApiResult<Delivery> {
        let id = uuid::Uuid::new_v4().to_string();
        let (tx, result) = mpsc::sync_channel(1);
        let current = Arc::downgrade(self);
        let delivery = Delivery {
            id: id.clone(),
            session: self.route.binding.id.clone(),
            result,
            finished: None,
        };
        self.outbox
            .try_send(Box::new(move || {
                let status = current
                    .upgrade()
                    .ok_or_else(stale)
                    .and_then(|turn| turn.upload(channel, &path, as_file, &id));
                let _ = tx.send(status);
            }))
            .map_err(|_| ApiError::new("busy", "Channel output unavailable or full"))?;
        Ok(delivery)
    }

    fn upload(&self, channel: Channel, path: &str, as_file: bool, id: &str) -> ApiResult<Value> {
        let check = || {
            self.route
                .file_turn()
                .filter(|t| t.id == self.id)
                .map(|_| ())
                .ok_or_else(stale)
        };
        check()?;
        let root = match &self.route.target {
            Target::Codex(target) => &target.directory,
            Target::Composer(dir) => dir,
        };
        let file = media::outgoing(root, path, as_file)?;
        let bytes = file.data.len();
        if bytes == 0 && channel == Channel::Feishu {
            return Err(ApiError::new(
                "empty_file",
                "Feishu rejects zero-byte files. Nothing was uploaded.",
            ));
        }
        check()?;
        let reply = Reply {
            text: String::new(),
            attachments: vec![file],
        };
        (self.send)(&reply, &self.route.guard).map_err(|e| match e {
            super::Error::ChannelLimit => ApiError::new(
                "channel_limit",
                "The IM platform rejected the attachment size. No file was sent.",
            ),
            super::Error::Rejected | super::Error::Media | super::Error::Attachment => {
                ApiError::new(
                    "delivery_failed",
                    "The channel did not accept this attachment",
                )
            }
            _ => ApiError::new(
                "delivery_unknown",
                "Could not confirm delivery. Check the original chat before retrying.",
            ),
        })?;
        Ok(json!({"delivery_id":id,"state":"sent","sent":true,"bytes":bytes}))
    }
}
fn stale() -> ApiError {
    ApiError::new("stale_turn", "The original IM request is no longer active")
}
