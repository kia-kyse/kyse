//! Apps que se abren al iniciar sesión, como en la pestaña Inicio del
//! Administrador de tareas: se apagan con la misma marca que usa él
//! (`StartupApproved`), así que no se borra nada y se ven igual allí.

use std::path::PathBuf;

use super::reg::{self, Root, Value};

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// Dónde va la marca de encendida/apagada.
    pub root: Root,
    pub approved: String,
    pub value: String,
}

impl Item {
    /// Dónde está su icono: el programa que abre, o la app que se llama así.
    pub fn icon(&self) -> kyse_ui::AppIcon {
        use kyse_ui::IconSource;
        let command = crate::features::text_actions::expand_env(self.command.trim());
        let (file, rest) = if std::path::Path::new(&command).is_file() { (command, String::new()) } else { super::uninstall::split_command(&command) };
        let mut sources = Vec::new();
        // Discord, Slack y otras las abre su actualizador: el icono es el de la app.
        if let Some((_, app)) = rest.split_once("--processStart") {
            let app = app.split_whitespace().next().unwrap_or("").trim_matches('"').trim_end_matches(".exe").to_string();
            if let Some(folder) = std::path::Path::new(&file).parent() {
                sources.push(IconSource::Folder(folder.display().to_string(), app));
            }
        }
        let stem = std::path::Path::new(&file).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !["rundll32", "cmd", "powershell", "wscript", "msiexec", "update"].contains(&stem.as_str()) {
            sources.push(IconSource::File(file.clone()));
        }
        sources.extend([IconSource::Named(self.name.clone()), IconSource::File(file)]);
        sources.into()
    }

    /// Las de todos los usuarios piden administrador.
    pub fn admin(&self) -> bool {
        self.root == Root::Machine
    }
}

pub fn list() -> Vec<Item> {
    let mut out = Vec::new();
    let runs = [
        (Root::User, r"Software\Microsoft\Windows\CurrentVersion\Run", "Run"),
        (Root::Machine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "Run"),
        (Root::Machine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Run32"),
    ];
    for (root, key, approved) in runs {
        for (name, value) in reg::values(root, key) {
            let command = match value {
                Value::Sz(s) | Value::ExpandSz(s) => s,
                _ => continue,
            };
            if is_kyse(&name) || command.trim().is_empty() {
                continue;
            }
            let approved = format!(r"{APPROVED}\{approved}");
            let enabled = enabled(root, &approved, &name);
            out.push(Item { name: tidy(&name).to_string(), command, enabled, root, approved, value: name });
        }
    }
    let folders = [
        (Root::User, std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))),
        (Root::Machine, std::env::var_os("PROGRAMDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\StartUp"))),
    ];
    for (root, dir) in folders {
        let Some(Ok(entries)) = dir.map(std::fs::read_dir) else { continue };
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") || !e.path().is_file() {
                continue;
            }
            let name = file.rsplit_once('.').map_or(file.as_str(), |(n, _)| n).to_string();
            if is_kyse(&name) {
                continue;
            }
            let approved = format!(r"{APPROVED}\StartupFolder");
            let enabled = enabled(root, &approved, &file);
            out.push(Item { name, command: e.path().display().to_string(), enabled, root, approved, value: file });
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

fn is_kyse(name: &str) -> bool {
    name.eq_ignore_ascii_case(kyse_core::APP_NAME) || name.eq_ignore_ascii_case(kyse_core::paths::LEGACY_NAME)
}

/// "GoogleChromeAutoLaunch_25E33C63BD062C6C" → "GoogleChromeAutoLaunch": el
/// identificador del final no le dice nada a nadie.
fn tidy(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((clean, id)) if !clean.is_empty() && id.len() >= 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) => clean,
        _ => name,
    }
}

/// Sin marca, encendida. Con marca, el primer byte par es encendida.
fn enabled(root: Root, approved: &str, value: &str) -> bool {
    match reg::get(root, approved, value) {
        Some(Value::Binary(b)) => b.first().is_none_or(|x| x % 2 == 0),
        _ => true,
    }
}

/// La marca que deja el Administrador de tareas: 02 encendida; 03 y la
/// hora, apagada.
pub fn approved_bytes(enable: bool) -> Vec<u8> {
    let mut bytes = vec![0u8; 12];
    if enable {
        bytes[0] = 2;
    } else {
        bytes[0] = 3;
        let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
        let ft = (u64::from(now.dwHighDateTime) << 32) | u64::from(now.dwLowDateTime);
        bytes[4..].copy_from_slice(&ft.to_le_bytes());
    }
    bytes
}

pub fn set_enabled(root: Root, approved: &str, value: &str, enable: bool) -> bool {
    reg::set(root, approved, value, &Value::Binary(approved_bytes(enable)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_left_out_of_names() {
        assert_eq!(tidy("GoogleChromeAutoLaunch_25E33C63BD062C6C398F517D2EA1CFAF"), "GoogleChromeAutoLaunch");
        assert_eq!(tidy("Mi_app"), "Mi_app");
        assert_eq!(tidy("app_1234"), "app_1234");
    }

    #[test]
    fn marks_match_task_manager() {
        assert_eq!(approved_bytes(true)[0], 2);
        let off = approved_bytes(false);
        assert_eq!(off[0], 3);
        assert!(off[4..].iter().any(|b| *b != 0), "lleva la hora");
        let key = r"Software\Kyse\PruebaInicio";
        assert!(enabled(Root::User, key, "x"), "sin marca, encendida");
        assert!(set_enabled(Root::User, key, "x", false));
        assert!(!enabled(Root::User, key, "x"));
        assert!(set_enabled(Root::User, key, "x", true));
        assert!(enabled(Root::User, key, "x"));
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteTreeW(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                &windows::core::HSTRING::from(key),
            );
        }
    }
}
