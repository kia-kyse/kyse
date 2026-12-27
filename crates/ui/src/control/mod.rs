//! The control center, like the one on a Mac: network, sound, brightness and
//! what is playing, in one place. It opens from the menu bar or with a shortcut.

mod switches;

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyse_core::i18n::percent;
use kyse_core::Config;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use crate::anim::{approach, Spring};
use crate::audio::{self, AudioWatcher, Level};
use crate::bar_watch::{self, Link};
use crate::dock::apps;
use crate::gfx::{contains, mix, rect, Align, Font, Gfx, Image, Painter, Rect};
use crate::glyph;
use crate::media::{MediaCmd, MediaInfo, SharedMedia};
use crate::panel::{Field, QuickAction};
use crate::popup::{self, ask, Ask, Env, Event, View};
use crate::theme::{size, Palette};
use crate::widgets;
use crate::UiEvent;
use switches::{Facts, Job, Switches};

pub(crate) const TITLE: &str = "Control center";
/// Room for the shadow around it.
const SHADOW: f32 = 24.0;
const WIDTH: f32 = 332.0;
const PAD: f32 = 12.0;
const GAP: f32 = 10.0;
const RADIUS: f32 = 18.0;
const CARD_RADIUS: f32 = 14.0;
/// Height of a row with a round button.
const ROW: f32 = 46.0;
const SLIDER_CARD: f32 = 70.0;
const MEDIA_CARD: f32 = 68.0;
const SMALL: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Switch {
    Wifi,
    Bluetooth,
    Focus,
    NightLight,
    Dark,
    Awake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Switch(Switch),
    /// The name of a switch: its page in Windows' settings.
    More(Switch),
    Volume,
    Brightness,
    Mute,
    Previous,
    Play,
    Next,
    Settings,
    Capture,
    Lock,
}

/// Where each thing goes, in DIPs from the corner of the control center.
#[derive(Debug, Clone, PartialEq, Default)]
struct Plan {
    cards: Vec<Rect>,
    hits: Vec<(Hit, Rect)>,
    height: f32,
}

impl Plan {
    fn of(&self, hit: Hit) -> Option<Rect> {
        self.hits.iter().find(|(h, _)| *h == hit).map(|(_, r)| *r)
    }

    fn at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().find(|(_, r)| contains(r, x, y)).map(|(h, _)| *h)
    }
}

/// Only what this PC has takes room.
fn plan(facts: &Facts, volume: bool, media: bool) -> Plan {
    let mut out = Plan::default();
    let (left, right) = (PAD, WIDTH - PAD);
    let half = (right - left - GAP) / 2.0;
    let mut y = PAD;
    let switch = |s: Switch| match s {
        Switch::Wifi => facts.wifi.is_some(),
        Switch::Bluetooth => facts.bluetooth.is_some(),
        Switch::Focus => facts.focus.is_some(),
        Switch::NightLight => facts.night_light.is_some(),
        Switch::Dark | Switch::Awake => true,
    };
    // Two columns: each card takes the rows it has.
    let columns = [[Switch::Wifi, Switch::Bluetooth, Switch::Focus], [Switch::NightLight, Switch::Dark, Switch::Awake]];
    let mut all: Vec<Switch> = columns.concat().into_iter().filter(|s| switch(*s)).collect();
    let second = all.split_off(all.len().div_ceil(2));
    let rows = all.len();
    let tall = rows as f32 * ROW + 12.0;
    for (column, x) in [(all, left), (second, left + half + GAP)] {
        out.cards.push(rect(x, y, x + half, y + tall));
        for (i, s) in column.into_iter().enumerate() {
            let top = y + 6.0 + i as f32 * ROW;
            out.hits.push((Hit::Switch(s), rect(x + 6.0, top + 4.0, x + 48.0, top + ROW - 4.0)));
            out.hits.push((Hit::More(s), rect(x + 48.0, top + 4.0, x + half - 4.0, top + ROW - 4.0)));
        }
    }
    y += tall + GAP;
    if media {
        let r = rect(left, y, right, y + MEDIA_CARD);
        out.cards.push(r);
        let cy = (r.top + r.bottom) / 2.0;
        for (i, hit) in [Hit::Next, Hit::Play, Hit::Previous].into_iter().enumerate() {
            let cx = right - 26.0 - i as f32 * 34.0;
            out.hits.push((hit, rect(cx - 17.0, cy - 17.0, cx + 17.0, cy + 17.0)));
        }
        y += MEDIA_CARD + GAP;
    }
    for (there, hit) in [(facts.brightness.is_some(), Hit::Brightness), (volume, Hit::Volume)] {
        if !there {
            continue;
        }
        out.cards.push(rect(left, y, right, y + SLIDER_CARD));
        if hit == Hit::Volume {
            out.hits.push((Hit::Mute, rect(left + 6.0, y + 30.0, left + 40.0, y + 64.0)));
        }
        out.hits.push((hit, rect(left + 40.0, y + 30.0, right - 6.0, y + 64.0)));
        y += SLIDER_CARD + GAP;
    }
    let third = (right - left - 2.0 * GAP) / 3.0;
    for (i, hit) in [Hit::Capture, Hit::Lock, Hit::Settings].into_iter().enumerate() {
        let x = left + i as f32 * (third + GAP);
        let r = rect(x, y, x + third, y + SMALL);
        out.cards.push(r);
        out.hits.push((hit, r));
    }
    out.height = y + SMALL + PAD;
    out
}

