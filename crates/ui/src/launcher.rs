//! Botón flotante dentro de la barra de tareas que abre el panel de ajustes.
//! Va donde se elija en Ajustes o donde se suelte al arrastrarlo; de fábrica,
//! al principio de la barra, o junto al reloj si ahí está el botón de Inicio.
//! Al principio y con la isla también en la barra, se coloca a su lado y la
//! sigue con un resorte cuando ella cambia de ancho.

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

/// Separación entre la isla y el botón.
const GAP: f32 = 8.0;
/// La opacidad más baja que todavía recibe el ratón en toda la superficie.
const CLICKABLE: f32 = 0.01;
const PILL_H: f32 = 30.0;
/// Lo que ocupa el botón con su separación (la isla va detrás si está a la izquierda).
pub const SLOT: f32 = PILL_H + GAP;

/// Lo que hay que mover el ratón (DIPs) para que sea arrastrar y no un clic.
const DRAG: f32 = 5.0;

/// Dónde va de verdad: resuelve la posición automática.
fn place(cfg: &Config) -> LauncherPlace {
    match cfg.taskbar.launcher_place {
        LauncherPlace::Auto if screen::start_button_first() => LauncherPlace::Tray,
        LauncherPlace::Auto => LauncherPlace::Start,
        place => place,
    }
}

/// ¿Está al principio de la barra, donde también va la isla?
pub fn at_start(cfg: &Config) -> bool {
    cfg.taskbar.launcher && place(cfg) == LauncherPlace::Start
}

/// Lo que la isla deja libre antes del reloj: solo aire, o también el botón.
pub fn room_at_tray(cfg: &Config) -> f32 {
    GAP + if cfg.taskbar.launcher && place(cfg) == LauncherPlace::Tray { SLOT } else { 0.0 }
}

/// Un tramo de la barra: de dónde a dónde va, dónde empieza la zona del reloj
/// y lo que ocupa el botón (px).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    start: f32,
    end: f32,
    tray: Option<f32>,
    size: f32,
    /// Separación del borde de la barra, y del reloj.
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

    /// Al revés: la parte de la barra en la que cae ese punto.
    fn part(&self, spot: f32) -> f32 {
        let room = self.end - self.size - self.start;
        if room > 0.0 { ((spot - self.start) / room).clamp(0.0, 1.0) } else { 0.0 }
    }
}

/// El botón, mientras se tiene pulsado.
#[derive(Debug, Clone, Copy)]
struct Press {
    /// Dónde estaba el ratón, y cuánto había de ahí al principio del botón.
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
    /// Barra vertical: `x` recorre la barra de arriba abajo.
    vertical: bool,
    pill_w: f32,
    /// Dónde va y por dónde se puede mover.
    place: LauncherPlace,
    at: f32,
    track: Track,
    press: Option<Press>,
    /// El botón va detrás de la isla (si no, antes que ella).
    after_island: bool,

    x: Spring,
    placed: bool,
    hovered: bool,
    /// Kyse en pausa: el botón muestra el icono de pausa.
    paused: bool,
    /// El panel está abierto (el botón se queda resaltado).
    pub open: bool,
    keep_awake: bool,
    /// Lo que se elige en Ajustes: mostrarlo, icono, fondo y color.
    enabled: bool,
    icon: char,
    background: bool,
    color: Color,
    /// Tiempo que queda de "mantener despierto" ("45 min"), si tiene duración.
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

    /// Cuenta atrás de "mantener despierto", para el tooltip.
    pub fn set_awake_left(&mut self, left: Option<String>) {
        if self.awake_left != left {
            self.awake_left = left;
            self.update_tooltip();
        }
    }

