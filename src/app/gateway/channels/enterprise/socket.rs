//! A native WebSocket pump keeps acknowledgements and heartbeats independent
//! of the Agent turn. Only this thread writes to a connection.
use super::*;
use std::sync::Arc;
use windows::{
    Foundation::{IUriRuntimeClassFactory, TypedEventHandler, Uri},
    Networking::Sockets::{
        MessageWebSocket, MessageWebSocketMessageReceivedEventArgs, SocketMessageType,
    },
    Storage::Streams::{DataWriter, IDataWriterFactory, IOutputStream},
    Win32::System::WinRT::{
        RO_INIT_MULTITHREADED, RoActivateInstance, RoInitialize, RoUninitialize,
    },
    core::{HSTRING, Interface, RuntimeName, Type, factory},
};
const LIMIT: usize = 128 * 1024;
const STEP: Duration = Duration::from_millis(250);
const INBOX_CAPACITY: usize = 32;

// Never block the heartbeat pump or acknowledge a private message we
// couldn't queue. Ignored callbacks and protocol pings still get their ACK.
fn enqueue(messages: &SyncSender<Message>, message: Option<Message>) -> Result<Option<Peer>> {
    let Some(message) = message else {
        return Ok(None);
    };
    match messages.try_send(message) {
        Ok(()) => Ok(None),
        Err(mpsc::TrySendError::Full(msg)) => Ok(Some(msg.peer)),
        Err(mpsc::TrySendError::Disconnected(_)) => Err(Error::Stopped),
    }
}

struct Apartment;
impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        // SAFETY: each worker initializes WinRT once and drops the guard on the same thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with this thread's successful RoInitialize.
        unsafe { RoUninitialize() }
    }
}

// The last connection worker can tear down the WinRT apartment. The generated
// constructors cache factories across workers, leaving stale pointers on
// reconnect. Acquire them in the current apartment and release them here.
fn create_socket() -> windows::core::Result<MessageWebSocket> {
    // SAFETY: the caller initialized WinRT and the class name belongs to this socket type.
    unsafe { RoActivateInstance(&MessageWebSocket::NAME.into()) }?.cast()
}
fn create_uri(url: &str) -> windows::core::Result<Uri> {
    let factory = factory::<Uri, IUriRuntimeClassFactory>()?;
    let url = HSTRING::from(url);
    let mut raw = std::ptr::null_mut();
    // SAFETY: HSTRING is a transparent handle, borrowed for this call as in
    // the generated CreateUri binding. The factory and string both outlive it.
    // A successful call transfers one owned URI reference.
    unsafe {
        (factory.vtable().CreateUri)(factory.as_raw(), std::mem::transmute_copy(&url), &mut raw)
            .ok()?;
        Type::from_abi(raw)
    }
}
fn create_writer(output: &IOutputStream) -> windows::core::Result<DataWriter> {
    let factory = factory::<DataWriter, IDataWriterFactory>()?;
    let mut raw = std::ptr::null_mut();
    // SAFETY: the borrowed stream lives through the call. On success the
    // returned reference is owned by the DataWriter.
    unsafe {
        (factory.vtable().CreateDataWriter)(factory.as_raw(), output.as_raw(), &mut raw).ok()?;
        Type::from_abi(raw)
    }
}

