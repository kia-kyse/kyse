//! Widgets on the desktop, under every window: clock, month, weather, system,
//! batteries and agenda. They are a single window that is only drawn when
//! something on it changes; the clock wakes it up once a minute.

use std::f32::consts::TAU;
use std::sync::Mutex;
use std::time::Duration;

use kyse_core::i18n::percent;
use kyse_core::weather::{Sky, Weather};
use kyse_core::{AppearanceConfig, WidgetSide, WidgetsConfig};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, SYSTEMTIME};
use windows::Win32::Globalization::{GetDateFormatEx, GetLocaleInfoEx, ENUM_DATE_FORMATS_FLAGS, LOCALE_IFIRSTDAYOFWEEK};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, SetWindowPos, HWND_BOTTOM, HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};

use crate::anim::approach;
use crate::gfx::{contains, inflate, mix, rect, Align, Color, Font, Gfx, Painter, Rect};
use crate::glyph;
use crate::panel::{rate_label, SystemStats};
use crate::popup::{self, ask, Ask, Env, Event, Kind, View};
use crate::theme::Palette;
use crate::{EventView, UiEvent};

const TITLE: &str = "Widgets";
/// Side of a small card.
const SIDE: f32 = 158.0;
const GAP: f32 = 12.0;
/// Room to the edges of the display.
const EDGE: f32 = 14.0;
const RADIUS: f32 = 20.0;
const PAD: f32 = 14.0;
/// How much of the wallpaper is left to see behind.
const OPACITY: f32 = 0.88;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    Clock,
    Month,
    Weather,
    System,
    Batteries,
    Agenda,
}

impl Card {
    fn wide(self) -> bool {
        matches!(self, Card::Weather | Card::Agenda)
    }
}

/// What the rest of Kyse tells the widgets.
#[derive(Debug, Clone, Default, PartialEq)]
struct Data {
    cfg: WidgetsConfig,
    weather: Option<Weather>,
    stats: SystemStats,
    accessories: Vec<(String, u8)>,
    events: Vec<EventView>,
}

static DATA: Mutex<Option<Data>> = Mutex::new(None);

fn change(f: impl FnOnce(&mut Data)) {
    let mut data = DATA.lock().unwrap();
    let data = data.get_or_insert_default();
    let before = data.clone();
    f(data);
    if *data != before {
        popup::wake(TITLE);
    }
}

pub(crate) fn set_weather(weather: Option<Weather>) {
    change(|d| d.weather = weather);
}

pub(crate) fn set_stats(stats: SystemStats) {
    // What isn't seen doesn't change anything.
    change(|d| d.stats = SystemStats { cpu: stats.cpu.round(), memory: stats.memory.round(), gpu: None, ..stats });
}

pub(crate) fn set_accessories(levels: Vec<(String, u8)>) {
    change(|d| d.accessories = levels);
}

pub(crate) fn set_events(events: Vec<EventView>) {
    change(|d| d.events = events);
}

/// Shows them, moves them or takes them away. The theme is read when they
/// open: with another one they open again.
pub(crate) fn apply(cfg: Option<&WidgetsConfig>, look: &AppearanceConfig) {
    static SHOWN: Mutex<Option<AppearanceConfig>> = Mutex::new(None);
    let mut shown = SHOWN.lock().unwrap();
    let Some(cfg) = cfg else {
        if shown.take().is_some() {
            popup::close(TITLE);
        }
        return;
    };
    change(|d| d.cfg = cfg.clone());
    if shown.as_ref() == Some(look) {
        return;
    }
    if shown.replace(look.clone()).is_some() {
        popup::close(TITLE);
    }
    popup::open(TITLE, Kind::Desktop, look, |_, _| {
        let mut this = Widgets { data: Data::default(), now: SYSTEMTIME::default(), battery: None, places: Vec::new(), size: (1.0, 1.0), open: true, alpha: 0.0, hover: None };
        this.look();
        Some(this)
    });
}

