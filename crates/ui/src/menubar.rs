//! The Mac-style menu bar: on the left, the Kyse menu and the app in use; on
//! the right, the arrow that brings the Windows taskbar, the network, the
//! volume, the battery, the quick panel and the clock. The island goes in the
//! middle.
//!
//! It is one more layered window, on a strip that Windows keeps free for it (see
//! [`crate::appbar`]). How it looks comes from [`kyse_core::menu_bar`].

use std::collections::HashMap;

use anyhow::Result;
use kyse_core::i18n::percent;
use kyse_core::menu_bar::{title_beside, Paint};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_LONGDATE, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsZoomed,
    PostMessageW, SetForegroundWindow, ShowWindow, TrackPopupMenuEx, MF_SEPARATOR, MF_STRING, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE,
    SW_HIDE, SW_SHOWNOACTIVATE, TPM_RETURNCMD, WM_NULL, WM_SYSCOMMAND,
};

use crate::anim::approach;
use crate::audio::{self, Level};
use crate::bar_watch::{self, Link, Network, Seen, Watch};
use crate::dock::apps;
use crate::gfx::{contains, mix, rect, rgba, width, Align, Color, Font, Gfx, Painter, Rect, Surface};
use crate::glass::Glass;
use crate::glyph;
use crate::theme::island::AWAKE;

/// Time to reserve the strip, give it back or check it: the state isn't borrowed
/// while Explorer answers.
pub const WM_SYNC: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 13;
/// As tall as the island at rest, which goes inside.
pub const HEIGHT: f32 = 34.0;
/// Room left for the island in the middle, on each side.
const ISLAND_ROOM: f32 = 150.0;
const EDGE: f32 = 8.0;
const PAD: f32 = 9.0;
/// The lowest opacity that still receives the mouse.
const CLICKABLE: f32 = 0.01;
/// Below this, the battery is drawn in the color of the warnings.
const LOW_BATTERY: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Menu,
    App,
    Taskbar,
    Network,
    Volume,
    Battery,
    Panel,
    Clock,
}

impl Item {
    const ALL: [Item; 8] = [Item::Menu, Item::App, Item::Taskbar, Item::Network, Item::Volume, Item::Battery, Item::Panel, Item::Clock];

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Battery {
    percent: u8,
    plugged: bool,
}

/// What the bar says.
#[derive(Debug, Clone, PartialEq, Default)]
struct Facts {
    app: String,
    title: String,
    network: Option<Network>,
    volume: Option<Level>,
    battery: Option<Battery>,
    /// "Thu 24 Dec  14:05" and the long date.
    clock: String,
    date: String,
}

/// Which part of the bar each thing takes (DIPs), and how much of the first one
/// is the app's name.
#[derive(Debug, Clone, Default, PartialEq)]
struct Zones {
    list: Vec<(Item, Rect)>,
    app: f32,
}

impl Zones {
    fn at(&self, x: f32) -> Option<(Item, Rect)> {
        self.list.iter().find(|(_, r)| x >= r.left && x < r.right).copied()
    }

