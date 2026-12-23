//! La Dynamic Island: una píldora que muestra lo que suena, la hora al pasar
//! el ratón, avisos breves, el estante de archivos y qué app usa el micrófono
//! o la cámara. Puede anclarse arriba (izquierda, centro, derecha) o dentro de
//! la barra de tareas a la izquierda.

use kyse_core::i18n::percent;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use kyse_core::{Config, IslandConfig, IslandPosition};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{RECT, HWND, POINT};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_FORMAT_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SetWindowDisplayAffinity, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

use crate::anim::{approach, Spring};
use crate::app_icons::{self, AppIcon};
use crate::gfx::{inflate, rect, Align, Color, Font, Gfx, Painter, Rect, Surface};
use crate::glyph;
use crate::audio::{self, AudioWatcher, Level, SharedLevel};
use crate::bluetooth::{self, BluetoothWatcher};
use crate::brightness::{self, BrightnessControl, SharedBrightness};
use crate::notices::{Notice, Notices, Sensor, Usage};
use crate::privacy::{self, PrivacyWatcher};
use crate::shelf::DropEvent;
use crate::media::{self, MediaCmd, MediaInfo, SharedMedia};
use crate::screen::{BarEdge, Geometry};
use crate::theme::{self, island::{AWAKE, BORDER, CAMERA, CONTROL, FILL, MICROPHONE, ON_LIGHT, PLAYING, TEXT, TEXT_SECONDARY}};

/// La ventana es fija y transparente; la píldora se dibuja dentro.
const WIN_W: f32 = 520.0;
const WIN_H: f32 = 368.0;
const TOP: f32 = 8.0;
/// Lo más alta que puede ser abierta, con sus elementos en cualquier orden.
#[cfg(test)]
pub const MAX_OPEN_H: f32 = WIN_H - 2.0 * TOP;
const SIDE: f32 = 12.0;

const IDLE: (f32, f32) = (116.0, 26.0);
/// Lo más ancha que puede ser con texto, y el aire a cada lado en reposo.
const MAX_W: f32 = 460.0;
const IDLE_PAD: f32 = 14.0;
const PIECE_GAP: f32 = 12.0;
/// Lo que espera para encogerse cuando un dato pasa a ocupar menos: si no,
/// con cada medida la píldora daría un saltito.
const SHRINK_AFTER: Duration = Duration::from_secs(4);
/// Opacidad de la isla oculta que sigue atenta al ratón (1/255 al presentar).
const LURK_ALPHA: f32 = 0.004;
/// Ancho (DIPs) del borde de la pantalla que abre la isla oculta cuando el
/// botón de ajustes ocupa su sitio.
const CORNER_W: f32 = 4.0;
/// Margen para llegar desde la esquina hasta la isla ya abierta.
const CORNER_GRACE: Duration = Duration::from_millis(900);
const EXPANDED: (f32, f32) = (440.0, 92.0);
/// Alto extra de la isla abierta para la línea de la letra.
const LYRIC_H: f32 = 34.0;
/// En la barra, la píldora se centra en la fila hasta esta altura; si es más
/// alta crece hacia fuera de la barra (hacia arriba si la barra está abajo).
const BAR_ROW: f32 = 36.0;

const HOVER_DELAY: Duration = Duration::from_millis(140);
const LEAVE_GRACE: Duration = Duration::from_millis(320);
/// Cuánto queda a la vista el volumen tras el último cambio.
const LEVEL_TIME: Duration = Duration::from_millis(1500);
const PAUSED_LINGER: Duration = Duration::from_secs(20);
/// Durante un arrastre, a esta distancia de la isla aparece el estante.
const DROP_REACH: f32 = 90.0;
/// Filas de archivos visibles en el estante abierto.
const SHELF_ROWS: usize = 3;
const SHELF_HEADER: f32 = 44.0;
const SHELF_ROW: f32 = 30.0;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Idle,
    Compact,
    Expanded,
    Clock,
    Toast,
    /// Volumen recién cambiado.
    Level,
    /// Se está arrastrando algo cerca: "suéltalo aquí".
    Drop,
    /// Archivos guardados en el estante.
    Shelf,
    /// El estante al pasar el ratón: un archivo por fila.
    ShelfOpen,
    /// Abierta con un clic: pestañas y páginas.
    Open,
}

/// Lo que la isla abierta pide a la interfaz (lo demás lo hace ella).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum IslandAction {
    Output,
    StartTimer(u32),
    StopTimer,
    Clip(u64),
    WatchPick,
    WatchStop,
    CopyCode(String),
    /// «10 min más» en un recordatorio.
    Snooze(String),
    /// Pasar al móvil lo que hay en el estante.
    ShareShelf(Vec<PathBuf>),
}

/// Tras cerrarse sola al salir el ratón, cuánto espera la isla abierta.
const OPEN_LEAVE: Duration = Duration::from_millis(700);
/// Lo que aguanta abierta si se encoge y el ratón, quieto, queda fuera.
const CLICK_HOLD: Duration = Duration::from_secs(8);

/// Cuánto se ve, como poco, un aviso con un código.
const CODE_TIME: Duration = Duration::from_secs(10);
/// Un recordatorio espera a que alguien lo cierre, pero no para siempre.
const REMINDER_TIME: Duration = Duration::from_secs(120);
/// Ancho del botón «+10 min» de un recordatorio, desde el borde derecho.
const SNOOZE_W: f32 = 104.0;

/// Dónde se pulsó dentro del estante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressTarget {
    All,
    One(usize),
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LevelKind {
    Volume,
    Brightness,
}

/// Paso de volumen por cada muesca de la rueda, y de brillo (en puntos).
const WHEEL_BRIGHTNESS: i32 = 5;

struct LevelState {
    kind: LevelKind,
    level: Level,
    /// Lo que mide la barra ahora (se anima hacia `level.volume`).
    shown: f32,
    until: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anchor {
    TopLeft,
    TopCenter,
    TopRight,
    /// Píldora de avisos abajo: crece hacia arriba desde encima de la barra.
    BottomCenter,
    /// `left` y `row_center` en DIPs dentro de la ventana. Con `far`, `left`
    /// se cuenta desde la derecha: va antes del reloj.
    Bar { left: f32, far: bool, row_center: f32, grow_up: bool },
}

#[derive(Clone)]
struct Toast {
    icon: char,
    /// La app que avisa: sale su icono en vez del otro.
    app: AppIcon,
    text: String,
    /// Dato a la derecha (icono + texto), p. ej. la batería.
    detail: Option<(char, String)>,
    /// Lo que copia un clic.
    code: Option<String>,
    /// Es un recordatorio: ningún otro aviso lo tapa.
    reminder: bool,
    until: Instant,
}

struct Target {
    mode: Mode,
    width: f32,
    height: f32,
    alpha: f32,
}

pub struct Island {
    pub hwnd: HWND,
    surface: Surface,
    pos: POINT,
    scale: f32,
    anchor: Anchor,

    shared_media: SharedMedia,
    /// Letra sincronizada: la de la pista actual y la línea que se ve.
    lyrics: crate::lyrics::Cache,
    lyrics_on: bool,
    lyrics_online: bool,
    show_media: bool,
    /// Redondeo de las esquinas (0–100 %).
    roundness: u32,
    lyric_line: Option<String>,
    media: Option<MediaInfo>,
    paused_since: Option<Instant>,
    media_tx: Sender<MediaCmd>,
    /// Fuentes de música permitidas (las lee el hilo multimedia).
    media_filter: media::SourceFilter,
    /// Cuánto se ve un aviso (Ajustes › Dynamic Island).
    toast_time: Duration,

    hover_since: Option<Instant>,
    leave_at: Option<Instant>,
    /// Dónde y cuándo se pulsó algo en la isla abierta.
    clicked: Option<(POINT, Instant)>,
    toast: Option<Toast>,
    /// Recordatorios que esperan su turno.
    reminders: std::collections::VecDeque<String>,
    clock: (String, String),
    /// Próxima reunión del calendario ("Daily, en 10 min").
    event: Option<String>,
    /// Cuenta atrás de la reunión en la isla cerrada ("Daily 12 min").
    badge: Option<String>,
    /// Qué enseña en reposo y la batería del portátil (nivel, cargando).
    rest: kyse_core::IslandRest,
    /// Ancho del contenido en reposo, con cuántas cosas y desde cuándo.
    idle_width: std::cell::Cell<(f32, usize, Instant)>,

    shared_level: SharedLevel,
    level: Option<LevelState>,
    audio: Option<AudioWatcher>,
    shared_brightness: SharedBrightness,
    brightness: Option<BrightnessControl>,

    notices: Notices,
    _privacy: Option<PrivacyWatcher>,
    _bluetooth: Option<BluetoothWatcher>,
    privacy: Vec<Usage>,
    privacy_ready: bool,
    awake_until: Option<Instant>,
    /// Ventanas que Kyse dejó siempre encima.
    pinned: usize,
    timer: Option<crate::TimerView>,
    meter: crate::meter::Meter,
    /// Nivel suavizado del sonido para las barritas (0–1).
    bar_level: f32,

    shelf: Vec<PathBuf>,
    /// Hay un arrastre en curso en algún sitio (lo dice el gancho del ratón).
    dragging: bool,
    /// Kyse en pausa: no se muestra nada.
    paused: bool,
    hidden: bool,
    /// Abierta con un clic, y en qué pestaña.
    open: bool,
    page: kyse_core::IslandPage,
    pages: Vec<kyse_core::IslandPage>,
    /// Lo que se ve dentro de cada pestaña, y en qué orden.
    parts: kyse_core::Arrangement,
    open_on: kyse_core::IslandOpen,
    /// Datos de las pestañas.
    events: Vec<crate::EventView>,
    calendar_ready: bool,
    system: Option<crate::panel::SystemStats>,
    clips: Vec<crate::Clip>,
    agents: Option<crate::AgentsView>,
    accessories: Vec<(String, u8)>,
    watch: Option<crate::WatchView>,
    /// Va en la pantalla del ratón, y en cuál está ahora (HMONITOR).
    follow_pointer: bool,
    monitor: isize,
    /// El botón de ajustes va detrás de la isla en la barra.
    launcher_after: bool,
    /// Antes del reloj: lo que la ventana se aparta de él (px).
    from_tray: i32,
    /// Con el botón detrás y la isla oculta en la barra: la esquina de la
    /// pantalla (en píxeles) que la abre, en vez de su sitio.
    corner: Option<(i32, i32, i32, i32)>,
    corner_held: bool,
    drag_near: bool,
    /// El arrastre está encima de la isla.
    drop_hover: bool,
    press: Option<(f32, f32, PressTarget)>,

    mode: Mode,
    width: Spring,
    height: Spring,
    alpha: f32,
    target_alpha: f32,
    content: f32,
    started: Instant,