/// "Show desktop" puts the desktop over the widgets too: then they go on top,
/// until there is a window in front again.
pub(crate) fn on_foreground(front: HWND) {
    static RAISED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    let Some(hwnd) = popup::window(TITLE) else { return };
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(front, &mut class) };
    let desktop = ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..n.max(0) as usize]).as_str());
    let flags: SET_WINDOW_POS_FLAGS = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let after = if desktop && crate::screen::is_below(hwnd, front) {
        RAISED.store(true, Relaxed);
        HWND_TOPMOST
    } else if !desktop && RAISED.swap(false, Relaxed) {
        HWND_BOTTOM
    } else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(hwnd, after, 0, 0, 0, 0, flags);
    }
}

/// Puts the cards in two columns, filling the holes, and starts another two if
/// they don't fit in this height.
fn arrange(cards: &[Card], height: f32) -> (Vec<(Card, Rect)>, (f32, f32)) {
    let rows = (((height + GAP) / (SIDE + GAP)) as usize).max(1);
    let mut taken: Vec<[bool; 2]> = Vec::new();
    let mut out = Vec::new();
    for &card in cards {
        let mut row = 0;
        let column = loop {
            if row == taken.len() {
                taken.push([false; 2]);
            }
            match (card.wide(), taken[row]) {
                (true, [false, false]) | (false, [false, _]) => break 0,
                (false, [true, false]) => break 1,
                _ => row += 1,
            }
        };
        taken[row][column] = true;
        if card.wide() {
            taken[row][1] = true;
        }
        let (block, line) = (row / rows, row % rows);
        let x = block as f32 * 2.0 * (SIDE + GAP) + column as f32 * (SIDE + GAP);
        let y = line as f32 * (SIDE + GAP);
        let w = if card.wide() { 2.0 * SIDE + GAP } else { SIDE };
        out.push((card, rect(x, y, x + w, y + SIDE)));
    }
    let size = out.iter().fold((1.0f32, 1.0f32), |(w, h), (_, r)| (w.max(r.right), h.max(r.bottom)));
    (out, size)
}

struct Widgets {
    data: Data,
    now: SYSTEMTIME,
    battery: Option<(u8, bool)>,
    places: Vec<(Card, Rect)>,
    size: (f32, f32),
    open: bool,
    alpha: f32,
    hover: Option<Card>,
}

impl Widgets {
    fn look(&mut self) -> bool {
        let data = DATA.lock().unwrap().clone().unwrap_or_default();
        let now = unsafe { GetLocalTime() };
        let battery = crate::menubar::battery();
        let minute = |t: &SYSTEMTIME| (t.wDay, t.wHour, t.wMinute);
        let same = data == self.data && minute(&now) == minute(&self.now) && battery == self.battery;
        (self.data, self.now, self.battery) = (data, now, battery);
        !same
    }

    fn cards(&self) -> Vec<Card> {
        let c = &self.data.cfg;
        let batteries = c.batteries && !self.batteries().is_empty();
        let all = [
            (c.clock, Card::Clock),
            (c.month, Card::Month),
            (c.weather, Card::Weather),
            (c.system, Card::System),
            (batteries, Card::Batteries),
            (c.agenda, Card::Agenda),
        ];
        all.into_iter().filter(|(on, _)| *on).map(|(_, card)| card).collect()
    }

    /// The PC's and the ones of what is connected: icon, name, level, charging.
    fn batteries(&self) -> Vec<(char, String, u8, bool)> {
        let own = self.battery.map(|(level, plugged)| (glyph::DISPLAY, t!("This PC").to_string(), level, plugged));
        let others = self.data.accessories.iter().map(|(name, level)| {
            let lower = name.to_lowercase();
            let icon = if ["mouse", "mx ", "g pro"].iter().any(|k| lower.contains(k)) {
                glyph::MOUSE
            } else if ["keyboard", "teclado", "keys"].iter().any(|k| lower.contains(k)) {
                glyph::KEYBOARD
            } else if ["controller", "gamepad", "xbox"].iter().any(|k| lower.contains(k)) {
                glyph::GAME
            } else {
                glyph::HEADPHONES
            };
            (icon, name.clone(), *level, false)
        });
        own.into_iter().chain(others).take(4).collect()
    }

