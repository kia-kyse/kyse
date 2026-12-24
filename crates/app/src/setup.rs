//! Install, update and remove Kyse. `Kyse-Setup` only unpacks the files and
//! opens this same program with `--instalar`; Windows opens it with
//! `--desinstalar` from Installed apps. Everything belongs to the user: no
//! administrator permission and nothing outside its folder, the Start menu, the
//! desktop and its part of the registry.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use kyse_core::{paths, Config, APP_NAME, APP_VERSION};
use kyse_ui::setup::{self, Choices, Jobs, Kind, Plan};
use windows::core::{w, Interface, GUID, HSTRING};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};

use crate::features::self_update::{self, EXTRAS, PROGRAM};
use crate::features::{autostart, claude_limits, empty_folder, maint};
use maint::reg::{self, Root, Value};

const INSTALL: &str = "--instalar";
const UNINSTALL: &str = "--desinstalar";
/// Without a window or questions, as winget and company ask for.
const SILENT: &str = "/S";
const EXE: &str = "kyse.exe";
/// The entry in Installed apps.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Kyse";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// If it was opened to install or remove, does it and returns the exit code.
pub fn from_args() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case(SILENT));
    let mode = args.first().map(String::as_str).filter(|m| [INSTALL, UNINSTALL].contains(m))?;
    crate::platform::enable_dpi_awareness();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // The language already chosen in Kyse; the first time, the Windows one.
    if paths::config_file().is_file() {
        let _ = Config::reread();
    } else {
        setup::use_system_language();
    }
    let done = if mode == INSTALL { install(silent) } else { uninstall(&args, silent) };
    Some(if done { 0 } else { 1 })
}

fn install(silent: bool) -> bool {
    let Some(source) = own_folder() else { return false };
    let installed = installed_folder();
    let folder = installed.clone().unwrap_or_else(|| known(&FOLDERID_LocalAppData).unwrap_or_default().join("Programs").join(APP_NAME));
    let kind = if installed.is_some() { Kind::Update } else { Kind::Install };
    let choices = Choices { folder, desktop_shortcut: true, forget: false };
    let work = move |c: &Choices| put(&source, c, kind);
    if silent {
        let was_open = !running().is_empty();
        let ok = work(&choices).is_ok();
        if was_open {
            open(&choices.folder);
        }
        return ok;
    }
    let plan = Plan { kind, version: APP_VERSION, choices, tweaks_left: false };
    let pick = |_: &Path| maint::pick_folder(t!("Choose where to install Kyse")).map(|f| own_subfolder(&f));
    match setup::run(plan, Jobs { pick_folder: pick, work: Arc::new(work) }) {
        Ok(Some((choices, true))) => {
            open(&choices.folder);
            true
        }
        Ok(done) => done.is_some(),
        Err(_) => false,
    }
}

fn uninstall(args: &[String], silent: bool) -> bool {
    // An open program can't be deleted: a copy in Temp carries on.
    let Some(folder) = args.iter().skip(1).find(|a| !a.eq_ignore_ascii_case(SILENT)).map(PathBuf::from) else {
        return continue_from_temp(silent);
    };
    let tweaks_left = maint::tweaks::Store::load(&paths::data_dir().join("originales.txt")).pending();
    let choices = Choices { folder, desktop_shortcut: false, forget: false };
    if silent {
        return take_away(&choices).is_ok();
    }
    let plan = Plan { kind: Kind::Uninstall, version: APP_VERSION, choices, tweaks_left };
    matches!(setup::run(plan, Jobs { pick_folder: |_| None, work: Arc::new(take_away) }), Ok(Some(_)))
}

