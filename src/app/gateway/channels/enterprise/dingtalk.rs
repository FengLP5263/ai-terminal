//! DingTalk Stream private robot callbacks and OpenAPI single-user replies.
//! https://github.com/open-dingtalk/dingtalk-stream-sdk-python
use super::*;
const TOPIC: &str = "/v1.0/im/bot/messages/get";

fn api(guard: &Guard, path: &str, body: Value, token: Option<&str>) -> Result<Value> {
    let mut headers = "Content-Type: application/json\r\n".to_owned();
    if let Some(t) = token {
        if !t.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Bot);
        }
        headers.push_str(&format!("x-acs-dingtalk-access-token: {t}\r\n"));
    }
    let bytes = https::exchange(
        guard,
        "api.dingtalk.com",
        path,
        &headers,
        Some(body.to_string().as_bytes()),
        128 * 1024,
    )?;
    serde_json::from_slice(&bytes).map_err(|_| Error::Network)
}
pub(super) fn open(guard: &Guard, c: &Credentials) -> Result<String> {
    let info = api(
        guard,
        "/v1.0/gateway/connections/open",
        json!({"clientId":c.id,"clientSecret":c.secret,"subscriptions":[{"type":"CALLBACK","topic":TOPIC}],"ua":concat!("ai-terminal/",env!("CARGO_PKG_VERSION")),"localIp":"127.0.0.1"}),
        None,
    )?;
    let mut url = endpoint(
        field(&info, "endpoint").ok_or(Error::Bot)?,
        "wss",
        &["dingtalk.com"],
    )?;
    url.query_pairs_mut()
        .append_pair("ticket", field(&info, "ticket").ok_or(Error::Bot)?);
    Ok(url.into())
}

pub(super) fn frame(v: &Value) -> Result<Option<(Value, Option<Value>)>> {
    let h = &v["headers"];
    let Some(id) = field(h, "messageId") else {
        return Ok(None);
    };
    let system = v["type"] == "SYSTEM";
    if system && h["topic"] == "disconnect" {
        return Err(Error::Network);
    }
    let input = || serde_json::from_str::<Value>(v["data"].as_str()?).ok();
    let (reply, body) = if system && h["topic"] == "ping" {
        (input().unwrap_or_else(|| json!({})), None)
    } else if v["type"] == "CALLBACK" && h["topic"] == TOPIC {
        (json!({"response":""}), input())
    } else {
        return Ok(None);
    };
    let ack = json!({"code":200,"message":"OK","headers":{"messageId":id,"contentType":"application/json"},"data":reply.to_string()});
    Ok(Some((ack, body)))
}

pub(super) fn token(guard: &Guard, c: &Credentials) -> Result<String> {
    let v = api(
        guard,
        "/v1.0/oauth2/accessToken",
        json!({"appKey":c.id,"appSecret":c.secret}),
        None,
    )?;
    field(&v, "accessToken")
        .map(str::to_string)
        .ok_or(Error::Bot)
}
fn reaction(c: &Credentials, chat: &str, id: &str) -> Value {
    json!({"robotCode":c.id,"openMsgId":id,"openConversationId":chat,
        "emotionType":1,"emotionName":"OK"})
}

pub(super) fn acknowledge(guard: &Guard, c: &Credentials, chat: &str, id: &str) -> Result<()> {
    let t = token(guard, c)?;
    let result = api(
        guard,
        "/v1.0/robot/emotion/reply",
        reaction(c, chat, id),
        Some(&t),
    )?;
    if result["success"] == false
        || result
            .get("code")
            .is_some_and(|code| code != 0 && code != "0" && code != "OK")
    {
        return Err(Error::Rejected);
    }
    Ok(())
}

pub(super) fn receive(guard: &Guard, c: &Credentials, r: &Resource) -> Result<Payload> {
    let t = token(guard, c)?;
    let v = api(
        guard,
        "/v1.0/robot/messageFiles/download",
        json!({"robotCode":c.id,"downloadCode":r.location}),
        Some(&t),
    )?;
    download(
        guard,
        field(&v, "downloadUrl").ok_or(Error::Attachment)?,
        &[
            "dingtalk.com",
            "alicdn.com",
            "aliyuncs.com",
            "dingtalkapps.com",
        ],
    )
}

