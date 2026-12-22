//! Tencent iLink image messages. CDN requests are deliberately anonymous.
use super::{Account, Error, Guard, Result, Value, field, https, json};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fmt::Write;

#[path = "cng.rs"]
mod cng;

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

pub(super) fn download(guard: &Guard, image: &Value) -> Result<Vec<u8>> {
    let (host, path) = endpoint(&image["media"], None)?;
    let key = image_key(image)?;
    let bytes = https::download(guard, &host, &path)?;
    if let Some(key) = key {
        cng::crypt(&key, &bytes, false)
    } else {
        Ok(bytes)
    }
}

fn item(param: &str, key: &str, size: usize) -> Value {
    json!({"type":2,"image_item":{"media":{"encrypt_query_param":param,"aes_key":STANDARD.encode(key),"encrypt_type":1},"mid_size":size}})
}

pub(super) fn upload(guard: &Guard, account: &Account, data: &[u8]) -> Result<Value> {
    guard.check()?;
    let key = cng::random_key()?;
    let filekey = hex(&cng::random_key()?);
    let encrypted = cng::crypt(&key, data, true)?;
    let key = hex(&key);
    let digest = hex(&cng::upload_checksum(data)?);
    let reply = account.post(
        guard,
        "/ilink/bot/getuploadurl",
        json!({
            "filekey":filekey,"media_type":1,"to_user_id":account.owner,
            "rawsize":data.len(),"rawfilemd5":digest,"filesize":encrypted.len(),
            "no_need_thumb":true,"aeskey":key
        }),
    )?;
    let (host, path) = endpoint(&reply, Some(&filekey))?;
    let param = https::upload(guard, &host, &path, &encrypted)?;
    Ok(item(&param, &key, encrypted.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outgoing_image_and_tencent_key_encodings() {
        let k = [13; 16];
        let mut value = item("s+/=", &hex(&k), 32);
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
}
