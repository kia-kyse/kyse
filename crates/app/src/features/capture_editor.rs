//! The window where a capture is finished: cropping it, arrows, frames, text and
//! covering what is private. Enter saves it, Ctrl+C copies it and Esc closes it
//! (if nothing was drawn). How each thing is painted is in
//! `kyse_core::annotate`; the marks can be undone until it is saved.

use std::cell::RefCell;

use anyhow::{Context, Result};
use kyse_core::annotate::{area, bright, Canvas, Drawing, Letters, Mark, Point, Shape, View};
use kyse_ui::{glyph, Tooltips};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, FillRect, GdiFlush,
    GetMonitorInfoW, GetTextExtentPoint32W, InvalidateRect, MonitorFromPoint, SelectObject, SetBkMode, SetBrushOrgEx, SetDIBitsToDevice,
    SetStretchBltMode, SetTextColor, StretchDIBits, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, COLORONCOLOR, DIB_RGB_COLORS,
    DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HALFTONE, HDC, HFONT, LOGFONTW, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, LoadCursorW, LoadIconW, RegisterClassW, SetCursor,
    SetForegroundWindow, SetWindowPos, ShowWindow, HTCLIENT, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, MINMAXINFO, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SIZE,
    WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use super::overlay;

/// What the person did with the capture: pixels (opaque BGRA), width and height.
pub enum Done {
    Save(Vec<u8>, u32, u32),
    Copy(Vec<u8>, u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tool {
    Crop,
    Arrow,
    Frame,
    Text,
    Hide,
}

const TOOLS: [Tool; 5] = [Tool::Crop, Tool::Arrow, Tool::Frame, Tool::Text, Tool::Hide];
const COLORS: [u32; 6] = [0xE5_3935, 0xFF_B300, 0x2E_9E4F, 0x1E_88E5, 0xFF_FFFF, 0x1A_1A1A];
/// Thickness of the lines, at 100 %.
const WIDTHS: [f32; 3] = [3.0, 5.0, 9.0];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Button {
    Tool(Tool),
    Color(usize),
    Width(usize),
    Undo,
    Redo,
    Copy,
    Save,
}

/// Around the capture and height of the bar with the buttons, at 100 %.
const MARGIN: f32 = 16.0;
const BAR: f32 = 56.0;

/// Colors of the window, 0xRRGGBB.
struct Look {
    back: u32,
    bar: u32,
    hover: u32,
    text: u32,
    soft: u32,
}

const DARK: Look = Look { back: 0x1A_1A1A, bar: 0x26_2626, hover: 0x3A_3A3A, text: 0xF2_F2F2, soft: 0x74_7474 };
const LIGHT: Look = Look { back: 0xE9_E9E9, bar: 0xFA_FAFA, hover: 0xE4_E4E4, text: 0x1A_1A1A, soft: 0xA8_A8A8 };

struct Editor {
    hwnd: HWND,
    /// The capture as it was taken.
    capture: Canvas,
    drawing: Drawing,
    undo: Vec<Drawing>,
    redo: Vec<Drawing>,
    tool: Tool,
    color: usize,
    width: usize,
    /// What is being dragged: where it started and where it goes.
    drag: Option<(Point, Point)>,
    /// The text being written. The rest of the marks are in `drawing`.
    typing: Option<Mark>,
    /// Half of a character that comes in two.
    half: Option<u16>,
    /// The capture with its marks as it is seen, where, and from what part.
    shown: Canvas,
    place: POINT,
    view: View,
    buttons: Vec<(Button, RECT)>,
    hover: Option<Button>,
    tips: Option<Tooltips>,
    scale: f32,
    look: &'static Look,
    accent: u32,
    done: Box<dyn Fn(Done)>,
}

thread_local! {
    static EDITORS: RefCell<Vec<Editor>> = const { RefCell::new(Vec::new()) };
    /// The last tool, color and thickness, for the next one.
    static LAST: RefCell<(Tool, usize, usize)> = const { RefCell::new((Tool::Arrow, 0, 1)) };
}

fn with<R>(hwnd: HWND, f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITORS.with(|c| c.borrow_mut().iter_mut().find(|e| e.hwnd == hwnd).map(f))
}

/// Opens it with the pixels of a capture (BGRA, top-down). `done` receives the
/// finished one, unless it is closed.
pub fn open(pixels: Vec<u8>, w: u32, h: u32, dark: bool, accent: u32, done: Box<dyn Fn(Done)>) -> Result<()> {
    let capture = Canvas::from_pixels(pixels, w as usize, h as usize).context("empty capture")?;
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("Kyse.CaptureEditor");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hIcon: LoadIconW(instance, PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut mouse = POINT::default();
        let _ = GetCursorPos(&mut mouse);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = info.rcWork;
        let title = HSTRING::from(t!("Edit the capture"));
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, &title, WS_OVERLAPPEDWINDOW, work.left, work.top, 100, 100, None, None, instance, None)?;
        let value = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&value as *const BOOL).cast(), 4);

        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let (tool, color, width) = LAST.with_borrow(|l| *l);
        let editor = Editor {
            hwnd,
            drawing: Drawing { crop: [0.0, 0.0, w as f32, h as f32], marks: Vec::new() },
            shown: Canvas::new(1, 1, 0),
            capture,
            undo: Vec::new(),
            redo: Vec::new(),
            tool,
            color,
            width,
            drag: None,
            typing: None,
            half: None,
            place: POINT::default(),
            view: View { scale: 1.0, corner: (0.0, 0.0) },
            buttons: Vec::new(),
            hover: None,
            tips: Tooltips::new(hwnd),
            scale,
            look: if dark { &DARK } else { &LIGHT },
            accent,
            done,
        };
        let bar = bar_width(scale);
        EDITORS.with(|c| c.borrow_mut().push(editor));
        // Around the capture, without covering the whole screen.
        let (all_w, all_h) = (work.right - work.left, work.bottom - work.top);
        let margin = (MARGIN * scale * 2.0) as i32;
        let (cw, ch) = outer((w as i32 + margin).max(bar), (h as i32 + margin).max((200.0 * scale) as i32) + (BAR * scale) as i32, scale);
        let (cw, ch) = (cw.min(all_w * 9 / 10), ch.min(all_h * 9 / 10));
        let _ = SetWindowPos(hwnd, None, work.left + (all_w - cw) / 2, work.top + (all_h - ch) / 2, cw, ch, SWP_NOZORDER | SWP_NOACTIVATE);
        with(hwnd, Editor::arrange);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// The whole window, with its frame, for that space inside.
fn outer(w: i32, h: i32, scale: f32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), (scale * 96.0) as u32);
    }
    (r.right - r.left, r.bottom - r.top)
}

