//! macOS-style Dock: pinned and open apps in a bar magnified under the mouse,
//! with bounces when an app opens or wants attention, and that hides by itself.
//!
//! It costs as little as possible: at rest it doesn't draw or poll anything.
//! Windows that open and close arrive through the shell hook
//! (`RegisterShellHookWindow`), icons are loaded once on another thread, and it
//! only animates (at the display's pace) while something moves. When it is off,
//! there is no window, hook or thread.

pub(crate) mod apps;
mod fan;
pub mod genie;
pub(crate) mod icons;
pub use icons::pixels as icon_pixels;
pub mod layout;
mod previews;
mod warp;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::{Config, DockConfig, DockHide, DockItem, DockPosition};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DeregisterShellHookWindow, DestroyMenu, GetCursorPos, PostMessageW, RegisterShellHookWindow,
    RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TrackPopupMenuEx, MF_GRAYED, MF_SEPARATOR, MF_STRING, SW_HIDE,
    SW_SHOWNOACTIVATE, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::anim::approach;
use crate::gfx::{rect, rgba, Align, Color, Font, Gfx, Rect, Surface};
use crate::shelf::DropEvent;
use crate::theme;
use layout::{Params, Slot};

/// Margin between the Dock and the edge of the screen.
const MARGIN: f32 = 6.0;
/// Room for the name above the icon.
const LABEL_H: f32 = 40.0;
/// Room for the name next to the icon (Dock on a side).
const LABEL_W: f32 = 150.0;
/// How far the name can stick out at the ends.
const LABEL_SLACK: f32 = 60.0;
/// How far an icon has to be dragged to count as a drag.
const DRAG_START: f32 = 6.0;

/// Message from the icon thread: there are new icons.
pub const WM_DOCK_ICONS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 10;

/// The apps pinned to the taskbar, to copy them again.
pub fn taskbar_items() -> Vec<DockItem> {
    apps::taskbar_pins()
}

/// Shell hook message (windows created, closed, flashing).
pub fn shell_message() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

// Shell hook codes.
const HSHELL_WINDOWCREATED: usize = 1;
const HSHELL_WINDOWDESTROYED: usize = 2;
const HSHELL_WINDOWACTIVATED: usize = 4;
const HSHELL_WINDOWREPLACED: usize = 13;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
const HSHELL_FLASH: usize = 0x8006;

/// What the Dock asks of the interface.
pub enum DockAction {
    /// Save these pinned apps (when pinning, removing or reordering).
    SetItems(Vec<DockItem>),
    OpenSettings,
    EmptyBin,
}

/// Options of an icon's context menu.
pub struct MenuSpec {
    key: String,
    name: String,
    can_open: bool,
    running: usize,
    pinned: bool,
    special: Option<Special>,
    file: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum MenuChoice {
    Open = 1,
    NewWindow,
    Pin,
    Unpin,
    ShowInExplorer,
    Close,
    Settings,
    EmptyBin,
}

#[derive(Clone, Copy, PartialEq)]
enum BounceKind {
    Launch,
    Attention,
}

struct Bounce {
    kind: BounceKind,
    start: Instant,
    /// When it ends (at the end of the current bounce), once decided.
    end: Option<f32>,
}

impl Bounce {
    fn period(&self) -> f32 {
        match self.kind {
            BounceKind::Launch => 0.55,
            BounceKind::Attention => 0.5,
        }
    }
}

/// Kyse's own icons in the Dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Special {
    /// The grid with every app.
    Apps,
    Downloads,
    Bin,
}

impl Special {
    fn key(self) -> &'static str {
        match self {
            Special::Apps => "kyse:apps",
            Special::Downloads => "kyse:downloads",
            Special::Bin => "kyse:bin",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Special::Apps => t!("All apps"),
            Special::Downloads => t!("Downloads"),
            Special::Bin => t!("Recycle Bin"),
        }
    }

    /// Where its icon comes from.
    fn path(self) -> Option<String> {
        match self {
            // Drawn by Kyse.
            Special::Apps => None,
            Special::Downloads => fan::downloads().map(|p| p.to_string_lossy().into_owned()),
            Special::Bin => Some(apps::BIN.into()),
        }
    }
}

struct Entry {
    key: String,
    special: Option<Special>,
    /// Position in `items` if it is pinned.
    pinned: Option<usize>,
    /// How it is opened (path, shortcut or `shell:AppsFolder\…`).
    path: Option<String>,
    /// Its .exe, in case Windows can't open it by its identifier.
    fallback: Option<String>,
    /// Name given by hand when pinning it.
    custom_name: Option<String>,
    windows: Vec<isize>,
    bounce: Option<Bounce>,
    /// Smoothed placement (edge in rest coordinates, and size).
    left: f32,
    size: f32,
    placed: bool,
    /// Fades in (0 → 1) when it enters the Dock.
    appear: f32,
}

#[derive(Clone)]
struct Info {
    name: String,
    id: apps::AppId,
    /// It is opened with this and not with its path (an app without a shortcut).
    open: Option<String>,
}

struct Drag {
    entry: usize,
    /// Mouse along the Dock's axis (rest coordinates) and inward.
    main: f32,
    cross: f32,
}

struct Poof {
    main: f32,
    cross: f32,
    size: f32,
    bitmap: Option<ID2D1Bitmap>,
    start: Instant,
}

pub struct Dock {
    pub hwnd: HWND,
    pub trigger_hwnd: HWND,
    surface: Surface,
    trigger_surface: Surface,
    scale: f32,
    /// Corner of the window on screen (px) with the Dock in view.
    origin: POINT,
    /// Length (Dock axis) and depth of the window, in DIPs.
    main_len: f32,
    cross_len: f32,
    /// Its edge is the screen's (it hides by sliding out).
    edge_screen: bool,
    /// Rectangle of the background on screen (px), to see whether a window covers
    /// it.
    shelf_px: RECT,
    trigger_origin: POINT,
    geo: Option<crate::screen::Geometry>,
    /// Icons there were when the window size was worked out.
    placed_count: usize,
    /// Signature of the open apps (so nothing is redone if it didn't change).
    running_sig: Vec<(String, Vec<isize>)>,

    cfg: DockConfig,
    installed: bool,
    paused: bool,
    active: bool,
    dark: bool,
    /// The background's color, border and opacity when the menu bar decides them.
    look: Option<(Color, Color, f32)>,
    params: Params,

    entries: Vec<Entry>,
    /// The lines go before these.
    separators: Vec<usize>,
    running: Vec<apps::Running>,
    cache: apps::Cache,
    info: HashMap<String, Info>,
    bitmaps: HashMap<String, ID2D1Bitmap>,
    requested: HashSet<String>,
    loader: Option<icons::Loader>,
    icon_px: u32,
    gfx_generation: u32,
    apps_dirty: bool,
    last_scan: Instant,
    shell_hooked: bool,
    /// Windows go into their icon and come out of it.
    genie: Option<genie::Genie>,
    previews: Option<previews::Previews>,
    /// Since when the mouse is on an icon, and the one whose windows are shown.
    resting: Option<(usize, Instant)>,
    previewed: Option<usize>,
    /// This icon was clicked: its windows aren't shown until the mouse leaves it.
    no_preview: Option<usize>,
    /// Theme for the windows that come out of the Dock.
    appearance: kyse_core::AppearanceConfig,

    hovered: bool,
    cursor: Option<f32>,
    amount: f32,
    hover_entry: Option<usize>,
    label_entry: Option<usize>,
    label_alpha: f32,
    press: Option<(usize, f32, f32)>,
    drag: Option<Drag>,
    drop_hover: bool,
    pub menu_open: bool,

    shown: f32,
    overlapped: bool,
    trigger_since: Option<Instant>,
    revealed: bool,
    leave_at: Option<Instant>,
    poof: Option<Poof>,
    fullscreen: bool,

    window_visible: bool,
    trigger_visible: bool,
    /// Area (px of the surface) drawn in the last frame: in the next one only that
    /// area and the new one are redrawn, not the whole window.
    last_bounds: Option<RECT>,
    /// Redraw the whole window next time (new size, etc.).
    full_redraw: bool,
    was_animating: bool,
    dirty: bool,
    /// Ask for the taskbar's apps to be copied (the first time).
    seed: Option<Vec<DockItem>>,
}

