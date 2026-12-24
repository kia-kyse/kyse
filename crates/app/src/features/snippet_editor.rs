//! The window where an abbreviation of the text expansion is written: what is
//! typed and the text that replaces it, which can have several lines. Enter in
//! the first box, Ctrl+Enter or the button save it; Esc closes it.

use std::cell::RefCell;

use anyhow::Result;
use kyse_core::Snippet;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, GetMonitorInfoW, MonitorFromPoint, SetBkColor, SetTextColor, HBRUSH, HDC, HFONT, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{SetWindowTheme, EM_SETCUEBANNER};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetDlgItem, GetNextDlgTabItem, GetWindowTextLengthW,
    GetWindowTextW, IsChild, LoadCursorW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, HMENU, IDC_ARROW, MSG, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use super::overlay;

const EM_SETSEL: u32 = 0x00B1;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const EN_CHANGE: u32 = 0x0300;

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0);
const EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0);

// The controls, by their number.
const TRIGGER_LABEL: i32 = 10;
const TRIGGER: i32 = 11;
const TEXT_LABEL: i32 = 12;
const TEXT: i32 = 13;
const HINT: i32 = 14;
const SAVE: i32 = 15;
const CANCEL: i32 = 16;
/// Where each one goes, at 100 %: left, top, width and height.
const PLACES: [(i32, [i32; 4]); 7] = [
    (TRIGGER_LABEL, [20, 16, 420, 20]),
    (TRIGGER, [20, 40, 420, 28]),
    (TEXT_LABEL, [20, 82, 420, 20]),
    (TEXT, [20, 106, 420, 128]),
    (HINT, [20, 242, 420, 38]),
    (SAVE, [228, 290, 102, 32]),
    (CANCEL, [338, 290, 102, 32]),
];
const SIZE: (i32, i32) = (460, 338);

/// Background, text, secondary text and error (0xBBGGRR).
struct Colors {
    back: COLORREF,
    text: COLORREF,
    soft: COLORREF,
    error: COLORREF,
}

const DARK: Colors = Colors { back: COLORREF(0x20_20_20), text: COLORREF(0xF0_F0_F0), soft: COLORREF(0xB0_B0_B0), error: COLORREF(0x8C_99_FF) };
const LIGHT: Colors = Colors { back: COLORREF(0xFB_FB_FB), text: COLORREF(0x1A_1A_1A), soft: COLORREF(0x60_60_60), error: COLORREF(0x1C_2B_C4) };

struct Editor {
    hwnd: HWND,
    others: Vec<Snippet>,
    save: Box<dyn Fn(Snippet)>,
    colors: &'static Colors,
    brush: HBRUSH,
    font: HFONT,
    /// The line at the bottom says what is wrong, not the hint.
    failed: bool,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

fn current() -> Option<HWND> {
    EDITOR.with_borrow(|e| e.as_ref().map(|e| e.hwnd))
}

fn hint() -> &'static str {
    t!("{date} and {time} are replaced with today's date and the time. The text can have several lines.")
}

/// Opens it empty or with `old`. `others` are the rest of the abbreviations, to
/// warn if they clash; `save` receives the new one.
pub fn open(old: Option<Snippet>, others: Vec<Snippet>, dark: bool, save: Box<dyn Fn(Snippet)>) -> Result<()> {
    if let Some(hwnd) = current() {
        // What was being written belongs to another row.
        unsafe { DestroyWindow(hwnd)? };
    }
    let title = if old.is_some() { t!("Edit the abbreviation") } else { t!("New abbreviation") };
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("Kyse.Snippet");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);

        // In the middle of the screen the mouse is on.
        let mut mouse = POINT::default();
        let _ = GetCursorPos(&mut mouse);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = info.rcWork;
        let hwnd = CreateWindowExW(EX_STYLE, class, &HSTRING::from(title), STYLE, work.left, work.top, 100, 100, None, None, instance, None)?;

        let colors = if dark { &DARK } else { &LIGHT };
        let editor = Editor { hwnd, others, save, colors, brush: CreateSolidBrush(colors.back), font: HFONT::default(), failed: false };
        EDITOR.set(Some(editor));
        let made = fill(hwnd, instance.into(), old.unwrap_or(Snippet { trigger: String::new(), text: String::new() }), dark);
        if let Err(err) = made {
            let _ = DestroyWindow(hwnd);
            return Err(err.into());
        }
        let size = frame_size(GetDpiForWindow(hwnd).max(96));
        let (x, y) = ((work.left + work.right - size.0) / 2, (work.top + work.bottom - size.1) / 2);
        let _ = SetWindowPos(hwnd, None, x, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        arrange(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if let Ok(trigger) = GetDlgItem(hwnd, TRIGGER) {
            let _ = SetFocus(trigger);
            SendMessageW(trigger, EM_SETSEL, WPARAM(0), LPARAM(-1));
        }
    }
    Ok(())
}

