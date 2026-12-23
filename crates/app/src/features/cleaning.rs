//! Modo limpieza: pantalla negra (se ven mejor las marcas) y teclado y ratón
//! bloqueados por los ganchos durante un rato. Se sale solo al acabar el
//! tiempo o manteniendo los dos Ctrl.

use std::cell::Cell;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect, SelectObject,
    SetBkMode, SetTextColor, DT_CENTER, DT_NOPREFIX, DT_WORDBREAK, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics, KillTimer, SetCursor, SetTimer, SM_CXSCREEN,
    SM_CYSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WM_PAINT, WM_SETCURSOR, WM_TIMER,
};

use super::overlay;

thread_local! {
    static ENDS: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub struct Cleaning {
    hwnd: HWND,
    ends: Instant,
}

impl Cleaning {
    pub fn start(seconds: u32) -> Option<Self> {
        let ends = Instant::now() + Duration::from_secs(seconds as u64);
        ENDS.with(|e| e.set(Some(ends)));
        let hwnd = overlay::create(w!("Kyse.Cleaning"), Some(wndproc))?;
        unsafe {
            SetTimer(hwnd, 1, 500, None);
        }
        overlay::show(hwnd);
        Some(Self { hwnd, ends })
    }

    pub fn finished(&self) -> bool {
        Instant::now() >= self.ends
    }
}

impl Drop for Cleaning {
    fn drop(&mut self) {
        ENDS.with(|e| e.set(None));
        unsafe {
            let _ = KillTimer(self.hwnd, 1);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            // Sin puntero: la pantalla queda toda negra.
            SetCursor(None);
            LRESULT(1)
        }
        WM_TIMER => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let black = CreateSolidBrush(COLORREF(0));
            FillRect(dc, &client, black);
            let _ = DeleteObject(black);
            let left = ENDS.with(Cell::get).map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1).unwrap_or(0);
            // Texto en el centro del monitor principal, discreto.
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (cx, cy) = (-vx + GetSystemMetrics(SM_CXSCREEN) / 2, -vy + GetSystemMetrics(SM_CYSCREEN) / 2);
            let font = overlay::font(26, 400);
            let old = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x0060_6060));
            let text = tf!(
                "Modo limpieza: teclado y ratón bloqueados.\nQuedan {left} s. Para salir antes, mantén pulsados los dos Ctrl."
            );
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut r = RECT { left: cx - 420, top: cy - 40, right: cx + 420, bottom: cy + 60 };
            DrawTextW(dc, &mut wide, &mut r, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old);
            let _ = DeleteObject(font);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
