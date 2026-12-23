//! One-click actions of the panel: light/dark theme, empty the Recycle Bin and
//! show or hide the desktop icons.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, IsWindowVisible, SendMessageW, WM_COMMAND};

use super::auto_theme;

/// Switches between light and dark; returns `true` if it is light now.
pub fn toggle_theme() -> Option<bool> {
    let light = !auto_theme::current_light()?;
    auto_theme::apply(light);
    Some(light)
}

/// Empties the Recycle Bin on another thread: Windows shows its own
/// confirmation.
pub fn empty_recycle_bin() {
    std::thread::spawn(|| unsafe {
        if let Err(err) = SHEmptyRecycleBinW(None, None, 0) {
            // The Recycle Bin is empty or the user said no.
            tracing::debug!("empty the Recycle Bin: {err}");
        }
    });
}

/// Toggles the desktop icons (the same as View › Show desktop icons). Returns
/// whether they are visible now.
pub fn toggle_desktop_icons() -> Option<bool> {
    /// Command of the desktop view that toggles the icons.
    const TOGGLE_ICONS: usize = 0x7402;
    let view = desktop_view()?;
    unsafe {
        SendMessageW(view, WM_COMMAND, WPARAM(TOGGLE_ICONS), LPARAM(0));
        let list = FindWindowExW(view, None, w!("SysListView32"), None).ok()?;
        Some(IsWindowVisible(list).as_bool())
    }
}

/// The desktop's icon view hangs from Progman or from a WorkerW.
fn desktop_view() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        if let Ok(view) = FindWindowExW(progman, None, w!("SHELLDLL_DefView"), None) {
            return Some(view);
        }
        let mut worker = HWND::default();
        loop {
            worker = FindWindowExW(None, worker, w!("WorkerW"), None).ok()?;
            if let Ok(view) = FindWindowExW(worker, None, w!("SHELLDLL_DefView"), None) {
                return Some(view);
            }
        }
    }
}
