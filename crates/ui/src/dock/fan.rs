//! The latest downloads, which come out of their icon in the Dock in a fan, like
//! the stacks on a Mac. Each one opens with a click and can be dragged to
//! another app.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

use kyse_core::AppearanceConfig;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use super::warp::Way;
use super::{apps, icons};
use crate::gfx::{contains, rect, width, Align, Font, Gfx, Painter, Rect};
use crate::glyph;
use crate::popup::{self, Env, Event, View};
use crate::theme::Palette;

pub(crate) const TITLE: &str = "Downloads";
/// At most this many files, plus the one that opens the folder.
const MOST: usize = 9;
const ICON: f32 = 48.0;
const STEP: f32 = 58.0;
/// How far the last one bends, for each step squared.
const BEND: f32 = 1.05;
const LABEL_H: f32 = 26.0;
const LABEL_W: f32 = 230.0;
/// Room around everything.
const EDGE: f32 = 24.0;
/// Seconds each one takes, and how much later than the one before it starts.
const TRIP: f32 = 0.30;
const DELAY: f32 = 0.022;
const DRAG: f32 = 6.0;

pub fn downloads() -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text.map(PathBuf::from)
    }
}

/// The latest ones first. What the browser hasn't finished isn't counted.
fn latest(folder: &std::path::Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut all: Vec<(SystemTime, PathBuf)> = dir
        .flatten()
        .filter(|e| !unfinished(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    all.truncate(MOST);
    all.into_iter().map(|(_, path)| path).collect()
}

fn unfinished(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "desktop.ini" || name.starts_with('.') || [".crdownload", ".part", ".partial", ".tmp", ".opdownload"].iter().any(|end| name.ends_with(end))
}

/// How the fan opens from the icon.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shape {
    way: Way,
    /// 1 to the right, −1 to the left.
    bend: f32,
    count: usize,
}

impl Shape {
    /// The center of each one, from the icon in the Dock.
    fn spot(&self, i: usize) -> (f32, f32) {
        let n = i as f32;
        match self.way {
            Way::Down => (self.bend * BEND * n * n, -(n + 1.0) * STEP - 14.0),
            Way::Left | Way::Right => {
                let side = if self.way == Way::Left { 1.0 } else { -1.0 };
                (side * 74.0, (n - (self.count as f32 - 1.0) / 2.0) * STEP)
            }
        }
    }

    /// The names go on the side away from the bend.
    fn label_on_left(&self) -> bool {
        match self.way {
            Way::Down => self.bend > 0.0,
            Way::Left => false,
            Way::Right => true,
        }
    }

    /// What it takes, with the icon in the Dock at (0, 0).
    fn bounds(&self) -> Rect {
        let mut r = rect(-ICON / 2.0, -ICON / 2.0, ICON / 2.0, ICON / 2.0);
        let (left, right) = if self.label_on_left() { (LABEL_W + 10.0, 0.0) } else { (0.0, LABEL_W + 10.0) };
        for (x, y) in (0..self.count).map(|i| self.spot(i)) {
            r.left = r.left.min(x - ICON / 2.0 - left);
            r.right = r.right.max(x + ICON / 2.0 + right);
            r.top = r.top.min(y - ICON / 2.0);
            r.bottom = r.bottom.max(y + ICON / 2.0);
        }
        crate::gfx::inflate(r, EDGE)
    }
}

/// How far each one is, from 0 to 1, a little past the end before settling.
fn progress(clock: f32, i: usize) -> f32 {
    let t = ((clock - i as f32 * DELAY) / TRIP).clamp(0.0, 1.0);
    const OVER: f32 = 1.1;
    let u = t - 1.0;
    1.0 + (OVER + 1.0) * u.powi(3) + OVER * u * u
}

struct Fan {
    /// Center of the icon in the Dock (px).
    from: POINT,
    shape: Shape,
    folder: PathBuf,
    files: Vec<PathBuf>,
    names: Vec<String>,
    pictures: Vec<Option<ID2D1Bitmap>>,
    found: Receiver<(usize, Vec<u8>, u32)>,
    open: bool,
    clock: f32,
    selected: Option<usize>,
    press: Option<(usize, f32, f32)>,
}

pub(crate) fn is_open() -> bool {
    popup::window(TITLE).is_some()
}

/// Opens the fan from the icon (px), or closes it.
pub(crate) fn toggle(icon: RECT, way: Way, look: &AppearanceConfig) {
    popup::toggle(TITLE, look, move |env, _| {
        let folder = downloads()?;
        let files = latest(&folder);
        let (tx, found) = mpsc::channel();
        let (hwnd, side, paths) = (env.hwnd.0 as isize, (env.px(ICON) as u32).clamp(32, 256), files.clone());
        let _ = std::thread::Builder::new().name("dock-downloads".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            for (i, path) in paths.iter().enumerate() {
                let picture = icons::thumbnail(&path.to_string_lossy(), side);
                if picture.is_some_and(|(pixels, side)| tx.send((i, pixels, side)).is_err()) {
                    break;
                }
                popup::post_wake(hwnd);
            }
            unsafe { CoUninitialize() };
        });
        let from = POINT { x: (icon.left + icon.right) / 2, y: (icon.top + icon.bottom) / 2 };
        // Near the right edge it bends the other way.
        let room = (env.geo.work.right - from.x) as f32 / env.scale;
        let mut names: Vec<String> = files.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
        names.push(t!("Open in File Explorer").into());
        Some(Fan {
            from,
            shape: Shape { way, bend: if room < 160.0 { -1.0 } else { 1.0 }, count: names.len() },
            folder,
            pictures: files.iter().map(|_| None).collect(),
            files,
            names,
            found,
            open: true,
            clock: 0.0,
            selected: None,
            press: None,
        })
    });
}