    /// El botón solo tiene un icono (y un punto ámbar): el tooltip dice qué es
    /// y qué significa el punto.
    fn update_tooltip(&mut self) {
        let text = match (self.keep_awake, &self.awake_left) {
            _ if self.paused => t!("Kyse en pausa\nAbre el panel para reanudarlo").to_string(),
            (false, _) => t!("Ajustes de Kyse").to_string(),
            (true, None) => t!("Ajustes de Kyse\nMantener despierto: activado").to_string(),
            (true, Some(left)) => tf!("Ajustes de Kyse\nMantener despierto: quedan {left}"),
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
        // Solo la rueda: un círculo del alto de la píldora.
        self.pill_w = PILL_H;
        let vertical = geo.edge.vertical();
        let along = ((self.pill_w + 2.0) * s).ceil() as i32;
        let (w_px, h_px) = if vertical { ((geo.bar.right - geo.bar.left).max(1), along) } else { (along, geo.bar.bottom - geo.bar.top) };
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px.max(1))?;
        }
        if self.scale != s || self.bar_left != geo.bar.left || self.vertical != vertical {
            self.placed = false; // reubicar sin animación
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
        // Solo hace falta saberlo si va ahí.
        (self.place == LauncherPlace::Tray).then(|| screen::tray_start(self.vertical)).flatten().map(|x| x as f32)
    }

    /// La zona del reloj crece y encoge con sus iconos: el botón la sigue.
    pub fn follow_tray(&mut self) -> bool {
        let tray = self.tray();
        std::mem::replace(&mut self.track.tray, tray) != tray
    }

    /// Dónde empieza el botón a lo largo de la barra (px de pantalla): su
    /// borde izquierdo o, con la barra vertical, el de arriba.
    pub fn start_px(&self) -> i32 {
        self.x.value.round() as i32
    }

    pub fn tick(&mut self, dt: f32, island_edge: Option<f32>, fullscreen: bool) -> Option<u32> {
        let target_x = match island_edge.filter(|_| self.after_island && !self.vertical) {
            Some(edge) => edge + GAP * self.scale,
            None => self.track.spot(self.place, self.at),
        };
        // Al arrastrarlo va pegado al ratón.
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
        // En pausa, la navaja cerrada aunque el botón lleve otro icono.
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
                // Sin fondo: solo un círculo tenue al pasar el ratón o con el panel abierto.
                // En reposo queda uno que no se ve: por lo transparente del todo,
                // Windows deja pasar los clics a la barra.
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
                // Insignia ámbar arriba a la derecha, con aro oscuro para separarla.
                let (bx, by) = (pill.right - 5.0, pill.top + 5.0);
                p.fill_circle(bx, by, 4.5, FILL, 1.0);
                p.fill_circle(bx, by, 3.2, AWAKE, 1.0);
            }
        });
        if let Err(err) = result {
            tracing::warn!("no pude dibujar el botón: {err:#}");
            return;
        }
        let start = self.start_px() - self.scale.round() as i32;
        let pos = if self.vertical { POINT { x: self.bar_left, y: start } } else { POINT { x: start, y: self.top } };
        if let Err(err) = self.surface.present(self.hwnd, pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (botón) falló: {err:#}");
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

    /// El ratón a lo largo de la barra (px de pantalla).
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

    /// Al soltar: `Some` con la parte de la barra si se arrastró, `None` si
    /// fue un clic.
    pub fn on_release(&mut self) -> Option<f32> {
        unsafe {
            let _ = ReleaseCapture();
        }
        let press = self.press.take()?;
        press.moved.then(|| self.track.part(self.x.value))
    }

    /// `held`: con el botón izquierdo pulsado.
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
        // Sin saber dónde está el reloj, al final.
        assert_eq!(Track { tray: None, ..track }.spot(P::Tray, 0.0), 1882.0);
        // Donde se suelta es donde vuelve a salir, también en otra pantalla.
        assert_eq!(track.spot(P::Custom, track.part(700.0)).round(), 700.0);
        for at in [-3.0, 0.0, 0.5, 1.0, 9.0, f32::NAN] {
            let x = track.spot(P::Custom, at);
            assert!((0.0..=1890.0).contains(&x), "{at}: {x}");
        }
        // Una barra más corta que el botón no lo rompe.
        let short = Track { end: 20.0, tray: None, ..track };
        assert_eq!(short.spot(P::Tray, 0.0), 0.0);
        assert_eq!(short.part(5.0), 0.0);
    }

    #[test]
    fn the_button_without_background_takes_every_click() {
        let mut gfx = Gfx::new(96.0).unwrap();
        let surface = Surface::new(40, 40).unwrap();
        gfx.frame(&surface, |p| p.fill_round_rect(rect(0.0, 0.0, 40.0, 40.0), 0.0, FILL_HOVER, CLICKABLE)).unwrap();
        assert!(surface.pixels().chunks(4).all(|p| p[3] > 0), "Windows deja pasar los clics");
        // Y no se ve.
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
