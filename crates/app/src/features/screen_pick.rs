//! Frozen screen to choose something on it with the mouse:
//! - copy the text of an area (Windows OCR),
//! - take the color of a point,
//! - measure gaps and areas in pixels,
//! - mark the part of a window to crop and pin.
//!
//! Esc or right-click cancel.

use std::cell::RefCell;
use std::sync::mpsc::Sender;

use anyhow::{anyhow, Context, Result};
use windows::core::{w, PCWSTR};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GetDC, InvalidateRect, ReleaseDC, SelectObject,
    SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, COLORONCOLOR,
    DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetSystemMetrics, LoadCursorW, PostThreadMessageW, SetCursor, IDC_CROSS,
    SM_CXSCREEN, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
};

use super::overlay;

/// What is chosen on the frozen screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Text,
    Color,
    Ruler,
    /// A part of the window `target` (its HWND).
    Crop { target: isize },
    /// An area to save as an image.
    Capture,
    /// An area to leave floating.
    Pin,
    /// An area whose text the island will watch.
    Watch,
}

/// What the app is told at the end.
pub enum Picked {
    Text(Result<String>),
    /// Color in 0xRRGGBB.
    Color(u32),
    /// Measured width and height, in pixels.
    Measure(i32, i32),
    /// Chosen area, in screen coordinates.
    Region { target: isize, rect: RECT },
    /// BGRA pixels of the captured area, with its width and height.
    Capture(Vec<u8>, u32, u32),
    /// The same, and where it was on the screen.
    Pin(Vec<u8>, u32, u32, POINT),
    /// Area to watch, in screen coordinates.
    Watch(RECT),
}

const WHITE: COLORREF = COLORREF(0x00FF_FFFF);
const PANEL: COLORREF = COLORREF(0x0020_2020);
/// Ruler lines: cyan.
const RULER: COLORREF = COLORREF(0x00FF_C800);
/// Color picker magnifier: 9×9 pixels at 13 px each.
const LOUPE_SRC: i32 = 9;
const LOUPE_CELL: i32 = 13;
const LOUPE: i32 = LOUPE_SRC * LOUPE_CELL;
const LOUPE_LABEL: i32 = 36;
/// Two colors count as the same if no channel changes by more than this.
const RULER_TOLERANCE: i32 = 12;

struct Image {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Image {
    /// 32-bit top-down bitmap, with its DC.
    fn new(screen: HDC, w: i32, h: i32) -> Option<Self> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(screen);
            let old = SelectObject(dc, bitmap);
            Some(Self { dc, bitmap, old, bits: bits.cast() })
        }
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

struct State {
    hwnd: HWND,
    mode: Mode,
    /// Corner of the virtual screen (the window's coordinates start there).
    origin: POINT,
    w: i32,
    h: i32,
    bright: Image,
    /// Darkened copy, for the areas: what isn't chosen looks dimmed.
    dark: Option<Image>,
    /// Where it is painted before copying to the window (no flicker).
    back: (HDC, HBITMAP, HGDIOBJ),
    start: Option<POINT>,
    current: POINT,
    /// The mouse has already moved over the window (before that the magnifier isn't
    /// drawn).
    moved: bool,
    /// What the magnifier takes up now (to repaint only that).
    loupe: RECT,
    tx: Sender<Picked>,
    wake: (u32, u32),
}

impl Drop for State {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.back.0, self.back.2);
            let _ = DeleteObject(self.back.1);
            let _ = DeleteDC(self.back.0);
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Is the frozen screen open?
pub fn active() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

/// Freezes the screen and lets you choose according to `mode`. The result
/// arrives through `tx` and wakes the main loop with the message `wake` (thread
/// `main_thread`).
pub fn start(mode: Mode, tx: Sender<Picked>, main_thread: u32, wake: u32) {
    if active() {
        return;
    }
    let fail = |tx: &Sender<Picked>, text: &str| {
        let _ = tx.send(Picked::Text(Err(anyhow!(text.to_string()))));
        unsafe {
            let _ = PostThreadMessageW(main_thread, wake, WPARAM(0), LPARAM(0));
        }
    };
    let r = overlay::virtual_screen();
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let zones = matches!(mode, Mode::Text | Mode::Crop { .. } | Mode::Capture | Mode::Pin | Mode::Watch);
    unsafe {
        let screen = GetDC(None);
        let Some(bright) = Image::new(screen, w, h) else {
            ReleaseDC(None, screen);
            return fail(&tx, t!("Couldn't capture the screen"));
        };
        let _ = BitBlt(bright.dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
        let dark = if zones { Image::new(screen, w, h) } else { None };
        let back_dc = CreateCompatibleDC(screen);
        let back_bitmap = CreateCompatibleBitmap(screen, w, h);
        ReleaseDC(None, screen);
        if let Some(dark) = &dark {
            let len = (w * h * 4) as usize;
            let (src, dst) = (std::slice::from_raw_parts(bright.bits, len), std::slice::from_raw_parts_mut(dark.bits, len));
            for (d, s) in dst.iter_mut().zip(src) {
                *d = (*s as u16 * 45 / 100) as u8;
            }
        }
        let back_old = SelectObject(back_dc, back_bitmap);
        let class: PCWSTR = w!("Kyse.ScreenPick");
        let Some(hwnd) = overlay::create(class, Some(wndproc)) else {
            SelectObject(back_dc, back_old);
            let _ = DeleteObject(back_bitmap);
            let _ = DeleteDC(back_dc);
            return fail(&tx, t!("Couldn't open the frozen screen"));
        };
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                hwnd,
                mode,
                origin: POINT { x: r.left, y: r.top },
                w,
                h,
                bright,
                dark,
                back: (back_dc, back_bitmap, back_old),
                start: None,
                current: POINT::default(),
                moved: false,
                loupe: RECT::default(),
                tx,
                wake: (main_thread, wake),
            })
        });
        overlay::show(hwnd);
    }
}

