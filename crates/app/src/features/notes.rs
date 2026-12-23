//! Quick note: a small window always on top with a text box that saves itself
//! (in `notas.txt`, next to the configuration). The shortcut shows or hides it;
//! Esc hides it.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC, SetBkColor, SetTextColor, HBRUSH, HDC,
    HFONT, CLEARTYPE_QUALITY, DEFAULT_CHARSET, FW_NORMAL, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, FF_DONTCARE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, KillTimer,
    LoadCursorW, MoveWindow, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, IDC_ARROW, MSG, SPI_GETWORKAREA, SW_HIDE,
    SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_ENDSESSION, WM_ERASEBKGND, WM_KEYDOWN, WM_SETFONT, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};

const EN_CHANGE: u32 = 0x0300;
const EM_SETSEL: u32 = 0x00B1;
const EM_GETMODIFY: u32 = 0x00B8;
const EM_SETMODIFY: u32 = 0x00B9;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const SAVE_TIMER: usize = 1;
const PAD: i32 = 14;

thread_local! {
    static EDIT: Cell<isize> = const { Cell::new(0) };
    /// Background and text colors (COLORREF) and the background brush.
    static COLORS: Cell<(u32, u32, isize)> = const { Cell::new((0, 0, 0)) };
}

pub struct Notes {
    hwnd: HWND,
    edit: HWND,
    font: HFONT,
    dark: Option<bool>,
}

fn file() -> PathBuf {
    kyse_core::paths::config_dir().join("notas.txt")
}

impl Notes {
    pub fn new() -> Result<Self> {
        // If the file is there but can't be read, better not to open the note: it would
        // come up empty and saving would lose what was written.
        let text = read(&file())?;
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("Kyse.Notes"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let mut work = RECT::default();
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&mut work as *mut RECT).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let (w, h) = (380, 440);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("Kyse.Notes"),
                PCWSTR::null(), // the title is set when it is shown, in the language of that moment
                WS_CAPTION | WS_SYSMENU | WS_THICKFRAME,
                work.right - w - 24,
                work.top + 24,
                w,
                h,
                None,
                None,
                instance,
                None,
            )?;
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32),
                0,
                0,
                0,
                0,
                hwnd,
                None,
                instance,
                None,
            )?;
            EDIT.with(|e| e.set(edit.0 as isize));
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let font = CreateFontW(
                -(15 * dpi / 96),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                CLEARTYPE_QUALITY.0 as u32,
                FF_DONTCARE.0 as u32,
                w!("Segoe UI"),
            );
            SendMessageW(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            // Without the 32,000-letter limit the text box comes with.
            SendMessageW(edit, EM_SETLIMITTEXT, WPARAM(0), LPARAM(0));
            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
            layout(hwnd);
            Ok(Self { hwnd, edit, font, dark: None })
        }
    }

    /// Shows or hides the note.
    pub fn toggle(&mut self, dark: bool) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() {
                save(self.edit);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return;
            }
            self.set_theme(dark);
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t!("Nota rápida")));
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.edit);
        }
    }

    fn set_theme(&mut self, dark: bool) {
        if self.dark == Some(dark) {
            return;
        }
        self.dark = Some(dark);
        let (bg, fg) = if dark { (0x00_20_20_20, 0x00_F0_F0_F0) } else { (0x00_FB_FB_FB, 0x00_1A_1A_1A) };
        unsafe {
            let flag = windows::Win32::Foundation::BOOL::from(dark);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&flag as *const windows::Win32::Foundation::BOOL).cast(), 4);
            // The scroll bar too, or it stays white over the dark.
            let _ = SetWindowTheme(self.edit, if dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, None);
            let old = COLORS.with(|c| c.get()).2;
            if old != 0 {
                let _ = DeleteObject(HBRUSH(old as *mut _));
            }
            let brush = CreateSolidBrush(COLORREF(bg));
            COLORS.with(|c| c.set((bg, fg, brush.0 as isize)));
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, true);
        }
    }

    /// Keys of the note before they are translated: Esc hides it and Ctrl+A selects
    /// everything (the Windows text box doesn't do it by itself).
    pub fn pre_translate(&self, msg: &MSG) -> bool {
        if msg.hwnd != self.edit || msg.message != WM_KEYDOWN {
            return false;
        }
        unsafe {
            if msg.wParam.0 == VK_ESCAPE.0 as usize {
                save(self.edit);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return true;
            }
            if msg.wParam.0 == b'A' as usize && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                SendMessageW(self.edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
                return true;
            }
        }
        false
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        save(self.edit);
        unsafe {
            let _ = DeleteObject(self.font);
        }
    }
}