/// Creates the controls.
unsafe fn fill(hwnd: HWND, instance: windows::Win32::Foundation::HINSTANCE, old: Snippet, dark: bool) -> windows::core::Result<()> {
    let value = BOOL::from(dark);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&value as *const BOOL).cast(), 4);
    let make = |id: i32, class: PCWSTR, text: &str, style: u32, edge: bool| -> windows::core::Result<HWND> {
        let ex = if edge { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) };
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
        let control = CreateWindowExW(ex, class, &HSTRING::from(text), style, 0, 0, 0, 0, hwnd, HMENU(id as usize as *mut _), instance, None)?;
        let theme = match (dark, edge) {
            (false, _) => w!("Explorer"),
            // The one with the dark border.
            (true, true) if style.0 & WS_VSCROLL.0 == 0 => w!("DarkMode_CFD"),
            (true, _) => w!("DarkMode_Explorer"),
        };
        let _ = SetWindowTheme(control, theme, None);
        Ok(control)
    };
    let tab = WS_TABSTOP.0;
    let lines = |text: &str| text.replace("\r\n", "\n").replace('\n', "\r\n");
    make(TRIGGER_LABEL, w!("STATIC"), t!("What you type"), 0, false)?;
    let trigger = make(TRIGGER, w!("EDIT"), &old.trigger, tab | ES_AUTOHSCROLL as u32, true)?;
    make(TEXT_LABEL, w!("STATIC"), t!("The text that replaces it"), 0, false)?;
    let text = make(TEXT, w!("EDIT"), &lines(&old.text), tab | WS_VSCROLL.0 | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32, true)?;
    make(HINT, w!("STATIC"), hint(), 0, false)?;
    make(SAVE, w!("BUTTON"), t!("Save"), tab | BS_DEFPUSHBUTTON as u32, false)?;
    make(CANCEL, w!("BUTTON"), t!("Cancel"), tab | BS_PUSHBUTTON as u32, false)?;
    let example = HSTRING::from(";mail");
    SendMessageW(trigger, EM_SETCUEBANNER, WPARAM(1), LPARAM(example.as_ptr() as isize));
    SendMessageW(trigger, EM_SETLIMITTEXT, WPARAM(Snippet::TRIGGER_MAX), LPARAM(0));
    SendMessageW(text, EM_SETLIMITTEXT, WPARAM(0), LPARAM(0));
    Ok(())
}

/// The whole window, with its title bar, at that scale.
fn frame_size(dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: SIZE.0 * dpi as i32 / 96, bottom: SIZE.1 * dpi as i32 / 96 };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, STYLE, false, EX_STYLE, dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}

