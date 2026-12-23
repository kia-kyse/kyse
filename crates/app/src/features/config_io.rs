//! Export, import and reset the configuration.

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

/// Name and pattern, separated and ended by NUL. The file types of a dialog:
/// name and patterns.
pub fn filter(kinds: &[(&str, &str)]) -> String {
    let mut out: String = kinds.iter().map(|(name, pattern)| format!("{name} ({})\0{pattern}\0", pattern.replace(';', "; "))).collect();
    out.push('\0');
    out
}

fn toml_filter(all: bool) -> String {
    let kinds = [(t!("Kyse configuration"), "*.toml"), (t!("All files"), "*.*")];
    filter(if all { &kinds } else { &kinds[..1] })
}

/// The Kyse window that asks (Settings): the dialog appears over it and blocks
/// it meanwhile.
fn owner() -> HWND {
    unsafe { GetActiveWindow() }
}

/// Asks where to save. `None` if canceled.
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

/// Asks for an existing file. `None` if canceled.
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

/// A yes or no question. With `risky`, the default answer is "No".
pub fn confirm(title: &str, text: &str, risky: bool) -> bool {
    let (text, title) = (HSTRING::from(text), HSTRING::from(title));
    let look = if risky { MB_ICONWARNING | MB_DEFBUTTON2 } else { MB_ICONQUESTION };
    unsafe { MessageBoxW(owner(), &text, &title, MB_YESNO | MB_TOPMOST | look) == IDYES }
}

/// Asks where to save and saves a copy. `Ok(None)` if canceled.
pub fn export(cfg: &Config) -> Result<Option<String>> {
    let name = format!("{APP_NAME}-settings-{}.toml", chrono_like_today());
    let Some(path) = pick_save(t!("Export settings"), &toml_filter(false), &name, "toml") else { return Ok(None) };
    let text = cfg.to_toml()?;
    std::fs::write(&path, text).with_context(|| tf!("write {path}"))?;
    Ok(Some(path))
}

/// Asks for a file and reads it as configuration. `Ok(None)` if canceled.
pub fn import() -> Result<Option<Config>> {
    let Some(path) = pick_file(t!("Import settings"), &toml_filter(true)) else { return Ok(None) };
    let text = std::fs::read_to_string(&path).with_context(|| tf!("read {path}"))?;
    Config::parse(&text).map(Some)
}

/// Asks before going back to the defaults.
pub fn confirm_reset() -> bool {
    let text = t!("All settings go back to default, including shortcuts, and only the features in the “Essentials” list stay installed. You can export them first to keep a copy.\n\nReset?");
    confirm(&tf!("Reset {APP_NAME}"), text, true)
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Today's date (YYYY-MM-DD) without depending on chrono.
fn chrono_like_today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
