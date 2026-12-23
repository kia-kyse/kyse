//! Quién usa un archivo: los programas que lo tienen abierto (y por eso no
//! dejan borrarlo, moverlo o renombrarlo). Lo pregunta al Administrador de
//! reinicio de Windows, el mismo que usan los instaladores.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmService,
};

/// Como mucho se miran estos archivos de una carpeta (y sus subcarpetas).
const MAX_FILES: usize = 1500;

#[derive(Debug, Clone)]
pub struct Locker {
    pub pid: u32,
    pub name: String,
    /// Un servicio de Windows (cerrarlo a la fuerza no suele ser buena idea).
    pub service: bool,
}

/// Los programas que usan alguno de estos archivos o lo que hay en estas carpetas.
pub fn who_uses(paths: &[PathBuf]) -> Result<Vec<Locker>> {
    let mut files = Vec::new();
    for path in paths {
        collect(path, &mut files);
        if files.len() >= MAX_FILES {
            files.truncate(MAX_FILES);
            break;
        }
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut lockers = unsafe { query(&files)? };
    let me = std::process::id();
    lockers.retain(|l| l.pid != me);
    lockers.sort_by_key(|l| l.pid);
    lockers.dedup_by_key(|l| l.pid);
    lockers.sort_by(|a, b| a.service.cmp(&b.service).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(lockers)
}

fn collect(path: &Path, files: &mut Vec<HSTRING>) {
    if files.len() >= MAX_FILES {
        return;
    }
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else { return };
        for entry in entries.flatten() {
            collect(&entry.path(), files);
            if files.len() >= MAX_FILES {
                return;
            }
        }
    } else {
        files.push(HSTRING::from(path.as_os_str()));
    }
}

unsafe fn query(files: &[HSTRING]) -> Result<Vec<Locker>> {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let err = RmStartSession(&mut session, 0, PWSTR(key.as_mut_ptr()));
    if err != ERROR_SUCCESS {
        bail!("RmStartSession: {err:?}");
    }
    let result = (|| {
        let names: Vec<PCWSTR> = files.iter().map(|f| PCWSTR(f.as_ptr())).collect();
        for chunk in names.chunks(200) {
            let err = RmRegisterResources(session, Some(chunk), None, None);
            if err != ERROR_SUCCESS {
                bail!("RmRegisterResources: {err:?}");
            }
        }
        let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
        loop {
            let (mut needed, mut count, mut reasons) = (0u32, infos.len() as u32, 0u32);
            let ptr = if infos.is_empty() { None } else { Some(infos.as_mut_ptr()) };
            let err = RmGetList(session, &mut needed, &mut count, ptr, &mut reasons);
            if err == ERROR_MORE_DATA {
                infos = vec![RM_PROCESS_INFO::default(); needed as usize + 4];
                continue;
            }
            if err != ERROR_SUCCESS {
                bail!("RmGetList: {err:?}");
            }
            infos.truncate(count as usize);
            break;
        }
        Ok(infos
            .iter()
            .map(|info| {
                let raw = &info.strAppName;
                let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                Locker {
                    pid: info.Process.dwProcessId,
                    name: String::from_utf16_lossy(&raw[..len]),
                    service: info.ApplicationType == RmService,
                }
            })
            .collect())
    })();
    let _ = RmEndSession(session);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_who_holds_an_open_file() {
        let path = std::env::temp_dir().join(format!("kyse-bloqueo-{}.txt", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        // Este mismo proceso lo tiene abierto, y se excluye a sí mismo.
        let lockers = who_uses(std::slice::from_ref(&path)).unwrap();
        assert!(lockers.iter().all(|l| l.pid != std::process::id()));
        drop(file);
        let _ = std::fs::remove_file(&path);
        assert!(who_uses(&[]).unwrap().is_empty());
    }
}