    window_visible: bool,
    was_animating: bool,
    dirty: bool,
    /// En este fotograma solo se mueven las barras de la música.
    bars_only: bool,
    /// Alto de las barras ya dibujado (en medios píxeles).
    last_bars: [i16; 3],
    /// Lo que ocupa en la ventana lo último que se enseñó, y con qué opacidad.
    /// `None`: hay que entregar la ventana entera.
    painted: Option<(RECT, f32)>,
}

/// En la barra, la isla empieza tras un hueco (el margen y el botón). Si con él
/// no cabe abierta en su ventana, parte del hueco pasa a mover la ventana:
/// (hueco que queda dentro, cuánto se mueve).
fn fit_open(room: f32) -> (f32, f32) {
    let moved = (room + crate::island_open::OPEN_W + TOP - WIN_W).max(0.0);
    (room - moved, moved)
}

impl Island {
    pub fn new(hwnd: HWND, geo: &Geometry, cfg: &Config, notify_msg: u32, level_msg: u32, notice_msg: u32) -> Result<Self> {
        let shared: SharedMedia = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let media_filter: media::SourceFilter = Arc::new(std::sync::atomic::AtomicU8::new(media::filter_bits(&cfg.island.media_sources)));
        {
            let shared = shared.clone();
            let raw = hwnd.0 as isize;
            let filter = media_filter.clone();
            std::thread::Builder::new()
                .name("island-media".into())
                .spawn(move || media::run(shared, rx, raw, notify_msg, filter))
                .context("lanzar hilo multimedia")?;
        }
        let shared_level: SharedLevel = Arc::new(Mutex::new(None));
        let audio = match audio::spawn(shared_level.clone(), hwnd.0 as isize, level_msg) {
            Ok(watcher) => Some(watcher),
            Err(err) => {
                tracing::warn!("no pude lanzar el hilo de audio: {err}");
                None
            }
        };
        let shared_brightness: SharedBrightness = Arc::new(Mutex::new(None));
        let brightness = match brightness::spawn(shared_brightness.clone(), hwnd.0 as isize, level_msg) {
            Ok(control) => Some(control),
            Err(err) => {
                tracing::warn!("no pude lanzar el hilo de brillo: {err}");
                None
            }
        };
        let notices = Notices::new(hwnd, notice_msg);
        let privacy_watcher = privacy::spawn(notices.clone())
            .map_err(|err| tracing::warn!("no pude vigilar el micrófono/cámara: {err}"))
            .ok();
        let bluetooth_watcher = bluetooth::spawn(notices.clone())
            .map_err(|err| tracing::warn!("no pude vigilar el Bluetooth: {err}"))
            .ok();
        let mut island = Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            pos: POINT::default(),
            scale: 1.0,
            anchor: Anchor::TopCenter,
            shared_media: shared,
            lyrics: crate::lyrics::Cache::default(),
            lyrics_on: false,
            lyrics_online: false,
            show_media: true,
            roundness: 100,
            lyric_line: None,
            event: None,
            badge: None,
            rest: cfg.island.rest,
            idle_width: std::cell::Cell::new((0.0, 0, Instant::now())),
            media_filter,
            toast_time: Duration::from_secs(u64::from(cfg.island.notice_seconds.clamp(1, 15))),
            reminders: Default::default(),
            media: None,
            paused_since: None,
            media_tx: tx,
            hover_since: None,
            leave_at: None,
            clicked: None,
            toast: None,
            clock: local_clock(),
            shared_level,
            level: None,
            audio,
            shared_brightness,
            brightness,
            notices,
            _privacy: privacy_watcher,
            _bluetooth: bluetooth_watcher,
            privacy: Vec::new(),
            privacy_ready: false,
            awake_until: None,
            timer: None,
            meter: Default::default(),
            bar_level: 0.0,
            pinned: 0,
            shelf: Vec::new(),
            dragging: false,
            paused: false,
            hidden: false,
            follow_pointer: false,
            monitor: 0,
            open: false,
            page: kyse_core::IslandPage::Music,
            pages: cfg.island.pages.clone(),
            parts: cfg.island.parts.clone(),
            open_on: cfg.island.open_on,
            events: Vec::new(),
            calendar_ready: false,
            system: None,
            clips: Vec::new(),
            agents: None,
            accessories: Vec::new(),
            watch: None,
            launcher_after: true,
            from_tray: 0,
            corner: None,
            corner_held: false,
            drag_near: false,
            drop_hover: false,
            press: None,
            mode: Mode::Hidden,
            width: Spring::new(IDLE.0),
            height: Spring::new(IDLE.1),
            alpha: 0.0,
            target_alpha: 0.0,
            content: 0.0,
            started: Instant::now(),
            window_visible: false,
            painted: None,
            was_animating: false,
            dirty: true,
            bars_only: false,
            last_bars: [0; 3],
        };
        island.relayout(geo, cfg)?;
        Ok(island)
    }

