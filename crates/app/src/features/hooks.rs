//! Ganchos globales de teclado y ratón, en un hilo propio para que nunca
//! retrasen la entrada del sistema aunque la UI esté ocupada:
//!
//! - Bloq Mayús / Bloq Num → aviso en la isla.
//! - Esquinas activas: dejar el ratón en una esquina ejecuta su acción.
//! - Arrastres con el botón izquierdo → la isla se ofrece como estante.
//! - Expansión de texto: al escribir un atajo (`;fecha`) se cambia por su texto.
//! - Filtros de clics y de pulsaciones repetidas sin querer.
//! - Modo limpieza: se traga todo el teclado y el ratón.
//! - Acentos rápidos: mantener una letra y pulsar Espacio (o ← →).
//! - Ctrl dos veces seguidas: encontrar el ratón.
//! - Resaltar clics: dónde se pulsa y se suelta cada botón.
//! - Zonas: arrastrar una ventana (con o sin Mayús) y dónde se suelta.
//! - Vista previa: Espacio (o Ctrl+Espacio) sobre un archivo del Explorador.
//! - Alt + arrastrar: mover una ventana (botón derecho: cambiarla de tamaño).
//! - Alt + º: siguiente ventana de la misma app.
//! - Mantener Ctrl solo: chuleta de atajos.
//! - Botones laterales del ratón: hacen lo que se elija en vez de atrás y adelante.
//!
//! Los ganchos solo se instalan si alguna función los necesita.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use kyse_core::{ButtonAction, CopilotKey, Corner, CornerAction, HotCornersConfig, PeekKey, Snippet};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, SendInput, ToUnicodeEx, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CAPITAL, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_NEXT, VK_NUMLOCK, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetClassNameW, GetWindowRect, IsZoomed, SetWindowPos, ShowWindowAsync, WindowFromPoint,
    GA_ROOT, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, KillTimer,
    PostMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, GUITHREADINFO, GUI_INMOVESIZE,
    HHOOK, HWND_BROADCAST, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, SC_MONITORPOWER, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

/// Lo que los ganchos le cuentan al hilo principal.
#[derive(Debug, Clone)]
pub enum HookEvent {
    LockKey { caps: bool, on: bool },
    Drag(bool),
    /// En el modo limpieza se mantuvieron los dos Ctrl: salir.
    CleaningExit,
    /// Barra de acentos: variantes y la elegida (`None` = cerrarla).
    Accent(Option<(Vec<char>, usize)>),
    /// Ctrl dos veces seguidas.
    FindMouse,
    /// Resaltar clics: botón pulsado, movimiento con él pulsado y soltado.
    ClickDown { pt: POINT, right: bool },
    ClickMove(POINT),
    ClickUp,
    /// Se arrastra una ventana (y si Mayús está pulsada).
    ZoneDrag { pt: POINT, shift: bool },
    /// Se soltó la ventana arrastrada.
    ZoneDrop { pt: POINT, shift: bool },
    /// Vista previa del archivo seleccionado en el Explorador.
    Peek,
    /// Alt + º (con Mayús, hacia atrás).
    AppWindows { back: bool },
    /// Ctrl se mantiene solo (`true`) o se soltó.
    Sheet(bool),
    /// Se pulsó un botón lateral que tiene otra acción.
    Button(ButtonAction),
    /// Se pulsó la tecla Copilot, que tiene otra acción.
    Copilot(CopilotKey),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookConfig {
    pub lock_keys: bool,
    pub corners: Option<HotCornersConfig>,
    pub drags: bool,
    /// Atajos de texto (vacío = apagado).
    pub snippets: Vec<Snippet>,
    /// Ignorar un clic que llega a menos de estos ms del anterior.
    pub click_filter_ms: Option<u32>,
    /// Ignorar una tecla que se vuelve a pulsar a menos de estos ms.
    pub key_filter_ms: Option<u32>,
    /// Modo limpieza: ni teclado ni ratón llegan a nadie.
    pub cleaning: bool,
    pub quick_accent: bool,
    pub find_mouse: bool,
    pub highlight_clicks: bool,
    pub zones: bool,
    pub peek: Option<PeekKey>,
    pub alt_drag: bool,
    pub app_windows: bool,
    pub shortcut_sheet: bool,
    /// Qué hacen los botones laterales: atrás y adelante.
    pub side_buttons: [ButtonAction; 2],
    pub copilot: CopilotKey,
}

const WM_RECONFIGURE: u32 = WM_APP + 1;
/// Escribir el atajo de texto `wparam` (en el hilo de los ganchos, fuera del gancho).
const WM_EXPAND: u32 = WM_APP + 2;
/// Cambiar la letra recién escrita por el acento `wparam` (fuera del gancho).
const WM_ACCENT: u32 = WM_APP + 3;
/// Pulsar y soltar una tecla sin uso para que soltar Alt no abra el menú de la app.
const WM_MASK_ALT: u32 = WM_APP + 4;
/// La tecla Copilot bajó (`wparam` 1) o subió (0), fuera del gancho.
const WM_COPILOT: u32 = WM_APP + 5;
/// Lo que pulsa la tecla Copilot, con Mayús y Win izquierdos ya abajo.
const VK_COPILOT: u16 = 0x86; // F23
/// La tecla de debajo de Esc (º en español, ` en inglés), por su posición.
const SCAN_BELOW_ESC: u32 = 0x29;
/// Tecla virtual sin asignar.
const VK_UNASSIGNED: u16 = 0xE8;
/// Mantener Ctrl este tiempo, sin tocar nada más, enseña la chuleta.
const SHEET_HOLD_MS: u128 = 900;
/// Como mucho un movimiento de Alt + arrastrar cada tanto.
const ALT_DRAG_MS: u128 = 8;
/// Tamaño mínimo al cambiar el tamaño con Alt + botón derecho.
const MIN_W: i32 = 200;
const MIN_H: i32 = 120;
/// La barra de acentos sale si la letra lleva al menos esto pulsada
/// (al escribir deprisa, letra y Espacio se solapan menos).
const ACCENT_HOLD_MS: u128 = 300;
/// Ctrl dos veces: cada pulsación corta y las dos seguidas.
const CTRL_TAP_MS: u128 = 300;
const CTRL_GAP_MS: u128 = 400;
/// Como mucho un movimiento del resaltado cada tanto.
const CLICK_MOVE_MS: u128 = 12;
/// Lo que recuerda la expansión de texto.
const TYPED_MAX: usize = 48;
/// Mantener los dos Ctrl este tiempo sale del modo limpieza.
const CLEANING_EXIT_MS: u128 = 1500;
const LLMHF_INJECTED: u32 = 1;
/// A partir de esta distancia, un clic sostenido es un arrastre.
const DRAG_PX: i32 = 20;
/// Hay que alejarse esto de la esquina para que vuelva a funcionar.
const CORNER_RESET_PX: i32 = 24;

pub struct Hooks {
    thread_id: u32,
    config: Arc<Mutex<HookConfig>>,
    current: HookConfig,
}

impl Hooks {
    /// `wake` es el mensaje de hilo que despierta el bucle principal.
    pub fn spawn(events: Sender<HookEvent>, main_thread: u32, wake: u32) -> Option<Self> {
        let config = Arc::new(Mutex::new(HookConfig::default()));
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = config.clone();
        let spawned = std::thread::Builder::new().name("hooks".into()).spawn(move || {
            let _ = tx.send(unsafe { GetCurrentThreadId() });
            run(shared, events, main_thread, wake);
        });
        if let Err(err) = spawned {
            tracing::warn!("no pude lanzar el hilo de ganchos: {err}");
            return None;
        }
        let thread_id = rx.recv().ok()?;
        Some(Self { thread_id, config, current: HookConfig::default() })
    }

