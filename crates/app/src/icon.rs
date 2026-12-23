//! El logo en la bandeja, según la barra de tareas y si Kyse está en pausa.

use kyse_core::icon::Logo;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

pub fn tray_icon(light_taskbar: bool, paused: bool) -> tray_icon::Icon {
    let (logo, tint) = match (paused, light_taskbar) {
        // El gris claro de la pausa no se ve sobre una barra clara.
        (true, true) => (Logo::Paused, Some([0x50, 0x50, 0x50])),
        (true, false) => (Logo::Paused, None),
        (false, true) => (Logo::Black, None),
        (false, false) => (Logo::White, None),
    };
    // El tamaño exacto que pinta Windows: sin reescalar queda nítido.
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
    tray_icon::Icon::from_rgba(logo.rgba(n, tint), n, n).expect("icono válido")
}
