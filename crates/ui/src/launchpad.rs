//! Every app in a grid that covers the screen, like the Launchpad on a Mac: it
//! comes closer when it opens, slides from page to page and filters while typing.
//!
//! It is two windows: at the back, the blurred screen, drawn once; in front, the
//! icons, which are the only thing that is drawn while it moves.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use kyse_core::AppearanceConfig;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE};

use crate::anim::{approach, Spring};
use crate::app_icons::{start_apps, StartApp};
use crate::dock::{apps, icon_pixels};
use crate::gfx::{contains, inflate, rect, rgba, Align, Font, Gfx, Painter, Rect, Surface};
use crate::glyph;
use crate::popup::{self, Env, Event, Kind, View};
use crate::theme::Palette;

pub(crate) const TITLE: &str = "Launchpad";
const ICON: f32 = 72.0;
/// A cell with its name; it grows if there is room to spare.
const CELL_W: f32 = 132.0;
const CELL_H: f32 = 132.0;
const MOST_COLUMNS: usize = 7;
const MOST_ROWS: usize = 5;
const SEARCH_W: f32 = 280.0;
const SEARCH_H: f32 = 34.0;
const SEARCH_TOP: f32 = 44.0;
/// How much smaller the screen is copied to blur it.
const BLUR_SCALE: i32 = 8;
/// How far a page has to be dragged to turn it (DIPs).
const TURN: f32 = 90.0;
/// What a drag moves before it stops being a click.
const SLOP: f32 = 6.0;

/// The grid for a screen of this size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Grid {
    w: f32,
    h: f32,
    columns: usize,
    rows: usize,
    cell: (f32, f32),
    /// Corner of the first cell.
    left: f32,
    top: f32,
}

impl Grid {
    fn new(w: f32, h: f32) -> Self {
        let top = SEARCH_TOP + SEARCH_H + 34.0;
        let (room_w, room_h) = ((w * 0.86).max(CELL_W), (h - top - 76.0).max(CELL_H));
        let columns = ((room_w / CELL_W) as usize).clamp(1, MOST_COLUMNS);
        let rows = ((room_h / CELL_H) as usize).clamp(1, MOST_ROWS);
        let cell = ((room_w / columns as f32).min(CELL_W * 1.5), (room_h / rows as f32).min(CELL_H * 1.35));
        Self { w, h, columns, rows, cell, left: (w - cell.0 * columns as f32) / 2.0, top: top + (room_h - cell.1 * rows as f32) / 2.0 }
    }

    fn per_page(&self) -> usize {
        self.columns * self.rows
    }

    fn pages(&self, count: usize) -> usize {
        count.div_ceil(self.per_page().max(1)).max(1)
    }

    /// The cell of the app in that place, with the first page at 0.
    fn cell(&self, i: usize) -> Rect {
        let (page, i) = (i / self.per_page(), i % self.per_page());
        let (column, row) = (i % self.columns, i / self.columns);
        let (x, y) = (page as f32 * self.w + self.left + column as f32 * self.cell.0, self.top + row as f32 * self.cell.1);
        rect(x, y, x + self.cell.0, y + self.cell.1)
    }

    /// The app at that point, with that page in view.
    fn at(&self, x: f32, y: f32, page: usize, count: usize) -> Option<usize> {
        let first = page * self.per_page();
        let x = x + page as f32 * self.w;
        (first..(first + self.per_page()).min(count)).find(|&i| {
            // The gaps between cells close it, like on a Mac.
            let r = self.cell(i);
            let side = (r.right - r.left - (ICON + 36.0)).max(0.0) / 2.0;
            contains(&rect(r.left + side, r.top, r.right - side, r.bottom), x, y)
        })
    }
}

