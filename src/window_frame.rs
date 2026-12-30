//! Per-window native frame policy; never changes Windows personalization.
use raw_window_handle::HasWindowHandle;
use std::path::Path;

pub const APP_TITLE: &str = concat!("ai-terminal ", env!("CARGO_PKG_VERSION"));

/// Captured once for this window. Restoring it or switching languages keeps the launch time.
pub struct PreviewLaunch {
    time: String,
    date: String,
}

fn is_preview(directory: &Path, prerelease: &str) -> bool {
    prerelease.split('.').next() == Some("preview")
        || directory.join(".ai-terminal-preview").is_file()
}

impl PreviewLaunch {
    pub fn detect(directory: &Path) -> Option<Self> {
        if !is_preview(directory, env!("CARGO_PKG_VERSION_PRE")) {
            return None;
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::{
                Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime,
            };
            let mut now = SYSTEMTIME::default();
            // SAFETY: GetLocalTime writes a SYSTEMTIME into the supplied stack slot.
            unsafe { GetLocalTime(&mut now) };
            Some(Self {
                time: format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond),
                date: format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay),
            })
        }
        #[cfg(not(windows))]
        None
    }

    pub fn title(&self, locale: crate::i18n::Locale) -> String {
        let label = locale.text("预览", "Preview");
        format!("[{label} {}] {APP_TITLE} · {}", self.time, self.date)
    }
}

/// Request dark non-client rendering explicitly, and reassert it after native
/// theme notifications have passed through the window backend.
/// Unsupported frames keep the window backend's theme instead.
pub fn apply_dark(window: &impl HasWindowHandle) -> bool {
    #[cfg(windows)]
    {
        use raw_window_handle::RawWindowHandle;
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        let hwnd = handle.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        // Keyboard focus handoff must also work when DWM rejects the theme.
        let dark = set_dark_attribute(hwnd);
        // SAFETY: the main window belongs to this UI thread and the callback
        // removes itself on WM_NCDESTROY.
        let installed = unsafe {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(frame_message), 1, 0)
        };
        dark && installed != 0
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

#[cfg(windows)]
fn set_dark_attribute(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::{Graphics::Dwm::DwmSetWindowAttribute, UI::WindowsAndMessaging::*};
    let enabled = 1_i32;
    // 20 is documented; 19 is the older Windows 10 attribute. No global setting changes.
    for attribute in [20, 19] {
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&enabled as *const i32).cast(),
                std::mem::size_of_val(&enabled) as u32,
            )
        };
        if result >= 0 {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            return true;
        }
    }
    false
}

#[cfg(windows)]
unsafe extern "system" fn frame_message(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    id: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
    // The OS owns the callback lifetime; no App pointer or allocation is retained.
    if message == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(hwnd, Some(frame_message), id);
        }
    } else if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetActiveWindow, GetFocus, SetFocus,
        };
        // WebView2 can keep the keyboard even after a click in the parent.
        // Restore it before winit forwards the press to egui. Clicks inside
        // the page go to its child HWND and never pass through this branch.
        // SAFETY: only reclaim focus from this active window's own child.
        unsafe {
            if GetActiveWindow() == hwnd && IsChild(hwnd, GetFocus()) != 0 {
                SetFocus(hwnd);
            }
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(message, WM_THEMECHANGED | WM_SETTINGCHANGE) {
        set_dark_attribute(hwnd);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_requires_a_workspace_marker_or_preview_version() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("preview");
        std::fs::create_dir(&data).unwrap();
        assert!(!is_preview(&data, ""));
        assert!(!is_preview(&data, "rc.1"));
        assert!(is_preview(&data, "preview.2"));
        std::fs::write(data.join(".ai-terminal-preview"), "").unwrap();
        assert!(is_preview(&data, ""));
    }

    #[test]
    fn preview_title_keeps_the_same_time_when_language_changes() {
        use crate::i18n::Locale;
        let launch = PreviewLaunch {
            time: "09:08:07".into(),
            date: "2026-01-02".into(),
        };
        assert_eq!(
            launch.title(Locale::ZhCn),
            format!("[预览 09:08:07] {APP_TITLE} · 2026-01-02")
        );
        assert_eq!(
            launch.title(Locale::En),
            format!("[Preview 09:08:07] {APP_TITLE} · 2026-01-02")
        );
    }
}
