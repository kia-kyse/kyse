//! Mantener despierto: impide la suspensión (y opcionalmente el apagado de
//! pantalla) mientras la app esté abierta. Debe llamarse desde un hilo que
//! viva toda la ejecución: usamos el hilo principal.

use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

pub fn apply(enabled: bool, keep_display_on: bool) {
    let mut flags = ES_CONTINUOUS;
    if enabled {
        flags |= ES_SYSTEM_REQUIRED;
        if keep_display_on {
            flags |= ES_DISPLAY_REQUIRED;
        }
    }
    let previous = unsafe { SetThreadExecutionState(flags) };
    if previous.0 == 0 {
        tracing::warn!("SetThreadExecutionState falló");
    }
}

/// El primero de `names` (`"vlc.exe"` o `"vlc"`) que esté abierto, si hay alguno.
pub fn running_any(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let wanted: Vec<String> = names.iter().map(|n| stem(n)).collect();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if wanted.contains(&stem(&exe)) {
                found = Some(exe);
                break;
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn stem(name: &str) -> String {
    let name = name.trim();
    Path::new(name).file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().into_owned()).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::stem;

    #[test]
    fn matches_with_or_without_extension() {
        assert_eq!(stem("VLC.exe"), "vlc");
        assert_eq!(stem(" vlc "), "vlc");
    }
}
