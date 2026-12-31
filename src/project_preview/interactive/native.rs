//! All WebView2 objects and callbacks stay on the winit STA. Never nest a message pump.
use super::resources::{CONTENT_POLICY, HTML, MAX_PENDING, Resources};
use super::web::{Navigation, allow_local, local_path, web_url};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    num::NonZeroIsize,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::SHCreateMemStream,
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

const TIMEOUT: Duration = Duration::from_secs(20);
pub(super) struct Host(Rc<State>);
enum Content {
    Local(Box<Resources>),
    Web(Rc<Navigation>),
}
struct State {
    ctx: egui::Context,
    started: Instant,
    failed: Cell<bool>,
    loaded: Cell<bool>,
    visible: Cell<bool>,
    bounds: Cell<Option<(RECT, f64)>>,
    browser: OnceCell<Browser>,
    content: Content,
    pending: RefCell<VecDeque<Deferred>>,
    profile: Option<tempfile::TempDir>,
    _apartment: Apartment,
}
struct Browser {
    controller: ICoreWebView2Controller,
    web: ICoreWebView2,
    env: ICoreWebView2Environment,
}
struct Deferred {
    request: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}
impl Drop for Deferred {
    fn drop(&mut self) {
        // SAFETY: the request's deferral is completed exactly once on the STA.
        unsafe {
            let _ = self.deferral.Complete();
        }
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: matches this host's successful CoInitializeEx, including S_FALSE.
        unsafe {
            CoUninitialize();
        }
    }
}

// Controllers live on the UI thread. Keep only worker handles here, and
// drain them after eframe has destroyed the windows, never during a frame.
thread_local! {
    static CLEANUP: RefCell<Vec<std::thread::JoinHandle<()>>> = const { RefCell::new(Vec::new()) };
}

pub fn finish_webview_cleanup() {
    for job in CLEANUP.take() {
        let _ = job.join();
    }
}

fn cleanup_profile(mut profile: tempfile::TempDir) {
    // WebView2 may retain file locks for several seconds after Close().
    let worker = std::thread::Builder::new()
        .name("webview-cleanup".into())
        .spawn(move || {
            for delay in [150, 350, 800, 1200, 2000, 2000, 2000] {
                std::thread::sleep(Duration::from_millis(delay));
                match std::fs::remove_dir_all(profile.path()) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => continue,
                }
                // Do not remove a path again after relinquishing it.
                profile.disable_cleanup(true);
                return;
            }
        });
    if let Ok(worker) = worker {
        CLEANUP.with_borrow_mut(|jobs| {
            jobs.retain(|job| !job.is_finished());
            jobs.push(worker);
        });
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(browser) = self.browser.take() {
            // SAFETY: callbacks only hold Weak<State>. Cancel navigation before releasing deferrals.
            unsafe {
                let _ = browser.web.Stop();
                self.pending.get_mut().clear();
                let _ = browser.controller.Close();
            }
        }
        if let Some(profile) = self.profile.take() {
            cleanup_profile(profile);
        }
    }
}

impl Host {
    pub fn start(
        ctx: &egui::Context,
        hwnd: NonZeroIsize,
        root: &Path,
        path: &Path,
        source: Arc<str>,
        anchor: Option<&str>,
    ) -> Result<Self> {
        let resources =
            Resources::new(ctx.clone(), root, path, source, anchor).map_err(|_| E_FAIL)?;
        Self::create(ctx, hwnd, Content::Local(Box::new(resources)))
    }

    pub(super) fn website(
        ctx: &egui::Context,
        hwnd: NonZeroIsize,
        nav: Rc<Navigation>,
    ) -> Result<Self> {
        Self::create(ctx, hwnd, Content::Web(nav))
    }

