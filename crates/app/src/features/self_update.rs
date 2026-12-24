//! Kyse keeps itself up to date: it asks GitHub once a day whether there is a
//! new version, downloads it and replaces its files with the new ones.
//!
//! The SHA-256 sum only says the download arrived complete, not who made it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use kyse_core::{json, paths};

/// Where versions are published. It is the only thing to change if the
/// repository has another name.
const REPO: &str = "kia-kyse/kyse";
/// Between one check and the next, in seconds.
const EVERY: i64 = 24 * 3600;
/// What is replaced: without these two there is no version to install.
pub const PROGRAM: [&str; 2] = ["kyse.exe", "kyse_taskbar.dll"];
/// The ones that come along.
pub const EXTRAS: [&str; 3] = ["README.md", "LICENSE", "licencias-de-terceros.txt"];
/// Argument with which the new version waits for the old one to close.
const ARG: &str = "--tras";

/// The download for this processor.
fn package() -> &'static str {
    if cfg!(target_arch = "aarch64") { "Kyse-arm64.zip" } else { "Kyse-x64.zip" }
}

fn stamp() -> PathBuf {
    paths::data_dir().join("actualizacion.txt")
}

/// Has a day passed since the last check? A clock set back counts too.
pub fn due(now: i64) -> bool {
    let last = std::fs::read_to_string(stamp()).ok().and_then(|t| t.trim().parse::<i64>().ok());
    last.is_none_or(|at| !(0..EVERY).contains(&(now - at)))
}

/// The published version, if it is newer than this one. It is slow: on a
/// thread.
pub fn check(now: i64) -> Result<Option<String>> {
    // It is noted first: without a connection there is no need to insist either.
    let _ = std::fs::write(stamp(), now.to_string());
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let (status, body) = kyse_ui::http::get(&url, Duration::from_secs(20))?;
    match status {
        200 => {}
        // None has been published yet.
        404 => return Ok(None),
        other => bail!("GitHub answered {other}"),
    }
    let body = String::from_utf8_lossy(&body);
    let tag = json::get(&body, "tag_name").and_then(json::string).context("answer without a version")?;
    Ok(newer(&tag, kyse_core::APP_VERSION))
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut numbers = version.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let found = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(found)
}

/// `tag` without the "v", if it is ahead of `current`. Only `v1.2.3` is valid:
/// that way what goes in the download address is numbers and dots.
fn newer(tag: &str, current: &str) -> Option<String> {
    let (new, old) = (parts(tag)?, parts(current)?);
    (new > old).then(|| new.map(|n| n.to_string()).join("."))
}

/// Downloads that version and puts it in place: it is used the next time Kyse
/// opens.
pub fn install(version: &str) -> Result<()> {
    let folder = std::env::current_exe()?.parent().context("no folder")?.to_path_buf();
    let base = format!("https://github.com/{REPO}/releases/download/v{version}/{}", package());
    let fetch = |url: &str| -> Result<Vec<u8>> {
        let (status, body) = kyse_ui::http::get_up_to(url, Duration::from_secs(60), 200 * 1024 * 1024)?;
        if status != 200 {
            bail!("{url} answered {status}");
        }
        Ok(body)
    };
    let sum = fetch(&format!("{base}.sha256"))?;
    let zip = fetch(&base)?;
    if !same_sum(&String::from_utf8_lossy(&sum), &sha256(&zip)?) {
        bail!("the download didn't arrive whole");
    }
    let work = paths::data_dir().join("actualizacion");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let done = unpack(&zip, &work).and_then(|()| swap(&work.join("Kyse"), &folder));
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// `tar.exe` comes with Windows since 1803 and can open a .zip.
fn unpack(zip: &[u8], work: &Path) -> Result<()> {
    let file = work.join("kyse.zip");
    std::fs::write(&file, zip)?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").context("no SystemRoot")?).join(r"System32\tar.exe");
    if !super::maint::clean::run_hidden(&tar.to_string_lossy(), &["-xf", &file.to_string_lossy(), "-C", &work.to_string_lossy()]) {
        bail!("couldn't open the .zip");
    }
    Ok(())
}

pub fn aside(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".viejo");
    name.into()
}

/// Replaces the files in `to` with the ones in `from`. An open program can't be
/// overwritten, but it can be moved aside under another name. If something
/// fails, everything goes back to its place.
pub fn swap(from: &Path, to: &Path) -> Result<()> {
    if let Some(missing) = PROGRAM.iter().find(|name| !from.join(name).is_file()) {
        bail!("the download doesn't have {missing}");
    }
    let mut moved = Vec::new();
    let result = PROGRAM.iter().try_for_each(|name| {
        let place = to.join(name);
        let old = aside(&place);
        let _ = std::fs::remove_file(&old);
        if place.exists() {
            std::fs::rename(&place, &old)?;
            moved.push((old, place.clone()));
        }
        std::fs::copy(from.join(name), &place).map(|_| ())
    });
    if let Err(err) = result {
        for (old, place) in moved.into_iter().rev() {
            let _ = std::fs::remove_file(&place);
            let _ = std::fs::rename(&old, &place);
        }
        return Err(anyhow!("couldn't write to {}: {err}", to.display()));
    }
    for name in EXTRAS {
        if from.join(name).is_file() {
            let _ = std::fs::copy(from.join(name), to.join(name));
        }
    }
    Ok(())
}