    fn draw_clock(&self, p: &Painter, pal: &Palette, r: Rect) {
        let (cx, cy, radius) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, SIDE / 2.0 - 11.0);
        p.fill_circle(cx, cy, radius, pal.surface, 1.0);
        for i in 0..60 {
            let big = i % 5 == 0;
            let (from, wide) = if big { (radius - 9.0, 1.1) } else { (radius - 6.0, 0.5) };
            hand(p, (cx, cy), i as f32 / 60.0, (from, radius - 3.0), wide, pal.text, if big { 0.8 } else { 0.3 });
        }
        for (text, dx, dy) in [("12", 0.0, -1.0), ("3", 1.0, 0.0), ("6", 0.0, 1.0), ("9", -1.0, 0.0)] {
            let (x, y) = (cx + dx * (radius - 20.0), cy + dy * (radius - 20.0));
            p.text(text, Font::Body, rect(x - 14.0, y - 10.0, x + 14.0, y + 10.0), Align::Center, pal.text, 1.0);
        }
        let minutes = f32::from(self.now.wMinute);
        let hours = f32::from(self.now.wHour % 12) + minutes / 60.0;
        hand(p, (cx, cy), hours / 12.0, (-7.0, radius * 0.5), 2.6, pal.text, 1.0);
        hand(p, (cx, cy), minutes / 60.0, (-9.0, radius * 0.78), 1.8, pal.text, 1.0);
        p.fill_circle(cx, cy, 4.0, pal.accent, 1.0);
    }

    fn draw_month(&self, p: &Painter, pal: &Palette, r: Rect) {
        let inside = inflate(r, -PAD);
        let title = date_text(&self.now, "MMMM");
        p.text(&title, Font::Body, rect(inside.left, inside.top - 3.0, inside.right, inside.top + 15.0), Align::Left, pal.accent, 1.0);
        let first = first_weekday();
        let (year, month, today) = (i32::from(self.now.wYear), u32::from(self.now.wMonth), u32::from(self.now.wDay));
        // The weekday of the 1st, from today's.
        let start = (i64::from(self.now.wDayOfWeek) - i64::from(today) + 1).rem_euclid(7) as u32;
        let shift = (start + 7 - first) % 7;
        let (w, h) = ((inside.right - inside.left) / 7.0, 16.0);
        let top = inside.top + 20.0;
        for i in 0..7 {
            let x = inside.left + i as f32 * w;
            let letter: String = weekday_name((first + i) % 7).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            p.text(&letter, Font::Tiny, rect(x, top, x + w, top + h), Align::Center, pal.text_tertiary, 1.0);
        }
        for day in 1..=days_in(year, month) {
            let slot = shift + day - 1;
            let (x, y) = (inside.left + (slot % 7) as f32 * w, top + h + (slot / 7) as f32 * h);
            let cell = rect(x, y, x + w, y + h);
            if day == today {
                p.fill_circle(x + w / 2.0, y + h / 2.0, 8.6, pal.accent, 1.0);
            }
            let ink = match (day == today, (slot % 7 + first) % 7) {
                (true, _) => pal.on_accent,
                (_, 0 | 6) => pal.text_tertiary,
                _ => pal.text,
            };
            p.text(&day.to_string(), Font::Tiny, cell, Align::Center, ink, 1.0);
        }
    }

    fn draw_weather(&self, p: &Painter, pal: &Palette, r: Rect) {
        let inside = inflate(r, -PAD);
        let city = &self.data.cfg.city;
        let Some(weather) = &self.data.weather else {
            let text = if city.is_empty() { t!("Choose your city") } else { t!("Waiting for the weather…") };
            let middle = (r.top + r.bottom) / 2.0;
            p.text(&glyph::CLOUD.to_string(), Font::Icon, rect(r.left, middle - 34.0, r.right, middle - 4.0), Align::Center, pal.text_secondary, 1.0);
            p.text(text, Font::Body, rect(r.left + PAD, middle + 2.0, r.right - PAD, middle + 24.0), Align::Center, pal.text_secondary, 1.0);
            return;
        };
        let left = inside.left + 118.0;
        p.text(city, Font::Body, rect(inside.left, inside.top - 3.0, left, inside.top + 16.0), Align::Left, pal.text, 1.0);
        p.placed(inside.left, inside.top + 18.0, 1.55, |p| {
            p.text(&degrees(weather.now), Font::Title, rect(0.0, 0.0, 74.0, 30.0), Align::Left, pal.text, 1.0);
        });
        sky(p, pal, weather.sky, weather.daylight, (inside.left + 13.0, inside.bottom - 40.0), 13.0);
        p.text(weather.sky.label(), Font::Tiny, rect(inside.left, inside.bottom - 19.0, left - 4.0, inside.bottom + 1.0), Align::Left, pal.text_secondary, 1.0);
        let days = &weather.days[..weather.days.len().min(5)];
        let low = days.iter().map(|d| d.low).fold(f32::MAX, f32::min);
        let high = days.iter().map(|d| d.high).fold(f32::MIN, f32::max);
        let step = (inside.bottom - inside.top) / 5.0;
        for (i, day) in days.iter().enumerate() {
            let y = inside.top + i as f32 * step;
            let line = |x0: f32, x1: f32| rect(x0, y, x1, y + step);
            p.text(&weekday_name(day.weekday.into()), Font::Tiny, line(left, left + 34.0), Align::Left, pal.text_secondary, 1.0);
            sky(p, pal, day.sky, true, (left + 48.0, y + step / 2.0), 8.0);
            p.text(&degrees(day.low), Font::Tiny, line(left + 62.0, left + 90.0), Align::Right, pal.text_tertiary, 1.0);
            p.text(&degrees(day.high), Font::Tiny, line(inside.right - 28.0, inside.right), Align::Right, pal.text, 1.0);
            // Where that day's range falls in the whole week's.
            let (from, to) = (left + 96.0, inside.right - 32.0);
            let at = |v: f32| from + (to - from) * (v - low) / (high - low).max(1.0);
            let cy = y + step / 2.0;
            p.fill_round_rect(rect(from, cy - 2.0, to, cy + 2.0), 2.0, pal.control, 1.0);
            p.fill_round_rect(rect(at(day.low), cy - 2.0, at(day.high).max(at(day.low) + 4.0), cy + 2.0), 2.0, pal.accent, 1.0);
        }
    }

    fn draw_system(&self, p: &Painter, pal: &Palette, r: Rect) {
        let s = &self.data.stats;
        let cy = r.top + 56.0;
        for (dx, icon, name, value) in [(-36.0, glyph::CPU, "CPU", s.cpu), (36.0, glyph::MEMORY, "RAM", s.memory)] {
            let cx = (r.left + r.right) / 2.0 + dx;
            ring(p, pal, (cx, cy), 29.0, value / 100.0, if value >= 90.0 { pal.danger } else { pal.accent });
            p.text(&icon.to_string(), Font::IconSmall, rect(cx - 14.0, cy - 20.0, cx + 14.0, cy), Align::Center, pal.text_secondary, 1.0);
            p.text(&percent(value.round()), Font::Tiny, rect(cx - 24.0, cy - 1.0, cx + 24.0, cy + 15.0), Align::Center, pal.text, 1.0);
            p.text(name, Font::Tiny, rect(cx - 30.0, cy + 31.0, cx + 30.0, cy + 47.0), Align::Center, pal.text_tertiary, 1.0);
        }
        let half = (r.left + r.right) / 2.0;
        for (x0, x1, icon, rate) in [(r.left + 8.0, half, glyph::DOWNLOAD, s.down), (half, r.right - 8.0, glyph::UPLOAD, s.up)] {
            let line = rect(x0, r.bottom - 34.0, x1, r.bottom - 14.0);
            p.text(&icon.to_string(), Font::IconCaption, rect(line.left, line.top, line.left + 14.0, line.bottom), Align::Center, pal.text_tertiary, 1.0);
            p.text(&rate_label(rate), Font::Tiny, rect(line.left + 15.0, line.top, line.right, line.bottom), Align::Left, pal.text_secondary, 1.0);
        }
    }

    fn draw_batteries(&self, p: &Painter, pal: &Palette, r: Rect) {
        for (i, (icon, _, level, charging)) in self.batteries().into_iter().enumerate() {
            let (cx, cy) = (r.left + SIDE * (0.28 + 0.44 * (i % 2) as f32), r.top + 41.0 + (i / 2) as f32 * 70.0);
            let ink = if level <= 20 && !charging { pal.danger } else { crate::theme::island::PLAYING };
            ring(p, pal, (cx, cy), 23.0, f32::from(level) / 100.0, ink);
            p.text(&icon.to_string(), Font::IconSmall, rect(cx - 14.0, cy - 13.0, cx + 14.0, cy + 13.0), Align::Center, pal.text, 1.0);
            let text = if charging { format!("{} ⚡", percent(level)) } else { percent(level) };
            p.text(&text, Font::Tiny, rect(cx - 30.0, cy + 25.0, cx + 30.0, cy + 40.0), Align::Center, pal.text_secondary, 1.0);
        }
    }

    fn draw_agenda(&self, p: &Painter, pal: &Palette, r: Rect) {
        let inside = inflate(r, -PAD);
        p.text(&date_text(&self.now, "dddd"), Font::Tiny, rect(inside.left, inside.top - 3.0, inside.left + 84.0, inside.top + 13.0), Align::Left, pal.accent, 1.0);
        p.placed(inside.left, inside.top + 12.0, 1.6, |p| {
            p.text(&self.now.wDay.to_string(), Font::Title, rect(0.0, 0.0, 52.0, 26.0), Align::Left, pal.text, 1.0);
        });
        let left = inside.left + 96.0;
        if self.data.events.is_empty() {
            p.text(t!("Nothing coming up"), Font::Body, rect(left, inside.top, inside.right, inside.bottom), Align::Left, pal.text_tertiary, 1.0);
        }
        for (i, event) in self.data.events.iter().take(3).enumerate() {
            let y = inside.top - 2.0 + i as f32 * 45.0;
            p.fill_round_rect(rect(left, y + 2.0, left + 3.0, y + 36.0), 1.5, pal.accent, if event.now { 1.0 } else { 0.55 });
            p.text(&event.title, Font::Body, rect(left + 10.0, y, inside.right, y + 19.0), Align::Left, pal.text, 1.0);
            p.text(&event.when, Font::Tiny, rect(left + 10.0, y + 19.0, inside.right, y + 37.0), Align::Left, pal.text_secondary, 1.0);
        }
    }
}