impl Fan {
    fn full(&self) -> f32 {
        TRIP + self.shape.count as f32 * DELAY
    }

    /// Where each one is now: center and size, from the window's corner.
    fn now(&self, i: usize) -> (f32, f32, f32) {
        let b = self.shape.bounds();
        let k = progress(self.clock, i);
        let (x, y) = self.shape.spot(i);
        (x * k - b.left, y * k - b.top, 0.35 + 0.65 * k)
    }

    fn label(&self, i: usize) -> Rect {
        let (x, y, _) = self.now(i);
        let w = (width(Font::Body, &self.names[i]) + 20.0).min(LABEL_W);
        let gap = ICON / 2.0 + 10.0;
        if self.shape.label_on_left() {
            rect(x - gap - w, y - LABEL_H / 2.0, x - gap, y + LABEL_H / 2.0)
        } else {
            rect(x + gap, y - LABEL_H / 2.0, x + gap + w, y + LABEL_H / 2.0)
        }
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.names.len()).find(|&i| {
            let (cx, cy, _) = self.now(i);
            let icon = rect(cx - ICON / 2.0, cy - STEP / 2.0, cx + ICON / 2.0, cy + STEP / 2.0);
            contains(&icon, x, y) || contains(&self.label(i), x, y)
        })
    }

    fn choose(&mut self, i: usize) {
        let path = self.files.get(i).unwrap_or(&self.folder);
        apps::open(&path.to_string_lossy(), &[]);
        self.open = false;
    }
}

impl View for Fan {
    fn place(&self, env: &Env) -> (POINT, (f32, f32), f32) {
        let b = self.shape.bounds();
        (POINT { x: self.from.x + env.px(b.left), y: self.from.y + env.px(b.top) }, (b.right - b.left, b.bottom - b.top), 1.0)
    }

    fn step(&mut self, dt: f32) -> bool {
        let full = self.full();
        if crate::theme::reduced_motion() {
            self.clock = if self.open { full } else { 0.0 };
            return false;
        }
        let before = self.clock;
        self.clock = (self.clock + if self.open { dt } else { -dt * 1.5 }).clamp(0.0, full);
        self.clock != before || (self.open && self.clock < full)
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        // From the last one, so that the first ones stay on top.
        for i in (0..self.names.len()).rev() {
            let k = progress(self.clock, i).clamp(0.0, 1.0);
            if k <= 0.0 {
                continue;
            }
            let (x, y, scale) = self.now(i);
            let half = ICON / 2.0 * scale;
            let r = rect(x - half, y - half, x + half, y + half);
            let picture = self.pictures.get(i).and_then(|b| b.as_ref());
            match picture {
                Some(bitmap) => p.bitmap(bitmap, r, k),
                None => {
                    p.fill_round_rect(r, 12.0 * scale, pal.layer, 0.96 * k);
                    p.stroke_round_rect(r, 12.0 * scale, pal.stroke, k, 1.0);
                    let icon = if i < self.files.len() { glyph::DOCUMENT } else { glyph::FOLDER_OPEN };
                    p.text(&icon.to_string(), Font::Icon, r, Align::Center, pal.text, k);
                }
            }
            // The names at the end, when they are almost there.
            let shown = ((k - 0.7) / 0.3).clamp(0.0, 1.0);
            let label = self.label(i);
            let selected = self.selected == Some(i);
            p.fill_round_rect(label, LABEL_H / 2.0, if selected { pal.accent } else { pal.layer }, 0.95 * shown);
            p.stroke_round_rect(label, LABEL_H / 2.0, pal.stroke, shown, 1.0);
            let ink = if selected { pal.on_accent } else { pal.text };
            p.text(&self.names[i], Font::Body, rect(label.left + 9.0, label.top, label.right - 8.0, label.bottom), Align::Center, ink, shown);
        }
    }