/// The track of a slider inside its area.
fn track(area: Rect) -> Rect {
    let cy = (area.top + area.bottom) / 2.0;
    rect(area.left + 8.0, cy - 3.0, area.right - 14.0, cy + 3.0)
}

pub(crate) struct ControlCenter {
    /// Under what it opened from (px).
    at: POINT,
    open: bool,
    alpha: f32,
    grow: Spring,
    plan: Plan,
    switches: Switches,
    facts: Facts,
    /// What was just pressed, until Windows confirms it.
    dark: bool,
    awake: bool,
    awake_there: bool,
    network: String,
    audio: Option<AudioWatcher>,
    volume: Option<Level>,
    output: String,
    /// What is shown: goes after the real one, smoothly.
    levels: [f32; 2],
    media: Option<(SharedMedia, Sender<MediaCmd>)>,
    track: Option<MediaInfo>,
    cover: Option<Image>,
    drag: Option<Hit>,
    hover: Option<Hit>,
    lit: Vec<(Hit, f32)>,
}

/// Opens it under `at` (px), or closes it.
pub(crate) fn toggle(at: POINT, cfg: &Config, media: Option<(SharedMedia, Sender<MediaCmd>)>) {
    let awake = cfg.keep_awake.enabled;
    let awake_there = cfg.installed(kyse_core::modules::Module::KeepAwake);
    popup::toggle(TITLE, &cfg.appearance, move |env, gfx| {
        let hwnd = env.hwnd.0 as isize;
        let audio = audio::spawn(Arc::new(Mutex::new(None)), hwnd, popup::WM_WAKE).ok();
        let mut this = ControlCenter {
            at,
            open: true,
            alpha: 0.0,
            // The spring rests within a quarter of a unit: in %.
            grow: Spring::new(92.0),
            plan: Plan::default(),
            switches: Switches::new(hwnd),
            facts: Facts::default(),
            dark: !crate::theme::system_uses_light_theme(),
            awake,
            awake_there,
            network: String::new(),
            audio,
            volume: None,
            output: String::new(),
            levels: [0.0; 2],
            media,
            track: None,
            cover: None,
            drag: None,
            hover: None,
            lit: Vec::new(),
        };
        this.look(gfx);
        this.levels = this.wanted_levels();
        Some(this)
    });
}

impl ControlCenter {
    /// Reads everything that may have changed. `true` if something did.
    fn look(&mut self, gfx: &Gfx) -> bool {
        let facts = self.switches.facts.lock().unwrap().clone();
        let sound = audio::CURRENT.lock().unwrap().clone();
        let (volume, output) = sound.map_or((None, String::new()), |(level, name)| (Some(level), name));
        let network = bar_watch::seen().network.filter(|n| n.link != Link::None).map(|n| n.name).unwrap_or_default();
        let now = self.media.as_ref().and_then(|(shared, _)| shared.lock().unwrap().clone());
        let same = facts == self.facts && volume == self.volume && output == self.output && network == self.network && now == self.track;
        if now != self.track {
            let art = now.as_ref().and_then(|t| t.art.clone());
            if art != self.track.as_ref().and_then(|t| t.art.clone()) || self.cover.is_none() {
                self.cover = art.and_then(|a| gfx.image(&a.pixels, a.width, a.height));
            }
            self.track = now;
        }
        // While dragging, the finger decides.
        if self.drag == Some(Hit::Brightness) {
            self.facts = Facts { brightness: self.facts.brightness, ..facts };
        } else {
            self.facts = facts;
        }
        if self.drag != Some(Hit::Volume) {
            self.volume = volume;
        }
        (self.output, self.network) = (output, network);
        self.plan = plan(&self.facts, self.volume.is_some(), self.track.is_some());
        !same
    }

