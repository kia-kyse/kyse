//! Interfaz flotante de la app: la Dynamic Island, el botón de ajustes en la
//! barra de tareas y el panel de ajustes. Las tres son ventanas por capas
//! dibujadas con Direct2D y comparten un único bucle de animación.
//!
//! Todo corre en el hilo de la UI (el del bucle de mensajes de la app),
//! salvo la lectura multimedia, que vive en su propio hilo.

#[macro_use]
extern crate kyse_core;
#[macro_use]
extern crate kyse_macros;

mod anim;
mod app_icons;
mod audio;
mod bluetooth;
mod brightness;
mod gfx;
mod island;
mod launcher;
mod media;
mod notices;
mod meter;
mod panel;
mod picker;
mod card;
mod privacy;
mod screen;
mod settings;
pub mod setup;
mod tooltip;
mod typed;
mod uia;
mod shelf;
mod island_open;
mod dock;
mod editor;
mod maint;
mod vsync;
pub mod http;
mod lyrics;
mod theme;
mod widgets;
mod window;

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::text::pretty_hotkey;
use kyse_core::Config;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, SetCursor, SetTimer, SetWindowTextW, EVENT_SYSTEM_FOREGROUND, HTCLIENT,
    IDC_HAND, MA_NOACTIVATE, WA_INACTIVE, WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_APP, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_RBUTTONUP, WM_MOUSEWHEEL, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_SETTINGCHANGE,
    WM_TIMER,
};

use gfx::Gfx;
use island::Island;
use launcher::Launcher;
use panel::{Action, Key as PanelKey, Panel};
pub use settings::fold;
pub use panel::{rate_label, QuickAction, SystemStats};
use settings::{Key as SettingsKey, Settings};
use theme::Palette;
use screen::Geometry;
pub use screen::fullscreen_active;

/// Cómo va lo de tener la última versión de Kyse.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    /// No se ha preguntado, o no hizo falta decir nada.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Hay una nueva, con este número.
    Available(String),
    Installing(String),
    /// Instalada: falta volver a abrir Kyse.
    Ready(String),
    /// No se pudo preguntar.
    Offline,
    /// No se pudo instalar.
    Failed(String),
}

/// Una función propia, tal como se enseña.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionRow {
    pub icon: char,
    pub name: String,
    /// Descripción y atajo o, si el archivo está mal, qué le pasa.
    pub sub: String,
    pub on: bool,
    pub ok: bool,
}

/// Lo que se puede hacer con ellas; el número es su puesto en la lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionAction {
    Create,
    Import,
    Examples,
    OpenFolder,
    Run(usize),
    /// Ejecutarla sin tocar otras ventanas: pregunta el texto y enseña el resultado.
    Try(usize),
    Toggle(usize),
    Edit(usize),
    Export(usize),
    Delete(usize),
}

pub use app_icons::{start_apps, AppIcon, IconSource, StartApp};
pub use maint::{fmt_bytes, AppRow, DupFile, DupGroup, HealthRow, Leftovers, CleanRow, DiskEntry, DiskView, DriveRow, MaintAction, MaintPage, MaintView, StartupRow, TweakRow, UpdateRow};
pub use media::MediaInfo;
pub use brightness::{list as list_monitors, MonitorInfo, MonitorSet, Which as WhichMonitor};
pub use picker::{PickerItem, PickerKind, Secondary, Thumb};

/// Lo último copiado, en la isla abierta.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub id: u64,
    pub text: String,
    pub thumb: Option<Thumb>,
}
pub use card::{QrView, SheetGroup, SheetView};
use picker::{Pick, Picker};

/// Iconos de Segoe Fluent Icons.
pub mod glyph {
    /// Una app cualquiera, cuando no se encuentra la suya: "AppIconDefault".
    pub const APP: char = '\u{ECAA}';
    pub const USB: char = '\u{E88E}';
    pub const WIFI: char = '\u{E701}';
    pub const PROFILE: char = '\u{E748}';
    pub const WORK: char = '\u{E821}';
    pub const GAME: char = '\u{E7FC}';
    pub const STUDY: char = '\u{E7BE}';
    pub const HOME: char = '\u{E80F}';
    pub const STAR: char = '\u{E734}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const LANGUAGE: char = '\u{F2B7}';
    pub const SUN: char = '\u{E706}';
    pub const MOON: char = '\u{E708}';
    pub const MUTE: char = '\u{E74F}';
    pub const OPEN: char = '\u{E8A7}';
    pub const PASTE: char = '\u{E77F}';
    pub const CHECK: char = '\u{E73E}';
    pub const WARNING: char = '\u{E7BA}';
    pub const INFO: char = '\u{E946}';
    pub const SETTINGS: char = '\u{E713}';
    pub const DISPLAY: char = '\u{E7F4}';
    pub const POWER: char = '\u{E7E8}';
    pub const EYE: char = '\u{E890}';
    pub const MUSIC: char = '\u{EC4F}';
    pub const FULLSCREEN: char = '\u{E740}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const MICROPHONE: char = '\u{E720}';
    pub const CAMERA: char = '\u{E714}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const SAVE: char = '\u{E74E}';
    pub const REFRESH: char = '\u{E72C}';
    pub const DOCUMENT: char = '\u{E8A5}';
    pub const FONT: char = '\u{E8D2}';
    pub const TIMER: char = '\u{E916}';
    pub const THEME: char = '\u{E793}';
    pub const BROOM: char = '\u{EA99}';
    pub const EYEDROPPER: char = '\u{EF3C}';
    pub const TASK_VIEW: char = '\u{E7C4}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const CHEVRON_LEFT: char = '\u{E76B}';
    pub const EDIT: char = '\u{E70F}';
    pub const LIST: char = '\u{E8FD}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_UP: char = '\u{E70E}';
    pub const VOLUME: char = '\u{E767}';
    pub const BRIGHTNESS: char = '\u{E706}';
    pub const MOUSE: char = '\u{E962}';
    pub const BELL: char = '\u{EA8F}';
    pub const SEARCH: char = '\u{E721}';
    pub const APPS: char = '\u{E71D}';
    pub const HISTORY: char = '\u{E81C}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const UPLOAD: char = '\u{E898}';
    pub const MEMORY: char = '\u{E964}';
    pub const ADD: char = '\u{E710}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const CHROME_CLOSE: char = '\u{E8BB}';
    pub const DEVELOPER: char = '\u{EC7A}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub(crate) const PREVIOUS: char = '\u{E892}';
    pub(crate) const NEXT: char = '\u{E893}';
    pub const STOPWATCH: char = '\u{E916}';
    pub const DELETE: char = '\u{E74D}';
    pub const DESKTOP_ICONS: char = '\u{E8A9}';
    pub const COPY: char = '\u{E8C8}';
    pub const LOCK: char = '\u{E72E}';
    pub const LINK: char = '\u{E71B}';
    pub const MIC_OFF: char = '\u{F781}';
    pub const SPEAKERS: char = '\u{E7F5}';
    pub const BATTERY_LOW: char = '\u{E851}';
    pub const BATTERY_FULL: char = '\u{E83F}';
    pub const BATTERY_CHARGING: char = '\u{EBB5}';
    pub const CALENDAR: char = '\u{E787}';
    pub const QUIET: char = '\u{E708}';
    pub const CPU: char = '\u{E950}';
    pub const SPARKLE: char = '\u{E945}';
    pub const REPAIR: char = '\u{E90F}';
    /// Una píldora: no hay glifo de isla.
    pub const ISLAND: char = '\u{EC12}';
    pub const DOCK: char = '\u{E75A}';
    pub const TASKBAR: char = '\u{E90E}';
    pub const SHIELD: char = '\u{EA18}';
    pub const DRIVE: char = '\u{EDA2}';
    pub const MOVE: char = '\u{E7C2}';
    pub const SWITCH_APPS: char = '\u{E8F9}';
    pub const PHONE: char = '\u{E8EA}';
    pub const SHARE: char = '\u{E72D}';
    pub const PUZZLE: char = '\u{EA86}';
    pub const RENAME: char = '\u{E8AC}';
    pub const AUTOMATION: char = '\u{E9F5}';
    pub const HEART: char = '\u{EB51}';
    pub const COPIES: char = '\u{E8C8}';
    pub const UNINSTALL: char = '\u{E74D}';
    pub const MAIL: char = '\u{E715}';
    pub const CALCULATOR: char = '\u{E8EF}';
    pub const TRANSLATE: char = '\u{E774}';
    pub const MONITOR: char = '\u{E7F4}';
    pub const SPEED: char = '\u{EC4A}';
    pub const COLOR: char = '\u{E790}';
    pub const RULER: char = '\u{ED5E}';
    pub const CROP: char = '\u{E7A8}';
    /// "Characters": los acentos.
    pub const ACCENT: char = '\u{E8C1}';
    pub const LOCATE: char = '\u{E81D}';
    pub const HIGHLIGHT: char = '\u{E7E6}';
    /// Una ventana suelta.
    pub const WINDOW: char = '\u{E737}';
    pub const GRID: char = '\u{E80A}';
    pub const LAYOUT: char = '\u{ED35}';
    pub const BACK_IN_PLACE: char = '\u{E777}';
    pub const CORNER: char = '\u{E744}';
    pub const TOP_LEFT: char = '\u{ED70}';
    pub const TOP_RIGHT: char = '\u{ED6F}';
    pub const BOTTOM_LEFT: char = '\u{ED74}';
    pub const BOTTOM_RIGHT: char = '\u{ED73}';
    pub const TODAY: char = '\u{E8BF}';
    pub const CONTRAST: char = '\u{E7A1}';
    pub const IDEA: char = '\u{EA80}';
    /// El cursor de texto.
    pub const CARET: char = '\u{E933}';
    pub const TEXT_SIZE: char = '\u{E8E9}';
    pub const UPPERCASE: char = '\u{E8E8}';
    pub const LOWERCASE: char = '\u{E8E7}';
    pub const RETURN: char = '\u{E751}';
    pub const POINTER: char = '\u{E8B0}';
    pub const POINTERS: char = '\u{E7C9}';
    pub const TAP: char = '\u{E815}';
    pub const FILTER: char = '\u{E71C}';
    pub const UP_DOWN: char = '\u{EC8F}';
    pub const ARROW_LEFT: char = '\u{E72B}';
    pub const ARROW_RIGHT: char = '\u{E72A}';
    pub const ARROW_UP: char = '\u{E74A}';
    pub const ARROW_DOWN: char = '\u{E74B}';
    /// El estante.
    pub const BOOKSHELF: char = '\u{E8F1}';
    pub const MOVE_TO_FOLDER: char = '\u{E8DE}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const DEVICES: char = '\u{E772}';
    pub const DIAGNOSTIC: char = '\u{E9D9}';
    pub const FILE_LOCK: char = '\u{E8A6}';
    pub const EFFECTS: char = '\u{E794}';
    pub const MESSAGE: char = '\u{E8BD}';
    pub const CHART: char = '\u{E9D2}';
    pub const PUSHPIN: char = '\u{E7B7}';
    pub const PHOTO: char = '\u{E722}';
    pub const IMAGE: char = '\u{E91B}';
    pub const SYNC: char = '\u{E895}';
    pub const SCAN: char = '\u{E799}';
    pub const COFFEE: char = '\u{EC32}';
    pub const DIMMER: char = '\u{EC8A}';
    pub const PANEL_LEFT: char = '\u{E8A0}';
    pub const PANEL_RIGHT: char = '\u{E89F}';
    pub const KEY_COMBO: char = '\u{EDA7}';
    pub const CARD: char = '\u{E8C7}';
    pub const CLOCK: char = '\u{E823}';
    pub const EQUALIZER: char = '\u{E9E9}';
    pub const PLAYLIST: char = '\u{E90B}';
    pub const NOTES: char = '\u{E8D6}';
    pub const DISC: char = '\u{E958}';
    pub const VIDEO: char = '\u{E786}';
    pub const GLOBE: char = '\u{E774}';
    pub const EYE_OFF: char = '\u{ED1A}';
    pub const CAPS_LOCK: char = '\u{E752}';
    pub const ROBOT: char = '\u{E99A}';
    pub const CLOUD: char = '\u{E753}';
    pub const CONNECT: char = '\u{E703}';
    pub const EQUALS: char = '\u{E76F}';
    pub const LINE: char = '\u{E738}';
    pub const ZOOM_IN: char = '\u{E8A3}';
    pub const DOT: char = '\u{E915}';
    pub const BOUNCE: char = '\u{E8CB}';
    pub const OPEN_FILE: char = '\u{E8E5}';
}

