//! Download alerts: looks at the Downloads folder when Windows says it changed
//! and tells when a new file has finished arriving (the browser's temporary ones, such as
//! `.crdownload`, are ignored until they change name).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;

use super::folder_watch::FolderWatch;
use super::switch::Switch;

/// How often it looks while something is arriving.
const LOOK: Duration = Duration::from_secs(2);
/// With nothing arriving it only looks when Windows says something changed, and
/// after this time in case a notice was missed.
const QUIET_LOOK: Duration = Duration::from_secs(60);
const TEMPORARY: &[&str] = &["crdownload", "part", "partial", "tmp", "download", "opdownload", "!ut", "aria2"];

pub(super) fn downloads_dir() -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let dir = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        dir
    }
}

/// Is it an unfinished file or one that isn't of interest?
pub fn ignored(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || lower.starts_with("~$")
        || lower == "desktop.ini"
        || Path::new(&lower).extension().and_then(|e| e.to_str()).is_some_and(|e| TEMPORARY.contains(&e))
}

/// `None` if it can't be read now: not the same as an empty folder (when it
/// came back, everything would look newly downloaded).
fn snapshot(dir: &Path) -> Option<HashMap<String, u64>> {
    let entries = std::fs::read_dir(dir).ok()?;
    let files = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            (meta.is_file() && !ignored(&name)).then_some((name, meta.len()))
        })
        .collect();
    Some(files)
}

/// Sends the name of each file that finishes downloading.
pub fn spawn(tx: Sender<String>, main_thread: u32, wake: u32, enabled: Switch) {
    let spawned = std::thread::Builder::new().name("downloads".into()).spawn(move || {
        let Some(dir) = downloads_dir() else {
            tracing::warn!("couldn't find the Downloads folder");
            return;
        };
        follow(&dir, &enabled, |name| {
            let sent = tx.send(name).is_ok();
            unsafe {
                let _ = PostThreadMessageW(main_thread, wake, WPARAM(0), LPARAM(0));
            }
            sent
        });
    });
    if let Err(err) = spawned {
        tracing::warn!("no download alerts: {err}");
    }
}

/// Until `send` says there is nobody left to tell.
fn follow(dir: &Path, enabled: &Switch, mut send: impl FnMut(String) -> bool) {
    let mut known: HashSet<String> = HashSet::new();
    let mut pending: HashMap<String, u64> = HashMap::new();
    let mut watching = false;
    let mut watch: Option<FolderWatch> = None;
    loop {
        if !enabled.is_on() {
            watching = false;
            watch = None;
            enabled.wait_until(true);
        }
        if watch.is_none() {
            watch = FolderWatch::new(dir);
        }
        match &watch {
            // Everything announced: nothing to do until it changes.
            Some(w) if watching && pending.is_empty() => match w.changed(QUIET_LOOK) {
                // A download changes the folder all the time: not after each piece.
                Some(true) => std::thread::sleep(LOOK / 2),
                Some(false) => {}
                None => watch = None,
            },
            _ => std::thread::sleep(LOOK),
        }
        // Turned off while it waited.
        if !enabled.is_on() {
            continue;
        }
        // What has changed up to now is seen in this look.
        if let Some(w) = &watch {
            (0..50).find(|_| w.changed(Duration::ZERO) != Some(true));
        }
        let Some(now) = snapshot(dir) else { continue };
        if !watching {
            // When turned on: what was already there isn't new.
            known = now.keys().cloned().collect();
            pending.clear();
            watching = true;
            continue;
        }
        known.retain(|name| now.contains_key(name));
        for (name, size) in &now {
            if known.contains(name) {
                continue;
            }
            // New: it is announced when its size stops changing.
            match pending.insert(name.clone(), *size) {
                Some(before) if before == *size && *size > 0 => {
                    pending.remove(name);
                    known.insert(name.clone());
                    if !send(name.clone()) {
                        return;
                    }
                }
                _ => {}
            }
        }
        pending.retain(|name, _| now.contains_key(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_downloads_are_announced() {
        let dir = std::env::temp_dir().join(format!("Kyse-downloads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.txt"), "old").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let folder = dir.clone();
        let thread = std::thread::spawn(move || {
            let on = Switch::default();
            on.set(true);
            follow(&folder, &on, |name| tx.send(name).is_ok())
        });
        // The first look is what was already there.
        assert!(rx.recv_timeout(LOOK * 2).is_err());
        std::fs::write(dir.join("film.mp4.crdownload"), "half").unwrap();
        assert!(rx.recv_timeout(LOOK * 3).is_err());
        std::fs::rename(dir.join("film.mp4.crdownload"), dir.join("film.mp4")).unwrap();
        assert_eq!(rx.recv_timeout(LOOK * 4).unwrap(), "film.mp4");
        assert!(rx.recv_timeout(LOOK).is_err());
        drop(rx);
        std::fs::write(dir.join("last.txt"), "last").unwrap();
        thread.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn half_downloaded_files_are_ignored() {
        assert!(ignored("video.mp4.crdownload"));
        assert!(ignored("setup.exe.part"));
        assert!(ignored("desktop.ini"));
        assert!(ignored("~$report.docx"));
        assert!(!ignored("report.pdf"));
        assert!(!ignored("photo.JPG"));
    }
}