fn text_width(text: &str, size: i32) -> i32 {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = overlay::font(size, 600);
        let old = SelectObject(dc, font);
        let mut out = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<u16>>(), &mut out);
        SelectObject(dc, old);
        let _ = DeleteObject(font);
        let _ = DeleteDC(dc);
        out.cx
    }
}

/// How wide the buttons with text are.
fn text_buttons(scale: f32) -> [i32; 2] {
    [t!("Copy"), t!("Save")].map(|text| text_width(text, (14.0 * scale) as i32) + (36.0 * scale) as i32)
}

/// Every button from left to right, and the space they need.
fn row(scale: f32) -> (Vec<(Button, i32, i32)>, i32) {
    let s = |v: f32| (v * scale) as i32;
    let mut out = Vec::new();
    let mut x = s(12.0);
    for tool in TOOLS {
        out.push((Button::Tool(tool), x, s(40.0)));
        x += s(42.0);
    }
    x += s(14.0);
    for i in 0..COLORS.len() {
        out.push((Button::Color(i), x, s(30.0)));
        x += s(30.0);
    }
    x += s(14.0);
    for i in 0..WIDTHS.len() {
        out.push((Button::Width(i), x, s(32.0)));
        x += s(34.0);
    }
    x += s(14.0);
    for button in [Button::Undo, Button::Redo] {
        out.push((button, x, s(40.0)));
        x += s(42.0);
    }
    (out, x + s(14.0))
}

fn bar_width(scale: f32) -> i32 {
    let [copy, save] = text_buttons(scale);
    row(scale).1 + copy + save + (24.0 * scale) as i32
}

fn contains(r: &RECT, pt: POINT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

fn bgr(color: u32) -> COLORREF {
    COLORREF(color.swap_bytes() >> 8)
}

fn header(w: usize, h: usize) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Paints on an image in memory with GDI and returns its pixels.
fn on_memory(w: usize, h: usize, draw: impl FnOnce(HDC)) -> Option<Canvas> {
    unsafe {
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let Ok(bitmap) = CreateDIBSection(dc, &header(w, h), DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap);
        draw(dc);
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts(bits as *const u8, w * h * 4).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        Canvas::from_pixels(pixels, w, h)
    }
}

/// Letters without colored edges: they are mixed with the capture later.
fn letters_font(height: f32) -> HFONT {
    let mut font = LOGFONTW { lfHeight: -(height.round().max(6.0) as i32), lfWeight: 600, lfQuality: ANTIALIASED_QUALITY, ..Default::default() };
    for (slot, unit) in font.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
        *slot = unit;
    }
    unsafe { CreateFontIndirectW(&font) }
}

