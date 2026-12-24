//! Pinned captures: an area of the screen that stays floating on top of
//! everything. It is dragged from any point; the wheel makes it bigger or
//! smaller (with Ctrl, more or less transparent), a double click or Esc close
//! it and the right button opens its menu.

use std::cell::{Cell, RefCell};

use anyhow::Result;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FrameRect, InvalidateRect, SetBrushOrgEx, SetStretchBltMode, StretchDIBits,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetClientRect, GetWindowRect, LoadCursorW,
    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TrackPopupMenu, CS_DBLCLKS, HTCAPTION,
    IDC_SIZEALL, LWA_ALPHA, MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNOACTIVATE, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCRBUTTONUP, WM_PAINT, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::capture_editor::Done;

/// How much each notch of the wheel grows or shrinks it.
const STEP: f32 = 1.1;
const ALPHA_STEP: i32 = 20;
const ALPHA_MIN: i32 = 60;
/// Sizes it moves between, relative to the original.
const ZOOM: (f32, f32) = (0.2, 6.0);
/// Never smaller than this: it couldn't be grabbed.
const MIN_SIDE: f32 = 24.0;

struct PinnedShot {
    hwnd: isize,
    /// Opaque BGRA, top-down.
    pixels: Vec<u8>,
    w: u32,
    h: u32,
    zoom: f32,
    alpha: i32,
    accent: u32,
}

thread_local! {
    static SHOTS: RefCell<Vec<PinnedShot>> = const { RefCell::new(Vec::new()) };
    /// Dark mode and accent color (0xRRGGBB) for the editor.
    static LOOK: Cell<(bool, u32)> = const { Cell::new((true, 0)) };
}

fn with<R>(hwnd: HWND, f: impl FnOnce(&mut PinnedShot) -> R) -> Option<R> {
    SHOTS.with(|c| c.borrow_mut().iter_mut().find(|s| s.hwnd == hwnd.0 as isize).map(f))
}

