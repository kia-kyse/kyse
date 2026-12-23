//! Actions with the selected text: Kyse copies it (without losing what was in
//! the clipboard), shows what can be done with it and does it.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use kyse_core::text_actions::{percent_encode, title_case, TextAction};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, VIRTUAL_KEY, VK_CONTROL, VK_INSERT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClassNameW, GetForegroundWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

use super::{clipboard_watch, paste_plain};

/// What was in the clipboard, format by format.
struct Saved(Vec<(u32, Vec<u8>)>);

/// Formats that aren't memory (GDI bitmaps, metafiles): Windows makes them
/// again from their versions in memory (CF_DIB…).
const GDI_FORMATS: [u32; 8] = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E];
/// More than this isn't kept (huge images).
const MAX_FORMAT: usize = 64 * 1024 * 1024;

/// Message-only window: without an owner, `SetClipboardData` fails.
struct Owner(HWND);

impl Owner {
    fn new() -> Option<Self> {
        let hwnd = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None).ok()?
        };
        Some(Self(hwnd))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// Opens the clipboard (another app may have it open for a moment).
fn open(owner: HWND) -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(15));
    }
    false
}

/// `None` if it couldn't be looked at (another app has it open): then nothing
/// should be put back, or it would be emptied.
fn save(owner: &Owner) -> Option<Saved> {
    let mut out = Vec::new();
    if !open(owner.0) {
        return None;
    }
    unsafe {
        let mut format = 0;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            if GDI_FORMATS.contains(&format) {
                continue;
            }
            let Ok(handle) = GetClipboardData(format) else { continue };
            let global = HGLOBAL(handle.0);
            let size = GlobalSize(global);
            if size > MAX_FORMAT {
                continue;
            }
            if size == 0 {
                // A mark without content ("don't keep in the history") counts too.
                if format >= 0xC000 {
                    out.push((format, vec![0]));
                }
                continue;
            }
            let ptr = GlobalLock(global) as *const u8;
            if ptr.is_null() {
                continue;
            }
            out.push((format, std::slice::from_raw_parts(ptr, size).to_vec()));
            let _ = GlobalUnlock(global);
        }
        let _ = CloseClipboard();
    }
    Some(Saved(out))
}

fn restore(owner: &Owner, saved: &Option<Saved>) {
    let Some(saved) = saved else { return };
    if !open(owner.0) {
        return;
    }
    unsafe {
        let _ = EmptyClipboard();
        for (format, bytes) in &saved.0 {
            let Ok(global) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { continue };
            let ptr = GlobalLock(global) as *mut u8;
            if ptr.is_null() {
                continue;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(global);
            // If Windows accepts it, the memory now belongs to it.
            let _ = SetClipboardData(*format, HANDLE(global.0));
        }
        let _ = CloseClipboard();
    }
}

/// In consoles Ctrl+C interrupts the program: there it is copied with
/// Ctrl+Insert.
fn is_terminal(hwnd: HWND) -> bool {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..len]);
    ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PuTTY", "VirtualConsoleClass", "org.wezfurlong.wezterm"]
        .iter()
        .any(|c| class.eq_ignore_ascii_case(c))
}

fn send_copy(terminal: bool) {
    let k = if terminal { VK_INSERT } else { VIRTUAL_KEY(b'C' as u16) };
    let inputs = [paste_plain::key(VK_CONTROL, false), paste_plain::key(k, false), paste_plain::key(k, true), paste_plain::key(VK_CONTROL, true)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Copies what is selected in the active window and leaves the clipboard as it
/// was. `None` if no text was selected. It blocks: on a thread.
pub fn grab_selection() -> Option<String> {
    paste_plain::wait_for_modifiers_released(Duration::from_millis(1500));
    let terminal = is_terminal(unsafe { GetForegroundWindow() });
    let owner = Owner::new()?;
    clipboard_watch::quiet_for(2000);
    let saved = save(&owner);
    let before = unsafe { GetClipboardSequenceNumber() };
    send_copy(terminal);
    let start = Instant::now();
    while unsafe { GetClipboardSequenceNumber() } == before && start.elapsed() < Duration::from_millis(600) {
        thread::sleep(Duration::from_millis(15));
    }
    let copied = unsafe { GetClipboardSequenceNumber() } != before;
    // Some apps write the clipboard in several steps.
    thread::sleep(Duration::from_millis(40));
    let text = copied.then(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()).flatten();
    if copied {
        restore(&owner, &saved);
    }
    clipboard_watch::quiet_for(500);
    text.filter(|t| !t.trim().is_empty())
}

/// Replaces the selected text with `text` (pastes) and leaves the clipboard as
/// it was.
pub fn replace_selection(text: String) {
    thread::spawn(move || {
        paste_plain::wait_for_modifiers_released(Duration::from_millis(1500));
        // The previous window takes a moment to get the focus back.
        thread::sleep(Duration::from_millis(80));
        let Some(owner) = Owner::new() else { return };
        clipboard_watch::quiet_for(2000);
        let saved = save(&owner);
        if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
        paste_plain::send_ctrl_v();
        // The app reads the clipboard when pasting: it gets some time before it is put
        // back.
        thread::sleep(Duration::from_millis(400));
        restore(&owner, &saved);
        clipboard_watch::quiet_for(500);
    });
}

/// The Windows language ("es", "en"…), to translate into it.
fn system_language() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    let name = String::from_utf16_lossy(&buf[..(len.max(1) - 1) as usize]);
    name.split('-').next().filter(|l| !l.is_empty()).unwrap_or("es").to_string()
}

/// Icon, title and explanation of each action in the launcher.
pub fn describe(action: &TextAction, text: &str) -> (char, String, String) {
    use kyse_ui::glyph;
    let preview = preview(text);
    match action {
        TextAction::OpenUrl(url) => (glyph::LINK, t!("Abrir el enlace").into(), url.clone()),
        TextAction::OpenPath(p) => (glyph::FOLDER, t!("Mostrar en el Explorador").into(), p.clone()),
        TextAction::Email(m) => (glyph::MAIL, t!("Escribir un correo").into(), m.clone()),
        TextAction::Calc(r) => (glyph::CALCULATOR, format!("= {r}"), t!("Copiar el resultado").into()),
        TextAction::Search => (glyph::SEARCH, t!("Buscar en la web").into(), preview),
        TextAction::Translate => (glyph::TRANSLATE, t!("Traducir").into(), tf!("Al {}, con Google Traductor", language_name(&system_language()))),
        TextAction::AskClaude => (glyph::EFFECTS, t!("Preguntar a Claude").into(), t!("Se abre claude.ai con el texto escrito").into()),
        TextAction::Upper => (glyph::FONT, t!("MAYÚSCULAS").into(), t!("Cambia el texto seleccionado").into()),
        TextAction::Lower => (glyph::FONT, t!("minúsculas").into(), t!("Cambia el texto seleccionado").into()),
        TextAction::Title => (glyph::FONT, t!("Tipo Título").into(), t!("Cambia el texto seleccionado").into()),
        TextAction::SingleLine => (glyph::FONT, t!("En una sola línea").into(), t!("Cambia el texto seleccionado").into()),
        TextAction::CopyPlain => (glyph::COPY, t!("Copiar sin formato").into(), t!("Queda en el portapapeles").into()),
        TextAction::Count { words, chars } => {
            let count = if *words == 1 { tf!("1 palabra, {chars} caracteres") } else { tf!("{words} palabras, {chars} caracteres") };
            (glyph::INFO, count, t!("Del texto seleccionado").into())
        }
    }
}

fn language_name(code: &str) -> &'static str {
    match code {
        "es" => t!("español"),
        "en" => t!("inglés"),
        "pt" => t!("portugués"),
        "fr" => t!("francés"),
        "de" => t!("alemán"),
        "it" => t!("italiano"),
        "ca" => t!("catalán"),
        "ru" => t!("ruso"),
        "zh" => t!("chino"),
        "ja" => t!("japonés"),
        _ => t!("idioma de Windows"),
    }
}