    fn wanted_levels(&self) -> [f32; 2] {
        let volume = self.volume.map_or(0.0, |v| if v.muted { 0.0 } else { v.volume });
        [self.facts.brightness.unwrap_or(0.0), volume]
    }

    fn is_on(&self, s: Switch) -> bool {
        match s {
            Switch::Wifi => self.facts.wifi == Some(true),
            Switch::Bluetooth => self.facts.bluetooth == Some(true),
            Switch::Focus => self.facts.focus == Some(true),
            Switch::NightLight => self.facts.night_light == Some(true),
            Switch::Dark => self.dark,
            Switch::Awake => self.awake,
        }
    }

    fn flip(&mut self, s: Switch) {
        let on = !self.is_on(s);
        // It changes at once; if Windows says no, it goes back.
        match s {
            Switch::Wifi => {
                self.facts.wifi = Some(on);
                self.switches.ask(Job::Wifi(on));
            }
            Switch::Bluetooth => {
                self.facts.bluetooth = Some(on);
                self.switches.ask(Job::Bluetooth(on));
            }
            Switch::Focus => {
                self.facts.focus = Some(on);
                self.switches.ask(Job::Focus(on));
            }
            Switch::NightLight => {
                self.facts.night_light = Some(on);
                self.switches.ask(Job::NightLight(on));
            }
            Switch::Dark => {
                self.dark = on;
                ask(Ask::Event(UiEvent::Quick(QuickAction::Theme)));
            }
            Switch::Awake if self.awake_there => {
                self.awake = on;
                ask(Ask::Toggle(Field::KeepAwake));
            }
            Switch::Awake => {}
        }
    }

    fn slide(&mut self, hit: Hit, x: f32) {
        let Some(area) = self.plan.of(hit) else { return };
        let t = track(area);
        let v = ((x - t.left) / (t.right - t.left)).clamp(0.0, 1.0);
        match hit {
            Hit::Volume => {
                if let Some(audio) = &self.audio {
                    audio.set(v);
                }
                self.volume = Some(Level { volume: v, muted: false });
                self.levels[1] = v;
            }
            Hit::Brightness => {
                self.switches.ask(Job::Brightness(v));
                self.facts.brightness = Some(v);
                self.levels[0] = v;
            }
            _ => {}
        }
    }

    fn click(&mut self, hit: Hit) {
        let play = |cmd| {
            if let Some((_, tx)) = &self.media {
                let _ = tx.send(cmd);
            }
        };
        match hit {
            Hit::Switch(s) => self.flip(s),
            Hit::More(s) => {
                let page = match s {
                    Switch::Wifi => "ms-settings:network-wifi",
                    Switch::Bluetooth => "ms-settings:bluetooth",
                    Switch::Focus => "ms-settings:quiethours",
                    Switch::NightLight => "ms-settings:nightlight",
                    Switch::Dark => "ms-settings:colors",
                    Switch::Awake => return self.flip(s),
                };
                apps::open(page, &[]);
                self.open = false;
            }
            Hit::Mute => {
                if let Some(audio) = &self.audio {
                    audio.toggle_mute();
                }
            }
            Hit::Previous => play(MediaCmd::Previous),
            Hit::Play => play(MediaCmd::PlayPause),
            Hit::Next => play(MediaCmd::Next),
            Hit::Settings => {
                ask(Ask::Settings);
                self.open = false;
            }
            Hit::Capture => {
                ask(Ask::Event(UiEvent::RunShortcut(kyse_core::shortcuts::Shortcut::Capture)));
                self.open = false;
            }
            Hit::Lock => {
                self.open = false;
                unsafe {
                    let _ = windows::Win32::System::Shutdown::LockWorkStation();
                }
            }
            Hit::Volume | Hit::Brightness => {}
        }
    }

    fn lit(&self, hit: Hit) -> f32 {
        self.lit.iter().find(|(h, _)| *h == hit).map_or(0.0, |(_, v)| *v)
    }

