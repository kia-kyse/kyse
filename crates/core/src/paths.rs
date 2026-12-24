use std::path::PathBuf;
use std::sync::Mutex;

use crate::APP_NAME;

/// Previous name of the app: its folders are moved to the new ones.
pub const LEGACY_NAME: &str = "Boris";

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_NAME)
}

/// The app was called Boris: if its folders exist and Kyse's don't, they are
/// renamed (configuration, notes, pinned entries and log are kept). Call once
/// at startup, before reading the configuration.
pub fn migrate_legacy() {
    for var in ["APPDATA", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(var).map(PathBuf::from) else { continue };
        let (old, new) = (base.join(LEGACY_NAME), base.join(APP_NAME));
        if old.is_dir() && !new.exists() {
            if let Err(err) = std::fs::rename(&old, &new) {
                tracing_free_warn(&format!("couldn't move {} to {}: {err}", old.display(), new.display()));
            }
        }
    }
    let old_log = data_dir().join("boris.log");
    if old_log.exists() && !log_file().exists() {
        let _ = std::fs::rename(old_log, log_file());
    }
}

/// The core doesn't depend on `tracing`: the warning goes to standard error.
fn tracing_free_warn(text: &str) {
    eprintln!("{text}");
}

/// Where it really is on the disk. If Kyse was opened by a packaged app (from
/// the Store, MSIX), Windows gives it a private copy of AppData that Notepad or
/// File Explorer don't see at the usual path: with the real path anyone can
/// find it, the administrator copy included.
pub fn real(path: PathBuf) -> PathBuf {
    let Ok(full) = path.canonicalize() else { return path };
    let text = full.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

/// [`real`], asking the disk only once for each folder that exists: the data
/// folders are needed every couple of seconds.
fn known(path: PathBuf) -> PathBuf {
    static KNOWN: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap();
    if let Some((_, found)) = known.iter().find(|(p, _)| *p == path) {
        return found.clone();
    }
    let found = real(path.clone());
    if found.exists() {
        known.push((path, found.clone()));
    }
    found
}

/// `%APPDATA%\Kyse`: configuration (synced with the roaming profile).
pub fn config_dir() -> PathBuf {
    known(env_dir("APPDATA"))
}

/// `%LOCALAPPDATA%\Kyse`: logs and data local to the machine.
pub fn data_dir() -> PathBuf {
    known(env_dir("LOCALAPPDATA"))
}

/// Writes through a temporary file: an interruption halfway leaves the previous
/// one, not an empty one.
pub fn write_atomic(path: &std::path::Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn log_file() -> PathBuf {
    data_dir().join("kyse.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_replaces_the_whole_file() {
        let dir = std::env::temp_dir().join(format!("kyse-write-{}", std::process::id()));
        let file = dir.join("sub").join("a.txt");
        write_atomic(&file, "one, long").unwrap();
        write_atomic(&file, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "no temporary files");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn real_paths_have_no_prefix() {
        let dir = std::env::temp_dir();
        let real = real(dir.clone());
        assert!(real.is_dir());
        assert!(!real.to_string_lossy().starts_with(r"\\?"));
        let missing = dir.join("this-does-not-exist-kyse");
        assert_eq!(super::real(missing.clone()), missing);
    }
}