    pub fn configure(&mut self, cfg: HookConfig) {
        if cfg == self.current {
            return;
        }
        *self.config.lock().unwrap() = cfg.clone();
        self.current = cfg;
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_RECONFIGURE, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------------------
// Hilo de los ganchos

struct HookState {
    cfg: HookConfig,
    events: Sender<HookEvent>,
    main_thread: u32,
    wake: u32,
    caps_on: bool,
    num_on: bool,
    caps_down: bool,
    num_down: bool,
    /// Botón izquierdo pulsado en este punto.
    down_at: Option<POINT>,
    dragging: bool,
    /// Esquina en la que está el ratón, desde cuándo, y si ya actuó.
    corner: Option<(Corner, POINT, Instant, bool)>,
    timer: usize,
    /// Lo último que se escribió (para la expansión de texto).
    typed: String,
    /// Filtro de pulsaciones, por tecla: abajo ahora, última vez que se soltó
    /// y si su bajada se ignoró (entonces se ignora también la subida).
    key_down: [bool; 256],
    key_up_at: [Option<Instant>; 256],
    key_swallowed: [bool; 256],
    /// Filtro de clics: botón izquierdo y derecho.
    button_up_at: [Option<Instant>; 2],
    button_swallowed: [bool; 2],
    /// Botones laterales: se tragó la bajada (también la subida).
    side_swallowed: [bool; 2],
    /// Tecla Copilot: se tragó la bajada (también la subida), y si se pulsó
    /// Ctrl derecho en su lugar.
    copilot_down: bool,
    copilot_ctrl: bool,
    /// Modo limpieza: desde cuándo están los dos Ctrl abajo.
    both_ctrl_since: Option<Instant>,
    cleaning_exit_sent: bool,
    /// Acentos: letra que se mantiene (tecla, carácter, desde cuándo) y barra abierta.
    accent_held: Option<(u16, char, Instant)>,
    accent_open: Option<(Vec<char>, usize)>,
    /// Veces que la letra mantenida ya se escribió (al repetirse la tecla).
    accent_typed: usize,
    /// Ctrl dos veces: abajo ahora, desde cuándo, sin otra tecla en medio, última pulsación.
    ctrl_held: bool,
    ctrl_down_at: Option<Instant>,
    ctrl_alone: bool,
    ctrl_last_tap: Option<Instant>,
    /// Resaltar clics: botones abajo y último movimiento enviado.
    buttons_down: u8,
    click_move_at: Option<Instant>,
    /// Zonas: se está arrastrando una ventana; último envío (Mayús y cuándo).
    zone_active: bool,
    zone_sent: Option<(bool, Instant)>,
    /// Vista previa: Espacio tragado (su subida también) y última letra escrita.
    peek_swallowed: bool,
    peek_typed_at: Option<Instant>,
    /// Alt + arrastrar en marcha.
    alt_drag: Option<AltDrag>,
    /// Alt + º: se tragó la bajada (también la subida).
    app_key_swallowed: bool,
    /// Chuleta: Ctrl abajo solo desde, ya enseñada, o estropeada por otra tecla.
    sheet_since: Option<Instant>,
    sheet_shown: bool,
    sheet_spoiled: bool,
}

#[derive(Clone, Copy)]
struct AltDrag {
    hwnd: HWND,
    resize: bool,
    start: POINT,
    rect: RECT,
    /// Bordes que se mueven al cambiar el tamaño: -1 izquierda/arriba, 1 derecha/abajo.
    edges: (i32, i32),
    last: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut HookState) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

impl HookState {
    fn new(events: Sender<HookEvent>, main_thread: u32, wake: u32) -> Self {
        let toggled = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) } & 1 != 0;
        Self {
            cfg: HookConfig::default(),
            events,
            main_thread,
            wake,
            caps_on: toggled(VK_CAPITAL),
            num_on: toggled(VK_NUMLOCK),
            caps_down: false,
            num_down: false,
            down_at: None,
            dragging: false,
            corner: None,
            timer: 0,
            typed: String::new(),
            key_down: [false; 256],
            key_up_at: [None; 256],
            key_swallowed: [false; 256],
            button_up_at: [None; 2],
            button_swallowed: [false; 2],
            side_swallowed: [false; 2],
            copilot_down: false,
            copilot_ctrl: false,
            both_ctrl_since: None,
            cleaning_exit_sent: false,
            accent_held: None,
            accent_open: None,
            accent_typed: 0,
            ctrl_held: false,
            ctrl_down_at: None,
            ctrl_alone: false,
            ctrl_last_tap: None,
            buttons_down: 0,
            click_move_at: None,
            zone_active: false,
            zone_sent: None,
            peek_swallowed: false,
            peek_typed_at: None,
            alt_drag: None,
            app_key_swallowed: false,
            sheet_since: None,
            sheet_shown: false,
            sheet_spoiled: false,
        }
    }