/// Opens the version just installed, which waits for this one to close.
pub fn reopen(version: &str) -> Result<()> {
    std::process::Command::new(std::env::current_exe()?).args([ARG, &std::process::id().to_string(), version]).spawn()?;
    Ok(())
}

/// On starting after an update: waits for the old version and returns the
/// number of the new one.
pub fn wait_for_old() -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [arg, pid, version] = args.as_slice() else { return None };
    let pid = pid.parse().ok().filter(|_| arg == ARG)?;
    unsafe {
        if let Ok(old) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(old, 20_000);
            let _ = CloseHandle(old);
        }
    }
    Some(version.clone())
}

/// Deletes what was moved aside in the last update.
pub fn clean_up() {
    let Some(folder) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf())) else { return };
    for name in PROGRAM {
        let _ = std::fs::remove_file(aside(&folder.join(name)));
    }
}

/// The line of the .sha256: the sum, two spaces and the name of the .zip.
fn same_sum(line: &str, sum: &str) -> bool {
    line.split_whitespace().next().is_some_and(|told| told.len() == 64 && told.eq_ignore_ascii_case(sum))
}

fn sha256(data: &[u8]) -> Result<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok()?;
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_version_counts() {
        // Trying a version before it is published: the published one is older.
        assert_eq!(newer("v0.1.0", "0.1.1"), None);
        assert_eq!(newer("v0.2.0", "0.1.0").as_deref(), Some("0.2.0"));
        assert_eq!(newer("v0.10.0", "0.9.9").as_deref(), Some("0.10.0"));
        assert_eq!(newer("1.0.0", "0.9.9").as_deref(), Some("1.0.0"));
        for same_or_odd in ["v0.1.0", "v0.0.9", "", "v1", "v2.0.0-beta", "v1.2.3.4", "../../other/v9.9.9", "v9.9.9/../x"] {
            assert_eq!(newer(same_or_odd, "0.1.0"), None, "{same_or_odd}");
        }
        assert!(parts(kyse_core::APP_VERSION).is_some(), "the version in Cargo.toml");
    }

    #[test]
    fn the_checksum_has_to_match() {
        let sum = sha256(b"abc").unwrap();
        assert_eq!(sum, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(same_sum(&format!("{sum}  Kyse-x64.zip\n"), &sum));
        assert!(same_sum(&sum.to_uppercase(), &sum));
        assert!(!same_sum("", &sum) && !same_sum("<html>", &sum) && !same_sum(&sum[..10], &sum));
        assert!(!same_sum(&sum, &sha256(b"abd").unwrap()));
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("kyse-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, to) = (root.join("new"), root.join("installed"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        for file in PROGRAM {
            std::fs::write(from.join(file), "new").unwrap();
            std::fs::write(to.join(file), "old").unwrap();
        }
        (from, to)
    }

    #[test]
    fn the_new_files_take_the_place_of_the_old() {
        let (from, to) = scratch("swap");
        std::fs::write(from.join("LICENSE"), "MIT").unwrap();
        std::fs::write(to.join("mine.txt"), "mine").unwrap();
        swap(&from, &to).unwrap();
        for file in PROGRAM {
            assert_eq!(std::fs::read_to_string(to.join(file)).unwrap(), "new");
            assert_eq!(std::fs::read_to_string(aside(&to.join(file))).unwrap(), "old");
        }
        assert!(to.join("LICENSE").is_file() && to.join("mine.txt").is_file());
        // Again, with what was moved aside before still there.
        swap(&from, &to).unwrap();
        std::fs::remove_dir_all(to.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failed_change_leaves_everything_as_it_was() {
        let (from, to) = scratch("failure");
        // The second one can't be moved aside: there is a non-empty folder with that
        // name.
        let wall = aside(&to.join(PROGRAM[1]));
        std::fs::create_dir_all(wall.join("dentro")).unwrap();
        assert!(swap(&from, &to).is_err());
        for file in PROGRAM {
            assert_eq!(std::fs::read_to_string(to.join(file)).unwrap(), "old", "{file}");
        }
        // And if the download is missing something, it doesn't even start.
        std::fs::remove_file(from.join(PROGRAM[1])).unwrap();
        assert!(swap(&from, &to).is_err());
        assert!(!aside(&to.join(PROGRAM[0])).exists());
        std::fs::remove_dir_all(to.parent().unwrap()).unwrap();
    }

    #[test]
    fn windows_can_open_the_zip() {
        let (from, to) = scratch("zip");
        let root = to.parent().unwrap();
        std::fs::rename(&from, root.join("Kyse")).unwrap();
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
        let zip = root.join("Kyse-x64.zip");
        let made = std::process::Command::new(&tar).args(["-a", "-cf"]).arg(&zip).arg("-C").arg(root).arg("Kyse").status().unwrap();
        assert!(made.success());
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        unpack(&std::fs::read(&zip).unwrap(), &work).unwrap();
        swap(&work.join("Kyse"), &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join(PROGRAM[0])).unwrap(), "new");
        std::fs::remove_dir_all(root).unwrap();
    }
}
