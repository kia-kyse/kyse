//! Who is using a file: the programs that have it open (and so don't let you
//! delete, move or rename it). It asks the Windows Restart Manager, the same
//! one installers use.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmService,
};

/// At most this many files of a folder (and its subfolders) are looked at.
const MAX_FILES: usize = 1500;

#[derive(Debug, Clone)]
pub struct Locker {
    pub pid: u32,
    pub name: String,
    /// A Windows service (force-closing it usually isn't a good idea).
    pub service: bool,
}

/// The programs using any of these files or what is inside these folders.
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
        // This very process has it open, and leaves itself out.
        let lockers = who_uses(std::slice::from_ref(&path)).unwrap();
        assert!(lockers.iter().all(|l| l.pid != std::process::id()));
        drop(file);
        let _ = std::fs::remove_file(&path);
        assert!(who_uses(&[]).unwrap().is_empty());
    }
}