fn upload(guard: &Guard, access: &str, a: &Attachment) -> Result<String> {
    let boundary = format!("AT{}", uuid::Uuid::new_v4().simple());
    let (kind, mime) = if a.kind == Kind::Image {
        (
            "image",
            match image::guess_format(a.data.prefix()) {
                Ok(image::ImageFormat::Jpeg) => "image/jpeg",
                Ok(image::ImageFormat::Gif) => "image/gif",
                Ok(image::ImageFormat::WebP) => "image/webp",
                Ok(image::ImageFormat::Png) => "image/png",
                _ => "application/octet-stream",
            },
        )
    } else {
        ("file", "application/octet-stream")
    };
    let head=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"type\"\r\n\r\n{kind}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"media\"; filename=\"{}\"\r\nContent-Type: {mime}\r\n\r\n",a.name).into_bytes();
    let body = https::Body::Multipart {
        head,
        file: &a.data,
        tail: format!("\r\n--{boundary}--\r\n").into_bytes(),
    };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("access_token", access)
        .finish();
    let raw = https::multipart(
        guard,
        "oapi.dingtalk.com",
        &format!("/media/upload?{query}"),
        &format!("Content-Type: multipart/form-data; boundary={boundary}\r\n"),
        body,
    )?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| Error::Attachment)?;
    field(&v, "media_id")
        .map(str::to_owned)
        .ok_or(Error::Attachment)
}
fn message(c: &Credentials, user: &str, text: &str, file: Option<(&Attachment, String)>) -> Value {
    let (key, params) = match file {
        None => ("sampleText", json!({"content":text})),
        Some((a, id)) if a.kind == Kind::Image => ("sampleImageMsg", json!({"photoURL":id})),
        Some((a, id)) => (
            "sampleFile",
            json!({"mediaId":id,"fileName":a.name,"fileType":a.name.rsplit('.').next().unwrap_or("bin")}),
        ),
    };
    json!({"robotCode":c.id,"userIds":[user],"msgKey":key,"msgParam":params.to_string()})
}
pub(super) fn send(
    guard: &Guard,
    c: &Credentials,
    t: &str,
    user: &str,
    text: &str,
    a: Option<&Attachment>,
) -> Result<()> {
    let file = a
        .map(|a| upload(guard, t, a).map(|id| (a, id)))
        .transpose()?;
    let v = api(
        guard,
        "/v1.0/robot/oToMessages/batchSend",
        message(c, user, text, file),
        Some(t),
    )?;
    if field(&v, "processQueryKey").is_none()
        || ["invalidStaffIdList", "flowControlledStaffIdList"]
            .iter()
            .any(|k| v[k].as_array().is_some_and(|ids| !ids.is_empty()))
    {
        return Err(Error::Bot);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_replies_never_include_credentials_or_an_arbitrary_webhook() {
        let c = Credentials {
            id: "robot".into(),
            secret: "private".into(),
        };
        assert_eq!(
            reaction(&c, "private-chat", "incoming"),
            json!({
                "robotCode":"robot","openConversationId":"private-chat","openMsgId":"incoming",
                "emotionType":1,"emotionName":"OK"
            })
        );
        let a = Attachment {
            kind: Kind::File,
            name: "report.pdf".into(),
            data: vec![1].into(),
        };
        for (text, file, key) in [
            ("hello", None, "sampleText"),
            ("", Some((&a, "@media".into())), "sampleFile"),
        ] {
            let v = message(&c, "staff", text, file);
            assert_eq!(v["userIds"], json!(["staff"]));
            assert_eq!(v["msgKey"], key);
            assert!(!v.to_string().contains("private"));
            let body: Value = serde_json::from_str(v["msgParam"].as_str().unwrap()).unwrap();
            if text.is_empty() {
                assert_eq!(body["mediaId"], "@media");
            } else {
                assert_eq!(body["content"], "hello");
            }
        }
    }
}