/// The size of each line: width of each one and height of all.
fn measure(text: &str, height: f32) -> (Vec<i32>, i32) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = letters_font(height);
        let old = SelectObject(dc, font);
        let mut line = 0;
        let widths = text
            .split('\n')
            .map(|text| {
                let mut size = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<u16>>(), &mut size);
                let mut one = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &[b'X' as u16], &mut one);
                line = line.max(one.cy);
                size.cx
            })
            .collect();
        SelectObject(dc, old);
        let _ = DeleteObject(font);
        let _ = DeleteDC(dc);
        (widths, line)
    }
}

fn letters(text: &str, height: f32) -> Letters {
    let (widths, line) = measure(text, height);
    // The last letter of a line can lean out.
    let w = widths.iter().max().copied().unwrap_or(0).max(1) as usize + height as usize / 4 + 1;
    let h = (line.max(1) as usize) * widths.len();
    let canvas = on_memory(w, h, |dc| unsafe {
        let font = letters_font(height);
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xFF_FFFF));
        for (i, text) in text.split('\n').enumerate() {
            let mut r = RECT { left: 0, top: i as i32 * line, right: w as i32, bottom: (i as i32 + 1) * line };
            let mut text: Vec<u16> = text.encode_utf16().collect();
            if !text.is_empty() {
                DrawTextW(dc, &mut text, &mut r, DT_SINGLELINE | DT_NOPREFIX);
            }
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font);
    });
    match canvas {
        Some(c) => Letters { w, h, cover: c.pixels.chunks_exact(4).map(|px| px[1]).collect() },
        None => Letters { w: 0, h: 0, cover: Vec::new() },
    }
}

/// How big the capture is seen: whole and, if it is tiny, enlarged.
fn fit(w: f32, h: f32, room_w: f32, room_h: f32) -> f32 {
    let most = (room_w / w).min(room_h / h);
    if most < 1.0 {
        return most.max(0.02);
    }
    if w.max(h) < 240.0 { most.floor().min(3.0) } else { 1.0 }
}

