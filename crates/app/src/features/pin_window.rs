//! Fijar la ventana activa por encima de todas (y soltarla con el mismo atajo).

use std::collections::HashSet;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetShellWindow, GetWindowLongPtrW, GetWindowTextW, IsWindow, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
};

use super::quit_app::window_app_name;

pub enum Outcome {
    Pinned(String),
    Unpinned(String),
    Ignored,
    /// Windows no deja (la app corre como administrador).
    Denied(String),
}

#[derive(Default)]
pub struct Pins {
    /// Ventanas que fijamos nosotros, para soltarlas al salir.
    windows: HashSet<isize>,
}

impl Pins {
    pub fn toggle_foreground(&mut self) -> Outcome {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_invalid() || hwnd == unsafe { GetShellWindow() } || super::quit_app::is_shell(hwnd) {
            return Outcome::Ignored;
        }
        let name = window_app_name(hwnd).unwrap_or_else(|| t!("La ventana").into());
        if is_topmost(hwnd) {
            set_topmost(hwnd, false);
            if is_topmost(hwnd) {
                return Outcome::Denied(name);
            }
            self.windows.remove(&(hwnd.0 as isize));
            Outcome::Unpinned(name)
        } else {
            set_topmost(hwnd, true);
            if !is_topmost(hwnd) {
                return Outcome::Denied(name);
            }
            self.windows.insert(hwnd.0 as isize);
            Outcome::Pinned(name)
        }
    }

    /// Olvida las ventanas cerradas o que ya no están encima (otra app o el
    /// usuario les quitó "siempre encima"). Devuelve `true` si cambió algo.
    pub fn prune(&mut self) -> bool {
        let before = self.windows.len();
        self.windows.retain(|&raw| {
            let hwnd = HWND(raw as *mut _);
            unsafe { IsWindow(hwnd) }.as_bool() && is_topmost(hwnd)
        });
        self.windows.len() != before
    }

    /// Ventanas fijadas: (HWND, app, título), ordenadas por app.
    pub fn list(&self) -> Vec<(isize, String, String)> {
        let mut list: Vec<_> = self
            .windows
            .iter()
            .map(|&raw| {
                let hwnd = HWND(raw as *mut _);
                let app = window_app_name(hwnd).unwrap_or_else(|| t!("Ventana").into());
                (raw, app, window_title(hwnd))
            })
            .collect();
        list.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
        list
    }

    /// Suelta una ventana concreta. Devuelve el nombre de su app.
    pub fn release(&mut self, raw: isize) -> Option<String> {
        if !self.windows.remove(&raw) {
            return None;
        }
        let hwnd = HWND(raw as *mut _);
        if !unsafe { IsWindow(hwnd) }.as_bool() {
            return None;
        }
        set_topmost(hwnd, false);
        Some(window_app_name(hwnd).unwrap_or_else(|| t!("La ventana").into()))
    }

    pub fn count(&self) -> usize {
        self.windows.len()
    }

    /// Suelta las ventanas que sigan fijadas (al cerrar la app o desde Ajustes).
    pub fn release_all(&mut self) {
        for raw in self.windows.drain() {
            let hwnd = HWND(raw as *mut _);
            if unsafe { IsWindow(hwnd) }.as_bool() {
                set_topmost(hwnd, false);
            }
        }
    }
}

fn set_topmost(hwnd: HWND, on: bool) {
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    if let Err(err) = unsafe { SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) } {
        tracing::warn!("no pude cambiar 'siempre encima': {err}");
    }
}

fn is_topmost(hwnd: HWND) -> bool {
    (unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32) & WS_EX_TOPMOST.0 != 0
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..len])
}