fn continue_from_temp(silent: bool) -> bool {
    let (Some(folder), Ok(exe)) = (own_folder(), std::env::current_exe()) else { return false };
    let temp = std::env::temp_dir().join("Kyse-remove");
    let copy = temp.join(format!("kyse-{}.exe", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp); // whatever was left from another time
    if std::fs::create_dir_all(&temp).is_err() || std::fs::copy(&exe, &copy).is_err() {
        return false;
    }
    let mut next = std::process::Command::new(&copy);
    next.arg(UNINSTALL).arg(&folder).current_dir(&temp);
    if silent {
        next.arg(SILENT);
    }
    // Without waiting for it: while this program is open, it can't delete it.
    next.spawn().is_ok()
}

/// Copies the files, creates the shortcuts and adds itself to Installed apps.
fn put(source: &Path, choices: &Choices, kind: Kind) -> Result<(), String> {
    let folder = &choices.folder;
    if !folder.is_absolute() {
        return Err(t!("That folder won't work. Choose another one.").into());
    }
    close_running()?;
    if source != folder {
        std::fs::create_dir_all(folder)
            .map_err(anyhow::Error::from)
            .and_then(|()| self_update::swap(source, folder))
            .map_err(|_| t!("Couldn't write to the folder. Check that the disk has free space or choose another one.").to_string())?;
        for name in PROGRAM {
            let _ = std::fs::remove_file(self_update::aside(&folder.join(name)));
        }
    }
    let exe = folder.join(EXE);
    // When updating, shortcuts that were deleted on purpose don't come back.
    if kind == Kind::Install {
        let shortcut = |place: &GUID| known(place).is_some_and(|p| link(&p.join("Kyse.lnk"), &exe).is_ok());
        let start = shortcut(&FOLDERID_Programs);
        let desktop = !choices.desktop_shortcut || shortcut(&FOLDERID_Desktop);
        if !start || !desktop {
            tracing::warn!("install: couldn't create some shortcut");
        }
    }
    register(folder)
}

fn register(folder: &Path) -> Result<(), String> {
    let exe = folder.join(EXE).display().to_string();
    let size: u64 = PROGRAM.iter().chain(&EXTRAS).filter_map(|n| folder.join(n).metadata().ok()).map(|m| m.len()).sum();
    let values = [
        ("DisplayName", Value::Sz(APP_NAME.into())),
        ("DisplayVersion", Value::Sz(APP_VERSION.into())),
        ("DisplayIcon", Value::Sz(exe.clone())),
        ("Publisher", Value::Sz("Kia".into())),
        ("InstallLocation", Value::Sz(folder.display().to_string())),
        ("UninstallString", Value::Sz(format!("\"{exe}\" {UNINSTALL}"))),
        ("QuietUninstallString", Value::Sz(format!("\"{exe}\" {UNINSTALL} {SILENT}"))),
        ("EstimatedSize", Value::Dword((size / 1024) as u32)),
        ("NoModify", Value::Dword(1)),
        ("NoRepair", Value::Dword(1)),
    ];
    if values.iter().all(|(name, value)| reg::set(Root::User, ENTRY, name, value)) {
        Ok(())
    } else {
        Err(t!("Windows didn't allow adding Kyse to Installed apps.").into())
    }
}

/// Kyse also updates itself: Windows should show the version that is there.
pub fn refresh_entry() {
    let Some(folder) = installed_folder().filter(|f| Some(f) == own_folder().as_ref()) else { return };
    if reg::get(Root::User, ENTRY, "DisplayVersion") != Some(Value::Sz(APP_VERSION.into())) {
        let _ = register(&folder);
    }
}

/// Removes what [`put`] placed, and nothing else: if there is something in the
/// folder that isn't Kyse's, it stays.
fn take_away(choices: &Choices) -> Result<(), String> {
    let folder = &choices.folder;
    let exe = folder.join(EXE);
    close_running()?;
    let locked = || t!("Another program is using Kyse's files. Close it and try again.").to_string();
    // The programs first: if they can't be deleted, the rest is still in place.
    for name in PROGRAM.iter().rev() {
        let file = folder.join(name);
        let _ = std::fs::remove_file(self_update::aside(&file));
        if file.exists() && !patiently(|| std::fs::remove_file(&file).is_ok()) {
            return Err(locked());
        }
    }
    for name in EXTRAS {
        let _ = std::fs::remove_file(folder.join(name));
    }
    let _ = std::fs::remove_dir(folder); // only if it ended up empty

    if claude_limits::connected_to(&exe) {
        let _ = claude_limits::set_connected(false);
    }
    if matches!(reg::get(Root::User, RUN, APP_NAME), Some(Value::Sz(cmd)) if same_path(cmd.trim_matches('"'), &exe)) {
        let _ = autostart::apply(false);
    }
    if empty_folder::opens(&exe) {
        empty_folder::apply(false);
    }
    for place in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        if let Some(file) = known(place).map(|p| p.join("Kyse.lnk")) {
            if target(&file).is_some_and(|t| same_path(&t, &exe)) {
                let _ = std::fs::remove_file(file);
            }
        }
    }
    if matches!(reg::get(Root::User, ENTRY, "InstallLocation"), Some(Value::Sz(f)) if same_path(&f, folder)) {
        reg::delete_key(Root::User, ENTRY);
    }
    if choices.forget {
        forget(&paths::config_dir());
        forget(&paths::data_dir());
    }
    Ok(())
}