/// The places of the apps with this in their name: first the ones that start
/// with it.
fn matching(apps: &[StartApp], query: &str) -> Vec<usize> {
    let wanted = crate::fold(query.trim());
    if wanted.is_empty() {
        return (0..apps.len()).collect();
    }
    let rank = |key: &str| {
        if key.starts_with(&wanted) {
            Some(0)
        } else if key.split_whitespace().any(|word| word.starts_with(&wanted)) {
            Some(1)
        } else {
            key.contains(&wanted).then_some(2)
        }
    };
    let mut found: Vec<(i32, usize)> = apps.iter().enumerate().filter_map(|(i, a)| rank(&a.key).map(|r| (r, i))).collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

enum Found {
    Apps(Vec<StartApp>),
    Icon(usize, Vec<u8>, u32),
}

struct Launchpad {
    back: Option<Backdrop>,
    open: bool,
    alpha: f32,
    zoom: Spring,
    grid: Grid,
    apps: Vec<StartApp>,
    shown: Vec<usize>,
    icons: Vec<Option<ID2D1Bitmap>>,
    /// Each icon fades in as it arrives.
    fresh: Vec<f32>,
    loading: bool,
    found: Receiver<Found>,
    stop: Arc<AtomicBool>,
    query: String,
    page: usize,
    /// Where the pages are, in DIPs.
    slide: Spring,
    selected: Option<usize>,
    hover: Option<usize>,
    /// Where the button went down, and how far the pages were dragged.
    press: Option<(f32, f32)>,
    dragged: f32,
    wheel: f32,
}

pub(crate) fn toggle(look: &AppearanceConfig) {
    popup::toggle(TITLE, look, |env, _| {
        let (tx, found) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (hwnd, halt) = (env.hwnd.0 as isize, stop.clone());
        let side = (env.px(ICON) as u32).clamp(32, 256);
        let _ = std::thread::Builder::new().name("launchpad-icons".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut apps = start_apps();
            apps.sort_by(|a, b| a.key.cmp(&b.key));
            let paths: Vec<String> = apps.iter().map(|a| a.path.clone()).collect();
            let _ = tx.send(Found::Apps(apps));
            popup::post_wake(hwnd);
            for (i, path) in paths.iter().enumerate() {
                if halt.load(Ordering::Relaxed) {
                    break;
                }
                if let Some((pixels, side)) = icon_pixels(path, side) {
                    if tx.send(Found::Icon(i, pixels, side)).is_err() {
                        break;
                    }
                    popup::post_wake(hwnd);
                }
            }
            unsafe { CoUninitialize() };
        });
        let area = env.geo.monitor;
        let back = Backdrop::new(area);
        if back.is_some() {
            // The icons go in front.
            unsafe {
                let _ = SetWindowPos(env.hwnd, windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        let size = |v: i32| v as f32 / env.scale;
        Some(Launchpad {
            back,
            open: true,
            alpha: 0.0,
            zoom: Spring::new(118.0),
            grid: Grid::new(size(area.right - area.left), size(area.bottom - area.top)),
            apps: Vec::new(),
            shown: Vec::new(),
            icons: Vec::new(),
            fresh: Vec::new(),
            loading: true,
            found,
            stop,
            query: String::new(),
            page: 0,
            slide: Spring::new(0.0),
            selected: None,
            hover: None,
            press: None,
            dragged: 0.0,
            wheel: 0.0,
        })
    });
}

impl Drop for Launchpad {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Launchpad {
    fn receive(&mut self, gfx: &Gfx) -> bool {
        let mut any = false;
        while let Ok(found) = self.found.try_recv() {
            any = true;
            match found {
                Found::Apps(apps) => {
                    self.icons = apps.iter().map(|_| None).collect();
                    self.fresh = vec![0.0; apps.len()];
                    self.apps = apps;
                    self.loading = false;
                    self.filter();
                }
                Found::Icon(i, pixels, side) => {
                    if let Some(slot) = self.icons.get_mut(i) {
                        *slot = gfx.create_bitmap(&pixels, side);
                    }
                }
            }
        }
        any
    }

    fn filter(&mut self) {
        self.shown = matching(&self.apps, &self.query);
        // With something typed, Enter opens the first one.
        self.selected = (!self.query.trim().is_empty() && !self.shown.is_empty()).then_some(0);
        self.hover = None;
        self.go(0);
        self.slide = Spring::new(0.0);
    }

    fn go(&mut self, page: usize) {
        self.page = page.min(self.grid.pages(self.shown.len()) - 1);
    }

    fn select(&mut self, i: usize) {
        if self.shown.is_empty() {
            return;
        }
        let i = i.min(self.shown.len() - 1);
        self.selected = Some(i);
        self.go(i / self.grid.per_page());
    }

    fn launch(&mut self, place: usize) {
        if let Some(app) = self.shown.get(place).and_then(|&i| self.apps.get(i)) {
            apps::open(&app.path, &[]);
            self.open = false;
        }
    }

    fn key(&mut self, key: u16) -> bool {
        let per_page = self.grid.per_page();
        let now = self.selected;
        let step = |by: isize| now.map_or(0, |i| i.saturating_add_signed(by));
        match key {
            k if k == VK_ESCAPE.0 => {
                if self.query.is_empty() {
                    self.open = false;
                } else {
                    self.query.clear();
                    self.filter();
                }
            }
            k if k == VK_BACK.0 => {
                self.query.pop();
                self.filter();
            }
            k if k == VK_RETURN.0 => {
                if let Some(i) = self.selected {
                    self.launch(i);
                }
            }
            k if k == VK_LEFT.0 => self.select(step(-1)),
            k if k == VK_RIGHT.0 => self.select(step(1)),
            k if k == VK_UP.0 => self.select(step(-(self.grid.columns as isize))),
            k if k == VK_DOWN.0 => self.select(step(self.grid.columns as isize)),
            k if k == VK_PRIOR.0 => self.go(self.page.saturating_sub(1)),
            k if k == VK_NEXT.0 => self.go(self.page + 1),
            k if k == VK_HOME.0 => self.select(0),
            k if k == VK_END.0 => self.select(self.shown.len().max(per_page)),
            _ => return false,
        }
        true
    }

    /// The dots under the grid, if there is more than one page.
    fn dot(&self, page: usize) -> Option<(f32, f32)> {
        let pages = self.grid.pages(self.shown.len());
        (pages > 1 && page < pages).then(|| (self.grid.w / 2.0 + (page as f32 - (pages - 1) as f32 / 2.0) * 20.0, self.grid.h - 42.0))
    }

    fn click(&mut self, x: f32, y: f32) {
        let pages = self.grid.pages(self.shown.len());
        if let Some(page) = (0..pages).find(|&i| self.dot(i).is_some_and(|(cx, cy)| (x - cx).abs() < 10.0 && (y - cy).abs() < 14.0)) {
            self.go(page);
        } else if let Some(i) = self.grid.at(x, y, self.page, self.shown.len()) {
            self.launch(i);
        } else if !contains(&self.search(), x, y) {
            self.open = false;
        }
    }

    fn search(&self) -> Rect {
        let cx = self.grid.w / 2.0;
        rect(cx - SEARCH_W / 2.0, SEARCH_TOP, cx + SEARCH_W / 2.0, SEARCH_TOP + SEARCH_H)
    }

    fn draw_app(&self, p: &Painter, place: usize, accent: crate::gfx::Color) {
        let Some(app) = self.shown.get(place).and_then(|&i| self.apps.get(i)) else { return };
        let i = self.shown[place];
        let r = self.grid.cell(place);
        let cx = (r.left + r.right) / 2.0;
        let top = r.top + (r.bottom - r.top - ICON - 30.0) / 2.0;
        let white = rgba(1.0, 1.0, 1.0, 1.0);
        let icon = rect(cx - ICON / 2.0, top, cx + ICON / 2.0, top + ICON);
        if self.selected == Some(place) {
            p.fill_round_rect(inflate(icon, 9.0), 18.0, accent, 0.45);
        } else if self.hover == Some(place) {
            p.fill_round_rect(inflate(icon, 9.0), 18.0, white, 0.12);
        }
        match self.icons.get(i).and_then(|b| b.as_ref()) {
            Some(bitmap) => p.bitmap(bitmap, icon, self.fresh[i]),
            None => p.fill_round_rect(inflate(icon, -4.0), 14.0, white, 0.08),
        }
        let name = rect(r.left + 6.0, top + ICON + 8.0, r.right - 6.0, top + ICON + 28.0);
        // A soft shadow, to read it on any wallpaper.
        p.text(&app.name, Font::Body, rect(name.left, name.top + 1.0, name.right, name.bottom + 1.0), Align::Center, rgba(0.0, 0.0, 0.0, 1.0), 0.55);
        p.text(&app.name, Font::Body, name, Align::Center, white, 1.0);
    }
}

impl View for Launchpad {
    fn place(&self, env: &Env) -> (POINT, (f32, f32), f32) {
        if let Some(back) = &self.back {
            back.show(self.alpha);
        }
        let m = env.geo.monitor;
        (POINT { x: m.left, y: m.top }, (self.grid.w, self.grid.h), self.alpha)
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut moving = approach(&mut self.alpha, if self.open { 1.0 } else { 0.0 }, dt, if self.open { 14.0 } else { 20.0 });
        moving |= self.zoom.step(if self.open { 100.0 } else { 116.0 }, dt);
        if self.press.is_none() || self.dragged == 0.0 {
            moving |= self.slide.step(self.page as f32 * self.grid.w, dt);
        }
        for (v, _) in self.fresh.iter_mut().zip(&self.icons).filter(|(_, b)| b.is_some()) {
            moving |= approach(v, 1.0, dt, 14.0);
        }
        moving
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        let g = &self.grid;
        let white = rgba(1.0, 1.0, 1.0, 1.0);
        let k = self.zoom.value / 100.0;
        let at = self.slide.value + self.dragged;
        p.placed(g.w * (1.0 - k) / 2.0, g.h * (1.0 - k) / 2.0, k, |p| {
            let first = (at / g.w).floor().max(0.0) as usize * g.per_page();
            p.placed(-at, 0.0, 1.0, |p| {
                for place in first..(first + 2 * g.per_page()).min(self.shown.len()) {
                    let r = g.cell(place);
                    if r.right > at && r.left < at + g.w {
                        self.draw_app(p, place, pal.accent);
                    }
                }
            });
        });
        let s = self.search();
        p.fill_round_rect(s, 9.0, rgba(1.0, 1.0, 1.0, 1.0), 0.16);
        p.stroke_round_rect(inflate(s, -0.5), 8.5, white, 0.18, 1.0);
        p.text(&glyph::SEARCH.to_string(), Font::IconSmall, rect(s.left + 6.0, s.top, s.left + 32.0, s.bottom), Align::Center, white, 0.7);
        let text = rect(s.left + 34.0, s.top, s.right - 10.0, s.bottom);
        if self.query.is_empty() {
            p.text(t!("Search apps"), Font::Body, text, Align::Left, white, 0.6);
        } else {
            p.text(&self.query, Font::Body, text, Align::Left, white, 1.0);
        }
        let caret = (text.left + if self.query.is_empty() { -2.0 } else { p.measure(Font::Body, &self.query) + 1.0 }).min(text.right);
        p.fill_round_rect(rect(caret, s.top + 9.0, caret + 1.5, s.bottom - 9.0), 0.0, white, 0.9);
        if self.shown.is_empty() && !self.loading {
            p.text(t!("No app with that name"), Font::Title, rect(0.0, g.h / 2.0 - 20.0, g.w, g.h / 2.0 + 20.0), Align::Center, white, 0.7);
        }
        for page in 0..g.pages(self.shown.len()) {
            if let Some((x, y)) = self.dot(page) {
                p.fill_circle(x, y, 4.0, white, if page == self.page { 0.95 } else { 0.35 });
            }
        }
    }

    fn on(&mut self, event: Event, env: &Env, gfx: &Gfx) -> bool {
        match event {
            Event::Wake => self.receive(gfx),
            Event::Move(x, y) => {
                if let Some((from, _)) = self.press {
                    let far = from - x;
                    if self.dragged != 0.0 || far.abs() > SLOP {
                        // Past the ends it gives way, but less.
                        let (first, last) = (self.page == 0, self.page + 1 == self.grid.pages(self.shown.len()));
                        self.dragged = if (first && far < 0.0) || (last && far > 0.0) { far / 3.0 } else { far };
                        self.hover = None;
                        return true;
                    }
                }
                let hover = self.grid.at(x, y, self.page, self.shown.len());
                let changed = hover != self.hover;
                self.hover = hover;
                changed
            }
            Event::Leave => self.hover.take().is_some(),
            Event::Down(x, y) => {
                self.press = Some((x, y));
                self.dragged = 0.0;
                false
            }
            Event::Up(x, y) => {
                if self.press.take().is_none() {
                    return false;
                }
                let dragged = std::mem::take(&mut self.dragged);
                if dragged == 0.0 {
                    self.click(x, y);
                    return true;
                }
                // From where it was let go.
                self.slide.value += dragged;
                if dragged > TURN {
                    self.go(self.page + 1);
                } else if dragged < -TURN {
                    self.go(self.page.saturating_sub(1));
                }
                true
            }
            Event::Wheel(notches) => {
                self.wheel += notches;
                if self.wheel.abs() < 1.0 {
                    return false;
                }
                let back = std::mem::take(&mut self.wheel) > 0.0;
                self.go(if back { self.page.saturating_sub(1) } else { self.page + 1 });
                true
            }
            Event::Char(c) if !c.is_control() => {
                self.query.push(c);
                self.filter();
                true
            }
            Event::Key(key) => self.key(key),
            Event::Close => {
                self.open = false;
                true
            }
            // Another resolution: what was drawn is no longer good.
            Event::Screen => {
                let m = env.geo.monitor;
                let size = ((m.right - m.left) as f32 / env.scale, (m.bottom - m.top) as f32 / env.scale);
                if size != (self.grid.w, self.grid.h) {
                    self.open = false;
                }
                true
            }
            Event::Char(_) | Event::Tick => false,
        }
    }

    fn over(&self) -> bool {
        !self.open && self.alpha <= 0.0
    }
}

/// The blurred screen, behind the icons.
struct Backdrop {
    hwnd: HWND,
    surface: Surface,
    at: POINT,
}

impl Backdrop {
    fn new(area: RECT) -> Option<Self> {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let surface = Surface::new(w, h).ok()?;
        let (small, sw, sh) = copy_screen(area)?;
        let mut own = Gfx::new(96.0).ok()?;
        let image = own.image(&small, sw, sh)?;
        let whole = rect(0.0, 0.0, w as f32, h as f32);
        own.frame(&surface, |p| {
            p.image(&image, whole, 0.0, 1.0);
            p.fill_round_rect(whole, 0.0, rgba(0.0, 0.0, 0.0, 1.0), 0.38);
        })
        .ok()?;
        let hwnd = popup::create("Launchpad background", Kind::Behind).ok()?;
        Some(Self { hwnd, surface, at: POINT { x: area.left, y: area.top } })
    }

    fn show(&self, alpha: f32) {
        if self.surface.present(self.hwnd, self.at, alpha).is_ok() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The screen, small and blurred: opaque BGRA pixels, width and height.
fn copy_screen(area: RECT) -> Option<(Vec<u8>, u32, u32)> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let (sw, sh) = ((w / BLUR_SCALE).max(1), (h / BLUR_SCALE).max(1));
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap);
        let screen = GetDC(None);
        SetStretchBltMode(dc, HALFTONE);
        let done = StretchBlt(dc, 0, 0, sw, sh, screen, area.left, area.top, w, h, SRCCOPY).as_bool();
        ReleaseDC(None, screen);
        let _ = GdiFlush();
        let pixels = done.then(|| std::slice::from_raw_parts(bits as *const u8, (sw * sh * 4) as usize).to_vec());
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        let mut pixels = pixels?;
        blur(&mut pixels, sw as usize, sh as usize, 5);
        Some((pixels, sw as u32, sh as u32))
    }
}

/// Three averages in a row look like a real blur. It also leaves it opaque.
fn blur(pixels: &mut [u8], w: usize, h: usize, radius: usize) {
    let mut line = vec![[0u32; 3]; w.max(h)];
    let mut pass = |pixels: &mut [u8], start: usize, step: usize, len: usize| {
        for (i, px) in line[..len].iter_mut().enumerate() {
            let o = start + i * step;
            *px = [pixels[o].into(), pixels[o + 1].into(), pixels[o + 2].into()];
        }
        let at = |i: isize| line[i.clamp(0, len as isize - 1) as usize];
        let r = radius as isize;
        let mut sum = [0u32; 3];
        for i in -r..=r {
            (0..3).for_each(|c| sum[c] += at(i)[c]);
        }
        for i in 0..len as isize {
            let o = start + i as usize * step;
            for c in 0..3 {
                pixels[o + c] = (sum[c] / (2 * radius as u32 + 1)) as u8;
                sum[c] = sum[c] + at(i + r + 1)[c] - at(i - r)[c];
            }
            pixels[o + 3] = 255;
        }
    };
    for _ in 0..3 {
        (0..h).for_each(|y| pass(pixels, y * w * 4, 4, w));
        (0..w).for_each(|x| pass(pixels, x * 4, w * 4, h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> StartApp {
        StartApp { name: name.into(), key: crate::fold(name), path: String::new() }
    }

    #[test]
    fn the_grid_fits_on_any_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (3440.0, 1440.0), (800.0, 600.0), (1080.0, 1920.0)] {
            let g = Grid::new(w, h);
            let last = g.cell(g.per_page() - 1);
            assert!(g.left >= 0.0 && last.right <= w + 0.1 && last.bottom <= h - 60.0, "{w}x{h}: {g:?}");
            for i in [0, 1, g.per_page() - 1, g.per_page() + 2] {
                let r = g.cell(i);
                let page = i / g.per_page();
                let x = (r.left + r.right) / 2.0 - page as f32 * w;
                assert_eq!(g.at(x, (r.top + r.bottom) / 2.0, page, 500), Some(i));
            }
            assert_eq!((g.pages(0), g.pages(g.per_page()), g.pages(g.per_page() + 1)), (1, 1, 2));
        }
    }

    #[test]
    fn typing_puts_first_what_starts_with_it() {
        let apps = [app("Paint"), app("Microsoft Paint 3D"), app("Repaint"), app("Word")];
        assert_eq!(matching(&apps, "PAI"), [0, 1, 2]);
        assert_eq!(matching(&apps, " "), [0, 1, 2, 3]);
        assert!(matching(&apps, "zzz").is_empty());
    }

    #[test]
    fn a_blur_keeps_flat_colors() {
        let mut pixels = [10u8, 200, 30, 0].repeat(24 * 9);
        blur(&mut pixels, 24, 9, 5);
        assert!(pixels.chunks(4).all(|p| p == [10, 200, 30, 255]));
        // And a line spreads out.
        let mut pixels = vec![0u8; 24 * 9 * 4];
        (0..9).for_each(|y| pixels[(y * 24 + 12) * 4] = 255);
        blur(&mut pixels, 24, 9, 2);
        assert!(pixels[(4 * 24 + 12) * 4] < 120 && pixels[(4 * 24 + 10) * 4] > 10);
    }
}
