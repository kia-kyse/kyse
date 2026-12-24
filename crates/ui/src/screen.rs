//! Geometry of the main monitor and the taskbar, plus helpers for windows that
//! live on top of the taskbar.

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, ABM_GETTASKBARPOS, APPBARDATA,
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, GW_HWNDPREV, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarEdge {
    Bottom,
    Top,
    /// Vertical (Windows 11 26H2 lets you put it on the sides).
    Left,
    Right,
}

impl BarEdge {
    pub fn vertical(self) -> bool {
        matches!(self, BarEdge::Left | BarEdge::Right)
    }

    /// The side of the monitor it is stuck to, by its shape and its place.
    fn of(bar: &RECT, monitor: &RECT) -> BarEdge {
        if bar.right - bar.left >= bar.bottom - bar.top {
            if bar.top - monitor.top < monitor.bottom - bar.bottom { BarEdge::Top } else { BarEdge::Bottom }
        } else if bar.left - monitor.left < monitor.right - bar.right {
            BarEdge::Left
        } else {
            BarEdge::Right
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    /// Whole main monitor, in physical pixels.
    pub monitor: RECT,
    pub dpi: f32,
    /// The taskbar (or a strip at the bottom if it isn't found).
    pub bar: RECT,
    pub edge: BarEdge,
    /// Work area of the main monitor (without the taskbar).
    pub work: RECT,
}

impl Geometry {
    pub fn current() -> Self {
        unsafe {
            let handle = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(handle, &mut info);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let dpi = dx as f32;
            let monitor = info.rcMonitor;
            let work = info.rcWork;

            let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
            let found = SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) != 0;
            let on_primary = found && data.rc.left < monitor.right && data.rc.right > monitor.left
                && data.rc.top < monitor.bottom && data.rc.bottom > monitor.top;

            let (bar, edge) = if on_primary {
                (data.rc, BarEdge::of(&data.rc, &monitor))
            } else {
                // No taskbar on this display: a strip of 48 logical px at the bottom.
                let h = (48.0 * dpi / 96.0).round() as i32;
                let r = RECT { left: work.left, top: work.bottom - h, right: work.right, bottom: work.bottom };
                (r, BarEdge::Bottom)
            };
            Self { monitor, dpi, bar, edge, work }
        }
    }

    pub fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    /// Height of the taskbar in DIPs.
    pub fn bar_height(&self) -> f32 {
        (self.bar.bottom - self.bar.top) as f32 / self.scale()
    }
}

/// Where the clock area starts along the taskbar (screen px).
pub fn tray_start(vertical: bool) -> Option<i32> {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW};
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let tray = FindWindowExW(bar, None, w!("TrayNotifyWnd"), None).ok()?;
        let mut r = RECT::default();
        GetWindowRect(tray, &mut r).ok()?;
        (r.right > r.left && r.bottom > r.top).then_some(if vertical { r.top } else { r.left })
    }
}

/// Is the Start button at the start of the taskbar? Always on Windows 10; on
/// Windows 11, if the icons were aligned to the left.
pub fn start_button_first() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    if kyse_core::modules::windows_10() {
        return true;
    }
    let (mut left, mut size) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("TaskbarAl"), RRF_RT_REG_DWORD, None, Some((&raw mut left).cast()), Some(&mut size)) };
    // Without the value, the icons are centered.
    read.is_ok() && left == 0
}

/// Is there a game, full-screen video or presentation in the foreground?
pub fn fullscreen_active() -> bool {
    unsafe { SHQueryUserNotificationState() }
        .map(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
        .unwrap_or(false)
}

/// Puts the window back above the other "always on top" ones (the taskbar goes
/// on top when it is clicked), only if one of them is covering it: moving it
/// costs far more than looking. `stuck` remembers the ones that can't be
/// passed (Windows keeps some always higher). Says whether it moved.
pub fn keep_on_top(hwnd: HWND, stuck: &mut Vec<isize>) -> bool {
    // The taskbar always counts: with Start open it can't be passed, but later it can.
    if covering(hwnd).iter().all(|w| stuck.contains(w) && !is_taskbar(*w)) {
        return false;
    }
    raise(hwnd);
    *stuck = covering(hwnd);
    true
}

/// Above the other "always on top" ones.
pub fn raise(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Whether `other` is somewhere above this one.
pub fn is_below(hwnd: HWND, other: HWND) -> bool {
    let mut next = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
    // As in `covering`: it never goes round forever.
    for _ in 0..500 {
        match next {
            Ok(w) if w == other => return true,
            Ok(w) => next = unsafe { GetWindow(w, GW_HWNDPREV) },
            Err(_) => break,
        }
    }
    false
}

/// The monitors with some maximized window in view (on this desktop).
pub fn maximized_monitors() -> Vec<isize> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        if IsZoomed(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !cloaked(hwnd) {
            let mut class = [0u16; 32];
            let n = GetClassNameW(hwnd, &mut class) as usize;
            // The desktop also says it is maximized.
            if !matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW") {
                (*(found.0 as *mut Vec<isize>)).push(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize);
            }
        }
        TRUE
    }
    let mut found: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Is there one on the main display?
pub fn maximized_on_main() -> bool {
    let main = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize;
    maximized_monitors().contains(&main)
}

/// On another virtual desktop, or suspended: it is there but can't be seen.
fn cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let read = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), std::mem::size_of::<u32>() as u32) };
    read.is_ok() && cloaked != 0
}

fn is_taskbar(hwnd: isize) -> bool {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(HWND(hwnd as _), &mut class) };
    matches!(String::from_utf16_lossy(&class[..len.max(0) as usize]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// The visible windows of other programs on top of this one.
fn covering(hwnd: HWND) -> Vec<isize> {
    let mut found = Vec::new();
    let mut own = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut own).is_err() {
            return found;
        }
        let mut next = GetWindow(hwnd, GW_HWNDPREV);
        // The order can change while it is being read: it never goes round forever.
        for _ in 0..500 {
            let Ok(w) = next else { break };
            let (mut r, mut pid) = (RECT::default(), 0);
            if IsWindowVisible(w).as_bool()
                && GetWindowRect(w, &mut r).is_ok()
                && r.left < own.right
                && r.right > own.left
                && r.top < own.bottom
                && r.bottom > own.top
            {
                GetWindowThreadProcessId(w, Some(&mut pid));
                if pid != std::process::id() {
                    found.push(w.0 as isize);
                }
            }
            next = GetWindow(w, GW_HWNDPREV);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_comes_from_the_shape() {
        let monitor = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let at = |left, top, right, bottom| BarEdge::of(&RECT { left, top, right, bottom }, &monitor);
        assert_eq!(at(0, 1032, 1920, 1080), BarEdge::Bottom);
        assert_eq!(at(0, 0, 1920, 48), BarEdge::Top);
        assert_eq!(at(0, 0, 72, 1080), BarEdge::Left);
        assert_eq!(at(1848, 0, 1920, 1080), BarEdge::Right);
        // Auto-hidden, it peeks out two pixels.
        assert_eq!(at(0, 1078, 1920, 1080), BarEdge::Bottom);
        assert_eq!(at(1918, 0, 1920, 1080), BarEdge::Right);
    }
}
