//! Floating button inside the taskbar that opens the settings panel. It goes
//! where Settings says or where it is dropped when dragged; by default, at the
//! start of the taskbar, or next to the clock if the Start button is there. At
//! the start and with the island in the taskbar too, it goes next to it and
//! follows it with a spring when its width changes.

use anyhow::Result;
use kyse_core::{Config, LauncherPlace};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};

use crate::anim::{approach, Spring};
use crate::gfx::{mix, rect, rgba, Align, Color, Font, Gfx, Surface};
use crate::island::pill_background;
use crate::screen::{self, Geometry};
use crate::theme::island::{AWAKE, BORDER, BORDER_HOVER, FILL, FILL_HOVER, TEXT};

/// Spacing between the island and the button.
pub const GAP: f32 = 8.0;
/// The lowest opacity that still receives the mouse on the whole surface.
const CLICKABLE: f32 = 0.01;
const PILL_H: f32 = 30.0;
/// What the button takes up with its spacing (the island goes after it if it is
/// on the left).
pub const SLOT: f32 = PILL_H + GAP;

/// How far the mouse has to move (DIPs) for it to be a drag and not a click.
const DRAG: f32 = 5.0;

/// Where it really goes: resolves the automatic position.
fn place(cfg: &Config) -> LauncherPlace {
    match cfg.taskbar.launcher_place {
        LauncherPlace::Auto if screen::start_button_first() => LauncherPlace::Tray,
        LauncherPlace::Auto => LauncherPlace::Start,
        place => place,
    }
}

/// Is it at the start of the taskbar, where the island goes too?
pub fn at_start(cfg: &Config) -> bool {
    cfg.taskbar.launcher && place(cfg) == LauncherPlace::Start
}

/// What the island leaves free before the clock: only space, or the button too.
pub fn room_at_tray(cfg: &Config) -> f32 {
    GAP + if cfg.taskbar.launcher && place(cfg) == LauncherPlace::Tray { SLOT } else { 0.0 }
}

/// Where the button is if it was dropped by hand on a horizontal taskbar: its
/// two ends (screen px). The island keeps clear of it.
pub fn dropped(geo: &Geometry, cfg: &Config) -> Option<(f32, f32)> {
    if !cfg.taskbar.launcher || place(cfg) != LauncherPlace::Custom || geo.edge.vertical() {
        return None;
    }
    let size = PILL_H * geo.scale();
    let track = Track { start: geo.bar.left as f32, end: geo.bar.right as f32, tray: None, size, margin: 0.0, gap: 0.0 };
    let start = track.spot(LauncherPlace::Custom, cfg.taskbar.launcher_at);
    Some((start, start + size))
}

/// A stretch of the taskbar: where it starts and ends, where the clock area
/// starts and what the button takes up (px).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    start: f32,
    end: f32,
    tray: Option<f32>,
    size: f32,
    /// Distance from the edge of the taskbar, and from the clock.
    margin: f32,
    gap: f32,
}

impl Track {
    fn spot(&self, place: LauncherPlace, at: f32) -> f32 {
        let last = (self.end - self.size).max(self.start);
        let spot = match place {
            LauncherPlace::Auto | LauncherPlace::Start => self.start + self.margin,
            LauncherPlace::Center => (self.start + self.end - self.size) / 2.0,
            LauncherPlace::Tray => self.tray.unwrap_or(self.end) - self.size - self.gap,
            LauncherPlace::Custom => self.start + if at.is_finite() { at } else { 0.0 } * (last - self.start),
        };
        spot.clamp(self.start, last)
    }

