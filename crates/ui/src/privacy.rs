//! Which apps are using the microphone or the camera. Windows notes it in the
//! registry (`CapabilityAccessManager\ConsentStore`): an entry with
//! `LastUsedTimeStart` and `LastUsedTimeStop = 0` is in use now. We watch the
//! key with `RegNotifyChangeKeyValue`, without polling.
//!
//! If an app closes abruptly with the microphone open, its entry stays "in use"
//! forever: that is why only apps that are still open count.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, RRF_RT_REG_QWORD,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE};

use crate::notices::{Notice, Notices, Sensor, Usage};

const STORE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore");

/// With something in use it looks again after this many milliseconds: if the app
/// closes abruptly, the registry doesn't change and the alert would stay.
const LOOK_AGAIN: u32 = 5000;

/// What wakes the thread: Windows when the registry changes, and whoever wants
/// it to end.
struct Alarm {
    event: HANDLE,
    quit: AtomicBool,
}

// The handle can be used from any thread.
unsafe impl Send for Alarm {}
unsafe impl Sync for Alarm {}

impl Drop for Alarm {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.event) };
    }
}

pub struct PrivacyWatcher {
    alarm: Arc<Alarm>,
}

impl Drop for PrivacyWatcher {
    fn drop(&mut self) {
        self.alarm.quit.store(true, Ordering::Release);
        let _ = unsafe { SetEvent(self.alarm.event) };
    }
}

pub fn spawn(notices: Notices) -> std::io::Result<PrivacyWatcher> {
    let event = unsafe { CreateEventW(None, false, false, None) }?;
    let alarm = Arc::new(Alarm { event, quit: AtomicBool::new(false) });
    let inside = alarm.clone();
    std::thread::Builder::new().name("privacy".into()).spawn(move || run(notices, &inside))?;
    Ok(PrivacyWatcher { alarm })
}

fn run(notices: Notices, alarm: &Alarm) {
    let quit = || alarm.quit.load(Ordering::Acquire);
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, STORE, 0, KEY_READ | KEY_NOTIFY, &mut key) != ERROR_SUCCESS {
            tracing::warn!("couldn't open ConsentStore: no microphone/camera indicator");
            return;
        }
        let mut last: Option<Vec<Usage>> = None;
        let mut names = HashMap::new();
        while !quit() {
            let armed = RegNotifyChangeKeyValue(key, true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, alarm.event, true);
            let mut check = || {
                let now = scan(key, &mut names);
                if last.as_ref() != Some(&now) {
                    notices.push(Notice::Privacy(now.clone()));
                    last = Some(now);
                }
                last.as_ref().is_some_and(|l| !l.is_empty())
            };
            let mut in_use = check();
            if armed != ERROR_SUCCESS {
                std::thread::sleep(std::time::Duration::from_secs(2));
                continue;
            }
            while WaitForSingleObject(alarm.event, if in_use { LOOK_AGAIN } else { INFINITE }) == WAIT_TIMEOUT {
                in_use = check();
            }
        }
        let _ = RegCloseKey(key);
    }
}

unsafe fn scan(store: HKEY, names: &mut HashMap<String, String>) -> Vec<Usage> {
    let mut found = Vec::new();
    let mut running: Option<Vec<String>> = None;
    for (sensor, name) in [(Sensor::Microphone, w!("microphone")), (Sensor::Camera, w!("webcam"))] {
        let mut cap = HKEY::default();
        if RegOpenKeyExW(store, name, 0, KEY_READ, &mut cap) != ERROR_SUCCESS {
            continue;
        }
        for app in subkeys(cap) {
            if app == "NonPackaged" {
                let mut np = HKEY::default();
                if RegOpenKeyExW(cap, w!("NonPackaged"), 0, KEY_READ, &mut np) == ERROR_SUCCESS {
                    for exe in subkeys(np) {
                        let path = exe.replace('#', "\\");
                        if in_use(np, &exe) && is_running_exe(running.get_or_insert_with(process_paths), &path) {
                            let name = names.entry(path.clone()).or_insert_with(|| desktop_app_name(&path)).clone();
                            push(&mut found, sensor, name);
                        }
                    }
                    let _ = RegCloseKey(np);
                }
            } else if in_use(cap, &app) && is_running_package(running.get_or_insert_with(process_paths), &app) {
                let name = names.entry(app.clone()).or_insert_with(|| package_display_name(&app)).clone();
                push(&mut found, sensor, name);
            }
        }
        let _ = RegCloseKey(cap);
    }
    found
}

