//! Lo que necesita permiso de administrador.
//!
//! Kyse nunca corre como administrador. Cuando hace falta, escribe una lista
//! de tareas en un archivo y abre otra copia de sí mismo con «runas»
//! (`kyse.exe --admin <archivo>`): Windows pide permiso una vez, la copia
//! hace las tareas sin abrir ventanas, apunta el resultado y se cierra.
//!
//! Tareas, una por línea y separadas por tabuladores:
//! - `store <ruta>`: archivo de valores originales (va primero).
//! - `restore-point`
//! - `tweak <clave> <1|0>`: la parte de administrador de un ajuste.
//! - `clean <categoría>`
//! - `startup <HKLM> <clave> <valor> <1|0>`
//! - `forget <clave>`: la entrada de una app que ya no está en el disco
//! - `health`: desgaste y temperatura de los discos (devuelve sus líneas)

use std::path::{Path, PathBuf};

use super::{clean, health, reg, startup, tweaks, uninstall};

/// `Some(código de salida)` si este proceso es la copia de administrador.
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
    /// La persona dijo que no en la ventana de permiso.
    Cancelled,
    Failed(String),
}

/// Hace estas tareas con permiso de administrador y devuelve las líneas de
/// resultado. Bloquea hasta que acaba: llamar desde un hilo aparte.
pub fn run(lines: &[String]) -> Result<Vec<String>, Error> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let dir = kyse_core::paths::data_dir().join("tareas");
    std::fs::create_dir_all(&dir).map_err(|e| Error::Failed(e.to_string()))?;
    let task = dir.join(format!("admin-{}.txt", std::process::id()));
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
    let result = std::fs::read_to_string(&out).map_err(|_| Error::Failed(t!("la copia de administrador no dejó resultado").into()));
    let _ = std::fs::remove_file(&task);
    let _ = std::fs::remove_file(&out);
    Ok(result?.lines().map(str::to_string).collect())
}

fn out_path(task: &Path) -> PathBuf {
    task.with_extension("out")
}

/// En la copia de administrador: hace las tareas y apunta cómo fueron.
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

/// Un punto de restauración del sistema (lo activa en la unidad de Windows
/// si estaba apagado). Windows solo deja hacer uno al día.
fn restore_point() -> bool {
    clean::run_hidden(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Enable-ComputerRestore -Drive \"$env:SystemDrive\\\"; Checkpoint-Computer -Description 'Kyse: antes de los ajustes' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop",
        ],
    )
}