impl View for Widgets {
    fn place(&self, env: &Env) -> (POINT, (f32, f32), f32) {
        let work = env.geo.work;
        let x = match self.data.cfg.side {
            WidgetSide::Left => work.left + env.px(EDGE),
            WidgetSide::Right => work.right - env.px(EDGE + self.size.0),
        };
        (POINT { x, y: work.top + env.px(EDGE) }, self.size, self.alpha)
    }

    fn step(&mut self, dt: f32) -> bool {
        approach(&mut self.alpha, if self.open { 1.0 } else { 0.0 }, dt, 9.0)
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        for (card, r) in &self.places {
            p.fill_round_rect(*r, RADIUS, pal.layer, OPACITY);
            p.stroke_round_rect(inflate(*r, -0.5), RADIUS - 0.5, pal.stroke, 1.0, 1.0);
            match card {
                Card::Clock => self.draw_clock(p, pal, *r),
                Card::Month => self.draw_month(p, pal, *r),
                Card::Weather => self.draw_weather(p, pal, *r),
                Card::System => self.draw_system(p, pal, *r),
                Card::Batteries => self.draw_batteries(p, pal, *r),
                Card::Agenda => self.draw_agenda(p, pal, *r),
            }
        }
    }

    fn on(&mut self, event: Event, env: &Env, _gfx: &Gfx) -> bool {
        let changed = match event {
            Event::Wake | Event::Tick => self.look(),
            Event::Screen => true,
            Event::Close => {
                self.open = false;
                return true;
            }
            Event::Move(x, y) => {
                self.hover = self.places.iter().find(|(_, r)| contains(r, x, y)).map(|(c, _)| *c);
                return false;
            }
            // Without a city there is no weather: it asks for it.
            Event::Up(..) if self.hover == Some(Card::Weather) && self.data.weather.is_none() => {
                ask(Ask::Event(UiEvent::PickCity));
                return false;
            }
            _ => return false,
        };
        if changed || self.places.is_empty() {
            (self.places, self.size) = arrange(&self.cards(), env.room().1 - 2.0 * EDGE);
        }
        changed
    }