    fn draw_switch(&self, p: &Painter, pal: &Palette, s: Switch, r: Rect, more: Rect) {
        let (icon, name) = match s {
            Switch::Wifi => (glyph::WIFI, "Wi-Fi"),
            Switch::Bluetooth => (glyph::BLUETOOTH, "Bluetooth"),
            Switch::Focus => (glyph::BELL, t!("Do not disturb")),
            Switch::NightLight => (glyph::SUN, t!("Night light")),
            Switch::Dark => (glyph::MOON, t!("Dark mode")),
            Switch::Awake => (glyph::COFFEE, t!("Keep awake")),
        };
        let on = self.is_on(s);
        let k = self.lit(Hit::Switch(s));
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        p.fill_circle(cx, cy, 15.0 + k * 1.5, if on { pal.accent } else { pal.control }, 1.0);
        let ink = if on { pal.on_accent } else { pal.text };
        p.text(&icon.to_string(), Font::IconSmall, rect(cx - 15.0, cy - 15.0, cx + 15.0, cy + 15.0), Align::Center, ink, 1.0);
        let state = match s {
            Switch::Wifi if on && !self.network.is_empty() => self.network.as_str(),
            _ if on => t!("On|state"),
            _ => t!("Off|state"),
        };
        if self.hover == Some(Hit::More(s)) {
            p.fill_round_rect(more, size::RADIUS_CONTROL, pal.hover, 1.0);
        }
        // The long names, a bit smaller.
        let line = rect(more.left + 4.0, cy - 17.0, more.right - 2.0, cy + 1.0);
        let font = if p.measure(Font::Body, name) > line.right - line.left { Font::Tiny } else { Font::Body };
        p.text(name, font, line, Align::Left, pal.text, 1.0);
        p.text(state, Font::Tiny, rect(more.left + 4.0, cy, more.right - 2.0, cy + 16.0), Align::Left, pal.text_tertiary, 1.0);
    }

    fn draw_slider(&self, p: &Painter, pal: &Palette, hit: Hit, area: Rect) {
        let (name, icon, detail, level) = if hit == Hit::Volume {
            let icon = self.volume.map_or(glyph::VOLUME, audio::glyph);
            (t!("Sound"), icon, self.output.as_str(), self.levels[1])
        } else {
            (t!("Brightness"), glyph::BRIGHTNESS, "", self.levels[0])
        };
        let (left, right) = (PAD + 14.0, WIDTH - PAD - 14.0);
        p.text(name, Font::Body, rect(left, area.top - 24.0, left + 110.0, area.top), Align::Left, pal.text, 1.0);
        let end = percent((level * 100.0).round() as u8);
        p.text(&end, Font::Tiny, rect(right - 40.0, area.top - 24.0, right, area.top), Align::Right, pal.text_secondary, 1.0);
        p.text(detail, Font::Tiny, rect(left + 100.0, area.top - 24.0, right - 44.0, area.top), Align::Right, pal.text_tertiary, 1.0);
        p.text(&icon.to_string(), Font::IconSmall, rect(left - 6.0, area.top, left + 24.0, area.bottom), Align::Center, pal.text_secondary, 1.0);
        widgets::slider(p, pal, track(area), level, true, self.drag == Some(hit) || self.hover == Some(hit));
    }

    fn draw_media(&self, p: &Painter, pal: &Palette, track: &MediaInfo) {
        let Some(play) = self.plan.of(Hit::Play) else { return };
        let cy = (play.top + play.bottom) / 2.0;
        let cover = rect(PAD + 10.0, cy - 24.0, PAD + 58.0, cy + 24.0);
        match &self.cover {
            Some(image) => p.image(image, cover, 8.0, 1.0),
            None => {
                p.fill_round_rect(cover, 8.0, pal.control, 1.0);
                p.text(&glyph::MUSIC.to_string(), Font::Icon, cover, Align::Center, pal.text_secondary, 1.0);
            }
        }
        let room = self.plan.of(Hit::Previous).map_or(play.left, |r| r.left) - 4.0;
        p.text(&track.title, Font::Body, rect(cover.right + 10.0, cy - 18.0, room, cy + 1.0), Align::Left, pal.text, 1.0);
        p.text(&track.artist, Font::Tiny, rect(cover.right + 10.0, cy, room, cy + 17.0), Align::Left, pal.text_tertiary, 1.0);
        let icons = [(Hit::Previous, glyph::PREVIOUS), (Hit::Play, if track.playing { glyph::PAUSE } else { glyph::PLAY }), (Hit::Next, glyph::NEXT)];
        for (hit, icon) in icons {
            let Some(r) = self.plan.of(hit) else { continue };
            p.fill_round_rect(r, 17.0, pal.hover, self.lit(hit));
            p.text(&icon.to_string(), Font::IconSmall, r, Align::Center, pal.text, 1.0);
        }
    }