    fn send(&self, event: HookEvent) {
        if self.events.send(event).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.main_thread, self.wake, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn run(shared: Arc<Mutex<HookConfig>>, events: Sender<HookEvent>, main_thread: u32, wake: u32) {
    let toggled = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) } & 1 != 0;
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(HookState::new(events, main_thread, wake));
    });
    let mut keyboard: Option<HHOOK> = None;
    let mut mouse: Option<HHOOK> = None;
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                WM_RECONFIGURE => {
                    let cfg = shared.lock().unwrap().clone();
                    let want_keyboard = cfg.lock_keys
                        || !cfg.snippets.is_empty()
                        || cfg.key_filter_ms.is_some()
                        || cfg.cleaning
                        || cfg.quick_accent
                        || cfg.find_mouse
                        || cfg.peek.is_some()
                        || cfg.app_windows
                        || cfg.shortcut_sheet
                        || cfg.copilot != CopilotKey::Normal;
                    let want_mouse = cfg.drags
                        || cfg.corners.is_some()
                        || cfg.click_filter_ms.is_some()
                        || cfg.cleaning
                        || cfg.highlight_clicks
                        || cfg.find_mouse
                        || cfg.zones
                        || cfg.alt_drag
                        || cfg.shortcut_sheet
                        || cfg.side_buttons != [ButtonAction::Normal; 2];
                    with(|s| {
                        if cfg.cleaning && !s.cfg.cleaning {
                            s.both_ctrl_since = None;
                            s.cleaning_exit_sent = false;
                        }
                        s.typed.clear();
                        if s.accent_open.take().is_some() {
                            s.send(HookEvent::Accent(None));
                        }
                        s.accent_held = None;
                        s.buttons_down = 0;
                        s.alt_drag = None;
                        if s.sheet_shown && !cfg.shortcut_sheet {
                            s.sheet_shown = false;
                            s.send(HookEvent::Sheet(false));
                        }
                        // Al volver a activar, partir del estado real de las teclas.
                        if want_keyboard && !s.cfg.lock_keys {
                            s.caps_on = toggled(VK_CAPITAL);
                            s.num_on = toggled(VK_NUMLOCK);
                        }
                        // Si se cambió con la tecla abajo, que no se quede pulsada.
                        if s.copilot_down {
                            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_COPILOT, WPARAM(0), LPARAM(0));
                        }
                        s.cfg = cfg;
                    });
                    keyboard = set_hook(keyboard, want_keyboard, WH_KEYBOARD_LL, keyboard_proc);
                    mouse = set_hook(mouse, want_mouse, WH_MOUSE_LL, mouse_proc);
                }
                WM_TIMER if msg.hwnd.is_invalid() => on_corner_timer(msg.wParam.0),
                WM_MASK_ALT => {
                    let inputs = [key(VIRTUAL_KEY(VK_UNASSIGNED), false), key(VIRTUAL_KEY(VK_UNASSIGNED), true)];
                    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                }
                WM_COPILOT => copilot(msg.wParam.0 != 0),
                WM_ACCENT => {
                    if let Some(c) = char::from_u32(msg.wParam.0 as u32) {
                        type_accent(c, msg.lParam.0 as usize);
                    }
                }
                WM_EXPAND => {
                    let snippet = with(|s| s.cfg.snippets.get(msg.wParam.0).cloned()).flatten();
                    if let Some(snippet) = snippet {
                        expand(&snippet);
                    }
                }
                _ => {}
            }
        }
        for hook in [keyboard, mouse].into_iter().flatten() {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

unsafe fn set_hook(
    current: Option<HHOOK>,
    want: bool,
    kind: windows::Win32::UI::WindowsAndMessaging::WINDOWS_HOOK_ID,
    proc: HookProc,
) -> Option<HHOOK> {
    match (current, want) {
        (Some(hook), false) => {
            let _ = UnhookWindowsHookEx(hook);
            None
        }
        (None, true) => match SetWindowsHookExW(kind, Some(proc), HINSTANCE::default(), 0) {
            Ok(hook) => Some(hook),
            Err(err) => {
                tracing::warn!("no pude instalar el gancho {kind:?}: {err}");
                None
            }
        },
        (current, _) => current,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode as u16;
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
        let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
        if with(|s| s.cfg.cleaning).unwrap_or(false) {
            with(|s| cleaning_key(s, vk, down, up));
            return LRESULT(1);
        }
        if !injected && with(|s| filter_key(s, vk, down, up)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected {
            if with(|s| copilot_key(s, vk, down, up, || key_held(VK_LWIN) && key_held(VK_SHIFT))).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| quick_accent(s, vk, info.scanCode, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| peek_key(s, vk, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| app_windows_key(s, info.scanCode, info.flags.0, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            with(|s| track_ctrl_taps(s, vk, down, up));
            with(|s| track_sheet(s, vk, down, up));
        }
        if down && !injected {
            with(|s| track_typing(s, vk, info.scanCode));
        }
        if vk == VK_CAPITAL.0 || vk == VK_NUMLOCK.0 {
            with(|s| {
                let caps = vk == VK_CAPITAL.0;
                let (held, on) = if caps { (&mut s.caps_down, &mut s.caps_on) } else { (&mut s.num_down, &mut s.num_on) };
                if down && !*held {
                    // El gancho llega antes de que Windows cambie el estado.
                    *held = true;
                    *on = !*on;
                    let on = *on;
                    // El gancho también está puesto por otras funciones: con el
                    // aviso apagado solo se lleva la cuenta.
                    if s.cfg.lock_keys {
                        s.send(HookEvent::LockKey { caps, on });
                    }
                } else if up {
                    *held = false;
                }
            });
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let pt = info.pt;
        let message = wparam.0 as u32;
        if with(|s| s.cfg.cleaning).unwrap_or(false) {
            return LRESULT(1);
        }
        let injected = info.flags & LLMHF_INJECTED != 0;
        if !injected && with(|s| filter_click(s, message)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected && with(|s| alt_drag(s, message, pt)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected && matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP) && with(|s| side_button(s, message == WM_XBUTTONDOWN, info.mouseData)).unwrap_or(false) {
            return LRESULT(1);
        }
        if matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            // Un clic lleva el cursor a otro sitio: lo escrito ya no es un atajo.
            with(|s| {
                s.typed.clear();
                // Ctrl+clic no es "Ctrl dos veces" ni la chuleta.
                s.ctrl_alone = false;
                s.ctrl_last_tap = None;
                spoil_sheet(s);
            });
        }
        with(|s| highlight(s, message, pt));
        with(|s| match message {
            WM_LBUTTONDOWN => {
                s.down_at = Some(pt);
                s.corner = None;
            }
            WM_LBUTTONUP => {
                s.down_at = None;
                if std::mem::take(&mut s.zone_active) {
                    s.zone_sent = None;
                    s.send(HookEvent::ZoneDrop { pt, shift: key_held(VK_SHIFT) });
                }
                if s.dragging {
                    s.dragging = false;
                    s.send(HookEvent::Drag(false));
                }
            }
            WM_MOUSEMOVE => {
                if let Some(start) = s.down_at {
                    let far = (pt.x - start.x).abs().max((pt.y - start.y).abs()) > DRAG_PX;
                    if s.cfg.drags && !s.dragging && far && !moving_a_window() {
                        s.dragging = true;
                        s.send(HookEvent::Drag(true));
                    }
                    if s.cfg.zones && !s.zone_active && far && moving_a_window() {
                        s.zone_active = true;
                    }
                    if s.zone_active {
                        // Como mucho ~60 veces por segundo, o al pulsar/soltar Mayús.
                        let shift = key_held(VK_SHIFT);
                        let due = s.zone_sent.is_none_or(|(was, at)| was != shift || at.elapsed().as_millis() >= 16);
                        if due {
                            s.zone_sent = Some((shift, Instant::now()));
                            s.send(HookEvent::ZoneDrag { pt, shift });
                        }
                    }
                } else if let Some(corners) = &s.cfg.corners {
                    track_corner(s, corners.clone(), pt);
                }
            }
            _ => {}
        });
    }
    CallNextHookEx(None, code, wparam, lparam)
}

// ---------------------------------------------------------------------------
// Filtros

/// Pulsación de tecla demasiado pegada a la anterior: `true` = ignorarla.
fn filter_key(s: &mut HookState, vk: u16, down: bool, up: bool) -> bool {
    let Some(ms) = s.cfg.key_filter_ms else { return false };
    let i = (vk as usize).min(255);
    if down {
        // Las repeticiones de una tecla mantenida no tienen subida en medio.
        let fresh = !s.key_down[i];
        let bounce = s.key_up_at[i].is_some_and(|t| t.elapsed().as_millis() < ms as u128);
        if fresh && bounce {
            s.key_swallowed[i] = true;
            return true;
        }
        s.key_down[i] = true;
    } else if up {
        // Si la bajada se ignoró y nada pasó después, la subida también.
        let swallow = s.key_swallowed[i] && !s.key_down[i];
        s.key_swallowed[i] = false;
        s.key_down[i] = false;
        if swallow {
            return true;
        }
        s.key_up_at[i] = Some(Instant::now());
    }
    false
}

/// Clic fantasma (botón gastado): `true` = ignorarlo.
fn filter_click(s: &mut HookState, message: u32) -> bool {
    let Some(ms) = s.cfg.click_filter_ms else { return false };
    let (button, down) = match message {
        WM_LBUTTONDOWN => (0, true),
        WM_LBUTTONUP => (0, false),
        WM_RBUTTONDOWN => (1, true),
        WM_RBUTTONUP => (1, false),
        _ => return false,
    };
    if down {
        if s.button_up_at[button].is_some_and(|t| t.elapsed().as_millis() < ms as u128) {
            s.button_swallowed[button] = true;
            return true;
        }
    } else {
        if std::mem::take(&mut s.button_swallowed[button]) {
            return true;
        }
        s.button_up_at[button] = Some(Instant::now());
    }
    false
}

/// Botón lateral con otra acción: `true` = que no llegue a nadie. En un juego
/// a pantalla completa hacen lo de siempre.
fn side_button(s: &mut HookState, down: bool, data: u32) -> bool {
    let button = match data >> 16 {
        1 => 0,
        2 => 1,
        _ => return false,
    };
    if !down {
        return std::mem::take(&mut s.side_swallowed[button]);
    }
    let action = s.cfg.side_buttons[button];
    if action == ButtonAction::Normal || fullscreen_app() {
        return false;
    }
    s.side_swallowed[button] = true;
    s.send(HookEvent::Button(action));
    true
}

/// Tecla Copilot con otra acción: `true` = que no llegue a nadie.
fn copilot_key(s: &mut HookState, vk: u16, down: bool, up: bool, chord: impl Fn() -> bool) -> bool {
    if vk != VK_COPILOT {
        return false;
    }
    if up {
        let swallow = std::mem::take(&mut s.copilot_down);
        if swallow {
            post_self(WM_COPILOT, 0);
        }
        return swallow;
    }
    if !down || s.cfg.copilot == CopilotKey::Normal {
        return false;
    }
    // Mantenida, se repite: cuenta una vez.
    if !s.copilot_down {
        if !chord() {
            return false;
        }
        s.copilot_down = true;
        post_self(WM_COPILOT, 1);
    }
    true
}

fn post_self(message: u32, wparam: usize) {
    unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(wparam), LPARAM(0));
    }
}

/// Lo que hay que hacer al bajar o subir la tecla Copilot. Al bajar se sueltan
/// el Mayús y el Win que ella misma pulsó, para que no se mezclen con la
/// acción; la tecla sin uso evita que soltar Win abra el menú Inicio.
fn copilot(down: bool) {
    let send = |inputs: &[INPUT]| unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    };
    let far = |vk, up| {
        // Ctrl derecho y la tecla de menú son «extendidas».
        let mut input = key(vk, up);
        unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        input
    };
    let Some((action, ctrl)) = with(|s| {
        let ctrl = std::mem::replace(&mut s.copilot_ctrl, down && s.cfg.copilot == CopilotKey::RightCtrl);
        (s.cfg.copilot, ctrl)
    }) else {
        return;
    };
    if !down {
        if ctrl {
            send(&[far(VK_RCONTROL, true)]);
        }
        return;
    }
    let unused = VIRTUAL_KEY(VK_UNASSIGNED);
    send(&[key(unused, false), key(unused, true), key(VK_LSHIFT, true), far(VK_LWIN, true)]);
    match action {
        CopilotKey::Normal | CopilotKey::Nothing => {}
        CopilotKey::RightCtrl => send(&[far(VK_RCONTROL, false)]),
        CopilotKey::ContextMenu => send(&[far(VK_APPS, false), far(VK_APPS, true)]),
        action => {
            with(|s| s.send(HookEvent::Copilot(action)));
        }
    }
}

/// Modo limpieza: solo se mira si están los dos Ctrl abajo un rato.
fn cleaning_key(s: &mut HookState, vk: u16, down: bool, up: bool) {
    if vk != VK_LCONTROL.0 && vk != VK_RCONTROL.0 {
        return;
    }
    let both = unsafe { GetAsyncKeyState(VK_LCONTROL.0 as i32) < 0 && GetAsyncKeyState(VK_RCONTROL.0 as i32) < 0 };
    // El gancho va antes que el estado: la tecla de este evento aún no cuenta.
    let both = both || (down && unsafe {
        let other = if vk == VK_LCONTROL.0 { VK_RCONTROL } else { VK_LCONTROL };
        GetAsyncKeyState(other.0 as i32) < 0
    });
    if up || !both {
        s.both_ctrl_since = None;
        return;
    }
    let since = *s.both_ctrl_since.get_or_insert_with(Instant::now);
    if since.elapsed().as_millis() >= CLEANING_EXIT_MS && !s.cleaning_exit_sent {
        s.cleaning_exit_sent = true;
        s.send(HookEvent::CleaningExit);
    }
}

// ---------------------------------------------------------------------------
// Acentos rápidos

/// Variantes de un carácter (en mayúscula si la letra lo está).
pub fn accents(c: char) -> Vec<char> {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let set = match lower {
        'a' => "áàâäãåæ",
        'e' => "éèêë€",
        'i' => "íìîï",
        'o' => "óòôöõøœ",
        'u' => "úùûü",
        'n' => "ñ",
        'c' => "ç",
        's' => "ßš",
        'y' => "ýÿ",
        'z' => "ž",
        '?' => "¿",
        '!' => "¡",
        '$' => "€£¥¢",
        '-' => "–—",
        '.' => "…",
        '<' => "«",
        '>' => "»",
        _ => "",
    };
    if c.is_uppercase() {
        // Solo las que tienen una mayúscula de un carácter (ß no).
        set.chars()
            .filter_map(|a| {
                let mut up = a.to_uppercase();
                let first = up.next()?;
                up.next().is_none().then_some(first)
            })
            .collect()
    } else {
        set.chars().collect()
    }
}

fn is_modifier(vk: u16) -> bool {
    [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| k.0 == vk)
}

/// Mantener una letra y pulsar Espacio, ← o →: elegir su acento. `true` = tragarse la tecla.
fn quick_accent(s: &mut HookState, vk: u16, scan: u32, down: bool, up: bool) -> bool {
    if !s.cfg.quick_accent {
        return false;
    }
    let Some((held, base, since)) = s.accent_held else {
        if down && !is_modifier(vk) {
            if let Some(c) = key_char(vk, scan).filter(|c| !accents(*c).is_empty()) {
                s.accent_held = Some((vk, c, Instant::now()));
                s.accent_typed = 1;
            }
        }
        return false;
    };
    if vk == held {
        if up {
            s.accent_held = None;
            if let Some((choices, i)) = s.accent_open.take() {
                s.send(HookEvent::Accent(None));
                s.typed.clear();
                unsafe {
                    let _ = PostThreadMessageW(GetCurrentThreadId(), WM_ACCENT, WPARAM(choices[i] as usize), LPARAM(s.accent_typed as isize));
                }
            }
            return false;
        }
        // Con la barra abierta, las repeticiones de la letra no escriben.
        if down && s.accent_open.is_none() {
            s.accent_typed += 1;
        }
        return down && s.accent_open.is_some();
    }
    let key = VIRTUAL_KEY(vk);
    if key == VK_SPACE || key == VK_LEFT || key == VK_RIGHT {
        if !down {
            return s.accent_open.is_some();
        }
        let back = key == VK_LEFT;
        match s.accent_open.as_mut() {
            Some((choices, i)) => {
                let n = choices.len();
                *i = if back { (*i + n - 1) % n } else { (*i + 1) % n };
            }
            // Letra y Espacio casi a la vez es escribir deprisa; en juegos, moverse y saltar.
            None if since.elapsed().as_millis() >= ACCENT_HOLD_MS && !fullscreen_app() => {
                let choices = accents(base);
                let i = if back { choices.len() - 1 } else { 0 };
                s.accent_open = Some((choices, i));
            }
            None => return false,
        }
        s.send(HookEvent::Accent(s.accent_open.clone()));
        return true;
    }
    if down && !is_modifier(vk) {
        let open = s.accent_open.take().is_some();
        if open {
            s.send(HookEvent::Accent(None));
        }
        s.accent_held = None;
        // Esc solo cierra la barra.
        return open && key == VK_ESCAPE;
    }
    false
}

/// Borra la letra escrita (y sus repeticiones) y escribe el acento elegido.
fn type_accent(c: char, typed: usize) {
    let mut inputs: Vec<INPUT> = (0..typed.max(1)).flat_map(|_| [key(VK_BACK, false), key(VK_BACK, true)]).collect();
    let mut buf = [0u16; 2];
    for unit in c.encode_utf16(&mut buf).iter() {
        for up in [false, true] {
            let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: *unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
            });
        }
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------------------
// Encontrar el ratón y resaltar clics

/// Dos pulsaciones cortas de Ctrl, solas y seguidas.
fn track_ctrl_taps(s: &mut HookState, vk: u16, down: bool, up: bool) {
    if !s.cfg.find_mouse {
        return;
    }
    let ctrl = vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == VK_CONTROL.0;
    if !ctrl {
        if down {
            s.ctrl_alone = false;
            s.ctrl_last_tap = None;
        }
        return;
    }
    if down && !s.ctrl_held {
        s.ctrl_held = true;
        s.ctrl_down_at = Some(Instant::now());
        s.ctrl_alone = true;
    } else if up {
        s.ctrl_held = false;
        let short = s.ctrl_down_at.is_some_and(|t| t.elapsed().as_millis() < CTRL_TAP_MS);
        if s.ctrl_alone && short {
            if s.ctrl_last_tap.is_some_and(|t| t.elapsed().as_millis() < CTRL_GAP_MS) {
                s.ctrl_last_tap = None;
                s.send(HookEvent::FindMouse);
            } else {
                s.ctrl_last_tap = Some(Instant::now());
            }
        } else {
            s.ctrl_last_tap = None;
        }
    }
}

fn highlight(s: &mut HookState, message: u32, pt: POINT) {
    if !s.cfg.highlight_clicks {
        return;
    }
    match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            s.buttons_down = s.buttons_down.saturating_add(1);
            s.send(HookEvent::ClickDown { pt, right: message == WM_RBUTTONDOWN });
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            s.buttons_down = s.buttons_down.saturating_sub(1);
            if s.buttons_down == 0 {
                s.send(HookEvent::ClickUp);
            }
        }
        WM_MOUSEMOVE if s.buttons_down > 0 && s.click_move_at.is_none_or(|t| t.elapsed().as_millis() >= CLICK_MOVE_MS) => {
            s.click_move_at = Some(Instant::now());
            s.send(HookEvent::ClickMove(pt));
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Expansión de texto

fn track_typing(s: &mut HookState, vk: u16, scan: u32) {
    if s.cfg.snippets.is_empty() {
        return;
    }
    let key = VIRTUAL_KEY(vk);
    if key == VK_BACK {
        s.typed.pop();
        return;
    }
    let pressed = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) < 0 };
    let resets = [VK_RETURN, VK_TAB, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_DELETE];
    // Ctrl+algo o Alt+algo es un atajo, no texto (AltGr sí escribe: Ctrl+Alt a la vez).
    let ctrl = pressed(VK_CONTROL);
    let alt = pressed(VK_MENU);
    if resets.contains(&key) || (ctrl != alt) {
        s.typed.clear();
        return;
    }
    let Some(c) = key_char(vk, scan) else { return };
    s.typed.push(c);
    if s.typed.chars().count() > TYPED_MAX {
        let cut = s.typed.char_indices().nth(s.typed.chars().count() - TYPED_MAX).map(|(i, _)| i).unwrap_or(0);
        s.typed.drain(..cut);
    }
    if let Some(i) = s.cfg.snippets.iter().position(|sn| !sn.trigger.is_empty() && s.typed.ends_with(&sn.trigger)) {
        s.typed.clear();
        unsafe {
            // Se escribe fuera del gancho, cuando la última tecla ya llegó a su ventana.
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_EXPAND, WPARAM(i), LPARAM(0));
        }
    }
}

/// El carácter que escribe esta tecla con la distribución de la ventana activa.
fn key_char(vk: u16, scan: u32) -> Option<char> {
    unsafe {
        let mut state = [0u8; 256];
        for k in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU] {
            if GetAsyncKeyState(k.0 as i32) < 0 {
                state[k.0 as usize] = 0x80;
            }
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
            state[VK_CAPITAL.0 as usize] = 1;
        }
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        let mut buf = [0u16; 4];
        // Bandera 4: no tocar el estado del teclado (no rompe las teclas muertas).
        let n = ToUnicodeEx(vk as u32, scan, &state, &mut buf, 4, layout);
        if n != 1 {
            return None;
        }
        char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
    }
}