    fn over(&self) -> bool {
        !self.open && self.alpha <= 0.0
    }

    /// Until the next minute (or at once, to place what was read when opening).
    fn every(&self) -> Option<Duration> {
        if self.places.is_empty() && self.now.wYear != 0 && !self.cards().is_empty() {
            return Some(Duration::ZERO);
        }
        Some(Duration::from_millis(u64::from(60 - self.now.wSecond.min(59)) * 1000))
    }
}

fn degrees(value: f32) -> String {
    // As a whole number: "-0" isn't a temperature.
    format!("{}°", value.round() as i32)
}

/// A clock's hand: `turn` from 0 to 1, from and to those distances.
fn hand(p: &Painter, (cx, cy): (f32, f32), turn: f32, (from, to): (f32, f32), half: f32, ink: Color, opacity: f32) {
    let (sin, cos) = (turn * TAU).sin_cos();
    let at = |along: f32, side: f32| (cx + sin * along + cos * side, cy - cos * along + sin * side);
    p.polygon(&[at(from, -half), at(to, -half), at(to, half), at(from, half)], ink, opacity);
}

/// A ring filled clockwise from the top.
fn ring(p: &Painter, pal: &Palette, (cx, cy): (f32, f32), radius: f32, part: f32, ink: Color) {
    let arc = |part: f32, ink: Color| {
        let steps = ((64.0 * part) as usize).max(2);
        let at = |r: f32, i: usize| {
            let (sin, cos) = (part * TAU * i as f32 / steps as f32).sin_cos();
            (cx + sin * r, cy - cos * r)
        };
        let outer = (0..=steps).map(|i| at(radius, i));
        let inner = (0..=steps).rev().map(|i| at(radius - 5.0, i));
        p.polygon(&outer.chain(inner).collect::<Vec<_>>(), ink, 1.0);
    };
    arc(1.0, pal.control);
    let part = part.clamp(0.0, 1.0);
    if part > 0.0 {
        arc(part, ink);
        // Round ends.
        for turn in [0.0, part] {
            let (sin, cos) = (turn * TAU).sin_cos();
            p.fill_circle(cx + sin * (radius - 2.5), cy - cos * (radius - 2.5), 2.5, ink, 1.0);
        }
    }
}

