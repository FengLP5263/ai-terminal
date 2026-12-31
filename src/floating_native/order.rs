//! Repair an inverted topmost order only after a hit and the native window
//! order agree. All handles are local to one check on the bar's UI thread.
use crate::floating_log::State;
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, SetLastError},
    UI::WindowsAndMessaging::*,
};

pub(super) fn needs_check(status: &State) -> bool {
    status.visible
        && status.topmost
        && !status.minimized
        && !status.moving
        && status.usable
        && status.cloaked == Some(false)
        && !status.center_hit
}

// A zero extended style is valid. An inaccessible/destroyed window is unknown.
fn topmost(hwnd: HWND) -> Option<bool> {
    unsafe {
        SetLastError(0);
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        (style != 0 || GetLastError() == 0).then_some(style & WS_EX_TOPMOST != 0)
    }
}

// Walk *up* from the bar, never from an untrusted hit towards the bottom of
// the entire desktop. Stop on an inconsistent chain or excessive churn.
pub(super) fn insertion_point(bar: HWND, hit: HWND) -> Option<HWND> {
    if hit.is_null() || hit == bar {
        return None;
    }
    unsafe {
        let cover = GetAncestor(hit, GA_ROOT);
        if cover.is_null()
            || cover == bar
            || IsWindowVisible(cover) == 0
            || IsIconic(cover) != 0
            || topmost(cover)?
            || GetAncestor(cover, GA_ROOTOWNER) == bar
        {
            return None;
        }
        let mut cursor = bar;
        let mut found = false;
        for _ in 0..256 {
            let previous = GetWindow(cursor, GW_HWNDPREV);
            if previous.is_null() {
                return (found && IsWindow(cursor) != 0).then_some(HWND_TOPMOST);
            }
            if previous == cursor || previous == bar {
                return None;
            }
            cursor = previous;
            if cursor == cover {
                found = true;
            } else if topmost(cursor)? {
                if found {
                    // Insert below the last higher topmost peer, not above it.
                    return Some(cursor);
                }
                if IsWindowVisible(cursor) != 0 {
                    // Another topmost window is itself below the blocker.
                    // Do not jump over that window to repair our own order.
                    return None;
                }
            }
        }
    }
    None
}

pub(super) fn reposition(bar: HWND, after: HWND) -> bool {
    // A peer may have closed or dropped its topmost flag since the check.
    if after != HWND_TOPMOST && topmost(after) != Some(true) {
        return false;
    }
    unsafe {
        SetWindowPos(
            bar,
            after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    #[test]
    fn only_a_visible_stationary_topmost_bar_with_a_missed_center_can_need_reordering() {
        let missed = State {
            visible: true,
            topmost: true,
            usable: true,
            cloaked: Some(false),
            ..Default::default()
        };
        assert!(needs_check(&missed));
        for skip in [
            State {
                visible: false,
                ..missed
            },
            State {
                topmost: false,
                ..missed
            },
            State {
                usable: false,
                ..missed
            },
            State {
                moving: true,
                ..missed
            },
            State {
                minimized: true,
                ..missed
            },
            State {
                center_hit: true,
                ..missed
            },
            State {
                cloaked: Some(true),
                ..missed
            },
            State {
                cloaked: None,
                ..missed
            },
        ] {
            assert!(!needs_check(&skip));
        }
    }

    struct TestWindow(HWND);

    impl TestWindow {
        fn new(parent: HWND, style: u32, ex: u32) -> Self {
            // Tiny off-screen test windows, never activate or send OS input.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | ex,
                    ::windows::core::w!("STATIC").0,
                    null(),
                    style,
                    -30000,
                    -30000,
                    8,
                    8,
                    parent,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            assert!(!hwnd.is_null());
            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
            Self(hwnd)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    fn native_order_repair_leaves_a_higher_topmost_peer_in_place() {
        // Windows normally keeps the topmost flag and order in sync. Recreate
        // just the observed order and pass the center hit to the real lookup.
        let bar = TestWindow::new(null_mut(), WS_POPUP, 0);
        let main = TestWindow::new(null_mut(), WS_POPUP, 0);
        let child = TestWindow::new(main.0, WS_CHILD, 0);
        let peer = TestWindow::new(null_mut(), WS_POPUP, WS_EX_TOPMOST);
        assert!(insertion_point(bar.0, null_mut()).is_none());
        assert!(insertion_point(bar.0, bar.0).is_none());
        assert!(insertion_point(bar.0, peer.0).is_none());
        assert!(insertion_point(main.0, bar.0).is_none());
        let after = insertion_point(bar.0, child.0).expect("ordinary window above bar");
        assert_ne!(after, HWND_TOPMOST);
        assert!(reposition(bar.0, after));
        assert_eq!(topmost(main.0), Some(false));
        assert!(insertion_point(bar.0, main.0).is_none());
        assert!(insertion_point(bar.0, peer.0).is_none());
        assert!(!reposition(bar.0, main.0));
        let mut rect = Default::default();
        assert_ne!(unsafe { GetWindowRect(bar.0, &mut rect) }, 0);
        assert_eq!(
            (
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top
            ),
            (-30000, -30000, 8, 8)
        );
        assert!(above(peer.0, bar.0) && above(bar.0, main.0));

        // Inserting an ordinary window just below the last topmost peer need
        // not promote it. Separately exercise preservation of the actual flag.
        assert!(reposition(bar.0, HWND_TOPMOST));
        assert_eq!(topmost(bar.0), Some(true));
        assert!(reposition(bar.0, peer.0));
        assert_eq!(topmost(bar.0), Some(true));
        assert!(above(peer.0, bar.0) && above(bar.0, main.0));
    }

    fn above(target: HWND, mut cursor: HWND) -> bool {
        for _ in 0..256 {
            cursor = unsafe { GetWindow(cursor, GW_HWNDPREV) };
            if cursor == target {
                return true;
            }
            if cursor.is_null() {
                break;
            }
        }
        false
    }
}