    fn draw_all(&self, p: &Painter, pal: &Palette) {
        let whole = rect(0.0, 0.0, WIDTH, self.plan.height);
        widgets::shadow(p, pal, whole, RADIUS, 1.0);
        p.fill_round_rect(whole, RADIUS, pal.layer, 1.0);
        p.stroke_round_rect(crate::gfx::inflate(whole, -0.5), RADIUS - 0.5, pal.stroke, 1.0, 1.0);
        for card in &self.plan.cards {
            p.fill_round_rect(*card, CARD_RADIUS, pal.surface, 1.0);
        }
        for (hit, r) in &self.plan.hits {
            match hit {
                Hit::Switch(s) => {
                    if let Some(more) = self.plan.of(Hit::More(*s)) {
                        self.draw_switch(p, pal, *s, *r, more);
                    }
                }
                Hit::Volume | Hit::Brightness => self.draw_slider(p, pal, *hit, *r),
                Hit::Capture | Hit::Lock | Hit::Settings => {
                    let (icon, name) = match hit {
                        Hit::Capture => (glyph::PHOTO, t!("Capture|button")),
                        Hit::Lock => (glyph::LOCK, t!("Lock|button")),
                        _ => (glyph::SETTINGS, t!("Settings")),
                    };
                    p.fill_round_rect(*r, CARD_RADIUS, pal.hover, self.lit(*hit));
                    let ink = mix(pal.text_secondary, pal.text, self.lit(*hit));
                    p.text(&icon.to_string(), Font::Icon, rect(r.left, r.top + 8.0, r.right, r.top + 36.0), Align::Center, ink, 1.0);
                    p.text(name, Font::Tiny, rect(r.left + 4.0, r.top + 38.0, r.right - 4.0, r.bottom - 6.0), Align::Center, pal.text_secondary, 1.0);
                }
                _ => {}
            }
        }
        if let Some(track) = &self.track {
            self.draw_media(p, pal, track);
        }
    }
}

impl View for ControlCenter {
    fn place(&self, env: &Env) -> (POINT, (f32, f32), f32) {
        let size = (WIDTH + 2.0 * SHADOW, self.plan.height + 2.0 * SHADOW);
        let px = (env.px(size.0), env.px(size.1));
        (popup::beside(self.at, px, env.px(SHADOW - 8.0), env.geo.work), size, self.alpha)
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut moving = approach(&mut self.alpha, if self.open { 1.0 } else { 0.0 }, dt, if self.open { 22.0 } else { 26.0 });
        moving |= self.grow.step(if self.open { 100.0 } else { 94.0 }, dt);
        for (now, wanted) in self.levels.iter_mut().zip([self.facts.brightness.unwrap_or(0.0), self.volume.map_or(0.0, |v| if v.muted { 0.0 } else { v.volume })]) {
            moving |= approach(now, wanted, dt, 24.0);
        }
        if let Some(hit) = self.hover {
            if !self.lit.iter().any(|(h, _)| *h == hit) {
                self.lit.push((hit, 0.0));
            }
        }
        for (hit, v) in &mut self.lit {
            moving |= approach(v, if self.hover == Some(*hit) { 1.0 } else { 0.0 }, dt, 18.0);
        }
        self.lit.retain(|(_, v)| *v > 0.0);
        moving
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        let k = self.grow.value / 100.0;
        // It grows from the edge it hangs from.
        let x = SHADOW + WIDTH * (1.0 - k) / 2.0;
        p.placed(x, SHADOW, k, |p| self.draw_all(p, pal));
    }