/// A small drawing of the sky, `r` tall from its center.
fn sky(p: &Painter, pal: &Palette, sky: Sky, day: bool, (cx, cy): (f32, f32), r: f32) {
    let gold = crate::theme::island::AWAKE;
    // Opaque: a cloud is several circles, one over the other.
    let grey = mix(pal.layer, pal.text, 0.62);
    let light = |cx: f32, cy: f32, r: f32| {
        if day {
            p.fill_circle(cx, cy, r * 0.62, gold, 1.0);
            (0..8).for_each(|i| hand(p, (cx, cy), i as f32 / 8.0, (r * 0.78, r * 1.05), r * 0.07, gold, 1.0));
        } else {
            p.text(&glyph::MOON.to_string(), if r > 10.0 { Font::Icon } else { Font::IconSmall }, rect(cx - 14.0, cy - 14.0, cx + 14.0, cy + 14.0), Align::Center, gold, 1.0);
        }
    };
    let cloud = |cx: f32, cy: f32, r: f32| {
        p.fill_circle(cx - r * 0.42, cy + r * 0.12, r * 0.36, grey, 1.0);
        p.fill_circle(cx + r * 0.08, cy - r * 0.14, r * 0.5, grey, 1.0);
        p.fill_circle(cx + r * 0.52, cy + r * 0.14, r * 0.34, grey, 1.0);
        p.fill_round_rect(rect(cx - r * 0.42, cy, cx + r * 0.52, cy + r * 0.48), r * 0.1, grey, 1.0);
    };
    // What falls from the cloud: three strokes or dots.
    let fall = |draw: &dyn Fn(f32, f32)| (0..3).for_each(|i| draw(cx + (i as f32 - 1.0) * r * 0.5, cy + r * 0.72));
    match sky {
        Sky::Clear => light(cx, cy, r),
        Sky::Partly => {
            light(cx + r * 0.35, cy - r * 0.3, r * 0.75);
            cloud(cx - r * 0.1, cy + r * 0.25, r * 0.85);
        }
        Sky::Cloudy => cloud(cx, cy, r),
        Sky::Fog => (0..3).for_each(|i| {
            let y = cy + (i as f32 - 1.0) * r * 0.5;
            p.fill_round_rect(rect(cx - r * 0.8, y - r * 0.09, cx + r * 0.8, y + r * 0.09), r * 0.09, grey, 1.0);
        }),
        Sky::Drizzle | Sky::Rain => {
            cloud(cx, cy - r * 0.25, r);
            let long = if sky == Sky::Rain { 0.5 } else { 0.25 };
            fall(&|x, y| hand(p, (x, y - r * 0.1), 0.53, (0.0, r * long), r * 0.07, pal.accent, 1.0));
        }
        Sky::Snow => {
            cloud(cx, cy - r * 0.25, r);
            fall(&|x, y| p.fill_circle(x, y, r * 0.12, pal.text, 1.0));
        }
        Sky::Storm => {
            cloud(cx, cy - r * 0.25, r);
            let (x, y) = (cx, cy + r * 0.2);
            p.polygon(&[(x + r * 0.1, y), (x - r * 0.25, y + r * 0.42), (x, y + r * 0.42), (x - r * 0.12, y + r * 0.85), (x + r * 0.3, y + r * 0.3), (x + r * 0.05, y + r * 0.3)], gold, 1.0);
        }
    }
}

