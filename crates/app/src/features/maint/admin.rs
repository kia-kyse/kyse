//! What needs administrator permission.
//!
//! Kyse never runs as administrator. When it is needed, it writes a list of
//! tasks to a file and opens another copy of itself with "runas"
//! (`kyse.exe --admin <file>`): Windows asks for permission once, the copy does
//! the tasks without opening windows, writes down the result and closes.
//!
//! Tasks, one per line and separated by tabs:
//! - `store <path>`: file with the original values (goes first).
//! - `restore-point`
//! - `tweak <key> <1|0>`: the administrator part of a tweak.
//! - `clean <category>`
//! - `startup <HKLM> <key> <value> <1|0>`
//! - `forget <key>`: the entry of an app that is no longer on the disk
//! - `health`: wear and temperature of the drives (returns its lines)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::{clean, health, reg, startup, tweaks, uninstall};

/// `Some(exit code)` if this process is the administrator copy.
pub fn from_args() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--admin" {
        return None;
    }
    let task = PathBuf::from(args.next()?);
    Some(run_tasks(&task))
}

#[derive(Debug)]
pub enum Error {
    /// The person said no in the permission window.
    Cancelled,
    Failed(String),
}

/// Does these tasks with administrator permission and returns the result lines.
/// It blocks until it ends: call it from a separate thread.
pub fn run(lines: &[String]) -> Result<Vec<String>, Error> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let dir = kyse_core::paths::data_dir().join("tareas");
    std::fs::create_dir_all(&dir).map_err(|e| Error::Failed(e.to_string()))?;
    // Two can be running at once (cleaning takes minutes): each has its own file.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let task = dir.join(format!("admin-{}-{}.txt", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let out = out_path(&task);
    let _ = std::fs::remove_file(&out);
    std::fs::write(&task, lines.join("\n")).map_err(|e| Error::Failed(e.to_string()))?;

    let exe = std::env::current_exe().map_err(|e| Error::Failed(e.to_string()))?;
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(format!("--admin \"{}\"", task.display()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if let Err(err) = launched {
        let _ = std::fs::remove_file(&task);
        return Err(if err.code() == ERROR_CANCELLED.to_hresult() { Error::Cancelled } else { Error::Failed(err.message()) });
    }
    if !info.hProcess.is_invalid() {
        unsafe {
            WaitForSingleObject(info.hProcess, INFINITE);
            let _ = CloseHandle(info.hProcess);
        }
    }
    let result = std::fs::read_to_string(&out).map_err(|_| Error::Failed(t!("the administrator copy left no result").into()));
    let _ = std::fs::remove_file(&task);
    let _ = std::fs::remove_file(&out);
    Ok(result?.lines().map(str::to_string).collect())
}

fn out_path(task: &Path) -> PathBuf {
    task.with_extension("out")
}

/// In the administrator copy: does the tasks and writes down how they went.
fn run_tasks(task: &Path) -> i32 {
    let Ok(text) = std::fs::read_to_string(task) else { return 1 };
    let mut out = Vec::new();
    let mut store: Option<tweaks::Store> = None;
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["store", path] => store = Some(tweaks::Store::load(Path::new(path))),
            ["restore-point"] => {
                let ok = restore_point();
                if ok {
                    if let Some(s) = &mut store {
                        s.set_flag("restore_point");
                    }
                }
                out.push(format!("restore-point\t{}", if ok { "ok" } else { "fail" }));
            }
            ["tweak", key, on] => {
                let ok = match (tweaks::find(key), &mut store) {
                    (Some(t), Some(s)) => tweaks::run(t, *on == "1", true, s),
                    _ => false,
                };
                out.push(format!("tweak\t{key}\t{}", if ok { "ok" } else { "fail" }));
            }
            ["clean", key] => {
                if let Some(id) = clean::CleanId::from_key(key) {
                    let f = clean::clean(id);
                    out.push(format!("clean\t{key}\t{}\t{}\t{}", f.bytes, f.files, f.skipped));
                }
            }
            ["startup", root, key, value, on] => {
                let ok = reg::Root::from_key(root).is_some_and(|r| startup::set_enabled(r, key, value, *on == "1"));
                out.push(format!("startup\t{value}\t{}", if ok { "ok" } else { "fail" }));
            }
            ["forget", key] => out.push(format!("forget\t{}", if uninstall::forget_machine(key) { "ok" } else { "fail" })),
            ["health"] => out.extend(health::details()),
            _ => {}
        }
    }
    if let Some(s) = &store {
        s.save();
    }
    match std::fs::write(out_path(task), out.join("\n")) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// A system restore point (it turns the feature on for the Windows drive if it
/// was off). Windows only allows one a day.
fn restore_point() -> bool {
    clean::run_hidden(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Enable-ComputerRestore -Drive \"$env:SystemDrive\\\"; Checkpoint-Computer -Description 'Kyse: before the tweaks' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop",
        ],
    )
}
