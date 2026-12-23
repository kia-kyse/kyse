//! Focus mode: during a work phase of the pomodoro, Windows is in "Do not
//! disturb" (a focus session, like the Clock app's). Only the session Kyse
//! started is ended.

use std::cell::Cell;
use std::time::Duration;

use windows::Foundation::DateTime;
use windows::UI::Shell::FocusSessionManager;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

thread_local! {
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// `Some(d)`: focus for `d` (if there wasn't a session already). `None`: ends
/// Kyse's.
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

/// Windows 10 has no focus sessions, and the first Windows 11 versions don't
/// allow using them. It doesn't change while Kyse is open.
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
        return Ok(false); // the user already had it: it isn't ours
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