    fn on(&mut self, event: Event, env: &Env, gfx: &Gfx) -> bool {
        match event {
            Event::Wake => {
                while let Ok((i, pixels, side)) = self.found.try_recv() {
                    self.pictures[i] = gfx.create_bitmap(&pixels, side);
                }
                true
            }
            Event::Move(x, y) => {
                if let Some((i, x0, y0)) = self.press {
                    if i < self.files.len() && (x - x0).hypot(y - y0) > DRAG {
                        self.press = None;
                        unsafe {
                            let _ = ReleaseCapture();
                            // Dragging needs more of COM than the rest.
                            if OleInitialize(None).is_ok() {
                                crate::shelf::drag_out(env.hwnd, &self.files[i..=i]);
                                OleUninitialize();
                            }
                        }
                        self.open = false;
                        return true;
                    }
                }
                let selected = self.at(x, y);
                let changed = selected != self.selected;
                self.selected = selected;
                changed
            }
            Event::Leave => self.selected.take().is_some(),
            Event::Down(x, y) => {
                self.press = self.at(x, y).map(|i| (i, x, y));
                false
            }
            Event::Up(x, y) => {
                let pressed = self.press.take();
                match self.at(x, y) {
                    Some(i) if pressed.is_some_and(|(p, ..)| p == i) => self.choose(i),
                    None => self.open = false,
                    _ => {}
                }
                true
            }
            Event::Key(key) => {
                let last = self.names.len() - 1;
                match key {
                    k if k == VK_ESCAPE.0 => self.open = false,
                    k if k == VK_UP.0 => self.selected = Some(self.selected.map_or(0, |i| (i + 1).min(last))),
                    k if k == VK_DOWN.0 => self.selected = Some(self.selected.map_or(0, |i| i.saturating_sub(1))),
                    k if k == VK_RETURN.0 => {
                        if let Some(i) = self.selected {
                            self.choose(i);
                        }
                    }
                    _ => return false,
                }
                true
            }
            Event::Close | Event::Screen => {
                self.open = false;
                true
            }
            Event::Wheel(_) | Event::Char(_) | Event::Tick => false,
        }
    }

    fn over(&self) -> bool {
        !self.open && self.clock <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_its_window() {
        for way in [Way::Down, Way::Left, Way::Right] {
            for bend in [1.0, -1.0] {
                let shape = Shape { way, bend, count: MOST + 1 };
                let b = shape.bounds();
                for i in 0..shape.count {
                    let (x, y) = shape.spot(i);
                    assert!(x - ICON / 2.0 > b.left && x + ICON / 2.0 < b.right && y - ICON / 2.0 > b.top && y + ICON / 2.0 < b.bottom);
                    let end = if shape.label_on_left() { x - ICON / 2.0 - 10.0 - LABEL_W } else { x + ICON / 2.0 + 10.0 + LABEL_W };
                    assert!(end >= b.left && end <= b.right);
                }
            }
        }
    }

    #[test]
    fn each_one_leaves_after_the_one_before() {
        assert!(progress(0.0, 0).abs() < 1e-4);
        assert!(progress(0.1, 0) > progress(0.1, 3));
        assert!((progress(TRIP + 5.0 * DELAY, 5) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn half_downloaded_files_do_not_count() {
        assert!(unfinished("Movie.mkv.crdownload") && unfinished("desktop.ini") && unfinished("a.PART"));
        assert!(!unfinished("partial report.pdf"));
    }
}