pub fn profile_glyph(icon: kyse_core::ProfileIcon) -> char {
    use kyse_core::ProfileIcon::*;
    match icon {
        Work => glyph::WORK,
        Game => glyph::GAME,
        Study => glyph::STUDY,
        Home => glyph::HOME,
        Moon => glyph::MOON,
        Music => glyph::MUSIC,
        Star => glyph::STAR,
    }
}

/// Botones de Ajustes › Perfiles; el número es su puesto en la lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileAction {
    New,
    Edit(usize),
    Delete(usize),
    /// Volver a poner los tres de fábrica.
    Samples,
}

/// Una ventana que Kyse dejó siempre encima.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedWindow {
    /// HWND de la ventana.
    pub id: isize,
    /// Nombre de la app ("Bloc de notas").
    pub app: String,
    /// Título de la ventana.
    pub title: String,
}

/// Lo que la UI le pide a la app.
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// El usuario cambió algo en el panel; la app debe aplicarlo y guardarlo.
    ConfigChanged(Config),
    OpenConfigFile,
    OpenLogFile,
    /// Abrir una página web.
    OpenLink(&'static str),
    OpenDataFolder,
    NewRule,
    AddRuleAction(usize),
    /// Funciones propias (Ajustes o el buscador).
    Function(FunctionAction),
    /// Poner el perfil que ocupa ese puesto, o quitar el que haya.
    SetProfile(Option<usize>),
    Profile(ProfileAction),
    /// Dejar solo las funciones de una lista preparada.
    UsePreset(kyse_core::modules::Preset),
    ExportConfig,
    ImportConfig,
    ResetConfig,
    /// Soltar una ventana fijada (o todas, con `None`).
    Unpin(Option<isize>),
    /// Un botón de acción rápida (panel o Ajustes).
    Quick(QuickAction),
    /// Ajustes espera un atajo nuevo (`true`): la app debe soltar los suyos
    /// hasta que llegue `false`, para que las teclas lleguen a la ventana.
    PauseHotkeys(bool),
    /// Pausar todo Kyse o reanudarlo (sin cerrarlo).
    TogglePause,
    /// Usar como calendario el enlace del portapapeles.
    PasteCalendar,
    /// Elegir la app que abre la tecla Copilot.
    PickCopilotApp,
    /// El botón de las versiones nuevas de Kyse.
    SelfUpdate,
    /// Conectar (o soltar) los límites de Claude Code.
    ClaudeLimits,
    /// Isla abierta › Vigilar: elegir una zona de la pantalla, o dejarla.
    WatchPick,
    WatchStop,
    /// Algo de las páginas de mantenimiento de Ajustes.
    Maint(MaintAction),
    /// Devolver las ventanas a donde estaban con estas pantallas.
    RestoreWindows,
    /// Lo mismo que pulsar el atajo (desde el buscador).
    RunShortcut(kyse_core::shortcuts::Shortcut),
    /// Se eligió una fila del portapapeles o de procesos.
    Picked(PickerKind, u64),
    /// Intro con lo escrito en el buscador (crear o aplicar un patrón).
    PickerCreated(PickerKind, String),
    /// Lo escrito cambió en un buscador `live`: la app manda filas nuevas.
    PickerQuery(PickerKind, String),
    /// Se pulsó "Dejar de compartir" en la tarjeta del QR.
    StopSharing,
    /// Clic en un aviso con un código de verificación.
    CopyCode(String),
    /// Clic en el botón de un recordatorio: que vuelva en un rato.
    Snooze(String),
    /// "Al móvil" en el estante de la isla.
    ShareFiles(Vec<std::path::PathBuf>),
    /// Fijar o borrar una entrada del portapapeles.
    PickerSecondary(PickerKind, u64, Secondary),
    Quit,
}

/// Una reunión para la pestaña Calendario de la isla.
#[derive(Debug, Clone, PartialEq)]
pub struct EventView {
    pub title: String,
    /// "Hoy 9:00–9:15", "Ahora, hasta las 10:45"…
    pub when: String,
    /// Está en curso.
    pub now: bool,
}

/// Una sesión de un agente de IA (Claude Code, Codex) de hoy.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub tool: String,
    pub project: String,
    /// Escribió hace menos de dos minutos.
    pub active: bool,
    pub tokens: u64,
}

/// Un límite de uso de un agente de IA.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentLimit {
    /// "Claude Code · 5 h".
    pub label: String,
    /// Porcentaje gastado.
    pub used: f32,
    /// Cuándo se renueva (segundos UTC) y cómo se dice ("16:30").
    pub resets_at: i64,
    pub resets: String,
}

/// Uso de hoy de los agentes de IA, leído de sus registros locales.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentsView {
    /// Lo gastado de cada límite, si se sabe.
    pub limits: Vec<AgentLimit>,
    pub today_tokens: u64,
    /// Lo que costaría a precio de API (dólares), aproximado.
    pub today_cost: f64,
    pub sessions: Vec<AgentSession>,
}

/// Una zona de la pantalla vigilada.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WatchView {
    pub active: bool,
    /// Lo que pone ahora (OCR).
    pub text: String,
    /// "Cambió hace 2 min".
    pub changed: Option<String>,
}

/// Lo que muestra la isla del temporizador en marcha.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerView {
    pub ends: Instant,
    /// "Descanso", "Trabajo"… (pomodoro); `None` en una cuenta atrás normal.
    pub phase: Option<String>,
}

const TIMER_FRAME: usize = 1;
const TIMER_SLOW: usize = 2;
const WM_APP_MEDIA: u32 = WM_APP + 1;
const WM_APP_LEVEL: u32 = WM_APP + 2;
const WM_APP_NOTICE: u32 = WM_APP + 3;
const MK_LBUTTON: usize = 0x0001;
/// Vive en `Win32::UI::Controls`; lo definimos para no arrastrar esa feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const VK_ESCAPE: usize = 0x1B;
const WM_PICKER_CHAR: u32 = 0x0102; // WM_CHAR
/// Tras cerrar el panel con un clic fuera, ignorar un clic inmediato en el botón.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

// ---------------------------------------------------------------------------
// API pública

/// Manejador de la interfaz. Créalo y úsalo en el hilo del bucle de mensajes.
pub struct Ui {
    windows: [HWND; 7],
    hook: HWINEVENTHOOK,
    events: Receiver<UiEvent>,
}