/// Deletes one of Kyse's data folders. The taskbar DLL may still be loaded in
/// Explorer: it can't be deleted, but it can be moved to Temp.
fn forget(folder: &Path) {
    // Just in case: only folders with the app's name.
    if folder.file_name().is_none_or(|n| n != APP_NAME) || !folder.is_dir() {
        return;
    }
    if std::fs::remove_dir_all(folder).is_ok() {
        return;
    }
    let bar = folder.join("barra");
    for (i, file) in std::fs::read_dir(&bar).into_iter().flatten().flatten().enumerate() {
        if std::fs::remove_file(file.path()).is_err() {
            let _ = std::fs::rename(file.path(), std::env::temp_dir().join(format!("kyse-bar-{}-{i}.dll", std::process::id())));
        }
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// The open Kyses: their window and their process.
fn running() -> Vec<(HWND, u32)> {
    if cfg!(test) {
        return Vec::new(); // the tests don't close anyone's Kyse
    }
    let mut out: Vec<(HWND, u32)> = Vec::new();
    let mut last = HWND::default();
    unsafe {
        while let Ok(hwnd) = FindWindowExW(None, last, w!("Kyse.LayeredWindow"), None) {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != std::process::id() && !out.iter().any(|(_, p)| *p == pid) {
                out.push((hwnd, pid));
            }
            last = hwnd;
        }
    }
    out
}

/// Asks Kyse to close, as with "Quit", and waits for it: that way it leaves
/// Windows as it was.
fn close_running() -> Result<(), String> {
    for (hwnd, pid) in running() {
        let closed = unsafe {
            match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                Ok(process) => {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    let ended = WaitForSingleObject(process, 15_000) == WAIT_OBJECT_0;
                    let _ = CloseHandle(process);
                    ended
                }
                Err(_) => false,
            }
        };
        if !closed {
            return Err(t!("Kyse is still open. Close it from its icon next to the clock and try again.").into());
        }
    }
    Ok(())
}

/// Just after closing, an antivirus may hold the file for a moment.
fn patiently(mut attempt: impl FnMut() -> bool) -> bool {
    (0..20).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(150));
        }
        attempt()
    })
}

fn open(folder: &Path) {
    let _ = std::process::Command::new(folder.join(EXE)).current_dir(folder).spawn();
}

fn own_folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// Where it is installed, if it is.
fn installed_folder() -> Option<PathBuf> {
    match reg::get(Root::User, ENTRY, "InstallLocation")? {
        Value::Sz(folder) => Some(PathBuf::from(folder)).filter(|f| f.join(EXE).is_file()),
        _ => None,
    }
}

/// Inside the chosen folder, one just for Kyse.
fn own_subfolder(chosen: &Path) -> PathBuf {
    match chosen.file_name() {
        Some(name) if name.eq_ignore_ascii_case(APP_NAME) => chosen.to_path_buf(),
        _ => chosen.join(APP_NAME),
    }
}

fn same_path(a: &str, b: &Path) -> bool {
    let plain = |p: &Path| long_path(p).display().to_string().to_lowercase();
    plain(Path::new(a)) == plain(b)
}

