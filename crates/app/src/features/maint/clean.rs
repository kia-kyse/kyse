//! Cleanup: what can be deleted, how much it takes up, and deleting it.
//!
//! The browser paths follow BleachBit's definitions (only caches: never
//! history, cookies or passwords). What is in use is skipped, and an open
//! browser isn't touched.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A cleanup category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanId {
    UserTemp,
    RecycleBin,
    Chrome,
    Edge,
    Brave,
    Firefox,
    Shaders,
    Thumbnails,
    CrashReports,
    WindowsTemp,
    UpdateCache,
    DeliveryOptimization,
    SystemDumps,
    Components,
}

impl CleanId {
    pub const ALL: [CleanId; 14] = [
        CleanId::UserTemp,
        CleanId::RecycleBin,
        CleanId::Chrome,
        CleanId::Edge,
        CleanId::Brave,
        CleanId::Firefox,
        CleanId::Shaders,
        CleanId::Thumbnails,
        CleanId::CrashReports,
        CleanId::WindowsTemp,
        CleanId::UpdateCache,
        CleanId::DeliveryOptimization,
        CleanId::SystemDumps,
        CleanId::Components,
    ];

    /// Short name for the administrator task.
    pub fn key(self) -> &'static str {
        match self {
            CleanId::UserTemp => "user_temp",
            CleanId::RecycleBin => "recycle_bin",
            CleanId::Chrome => "chrome",
            CleanId::Edge => "edge",
            CleanId::Brave => "brave",
            CleanId::Firefox => "firefox",
            CleanId::Shaders => "shaders",
            CleanId::Thumbnails => "thumbnails",
            CleanId::CrashReports => "crash_reports",
            CleanId::WindowsTemp => "windows_temp",
            CleanId::UpdateCache => "update_cache",
            CleanId::DeliveryOptimization => "delivery_optimization",
            CleanId::SystemDumps => "system_dumps",
            CleanId::Components => "components",
        }
    }

    pub fn from_key(key: &str) -> Option<CleanId> {
        CleanId::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            CleanId::UserTemp => t!("Temporary files"),
            CleanId::RecycleBin => t!("Recycle bin"),
            CleanId::Chrome => t!("Google Chrome cache"),
            CleanId::Edge => t!("Microsoft Edge cache"),
            CleanId::Brave => t!("Brave cache"),
            CleanId::Firefox => t!("Firefox cache"),
            CleanId::Shaders => t!("Shader cache"),
            CleanId::Thumbnails => t!("Thumbnail cache"),
            CleanId::CrashReports => t!("Error reports"),
            CleanId::WindowsTemp => t!("Windows temporary files"),
            CleanId::UpdateCache => t!("Windows Update downloads"),
            CleanId::DeliveryOptimization => t!("Delivery Optimization"),
            CleanId::SystemDumps => t!("System memory dumps"),
            CleanId::Components => t!("Old Windows components"),
        }
    }

    pub fn sub(self) -> &'static str {
        match self {
            CleanId::UserTemp => t!("Your user's, more than a day old"),
            CleanId::RecycleBin => t!("What you already deleted. It can't be recovered afterwards"),
            CleanId::Chrome | CleanId::Edge | CleanId::Brave => {
                t!("Saved website images and code. Doesn't touch history, cookies or passwords")
            }
            CleanId::Firefox => t!("Saved website images and code. Doesn't touch history or passwords"),
            CleanId::Shaders => t!("From DirectX and the graphics card; games rebuild them the first time"),
            CleanId::Thumbnails => t!("File Explorer previews; the ones in use are skipped"),
            CleanId::CrashReports => t!("Dumps and reports from apps that crashed"),
            CleanId::WindowsTemp => t!("Windows and installer temporary files, more than a day old"),
            CleanId::UpdateCache => t!("Updates already installed; Windows downloads again whatever it needs"),
            CleanId::DeliveryOptimization => t!("Pieces of updates to share with other PCs"),
            CleanId::SystemDumps => t!("Reports of blue screens and Windows errors"),
            CleanId::Components => t!("Old versions of updates (DISM). Takes a few minutes"),
        }
    }

    /// Needs administrator (done in the copy of Kyse with permission).
    pub fn admin(self) -> bool {
        matches!(
            self,
            CleanId::WindowsTemp | CleanId::UpdateCache | CleanId::DeliveryOptimization | CleanId::SystemDumps | CleanId::Components
        )
    }

    /// Checked from the start (the safe things that make the most difference).
    pub fn default_selected(self) -> bool {
        matches!(self, CleanId::UserTemp | CleanId::Chrome | CleanId::Edge | CleanId::Brave | CleanId::Firefox | CleanId::Shaders | CleanId::CrashReports)
    }

    /// The program that, while open, prevents cleaning it.
    pub fn blocking_process(self) -> Option<&'static str> {
        match self {
            CleanId::Chrome => Some("chrome.exe"),
            CleanId::Edge => Some("msedge.exe"),
            CleanId::Brave => Some("brave.exe"),
            CleanId::Firefox => Some("firefox.exe"),
            _ => None,
        }
    }

    /// It is shown: the browser is installed (the others, always).
    pub fn applies(self) -> bool {
        match self {
            CleanId::Chrome | CleanId::Edge | CleanId::Brave => chromium_base(self).is_some_and(|b| b.exists()),
            CleanId::Firefox => local().join(r"Mozilla\Firefox\Profiles").exists(),
            _ => true,
        }
    }
}