/// Leaves the pixels floating at `at` (screen coordinates).
pub fn open(pixels: Vec<u8>, w: u32, h: u32, at: POINT, dark: bool, accent_rgb: u32) -> Result<()> {
    LOOK.set((dark, accent_rgb));
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("Kyse.PinnedShot");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class,
            &HSTRING::from(t!("Pinned capture")),
            WS_POPUP,
            at.x,
            at.y,
            w as i32,
            h as i32,
            None,
            None,
            instance,
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        // GDI writes colors backwards (0xBBGGRR).
        let accent = accent_rgb.swap_bytes() >> 8;
        SHOTS.with(|c| c.borrow_mut().push(PinnedShot { hwnd: hwnd.0 as isize, pixels, w, h, zoom: 1.0, alpha: 255, accent }));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

/// Closes all of them (when the feature is removed).
pub fn close_all() {
    let all: Vec<isize> = SHOTS.with(|c| c.borrow().iter().map(|s| s.hwnd).collect());
    for hwnd in all {
        unsafe {
            let _ = DestroyWindow(HWND(hwnd as _));
        }
    }
}

/// The next size when turning the wheel.
fn zoomed(zoom: f32, notches: f32, w: u32, h: u32) -> f32 {
    let least = (MIN_SIDE / w.min(h).max(1) as f32).max(ZOOM.0).min(1.0);
    (zoom * STEP.powf(notches)).clamp(least, ZOOM.1)
}

/// Changes the size keeping the point `keep` of the screen still.
unsafe fn resize(hwnd: HWND, keep: POINT, to: impl Fn(&PinnedShot) -> f32) {
    let Some((w, h)) = with(hwnd, |s| {
        s.zoom = to(s);
        ((s.w as f32 * s.zoom).round() as i32, (s.h as f32 * s.zoom).round() as i32)
    }) else {
        return;
    };
    let mut r = RECT::default();
    let _ = GetWindowRect(hwnd, &mut r);
    let ratio = w as f32 / (r.right - r.left).max(1) as f32;
    let x = keep.x - ((keep.x - r.left) as f32 * ratio).round() as i32;
    let y = keep.y - ((keep.y - r.top) as f32 * ratio).round() as i32;
    let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    with(hwnd, |s| {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: s.w as i32,
                biHeight: -(s.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        let bits = Some(s.pixels.as_ptr().cast());
        StretchDIBits(dc, 0, 0, client.right, client.bottom, 0, 0, s.w as i32, s.h as i32, bits, &info, DIB_RGB_COLORS, SRCCOPY);
        let brush = CreateSolidBrush(COLORREF(s.accent));
        FrameRect(dc, &client, brush);
        let _ = DeleteObject(brush);
    });
    let _ = EndPaint(hwnd, &ps);
}

/// Opens the editor; when it is saved, the pinned one changes.
fn edit(hwnd: HWND) {
    let Some((pixels, w, h)) = with(hwnd, |s| (s.pixels.clone(), s.w, s.h)) else { return };
    let (dark, accent) = LOOK.get();
    let done = move |done| match done {
        Done::Save(pixels, w, h) => {
            let there = with(hwnd, |s| (s.pixels, s.w, s.h) = (pixels, w, h)).is_some();
            if there {
                unsafe {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut r);
                    resize(hwnd, POINT { x: r.left, y: r.top }, |s| s.zoom);
                }
            }
        }
        Done::Copy(pixels, w, h) => {
            if let Err(err) = super::clipboard_image::write_pixels(pixels, w, h) {
                tracing::warn!("pinned capture: {err}");
            }
        }
    };
    if let Err(err) = super::capture_editor::open(pixels, w, h, dark, accent, Box::new(done)) {
        tracing::warn!("edit the pinned capture: {err:#}");
    }
}

const COPY: usize = 1;
const SAVE: usize = 2;
const ORIGINAL: usize = 3;
const CLOSE: usize = 4;
const EDIT: usize = 5;

unsafe fn menu(hwnd: HWND, at: POINT) {
    let Ok(menu) = CreatePopupMenu() else { return };
    for (id, label) in [(EDIT, t!("Edit")), (COPY, t!("Copy")), (SAVE, t!("Save to Kyse Captures")), (ORIGINAL, t!("Original size"))] {
        let _ = AppendMenuW(menu, MF_STRING, id, &HSTRING::from(label));
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, CLOSE, &HSTRING::from(t!("Close")));
    let _ = SetForegroundWindow(hwnd);
    let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
    let image = || with(hwnd, |s| (s.pixels.clone(), s.w, s.h));
    let result = match chosen.0 as usize {
        COPY => image().map(|(pixels, w, h)| super::clipboard_image::write_pixels(pixels, w, h).map_err(anyhow::Error::from)),
        SAVE => image().map(|(pixels, w, h)| super::capture::save(&pixels, w, h).map(|_| ())),
        EDIT => {
            edit(hwnd);
            None
        }
        ORIGINAL => {
            resize(hwnd, at, |_| 1.0);
            None
        }
        CLOSE => {
            let _ = DestroyWindow(hwnd);
            None
        }
        _ => None,
    };
    if let Some(Err(err)) = result {
        tracing::warn!("pinned capture: {err:#}");
    }
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // All of it can be grabbed as if it were the title bar.
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_NCLBUTTONDBLCLK => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_NCRBUTTONUP => {
            menu(hwnd, point(lparam));
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            const MK_CONTROL: usize = 8;
            let notches = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            if wparam.0 & MK_CONTROL != 0 {
                let alpha = with(hwnd, |s| {
                    s.alpha = (s.alpha + (notches * ALPHA_STEP as f32) as i32).clamp(ALPHA_MIN, 255);
                    s.alpha
                });
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha.unwrap_or(255) as u8, LWA_ALPHA);
            } else {
                resize(hwnd, point(lparam), |s| zoomed(s.zoom, notches, s.w, s.h));
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SHOTS.with(|c| c.borrow_mut().retain(|s| s.hwnd != hwnd.0 as isize));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_never_makes_it_vanish_or_explode() {
        assert!((zoomed(1.0, 1.0, 400, 300) - 1.1).abs() < 0.001);
        assert_eq!(zoomed(1.0, 99.0, 400, 300), ZOOM.1);
        assert_eq!(zoomed(1.0, -99.0, 400, 300), ZOOM.0);
        // A thin strip: it stays grabbable, and a tiny one doesn't shrink.
        assert_eq!(zoomed(1.0, -99.0, 800, 48), 0.5);
        assert_eq!(zoomed(1.0, -99.0, 10, 10), 1.0);
    }

    #[test]
    fn opens_and_closes() {
        open(vec![200; 40 * 30 * 4], 40, 30, POINT { x: -9000, y: -9000 }, true, 0x3366CC).unwrap();
        assert_eq!(SHOTS.with(|c| c.borrow().len()), 1);
        assert_eq!(SHOTS.with(|c| c.borrow()[0].accent), 0xCC6633);
        close_all();
        assert_eq!(SHOTS.with(|c| c.borrow().len()), 0);
    }
}
