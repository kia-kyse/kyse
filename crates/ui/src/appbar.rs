//! A strip along the top of the screen reserved for Kyse, the way the taskbar
//! reserves its own: maximized windows and the desktop icons leave it free.
//!
//! Explorer answers by sending messages to every window, Kyse's included: call
//! these functions without the interface's state borrowed.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA};

/// Explorer has something to say (`ABN_*` in the first parameter).
pub const WM_APPBAR: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 12;

thread_local! {
    /// The strip that is ours now (empty: asked for, without a place yet).
    static CLAIMED: Cell<Option<RECT>> = const { Cell::new(None) };
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, ..Default::default() }
}

/// Whether the strip is reserved.
pub fn claimed() -> bool {
    CLAIMED.get().is_some()
}

/// Reserves the strip, or checks that it is still in place. Returns where it is:
/// if the taskbar is at the top, below it.
pub fn claim(hwnd: HWND, monitor: RECT, height: i32) -> RECT {
    let wanted = RECT { bottom: monitor.top + height, ..monitor };
    let mut data = data(hwnd);
    unsafe {
        if !claimed() {
            if SHAppBarMessage(ABM_NEW, &mut data) == 0 {
                // Without Explorer there is nobody to reserve it: later.
                tracing::warn!("menu bar: Windows doesn't reserve its place yet");
                return wanted;
            }
            CLAIMED.set(Some(RECT::default()));
        }
        data.rc = wanted;
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.bottom = data.rc.top + height;
        if CLAIMED.get() != Some(data.rc) {
            SHAppBarMessage(ABM_SETPOS, &mut data);
            CLAIMED.set(Some(data.rc));
        }
    }
    data.rc
}

/// Gives the strip back.
pub fn release(hwnd: HWND) {
    if CLAIMED.take().is_some() {
        unsafe { SHAppBarMessage(ABM_REMOVE, &mut data(hwnd)) };
    }
}

/// Explorer started again and knows nothing of what was reserved.
pub fn forget() {
    CLAIMED.set(None);
}