fn selection(s: &State) -> Option<RECT> {
    let a = s.start?;
    let b = s.current;
    Some(RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) })
}

/// A real area, not a click with a tremor.
fn big(r: &RECT) -> bool {
    r.right - r.left >= 6 && r.bottom - r.top >= 6
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 }
}

/// Color of the pixel (0xRRGGBB) in the capture.
fn pixel(s: &State, x: i32, y: i32) -> u32 {
    let (x, y) = (x.clamp(0, s.w - 1), y.clamp(0, s.h - 1));
    let i = ((y * s.w + x) * 4) as usize;
    let px = unsafe { std::slice::from_raw_parts(s.bright.bits.add(i), 3) };
    (px[2] as u32) << 16 | (px[1] as u32) << 8 | px[0] as u32
}

fn close(a: u32, b: u32) -> bool {
    (0..3).all(|k| (((a >> (k * 8)) & 0xFF) as i32 - ((b >> (k * 8)) & 0xFF) as i32).abs() <= RULER_TOLERANCE)
}

/// Gap of the same color around the point: left, right, top, bottom
/// (inclusive).
fn spacing(s: &State, x: i32, y: i32) -> (i32, i32, i32, i32) {
    let c = pixel(s, x, y);
    let (mut l, mut r, mut t, mut b) = (x, x, y, y);
    while l > 0 && close(pixel(s, l - 1, y), c) {
        l -= 1;
    }
    while r < s.w - 1 && close(pixel(s, r + 1, y), c) {
        r += 1;
    }
    while t > 0 && close(pixel(s, x, t - 1), c) {
        t -= 1;
    }
    while b < s.h - 1 && close(pixel(s, x, b + 1), c) {
        b += 1;
    }
    (l, r, t, b)
}

fn finish(outcome: Option<Picked>) {
    let Some(state) = STATE.with(|s| s.borrow_mut().take()) else { return };
    unsafe {
        let _ = ReleaseCapture();
        let _ = DestroyWindow(state.hwnd);
    }
    if let Some(outcome) = outcome {
        send(&state.tx, state.wake, outcome);
    }
}

fn send(tx: &Sender<Picked>, wake: (u32, u32), outcome: Picked) {
    let _ = tx.send(outcome);
    unsafe {
        let _ = PostThreadMessageW(wake.0, wake.1, WPARAM(0), LPARAM(0));
    }
}

fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