/// The first words, to show what was selected.
fn preview(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = one.chars().take(60).collect();
    if one.chars().count() > 60 {
        out.push('…');
    }
    format!("«{out}»")
}

/// Does the action. Returns an alert for the island, if there is one.
pub fn run(action: &TextAction, text: &str) -> Option<String> {
    let t = text.trim();
    let open = |url: &str| {
        crate::platform::open(url, None);
    };
    match action {
        TextAction::OpenUrl(url) => open(url),
        TextAction::OpenPath(p) => {
            let expanded = expand_env(p);
            let path = Path::new(&expanded);
            if path.is_dir() {
                crate::platform::open(&expanded, None);
            } else {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{expanded}\"")).spawn();
            }
        }
        TextAction::Email(m) => open(&format!("mailto:{m}")),
        TextAction::Calc(r) => {
            set_clipboard(r);
            return Some(tf!("{r} copiado"));
        }
        TextAction::Search => open(&format!("https://www.google.com/search?q={}", percent_encode(t))),
        TextAction::Translate => {
            open(&format!("https://translate.google.com/?sl=auto&tl={}&text={}&op=translate", system_language(), percent_encode(t)))
        }
        TextAction::AskClaude => open(&format!("https://claude.ai/new?q={}", percent_encode(t))),
        TextAction::Upper => replace_selection(text.to_uppercase()),
        TextAction::Lower => replace_selection(text.to_lowercase()),
        TextAction::Title => replace_selection(title_case(text)),
        TextAction::SingleLine => replace_selection(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        TextAction::CopyPlain => {
            set_clipboard(text);
            return Some(t!("Copiado sin formato").into());
        }
        TextAction::Count { .. } => {}
    }
    None
}

pub(crate) fn set_clipboard(text: &str) {
    if let Err(err) = arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())) {
        tracing::warn!("no pude copiar: {err}");
    }
}

/// `%USERPROFILE%\x` → the real path.
pub(crate) fn expand_env(p: &str) -> String {
    let mut out = String::new();
    let mut rest = p;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) => out.push_str(&v),
            Err(_) => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Does the path exist (with environment variables)?
pub fn path_exists(p: &str) -> bool {
    Path::new(&expand_env(p)).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_vars_expand_and_previews_are_short() {
        std::env::set_var("KYSE_PRUEBA", "C:\\x");
        assert_eq!(expand_env("%KYSE_PRUEBA%\\a"), "C:\\x\\a");
        assert_eq!(expand_env("%NO_EXISTE_KYSE%\\a"), "%NO_EXISTE_KYSE%\\a");
        assert_eq!(preview("hola\n  mundo"), "«hola mundo»");
        assert!(preview(&"a".repeat(100)).ends_with("…»"));
    }

    #[test]
    fn the_clipboard_comes_back_untouched() {
        let owner = Owner::new().unwrap();
        clipboard_watch::quiet_for(2000);
        let before = save(&owner);
        arboard::Clipboard::new().unwrap().set_text("kyse: prueba".to_string()).unwrap();
        let saved = save(&owner);
        arboard::Clipboard::new().unwrap().set_text("otra cosa".to_string()).unwrap();
        restore(&owner, &saved);
        assert_eq!(arboard::Clipboard::new().unwrap().get_text().unwrap(), "kyse: prueba");
        // Leaves the clipboard of whoever runs the tests as it was.
        restore(&owner, &before);
    }
}
