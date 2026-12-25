//! Bounded HTTPS downloads using Windows' system proxy and certificate store.
use std::{
    ffi::c_void,
    io, ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) struct ResponseLimits {
    bytes: usize,
    duration: Duration,
    receive_timeout_ms: i32,
    retries: usize,
    anonymous: bool,
}

impl ResponseLimits {
    pub(crate) fn manifest(bytes: usize) -> Self {
        Self {
            bytes,
            duration: Duration::from_secs(60),
            receive_timeout_ms: 15_000,
            retries: 0,
            anonymous: false,
        }
    }

    pub(crate) fn archive(bytes: usize) -> Self {
        // A slow connection can make steady progress for several minutes.
        // WinHTTP still applies its shorter timeout to stalled network operations.
        Self {
            bytes,
            duration: Duration::from_secs(20 * 60),
            receive_timeout_ms: 45_000,
            retries: 3,
            anonymous: false,
        }
    }

    pub(crate) fn with_budget(mut self, duration: Duration, retries: usize) -> Self {
        self.duration = duration;
        self.retries = retries;
        self
    }

    fn check(&self, received: usize, elapsed: Duration) -> io::Result<()> {
        if received > self.bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The update response exceeds its size limit",
            ));
        }
        if elapsed >= self.duration {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "The update transfer timed out after {} seconds ({} bytes received)",
                    self.duration.as_secs(),
                    received
                ),
            ));
        }
        Ok(())
    }
}

/// Public document resources never inherit credentials or follow redirects.
pub(crate) fn image(url: &url::Url, bytes: usize) -> io::Result<Vec<u8>> {
    let limits = ResponseLimits {
        bytes,
        duration: Duration::from_secs(12),
        receive_timeout_ms: 5_000,
        retries: 0,
        anonymous: true,
    };
    let host = url.domain().ok_or(io::ErrorKind::InvalidInput)?;
    get(
        host,
        &url[url::Position::BeforePath..url::Position::AfterQuery],
        limits,
        |_| {},
    )
}

pub(crate) fn get(
    host: &str,
    path: &str,
    limits: ResponseLimits,
    mut report: impl FnMut(usize),
) -> io::Result<Vec<u8>> {
    receive_all(&limits, |began, bytes| {
        receive(host, path, &limits, began, bytes, &mut report)
    })
}

fn receive_all(
    limits: &ResponseLimits,
    mut attempt: impl FnMut(Instant, &mut Vec<u8>) -> io::Result<()>,
) -> io::Result<Vec<u8>> {
    let began = Instant::now();
    let mut bytes = Vec::with_capacity(limits.bytes.min(2 * 1024 * 1024));
    let mut retries = limits.retries;
    loop {
        limits.check(bytes.len(), began.elapsed())?;
        match attempt(began, &mut bytes) {
            Ok(()) => return Ok(bytes),
            Err(error) if retries > 0 && can_resume(&error) => retries -= 1,
            Err(error) if error.raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT as i32) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "Update server stopped responding ({} bytes received)",
                        bytes.len()
                    ),
                ));
            }
            Err(error) => return Err(error),
        }
    }
}

fn can_resume(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::UnexpectedEof
        || error.raw_os_error().is_some_and(|code| {
            matches!(
                code as u32,
                ERROR_WINHTTP_TIMEOUT
                    | ERROR_WINHTTP_CONNECTION_ERROR
                    | ERROR_WINHTTP_CANNOT_CONNECT
            )
        })
}

