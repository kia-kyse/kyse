//! Pequeñas utilidades de Win32 para el arranque de la app.

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Mutex con nombre que impide abrir dos instancias a la vez.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// `None` si ya hay otra instancia en ejecución.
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

/// La compilación de Windows: 19045 es Windows 10; desde la 22000, Windows 11.
pub fn build() -> Option<u32> {
    use crate::features::maint::reg::{get, Root, Value};
    match get(Root::Machine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")? {
        Value::Sz(build) => build.trim().parse().ok(),
        _ => None,
    }
}

/// Coordenadas nítidas en monitores con distinta escala.
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Abre un archivo o carpeta con el programa indicado (o el predeterminado).
/// `false` si Windows no pudo.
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
            tracing::warn!("no pude abrir {program}: ShellExecute devolvió {}", result.0 as isize);
        }
        ok
    }
}

/// Abre un archivo de texto en el Bloc de notas.
pub fn open_text(path: &std::path::Path) -> bool {
    path.is_file() && open("notepad.exe", Some(&format!("\"{}\"", path.display())))
}

/// Fecha de hoy con el formato corto del usuario ("19/12/2026").
pub fn local_date() -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, DATE_SHORTDATE};
    let mut buf = [0u16; 64];
    let n = unsafe { GetDateFormatEx(windows::core::PCWSTR::null(), DATE_SHORTDATE, None, None, Some(&mut buf), None) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// Hora actual sin segundos, con el formato del usuario ("18:05").
pub fn local_time() -> String {
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut buf = [0u16; 64];
    let n = unsafe { GetTimeFormatEx(windows::core::PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}