/// El texto de un atajo, con la fecha y la hora puestas.
fn snippet_text(text: &str) -> String {
    let (date, time) = (crate::platform::local_date(), crate::platform::local_time());
    text.replace("{fecha}", &date).replace("{date}", &date).replace("{hora}", &time).replace("{time}", &time)
}

/// Borra el atajo y escribe su texto.
fn expand(snippet: &Snippet) {
    let text = snippet_text(&snippet.text);
    let mut inputs = Vec::new();
    for _ in 0..snippet.trigger.chars().count() {
        inputs.push(key(VK_BACK, false));
        inputs.push(key(VK_BACK, true));
    }
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        if unit == '\n' as u16 {
            inputs.push(key(VK_RETURN, false));
            inputs.push(key(VK_RETURN, true));
            continue;
        }
        for up in [false, true] {
            let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
            });
        }
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn key_held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Vista previa: Espacio (o Ctrl+Espacio) con un archivo del Explorador
/// enfocado. `true` = tragarse la tecla.
fn peek_key(s: &mut HookState, vk: u16, down: bool, up: bool) -> bool {
    let Some(key) = s.cfg.peek else { return false };
    if vk != VK_SPACE.0 {
        // Escribir para saltar a un archivo ("mi archivo"): el espacio es parte del nombre.
        let typing = (0x30..=0x5A).contains(&vk) || (0xBA..=0xE2).contains(&vk);
        if down && typing && !key_held(VK_CONTROL) {
            s.peek_typed_at = Some(Instant::now());
        }
        return false;
    }
    if up {
        return std::mem::take(&mut s.peek_swallowed);
    }
    if !down {
        return false;
    }
    if s.peek_swallowed {
        return true; // repetición de la tecla mantenida
    }
    let ctrl = key_held(VK_CONTROL);
    let others = key_held(VK_SHIFT) || key_held(VK_MENU) || key_held(VK_LWIN) || key_held(VK_RWIN);
    let wanted = match key {
        PeekKey::Space => !ctrl && s.peek_typed_at.is_none_or(|t| t.elapsed().as_millis() > 1000),
        PeekKey::CtrlSpace => ctrl,
    };
    if others || !wanted || !explorer_items_focused() {
        return false;
    }
    s.peek_swallowed = true;
    s.send(HookEvent::Peek);
    true
}

