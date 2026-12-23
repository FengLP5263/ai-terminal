//! Tencent iLink media messages. CDN requests are deliberately anonymous.
use super::{Account, Error, Guard, Result, Value, field, https, json};
use super::{Attachment, Kind};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fmt::Write;

use super::super::cng;

const CDN: &str = "novac2c.cdn.weixin.qq.com";

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}
fn parse_hex(key: &[u8]) -> Result<[u8; 16]> {
    if key.len() != 32 || !key.iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::Media);
    }
    let mut out = [0; 16];
    for (byte, pair) in out.iter_mut().zip(key.as_chunks::<2>().0) {
        *byte =
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).map_err(|_| Error::Media)?;
    }
    Ok(out)
}
fn image_key(image: &Value) -> Result<Option<[u8; 16]>> {
    if let Some(hex) = image["aeskey"].as_str().filter(|s| !s.is_empty()) {
        return parse_hex(hex.as_bytes()).map(Some);
    }
    let Some(encoded) = image["media"]["aes_key"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if encoded.len() > 64 {
        return Err(Error::Media);
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| Error::Media)?;
    if bytes.len() == 16 {
        Ok(bytes.try_into().ok())
    } else {
        parse_hex(&bytes).map(Some)
    }
}

fn endpoint(data: &Value, filekey: Option<&str>) -> Result<(String, String)> {
    let (op, full, param) = if filekey.is_some() {
        ("upload", "upload_full_url", "upload_param")
    } else {
        ("download", "full_url", "encrypt_query_param")
    };
    if let Some(link) = data[full].as_str().filter(|s| !s.is_empty()) {
        if link.len() > 16384 {
            return Err(Error::Media);
        }
        let u = url::Url::parse(link).map_err(|_| Error::Media)?;
        let host = u.host_str().ok_or(Error::Media)?;
        if u.scheme() != "https"
            || u.port().is_some()
            || !u.username().is_empty()
            || u.password().is_some()
            || !host.ends_with(".cdn.weixin.qq.com")
            || u.fragment().is_some()
            || u.path() != format!("/c2c/{op}")
        {
            return Err(Error::Media);
        }
        return Ok((host.to_owned(), u[url::Position::BeforePath..].to_owned()));
    }
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    q.append_pair(
        "encrypted_query_param",
        field(data, param).map_err(|_| Error::Media)?,
    );
    if let Some(key) = filekey {
        q.append_pair("filekey", key);
    }
    Ok((CDN.to_owned(), format!("/c2c/{op}?{}", q.finish())))
}

pub(super) fn download(guard: &Guard, kind: Kind, v: &Value) -> Result<Attachment> {
    let (host, path) = endpoint(&v["media"], None)?;
    let key = image_key(v)?;
    if kind != Kind::Image && key.is_none() {
        return Err(Error::Attachment);
    }
    let len = v["len"]
        .as_str()
        .and_then(|s| s.parse::<usize>().ok())
        .or_else(|| v["len"].as_u64().map(|n| n as usize));
    if len.is_some_and(|l| l > kind.limit()) {
        return Err(Error::Attachment);
    }
    let bytes = https::download(guard, &host, &path, kind.limit())?;
    let data = if let Some(key) = key {
        cng::crypt(&key, &bytes, false)?
    } else {
        bytes
    };
    if data.is_empty() || data.len() > kind.limit() || len.is_some_and(|l| l != data.len()) {
        return Err(Error::Attachment);
    }
    let name = match kind {
        Kind::Image => "image.png",
        Kind::File => v["file_name"].as_str().unwrap_or("file.bin"),
        Kind::Video => "video.mp4",
        Kind::Voice => match v["encode_type"].as_u64() {
            Some(1) => "voice.pcm",
            Some(4) => "voice.speex",
            Some(5) => "voice.amr",
            Some(6) => "voice.silk",
            Some(7) => "voice.mp3",
            Some(8) => "voice.ogg",
            _ => "voice.bin",
        },
    };
    Ok(Attachment {
        kind,
        name: name.to_owned(),
        data,
    })
}

// The iLink upload and message enumerations have different values.
// Only known SILK recordings are emitted as voice. Other audio stays a file.
pub(super) fn media_type(a: &Attachment) -> u8 {
    match a.kind {
        Kind::Image => 1,
        Kind::Video
            if a.name.to_ascii_lowercase().ends_with(".mp4")
                && a.data.get(4..8) == Some(b"ftyp") =>
        {
            2
        }
        Kind::Voice if a.data.starts_with(b"#!SILK_V3") || a.data.starts_with(b"\x02#!SILK_V3") => {
            4
        }
        _ => 3,
    }
}

fn item(a: &Attachment, param: &str, key: &str, size: usize) -> Value {
    let media =
        json!({"encrypt_query_param":param,"aes_key":STANDARD.encode(key),"encrypt_type":1});
    match media_type(a) {
        1 => json!({"type":2,"image_item":{"media":media,"mid_size":size}}),
        2 => json!({"type":5,"video_item":{"media":media,"video_size":size}}),
        4 => json!({"type":3,"voice_item":{"media":media,"encode_type":6}}),
        _ => {
            json!({"type":4,"file_item":{"media":media,"file_name":a.name,"len":a.data.len().to_string()}})
        }
    }
}
pub(super) fn upload(guard: &Guard, account: &Account, a: &Attachment) -> Result<Value> {
    guard.check()?;
    let data = &a.data;
    let key = cng::random_key()?;
    let filekey = hex(&cng::random_key()?);
    let encrypted = cng::crypt(&key, data, true)?;
    let key = hex(&key);
    let digest = hex(&cng::upload_checksum(data)?);
    let reply = account.post(
        guard,
        "/ilink/bot/getuploadurl",
        json!({
            "filekey":filekey,"media_type":media_type(a),"to_user_id":account.owner,
            "rawsize":data.len(),"rawfilemd5":digest,"filesize":encrypted.len(),
            "no_need_thumb":true,"aeskey":key
        }),
    )?;
    let (host, path) = endpoint(&reply, Some(&filekey))?;
    let param = https::upload(guard, &host, &path, &encrypted)?;
    Ok(item(a, &param, &key, encrypted.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outgoing_image_and_tencent_key_encodings() {
        let k = [13; 16];
        let mut value = item(&Attachment::image(vec![1]), "s+/=", &hex(&k), 32);
        assert_eq!(value["type"], 2);
        let image = &mut value["image_item"];
        assert_eq!(image_key(image).unwrap(), Some(k));
        assert_eq!(
            endpoint(&image["media"], None).unwrap().1,
            "/c2c/download?encrypted_query_param=s%2B%2F%3D"
        );
        image["media"]["aes_key"] = json!(STANDARD.encode([3; 16]));
        assert_eq!(image_key(image).unwrap(), Some([3; 16]));
        image["aeskey"] = json!(hex(&k));
        assert_eq!(image_key(image).unwrap(), Some(k));
        image["aeskey"] = json!("bad");
        assert!(image_key(image).is_err());
    }
    #[test]
    fn only_expected_tls_cdn_urls() {
        for url in [
            "https://127.0.0.1/c2c/download",
            "https://novac2c.cdn.weixin.qq.com@localhost/c2c/download",
            "https://novac2c.cdn.weixin.qq.com:1234/c2c/download",
            "http://novac2c.cdn.weixin.qq.com/c2c/download",
            "https://novac2c.cdn.weixin.qq.com/c2c/upload",
        ] {
            assert!(endpoint(&json!({"full_url":url}), None).is_err());
        }
        assert!(
            endpoint(
                &json!({"upload_full_url":"https://novac2c.cdn.weixin.qq.com/c2c/upload?s=key"}),
                Some("f")
            )
            .is_ok()
        );
        assert_eq!(
            endpoint(&json!({"upload_param":"a+/="}), Some("f"))
                .unwrap()
                .1,
            "/c2c/upload?encrypted_query_param=a%2B%2F%3D&filekey=f"
        );
    }

    #[test]
    fn html_delivery_uses_the_resumed_project_and_sends_a_wechat_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resumed");
        std::fs::create_dir(&root).unwrap();
        let name = "第九秒.html";
        let data = "<!doctype html><title>第九秒</title>".as_bytes();
        std::fs::write(dir.path().join(name), b"wrong project").unwrap();
        std::fs::write(root.join(name), data).unwrap();
        let path = root.join(name).to_str().unwrap().replace('\\', "/");
        for link in [
            format!("📄 [{name}]({name})"),
            format!("[📄 {name}](/{path})"),
            format!("[{name}](file:///{path})"),
            format!("📄 [`{name}`](sandbox:/{path})"),
            format!("[下载文件]({name})"),
            format!("[附件]({name})"),
        ] {
            let text = format!("{link}\n\n一个短故事，用浏览器就能打开。");
            let reply = super::super::Reply::collect(text, &root, vec![], None, &Guard::default());
            let mut sent = Vec::new();
            super::super::deliver(
                reply,
                |body| {
                    sent.push(body);
                    Ok(())
                },
                |a| {
                    assert_eq!(a.kind, Kind::File);
                    assert_eq!(a.data, data);
                    assert_eq!(media_type(a), 3);
                    Ok(item(a, "simulated", "key", 48))
                },
            )
            .unwrap();
            assert_eq!(sent.len(), 2, "{link}");
            let caption = sent[0]["text_item"]["text"].as_str().unwrap();
            assert!(caption.contains("一个短故事"));
            assert!(!caption.contains("](") && !caption.contains(&path));
            assert_eq!(sent[1]["type"], 4);
            assert_eq!(sent[1]["file_item"]["file_name"], name);
            assert_eq!(sent[1]["file_item"]["len"], data.len().to_string());
        }
    }

    #[test]
    fn outbound_attachment_uses_the_correct_upload_and_message_types() {
        for (name, kind, data, upload, message) in [
            ("示例.pdf", Kind::File, b"pdf".as_slice(), 3, 4),
            ("a.mp4", Kind::Video, b"1234ftyp", 2, 5),
            ("v.silk", Kind::Voice, b"\x02#!SILK_V3", 4, 3),
            ("a.wav", Kind::Voice, b"RIFF", 3, 4),
        ] {
            let a = Attachment {
                kind,
                name: name.into(),
                data: data.to_vec(),
            };
            assert_eq!(media_type(&a), upload);
            let v = item(&a, "q", "key", 16);
            assert_eq!(v["type"], message);
            if message == 4 {
                assert_eq!(v["file_item"]["file_name"], name);
                assert_eq!(v["file_item"]["len"], data.len().to_string());
            }
        }
    }
}
