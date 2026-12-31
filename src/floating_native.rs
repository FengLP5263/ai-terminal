//! Event-driven geometry for our own undecorated floating viewport.
//! Keep physical position observations out of egui's position-command feedback loop.

#[cfg(windows)]
mod order;

#[cfg(windows)]
mod windows {
    use super::order;
    use crate::floating_log::{Direction, Log, State, Trigger};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow},
            Gdi::{
                CreateRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST,
                MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
            },
        },
        System::Threading::GetCurrentThreadId,
        UI::{HiDpi::GetDpiForWindow, Shell::*, WindowsAndMessaging::*},
    };

    const SUBCLASS: usize = 0xA174;
    const APPLY: u32 = WM_APP + 0x174;
    const PAINT_POPUP: u32 = WM_APP + 0x175;
    const VERIFY_DISPLAY: usize = 0xA176;
    const VERIFY_ORDER: usize = 0xA177;
    const SYSTEM_FRAME: u32 =
        WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    const SYSTEM_EDGES: u32 =
        WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE;
    static PROPERTY: std::sync::LazyLock<Vec<u16>> =
        std::sync::LazyLock::new(|| "ai-terminal.floating.geometry\0".encode_utf16().collect());
    struct Geometry {
        ctx: egui::Context,
        points: [f32; 2],
        zoom: f32,
        position: Option<[f32; 2]>,
        last_visible_position: Option<[f32; 2]>,
        enabled: bool,
        recovering: bool,
        moving: bool,
        posted: bool,
        popup: Option<bool>,
        popup_posted: bool,
        refresh_surface: bool,
        order_pending: bool,
        log: Option<Log>,
        main: HWND,
        trigger: Trigger,
        exposure: Exposure,
    }

    pub fn register_main_window(
        ctx: &egui::Context,
        window: &impl raw_window_handle::HasWindowHandle,
    ) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        if let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("floating-main-hwnd"), handle.hwnd));
        }
    }

    fn main_window(ctx: &egui::Context) -> HWND {
        ctx.data(|data| {
            data.get_temp::<std::num::NonZeroIsize>(egui::Id::new("floating-main-hwnd"))
        })
        .map_or(std::ptr::null_mut(), |handle| handle.get() as HWND)
    }

    pub fn wake_main_window(ctx: &egui::Context) {
        let hwnd = main_window(ctx);
        if !hwnd.is_null() {
            // Invalidated windows normally wait for an idle message queue. A
            // single posted paint services a click even during child animations.
            unsafe {
                if GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) == GetCurrentThreadId() {
                    PostMessageW(hwnd, WM_PAINT, 0, 0);
                }
            }
        }
    }

    fn cached_window(ctx: &egui::Context) -> Option<(HWND, *mut Geometry)> {
        let hwnd =
            ctx.data(|data| data.get_temp::<usize>(egui::Id::new("floating-native-hwnd")))? as HWND;
        Some((hwnd, state(hwnd)?))
    }

    fn on_screen(hwnd: HWND) -> bool {
        let mut rect = RECT::default();
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            if monitor.is_null() || GetWindowRect(hwnd, &mut rect) == 0 {
                return false;
            }
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                // A transient display change is not a valid reason to move the bar.
                return true;
            }
        }
        usable_area(rect, info.rcWork)
    }

    fn usable_area(rect: RECT, work: RECT) -> bool {
        // A one-pixel intersection counts as on-screen to MonitorFromWindow.
        // Keep a clickable patch at least as large as most of one avatar.
        let side = (rect.bottom - rect.top).max(0) * 2 / 3;
        side > 0
            && rect.right.min(work.right) - rect.left.max(work.left) >= side
            && rect.bottom.min(work.bottom) - rect.top.max(work.top) >= side
    }

    #[derive(Debug, PartialEq)]
    enum Exposure {
        Exposed,
        Covered {
            center_on_main: Option<bool>,
            main_topmost: Option<bool>,
        },
    }

    impl Exposure {
        fn from_state(status: &State) -> Self {
            if status.center_hit && status.cloaked != Some(true) {
                Self::Exposed
            } else {
                Self::Covered {
                    center_on_main: status.center_on_main,
                    main_topmost: status.main_topmost,
                }
            }
        }
    }

    // The hit may belong to any process. Only test its relationship to our own
    // window, including embedded child views but excluding owned popups.
    fn main_window_status(main: HWND, hit: HWND) -> (Option<bool>, Option<bool>) {
        unsafe {
            if main.is_null()
                || GetWindowThreadProcessId(main, std::ptr::null_mut()) != GetCurrentThreadId()
            {
                return (None, None);
            }
            let on_main = (!hit.is_null()).then(|| hit == main || IsChild(main, hit) != 0);
            let topmost = GetWindowLongPtrW(main, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            (on_main, Some(topmost))
        }
    }

    fn snapshot(hwnd: HWND, data: *mut Geometry) -> State {
        sample(hwnd, data).0
    }

    fn sample(hwnd: HWND, data: *mut Geometry) -> (State, HWND) {
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        let mut rect = RECT::default();
        let mut cloaked = 0u32;
        // Copy before making potentially reentrant calls. Only query styles on
        // our registered UI-thread windows. Never keep a hit window's identity.
        let (main, moving) = unsafe { ((*data).main, (*data).moving) };
        unsafe {
            let valid_rect = GetWindowRect(hwnd, &mut rect) != 0
                && rect.right > rect.left
                && rect.bottom > rect.top;
            let center = POINT {
                x: rect.left.midpoint(rect.right),
                y: rect.top.midpoint(rect.bottom),
            };
            let hit = if valid_rect {
                WindowFromPoint(center)
            } else {
                std::ptr::null_mut()
            };
            let (center_on_main, main_topmost) = main_window_status(main, hit);
            let result = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of_val(&cloaked) as u32,
            );
            let status = State {
                visible: IsWindowVisible(hwnd) != 0,
                minimized: IsIconic(hwnd) != 0,
                topmost: GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0,
                cloaked: (result >= 0).then_some(cloaked != 0),
                usable: on_screen(hwnd),
                center_hit: hit == hwnd,
                center_on_main,
                main_topmost,
                moving,
                rect_px: [rect.left, rect.top, rect.right, rect.bottom],
                dpi: GetDpiForWindow(hwnd),
            };
            (status, hit)
        }
    }

    fn record(hwnd: HWND, data: *mut Geometry, event: &'static str, trigger: Trigger) {
        if let Some(log) = unsafe { (*data).log.clone() } {
            log.record(event, trigger, Some(snapshot(hwnd, data)));
        }
    }

    // A topmost window can still be covered or cloaked. Observe transitions on
    // native events only. Never fight another app for the top of the Z order.
    fn observe_exposure(hwnd: HWND, data: *mut Geometry, trigger: Trigger) {
        if unsafe { (*data).moving || (*data).recovering || (*data).posted } {
            return;
        }
        let Some(log) = (unsafe { (*data).log.clone() }) else {
            return;
        };
        let status = snapshot(hwnd, data);
        // A different window can take over the center without exposing the bar first.
        let exposure = Exposure::from_state(&status);
        if state(hwnd) == Some(data) && unsafe { (*data).exposure != exposure } {
            let event = match exposure {
                Exposure::Exposed => "exposed",
                Exposure::Covered { .. } => "possibly_covered",
            };
            unsafe { (*data).exposure = exposure };
            log.record(event, trigger, Some(status));
        }
    }

    fn schedule_order_check(hwnd: HWND, data: *mut Geometry) {
        // Let activation, popup dismissal and layout settle. A single native
        // timer covers the whole burst even if the viewport is otherwise idle.
        unsafe {
            if (*data).enabled && !(*data).moving && !(*data).recovering && !(*data).order_pending {
                (*data).order_pending = SetTimer(hwnd, VERIFY_ORDER, 250, None) != 0;
            }
        }
    }

    fn verify_order(hwnd: HWND, data: *mut Geometry) {
        unsafe {
            KillTimer(hwnd, VERIFY_ORDER);
            if !std::mem::take(&mut (*data).order_pending)
                || !(*data).enabled
                || (*data).moving
                || (*data).recovering
            {
                return;
            }
        }
        let (before, hit) = sample(hwnd, data);
        if !order::needs_check(&before) {
            return;
        }
        let Some(after) = order::insertion_point(hwnd, hit) else {
            return;
        };
        // WindowFromPoint and SetWindowPos can synchronously dispatch messages.
        if state(hwnd) != Some(data)
            || unsafe { !(*data).enabled || (*data).moving || (*data).recovering }
        {
            return;
        }
        let log = unsafe { (*data).log.clone() };
        if let Some(log) = &log {
            log.record("order_recovery", Trigger::OrderCheck, Some(before));
        }
        unsafe { (*data).recovering = true };
        let applied = order::reposition(hwnd, after);
        if state(hwnd) != Some(data) {
            return;
        }
        unsafe { (*data).recovering = false };
        let status = snapshot(hwnd, data);
        if state(hwnd) != Some(data) {
            return;
        }
        unsafe { (*data).exposure = Exposure::from_state(&status) };
        if let Some(log) = log {
            let event = if !applied {
                "order_failed"
            } else if status.topmost && status.center_hit {
                "order_restored"
            } else {
                "order_unconfirmed"
            };
            log.record(event, Trigger::OrderCheck, Some(status));
        }
    }

    pub fn diagnostics(ctx: &egui::Context, enabled: bool) -> Option<serde_json::Value> {
        let log = Log::get(ctx)?;
        let current = cached_window(ctx).map(|(hwnd, data)| snapshot(hwnd, data));
        Some(log.report(enabled, current))
    }

    fn needs_recovery(hwnd: HWND) -> bool {
        unsafe {
            IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
                || !on_screen(hwnd)
        }
    }

    #[test]
    fn main_window_hit_includes_descendants_but_excludes_owned_popups() {
        use std::ptr::{null, null_mut};
        // These hidden test windows have no hooks, message loop or external state.
        let create = |parent, style| unsafe {
            CreateWindowExW(
                0,
                ::windows::core::w!("STATIC").0,
                null(),
                style,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        let main = create(null_mut(), WS_POPUP);
        assert!(!main.is_null());
        let child = create(main, WS_CHILD);
        let popup = create(main, WS_POPUP);
        let hits = [main, child, popup, null_mut()].map(|hit| main_window_status(main, hit));
        // Destroying the owner also releases the child and the owned popup.
        unsafe { DestroyWindow(main) };
        assert!(!child.is_null() && !popup.is_null());
        assert_eq!(hits[0], (Some(true), Some(false)));
        assert_eq!(hits[1], hits[0]);
        assert_eq!(hits[2], (Some(false), Some(false)));
        assert_eq!(hits[3], (None, Some(false)));
        assert_eq!(main_window_status(null_mut(), null_mut()), (None, None));
    }

    #[test]
    fn coverage_tracks_changes_even_when_the_bar_stays_covered() {
        let mut state = State {
            center_on_main: Some(false),
            main_topmost: Some(false),
            ..Default::default()
        };
        let first = Exposure::from_state(&state);
        state.dpi = 144;
        assert_eq!(first, Exposure::from_state(&state));
        state.center_on_main = Some(true);
        let main = Exposure::from_state(&state);
        assert_ne!(first, main);
        state.main_topmost = Some(true);
        assert_ne!(main, Exposure::from_state(&state));
        state.center_hit = true;
        state.center_on_main = Some(false);
        assert_eq!(Exposure::from_state(&state), Exposure::Exposed);
        state.cloaked = Some(true);
        assert_ne!(Exposure::from_state(&state), Exposure::Exposed);
    }

    #[test]
    fn avatar_must_still_be_reachable_in_a_monitor_work_area() {
        let work = RECT {
            left: -1920,
            top: -100,
            right: 0,
            bottom: 940,
        };
        let bar = |left, top| RECT {
            left,
            top,
            right: left + 320,
            bottom: top + 60,
        };
        assert!(usable_area(bar(-320, -100), work));
        assert!(usable_area(bar(-110, 885), work));
        assert!(!usable_area(bar(-1, 0), work));
        assert!(!usable_area(bar(-2239, 0), work));
        assert!(!usable_area(bar(-320, -159), work));
        assert!(!usable_area(bar(-320, 939), work));
        assert!(!usable_area(bar(-320, 945), work));
    }

    /// Reconcile on root events too: a hidden viewport may no longer run its UI.
    pub fn maintain(ctx: &egui::Context, points: [f32; 2], zoom: f32, fallback: [f32; 2]) {
        if let Some((hwnd, data)) = cached_window(ctx) {
            unsafe { (*data).enabled = true };
            if needs_recovery(hwnd) {
                post(hwnd, data, Trigger::RootCheck);
            }
        } else {
            // Also attach if the HWND exists but has not had its first child pass.
            sync(ctx, points, zoom, Some(fallback));
        }
    }

    pub fn dismiss(ctx: &egui::Context) {
        if let Some((hwnd, data)) = cached_window(ctx)
            && unsafe { (*data).enabled }
        {
            record(hwnd, data, "dismissed", Trigger::PreferenceOrEmpty);
            unsafe {
                (*data).enabled = false;
                (*data).refresh_surface = false;
                (*data).order_pending = false;
                KillTimer(hwnd, VERIFY_ORDER);
                KillTimer(hwnd, VERIFY_DISPLAY);
            }
        }
    }

    /// Called on the viewport's UI thread, never from a worker.
    pub fn sync(
        ctx: &egui::Context,
        points: [f32; 2],
        zoom: f32,
        position: Option<[f32; 2]>,
    ) -> Option<[f32; 2]> {
        let key = egui::Id::new("floating-native-hwnd");
        let cached = ctx.data_mut(|d| d.get_temp::<usize>(key));
        let hwnd = cached
            .map(|h| h as HWND)
            .filter(|&h| state(h).is_some())
            .or_else(find_window)?;
        ctx.data_mut(|d| d.insert_temp(key, hwnd as usize));
        let data = if let Some(data) = state(hwnd) {
            data
        } else {
            let data = Box::into_raw(Box::new(Geometry {
                ctx: ctx.clone(),
                points,
                zoom,
                position,
                last_visible_position: position,
                enabled: true,
                recovering: false,
                moving: false,
                posted: false,
                popup: None,
                popup_posted: false,
                refresh_surface: false,
                order_pending: false,
                log: Log::get(ctx),
                main: main_window(ctx),
                trigger: Trigger::Attach,
                exposure: Exposure::Exposed,
            }));
            if unsafe { SetPropW(hwnd, PROPERTY.as_ptr(), data.cast()) } == 0 {
                unsafe { drop(Box::from_raw(data)) };
                return None;
            }
            if unsafe { SetWindowSubclass(hwnd, Some(window_event), SUBCLASS, data as usize) } == 0
            {
                unsafe {
                    RemovePropW(hwnd, PROPERTY.as_ptr());
                    drop(Box::from_raw(data));
                }
                return None;
            }
            enable_alpha(hwnd);
            record(hwnd, data, "attached", Trigger::Create);
            post(hwnd, data, Trigger::Attach);
            schedule_order_check(hwnd, data);
            data
        };
        // No reference to this allocation is held across a reentrant Windows call.
        let changed = unsafe { (*data).points != points || (*data).zoom != zoom };
        unsafe {
            (*data).points = points;
            (*data).zoom = zoom;
            if position.is_some() {
                (*data).position = position;
            }
        }
        let missing = needs_recovery(hwnd);
        if changed || position.is_some() {
            post(hwnd, data, Trigger::Layout);
        }
        if missing
            || unsafe {
                !(*data).enabled || (*data).moving || (*data).posted || (*data).position.is_some()
            }
        {
            return None;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let position = [rect.left as f32, rect.top as f32];
        unsafe { (*data).last_visible_position = Some(position) };
        Some(position)
    }

    pub fn update_popup(ctx: &egui::Context, target: Option<bool>) {
        let Some(owner) =
            crate::floating_hint::window(ctx, "ai-terminal status", "floating-native-hwnd")
        else {
            return;
        };
        let Some(data) = state(owner) else {
            return;
        };
        let previous = unsafe { std::mem::replace(&mut (*data).popup, target) };
        if previous != target
            && let Some(previous) = previous
        {
            crate::floating_hint::hide_popup(ctx, previous);
        }
        // eframe has installed the latest geometry and callback when this is delivered.
        if target.is_some() && !unsafe { (*data).popup_posted } {
            unsafe {
                (*data).popup_posted = PostMessageW(owner, PAINT_POPUP, 0, 0) != 0;
            }
        }
    }

    // A WGL configuration may be conservatively marked opaque by glutin-winit.
    // Its framebuffer still has alpha, but DWM must opt in after the actual HWND exists.
    fn enable_alpha(hwnd: HWND) {
        use windows_sys::Win32::Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
        };
        let policy = DWMNCRP_DISABLED;
        let corners = DWMWCP_DONOTROUND;
        let border = 0xffff_fffe_u32; // DWMWA_COLOR_NONE (Windows 11).
        unsafe {
            // Undecorated winit windows can retain caption/menu flags. Disabling
            // DWM chrome alone lets classic non-client painting show during resize.
            for (index, mask) in [(GWL_STYLE, SYSTEM_FRAME), (GWL_EXSTYLE, SYSTEM_EDGES)] {
                let style = GetWindowLongPtrW(hwnd, index);
                let frameless = style & !(mask as isize);
                if style != frameless {
                    SetWindowLongPtrW(hwnd, index, frameless);
                }
            }
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                (&policy as *const i32).cast(),
                4,
            );
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&corners as *const i32).cast(),
                4,
            );
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&border as *const u32).cast(),
                4,
            );
        }
        let region = unsafe { CreateRectRgn(0, 0, -1, -1) };
        if region.is_null() {
            return;
        }
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: 1,
            hRgnBlur: region,
            fTransitionOnMaximized: 0,
        };
        unsafe {
            DwmEnableBlurBehindWindow(hwnd, &blur);
            DeleteObject(region);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn state(hwnd: HWND) -> Option<*mut Geometry> {
        let data = unsafe { GetPropW(hwnd, PROPERTY.as_ptr()) };
        (!data.is_null()).then_some(data.cast())
    }

    fn find_window() -> Option<HWND> {
        unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid == std::process::id() {
                let mut title = [0; 80];
                let len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
                if String::from_utf16_lossy(&title[..len as usize]) == "ai-terminal status" {
                    unsafe { *(data as *mut Option<HWND>) = Some(hwnd) };
                    return 0;
                }
            }
            1
        }
        let mut result = None;
        unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(visit),
                &mut result as *mut _ as LPARAM,
            );
        }
        result
    }

    fn activation(wparam: usize) -> Trigger {
        Trigger::Activation(if wparam == 0 {
            Direction::Leave
        } else {
            Direction::Enter
        })
    }

    fn post(hwnd: HWND, data: *mut Geometry, trigger: Trigger) {
        if unsafe { (*data).enabled && !(*data).posted && !(*data).recovering } {
            unsafe {
                (*data).trigger = trigger;
                (*data).posted = PostMessageW(hwnd, APPLY, 0, 0) != 0;
                if !(*data).posted
                    && let Some(log) = &(*data).log
                {
                    log.record("post_failed", trigger, None);
                }
            }
        }
    }

    fn apply(hwnd: HWND, data: *mut Geometry) {
        // Windows owns both size and the mouse anchor during the native move
        // loop. Repairing size here can trigger another monitor/DPI transition.
        if unsafe { !(*data).enabled || (*data).moving } {
            unsafe { (*data).posted = false };
            return;
        }
        let (ctx, points, zoom, position, last_position) = unsafe {
            (*data).posted = false;
            let position = (*data).position.take();
            (
                (*data).ctx.clone(),
                (*data).points,
                (*data).zoom,
                position,
                (*data).last_visible_position,
            )
        };
        let refresh_surface = unsafe { std::mem::take(&mut (*data).refresh_surface) };
        let trigger = unsafe { (*data).trigger };
        let recovering = refresh_surface || needs_recovery(hwnd);
        let minimized = unsafe { IsIconic(hwnd) != 0 };
        let lost_position = minimized || !on_screen(hwnd);
        let mut position = if lost_position {
            position.or(last_position)
        } else {
            position
        };
        if recovering {
            unsafe {
                (*data).recovering = true;
                record(hwnd, data, "recovery", trigger);
                if refresh_surface {
                    enable_alpha(hwnd);
                }
                if minimized {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
        let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0 * zoom;
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let target_monitor = if recovering && lost_position {
            position.map(|p| unsafe {
                MonitorFromPoint(
                    POINT {
                        x: p[0] as i32,
                        y: p[1] as i32,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            })
        } else {
            None
        }
        .unwrap_or_else(|| unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) });
        let monitor_found = unsafe { GetMonitorInfoW(target_monitor, &mut monitor) } != 0;
        let available = if monitor_found {
            (monitor.rcWork.right - monitor.rcWork.left) as f32 - 16.0 * scale
        } else {
            f32::MAX
        };
        let width = (points[0] * scale).min(available).round().max(1.0) as i32;
        let height = (points[1] * scale).round().max(1.0) as i32;
        if lost_position && monitor_found {
            let work = monitor.rcWork;
            let margin = 8.0 * scale;
            let left = work.left as f32 + margin;
            let top = work.top as f32 + margin;
            let p = position.unwrap_or([left, top]);
            position = Some([
                p[0].clamp(left, (work.right as f32 - width as f32 - margin).max(left)),
                p[1].clamp(top, (work.bottom as f32 - height as f32 - margin).max(top)),
            ]);
        }
        let mut client = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut client) } != 0
            && (recovering
                || position.is_some()
                || client.right != width
                || client.bottom != height)
        {
            let pos = position.unwrap_or_default();
            let (order, flags) = if recovering {
                // A surface or geometry refresh alone is not a reason to
                // overtake another topmost window. Verify actual order later.
                if unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0 {
                    (std::ptr::null_mut(), SWP_SHOWWINDOW | SWP_NOZORDER)
                } else {
                    (HWND_TOPMOST, SWP_SHOWWINDOW)
                }
            } else {
                (std::ptr::null_mut(), SWP_NOZORDER)
            };
            unsafe {
                SetWindowPos(
                    hwnd,
                    order,
                    pos[0].round() as i32,
                    pos[1].round() as i32,
                    width,
                    height,
                    flags | SWP_NOACTIVATE | if position.is_none() { SWP_NOMOVE } else { 0 },
                );
            }
        }
        if recovering {
            unsafe {
                (*data).recovering = false;
                // A hidden HWND cannot service the usual invalidation reliably.
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
            schedule_order_check(hwnd, data);
            let restored = !needs_recovery(hwnd);
            record(
                hwnd,
                data,
                if restored {
                    "restored"
                } else {
                    "still_missing"
                },
                trigger,
            );
            // A recovery may cross a DPI boundary while native events were coalesced.
            if restored && unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0 * zoom != scale {
                post(hwnd, data, Trigger::DpiFollowup);
            }
        }
        // A move can finish without another WM_SIZE. Wake the child once so
        // the final physical position is observed and saved even when idle.
        ctx.request_repaint_of(crate::floating::viewport_id());
    }

    unsafe extern "system" fn window_event(
        hwnd: HWND,
        message: u32,
        wparam: usize,
        lparam: isize,
        id: usize,
        data: usize,
    ) -> isize {
        let data = data as *mut Geometry;
        if message == WM_NCDESTROY {
            unsafe {
                if (*data).enabled
                    && let Some(log) = &(*data).log
                {
                    log.record("destroyed", Trigger::WhileEnabled, None);
                }
                KillTimer(hwnd, VERIFY_DISPLAY);
                KillTimer(hwnd, VERIFY_ORDER);
                RemoveWindowSubclass(hwnd, Some(window_event), id);
                RemovePropW(hwnd, PROPERTY.as_ptr());
                drop(Box::from_raw(data));
                return DefSubclassProc(hwnd, message, wparam, lparam);
            }
        }
        // This capsule has no non-client frame. Bypass winit's shadow-only 1px inset.
        if message == WM_NCCALCSIZE {
            return 0;
        }
        if message == WM_STYLECHANGING && lparam != 0 {
            let styles = unsafe { &mut *(lparam as *mut STYLESTRUCT) };
            // Preserve this owned capsule's frameless contract when the backend
            // refreshes native styles, before Windows can paint a legacy frame.
            if wparam as i32 == GWL_STYLE {
                styles.styleNew &= !SYSTEM_FRAME;
            } else if wparam as i32 == GWL_EXSTYLE {
                styles.styleNew &= !SYSTEM_EDGES;
            }
        }
        if message == PAINT_POPUP {
            let ctx = unsafe { (*data).ctx.clone() };
            unsafe {
                (*data).popup_posted = false;
            }
            if let Some(grouped) = unsafe { (*data).popup } {
                crate::floating_hint::wake_popup(&ctx, grouped);
            }
            return 0;
        }
        if message == APPLY {
            apply(hwnd, data);
            return 0;
        }
        if message == WM_TIMER && wparam == VERIFY_ORDER {
            verify_order(hwnd, data);
            return 0;
        }
        if message == WM_TIMER && wparam == VERIFY_DISPLAY {
            // A display change can finish after its broadcast. Recheck once,
            // without a recurring timer or a dependency on root activity.
            unsafe {
                KillTimer(hwnd, VERIFY_DISPLAY);
                if (*data).enabled && !(*data).moving {
                    (*data).refresh_surface = true;
                    post(hwnd, data, Trigger::DisplayRecheck);
                }
            }
            return 0;
        }
        let resumed = message == WM_POWERBROADCAST
            && matches!(
                wparam as u32,
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL
            );
        let end_move = matches!(message, WM_CANCELMODE | WM_EXITSIZEMOVE) || resumed;
        let cancelled = end_move && unsafe { (*data).moving };
        if message == WM_ENTERSIZEMOVE {
            unsafe { (*data).moving = true };
        } else if end_move {
            // A cancelled move may never deliver WM_EXITSIZEMOVE.
            unsafe { (*data).moving = false };
        }
        // Winit must adopt the new DPI before we reconcile the actual client size.
        let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        // DefSubclassProc can synchronously destroy the window and release Geometry.
        if state(hwnd) != Some(data) || !unsafe { (*data).enabled } {
            return result;
        }
        let hidden = matches!(message, WM_SHOWWINDOW | WM_WINDOWPOSCHANGED | WM_SIZE)
            && unsafe { (*data).moving && (IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0) };
        if hidden {
            // A hidden or minimized bar can no longer be under the drag cursor.
            unsafe { (*data).moving = false };
        }
        let display_changed =
            resumed || matches!(message, WM_DWMCOMPOSITIONCHANGED | WM_DISPLAYCHANGE);
        if display_changed {
            unsafe {
                (*data).refresh_surface = true;
                SetTimer(hwnd, VERIFY_DISPLAY, 350, None);
            }
        }
        if display_changed
            || end_move
            || matches!(
                message,
                WM_ACTIVATEAPP | WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_STYLECHANGED
            )
        {
            schedule_order_check(hwnd, data);
        }
        if cancelled && message == WM_CANCELMODE {
            record(hwnd, data, "move_cancelled", Trigger::CancelMode);
        }
        if cancelled
            || hidden
            || display_changed
            || matches!(message, WM_DPICHANGED | WM_SIZE | WM_EXITSIZEMOVE)
            || (matches!(
                message,
                WM_SHOWWINDOW
                    | WM_WINDOWPOSCHANGED
                    | WM_STYLECHANGED
                    | WM_SETTINGCHANGE
                    | WM_ACTIVATEAPP
            ) && !unsafe { (*data).moving || (*data).recovering }
                && needs_recovery(hwnd))
        {
            let trigger = match message {
                WM_DISPLAYCHANGE => Trigger::Display,
                WM_POWERBROADCAST => Trigger::Resume,
                WM_DWMCOMPOSITIONCHANGED => Trigger::Composition,
                WM_DPICHANGED => Trigger::Dpi,
                WM_CANCELMODE => Trigger::MoveCancelled,
                WM_EXITSIZEMOVE => Trigger::MoveEnd,
                WM_SHOWWINDOW => Trigger::Show,
                WM_WINDOWPOSCHANGED => Trigger::Position,
                WM_STYLECHANGED => Trigger::Style,
                WM_SETTINGCHANGE => Trigger::Settings,
                WM_ACTIVATEAPP => activation(wparam),
                _ => Trigger::Size,
            };
            post(hwnd, data, trigger);
        } else if message == WM_ACTIVATEAPP {
            observe_exposure(hwnd, data, activation(wparam));
        } else if message == WM_WINDOWPOSCHANGED {
            observe_exposure(hwnd, data, Trigger::Position);
        }
        result
    }
}

#[cfg(windows)]
pub use windows::{
    diagnostics, dismiss, maintain, register_main_window, sync, update_popup, wake_main_window,
};