/// La lista de archivos del Explorador (o del escritorio) tiene el foco, no
/// un campo de texto como el de renombrar o la barra de direcciones.
fn explorer_items_focused() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    unsafe fn class(hwnd: windows::Win32::Foundation::HWND) -> String {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
    unsafe {
        let fg = GetForegroundWindow();
        if !matches!(class(fg).as_str(), "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW") {
            return false;
        }
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(thread, &mut info).is_err() || info.hwndFocus.is_invalid() {
            return false;
        }
        matches!(class(info.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32")
    }
}

/// Arrastrar una ventana por su título no es un arrastre de archivos.
fn moving_a_window() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).is_ok() && info.flags.contains(GUI_INMOVESIZE)
    }
}

fn corner_at(pt: POINT) -> Option<(Corner, POINT)> {
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let m = info.rcMonitor;
        let (left, right) = (pt.x <= m.left, pt.x >= m.right - 1);
        let (top, bottom) = (pt.y <= m.top, pt.y >= m.bottom - 1);
        let (corner, at) = match (left, right, top, bottom) {
            (true, _, true, _) => (Corner::TopLeft, POINT { x: m.left, y: m.top }),
            (_, true, true, _) => (Corner::TopRight, POINT { x: m.right - 1, y: m.top }),
            (true, _, _, true) => (Corner::BottomLeft, POINT { x: m.left, y: m.bottom - 1 }),
            (_, true, _, true) => (Corner::BottomRight, POINT { x: m.right - 1, y: m.bottom - 1 }),
            _ => return None,
        };
        Some((corner, at))
    }
}