    /// Recalcula la posición de la ventana según la configuración y la pantalla.
    pub fn relayout(&mut self, geo: &Geometry, cfg: &Config) -> Result<()> {
        self.media_filter.store(media::filter_bits(&cfg.island.media_sources), std::sync::atomic::Ordering::Relaxed);
        self.lyrics_on = cfg.island.enabled && cfg.island.show_media && cfg.island.lyrics;
        self.lyrics_online = cfg.island.lyrics_online;
        self.show_media = cfg.island.show_media;
        self.roundness = cfg.island.roundness.min(100);
        self.rest = cfg.island.rest;
        self.open_on = cfg.island.open_on;
        self.pages = cfg.island.pages.clone();
        self.parts = cfg.island.parts.clone();
        if self.pages.is_empty() {
            self.open = false;
        } else if !self.pages.contains(&self.page) {
            self.page = self.pages[0];
        }
        self.calendar_ready = cfg.calendar.enabled && !cfg.calendar.ics_url.trim().is_empty();
        self.lyrics.track(self.media.as_ref(), self.lyrics_on, self.lyrics_online);
        self.toast_time = Duration::from_secs(u64::from(cfg.island.notice_seconds.clamp(1, 15)));
        let s = geo.scale();
        let w_px = (WIN_W * s).ceil() as i32;
        let h_px = (WIN_H * s).ceil() as i32;
        // Que no salga en capturas ni al compartir pantalla, si así se pidió.
        unsafe {
            let affinity = if cfg.island.in_captures { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
            let _ = SetWindowDisplayAffinity(self.hwnd, affinity);
        }
        // Arriba puede seguir a la pantalla del ratón; en la barra, siempre la principal.
        self.follow_pointer = cfg.island.enabled
            && cfg.island.display == kyse_core::IslandDisplay::Pointer
            && cfg.island.position != IslandPosition::TaskbarLeft;
        let m = if self.follow_pointer { pointer_monitor().map_or(geo.monitor, |(_, r)| r) } else { geo.monitor };
        self.monitor = if self.follow_pointer { pointer_monitor().map_or(0, |(h, _)| h) } else { 0 };
        // Apagada, solo queda la píldora de avisos (arriba, o abajo sobre la barra).
        let position = if cfg.island.enabled { Some(cfg.island.position) } else { cfg.island.notice_pill_position.island_position() };
        // Si Inicio está al principio de la barra, la isla va al otro lado,
        // antes del reloj, y crece hacia la izquierda.
        let far = !geo.edge.vertical() && crate::screen::start_button_first();
        let beside = !far && crate::launcher::at_start(cfg);
        let launcher_first = beside && cfg.taskbar.launcher_side == kyse_core::LauncherSide::Left;
        self.launcher_after = beside && !launcher_first;
        self.corner = None;
        let Some(position) = position else {
            let bottom = match geo.edge {
                BarEdge::Bottom => geo.bar.top.min(m.bottom),
                BarEdge::Top | BarEdge::Left | BarEdge::Right => m.bottom,
            };
            let pos = POINT { x: m.left + ((m.right - m.left) - w_px) / 2, y: bottom - h_px };
            return self.place(pos, Anchor::BottomCenter, w_px, h_px, s);
        };
        // Barra a un lado de la pantalla: la isla no cabe dentro; va arriba,
        // pegada a ella. Las esquinas también le dejan su sitio.
        let position = match (position, geo.edge) {
            (IslandPosition::TaskbarLeft, BarEdge::Left) => IslandPosition::TopLeft,
            (IslandPosition::TaskbarLeft, BarEdge::Right) => IslandPosition::TopRight,
            (position, _) => position,
        };
        let on_main = m == geo.monitor;
        let left = if on_main && geo.edge == BarEdge::Left { geo.bar.right } else { m.left };
        let right = if on_main && geo.edge == BarEdge::Right { geo.bar.left } else { m.right };
        let (pos, anchor) = match position {
            IslandPosition::TopLeft => (POINT { x: left, y: m.top }, Anchor::TopLeft),
            IslandPosition::TopCenter => {
                (POINT { x: m.left + ((m.right - m.left) - w_px) / 2, y: m.top }, Anchor::TopCenter)
            }
            IslandPosition::TopRight => (POINT { x: right - w_px, y: m.top }, Anchor::TopRight),
            IslandPosition::TaskbarLeft => {
                let bar_h = geo.bar_height();
                // Con el botón a la izquierda, la isla va detrás de él.
                let left = cfg.taskbar.left_margin + if launcher_first { crate::launcher::SLOT } else { 0.0 };
                if self.launcher_after {
                    let (x, w) = (geo.bar.left, (CORNER_W * s).ceil() as i32);
                    self.corner = Some((x, geo.bar.top, x + w, geo.bar.bottom));
                }
                let (left, x) = if far {
                    let end = crate::screen::tray_start(false).unwrap_or(geo.bar.right);
                    let (room, moved) = fit_open(crate::launcher::room_at_tray(cfg));
                    self.from_tray = (moved * s).round() as i32;
                    (room, (end - self.from_tray - w_px).max(geo.bar.left))
                } else {
                    let (room, moved) = fit_open(left);
                    (room, geo.bar.left + (moved * s).round() as i32)
                };
                match geo.edge {
                    BarEdge::Bottom | BarEdge::Left | BarEdge::Right => (
                        POINT { x, y: geo.bar.bottom - h_px },
                        Anchor::Bar { left, far, row_center: h_px as f32 / s - bar_h / 2.0, grow_up: true },
                    ),
                    BarEdge::Top => (
                        POINT { x, y: geo.bar.top },
                        Anchor::Bar { left, far, row_center: bar_h / 2.0, grow_up: false },
                    ),
                }
            }
        };
        self.place(pos, anchor, w_px, h_px, s)
    }

    fn place(&mut self, pos: POINT, anchor: Anchor, w_px: i32, h_px: i32, s: f32) -> Result<()> {
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px)?;
        }
        if (pos != self.pos || anchor != self.anchor) && self.window_visible {
            self.alpha = 0.0; // aparece con un fundido en su nuevo sitio
        }
        self.pos = pos;
        self.painted = None;
        self.anchor = anchor;
        self.scale = s;
        self.dirty = true;
        Ok(())
    }

    /// Con "la pantalla del ratón": ¿el ratón pasó a otra pantalla? (Entonces
    /// hay que volver a colocarla.) Mientras se usa la isla no se mueve.
    pub fn pointer_moved_screen(&self) -> bool {
        self.follow_pointer && self.hover_since.is_none() && pointer_monitor().is_some_and(|(h, _)| h != self.monitor)
    }

    /// Una regla o un perfil la esconde por ahora.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.dirty = true;
    }

    /// Oculta (o atenta al ratón sin verse): no ocupa sitio en la barra.
    fn lurking(&self) -> bool {
        self.alpha < 0.05 && self.target_alpha < 0.05
    }

    pub fn in_bar(&self) -> bool {
        matches!(self.anchor, Anchor::Bar { .. })
    }

    /// Antes del reloj: se aparta cuando salen o se van iconos de su zona.
    pub fn follow_tray(&mut self, geo: &Geometry) -> bool {
        if !matches!(self.anchor, Anchor::Bar { far: true, .. }) {
            return false;
        }
        let end = crate::screen::tray_start(false).unwrap_or(geo.bar.right);
        let x = (end - self.from_tray - self.surface.width).max(geo.bar.left);
        self.dirty |= x != self.pos.x;
        std::mem::replace(&mut self.pos.x, x) != x
    }

    /// Borde derecho de la píldora en píxeles de pantalla, si está visible en
    /// la barra (para colocar el botón de ajustes a continuación).
    pub fn bar_right_edge(&self) -> Option<f32> {
        if !matches!(self.anchor, Anchor::Bar { far: false, .. }) || self.lurking() {
            return None;
        }
        let (pill, _) = self.pill();
        Some(self.pos.x as f32 + pill.right * self.scale)
    }

    /// Cambió el volumen del sistema o el brillo (ambos avisan con el mismo
    /// mensaje). Si la isla está desactivada para el volumen, no muestra nada.
    pub fn on_level(&mut self, cfg: &IslandConfig) {
        let brightness_event = self.shared_brightness.lock().unwrap().take();
        if let Some(event) = brightness_event {
            match event {
                brightness::Event::Level(value) => self.show_level(LevelKind::Brightness, Level { volume: value, muted: false }),
                brightness::Event::Contrast(v) => self.notify(crate::glyph::BRIGHTNESS, tf!("Contraste al {v} %")),
                brightness::Event::Input(code) => {
                    self.notify(crate::glyph::MONITOR, tf!("Monitor a {}", kyse_core::automations::input_name(code)))
                }
                brightness::Event::Unsupported => {
                    self.notify(crate::glyph::WARNING, t!("El monitor no deja cambiar eso (DDC/CI)").into())
                }
            }
            return;
        }
        let level = self.shared_level.lock().unwrap().take();
        let Some(level) = level else { return };
        if cfg.show_volume {
            self.show_level(LevelKind::Volume, level);
        }
    }

    fn show_level(&mut self, kind: LevelKind, level: Level) {
        let until = Instant::now() + LEVEL_TIME;
        match &mut self.level {
            Some(state) if state.kind == kind => {
                state.level = level;
                state.until = until;
            }
            _ => self.level = Some(LevelState { kind, level, shown: level.volume, until }),
        }
        self.dirty = true;
    }

    /// Rueda sobre la isla: volumen, o brillo con Ctrl. `notches` > 0 sube.
    pub fn on_wheel(&mut self, notches: f32, ctrl: bool, cfg: &IslandConfig) {
        if !cfg.enabled || !cfg.scroll_volume || !self.is_visible() {
            return;
        }
        if ctrl {
            if let Some(control) = &self.brightness {
                let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
                control.step(brightness::Which::One(monitor.0 as isize), (notches * WHEEL_BRIGHTNESS as f32).round() as i32);
            }
        } else if let Some(audio) = &self.audio {
            audio.step(notches * cfg.volume_step.clamp(1, 20) as f32 / 100.0);
        }
    }

    /// Brillo de todos los monitores externos, con un atajo.
    pub fn step_brightness(&self, delta: i32) {
        if let Some(control) = &self.brightness {
            control.step(brightness::Which::All, delta);
        }
    }

    pub fn set_monitor(&self, which: brightness::Which, set: brightness::MonitorSet) {
        if let Some(control) = &self.brightness {
            control.set(which, set);
        }
    }

    /// Clic central: silenciar o quitar el silencio.
    pub fn on_middle_click(&mut self, cfg: &IslandConfig) {
        if cfg.enabled && cfg.scroll_volume && self.is_visible() {
            if let Some(audio) = &self.audio {
                audio.toggle_mute();
            }
        }
    }

    pub fn notify(&mut self, icon: char, text: String) {
        self.notify_detail(icon, text, None);
    }

    /// Un aviso de una app, con su icono (`icon`, si no se encuentra).
    pub fn notify_app(&mut self, app: AppIcon, icon: char, text: String) {
        self.notify(icon, text);
        if let Some(toast) = &mut self.toast {
            toast.app = app;
        }
    }

    fn notify_detail(&mut self, icon: char, text: String, detail: Option<(char, String)>) {
        self.keep_reminder();
        self.toast = Some(Toast { icon, app: AppIcon::default(), text, detail, code: None, reminder: false, until: Instant::now() + self.toast_time });
        self.dirty = true;
    }

    /// Un recordatorio. Si hay otro a la vista, espera.
    pub fn remind(&mut self, text: String) {
        self.reminders.push_back(text);
        self.next_reminder();
    }

    /// Otro aviso va a taparlo: volverá al acabar.
    fn keep_reminder(&mut self) {
        if let Some(t) = self.toast.take_if(|t| t.reminder) {
            self.reminders.push_front(t.text);
        }
    }

    fn next_reminder(&mut self) {
        if self.toast.is_some() {
            return;
        }
        let Some(text) = self.reminders.pop_front() else { return };
        let detail = Some((glyph::STOPWATCH, "+10 min".to_string()));
        self.toast = Some(Toast { icon: glyph::BELL, app: AppIcon::default(), text, detail, code: None, reminder: true, until: Instant::now() + REMINDER_TIME });
        self.dirty = true;
    }

    /// Un aviso con un código: se queda un rato más y un clic lo copia.
    pub fn notify_code(&mut self, app: AppIcon, icon: char, text: String, code: String) {
        self.keep_reminder();
        let until = Instant::now() + self.toast_time.max(CODE_TIME);
        self.toast = Some(Toast { icon, app, text, detail: Some((glyph::COPY, code.clone())), code: Some(code), reminder: false, until });
        self.dirty = true;
    }

    /// Avisos de los hilos vigilantes (micrófono/cámara, Bluetooth).
    pub fn on_notices(&mut self, cfg: &IslandConfig) {
        for notice in self.notices.drain() {
            match notice {
                Notice::Privacy(now) => {
                    // Lo que ya estaba en uso al arrancar solo enciende el indicador.
                    let first = !self.privacy_ready;
                    self.privacy_ready = true;
                    let started = now.iter().find(|u| !self.privacy.contains(u)).cloned().filter(|_| !first);
                    self.privacy = now;
                    if let (Some(u), true) = (started, cfg.show_privacy) {
                        let (icon, what) = match u.sensor {
                            Sensor::Microphone => (glyph::MICROPHONE, t!("el micrófono")),
                            Sensor::Camera => (glyph::CAMERA, t!("la cámara")),
                        };
                        self.notify(icon, tf!("{} usa {what}", u.app));
                    }
                }
                Notice::Device { name, connected, battery } if cfg.show_devices => {
                    let text = if connected { tf!("{name} conectados") } else { tf!("{name} desconectados") };
                    let detail = battery.map(|b| (bluetooth::battery_glyph(b), percent(b)));
                    self.notify_detail(glyph::HEADPHONES, text, detail);
                }
                Notice::Device { .. } => {}
            }
        }
        self.dirty = true;
    }

    /// Fin del "mantener despierto" con duración, para la cuenta atrás.
    pub fn set_awake_until(&mut self, until: Option<Instant>) {
        self.awake_until = until;
        self.dirty = true;
    }

    /// Cuántas ventanas hay fijadas encima (se ve en reposo).
    pub fn set_pinned(&mut self, count: usize) {
        if self.pinned != count {
            self.pinned = count;
            self.dirty = true;
        }
    }

    /// Temporizador en marcha (o `None` para quitarlo).
    pub fn set_event(&mut self, event: Option<String>) {
        if self.event != event {
            self.event = event;
            self.dirty = true;
        }
    }

    /// Cuenta atrás de la reunión para la isla cerrada (o `None`).
    pub fn set_badge(&mut self, badge: Option<String>) {
        if self.badge != badge {
            self.badge = badge;
            self.dirty = true;
        }
    }

    pub fn set_events(&mut self, events: Vec<crate::EventView>) {
        if self.events != events {
            self.events = events;
            self.dirty |= self.mode == Mode::Open;
        }
    }

    pub fn set_system(&mut self, stats: crate::panel::SystemStats) {
        let before = self.rest_pieces();
        self.system = Some(stats);
        self.dirty |= self.showing(kyse_core::IslandPage::System) || self.rest_changed(&before);
    }

    pub fn set_accessories(&mut self, levels: Vec<(String, u8)>) {
        if self.accessories != levels {
            self.accessories = levels;
            self.dirty = true;
        }
    }

    pub fn set_clips(&mut self, clips: Vec<crate::Clip>) {
        if self.clips != clips {
            self.clips = clips;
            self.dirty |= self.mode == Mode::Open;
        }
    }

    pub fn set_agents(&mut self, agents: Option<crate::AgentsView>) {
        if self.agents != agents {
            self.agents = agents;
            self.dirty = true;
        }
    }

    pub fn set_watch(&mut self, watch: Option<crate::WatchView>) {
        if self.watch != watch {
            self.watch = watch;
            self.dirty = true;
        }
    }

    /// La isla abierta enseña esta pestaña.
    pub fn showing(&self, page: kyse_core::IslandPage) -> bool {
        self.open && self.page == page
    }

    pub fn wants_stats(&self) -> bool {
        self.showing(kyse_core::IslandPage::System)
    }

    /// Pestaña con la que se abre: lo que está pasando (música, temporizador…).
    fn default_page(&self) -> kyse_core::IslandPage {
        use kyse_core::IslandPage as P;
        let want = if self.media.is_some() {
            P::Music
        } else if self.timer.is_some() {
            P::Timer
        } else if self.watch.as_ref().is_some_and(|w| w.active) {
            P::Watch
        } else if !self.events.is_empty() {
            P::Calendar
        } else {
            self.page
        };
        if self.pages.contains(&want) { want } else { self.pages.first().copied().unwrap_or(want) }
    }

    /// Lo que dibuja la isla abierta.
    fn open_view(&self, cfg: &IslandConfig) -> crate::island_open::OpenView {
        let music = self.visible_media(cfg).map(|m| {
            let (position, duration) = match *media::TIMELINE.lock().unwrap() {
                Some(t) => (t.now_ms().min(m.duration_ms.max(t.now_ms())), m.duration_ms),
                None => (0, m.duration_ms),
            };
            let lyrics = self.lyrics_around(position);
            crate::island_open::MusicView {
                title: m.title.clone(),
                artist: m.artist.clone(),
                app: m.app.clone(),
                playing: m.playing,
                has_art: m.art.is_some(),
                sample: false,
                position: if duration > 0 { position.min(duration) } else { position },
                duration,
                lyrics,
            }
        });
        let volume = audio::CURRENT.lock().unwrap().as_ref().map(|(l, name)| (l.volume, l.muted, name.clone()));
        crate::island_open::OpenView {
            pages: self.pages.clone(),
            page: self.page,
            parts: self.parts.visible(kyse_core::IslandPart::of(self.page), kyse_core::IslandPart::id),
            music,
            volume,
            events: self.events.clone(),
            calendar_ready: self.calendar_ready,
            stats: self.system,
            timer: self.timer.as_ref().and_then(|t| {
                let text = self.timer_text()?;
                let clock = text.rsplit(' ').next().unwrap_or(&text).to_string();
                Some((clock, t.phase.clone()))
            }),
            shelf: self.shelf.iter().map(|p| shelf_item(p)).collect(),
            clips: self.clips.clone(),
            agents: self.agents.clone(),
            accessories: self.accessories.clone(),
            watch: self.watch.clone(),
        }
    }

    /// Las tres líneas de la letra alrededor de `ms` (si hay letra).
    fn lyrics_around(&self, ms: u64) -> Option<[String; 3]> {
        if !self.lyrics_on {
            return None;
        }
        let lyrics = self.lyrics.ready()?;
        let i = lyrics.lines.partition_point(|(t, _)| *t <= ms + 250);
        let line = |k: Option<usize>| k.and_then(|k| lyrics.lines.get(k)).map(|(_, t)| t.clone()).unwrap_or_default();
        Some([line(i.checked_sub(2)), line(i.checked_sub(1)), line(Some(i))])
    }

    /// Lo elegido en "En reposo muestra", con lo que se sabe ahora.
    fn rest_pieces(&self) -> Vec<Piece> {
        let mut out = Vec::new();
        let r = &self.rest;
        if r.clock {
            out.push(Piece::text(self.clock.0.clone()));
        }
        if r.date {
            out.push(Piece { dim: true, ..Piece::text(self.clock.1.clone()) });
        }
        if let Some(s) = &self.system {
            let gauge = |label: &'static str, v: f32| Piece { label, room: "88%", ..Piece::text(percent(v.round() as u32)) };
            if r.cpu {
                out.push(gauge("CPU", s.cpu));
            }
            if let (true, Some(gpu)) = (r.gpu, s.gpu) {
                out.push(gauge("GPU", gpu));
            }
            if r.memory {
                out.push(gauge("RAM", s.memory));
            }
            for (on, label, rate) in [(r.download, "↓", s.down), (r.upload, "↑", s.up)] {
                if on {
                    // Por debajo de 1 KB/s es ruido: la unidad no baila.
                    let text = if rate < 1000 { "0 KB/s".to_string() } else { crate::panel::rate_label(rate) };
                    out.push(Piece { label, room: "88 KB/s", ..Piece::text(text) });
                }
            }
            if let (true, Some((level, charging))) = (r.battery, s.battery) {
                let icon = if charging { glyph::BATTERY_CHARGING } else { bluetooth::battery_glyph(level) };
                out.push(Piece::icon(icon, TEXT_SECONDARY, percent(level)));
            }
        }
        if let (true, Some((_, level))) = (r.accessories, self.accessories.iter().min_by_key(|(_, level)| *level)) {
            let tint = if *level <= 20 { AWAKE } else { TEXT_SECONDARY };
            out.push(Piece::icon(glyph::HEADPHONES, tint, percent(*level)));
        }
        if let Some(a) = &self.agents {
            // El que antes se va a acabar.
            let limit = a.limits.iter().filter(|_| r.ai_limit).max_by(|x, y| x.used.total_cmp(&y.used));
            if let Some(limit) = limit {
                let tint = if limit.used >= 80.0 { AWAKE } else { TEXT_SECONDARY };
                out.push(Piece::icon(glyph::EFFECTS, tint, percent(limit.used.round() as u32)));
            }
            if r.ai_tokens && a.today_tokens > 0 {
                let text = tf!("{} tokens", crate::island_open::tokens_label(a.today_tokens));
                // Con el límite al lado, la chispa ya está puesta.
                out.push(if limit.is_some() { Piece::text(text) } else { Piece::icon(glyph::EFFECTS, TEXT_SECONDARY, text) });
            }
        }
        out
    }

    fn rest_changed(&self, before: &[Piece]) -> bool {
        self.mode == Mode::Idle && self.rest_pieces() != before
    }

    /// Todo lo que lleva la píldora en reposo: primero lo que está pasando.
    fn idle_pieces(&self, cfg: &IslandConfig) -> Vec<Piece> {
        let mut out = Vec::new();
        let (mic, cam) = self.sensors(cfg);
        for (on, icon, tint) in [(mic, glyph::MICROPHONE, MICROPHONE), (cam, glyph::CAMERA, CAMERA)] {
            if on {
                out.push(Piece::icon(icon, tint, String::new()));
            }
        }
        out.extend(self.pinned_text().map(|t| Piece::icon(glyph::PIN, TEXT, t)));
        out.extend(self.timer_text().map(|t| Piece::icon(glyph::STOPWATCH, AWAKE, t)));
        out.extend(self.awake_text().map(|t| Piece::icon(glyph::COFFEE, AWAKE, t)));
        out.extend(self.badge.clone().map(|t| Piece::icon(glyph::CALENDAR, AWAKE, t)));
        out.extend(self.rest_pieces());
        out
    }

    /// El ancho que se usa para `need`: crece al momento y encoge con calma.
    fn settled(&self, need: f32, count: usize) -> f32 {
        let (width, before, since) = self.idle_width.get();
        if need >= width || count != before || since.elapsed() >= SHRINK_AFTER {
            self.idle_width.set((need, count, Instant::now()));
            return need;
        }
        width
    }

    pub fn set_timer(&mut self, timer: Option<crate::TimerView>) {
        if self.timer != timer {
            self.timer = timer;
            self.dirty = true;
        }
    }

    /// "12:34" o "Descanso 4:59".
    pub(crate) fn timer_text(&self) -> Option<String> {
        let timer = self.timer.as_ref()?;
        let left = timer.ends.saturating_duration_since(Instant::now()).as_secs();
        let clock = if left >= 3600 {
            format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
        } else {
            format!("{}:{:02}", left / 60, left % 60)
        };
        Some(match &timer.phase {
            Some(phase) => format!("{phase} {clock}"),
            None => clock,
        })
    }

    fn pinned_text(&self) -> Option<String> {
        (self.pinned > 0).then(|| self.pinned.to_string())
    }

    /// ¿Hay algo que dibujar en la píldora en reposo? (cuenta atrás o sensores)
    pub(crate) fn awake_text(&self) -> Option<String> {
        let left = self.awake_until?.checked_duration_since(Instant::now())?;
        let minutes = left.as_secs().div_ceil(60);
        Some(if minutes >= 60 { tf!("{} h {:02}", minutes / 60, minutes % 60) } else { tf!("{minutes} min") })
    }

    fn sensors(&self, cfg: &IslandConfig) -> (bool, bool) {
        if !cfg.show_privacy {
            return (false, false);
        }
        let mic = self.privacy.iter().any(|u| u.sensor == Sensor::Microphone);
        let cam = self.privacy.iter().any(|u| u.sensor == Sensor::Camera);
        (mic, cam)
    }

    // --- Estante -----------------------------------------------------------

    pub fn set_dragging(&mut self, active: bool) {
        self.dragging = active;
        if !active {
            self.drag_near = false;
        }
        self.dirty = true;
    }

    pub fn on_drop(&mut self, event: DropEvent) {
        match event {
            DropEvent::Hover(over) => self.drop_hover = over,
            DropEvent::Over => return,
            DropEvent::Drop(paths) => {
                for path in paths {
                    if !self.shelf.contains(&path) {
                        self.shelf.push(path);
                    }
                }
                self.dragging = false;
                self.drag_near = false;
            }
        }
        self.dirty = true;
    }

    pub fn remove_files(&mut self, paths: &[PathBuf]) {
        self.shelf.retain(|p| !paths.contains(p));
        self.dirty = true;
    }

    fn shelf_layout(&self) -> Option<(Rect, Mode)> {
        matches!(self.mode, Mode::Shelf | Mode::ShelfOpen).then(|| (self.pill().0, self.mode))
    }

    /// Botón pulsado dentro del estante (en píxeles de la ventana).
    pub fn on_press(&mut self, px: f32, py: f32) {
        self.press = None;
        if self.mode == Mode::Open {
            let (pill, _) = self.pill();
            let view = self.open_view_cached();
            if let Some(crate::island_open::Hit::ShelfRow(i)) = crate::island_open::hit(&pill, &view, px / self.scale, py / self.scale) {
                self.press = Some((px, py, PressTarget::One(i)));
            }
            return;
        }
        let Some((pill, mode)) = self.shelf_layout() else { return };
        if self.content < 0.5 {
            return;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let (cx, cy, r) = clear_button(&pill, mode);
        let target = if (x - cx).powi(2) + (y - cy).powi(2) <= (r + 4.0).powi(2) {
            PressTarget::Clear
        } else if mode == Mode::ShelfOpen && y > pill.top + SHELF_HEADER {
            let row = ((y - pill.top - SHELF_HEADER) / SHELF_ROW) as usize;
            if row < SHELF_ROWS.min(self.shelf.len()) { PressTarget::One(row) } else { PressTarget::All }
        } else {
            PressTarget::All
        };
        self.press = Some((px, py, target));
    }

    /// Con el botón pulsado: si ya es un arrastre, devuelve qué archivos sacar.
    pub fn on_drag_move(&mut self, px: f32, py: f32) -> Option<Vec<PathBuf>> {
        let (x0, y0, target) = self.press?;
        if target == PressTarget::Clear || (px - x0).abs().max((py - y0).abs()) < 6.0 * self.scale {
            return None;
        }
        self.press = None;
        match target {
            PressTarget::One(i) => self.shelf.get(i).map(|p| vec![p.clone()]),
            _ => Some(self.shelf.clone()),
        }
    }

    /// ¿Está el cursor cerca de la isla? (durante un arrastre)
    fn cursor_near(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let (pill, _) = self.pill();
        let s = self.scale;
        let reach = DROP_REACH * s;
        let (left, top) = (self.pos.x as f32 + pill.left * s - reach, self.pos.y as f32 + pill.top * s - reach);
        let (right, bottom) = (self.pos.x as f32 + pill.right * s + reach, self.pos.y as f32 + pill.bottom * s + reach);
        let (x, y) = (pt.x as f32, pt.y as f32);
        x >= left && x <= right && y >= top && y <= bottom
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn hovered(&self) -> bool {
        match (self.hover_since, self.leave_at) {
            (Some(since), None) => since.elapsed() >= HOVER_DELAY,
            (Some(since), Some(left)) => since.elapsed() >= HOVER_DELAY && left.elapsed() < LEAVE_GRACE,
            _ => false,
        }
    }

    fn visible_media<'a>(&'a self, cfg: &IslandConfig) -> Option<&'a MediaInfo> {
        if cfg.show_media {
            self.media.as_ref()
        } else {
            None
        }
    }

    fn target(&self, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> Target {
        // Oculta pero "al acecho": casi transparente (1/255), invisible a la
        // vista pero todavía recibe el ratón para poder abrirse.
        let idle_alpha = match (cfg.hide_when_idle, cfg.reveal_on_hover) {
            (false, _) => 1.0,
            // Se abre desde la esquina: su sitio no recoge el ratón.
            (true, true) if self.corner_mode(cfg) => 0.0,
            (true, true) => LURK_ALPHA,
            (true, false) => 0.0,
        };
        let hidden = Target { mode: Mode::Hidden, width: IDLE.0, height: IDLE.1, alpha: 0.0 };
        if self.paused || self.hidden || !cfg.notices_on() || (cfg.hide_in_fullscreen && fullscreen) {
            return hidden;
        }
        if cfg.enabled && cfg.shelf && (self.drop_hover || (self.dragging && self.drag_near)) {
            return Target { mode: Mode::Drop, width: 300.0, height: 56.0, alpha: 1.0 };
        }
        if self.open && cfg.enabled {
            let height = crate::island_open::height(&self.open_view(cfg));
            return Target { mode: Mode::Open, width: crate::island_open::OPEN_W, height, alpha: 1.0 };
        }
        if self.level.is_some() {
            let muted = self.level.as_ref().is_some_and(|l| l.level.muted);
            let width = LEVEL_SIDES + LEVEL_TRACK + level_value_width(muted, |font, text| gfx.measure(font, text));
            return Target { mode: Mode::Level, width, height: 40.0, alpha: 1.0 };
        }
        if let Some(toast) = &self.toast {
            let detail = toast.detail.as_ref().map_or(0.0, |(_, d)| gfx.measure(Font::Body, d) + 34.0);
            let w = (gfx.measure(Font::Body, &toast.text) + 60.0 + detail).min(MAX_W);
            return Target { mode: Mode::Toast, width: w, height: 40.0, alpha: 1.0 };
        }
        // Píldora de avisos: fuera de un aviso no se ve.
        if !cfg.enabled {
            return hidden;
        }
        let media = self.visible_media(cfg);
        let shelf = cfg.shelf && !self.shelf.is_empty();
        // "Solo con un clic": al pasar el ratón no se abre nada.
        if self.hovered() && self.open_on == kyse_core::IslandOpen::Hover {
            if shelf {
                let rows = self.shelf.len().min(SHELF_ROWS) as f32;
                let more = if self.shelf.len() > SHELF_ROWS { 22.0 } else { 0.0 };
                return Target { mode: Mode::ShelfOpen, width: 340.0, height: SHELF_HEADER + rows * SHELF_ROW + more + 8.0, alpha: 1.0 };
            }
            if media.is_some() {
                let extra = if self.lyrics_on && self.lyrics.ready().is_some() { LYRIC_H } else { 0.0 };
                return Target { mode: Mode::Expanded, width: EXPANDED.0, height: EXPANDED.1 + extra, alpha: 1.0 };
            }
            let (time, date) = &self.clock;
            let mut w = (gfx.measure(Font::Clock, time) + gfx.measure(Font::Caption, date) + 68.0).min(MAX_W);
            if let Some(event) = &self.event {
                // Debajo de la hora, la próxima reunión.
                w = w.max((gfx.measure(Font::Caption, event) + 76.0).min(MAX_W));
                return Target { mode: Mode::Clock, width: w, height: 82.0, alpha: 1.0 };
            }
            return Target { mode: Mode::Clock, width: w, height: 52.0, alpha: 1.0 };
        }
        if shelf {
            let w = (gfx.measure(Font::Body, &shelf_label(&self.shelf)) + 72.0).min(MAX_W);
            return Target { mode: Mode::Shelf, width: w, height: 34.0, alpha: 1.0 };
        }
        if let Some(m) = media {
            let lingering = self.paused_since.is_none_or(|t| t.elapsed() < PAUSED_LINGER);
            if m.playing || lingering {
                // Con carátula: carátula a la izquierda y ecualizador a la derecha.
                let extra = if m.art.is_some() { 72.0 } else { 56.0 };
                let w = (gfx.measure(Font::Body, &m.title) + extra + 2.0).clamp(90.0, MAX_W);
                return Target { mode: Mode::Compact, width: w, height: 34.0, alpha: 1.0 };
            }
        }
        // En reposo puede llevar la cuenta atrás y los sensores en uso; con
        // ellos se ve aunque esté activado "ocultar cuando no hay nada".
        let pieces = self.idle_pieces(cfg);
        if !pieces.is_empty() {
            let (count, need) = fitting(&pieces, |font, text| gfx.measure(font, text));
            return Target { mode: Mode::Idle, width: self.settled(need, count) + IDLE_PAD * 2.0, height: 28.0, alpha: 1.0 };
        }
        Target { mode: Mode::Idle, width: IDLE.0, height: IDLE.1, alpha: idle_alpha }
    }

    /// ¿Cambiaría de modo ahora mismo (p. ej. al vencer la pausa)?
    pub fn mode_outdated(&self, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> bool {
        self.target(cfg, fullscreen, gfx).mode != self.mode
    }

    /// Avanza la animación. Devuelve el intervalo del próximo frame o `None`
    /// si está quieta.
    pub fn tick(&mut self, dt: f32, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> Option<u32> {
        let now = Instant::now();
        if self.toast.as_ref().is_some_and(|t| now >= t.until) {
            self.toast = None;
        }
        self.next_reminder();
        // Tapado por un juego o un vídeo a pantalla completa, no se gasta.
        if cfg.hide_in_fullscreen && fullscreen {
            if let Some(t) = self.toast.as_mut().filter(|t| t.reminder) {
                t.until = now + REMINDER_TIME;
            }
        }
        if self.level.as_ref().is_some_and(|l| now >= l.until || (l.kind == LevelKind::Volume && !cfg.show_volume)) {
            self.level = None;
        }
        let corner = self.corner_mode(cfg);
        if corner {
            if self.cursor_in_corner() {
                if self.hover_since.is_none() {
                    self.hover_since = Some(now);
                }
                self.leave_at = None;
                self.corner_held = true;
            } else if std::mem::take(&mut self.corner_held) && self.hover_since.is_some() {
                // Tiempo para llevar el ratón de la esquina a la isla.
                self.leave_at = Some(now + CORNER_GRACE - LEAVE_GRACE.min(CORNER_GRACE));
            }
        }
        let grace = if self.open { OPEN_LEAVE } else { LEAVE_GRACE };
        if self.open && self.leave_at.is_some() && self.resting_on_click() {
            // No se fue el ratón: la isla cambió de alto al pasar de pestaña.
            self.leave_at = Some(now);
        }
        if self.leave_at.is_some_and(|t| t.elapsed() >= grace) {
            self.hover_since = None;
            self.leave_at = None;
            if self.open {
                self.open = false;
                self.dirty = true;
            }
        }

        if self.dragging && cfg.shelf {
            self.drag_near = self.cursor_near();
        }
        let target = self.target(cfg, fullscreen, gfx);
        self.target_alpha = target.alpha;
        if target.mode != self.mode {
            self.mode = target.mode;
            self.content = 0.0;
        }

        let mut moving = self.width.step(target.width, dt);
        if let Some(state) = &mut self.level {
            moving |= approach(&mut state.shown, state.level.volume, dt, 22.0);
        }
        moving |= self.height.step(target.height, dt);
        moving |= approach(&mut self.alpha, target.alpha, dt, 14.0);
        let near = (self.width.value - target.width).abs() < 30.0 && (self.height.value - target.height).abs() < 12.0;
        if near {
            moving |= approach(&mut self.content, 1.0, dt, 10.0);
        } else {
            moving = true;
        }

        let playing = self.visible_media(cfg).is_some_and(|m| m.playing);
        if playing && cfg.music_bars && matches!(self.mode, Mode::Compact | Mode::Expanded) {
            // Raíz para que la música bajita también se vea; sube rápido y cae suave.
            let target = self.meter.peak().unwrap_or(0.0).sqrt();
            if target > self.bar_level {
                self.bar_level = target;
            } else {
                approach(&mut self.bar_level, target, dt, 9.0);
            }
        } else {
            self.bar_level = 0.0;
        }
        // Con las animaciones de Windows desactivadas, el ecualizador queda quieto.
        let live = matches!(self.mode, Mode::Compact | Mode::Expanded) && playing && self.alpha > 0.0 && !theme::reduced_motion();
        // Letra: la línea cambia con la canción; mientras se busca, se vigila.
        let lyric = if self.mode == Mode::Expanded { self.current_lyric() } else { None };
        if lyric != self.lyric_line {
            self.lyric_line = lyric;
            self.dirty = true;
        }
        let lyric_live = (self.mode == Mode::Expanded && self.lyrics_on && self.media.is_some())
            || (self.mode == Mode::Open && self.page == kyse_core::IslandPage::Music && playing);
        let open_ticking = self.mode == Mode::Open && self.page == kyse_core::IslandPage::Timer && self.timer.is_some();
        if lyric_live || open_ticking {
            self.dirty = true;
        }
        let waiting = (self.hover_since.is_some() && !self.hovered())
            || self.leave_at.is_some()
            || self.toast.is_some()
            || self.level.is_some()
            || (self.dragging && cfg.shelf);

        self.bars_only = !moving && !waiting && live;
        if self.bars_only {
            // Solo se mueven las barras: se redibuja si cambian al menos medio píxel.
            let t = self.started.elapsed().as_secs_f32();
            let level = cfg.music_bars.then_some(self.bar_level);
            let key = bar_heights(true, t, level).map(|h| (h * self.scale * 2.0).round() as i16);
            if key != self.last_bars {
                self.last_bars = key;
                self.dirty = true;
            }
        }
        if moving {
            Some(16)
        } else if waiting {
            Some(33)
        } else if lyric_live {
            Some(150)
        } else if open_ticking {
            Some(500)
        } else if live {
            // Las barras no necesitan más de 20 fotogramas por segundo.
            Some(50)
        } else if corner {
            // Vigila la esquina sin gastar: diez veces por segundo.
            Some(100)
        } else {
            None
        }
    }

    /// Isla oculta en la barra con el botón en su sitio: se abre desde la esquina.
    fn corner_mode(&self, cfg: &IslandConfig) -> bool {
        self.corner.is_some() && cfg.enabled && cfg.hide_when_idle && cfg.reveal_on_hover && !self.paused && !self.hidden
    }

    fn cursor_in_corner(&self) -> bool {
        let Some((left, top, right, bottom)) = self.corner else { return false };
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        pt.x >= left && pt.x < right && pt.y >= top && pt.y < bottom
    }

    fn pill(&self) -> (Rect, f32) {
        let w = self.width.value.max(12.0);
        let h = self.height.value.max(8.0);
        let (left, top) = match self.anchor {
            Anchor::TopLeft => (SIDE, TOP),
            Anchor::TopCenter => ((WIN_W - w) / 2.0, TOP),
            Anchor::TopRight => (self.surface.width as f32 / self.scale - SIDE - w, TOP),
            Anchor::BottomCenter => ((WIN_W - w) / 2.0, self.surface.height as f32 / self.scale - TOP - h),
            Anchor::Bar { left, far, row_center, grow_up } => {
                // Oculta con el botón detrás: el botón pasa al principio y la
                // zona que la abre queda a continuación, sin hueco.
                let left = if self.launcher_after && self.lurking() { left + crate::launcher::SLOT } else { left };
                let left = if far { self.surface.width as f32 / self.scale - left - w } else { left };
                let top = if h <= BAR_ROW {
                    row_center - h / 2.0
                } else if grow_up {
                    row_center + BAR_ROW / 2.0 - h
                } else {
                    row_center - BAR_ROW / 2.0
                };
                (left, top)
            }
        };
        (rect(left, top, left + w, top + h), corner_radius(h, self.roundness))
    }

    /// Mientras se arrastra el slider de Ajustes: cambia al momento, sin
    /// guardar ni recolocar nada.
    pub fn set_roundness(&mut self, pct: u32) {
        if self.roundness != pct.min(100) {
            self.roundness = pct.min(100);
            self.dirty = true;
        }
    }

    /// Dibuja si hace falta (animando, recién quieta o marcada como sucia).
    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>, cfg: &IslandConfig) {
        let animating = interval.is_some() && !self.bars_only;
        if animating || self.was_animating || self.dirty {
            self.render(gfx, cfg);
        }
        self.was_animating = animating;
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx, cfg: &IslandConfig) {
        if self.alpha <= 0.002 && self.target_alpha == 0.0 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            return;
        }
        let (pill, radius) = self.pill();
        gfx.set_art(self.visible_media(cfg).and_then(|m| m.art.as_deref()));
        let scene = Scene {
            pill,
            radius,
            mode: self.mode,
            content: self.content,
            time: if theme::reduced_motion() { 0.0 } else { self.started.elapsed().as_secs_f32() },
            media: self.visible_media(cfg).cloned(),
            toast: self.toast.as_ref().map(|t| (t.icon, t.app.clone(), t.text.clone())),
            clock: self.clock.clone(),
            event: self.event.clone(),
            level: self.level.as_ref().map(|l| (l.kind, l.level, l.shown)),
            toast_detail: self.toast.as_ref().and_then(|t| t.detail.clone()),
            sensors: self.sensors(cfg),
            pieces: if self.mode == Mode::Idle { self.idle_pieces(cfg) } else { Vec::new() },
            open: (self.mode == Mode::Open).then(|| self.open_view_cached()),
            bars: cfg.music_bars.then_some(self.bar_level),
            shelf: self.shelf.iter().map(|p| shelf_item(p)).collect(),
            drop_hover: self.drop_hover,
            lyric: self.lyric_line.clone(),
        };
        // La píldora es una parte pequeña de la ventana: se dibuja y se entrega
        // solo lo que ocupa y lo que ocupaba (con música, 20 veces por segundo).
        let area = pixels(pill, self.scale, self.surface.width, self.surface.height);
        let shown = match self.painted.take() {
            Some((before, alpha)) if alpha == self.alpha && self.window_visible => {
                let dirty = union(before, area);
                gfx.frame_region(&self.surface, dirty, |p| draw(p, &scene))
                    .and_then(|()| self.surface.present_dirty(self.hwnd, self.pos, self.alpha, dirty))
            }
            _ => gfx.frame(&self.surface, |p| draw(p, &scene)).and_then(|()| self.surface.present(self.hwnd, self.pos, self.alpha)),
        };
        if let Err(err) = shown {
            tracing::warn!("no pude dibujar la isla: {err:#}");
            return;
        }
        self.painted = Some((area, self.alpha));
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.window_visible = true;
        }
    }

    /// La cuenta atrás de "mantener despierto" está a la vista.
    pub fn counting_down(&self) -> bool {
        (self.awake_until.is_some() || self.timer.is_some()) && self.mode == Mode::Idle
    }

    pub fn is_visible(&self) -> bool {
        self.window_visible
    }

    /// Actualiza el reloj; devuelve `true` si hay que redibujar.
    pub fn update_clock(&mut self) -> bool {
        let clock = local_clock();
        if clock == self.clock {
            return false;
        }
        self.clock = clock;
        self.mode == Mode::Clock || (self.mode == Mode::Idle && (self.rest.clock || self.rest.date))
    }

    pub fn on_media(&mut self) {
        let fresh = self.shared_media.lock().unwrap().clone();
        match &fresh {
            Some(m) if m.playing => self.paused_since = None,
            Some(_) => {
                if self.paused_since.is_none() {
                    self.paused_since = Some(Instant::now());
                }
            }
            None => self.paused_since = None,
        }
        self.media = fresh;
        self.lyrics.track(self.media.as_ref(), self.lyrics_on, self.lyrics_online);
        self.dirty = true;
    }

    /// La línea de la letra que suena ahora (si hay letra para esta pista).
    fn current_lyric(&self) -> Option<String> {
        if !self.lyrics_on {
            return None;
        }
        let lyrics = self.lyrics.ready()?;
        let ms = media::TIMELINE.lock().unwrap().as_ref()?.now_ms();
        // Un poco antes: la línea aparece cuando empieza a cantarse, no después.
        Some(lyrics.line_at(ms + 250).unwrap_or("").to_string())
    }

    fn track_leave(&self) {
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

    pub fn on_mouse_move(&mut self) {
        if self.hover_since.is_none() {
            self.hover_since = Some(Instant::now());
            self.track_leave();
        } else if self.leave_at.take().is_some() {
            self.track_leave();
        }
    }

    /// ¿Sigue el ratón donde pulsó la última vez? Vale un rato, no para siempre.
    fn resting_on_click(&self) -> bool {
        let Some((at, when)) = self.clicked else { return false };
        let mut pt = POINT::default();
        let near = |a: i32, b: i32| (a - b).abs() as f32 <= 4.0 * self.scale;
        when.elapsed() < CLICK_HOLD && unsafe { GetCursorPos(&mut pt) }.is_ok() && near(pt.x, at.x) && near(pt.y, at.y)
    }

    pub fn on_mouse_leave(&mut self) {
        if self.hover_since.is_some() {
            self.leave_at = Some(Instant::now());
        }
    }

    pub(crate) fn on_click(&mut self, px: f32, py: f32) -> Option<IslandAction> {
        let press = self.press.take();
        if let Some((_, _, PressTarget::Clear)) = press {
            self.shelf.clear();
            self.dirty = true;
            return None;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let (pill, _) = self.pill();
        if self.mode == Mode::Open {
            if self.content < 0.5 {
                return None;
            }
            let view = self.open_view_cached();
            return self.on_open_hit(crate::island_open::hit(&pill, &view, x, y)?, &view);
        }
        if self.mode == Mode::Expanded && self.content >= 0.5 {
            for (cx, cy, r, cmd) in media_buttons(&pill) {
                if (x - cx).powi(2) + (y - cy).powi(2) <= (r + 4.0).powi(2) {
                    self.send_media(cmd);
                    return None;
                }
            }
        }
        if self.mode == Mode::Toast && self.toast.as_ref().is_some_and(|t| t.reminder) {
            let text = self.toast.take()?.text;
            self.next_reminder();
            self.dirty = true;
            return (x >= pill.right - SNOOZE_W).then_some(IslandAction::Snooze(text));
        }
        if self.mode == Mode::Toast {
            let code = self.toast.as_mut().and_then(|t| t.code.take())?;
            self.toast = None;
            self.dirty = true;
            return Some(IslandAction::CopyCode(code));
        }
        // Un clic en cualquier otro sitio la abre entera.
        if self.pages.is_empty() || matches!(self.mode, Mode::Hidden | Mode::Toast | Mode::Level | Mode::Drop) {
            return None;
        }
        self.page = if matches!(self.mode, Mode::Shelf | Mode::ShelfOpen) && self.pages.contains(&kyse_core::IslandPage::Files) {
            kyse_core::IslandPage::Files
        } else {
            self.default_page()
        };
        self.open = true;
        self.dirty = true;
        None
    }

    /// La vista de la isla abierta con la configuración de la última vez.
    fn open_view_cached(&self) -> crate::island_open::OpenView {
        self.open_view(&IslandConfig { show_media: self.show_media, ..Default::default() })
    }

    fn send_media(&mut self, cmd: MediaCmd) {
        let _ = self.media_tx.send(cmd);
        if let (MediaCmd::PlayPause, Some(m)) = (cmd, self.media.as_mut()) {
            m.playing = !m.playing; // respuesta inmediata; el hilo confirmará
        }
        self.dirty = true;
    }

    fn on_open_hit(&mut self, hit: crate::island_open::Hit, view: &crate::island_open::OpenView) -> Option<IslandAction> {
        use crate::island_open::Hit;
        self.dirty = true;
        let mut at = POINT::default();
        self.clicked = unsafe { GetCursorPos(&mut at) }.is_ok().then(|| (at, Instant::now()));
        match hit {
            Hit::Tab(page) => self.page = page,
            Hit::Media(cmd) => self.send_media(cmd),
            Hit::Seek(frac) => {
                let duration = view.music.as_ref().map_or(0, |m| m.duration);
                let ms = (duration as f32 * frac) as u64;
                let _ = self.media_tx.send(MediaCmd::Seek(ms));
                // Que la barra salte ya; el hilo multimedia lo confirmará.
                if let Some(t) = media::TIMELINE.lock().unwrap().as_mut() {
                    t.position_ms = ms;
                    t.at = Instant::now();
                }
            }
            Hit::Volume(v) => {
                if let Some(audio) = &self.audio {
                    audio.set(v);
                }
                if let Some((l, _)) = audio::CURRENT.lock().unwrap().as_mut() {
                    l.volume = v;
                }
            }
            Hit::Mute => {
                if let Some(audio) = &self.audio {
                    audio.toggle_mute();
                }
            }
            Hit::Output => return Some(IslandAction::Output),
            Hit::StartTimer(m) => return Some(IslandAction::StartTimer(m)),
            Hit::StopTimer => return Some(IslandAction::StopTimer),
            Hit::ShelfRow(_) => {}
            Hit::ClearShelf => self.shelf.clear(),
            Hit::ShareShelf => return Some(IslandAction::ShareShelf(self.shelf.clone())),
            Hit::Clip(id) => return Some(IslandAction::Clip(id)),
            Hit::WatchPick => {
                self.open = false;
                return Some(IslandAction::WatchPick);
            }
            Hit::WatchStop => return Some(IslandAction::WatchStop),
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Dibujo

struct Scene {
    pill: Rect,
    radius: f32,
    mode: Mode,
    content: f32,
    time: f32,
    media: Option<MediaInfo>,
    toast: Option<(char, AppIcon, String)>,
    clock: (String, String),
    event: Option<String>,
    level: Option<(LevelKind, Level, f32)>,
    toast_detail: Option<(char, String)>,
    /// (micrófono, cámara) en uso.
    sensors: (bool, bool),
    /// Lo que se ve en reposo.
    pieces: Vec<Piece>,
    open: Option<crate::island_open::OpenView>,
    /// Nivel del sonido para las barritas, si siguen la música.
    bars: Option<f32>,
    /// (es carpeta, nombre) de cada archivo del estante.
    shelf: Vec<(bool, String)>,
    drop_hover: bool,
    /// Línea de la letra que suena (isla abierta).
    lyric: Option<String>,
}

/// El volumen o el brillo: icono y márgenes, la barra y su número al lado.
const LEVEL_SIDES: f32 = 76.0;
const LEVEL_TRACK: f32 = 136.0;

fn level_value_width(muted: bool, measure: impl Fn(Font, &str) -> f32) -> f32 {
    measure(Font::Body, if muted { t!("Silencio") } else { "100" })
}

/// Un dato de la píldora en reposo: icono o etiqueta, y su valor.
#[derive(Debug, Clone, PartialEq, Default)]
struct Piece {
    icon: Option<(char, crate::gfx::Color)>,
    label: &'static str,
    text: String,
    dim: bool,
    /// Sitio que guarda aunque el texto sea más corto, para que lo demás no
    /// se mueva con cada medida.
    room: &'static str,
}

impl Piece {
    fn text(text: String) -> Self {
        Self { text, ..Default::default() }
    }

    fn icon(icon: char, tint: crate::gfx::Color, text: String) -> Self {
        Self { icon: Some((icon, tint)), text, ..Default::default() }
    }

    fn width(&self, measure: &impl Fn(Font, &str) -> f32) -> f32 {
        let one = |text: &str| if text.is_empty() { 0.0 } else { measure(Font::Caption, text) };
        let text = one(&self.text).max(one(self.room));
        let label = if self.label.is_empty() { 0.0 } else { measure(Font::Caption, self.label) + 4.0 };
        let icon = match (&self.icon, self.text.is_empty()) {
            (None, _) => 0.0,
            (Some(_), true) => 16.0,
            (Some(_), false) => 21.0,
        };
        icon + label + text
    }
}

/// Cuántos datos caben enteros (los últimos se quedan fuera) y lo que ocupan.
fn fitting(pieces: &[Piece], measure: impl Fn(Font, &str) -> f32) -> (usize, f32) {
    let mut total = 0.0;
    for (i, piece) in pieces.iter().enumerate() {
        let next = total + piece.width(&measure) + if i > 0 { PIECE_GAP } else { 0.0 };
        if i > 0 && next > MAX_W - IDLE_PAD * 2.0 {
            return (i, total);
        }
        total = next;
    }
    (pieces.len(), total)
}

/// "3 archivos" o el nombre del único archivo.
fn shelf_label(paths: &[PathBuf]) -> String {
    match paths {
        [one] => shelf_item(one).1,
        many => tf!("{} archivos", many.len()),
    }
}

/// La pantalla donde está el ratón (HMONITOR y su rectángulo).
fn pointer_monitor() -> Option<(isize, windows::Win32::Foundation::RECT)> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO};
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let handle = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(handle, &mut info).ok().ok()?;
        Some((handle.0 as isize, info.rcMonitor))
    }
}

fn shelf_item(path: &Path) -> (bool, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    (path.is_dir(), name)
}

/// Botón "vaciar" del estante: centro y radio.
fn clear_button(pill: &Rect, mode: Mode) -> (f32, f32, f32) {
    if mode == Mode::ShelfOpen {
        (pill.right - 24.0, pill.top + SHELF_HEADER / 2.0, 12.0)
    } else {
        (pill.right - 18.0, (pill.top + pill.bottom) / 2.0, 10.0)
    }
}

/// Centros y radios de los botones anterior / reproducir / siguiente.
fn media_buttons(pill: &Rect) -> [(f32, f32, f32, MediaCmd); 3] {
    // En la franja de arriba: debajo puede ir la letra.
    let cy = pill.top + EXPANDED.1 / 2.0;
    let next = pill.right - 38.0;
    let play = next - 46.0;
    let prev = play - 46.0;
    [(prev, cy, 16.0, MediaCmd::Previous), (play, cy, 20.0, MediaCmd::PlayPause), (next, cy, 16.0, MediaCmd::Next)]
}

/// Fondo de píldora compartido con el botón de ajustes.
/// Radio de las esquinas para una isla de alto `h` con este redondeo (%).
/// Al 100 % es una píldora (hasta 26 DIPs en las vistas altas).
pub fn corner_radius(h: f32, pct: u32) -> f32 {
    let full = (h / 2.0).min(26.0);
    (full * pct.min(100) as f32 / 100.0).max(3.0)
}

/// Los píxeles de la ventana que toca `r`, con un margen para el suavizado.
fn pixels(r: Rect, scale: f32, width: i32, height: i32) -> RECT {
    RECT {
        left: ((r.left * scale).floor() as i32 - 2).clamp(0, width),
        top: ((r.top * scale).floor() as i32 - 2).clamp(0, height),
        right: ((r.right * scale).ceil() as i32 + 2).clamp(0, width),
        bottom: ((r.bottom * scale).ceil() as i32 + 2).clamp(0, height),
    }
}

fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

pub fn pill_background(p: &Painter, r: Rect, radius: f32, fill: Color, border: Color) {
    p.fill_round_rect(r, radius, fill, 1.0);
    let inner = rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5);
    p.stroke_round_rect(inner, (radius - 0.5).max(0.0), border, 1.0, 1.0);
}