    fn create(ctx: &egui::Context, hwnd: NonZeroIsize, content: Content) -> Result<Self> {
        // SAFETY: winit provides the HWND and pumps this same thread's STA.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        let apartment = Apartment;
        let profile = tempfile::Builder::new()
            .prefix("ai-terminal-webview-")
            .tempdir()
            .map_err(|_| E_FAIL)?;
        let folder = HSTRING::from(profile.path().as_os_str());
        let state = Rc::new(State {
            ctx: ctx.clone(),
            started: Instant::now(),
            failed: Cell::default(),
            loaded: Cell::default(),
            visible: Cell::default(),
            bounds: Cell::default(),
            browser: OnceCell::new(),
            content,
            pending: RefCell::default(),
            profile: Some(profile),
            _apartment: apartment,
        });
        let weak = Rc::downgrade(&state);
        let complete =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                let Some(state) = weak.upgrade() else {
                    return Ok(());
                };
                let result = status.and_then(|_| state.create_controller(hwnd, env.ok_or(E_FAIL)?));
                if result.is_err() {
                    state.fail();
                }
                Ok(())
            }));
        // SAFETY: installed Evergreen runtime, isolated writable profile and a COM-owned completion handler.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &folder,
                None::<&ICoreWebView2EnvironmentOptions>,
                &complete,
            )?;
        }
        ctx.request_repaint_after(TIMEOUT);
        Ok(Self(state))
    }

    pub fn ready(&self) -> bool {
        self.0.loaded.get()
    }
    pub fn update(&self, ctx: &egui::Context, area: egui::Rect, visible: bool) -> Result<()> {
        let state = &self.0;
        // A slow site is not a runtime startup failure. Once the controller
        // exists, WebView2 owns the network timeout and its error page.
        let starting = match state.content {
            Content::Web(_) => state.browser.get().is_none(),
            Content::Local(_) => !self.ready(),
        };
        if state.failed.get() || (starting && state.started.elapsed() >= TIMEOUT) {
            return Err(E_FAIL.into());
        }
        let Some(browser) = state.browser.get() else {
            return Ok(());
        };
        if let Content::Local(resources) = &state.content {
            while let Ok(response) = resources.results.try_recv() {
                let request = state.pending.borrow_mut().pop_front().ok_or(E_FAIL)?;
                let content = response.as_ref().map(|r| (r.mime, r.bytes.as_ref()));
                respond(&browser.env, &request.request, content)?;
            }
        }
        let ppp = ctx.pixels_per_point();
        let bounds = RECT {
            left: (area.left() * ppp).round() as i32,
            top: (area.top() * ppp).round() as i32,
            right: (area.right() * ppp).round() as i32,
            bottom: (area.bottom() * ppp).round() as i32,
        };
        let zoom = match &state.content {
            Content::Local(_) => f64::from(ctx.zoom_factor()),
            Content::Web(_) => 1.0,
        };
        let show = visible && self.ready();
        // SAFETY: physical bounds are relative to the parent client area. WebView2 handles OS DPI.
        unsafe {
            if state.bounds.get() != Some((bounds, zoom)) {
                match &state.content {
                    Content::Web(_) => browser.controller.SetBounds(bounds)?,
                    Content::Local(_) => browser.controller.SetBoundsAndZoomFactor(bounds, zoom)?,
                }
                state.bounds.set(Some((bounds, zoom)));
            }
            if let Content::Web(nav) = &state.content
                && nav.zoom_pending.replace(false)
            {
                browser
                    .controller
                    .SetZoomFactor(f64::from(nav.zoom.get()) / 100.)?;
            }
            if state.visible.get() != show {
                browser.controller.SetIsVisible(show)?;
                state.visible.set(show);
            }
        }
        Ok(())
    }
    pub fn can_go_back(&self) -> bool {
        self.history(true)
    }
    pub fn can_go_forward(&self) -> bool {
        self.history(false)
    }
    fn history(&self, back: bool) -> bool {
        let Some(b) = self.0.browser.get() else {
            return false;
        };
        let mut enabled = BOOL::default();
        // SAFETY: synchronous STA query into a stack out-parameter.
        unsafe {
            if back {
                b.web.CanGoBack(&mut enabled)
            } else {
                b.web.CanGoForward(&mut enabled)
            }
        }
        .is_ok()
            && enabled.as_bool()
    }
    pub(super) fn hide(&self) {
        if self.0.visible.replace(false)
            && let Some(browser) = self.0.browser.get()
        {
            // SAFETY: only called from the owning GUI thread.
            unsafe {
                let _ = browser.controller.SetIsVisible(false);
            }
        }
    }
    pub(super) fn navigate(&self, url: &str) -> Result<()> {
        if let Some(browser) = self.0.browser.get() {
            // SAFETY: URI has already been checked by the tab. If the controller
            // is not ready, configure reads the most recent address.
            unsafe {
                browser.web.Navigate(&HSTRING::from(url))?;
            }
        }
        Ok(())
    }
    pub fn reload(&self) {
        self.command(|web| unsafe { web.Reload() });
    }
    pub fn forward(&self) {
        self.command(|web| unsafe { web.GoForward() });
    }
    pub fn back(&self) {
        self.command(|web| unsafe { web.GoBack() });
    }
    fn command(&self, run: impl FnOnce(&ICoreWebView2) -> Result<()>) {
        if let Some(b) = self.0.browser.get() {
            let _ = run(&b.web);
        }
    }
}

