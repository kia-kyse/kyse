//! The logo in the tray, depending on the taskbar and on whether Kyse is
//! paused.

use kyse_core::icon::Logo;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

pub fn tray_icon(light_taskbar: bool, paused: bool) -> tray_icon::Icon {
    let (logo, tint) = match (paused, light_taskbar) {
        // The light gray of the pause can't be seen on a light taskbar.
        (true, true) => (Logo::Paused, Some([0x50, 0x50, 0x50])),
        (true, false) => (Logo::Paused, None),
        (false, true) => (Logo::Black, None),
        (false, false) => (Logo::White, None),
    };
    // The exact size Windows paints: without rescaling it stays sharp.
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
    tray_icon::Icon::from_rgba(logo.rgba(n, tint), n, n).expect("icono válido")
}