    /// The other way round: the part of the taskbar that point falls in.
    fn part(&self, spot: f32) -> f32 {
        let room = self.end - self.size - self.start;
        if room > 0.0 { ((spot - self.start) / room).clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// The button, while it is held down.
#[derive(Debug, Clone, Copy)]
struct Press {
    /// Where the mouse was, and how far from there to the start of the button.
    from: i32,
    grab: f32,
    moved: bool,
}

pub struct Launcher {
    pub hwnd: HWND,
    surface: Surface,
    scale: f32,
    bar_left: i32,
    top: i32,
    /// Vertical taskbar: `x` goes along the taskbar from top to bottom.
    vertical: bool,
    pill_w: f32,
    /// Where it goes and where it can move.
    place: LauncherPlace,
    at: f32,
    track: Track,
    press: Option<Press>,
    /// The button goes after the island (if not, before it).
    after_island: bool,

    x: Spring,
    placed: bool,
    hovered: bool,
    /// Kyse paused: the button shows the pause icon.
    paused: bool,
    /// The panel is open (the button stays highlighted).
    pub open: bool,
    keep_awake: bool,
    /// What is chosen in Settings: whether to show it, icon, background and color.
    enabled: bool,
    icon: char,
    background: bool,
    color: Color,
    /// Time left of "keep awake" ("45 min"), if it has a duration.
    awake_left: Option<String>,
    tips: Option<crate::tooltip::Tooltips>,
    highlight: f32,
    alpha: f32,
    target_alpha: f32,

    window_visible: bool,
    was_animating: bool,
    dirty: bool,
}

impl Launcher {
    pub fn new(hwnd: HWND, geo: &Geometry, cfg: &Config) -> Result<Self> {
        let mut launcher = Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            scale: 1.0,
            bar_left: 0,
            top: 0,
            vertical: false,
            pill_w: 0.0,
            place: LauncherPlace::Start,
            at: 0.0,
            track: Track { start: 0.0, end: 0.0, tray: None, size: 0.0, margin: 0.0, gap: 0.0 },
            press: None,
            after_island: true,
            x: Spring::new(0.0),
            placed: false,
            hovered: false,
            paused: false,
            open: false,
            keep_awake: false,
            enabled: true,
            icon: kyse_core::LauncherIcon::default().glyph(),
            background: true,
            color: TEXT,
            awake_left: None,
            tips: crate::tooltip::Tooltips::new(hwnd),
            highlight: 0.0,
            alpha: 0.0,
            target_alpha: 0.0,
            window_visible: false,
            was_animating: false,
            dirty: true,
        };
        launcher.relayout(geo, cfg)?;
        Ok(launcher)
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            self.dirty = true;
            self.update_tooltip();
        }
    }

    /// "Keep awake" countdown, for the tooltip.
    pub fn set_awake_left(&mut self, left: Option<String>) {
        if self.awake_left != left {
            self.awake_left = left;
            self.update_tooltip();
        }
    }

    /// The button only has an icon (and an amber dot): the tooltip says what it is
    /// and what the dot means.
    fn update_tooltip(&mut self) {
        let text = match (self.keep_awake, &self.awake_left) {
            _ if self.paused => t!("Kyse is paused\nOpen the panel to resume it").to_string(),
            (false, _) => t!("Kyse Settings").to_string(),
            (true, None) => t!("Kyse Settings\nKeep awake: on").to_string(),
            (true, Some(left)) => tf!("Kyse Settings\nKeep awake: {left} left"),
        };
        let zone = windows::Win32::Foundation::RECT { left: 0, top: 0, right: self.surface.width, bottom: self.surface.height };
        if let Some(tips) = &mut self.tips {
            tips.set(1, Some((zone, &text)));
        }
    }

    pub fn relayout(&mut self, geo: &Geometry, cfg: &Config) -> Result<()> {
        let s = geo.scale();
        self.keep_awake = cfg.keep_awake.enabled;
        let bar = &cfg.taskbar;
        self.enabled = bar.launcher;
        self.icon = bar.launcher_icon.glyph();
        self.background = bar.launcher_background;
        self.color = match bar.launcher_color.rgb() {
            Some(rgb) => rgba(((rgb >> 16) & 0xFF) as f32 / 255.0, ((rgb >> 8) & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0, 1.0),
            None => crate::theme::accent_on_dark(),
        };
        // Only the wheel: a circle as tall as the pill.
        self.pill_w = PILL_H;
        let vertical = geo.edge.vertical();
        let along = ((self.pill_w + 2.0) * s).ceil() as i32;
        let (w_px, h_px) = if vertical { ((geo.bar.right - geo.bar.left).max(1), along) } else { (along, geo.bar.bottom - geo.bar.top) };
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px.max(1))?;
        }
        if self.scale != s || self.bar_left != geo.bar.left || self.vertical != vertical {
            self.placed = false; // place it again without animation
        }
        self.vertical = vertical;
        self.scale = s;
        self.bar_left = geo.bar.left;
        self.top = geo.bar.top;
        self.place = place(cfg);
        self.at = bar.launcher_at;
        let (start, end) = if vertical { (geo.bar.top, geo.bar.bottom) } else { (geo.bar.left, geo.bar.right) };
        self.track = Track {
            start: start as f32,
            end: end as f32,
            tray: self.tray(),
            size: self.pill_w * s,
            margin: bar.left_margin * s,
            gap: GAP * s,
        };
        self.after_island = self.place == LauncherPlace::Start && cfg.taskbar.launcher_side == kyse_core::LauncherSide::Right;
        self.dirty = true;
        self.update_tooltip();
        Ok(())
    }