fn track_corner(s: &mut HookState, corners: HotCornersConfig, pt: POINT) {
    if let Some((_, at, _, _)) = s.corner {
        // Sigue cerca de la esquina: no se rearma hasta alejarse.
        if (pt.x - at.x).abs() < CORNER_RESET_PX && (pt.y - at.y).abs() < CORNER_RESET_PX {
            return;
        }
        s.corner = None;
        unsafe {
            let _ = KillTimer(None, s.timer);
        }
        return;
    }
    let Some((corner, at)) = corner_at(pt) else { return };
    if corners.get(corner) == CornerAction::None {
        return;
    }
    s.corner = Some((corner, at, Instant::now(), false));
    s.timer = unsafe { SetTimer(None, 0, corners.delay_ms.max(50), None) };
}

fn on_corner_timer(id: usize) {
    let action = with(|s| {
        unsafe {
            let _ = KillTimer(None, id);
        }
        // Uno viejo (se salió de la esquina con un clic y se volvió): solo se para.
        if id != s.timer {
            return None;
        }
        let corners = s.cfg.corners.clone()?;
        let (corner, _, _, fired) = s.corner.as_mut()?;
        if *fired || s.down_at.is_some() {
            return None;
        }
        *fired = true;
        Some(corners.get(*corner))
    })
    .flatten();
    if let Some(action) = action {
        if !fullscreen_app() {
            run_corner_action(action);
        }
    }
}