/// Puts each control in its place, with letters of the size of the screen.
unsafe fn arrange(hwnd: HWND) {
    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
    let font = overlay::font(14 * dpi / 96, 400);
    for (id, place) in PLACES {
        let Ok(control) = GetDlgItem(hwnd, id) else { continue };
        let [x, y, w, h] = place.map(|v| v * dpi / 96);
        let _ = SetWindowPos(control, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        SendMessageW(control, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
    let old = EDITOR.with_borrow_mut(|e| e.as_mut().map(|e| std::mem::replace(&mut e.font, font)));
    if let Some(old) = old.filter(|f| !f.is_invalid()) {
        let _ = DeleteObject(old);
    }
}

fn read(hwnd: HWND, id: i32) -> String {
    unsafe {
        let Ok(control) = GetDlgItem(hwnd, id) else { return String::new() };
        let mut buf = vec![0u16; GetWindowTextLengthW(control) as usize + 1];
        let n = GetWindowTextW(control, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize]).replace("\r\n", "\n")
    }
}

/// Changes the line at the bottom: the hint, or what is wrong.
fn say(hwnd: HWND, problem: Option<&str>) {
    let changed = EDITOR.with_borrow_mut(|e| e.as_mut().is_some_and(|e| std::mem::replace(&mut e.failed, problem.is_some()) || problem.is_some()));
    if changed {
        unsafe {
            if let Ok(line) = GetDlgItem(hwnd, HINT) {
                let _ = SetWindowTextW(line, &HSTRING::from(problem.unwrap_or(hint())));
            }
        }
    }
}

fn save(hwnd: HWND) {
    let new = Snippet { trigger: read(hwnd, TRIGGER), text: read(hwnd, TEXT) };
    let problem = EDITOR.with_borrow(|e| e.as_ref().and_then(|e| new.problem(&e.others)));
    if let Some(problem) = problem {
        say(hwnd, Some(&problem));
        let wrong = if new.text.is_empty() && !new.trigger.trim().is_empty() { TEXT } else { TRIGGER };
        unsafe {
            if let Ok(control) = GetDlgItem(hwnd, wrong) {
                let _ = SetFocus(control);
            }
        }
        return;
    }
    EDITOR.with_borrow(|e| {
        if let Some(e) = e {
            (e.save)(new);
        }
    });
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// The keys of the window before they are translated: a normal window doesn't
/// have those of a dialog.
pub fn pre_translate(msg: &MSG) -> bool {
    let Some(hwnd) = current() else { return false };
    if msg.message != WM_KEYDOWN || !unsafe { IsChild(hwnd, msg.hwnd) }.as_bool() {
        return false;
    }
    unsafe {
        let held = |key: u16| GetKeyState(key as i32) < 0;
        let on = |id: i32| GetDlgItem(hwnd, id).is_ok_and(|c| c == msg.hwnd);
        let key = msg.wParam.0 as u16;
        if key == VK_ESCAPE.0 || key == VK_RETURN.0 && on(CANCEL) {
            let _ = DestroyWindow(hwnd);
        } else if key == VK_RETURN.0 && (!on(TEXT) || held(VK_CONTROL.0)) {
            save(hwnd);
        } else if key == VK_TAB.0 && !held(VK_CONTROL.0) {
            if let Ok(next) = GetNextDlgTabItem(hwnd, msg.hwnd, held(VK_SHIFT.0)) {
                let _ = SetFocus(next);
            }
        } else if key == b'A' as u16 && held(VK_CONTROL.0) && (on(TEXT) || on(TRIGGER)) {
            SendMessageW(msg.hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
        } else {
            return false;
        }
    }
    true
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32);
            match id {
                SAVE if code == 0 => save(hwnd),
                CANCEL if code == 0 => {
                    let _ = DestroyWindow(hwnd);
                }
                TRIGGER | TEXT if code == EN_CHANGE => say(hwnd, None),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let dc = HDC(wparam.0 as *mut _);
            let is_hint = GetDlgItem(hwnd, HINT).is_ok_and(|c| c.0 as isize == lparam.0);
            EDITOR.with_borrow(|e| {
                let Some(e) = e else { return LRESULT(0) };
                let color = match (is_hint, e.failed) {
                    (true, true) => e.colors.error,
                    (true, false) => e.colors.soft,
                    _ => e.colors.text,
                };
                SetTextColor(dc, color);
                SetBkColor(dc, e.colors.back);
                LRESULT(e.brush.0 as isize)
            })
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            EDITOR.with_borrow(|e| {
                if let Some(e) = e {
                    FillRect(HDC(wparam.0 as *mut _), &r, e.brush);
                }
            });
            LRESULT(1)
        }
        WM_DPICHANGED => {
            let to = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE);
            arrange(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(e) = EDITOR.take() {
                let _ = DeleteObject(e.brush);
                let _ = DeleteObject(e.font);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn writes_checks_and_saves() {
        let saved: Rc<RefCell<Vec<Snippet>>> = Rc::default();
        let snippet = |trigger: &str, text: &str| Snippet { trigger: trigger.into(), text: text.into() };
        let start = |old: Option<Snippet>| {
            let saved = saved.clone();
            open(old, vec![snippet(";date", "{date}")], true, Box::new(move |s| saved.borrow_mut().push(s))).unwrap();
            current().unwrap()
        };
        let write = |hwnd: HWND, id: i32, text: &str| unsafe { SetWindowTextW(GetDlgItem(hwnd, id).unwrap(), &HSTRING::from(text)).unwrap() };

        // Several lines come back as they were.
        let hwnd = start(Some(snippet(";sign", "Regards,\nKia")));
        save(hwnd);
        assert_eq!(saved.borrow_mut().pop(), Some(snippet(";sign", "Regards,\nKia")));
        assert!(current().is_none(), "it closes when it is saved");

        // With a problem it stays open and says so, until something is typed.
        let hwnd = start(None);
        write(hwnd, TRIGGER, ";date");
        write(hwnd, TEXT, "today");
        save(hwnd);
        assert!(saved.borrow().is_empty() && current().is_some());
        assert_ne!(read(hwnd, HINT), hint());
        write(hwnd, TRIGGER, ";today");
        assert_eq!(read(hwnd, HINT), hint());
        // Opening another one closes it without saving.
        let second = start(None);
        assert_eq!(current(), Some(second));
        unsafe { DestroyWindow(second).unwrap() };
        assert!(saved.borrow().is_empty());
    }
}
