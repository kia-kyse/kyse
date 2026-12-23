//! Alt + ` (the key below Esc): go to another window of the same app. One press
//! goes back to the last one used; pressing again (with Alt down) goes through
//! the rest.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow, SetForegroundWindow, ShowWindow,
    GA_ROOT, SW_RESTORE,
};

use super::window_layout::{app_windows, exe_path};

/// Presses closer together than this belong to the same round.
const SAME_ROUND: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct AppSwitch {
    /// The app's windows when the round began, the one activated and when.
    round: Option<(Vec<isize>, usize, Instant)>,
}

impl AppSwitch {
    /// `false` if the app in front only has one window.
    pub fn next(&mut self, back: bool) -> bool {
        let fg = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
        if fg.is_invalid() {
            return false;
        }
        let continuing = matches!(&self.round, Some((list, i, at)) if at.elapsed() < SAME_ROUND && list.get(*i) == Some(&(fg.0 as isize)));
        if !continuing {
            let list = same_app(fg);
            if list.len() < 2 {
                self.round = None;
                return false;
            }
            self.round = Some((list, 0, Instant::now()));
        }
        let Some((list, index, at)) = &mut self.round else { return false };
        let n = list.len();
        // Windows closed along the way are skipped.
        for _ in 0..n {
            *index = if back { (*index + n - 1) % n } else { (*index + 1) % n };
            let hwnd = HWND(list[*index] as *mut _);
            if unsafe { IsWindow(hwnd).as_bool() } {
                *at = Instant::now();
                bring(hwnd);
                return true;
            }
        }
        false
    }
}

/// Windows of the same program as `fg`, front to back (the first one is `fg`).
fn same_app(fg: HWND) -> Vec<isize> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
    let Some(exe) = exe_path(pid) else { return Vec::new() };
    let mut list: Vec<isize> = vec![fg.0 as isize];
    for (hwnd, p) in app_windows() {
        if hwnd == fg {
            continue;
        }
        let same = p == pid || exe_path(p).is_some_and(|e| e.eq_ignore_ascii_case(&exe));
        if same {
            list.push(hwnd.0 as isize);
        }
    }
    list
}

/// Brings the window to the front. Windows only allows it to whoever got the
/// last key (the app in front), so it borrows its turn for a moment.
fn bring(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let (theirs, mine) = (GetWindowThreadProcessId(fg, None), GetCurrentThreadId());
        let attached = theirs != mine && AttachThreadInput(mine, theirs, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(mine, theirs, false);
        }
    }
}
