//! What is typed in a Kyse text box: joins the two halves of an emoji (Windows
//! sends each one separately) and pastes with Ctrl+V.

use std::cell::Cell;

use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// At most this much is pasted into a one-line box.
const MAX_PASTE: usize = 500;
/// What `WM_CHAR` sends with Ctrl+V.
const PASTE: u16 = 0x16;

/// The text of a `WM_CHAR` (empty if it is the first half of an emoji).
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
        // Half a letter on its own is nothing, and doesn't spoil the next one.
        assert_eq!(text(none, 0xDE00), "");
        assert_eq!(text(none, 0xD83D), "");
        assert_eq!(text(none, u16::from(b'x')), "x");
    }

    #[test]
    fn pasting_fits_in_one_line() {
        assert_eq!(one_line("  one\r\ntwo\tthree\n"), "one two three");
        assert_eq!(one_line(&"a".repeat(9000)).len(), MAX_PASTE);
    }
}
