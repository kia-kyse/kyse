//! Small Win32 helpers for starting the app.

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Named mutex that prevents opening two instances at once.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// `None` if another instance is already running.
    pub fn acquire() -> Option<Self> {
        unsafe {
            let name = HSTRING::from(format!("Local\\{}.SingleInstance", kyse_core::APP_NAME));
            let handle = CreateMutexW(None, true, &name).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self(handle))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The Windows build: 19045 is Windows 10; from 22000 on, Windows 11.
pub fn build() -> Option<u32> {
    use crate::features::maint::reg::{get, Root, Value};
    match get(Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")? {
        Value::Sz(build) => build.trim().parse().ok(),
        _ => None,
    }
}

/// Sharp coordinates on monitors with different scales.
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Opens a file or folder with the given program (or the default one). `false`
/// if Windows couldn't.
pub fn open(program: &str, argument: Option<&str>) -> bool {
    let program = HSTRING::from(program);
    let argument = argument.map(HSTRING::from);
    unsafe {
        let result = ShellExecuteW(
            None,
            w!("open"),
            &program,
            argument.as_ref().map_or(windows::core::PCWSTR::null(), |a| windows::core::PCWSTR(a.as_ptr())),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        let ok = result.0 as isize > 32;
        if !ok {
            tracing::warn!("couldn't open {program}: ShellExecute returned {}", result.0 as isize);
        }
        ok
    }
}

/// Opens a text file in Notepad.
pub fn open_text(path: &std::path::Path) -> bool {
    path.is_file() && open("notepad.exe", Some(&format!("\"{}\"", path.display())))
}

/// Today's date in the user's short format ("19/12/2026").
pub fn local_date() -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, DATE_SHORTDATE};
    let mut buf = [0u16; 64];
    let n = unsafe { GetDateFormatEx(windows::core::PCWSTR::null(), DATE_SHORTDATE, None, None, Some(&mut buf), None) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Current time without seconds, in the user's format ("18:05").
pub fn local_time() -> String {
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut buf = [0u16; 64];
    let n = unsafe { GetTimeFormatEx(windows::core::PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}