fn receive(
    host: &str,
    path: &str,
    limits: &ResponseLimits,
    began: Instant,
    bytes: &mut Vec<u8>,
    report: &mut impl FnMut(usize),
) -> io::Result<()> {
    let offset = bytes.len();
    let range =
        (0 < offset && offset < limits.bytes).then(|| wide(&format!("Range: bytes={offset}-\r\n")));
    let agent = wide(concat!("ai-terminal/", env!("CARGO_PKG_VERSION")));
    let host = wide(host);
    let mut status = 0u32;
    let mut status_size = std::mem::size_of::<u32>() as u32;
    let (request, _connection, _session) = unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(
            session.0,
            5_000,
            5_000,
            10_000,
            limits.receive_timeout_ms,
        ))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let path = wide(path);
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            ptr::null(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let (option, value) = if limits.anonymous {
            (
                WINHTTP_OPTION_DISABLE_FEATURE,
                WINHTTP_DISABLE_COOKIES
                    | WINHTTP_DISABLE_REDIRECTS
                    | WINHTTP_DISABLE_AUTHENTICATION,
            )
        } else {
            (
                WINHTTP_OPTION_REDIRECT_POLICY,
                WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            )
        };
        check(WinHttpSetOption(
            request.0,
            option,
            (&value as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        ))?;
        check(WinHttpSendRequest(
            request.0,
            range.as_ref().map_or(ptr::null(), |header| header.as_ptr()),
            range.as_ref().map_or(0, |header| (header.len() - 1) as u32),
            ptr::null(),
            0,
            0,
            0,
        ))?;
        check(WinHttpReceiveResponse(request.0, ptr::null_mut()))?;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut status_size,
            ptr::null_mut(),
        ))?;
        (request, connection, session)
    };
    match status {
        // Some servers ignore Range and send the complete body.
        200 => {
            if offset != 0 {
                bytes.clear();
                report(0);
            }
        }
        206 if range.is_some() => verify_content_range(&request, offset, limits.bytes)?,
        404 => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Update server HTTP 404",
            ));
        }
        _ => return Err(io::Error::other(format!("Update server HTTP {status}"))),
    }
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let mut read = 0u32;
        check(unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        })?;
        let read = read as usize;
        limits.check(bytes.len() + read, began.elapsed())?;
        if read == 0 {
            if limits.retries > 0 && bytes.len() != limits.bytes {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "Update server stopped sending the ZIP after {} bytes",
                        bytes.len()
                    ),
                ));
            }
            return Ok(());
        }
        bytes.extend_from_slice(&buffer[..read]);
        report(bytes.len());
    }
}

fn verify_content_range(request: &Handle, offset: usize, total: usize) -> io::Result<()> {
    let mut buffer = [0u16; 128];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    check(unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_RANGE,
            ptr::null(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
        )
    })?;
    let header = String::from_utf16_lossy(&buffer[..size as usize / 2]);
    if !range_matches(&header, offset, total) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Update server returned a mismatched range for the interrupted update",
        ));
    }
    Ok(())
}

fn range_matches(header: &str, offset: usize, total: usize) -> bool {
    header.trim() == format!("bytes {offset}-{}/{total}", total - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_archive_only_accepts_the_remaining_bytes() {
        assert!(range_matches("bytes 500-999/1000", 500, 1000));
        for header in [
            "bytes 0-999/1000",
            "bytes 500-998/1000",
            "bytes 500-999/2000",
        ] {
            assert!(!range_matches(header, 500, 1000));
        }
        assert!(can_resume(&io::Error::from_raw_os_error(
            ERROR_WINHTTP_TIMEOUT as i32
        )));
        assert!(can_resume(&io::ErrorKind::UnexpectedEof.into()));
        assert!(!can_resume(&io::ErrorKind::InvalidData.into()));
    }

    #[test]
    fn a_connection_timeout_preserves_the_prefix_and_retries() {
        let mut calls = 0;
        let bytes = receive_all(&ResponseLimits::archive(6), |_, bytes| {
            calls += 1;
            if calls == 1 {
                assert!(bytes.is_empty());
                bytes.extend_from_slice(b"zip");
                return Err(io::Error::from_raw_os_error(ERROR_WINHTTP_TIMEOUT as i32));
            }
            assert_eq!(bytes, b"zip");
            bytes.extend_from_slice(b"end");
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(bytes, b"zipend");
    }

    #[test]
    fn an_archive_gives_up_after_three_retries() {
        let mut calls = 0;
        let error = receive_all(&ResponseLimits::archive(6), |_, _| {
            calls += 1;
            Err(io::Error::from_raw_os_error(ERROR_WINHTTP_TIMEOUT as i32))
        })
        .unwrap_err();
        assert_eq!(calls, 4);
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn a_slow_archive_can_finish_after_the_old_three_minute_deadline() {
        let size = 12 * 1024 * 1024;
        let archive = ResponseLimits::archive(size);
        let manifest = ResponseLimits::manifest(64 * 1024);

        assert!(archive.check(size, Duration::from_secs(240)).is_ok());
        assert_eq!(
            archive
                .check(size + 1, Duration::from_secs(240))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            archive
                .check(size - 1, Duration::from_secs(20 * 60))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            manifest
                .check(1024, Duration::from_secs(60))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
    }
}