struct Socket(MessageWebSocket);
impl Drop for Socket {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
enum Event {
    Frame(Value, u64),
    Binary(Vec<u8>, u64),
    Closed,
    Send(String, Value, Guard, SyncSender<Value>),
}
impl Socket {
    fn connect(
        url: &str,
        tx: SyncSender<Event>,
        stopped: Guard,
        binary: bool,
    ) -> windows::core::Result<Self> {
        let socket = Self(create_socket()?);
        let ws = &socket.0;
        ws.Control()?.SetMessageType(if binary {
            SocketMessageType::Binary
        } else {
            SocketMessageType::Utf8
        })?;
        ws.Control()?.SetMaxMessageSize(LIMIT as u32)?;
        let closed = stopped.clone();
        let on_close = tx.clone();
        ws.Closed(&TypedEventHandler::new(move |_, _| {
            // Drain prior frames first, including an explicit session takeover.
            if on_close.try_send(Event::Closed).is_err() {
                closed.cancel();
            }
            Ok(())
        }))?;
        ws.MessageReceived(&TypedEventHandler::<
            MessageWebSocket,
            MessageWebSocketMessageReceivedEventArgs,
        >::new(move |_, args| {
            let received = now_ms();
            let data = (|| -> Option<Event> {
                let reader = args.as_ref()?.GetDataReader().ok()?;
                let count = reader.UnconsumedBufferLength().ok()? as usize;
                if count > LIMIT {
                    return None;
                }
                let mut data = vec![0; count];
                reader.ReadBytes(&mut data).ok()?;
                if binary {
                    Some(Event::Binary(data, received))
                } else {
                    serde_json::from_slice(&data)
                        .ok()
                        .map(|v| Event::Frame(v, received))
                }
            })();
            let event = data.unwrap_or(Event::Closed);
            if tx.try_send(event).is_err() {
                stopped.cancel()
            }
            Ok(())
        }))?;
        ws.ConnectAsync(&create_uri(url)?)?.join()?;
        Ok(socket)
    }
    fn send(&self, v: &Value) -> Result<()> {
        self.send_bytes(v.to_string().as_bytes())
    }
    fn send_bytes(&self, bytes: &[u8]) -> Result<()> {
        let write = || -> windows::core::Result<u32> {
            let writer = create_writer(&self.0.OutputStream()?)?;
            writer.WriteBytes(bytes)?;
            let written = writer.StoreAsync()?.join()?;
            writer.DetachStream()?;
            Ok(written)
        };
        if write().ok() != Some(bytes.len() as u32) {
            return Err(Error::Network);
        }
        Ok(())
    }
}

pub(super) struct Stream {
    inbox: std::sync::Mutex<Receiver<Message>>,
    commands: SyncSender<Event>,
    failure: Arc<std::sync::OnceLock<Error>>,
    stop: Guard,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
impl Stream {
    pub fn open(channel: Channel, creds: &Arc<Credentials>, guard: &Guard) -> Result<Self> {
        let url = if channel == Channel::DingTalk {
            dingtalk::open(guard, creds)?
        } else if channel == Channel::Feishu {
            feishu::open(guard, creds)?
        } else {
            "wss://openws.work.weixin.qq.com".to_owned()
        };
        Self::connect(channel, creds, guard, url)
    }
    fn connect(
        channel: Channel,
        creds: &Arc<Credentials>,
        guard: &Guard,
        url: String,
    ) -> Result<Self> {
        let (commands, events) = mpsc::sync_channel(32);
        let (messages, inbox) = mpsc::sync_channel(INBOX_CAPACITY);
        let (ready, rx) = mpsc::sync_channel(1);
        let stop = Guard::default();
        let failure = Arc::new(std::sync::OnceLock::new());
        let stream = Self {
            failure: failure.clone(),
            inbox: inbox.into(),
            commands: commands.clone(),
            stop: stop.clone(),
        };
        let creds = creds.clone();
        let parent = guard.clone();
        std::thread::Builder::new()
            .name("im-websocket".into())
            .spawn(move || {
                let Ok(_apartment) = Apartment::enter() else {
                    return;
                };
                let mut pump = Pump {
                    channel,
                    creds: &creds,
                    stop: &stop,
                    parent: &parent,
                    messages,
                    ready: Some(ready),
                };
                let result = pump.run(&url, commands, events);
                let _ = failure.set(result.err().unwrap_or(Error::Network));
                stop.cancel();
            })
            .map_err(|_| Error::Bot)?;
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            guard.check()?;
            match rx.recv_timeout(STEP) {
                Ok(()) => return Ok(stream),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => (),
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(Error::Network),
                _ => return Err(stream.failure.get().copied().unwrap_or(Error::Bot)),
            }
        }
    }
    fn failure(&self) -> Error {
        self.failure.get().copied().unwrap_or(Error::Network)
    }
    pub fn next(&self, guard: &Guard, deadline: Option<Instant>) -> Result<Message> {
        loop {
            guard.check()?;
            self.stop.check().map_err(|_| self.failure())?;
            if deadline.is_some_and(|d| Instant::now() >= d) {
                return Err(Error::Timeout);
            }
            match self
                .inbox
                .lock()
                .map_err(|_| Error::Stopped)?
                .recv_timeout(STEP)
            {
                Ok(msg) => return Ok(msg),
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(_) => return Err(self.failure()),
            }
        }
    }
    pub fn request(&self, guard: &Guard, cmd: &str, body: Value) -> Result<Value> {
        guard.check()?;
        let (tx, rx) = mpsc::sync_channel(1);
        self.commands
            .try_send(Event::Send(cmd.into(), body, guard.clone(), tx))
            .map_err(|_| Error::Network)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            guard.check()?;
            match rx.recv_timeout(STEP) {
                Ok(v) if v["errcode"] == 0 => return Ok(v),
                Ok(_) if cmd.starts_with("aibot_upload_media_") || cmd == "aibot_send_msg" => {
                    return Err(Error::Rejected);
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => (),
                _ => return Err(Error::Network),
            }
        }
    }
}

struct Pump<'a> {
    channel: Channel,
    creds: &'a Credentials,
    stop: &'a Guard,
    parent: &'a Guard,
    messages: SyncSender<Message>,
    ready: Option<SyncSender<()>>,
}
fn send_cmd(socket: &Socket, cmd: &str, body: Value) -> Result<String> {
    let id = format!("{}_{}", cmd, uuid::Uuid::new_v4().simple());
    let mut frame = json!({"cmd":cmd,"headers":{"req_id":id}});
    if !body.is_null() {
        frame["body"] = body;
    }
    socket.send(&frame)?;
    Ok(id)
}
impl Pump<'_> {
    fn ready(&mut self) -> Result<()> {
        if let Some(tx) = self.ready.take() {
            tx.send(()).map_err(|_| Error::Stopped)?;
        }
        Ok(())
    }
    fn run(&mut self, url: &str, tx: SyncSender<Event>, events: Receiver<Event>) -> Result<()> {
        let ding = self.channel == Channel::DingTalk;
        self.stop.check()?;
        self.parent.check()?;
        let is_feishu = self.channel == Channel::Feishu;
        let socket =
            Socket::connect(url, tx, self.stop.clone(), is_feishu).map_err(|_| Error::Network)?;
        if is_feishu {
            let mut client = feishu::Client::new(url)?;
            self.ready()?;
            loop {
                self.stop.check()?;
                self.parent.check()?;
                if let Some(ping) = client.heartbeat()? {
                    socket.send_bytes(&ping)?;
                }
                match events.recv_timeout(STEP) {
                    Ok(Event::Binary(bytes, received)) => {
                        let (ack, message) = client.accept(&bytes, received, &self.creds.id)?;
                        if enqueue(&self.messages, message)?.is_none()
                            && let Some(ack) = ack
                        {
                            socket.send_bytes(&ack)?;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                    _ => return Err(Error::Network),
                }
            }
        }
        self.stop.check()?;
        self.parent.check()?;
        let mut auth = None;
        if ding {
            self.ready()?
        } else {
            auth = Some(send_cmd(
                &socket,
                "aibot_subscribe",
                json!({"bot_id":self.creds.id,"secret":self.creds.secret}),
            )?);
        }
        let mut ping = None;
        let mut heartbeat = Instant::now();
        let mut pending: Option<(String, SyncSender<Value>)> = None;
        loop {
            self.stop.check()?;
            self.parent.check()?;
            if !ding && heartbeat.elapsed() >= Duration::from_secs(25) {
                if auth.is_some() || ping.is_some() {
                    return Err(Error::Network);
                }
                ping = Some(send_cmd(&socket, "ping", Value::Null)?);
                heartbeat = Instant::now();
            }
            match events.recv_timeout(STEP) {
                Ok(Event::Send(cmd, body, guard, reply)) => {
                    if guard.check().is_ok() {
                        pending = Some((send_cmd(&socket, &cmd, body)?, reply));
                    }
                }
                Ok(Event::Frame(v, received)) => {
                    if ding {
                        if let Some((ack, body)) = dingtalk::frame(&v)? {
                            let message =
                                body.as_ref().and_then(|v| parse(self.channel, v, received));
                            if enqueue(&self.messages, message)?.is_none() {
                                socket.send(&ack)?;
                            }
                        }
                        continue;
                    }
                    let body = {
                        // WeCom sends this when another client takes over. Do not
                        // start a reconnect fight with the new owner.
                        if v["body"]["event"]["eventtype"] == "disconnected_event" {
                            return Err(Error::Bot);
                        }
                        let Some(id) = field(&v["headers"], "req_id") else {
                            continue;
                        };
                        if v["cmd"] == "aibot_msg_callback" && auth.is_none() {
                            if v["body"]["aibotid"] != self.creds.id {
                                continue;
                            }
                            v["body"].clone()
                        } else {
                            if !v["cmd"].is_null() {
                                continue;
                            }
                            if auth.as_deref() == Some(id) {
                                if v["errcode"] != 0 {
                                    return Err(Error::Bot);
                                }
                                auth = None;
                                self.ready()?;
                            } else if ping.as_deref() == Some(id) && v["errcode"] == 0 {
                                ping = None;
                            } else if pending.as_ref().is_some_and(|(key, _)| key == id)
                                && let Some((_, reply)) = pending.take()
                            {
                                let _ = reply.try_send(v);
                            }
                            continue;
                        }
                    };
                    if let Some(peer) =
                        enqueue(&self.messages, parse(self.channel, &body, received))?
                    {
                        // WeCom callbacks have no success ACK to withhold. Reply to the
                        // validated private sender without replacing a pending upload.
                        send_cmd(
                            &socket,
                            "aibot_send_msg",
                            json!({"chatid":peer.user,
                            "msgtype":"markdown","markdown":{"content":"未提交。消息队列已满，请稍后再发。"}}),
                        )?;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                _ => return Err(Error::Network),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{Agent, Routing, Target, live, tests::session};
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use tungstenite::WebSocket;

    fn receive(ws: &mut WebSocket<TcpStream>) -> Value {
        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
    }
    fn send(ws: &mut WebSocket<TcpStream>, v: Value) {
        ws.send(tungstenite::Message::text(v.to_string())).unwrap();
    }
    fn fixture(channel: Channel) -> (Stream, Arc<Credentials>, WebSocket<TcpStream>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/mock?service_id=9", listener.local_addr().unwrap());
        let creds = Arc::new(Credentials {
            id: "robot".into(),
            secret: "test-only".into(),
        });
        let peer = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            if channel == Channel::WeCom {
                let login = receive(&mut ws);
                assert_eq!(login["cmd"], "aibot_subscribe");
                assert_eq!(login["body"]["bot_id"], "robot");
                send(&mut ws, json!({"headers":login["headers"],"errcode":0}));
            }
            ws
        });
        let stream = Stream::connect(channel, &creds, &Guard::default(), url).unwrap();
        (stream, creds, peer.join().unwrap())
    }

    #[test]
    fn saved_bot_reconnects_idle_and_failed_replacement_keeps_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let (stream, creds, mut ws) = fixture(Channel::WeCom);
        let (updates, rx) = mpsc::sync_channel(8);
        let (_submit, input) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let worker = Worker {
            guard: guard.clone(),
            ctx: egui::Context::default(),
            input,
            updates,
            routing: Routing::default(),
        };
        let profile = Profile::open(dir.path(), Channel::WeCom);
        profile.save(&guard, &creds).unwrap();
        let invalid = Credentials::sample();
        assert!(matches!(
            super::super::serve(
                &worker,
                Channel::WeCom,
                &Arc::new(invalid),
                profile,
                || Err(Error::Bot)
            ),
            Err(Error::Bot)
        ));
        let profile = Profile::open(dir.path(), Channel::WeCom);
        let mut saved = Credentials::default();
        saved.reset(&profile);
        profile.resolve(&mut saved).unwrap();
        assert_eq!(saved.id, creds.id);
        assert_eq!(saved.secret, creds.secret);
        let routing = worker.routing.clone();
        let thread = std::thread::spawn(move || {
            let mut stream = Some(stream);
            super::super::serve(&worker, Channel::WeCom, &Arc::new(saved), profile, || {
                stream.take().ok_or(Error::Bot)
            })
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)),
            Ok(Stage::Online)
        ));
        assert!(routing.current().is_none());
        std::thread::sleep(Duration::from_millis(25));
        for user in ["other", "staff-a"] {
            send(
                &mut ws,
                json!({"cmd":"aibot_msg_callback","headers":{"req_id":user},
                "body":{"aibotid":"robot","chattype":"single","msgid":user,"from":{"userid":user},"msgtype":"text","text":{"content":"hello"}}}),
            );
            let reply = receive(&mut ws);
            assert_eq!(reply["body"]["chatid"], user);
            send(&mut ws, json!({"headers":reply["headers"],"errcode":0}));
        }
        guard.cancel();
        thread.join().unwrap().unwrap_err();
    }

    #[test]
    fn feishu_binary_transport_acks_groups_but_only_forwards_direct_messages() {
        use prost::Message as Proto;
        use tungstenite::Message as Ws;
        let (stream, _, mut ws) = fixture(Channel::Feishu);
        let mut f = feishu::Frame::decode(ws.read().unwrap().into_data()).unwrap();
        assert_eq!(f.service, 9);
        assert_eq!(f.headers[0].value, "ping");
        f.headers[0].value = "pong".into();
        ws.send(Ws::binary(f.encode_to_vec())).unwrap();
        f.method = 1;
        f.headers[0].value = "event".into();
        for chat_type in ["group", "p2p"] {
            let v = json!({"header":{"event_type":"im.message.receive_v1","app_id":"robot"},
              "event":{"sender":{"sender_type":"user","sender_id":{"open_id":"ou_A"}},
                "message":{"chat_id":"oc_A","chat_type":chat_type,"message_id":"om_msg","message_type":"text",
                "content":json!({"text":chat_type}).to_string(),"create_time":now_ms().to_string()}}});
            f.payload = v.to_string().into_bytes();
            ws.send(Ws::binary(f.encode_to_vec())).unwrap();
            let ack = feishu::Frame::decode(ws.read().unwrap().into_data()).unwrap();
            let payload: Value = serde_json::from_slice(&ack.payload).unwrap();
            assert_eq!(payload["code"], 200);
        }
        let m = stream
            .next(
                &Guard::default(),
                Some(Instant::now() + Duration::from_secs(3)),
            )
            .unwrap();
        assert_eq!(m.text, "p2p");
    }

    #[test]
    fn reconnect_after_the_previous_socket_worker_has_exited() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/restart", listener.local_addr().unwrap());
        for sequence in 0..3 {
            let url = url.clone();
            let worker = std::thread::spawn(move || {
                let _apartment = Apartment::enter().unwrap();
                let (tx, _rx) = mpsc::sync_channel(2);
                let socket = Socket::connect(&url, tx, Guard::default(), false).unwrap();
                socket.send(&json!({"sequence":sequence})).unwrap();
            });
            let server = listener.try_clone().unwrap();
            let received = std::thread::spawn(move || {
                let (peer, _) = server.accept().unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                // Keep the peer open until StoreAsync and DetachStream have both returned.
                let mut socket = tungstenite::accept(peer).unwrap();
                (receive(&mut socket), socket)
            });
            worker.join().unwrap();
            let (message, _peer) = received.join().unwrap();
            assert_eq!(message["sequence"], sequence);
        }
    }

    #[test]
    fn full_private_inbox_withholds_success_ack_but_keeps_heartbeats_alive() {
        let (stream, _, mut ws) = fixture(Channel::DingTalk);
        let callback = |id: usize| {
            let msg = json!({"conversationType":"1","conversationId":"cid","msgId":id.to_string(),
                "senderStaffId":"staff", "createAt":now_ms(),"msgtype":"text","text":{"content":"test"}});
            json!({"type":"CALLBACK","headers":{"topic":"/v1.0/im/bot/messages/get","messageId":id.to_string()},"data":msg.to_string()})
        };
        for id in 0..INBOX_CAPACITY {
            send(&mut ws, callback(id));
            assert_eq!(receive(&mut ws)["headers"]["messageId"], id.to_string());
        }
        send(&mut ws, callback(INBOX_CAPACITY));
        send(
            &mut ws,
            json!({"type":"SYSTEM","headers":{"topic":"ping","messageId":"heartbeat"},"data":"{}"}),
        );
        assert_eq!(receive(&mut ws)["headers"]["messageId"], "heartbeat");
        assert_eq!(stream.next(&Guard::default(), None).unwrap().id, "0");
        send(&mut ws, callback(INBOX_CAPACITY));
        assert_eq!(
            receive(&mut ws)["headers"]["messageId"],
            INBOX_CAPACITY.to_string()
        );
    }

    #[test]
    fn wecom_full_inbox_replies_only_to_the_private_sender() {
        let (stream, _, mut ws) = fixture(Channel::WeCom);
        let callback = |id: usize| {
            json!({"cmd":"aibot_msg_callback","headers":{"req_id":id.to_string()},
            "body":{"msgid":id.to_string(),"aibotid":"robot","chattype":"single",
                "from":{"userid":format!("staff-{id}")},"msgtype":"text","text":{"content":"hi"}}})
        };
        for id in 0..=INBOX_CAPACITY {
            send(&mut ws, callback(id));
            if id % 8 == 7 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let busy = receive(&mut ws);
        assert_eq!(busy["cmd"], "aibot_send_msg");
        assert_eq!(busy["body"]["chatid"], format!("staff-{INBOX_CAPACITY}"));
        assert!(
            busy["body"]["markdown"]["content"]
                .as_str()
                .unwrap()
                .contains("未提交")
        );
        assert_eq!(stream.next(&Guard::default(), None).unwrap().id, "0");
    }

    #[test]
    fn dingtalk_ack_and_ping_during_a_busy_turn() {
        let (stream, _, mut ws) = fixture(Channel::DingTalk);
        let msg = json!({"conversationType":"1","conversationId":"cid","msgId":"1","senderStaffId":"user",
            "createAt":now_ms(),"msgtype":"picture","content":{"downloadCode":"sample"}});
        send(
            &mut ws,
            json!({"type":"CALLBACK","headers":{"topic":"/v1.0/im/bot/messages/get","messageId":"mid"},"data":msg.to_string()}),
        );
        assert_eq!(receive(&mut ws)["headers"]["messageId"], "mid");
        // No one has consumed the message. The transport must still answer.
        send(
            &mut ws,
            json!({"type":"SYSTEM","headers":{"topic":"ping","messageId":"ping1"},"data":"{\"opaque\":\"ok\"}"}),
        );
        let ack = receive(&mut ws);
        assert_eq!(ack["code"], 200);
        assert_eq!(ack["data"], r#"{"opaque":"ok"}"#);
        let received = stream
            .next(
                &Guard::default(),
                Some(Instant::now() + Duration::from_secs(4)),
            )
            .unwrap();
        assert_eq!(received.resource.unwrap().location, "sample");
    }

    #[test]
    fn dingtalk_reconnects_after_disconnect_and_acknowledges_idle_ping() {
        let (stream, creds, mut ws) = fixture(Channel::DingTalk);
        let (updates, rx) = mpsc::sync_channel(8);
        let (_submit, input) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let worker = Worker {
            guard: guard.clone(),
            ctx: egui::Context::default(),
            input,
            updates,
            routing: Routing::default(),
        };
        let (connected, peer) = mpsc::sync_channel(1);
        let thread = std::thread::spawn(move || {
            let mut first = Some(stream);
            super::super::serve(
                &worker,
                Channel::DingTalk,
                &creds,
                Profile::default(),
                || {
                    if let Some(stream) = first.take() {
                        return Ok(stream);
                    }
                    let (stream, _, ws) = fixture(Channel::DingTalk);
                    connected.send(ws).unwrap();
                    Ok(stream)
                },
            )
        });
        let next = || rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(matches!(next(), Stage::Online));
        send(
            &mut ws,
            json!({"type":"SYSTEM","headers":{"topic":"disconnect","messageId":"bye"}}),
        );
        assert!(matches!(next(), Stage::Reconnecting(true)));
        let mut new_ws = peer.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(matches!(next(), Stage::Reconnecting(false)));
        send(
            &mut new_ws,
            json!({"type":"SYSTEM","headers":{"topic":"ping","messageId":"again"},"data":"{}"}),
        );
        assert_eq!(receive(&mut new_ws)["headers"]["messageId"], "again");
        guard.cancel();
        assert!(matches!(thread.join().unwrap(), Err(Error::Stopped)));
    }

    #[test]
    fn wecom_stops_when_another_client_takes_over() {
        let (stream, _, mut ws) = fixture(Channel::WeCom);
        send(
            &mut ws,
            json!({"cmd":"aibot_event_callback","body":{"event":{"eventtype":"disconnected_event"}}}),
        );
        assert!(matches!(
            stream.next(
                &Guard::default(),
                Some(Instant::now() + Duration::from_secs(4))
            ),
            Err(Error::Bot)
        ));
    }

    #[test]
    fn wecom_connects_without_a_code_and_separates_private_replies_and_steering() {
        let (stream, creds, mut ws) = fixture(Channel::WeCom);
        let (updates, rx) = mpsc::sync_channel(8);
        let (_submit, input) = mpsc::sync_channel(1);
        let guard = Guard::default();
        let worker = Worker {
            guard: guard.clone(),
            ctx: egui::Context::default(),
            input,
            updates,
            routing: Routing::default(),
        };
        let routing = worker.routing.clone();
        let (connected, peer) = mpsc::sync_channel(1);
        let thread = std::thread::spawn(move || {
            let mut first = Some(stream);
            super::super::serve(&worker, Channel::WeCom, &creds, Profile::default(), || {
                if let Some(stream) = first.take() {
                    return Ok(stream);
                }
                let (stream, _, ws) = fixture(Channel::WeCom);
                connected.send(ws).unwrap();
                Ok(stream)
            })
        });
        let next = || rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(matches!(next(), Stage::Online));
        let message = |id: &str, user: &str, text: &str| {
            json!({"cmd":"aibot_msg_callback","headers":{"req_id":id},
            "body":{"aibotid":"robot","chattype":"single","msgid":id,"from":{"userid":user},"msgtype":"text","text":{"content":text}}})
        };
        std::thread::sleep(Duration::from_millis(30));
        send(&mut ws, message("3", "staff-a", "hello"));
        let reply = receive(&mut ws);
        assert_eq!(reply["cmd"], "aibot_send_msg");
        assert_eq!(reply["body"]["chatid"], "staff-a");
        assert!(
            reply["body"]["markdown"]["content"]
                .as_str()
                .unwrap()
                .contains("未转发")
        );
        // A rejected notice while no destination exists must not end the subscription.
        send(&mut ws, json!({"headers":reply["headers"],"errcode":40001}));
        send(&mut ws, message("paused-again", "staff-a", "still here"));
        let reply = receive(&mut ws);
        assert_eq!(reply["body"]["chatid"], "staff-a");
        assert!(
            reply["body"]["markdown"]["content"]
                .as_str()
                .unwrap()
                .contains("未转发")
        );
        send(&mut ws, json!({"headers":reply["headers"],"errcode":0}));
        // Drop the real loopback socket without an Agent. The replacement
        // authenticates again, retaining deduplication history.
        drop(ws);
        assert!(matches!(next(), Stage::Reconnecting(true)));
        let mut ws = peer.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(matches!(next(), Stage::Reconnecting(false)));
        send(&mut ws, message("3", "staff-a", "duplicate"));
        // Reuse the connected transport, revoke the first turn and reply to
        // the next private request on a different target.
        let bind = |id| {
            let mut s = session(id);
            s.spec.agent = Agent::Claude;
            routing.bind(&s, Target::Composer(".".into()));
            std::thread::sleep(Duration::from_millis(30));
        };
        let turn = |accepted: bool| {
            assert!(matches!(next(), Stage::Working));
            let Stage::Message(_, req) = next() else {
                panic!()
            };
            if accepted {
                req.submitted();
            }
            live::Turn::new(req, Agent::Claude)
        };
        bind("one");
        send(&mut ws, message("4", "staff-a", "test one"));
        let first = turn(false);
        bind("two");
        first.finish(Ok("old reply".into()));
        assert!(matches!(next(), Stage::Online));
        send(&mut ws, message("4", "staff-a", "duplicate"));
        send(&mut ws, message("5", "staff-a", "test two"));
        let second = turn(true);
        let receipt = receive(&mut ws);
        assert_eq!(receipt["body"]["chatid"], "staff-a");
        assert_eq!(receipt["body"]["markdown"]["content"], "👌");
        send(&mut ws, json!({"headers":receipt["headers"],"errcode":0}));
        send(&mut ws, message("5", "staff-b", "not my turn"));
        let busy = receive(&mut ws);
        assert_eq!(busy["body"]["chatid"], "staff-b");
        assert!(
            busy["body"]["markdown"]["content"]
                .as_str()
                .unwrap()
                .contains("忙")
        );
        send(&mut ws, json!({"headers":busy["headers"],"errcode":40001}));
        send(&mut ws, message("6", "staff-a", "more detail"));
        let Stage::Steer(_, req) = next() else {
            panic!("supplement must reach the active task")
        };
        live::Turn::new(req, Agent::Claude).finish(Ok(String::new()));
        let receipt = receive(&mut ws);
        assert_eq!(receipt["body"]["chatid"], "staff-a");
        assert_eq!(receipt["body"]["markdown"]["content"], "👌");
        // A receipt failure must not swallow the final answer.
        send(
            &mut ws,
            json!({"headers":receipt["headers"],"errcode":40001}),
        );
        second.finish(Ok("new reply".into()));
        let reply = receive(&mut ws);
        assert_eq!(reply["body"]["markdown"]["content"], "new reply");
        assert_eq!(reply["body"]["chatid"], "staff-a");
        send(&mut ws, json!({"headers":reply["headers"],"errcode":0}));
        assert!(matches!(next(), Stage::Online));
        // Once idle, the same subscription accepts another user's task.
        send(&mut ws, message("6", "staff-b", "next task"));
        turn(false).finish(Ok("next reply".into()));
        let reply = receive(&mut ws);
        assert_eq!(reply["body"]["markdown"]["content"], "next reply");
        assert_eq!(reply["body"]["chatid"], "staff-b");
        send(&mut ws, json!({"headers":reply["headers"],"errcode":0}));
        assert!(matches!(next(), Stage::Online));
        guard.cancel();
        assert!(matches!(thread.join().unwrap(), Err(Error::Stopped)));
    }
}