    fn of(&self, item: Item) -> Option<Rect> {
        self.list.iter().find(|(i, _)| *i == item).map(|(_, r)| *r)
    }
}

/// Lays everything out on a bar this wide. `island`: leave room in the middle.
/// `taskbar`: with the arrow that shows the Windows taskbar.
fn lay_out(facts: &Facts, bar: f32, island: bool, taskbar: bool, measure: impl Fn(Font, &str) -> f32) -> Zones {
    let zone = |left: f32, right: f32| rect(left, 0.0, right, HEIGHT);
    let mut zones = Zones::default();
    // From the right edge inward.
    let mut right = bar - EDGE;
    let mut put = |item: Item, w: f32| {
        zones.list.push((item, zone(right - w, right)));
        right -= w;
    };
    put(Item::Clock, measure(Font::Body, &facts.clock).ceil() + 2.0 * PAD);
    put(Item::Panel, 32.0);
    if let Some(battery) = facts.battery {
        put(Item::Battery, 26.0 + measure(Font::Caption, &percent(battery.percent)).ceil() + PAD);
    }
    if facts.volume.is_some() {
        put(Item::Volume, 32.0);
    }
    if facts.network.is_some() {
        put(Item::Network, 32.0);
    }
    if taskbar {
        put(Item::Taskbar, 30.0);
    }
    zones.list.push((Item::Menu, zone(EDGE, EDGE + 36.0)));
    let left = EDGE + 36.0;
    let limit = if island { right.min(bar / 2.0 - ISLAND_ROOM) } else { right } - 8.0;
    if !facts.app.is_empty() {
        let app = measure(Font::Body, &facts.app).ceil();
        let title = if facts.title.is_empty() { 0.0 } else { measure(Font::Caption, &facts.title).ceil() + 12.0 };
        let end = (left + app + title + 2.0 * PAD).min(limit);
        if end - left > 40.0 {
            zones.app = app.min(end - left - 2.0 * PAD);
            zones.list.push((Item::App, zone(left, end)));
        }
    }
    zones
}

/// Colors of a frame.
struct Ink {
    text: Color,
    paint: Paint,
    /// The background goes in another window (glass).
    glass: bool,
}

fn color(rgb: u32) -> Color {
    let channel = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    rgba(channel(16), channel(8), channel(0), 1.0)
}

/// The text of the bar and the Dock on this background.
pub fn text_color(paint: &Paint) -> Color {
    if paint.light_text { rgba(1.0, 1.0, 1.0, 1.0) } else { rgba(0.05, 0.05, 0.06, 1.0) }
}

fn draw(p: &Painter, facts: &Facts, zones: &Zones, ink: &Ink, lit: &[f32; Item::ALL.len()], awake: bool, bar: f32) {
    let all = rect(0.0, 0.0, bar, HEIGHT);
    let paint = &ink.paint;
    // Even without a background it receives the mouse: Windows lets the clicks
    // through what is fully transparent.
    p.fill_round_rect(all, 0.0, color(paint.color), if ink.glass { CLICKABLE } else { paint.opacity.max(CLICKABLE) });
    if paint.line {
        p.fill_round_rect(rect(0.0, HEIGHT - 1.0, bar, HEIGHT), 0.0, ink.text, 0.12);
    }
    for (item, zone) in &zones.list {
        let glow = lit[item.index()];
        if glow > 0.0 {
            p.fill_round_rect(rect(zone.left + 1.0, 4.0, zone.right - 1.0, HEIGHT - 4.0), 6.0, ink.text, 0.16 * glow);
        }
        let icon = |icon: char, tint: Color, strength: f32| p.text(&icon.to_string(), Font::Icon, *zone, Align::Center, tint, strength);
        match item {
            Item::Menu => logo(p, *zone, ink.text),
            Item::App => {
                let left = zone.left + PAD;
                p.text(&facts.app, Font::Body, rect(left, 0.0, left + zones.app + 1.0, HEIGHT), Align::Left, ink.text, 1.0);
                let title = rect(left + zones.app + 12.0, 0.0, zone.right - PAD + 1.0, HEIGHT);
                if title.right - title.left > 24.0 {
                    p.text(&facts.title, Font::Caption, title, Align::Left, ink.text, 0.82);
                }
            }
            Item::Taskbar => p.text(&glyph::CHEVRON_DOWN.to_string(), Font::IconCaption, *zone, Align::Center, ink.text, 1.0),
            Item::Network => {
                if let Some(network) = &facts.network {
                    // With no internet, dimmed.
                    icon(network_glyph(&network.link), ink.text, if network.online { 1.0 } else { 0.6 });
                }
            }
            Item::Volume => {
                if let Some(level) = facts.volume {
                    icon(audio::glyph(level), ink.text, 1.0);
                }
            }
            Item::Battery => {
                if let Some(battery) = facts.battery {
                    let low = !battery.plugged && battery.percent <= LOW_BATTERY;
                    let text = rect(zone.left + 28.0, 0.0, zone.right, HEIGHT);
                    // The warning colors only read well on a dark background.
                    let tint = if low && paint.light_text { AWAKE } else { ink.text };
                    p.text(&battery_glyph(battery).to_string(), Font::Icon, rect(zone.left + 4.0, 0.0, zone.left + 26.0, HEIGHT), Align::Center, tint, 1.0);
                    p.text(&percent(battery.percent), Font::Caption, text, Align::Left, ink.text, 1.0);
                }
            }
            Item::Panel => {
                p.text(&glyph::EQUALIZER.to_string(), Font::Icon, *zone, Align::Center, ink.text, 1.0);
                if awake {
                    p.fill_circle(zone.right - 8.0, 10.0, 3.0, AWAKE, 1.0);
                }
            }
            Item::Clock => p.text(&facts.clock, Font::Body, *zone, Align::Center, ink.text, 1.0),
        }
    }
}

fn logo(p: &Painter, zone: Rect, tint: Color) {
    let (cx, cy) = ((zone.left + zone.right) / 2.0, HEIGHT / 2.0);
    let tint = [tint.r, tint.g, tint.b].map(|c| (c * 255.0).round() as u8);
    p.logo(kyse_core::icon::Logo::White, rect(cx - 8.0, cy - 8.0, cx + 8.0, cy + 8.0), Some(tint), 1.0);
}

fn network_glyph(link: &Link) -> char {
    match link {
        Link::Wifi(1) => '\u{E872}',
        Link::Wifi(2) => '\u{E873}',
        Link::Wifi(3) => '\u{E874}',
        Link::Wifi(_) => glyph::WIFI,
        Link::Mobile => glyph::SIGNAL,
        Link::Cable => glyph::CABLE,
        Link::None => glyph::NO_NETWORK,
    }
}

fn battery_glyph(battery: Battery) -> char {
    if battery.plugged { glyph::BATTERY_CHARGING } else { crate::bluetooth::battery_glyph(battery.percent) }
}

/// Level and whether it is plugged in.
pub(crate) fn battery() -> Option<(u8, bool)> {
    read_battery().map(|b| (b.percent, b.plugged))
}

fn read_battery() -> Option<Battery> {
    /// No battery (desktop PC) and unknown.
    const NONE: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    let known = s.BatteryFlag != UNKNOWN && s.BatteryFlag & NONE == 0 && s.BatteryLifePercent != UNKNOWN;
    known.then(|| Battery { percent: s.BatteryLifePercent.min(100), plugged: s.ACLineStatus == 1 })
}

/// The clock as the region writes it, and the long date for the tooltip.
fn read_clock() -> (String, String) {
    let (mut time, mut day, mut long) = ([0u16; 64], [0u16; 64], [0u16; 128]);
    let text = |buf: &[u16], n: i32| String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    unsafe {
        let t = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut time));
        let d = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("ddd d MMM"), Some(&mut day), PCWSTR::null());
        let l = GetDateFormatEx(PCWSTR::null(), DATE_LONGDATE, None, None, Some(&mut long), PCWSTR::null());
        (format!("{}  {}", text(&day, d), text(&time, t)), text(&long, l))
    }
}