/// The saved text; empty if there is no note yet. Whatever isn't UTF-8 (the
/// file can be edited with another program) is read as well as possible.
fn read(path: &Path) -> Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err).with_context(|| format!("leer {}", path.display())),
    }
}

fn save(edit: HWND) {
    unsafe {
        // Without changes the file isn't touched.
        if SendMessageW(edit, EM_GETMODIFY, WPARAM(0), LPARAM(0)).0 == 0 {
            return;
        }
        let len = GetWindowTextLengthW(edit);
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(edit, &mut buf);
        let text = String::from_utf16_lossy(&buf[..n as usize]);
        match kyse_core::paths::write_atomic(&file(), &text) {
            Ok(()) => {
                SendMessageW(edit, EM_SETMODIFY, WPARAM(0), LPARAM(0));
            }
            Err(err) => tracing::warn!("no pude guardar la nota: {err}"),
        }
    }
}

fn layout(hwnd: HWND) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let edit = HWND(EDIT.with(Cell::get) as *mut _);
        let _ = MoveWindow(edit, PAD, PAD / 2, (r.right - 2 * PAD).max(0), (r.bottom - PAD).max(0), true);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let edit = HWND(EDIT.with(Cell::get) as *mut _);
    match msg {
        WM_SIZE => {
            layout(hwnd);
            LRESULT(0)
        }
        WM_COMMAND if (wparam.0 >> 16) as u32 == EN_CHANGE => {
            // It is saved a moment after typing stops.
            SetTimer(hwnd, SAVE_TIMER, 800, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SAVE_TIMER => {
            let _ = KillTimer(hwnd, SAVE_TIMER);
            save(edit);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let (bg, fg, brush) = COLORS.with(Cell::get);
            let dc = HDC(wparam.0 as *mut _);
            SetTextColor(dc, COLORREF(fg));
            SetBkColor(dc, COLORREF(bg));
            LRESULT(brush)
        }
        WM_ERASEBKGND => {
            let (_, _, brush) = COLORS.with(Cell::get);
            if brush == 0 {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let dc = if wparam.0 != 0 { HDC(wparam.0 as *mut _) } else { GetDC(hwnd) };
            FillRect(dc, &r, HBRUSH(brush as *mut _));
            if wparam.0 == 0 {
                ReleaseDC(hwnd, dc);
            }
            LRESULT(1)
        }
        // Windows is shutting down: something typed may not be saved yet.
        WM_ENDSESSION => {
            save(edit);
            LRESULT(0)
        }
        WM_CLOSE => {
            // Closing only hides it: the text stays.
            save(edit);
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_never_emptied_by_accident() {
        let dir = std::env::temp_dir().join(format!("kyse-nota-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notas.txt");
        assert_eq!(read(&path).unwrap(), "", "aún no hay nota");
        kyse_core::paths::write_atomic(&path, "comprar café").unwrap();
        assert_eq!(read(&path).unwrap(), "comprar café");
        // Saved with another encoding: the accent is lost, not the note.
        std::fs::write(&path, b"comprar caf\xe9").unwrap();
        assert!(read(&path).unwrap().starts_with("comprar caf"));
        // It can't be read (here, because it is a folder): that is an error, not an
        // empty note.
        assert!(read(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