fn draw(p: &Painter, s: &Scene) {
    let r = s.pill;
    pill_background(p, r, s.radius, FILL, BORDER);
    if s.content <= 0.01 {
        return;
    }
    let o = 1.0 - (1.0 - s.content).powi(3);
    let cy = (r.top + r.bottom) / 2.0;
    p.push_clip(r);
    match s.mode {
        Mode::Open => {
            if let Some(v) = &s.open {
                crate::island_open::draw(p, &r, v, o);
            }
        }
        Mode::Compact => {
            if let Some(m) = &s.media {
                let art = rect(r.left + 7.0, cy - 11.0, r.left + 29.0, cy + 11.0);
                if p.art(art, 6.0, o) {
                    p.text(&m.title, Font::Body, rect(r.left + 38.0, r.top, r.right - 34.0, r.bottom), Align::Left, TEXT, o);
                    eq_bars(p, r.right - 28.0, cy, m.playing, s.time, o, s.bars);
                } else {
                    eq_bars(p, r.left + 16.0, cy, m.playing, s.time, o, s.bars);
                    p.text(&m.title, Font::Body, rect(r.left + 38.0, r.top, r.right - 16.0, r.bottom), Align::Left, TEXT, o);
                }
            }
        }
        Mode::Expanded => {
            let cy = r.top + EXPANDED.1 / 2.0;
            if let (Some(line), true) = (&s.lyric, r.bottom - r.top > EXPANDED.1 + 8.0) {
                let band = rect(r.left + 22.0, r.top + EXPANDED.1 - 6.0, r.right - 22.0, r.bottom - 10.0);
                let (text, color) = if line.trim().is_empty() { ("\u{266A}", TEXT_SECONDARY) } else { (line.as_str(), TEXT) };
                p.text(text, Font::Body, band, Align::Center, color, o);
            }
            if let Some(m) = &s.media {
                let buttons = media_buttons(&r);
                let text_right = buttons[0].0 - buttons[0].2 - 14.0;
                let art = rect(r.left + 16.0, cy - 30.0, r.left + 76.0, cy + 30.0);
                let left = if p.art(art, 12.0, o) { r.left + 90.0 } else { r.left + 22.0 };
                eq_bars(p, left, r.top + 22.0, m.playing, s.time, o, s.bars);
                p.text(&m.app, Font::Tiny, rect(left + 20.0, r.top + 14.0, text_right, r.top + 30.0), Align::Left, TEXT_SECONDARY, o);
                p.text(&m.title, Font::Title, rect(left, r.top + 32.0, text_right, r.top + 55.0), Align::Left, TEXT, o);
                let sub = m.artist.as_str();
                p.text(sub, Font::Caption, rect(left, r.top + 55.0, text_right, r.top + 75.0), Align::Left, TEXT_SECONDARY, o);
                for (cx, by, radius, cmd) in buttons {
                    let icon = match cmd {
                        MediaCmd::Previous => glyph::PREVIOUS,
                        MediaCmd::Next => glyph::NEXT,
                        _ if m.playing => glyph::PAUSE,
                        _ => glyph::PLAY,
                    };
                    let area = rect(cx - radius, by - radius, cx + radius, by + radius);
                    if matches!(cmd, MediaCmd::PlayPause) {
                        p.fill_circle(cx, by, radius, TEXT, o);
                        p.text(&icon.to_string(), Font::Icon, area, Align::Center, ON_LIGHT, o);
                    } else {
                        p.fill_circle(cx, by, radius, CONTROL, o);
                        p.text(&icon.to_string(), Font::Icon, area, Align::Center, TEXT, o);
                    }
                }
            }
        }
        Mode::Clock => {
            let (time, date) = &s.clock;
            let top = if s.event.is_some() { rect(r.left, r.top, r.right, r.top + 52.0) } else { r };
            p.text(time, Font::Clock, rect(top.left + 24.0, top.top, top.right - 24.0, top.bottom), Align::Left, TEXT, o);
            p.text(date, Font::Caption, rect(top.left + 24.0, top.top, top.right - 24.0, top.bottom), Align::Right, TEXT_SECONDARY, o);
            if let Some(event) = &s.event {
                let row = rect(r.left + 24.0, r.top + 46.0, r.right - 24.0, r.bottom - 10.0);
                p.text(&glyph::CALENDAR.to_string(), Font::IconSmall, rect(row.left, row.top, row.left + 18.0, row.bottom), Align::Center, TEXT_SECONDARY, o);
                p.text(event, Font::Caption, rect(row.left + 26.0, row.top, row.right, row.bottom), Align::Left, TEXT, o);
            }
        }
        Mode::Toast => {
            if let Some((icon, app, text)) = &s.toast {
                let cx = r.left + 21.0;
                let place = rect(cx - 12.0, cy - 12.0, cx + 12.0, cy + 12.0);
                if !app_icons::draw(p, app, place, o) {
                    p.fill_circle(cx, cy, 12.0, theme::island::toast_tint(*icon), o);
                    p.text(&icon.to_string(), Font::IconSmall, place, Align::Center, ON_LIGHT, o);
                }
                let mut right = r.right - 16.0;
                if let Some((icon, detail)) = &s.toast_detail {
                    let w = p.measure(Font::Body, detail);
                    p.text(detail, Font::Body, rect(right - w, r.top, right, r.bottom), Align::Right, TEXT_SECONDARY, o);
                    let gx = right - w - 26.0;
                    p.text(&icon.to_string(), Font::IconSmall, rect(gx, r.top, gx + 20.0, r.bottom), Align::Center, TEXT_SECONDARY, o);
                    right = gx - 8.0;
                }
                p.text(text, Font::Body, rect(r.left + 42.0, r.top, right, r.bottom), Align::Left, TEXT, o);
            }
        }
        Mode::Drop => {
            let cx = r.left + 30.0;
            let ring = if s.drop_hover { TEXT } else { CONTROL };
            p.fill_circle(cx, cy, 16.0, ring, o);
            let fg = if s.drop_hover { ON_LIGHT } else { TEXT };
            p.text(&glyph::FOLDER.to_string(), Font::Icon, rect(cx - 16.0, cy - 16.0, cx + 16.0, cy + 16.0), Align::Center, fg, o);
            let title = if s.drop_hover { t!("Suéltalo") } else { t!("Suelta aquí para guardarlo") };
            let sub = t!("Lo sacas luego arrastrándolo");
            p.text(title, Font::Body, rect(r.left + 56.0, r.top + 9.0, r.right - 16.0, cy + 2.0), Align::Left, TEXT, o);
            p.text(sub, Font::Caption, rect(r.left + 56.0, cy + 1.0, r.right - 16.0, r.bottom - 8.0), Align::Left, TEXT_SECONDARY, o);
            if s.drop_hover {
                p.stroke_round_rect(inflate(r, -1.5), s.radius - 1.5, TEXT, o, 2.0);
            }
        }
        Mode::Shelf => {
            let cx = r.left + 18.0;
            p.fill_circle(cx, cy, 11.0, CONTROL, o);
            p.text(&glyph::FOLDER.to_string(), Font::IconSmall, rect(cx - 11.0, cy - 11.0, cx + 11.0, cy + 11.0), Align::Center, TEXT, o);
            let label = match s.shelf.as_slice() {
                [(_, one)] => one.clone(),
                many => tf!("{} archivos", many.len()),
            };
            p.text(&label, Font::Body, rect(r.left + 36.0, r.top, r.right - 34.0, r.bottom), Align::Left, TEXT, o);
            close_button(p, clear_button(&r, Mode::Shelf), o);
        }
        Mode::ShelfOpen => {
            let header_cy = r.top + SHELF_HEADER / 2.0;
            let cx = r.left + 24.0;
            p.fill_circle(cx, header_cy, 12.0, CONTROL, o);
            p.text(&glyph::FOLDER.to_string(), Font::IconSmall, rect(cx - 12.0, header_cy - 12.0, cx + 12.0, header_cy + 12.0), Align::Center, TEXT, o);
            let title = if s.shelf.len() == 1 { t!("1 archivo").to_string() } else { tf!("{} archivos", s.shelf.len()) };
            p.text(&title, Font::Body, rect(r.left + 44.0, r.top, r.right - 48.0, r.top + SHELF_HEADER), Align::Left, TEXT, o);
            p.text(t!("Arrastra para sacarlos"), Font::Caption, rect(r.left + 44.0, r.top, r.right - 48.0, r.top + SHELF_HEADER), Align::Right, TEXT_SECONDARY, o);
            close_button(p, clear_button(&r, Mode::ShelfOpen), o);
            for (i, (dir, name)) in s.shelf.iter().take(SHELF_ROWS).enumerate() {
                let top = r.top + SHELF_HEADER + i as f32 * SHELF_ROW;
                let row = rect(r.left + 12.0, top, r.right - 12.0, top + SHELF_ROW - 2.0);
                p.fill_round_rect(row, 8.0, CONTROL, o * 0.6);
                let icon = if *dir { glyph::FOLDER } else { glyph::DOCUMENT };
                p.text(&icon.to_string(), Font::IconSmall, rect(row.left + 6.0, row.top, row.left + 30.0, row.bottom), Align::Center, TEXT_SECONDARY, o);
                p.text(name, Font::Caption, rect(row.left + 36.0, row.top, row.right - 10.0, row.bottom), Align::Left, TEXT, o);
            }
            if s.shelf.len() > SHELF_ROWS {
                let top = r.top + SHELF_HEADER + SHELF_ROWS as f32 * SHELF_ROW;
                let more = tf!("y {} más", s.shelf.len() - SHELF_ROWS);
                p.text(&more, Font::Caption, rect(r.left + 48.0, top, r.right - 12.0, top + 20.0), Align::Left, TEXT_SECONDARY, o);
            }
        }
        Mode::Idle => {
            let measure = |font, text: &str| p.measure(font, text);
            let (count, width) = fitting(&s.pieces, measure);
            // Centrado: mientras la píldora cambia de ancho, no baila.
            let mut x = (r.left + r.right - width) / 2.0;
            for piece in &s.pieces[..count] {
                let end = x + piece.width(&measure);
                if let Some((icon, tint)) = piece.icon {
                    p.text(&icon.to_string(), Font::IconSmall, rect(x, r.top, x + 16.0, r.bottom), Align::Center, tint, o);
                    x += 21.0;
                }
                if !piece.label.is_empty() {
                    p.text(piece.label, Font::Caption, rect(x, r.top, x + 60.0, r.bottom), Align::Left, TEXT_SECONDARY, o);
                    x += p.measure(Font::Caption, piece.label) + 4.0;
                }
                let color = if piece.dim { TEXT_SECONDARY } else { TEXT };
                p.text(&piece.text, Font::Caption, rect(x, r.top, end + 2.0, r.bottom), Align::Left, color, o);
                x = end + PIECE_GAP;
            }
        }
        Mode::Level => {
            if let Some((kind, level, shown)) = s.level {
                let icon = rect(r.left + 12.0, cy - 12.0, r.left + 40.0, cy + 12.0);
                let glyph = match kind {
                    LevelKind::Volume => audio::glyph(level),
                    LevelKind::Brightness => crate::glyph::BRIGHTNESS,
                };
                p.text(&glyph.to_string(), Font::Icon, icon, Align::Center, TEXT, o);
                let value_w = level_value_width(level.muted, |font, text| p.measure(font, text));
                let track = rect(r.left + 48.0, cy - 2.0, r.right - 28.0 - value_w, cy + 2.0);
                p.fill_round_rect(track, 2.0, CONTROL, o);
                let fill_w = (track.right - track.left) * shown.clamp(0.0, 1.0);
                if fill_w > 0.5 {
                    let fill = rect(track.left, track.top, track.left + fill_w.max(4.0), track.bottom);
                    p.fill_round_rect(fill, 2.0, if level.muted { TEXT_SECONDARY } else { TEXT }, o);
                }
                let value = if level.muted { t!("Silencio").to_string() } else { format!("{}", (level.volume * 100.0).round() as u32) };
                p.text(&value, Font::Body, rect(r.right - 18.0 - value_w, r.top, r.right - 16.0, r.bottom), Align::Right, TEXT_SECONDARY, o);
            }
        }
        Mode::Hidden => {}
    }
    // Punto de privacidad en las demás formas: naranja micrófono, verde cámara.
    let (mic, cam) = s.sensors;
    if (mic || cam) && !matches!(s.mode, Mode::Idle | Mode::Hidden) {
        let tint = if cam { CAMERA } else { MICROPHONE };
        p.fill_circle(r.right - 9.0, r.top + 9.0, 3.5, tint, o);
    }
    p.pop_clip();
}

