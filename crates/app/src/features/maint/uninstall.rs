//! Uninstall apps and what they leave behind.
//!
//! The list comes from the "Uninstall" keys of the registry (the machine's 64
//! and 32-bit ones and the user's). To remove an app, its own uninstaller is
//! opened; when its key disappears, folders with its name are looked for in
//! AppData, ProgramData and Program Files, and its keys in HKCU\Software.
//! Nothing is deleted unless the person asks: folders go to the Recycle Bin and
//! keys are saved in a .reg first.

use std::path::{Path, PathBuf};

use kyse_ui::{AppIcon, IconSource};

use super::reg::{self, Root, Value};

const KEYS: [(Root, &str); 3] = [
    (Root::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::Machine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Root::User, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

/// Names that are never taken for leftovers of an app.
const NEVER: [&str; 22] = [
    "microsoft", "windows", "google", "common files", "intel", "amd", "nvidia", "nvidia corporation", "packages", "programs", "temp", "microsoft shared",
    "windowsapps", "system32", "kyse", "app", "apps", "data", "cache", "software", "classes", "policies",
];

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    root: Root,
    key: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// Bytes (what the installer says; 0 if it doesn't say).
    pub size: u64,
    command: String,
    location: Option<PathBuf>,
    pub icon: AppIcon,
    /// When the list was read it was no longer on the disk (see `gone`).
    pub lost: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Leftover {
    Folder(PathBuf, u64),
    /// Path inside HKCU.
    Key(String),
}

impl Leftover {
    pub fn label(&self) -> String {
        match self {
            Leftover::Folder(p, _) => p.display().to_string(),
            Leftover::Key(k) => format!(r"HKEY_CURRENT_USER\{k}"),
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Leftover::Folder(_, s) => *s,
            Leftover::Key(_) => 0,
        }
    }
}

/// The installed apps, by name.
pub fn list() -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for (root, base) in KEYS {
        for sub in reg::subkeys(root, base) {
            let key = format!(r"{base}\{sub}");
            if let Some(app) = read_app(root, key, &sub) {
                if !apps.iter().any(|a| a.name.eq_ignore_ascii_case(&app.name)) {
                    apps.push(app);
                }
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn read_app(root: Root, key: String, sub: &str) -> Option<App> {
    let text = |name: &str| match reg::get(root, &key, name) {
        Some(Value::Sz(s)) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Some(Value::ExpandSz(s)) => Some(crate::features::text_actions::expand_env(s.trim())).filter(|s| !s.is_empty()),
        _ => None,
    };
    let name = text("DisplayName")?;
    if reg::get_dword(root, &key, "SystemComponent") == Some(1) || text("ParentKeyName").is_some() {
        return None;
    }
    if text("ReleaseType").is_some_and(|t| t.to_lowercase().contains("update") || t.to_lowercase().contains("hotfix")) {
        return None;
    }
    let msi = reg::get_dword(root, &key, "WindowsInstaller") == Some(1) && sub.starts_with('{');
    let command = match text("UninstallString") {
        Some(c) => c,
        None if msi => format!("MsiExec.exe /X{sub}"),
        None => return None,
    };
    let location = text("InstallLocation").map(|l| PathBuf::from(l.trim_matches('"')));
    let icon = icon_sources(&name, text("DisplayIcon").as_deref(), msi.then_some(sub), location.as_deref(), &command);
    Some(App {
        root,
        lost: is_gone(&split_command(&command).0, location.as_deref()),
        icon,
        name,
        publisher: text("Publisher").unwrap_or_default(),
        version: text("DisplayVersion").unwrap_or_default(),
        size: reg::get_dword(root, &key, "EstimatedSize").map_or(0, |kb| kb as u64 * 1024),
        command,
        location,
        key,
    })
}

impl App {
    /// The uninstall key is still there.
    pub fn installed(&self) -> bool {
        reg::key_exists(self.root, &self.key)
    }

    /// Neither its uninstaller nor its folder are on the disk any more: only the
    /// entry in the Windows list is left.
    pub fn gone(&self) -> bool {
        is_gone(&split_command(&self.command).0, self.location.as_deref())
    }

    /// Removes the entry of an app that is gone, after saving it in `backup_dir`.
    /// The ones for the whole PC ask for administrator permission.
    pub fn forget(&self, backup_dir: &Path) -> Result<(), String> {
        let failed = || tf!("Couldn't remove {} from the list.", self.name);
        // It may have come back since the list was read (an external drive).
        if !self.gone() {
            return Err(failed());
        }
        let _ = std::fs::create_dir_all(backup_dir);
        let file = backup_dir.join(format!("{}.reg", self.key.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")));
        let full = format!(r"{}\{}", self.root.key(), self.key);
        if !super::clean::run_hidden("reg.exe", &["export", &full, &file.to_string_lossy(), "/y"]) {
            return Err(failed());
        }
        match self.root {
            Root::User => {
                super::clean::run_hidden("reg.exe", &["delete", &full, "/f"]);
            }
            Root::Machine => match super::admin::run(&[format!("forget\t{}", self.key)]) {
                Ok(_) => {}
                Err(super::admin::Error::Cancelled) => return Err(tf!("{} is still on the list: permission is needed.", self.name)),
                Err(super::admin::Error::Failed(e)) => tracing::warn!("couldn't remove the entry: {e}"),
            },
        }
        if self.installed() { Err(failed()) } else { Ok(()) }
    }

    /// Opens the app's uninstaller and waits for it to close. It blocks.
    pub fn run_uninstaller(&self) -> Result<(), String> {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
        use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let (file, params) = split_command(&self.command);
        let (file, params) = (HSTRING::from(file), HSTRING::from(params));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(err) = unsafe { ShellExecuteExW(&mut info) } {
            return Err(if err.code() == ERROR_CANCELLED.to_hresult() { t!("Not uninstalled: permission is needed.").into() } else { tf!("Couldn't open the uninstaller: {}", err.message()) });
        }
        if !info.hProcess.is_invalid() {
            unsafe {
                WaitForSingleObject(info.hProcess, INFINITE);
                let _ = CloseHandle(info.hProcess);
            }
        }
        Ok(())
    }

    /// What was left of the app: folders with its name and its keys. `others` are
    /// the apps still installed: anything that is also theirs (the "Python" folder
    /// with other versions inside) isn't suggested.
    pub fn leftovers(&self, others: &[App]) -> Vec<Leftover> {
        let others: Vec<&App> = others.iter().filter(|o| o.key != self.key).collect();
        let taken: Vec<String> = others.iter().flat_map(|o| candidates(&o.name)).map(|n| n.to_lowercase()).collect();
        let theirs: Vec<&PathBuf> = others.iter().filter_map(|o| o.location.as_ref()).filter(|l| l.components().count() >= 3).collect();
        let mut names = candidates(&self.name);
        names.retain(|n| !taken.contains(&n.to_lowercase()));
        let publishers = publisher_names(&self.publisher);
        let env = |v: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_dir());
        let local = env("LOCALAPPDATA");
        let mut roots: Vec<PathBuf> =
            ["APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|v| env(v)).collect();
        if let Some(l) = &local {
            roots.push(l.join("Programs"));
        }
        let mut folders: Vec<PathBuf> = Vec::new();
        let push = |p: PathBuf, folders: &mut Vec<PathBuf>| {
            let shared = theirs.iter().any(|l| same_or_inside(l, &p) || same_or_inside(&p, l));
            if p.is_dir() && !shared && safe_folder(&p, &roots) && !folders.iter().any(|f| same_or_inside(&p, f)) {
                folders.retain(|f| !same_or_inside(f, &p));
                folders.push(p);
            }
        };
        if let Some(loc) = self.location.as_ref().filter(|l| own_folder(l, &self.name)) {
            push(loc.clone(), &mut folders);
        }
        for root in &roots {
            for name in &names {
                push(root.join(name), &mut folders);
                for publisher in &publishers {
                    push(root.join(publisher).join(name), &mut folders);
                }
            }
        }
        let mut out: Vec<Leftover> = folders.into_iter().map(|f| {
            let size = folder_size(&f);
            Leftover::Folder(f, size)
        }).collect();
        let mut keys: Vec<String> = Vec::new();
        for name in &names {
            let mut paths = vec![format!(r"Software\{name}")];
            paths.extend(publishers.iter().map(|p| format!(r"Software\{p}\{name}")));
            for k in paths {
                if reg::key_exists(Root::User, &k) && !keys.iter().any(|o| o.eq_ignore_ascii_case(&k)) {
                    keys.push(k);
                }
            }
        }
        out.extend(keys.into_iter().map(Leftover::Key));
        out
    }
}

/// In the administrator copy: deletes the entry of an app installed for the
/// whole PC, only if it is in the list of apps and the app is really gone.
pub fn forget_machine(key: &str) -> bool {
    let Some(sub) = entry_of_list(key) else { return false };
    let Some(app) = read_app(Root::Machine, key.to_string(), sub) else { return false };
    app.gone() && super::clean::run_hidden("reg.exe", &["delete", &format!(r"HKLM\{key}"), "/f"])
}

/// The name of the entry, if `key` hangs right from the list of apps.
fn entry_of_list(key: &str) -> Option<&str> {
    let (base, sub) = key.rsplit_once('\\')?;
    (!sub.trim().is_empty() && KEYS.iter().any(|(root, k)| *root == Root::Machine && k.eq_ignore_ascii_case(base))).then_some(sub)
}

/// When in doubt (Windows Installer, an odd command, a drive that isn't
/// connected, a folder that can't be looked into) the app is still there.
fn is_gone(uninstaller: &str, location: Option<&Path>) -> bool {
    let missing = |p: &Path| p.is_absolute() && p.ancestors().last().is_some_and(Path::is_dir) && matches!(p.try_exists(), Ok(false));
    let file = Path::new(uninstaller);
    let program = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    // Without its folder on record, the uninstaller's decides: only the uninstaller
    // may be missing.
    program && missing(file) && location.map_or_else(|| file.parent().is_some_and(missing), missing)
}

/// Sends the folders to the Recycle Bin (a single question from Windows) and
/// deletes the keys after saving them in `backup_dir`. Returns (removed,
/// failed).
pub fn remove(items: &[Leftover], backup_dir: &Path) -> (usize, usize) {
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    let folders: Vec<&PathBuf> = items.iter().filter_map(|i| if let Leftover::Folder(p, _) = i { Some(p) } else { None }).collect();
    if !folders.is_empty() {
        use std::os::windows::ffi::OsStrExt;
        let mut from: Vec<u16> = Vec::new();
        for f in &folders {
            from.extend(f.as_os_str().encode_wide());
            from.push(0);
        }
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: windows::core::PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO.0 | FOF_WANTNUKEWARNING.0) as u16,
            ..Default::default()
        };
        unsafe {
            let _ = SHFileOperationW(&mut op);
        }
    }
    let mut removed = folders.iter().filter(|f| !f.exists()).count();
    let mut failed = folders.len() - removed;
    let _ = std::fs::create_dir_all(backup_dir);
    for item in items {
        if let Leftover::Key(k) = item {
            let full = format!(r"HKCU\{k}");
            let file = backup_dir.join(format!("{}.reg", k.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")));
            let file = file.to_string_lossy().to_string();
            let saved = super::clean::run_hidden("reg.exe", &["export", &full, &file, "/y"]);
            if saved && super::clean::run_hidden("reg.exe", &["delete", &full, "/f"]) && !reg::key_exists(Root::User, k) {
                removed += 1;
            } else {
                failed += 1;
            }
        }
    }
    (removed, failed)
}

/// Where an app's icon can be: the one its installer wrote down, the one of its
/// Start menu entry, its program's and, if nothing else is left, its
/// uninstaller's.
fn icon_sources(name: &str, display: Option<&str>, product: Option<&str>, location: Option<&Path>, command: &str) -> AppIcon {
    let mut good = Vec::new();
    let mut last = Vec::new();
    if let Some((file, index)) = display.and_then(icon_place) {
        // Many point to the uninstaller, which carries any old picture.
        let own = !Path::new(&file).file_stem().is_some_and(|s| ["unins", "setup", "install"].iter().any(|w| s.to_string_lossy().to_lowercase().contains(w)));
        if own { &mut good } else { &mut last }.push(IconSource::Inside(file, index));
    }
    good.extend(product.map(|code| IconSource::Msi(code.to_string())));
    good.push(IconSource::Named(name.to_string()));
    if let Some(folder) = location.filter(|l| l.components().count() > 1) {
        good.push(IconSource::Folder(folder.display().to_string(), name.to_string()));
    }
    let (file, _) = split_command(command);
    if !file.to_lowercase().ends_with("msiexec.exe") {
        last.push(IconSource::File(file));
    }
    good.extend(last);
    good.into()
}

/// `"C:\App\app.exe",0` → the path and the icon number.
fn icon_place(text: &str) -> Option<(String, i32)> {
    let text = text.trim();
    let (path, index) = match text.rsplit_once(',') {
        Some((path, n)) if n.trim().parse::<i32>().is_ok() => (path, n.trim().parse().unwrap_or(0)),
        _ => (text, 0),
    };
    let path = path.trim().trim_matches('"').trim();
    (!path.is_empty()).then(|| (path.to_string(), index))
}

/// The icon of an installed app, by its name (winget cuts long ones).
pub fn icon_of(apps: &[App], name: &str) -> AppIcon {
    let start = name.trim_end_matches('…').trim().to_lowercase();
    let cut = name.ends_with('…');
    let found = apps.iter().find(|a| {
        let own = a.name.to_lowercase();
        own == start || (cut && own.starts_with(&start))
    });
    found.map_or_else(|| [IconSource::Named(name.to_string())].into(), |a| a.icon.clone())
}

/// Program and arguments of an uninstall command.
pub fn split_command(cmd: &str) -> (String, String) {
    let cmd = cmd.trim();
    // ASCII only: that way positions are also valid for `cmd`.
    let lower = cmd.to_ascii_lowercase();
    if lower.starts_with("msiexec") {
        let rest = cmd.split_once(char::is_whitespace).map_or("", |(_, r)| r).trim();
        // "/I{…}" opens the installer in change mode; "/X{…}" uninstalls.
        let rest = if rest.len() > 2 && rest.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("/i")) { format!("/X{}", &rest[2..]) } else { rest.to_string() };
        return ("msiexec.exe".into(), rest);
    }
    if let Some(stripped) = cmd.strip_prefix('"') {
        if let Some((file, rest)) = stripped.split_once('"') {
            return (file.to_string(), rest.trim().to_string());
        }
    }
    if let Some(end) = lower.find(".exe") {
        let (file, rest) = cmd.split_at(end + 4);
        return (file.to_string(), rest.trim().to_string());
    }
    (cmd.to_string(), String::new())
}

/// The name as is, and without the version or what is in brackets ("Mozilla
/// Firefox (x64 es-ES)" also looks for "Mozilla Firefox").
fn candidates(name: &str) -> Vec<String> {
    let mut out = vec![name.trim().to_string()];
    let mut base = name.split(" (").next().unwrap_or(name).trim().to_string();
    loop {
        let last = base.rsplit(' ').next().unwrap_or("");
        let version = last.chars().any(|c| c.is_ascii_digit()) && last.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
        let arch = matches!(last.to_lowercase().as_str(), "x64" | "x86" | "64-bit" | "32-bit" | "-");
        if base.contains(' ') && (version || arch) {
            base.truncate(base.len() - last.len());
            base = base.trim_end().to_string();
        } else {
            break;
        }
    }
    if !out.iter().any(|o| o.eq_ignore_ascii_case(&base)) {
        out.push(base);
    }
    out.retain(|n| n.chars().count() >= 3 && !NEVER.contains(&n.to_lowercase().as_str()) && !n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']));
    out
}

/// The publisher as is, and without "Inc.", "Ltd", "Corporation"…
fn publisher_names(publisher: &str) -> Vec<String> {
    let mut out = Vec::new();
    let p = publisher.trim();
    if p.is_empty() {
        return out;
    }
    out.push(p.to_string());
    let mut short = p.to_string();
    for suffix in [", Inc.", " Inc.", " Inc", " LLC", " Ltd.", " Ltd", " GmbH", " Corporation", " Corp.", " S.A.", " s.r.o.", " Co.", ","] {
        if short.to_lowercase().ends_with(&suffix.to_lowercase()) {
            short.truncate(short.len() - suffix.len());
            short = short.trim().to_string();
        }
    }
    if !short.is_empty() && !short.eq_ignore_ascii_case(p) {
        out.push(short);
    }
    out.retain(|n| !n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']));
    out
}

/// A folder that can be suggested for removal: inside something, never one of
/// the roots that are searched, or Windows, or the user's folder.
fn safe_folder(path: &Path, roots: &[PathBuf]) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if path.components().count() < 3 || NEVER.contains(&name.as_str()) {
        return false;
    }
    let guarded: Vec<PathBuf> = ["WINDIR", "USERPROFILE", "SystemDrive"].iter().filter_map(|v| std::env::var_os(v).map(PathBuf::from)).collect();
    let windows = std::env::var_os("WINDIR").map(PathBuf::from);
    !roots.iter().chain(&guarded).any(|r| same_or_inside(r, path)) && !windows.is_some_and(|w| same_or_inside(path, &w))
}

/// The folder the installer gives belongs to the app. Hanging right from the
/// drive (`D:\\Juegos`) it may be one somebody chose for several: it only
/// counts if it has the app's name.
fn own_folder(path: &Path, app: &str) -> bool {
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let folder = plain(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let first = plain(app.split_whitespace().next().unwrap_or(app));
    path.components().count() > 3 || (!first.is_empty() && folder.contains(&first)) || (folder.len() >= 3 && plain(app).contains(&folder))
}

/// `a` is `b` or is inside it (ignoring case).
fn same_or_inside(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.to_string_lossy().to_lowercase(), b.to_string_lossy().to_lowercase());
    let (a, b) = (a.trim_end_matches('\\'), b.trim_end_matches('\\'));
    a == b || a.starts_with(&format!("{b}\\"))
}

fn folder_size(root: &Path) -> u64 {
    use std::os::windows::fs::MetadataExt;
    let mut total = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                stack.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_come_from_the_best_place() {
        assert_eq!(icon_place(r#""C:\Apps\a, b.exe",-3"#), Some((r"C:\Apps\a, b.exe".into(), -3)));
        assert_eq!(icon_place(r"C:\Apps\a.ico"), Some((r"C:\Apps\a.ico".into(), 0)));
        assert_eq!(icon_place(" "), None);
        let named = IconSource::Named("Thing".into());
        // The installer's goes first; the uninstaller's, last.
        let own = icon_sources("Thing", Some(r"C:\Thing\thing.exe,1"), None, None, r"C:\Thing\unins000.exe /S");
        assert_eq!(*own, [IconSource::Inside(r"C:\Thing\thing.exe".into(), 1), named.clone(), IconSource::File(r"C:\Thing\unins000.exe".into())]);
        let generic = icon_sources("Thing", Some(r"C:\Thing\unins000.exe"), None, Some(Path::new(r"C:\Thing")), "MsiExec.exe /X{1}");
        assert_eq!(*generic, [named, IconSource::Folder(r"C:\Thing".into(), "Thing".into()), IconSource::Inside(r"C:\Thing\unins000.exe".into(), 0)]);
    }

    #[test]
    fn commands_split() {
        assert_eq!(split_command(r#""C:\Program Files\App\unins000.exe" /SILENT"#), (r"C:\Program Files\App\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(split_command("MsiExec.exe /I{1234-AB}"), ("msiexec.exe".into(), "/X{1234-AB}".into()));
        assert_eq!(split_command(r"C:\Apps\x\uninstall.exe --remove"), (r"C:\Apps\x\uninstall.exe".into(), "--remove".into()));
    }

    #[test]
    fn only_apps_that_left_the_disk_are_gone() {
        let here = std::env::current_exe().unwrap();
        let folder = here.parent().unwrap();
        let lost = folder.join("does-not-exist").join("unins000.exe");
        assert!(is_gone(&lost.to_string_lossy(), None));
        assert!(is_gone(&lost.to_string_lossy(), lost.parent()));
        assert!(!is_gone(&here.to_string_lossy(), None));
        // The uninstaller is missing, but the app isn't.
        assert!(!is_gone(&lost.to_string_lossy(), Some(folder)));
        assert!(!is_gone(&folder.join("does-not-exist.exe").to_string_lossy(), None));
        // When in doubt, it is still there.
        for odd in ["msiexec.exe", "", r"C:\does-not-exist\remove.bat /x", "%ProgramFiles%\\a.exe", r"\\no-such-pc\x\a.exe"] {
            assert!(!is_gone(odd, None), "{odd}");
        }
        if let Some(free) = ('D'..='Z').rev().find(|d| !Path::new(&format!(r"{d}:\")).exists()) {
            assert!(!is_gone(&format!(r"{free}:\App\unins000.exe"), None), "drive not connected");
        }
    }

    /// It touches the real registry, with an entry of its own: by hand.
    #[test]
    #[ignore]
    fn a_lost_entry_is_saved_and_removed() {
        let sub = format!("KyseTest{}", std::process::id());
        let key = format!(r"{}\{sub}", KEYS[2].1);
        for (name, value) in [("DisplayName", sub.as_str()), ("UninstallString", r"C:\does-not-exist-kyse\unins000.exe")] {
            assert!(super::super::clean::run_hidden("reg.exe", &["add", &format!(r"HKCU\{key}"), "/v", name, "/d", value, "/f"]));
        }
        let apps = list();
        for app in apps.iter().filter(|a| a.lost) {
            println!("missing: {} | {} | {:?}", app.name, app.command, app.location);
        }
        let app = apps.into_iter().find(|a| a.name == sub).unwrap();
        assert!(app.lost);
        let backup = std::env::temp_dir().join(&sub);
        app.forget(&backup).unwrap();
        assert!(!app.installed());
        assert_eq!(std::fs::read_dir(&backup).unwrap().count(), 1);
        std::fs::remove_dir_all(&backup).unwrap();
    }

    #[test]
    fn only_entries_of_the_list_can_be_forgotten() {
        assert_eq!(entry_of_list(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Thing"), Some("Thing"));
        assert_eq!(entry_of_list(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{1}"), Some("{1}"));
        for other in [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\a\b", r"SOFTWARE\Thing", ""] {
            assert_eq!(entry_of_list(other), None, "{other}");
        }
    }

    #[test]
    fn names_without_versions() {
        assert_eq!(candidates("Mozilla Firefox (x64 es-ES)"), vec!["Mozilla Firefox (x64 es-ES)".to_string(), "Mozilla Firefox".into()]);
        assert_eq!(candidates("7-Zip 23.01 (x64)"), vec!["7-Zip 23.01 (x64)".to_string(), "7-Zip".into()]);
        assert_eq!(candidates("Notepad++ (64-bit x64)"), vec!["Notepad++ (64-bit x64)".to_string(), "Notepad++".into()]);
        assert!(candidates("Microsoft").is_empty());
        assert_eq!(publisher_names("Mozilla Corporation"), vec!["Mozilla Corporation".to_string(), "Mozilla".into()]);
    }

    #[test]
    fn a_folder_for_many_apps_is_not_a_leftover() {
        assert!(own_folder(Path::new(r"C:\Python311"), "Python 3.11.0 (64-bit)"));
        assert!(own_folder(Path::new(r"D:\Riot Games\VALORANT"), "VALORANT"));
        assert!(own_folder(Path::new(r"C:\VSCode"), "VSCode (User)"));
        assert!(!own_folder(Path::new(r"D:\Juegos"), "Hades II"));
        assert!(!own_folder(Path::new(r"D:\Apps"), "OBS Studio"));
    }

    #[test]
    fn never_proposes_roots() {
        let roots = vec![PathBuf::from(r"C:\Users\x\AppData\Roaming"), PathBuf::from(r"C:\Program Files")];
        assert!(!safe_folder(Path::new(r"C:\Program Files"), &roots));
        assert!(!safe_folder(Path::new(r"C:\Users\x\AppData"), &roots));
        assert!(!safe_folder(Path::new(r"D:\"), &roots));
        assert!(!safe_folder(Path::new(r"C:\Program Files\Common Files"), &roots));
        assert!(safe_folder(Path::new(r"C:\Program Files\Mozilla Firefox"), &roots));
        assert!(same_or_inside(Path::new(r"C:\A\b"), Path::new(r"c:\a")));
        assert!(!same_or_inside(Path::new(r"C:\Ab"), Path::new(r"C:\A")));
    }
}