/// How the bar looks and what it shows, chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Style {
    pub paint: Paint,
    pub title: bool,
    /// The island is in the middle.
    pub island: bool,
    pub awake: bool,
}

/// Where the bar is, and for which display.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    bar: RECT,
    monitor: RECT,
    scale: f32,
}

pub struct MenuBar {
    pub hwnd: HWND,
    surface: Surface,
    place: Option<Place>,
    style: Style,
    glass: Option<Glass>,
    watch: Option<Watch>,
    facts: Facts,
    /// The window in front (never one of Kyse's floating ones).
    front: HWND,
    /// Names of the apps already seen, by path.
    names: HashMap<String, String>,
    hovered: Option<Item>,
    /// Its menu or the panel is open.
    open: Option<Item>,
    lit: [f32; Item::ALL.len()],
    tips: Option<crate::tooltip::Tooltips>,
    awake_left: Option<String>,
    alpha: f32,
    target_alpha: f32,
    window_visible: bool,
    shown: bool,
    was_animating: bool,
    dirty: bool,
}

impl MenuBar {
    pub fn new(hwnd: HWND) -> Result<Self> {
        Ok(Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            place: None,
            style: Style::default(),
            glass: None,
            watch: None,
            facts: Facts::default(),
            front: HWND::default(),
            names: HashMap::new(),
            hovered: None,
            open: None,
            lit: Default::default(),
            tips: None,
            awake_left: None,
            alpha: 0.0,
            target_alpha: 0.0,
            window_visible: false,
            shown: false,
            was_animating: false,
            dirty: false,
        })
    }

    /// Where it is, if it is on.
    pub fn bar(&self) -> Option<RECT> {
        self.place.map(|p| p.bar)
    }

    /// Whether it already is where it should: on that display and at that scale.
    pub fn fits(&self, monitor: RECT, scale: f32) -> bool {
        self.place.is_some_and(|p| p.monitor == monitor && p.scale == scale)
    }

    /// Windows gave it this strip, or took it away. Says whether it changed.
    pub fn set_place(&mut self, bar: Option<RECT>, monitor: RECT, scale: f32) -> Result<bool> {
        let place = bar.map(|bar| Place { bar, monitor, scale });
        if place == self.place {
            return Ok(false);
        }
        self.dirty = true;
        let Some(Place { bar, .. }) = place else {
            // Off: it takes up no memory and looks at nothing.
            self.place = None;
            (self.watch, self.glass, self.tips) = (None, None, None);
            self.names = HashMap::new();
            self.surface = Surface::new(1, 1)?;
            return Ok(true);
        };
        self.surface = Surface::new((bar.right - bar.left).max(1), (bar.bottom - bar.top).max(1))?;
        self.place = place;
        if self.tips.is_none() {
            self.tips = crate::tooltip::Tooltips::new(self.hwnd);
        }
        match &self.watch {
            Some(watch) => watch.moved(monitor, bar.bottom - bar.top),
            None => {
                let started = Watch::new(self.hwnd, monitor, bar.bottom - bar.top);
                self.watch = started.map_err(|err| tracing::warn!("menu bar: without network or wallpaper: {err}")).ok();
            }
        }
        self.look(true);
        Ok(true)
    }

    pub fn set_style(&mut self, style: Style) {
        if self.style != style {
            self.dirty = true;
            self.style = style;
        }
    }

    pub fn set_awake_left(&mut self, left: Option<String>) {
        if self.awake_left != left {
            self.awake_left = left;
            self.dirty = true;
        }
    }

    /// The panel or a menu opened from this item (or closed, with `None`).
    pub fn set_open(&mut self, open: Option<Item>) {
        self.open = open;
    }

    /// The wallpaper may have changed.
    pub fn look_again(&self) {
        if let Some(watch) = &self.watch {
            watch.look_again();
        }
    }

    /// What the mouse is over.
    pub fn hovered(&self) -> Option<Item> {
        self.hovered
    }

    /// It has just come into view: the island has to go back above it.
    pub fn take_shown(&mut self) -> bool {
        std::mem::take(&mut self.shown)
    }

    /// It went above the other windows: the glass goes with it.
    pub fn raised(&mut self) {
        if let Some((glass, place)) = self.glass.as_mut().zip(self.place) {
            glass.follow();
            glass.show(place.bar, self.style.paint.color, self.style.paint.opacity, self.hwnd);
        }
    }

    /// How light the wallpaper is behind it, if known.
    pub fn wallpaper(&self) -> Option<f32> {
        bar_watch::seen().wallpaper
    }

    /// The window in front, for its menu.
    pub fn front(&self) -> HWND {
        self.front
    }

    /// Looks at what it shows; `battery` too, which changes little. Says whether
    /// something changed.
    pub fn look(&mut self, battery: bool) -> bool {
        if self.place.is_none() {
            return false;
        }
        let mut now = self.facts.clone();
        self.look_at_front(&mut now);
        (now.clock, now.date) = read_clock();
        now.volume = audio::CURRENT.lock().unwrap().as_ref().map(|(level, _)| *level);
        let Seen { network, .. } = bar_watch::seen();
        now.network = network;
        if battery {
            now.battery = read_battery();
        }
        if now == self.facts {
            return false;
        }
        self.facts = now;
        self.dirty = true;
        true
    }

    fn look_at_front(&mut self, facts: &mut Facts) {
        let found = unsafe { GetForegroundWindow() };
        if !found.is_invalid() && !ours(found) {
            self.front = found;
        }
        if self.front.is_invalid() || !unsafe { IsWindow(self.front) }.as_bool() {
            self.front = HWND::default();
            (facts.app, facts.title) = Default::default();
            return;
        }
        let title = window_text(self.front);
        let path = apps::process_path(self.front).unwrap_or_default();
        if path.to_lowercase().ends_with("applicationframehost.exe") {
            // Store apps share a frame: their name is in the title.
            let app = title.rsplit(" - ").next().unwrap_or(&title).trim().to_string();
            facts.title = title_beside(&title, &app);
            facts.app = app;
            return;
        }
        facts.app = match self.names.get(&path) {
            Some(name) => name.clone(),
            None => {
                let name = apps::exe_description(&path).unwrap_or_else(|| apps::file_name(&path));
                self.names.insert(path, name.clone());
                name
            }
        };
        // The desktop has a title nobody ever sees.
        facts.title = if is_desktop(self.front) { String::new() } else { title_beside(&title, &facts.app) };
    }

    fn zones(&self) -> Zones {
        let shown;
        let facts = if self.style.title {
            &self.facts
        } else {
            shown = Facts { title: String::new(), ..self.facts.clone() };
            &shown
        };
        lay_out(facts, self.width(), self.style.island, crate::taskbar::hidden(), width)
    }

    fn scale(&self) -> f32 {
        self.place.map_or(1.0, |p| p.scale)
    }

    fn width(&self) -> f32 {
        self.surface.width as f32 / self.scale()
    }

    pub fn tick(&mut self, dt: f32, fullscreen: bool) -> Option<u32> {
        self.target_alpha = if self.place.is_some() && !fullscreen { 1.0 } else { 0.0 };
        if self.place.is_none() {
            self.alpha = 0.0;
            return None;
        }
        let mut moving = approach(&mut self.alpha, self.target_alpha, dt, 14.0);
        for item in Item::ALL {
            let on = self.hovered == Some(item) || self.open == Some(item);
            moving |= approach(&mut self.lit[item.index()], if on { 1.0 } else { 0.0 }, dt, 20.0);
        }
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
        let Some(place) = self.place.filter(|_| self.alpha > 0.002 || self.target_alpha > 0.0) else {
            if let Some(glass) = &mut self.glass {
                glass.hide();
            }
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            return;
        };
        let zones = self.zones();
        self.update_tooltips(&zones, place.scale);
        let paint = self.style.paint;
        if !paint.blur {
            self.glass = None;
        } else if self.glass.is_none() {
            self.glass = Glass::new();
        }
        let ink = Ink { text: text_color(&paint), paint: without_glass(paint, self.glass.is_some()), glass: self.glass.is_some() };
        let (facts, lit, awake, bar) = (&self.facts, &self.lit, self.style.awake, self.width());
        if let Err(err) = gfx.frame(&self.surface, |p| draw(p, facts, &zones, &ink, lit, awake, bar)) {
            tracing::warn!("couldn't draw the menu bar: {err:#}");
            return;
        }
        if let Err(err) = self.surface.present(self.hwnd, POINT { x: place.bar.left, y: place.bar.top }, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (menu bar) failed: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            (self.window_visible, self.shown) = (true, true);
        }
        if let Some(glass) = &mut self.glass {
            glass.show(place.bar, paint.color, paint.opacity, self.hwnd);
        }
    }

    fn update_tooltips(&mut self, zones: &Zones, scale: f32) {
        let facts = &self.facts;
        let text = |item: Item| -> Option<String> {
            Some(match item {
                Item::Menu | Item::App => return None,
                Item::Taskbar => t!("Show the Windows taskbar").into(),
                Item::Network => match facts.network.as_ref()? {
                    n if n.link == Link::None => t!("Not connected").into(),
                    n if n.online => n.name.clone(),
                    n => format!("{}\n{}", n.name, t!("No internet")),
                },
                Item::Volume => match facts.volume? {
                    level if level.muted => format!("{}\n{}", t!("Volume"), t!("Muted")),
                    level => format!("{}\n{}", t!("Volume"), percent((level.volume * 100.0).round() as u32)),
                },
                Item::Battery => match facts.battery? {
                    b if b.plugged => format!("{}\n{}", t!("Battery"), t!("Charging")),
                    _ => t!("Battery").into(),
                },
                Item::Panel => match (self.style.awake, &self.awake_left) {
                    (false, _) => t!("Kyse Settings").into(),
                    (true, None) => t!("Kyse Settings\nKeep awake: on").into(),
                    (true, Some(left)) => tf!("Kyse Settings\nKeep awake: {left} left"),
                },
                Item::Clock => facts.date.clone(),
            })
        };
        let list = Item::ALL.map(|item| (item, zones.of(item).zip(text(item))));
        let Some(tips) = &mut self.tips else { return };
        for (item, tip) in &list {
            let zone = tip.as_ref().map(|(zone, text)| (crate::tooltip::px(*zone, scale), text.as_str()));
            tips.set(item.index() + 1, zone);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window_visible
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// What is under that point of the window (px).
    pub fn item_at(&self, x: f32, y: f32) -> Option<Item> {
        let s = self.scale();
        let (item, zone) = self.zones().at(x / s)?;
        contains(&zone, x / s, y / s).then_some(item)
    }

    /// Where an item starts and where the bar ends (screen px): its menu comes out
    /// there.
    pub fn below(&self, item: Item) -> Option<POINT> {
        let place = self.place?;
        let zone = self.zones().of(item)?;
        Some(POINT { x: place.bar.left + (zone.left * place.scale).round() as i32, y: place.bar.bottom })
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        if self.hovered.is_none() {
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
        self.hovered = self.item_at(x, y);
    }

    pub fn on_mouse_leave(&mut self) {
        self.hovered = None;
    }
}

/// If the glass can't be made, the color has to be enough to read on.
fn without_glass(paint: Paint, glass: bool) -> Paint {
    if paint.blur && !glass { Paint { opacity: paint.opacity.max(0.6), ..paint } } else { paint }
}

/// The Dock's background with the look of the bar: color, border and opacity.
/// Glass is only for the bar: here the color is a bit stronger instead.
pub fn dock_look(paint: &Paint) -> (Color, Color, f32) {
    let paint = without_glass(*paint, false);
    let text = text_color(&paint);
    let back = color(paint.color);
    let border = if paint.opacity > 0.0 { mix(back, text, 0.5) } else { text };
    (back, Color { a: if paint.opacity > 0.0 { 0.2 } else { 0.0 }, ..border }, paint.opacity)
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class_of(hwnd: HWND) -> String {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    String::from_utf16_lossy(&class[..n.max(0) as usize])
}

/// Kyse's floating windows (its Settings do count as an app).
fn ours(hwnd: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid == std::process::id() && class_of(hwnd) == format!("{}.LayeredWindow", kyse_core::APP_NAME)
}

fn is_desktop(hwnd: HWND) -> bool {
    matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

// ---------------------------------------------------------------------------
// Menus and what they do. They have their own message loop: all of this is
// called without the state borrowed.

/// The menu under the logo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    About = 1,
    WindowsSettings,
    KyseSettings,
    TaskManager,
    Lock,
    Sleep,
    ShutDown,
}

impl System {
    const ALL: [System; 7] = [
        System::About,
        System::WindowsSettings,
        System::KyseSettings,
        System::TaskManager,
        System::Lock,
        System::Sleep,
        System::ShutDown,
    ];

    fn label(self) -> &'static str {
        match self {
            System::About => t!("About this PC"),
            System::WindowsSettings => t!("Windows settings"),
            System::KyseSettings => t!("Kyse Settings"),
            System::TaskManager => t!("Task Manager"),
            System::Lock => t!("Lock the PC"),
            System::Sleep => t!("Sleep"),
            System::ShutDown => t!("Restart or shut down…"),
        }
    }

    /// A line goes before it.
    fn starts_group(self) -> bool {
        matches!(self, System::WindowsSettings | System::TaskManager | System::Lock)
    }

    /// Everything but Kyse's settings, which are opened by whoever asks.
    pub fn run(self) {
        match self {
            System::About => open("ms-settings:about"),
            System::WindowsSettings => open("ms-settings:"),
            System::KyseSettings => {}
            System::TaskManager => open("taskmgr.exe"),
            System::Lock => {
                if let Err(err) = unsafe { windows::Win32::System::Shutdown::LockWorkStation() } {
                    tracing::warn!("couldn't lock: {err}");
                }
            }
            System::Sleep => unsafe {
                use windows::Win32::System::Power::SetSuspendState;
                // On another thread: it doesn't come back until the PC wakes up.
                std::thread::spawn(|| SetSuspendState(false, false, false));
            },
            System::ShutDown => shut_down_dialog(),
        }
    }
}

pub fn system_menu(owner: HWND, at: POINT) -> Option<System> {
    let rows: Vec<_> = System::ALL.iter().map(|s| (*s as u32, s.label().to_string(), s.starts_group())).collect();
    let chosen = pop_up(owner, at, &rows)?;
    System::ALL.into_iter().find(|s| *s as u32 == chosen)
}

/// The menu of the app in front: what can be done with its window.
pub fn app_menu(owner: HWND, at: POINT, window: HWND) {
    let maximized = unsafe { IsZoomed(window) }.as_bool();
    let rows = [
        (SC_MINIMIZE, t!("Minimize").to_string(), false),
        if maximized { (SC_RESTORE, t!("Restore").to_string(), false) } else { (SC_MAXIMIZE, t!("Maximize").to_string(), false) },
        (SC_CLOSE, t!("Close window").to_string(), true),
    ];
    if let Some(command) = pop_up(owner, at, &rows) {
        unsafe {
            let _ = PostMessageW(window, WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0));
        }
    }
}

/// The right-click menu: whether to go to the settings of the bar.
pub fn bar_menu(owner: HWND, at: POINT) -> bool {
    pop_up(owner, at, &[(1, t!("Menu bar settings…").to_string(), false)]).is_some()
}

/// Shows a menu (number, text and whether a line goes before) and waits for the
/// answer.
fn pop_up(owner: HWND, at: POINT, rows: &[(u32, String, bool)]) -> Option<u32> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (id, text, line) in rows {
            if *line {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(menu, MF_STRING, *id as usize, &HSTRING::from(text.as_str()));
        }
        // Without this the menu doesn't close when clicking outside.
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(menu, TPM_RETURNCMD.0, at.x, at.y, owner, None).0 as u32;
        let _ = PostMessageW(owner, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        // The keyboard goes back to where it was.
        if GetForegroundWindow() == owner {
            let _ = SetForegroundWindow(before);
        }
        (chosen != 0).then_some(chosen)
    }
}

/// What the icons on the right open. `None`: Kyse takes care of it.
pub fn open_windows_panel(item: Item) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_LWIN, VK_N};
    let old = kyse_core::modules::windows_10();
    match item {
        // On Windows 11 the three are in the same quick settings.
        Item::Network | Item::Volume | Item::Battery if !old => crate::taskbar::press(&[VK_LWIN, VK_A]),
        Item::Network => open("ms-availablenetworks:"),
        Item::Volume => open("ms-settings:sound"),
        Item::Battery => open("ms-settings:batterysaver"),
        // Notifications and calendar.
        Item::Clock if old => crate::taskbar::press(&[VK_LWIN, VK_A]),
        Item::Clock => crate::taskbar::press(&[VK_LWIN, VK_N]),
        _ => {}
    }
}