impl Dock {
    pub fn new(hwnd: HWND, trigger_hwnd: HWND) -> Result<Self> {
        Ok(Self {
            hwnd,
            trigger_hwnd,
            surface: Surface::new(1, 1)?,
            trigger_surface: Surface::new(1, 1)?,
            scale: 1.0,
            origin: POINT::default(),
            main_len: 1.0,
            cross_len: 1.0,
            edge_screen: false,
            shelf_px: RECT::default(),
            trigger_origin: POINT::default(),
            geo: None,
            placed_count: 0,
            running_sig: Vec::new(),
            cfg: DockConfig::default(),
            installed: true,
            paused: false,
            active: false,
            dark: true,
            look: None,
            params: Params::new(48.0, 60),
            entries: Vec::new(),
            separators: Vec::new(),
            running: Vec::new(),
            cache: apps::Cache::default(),
            info: HashMap::new(),
            bitmaps: HashMap::new(),
            requested: HashSet::new(),
            loader: None,
            icon_px: 64,
            gfx_generation: 0,
            apps_dirty: false,
            last_scan: Instant::now(),
            shell_hooked: false,
            genie: None,
            previews: None,
            resting: None,
            previewed: None,
            no_preview: None,
            appearance: Default::default(),
            hovered: false,
            cursor: None,
            amount: 0.0,
            hover_entry: None,
            label_entry: None,
            label_alpha: 0.0,
            press: None,
            drag: None,
            drop_hover: false,
            menu_open: false,
            shown: 0.0,
            overlapped: false,
            trigger_since: None,
            revealed: false,
            leave_at: None,
            poof: None,
            fullscreen: false,
            window_visible: false,
            trigger_visible: false,
            last_bounds: None,
            full_redraw: true,
            was_animating: false,
            dirty: true,
            seed: None,
        })
    }

    // -----------------------------------------------------------------------
    // Configuration and placement

    pub fn relayout(&mut self, geo: &crate::screen::Geometry, cfg: &Config, dark: bool) -> Result<()> {
        self.installed = cfg.installed(kyse_core::modules::Module::Dock);
        let own = |c: &DockConfig| (c.show_running, c.all_apps, c.downloads, c.bin);
        let items_changed = self.cfg.items != cfg.dock.items || own(&self.cfg) != own(&cfg.dock);
        self.appearance = cfg.appearance.clone();
        self.cfg = cfg.dock.clone();
        self.dark = dark;
        self.scale = geo.scale();
        self.geo = Some(*geo);
        self.dirty = true;
        self.set_active(self.installed && self.cfg.enabled && !self.paused);
        self.refresh_genie();
        if !self.active {
            return Ok(());
        }
        if !self.cfg.seeded && self.cfg.items.is_empty() {
            self.seed = Some(apps::taskbar_pins());
        }
        if items_changed {
            self.rebuild();
        }
        self.place(geo)?;
        self.dirty = true;
        Ok(())
    }

    /// The taskbar's apps that have to be saved as pinned.
    pub fn take_seed(&mut self) -> Option<Vec<DockItem>> {
        self.seed.take()
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.set_active(self.installed && self.cfg.enabled && !paused);
        self.refresh_genie();
        self.dirty = true;
    }

    fn set_active(&mut self, active: bool) {
        if active == self.active {
            return;
        }
        self.active = active;
        unsafe {
            if active {
                self.shell_hooked = RegisterShellHookWindow(self.hwnd).as_bool();
                self.loader = Some(icons::Loader::new(self.hwnd, WM_DOCK_ICONS));
                self.apps_dirty = true;
            } else {
                if self.shell_hooked {
                    let _ = DeregisterShellHookWindow(self.hwnd);
                    self.shell_hooked = false;
                }
                // Everything out: when off it shouldn't take up memory.
                self.loader = None;
                self.entries.clear();
                self.running.clear();
                self.cache = apps::Cache::default();
                self.info.clear();
                self.bitmaps.clear();
                self.requested.clear();
                self.shown = 0.0;
            }
        }
    }

    /// Starts, changes or stops the effect for minimizing. Also when Windows'
    /// animations are turned on or off.
    pub fn refresh_genie(&mut self) {
        use kyse_core::MinimizeEffect;
        let effect = match self.cfg.minimize {
            _ if !self.active || theme::reduced_motion() => None,
            MinimizeEffect::Windows => None,
            MinimizeEffect::Genie => Some(warp::Effect::Genie),
            MinimizeEffect::Scale => Some(warp::Effect::Scale),
        };
        match (effect, &self.genie) {
            (Some(effect), Some(genie)) => genie.set_effect(effect),
            (Some(effect), None) => self.genie = genie::Genie::new(self.hwnd, effect),
            (None, _) => self.genie = None,
        }
        match (self.active && self.cfg.previews, self.previews.is_some()) {
            (true, false) => self.previews = previews::Previews::new(),
            (false, true) => (self.previews, self.previewed) = (None, None),
            _ => {}
        }
    }

    /// The left button went down somewhere: it may be on a minimize button.
    pub fn pressed_outside(&self, at: POINT) {
        if let Some(genie) = &self.genie {
            genie.pressed(at);
        }
    }

    /// A window is being minimized, or came back (`false`).
    pub fn on_minimize(&self, hwnd: isize, down: bool) {
        let Some(genie) = &self.genie else { return };
        if down {
            genie.minimizing(hwnd, self.goal(hwnd));
        } else {
            genie.restored(hwnd);
        }
    }

    /// Where a window goes: its app's icon, or the middle of the Dock if it isn't
    /// there.
    fn goal(&self, hwnd: isize) -> genie::Goal {
        let entry = self.entries.iter().find(|e| e.placed && e.windows.contains(&hwnd));
        genie::Goal { icon: self.on_screen(entry), way: self.way() }
    }

    fn way(&self) -> warp::Way {
        match self.cfg.position {
            DockPosition::Bottom => warp::Way::Down,
            DockPosition::Left => warp::Way::Left,
            DockPosition::Right => warp::Way::Right,
        }
    }

    /// An icon on the screen (px), or the middle of the Dock.
    fn on_screen(&self, entry: Option<&Entry>) -> RECT {
        let pad = self.params.pad();
        let r = match entry {
            Some(e) => self.place_rect(e.left, e.left + e.size, pad, pad + e.size),
            None => self.place_rect(-self.params.base / 2.0, self.params.base / 2.0, pad, pad + self.params.base),
        };
        let px = |v: f32| (v * self.scale).round() as i32;
        RECT { left: self.origin.x + px(r.left), top: self.origin.y + px(r.top), right: self.origin.x + px(r.right), bottom: self.origin.y + px(r.bottom) }
    }

