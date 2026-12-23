//! Barra de acentos rápidos: las variantes de la letra que se mantiene
//! pulsada, con la elegida marcada. No roba el foco a la app donde se escribe.

use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, InvalidateRect,
    MonitorFromPoint, SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_SINGLELINE, DT_VCENTER, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, RegisterClassW, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use super::overlay;

const BG: COLORREF = COLORREF(0x0020_2020);
/// Azul de Windows (#0078D4) en BGR.
const SELECTED: COLORREF = COLORREF(0x00D4_7800);
const WHITE: COLORREF = COLORREF(0x00FF_FFFF);

struct Bar {
    hwnd: HWND,
    choices: Vec<char>,
    selected: usize,
    scale: f32,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

fn cell(scale: f32) -> (i32, i32, i32) {
    ((44.0 * scale) as i32, (52.0 * scale) as i32, (6.0 * scale) as i32)
}

/// Muestra (o actualiza) la barra arriba, en el monitor del puntero.
pub fn show(choices: Vec<char>, selected: usize) {
    let scale = unsafe { GetDpiForSystem() as f32 / 96.0 };
    let exists = BAR.with(|b| b.borrow().is_some());
    if !exists {
        let Some(hwnd) = (unsafe { create() }) else { return };
        BAR.with(|b| *b.borrow_mut() = Some(Bar { hwnd, choices: Vec::new(), selected: 0, scale }));
    }
    BAR.with(|b| {
        let mut b = b.borrow_mut();
        let Some(bar) = b.as_mut() else { return };
        let resized = bar.choices.len() != choices.len();
        bar.choices = choices;
        bar.selected = selected;
        bar.scale = scale;
        let (w, h, pad) = cell(scale);
        let width = w * bar.choices.len() as i32 + pad * 2;
        let height = h + pad * 2;
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let m = info.rcWork;
            let x = (m.left + m.right) / 2 - width / 2;
            let y = m.top + (96.0 * scale) as i32;
            let _ = SetWindowPos(bar.hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(bar.hwnd, None, resized);
        }
    });
}

pub fn hide() {
    BAR.with(|b| {
        if let Some(bar) = b.borrow().as_ref() {
            unsafe {
                let _ = ShowWindow(bar.hwnd, SW_HIDE);
            }
        }
    });
}

unsafe fn create() -> Option<HWND> {
    let instance = GetModuleHandleW(None).ok()?;
    let class = w!("Kyse.AccentBar");
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        w!("Kyse"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        None,
        None,
        instance,
        None,
    )
    .ok()?;
    let round = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
    Some(hwnd)
}

unsafe fn fill(dc: windows::Win32::Graphics::Gdi::HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != WM_PAINT {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    BAR.with(|b| {
        let b = b.borrow();
        let Some(bar) = b.as_ref() else { return };
        let (w, h, pad) = cell(bar.scale);
        let width = w * bar.choices.len() as i32 + pad * 2;
        fill(dc, RECT { left: 0, top: 0, right: width, bottom: h + pad * 2 }, BG);
        let font = overlay::font((26.0 * bar.scale) as i32, 400);
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, WHITE);
        for (i, c) in bar.choices.iter().enumerate() {
            let left = pad + w * i as i32;
            let mut r = RECT { left, top: pad, right: left + w, bottom: pad + h };
            if i == bar.selected {
                fill(dc, RECT { left: r.left + 2, top: r.top + 2, right: r.right - 2, bottom: r.bottom - 2 }, SELECTED);
            }
            let mut text: Vec<u16> = c.to_string().encode_utf16().collect();
            DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font);
    });
    let _ = EndPaint(hwnd, &ps);
    LRESULT(0)
}
