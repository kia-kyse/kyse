//! Acciones de un clic del panel: tema claro/oscuro, vaciar la papelera y
//! mostrar u ocultar los iconos del escritorio.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, IsWindowVisible, SendMessageW, WM_COMMAND};

use super::auto_theme;

/// Cambia entre claro y oscuro; devuelve `true` si ahora es claro.
pub fn toggle_theme() -> Option<bool> {
    let light = !auto_theme::current_light()?;
    auto_theme::apply(light);
    Some(light)
}

/// Vacía la papelera en otro hilo: Windows muestra su propia confirmación.
pub fn empty_recycle_bin() {
    std::thread::spawn(|| unsafe {
        if let Err(err) = SHEmptyRecycleBinW(None, None, 0) {
            // Papelera vacía o el usuario dijo que no.
            tracing::debug!("vaciar la papelera: {err}");
        }
    });
}

/// Alterna los iconos del escritorio (lo mismo que Ver › Mostrar iconos).
/// Devuelve si ahora se ven.
pub fn toggle_desktop_icons() -> Option<bool> {
    /// Comando de la vista del escritorio que alterna los iconos.
    const TOGGLE_ICONS: usize = 0x7402;
    let view = desktop_view()?;
    unsafe {
        SendMessageW(view, WM_COMMAND, WPARAM(TOGGLE_ICONS), LPARAM(0));
        let list = FindWindowExW(view, None, w!("SysListView32"), None).ok()?;
        Some(IsWindowVisible(list).as_bool())
    }
}

/// La vista de iconos del escritorio cuelga de Progman o de un WorkerW.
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