    /// Brings a window to the front, out of its icon if it was minimized.
    pub fn bring(&self, hwnd: isize) {
        let minimized = unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(hwnd as _)) }.as_bool();
        self.do_click(apps::Click::Bring(hwnd, minimized));
    }

    /// Shows the windows of the icon the mouse stopped on, or puts them away.
    /// `true` while there is something to wait for.
    fn tick_previews(&mut self) -> bool {
        /// Like the taskbar, a little before the name would be in the way.
        const REST: Duration = Duration::from_millis(450);
        let Some(previews) = &self.previews else { return false };
        let quiet = (self.no_preview.is_some() && self.no_preview == self.hover_entry) || self.drag.is_some() || self.press.is_some() || self.menu_open || self.drop_hover;
        let on = self.hover_entry.filter(|&i| self.hovered && !quiet && self.entries.get(i).is_some_and(|e| !e.windows.is_empty()));
        let Some(i) = on else {
            self.resting = None;
            if self.previewed.take().is_some() {
                previews.hide();
            }
            return false;
        };
        if self.previewed == Some(i) {
            return false;
        }
        let since = match self.resting {
            Some((k, since)) if k == i => since,
            _ => Instant::now(),
        };
        self.resting = Some((i, since));
        // Once open, they follow the mouse from icon to icon.
        if since.elapsed() < REST && !previews::visible() {
            return true;
        }
        let Some(geo) = self.geo else { return false };
        previews.show(previews::Request {
            windows: self.entries[i].windows.clone(),
            icon: self.on_screen(self.entries.get(i)),
            way: self.way(),
            work: geo.work,
            dpi: geo.dpi,
            pal: theme::Palette::with(&self.appearance),
        });
        self.previewed = Some(i);
        false
    }

    /// Brings a window or puts it away, with the effect if there is one.
    fn do_click(&self, click: apps::Click) {
        match (click, &self.genie) {
            (apps::Click::Minimize(hwnd), Some(genie)) => genie.minimize(hwnd, self.goal(hwnd)),
            (apps::Click::Minimize(hwnd), None) => apps::minimize(HWND(hwnd as _)),
            (apps::Click::Bring(hwnd, true), Some(genie)) => genie.restore(hwnd, self.goal(hwnd)),
            (apps::Click::Bring(hwnd, _), _) => apps::bring(HWND(hwnd as _)),
        }
    }

    /// Size and place of the window according to what fits on the screen.
    fn place(&mut self, geo: &crate::screen::Geometry) -> Result<()> {
        let s = self.scale;
        let work = geo.work;
        let horizontal = self.cfg.position == DockPosition::Bottom;
        let avail = if horizontal { (work.right - work.left) as f32 } else { (work.bottom - work.top) as f32 } / s - 32.0;
        let slots = self.slots(None);
        // If they don't fit, the icons shrink (as on macOS).
        let mut params = Params::new(self.cfg.icon_size.clamp(24, 96) as f32, self.cfg.magnification);
        let (_, total) = layout::rest(&slots, &params);
        let rest_len = total + 2.0 * params.pad();
        if rest_len > avail && rest_len > 0.0 {
            let base = (params.base * avail / rest_len).max(16.0).floor();
            params = Params::new(base, self.cfg.magnification);
        }
        self.params = params;
        self.placed_count = self.entries.len();
        let (_, total) = layout::rest(&slots, &params);
        let shelf_len = total + 2.0 * params.pad();
        self.main_len = (shelf_len + layout::max_growth(&params) + 2.0 * LABEL_SLACK).min(avail + 32.0);
        // At the bottom the name goes above the icon; on a side, next to it (wider).
        let label_room = if horizontal { LABEL_H } else { LABEL_W };
        self.cross_len = MARGIN + params.pad() * 2.0 + params.max + params.base * 0.7 + label_room;
        let icon_px = (((params.max * s) / 16.0).ceil() as u32 * 16).clamp(32, 256);
        if icon_px > self.icon_px {
            // Larger than the ones loaded: they are requested again (the current ones stay
            // visible meanwhile).
            self.requested.clear();
        }
        self.icon_px = icon_px;

        let (w_dip, h_dip) = if horizontal { (self.main_len, self.cross_len) } else { (self.cross_len, self.main_len) };
        let (w_px, h_px) = ((w_dip * s).ceil() as i32, (h_dip * s).ceil() as i32);
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px.max(1), h_px.max(1))?;
        }
        self.full_redraw = true;
        let center_x = (work.left + work.right) / 2;
        let center_y = (work.top + work.bottom) / 2;
        self.origin = match self.cfg.position {
            DockPosition::Bottom => POINT { x: center_x - w_px / 2, y: work.bottom - h_px },
            DockPosition::Left => POINT { x: work.left, y: center_y - h_px / 2 },
            DockPosition::Right => POINT { x: work.right - w_px, y: center_y - h_px / 2 },
        };
        self.edge_screen = match self.cfg.position {
            DockPosition::Bottom => work.bottom >= geo.monitor.bottom - 2,
            DockPosition::Left => work.left <= geo.monitor.left + 2,
            DockPosition::Right => work.right >= geo.monitor.right - 2,
        };
        // Background on screen, and the strip that reveals it when the mouse comes
        // near.
        let shelf = self.place_rect(-shelf_len / 2.0, shelf_len / 2.0, 0.0, params.thickness());
        self.shelf_px = RECT {
            left: self.origin.x + (shelf.left * s) as i32,
            top: self.origin.y + (shelf.top * s) as i32,
            right: self.origin.x + (shelf.right * s) as i32,
            bottom: self.origin.y + (shelf.bottom * s) as i32,
        };
        let thick = 2;
        let len_px = (shelf_len * s) as i32;
        let (tw, th, tx, ty) = match self.cfg.position {
            DockPosition::Bottom => (len_px, thick, center_x - len_px / 2, work.bottom - thick),
            DockPosition::Left => (thick, len_px, work.left, center_y - len_px / 2),
            DockPosition::Right => (thick, len_px, work.right - thick, center_y - len_px / 2),
        };
        if self.trigger_surface.width != tw || self.trigger_surface.height != th {
            self.trigger_surface = Surface::new(tw.max(1), th.max(1))?;
        }
        self.trigger_origin = POINT { x: tx, y: ty };
        self.trigger_visible = false; // it is painted again
        Ok(())
    }

    /// Rectangle (DIPs of the window) of a stretch of the Dock's axis (`m0..m1`,
    /// with 0 in the center) and of a stretch inward from the outer edge of the
    /// background (`c0..c1`).
    fn place_rect(&self, m0: f32, m1: f32, c0: f32, c1: f32) -> Rect {
        let mid = self.main_len / 2.0;
        match self.cfg.position {
            DockPosition::Bottom => {
                let base = self.cross_len - MARGIN;
                rect(mid + m0, base - c1, mid + m1, base - c0)
            }
            DockPosition::Left => rect(MARGIN + c0, mid + m0, MARGIN + c1, mid + m1),
            DockPosition::Right => {
                let base = self.cross_len - MARGIN;
                rect(base - c1, mid + m0, base - c0, mid + m1)
            }
        }
    }

    /// From a point of the window (DIPs) to (Dock axis, inward).
    fn to_axes(&self, x: f32, y: f32) -> (f32, f32) {
        let mid = self.main_len / 2.0;
        match self.cfg.position {
            DockPosition::Bottom => (x - mid, self.cross_len - MARGIN - y),
            DockPosition::Left => (y - mid, x - MARGIN),
            DockPosition::Right => (y - mid, self.cross_len - MARGIN - x),
        }
    }

    // -----------------------------------------------------------------------
    // Content

    fn slots(&self, without: Option<usize>) -> Vec<Slot> {
        let mut slots = Vec::with_capacity(self.entries.len() + 1);
        for (i, _) in self.entries.iter().enumerate() {
            if self.separators.contains(&i) {
                slots.push(Slot::Separator);
            }
            if Some(i) != without {
                slots.push(Slot::Icon);
            }
        }
        slots
    }

    /// Rebuilds the list: what is pinned, followed by what is open and not pinned.
    fn rebuild(&mut self) {
        // What is being pressed, dragged or pointed at goes by its place in the list,
        // and the list changes.
        let key = |i: usize| self.entries.get(i).map(|e| e.key.clone());
        let press = self.press.and_then(|(i, ..)| key(i));
        let drag = self.drag.as_ref().and_then(|d| key(d.entry));
        let (hover, label) = (self.hover_entry.and_then(key), self.label_entry.and_then(key));
        let mut old: HashMap<String, Entry> = self.entries.drain(..).map(|e| (e.key.clone(), e)).collect();
        let mut used = vec![false; self.running.len()];
        let mut entries = Vec::new();
        let special = |old: &mut HashMap<String, Entry>, what: Special| {
            let mut e = old.remove(what.key()).unwrap_or_else(|| Entry::new(what.key().into()));
            (e.special, e.path, e.custom_name) = (Some(what), what.path(), Some(what.name().into()));
            e
        };
        if self.cfg.all_apps {
            entries.push(special(&mut old, Special::Apps));
        }
        for (i, item) in self.cfg.items.iter().enumerate() {
            let id = self.info.get(&item.path).map(|inf| inf.id.clone());
            let windows = match &id {
                Some(id) if !id.is_empty() => self
                    .running
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.id.matches(id))
                    .flat_map(|(k, r)| {
                        used[k] = true;
                        r.windows.clone()
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let mut e = old.remove(&item.path).unwrap_or_else(|| Entry::new(item.path.clone()));
            e.pinned = Some(i);
            e.path = Some(item.path.clone());
            e.fallback = None;
            e.custom_name = (!item.name.trim().is_empty()).then(|| item.name.clone());
            e.windows = windows;
            entries.push(e);
        }
        let pinned = entries.len();
        if self.cfg.show_running {
            for (k, r) in self.running.iter().enumerate() {
                if used[k] {
                    continue;
                }
                let key = r.id.key();
                let mut e = old.remove(&key).unwrap_or_else(|| Entry::new(key.clone()));
                e.pinned = None;
                e.path = self.info.get(&key).and_then(|i| i.open.clone()).or_else(|| r.launch_path());
                e.fallback = r.fallback();
                e.custom_name = None;
                e.windows = r.windows.clone();
                entries.push(e);
            }
        }
        let open = entries.len();
        for (on, what) in [(self.cfg.downloads, Special::Downloads), (self.cfg.bin, Special::Bin)] {
            if on {
                entries.push(special(&mut old, what));
            }
        }
        // A line before what is open and another one before the folders.
        self.separators = [pinned, open].into_iter().filter(|&i| i > 0 && i < entries.len()).collect();
        self.separators.dedup();
        self.entries = entries;
        (self.resting, self.previewed) = (None, None);
        let find = |key: Option<String>| key.and_then(|k| self.entries.iter().position(|e| e.key == k));
        self.press = self.press.and_then(|(_, x, y)| find(press).map(|i| (i, x, y)));
        self.drag = self.drag.take().and_then(|d| find(drag).map(|entry| Drag { entry, ..d }));
        (self.hover_entry, self.label_entry) = (find(hover), find(label));
        // With another number of icons, the window changes length.
        if self.entries.len() != self.placed_count {
            if let Some(geo) = self.geo {
                if let Err(err) = self.place(&geo) {
                    tracing::warn!("couldn't place the Dock again: {err:#}");
                }
            }
        }
        self.request_icons();
        self.dirty = true;
    }

    fn request_icons(&mut self) {
        let Some(loader) = &self.loader else { return };
        for e in &self.entries {
            if self.requested.contains(&e.key) {
                continue;
            }
            let Some(path) = e.path.clone() else { continue };
            self.requested.insert(e.key.clone());
            loader.request(icons::Request { key: e.key.clone(), path, fallback: e.fallback.clone(), size: self.icon_px, again: false });
        }
    }

    /// The Recycle Bin's icon, which says whether it is empty.
    fn request_bin(&self) {
        if let (Some(loader), true) = (&self.loader, self.window_visible) {
            loader.request(icons::Request { key: Special::Bin.key().into(), path: apps::BIN.into(), fallback: None, size: self.icon_px, again: true });
        }
    }

    /// Picks up whatever the icon thread has loaded and uploads it to Direct2D.
    fn receive(&mut self, gfx: &Gfx) {
        if gfx.generation != self.gfx_generation {
            // New render target: the icons have to be uploaded again.
            self.gfx_generation = gfx.generation;
            self.bitmaps.clear();
            self.requested.clear();
            self.request_icons();
        }
        let Some(loader) = &self.loader else { return };
        let mut any = false;
        while let Ok(loaded) = loader.rx.try_recv() {
            if let Some((pixels, side)) = &loaded.icon {
                if let Some(bitmap) = gfx.create_bitmap(pixels, *side) {
                    self.bitmaps.insert(loaded.key.clone(), bitmap);
                }
            }
            self.info.insert(loaded.key, Info { name: loaded.name, id: loaded.id, open: loaded.open });
            any = true;
        }
        if any {
            // With the identity of what is pinned, we now know what is open.
            self.rebuild();
        }
    }

    fn name(&self, e: &Entry) -> String {
        if let Some(name) = &e.custom_name {
            return name.clone();
        }
        match self.info.get(&e.key) {
            Some(info) if !info.name.is_empty() => info.name.clone(),
            _ => e.path.as_deref().map(apps::file_name).unwrap_or_default(),
        }
    }

    fn scan(&mut self) {
        let running = apps::scan(&mut self.cache);
        self.last_scan = Instant::now();
        self.apps_dirty = false;
        let sig: Vec<(String, Vec<isize>)> = running.iter().map(|r| (r.id.key(), r.windows.clone())).collect();
        if sig == self.running_sig && !self.entries.is_empty() {
            return; // nothing new: neither rebuilt nor drawn
        }
        self.running_sig = sig;
        self.running = running;
        self.rebuild();
    }

    /// Shell hook message.
    pub fn on_shell(&mut self, code: usize, hwnd: isize) {
        if !self.active {
            return;
        }
        match code {
            HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWREPLACED => self.apps_dirty = true,
            HSHELL_FLASH if self.cfg.attention && !theme::reduced_motion() => {
                if let Some(e) = self.entries.iter_mut().find(|e| e.windows.contains(&hwnd)) {
                    if e.bounce.is_none() {
                        e.bounce = Some(Bounce { kind: BounceKind::Attention, start: Instant::now(), end: None });
                    }
                }
            }
            HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => {
                // Once attended to, it stops bouncing.
                if let Some(e) = self.entries.iter_mut().find(|e| e.windows.contains(&hwnd)) {
                    if let Some(b) = &mut e.bounce {
                        if b.kind == BounceKind::Attention && b.end.is_none() {
                            let t = b.start.elapsed().as_secs_f32();
                            b.end = Some(((t / b.period()).floor() + 1.0) * b.period());
                        }
                    }
                }
                // A new window sometimes only announces itself when activated.
                if !self.entries.iter().any(|e| e.windows.contains(&hwnd)) {
                    self.apps_dirty = true;
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// Every half second: does the active window cover the Dock? Says whether
    /// something has to be animated.
    pub fn slow_tick(&mut self, ticks: u32) -> bool {
        if !self.active {
            return false;
        }
        let mut changed = self.check_overlap();
        // Did it fill up or was it emptied? It is asked on the icons' thread.
        if self.cfg.bin && ticks.is_multiple_of(4) {
            self.request_bin();
        }
        // In case some shell message was missed (checking is cheap).
        if ticks.is_multiple_of(20) {
            self.apps_dirty = true;
            changed = true;
        }
        changed
    }

    /// Says whether it changed.
    pub fn check_overlap(&mut self) -> bool {
        if !self.active || self.cfg.hide != DockHide::Overlap {
            return false;
        }
        let over = apps::foreground_rect().is_some_and(|r| {
            r.left < self.shelf_px.right && r.right > self.shelf_px.left && r.top < self.shelf_px.bottom && r.bottom > self.shelf_px.top
        });
        if over != self.overlapped {
            self.overlapped = over;
            self.dirty = true;
            return true;
        }
        false
    }

    // -----------------------------------------------------------------------
    // Animation

    pub fn tick(&mut self, dt: f32, fullscreen: bool) -> Option<u32> {
        self.fullscreen = fullscreen;
        if !self.active {
            return None;
        }
        if self.apps_dirty && self.last_scan.elapsed() >= Duration::from_millis(120) {
            self.scan();
        }
        let reduced = theme::reduced_motion();
        let mut moving = false;
        let mut waiting = self.apps_dirty;

        // Is it visible? The edge of the screen reveals it after a short pause.
        if let Some(since) = self.trigger_since {
            let delay = if self.edge_screen { 0.1 } else { 0.35 };
            if since.elapsed().as_secs_f32() >= delay {
                self.revealed = true;
                self.trigger_since = None;
            } else {
                waiting = true;
            }
        }
        waiting |= self.tick_previews();
        let previews = self.previews.is_some() && previews::visible();
        // Their thread doesn't tell when they go away.
        waiting |= previews;
        let busy = previews || self.hovered || self.drag.is_some() || self.press.is_some() || self.drop_hover || self.menu_open;
        if busy {
            self.leave_at = None;
        } else if self.revealed {
            match self.leave_at {
                Some(t) if t.elapsed() >= Duration::from_millis(600) => {
                    self.revealed = false;
                    self.leave_at = None;
                }
                Some(_) => waiting = true,
                None => self.leave_at = Some(Instant::now()),
            }
        }
        let keep = busy || self.revealed;
        let want = !fullscreen
            && match self.cfg.hide {
                DockHide::Never => true,
                DockHide::Overlap => !self.overlapped || keep,
                DockHide::Always => keep,
            };
        let rate = if reduced { 60.0 } else { 9.0 };
        moving |= approach(&mut self.shown, if want { 1.0 } else { 0.0 }, dt, rate);

        // Magnification: goes in and out smoothly.
        let mag = if self.hovered || self.drag.is_some() || self.drop_hover { 1.0 } else { 0.0 };
        moving |= approach(&mut self.amount, mag, dt, if reduced { 60.0 } else { 12.0 });
        let label = if self.cfg.labels && !previews && !fan::is_open() && self.hover_entry.is_some() && self.drag.is_none() && self.amount > 0.3 { 1.0 } else { 0.0 };
        if self.hover_entry.is_some() {
            self.label_entry = self.hover_entry;
        }
        moving |= approach(&mut self.label_alpha, label, dt, 14.0);

        // Placement of each icon (smoothed so that when entering, leaving or reordering
        // they move aside instead of jumping).
        let targets = self.targets();
        for (e, target) in self.entries.iter_mut().zip(targets) {
            let Some((left, size)) = target else { continue };
            if !e.placed {
                e.left = left;
                e.size = size;
                e.placed = true;
            }
            let k = if reduced { 80.0 } else { 40.0 };
            moving |= approach(&mut e.left, left, dt, k);
            moving |= approach(&mut e.size, size, dt, k);
            moving |= approach(&mut e.appear, 1.0, dt, if reduced { 80.0 } else { 10.0 });
        }

        // Bounces.
        for e in &mut self.entries {
            let Some(b) = &mut e.bounce else { continue };
            let t = b.start.elapsed().as_secs_f32();
            let period = b.period();
            let done_launching = b.kind == BounceKind::Launch && (!e.windows.is_empty() || t > 6.0);
            let done_calling = b.kind == BounceKind::Attention && t > period * 5.0;
            if b.end.is_none() && (done_launching || done_calling) {
                b.end = Some(((t / period).floor() + 1.0) * period);
            }
            if b.end.is_some_and(|end| t >= end) {
                e.bounce = None;
            } else {
                moving = true;
            }
        }
        if let Some(p) = &self.poof {
            if p.start.elapsed().as_secs_f32() > 0.35 {
                self.poof = None;
            }
            moving = true;
        }
        if self.drag.is_some() {
            moving = true;
        }
        if moving {
            Some(16)
        } else if waiting {
            Some(50)
        } else {
            None
        }
    }

    /// Where each icon should be now (`None` if it is being dragged).
    fn targets(&self) -> Vec<Option<(f32, f32)>> {
        let p = &self.params;
        let without = self.drag.as_ref().map(|d| d.entry);
        let mut slots = self.slots(without);
        // The dragged icon leaves a gap where it would fall.
        let hole = self.drag.as_ref().map(|d| {
            let icon_slots: Vec<Slot> = slots.iter().copied().filter(|s| *s == Slot::Icon).collect();
            let idx = layout::insert_index(&icon_slots, p, d.main);
            // From the index among icons to the index among slots (counting the line).
            let mut seen = 0;
            let pos = slots.iter().position(|s| {
                if *s == Slot::Icon {
                    if seen == idx {
                        return true;
                    }
                    seen += 1;
                }
                false
            });
            pos.unwrap_or(slots.len())
        });
        if let Some(h) = hole {
            slots.insert(h, Slot::Hole);
        }
        let placed = layout::layout(&slots, p, self.cursor, self.amount);
        // From the slot to the entry.
        let mut out = Vec::with_capacity(self.entries.len());
        let mut k = 0;
        for (i, _) in self.entries.iter().enumerate() {
            if Some(i) == without {
                out.push(None);
                continue;
            }
            while k < slots.len() && slots[k] != Slot::Icon {
                k += 1;
            }
            out.push(placed.get(k).copied());
            k += 1;
        }
        out
    }

    // -----------------------------------------------------------------------
    // Drawing

    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>) {
        if self.active {
            self.receive(gfx);
        }
        // Waiting (the edge, the next look at the windows) doesn't change anything.
        let moving = interval.is_some_and(|ms| ms <= 16);
        if moving || self.was_animating || self.dirty {
            self.render(gfx);
        }
        self.was_animating = moving;
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx) {
        self.update_trigger(gfx);
        if !self.active || self.shown <= 0.003 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            return;
        }
        let scene = self.scene(gfx);
        let whole = RECT { left: 0, top: 0, right: self.surface.width, bottom: self.surface.height };
        let bounds = self.px_rect(scene.bounds());
        // Only what changes: what is drawn now and what the previous frame drew (to
        // erase it). The first time and when the size changes, everything.
        let full = self.full_redraw || !self.window_visible || self.last_bounds.is_none();
        let dirty = match (full, self.last_bounds) {
            (false, Some(last)) => union(bounds, last),
            _ => whole,
        };
        self.last_bounds = Some(bounds);
        self.full_redraw = false;
        if dirty.right <= dirty.left || dirty.bottom <= dirty.top {
            return;
        }
        let result = gfx.frame_region(&self.surface, dirty, |p| draw(p, &scene));
        if let Err(err) = result {
            tracing::warn!("couldn't draw the Dock: {err:#}");
            return;
        }
        // When hiding, it slides toward its edge.
        let travel = if self.edge_screen { MARGIN + self.params.thickness() + 4.0 } else { 14.0 };
        let off = ((1.0 - self.shown) * travel * self.scale) as i32;
        let pos = match self.cfg.position {
            DockPosition::Bottom => POINT { x: self.origin.x, y: self.origin.y + off },
            DockPosition::Left => POINT { x: self.origin.x - off, y: self.origin.y },
            DockPosition::Right => POINT { x: self.origin.x + off, y: self.origin.y },
        };
        let alpha = if self.edge_screen { self.shown.sqrt() } else { self.shown };
        let presented = if full {
            self.surface.present(self.hwnd, pos, alpha)
        } else {
            self.surface.present_dirty(self.hwnd, pos, alpha, dirty)
        };
        if let Err(err) = presented {
            self.full_redraw = true;
            tracing::warn!("UpdateLayeredWindow (Dock) failed: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.window_visible = true;
        }
    }

    /// From DIPs of the window to px of the surface, with a margin for the edges'
    /// antialiasing and clipped to the surface.
    fn px_rect(&self, r: Rect) -> RECT {
        let s = self.scale;
        RECT {
            left: ((r.left * s).floor() as i32 - 2).max(0),
            top: ((r.top * s).floor() as i32 - 2).max(0),
            right: ((r.right * s).ceil() as i32 + 2).min(self.surface.width),
            bottom: ((r.bottom * s).ceil() as i32 + 2).min(self.surface.height),
        }
    }

    /// The invisible strip at the edge: only while the Dock is hidden.
    fn update_trigger(&mut self, gfx: &mut Gfx) {
        let want = self.active && !self.fullscreen && self.cfg.hide != DockHide::Never && self.shown < 0.5;
        if want == self.trigger_visible {
            return;
        }
        unsafe {
            if want {
                let (w, h) = (self.trigger_surface.width as f32 / self.scale, self.trigger_surface.height as f32 / self.scale);
                // Almost transparent: it can't be seen but receives the mouse.
                let _ = gfx.frame(&self.trigger_surface, |p| p.fill_round_rect(rect(0.0, 0.0, w, h), 0.0, rgba(0.0, 0.0, 0.0, 0.01), 1.0));
                if self.trigger_surface.present(self.trigger_hwnd, self.trigger_origin, 1.0).is_ok() {
                    let _ = ShowWindow(self.trigger_hwnd, SW_SHOWNOACTIVATE);
                }
            } else {
                let _ = ShowWindow(self.trigger_hwnd, SW_HIDE);
                self.trigger_since = None;
            }
        }
        self.trigger_visible = want;
    }

    fn scene(&self, gfx: &Gfx) -> Scene {
        let p = self.params;
        let pad = p.pad();
        let mut icons = Vec::with_capacity(self.entries.len());
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for e in &self.entries {
            if !e.placed {
                continue;
            }
            lo = lo.min(e.left);
            hi = hi.max(e.left + e.size);
        }
        if lo > hi {
            // No icons: an empty Dock the size of one.
            lo = -p.base / 2.0;
            hi = p.base / 2.0;
        }
        let dragging = self.drag.as_ref().map(|d| d.entry);
        for (i, e) in self.entries.iter().enumerate() {
            if Some(i) == dragging || !e.placed {
                continue;
            }
            let lift = e.bounce.as_ref().map_or(0.0, |b| {
                let h = match b.kind {
                    BounceKind::Launch => p.base * 0.45,
                    BounceKind::Attention => p.base * 0.65,
                };
                layout::bounce(b.start.elapsed().as_secs_f32(), b.period(), h)
            });
            // On entering it grows from the center.
            let size = e.size * (0.4 + 0.6 * e.appear);
            let left = e.left + (e.size - size) / 2.0;
            let r = self.place_rect(left, left + size, pad + lift, pad + lift + size);
            let dot = (self.cfg.indicators && !e.windows.is_empty()).then(|| {
                let d = self.place_rect(e.left + e.size / 2.0 - 1.0, e.left + e.size / 2.0 + 1.0, pad * 0.35, pad * 0.35 + 2.0);
                ((d.left + d.right) / 2.0, (d.top + d.bottom) / 2.0)
            });
            icons.push(IconDraw {
                rect: r,
                bitmap: self.bitmaps.get(&e.key).cloned(),
                letter: self.name(e).chars().next().unwrap_or('?').to_uppercase().next().unwrap_or('?'),
                opacity: e.appear,
                dot,
                apps: e.special == Some(Special::Apps),
            });
        }
        let drag_icon = self.drag.as_ref().and_then(|d| {
            let e = self.entries.get(d.entry)?;
            let size = p.base * (1.0 + (p.max / p.base - 1.0) * 0.5);
            let c = d.cross.max(pad + size / 2.0);
            let removing = self.removing(d);
            Some(IconDraw {
                rect: self.place_rect(d.main - size / 2.0, d.main + size / 2.0, c - size / 2.0, c + size / 2.0),
                bitmap: self.bitmaps.get(&e.key).cloned(),
                letter: self.name(e).chars().next().unwrap_or('?'),
                opacity: if removing { 0.5 } else { 0.92 },
                dot: None,
                apps: false,
            })
        });
        let label = self.label_entry.filter(|_| self.label_alpha > 0.01).and_then(|i| {
            let e = self.entries.get(i)?;
            let lift = pad + e.size + 10.0;
            let center = e.left + e.size / 2.0;
            let name = self.name(e);
            let anchor = self.place_rect(center, center, lift, lift + 26.0);
            // The name's box: at the bottom, above the icon; on a side, next to it.
            let w = gfx.measure(Font::Body, &name) + 22.0;
            let h = 26.0;
            let (cx, cy) = ((anchor.left + anchor.right) / 2.0, (anchor.top + anchor.bottom) / 2.0);
            let boxed = match self.cfg.position {
                DockPosition::Bottom => rect(cx - w / 2.0, anchor.top, cx + w / 2.0, anchor.top + h),
                DockPosition::Right => rect(anchor.right - w, cy - h / 2.0, anchor.right, cy + h / 2.0),
                DockPosition::Left => rect(anchor.left, cy - h / 2.0, anchor.left + w, cy + h / 2.0),
            };
            Some((name, boxed))
        });
        let poof = self.poof.as_ref().map(|pf| {
            let t = (pf.start.elapsed().as_secs_f32() / 0.35).min(1.0);
            let r = self.place_rect(pf.main - pf.size / 2.0, pf.main + pf.size / 2.0, pf.cross - pf.size / 2.0, pf.cross + pf.size / 2.0);
            (r, pf.bitmap.clone(), t)
        });
        let shelf = self.place_rect(lo - pad, hi + pad, 0.0, p.thickness());
        // Invisible area that keeps the mouse "inside" while it is magnified (there are
        // gaps between large icons) and in the margin at the edge.
        let top = if self.hovered || self.drop_hover { pad + p.max + 6.0 } else { p.thickness() };
        let catch = self.place_rect(lo - pad - 8.0, hi + pad + 8.0, -MARGIN, top.max(p.thickness()) * self.amount.max(0.0) + p.thickness() * (1.0 - self.amount));
        let line = |i: usize| {
            let e = self.entries.get(i)?;
            let prev = i.checked_sub(1).and_then(|k| self.entries.get(k))?;
            let mid = (prev.left + prev.size + e.left) / 2.0;
            Some(self.place_rect(mid - 0.5, mid + 0.5, pad * 0.8, p.thickness() - pad * 0.8))
        };
        let separators = self.separators.iter().filter_map(|&i| line(i)).collect();
        let (bg, border, label_bg, label_fg, dot) = if self.dark {
            (rgba(0.14, 0.14, 0.15, 1.0), rgba(1.0, 1.0, 1.0, 0.12), rgba(0.12, 0.12, 0.13, 0.94), rgba(1.0, 1.0, 1.0, 0.95), rgba(1.0, 1.0, 1.0, 0.85))
        } else {
            (rgba(0.96, 0.96, 0.97, 1.0), rgba(0.0, 0.0, 0.0, 0.10), rgba(0.98, 0.98, 0.98, 0.96), rgba(0.08, 0.08, 0.09, 0.95), rgba(0.0, 0.0, 0.0, 0.6))
        };
        let own = (bg, border, self.cfg.opacity.min(100) as f32 / 100.0);
        let (bg, border, opacity) = self.look.unwrap_or(own);
        Scene {
            shelf,
            radius: (p.thickness() * 0.3).min(22.0),
            opacity,
            catch,
            separators,
            icons,
            drag_icon,
            label: label.map(|(t, r)| (t, r, self.label_alpha)),
            poof,
            bg,
            border,
            label_bg,
            label_fg,
            dot,
            radius_icon: p.base * 0.22,
        }
    }

    // -----------------------------------------------------------------------
    // Mouse

    fn entry_at(&self, main: f32, cross: f32) -> Option<usize> {
        let p = &self.params;
        if cross < -MARGIN || cross > p.pad() + p.max + p.base * 0.7 {
            return None;
        }
        self.entries
            .iter()
            .enumerate()
            .find(|(_, e)| e.placed && main >= e.left - p.gap / 2.0 && main <= e.left + e.size + p.gap / 2.0 && cross <= p.pad() + e.size + 4.0)
            .map(|(i, _)| i)
    }

    pub fn on_mouse_move(&mut self, px: f32, py: f32) {
        if !self.hovered {
            self.hovered = true;
            self.leave_at = None;
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        // It was released where it couldn't be seen (another window kept the mouse).
        if self.press.is_some() && unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) } >= 0 {
            (self.press, self.drag) = (None, None);
        }
        let (main, cross) = self.to_axes(px / self.scale, py / self.scale);
        self.cursor = Some(main);
        if let Some((i, x0, y0)) = self.press {
            let moved = ((px - x0).powi(2) + (py - y0).powi(2)).sqrt() / self.scale;
            let own = self.entries.get(i).is_some_and(|e| e.special.is_some());
            if self.drag.is_none() && moved > DRAG_START && !own {
                self.drag = Some(Drag { entry: i, main, cross });
            }
        }
        if let Some(d) = &mut self.drag {
            d.main = main;
            d.cross = cross;
        }
        self.hover_entry = self.entry_at(main, cross);
        if self.hover_entry != self.no_preview {
            self.no_preview = None;
        }
        self.dirty = true;
    }

    pub fn on_mouse_leave(&mut self) {
        if self.press.is_some() || self.drag.is_some() {
            return; // with the mouse captured
        }
        self.hovered = false;
        self.hover_entry = None;
        self.no_preview = None;
        self.dirty = true;
    }

    /// The mouse touched the strip at the edge (the Dock is hidden).
    pub fn on_trigger_move(&mut self) {
        if self.trigger_since.is_none() && !self.revealed {
            self.trigger_since = Some(Instant::now());
        }
    }

    pub fn on_trigger_leave(&mut self) {
        self.trigger_since = None;
    }

    pub fn on_press(&mut self, px: f32, py: f32) {
        let (main, cross) = self.to_axes(px / self.scale, py / self.scale);
        if let Some(i) = self.entry_at(main, cross) {
            self.press = Some((i, px, py));
            unsafe {
                SetCapture(self.hwnd);
            }
        }
    }

    pub fn on_release(&mut self, px: f32, py: f32) -> Option<DockAction> {
        let press = self.press.take();
        unsafe {
            let _ = ReleaseCapture();
        }
        let (main, cross) = self.to_axes(px / self.scale, py / self.scale);
        if let Some(drag) = self.drag.take() {
            self.dirty = true;
            return self.finish_drag(drag);
        }
        let (i, _, _) = press?;
        self.no_preview = Some(i);
        if self.entry_at(main, cross) == Some(i) {
            self.click(i);
        }
        None
    }

    /// Middle click: another window of the app (as in the taskbar).
    pub fn on_middle(&mut self, px: f32, py: f32) {
        let (main, cross) = self.to_axes(px / self.scale, py / self.scale);
        if let Some(i) = self.entry_at(main, cross) {
            self.launch(i, &[]);
        }
    }

    fn click(&mut self, i: usize) {
        let Some(e) = self.entries.get(i) else { return };
        match e.special {
            Some(Special::Apps) => return crate::launchpad::toggle(&self.appearance),
            Some(Special::Downloads) => return fan::toggle(self.on_screen(Some(e)), self.way(), &self.appearance),
            Some(Special::Bin) | None => {}
        }
        if e.windows.is_empty() {
            self.launch(i, &[]);
        } else {
            let click = apps::click(&e.windows);
            click.into_iter().for_each(|c| self.do_click(c));
        }
    }

    fn launch(&mut self, i: usize, files: &[PathBuf]) {
        let bounce = self.cfg.bounce && !theme::reduced_motion();
        let Some(e) = self.entries.get_mut(i) else { return };
        let Some(path) = e.path.clone() else { return };
        if apps::open(&path, files) && bounce && e.windows.is_empty() {
            e.bounce = Some(Bounce { kind: BounceKind::Launch, start: Instant::now(), end: None });
        }
        self.dirty = true;
    }

    /// Dragged far enough from the Dock to remove it.
    fn outside(&self, d: &Drag) -> bool {
        d.cross > self.params.thickness() + self.params.base * 0.9
    }

    fn removing(&self, d: &Drag) -> bool {
        self.entries.get(d.entry).is_some_and(|e| e.pinned.is_some()) && self.outside(d)
    }

    fn finish_drag(&mut self, d: Drag) -> Option<DockAction> {
        let p = self.params;
        // Dragged away from the Dock: out (only what is pinned).
        if self.removing(&d) {
            let e = self.entries.get(d.entry)?;
            self.poof = (!theme::reduced_motion()).then(|| Poof {
                main: d.main,
                cross: d.cross,
                size: p.base,
                bitmap: self.bitmaps.get(&e.key).cloned(),
                start: Instant::now(),
            });
            let mut items = self.cfg.items.clone();
            if let Some(k) = e.pinned {
                items.remove(k);
            }
            return Some(DockAction::SetItems(items));
        }
        if self.outside(&d) {
            return None; // an open, unpinned app dragged out: nothing
        }
        // Dropped on the Dock: in its new slot (and pinned if it wasn't).
        let without = self.slots(Some(d.entry));
        let icons: Vec<Slot> = without.iter().copied().filter(|s| *s == Slot::Icon).collect();
        // Kyse's own icons keep their place at the ends.
        let lead = usize::from(self.cfg.all_apps);
        let tail = usize::from(self.cfg.downloads) + usize::from(self.cfg.bin);
        let idx = layout::insert_index(&icons, &p, d.main).clamp(lead, (self.entries.len() - 1 - tail).max(lead));
        let mut order: Vec<usize> = (0..self.entries.len()).filter(|k| *k != d.entry).collect();
        order.insert(idx.min(order.len()), d.entry);
        let items: Vec<DockItem> = order
            .into_iter()
            .filter_map(|k| {
                let e = &self.entries[k];
                match e.pinned {
                    Some(pi) => self.cfg.items.get(pi).cloned(),
                    // An open one dropped among the pinned ones becomes pinned.
                    None if k == d.entry && idx - lead <= self.cfg.items.len() => e.path.clone().map(|path| DockItem { path, name: String::new() }),
                    None => None,
                }
            })
            .collect();
        // The keys of the open ones change when they are pinned: show them without
        // jumps.
        if self.entries[d.entry].pinned.is_none() {
            if let Some(path) = self.entries[d.entry].path.clone() {
                if let Some(info) = self.info.get(&self.entries[d.entry].key).cloned() {
                    self.info.insert(path.clone(), info);
                }
                if let Some(b) = self.bitmaps.get(&self.entries[d.entry].key).cloned() {
                    self.bitmaps.insert(path.clone(), b);
                }
                self.requested.insert(path);
            }
        }
        (items != self.cfg.items).then_some(DockAction::SetItems(items))
    }

    /// Files dragged from File Explorer.
    pub fn on_drop(&mut self, event: DropEvent) -> Option<DockAction> {
        match event {
            DropEvent::Hover(over) => {
                self.drop_hover = over;
                if !over {
                    self.hover_entry = None;
                }
            }
            DropEvent::Over => {
                let (main, cross) = self.cursor_axes();
                self.cursor = Some(main);
                self.hover_entry = self.entry_at(main, cross);
            }
            DropEvent::Drop(paths) => {
                self.drop_hover = false;
                let (main, cross) = self.cursor_axes();
                let is_app = |p: &PathBuf| {
                    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    matches!(e.as_str(), "exe" | "lnk" | "appref-ms" | "url")
                };
                // Documents on an app: they open with it (as on macOS).
                let on = self.entry_at(main, cross);
                if on.is_some_and(|i| self.entries[i].special == Some(Special::Bin)) {
                    apps::recycle(paths);
                    self.dirty = true;
                    return None;
                }
                if let Some(i) = on {
                    let target_is_app = self.entries[i].path.as_ref().is_some_and(|p| {
                        let l = p.to_lowercase();
                        l.ends_with(".exe") || l.ends_with(".lnk") || l.starts_with(&apps::APPS_FOLDER.to_lowercase())
                    });
                    if target_is_app && !paths.iter().any(is_app) {
                        self.launch(i, &paths);
                        return None;
                    }
                }
                // Everything else is pinned where it was dropped.
                let slots = self.slots(None);
                let icons: Vec<Slot> = slots.iter().copied().filter(|s| *s == Slot::Icon).collect();
                let idx = layout::insert_index(&icons, &self.params, main).saturating_sub(usize::from(self.cfg.all_apps)).min(self.cfg.items.len());
                let mut items = self.cfg.items.clone();
                for (k, path) in paths.iter().enumerate() {
                    let path = path.to_string_lossy().into_owned();
                    if items.iter().any(|i| i.path.eq_ignore_ascii_case(&path)) {
                        continue;
                    }
                    items.insert((idx + k).min(items.len()), DockItem { path, name: String::new() });
                }
                self.dirty = true;
                return (items != self.cfg.items).then_some(DockAction::SetItems(items));
            }
        }
        self.dirty = true;
        None
    }

    fn cursor_axes(&self) -> (f32, f32) {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let x = (pt.x - self.origin.x) as f32 / self.scale;
        let y = (pt.y - self.origin.y) as f32 / self.scale;
        self.to_axes(x, y)
    }

    // -----------------------------------------------------------------------
    // Context menu

    pub fn menu_for(&mut self, px: f32, py: f32) -> Option<MenuSpec> {
        let (main, cross) = self.to_axes(px / self.scale, py / self.scale);
        let i = self.entry_at(main, cross)?;
        let e = &self.entries[i];
        let file = e.path.clone().filter(|p| e.special.is_none() && !p.starts_with(apps::APPS_FOLDER) && std::path::Path::new(p).exists());
        Some(MenuSpec {
            key: e.key.clone(),
            name: self.name(e),
            can_open: e.path.is_some(),
            running: e.windows.len(),
            pinned: e.pinned.is_some(),
            special: e.special,
            file,
        })
    }

    pub fn on_menu(&mut self, spec: &MenuSpec, choice: u32) -> Option<DockAction> {
        let i = self.entries.iter().position(|e| e.key == spec.key)?;
        let choice = [
            MenuChoice::Open,
            MenuChoice::NewWindow,
            MenuChoice::Pin,
            MenuChoice::Unpin,
            MenuChoice::ShowInExplorer,
            MenuChoice::Close,
            MenuChoice::Settings,
            MenuChoice::EmptyBin,
        ]
        .into_iter()
        .find(|c| *c as u32 == choice)?;
        match choice {
            MenuChoice::Open if self.entries[i].special == Some(Special::Apps) => self.click(i),
            MenuChoice::Open | MenuChoice::NewWindow => self.launch(i, &[]),
            MenuChoice::Pin => {
                let path = self.entries[i].path.clone()?;
                let mut items = self.cfg.items.clone();
                items.push(DockItem { path, name: String::new() });
                return Some(DockAction::SetItems(items));
            }
            MenuChoice::Unpin => {
                let k = self.entries[i].pinned?;
                let mut items = self.cfg.items.clone();
                items.remove(k);
                return Some(DockAction::SetItems(items));
            }
            MenuChoice::ShowInExplorer => {
                if let Some(file) = &spec.file {
                    unsafe {
                        let params = HSTRING::from(format!("/select,\"{file}\""));
                        let _ = windows::Win32::UI::Shell::ShellExecuteW(
                            None,
                            w!("open"),
                            w!("explorer.exe"),
                            &params,
                            None,
                            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                        );
                    }
                }
            }
            MenuChoice::EmptyBin => return Some(DockAction::EmptyBin),
            MenuChoice::Close => apps::close(&self.entries[i].windows),
            MenuChoice::Settings => return Some(DockAction::OpenSettings),
        }
        None
    }

    /// The look of the menu bar (color, border and opacity), or its own with `None`.
    pub fn set_look(&mut self, look: Option<(Color, Color, f32)>) {
        if self.look != look {
            self.look = look;
            self.dirty = true;
        }
    }

    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn is_visible(&self) -> bool {
        self.window_visible
    }
}

impl Entry {
    fn new(key: String) -> Self {
        Self {
            key,
            special: None,
            pinned: None,
            path: None,
            fallback: None,
            custom_name: None,
            windows: Vec::new(),
            bounce: None,
            left: 0.0,
            size: 0.0,
            placed: false,
            appear: if theme::reduced_motion() { 1.0 } else { 0.0 },
        }
    }
}

/// Shows an icon's context menu (blocks until something is chosen) and returns
/// the chosen option. It is called without the state borrowed.
pub fn show_menu(hwnd: HWND, spec: &MenuSpec) -> Option<u32> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let add = |id: MenuChoice, text: &str| {
            let _ = AppendMenuW(menu, MF_STRING, id as usize, &HSTRING::from(text));
        };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(spec.name.as_str()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        if spec.special.is_some() {
            add(MenuChoice::Open, t!("Open"));
            if spec.special == Some(Special::Bin) {
                add(MenuChoice::EmptyBin, t!("Empty the Recycle Bin"));
            }
        } else if spec.can_open {
            if spec.running > 0 {
                add(MenuChoice::NewWindow, t!("New window|Dock menu"));
            } else {
                add(MenuChoice::Open, t!("Open"));
            }
        }
        if spec.pinned {
            add(MenuChoice::Unpin, t!("Remove from Dock"));
        } else if spec.can_open && spec.special.is_none() {
            add(MenuChoice::Pin, t!("Pin to Dock"));
        }
        if spec.file.is_some() {
            add(MenuChoice::ShowInExplorer, t!("Show in File Explorer"));
        }
        if spec.running > 0 {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let text = if spec.running == 1 { t!("Close window").to_string() } else { tf!("Close all {} windows", spec.running) };
            add(MenuChoice::Close, &text);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        add(MenuChoice::Settings, t!("Dock settings…"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Without this the menu doesn't close when clicking outside.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None).0 as u32;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        (chosen != 0).then_some(chosen)
    }
}

// ---------------------------------------------------------------------------
// Scene and drawing (without state: what is seen in this frame)

struct IconDraw {
    rect: Rect,
    bitmap: Option<ID2D1Bitmap>,
    letter: char,
    opacity: f32,
    dot: Option<(f32, f32)>,
    /// Kyse draws it: the grid with every app.
    apps: bool,
}

struct Scene {
    shelf: Rect,
    radius: f32,
    opacity: f32,
    catch: Rect,
    separators: Vec<Rect>,
    icons: Vec<IconDraw>,
    drag_icon: Option<IconDraw>,
    label: Option<(String, Rect, f32)>,
    poof: Option<(Rect, Option<ID2D1Bitmap>, f32)>,
    bg: Color,
    border: Color,
    label_bg: Color,
    label_fg: Color,
    dot: Color,
    radius_icon: f32,
}

impl Scene {
    /// Everything drawn in this frame (in DIPs of the window).
    fn bounds(&self) -> Rect {
        let mut b = union_rect(self.catch, self.shelf);
        for icon in self.icons.iter().chain(self.drag_icon.iter()) {
            b = union_rect(b, icon.rect);
        }
        if let Some((_, r, _)) = &self.label {
            b = union_rect(b, *r);
        }
        if let Some((r, _, _)) = &self.poof {
            // It grows and lets out little balls around it.
            let grow = (r.right - r.left) * 0.9 + 6.0;
            b = union_rect(b, crate::gfx::inflate(*r, grow));
        }
        b
    }
}

fn union_rect(a: Rect, b: Rect) -> Rect {
    rect(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
}

/// Union of two areas in px (an empty one doesn't count).
fn union(a: RECT, b: RECT) -> RECT {
    let empty = |r: &RECT| r.right <= r.left || r.bottom <= r.top;
    match (empty(&a), empty(&b)) {
        (true, _) => b,
        (_, true) => a,
        _ => RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) },
    }
}

fn draw(p: &crate::gfx::Painter, s: &Scene) {
    // Invisible, but receives the mouse (minimum alpha).
    p.fill_round_rect(s.catch, 0.0, rgba(0.0, 0.0, 0.0, 0.01), 1.0);
    p.fill_round_rect(s.shelf, s.radius, s.bg, s.opacity);
    p.stroke_round_rect(crate::gfx::inflate(s.shelf, -0.5), s.radius - 0.5, s.border, 1.0, 1.0);
    for sep in &s.separators {
        p.fill_round_rect(*sep, 0.5, s.border, 1.0);
    }
    for icon in s.icons.iter().chain(s.drag_icon.iter()) {
        draw_icon(p, icon, s);
    }
    for icon in &s.icons {
        if let Some((x, y)) = icon.dot {
            p.fill_circle(x, y, 2.0, s.dot, icon.opacity);
        }
    }
    if let Some((r, bitmap, t)) = &s.poof {
        // "Poof": the icon grows and fades among a few little balls.
        let grow = 1.0 + 0.4 * t;
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let half = (r.right - r.left) / 2.0 * grow;
        if let Some(b) = bitmap {
            p.bitmap(b, rect(cx - half, cy - half, cx + half, cy + half), (1.0 - t) * 0.8);
        }
        for k in 0..6 {
            let a = k as f32 / 6.0 * std::f32::consts::TAU;
            let d = half * (0.6 + 0.9 * t);
            p.fill_circle(cx + a.cos() * d, cy + a.sin() * d, 4.0 * (1.0 - t) + 1.0, s.label_fg, (1.0 - t) * 0.5);
        }
    }
    if let Some((text, r, alpha)) = &s.label {
        let r = *r;
        p.fill_round_rect(r, 8.0, s.label_bg, *alpha);
        p.stroke_round_rect(crate::gfx::inflate(r, -0.5), 7.5, s.border, *alpha, 1.0);
        p.text(text, Font::Body, r, Align::Center, s.label_fg, *alpha);
    }
}

fn draw_icon(p: &crate::gfx::Painter, icon: &IconDraw, s: &Scene) {
    match &icon.bitmap {
        None if icon.apps => draw_apps_icon(p, icon.rect, icon.opacity),
        Some(b) => p.bitmap(b, icon.rect, icon.opacity),
        None => {
            // While it loads (or if it has none): a square with the initial.
            let side = icon.rect.right - icon.rect.left;
            p.fill_round_rect(icon.rect, s.radius_icon * side / 48.0, s.border, icon.opacity);
            p.text(&icon.letter.to_string(), Font::Title, icon.rect, Align::Center, s.label_fg, icon.opacity);
        }
    }
}

/// A light tile with nine colored squares.
fn draw_apps_icon(p: &crate::gfx::Painter, r: Rect, opacity: f32) {
    const COLORS: [u32; 9] = [0xFF5F57, 0xFFBD2E, 0x28C840, 0x0A84FF, 0xBF5AF2, 0xFF9F0A, 0x64D2FF, 0xFF375F, 0x8E8E93];
    let side = r.right - r.left;
    // The icons of the apps leave a little room around them too.
    let tile = crate::gfx::inflate(r, -side * 0.06);
    let side = tile.right - tile.left;
    p.fill_round_rect(tile, side * 0.23, rgba(0.93, 0.93, 0.95, 1.0), opacity);
    p.stroke_round_rect(tile, side * 0.23, rgba(0.0, 0.0, 0.0, 0.12), opacity, 1.0);
    let (dot, step) = (side * 0.19, side * 0.255);
    let start = (side - 2.0 * step - dot) / 2.0;
    for (i, c) in COLORS.iter().enumerate() {
        let (x, y) = (tile.left + start + (i % 3) as f32 * step, tile.top + start + (i / 3) as f32 * step);
        let part = |shift: u32| ((c >> shift) & 0xFF) as f32 / 255.0;
        p.fill_round_rect(rect(x, y, x + dot, y + dot), dot * 0.28, rgba(part(16), part(8), part(0), 1.0), opacity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kyses_own_icons_stay_at_the_ends() {
        let mut dock = Dock::new(HWND::default(), HWND::default()).unwrap();
        let item = |path: &str| DockItem { path: path.into(), name: String::new() };
        dock.cfg = DockConfig { all_apps: true, downloads: true, bin: true, items: vec![item("a.lnk"), item("b.lnk")], ..Default::default() };
        let exe = Some("c.exe".to_string());
        dock.running = vec![apps::Running { id: apps::AppId { aumid: None, exe: exe.clone() }, windows: vec![1], aumid: None, exe }];
        dock.rebuild();
        let kinds: Vec<_> = dock.entries.iter().map(|e| e.special).collect();
        assert_eq!(kinds, [Some(Special::Apps), None, None, None, Some(Special::Downloads), Some(Special::Bin)]);
        assert_eq!(dock.separators, [3, 4]);
        // Dropped past either end, what is pinned stays between them.
        dock.press = None;
        for (main, order) in [(-4000.0, ["b.lnk", "a.lnk"]), (4000.0, ["a.lnk", "b.lnk"])] {
            let from = if main < 0.0 { 2 } else { 1 };
            let moved = dock.finish_drag(Drag { entry: from, main, cross: 10.0 });
            let items = match moved {
                Some(DockAction::SetItems(items)) => items,
                _ => panic!("nothing moved"),
            };
            let paths: Vec<_> = items.iter().map(|i| i.path.as_str()).collect();
            assert_eq!(paths, if main < 0.0 { order } else { ["b.lnk", "a.lnk"] });
        }
    }

    #[test]
    fn a_drag_survives_apps_opening_and_closing() {
        let app = |name: &str, window| apps::Running {
            id: apps::AppId { aumid: None, exe: Some(name.into()) },
            windows: vec![window],
            aumid: None,
            exe: Some(name.into()),
        };
        let mut dock = Dock::new(HWND::default(), HWND::default()).unwrap();
        dock.running = vec![app("a.exe", 1), app("b.exe", 2), app("c.exe", 3)];
        dock.rebuild();
        dock.press = Some((2, 0.0, 0.0));
        dock.drag = Some(Drag { entry: 2, main: 0.0, cross: 0.0 });
        dock.hover_entry = Some(0);
        // The first one closes: what is dragged is now the second.
        dock.running.remove(0);
        dock.rebuild();
        assert_eq!(dock.drag.as_ref().map(|d| d.entry), Some(1));
        assert_eq!((dock.press.map(|p| p.0), dock.hover_entry), (Some(1), None));
        // And if the dragged one closes, nothing is left in the air.
        dock.running.pop();
        dock.rebuild();
        assert!(dock.drag.is_none() && dock.press.is_none());
    }

    #[test]
    fn dirty_zones_join_and_skip_empty_ones() {
        let a = RECT { left: 10, top: 10, right: 20, bottom: 20 };
        let b = RECT { left: 15, top: 5, right: 40, bottom: 12 };
        let u = union(a, b);
        assert_eq!((u.left, u.top, u.right, u.bottom), (10, 5, 40, 20));
        let empty = RECT::default();
        assert_eq!(union(empty, a).right, 20);
        assert_eq!(union(a, empty).left, 10);
    }
}
