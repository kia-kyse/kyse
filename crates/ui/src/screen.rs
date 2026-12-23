//! Geometría del monitor principal y de la barra de tareas, más utilidades
//! para ventanas que viven encima de la barra.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, ABM_GETTASKBARPOS, APPBARDATA,
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarEdge {
    Bottom,
    Top,
    /// Vertical (Windows 11 26H2 deja ponerla a los lados).
    Left,
    Right,
}

impl BarEdge {
    pub fn vertical(self) -> bool {
        matches!(self, BarEdge::Left | BarEdge::Right)
    }

    /// El lado del monitor al que está pegada, por su forma y su sitio.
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
    /// Monitor principal completo, en píxeles físicos.
    pub monitor: RECT,
    pub dpi: f32,
    /// La barra de tareas (o una franja al pie si no se encuentra).
    pub bar: RECT,
    pub edge: BarEdge,
    /// Área de trabajo del monitor principal (sin la barra de tareas).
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
                // Sin barra en esta pantalla: una franja de 48 px lógicos al pie.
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

    /// Alto de la barra en DIPs.
    pub fn bar_height(&self) -> f32 {
        (self.bar.bottom - self.bar.top) as f32 / self.scale()
    }
}

/// Dónde empieza la zona del reloj a lo largo de la barra (px de pantalla).
pub fn tray_start(vertical: bool) -> Option<i32> {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetWindowRect};
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let tray = FindWindowExW(bar, None, w!("TrayNotifyWnd"), None).ok()?;
        let mut r = RECT::default();
        GetWindowRect(tray, &mut r).ok()?;
        (r.right > r.left && r.bottom > r.top).then_some(if vertical { r.top } else { r.left })
    }
}

/// ¿Está el botón de Inicio al principio de la barra? Siempre en Windows 10;
/// en Windows 11, si se alinearon los iconos a la izquierda.
pub fn start_button_first() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    if kyse_core::modules::windows_10() {
        return true;
    }
    let (mut left, mut size) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("TaskbarAl"), RRF_RT_REG_DWORD, None, Some((&raw mut left).cast()), Some(&mut size)) };
    // Sin el valor, los iconos van centrados.
    read.is_ok() && left == 0
}

/// ¿Hay un juego, vídeo a pantalla completa o presentación en primer plano?
pub fn fullscreen_active() -> bool {
    unsafe { SHQueryUserNotificationState() }
        .map(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE)
        .unwrap_or(false)
}

/// Vuelve a poner la ventana encima de las demás "siempre visibles"
/// (la barra de tareas se coloca encima al hacerle clic).
pub fn raise(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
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
        // Oculta sola, asoma dos píxeles.
        assert_eq!(at(0, 1078, 1920, 1080), BarEdge::Bottom);
        assert_eq!(at(1918, 0, 1920, 1080), BarEdge::Right);
    }
}