    fn tray(&self) -> Option<f32> {
        // It only needs to be known if it goes there.
        (self.place == LauncherPlace::Tray).then(|| screen::tray_start(self.vertical)).flatten().map(|x| x as f32)
    }

    /// The clock area grows and shrinks with its icons: the button follows it.
    pub fn follow_tray(&mut self) -> bool {
        let tray = self.tray();
        std::mem::replace(&mut self.track.tray, tray) != tray
    }

    /// Where the button starts along the taskbar (screen px): its left edge or,
    /// with a vertical taskbar, its top one.
    pub fn start_px(&self) -> i32 {
        self.x.value.round() as i32
    }

    pub fn tick(&mut self, dt: f32, island_edge: Option<f32>, fullscreen: bool) -> Option<u32> {
        let target_x = match island_edge.filter(|_| self.after_island && !self.vertical) {
            Some(edge) => edge + GAP * self.scale,
            None => self.track.spot(self.place, self.at),
        };
        // When dragged it goes with the mouse.
        let dragged = self.press.filter(|p| p.moved).and_then(|p| Some(self.pointer()? as f32 + p.grab));
        if let Some(x) = dragged {
            self.x = Spring::new(x.clamp(self.track.start, (self.track.end - self.track.size).max(self.track.start)));
        }
        let target_x = if dragged.is_some() { self.x.value } else { target_x };
        if !self.placed {
            self.x = Spring::new(target_x);
            self.placed = true;
        }
        let mut moving = self.x.step(target_x, dt);
        self.target_alpha = if fullscreen || !self.enabled { 0.0 } else { 1.0 };
        moving |= approach(&mut self.alpha, self.target_alpha, dt, 14.0);
        let lit = if self.hovered || self.open { 1.0 } else { 0.0 };
        moving |= approach(&mut self.highlight, lit, dt, 16.0);
        moving.then_some(16)
    }

    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>) {
        if interval.is_some() || self.was_animating || self.dirty {
            self.render(gfx);
        }
        self.was_animating = interval.is_some();
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx) {
        if self.alpha <= 0.002 && self.target_alpha == 0.0 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            return;
        }
        let pill = if self.vertical {
            let left = (self.surface.width as f32 / self.scale - self.pill_w) / 2.0;
            rect(left, 1.0, left + self.pill_w, 1.0 + PILL_H)
        } else {
            let top = (self.surface.height as f32 / self.scale - PILL_H) / 2.0;
            rect(1.0, top, 1.0 + self.pill_w, top + PILL_H)
        };
        let (highlight, open, keep_awake) = (self.highlight, self.open, self.keep_awake);
        // When paused, the closed knife even if the button has another icon.
        let logo = match (self.paused, self.icon == kyse_core::LauncherIcon::LOGO) {
            (true, _) => Some(kyse_core::icon::Logo::Paused),
            (false, true) => Some(kyse_core::icon::Logo::White),
            (false, false) => None,
        };
        let icon = self.icon;
        let (background, color) = (self.background, self.color);
        let result = gfx.frame(&self.surface, |p| {
            if background {
                pill_background(p, pill, PILL_H / 2.0, mix(FILL, FILL_HOVER, highlight), mix(BORDER, BORDER_HOVER, highlight));
            } else {
                // Without a background: only a faint circle when the mouse goes over it or the
                // panel is open. At rest one is left that can't be seen: Windows lets clicks
                // through fully transparent parts to the taskbar.
                p.fill_round_rect(pill, PILL_H / 2.0, FILL_HOVER, (0.55 * highlight).max(CLICKABLE));
            }
            let strength = if open { 1.0 } else { 0.85 + 0.15 * highlight };
            if let Some(logo) = logo {
                let (cx, cy) = ((pill.left + pill.right) / 2.0, (pill.top + pill.bottom) / 2.0);
                let tint = [color.r, color.g, color.b].map(|c| (c * 255.0).round() as u8);
                p.logo(logo, rect(cx - 8.0, cy - 8.0, cx + 8.0, cy + 8.0), Some(tint), strength);
            } else {
                p.text(&icon.to_string(), Font::Icon, pill, Align::Center, color, strength);
            }
            if keep_awake {
                // Amber badge at the top right, with a dark ring to separate it.
                let (bx, by) = (pill.right - 5.0, pill.top + 5.0);
                p.fill_circle(bx, by, 4.5, FILL, 1.0);
                p.fill_circle(bx, by, 3.2, AWAKE, 1.0);
            }
        });
        if let Err(err) = result {
            tracing::warn!("couldn't draw the button: {err:#}");
            return;
        }
        let start = self.start_px() - self.scale.round() as i32;
        let pos = if self.vertical { POINT { x: self.bar_left, y: start } } else { POINT { x: start, y: self.top } };
        if let Err(err) = self.surface.present(self.hwnd, pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (button) failed: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.window_visible = true;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window_visible
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// The mouse along the taskbar (screen px).
    fn pointer(&self) -> Option<i32> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(if self.vertical { p.y } else { p.x })
    }

    pub fn on_press(&mut self) {
        self.press = self.pointer().map(|from| Press { from, grab: self.x.value - from as f32, moved: false });
        unsafe {
            SetCapture(self.hwnd);
        }
    }

    /// On release: `Some` with the part of the taskbar if it was dragged, `None` if
    /// it was a click.
    pub fn on_release(&mut self) -> Option<f32> {
        unsafe {
            let _ = ReleaseCapture();
        }
        let press = self.press.take()?;
        press.moved.then(|| self.track.part(self.x.value))
    }

    /// `held`: with the left button pressed.
    pub fn on_mouse_move(&mut self, held: bool) {
        if !held {
            self.press = None;
        }
        let pointer = self.pointer();
        if let (Some(press), Some(at)) = (&mut self.press, pointer) {
            press.moved |= (at - press.from).abs() as f32 > DRAG * self.scale;
        }
        if !self.hovered {
            self.hovered = true;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
    }

    pub fn on_mouse_leave(&mut self) {
        self.hovered = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_stays_inside_the_bar() {
        use LauncherPlace as P;
        let track = Track { start: 0.0, end: 1920.0, tray: Some(1634.0), size: 30.0, margin: 10.0, gap: 8.0 };
        assert_eq!(track.spot(P::Start, 0.0), 10.0);
        assert_eq!(track.spot(P::Center, 0.0), 945.0);
        assert_eq!(track.spot(P::Tray, 0.0), 1596.0);
        // Without knowing where the clock is, at the end.
        assert_eq!(Track { tray: None, ..track }.spot(P::Tray, 0.0), 1882.0);
        // Where it is dropped is where it comes back, on another display too.
        assert_eq!(track.spot(P::Custom, track.part(700.0)).round(), 700.0);
        for at in [-3.0, 0.0, 0.5, 1.0, 9.0, f32::NAN] {
            let x = track.spot(P::Custom, at);
            assert!((0.0..=1890.0).contains(&x), "{at}: {x}");
        }
        // A taskbar shorter than the button doesn't break it.
        let short = Track { end: 20.0, tray: None, ..track };
        assert_eq!(short.spot(P::Tray, 0.0), 0.0);
        assert_eq!(short.part(5.0), 0.0);
    }

    #[test]
    fn the_button_without_background_takes_every_click() {
        let mut gfx = Gfx::new(96.0).unwrap();
        let surface = Surface::new(40, 40).unwrap();
        gfx.frame(&surface, |p| p.fill_round_rect(rect(0.0, 0.0, 40.0, 40.0), 0.0, FILL_HOVER, CLICKABLE)).unwrap();
        assert!(surface.pixels().chunks(4).all(|p| p[3] > 0), "Windows lets the clicks through");
        // And it can't be seen.
        assert!(surface.pixels().chunks(4).all(|p| p[3] < 5));
    }

    #[test]
    fn the_island_only_makes_room_when_the_button_is_beside_it() {
        let mut cfg = Config::default();
        cfg.taskbar.launcher_place = LauncherPlace::Start;
        assert!(at_start(&cfg));
        cfg.taskbar.launcher_place = LauncherPlace::Tray;
        assert!(!at_start(&cfg));
        cfg.taskbar.launcher_place = LauncherPlace::Start;
        cfg.taskbar.launcher = false;
        assert!(!at_start(&cfg));
    }
}