// ---------------------------------------------------------------------------
// Ventanas: Alt + arrastrar y Alt + º

/// Alt (sin Ctrl ni Win) pulsado.
fn alt_only() -> bool {
    key_held(VK_MENU) && !key_held(VK_CONTROL) && !key_held(VK_LWIN) && !key_held(VK_RWIN)
}

/// Alt + botón empieza a mover (izquierdo) o a cambiar el tamaño (derecho)
/// la ventana de debajo; el movimiento la sigue. `true` = tragarse el evento.
fn alt_drag(s: &mut HookState, message: u32, pt: POINT) -> bool {
    if !s.cfg.alt_drag {
        return false;
    }
    match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if s.alt_drag.is_none() && alt_only() => {
            let Some(drag) = start_alt_drag(pt, message == WM_RBUTTONDOWN) else { return false };
            s.alt_drag = Some(drag);
            unsafe {
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_MASK_ALT, WPARAM(0), LPARAM(0));
            }
            true
        }
        WM_MOUSEMOVE => {
            if let Some(drag) = &mut s.alt_drag {
                if drag.last.is_none_or(|t| t.elapsed().as_millis() >= ALT_DRAG_MS) {
                    drag.last = Some(Instant::now());
                    follow(drag, pt);
                }
            }
            false
        }
        WM_LBUTTONUP | WM_RBUTTONUP => match s.alt_drag {
            Some(drag) if drag.resize == (message == WM_RBUTTONUP) => {
                follow(&drag, pt);
                s.alt_drag = None;
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn start_alt_drag(pt: POINT, resize: bool) -> Option<AltDrag> {
    unsafe {
        if fullscreen_app() {
            return None;
        }
        let hwnd = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        if hwnd.is_invalid() || is_shell_window(hwnd) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        if IsZoomed(hwnd).as_bool() {
            if resize {
                return None;
            }
            // Una ventana maximizada se restaura bajo el puntero, en la misma
            // proporción horizontal en la que se agarró.
            let mut p = windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT {
                length: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            windows::Win32::UI::WindowsAndMessaging::GetWindowPlacement(hwnd, &mut p).ok()?;
            let normal = p.rcNormalPosition;
            let (w, h) = (normal.right - normal.left, normal.bottom - normal.top);
            let frac = (pt.x - rect.left) as f32 / (rect.right - rect.left).max(1) as f32;
            let left = pt.x - (w as f32 * frac) as i32;
            let top = pt.y - 16;
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            rect = RECT { left, top, right: left + w, bottom: top + h };
            let _ = SetWindowPos(hwnd, None, left, top, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        let third = |v: i32, a: i32, b: i32| {
            let f = (v - a) as f32 / (b - a).max(1) as f32;
            if f < 1.0 / 3.0 {
                -1
            } else if f > 2.0 / 3.0 {
                1
            } else {
                0
            }
        };
        let mut edges = (third(pt.x, rect.left, rect.right), third(pt.y, rect.top, rect.bottom));
        if edges == (0, 0) {
            edges = (1, 1);
        }
        Some(AltDrag { hwnd, resize, start: pt, rect, edges, last: None })
    }
}

/// Nuevo rectángulo de la ventana según cuánto se movió el puntero.
fn dragged_rect(drag: &AltDrag, pt: POINT) -> RECT {
    let (dx, dy) = (pt.x - drag.start.x, pt.y - drag.start.y);
    let r = drag.rect;
    if !drag.resize {
        return RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
    }
    let mut out = r;
    match drag.edges.0 {
        -1 => out.left = (r.left + dx).min(r.right - MIN_W),
        1 => out.right = (r.right + dx).max(r.left + MIN_W),
        _ => {}
    }
    match drag.edges.1 {
        -1 => out.top = (r.top + dy).min(r.bottom - MIN_H),
        1 => out.bottom = (r.bottom + dy).max(r.top + MIN_H),
        _ => {}
    }
    out
}

fn follow(drag: &AltDrag, pt: POINT) {
    let r = dragged_rect(drag, pt);
    // Asíncrono: el gancho nunca espera a la ventana de otra app.
    let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    if !drag.resize {
        flags |= SWP_NOSIZE;
    }
    unsafe {
        let _ = SetWindowPos(drag.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    }
}

/// El escritorio y la barra de tareas no se mueven.
fn is_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Alt + º: avisa y se traga la tecla. `true` = tragarse el evento.
fn app_windows_key(s: &mut HookState, scan: u32, flags: u32, down: bool, up: bool) -> bool {
    const LLKHF_EXTENDED: u32 = 0x01;
    if !s.cfg.app_windows || scan != SCAN_BELOW_ESC || flags & LLKHF_EXTENDED != 0 {
        return false;
    }
    if up && std::mem::take(&mut s.app_key_swallowed) {
        return true;
    }
    if down && alt_only() {
        s.app_key_swallowed = true;
        s.send(HookEvent::AppWindows { back: key_held(VK_SHIFT) });
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_MASK_ALT, WPARAM(0), LPARAM(0));
        }
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// Chuleta de atajos

fn is_ctrl(vk: u16) -> bool {
    vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == VK_CONTROL.0
}

/// Ctrl solo, mantenido: enseña la chuleta (Windows repite la pulsación
/// mientras se mantiene). Otra tecla o un clic lo convierten en un atajo.
fn track_sheet(s: &mut HookState, vk: u16, down: bool, up: bool) {
    if !s.cfg.shortcut_sheet {
        return;
    }
    if is_ctrl(vk) {
        if down {
            let others = key_held(VK_SHIFT) || key_held(VK_MENU) || key_held(VK_LWIN) || key_held(VK_RWIN);
            if others {
                spoil_sheet(s);
            } else if s.sheet_spoiled {
            } else if let Some(since) = s.sheet_since {
                if !s.sheet_shown && since.elapsed().as_millis() >= SHEET_HOLD_MS && !fullscreen_app() {
                    s.sheet_shown = true;
                    s.send(HookEvent::Sheet(true));
                }
            } else {
                s.sheet_since = Some(Instant::now());
            }
        } else if up {
            s.sheet_since = None;
            s.sheet_spoiled = false;
            if std::mem::take(&mut s.sheet_shown) {
                s.send(HookEvent::Sheet(false));
            }
        }
    } else if down {
        spoil_sheet(s);
    }
}

fn spoil_sheet(s: &mut HookState) {
    if s.sheet_since.is_some() || s.sheet_shown {
        s.sheet_spoiled = true;
    }
    s.sheet_since = None;
    if std::mem::take(&mut s.sheet_shown) {
        s.send(HookEvent::Sheet(false));
    }
}

/// Juegos, vídeos a pantalla completa y presentaciones: las esquinas no actúan.
fn fullscreen_app() -> bool {
    unsafe {
        SHQueryUserNotificationState()
            .map(|state| matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
            .unwrap_or(false)
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Pulsa Win (+ otra tecla).
fn win_combo(other: Option<VIRTUAL_KEY>) {
    let mut inputs = vec![key(VK_LWIN, false)];
    if let Some(vk) = other {
        inputs.push(key(vk, false));
        inputs.push(key(vk, true));
    }
    inputs.push(key(VK_LWIN, true));
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn run_corner_action(action: CornerAction) {
    tracing::debug!("esquina activa: {action:?}");
    match action {
        CornerAction::None => {}
        CornerAction::TaskView => win_combo(Some(VK_TAB)),
        CornerAction::Desktop => win_combo(Some(VIRTUAL_KEY(b'D' as u16))),
        CornerAction::StartMenu => win_combo(None),
        CornerAction::Notifications => win_combo(Some(VIRTUAL_KEY(b'N' as u16))),
        CornerAction::Lock => unsafe {
            let _ = LockWorkStation();
        },
        CornerAction::DisplayOff => unsafe {
            let _ = PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
        },
    }
}

#[cfg(test)]
mod tests {
    use super::accents;

    #[test]
    fn accents_follow_the_case_of_the_letter() {
        assert_eq!(accents('n'), ['ñ']);
        assert_eq!(accents('N'), ['Ñ']);
        assert_eq!(accents('a')[0], 'á', "la del español, primero");
        assert!(!accents('S').contains(&'ß'), "ß no tiene mayúscula de un carácter");
        assert_eq!(accents('?'), ['¿']);
        assert!(accents('k').is_empty());
    }
}

#[cfg(test)]
mod alt_drag_tests {
    use super::*;

    fn drag(resize: bool, edges: (i32, i32)) -> AltDrag {
        AltDrag { hwnd: HWND::default(), resize, start: POINT { x: 500, y: 500 }, rect: RECT { left: 100, top: 100, right: 900, bottom: 700 }, edges, last: None }
    }

    #[test]
    fn moving_shifts_the_whole_rect() {
        let r = dragged_rect(&drag(false, (0, 0)), POINT { x: 530, y: 480 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (130, 80, 930, 680));
    }

    #[test]
    fn resizing_moves_only_the_grabbed_edges_and_keeps_a_minimum() {
        let r = dragged_rect(&drag(true, (1, 1)), POINT { x: 550, y: 520 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 100, 950, 720));
        let r = dragged_rect(&drag(true, (-1, 0)), POINT { x: 1400, y: 900 });
        assert_eq!((r.left, r.right, r.top, r.bottom), (900 - MIN_W, 900, 100, 700));
    }
}

#[cfg(test)]
mod copilot_tests {
    use super::*;

    #[test]
    fn the_copilot_key_is_swallowed_once_and_only_with_its_chord() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut s = HookState::new(tx, 0, 0);
        let (chord, alone) = (|| true, || false);
        // Sin otra acción, es cosa de Windows.
        assert!(!copilot_key(&mut s, VK_COPILOT, true, false, chord));
        s.cfg.copilot = CopilotKey::CommandBar;
        // Un F23 suelto, u otra tecla, no es la tecla Copilot.
        assert!(!copilot_key(&mut s, VK_COPILOT, true, false, alone));
        assert!(!copilot_key(&mut s, VK_COPILOT, false, true, alone));
        assert!(!copilot_key(&mut s, b'A' as u16, true, false, chord));
        // Al repetirse ya no están abajo Mayús ni Win: los soltó Kyse.
        assert!(copilot_key(&mut s, VK_COPILOT, true, false, chord));
        assert!(copilot_key(&mut s, VK_COPILOT, true, false, alone));
        assert!(copilot_key(&mut s, VK_COPILOT, false, true, alone));
        assert!(!s.copilot_down);
    }
}