impl Ui {
    pub fn new(cfg: &Config) -> Result<Self> {
        let geo = Geometry::current();
        let gfx = Gfx::new(geo.dpi)?;
        let island_hwnd = window::create_layered("Island", false, Some(wndproc))?;
        let launcher_hwnd = window::create_layered("Ajustes", false, Some(wndproc))?;
        let panel_hwnd = window::create_layered("Panel", true, Some(wndproc))?;
        let picker_hwnd = window::create_layered("Buscador", true, Some(wndproc))?;
        let dock_hwnd = window::create_layered("Dock", false, Some(wndproc))?;
        let dock_trigger_hwnd = window::create_layered("Borde del Dock", false, Some(wndproc))?;
        let card_hwnd = window::create_layered("Tarjeta", false, Some(wndproc))?;

        let island = Island::new(island_hwnd, &geo, cfg, WM_APP_MEDIA, WM_APP_LEVEL, WM_APP_NOTICE)?;
        let launcher = Launcher::new(launcher_hwnd, &geo, cfg)?;
        let panel = Panel::new(panel_hwnd)?;
        let picker = Picker::new(picker_hwnd)?;
        let card = card::Card::new(card_hwnd)?;
        let dock = dock::Dock::new(dock_hwnd, dock_trigger_hwnd)?;
        app_icons::start(island_hwnd);
        let (tx, rx) = mpsc::channel();
        theme::refresh_motion();
        theme::set_animations(cfg.appearance.animations);

        let state = State {
            cfg: cfg.clone(),
            palette: Palette::with(&cfg.appearance),
            gfx_dpi: geo.dpi,
            gfx,
            geo,
            fullscreen: screen::fullscreen_active(),
            island,
            launcher,
            panel,
            picker,
            card,
            dock_hidden: false,
            functions: Vec::new(),
            update: UpdateState::default(),
            dock,
            settings: None,
            pinned: Vec::new(),
            hotkey_conflicts: Vec::new(),
            hotkeys_paused: false,
            events: tx,
            frame_interval: None,
            last_frame: Instant::now(),
            slow_ticks: 0,
        };
        STATE.with(|cell| *cell.borrow_mut() = Some(state));
        with_state(|s| {
            s.relayout_dock();
            s.kick();
        });
        // Estante: la isla acepta archivos soltados encima.
        if let Err(err) = shelf::register(island_hwnd, |event| {
            with_state(|s| {
                s.island.on_drop(event);
                s.kick();
            });
        }) {
            tracing::warn!("sin estante de archivos: {err}");
        }
        // Dock: soltar apps las fija; soltar documentos sobre una app los abre con ella.
        if let Err(err) = shelf::register(dock_hwnd, |event| {
            with_state(|s| {
                if let Some(action) = s.dock.on_drop(event) {
                    s.on_dock_action(action);
                }
                s.kick();
            });
        }) {
            tracing::warn!("el Dock no acepta archivos soltados: {err}");
        }

        let hook = unsafe {
            SetTimer(island_hwnd, TIMER_SLOW, 500, None);
            vsync::start(island_hwnd);
            // La barra de tareas se pone encima al activarse: reaccionamos al instante.
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        with_state(|s| {
            s.name_windows();
            s.kick()
        });
        Ok(Self { windows: [island_hwnd, launcher_hwnd, panel_hwnd, picker_hwnd, dock_hwnd, dock_trigger_hwnd, card_hwnd], hook, events: rx })
    }

    /// Refleja una configuración nueva (cambiada desde la bandeja o recargada).
    pub fn set_config(&self, cfg: &Config) {
        with_state(|s| s.apply_config(cfg.clone()));
    }

    /// Muestra un aviso breve en la isla (icono de [`glyph`] + texto).
    pub fn notify(&self, icon: char, text: impl Into<String>) {
        let text = text.into();
        with_state(|s| {
            s.island.notify(icon, text);
            s.kick();
        });
    }

    /// Un aviso de una app: con su icono y, si no se encuentra, `icon`.
    pub fn notify_app(&self, app: AppIcon, icon: char, text: impl Into<String>) {
        let text = text.into();
        with_state(|s| {
            s.island.notify_app(app, icon, text);
            s.kick();
        });
    }

    /// Un aviso con un código: un clic en él lo copia.
    pub fn notify_code(&self, app: AppIcon, icon: char, text: String, code: String) {
        with_state(|s| {
            s.island.notify_code(app, icon, text, code);
            s.kick();
        });
    }

    /// Un recordatorio: se queda hasta que se cierra (o un buen rato) y
    /// ofrece posponerlo.
    pub fn remind(&self, text: String) {
        with_state(|s| {
            s.island.remind(text);
            s.kick();
        });
    }

    /// (nombre, nivel) de los accesorios con batería, para la isla abierta.
    pub fn set_accessories(&self, levels: Vec<(String, u8)>) {
        with_state(|s| {
            s.island.set_accessories(levels);
            s.kick();
        });
    }

    /// Hay (o deja de haber) un arrastre con el botón izquierdo en curso.
    pub fn set_dragging(&self, active: bool) {
        with_state(|s| {
            s.island.set_dragging(active);
            s.kick();
        });
    }

    /// Fin del "mantener despierto" con duración (para la cuenta atrás).
    pub fn set_awake_until(&self, until: Option<Instant>) {
        with_state(|s| {
            s.island.set_awake_until(until);
            s.launcher.set_awake_left(s.island.awake_text());
            s.kick();
        });
    }

    /// Próxima reunión del calendario (o `None`), para la isla.
    pub fn set_event(&self, event: Option<String>) {
        with_state(|s| {
            s.island.set_event(event);
            s.kick();
        });
    }

    /// Próximas reuniones, para la pestaña Calendario de la isla.
    pub fn set_events(&self, events: Vec<EventView>) {
        with_state(|s| {
            s.island.set_events(events);
            s.kick();
        });
    }

    /// Lo último del portapapeles, para la isla abierta.
    pub fn set_clips(&self, clips: Vec<Clip>) {
        with_state(|s| {
            s.island.set_clips(clips);
            s.kick();
        });
    }

    /// Uso de los agentes de IA, para la isla abierta.
    pub fn set_agents(&self, agents: Option<AgentsView>) {
        with_state(|s| {
            s.island.set_agents(agents);
            s.kick();
        });
    }

    /// Las funciones propias, para Ajustes y el buscador.
    pub fn set_functions(&self, rows: Vec<FunctionRow>) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_functions(rows.clone());
            }
            s.functions = rows;
            s.kick();
        });
    }

    /// Lo que dice Acerca de sobre las versiones nuevas.
    pub fn set_update(&self, state: UpdateState) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_update(state.clone());
            }
            s.update = state;
            s.kick();
        });
    }

    /// Lo que enseñan las páginas de mantenimiento de Ajustes.
    pub fn set_maint(&self, view: MaintView) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_maint(view);
            }
            s.kick();
        });
    }

    /// La zona vigilada, para la isla (abierta y cerrada).
    pub fn set_watch(&self, watch: Option<WatchView>) {
        with_state(|s| {
            s.island.set_watch(watch);
            s.kick();
        });
    }

    /// ¿La isla abierta enseña el sistema? (Entonces hay que medirlo.)
    pub fn island_wants_stats(&self) -> bool {
        with_state(|s| s.island.wants_stats()).unwrap_or(false)
    }

    /// ¿La isla abierta enseña esta pestaña? (Para leer sus datos solo entonces.)
    pub fn island_showing(&self, page: kyse_core::IslandPage) -> bool {
        with_state(|s| s.island.showing(page)).unwrap_or(false)
    }

    /// Cuenta atrás de la reunión en la isla cerrada (o `None`).
    pub fn set_event_badge(&self, badge: Option<String>) {
        with_state(|s| {
            s.island.set_badge(badge);
            s.kick();
        });
    }

    /// Deja archivos en el estante de la isla (p. ej. una captura recién hecha).
    pub fn add_to_shelf(&self, paths: Vec<std::path::PathBuf>) {
        with_state(|s| {
            s.island.on_drop(shelf::DropEvent::Drop(paths));
            s.kick();
        });
    }

    /// Temporizador en marcha (o `None` al pararlo), para la isla.
    pub fn set_timer(&self, timer: Option<TimerView>) {
        with_state(|s| {
            s.island.set_timer(timer);
            s.kick();
        });
    }

    /// Dato del monitor del sistema (cada segundo) para el panel y la isla.
    pub fn set_stats(&self, stats: SystemStats) {
        with_state(|s| {
            s.panel.set_stats(stats);
            s.island.set_system(stats);
            s.kick();
        });
    }

    /// Ventanas fijadas encima ahora mismo (para la isla y Ajustes).
    pub fn set_pinned(&self, pinned: Vec<PinnedWindow>) {
        with_state(|s| {
            s.island.set_pinned(pinned.len());
            s.panel.set_pinned(pinned.len());
            if let Some(settings) = &mut s.settings {
                settings.set_pinned(pinned.clone());
            }
            s.pinned = pinned;
            s.kick();
        });
    }

    /// Abre o cierra el panel rápido (desde la bandeja, si el botón está apagado).
    pub fn toggle_panel(&self) {
        with_state(|s| {
            s.toggle_panel();
            s.kick();
        });
    }

    /// Atajos que la app no pudo registrar porque otra app los usa.
    pub fn set_hotkey_conflicts(&self, conflicts: Vec<kyse_core::shortcuts::Shortcut>) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_conflicts(conflicts.clone());
            }
            s.hotkey_conflicts = conflicts;
            s.kick();
        });
    }

    /// Kyse en pausa: la isla se esconde y el botón lo indica.
    pub fn set_paused(&self, paused: bool) {
        panel::PAUSED.store(paused, std::sync::atomic::Ordering::Relaxed);
        with_state(|s| {
            s.island.set_paused(paused);
            s.launcher.set_paused(paused);
            s.dock.set_paused(paused);
            s.panel.mark_dirty();
            let dark = s.palette.dark;
            if let Some(settings) = &mut s.settings {
                window::set_app_icon(settings.hwnd, dark);
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Abre el buscador de comandos (o lo cierra si ya estaba abierto).
    pub fn toggle_commands(&self) {
        with_state(|s| {
            if s.picker.kind() == Some(PickerKind::Commands) {
                s.picker.close();
            } else {
                let rows = s.command_rows();
                s.show_picker(PickerKind::Commands, rows);
            }
            s.kick();
        });
    }

    /// Abre el buscador con una lista de la app (o lo cierra si ya mostraba esa).
    pub fn toggle_picker(&self, kind: PickerKind, items: Vec<PickerItem>) {
        with_state(|s| {
            if s.picker.kind() == Some(kind) {
                s.picker.close();
            } else {
                s.show_picker(kind, item_rows(items));
            }
            s.kick();
        });
    }

    /// Nueva lista para el buscador abierto (tras fijar o borrar).
    pub fn update_picker(&self, kind: PickerKind, items: Vec<PickerItem>) {
        with_state(|s| {
            if s.picker.kind() == Some(kind) {
                s.picker.replace_rows(item_rows(items));
                s.kick();
            }
        });
    }

    /// Las apps, los archivos y la cuenta que casan con lo escrito en el
    /// buscador, junto a lo de siempre. `false` si ya está cerrado.
    pub fn set_found(&self, items: Vec<PickerItem>) -> bool {
        with_state(|s| {
            let open = s.picker.kind() == Some(PickerKind::Commands);
            if open {
                let mut rows = s.command_rows();
                rows.extend(item_rows(items));
                s.picker.replace_rows(rows);
                s.kick();
            }
            open
        })
        .unwrap_or(false)
    }

    /// Sube o baja el brillo de todos los monitores externos (en puntos).
    pub fn step_brightness(&self, delta: i32) {
        with_state(|s| s.island.step_brightness(delta));
    }

    pub fn set_monitor(&self, which: WhichMonitor, set: MonitorSet) {
        with_state(|s| s.island.set_monitor(which, set));
    }

    /// Claude Code le cuenta a Kyse sus límites (o ya no).
    pub fn set_claude_limits(&self, on: bool) {
        panel::CLAUDE_LIMITS.store(on, std::sync::atomic::Ordering::Relaxed);
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Enseña el QR de lo que se comparte con el móvil.
    pub fn show_qr(&self, view: QrView) {
        with_state(|s| {
            if let Err(err) = s.card.show_qr(view, &s.geo) {
                tracing::warn!("no pude enseñar el QR: {err:#}");
            }
            s.kick();
        });
    }

    /// Chuleta de atajos de la app de delante (`None` la cierra).
    pub fn show_sheet(&self, view: Option<SheetView>) {
        with_state(|s| {
            match view {
                Some(view) => {
                    if let Err(err) = s.card.show_sheet(view, &s.geo) {
                        tracing::warn!("no pude enseñar los atajos: {err:#}");
                    }
                }
                None if s.card.showing_sheet() => s.card.close(),
                None => return,
            }
            s.kick();
        });
    }

    /// El perfil puesto ahora (también si lo puso una regla).
    pub fn set_profile(&self, name: Option<String>) {
        panel::set_active_profile(name);
        with_state(|s| {
            s.panel.mark_dirty();
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Las pantallas conectadas (identificador y nombre), para Ajustes.
    pub fn set_screens(&self, screens: Vec<(String, String)>) {
        panel::set_screens(screens);
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Esconde la isla (o la vuelve a enseñar) sin cambiar la configuración.
    pub fn set_island_hidden(&self, hidden: bool) {
        with_state(|s| {
            s.island.set_hidden(hidden);
            s.kick();
        });
    }

    /// Quita el Dock (o lo vuelve a poner) sin cambiar la configuración.
    pub fn set_dock_hidden(&self, hidden: bool) {
        with_state(|s| {
            if s.dock_hidden != hidden {
                s.dock_hidden = hidden;
                s.relayout_dock();
                s.kick();
            }
        });
    }

    /// Cierra la tarjeta del QR (se dejó de compartir).
    pub fn hide_qr(&self) {
        with_state(|s| {
            if s.card.showing_qr() {
                s.card.close();
                s.kick();
            }
        });
    }

    /// Abre (o trae al frente) la ventana de Ajustes.
    pub fn open_settings(&self) {
        with_state(|s| s.open_settings());
    }

    /// La bienvenida del primer arranque, en la ventana de Ajustes.
    pub fn open_welcome(&self) {
        with_state(|s| s.open_welcome());
    }

    /// Siguiente evento pendiente, si lo hay.
    pub fn poll_event(&self) -> Option<UiEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
        shelf::unregister(self.windows[0]);
        shelf::unregister(self.windows[4]);
        // Soltar el estado cierra el canal y termina el hilo multimedia.
        let settings = with_state(|s| s.settings.as_ref().map(|w| w.hwnd)).flatten();
        STATE.with(|cell| cell.borrow_mut().take());
        if let Some(hwnd) = settings {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        for hwnd in self.windows {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

/// El color de énfasis de las ventanas de Kyse, `0xRRGGBB`.
pub fn accent_rgb(cfg: &Config) -> u32 {
    let c = Palette::with(&cfg.appearance).accent;
    [c.r, c.g, c.b].iter().fold(0, |v, x| v << 8 | (x.clamp(0.0, 1.0) * 255.0).round() as u32)
}

/// Si la barra de tareas de Windows es clara.
pub fn light_taskbar() -> bool {
    theme::system_uses_light_theme()
}

/// Si las ventanas de Kyse van en modo oscuro (Ajustes › Apariencia o Windows).
pub fn dark_mode(cfg: &Config) -> bool {
    Palette::with(&cfg.appearance).dark
}

/// El icono de un archivo o de una app (ruta o `shell:AppsFolder\\…`), para
/// el buscador. Lee del disco: en un hilo aparte y con COM iniciado.
pub fn file_icon(path: &str, side: u32) -> Option<Thumb> {
    use std::hash::{Hash, Hasher};
    let (pixels, side) = dock::icon_pixels(path, side)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    Some(Thumb { id: hash.finish(), side, pixels: pixels.into() })
}

/// Filas del buscador a partir de lo que manda la app.
fn item_rows(items: Vec<PickerItem>) -> Vec<picker::Row> {
    items
        .into_iter()
        .map(|i| {
            let pick = if i.id == PickerItem::CREATE { Pick::Create } else { Pick::Item(i.id) };
            let mut row = picker::Row::new(i.icon, i.title, i.sub, pick, i.pinned);
            row.thumb = i.thumb;
            row.app = i.app;
            (row.rank, row.loose) = (i.rank, i.loose);
            row
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Estado compartido

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Ejecuta `f` con el estado si está disponible. Si ya está prestado (un
/// mensaje enviado de forma síncrona mientras lo usamos), no hace nada.
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

struct State {
    cfg: Config,
    /// Colores del panel según el tema de Windows.
    palette: Palette,
    gfx: Gfx,
    gfx_dpi: f32,
    geo: Geometry,
    fullscreen: bool,
    island: Island,
    launcher: Launcher,
    panel: Panel,
    picker: Picker,
    card: card::Card,
    /// Una automatización quita el Dock por ahora (sin tocar la configuración).
    dock_hidden: bool,
    functions: Vec<FunctionRow>,
    update: UpdateState,
    dock: dock::Dock,
    /// Ventana de Ajustes; se crea la primera vez que se abre.
    settings: Option<Settings>,
    pinned: Vec<PinnedWindow>,
    /// Atajos que la app no pudo registrar, y si le pedimos que suelte los suyos.
    hotkey_conflicts: Vec<kyse_core::shortcuts::Shortcut>,
    hotkeys_paused: bool,
    events: Sender<UiEvent>,
    frame_interval: Option<u32>,
    last_frame: Instant,
    slow_ticks: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Island,
    Launcher,
    Panel,
    Picker,
    Card,
    Dock,
    DockTrigger,
}

impl State {
    fn target(&self, hwnd: HWND) -> Option<Target> {
        if hwnd == self.island.hwnd {
            Some(Target::Island)
        } else if hwnd == self.launcher.hwnd {
            Some(Target::Launcher)
        } else if hwnd == self.panel.hwnd {
            Some(Target::Panel)
        } else if hwnd == self.card.hwnd {
            Some(Target::Card)
        } else if hwnd == self.picker.hwnd {
            Some(Target::Picker)
        } else if hwnd == self.dock.hwnd {
            Some(Target::Dock)
        } else if hwnd == self.dock.trigger_hwnd {
            Some(Target::DockTrigger)
        } else {
            None
        }
    }

    /// Un frame de animación para las tres ventanas.
    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;

        let i = self.island.tick(dt, &self.cfg.island, self.fullscreen, &self.gfx);
        // El botón se coloca después de la isla si ella está en la barra.
        let l = self.launcher.tick(dt, self.island.bar_right_edge(), self.fullscreen);
        let p = self.panel.tick(dt, &self.cfg);
        // La cuenta atrás del tooltip del botón sigue a la de la isla.
        self.launcher.set_awake_left(self.island.awake_text());
        let w = self.settings.as_mut().and_then(|w| w.tick(dt, &self.cfg));
        let k = self.picker.tick(dt);
        let c = self.card.tick(dt);
        let d = self.dock.tick(dt, self.fullscreen);

        self.island.render_if_needed(&mut self.gfx, i, &self.cfg.island);
        self.launcher.render_if_needed(&mut self.gfx, l);
        self.panel.render_if_needed(&mut self.gfx, p, &self.cfg, &self.palette);
        if let Some(settings) = &mut self.settings {
            if let Some(page) = settings.take_opened() {
                let _ = self.events.send(UiEvent::Maint(MaintAction::Opened(page)));
            }
            settings.render_if_needed(&mut self.gfx, w, &self.cfg, &self.palette);
        }
        self.picker.render_if_needed(&mut self.gfx, k, &self.palette);
        self.card.render_if_needed(&mut self.gfx, c, &self.palette);
        self.dock.render_if_needed(&mut self.gfx, d);

        let next = [i, l, p, w, k, c, d].into_iter().flatten().min();
        self.set_frame_timer(next);
    }

    /// Algo cambió: arrancar la animación si estaba quieta.
    fn kick(&mut self) {
        // Mientras Ajustes espera un atajo, la app suelta los suyos.
        let capturing = self.settings.as_ref().is_some_and(|w| w.capturing());
        if capturing != self.hotkeys_paused {
            self.hotkeys_paused = capturing;
            let _ = self.events.send(UiEvent::PauseHotkeys(capturing));
        }
        if self.frame_interval.is_none() {
            self.last_frame = Instant::now();
        }
        // Ya se anima al ritmo de la pantalla: el próximo refresco lo dibuja.
        // (Dibujar aquí también hace que una rueda fina o un touchpad, que
        // mandan muchos pasos pequeños, apilen fotogramas y den tirones.)
        if self.frame_interval.is_some_and(|ms| ms <= 20) {
            return;
        }
        self.frame();
    }

    fn set_frame_timer(&mut self, interval: Option<u32>) {
        if interval == self.frame_interval {
            return;
        }
        // Animaciones (≤ 20 ms): al ritmo de la pantalla. Lo lento (barras,
        // relojes, esperas) sigue con el temporizador, que gasta menos.
        let smooth = interval.is_some_and(|ms| ms <= 20);
        vsync::set(smooth);
        unsafe {
            match interval {
                Some(ms) if !smooth => {
                    SetTimer(self.island.hwnd, TIMER_FRAME, ms, None);
                }
                _ => {
                    let _ = KillTimer(self.island.hwnd, TIMER_FRAME);
                }
            }
        }
        self.frame_interval = interval;
    }

    fn slow_tick(&mut self) {
        self.slow_ticks = self.slow_ticks.wrapping_add(1);
        let mut changed = self.dock.slow_tick(self.slow_ticks);

        let fullscreen = screen::fullscreen_active();
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            if fullscreen {
                self.close_panel();
            }
            changed = true;
        }
        if self.island.update_clock() || self.island.counting_down() {
            self.island.mark_dirty();
            changed = true;
        }
        // Resolución, escala o barra de tareas movida/cambiada de tamaño.
        if self.slow_ticks.is_multiple_of(4) {
            let geo = Geometry::current();
            if geo != self.geo {
                self.geo = geo;
                self.relayout();
                changed = true;
            }
            changed |= self.launcher.follow_tray();
            changed |= self.island.follow_tray(&self.geo);
        }
        if self.island.pointer_moved_screen() {
            self.relayout();
            changed = true;
        }
        self.raise_bar_windows();
        changed |= self.island.mode_outdated(&self.cfg.island, self.fullscreen, &self.gfx);
        if changed {
            self.kick();
        }
    }

    fn relayout(&mut self) {
        if self.geo.dpi != self.gfx_dpi {
            if let Err(err) = self.gfx.reset(self.geo.dpi) {
                tracing::warn!("no pude recrear el render target: {err:#}");
            }
            self.gfx_dpi = self.geo.dpi;
        }
        if let Err(err) = self.island.relayout(&self.geo, &self.cfg) {
            tracing::warn!("relayout isla: {err:#}");
        }
        if let Err(err) = self.launcher.relayout(&self.geo, &self.cfg) {
            tracing::warn!("relayout botón: {err:#}");
        }
        self.relayout_dock();
        self.close_panel();
    }

    /// Recalcula los colores (Windows o Ajustes › Apariencia); dice si cambiaron.
    fn refresh_palette(&mut self) -> bool {
        let palette = Palette::with(&self.cfg.appearance);
        if palette == self.palette {
            return false;
        }
        self.palette = palette;
        if let Some(settings) = &mut self.settings {
            window::set_dark_title_bar(settings.hwnd, palette.dark);
            window::set_app_icon(settings.hwnd, palette.dark);
            settings.mark_dirty();
        }
        self.panel.mark_dirty();
        self.picker.mark_dirty();
        self.card.mark_dirty();
        self.island.mark_dirty();
        self.dock.set_dark(palette.dark);
        true
    }

    /// El título es lo que lee un lector de pantalla: va en el idioma elegido.
    fn name_windows(&self) {
        for (hwnd, title) in [(self.launcher.hwnd, t!("Panel rápido")), (self.panel.hwnd, t!("Panel rápido")), (self.picker.hwnd, t!("Buscador rápido"))] {
            let _ = unsafe { SetWindowTextW(hwnd, &windows::core::HSTRING::from(format!("{} {title}", kyse_core::APP_NAME))) };
        }
        if let Some(settings) = &self.settings {
            use kyse_core::APP_NAME;
            let title = tf!("Ajustes de {APP_NAME}");
            let _ = unsafe { SetWindowTextW(settings.hwnd, &windows::core::HSTRING::from(title)) };
        }
    }

    fn apply_config(&mut self, cfg: Config) {
        let translated = cfg.language != self.cfg.language;
        kyse_core::i18n::set_language(cfg.language);
        if translated {
            self.gfx.refresh_language();
        }
        self.cfg = cfg;
        self.name_windows();
        theme::set_animations(self.cfg.appearance.animations);
        self.refresh_palette();
        if let Err(err) = self.island.relayout(&self.geo, &self.cfg) {
            tracing::warn!("relayout isla: {err:#}");
        }
        if let Err(err) = self.launcher.relayout(&self.geo, &self.cfg) {
            tracing::warn!("relayout botón: {err:#}");
        }
        self.relayout_dock();
        self.island.mark_dirty();
        self.panel.mark_dirty();
        if let Some(settings) = &mut self.settings {
            settings.mark_dirty();
        }
        self.kick();
    }

    fn open_settings(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOZORDER, SW_RESTORE, SW_SHOW,
        };
        self.close_panel();
        if self.settings.is_none() {
            let created = window::create_settings(Some(settings_wndproc), self.palette.dark)
                .and_then(|hwnd| Settings::new(hwnd, &self.cfg));
            match created {
                Ok(mut settings) => {
                    settings.set_pinned(self.pinned.clone());
                    settings.set_functions(self.functions.clone());
                    settings.set_update(self.update.clone());
                    settings.set_conflicts(self.hotkey_conflicts.clone());
                    let (pos, (w, h)) = settings::initial_rect(self.geo.monitor, self.geo.scale() * theme::text_scale());
                    unsafe {
                        let _ = SetWindowPos(settings.hwnd, HWND_TOP, pos.x, pos.y, w, h, SWP_NOZORDER);
                    }
                    self.settings = Some(settings);
                }
                Err(err) => {
                    tracing::warn!("no pude abrir Ajustes: {err:#}");
                    return;
                }
            }
        }
        let Some(settings) = &mut self.settings else { return };
        let hwnd = settings.hwnd;
        if !settings.visible {
            settings.reopen();
        }
        settings.visible = true;
        settings.mark_dirty();
        unsafe {
            let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(hwnd);
        }
        // Los WM_SIZE de arriba llegan con el estado prestado y se pierden.
        self.refit_settings();
        self.kick();
    }

    /// Acabada o cerrada: no vuelve a salir sola.
    fn end_welcome(&mut self) {
        if let Some(settings) = &mut self.settings {
            settings.end_welcome();
        }
        if !self.cfg.welcomed {
            let mut cfg = self.cfg.clone();
            cfg.welcomed = true;
            self.emit_config(cfg);
        }
    }

    fn open_welcome(&mut self) {
        self.open_settings();
        if let Some(settings) = &mut self.settings {
            settings.start_welcome();
        }
    }

    /// Vuelve a maquetar Ajustes con el tamaño de su área cliente (y el
    /// tamaño de texto de Windows actual).
    fn refit_settings(&mut self) {
        let scale = self.geo.scale();
        let Some(settings) = &mut self.settings else { return };
        let mut client = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(settings.hwnd, &mut client);
        }
        settings.resize(client.right - client.left, client.bottom - client.top, scale);
    }

    /// Las ventanas dentro de la barra deben quedar por encima de ella.
    /// Recoloca el Dock y, la primera vez, le pone las apps de la barra.
    fn relayout_dock(&mut self) {
        let hidden;
        let cfg = if self.dock_hidden {
            hidden = Config { dock: kyse_core::DockConfig { enabled: false, ..self.cfg.dock.clone() }, ..self.cfg.clone() };
            &hidden
        } else {
            &self.cfg
        };
        if let Err(err) = self.dock.relayout(&self.geo, cfg, self.palette.dark) {
            tracing::warn!("relayout Dock: {err:#}");
        }
        if let Some(items) = self.dock.take_seed() {
            let mut cfg = self.cfg.clone();
            cfg.dock.items = items;
            cfg.dock.seeded = true;
            self.emit_config(cfg);
        }
    }

    fn on_dock_action(&mut self, action: dock::DockAction) {
        match action {
            dock::DockAction::SetItems(items) => {
                let mut cfg = self.cfg.clone();
                cfg.dock.items = items;
                cfg.dock.seeded = true;
                self.emit_config(cfg);
            }
            dock::DockAction::OpenSettings => {
                self.open_settings();
                if let Some(settings) = &mut self.settings {
                    settings.open_dock_page();
                }
            }
        }
    }

    fn raise_bar_windows(&self) {
        if self.dock.is_visible() {
            screen::raise(self.dock.hwnd);
        }
        if self.launcher.is_visible() {
            screen::raise(self.launcher.hwnd);
        }
        if self.island.in_bar() && self.island.is_visible() {
            screen::raise(self.island.hwnd);
        }
    }

    fn close_panel(&mut self) {
        self.panel.close();
        self.launcher.open = false;
        self.launcher.mark_dirty();
    }

    fn toggle_panel(&mut self) {
        if self.panel.open {
            self.close_panel();
            return;
        }
        if self.panel.closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD) {
            return; // el clic que lo cerró desde fuera fue sobre este botón
        }
        // Sin botón en la barra, el panel sale junto al puntero (el icono de la bandeja).
        let anchor = if self.cfg.taskbar.launcher {
            self.launcher.start_px()
        } else {
            let mut p = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
            }
            let at = if self.geo.edge.vertical() { p.y } else { p.x };
            at - (200.0 * self.geo.scale()) as i32
        };
        match self.panel.show(anchor, &self.geo, &self.cfg) {
            Ok(()) => {
                self.launcher.open = true;
                self.launcher.mark_dirty();
            }
            Err(err) => tracing::warn!("no pude abrir el panel: {err:#}"),
        }
    }

    fn on_panel_action(&mut self, action: Action) {
        match action {
            Action::Toggle(field) => {
                let mut cfg = self.cfg.clone();
                let value = !field.get(&cfg);
                field.set(&mut cfg, value);
                self.emit_config(cfg);
            }
            Action::Position(position) => {
                if self.cfg.island.position != position {
                    let mut cfg = self.cfg.clone();
                    cfg.island.position = position;
                    self.emit_config(cfg);
                }
            }
            Action::Slide(slider, value, commit) => {
                if commit {
                    let mut cfg = self.cfg.clone();
                    slider.set(&mut cfg, value);
                    self.emit_config(cfg);
                } else {
                    slider.set(&mut self.cfg, value);
                    match slider {
                        panel::Slider::IslandRoundness => self.island.set_roundness(value),
                        // El Dock cambia de tamaño en vivo (se recoloca).
                        panel::Slider::DockSize | panel::Slider::DockMagnification | panel::Slider::DockOpacity => self.relayout_dock(),
                        // La barra es de Windows: cambia al soltar.
                        panel::Slider::BarOpacity => {}
                    }
                    if let Some(settings) = &mut self.settings {
                        settings.mark_dirty();
                    }
                }
            }
            Action::Arrange(edit) => {
                let mut cfg = self.cfg.clone();
                editor::apply(&mut cfg, edit);
                if cfg != self.cfg {
                    self.emit_config(cfg);
                }
            }
            Action::Welcome => self.open_welcome(),
            Action::WelcomeStep(forward) => {
                let done = self.settings.as_mut().is_some_and(|s| s.welcome_step(forward));
                if done {
                    self.end_welcome();
                }
            }
            Action::BarSame => {
                if let Some((id, _)) = panel::bar_screen(&self.cfg) {
                    let mut cfg = self.cfg.clone();
                    cfg.bar.screens.retain(|s| !s.screen.eq_ignore_ascii_case(&id));
                    self.emit_config(cfg);
                }
            }
            // Solo cambia qué se está ajustando.
            Action::Choose(panel::Choice::BarScreen, i) => {
                panel::pick_bar_screen(&self.cfg, i);
                if let Some(settings) = &mut self.settings {
                    settings.mark_dirty();
                }
                self.kick();
            }
            // El puesto pudo elegirlo una regla: lo decide la app.
            Action::Step(panel::Choice::Profile, forward) => {
                let n = self.cfg.profiles.list.len() + 1;
                let i = panel::Choice::Profile.selected(&self.cfg);
                let i = if forward { (i + 1) % n } else { (i + n - 1) % n };
                let _ = self.events.send(UiEvent::SetProfile(i.checked_sub(1)));
            }
            Action::Choose(panel::Choice::Profile, i) => {
                let _ = self.events.send(UiEvent::SetProfile(i.checked_sub(1)));
            }
            Action::SetProfile(index) => {
                let _ = self.events.send(UiEvent::SetProfile(index));
            }
            Action::Profile(action) => {
                let _ = self.events.send(UiEvent::Profile(action));
            }
            Action::UsePreset(preset) => {
                let _ = self.events.send(UiEvent::UsePreset(preset));
            }
            Action::Step(choice, forward) => {
                let mut cfg = self.cfg.clone();
                choice.step(&mut cfg, forward);
                self.emit_config(cfg);
            }
            Action::Choose(choice, index) => {
                let mut cfg = self.cfg.clone();
                choice.choose(&mut cfg, index);
                if cfg != self.cfg {
                    self.emit_config(cfg);
                }
            }
            // El propio panel abre su menú; no llega aquí.
            Action::Open(_) | Action::Tab(_) => {}
            // `kick` avisa a la app de la pausa al ver que Ajustes espera teclas.
            Action::Capture(_) => {}
            Action::SetHotkey(shortcut, mods, vk) => {
                let Some(key) = kyse_core::shortcuts::key_name(vk) else { return };
                let mut cfg = self.cfg.clone();
                shortcut.set(&mut cfg, kyse_core::shortcuts::combo_from_mods(mods, &key));
                self.emit_config(cfg);
            }
            Action::Install(module, install) => {
                let mut cfg = self.cfg.clone();
                cfg.set_installed(module, install);
                self.emit_config(cfg);
            }
            Action::ResetHotkey(shortcut) => {
                let mut cfg = self.cfg.clone();
                shortcut.set(&mut cfg, shortcut.default_combo());
                self.emit_config(cfg);
            }
            Action::OpenSettings => self.open_settings(),
            Action::EditConfig => {
                self.close_panel();
                let _ = self.events.send(UiEvent::OpenConfigFile);
            }
            Action::OpenLog => {
                let _ = self.events.send(UiEvent::OpenLogFile);
            }
            Action::OpenInspiration => {
                let _ = self.events.send(UiEvent::OpenLink("https://github.com/vorssaint/vorssaint-utils"));
            }
            Action::ExportConfig => {
                let _ = self.events.send(UiEvent::ExportConfig);
            }
            Action::ImportConfig => {
                let _ = self.events.send(UiEvent::ImportConfig);
            }
            Action::ResetConfig => {
                let _ = self.events.send(UiEvent::ResetConfig);
            }
            Action::OpenDataFolder => {
                let _ = self.events.send(UiEvent::OpenDataFolder);
            }
            Action::Unpin(id) => {
                let _ = self.events.send(UiEvent::Unpin(id));
            }
            Action::Quick(action) => {
                self.close_panel();
                let _ = self.events.send(UiEvent::Quick(action));
            }
            Action::Quit => {
                let _ = self.events.send(UiEvent::Quit);
            }
            Action::TogglePause => {
                self.close_panel();
                let _ = self.events.send(UiEvent::TogglePause);
            }
            Action::SelfUpdate => {
                let _ = self.events.send(UiEvent::SelfUpdate);
            }
            Action::PickCopilotApp => {
                let _ = self.events.send(UiEvent::PickCopilotApp);
            }
            Action::PasteCalendar => {
                let _ = self.events.send(UiEvent::PasteCalendar);
            }
            Action::ClaudeLimits => {
                let _ = self.events.send(UiEvent::ClaudeLimits);
            }
            Action::RestoreWindows => {
                let _ = self.events.send(UiEvent::RestoreWindows);
            }
            Action::RunShortcut(shortcut) => {
                let _ = self.events.send(UiEvent::RunShortcut(shortcut));
            }
            Action::NewRule => {
                let _ = self.events.send(UiEvent::NewRule);
            }
            Action::AddRuleAction(index) => {
                let _ = self.events.send(UiEvent::AddRuleAction(index));
            }
            Action::Function(action) => {
                let _ = self.events.send(UiEvent::Function(action));
            }
            Action::DeleteRule(index) => {
                let mut cfg = self.cfg.clone();
                if index < cfg.automations.rules.len() {
                    cfg.automations.rules.remove(index);
                    self.emit_config(cfg);
                }
            }
            Action::ToggleRule(index) => {
                let mut cfg = self.cfg.clone();
                if let Some(rule) = cfg.automations.rules.get_mut(index) {
                    rule.enabled = !rule.enabled;
                    self.emit_config(cfg);
                }
            }
            Action::Maint(action) => {
                let _ = self.events.send(UiEvent::Maint(action));
            }
            Action::DockReseed => {
                let mut cfg = self.cfg.clone();
                cfg.dock.items = dock::taskbar_items();
                cfg.dock.seeded = true;
                self.emit_config(cfg);
            }
        }
    }

    /// Aplica el cambio en la UI al instante y avisa a la app.
    /// En un buscador `live`, la app recalcula las filas con lo escrito.
    fn picker_query_changed(&self) {
        if let Some(kind) = self.picker.kind().filter(|k| k.listens()) {
            let _ = self.events.send(UiEvent::PickerQuery(kind, self.picker.query().to_string()));
        }
    }

    fn show_picker(&mut self, kind: PickerKind, rows: Vec<picker::Row>) {
        self.close_panel();
        if let Err(err) = self.picker.show(kind, rows, &self.geo) {
            tracing::warn!("no pude abrir el buscador: {err:#}");
        }
    }

    /// Lo que se puede hacer desde el buscador: herramientas, acciones,
    /// interruptores y Ajustes. Solo lo instalado.
    fn command_rows(&self) -> Vec<picker::Row> {
        use kyse_core::shortcuts::Shortcut;
        use picker::Row;
        let cfg = &self.cfg;
        let mut rows = Vec::new();
        for shortcut in Shortcut::ALL {
            let tool = matches!(
                shortcut,
                Shortcut::ColorPicker
                    | Shortcut::ScreenRuler
                    | Shortcut::CopyText
                    | Shortcut::CropLock
                    | Shortcut::ClipboardHistory
                    | Shortcut::Processes
                    | Shortcut::Reminders
                    | Shortcut::ConvertImages
                    | Shortcut::TidyDownloads
                    | Shortcut::EjectUsb
                    | Shortcut::AppTime
                    | Shortcut::Notes
                    | Shortcut::SwitchOutput
                    | Shortcut::MuteMic
                    | Shortcut::Highlighter
            );
            if tool && cfg.installed(shortcut.module()) && shortcut.active(cfg) {
                rows.push(Row::new(settings::shortcut_glyph(shortcut), shortcut.label(), pretty_hotkey(shortcut.get(cfg)), Pick::Shortcut(shortcut), false));
            }
        }
        for (i, f) in self.functions.iter().enumerate().filter(|(_, f)| f.on && f.ok && cfg.functions.enabled) {
            rows.push(Row::new(f.icon, f.name.clone(), f.sub.clone(), Pick::Function(i), false));
        }
        if cfg.installed(kyse_core::modules::Module::Profiles) {
            let active = panel::Choice::Profile.selected(cfg);
            for (i, p) in cfg.profiles.list.iter().enumerate() {
                let (sub, pick) = if active == i + 1 { (t!("Puesto ahora: elige para quitarlo"), None) } else { (t!("Poner este perfil"), Some(i)) };
                rows.push(Row::new(profile_glyph(p.icon), tf!("Perfil {}", p.name), sub, Pick::Profile(pick), false));
            }
        }
        for q in [QuickAction::Theme, QuickAction::DesktopIcons, QuickAction::EmptyBin, QuickAction::Cleaning] {
            let module = if q == QuickAction::Cleaning { kyse_core::modules::Module::Cleaning } else { kyse_core::modules::Module::QuickActions };
            if cfg.installed(module) {
                rows.push(Row::new(q.icon(), q.description(), t!("Acción rápida"), Pick::Quick(q), false));
            }
        }
        picker::add_toggles(&mut rows, cfg);
        rows.push(Row::new(glyph::SETTINGS, t!("Abrir Ajustes"), t!("Todas las opciones"), Pick::Settings, false));
        if panel::paused() {
            rows.insert(0, Row::new(glyph::PLAY, t!("Reanudar Kyse"), t!("Todo vuelve a funcionar como estaba"), Pick::Pause, false));
        } else {
            rows.push(Row::new(glyph::PAUSE, t!("Pausar Kyse"), t!("Apaga todo sin cerrar la app"), Pick::Pause, false));
        }
        rows
    }

    fn on_picker(&mut self, outcome: picker::Outcome) {
        match outcome {
            picker::Outcome::Chosen(_, Pick::Toggle(field)) => self.on_panel_action(Action::Toggle(field)),
            picker::Outcome::Chosen(_, Pick::Quick(q)) => {
                let _ = self.events.send(UiEvent::Quick(q));
            }
            picker::Outcome::Chosen(_, Pick::Shortcut(shortcut)) => {
                let _ = self.events.send(UiEvent::RunShortcut(shortcut));
            }
            picker::Outcome::Chosen(_, Pick::Settings) => self.open_settings(),
            picker::Outcome::Chosen(_, Pick::Pause) => {
                let _ = self.events.send(UiEvent::TogglePause);
            }
            picker::Outcome::Chosen(_, Pick::Profile(index)) => {
                let _ = self.events.send(UiEvent::SetProfile(index));
            }
            picker::Outcome::Chosen(_, Pick::Function(i)) => {
                let _ = self.events.send(UiEvent::Function(FunctionAction::Run(i)));
            }
            picker::Outcome::Chosen(kind, Pick::Item(id)) => {
                let _ = self.events.send(UiEvent::Picked(kind, id));
            }
            picker::Outcome::Chosen(_, Pick::Create) => {}
            picker::Outcome::Created(kind, text) => {
                let _ = self.events.send(UiEvent::PickerCreated(kind, text));
            }
            picker::Outcome::Secondary(kind, id, action) => {
                let _ = self.events.send(UiEvent::PickerSecondary(kind, id, action));
            }
        }
    }

    fn on_island_action(&mut self, action: island::IslandAction) {
        use island::IslandAction;
        match action {
            IslandAction::Output => {
                let _ = self.events.send(UiEvent::RunShortcut(kyse_core::shortcuts::Shortcut::SwitchOutput));
            }
            IslandAction::StartTimer(minutes) => {
                let mut cfg = self.cfg.clone();
                cfg.timer.minutes = minutes;
                cfg.timer.running = true;
                self.emit_config(cfg);
            }
            IslandAction::StopTimer => {
                let mut cfg = self.cfg.clone();
                cfg.timer.running = false;
                self.emit_config(cfg);
            }
            IslandAction::Clip(id) => {
                let _ = self.events.send(UiEvent::Picked(PickerKind::Clipboard, id));
            }
            IslandAction::WatchPick => {
                let _ = self.events.send(UiEvent::WatchPick);
            }
            IslandAction::WatchStop => {
                let _ = self.events.send(UiEvent::WatchStop);
            }
            IslandAction::CopyCode(code) => {
                let _ = self.events.send(UiEvent::CopyCode(code));
            }
            IslandAction::Snooze(text) => {
                let _ = self.events.send(UiEvent::Snooze(text));
            }
            IslandAction::ShareShelf(paths) => {
                let _ = self.events.send(UiEvent::ShareFiles(paths));
            }
        }
    }

    fn emit_config(&mut self, cfg: Config) {
        self.apply_config(cfg.clone());
        let _ = self.events.send(UiEvent::ConfigChanged(cfg));
    }
}

// ---------------------------------------------------------------------------
// Mensajes de Win32

fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

static SESSION_END: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Qué hacer cuando Windows se apaga o se cierra la sesión: el proceso termina
/// ahí mismo, sin pasar por la salida de siempre.
pub fn on_session_end(f: fn()) {
    let _ = SESSION_END.set(f);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ENDSESSION {
        if let Some(f) = SESSION_END.get().filter(|_| wparam.0 != 0) {
            f();
        }
        return LRESULT(0);
    }
    // Alguien de fuera pide que Kyse se cierre (el instalador, para cambiar los
    // archivos): como «Salir», que deja Windows como estaba.
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_CLOSE {
        with_state(|s| {
            let _ = s.events.send(UiEvent::Quit);
        });
        return LRESULT(0);
    }
    // Ventanas que se abren, se cierran o piden atención (para el Dock).
    if msg == dock::shell_message() && msg != 0 {
        with_state(|s| {
            s.dock.on_shell(wparam.0, lparam.0);
            s.kick();
        });
        return LRESULT(0);
    }
    let handled: Option<LRESULT> = match msg {
        app_icons::WM_APP_ICONS => {
            app_icons::arrived();
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.mark_dirty();
                }
                s.picker.mark_dirty();
                s.island.mark_dirty();
                s.kick();
            });
            Some(LRESULT(0))
        }
        dock::WM_DOCK_ICONS => {
            with_state(|s| {
                s.dock.mark_dirty();
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            // El menú tiene su propio bucle de mensajes: se abre sin tener
            // prestado el estado para que todo siga animándose.
            let spec = with_state(|s| (s.target(hwnd) == Some(Target::Dock)).then(|| s.dock.menu_for(x, y)).flatten()).flatten();
            match spec {
                Some(spec) => {
                    with_state(|s| s.dock.menu_open = true);
                    let chosen = dock::show_menu(hwnd, &spec);
                    with_state(|s| {
                        s.dock.menu_open = false;
                        if let Some(action) = chosen.and_then(|c| s.dock.on_menu(&spec, c)) {
                            s.on_dock_action(action);
                        }
                        s.kick();
                    });
                    Some(LRESULT(0))
                }
                None => None,
            }
        }
        WM_MOUSEACTIVATE => with_state(|s| {
            // La isla y el botón nunca le quitan el foco a la ventana activa.
            (!matches!(s.target(hwnd), Some(Target::Panel | Target::Picker))).then_some(LRESULT(MA_NOACTIVATE as isize))
        })
        .flatten(),
        WM_TIMER => {
            match wparam.0 {
                TIMER_FRAME => with_state(|s| s.frame()),
                TIMER_SLOW => with_state(|s| s.slow_tick()),
                _ => None,
            };
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_pos(lparam);
            // Sacar archivos del estante: el arrastre corre fuera del préstamo
            // del estado para que la UI siga animándose mientras dura.
            if wparam.0 & MK_LBUTTON != 0 {
                let paths = with_state(|s| (s.target(hwnd) == Some(Target::Island)).then(|| s.island.on_drag_move(x, y)).flatten()).flatten();
                if let Some(paths) = paths {
                    let dropped = shelf::drag_out(hwnd, &paths);
                    with_state(|s| {
                        if dropped {
                            s.island.remove_files(&paths);
                        }
                        s.kick();
                    });
                    return LRESULT(0);
                }
            }
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_mouse_move(),
                    Some(Target::Launcher) => s.launcher.on_mouse_move(wparam.0 & MK_LBUTTON != 0),
                    Some(Target::Panel) => s.panel.on_mouse_move(x, y, &s.cfg),
                    Some(Target::Picker) => s.picker.on_mouse_move(x, y),
                    Some(Target::Card) => s.card.on_mouse_move(x, y),
                    Some(Target::Dock) => s.dock.on_mouse_move(x, y),
                    Some(Target::DockTrigger) => {
                        s.dock.on_trigger_move();
                        let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                            dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme);
                    }
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_mouse_leave(),
                    Some(Target::Launcher) => s.launcher.on_mouse_leave(),
                    Some(Target::Panel) => s.panel.on_mouse_leave(),
                    Some(Target::Picker) => s.picker.on_mouse_move(-1.0, -1.0),
                    Some(Target::Card) => s.card.on_mouse_move(-1.0, -1.0),
                    Some(Target::Dock) => s.dock.on_mouse_leave(),
                    Some(Target::DockTrigger) => s.dock.on_trigger_leave(),
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_press(x, y),
                    Some(Target::Launcher) => s.launcher.on_press(),
                    Some(Target::Dock) => {
                        s.dock.on_press(x, y);
                        s.kick();
                    }
                    _ => {}
                }
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => {
                        if let Some(action) = s.island.on_click(x, y) {
                            s.on_island_action(action);
                        }
                    }
                    Some(Target::Launcher) => match s.launcher.on_release() {
                        Some(at) => {
                            let mut cfg = s.cfg.clone();
                            cfg.taskbar.launcher_place = kyse_core::LauncherPlace::Custom;
                            cfg.taskbar.launcher_at = at;
                            s.close_panel();
                            s.emit_config(cfg);
                        }
                        None => s.toggle_panel(),
                    },
                    Some(Target::Dock) => {
                        if let Some(action) = s.dock.on_release(x, y) {
                            s.on_dock_action(action);
                        }
                    }
                    Some(Target::DockTrigger) => {}
                    Some(Target::Panel) => {
                        if let Some(action) = s.panel.on_click(x, y, &s.cfg) {
                            s.on_panel_action(action);
                        }
                    }
                    Some(Target::Picker) => {
                        if let Some(outcome) = s.picker.on_click(x, y) {
                            s.on_picker(outcome);
                        }
                    }
                    Some(Target::Card) => match s.card.on_click(x, y) {
                        Some(card::CardAction::StopSharing) => {
                            let _ = s.events.send(UiEvent::StopSharing);
                        }
                        None => {}
                    },
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => with_state(|s| {
            if s.target(hwnd) == Some(Target::Picker) {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                s.picker.on_wheel(delta as f32 / 120.0);
                s.kick();
                return Some(LRESULT(0));
            }
            if s.target(hwnd) != Some(Target::Island) {
                return None;
            }
            const MK_CONTROL: usize = 0x0008;
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            let ctrl = wparam.0 & MK_CONTROL != 0;
            s.island.on_wheel(delta as f32 / 120.0, ctrl, &s.cfg.island);
            Some(LRESULT(0))
        })
        .flatten(),
        WM_MBUTTONUP => with_state(|s| {
            if s.target(hwnd) == Some(Target::Dock) {
                let (x, y) = mouse_pos(lparam);
                s.dock.on_middle(x, y);
                s.kick();
                return Some(LRESULT(0));
            }
            if s.target(hwnd) != Some(Target::Island) {
                return None;
            }
            s.island.on_middle_click(&s.cfg.island);
            Some(LRESULT(0))
        })
        .flatten(),
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => with_state(|s| {
            let hand = match s.target(hwnd) {
                Some(Target::Launcher) => true,
                Some(Target::Panel) => s.panel.hovering(),
                Some(Target::Picker) => s.picker.hovering(),
                Some(Target::Card) => s.card.hovering(),
                _ => false,
            };
            if hand {
                if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cursor);
                }
            }
            hand.then_some(LRESULT(1))
        })
        .flatten(),
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            // El panel perdió el foco: clic fuera, Alt+Tab, etc.
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Panel) => s.close_panel(),
                    Some(Target::Picker) => s.picker.close(),
                    _ => return,
                }
                s.kick();
            });
            None
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE => {
            with_state(|s| {
                if s.target(hwnd) == Some(Target::Picker) {
                    s.picker.close();
                    s.kick();
                    return;
                }
                // Primero cierra el menú desplegable, si hay uno.
                if !s.panel.close_menu() {
                    s.close_panel();
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_KEYDOWN if with_state(|s| s.target(hwnd) == Some(Target::Picker)).unwrap_or(false) => with_state(|s| {
            use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_CONTROL, VK_DELETE, VK_NEXT, VK_PRIOR};
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let mut outcome = None;
            match vk {
                v if v == VK_DOWN.0 || (v == VK_TAB.0 && GetKeyState(VK_SHIFT.0 as i32) >= 0) => s.picker.move_by(1),
                v if v == VK_UP.0 || v == VK_TAB.0 => s.picker.move_by(-1),
                v if v == VK_NEXT.0 => s.picker.move_by(8),
                v if v == VK_PRIOR.0 => s.picker.move_by(-8),
                v if v == VK_HOME.0 && ctrl => s.picker.move_to(false),
                v if v == VK_END.0 && ctrl => s.picker.move_to(true),
                v if v == VK_RETURN.0 => outcome = s.picker.choose(),
                v if v == VK_BACK.0 => {
                    s.picker.on_backspace(ctrl);
                    s.picker_query_changed();
                }
                v if v == VK_DELETE.0 => outcome = s.picker.secondary(Secondary::Delete),
                v if v == u16::from(b'P') && ctrl => outcome = s.picker.secondary(Secondary::Pin),
                _ => return None,
            }
            if let Some(outcome) = outcome {
                s.on_picker(outcome);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        WM_PICKER_CHAR => with_state(|s| {
            if s.target(hwnd) != Some(Target::Picker) {
                return None;
            }
            // Ctrl+letra llega como carácter de control: lo ignora `on_char`.
            let text = typed::text(hwnd, wparam.0 as u16);
            if !text.is_empty() {
                text.chars().for_each(|ch| s.picker.on_char(ch));
                s.picker_query_changed();
                s.kick();
            }
            Some(LRESULT(0))
        })
        .flatten(),
        WM_KEYDOWN => with_state(|s| {
            if s.target(hwnd) != Some(Target::Panel) {
                return None;
            }
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let key = match vk {
                v if v == VK_TAB.0 && shift => PanelKey::Previous,
                v if v == VK_TAB.0 || v == VK_DOWN.0 => PanelKey::Next,
                v if v == VK_UP.0 => PanelKey::Previous,
                v if v == VK_HOME.0 => PanelKey::First,
                v if v == VK_END.0 => PanelKey::Last,
                v if v == VK_LEFT.0 => PanelKey::Left,
                v if v == VK_RIGHT.0 => PanelKey::Right,
                v if v == VK_SPACE.0 || v == VK_RETURN.0 => PanelKey::Activate,
                _ => return None,
            };
            if let Some(action) = s.panel.on_key(key, &s.cfg) {
                s.on_panel_action(action);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        vsync::WM_VSYNC => {
            with_state(|s| {
                if s.frame_interval.is_some_and(|ms| ms <= 20) {
                    s.frame();
                }
            });
            // Después de dibujar: si el fotograma tardó, no queda otro aviso
            // esperando delante de la rueda y los clics.
            vsync::done();
            Some(LRESULT(0))
        }
        WM_APP_LEVEL => {
            with_state(|s| {
                s.island.on_level(&s.cfg.island);
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_APP_NOTICE => {
            with_state(|s| {
                s.island.on_notices(&s.cfg.island);
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_APP_MEDIA => {
            with_state(|s| {
                s.island.on_media();
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            with_state(|s| {
                // Modo claro/oscuro, color de énfasis o "Efectos de animación".
                let motion_changed = theme::refresh_motion();
                if s.refresh_palette() || motion_changed {
                    s.kick();
                }
                let geo = Geometry::current();
                if geo != s.geo {
                    s.geo = geo;
                    s.relayout();
                    s.kick();
                }
                // Puede haber cambiado el tamaño del texto de Windows.
                s.refit_settings();
                s.kick();
            });
            None
        }
        _ => None,
    };
    match handled {
        Some(result) => result,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn on_foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    with_state(|s| {
        s.raise_bar_windows();
        if s.dock.check_overlap() {
            s.kick();
        }
    });
}

/// Mensajes de la ventana de Ajustes (una ventana normal, no por capas).
unsafe extern "system" fn settings_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_ESCAPE as VK_ESC};
    use windows::Win32::UI::WindowsAndMessaging::{
        ShowWindow, IDC_IBEAM, MINMAXINFO, SW_HIDE, WM_CHAR, WM_CLOSE, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_PAINT,
        WM_SIZE, WM_SYSKEYDOWN, WM_XBUTTONUP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{WM_SYSCHAR, WM_SYSKEYUP};
    // Esperando un atajo nuevo: todas las teclas son para él (Alt incluido,
    // que si no abriría el menú del sistema).
    let capturing = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_SYSCHAR | WM_SYSKEYUP)
        && with_state(|s| s.settings.as_ref().is_some_and(|w| w.capturing())).unwrap_or(false);
    if capturing {
        if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
            use kyse_core::shortcuts::{ALT, CTRL, SHIFT, WIN};
            use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_MENU, VK_RWIN};
            let down = |vk: u16| GetKeyState(vk as i32) < 0;
            let mut mods = 0;
            for (on, bit) in [
                (down(VK_CONTROL.0), CTRL),
                (down(VK_MENU.0), ALT),
                (down(VK_SHIFT.0), SHIFT),
                (down(VK_LWIN.0) || down(VK_RWIN.0), WIN),
            ] {
                if on {
                    mods |= bit;
                }
            }
            let vk = wparam.0 as u16;
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_capture_key(vk, mods, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
        }
        return LRESULT(0);
    }
    let handled: Option<LRESULT> = match msg {
        // Toda la ventana es área de cliente: la barra de título la dibuja
        // Ajustes. Maximizada, Windows saca el borde de la pantalla: se recorta.
        windows::Win32::UI::WindowsAndMessaging::WM_NCCALCSIZE if wparam.0 != 0 => {
            use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, NCCALCSIZE_PARAMS};
            if IsZoomed(hwnd).as_bool() {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let inset = window::maximized_inset(hwnd);
                let r = &mut params.rgrc[0];
                r.left += inset;
                r.top += inset;
                r.right -= inset;
                r.bottom -= inset;
            }
            Some(LRESULT(0))
        }
        windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST => {
            use windows::Win32::Graphics::Gdi::ScreenToClient;
            let mut pt = windows::Win32::Foundation::POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let hit = with_state(|s| s.settings.as_ref().and_then(|w| w.frame_hit(pt.x as f32, pt.y as f32, &s.cfg))).flatten();
            Some(LRESULT(hit.unwrap_or(1) as isize)) // 1 = HTCLIENT
        }
        // Si la ventana pierde el foco mientras espera un atajo, se cancela.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.cancel_capture();
                }
                s.kick();
            });
            None
        }
        WM_SIZE => {
            let (w, h) = ((lparam.0 & 0xFFFF) as i32, ((lparam.0 >> 16) & 0xFFFF) as i32);
            with_state(|s| {
                let scale = s.geo.scale();
                if let Some(settings) = &mut s.settings {
                    settings.resize(w, h, scale);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_state(|s| {
                if let Some(settings) = &s.settings {
                    settings.paint(hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        // UI Automation: el Narrador pide el proveedor de la ventana.
        windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT
            if lparam.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId =>
        {
            let root = with_state(|s| s.settings.as_mut().map(|w| w.uia_root())).flatten();
            root.map(|root| windows::Win32::UI::Accessibility::UiaReturnRawElementProvider(hwnd, wparam, lparam, &root))
        }
        uia::WM_UIA_ACTION => {
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_uia(wparam.0, lparam.0, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = with_state(|s| s.geo.scale()).unwrap_or(1.0);
            info.ptMinTrackSize.x = (settings::MIN_SIZE.0 * scale) as i32;
            info.ptMinTrackSize.y = (settings::MIN_SIZE.1 * scale) as i32;
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            // Se oculta, no se destruye: reabrirla es instantáneo y conserva la página.
            let _ = ShowWindow(hwnd, SW_HIDE);
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.visible = false;
                    settings.cancel_capture();
                    settings.release_surface();
                    if settings.welcoming() {
                        s.end_welcome();
                    }
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let mut action = None;
                if let Some(settings) = &mut s.settings {
                    // El botón se soltó fuera, sin que llegara el aviso.
                    if wparam.0 & 1 == 0 {
                        settings.cancel_drag();
                    }
                    settings.on_mouse_move(x, y, &s.cfg);
                    action = settings.on_drag(x, &s.cfg);
                }
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_mouse_leave();
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_press(x, y, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_click(x, y, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_XBUTTONUP => {
            // Botones laterales del ratón: atrás y adelante.
            let back = (wparam.0 >> 16) & 0xFFFF == 1;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_key(if back { SettingsKey::Back } else { SettingsKey::Forward }, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(1))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_wheel(delta as f32 / 120.0, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => with_state(|s| {
            let settings = s.settings.as_ref()?;
            let cursor = if settings.over_search() {
                IDC_IBEAM
            } else if settings.hovering_link() {
                IDC_HAND
            } else {
                return None;
            };
            if let Ok(cursor) = LoadCursorW(None, cursor) {
                SetCursor(cursor);
            }
            Some(LRESULT(1))
        })
        .flatten(),
        WM_SYSKEYDOWN if wparam.0 == VK_LEFT.0 as usize || wparam.0 == VK_RIGHT.0 as usize => {
            let back = wparam.0 == VK_LEFT.0 as usize;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_key(if back { SettingsKey::Back } else { SettingsKey::Forward }, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_CHAR => {
            let text = typed::text(hwnd, wparam.0 as u16);
            with_state(|s| {
                for ch in text.chars() {
                    let action = s.settings.as_mut().and_then(|w| w.on_char(ch, &s.cfg));
                    if let Some(action) = action {
                        s.on_panel_action(action);
                    }
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_KEYDOWN => with_state(|s| {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let moves = ctrl && s.settings.as_ref().is_some_and(|w| w.on_slot());
            let key = match vk {
                v if moves && (v == VK_LEFT.0 || v == VK_UP.0) => SettingsKey::MoveBack,
                v if moves && (v == VK_RIGHT.0 || v == VK_DOWN.0) => SettingsKey::MoveForward,
                v if v == VK_TAB.0 && shift => SettingsKey::Previous,
                v if v == VK_TAB.0 || v == VK_DOWN.0 => SettingsKey::Next,
                v if v == VK_UP.0 => SettingsKey::Previous,
                v if v == VK_HOME.0 => SettingsKey::First,
                v if v == VK_END.0 => SettingsKey::Last,
                v if v == VK_LEFT.0 => SettingsKey::Left,
                v if v == VK_RIGHT.0 => SettingsKey::Right,
                v if v == VK_SPACE.0 || v == VK_RETURN.0 => SettingsKey::Activate,
                v if v == VK_ESC.0 => SettingsKey::Escape,
                0x46 if ctrl => SettingsKey::Find, // Ctrl+F
                _ => return None,
            };
            let settings = s.settings.as_mut()?;
            // Mientras se escribe en el buscador, esas teclas son texto (WM_CHAR).
            if settings.wants_key(key) {
                return None;
            }
            if let Some(action) = settings.on_key(key, &s.cfg) {
                s.on_panel_action(action);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        _ => None,
    };
    match handled {
        Some(result) => result,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
