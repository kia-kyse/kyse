//! Mouse settings Windows already knows how to do but hides: removing pointer
//! acceleration and making focus follow the mouse.
//!
//! They are changed only for this session (without `SPIF_UPDATEINIFILE`), and
//! when they are turned off or Kyse quits, the previous ones come back. If Kyse
//! closes badly, the previous ones come back on signing out.

use std::ffi::c_void;

use windows::Win32::Foundation::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPI_GETACTIVEWINDOWTRACKING, SPI_GETACTIVEWNDTRKTIMEOUT, SPI_GETMOUSE,
    SPI_SETACTIVEWINDOWTRACKING, SPI_SETACTIVEWNDTRKTIMEOUT, SPI_SETMOUSE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Wait before activating the window under the pointer.

#[derive(Default)]
pub struct Mouse {
    /// Thresholds and acceleration from before removing it.
    saved_accel: Option<[i32; 3]>,
    /// Tracking and wait from before turning it on.
    saved_focus: Option<(bool, u32)>,
}

impl Mouse {
    pub fn apply(&mut self, no_acceleration: bool, focus_follows: bool, focus_delay_ms: u32) {
        self.set_acceleration(no_acceleration);
        self.set_focus_follows(focus_follows, focus_delay_ms);
    }

    fn set_acceleration(&mut self, off: bool) {
        match (off, self.saved_accel) {
            (true, None) => {
                let mut current = [0i32; 3];
                if !get(SPI_GETMOUSE, current.as_mut_ptr().cast()) {
                    return;
                }
                if current[2] != 0 {
                    set(SPI_SETMOUSE, 0, [current[0], current[1], 0].as_mut_ptr().cast());
                }
                self.saved_accel = Some(current);
            }
            (false, Some(mut saved)) => {
                set(SPI_SETMOUSE, 0, saved.as_mut_ptr().cast());
                self.saved_accel = None;
            }
            _ => {}
        }
    }

    fn set_focus_follows(&mut self, on: bool, focus_delay_ms: u32) {
        match (on, self.saved_focus) {
            (true, None) => {
                let mut tracking = BOOL(0);
                let mut timeout = 0u32;
                if !get(SPI_GETACTIVEWINDOWTRACKING, (&mut tracking as *mut BOOL).cast())
                    || !get(SPI_GETACTIVEWNDTRKTIMEOUT, (&mut timeout as *mut u32).cast())
                {
                    return;
                }
                // In these two, the value goes in pvParam as an "integer" pointer.
                set(SPI_SETACTIVEWNDTRKTIMEOUT, 0, focus_delay_ms as usize as *mut c_void);
                set(SPI_SETACTIVEWINDOWTRACKING, 0, std::ptr::without_provenance_mut(1));
                self.saved_focus = Some((tracking.as_bool(), timeout));
            }
            (true, Some(_)) => {
                // Already active: only the wait can have changed.
                set(SPI_SETACTIVEWNDTRKTIMEOUT, 0, focus_delay_ms as usize as *mut c_void);
            }
            (false, Some((tracking, timeout))) => {
                set(SPI_SETACTIVEWNDTRKTIMEOUT, 0, timeout as usize as *mut c_void);
                set(SPI_SETACTIVEWINDOWTRACKING, 0, usize::from(tracking) as *mut c_void);
                self.saved_focus = None;
            }
            _ => {}
        }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        self.apply(false, false, 0);
    }
}

fn get(action: windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_ACTION, out: *mut c_void) -> bool {
    unsafe { SystemParametersInfoW(action, 0, Some(out), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() }
}

fn set(action: windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_ACTION, ui: u32, value: *mut c_void) {
    unsafe {
        if let Err(err) = SystemParametersInfoW(action, ui, Some(value), SPIF_SENDCHANGE) {
            tracing::warn!("SystemParametersInfo({action:?}): {err}");
        }
    }
}