/// A folder to clean and what in it.
#[derive(Debug, Clone)]
struct Target {
    dir: PathBuf,
    /// Only the files in this folder whose name starts like this (without going
    /// down).
    prefix: Option<&'static str>,
    /// Only what wasn't touched in this time.
    min_age: Option<Duration>,
}

impl Target {
    fn all(dir: PathBuf) -> Self {
        Self { dir, prefix: None, min_age: None }
    }
}

fn env_dir(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(fallback))
}

fn local() -> PathBuf {
    env_dir("LOCALAPPDATA", r"C:\Users\Default\AppData\Local")
}

fn windir() -> PathBuf {
    env_dir("WINDIR", r"C:\Windows")
}

fn chromium_base(id: CleanId) -> Option<PathBuf> {
    let rel = match id {
        CleanId::Chrome => r"Google\Chrome\User Data",
        CleanId::Edge => r"Microsoft\Edge\User Data",
        CleanId::Brave => r"BraveSoftware\Brave-Browser\User Data",
        _ => return None,
    };
    Some(local().join(rel))
}

/// Profile folders of a Chromium browser: Default and Profile N.
fn chromium_profiles(base: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(base) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if (name == "Default" || name.starts_with("Profile ")) && e.path().is_dir() {
                out.push(e.path());
            }
        }
    }
    out
}

const DAY: Duration = Duration::from_secs(24 * 3600);

fn targets(id: CleanId) -> Vec<Target> {
    let mut t = Vec::new();
    match id {
        CleanId::UserTemp => {
            let dir = std::env::temp_dir();
            if is_temp(&dir) {
                t.push(Target { dir, prefix: None, min_age: Some(DAY) });
            }
        }
        CleanId::RecycleBin | CleanId::Components => {}
        CleanId::Chrome | CleanId::Edge | CleanId::Brave => {
            if let Some(base) = chromium_base(id) {
                for profile in chromium_profiles(&base) {
                    for sub in ["Cache", "Code Cache", "GPUCache", "DawnWebGPUCache", "DawnGraphiteCache", "Media Cache", "Application Cache"] {
                        t.push(Target::all(profile.join(sub)));
                    }
                }
                for sub in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache", r"Crashpad\reports", "Crash Reports"] {
                    t.push(Target::all(base.join(sub)));
                }
            }
        }
        CleanId::Firefox => {
            if let Ok(entries) = std::fs::read_dir(local().join(r"Mozilla\Firefox\Profiles")) {
                for e in entries.flatten() {
                    for sub in ["cache2", "startupCache", "jumpListCache", "OfflineCache"] {
                        t.push(Target::all(e.path().join(sub)));
                    }
                }
            }
        }
        CleanId::Shaders => {
            let l = local();
            for rel in [r"D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\GLCache", r"Intel\ShaderCache"] {
                t.push(Target::all(l.join(rel)));
            }
        }
        CleanId::Thumbnails => {
            t.push(Target { dir: local().join(r"Microsoft\Windows\Explorer"), prefix: Some("thumbcache_"), min_age: None });
        }
        CleanId::CrashReports => {
            let l = local();
            for rel in [r"CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"] {
                t.push(Target::all(l.join(rel)));
            }
        }
        CleanId::WindowsTemp => t.push(Target { dir: windir().join("Temp"), prefix: None, min_age: Some(DAY) }),
        CleanId::UpdateCache => t.push(Target::all(windir().join(r"SoftwareDistribution\Download"))),
        CleanId::DeliveryOptimization => {
            t.push(Target::all(windir().join(r"SoftwareDistribution\DeliveryOptimization")));
            t.push(Target::all(windir().join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache")));
        }
        CleanId::SystemDumps => {
            let program_data = env_dir("PROGRAMDATA", r"C:\ProgramData");
            t.push(Target::all(program_data.join(r"Microsoft\Windows\WER\ReportArchive")));
            t.push(Target::all(program_data.join(r"Microsoft\Windows\WER\ReportQueue")));
            t.push(Target::all(windir().join("Minidump")));
            t.push(Target::all(windir().join("LiveKernelReports")));
            t.push(Target { dir: windir(), prefix: Some("MEMORY.DMP"), min_age: None });
        }
    }
    t
}

/// It has to really be a temporary folder: without the TEMP variable, Windows
/// answers with the user's folder, and nothing gets deleted there.
fn is_temp(dir: &Path) -> bool {
    let name = dir.components().next_back().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    let holds = ["USERPROFILE", "WINDIR", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).any(|v| Path::new(&v).starts_with(dir));
    // `%TEMP%` can end in the session number (`Temp\\2`, over remote desktop).
    let parent = dir.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let temp = |n: &str| n.contains("temp") || n.contains("tmp");
    dir.parent().is_some() && !holds && (temp(&name) || temp(&parent) && name.chars().all(|c| c.is_ascii_digit()))
}

/// What a category takes up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measure {
    /// `None`: not known before cleaning (Windows components).
    pub bytes: Option<u64>,
    /// There was no permission to read something: it is "at least".
    pub partial: bool,
}