impl State {
    fn wake(&self) {
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    fn fail(&self) {
        self.failed.set(true);
        self.wake();
    }

    fn create_controller(
        self: &Rc<Self>,
        hwnd: NonZeroIsize,
        env: ICoreWebView2Environment,
    ) -> Result<()> {
        let weak = Rc::downgrade(self);
        let runtime = env.cast::<ICoreWebView2Environment10>()?;
        let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |status, controller| {
                let Some(state) = weak.upgrade() else {
                    if let Some(controller) = controller {
                        unsafe {
                            let _ = controller.Close();
                        }
                    }
                    return Ok(());
                };
                if status
                    .and_then(|_| state.configure(controller.ok_or(E_FAIL)?, env))
                    .is_err()
                {
                    state.fail();
                }
                Ok(())
            },
        ));
        // SAFETY: hwnd belongs to the root frame. InPrivate avoids reusing cookies and storage.
        unsafe {
            let options = runtime.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(true)?;
            runtime.CreateCoreWebView2ControllerWithOptions(
                HWND(hwnd.get() as *mut _),
                &options,
                &done,
            )
        }
    }

    fn configure(
        self: &Rc<Self>,
        controller: ICoreWebView2Controller,
        env: ICoreWebView2Environment,
    ) -> Result<()> {
        // SAFETY: all COM handlers are installed on the creating STA before first navigation.
        unsafe {
            controller.SetIsVisible(false)?;
            let web = controller.CoreWebView2()?;
            let browser = self.browser.get_or_init(|| Browser {
                controller,
                web,
                env,
            });
            let web = &browser.web;
            browser
                .controller
                .cast::<ICoreWebView2Controller4>()?
                .SetAllowExternalDrop(false)?;
            let mut token = 0;
            let start = match &self.content {
                Content::Local(resources) => {
                    restrict(web, None)?;
                    self.configure_local(web)?;
                    resources.start.clone()
                }
                Content::Web(nav) => {
                    restrict(web, Some(nav))?;
                    configure_zoom(&browser.controller, nav)?;
                    self.configure_web(web, nav)?;
                    nav.url.borrow().clone()
                }
            };
            let weak = Rc::downgrade(self);
            web.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                    if let Some(state) = weak.upgrade() {
                        state.wake();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            web.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    if let Some(state) = weak.upgrade() {
                        state.fail();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            self.wake();
            web.Navigate(&HSTRING::from(start))?;
        }
        Ok(())
    }
    fn configure_local(self: &Rc<Self>, web: &ICoreWebView2) -> Result<()> {
        // SAFETY: only a local preview installs the project resource handler.
        unsafe {
            let mut token = 0;
            let weak = Rc::downgrade(self);
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        let url = take_pwstr(uri);
                        if let Some(state) = weak.upgrade()
                            && let Content::Local(resources) = &state.content
                            && let Some(path) = resources.route(&url)
                            && crate::project_media::html_path(&path)
                        {
                            args.SetCancel(false)?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            web.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            let weak = Rc::downgrade(self);
            web.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let args = args.ok_or(E_FAIL)?;
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    let state = weak.upgrade().ok_or(E_FAIL)?;
                    let Content::Local(resources) = &state.content else {
                        return Err(E_FAIL.into());
                    };
                    if resources.use_network(&url) {
                        return Ok(());
                    }
                    let environment = &state.browser.get().ok_or(E_FAIL)?.env;
                    if let Some(path) = resources.route(&url) {
                        if let Some(source) = resources.saved(&path) {
                            return respond(environment, &args, Some((HTML, source)));
                        }
                        if state.pending.borrow().len() < MAX_PENDING {
                            let deferral = args.GetDeferral()?;
                            if resources.request(path) {
                                state.pending.borrow_mut().push_back(Deferred {
                                    request: args,
                                    deferral,
                                });
                                return Ok(());
                            }
                            let result = respond(environment, &args, None);
                            deferral.Complete()?;
                            return result;
                        }
                    }
                    respond(environment, &args, None)
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let Some(state) = weak.upgrade() {
                        let mut ok = BOOL::default();
                        args.ok_or(E_FAIL)?.IsSuccess(&mut ok)?;
                        if ok.as_bool() {
                            state.loaded.set(true);
                        } else if !state.loaded.get() {
                            state.fail();
                        }
                        state.wake();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    fn configure_web(self: &Rc<Self>, web: &ICoreWebView2, nav: &Rc<Navigation>) -> Result<()> {
        // SAFETY: callbacks are registered on the controller's STA. They keep
        // no strong reference to the controller and never access project data.
        unsafe {
            let mut token = 0;
            let page = nav.clone();
            web.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let args = args.ok_or(E_FAIL)?;
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    if !web_url(&url) {
                        let mut redirected = BOOL::default();
                        args.IsRedirected(&mut redirected)?;
                        let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                        let history = args
                            .cast::<ICoreWebView2NavigationStartingEventArgs3>()
                            .and_then(|args| args.NavigationKind(&mut kind))
                            .is_ok()
                            && kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD;
                        if !allow_local(&page.url.borrow(), &url, history, redirected.as_bool()) {
                            return args.SetCancel(true);
                        }
                    }
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    page.started(id);
                    Ok(())
                })),
                &mut token,
            )?;
            let page = nav.clone();
            let weak = Rc::downgrade(self);
            web.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |web, _| {
                    let mut src = PWSTR::null();
                    web.ok_or(E_FAIL)?.Source(&mut src)?;
                    let url = take_pwstr(src);
                    if web_url(&url) || local_path(&url).is_some() {
                        page.set_url(url);
                        // Show the committed page while its subresources load.
                        if let Some(state) = weak.upgrade() {
                            state.loaded.set(true);
                            state.wake();
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let page = nav.clone();
            web.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |web, _| {
                    let mut title = PWSTR::null();
                    web.ok_or(E_FAIL)?.DocumentTitle(&mut title)?;
                    let name = take_pwstr(title);
                    page.title
                        .replace(name.chars().filter(|c| !c.is_control()).take(160).collect());
                    page.wake();
                    Ok(())
                })),
                &mut token,
            )?;
            let weak = Rc::downgrade(self);
            let page = nav.clone();
            web.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let args = args.ok_or(E_FAIL)?;
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    let mut ok = BOOL::default();
                    args.IsSuccess(&mut ok)?;
                    if let Some(state) = weak.upgrade()
                        && page.completed(id, ok.as_bool())
                    {
                        state.loaded.set(true);
                        state.wake();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
}

fn configure_zoom(controller: &ICoreWebView2Controller, nav: &Rc<Navigation>) -> Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_0, VK_ADD, VK_CONTROL, VK_MENU, VK_NUMPAD0, VK_OEM_MINUS, VK_OEM_PLUS,
        VK_SUBTRACT,
    };
    // SAFETY: callbacks run on the owning STA. Retain only tab state and defer
    // controller writes until the next frame, outside the synchronous key event.
    unsafe {
        let mut token = 0;
        let page = nav.clone();
        controller.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
                let mut factor = 1.;
                sender.ok_or(E_FAIL)?.ZoomFactor(&mut factor)?;
                let percent = (factor * 100.).round() as u16;
                if !page.zoom_pending.get() && page.zoom.replace(percent) != percent {
                    page.wake();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let page = nav.clone();
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let args = args.ok_or(E_FAIL)?;
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    || GetKeyState(i32::from(VK_CONTROL)) >= 0
                    || GetKeyState(i32::from(VK_MENU)) < 0
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                let step = match key as u16 {
                    VK_ADD | VK_OEM_PLUS => 1,
                    VK_SUBTRACT | VK_OEM_MINUS => -1,
                    VK_0 | VK_NUMPAD0 => 0,
                    _ => return Ok(()),
                };
                args.SetHandled(true)?;
                page.zoom_step(step);
                Ok(())
            })),
            &mut token,
        )?;
        nav.zoom_pending.set(nav.zoom.get() != 100);
    }
    Ok(())
}

