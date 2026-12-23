//! Modo concentración: mientras dura un rato de trabajo del pomodoro, Windows
//! está en "No molestar" (una sesión de concentración, como la de la app
//! Reloj). Solo se termina la sesión que empezó Kyse.

use std::cell::Cell;
use std::time::Duration;

use windows::Foundation::DateTime;
use windows::UI::Shell::FocusSessionManager;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

thread_local! {
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// `Some(d)`: concentración durante `d` (si no la había ya). `None`: termina la de Kyse.
pub fn apply(until: Option<Duration>) {
    let result = match until {
        Some(d) if !OURS.get() => start(d).map(|started| OURS.set(started)),
        None if OURS.get() => {
            OURS.set(false);
            stop()
        }
        _ => Ok(()),
    };
    if let Err(err) = result {
        tracing::warn!("modo concentración: {err}");
    }
}

#[allow(dead_code)]
pub fn active_by_us() -> bool {
    OURS.get()
}

/// Windows 10 no tiene sesiones de concentración, y los primeros Windows 11 no
/// las dejan usar. No cambia mientras Kyse está abierto.
fn supported() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(|| FocusSessionManager::IsSupported().unwrap_or(false))
}

fn start(d: Duration) -> windows::core::Result<bool> {
    if !supported() {
        return Ok(false);
    }
    let manager = FocusSessionManager::GetDefault()?;
    if manager.IsFocusActive()? {
        return Ok(false); // ya la tenía el usuario: no es nuestra
    }
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (u64::from(now.dwHighDateTime) << 32 | u64::from(now.dwLowDateTime)) as i64;
    let end = DateTime { UniversalTime: now + (d.as_millis() as i64) * 10_000 };
    manager.TryStartFocusSession2(end)?;
    Ok(true)
}

fn stop() -> windows::core::Result<()> {
    FocusSessionManager::GetDefault()?.DeactivateFocus()
}
