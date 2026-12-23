//! Exportar, importar y restablecer la configuración.

use anyhow::{Context, Result};
use kyse_core::{Config, APP_NAME};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_TOPMOST, MB_YESNO};

/// Nombre y patrón, separados y terminados en NUL.
/// Los tipos de archivo de un diálogo: nombre y patrones.
pub fn filter(kinds: &[(&str, &str)]) -> String {
    let mut out: String = kinds.iter().map(|(name, pattern)| format!("{name} ({})\0{pattern}\0", pattern.replace(';', "; "))).collect();
    out.push('\0');
    out
}

fn toml_filter(all: bool) -> String {
    let kinds = [(t!("Configuración de Kyse"), "*.toml"), (t!("Todos los archivos"), "*.*")];
    filter(if all { &kinds } else { &kinds[..1] })
}

/// La ventana de Kyse desde la que se pide (Ajustes): el diálogo sale sobre
/// ella y la bloquea mientras tanto.
fn owner() -> HWND {
    unsafe { GetActiveWindow() }
}

/// Pide dónde guardar. `None` si se canceló.
pub fn pick_save(title: &str, filter: &str, name: &str, extension: &str) -> Option<String> {
    let mut file: Vec<u16> = name.encode_utf16().collect();
    file.resize(1024, 0);
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let (title, ext) = (HSTRING::from(title), HSTRING::from(extension));
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(ext.as_ptr()),
        Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe { GetSaveFileNameW(&mut ofn) }.as_bool().then(|| from_wide(&file))
}

/// Pide un archivo que ya existe. `None` si se canceló.
pub fn pick_file(title: &str, filter: &str) -> Option<String> {
    let mut file = vec![0u16; 1024];
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title = HSTRING::from(title);
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut ofn) }.as_bool().then(|| from_wide(&file))
}

/// Pregunta de sí o no. Con `risky`, la respuesta de partida es «No».
pub fn confirm(title: &str, text: &str, risky: bool) -> bool {
    let (text, title) = (HSTRING::from(text), HSTRING::from(title));
    let look = if risky { MB_ICONWARNING | MB_DEFBUTTON2 } else { MB_ICONQUESTION };
    unsafe { MessageBoxW(owner(), &text, &title, MB_YESNO | MB_TOPMOST | look) == IDYES }
}

/// Pide dónde guardar y guarda una copia. `Ok(None)` si se canceló.
pub fn export(cfg: &Config) -> Result<Option<String>> {
    let name = format!("{APP_NAME}-ajustes-{}.toml", chrono_like_today());
    let Some(path) = pick_save(t!("Exportar los ajustes"), &toml_filter(false), &name, "toml") else { return Ok(None) };
    let text = cfg.to_toml()?;
    std::fs::write(&path, text).with_context(|| tf!("escribir {path}"))?;
    Ok(Some(path))
}

/// Pide un archivo y lo lee como configuración. `Ok(None)` si se canceló.
pub fn import() -> Result<Option<Config>> {
    let Some(path) = pick_file(t!("Importar ajustes"), &toml_filter(true)) else { return Ok(None) };
    let text = std::fs::read_to_string(&path).with_context(|| tf!("leer {path}"))?;
    Config::parse(&text).map(Some)
}

/// Pregunta antes de volver a los valores de fábrica.
pub fn confirm_reset() -> bool {
    let text = t!("Todos los ajustes vuelven a los de fábrica, atajos incluidos, y quedan solo las funciones de la lista «Esenciales». Antes puedes exportarlos para guardar una copia.\n\n¿Restablecer?");
    confirm(&tf!("Restablecer {APP_NAME}"), text, true)
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Fecha de hoy (AAAA-MM-DD) sin depender de chrono.
fn chrono_like_today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
