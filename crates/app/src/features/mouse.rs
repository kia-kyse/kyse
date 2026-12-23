//! Ajustes del ratón que Windows ya sabe hacer, pero que esconde: quitar la
//! aceleración del puntero y que el foco siga al ratón.
//!
//! Se cambian solo para esta sesión (sin `SPIF_UPDATEINIFILE`), y al apagarlos
//! o salir de Kyse vuelve lo que había. Si Kyse se cierra mal, lo de antes
//! vuelve al cerrar sesión.

use std::ffi::c_void;

use windows::Win32::Foundation::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPI_GETACTIVEWINDOWTRACKING, SPI_GETACTIVEWNDTRKTIMEOUT, SPI_GETMOUSE,
    SPI_SETACTIVEWINDOWTRACKING, SPI_SETACTIVEWNDTRKTIMEOUT, SPI_SETMOUSE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Espera antes de activar la ventana bajo el puntero.

#[derive(Default)]
pub struct Mouse {
    /// Umbrales y aceleración de antes de quitarla.
    saved_accel: Option<[i32; 3]>,
    /// Seguimiento y espera de antes de activarlo.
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
                // En estos dos, el valor va en pvParam como puntero "entero".
                set(SPI_SETACTIVEWNDTRKTIMEOUT, 0, focus_delay_ms as usize as *mut c_void);
                set(SPI_SETACTIVEWINDOWTRACKING, 0, std::ptr::without_provenance_mut(1));
                self.saved_focus = Some((tracking.as_bool(), timeout));
            }
            (true, Some(_)) => {
                // Ya activo: solo puede haber cambiado la espera.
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
