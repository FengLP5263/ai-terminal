//! Opt-in runtime test. Only the test owns a message pump, never the running app.
use super::*;
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Parent(windows_sys::Win32::Foundation::HWND);
impl Drop for Parent {
    fn drop(&mut self) {
        // SAFETY: this private hidden window belongs to this test thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn wait_for<T>(host: &Host, mut poll: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + TIMEOUT;
    loop {
        // SAFETY: dispatch only messages queued to the test STA.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024., 720.));
        host.update(&host.0.ctx, rect, true).unwrap();
        if let Some(result) = poll() {
            return result;
        }
        assert!(Instant::now() < end, "WebView2 did not respond");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn evaluate(host: &Host, script: &str) -> String {
    let (tx, rx) = mpsc::channel();
    let callback = ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
        status?;
        let _ = tx.send(value);
        Ok(())
    }));
    // SAFETY: the browser and callback live on the test STA.
    unsafe {
        host.0
            .browser
            .get()
            .unwrap()
            .web
            .ExecuteScript(&HSTRING::from(script), &callback)
            .unwrap();
    }
    wait_for(host, || rx.try_recv().ok())
}

fn expect(host: &Host, condition: &str) {
    let end = Instant::now() + Duration::from_secs(6);
    while evaluate(host, condition) != "true" {
        assert!(Instant::now() < end, "Page condition failed: {condition}");
    }
}

fn hidden_parent() -> Parent {
    // SAFETY: standard class, no user data and no parent or menu.
    Parent(unsafe {
        CreateWindowExW(
            0,
            w!("STATIC").0,
            w!("WebView2 test").0,
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            1050,
            780,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        )
    })
}

#[test]
#[ignore = "needs the installed Windows WebView2 Runtime"]
fn webview_click_navigation_and_local_assets() {
    let parent = hidden_parent();
    let hwnd = NonZeroIsize::new(parent.0 as isize).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let root = dir.path();
    std::fs::write(root.join("second.html"), r#"<link rel="stylesheet" href="app.css"><script src="app.js" defer></script><main></main>"#).unwrap();
    std::fs::write(
        root.join("app.js"),
        "document.querySelector('main').textContent = 'OK'",
    )
    .unwrap();
    std::fs::write(root.join("app.css"), "main { color: rgb(1, 2, 3) }").unwrap();
    let host = Host::start(
        &ctx,
        hwnd,
        root,
        Path::new("本地 #1.html"),
        Arc::from(include_str!(
            "../../../../tests/fixtures/preview/dynamic.html"
        )),
        false,
    )
    .unwrap();
    wait_for(&host, || host.ready().then_some(()));
    expect(
        &host,
        "document.querySelector('small')?.textContent.includes('90')",
    );
    evaluate(&host, "document.querySelector('button').click()");
    expect(
        &host,
        "document.querySelector('small')?.textContent.includes('34')",
    );
    evaluate(&host, "document.querySelector('nav a:last-child').click()");
    expect(&host, "document.querySelectorAll('article').length === 7");
    let rect = egui::Rect::from_min_size(egui::pos2(80., 64.), egui::vec2(640., 400.));
    host.update(&ctx, rect, false).unwrap();
    assert!(!host.0.visible.get());
    host.update(&ctx, rect, true).unwrap();
    assert!(host.0.visible.get());
    assert!(host.can_go_back());
    host.back();
    expect(&host, "document.querySelector('figure') !== null");
    assert!(host.can_go_forward());
    host.forward();
    expect(&host, "document.querySelectorAll('article').length === 7");
    evaluate(&host, "location.href = 'second.html'");
    expect(
        &host,
        "document.querySelector('main')?.textContent === 'OK' && getComputedStyle(document.querySelector('main')).color === 'rgb(1, 2, 3)'",
    );
    host.reload();
    expect(
        &host,
        "document.querySelector('main')?.textContent === 'OK'",
    );
    let profile = host.0.profile.as_ref().unwrap().path().to_owned();
    drop(host);
    finish_webview_cleanup();
    assert!(!profile.exists());
}

// A different origin with a real HTTP response. No traffic leaves this machine.
#[test]
#[ignore = "needs the installed Windows WebView2 Runtime and a loopback listener"]
fn webview_network_access_is_opt_in_and_revocable() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let parent = hidden_parent();
    let hwnd = NonZeroIsize::new(parent.0 as isize).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let (stop, done) = mpsc::channel::<()>();
    let (sent, hits) = mpsc::channel();
    let server = std::thread::spawn(move || {
        while matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) => panic!("{e}"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = BufReader::new(&stream);
            let mut line = String::new();
            if request.read_line(&mut line).is_err() || line.is_empty() {
                continue;
            }
            let (mime, body) = if line.starts_with("GET /app.js ") {
                ("text/javascript", "window.externalLoaded = true;")
            } else {
                ("text/plain", "api-ok")
            };
            let _ = sent.send(line);
            for header in request.lines() {
                if header.unwrap_or_default().is_empty() {
                    break;
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Private-Network: true\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let html: Arc<str> = format!(
        r#"<script src="{base}/app.js"></script>
        <script>fetch("{base}/api").then(r => r.text()).then(t => window.answer = t)
            .catch(() => window.answer = 'blocked');</script>"#
    )
    .into();
    for allowed in [false, true, false] {
        let host = Host::start(
            &ctx,
            hwnd,
            dir.path(),
            Path::new("test.html"),
            html.clone(),
            allowed,
        )
        .unwrap();
        wait_for(&host, || host.ready().then_some(()));
        expect(&host, "typeof window.answer === 'string'");
        let result = evaluate(&host, "[!!window.externalLoaded, window.answer]");
        let requests: Vec<_> = hits.try_iter().collect();
        if allowed {
            assert_eq!(result, r#"[true,"api-ok"]"#, "{requests:?}");
            for path in ["/app.js", "/api"] {
                assert!(
                    requests
                        .iter()
                        .any(|req| req.starts_with(&format!("GET {path} ")))
                );
            }
        } else {
            assert!(requests.is_empty(), "{requests:?}");
            assert_eq!(result, r#"[false,"blocked"]"#);
        }
    }
    drop(stop);
    server.join().unwrap();
    finish_webview_cleanup();
}
