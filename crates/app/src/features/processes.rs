//! Procesos en marcha, para buscarlos y cerrarlos desde el buscador.

use anyhow::{Context, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

/// Un programa en marcha.
#[derive(Debug, Clone)]
pub struct Process {
    pub pid: u32,
    pub exe: String,
    /// Memoria en uso (conjunto de trabajo), en bytes; 0 si Windows no la da.
    pub memory: u64,
}

/// Procesos de Windows que no conviene cerrar: el sistema se cae o se cierra la sesión.
const PROTECTED: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe",
    "lsaiso.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe", "memory compression", "secure system", "sihost.exe",
    "ctfmon.exe", "audiodg.exe", "spoolsv.exe", "wudfhost.exe", "conhost.exe", "msmpeng.exe",
];

pub fn protected(exe: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    PROTECTED.contains(&exe.as_str())
}

/// Los procesos que se pueden cerrar, de más a menos memoria.
pub fn list() -> Result<Vec<Process>> {
    let me = unsafe { GetCurrentProcessId() };
    let mut out = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).context("instantánea de procesos")?;
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let pid = entry.th32ProcessID;
            if pid > 4 && pid != me && !protected(&exe) {
                out.push(Process { pid, memory: memory_of(pid), exe });
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.exe.cmp(&b.exe)));
    Ok(out)
}

fn memory_of(pid: u32) -> u64 {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut counters = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        let ok = K32GetProcessMemoryInfo(handle, &mut counters, counters.cb).as_bool();
        let _ = CloseHandle(handle);
        if ok {
            counters.WorkingSetSize as u64
        } else {
            0
        }
    }
}

/// El ejecutable de un proceso (`"vlc.exe"`).
pub fn exe_name(pid: u32) -> Option<String> {
    let path = super::window_layout::exe_path(pid)?;
    Some(std::path::Path::new(&path).file_name()?.to_string_lossy().into_owned())
}

/// Cierra el proceso a la fuerza (lo que no se guardó se pierde). Con `exe`,
/// solo si sigue siendo ese programa: Windows reutiliza los números, y la
/// lista puede llevar un rato abierta.
pub fn kill(pid: u32, exe: Option<&str>) -> Result<()> {
    if let Some(now) = &exe_name(pid) {
        if protected(now) || exe.is_some_and(|e| !e.eq_ignore_ascii_case(now)) {
            anyhow::bail!("el {pid} ahora es {now}");
        }
    }
    unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_TERMINATE, false, pid).context("sin permiso para cerrarlo")?;
        let result = TerminateProcess(handle, 1).context("Windows no dejó cerrarlo");
        let _ = CloseHandle(handle);
        result
    }
}

/// "350 MB", "1,2 GB".
pub fn pretty_memory(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{} GB", kyse_core::i18n::decimal(mb / 1024.0, 1))
    } else {
        format!("{} MB", mb.round() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_processes_are_protected_and_memory_reads_nicely() {
        assert!(protected("CSRSS.EXE"));
        assert!(protected("svchost.exe"));
        assert!(!protected("chrome.exe"));
        assert_eq!(pretty_memory(350 * 1024 * 1024), "350 MB");
        assert_eq!(pretty_memory(1288 * 1024 * 1024), "1,3 GB");
    }
}