pub fn measure(id: CleanId) -> Measure {
    match id {
        CleanId::Components => return Measure { bytes: None, partial: false },
        CleanId::RecycleBin => return Measure { bytes: Some(recycle_bin_size()), partial: false },
        _ => {}
    }
    let now = SystemTime::now();
    let mut total = Walk::default();
    for target in targets(id) {
        walk(&target, now, false, &mut total);
    }
    Measure { bytes: Some(total.bytes), partial: total.denied }
}

/// What was deleted.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Freed {
    pub bytes: u64,
    pub files: u64,
    /// Files that couldn't be deleted (in use or without permission).
    pub skipped: u64,
}

impl std::ops::AddAssign for Freed {
    fn add_assign(&mut self, o: Freed) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.skipped += o.skipped;
    }
}

/// Deletes a category. The administrator ones only work fully from the copy of
/// Kyse with permission.
pub fn clean(id: CleanId) -> Freed {
    match id {
        CleanId::RecycleBin => {
            let bytes = recycle_bin_size();
            empty_recycle_bin();
            return Freed { bytes, files: 0, skipped: 0 };
        }
        CleanId::Components => {
            // Without /ResetBase: installed updates can still be removed.
            let ok = run_hidden("Dism.exe", &["/Online", "/Cleanup-Image", "/StartComponentCleanup", "/Quiet", "/NoRestart"]);
            return Freed { bytes: 0, files: 0, skipped: u64::from(!ok) };
        }
        CleanId::DeliveryOptimization => {
            // The official way; if it isn't there, its folders are deleted.
            let _ = run_hidden("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", "Delete-DeliveryOptimizationCache -Force"]);
        }
        _ => {}
    }
    let now = SystemTime::now();
    let mut total = Walk::default();
    for target in targets(id) {
        walk(&target, now, true, &mut total);
    }
    Freed { bytes: total.freed, files: total.files, skipped: total.skipped }
}

#[derive(Default)]
struct Walk {
    bytes: u64,
    freed: u64,
    files: u64,
    skipped: u64,
    denied: bool,
}

/// Goes through a folder measuring (and deleting if `delete`). It doesn't
/// follow links or junctions (they could lead out of the cache). When deleting,
/// subfolders left empty are removed; the top folder stays.
fn walk(target: &Target, now: SystemTime, delete: bool, out: &mut Walk) {
    let entries = match std::fs::read_dir(&target.dir) {
        Ok(e) => e,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                out.denied = true;
            }
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(prefix) = target.prefix {
            if !name.to_string_lossy().to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
                continue;
            }
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if target.prefix.is_some() {
                continue;
            }
            // Looked at before going in: deleting what is inside changes its date.
            let keep = target.min_age.is_some_and(|age| entry.metadata().map_or(true, |meta| recent(&meta, now, age)));
            let sub = Target { dir: path.clone(), prefix: None, min_age: target.min_age };
            walk(&sub, now, delete, out);
            if delete && !keep {
                // Only if it ended up empty (otherwise it simply fails).
                let _ = std::fs::remove_dir(&path);
            }
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if target.min_age.is_some_and(|age| recent(&meta, now, age)) {
            continue;
        }
        let len = meta.len();
        out.bytes += len;
        if delete {
            if remove_file(&path, &meta) {
                out.freed += len;
                out.files += 1;
            } else {
                out.skipped += 1;
            }
        }
    }
}