/// Without short names (`RUNNER~1`). What no longer exists stays as is.
fn long_path(path: &Path) -> PathBuf {
    for known in path.ancestors() {
        let mut buf = [0u16; 1024];
        let n = unsafe { GetLongPathNameW(&HSTRING::from(known.as_os_str()), Some(&mut buf)) } as usize;
        if n > 0 && n < buf.len() {
            let long = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
            return match path.strip_prefix(known) {
                Ok(rest) if !rest.as_os_str().is_empty() => long.join(rest),
                _ => long,
            };
        }
    }
    path.to_path_buf()
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

/// Creates a shortcut.
fn link(file: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        // It is called from the installing thread, which has no COM.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        if let Some(folder) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_os_str()), true)
    }
}

/// Where a shortcut leads.
fn target(file: &Path) -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(file.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        let end = buf.iter().position(|c| *c == 0)?;
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kyse-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn kyse_gets_a_folder_of_its_own() {
        assert_eq!(own_subfolder(Path::new(r"D:\Apps")), Path::new(r"D:\Apps\Kyse"));
        assert_eq!(own_subfolder(Path::new(r"D:\Apps\kyse")), Path::new(r"D:\Apps\kyse"));
        assert_eq!(own_subfolder(Path::new(r"D:\")), Path::new(r"D:\Kyse"));
    }

    #[test]
    fn shortcuts_lead_to_the_program() {
        let root = scratch("shortcut");
        let exe = root.join("ñandú").join(EXE);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "x").unwrap();
        let file = root.join("Kyse.lnk");
        link(&file, &exe).unwrap();
        // The shortcut stores the long path even if it is given the short one
        // (RUNNER~1).
        assert!(same_path(&target(&file).unwrap(), &exe));
        assert!(!same_path(&target(&file).unwrap(), &root.join(EXE)));
        // When removing Kyse, the program is already gone when they are compared.
        std::fs::remove_file(&exe).unwrap();
        assert!(same_path(&target(&file).unwrap(), &exe));
        assert_eq!(target(&root.join("missing.lnk")), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Really installs and removes, with this account's Start menu, desktop and
    /// registry. It isn't done if Kyse is already installed: `cargo test -p kyse
    /// installs_and_leaves_no_trace -- --ignored`.
    #[test]
    #[ignore]
    fn installs_and_leaves_no_trace() {
        assert!(!reg::key_exists(Root::User, ENTRY), "Kyse is installed on this PC");
        let links = [&FOLDERID_Programs, &FOLDERID_Desktop].map(|id| known(id).unwrap().join("Kyse.lnk"));
        assert!(links.iter().all(|l| !l.exists()), "there is already a Kyse shortcut");
        let root = scratch("everything");
        let (source, folder) = (root.join("new"), root.join("installed").join("Kyse"));
        std::fs::create_dir_all(&source).unwrap();
        for name in PROGRAM.iter().chain(&EXTRAS) {
            std::fs::write(source.join(name), "one").unwrap();
        }
        let choices = Choices { folder: folder.clone(), desktop_shortcut: true, forget: false };
        put(&source, &choices, Kind::Install).unwrap();
        assert_eq!(installed_folder().as_deref(), Some(folder.as_path()));
        assert!(links.iter().all(|l| same_path(&target(l).unwrap(), &folder.join(EXE))));

        // Updating doesn't bring back a shortcut that was deleted, or leave anything
        // behind.
        std::fs::remove_file(&links[1]).unwrap();
        std::fs::write(source.join(EXE), "two").unwrap();
        put(&source, &choices, Kind::Update).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(EXE)).unwrap(), "two");
        assert!(!links[1].exists());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), PROGRAM.len() + EXTRAS.len());

        // On removing it, what isn't its own stays.
        std::fs::write(folder.join("mine.txt"), "mine").unwrap();
        take_away(&choices).unwrap();
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        assert!(!reg::key_exists(Root::User, ENTRY));
        assert!(links.iter().all(|l| !l.exists()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_folder_called_kyse_is_forgotten() {
        let root = scratch("forget");
        for name in ["Kyse", "Other"] {
            std::fs::create_dir_all(root.join(name).join("barra")).unwrap();
            std::fs::write(root.join(name).join("barra").join("a.dll"), "x").unwrap();
            forget(&root.join(name));
        }
        assert!(!root.join("Kyse").exists());
        assert!(root.join("Other").join("barra").join("a.dll").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
}