fn restrict(web: &ICoreWebView2, website: Option<&Rc<Navigation>>) -> Result<()> {
    // SAFETY: configuration precedes navigation. No native objects, messages or permission grants.
    unsafe {
        let settings = web.Settings()?;
        settings.SetIsScriptEnabled(true)?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(website.is_some())?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let private = settings.cast::<ICoreWebView2Settings4>()?;
        private.SetIsPasswordAutosaveEnabled(false)?;
        private.SetIsGeneralAutofillEnabled(false)?;
        let mut token = 0;
        let page = website.cloned();
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let args = args.ok_or(E_FAIL)?;
                args.SetHandled(true)?;
                if let Some(page) = &page {
                    let mut clicked = BOOL::default();
                    args.IsUserInitiated(&mut clicked)?;
                    if clicked.as_bool() {
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        let url = take_pwstr(uri);
                        if web_url(&url) {
                            page.follow.replace(Some(url));
                            page.wake();
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        let online = website.is_some();
        web.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let args = args.ok_or(E_FAIL)?;
                if online {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    if url == "about:blank" || url == "about:srcdoc" || web_url(&url) {
                        return Ok(());
                    }
                }
                args.SetCancel(true)
            })),
            &mut token,
        )?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                args.ok_or(E_FAIL)?
                    .SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
            })),
            &mut token,
        )?;
        web.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                args.ok_or(E_FAIL)?.SetCancel(true)
            })),
            &mut token,
        )?;
        web.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    args.ok_or(E_FAIL)?.SetCancel(true)
                })),
                &mut token,
            )?;
    }
    Ok(())
}

fn respond(
    env: &ICoreWebView2Environment,
    request: &ICoreWebView2WebResourceRequestedEventArgs,
    content: Option<(&str, &[u8])>,
) -> Result<()> {
    let (status, reason, mime, bytes) = match content {
        Some((mime, bytes)) => (200, w!("OK"), mime, bytes),
        None => (
            403,
            w!("Forbidden"),
            "text/plain",
            &b"Local preview: resource unavailable"[..],
        ),
    };
    let headers = HSTRING::from(format!(
        "Content-Type: {mime}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {CONTENT_POLICY}\r\n"
    ));
    // SAFETY: SHCreateMemStream copies the bounded bytes. WebView2 retains the stream.
    unsafe {
        let stream = SHCreateMemStream(Some(bytes)).ok_or(E_FAIL)?;
        let response = env.CreateWebResourceResponse(&stream, status, reason, &headers)?;
        request.SetResponse(&response)
    }
}

#[cfg(test)]
mod tests;