/// Made or changed less than `age` ago. What comes out of a .zip or an installer
/// keeps the date it was changed, which can be years old, and is still in use.
fn recent(meta: &std::fs::Metadata, now: SystemTime, age: Duration) -> bool {
    [meta.created(), meta.modified()].into_iter().flatten().any(|time| now.duration_since(time).is_ok_and(|d| d < age))
}

fn remove_file(path: &Path, meta: &std::fs::Metadata) -> bool {
    if std::fs::remove_file(path).is_ok() {
        return true;
    }
    // Read-only ones can be deleted by removing the attribute.
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        if std::fs::set_permissions(path, perms).is_ok() {
            return std::fs::remove_file(path).is_ok();
        }
    }
    false
}

fn recycle_bin_size() -> u64 {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        if SHQueryRecycleBinW(None, &mut info).is_ok() {
            info.i64Size.max(0) as u64
        } else {
            0
        }
    }
}

fn empty_recycle_bin() {
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    unsafe {
        let _ = SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
    }
}

/// Runs a program without a window and waits; says whether it ended well.
pub fn run_hidden(program: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Names (in lower case) of the running processes.
pub fn running_processes() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                out.push(String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase());
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_admin_ones_are_system_wide() {
        for id in CleanId::ALL {
            assert_eq!(CleanId::from_key(id.key()), Some(id));
        }
        assert!(CleanId::WindowsTemp.admin() && CleanId::Components.admin());
        assert!(!CleanId::UserTemp.admin() && !CleanId::Chrome.admin());
        // Nothing checked from the start asks for permission or can't be recovered.
        for id in CleanId::ALL.into_iter().filter(|c| c.default_selected()) {
            assert!(!id.admin() && id != CleanId::RecycleBin, "{id:?}");
        }
    }

    #[test]
    fn only_a_temp_folder_is_cleaned() {
        assert!(is_temp(Path::new(r"C:\Users\x\AppData\Local\Temp")));
        assert!(is_temp(Path::new(r"C:\Users\x\AppData\Local\Temp\3")));
        assert!(is_temp(Path::new(r"R:\tmp\")));
        assert!(!is_temp(Path::new(r"R:\")));
        assert!(!is_temp(Path::new(r"C:\Users\x")));
        let home = std::env::var_os("USERPROFILE").unwrap();
        assert!(!is_temp(Path::new(&home)));
    }

    #[test]
    fn walk_measures_deletes_and_respects_age_and_prefix() {
        let dir = std::env::temp_dir().join(format!("kyse-clean-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.tmp"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("sub").join("b.tmp"), vec![0u8; 50]).unwrap();
        std::fs::write(dir.join("thumbcache_1.db"), vec![0u8; 10]).unwrap();
        let now = SystemTime::now();

        // Just created: with a minimum age they don't count.
        let mut w = Walk::default();
        walk(&Target { dir: dir.clone(), prefix: None, min_age: Some(DAY) }, now, false, &mut w);
        assert_eq!(w.bytes, 0);

        let mut w = Walk::default();
        walk(&Target { dir: dir.clone(), prefix: Some("thumbcache_"), min_age: None }, now, false, &mut w);
        assert_eq!(w.bytes, 10);

        let mut w = Walk::default();
        walk(&Target::all(dir.clone()), now, true, &mut w);
        assert_eq!((w.bytes, w.freed, w.files), (160, 160, 3));
        assert!(dir.exists(), "the top folder stays");
        assert!(!dir.join("sub").exists(), "the empty ones go away");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_was_just_extracted_stays() {
        use std::os::windows::fs::FileTimesExt;
        let dir = std::env::temp_dir().join(format!("kyse-clean-age-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("installer")).unwrap();
        let old = SystemTime::now() - 30 * DAY;
        for name in ["extracted.dll", "forgotten.tmp"] {
            std::fs::write(dir.join(name), "x").unwrap();
            let mut times = std::fs::FileTimes::new().set_modified(old);
            if name == "forgotten.tmp" {
                times = times.set_created(old);
            }
            std::fs::File::options().write(true).open(dir.join(name)).unwrap().set_times(times).unwrap();
        }
        let mut w = Walk::default();
        walk(&Target { dir: dir.clone(), prefix: None, min_age: Some(DAY) }, SystemTime::now(), true, &mut w);
        assert_eq!(w.files, 1);
        assert!(dir.join("extracted.dll").exists() && !dir.join("forgotten.tmp").exists());
        assert!(dir.join("installer").exists(), "a folder made today may be about to be used");
        // The same folder, tomorrow.
        let later = SystemTime::now() + 2 * DAY;
        walk(&Target { dir: dir.clone(), prefix: None, min_age: Some(DAY) }, later, true, &mut w);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
