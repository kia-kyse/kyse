//! Lo que se escribe en un cuadro de texto de Kyse: junta las dos mitades de
//! un emoji (Windows manda cada una por separado) y pega con Ctrl+V.

use std::cell::Cell;

use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Como mucho se pega esto en un cuadro de una línea.
const MAX_PASTE: usize = 500;
/// Lo que manda `WM_CHAR` con Ctrl+V.
const PASTE: u16 = 0x16;

/// El texto de un `WM_CHAR` (vacío si es la primera mitad de un emoji).
pub fn text(hwnd: HWND, unit: u16) -> String {
    if unit == PASTE {
        return clipboard(hwnd).map(|t| one_line(&t)).unwrap_or_default();
    }
    thread_local!(static HIGH: Cell<u16> = const { Cell::new(0) });
    join(HIGH.replace(0), unit, |high| HIGH.set(high))
}

fn join(high: u16, unit: u16, keep: impl FnOnce(u16)) -> String {
    if (0xD800..0xDC00).contains(&unit) {
        keep(unit);
        return String::new();
    }
    let units = [high, unit];
    let units = if (0xDC00..0xE000).contains(&unit) { &units[..] } else { &units[1..] };
    String::from_utf16(units).unwrap_or_default()
}

fn one_line(text: &str) -> String {
    let clean = text.trim().replace("\r\n", " ");
    clean.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_PASTE).collect()
}

fn clipboard(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(hwnd).ok()?;
        let read = || {
            let global = HGLOBAL(GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?.0);
            let ptr = GlobalLock(global) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(ptr, GlobalSize(global) / 2);
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(global);
            Some(text)
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_halves_of_an_emoji_make_one() {
        let none = HWND::default();
        let typed: String = "a😀ñ".encode_utf16().map(|u| text(none, u)).collect();
        assert_eq!(typed, "a😀ñ");
        // Media letra suelta no es nada, y no estropea la siguiente.
        assert_eq!(text(none, 0xDE00), "");
        assert_eq!(text(none, 0xD83D), "");
        assert_eq!(text(none, u16::from(b'x')), "x");
    }

    #[test]
    fn pasting_fits_in_one_line() {
        assert_eq!(one_line("  uno\r\ndos\ttres\n"), "uno dos tres");
        assert_eq!(one_line(&"a".repeat(9000)).len(), MAX_PASTE);
    }
}