fn close_button(p: &Painter, (cx, cy, radius): (f32, f32, f32), o: f32) {
    p.fill_circle(cx, cy, radius, CONTROL, o);
    p.text(&glyph::CLOSE.to_string(), Font::IconSmall, rect(cx - radius, cy - radius, cx + radius, cy + radius), Align::Center, TEXT_SECONDARY, o);
}

/// Tres barritas tipo ecualizador; se mueven mientras suena algo.
/// Con `level`, siguen el sonido real; si no, una animación fija.
/// Alto de las tres barras del ecualizador, en DIPs.
fn bar_heights(playing: bool, t: f32, level: Option<f32>) -> [f32; 3] {
    const WEIGHT: [f32; 3] = [0.8, 1.0, 0.7];
    std::array::from_fn(|i| {
        let fi = i as f32;
        let wobble = 0.5 + 0.5 * (t * (6.0 + fi * 1.4) + fi * 1.9).sin();
        let amp = match (playing, level) {
            (false, _) => 0.25,
            (true, Some(level)) => 0.18 + 0.82 * (level * WEIGHT[i] * (0.7 + 0.3 * wobble)).min(1.0),
            (true, None) => 0.3 + 0.7 * wobble,
        };
        14.0 * amp
    })
}

fn eq_bars(p: &Painter, x: f32, cy: f32, playing: bool, t: f32, opacity: f32, level: Option<f32>) {
    for (i, h) in bar_heights(playing, t, level).into_iter().enumerate() {
        let bx = x + i as f32 * 5.0;
        p.fill_round_rect(rect(bx, cy - h / 2.0, bx + 3.0, cy + h / 2.0), 1.5, PLAYING, opacity);
    }
}