impl Editor {
    fn client(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        (r.right, r.bottom)
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    /// Puts the buttons and the capture in their place.
    fn arrange(&mut self) {
        let (w, _) = self.client();
        let s = |v: f32| (v * self.scale) as i32;
        let [copy, save] = text_buttons(self.scale);
        let mut list = row(self.scale).0;
        list.push((Button::Copy, w - s(12.0) - save - s(8.0) - copy, copy));
        list.push((Button::Save, w - s(12.0) - save, save));
        self.buttons = list.into_iter().map(|(button, x, w)| (button, RECT { left: x, top: s(9.0), right: x + w, bottom: s(47.0) })).collect();
        if let Some(tips) = &mut self.tips {
            for (i, (button, r)) in self.buttons.iter().enumerate() {
                let text = match button {
                    Button::Tool(Tool::Crop) => format!("{} (1)", t!("Crop|verb")),
                    Button::Tool(Tool::Arrow) => format!("{} (2)", t!("Arrow")),
                    Button::Tool(Tool::Frame) => format!("{} (3)", t!("Frame")),
                    Button::Tool(Tool::Text) => format!("{} (4)", t!("Text")),
                    Button::Tool(Tool::Hide) => format!("{} (5)", t!("Cover something private")),
                    Button::Undo => format!("{} (Ctrl+Z)", t!("Undo")),
                    Button::Redo => format!("{} (Ctrl+Y)", t!("Redo")),
                    Button::Copy => format!("{} (Ctrl+C)", t!("Copy and close")),
                    Button::Save => format!("{} (Enter)", t!("Save")),
                    Button::Color(_) | Button::Width(_) => continue,
                };
                tips.set(i, Some((*r, &text)));
            }
        }
        self.refresh();
    }

    /// Paints again the capture with what is already drawn.
    fn refresh(&mut self) {
        let (w, h) = self.client();
        let (margin, bar) = (MARGIN * self.scale, BAR * self.scale);
        let crop = self.drawing.crop;
        let (cw, ch) = (crop[2] - crop[0], crop[3] - crop[1]);
        let scale = fit(cw, ch, (w as f32 - 2.0 * margin).max(8.0), (h as f32 - bar - 2.0 * margin).max(8.0));
        let (sw, sh) = (((cw * scale).round() as usize).max(1), ((ch * scale).round() as usize).max(1));
        self.view = View { scale, corner: (crop[0], crop[1]) };
        self.place = POINT { x: (w - sw as i32) / 2, y: bar as i32 + (h - bar as i32 - sh as i32) / 2 };
        let capture = &self.capture;
        let shown = on_memory(sw, sh, |dc| unsafe {
            SetStretchBltMode(dc, if scale < 1.0 { HALFTONE } else { COLORONCOLOR });
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            // Only the rows that are seen: counting them from the top or from the
            // bottom isn't the same everywhere.
            let [x, y, w, h] = [crop[0], crop[1], cw, ch].map(|v| v.round() as usize);
            let bits = Some(capture.pixels[y * capture.w * 4..].as_ptr().cast());
            StretchDIBits(dc, 0, 0, sw as i32, sh as i32, x as i32, 0, w as i32, h as i32, bits, &header(capture.w, h), DIB_RGB_COLORS, SRCCOPY);
        });
        if let Some(mut shown) = shown {
            for mark in &self.drawing.marks {
                shown.draw(mark, self.view, &letters);
            }
            self.shown = shown;
        }
        self.redraw();
    }

    fn change(&mut self, drawing: Drawing) {
        if drawing != self.drawing {
            self.undo.push(std::mem::replace(&mut self.drawing, drawing));
            self.redo.clear();
        }
        self.refresh();
    }

    fn add(&mut self, mark: Mark) {
        if !mark.is_nothing() {
            let mut drawing = self.drawing.clone();
            drawing.marks.push(mark);
            self.change(drawing);
        }
        self.redraw();
    }

    fn step_back(&mut self, forward: bool) {
        self.stop_typing();
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some(drawing) = from.pop() {
            to.push(std::mem::replace(&mut self.drawing, drawing));
            self.refresh();
        }
    }

    fn mark(&self, shape: Shape) -> Mark {
        Mark { shape, color: COLORS[self.color], width: WIDTHS[self.width] * self.scale }
    }

    /// A point of the window in the capture.
    fn point(&self, pt: POINT) -> Point {
        self.view.to_capture(((pt.x - self.place.x) as f32, (pt.y - self.place.y) as f32))
    }

    fn on_capture(&self, pt: POINT) -> bool {
        let place = self.place;
        contains(&RECT { left: place.x, top: place.y, right: place.x + self.shown.w as i32, bottom: place.y + self.shown.h as i32 }, pt)
    }

    fn button(&self, pt: POINT) -> Option<Button> {
        self.buttons.iter().find(|(_, r)| contains(r, pt)).map(|(b, _)| *b)
    }

    /// What is being dragged, if it is a mark.
    fn live(&self) -> Option<Mark> {
        let (from, to) = self.drag?;
        let shape = match self.tool {
            Tool::Arrow => Shape::Arrow { from, to },
            Tool::Frame => Shape::Frame(area(from, to)),
            Tool::Hide => Shape::Hide(area(from, to)),
            Tool::Crop | Tool::Text => return None,
        };
        Some(self.mark(shape))
    }

    fn press(&mut self, pt: POINT) {
        let at = self.point(pt);
        let was_typing = self.stop_typing();
        if self.tool != Tool::Text {
            // It can start just outside, to reach the edge.
            self.drag = Some((at, at));
            return;
        }
        if !self.on_capture(pt) {
            return;
        }
        // On a text that was already there, it goes on.
        let hit = |mark: &Mark| {
            let Shape::Text { at: corner, text } = &mark.shape else { return false };
            let (widths, line) = measure(text, mark.letter());
            let (w, h) = (widths.iter().max().copied().unwrap_or(0) as f32, (line * widths.len() as i32) as f32);
            at.0 >= corner.0 && at.0 <= corner.0 + w && at.1 >= corner.1 && at.1 <= corner.1 + h
        };
        if let Some(i) = self.drawing.marks.iter().rposition(hit) {
            let mut drawing = self.drawing.clone();
            self.typing = Some(drawing.marks.remove(i));
            self.change(drawing);
        } else if !was_typing {
            let mut mark = self.mark(Shape::Text { at, text: String::new() });
            if let Shape::Text { at, .. } = &mut mark.shape {
                at.1 -= measure("X", 8.0 + mark.width * 4.0).1 as f32 / 2.0;
            }
            self.typing = Some(mark);
        }
        self.redraw();
    }

    fn release(&mut self, pt: POINT) {
        let Some((from, _)) = self.drag else { return };
        let to = self.point(pt);
        self.drag = Some((from, to));
        let live = self.live();
        self.drag = None;
        if let Some(mark) = live {
            self.add(mark);
        } else if self.tool == Tool::Crop {
            let (now, new) = (self.drawing.crop, area(from, to));
            let crop = [new[0].max(now[0]).round(), new[1].max(now[1]).round(), new[2].min(now[2]).round(), new[3].min(now[3]).round()];
            if crop[2] - crop[0] >= 8.0 && crop[3] - crop[1] >= 8.0 {
                self.change(Drawing { crop, ..self.drawing.clone() });
            }
            self.redraw();
        }
    }

    /// What was being written stays on the capture. Returns whether there was
    /// something.
    fn stop_typing(&mut self) -> bool {
        self.half = None;
        let Some(mark) = self.typing.take() else { return false };
        let written = !mark.is_nothing();
        self.add(mark);
        written
    }

    fn typed(&mut self) -> Option<&mut String> {
        match &mut self.typing.as_mut()?.shape {
            Shape::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// A character of the keyboard, which can come in two halves.
    fn write(&mut self, unit: u16) {
        let units: Vec<u16> = self.half.take().into_iter().chain([unit]).collect();
        if units.len() == 1 && (0xD800..0xDC00).contains(&unit) {
            self.half = Some(unit);
            return;
        }
        if let Some(text) = self.typed() {
            text.push_str(&String::from_utf16_lossy(&units));
            self.redraw();
        }
    }

    /// Where the next letter goes, in pixels of the window: top and bottom.
    fn caret(&self) -> Option<(POINT, i32)> {
        let mark = self.typing.as_ref()?;
        let Shape::Text { at, text } = &mark.shape else { return None };
        let (widths, line) = measure(text, mark.letter() * self.view.scale);
        let at = self.view.to_canvas(*at);
        let x = self.place.x + at.0.round() as i32 + widths.last().copied().unwrap_or(0);
        let y = self.place.y + at.1.round() as i32 + line * (widths.len() as i32 - 1);
        Some((POINT { x: x + 1, y }, line))
    }

    /// Everything finished, to save or copy.
    fn finished(&mut self) -> (Vec<u8>, u32, u32) {
        self.stop_typing();
        let out = self.capture.finish(&self.drawing, &letters);
        (out.pixels, out.w as u32, out.h as u32)
    }

    /// Chooses a tool, a color or a thickness. What is being written changes too.
    fn choose(&mut self, button: Button) {
        match button {
            Button::Tool(tool) => {
                self.stop_typing();
                self.tool = tool;
            }
            Button::Color(i) => self.color = i,
            Button::Width(i) => self.width = i,
            _ => {}
        }
        let (color, width) = (COLORS[self.color], WIDTHS[self.width] * self.scale);
        if let Some(mark) = &mut self.typing {
            (mark.color, mark.width) = (color, width);
        }
        LAST.set((self.tool, self.color, self.width));
        self.redraw();
    }

    unsafe fn paint(&self, dc: HDC, w: i32, h: i32) {
        let brush = CreateSolidBrush(bgr(self.look.back));
        FillRect(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, brush);
        let _ = DeleteObject(brush);
        self.paint_capture(dc);
        self.paint_bar(dc, w);
    }

    unsafe fn paint_capture(&self, dc: HDC) {
        let mut own;
        let mut shown = &self.shown;
        if self.drag.is_some() || self.typing.is_some() {
            own = self.shown.clone();
            for mark in self.live().iter().chain(&self.typing) {
                own.draw(mark, self.view, &letters);
            }
            if let (Tool::Crop, Some((from, to))) = (self.tool, self.drag) {
                let (a, b) = (self.view.to_canvas(from), self.view.to_canvas(to));
                own.dim_outside(area(a, b));
            }
            shown = &own;
        }
        blit(dc, shown, self.place);
        if let Some((at, line)) = self.caret() {
            let brush = CreateSolidBrush(bgr(self.accent));
            let wide = (2.0 * self.scale) as i32;
            FillRect(dc, &RECT { left: at.x, top: at.y, right: at.x + wide.max(1), bottom: at.y + line }, brush);
            let _ = DeleteObject(brush);
        }
    }

    unsafe fn paint_bar(&self, dc: HDC, w: i32) {
        let s = self.scale;
        let look = self.look;
        let mut bar = Canvas::new(w.max(1) as usize, (BAR * s) as usize, look.bar);
        let enabled = |button: Button| match button {
            Button::Undo => !self.undo.is_empty() || self.typing.is_some(),
            Button::Redo => !self.redo.is_empty(),
            _ => true,
        };
        let on = |button: Button| match button {
            Button::Tool(tool) => self.tool == tool,
            Button::Color(i) => self.color == i,
            Button::Width(i) => self.width == i,
            _ => false,
        };
        let on_accent = if bright(self.accent) { 0x1A_1A1A } else { 0xFF_FFFF };
        let ink = |button: Button| match button {
            Button::Tool(_) if on(button) => on_accent,
            Button::Save => on_accent,
            _ if enabled(button) => look.text,
            _ => look.soft,
        };
        for &(button, r) in &self.buttons {
            let a = [r.left, r.top, r.right, r.bottom].map(|v| v as f32);
            let (cx, cy) = ((a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0);
            let hot = self.hover == Some(button) && enabled(button);
            let dot = |r: f32| [cx - r, cy - r, cx + r, cy + r];
            match button {
                Button::Color(i) => {
                    if on(button) {
                        bar.frame(dot(11.5 * s), 11.5 * s, 2.0 * s, self.accent);
                    } else if hot {
                        bar.fill(dot(13.0 * s), 13.0 * s, look.hover);
                    }
                    bar.fill(dot(8.0 * s), 8.0 * s, COLORS[i]);
                    // White on a light bar, and black on a dark one, need an edge.
                    bar.frame(dot(8.0 * s), 8.0 * s, s, look.soft);
                    continue;
                }
                Button::Save => bar.fill(a, 6.0 * s, self.accent),
                Button::Copy => bar.fill(a, 6.0 * s, look.hover),
                _ if on(button) && matches!(button, Button::Tool(_)) => bar.fill(a, 6.0 * s, self.accent),
                _ if hot || on(button) => bar.fill(a, 6.0 * s, look.hover),
                _ => {}
            }
            let color = ink(button);
            match button {
                Button::Tool(Tool::Arrow) => bar.arrow((cx - 8.0 * s, cy + 8.0 * s), (cx + 8.0 * s, cy - 8.0 * s), 2.0 * s, color),
                Button::Tool(Tool::Frame) => bar.frame([cx - 8.0 * s, cy - 6.0 * s, cx + 8.0 * s, cy + 6.0 * s], 2.0 * s, 1.8 * s, color),
                Button::Tool(Tool::Hide) => {
                    // A small chessboard.
                    for (column, row) in (0..4).flat_map(|x| (0..3).map(move |y| (x, y))).filter(|(x, y)| (x + y) % 2 == 0) {
                        let (x, y) = (cx + (column as f32 - 2.0) * 5.0 * s, cy + (row as f32 - 1.5) * 5.0 * s);
                        bar.fill([x, y, x + 5.0 * s, y + 5.0 * s], 0.0, color);
                    }
                }
                Button::Width(i) => {
                    let r = [2.5, 4.0, 6.0][i] * s;
                    bar.fill(dot(r), r, color);
                }
                _ => {}
            }
        }
        blit(dc, &bar, POINT::default());
        let icons = icon_font((17.0 * s) as i32);
        let font = overlay::font((14.0 * s) as i32, 600);
        for &(button, mut r) in &self.buttons {
            let (font, text) = match button {
                Button::Tool(Tool::Crop) => (icons, glyph::CROP.to_string()),
                Button::Undo => (icons, '\u{E7A7}'.to_string()),
                Button::Redo => (icons, '\u{E7A6}'.to_string()),
                Button::Tool(Tool::Text) => (font, "Aa".to_string()),
                Button::Copy => (font, t!("Copy").to_string()),
                Button::Save => (font, t!("Save").to_string()),
                _ => continue,
            };
            let old = SelectObject(dc, font);
            SetTextColor(dc, bgr(ink(button)));
            DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<u16>>(), &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, old);
        }
        let _ = DeleteObject(icons);
        let _ = DeleteObject(font);
    }
}

fn icon_font(height: i32) -> HFONT {
    let family = if kyse_core::modules::windows_10() { "Segoe MDL2 Assets" } else { "Segoe Fluent Icons" };
    let mut font = LOGFONTW { lfHeight: -height, ..Default::default() };
    for (slot, unit) in font.lfFaceName.iter_mut().zip(family.encode_utf16()) {
        *slot = unit;
    }
    unsafe { CreateFontIndirectW(&font) }
}

unsafe fn blit(dc: HDC, image: &Canvas, at: POINT) {
    let (w, h) = (image.w as u32, image.h as u32);
    SetDIBitsToDevice(dc, at.x, at.y, w, h, 0, 0, 0, h, image.pixels.as_ptr().cast(), &header(image.w, image.h), DIB_RGB_COLORS);
}

/// Saves or copies, and closes. What it calls can open another window.
fn finish(hwnd: HWND, copy: bool) {
    let Some(image) = with(hwnd, Editor::finished) else { return };
    let editor = EDITORS.with(|c| {
        let mut list = c.borrow_mut();
        let i = list.iter().position(|e| e.hwnd == hwnd)?;
        Some(list.remove(i))
    });
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    if let Some(editor) = editor {
        let (pixels, w, h) = image;
        (editor.done)(if copy { Done::Copy(pixels, w, h) } else { Done::Save(pixels, w, h) });
    }
}

fn click(hwnd: HWND, button: Button) {
    match button {
        Button::Copy => finish(hwnd, true),
        Button::Save => finish(hwnd, false),
        Button::Undo | Button::Redo => {
            with(hwnd, |e| e.step_back(button == Button::Redo));
        }
        _ => {
            with(hwnd, |e| e.choose(button));
        }
    }
}

fn key(hwnd: HWND, key: u16) {
    let held = |key: u16| unsafe { GetKeyState(key as i32) < 0 };
    // AltGr is Ctrl and Alt: it writes.
    let ctrl = held(VK_CONTROL.0) && !held(VK_MENU.0);
    let typing = with(hwnd, |e| e.typing.is_some()).unwrap_or(false);
    let is = |letter: u8| ctrl && key == letter as u16;
    if is(b'Z') || is(b'Y') {
        with(hwnd, |e| e.step_back(key == b'Y' as u16 || held(VK_SHIFT.0)));
    } else if is(b'C') {
        finish(hwnd, true);
    } else if is(b'S') {
        finish(hwnd, false);
    } else if is(b'V') && typing {
        let pasted = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        with(hwnd, |e| {
            if let Some(text) = e.typed() {
                text.extend(pasted.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).take(2000));
                e.redraw();
            }
        });
    } else if key == VK_RETURN.0 && !typing {
        finish(hwnd, false);
    } else if key == VK_RETURN.0 {
        with(hwnd, |e| {
            if held(VK_SHIFT.0) {
                e.write(b'\n' as u16);
            } else {
                e.stop_typing();
            }
        });
    } else if key == VK_BACK.0 && typing {
        with(hwnd, |e| {
            if let Some(text) = e.typed() {
                text.pop();
                e.redraw();
            }
        });
    } else if key == VK_ESCAPE.0 {
        let close = with(hwnd, |e| {
            if e.drag.take().is_some() || e.stop_typing() {
                e.redraw();
                return false;
            }
            // With something drawn, only the ✕ throws it away.
            e.undo.is_empty()
        });
        if close == Some(true) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    } else if !typing && !ctrl {
        if let Some(&tool) = key.checked_sub(b'1' as u16).and_then(|i| TOOLS.get(i as usize)) {
            with(hwnd, |e| e.choose(Button::Tool(tool)));
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: (lparam.0 >> 16 & 0xFFFF) as i16 as i32 };
    match msg {
        WM_PAINT => {
            overlay::paint(hwnd, |dc, w, h| {
                with(hwnd, |e| e.paint(dc, w, h));
            });
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            with(hwnd, Editor::arrange);
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            if let Some(scale) = with(hwnd, |e| e.scale) {
                let (w, h) = outer(bar_width(scale), (240.0 * scale) as i32, scale);
                (*(lparam.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: w, y: h };
                return LRESULT(0);
            }
        }
        WM_DPICHANGED => {
            with(hwnd, |e| e.scale = (wparam.0 & 0xFFFF).max(96) as f32 / 96.0);
            let to = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE);
            with(hwnd, Editor::arrange);
            return LRESULT(0);
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let cursor = with(hwnd, |e| match e.button(pt) {
                Some(_) => IDC_HAND,
                None if !e.on_capture(pt) => IDC_ARROW,
                None if e.tool == Tool::Text => IDC_IBEAM,
                None => IDC_CROSS,
            });
            SetCursor(LoadCursorW(None, cursor.unwrap_or(IDC_ARROW)).unwrap_or_default());
            return LRESULT(1);
        }
        WM_LBUTTONDOWN => {
            let pt = point();
            match with(hwnd, |e| e.button(pt)).flatten() {
                Some(button) => click(hwnd, button),
                None => {
                    // The bar isn't part of the capture.
                    let below = with(hwnd, |e| pt.y >= (BAR * e.scale) as i32) == Some(true);
                    if below {
                        SetCapture(hwnd);
                        with(hwnd, |e| e.press(pt));
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let pt = point();
            with(hwnd, |e| {
                let to = e.point(pt);
                if let Some(drag) = &mut e.drag {
                    drag.1 = to;
                    e.redraw();
                } else if e.hover != e.button(pt) {
                    e.hover = e.button(pt);
                    e.redraw();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let pt = point();
            with(hwnd, |e| e.release(pt));
            let _ = ReleaseCapture();
            return LRESULT(0);
        }
        // Something else took the mouse: it isn't known where it ended.
        WM_CAPTURECHANGED => {
            with(hwnd, |e| {
                if e.drag.take().is_some() {
                    e.redraw();
                }
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            key(hwnd, wparam.0 as u16);
            return LRESULT(0);
        }
        WM_CHAR => {
            let unit = wparam.0 as u16;
            if unit >= 32 && unit != 127 {
                with(hwnd, |e| e.write(unit));
            }
            return LRESULT(0);
        }
        // Where Japanese or Chinese is composed: next to the text.
        WM_IME_STARTCOMPOSITION => {
            if let Some((at, _)) = with(hwnd, |e| e.caret()).flatten() {
                let context = ImmGetContext(hwnd);
                let form = COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, ..Default::default() };
                let _ = ImmSetCompositionWindow(context, &form);
                let _ = ImmReleaseContext(hwnd, context);
            }
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            let gone = EDITORS.with(|c| {
                let mut list = c.borrow_mut();
                let i = list.iter().position(|e| e.hwnd == hwnd)?;
                Some(list.remove(i))
            });
            drop(gone);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    type Saved = Rc<RefCell<Vec<(bool, Vec<u8>, u32, u32)>>>;

    fn start(w: u32, h: u32) -> (HWND, Saved) {
        let saved: Saved = Rc::default();
        let out = saved.clone();
        LAST.set((Tool::Arrow, 0, 1));
        let done = move |done| {
            out.borrow_mut().push(match done {
                Done::Save(p, w, h) => (false, p, w, h),
                Done::Copy(p, w, h) => (true, p, w, h),
            })
        };
        open([255u8; 4].repeat((w * h) as usize), w, h, true, 0x4C_C2FF, Box::new(done)).unwrap();
        (EDITORS.with(|c| c.borrow().last().unwrap().hwnd), saved)
    }

    /// Drags between two points of the capture.
    fn drag(hwnd: HWND, from: Point, to: Point) {
        with(hwnd, |e| {
            let at = |p: Point| {
                let p = e.view.to_canvas(p);
                POINT { x: e.place.x + p.0.round() as i32, y: e.place.y + p.1.round() as i32 }
            };
            let (from, to) = (at(from), at(to));
            e.press(from);
            e.release(to);
        });
    }

    fn write(hwnd: HWND, text: &str) {
        with(hwnd, |e| text.encode_utf16().for_each(|u| e.write(u)));
    }

    #[test]
    fn draws_crops_undoes_and_saves() {
        let (hwnd, saved) = start(600, 400);
        drag(hwnd, (100.0, 100.0), (300.0, 200.0));
        with(hwnd, |e| e.choose(Button::Tool(Tool::Crop)));
        drag(hwnd, (50.0, 50.0), (450.0, 350.0));
        // A click doesn't crop.
        drag(hwnd, (100.0, 100.0), (101.0, 101.0));
        assert_eq!(with(hwnd, |e| (e.drawing.marks.len(), e.drawing.crop)), Some((1, [50.0, 50.0, 450.0, 350.0])));
        with(hwnd, |e| e.step_back(false));
        assert_eq!(with(hwnd, |e| e.drawing.crop), Some([0.0, 0.0, 600.0, 400.0]));
        with(hwnd, |e| e.step_back(true));
        finish(hwnd, false);
        let (copied, pixels, w, h) = saved.borrow_mut().pop().unwrap();
        assert_eq!((copied, w, h, pixels.len()), (false, 400, 300, 400 * 300 * 4));
        // The arrow is where it was drawn, 50 to the left and up.
        let at = |x: usize, y: usize| pixels[(y * 400 + x) * 4 + 1];
        assert!(at(100, 75) < 128 && at(10, 290) == 255);
        assert!(EDITORS.with(|c| c.borrow().is_empty()), "it closes");
    }

    #[test]
    fn writes_text_and_goes_back_to_it() {
        let (hwnd, saved) = start(600, 400);
        with(hwnd, |e| e.choose(Button::Tool(Tool::Text)));
        drag(hwnd, (100.0, 100.0), (100.0, 100.0));
        write(hwnd, "año 😀");
        key(hwnd, VK_BACK.0);
        key(hwnd, VK_RETURN.0);
        let text = |hwnd| with(hwnd, |e| e.drawing.marks.iter().map(|m| if let Shape::Text { text, .. } = &m.shape { text.clone() } else { String::new() }).collect::<Vec<_>>()).unwrap();
        assert_eq!(text(hwnd), ["año "]);
        // A click on it goes on writing.
        drag(hwnd, (110.0, 100.0), (110.0, 100.0));
        write(hwnd, "2");
        // What was not finished is saved too.
        finish(hwnd, true);
        let (copied, pixels, ..) = saved.borrow_mut().pop().unwrap();
        assert!(copied && pixels.iter().any(|&v| v < 100));
    }

    #[test]
    fn escape_only_closes_without_anything_drawn() {
        let (hwnd, saved) = start(300, 200);
        drag(hwnd, (100.0, 100.0), (200.0, 150.0));
        key(hwnd, VK_ESCAPE.0);
        assert!(with(hwnd, |_| ()).is_some());
        with(hwnd, |e| e.step_back(false));
        key(hwnd, VK_ESCAPE.0);
        assert!(with(hwnd, |_| ()).is_none() && saved.borrow().is_empty());
    }

    #[test]
    fn it_is_seen_whole_and_never_blurry() {
        assert_eq!(fit(800.0, 600.0, 1000.0, 1000.0), 1.0);
        assert_eq!(fit(2000.0, 600.0, 1000.0, 1000.0), 0.5);
        assert_eq!(fit(100.0, 40.0, 1000.0, 1000.0), 3.0);
        assert_eq!(fit(100.0, 40.0, 250.0, 1000.0), 2.0);
    }
}