fn date_text(at: &SYSTEMTIME, format: &str) -> String {
    let format: Vec<u16> = format.encode_utf16().chain([0]).collect();
    let mut text = [0u16; 64];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(at), PCWSTR(format.as_ptr()), Some(&mut text), PCWSTR::null()) };
    let text = String::from_utf16_lossy(&text[..(n.max(1) - 1) as usize]);
    // Some languages write them in lower case; on its own it goes in upper case.
    let mut letters = text.chars();
    letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

/// "Sun", "Mon"… (0 is Sunday), as Windows writes it.
fn weekday_name(day: u32) -> String {
    // 2 January 2000 was a Sunday.
    date_text(&SYSTEMTIME { wYear: 2000, wMonth: 1, wDay: 2 + day as u16, ..Default::default() }, "ddd")
}

/// The day the week starts on in this region (0 is Sunday).
fn first_weekday() -> u32 {
    let mut text = [0u16; 4];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut text)) };
    // Windows counts from Monday.
    let monday = if n > 0 { char::from_u32(text[0].into()).and_then(|c| c.to_digit(7)).unwrap_or(0) } else { 0 };
    (monday + 1) % 7
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Card; 6] = [Card::Clock, Card::Month, Card::Weather, Card::System, Card::Batteries, Card::Agenda];

    #[test]
    fn cards_do_not_overlap_and_fill_the_holes() {
        for height in [200.0, 400.0, 700.0, 1400.0] {
            let (places, (w, h)) = arrange(&ALL, height);
            assert!(h <= height.max(SIDE));
            for (i, (_, a)) in places.iter().enumerate() {
                assert!(a.right <= w && a.bottom <= h);
                assert!(places[i + 1..].iter().all(|(_, b)| a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top));
            }
        }
        // The second small one goes up, next to the first.
        let (places, _) = arrange(&[Card::Clock, Card::Weather, Card::Month], 700.0);
        assert_eq!((places[2].1.left, places[2].1.top), (SIDE + GAP, 0.0));
    }

    /// Picture of all of them in target/photos.
    #[test]
    #[ignore]
    fn photo_of_all() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        kyse_core::i18n::set_language(kyse_core::i18n::Language::Spanish);
        let skies = [Sky::Partly, Sky::Storm, Sky::Rain, Sky::Snow, Sky::Clear];
        let days = skies.iter().zip([(19.0, 31.0), (21.0, 29.0), (17.0, 24.0), (-2.0, 6.0), (18.0, 33.0)]);
        let days = days.enumerate().map(|(i, (&sky, (low, high)))| kyse_core::weather::Day { weekday: i as u8, sky, low, high }).collect();
        let event = |title: &str, when: &str, now| EventView { title: title.into(), when: when.into(), now };
        let data = Data {
            cfg: WidgetsConfig { city: "Rosario".into(), ..Default::default() },
            weather: Some(Weather { now: 28.4, sky: Sky::Partly, daylight: true, days }),
            stats: SystemStats { cpu: 23.0, memory: 61.0, down: 1_250_000, up: 48_000, ..Default::default() },
            accessories: vec![("MX Master 3".into(), 65), ("Teclado".into(), 15), ("WH-1000XM4".into(), 90)],
            events: vec![event("Reunión de equipo", "ahora", true), event("Dentista", "mañana, 10:30", false)],
        };
        let now = SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 27, wHour: 10, wMinute: 9, ..Default::default() };
        let (places, size) = arrange(&ALL, 900.0);
        let this = Widgets { data, now, battery: Some((82, true)), places, size, open: true, alpha: 1.0, hover: None };
        let mut gfx = Gfx::new(192.0).unwrap();
        let surface = crate::gfx::Surface::new((size.0 * 2.0) as i32, (size.1 * 2.0) as i32).unwrap();
        gfx.frame(&surface, |p| this.draw(p, &Palette::with(&AppearanceConfig::default()))).unwrap();
        surface.save(&dir.join("widgets.bmp"));
    }

    #[test]
    fn months() {
        assert_eq!((days_in(2024, 2), days_in(2100, 2), days_in(2026, 12), days_in(2026, 11)), (29, 28, 31, 30));
    }

    #[test]
    fn temperatures_have_no_minus_zero() {
        assert_eq!((degrees(-0.3), degrees(21.6), degrees(-10.2)), ("0°".into(), "22°".into(), "-10°".into()));
    }
}