/// Hora y fecha con el formato regional del usuario.
fn local_clock() -> (String, String) {
    unsafe {
        let mut time = [0u16; 64];
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, w!("HH:mm"), Some(&mut time));
        let mut date = [0u16; 128];
        let m = GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            None,
            w!("dddd d MMM"),
            Some(&mut date),
            PCWSTR::null(),
        );
        let to_string = |buf: &[u16], len: i32| {
            let len = (len.max(1) - 1) as usize;
            String::from_utf16_lossy(&buf[..len.min(buf.len())])
        };
        (to_string(&time, n), to_string(&date, m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces() -> Vec<Piece> {
        let gauge = |label: &'static str, v: &str| Piece { label, room: "88%", ..Piece::text(v.into()) };
        vec![
            Piece::text("22:47".into()),
            Piece { dim: true, ..Piece::text("lunes 21 dic".into()) },
            gauge("CPU", "7%"),
            gauge("GPU", "31%"),
            gauge("RAM", "48%"),
            Piece { label: "↓", room: "88 KB/s", ..Piece::text("1.2 MB/s".into()) },
            Piece { label: "↑", room: "88 KB/s", ..Piece::text("0 KB/s".into()) },
            Piece::icon(glyph::HEADPHONES, TEXT_SECONDARY, "80%".into()),
            Piece::icon(glyph::EFFECTS, AWAKE, "81%".into()),
            Piece::text("2.5 M tokens".into()),
        ]
    }

    #[test]
    fn the_open_island_fits_beside_the_button() {
        for room in [0.0, 10.0, 32.0, 48.0, 90.0, 400.0] {
            let (inside, moved) = fit_open(room);
            assert_eq!(inside + moved, room);
            assert!(moved >= 0.0 && inside + crate::island_open::OPEN_W < WIN_W, "{room}: se corta");
        }
        assert_eq!(fit_open(10.0), (10.0, 0.0));
    }

    #[test]
    fn the_idle_pill_is_as_wide_as_its_text() {
        let measure = |_: Font, text: &str| text.chars().count() as f32 * 6.0;
        assert_eq!(fitting(&[], measure), (0, 0.0));
        assert_eq!(fitting(&pieces()[..1], measure), (1, 30.0));
        // Guarda sitio para dos cifras: 6 px por letra, "CPU" + 4 + "88%".
        assert_eq!(fitting(&pieces()[2..3], measure), (1, 18.0 + 4.0 + 18.0));
        // Lo que no cabe entero no se enseña cortado.
        let (count, width) = fitting(&pieces(), measure);
        assert!(count < pieces().len() && width <= MAX_W - IDLE_PAD * 2.0, "{count} {width}");
        // Uno solo se enseña siempre.
        assert_eq!(fitting(&[Piece::text("x".repeat(200))], measure).0, 1);
    }

    /// Dibujar solo la zona de la píldora deja lo mismo que dibujarlo todo,
    /// también al encoger, y en pantallas al 100, 125, 150, 175 y 200 %.
    #[test]
    fn drawing_only_the_pill_leaves_the_same_picture() {
        for dpi in [96.0, 120.0, 144.0, 168.0, 192.0] {
            let k = dpi / 96.0;
            let mut gfx = Gfx::new(dpi).unwrap();
            let (w, h) = ((WIN_W * k) as i32, (120.0 * k) as i32);
            let (whole, parts) = (Surface::new(w, h).unwrap(), Surface::new(w, h).unwrap());
            let pill = |w: f32, h: f32| rect((WIN_W - w) / 2.0, TOP, (WIN_W + w) / 2.0, TOP + h);
            let small = scene(pill(151.3, 28.4), Mode::Idle, pieces()[..2].to_vec());
            gfx.frame(&parts, |p| draw(p, &scene(pill(333.7, 61.2), Mode::Idle, pieces()))).unwrap();
            let dirty = union(pixels(pill(333.7, 61.2), k, w, h), pixels(small.pill, k, w, h));
            gfx.frame_region(&parts, dirty, |p| draw(p, &small)).unwrap();
            gfx.frame(&whole, |p| draw(p, &small)).unwrap();
            let (whole, parts) = (whole.pixels(), parts.pixels());
            let worst = whole.iter().zip(&parts).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 2, "{dpi} ppp: {worst}");
        }
    }

    /// Fotos de la isla en reposo en target/fotos.
    #[test]
    #[ignore]
    fn photos_of_the_idle_pill() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gfx = Gfx::new(144.0).unwrap();
        let all = pieces();
        let pick = |ix: &[usize]| ix.iter().map(|&i| all[i].clone()).collect::<Vec<_>>();
        let rows = [pick(&[0]), pick(&[0, 1]), pick(&[2, 3, 4]), pick(&[5, 6]), pick(&[0, 7]), pick(&[8, 9]), pick(&[0, 2, 3, 8]), all.clone()];
        let surface = Surface::new((WIN_W * 1.5) as i32, (rows.len() as f32 * 40.0 * 1.5) as i32).unwrap();
        let widths: Vec<f32> = rows.iter().map(|row| fitting(row, |f, t| gfx.measure(f, t)).1 + IDLE_PAD * 2.0).collect();
        gfx.frame(&surface, |p| {
            for (i, (row, w)) in rows.iter().zip(&widths).enumerate() {
                let top = 6.0 + i as f32 * 40.0;
                draw(p, &scene(rect((WIN_W - w) / 2.0, top, (WIN_W + w) / 2.0, top + 28.0), Mode::Idle, row.clone()));
            }
        })
        .unwrap();
        surface.save(&dir.join("isla-reposo.bmp"));
    }

    /// Foto de un recordatorio en target/fotos.
    #[test]
    #[ignore]
    fn photos_of_a_reminder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config::default();
        let mut gfx = Gfx::new(144.0).unwrap();
        let surface = Surface::new((WIN_W * 1.5) as i32, 180).unwrap();
        let mut island = Island::new(HWND::default(), &Geometry::current(), &cfg, 0, 0, 0).unwrap();
        island.remind("sacar la pizza".into());
        let short = island.target(&cfg.island, false, &gfx);
        island.toast.as_mut().unwrap().text = "un texto larguísimo que no cabe entero en la isla ni aunque se estire todo lo que puede estirarse".into();
        let long = island.target(&cfg.island, false, &gfx);
        assert!(short.mode == Mode::Toast && long.width <= MAX_W);
        gfx.frame(&surface, |p| {
            for (i, (t, text)) in [(short, "sacar la pizza"), (long, island.toast.as_ref().unwrap().text.as_str())].into_iter().enumerate() {
                let top = 6.0 + i as f32 * 56.0;
                let mut s = scene(rect((WIN_W - t.width) / 2.0, top, (WIN_W + t.width) / 2.0, top + t.height), Mode::Toast, Vec::new());
                s.toast = Some((glyph::BELL, AppIcon::default(), text.into()));
                s.toast_detail = Some((glyph::STOPWATCH, "+10 min".into()));
                draw(p, &s);
            }
        })
        .unwrap();
        surface.save(&dir.join("isla-recordatorio.bmp"));
    }

    /// Los recordatorios esperan turno y ningún otro aviso se los come.
    #[test]
    fn reminders_are_not_lost() {
        let mut island = Island::new(HWND::default(), &Geometry::current(), &Config::default(), 0, 0, 0).unwrap();
        let shown = |i: &Island| i.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        island.remind("a".into());
        island.remind("b".into());
        assert_eq!(shown(&island), "a");
        island.notify(glyph::INFO, "otro".into());
        assert_eq!(shown(&island), "otro");
        island.toast = None;
        island.next_reminder();
        assert_eq!(shown(&island), "a");
        island.toast = None;
        island.next_reminder();
        assert_eq!(shown(&island), "b");
    }

    fn scene(pill: Rect, mode: Mode, pieces: Vec<Piece>) -> Scene {
        Scene {
            pill,
            radius: 14.0,
            mode,
            content: 1.0,
            time: 0.0,
            media: None,
            toast: None,
            clock: Default::default(),
            event: None,
            level: None,
            toast_detail: None,
            sensors: (false, false),
            pieces,
            open: None,
            bars: None,
            shelf: Vec::new(),
            drop_hover: false,
            lyric: None,
        }
    }
}
