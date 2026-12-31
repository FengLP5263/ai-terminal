//! Opt-in runtime test. Only the test owns a message pump, never the running app.
use super::*;
use std::{
    ptr::{null, null_mut},
    sync::mpsc,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Parent(windows_sys::Win32::Foundation::HWND);
impl raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError>
    {
        let raw =
            raw_window_handle::Win32WindowHandle::new(NonZeroIsize::new(self.0 as isize).unwrap());
        // SAFETY: the private parent outlives this borrowed handle.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw.into()) })
    }
}
impl Drop for Parent {
    fn drop(&mut self) {
        // SAFETY: this private hidden window belongs to this test thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[track_caller]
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
        Some("overview"),
    )
    .unwrap();
    wait_for(&host, || host.ready().then_some(()));
    expect(&host, "location.hash === '#overview'");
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
fn webview_loads_external_scripts_and_api_by_default() {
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
    {
        let host = Host::start(&ctx, hwnd, dir.path(), Path::new("test.html"), html, None).unwrap();
        wait_for(&host, || host.ready().then_some(()));
        expect(&host, "typeof window.answer === 'string'");
        let result = evaluate(&host, "[!!window.externalLoaded, window.answer]");
        let requests: Vec<_> = hits.try_iter().collect();
        assert_eq!(result, r#"[true,"api-ok"]"#, "{requests:?}");
        for path in ["/app.js", "/api"] {
            assert!(
                requests
                    .iter()
                    .any(|req| req.starts_with(&format!("GET {path} ")))
            );
        }
    }
    // A web tab uses the same STA machinery but no project resource mapping.
    {
        let nav = Navigation::new(&ctx, Some(format!("{base}/api")));
        let host = Host::website(&ctx, hwnd, nav.clone()).unwrap();
        wait_for(&host, || host.ready().then_some(()));
        expect(
            &host,
            "document.body && document.body.innerText.includes('api-ok')",
        );
        let initial = evaluate(&host, "window.devicePixelRatio")
            .parse::<f64>()
            .unwrap();
        let app_scale = ctx.zoom_factor();
        assert!(nav.set_zoom(150));
        expect(
            &host,
            &format!("Math.abs(window.devicePixelRatio / {initial} - 1.5) < 0.02"),
        );
        assert_eq!(ctx.zoom_factor(), app_scale);
        // SAFETY: inspect only the controller created on this private STA.
        unsafe {
            let controller = &host.0.browser.get().unwrap().controller;
            let mut enabled = BOOL::default();
            controller
                .CoreWebView2()
                .unwrap()
                .Settings()
                .unwrap()
                .IsZoomControlEnabled(&mut enabled)
                .unwrap();
            assert!(enabled.as_bool());
            let mut factor = 0.;
            controller.ZoomFactor(&mut factor).unwrap();
            assert!((factor - 1.5).abs() < 0.01);
        }
        nav.zoom_step(0);
        expect(
            &host,
            &format!("Math.abs(window.devicePixelRatio / {initial} - 1) < 0.02"),
        );
        evaluate(
            &host,
            "document.title='Web tab'; history.pushState({}, '', '/second')",
        );
        wait_for(&host, || {
            (nav.title.borrow().as_str() == "Web tab"
                && *nav.url.borrow() == format!("{base}/second")
                && host.can_go_back())
            .then_some(())
        });
        host.back();
        wait_for(&host, || {
            (*nav.url.borrow() == format!("{base}/api") && host.can_go_forward()).then_some(())
        });
        crate::window_frame::apply_dark(&parent);
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};
        // SAFETY: only the private test STA and its own WebView2 are involved.
        unsafe {
            host.0
                .browser
                .get()
                .unwrap()
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                .unwrap();
            wait_for(&host, || (IsChild(parent.0, GetFocus()) != 0).then_some(()));
            assert_eq!(GetActiveWindow(), parent.0);
            let web_focus = GetFocus();
            SendMessageW(parent.0, WM_MOUSEMOVE, 0, (18 << 16) | 200);
            assert_eq!(GetFocus(), web_focus, "hover must leave the page focused");
            SendMessageW(parent.0, WM_LBUTTONDOWN, 1, (18 << 16) | 200);
            SendMessageW(parent.0, WM_LBUTTONUP, 0, (18 << 16) | 200);
            assert_eq!(
                GetFocus(),
                parent.0,
                "clicking the native address bar must return keyboard focus to the parent"
            );
        }
        host.hide();
        assert!(!host.0.visible.get());
    }
    drop(stop);
    server.join().unwrap();
    finish_webview_cleanup();
}

#[test]
#[ignore = "needs the installed Windows WebView2 Runtime"]
fn web_tab_loads_large_encoded_local_html_and_explicit_history() {
    use crate::project_preview::web::address;
    let parent = hidden_parent();
    let hwnd = NonZeroIsize::new(parent.0 as isize).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ctx = egui::Context::default();
    let path = root.join("聚合App-3.1.7-资讯图文版.html");
    let mut bytes =
        b"<!doctype html><meta charset=utf-8><link rel=stylesheet href=style.css><!--".to_vec();
    let tail = b"--><main>Local</main><script src=app.js></script>";
    bytes.resize(20_522_730 - tail.len(), b' ');
    bytes.extend_from_slice(tail);
    std::fs::write(&path, bytes).unwrap();
    std::fs::write(root.join("style.css"), "main { color: rgb(12, 34, 56) }").unwrap();
    std::fs::write(root.join("app.js"), "document.title = 'Local ready'").unwrap();
    let next = root.join("second.htm");
    std::fs::write(&next, "<title>Second</title>").unwrap();
    let file = url::Url::from_file_path(&path).unwrap();
    let url = address(file.path().trim_start_matches('/')).unwrap();
    let nav = Navigation::new(&ctx, Some(url.clone()));
    let host = Host::website(&ctx, hwnd, nav.clone()).unwrap();
    wait_for(&host, || host.ready().then_some(()));
    expect(
        &host,
        "document.title === 'Local ready' && getComputedStyle(document.querySelector('main')).color === 'rgb(12, 34, 56)'",
    );
    assert_eq!(*nav.url.borrow(), url);
    let second = address(next.to_str().unwrap()).unwrap();
    nav.set_url(second.clone());
    host.navigate(&second).unwrap();
    wait_for(&host, || {
        (nav.title.borrow().as_str() == "Second" && host.can_go_back()).then_some(())
    });
    host.back();
    wait_for(&host, || {
        (*nav.url.borrow() == url
            && nav.title.borrow().as_str() == "Local ready"
            && host.can_go_forward())
        .then_some(())
    });
    host.forward();
    wait_for(&host, || {
        (*nav.url.borrow() == second && nav.title.borrow().as_str() == "Second").then_some(())
    });
    drop(host);
    finish_webview_cleanup();
}