    fn on(&mut self, event: Event, _env: &Env, gfx: &Gfx) -> bool {
        let inside = |x: f32, y: f32| (x - SHADOW, y - SHADOW);
        match event {
            Event::Move(x, y) => {
                let (x, y) = inside(x, y);
                if let Some(hit) = self.drag {
                    self.slide(hit, x);
                    return true;
                }
                let hover = self.plan.at(x, y);
                let changed = hover != self.hover;
                self.hover = hover;
                changed
            }
            Event::Leave => self.hover.take().is_some(),
            Event::Down(x, y) => {
                let (x, y) = inside(x, y);
                if let Some(hit @ (Hit::Volume | Hit::Brightness)) = self.plan.at(x, y) {
                    self.drag = Some(hit);
                    self.slide(hit, x);
                }
                true
            }
            Event::Up(x, y) => {
                if self.drag.take().is_none() {
                    let (x, y) = inside(x, y);
                    if let Some(hit) = self.plan.at(x, y) {
                        self.click(hit);
                    }
                }
                true
            }
            Event::Wheel(notches) => {
                if let (Some(Hit::Volume | Hit::Mute), Some(audio)) = (self.hover, &self.audio) {
                    audio.step(notches * 0.04);
                }
                false
            }
            Event::Key(key) if key == VK_ESCAPE.0 => {
                self.open = false;
                true
            }
            Event::Close => {
                self.open = false;
                true
            }
            Event::Wake | Event::Tick => self.look(gfx),
            Event::Screen => {
                self.cover = None;
                self.track = None;
                self.dark = !crate::theme::system_uses_light_theme();
                self.look(gfx);
                true
            }
            Event::Key(_) | Event::Char(_) => false,
        }
    }

    fn over(&self) -> bool {
        !self.open && self.alpha <= 0.0
    }

    /// The network and the music don't tell this window.
    fn every(&self) -> Option<Duration> {
        Some(Duration::from_millis(400))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Facts {
        Facts { wifi: Some(true), bluetooth: Some(false), night_light: Some(false), focus: Some(false), brightness: Some(0.5), ready: true }
    }

    /// Picture of it in target/photos.
    #[test]
    #[ignore]
    fn photo_with_everything() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        kyse_core::i18n::set_language(kyse_core::i18n::Language::Spanish);
        let track = MediaInfo { title: "Un vestido y un amor".into(), artist: "Fito Páez".into(), app: String::new(), playing: true, art: None, album: String::new(), duration_ms: 0 };
        let this = ControlCenter {
            at: POINT::default(),
            open: true,
            alpha: 1.0,
            grow: Spring::new(100.0),
            plan: plan(&all(), true, true),
            switches: Switches::new(0),
            facts: all(),
            dark: true,
            awake: false,
            awake_there: true,
            network: "Casa".into(),
            audio: None,
            volume: None,
            output: "Auriculares".into(),
            levels: [0.5, 0.35],
            media: None,
            track: Some(track),
            cover: None,
            drag: None,
            hover: None,
            lit: Vec::new(),
        };
        let mut gfx = Gfx::new(192.0).unwrap();
        let surface = crate::gfx::Surface::new((WIDTH * 2.0) as i32, (this.plan.height * 2.0) as i32).unwrap();
        gfx.frame(&surface, |p| this.draw_all(p, &Palette::with(&Config::default().appearance))).unwrap();
        surface.save(&dir.join("control-center.bmp"));
    }

    #[test]
    fn nothing_overlaps_and_everything_fits() {
        for facts in [all(), Facts::default(), Facts { wifi: Some(true), ..Default::default() }] {
            for (volume, media) in [(true, true), (false, false)] {
                let plan = plan(&facts, volume, media);
                for (i, a) in plan.cards.iter().enumerate() {
                    assert!(a.left >= PAD && a.right <= WIDTH - PAD + 0.01 && a.bottom <= plan.height - PAD + 0.01);
                    for b in &plan.cards[i + 1..] {
                        assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "{a:?} {b:?}");
                    }
                }
                for (hit, r) in &plan.hits {
                    assert!(plan.cards.iter().any(|c| c.left <= r.left && c.right >= r.right && c.top <= r.top && c.bottom >= r.bottom), "{hit:?}");
                    assert_eq!(plan.at((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0), Some(*hit));
                }
            }
        }
    }

    #[test]
    fn what_the_pc_does_not_have_is_not_shown() {
        let plan = plan(&Facts::default(), true, false);
        assert!(plan.of(Hit::Switch(Switch::Wifi)).is_none() && plan.of(Hit::Brightness).is_none() && plan.of(Hit::Play).is_none());
        assert!(plan.of(Hit::Switch(Switch::Dark)).is_some() && plan.of(Hit::Volume).is_some());
    }
}