fn push(found: &mut Vec<Usage>, sensor: Sensor, app: String) {
    let usage = Usage { sensor, app };
    if !found.contains(&usage) {
        found.push(usage);
    }
}

unsafe fn subkeys(key: HKEY) -> Vec<String> {
    let mut names = Vec::new();
    let mut buf = [0u16; 512];
    for i in 0.. {
        let mut len = buf.len() as u32;
        if RegEnumKeyExW(key, i, PWSTR(buf.as_mut_ptr()), &mut len, None, PWSTR::null(), None, None) != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    names
}

unsafe fn qword(key: HKEY, sub: &str, value: PCWSTR) -> u64 {
    let mut data = 0u64;
    let mut size = 8u32;
    let sub = HSTRING::from(sub);
    let ok = RegGetValueW(key, &sub, value, RRF_RT_REG_QWORD, None, Some(&mut data as *mut u64 as *mut _), Some(&mut size));
    if ok == ERROR_SUCCESS {
        data
    } else {
        0
    }
}

unsafe fn in_use(key: HKEY, sub: &str) -> bool {
    qword(key, sub, w!("LastUsedTimeStart")) != 0 && qword(key, sub, w!("LastUsedTimeStop")) == 0
}

/// Full paths (in lower case) of the open processes.
fn process_paths() -> Vec<String> {
    let mut paths = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return paths };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID) {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase());
                }
                let _ = CloseHandle(process);
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    paths
}

fn is_running_exe(running: &[String], path: &str) -> bool {
    let path = path.to_lowercase();
    running.contains(&path)
}

/// Packaged apps live in `…\WindowsApps\<Name>_<version>_…_<publisher>\`.
fn is_running_package(running: &[String], family: &str) -> bool {
    let family = family.to_lowercase();
    let Some((name, publisher)) = family.rsplit_once('_') else { return false };
    let (prefix, suffix) = (format!("{name}_"), format!("_{publisher}"));
    running.iter().any(|p| p.split('\\').any(|seg| seg.starts_with(&prefix) && seg.ends_with(&suffix)))
}

/// Visible name of a Store app (`"Slack"`), or one taken from the identifier.
fn package_display_name(family: &str) -> String {
    let found = PackageManager::new().ok().and_then(|pm| {
        let packages = pm.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
        packages.into_iter().find_map(|p| p.DisplayName().ok().map(|n| n.to_string()).filter(|n| !n.is_empty()))
    });
    found.unwrap_or_else(|| packaged_app_name(family))
}

/// `"Microsoft.WindowsCamera_8wekyb3d8bbwe"` → `"WindowsCamera"`.
pub fn packaged_app_name(family: &str) -> String {
    let base = family.split('_').next().unwrap_or(family);
    base.rsplit('.').next().unwrap_or(base).to_string()
}

/// Description of the executable (`"Discord"`, `"Google Chrome"`) or its name.
fn desktop_app_name(path: &str) -> String {
    file_description(path).unwrap_or_else(|| {
        let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut chars = stem.chars();
        chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or(stem)
    })
}

fn file_description(path: &str) -> Option<String> {
    unsafe {
        let path = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, 0, size, data.as_mut_ptr() as *mut _).ok()?;
        // First translation available.
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let pair = *(ptr as *const [u16; 2]);
        let query = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", pair[0], pair[1]));
        if !VerQueryValueW(data.as_ptr() as *const _, &query, &mut ptr, &mut len).as_bool() || len <= 1 {
            return None;
        }
        let text = std::slice::from_raw_parts(ptr as *const u16, (len - 1) as usize);
        let text = String::from_utf16_lossy(text).trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_running_exe, is_running_package, packaged_app_name};

    #[test]
    fn packaged_names() {
        assert_eq!(packaged_app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        assert_eq!(packaged_app_name("Zoom"), "Zoom");
    }

    #[test]
    fn only_running_apps_count() {
        let running = vec![
            r"c:\program files\windowsapps\com.tinyspeck.slackdesktop_4.41.0.0_x64__8yrtsj140pw4g\app\slack.exe".to_string(),
            r"c:\program files\discord\discord.exe".to_string(),
        ];
        assert!(is_running_package(&running, "com.tinyspeck.slackdesktop_8yrtsj140pw4g"));
        assert!(!is_running_package(&running, "Microsoft.WindowsCamera_8wekyb3d8bbwe"));
        assert!(is_running_exe(&running, r"C:\Program Files\Discord\Discord.exe"));
        assert!(!is_running_exe(&running, r"C:\Program Files\Zoom\Zoom.exe"));
    }
}