/// Where the magnifier goes: below and to the right of the pointer, or on the
/// other side if it doesn't fit.
fn loupe_rect(s: &State, p: POINT) -> RECT {
    let (w, h) = (LOUPE, LOUPE + LOUPE_LABEL);
    let x = if p.x + 24 + w <= s.w { p.x + 24 } else { p.x - 24 - w };
    let y = if p.y + 24 + h <= s.h { p.y + 24 } else { p.y - 24 - h };
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_CROSS).unwrap_or_default());
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let p = point(lparam);
            let color = STATE.with(|s| {
                let mut s = s.borrow_mut();
                let s = s.as_mut()?;
                if s.mode == Mode::Color {
                    return Some(pixel(s, p.x, p.y));
                }
                s.start = Some(p);
                s.current = p;
                None
            });
            match color {
                Some(color) => finish(Some(Picked::Color(color))),
                None => {
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                let Some(s) = s.as_mut() else { return };
                s.current = point(lparam);
                s.moved = true;
                match s.mode {
                    Mode::Color => {
                        let old = s.loupe;
                        s.loupe = loupe_rect(s, s.current);
                        let dirty = union(old, s.loupe);
                        let dirty = RECT { left: dirty.left - 4, top: dirty.top - 4, right: dirty.right + 4, bottom: dirty.bottom + 4 };
                        let _ = InvalidateRect(hwnd, Some(&dirty), false);
                    }
                    Mode::Ruler => {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    Mode::Text | Mode::Crop { .. } | Mode::Capture | Mode::Pin | Mode::Watch => {
                        if s.start.is_some() {
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            on_release(hwnd, point(lparam));
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            finish(None);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            finish(None);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| {
                if let Some(s) = s.borrow().as_ref() {
                    paint(s, dc, ps.rcPaint);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// The button was released: depending on the mode, it ends or starts again.
fn on_release(hwnd: HWND, p: POINT) {
    enum Next {
        Done(Picked),
        Ocr(Vec<u8>, u32, u32),
        Again,
    }
    let next = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        s.current = p;
        let r = selection(s)?;
        Some(match s.mode {
            Mode::Ruler if big(&r) => Next::Done(Picked::Measure(r.right - r.left, r.bottom - r.top)),
            Mode::Ruler => {
                let (l, r, t, b) = spacing(s, p.x, p.y);
                Next::Done(Picked::Measure(r - l + 1, b - t + 1))
            }
            Mode::Text if big(&r) => {
                let (pixels, w, h) = crop(s, r);
                Next::Ocr(pixels, w, h)
            }
            Mode::Capture if big(&r) => {
                let (pixels, w, h) = crop(s, r);
                Next::Done(Picked::Capture(pixels, w, h))
            }
            Mode::Pin if big(&r) => {
                let (pixels, w, h) = crop(s, r);
                let at = POINT { x: r.left.max(0) + s.origin.x, y: r.top.max(0) + s.origin.y };
                Next::Done(Picked::Pin(pixels, w, h, at))
            }
            Mode::Watch if big(&r) => {
                let (ox, oy) = (s.origin.x, s.origin.y);
                Next::Done(Picked::Watch(RECT { left: r.left + ox, top: r.top + oy, right: r.right + ox, bottom: r.bottom + oy }))
            }
            Mode::Crop { target } if big(&r) => {
                let (ox, oy) = (s.origin.x, s.origin.y);
                let rect = RECT { left: r.left + ox, top: r.top + oy, right: r.right + ox, bottom: r.bottom + oy };
                Next::Done(Picked::Region { target, rect })
            }
            _ => Next::Again,
        })
    });
    match next {
        Some(Next::Done(picked)) => finish(Some(picked)),
        Some(Next::Ocr(pixels, w, h)) => {
            let channel = STATE.with(|s| s.borrow().as_ref().map(|s| (s.tx.clone(), s.wake)));
            finish(None);
            if let Some((tx, wake)) = channel {
                std::thread::spawn(move || send(&tx, wake, Picked::Text(recognize(pixels, w, h))));
            }
        }
        // A click without dragging: start again.
        Some(Next::Again) => STATE.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                s.start = None;
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
        }),
        None => {}
    }
}

unsafe fn fill(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe fn frame(dc: HDC, r: RECT, color: COLORREF, width: i32) {
    let brush = CreateSolidBrush(color);
    for i in 0..width {
        let r = RECT { left: r.left + i, top: r.top + i, right: r.right - i, bottom: r.bottom - i };
        FrameRect(dc, &r, brush);
    }
    let _ = DeleteObject(brush);
}

/// White text centered over a dark box.
unsafe fn label(dc: HDC, mut r: RECT, text: &str, size: i32) {
    fill(dc, r, PANEL);
    let font = overlay::font(size, 400);
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, WHITE);
    let mut text: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old);
    let _ = DeleteObject(font);
}

/// Measurement box next to a point, without leaving the screen.
unsafe fn measure_label(s: &State, dc: HDC, near: POINT, text: &str) {
    let (w, h) = (150, 34);
    let x = if near.x + 16 + w <= s.w { near.x + 16 } else { near.x - 16 - w };
    let y = if near.y + 16 + h <= s.h { near.y + 16 } else { near.y - 16 - h };
    label(dc, RECT { left: x, top: y, right: x + w, bottom: y + h }, text, 18);
}

fn hint(mode: Mode) -> &'static str {
    match mode {
        Mode::Text => t!("Drag to choose the area. Esc cancels."),
        Mode::Color => t!("Click to copy the color. Esc cancels."),
        Mode::Ruler => t!("Point at a gap or drag an area; a click copies the size. Esc cancels."),
        Mode::Crop { .. } => t!("Mark the part of the window you want to pin. Esc cancels."),
        Mode::Capture => t!("Drag to choose the capture area. Esc cancels."),
        Mode::Pin => t!("Drag to choose the area that stays floating. Esc cancels."),
        Mode::Watch => t!("Mark the area you want to watch. Esc cancels."),
    }
}

unsafe fn paint(s: &State, dc: HDC, dirty: RECT) {
    let back = s.back.0;
    let (dw, dh) = (dirty.right - dirty.left, dirty.bottom - dirty.top);
    let base = s.dark.as_ref().unwrap_or(&s.bright);
    let _ = BitBlt(back, dirty.left, dirty.top, dw, dh, base.dc, dirty.left, dirty.top, SRCCOPY);
    let sel = selection(s).filter(|r| s.start.is_some() && (big(r) || s.mode != Mode::Ruler));
    let mut show_hint = true;
    match s.mode {
        Mode::Text | Mode::Crop { .. } | Mode::Capture | Mode::Pin | Mode::Watch => {
            if let Some(r) = sel {
                let _ = BitBlt(back, r.left, r.top, r.right - r.left, r.bottom - r.top, s.bright.dc, r.left, r.top, SRCCOPY);
                frame(back, r, WHITE, 2);
                show_hint = false;
            }
        }
        Mode::Color if s.moved => {
            let p = s.current;
            let r = loupe_rect(s, p);
            SetStretchBltMode(back, COLORONCOLOR);
            let half = LOUPE_SRC / 2;
            let _ = StretchBlt(back, r.left, r.top, LOUPE, LOUPE, s.bright.dc, p.x - half, p.y - half, LOUPE_SRC, LOUPE_SRC, SRCCOPY);
            // The chosen pixel, in the center.
            let c = RECT { left: r.left + half * LOUPE_CELL, top: r.top + half * LOUPE_CELL, right: 0, bottom: 0 };
            let c = RECT { right: c.left + LOUPE_CELL, bottom: c.top + LOUPE_CELL, ..c };
            frame(back, RECT { left: c.left - 1, top: c.top - 1, right: c.right + 1, bottom: c.bottom + 1 }, COLORREF(0), 1);
            frame(back, c, WHITE, 1);
            frame(back, RECT { bottom: r.top + LOUPE, ..r }, WHITE, 2);
            let color = pixel(s, p.x, p.y);
            let text_box = RECT { top: r.top + LOUPE, ..r };
            label(back, text_box, &format!("     #{color:06X}"), 18);
            let swatch = RECT { left: text_box.left + 8, top: text_box.top + 8, right: text_box.left + 28, bottom: text_box.bottom - 8 };
            // COLORREF is in BGR.
            let bgr = (color & 0xFF) << 16 | (color & 0xFF00) | (color >> 16);
            fill(back, swatch, COLORREF(bgr));
            frame(back, swatch, WHITE, 1);
        }
        Mode::Color => {}
        Mode::Ruler => {
            if let Some(r) = sel {
                frame(back, r, RULER, 1);
                measure_label(s, back, POINT { x: r.right, y: r.bottom }, &format!("{} × {}", r.right - r.left, r.bottom - r.top));
            } else if s.moved {
                let p = s.current;
                let (l, r, t, b) = spacing(s, p.x, p.y);
                fill(back, RECT { left: l, top: p.y, right: r + 1, bottom: p.y + 1 }, RULER);
                fill(back, RECT { left: p.x, top: t, right: p.x + 1, bottom: b + 1 }, RULER);
                for x in [l, r] {
                    fill(back, RECT { left: x, top: p.y - 5, right: x + 1, bottom: p.y + 6 }, RULER);
                }
                for y in [t, b] {
                    fill(back, RECT { left: p.x - 5, top: y, right: p.x + 6, bottom: y + 1 }, RULER);
                }
                measure_label(s, back, p, &format!("{} × {}", r - l + 1, b - t + 1));
            }
        }
    }
    if show_hint {
        // Hint at the top, in the center of the main monitor.
        let cx = -s.origin.x + GetSystemMetrics(SM_CXSCREEN) / 2;
        let top = -s.origin.y + 40;
        label(back, RECT { left: cx - 330, top, right: cx + 330, bottom: top + 52 }, hint(s.mode), 20);
    }
    let _ = BitBlt(dc, dirty.left, dirty.top, dw, dh, back, dirty.left, dirty.top, SRCCOPY);
}

/// BGRA pixels of the chosen area (not darkened).
fn crop(s: &State, r: RECT) -> (Vec<u8>, u32, u32) {
    let r = RECT { left: r.left.max(0), top: r.top.max(0), right: r.right.min(s.w), bottom: r.bottom.min(s.h) };
    let (w, h) = ((r.right - r.left).max(1) as usize, (r.bottom - r.top).max(1) as usize);
    let stride = s.w as usize * 4;
    let src = unsafe { std::slice::from_raw_parts(s.bright.bits, stride * s.h as usize) };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in r.top as usize..r.top as usize + h {
        let row = y * stride + r.left as usize * 4;
        out.extend_from_slice(&src[row..row + w * 4]);
    }
    // The background of a screen capture is opaque.
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    (out, w as u32, h as u32)
}

/// Nearest-neighbor scaling (to the size OCR reads best).
fn resize(src: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy = (y as u64 * h as u64 / nh as u64) as u32;
        for x in 0..nw {
            let sx = (x as u64 * w as u64 / nw as u64) as u32;
            let (s, d) = (((sy * w + sx) * 4) as usize, ((y * nw + x) * 4) as usize);
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

/// Reads the text there is now in an area of the screen (for Watch). It is
/// called from a separate thread: OCR is slow.
pub fn grab_text(r: RECT) -> Result<String> {
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let pixels = unsafe {
        let screen = GetDC(None);
        let image = Image::new(screen, w, h);
        let Some(image) = image else {
            ReleaseDC(None, screen);
            return Err(anyhow!(t!("Couldn't capture the area")));
        };
        let _ = BitBlt(image.dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
        ReleaseDC(None, screen);
        let mut out = std::slice::from_raw_parts(image.bits, (w * h * 4) as usize).to_vec();
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
        out
    };
    recognize(pixels, w as u32, h as u32)
}

/// The text of these images, one after another. From a separate thread too.
pub fn image_text(paths: &[std::path::PathBuf]) -> Result<String> {
    let mut texts = Vec::new();
    for path in paths {
        let (pixels, w, h) = super::images::pixels(path).with_context(|| tf!("Couldn't open {}", path.display()))?;
        texts.push(recognize(pixels, w, h)?);
    }
    texts.retain(|t| !t.is_empty());
    Ok(texts.join("\n\n"))
}

/// Text of the image, line by line.
fn recognize(pixels: Vec<u8>, w: u32, h: u32) -> Result<String> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .ok()
        .filter(|e| e.RecognizerLanguage().is_ok())
        .context("Windows doesn't have text recognition for your language")?;
    // Small letters are read better at double size; without going over the maximum.
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600).max(1);
    let mut factor = if w.max(h) * 2 <= max { 2.0 } else { 1.0 };
    if w.max(h) > max {
        factor = max as f32 / w.max(h) as f32;
    }
    let (nw, nh) = (((w as f32 * factor) as u32).max(1), ((h as f32 * factor) as u32).max(1));
    let pixels = if (nw, nh) == (w, h) { pixels } else { resize(&pixels, w, h, nw, nh) };

    let writer = DataWriter::new()?;
    writer.WriteBytes(&pixels)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, nw as i32, nh as i32)?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(kyse_core::text::without_cjk_gaps(&line.Text()?.to_string()));
    }
    Ok(lines.join("\n").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `KYSE_IMAGE=photo.png KYSE_TEXT=word cargo test -p kyse reads_an_image -- --ignored`
    #[test]
    #[ignore]
    fn reads_an_image() {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let text = image_text(&[std::env::var_os("KYSE_IMAGE").unwrap().into()]).unwrap();
        println!("{text}");
        assert!(text.contains(&std::env::var("KYSE_TEXT").unwrap()));
    }
}
