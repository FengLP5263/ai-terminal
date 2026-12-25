//! WeCom AI bot long connections. https://github.com/WecomTeam/aibot-node-sdk
use super::*;

pub(super) fn receive(guard: &Guard, r: &Resource) -> Result<Payload> {
    let raw = download(
        guard,
        &r.location,
        &["weixin.qq.com", "wecom.work", "wecom.cn", "wework.qpic.cn"],
    )?;
    let data = if let Some(key) = &r.key {
        let key = STANDARD
            .decode(key)
            .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(key))
            .map_err(|_| Error::Media)?;
        cng::decrypt(
            guard,
            cng::DownloadKey::WeCom(key.try_into().map_err(|_| Error::Media)?),
            &raw,
        )?
    } else {
        raw
    };
    Ok(data)
}

fn upload(
    guard: &Guard,
    a: &Attachment,
    mut call: impl FnMut(&str, Value) -> Result<Value>,
) -> Result<Value> {
    const CHUNK: usize = 512 * 1024;
    let kind = match a.kind {
        Kind::Image => "image",
        Kind::Video if a.name.to_ascii_lowercase().ends_with(".mp4") => "video",
        Kind::Voice if a.name.to_ascii_lowercase().ends_with(".amr") => "voice",
        _ => "file",
    };
    let md5 = u128::from_be_bytes(cng::upload_checksum(guard, &a.data)?);
    let init = call(
        "aibot_upload_media_init",
        json!({"type":kind,"filename":a.name,
        "total_size":a.data.len(),"total_chunks":a.data.len().div_ceil(CHUNK as u64),"md5":format!("{md5:032x}")}),
    )?;
    let upload = field(&init["body"], "upload_id").ok_or(Error::Attachment)?;
    let mut i = 0u64;
    a.data.chunks(guard, CHUNK, |buf, _| {
        call(
            "aibot_upload_media_chunk",
            json!({"upload_id":upload,"chunk_index":i,"base64_data":STANDARD.encode(buf)}),
        )?;
        i += 1;
        Ok(())
    })?;
    let end = call("aibot_upload_media_finish", json!({"upload_id":upload}))?;
    let id = field(&end["body"], "media_id").ok_or(Error::Attachment)?;
    Ok(json!({"msgtype":kind,(kind):{"media_id":id}}))
}
pub(super) fn send(
    guard: &Guard,
    stream: &socket::Stream,
    user: &str,
    text: &str,
    a: Option<&Attachment>,
) -> Result<()> {
    let mut body = if let Some(file) = a {
        upload(guard, file, |cmd, body| stream.request(guard, cmd, body))?
    } else {
        json!({"msgtype":"markdown","markdown":{"content":text}})
    };
    body["chatid"] = json!(user);
    stream.request(guard, "aibot_send_msg", body)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunked_upload_uses_acknowledged_media_id() {
        let a = Attachment {
            kind: Kind::File,
            name: "report.pdf".into(),
            data: vec![7; 512 * 1024 + 1].into(),
        };
        let mut wire = Vec::new();
        let msg = upload(&Guard::default(), &a, |op, v| {
            wire.push((op.to_owned(), v));
            Ok(json!({"body":{"upload_id":"u","media_id":"m"}}))
        })
        .unwrap();
        assert_eq!(wire.len(), 4);
        assert_eq!(wire[0].1["total_chunks"], 2);
        assert_eq!(wire[2].1["chunk_index"], 1);
        assert_eq!(wire[2].1["base64_data"], "Bw==");
        assert_eq!(wire[3].1["upload_id"], "u");
        assert_eq!(msg, json!({"msgtype":"file","file":{"media_id":"m"}}));
        assert!(upload(&Guard::default(), &a, |_, _| Ok(json!({}))).is_err());
    }
}
