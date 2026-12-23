//! Small, synchronous WinHTTP client used only on remote chat workers.
//! No cookies, automatic redirects, credentials in diagnostic strings or logs.
use super::{Error, Guard, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err(Error::Network)
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper exclusively owns a non-null WinHTTP handle.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn check(success: i32) -> Result<()> {
    if success != 0 {
        Ok(())
    } else if std::io::Error::last_os_error().raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT as i32) {
        Err(Error::Timeout)
    } else {
        Err(Error::Network)
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub(super) fn request(
    guard: &Guard,
    host: &str,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> Result<Value> {
    guard.check()?;
    let mut headers = "iLink-App-Id: bot\r\niLink-App-ClientVersion: 196608\r\n".to_owned();
    if body.is_some() {
        let uin = STANDARD.encode((uuid::Uuid::new_v4().as_u128() as u32).to_string());
        headers.push_str(&format!("Content-Type: application/json\r\nAuthorizationType: ilink_bot_token\r\nX-WECHAT-UIN: {uin}\r\n"));
    }
    if let Some(value) = token {
        if value.is_empty() || value.len() > 8192 || !value.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Login);
        }
        headers.push_str(&format!("Authorization: Bearer {value}\r\n"));
    }
    let bytes = body.map(|v| v.to_string().into_bytes());
    let (output, _) = exchange(
        guard,
        host,
        path,
        &headers,
        bytes.as_deref(),
        1024 * 1024,
        false,
    )?;
    serde_json::from_slice(&output).map_err(|_| Error::Network)
}

pub(super) fn download(guard: &Guard, host: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
    exchange(guard, host, path, "", None, limit + 16, false).map(|(bytes, _)| bytes)
}

pub(super) fn upload(guard: &Guard, host: &str, path: &str, body: &[u8]) -> Result<String> {
    exchange(
        guard,
        host,
        path,
        "Content-Type: application/octet-stream\r\n",
        Some(body),
        65536,
        true,
    )?
    .1
    .ok_or(Error::Media)
}

pub(super) fn exchange(
    guard: &Guard,
    host: &str,
    path: &str,
    headers: &str,
    body: Option<&[u8]>,
    limit: usize,
    upload: bool,
) -> Result<(Vec<u8>, Option<String>)> {
    guard.check()?;
    let verb = wide(if body.is_some() { "POST" } else { "GET" });
    let bytes = body.unwrap_or_default();
    let len = u32::try_from(bytes.len()).map_err(|_| Error::Network)?;
    let agent = wide(concat!("AI-Terminal/", env!("CARGO_PKG_VERSION")));
    let (host, path, headers) = (wide(host), wide(path), wide(headers));
    let mut status = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let started = Instant::now();
    // SAFETY: synchronous calls, all null-terminated inputs, byte buffers and
    // handles live through their uses. Child handles drop before parents.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 5000, 5000, 8000, 40000))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled =
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
        check(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disabled as *const u32).cast(),
            size,
        ))?;
        guard.check()?;
        check(WinHttpSendRequest(
            req.0,
            if headers.len() == 1 {
                ptr::null()
            } else {
                headers.as_ptr()
            },
            (headers.len() - 1) as u32,
            if len == 0 {
                ptr::null()
            } else {
                bytes.as_ptr().cast()
            },
            len,
            len,
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, ptr::null_mut()))?;
        check(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            ptr::null_mut(),
        ))?;
        if status != 200 {
            // Retrying a receive must not mask a rejected login or a bad request.
            return Err(match status {
                408 | 429 | 500..=599 => Error::Network,
                _ => Error::Rejected,
            });
        }
        let param = if upload {
            let name = wide("x-encrypted-param");
            let mut value = [0u16; 8192];
            let mut len = std::mem::size_of_val(&value) as u32;
            check(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CUSTOM,
                name.as_ptr(),
                value.as_mut_ptr().cast(),
                &mut len,
                ptr::null_mut(),
            ))?;
            let value = String::from_utf16(&value[..len as usize / 2]).map_err(|_| Error::Media)?;
            if value.is_empty() || !value.bytes().all(|c| c.is_ascii_graphic()) {
                return Err(Error::Media);
            }
            Some(value)
        } else {
            None
        };
        let mut output = Vec::new();
        let mut buffer = [0u8; 16384];
        loop {
            guard.check()?;
            let mut count = 0;
            check(WinHttpReadData(
                req.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
            ))?;
            if count == 0 {
                break;
            }
            if output.len() + count as usize > limit || started.elapsed() > Duration::from_secs(55)
            {
                return Err(Error::Network);
            }
            output.extend_from_slice(&buffer[..count as usize]);
        }
        Ok((output, param))
    }
}