fn open(what: &str) {
    apps::open(what, &[]);
}

/// Windows' own dialog, which asks what to do and lets apps save.
fn shut_down_dialog() {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    let shown = unsafe { CoCreateInstance::<_, IShellDispatch>(&Shell, None, CLSCTX_INPROC_SERVER).and_then(|shell| shell.ShutdownWindows()) };
    if let Err(err) = shown {
        tracing::warn!("couldn't open the shut down dialog: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            app: "Notepad".into(),
            title: "shopping list.txt".into(),
            network: Some(Network { link: Link::Wifi(4), name: "Home".into(), online: true }),
            volume: Some(Level { volume: 0.5, muted: false }),
            battery: Some(Battery { percent: 83, plugged: false }),
            clock: "Thu 24 Dec  14:05".into(),
            date: "Thursday, 24 December 2026".into(),
        }
    }

    /// As if every letter were seven wide.
    fn wide(_: Font, text: &str) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    #[test]
    fn nothing_overlaps_at_any_width() {
        let long = Facts { title: "a very long title that never ends ".repeat(9), ..facts() };
        for facts in [facts(), long, Facts { clock: facts().clock, ..Facts::default() }] {
            for bar in [640.0, 1024.0, 1920.0, 3440.0] {
                for (island, taskbar) in [(true, true), (false, false)] {
                    let zones = lay_out(&facts, bar, island, taskbar, wide);
                    let mut list = zones.list.clone();
                    list.sort_by(|a, b| a.1.left.total_cmp(&b.1.left));
                    assert!(list.first().unwrap().1.left >= 0.0 && list.last().unwrap().1.right <= bar);
                    for pair in list.windows(2) {
                        assert!(pair[0].1.right <= pair[1].1.left + 0.01, "{:?} and {:?} at {bar}", pair[0].0, pair[1].0);
                    }
                    // The app never gets under the island.
                    if let Some(app) = zones.of(Item::App).filter(|_| island) {
                        assert!(app.right <= bar / 2.0 - ISLAND_ROOM);
                    }
                    assert_eq!(zones.of(Item::Taskbar).is_some(), taskbar);
                }
            }
        }
    }

    #[test]
    fn every_zone_answers_where_it_is_drawn() {
        let zones = lay_out(&facts(), 1920.0, true, true, wide);
        assert_eq!(zones.list.len(), Item::ALL.len());
        for (item, r) in &zones.list {
            assert_eq!(zones.at((r.left + r.right) / 2.0).map(|z| z.0), Some(*item));
        }
        // Between the app and the icons there is nothing.
        assert_eq!(zones.at(960.0), None);
    }

    #[test]
    fn the_whole_bar_takes_the_clicks_without_being_seen() {
        let mut gfx = Gfx::new(96.0).unwrap();
        let surface = Surface::new(300, HEIGHT as i32).unwrap();
        let clear = Paint { color: 0, opacity: 0.0, blur: false, light_text: true, line: false };
        let ink = Ink { text: text_color(&clear), paint: clear, glass: false };
        gfx.frame(&surface, |p| draw(p, &Facts::default(), &Zones::default(), &ink, &Default::default(), false, 300.0)).unwrap();
        assert!(surface.pixels().chunks(4).all(|p| p[3] > 0 && p[3] < 5));
    }

    /// Saves the bar with each look in %TEMP%\kyse-menu-bar, to look at it.
    #[test]
    #[ignore]
    fn pictures() {
        use kyse_core::{menu_bar::paint, menu_bar::Around, BarStyle, Config, LauncherColor};
        let dir = std::env::temp_dir().join("kyse-menu-bar");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gfx = Gfx::new(192.0).unwrap();
        for (name, on, style, color, dark, wallpaper) in [
            ("usual-dark", false, BarStyle::Clear, LauncherColor::Black, true, 0.1),
            ("usual-light", false, BarStyle::Clear, LauncherColor::Black, false, 0.1),
            ("clear-on-dark", true, BarStyle::Clear, LauncherColor::Black, true, 0.05),
            ("clear-on-light", true, BarStyle::Clear, LauncherColor::Black, true, 0.8),
            ("tint", true, BarStyle::Tint, LauncherColor::Purple, true, 0.1),
        ] {
            let mut c = Config::default();
            (c.bar.enabled, c.bar.style, c.bar.color, c.bar.opacity) = (on, style, color, 70);
            let look = paint(&c, c.bar.face(None), &Around { dark, accent: 0x0078D4, wallpaper: Some(wallpaper), maximized: false, plain: false });
            let surface = Surface::new(2560, (HEIGHT * 2.0) as i32).unwrap();
            let facts = facts();
            let zones = lay_out(&facts, 1280.0, true, true, width);
            let mut lit = [0.0; Item::ALL.len()];
            lit[Item::App.index()] = 1.0;
            let ink = Ink { text: text_color(&look), paint: look, glass: false };
            gfx.frame(&surface, |p| {
                let behind = kyse_core::menu_bar::lightness;
                let gray = (0..=255u32).map(|v| v * 0x010101).min_by(|a, b| (behind(*a) - wallpaper).abs().total_cmp(&(behind(*b) - wallpaper).abs())).unwrap();
                p.fill_round_rect(rect(0.0, 0.0, 1280.0, HEIGHT), 0.0, super::color(gray), 1.0);
                draw(p, &facts, &zones, &ink, &lit, true, 1280.0);
            })
            .unwrap();
            surface.save(&dir.join(format!("{name}.bmp")));
        }
    }
}
