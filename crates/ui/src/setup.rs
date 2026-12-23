//! The window for installing, updating and removing Kyse, with the colors, the
//! logo and the controls of the rest of the app. On the left is the pocket
//! knife: closed at the beginning, and it opens while installing. Here it only
//! draws and asks; what touches files is done by the app ([`Work`]).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::icon::Logo;
use kyse_core::{AppearanceConfig, UiTheme};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW, PostQuitMessage, SetCursor, SetForegroundWindow,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, HTCAPTION, HTCLIENT, IDC_ARROW, IDC_HAND, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW,
    WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETOBJECT, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_NCMOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER,
};

use crate::anim::{approach, Spring};
use crate::gfx::{contains, rect, Align, Color, Font, Gfx, Painter, Rect, Surface};
use crate::theme::{size, Palette};
use crate::uia::{Node, Role, Shared};
use crate::{glyph, widgets};

const WIDTH: f32 = 680.0;
const HEIGHT: f32 = 420.0;
/// The pocket knife's part.
const ART: f32 = 252.0;
const LEFT: f32 = ART + 36.0;
const RIGHT: f32 = WIDTH - 36.0;
/// Copying takes so little that the knife wouldn't be seen opening.
const AT_LEAST: Duration = Duration::from_millis(900);
const FRAME: u32 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Install,
    /// It is already installed: the files are replaced and nothing else.
    Update,
    Uninstall,
}

/// What was chosen in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub folder: PathBuf,
    pub desktop_shortcut: bool,
    /// When removing it, delete the settings too.
    pub forget: bool,
}

pub struct Plan {
    pub kind: Kind,
    pub version: &'static str,
    pub choices: Choices,
    /// There are Windows changes made from Kyse that stay when it is removed.
    pub tweaks_left: bool,
}

/// Does the work; if something fails, the reason in one sentence.
pub type Work = Arc<dyn Fn(&Choices) -> Result<(), String> + Send + Sync>;

pub struct Jobs {
    /// Ask for another folder.
    pub pick_folder: fn(&Path) -> Option<PathBuf>,
    pub work: Work,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Ready,
    Working,
    Done,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    Folder,
    Option,
    Primary,
}

/// What is drawn, with its place.
enum El {
    Title(Rect, &'static str),
    Text(Rect, String),
    /// Small print.
    Note(Rect, String),
    Card(Rect),
    Folder { row: Rect, button: Rect },
    Option { row: Rect, toggle: Rect, icon: char, label: &'static str, sub: &'static str },
    Progress(Rect),
    Primary(Rect, &'static str),
    Close(Rect),
}

struct Setup {
    hwnd: HWND,
    plan: Plan,
    work: Work,
    pick: fn(&Path) -> Option<PathBuf>,
    step: Step,
    /// It was closed with the button to open Kyse.
    open: bool,
    gfx: Gfx,
    surface: Surface,
    pal: Palette,
    scale: f32,
    hover: Option<Hit>,
    focus: Option<Hit>,
    focus_visible: bool,
    /// Each blade, from 0 (closed) to 100.
    blades: [Spring; 2],
    knob: f32,
    fade: f32,
    clock: Instant,
    last: Instant,
    dirty: bool,
    done: Option<Receiver<Result<(), String>>>,
    acc: Shared,
    targets: Vec<Option<Hit>>,
}

thread_local! {
    static STATE: RefCell<Option<Setup>> = const { RefCell::new(None) };
}

/// Without borrowing the state twice: a Windows dialog opened from here also
/// sends messages to this window.
fn with<R>(f: impl FnOnce(&mut Setup) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

/// The logo's colors, light or dark like Windows.
fn palette() -> Palette {
    let theme = if crate::theme::system_uses_light_theme() { UiTheme::KyseLight } else { UiTheme::KyseDark };
    Palette::with(&AppearanceConfig { theme, ..Default::default() })
}

/// The Windows language, if it is there; if not, English.
pub fn use_system_language() {
    kyse_core::i18n::set_language(crate::theme::system_language().unwrap_or_default());
}

/// Shows the window and waits for it to close. Returns what was chosen if it
/// was carried out, and whether Kyse has to be opened.
pub fn run(plan: Plan, jobs: Jobs) -> Result<Option<(Choices, bool)>> {
    crate::theme::refresh_motion();
    let pal = palette();
    let title = heading(plan.kind, &Step::Ready);
    let hwnd = crate::window::create_setup(Some(wndproc), title, pal.dark)?;
    let mut setup = Setup::new(hwnd, plan, jobs, pal)?;
    unsafe {
        setup.resize(GetDpiForWindow(hwnd) as f32 / 96.0)?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut info);
        let (w, h) = (setup.surface.width, setup.surface.height);
        let area = info.rcWork;
        let _ = SetWindowPos(hwnd, None, (area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2, w, h, SWP_NOZORDER);
        setup.render();
        STATE.set(Some(setup));
        SetTimer(hwnd, 1, FRAME, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let setup = STATE.take();
    Ok(setup.filter(|s| s.step == Step::Done).map(|s| (s.plan.choices, s.open)))
}

fn heading(kind: Kind, step: &Step) -> &'static str {
    match (kind, step) {
        (Kind::Install, Step::Ready) => t!("Instalar Kyse"),
        (Kind::Install, Step::Working) => t!("Instalando Kyse…"),
        (Kind::Install, Step::Done) => t!("Kyse está listo"),
        (Kind::Install, Step::Failed(_)) => t!("No se pudo instalar"),
        (Kind::Update, Step::Ready) => t!("Actualizar Kyse"),
        (Kind::Update, Step::Working) => t!("Actualizando Kyse…"),
        (Kind::Update, Step::Done) => t!("Kyse está al día"),
        (Kind::Update, Step::Failed(_)) => t!("No se pudo actualizar"),
        (Kind::Uninstall, Step::Ready) => t!("Quitar Kyse"),
        (Kind::Uninstall, Step::Working) => t!("Quitando Kyse…"),
        (Kind::Uninstall, Step::Done) => t!("Kyse ya no está"),
        (Kind::Uninstall, Step::Failed(_)) => t!("No se pudo quitar"),
    }
}

fn explanation(plan: &Plan, step: &Step) -> String {
    match (plan.kind, step) {
        (_, Step::Failed(why)) => why.clone(),
        (Kind::Install, Step::Ready) => t!("Una isla, un Dock, un buscador y muchas herramientas más para tu escritorio.").into(),
        (Kind::Install, Step::Done) => t!("Lo encuentras en el menú Inicio y, mientras está abierto, junto al reloj.").into(),
        (Kind::Update, Step::Ready) => t!("Si Kyse está abierto, se cierra un momento. Tus ajustes se quedan como están.").into(),
        (Kind::Update, Step::Done) => t!("Tus ajustes están como los dejaste.").into(),
        (Kind::Uninstall, Step::Ready) => t!("Kyse se cierra y sus archivos se borran de este PC.").into(),
        (Kind::Uninstall, Step::Done) => t!("Gracias por haberlo probado.").into(),
        (_, Step::Working) => t!("Son unos segundos.").into(),
    }
}

impl Setup {
    fn new(hwnd: HWND, plan: Plan, jobs: Jobs, pal: Palette) -> Result<Self> {
        let start = if plan.kind == Kind::Uninstall { 100.0 } else { 0.0 };
        let acc = Shared::default();
        acc.lock().unwrap_or_else(|e| e.into_inner()).hwnd = hwnd.0 as isize;
        Ok(Self {
            hwnd,
            plan,
            work: jobs.work,
            pick: jobs.pick_folder,
            step: Step::Ready,
            open: false,
            gfx: Gfx::new(96.0)?,
            surface: Surface::new(1, 1)?,
            pal,
            scale: 1.0,
            hover: None,
            focus: Some(Hit::Primary),
            focus_visible: false,
            blades: [Spring::new(start), Spring::new(start)],
            knob: 0.0,
            fade: 1.0,
            clock: Instant::now(),
            last: Instant::now(),
            dirty: true,
            done: None,
            acc,
            targets: Vec::new(),
        })
    }

    fn resize(&mut self, scale: f32) -> Result<()> {
        // The Windows text size enlarges everything, as in Settings.
        self.scale = scale * if self.hwnd.is_invalid() { 1.0 } else { crate::theme::text_scale() };
        self.surface = Surface::new((WIDTH * self.scale).round() as i32, (HEIGHT * self.scale).round() as i32)?;
        self.gfx.reset(96.0 * self.scale)?;
        self.dirty = true;
        Ok(())
    }

    fn option_on(&self) -> bool {
        if self.plan.kind == Kind::Uninstall { self.plan.choices.forget } else { self.plan.choices.desktop_shortcut }
    }

    /// Everything on the right, from top to bottom.
    fn elements(&self) -> Vec<El> {
        let mut out = Vec::new();
        let kind = self.plan.kind;
        if self.step != Step::Working {
            out.push(El::Close(rect(WIDTH - 46.0, 0.0, WIDTH, 32.0)));
        }
        out.push(El::Title(rect(LEFT, 62.0, RIGHT, 100.0), heading(kind, &self.step)));
        let text = explanation(&self.plan, &self.step);
        let lines = crate::gfx::lines(Font::Label, &text, RIGHT - LEFT).clamp(1, 7) as f32;
        out.push(El::Text(rect(LEFT, 106.0, RIGHT, 106.0 + lines * 20.0 + 2.0), text));
        let mut y = 106.0 + lines * 20.0 + 22.0;
        let button = rect(RIGHT - widgets::button_width(self.primary(), 128.0), HEIGHT - 68.0, RIGHT, HEIGHT - 36.0);
        match self.step {
            Step::Ready => {
                let rows = 1.0 + f32::from(kind == Kind::Install);
                if kind != Kind::Update {
                    out.push(El::Card(rect(LEFT, y, RIGHT, y + rows * 60.0)));
                }
                if kind == Kind::Install {
                    let change = widgets::button_width(t!("Cambiar"), 0.0) - 20.0;
                    let row = rect(LEFT, y, RIGHT, y + 60.0);
                    out.push(El::Folder { row, button: rect(RIGHT - 12.0 - change, y + 15.0, RIGHT - 12.0, y + 45.0) });
                    y += 60.0;
                }
                let option = match kind {
                    Kind::Install => Some((glyph::DESKTOP_ICONS, t!("Icono en el escritorio"), t!("En el menú Inicio aparece siempre"))),
                    Kind::Update => None,
                    Kind::Uninstall => Some((glyph::DELETE, t!("Borrar también mis ajustes"), t!("Con las notas y lo que fijaste del portapapeles"))),
                };
                if let Some((icon, label, sub)) = option {
                    let row = rect(LEFT, y, RIGHT, y + 60.0);
                    out.push(El::Option { row, toggle: rect(RIGHT - 52.0, y + 20.0, RIGHT - 12.0, y + 40.0), icon, label, sub });
                    y += 60.0;
                }
                let note = match kind {
                    Kind::Uninstall if self.plan.tweaks_left => {
                        t!("Hay cambios en Ajustes › Rendimiento que se quedan en Windows. Si no los quieres, apágalos antes de quitar Kyse.").into()
                    }
                    Kind::Uninstall => String::new(),
                    _ => {
                        let version = self.plan.version;
                        tf!("Versión {version}. No pide permisos de administrador.")
                    }
                };
                if !note.is_empty() {
                    out.push(El::Note(rect(LEFT, y + 12.0, RIGHT, y + 60.0), note));
                }
                out.push(El::Primary(button, self.primary()));
            }
            Step::Working => out.push(El::Progress(rect(LEFT, y, RIGHT, y + 4.0))),
            Step::Done | Step::Failed(_) => out.push(El::Primary(button, self.primary())),
        }
        out
    }

    fn primary(&self) -> &'static str {
        match (&self.step, self.plan.kind) {
            (Step::Failed(_), _) => t!("Probar otra vez"),
            (Step::Done, Kind::Uninstall) => t!("Cerrar"),
            (Step::Done, _) => t!("Abrir Kyse"),
            (_, Kind::Install) => t!("Instalar"),
            (_, Kind::Update) => t!("Actualizar"),
            (_, Kind::Uninstall) => t!("Quitar"),
        }
    }

    fn hits(&self) -> Vec<(Hit, Rect)> {
        let mut out: Vec<(Hit, Rect)> = self
            .elements()
            .iter()
            .filter_map(|el| match el {
                El::Folder { button, .. } => Some((Hit::Folder, *button)),
                El::Option { row, .. } => Some((Hit::Option, *row)),
                El::Primary(r, _) => Some((Hit::Primary, *r)),
                El::Close(r) => Some((Hit::Close, *r)),
                _ => None,
            })
            .collect();
        // With the Tab key, close goes last.
        out.sort_by_key(|(hit, _)| *hit == Hit::Close);
        out
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits().into_iter().find(|(_, r)| contains(r, x, y)).map(|(hit, _)| hit)
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.fade = 0.0;
        self.hover = None;
        self.focus = Some(Hit::Primary);
        self.dirty = true;
    }

    fn start(&mut self) {
        let (tx, rx) = channel();
        let (work, choices) = (self.work.clone(), self.plan.choices.clone());
        self.done = Some(rx);
        self.go(Step::Working);
        std::thread::spawn(move || {
            let begin = Instant::now();
            let result = work(&choices);
            if !crate::theme::reduced_motion() {
                std::thread::sleep(AT_LEAST.saturating_sub(begin.elapsed()));
            }
            let _ = tx.send(result);
        });
    }

    /// Where each blade is heading: the first while working, the second when
    /// finished. If it fails, they go back to how they were.
    fn blade_targets(&self) -> [f32; 2] {
        let turned = match self.step {
            Step::Ready | Step::Failed(_) => [false, false],
            Step::Working => [true, false],
            Step::Done => [true, true],
        };
        match self.plan.kind {
            // When removing it, it closes, starting with the other one.
            Kind::Uninstall => [!turned[1], !turned[0]],
            _ => turned,
        }
        .map(|open| if open { 100.0 } else { 0.0 })
    }

    fn tick(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        if let Some(result) = self.done.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.done = None;
            self.go(match result {
                Ok(()) => Step::Done,
                Err(why) => Step::Failed(why),
            });
        }
        let mut moving = false;
        let (targets, on) = (self.blade_targets(), self.option_on());
        for (blade, target) in self.blades.iter_mut().zip(targets) {
            // Slower than the controls: it is what there is to look at.
            moving |= blade.step(target, dt * 0.55);
        }
        moving |= approach(&mut self.knob, if on { 1.0 } else { 0.0 }, dt, 20.0);
        moving |= approach(&mut self.fade, 1.0, dt, 14.0);
        moving |= self.step == Step::Working && !crate::theme::reduced_motion();
        if moving || self.dirty {
            self.render();
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    fn render(&mut self) {
        let elements = self.elements();
        let Self { gfx, surface, pal, blades, hover, focus, focus_visible, knob, fade, clock, plan, .. } = self;
        let option = if plan.kind == Kind::Uninstall { plan.choices.forget } else { plan.choices.desktop_shortcut };
        let focused = |hit: Hit| *focus_visible && *focus == Some(hit);
        let result = gfx.frame(surface, |p| {
            p.fill_round_rect(rect(0.0, 0.0, WIDTH, HEIGHT), 0.0, pal.surface, 1.0);
            knife(p, pal, blades.map(|b| b.value / 100.0));
            // What is new comes in from the right, very slightly.
            for el in &elements {
                let alpha = if matches!(el, El::Close(_)) { 1.0 } else { *fade };
                let old = p.enter((1.0 - alpha) * 10.0, 0.0, 1.0, alpha);
                draw(p, pal, el, plan, *hover, &focused, (option, *knob), clock.elapsed().as_secs_f32());
                p.leave(old);
            }
        });
        if let Err(err) = result {
            tracing::warn!("no pude dibujar el instalador: {err:#}");
        }
        self.dirty = false;
        self.describe(&elements);
    }

    /// What screen readers read.
    fn describe(&mut self, elements: &[El]) {
        let (mut nodes, mut targets) = (Vec::new(), Vec::new());
        let mut push = |name: &str, help: &str, role: Role, r: Rect, hit: Option<Hit>| {
            let rect = crate::tooltip::px(r, self.scale);
            nodes.push(Node { name: name.into(), help: help.into(), role, rect, enabled: true, offscreen: false });
            targets.push(hit);
        };
        for el in elements {
            match el {
                El::Title(r, text) => push(text, "", Role::Heading, *r, None),
                El::Text(r, text) | El::Note(r, text) => push(text, "", Role::Text, *r, None),
                El::Folder { button, .. } => {
                    let folder = self.plan.choices.folder.display().to_string();
                    push(t!("Cambiar la carpeta"), &folder, Role::Button, *button, Some(Hit::Folder));
                }
                El::Option { row, label, sub, .. } => push(label, sub, Role::Toggle(self.option_on()), *row, Some(Hit::Option)),
                El::Primary(r, label) => push(label, "", Role::Button, *r, Some(Hit::Primary)),
                El::Close(r) => push(t!("Cerrar"), "", Role::Button, *r, Some(Hit::Close)),
                El::Card(_) | El::Progress(_) => {}
            }
        }
        // While it works there is nothing to press: the title is read.
        let focus = targets.iter().position(|t| t.is_some() && *t == self.focus).or(Some(0));
        let title = nodes.first().map(|n| n.name.clone());
        let (moved, toggled) = {
            let mut tree = self.acc.lock().unwrap_or_else(|e| e.into_inner());
            let toggled = focus.filter(|i| {
                matches!((tree.nodes.get(*i).map(|n| &n.role), &nodes[*i].role), (Some(Role::Toggle(a)), Role::Toggle(b)) if a != b)
            });
            let moved = tree.focus != focus || tree.nodes.first().map(|n| n.name.clone()) != title;
            tree.nodes = nodes;
            tree.focus = focus;
            (moved, toggled)
        };
        self.targets = targets;
        if let Some(i) = focus.filter(|_| moved) {
            crate::uia::raise_focus(&self.acc, i);
        }
        if let Some(i) = toggled {
            crate::uia::raise_toggled(&self.acc, i, self.option_on());
        }
    }

    fn move_focus(&mut self, back: bool) {
        let hits = self.hits();
        if hits.is_empty() {
            return;
        }
        let now = hits.iter().position(|(h, _)| Some(*h) == self.focus);
        let n = hits.len();
        let next = now.map_or(0, |i| if back { (i + n - 1) % n } else { (i + 1) % n });
        // The first time it is seen where it is, without moving.
        self.focus = Some(if self.focus_visible { hits[next].0 } else { hits[now.unwrap_or(0)].0 });
        self.focus_visible = true;
        self.dirty = true;
    }

    /// Press something. Returns what has to be done once the state is given back.
    fn press(&mut self, hit: Hit) -> After {
        self.dirty = true;
        if !self.hits().iter().any(|(h, _)| *h == hit) {
            return After::Nothing;
        }
        self.focus = Some(hit);
        match (hit, &self.step) {
            (Hit::Close, _) => After::Close,
            (Hit::Folder, _) => After::Pick(self.pick, self.plan.choices.folder.clone()),
            (Hit::Option, _) => {
                let c = &mut self.plan.choices;
                let on = if self.plan.kind == Kind::Uninstall { &mut c.forget } else { &mut c.desktop_shortcut };
                *on = !*on;
                After::Nothing
            }
            (Hit::Primary, Step::Done) => {
                self.open = self.plan.kind != Kind::Uninstall;
                After::Close
            }
            (Hit::Primary, _) => {
                self.start();
                After::Nothing
            }
        }
    }
}

enum After {
    Nothing,
    Close,
    Pick(fn(&Path) -> Option<PathBuf>, PathBuf),
}

fn follow(hwnd: HWND, after: Option<After>) {
    match after {
        Some(After::Close) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        Some(After::Pick(pick, now)) => {
            // With the dialog open, this window waits.
            let folder = unsafe {
                let _ = EnableWindow(hwnd, false);
                let folder = pick(&now);
                let _ = EnableWindow(hwnd, true);
                let _ = SetForegroundWindow(hwnd);
                folder
            };
            if let Some(folder) = folder {
                with(|s| {
                    s.plan.choices.folder = folder;
                    s.dirty = true;
                });
            }
        }
        _ => {}
    }
}

/// The logo's pocket knife: the handle moves aside and the blades come out from
/// behind it.
fn knife(p: &Painter, pal: &Palette, open: [f32; 2]) {
    let logo = if pal.dark { Logo::Dark } else { Logo::Main };
    let pieces = logo.pieces();
    let tint = |c: [u8; 3]| Color { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: 1.0 };
    let [ground, handle, top, bottom] = pieces.as_slice() else { return };
    // Inside, the logo's background; a thin edge separates it from the rest of the
    // window.
    p.fill_round_rect(rect(0.0, 0.0, ART, HEIGHT), 0.0, tint(ground.1), 1.0);
    p.fill_round_rect(rect(ART - 1.0, 0.0, ART, HEIGHT), 0.0, pal.stroke, 1.0);
    const SCALE: f32 = 1.72;
    // Closed, the handle is in the center; open, where the K has it.
    let aside = 28.6 * (1.0 - open[0].max(open[1]).clamp(0.0, 1.1));
    let (cx, cy) = (ART / 2.0, HEIGHT / 2.0);
    let place = |x: f32, y: f32| (cx + (x + aside - 64.0) * SCALE, cy + (y - 64.0) * SCALE);
    let blade = |piece: &(Vec<(f32, f32)>, [u8; 3]), t: f32, (px, py): (f32, f32), turn: f32, small: f32, (dx, dy): (f32, f32)| {
        let shut = 1.0 - t;
        if shut >= 0.999 {
            return;
        }
        let (sin, cos) = (turn * shut).to_radians().sin_cos();
        let k = 1.0 - (1.0 - small) * shut.clamp(0.0, 1.0);
        let points: Vec<(f32, f32)> = piece
            .0
            .iter()
            .map(|&(x, y)| {
                let (vx, vy) = ((x - px) * k, (y - py) * k);
                place(px + vx * cos - vy * sin + dx * shut, py + vx * sin + vy * cos + dy * shut)
            })
            .collect();
        p.polygon(&points, tint(piece.1), 1.0);
    };
    blade(bottom, open[1], (54.1, 77.0), 45.0, 0.5, (-21.4, -25.0));
    blade(top, open[0], (54.1, 68.4), -47.5, 0.66, (-20.7, 10.0));
    let points: Vec<(f32, f32)> = handle.0.iter().map(|&(x, y)| place(x, y)).collect();
    p.polygon(&points, tint(handle.1), 1.0);
}

fn draw(p: &Painter, pal: &Palette, el: &El, plan: &Plan, hover: Option<Hit>, focused: &dyn Fn(Hit) -> bool, (on, knob): (bool, f32), time: f32) {
    match el {
        El::Title(r, text) => p.text(text, Font::Display, *r, Align::Left, pal.text, 1.0),
        El::Text(r, text) => p.paragraph(text, Font::Label, *r, pal.text_secondary, 1.0),
        El::Note(r, text) => p.paragraph(text, Font::Caption, *r, pal.text_tertiary, 1.0),
        El::Card(r) => {
            p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.layer, 1.0);
            p.stroke_round_rect(crate::gfx::inflate(*r, -0.5), size::RADIUS_CONTROL - 0.5, pal.stroke, 1.0, 1.0);
        }
        El::Folder { row, button } => {
            icon(p, pal, *row, glyph::FOLDER);
            let folder = plan.choices.folder.display().to_string();
            let right = button.left - 12.0;
            let cy = (row.top + row.bottom) / 2.0;
            p.text(t!("Carpeta"), Font::Label, rect(row.left + 48.0, cy - 20.0, right, cy + 1.0), Align::Left, pal.text, 1.0);
            let shown = shorten(&folder, |s| p.measure(Font::Caption, s) <= right - row.left - 48.0);
            p.text(&shown, Font::Caption, rect(row.left + 48.0, cy + 2.0, right, cy + 20.0), Align::Left, pal.text_secondary, 1.0);
            let fill = if hover == Some(Hit::Folder) { pal.control_strong } else { pal.control };
            p.fill_round_rect(*button, size::RADIUS_CONTROL, fill, 1.0);
            p.stroke_round_rect(crate::gfx::inflate(*button, -0.5), size::RADIUS_CONTROL - 0.5, pal.stroke, 1.0, 1.0);
            p.text(t!("Cambiar"), Font::Body, *button, Align::Center, pal.text, 1.0);
            if focused(Hit::Folder) {
                widgets::focus_ring(p, pal, *button);
            }
        }
        El::Option { row, toggle, icon: glyph, label, sub } => {
            if plan.kind == Kind::Install {
                p.fill_round_rect(rect(row.left + 1.0, row.top, row.right - 1.0, row.top + 1.0), 0.0, pal.divider, 1.0);
            }
            if hover == Some(Hit::Option) {
                p.fill_round_rect(crate::gfx::inflate(*row, -4.0), size::RADIUS_CONTROL - 2.0, pal.hover, 1.0);
            }
            icon(p, pal, *row, *glyph);
            widgets::row_text(p, label, sub, (row.left + 48.0, toggle.left - 12.0), (row.top + row.bottom) / 2.0, pal.text, pal.text_secondary);
            widgets::toggle_switch(p, pal, *toggle, if crate::theme::reduced_motion() { f32::from(on) } else { knob }, true);
            if focused(Hit::Option) {
                widgets::focus_ring(p, pal, crate::gfx::inflate(*row, -4.0));
            }
        }
        El::Progress(r) => {
            p.fill_round_rect(*r, 2.0, pal.control, 1.0);
            // It isn't known how much is left (and it is little): a mark that passes by.
            let width = r.right - r.left;
            let t = if crate::theme::reduced_motion() { 0.5 } else { (time * 0.9).fract() };
            let left = r.left - width * 0.35 + t * width * 1.35;
            p.push_clip(*r);
            p.fill_round_rect(rect(left.max(r.left), r.top, (left + width * 0.35).min(r.right), r.bottom), 2.0, pal.accent, 1.0);
            p.pop_clip();
        }
        El::Primary(r, label) => {
            p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.accent, if hover == Some(Hit::Primary) { 0.88 } else { 1.0 });
            p.text(label, Font::Body, *r, Align::Center, pal.on_accent, 1.0);
            if focused(Hit::Primary) {
                widgets::focus_ring(p, pal, *r);
            }
        }
        El::Close(r) => {
            // The Windows red, as in Settings.
            let over = hover == Some(Hit::Close);
            if over {
                p.fill_round_rect(*r, 0.0, crate::gfx::color(0.769, 0.169, 0.11), 1.0);
            }
            let fg = if over { crate::gfx::color(1.0, 1.0, 1.0) } else { pal.text };
            p.text(&glyph::CHROME_CLOSE.to_string(), Font::IconCaption, *r, Align::Center, fg, 1.0);
            if focused(Hit::Close) {
                widgets::focus_ring(p, pal, crate::gfx::inflate(*r, -4.0));
            }
        }
    }
}

fn icon(p: &Painter, pal: &Palette, row: Rect, icon: char) {
    p.text(&icon.to_string(), Font::Icon, rect(row.left + 12.0, row.top, row.left + 40.0, row.bottom), Align::Center, pal.text, 1.0);
}

/// A long path, without the middle part: the drive and the end are what
/// matters.
fn shorten(path: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.to_string();
    }
    let parts: Vec<&str> = path.split('\\').collect();
    for skip in 1..parts.len().saturating_sub(1) {
        let short = format!("{}\\…\\{}", parts[0], parts[1 + skip..].join("\\"));
        if fits(&short) {
            return short;
        }
    }
    path.to_string()
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let at = |lparam: LPARAM| ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        // The whole window is drawn here, the title bar too.
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        WM_NCHITTEST => {
            let (x, y) = at(lparam);
            let mut pt = POINT { x, y };
            let _ = ScreenToClient(hwnd, &mut pt);
            let hit = with(|s| s.hit(pt.x as f32 / s.scale, pt.y as f32 / s.scale)).flatten();
            // It is dragged from wherever there is nothing to press.
            return LRESULT(if hit.is_some() { HTCLIENT } else { HTCAPTION } as isize);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with(|s| s.surface.blit(hdc));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_TIMER => {
            with(Setup::tick);
            return LRESULT(0);
        }
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
            let (x, y) = at(lparam);
            with(|s| {
                let hover = if msg == WM_MOUSEMOVE { s.hit(x as f32 / s.scale, y as f32 / s.scale) } else { None };
                s.dirty |= hover != s.hover;
                s.hover = hover;
            });
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
            let hand = with(|s| s.hover.is_some_and(|h| h != Hit::Close)).unwrap_or(false);
            SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
            return LRESULT(1);
        }
        WM_LBUTTONUP => {
            let (x, y) = at(lparam);
            let after = with(|s| {
                s.focus_visible = false;
                s.hit(x as f32 / s.scale, y as f32 / s.scale).map(|hit| s.press(hit))
            });
            follow(hwnd, after.flatten());
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let after = with(|s| match vk {
                v if v == VK_TAB.0 => {
                    s.move_focus(GetKeyState(VK_SHIFT.0 as i32) < 0);
                    After::Nothing
                }
                // Holding Enter mustn't press the next button too.
                v if (v == VK_RETURN.0 || v == VK_SPACE.0) && lparam.0 & (1 << 30) == 0 => s.focus.map_or(After::Nothing, |hit| s.press(hit)),
                v if v == VK_ESCAPE.0 => s.press(Hit::Close),
                _ => After::Nothing,
            });
            follow(hwnd, after);
            return LRESULT(0);
        }
        WM_GETOBJECT if lparam.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId => {
            if let Some(root) = with(|s| crate::uia::root_provider(&s.acc)) {
                return windows::Win32::UI::Accessibility::UiaReturnRawElementProvider(hwnd, wparam, lparam, &root);
            }
        }
        crate::uia::WM_UIA_ACTION => {
            let after = with(|s| {
                let hit = s.targets.get(wparam.0).copied().flatten()?;
                if lparam.0 == crate::uia::ACT {
                    return Some(s.press(hit));
                }
                s.focus = Some(hit);
                s.focus_visible = true;
                s.dirty = true;
                None
            });
            follow(hwnd, after.flatten());
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let r = *(lparam.0 as *const RECT);
            let sized = with(|s| s.resize((wparam.0 & 0xFFFF) as f32 / 96.0).ok().map(|_| (s.surface.width, s.surface.height)));
            if let Some((w, h)) = sized.flatten() {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return LRESULT(0);
        }
        // While copying it can't be closed: it would be left half done.
        WM_CLOSE if with(|s| s.step == Step::Working).unwrap_or(false) => return LRESULT(0),
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(kind: Kind) -> Setup {
        let folder = PathBuf::from(r"C:\Users\Ana\AppData\Local\Programs\Kyse");
        let choices = Choices { folder, desktop_shortcut: true, forget: false };
        let plan = Plan { kind, version: kyse_core::APP_VERSION, choices, tweaks_left: true };
        let jobs = Jobs { pick_folder: |_| None, work: Arc::new(|_| Ok(())) };
        let pal = Palette::with(&AppearanceConfig { theme: UiTheme::KyseDark, ..Default::default() });
        Setup::new(HWND::default(), plan, jobs, pal).unwrap()
    }

    const KINDS: [Kind; 3] = [Kind::Install, Kind::Update, Kind::Uninstall];

    fn steps() -> [Step; 4] {
        [Step::Ready, Step::Working, Step::Done, Step::Failed(t!("Esa carpeta no vale. Elige otra.").into())]
    }

    #[test]
    fn it_only_does_what_was_pressed() {
        let mut s = setup(Kind::Install);
        assert!(matches!(s.press(Hit::Folder), After::Pick(..)));
        s.press(Hit::Option);
        assert!(!s.plan.choices.desktop_shortcut);
        assert_eq!(s.step, Step::Ready);
        s.press(Hit::Primary);
        assert_eq!(s.step, Step::Working);
        assert!(matches!(s.press(Hit::Close), After::Nothing), "a medias no se cierra");
        assert!(matches!(s.press(Hit::Primary), After::Nothing), "ni empieza dos veces");
        let result = s.done.take().unwrap().recv().unwrap();
        assert_eq!(result, Ok(()));
        s.go(Step::Done);
        assert!(matches!(s.press(Hit::Primary), After::Close) && s.open);
        let mut s = setup(Kind::Uninstall);
        s.press(Hit::Option);
        assert!(s.plan.choices.forget && s.plan.choices.desktop_shortcut);
        s.go(Step::Done);
        assert!(matches!(s.press(Hit::Primary), After::Close) && !s.open);
    }

    #[test]
    fn long_paths_keep_the_ends() {
        let fits = |n: usize| move |s: &str| s.chars().count() <= n;
        assert_eq!(shorten(r"C:\a\Kyse", fits(20)), r"C:\a\Kyse");
        assert_eq!(shorten(r"C:\Users\Ana\Programs\Kyse", fits(20)), r"C:\…\Programs\Kyse");
    }

    #[test]
    #[ignore = "cambia el idioma de todo el proceso: `-- --ignored every_language`"]
    fn every_language_fits_the_setup() {
        let mut problems = Vec::new();
        for language in kyse_core::Language::ALL {
            kyse_core::i18n::set_language(language);
            for kind in KINDS {
                for step in steps() {
                    let mut s = setup(kind);
                    s.step = step.clone();
                    let mut below: f32 = 0.0;
                    let mut wide = |font: Font, text: &str, width: f32| {
                        if crate::gfx::width(font, text) > width {
                            problems.push(format!("{language:?} {kind:?}: «{text}»"));
                        }
                    };
                    for el in s.elements() {
                        match &el {
                            El::Title(r, text) => wide(Font::Display, text, r.right - r.left),
                            El::Option { row, toggle, label, sub, .. } => {
                                let width = toggle.left - 12.0 - row.left - 48.0;
                                wide(Font::Label, label, width);
                                wide(Font::Caption, sub, width * 1.9);
                                below = below.max(row.bottom);
                            }
                            El::Note(r, text) => below = below.max(r.top + 16.0 * crate::gfx::lines(Font::Caption, text, r.right - r.left) as f32),
                            El::Text(r, _) => below = below.max(r.bottom),
                            El::Primary(r, text) => {
                                wide(Font::Body, text, r.right - r.left - 20.0);
                                assert!(below <= r.top, "{language:?} {kind:?}: algo tapa el botón ({below})");
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        kyse_core::i18n::set_language(kyse_core::Language::Spanish);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// `cargo test -p kyse-ui --lib photos_of_the_setup -- --ignored`: in
    /// target/fotos.
    #[test]
    #[ignore]
    fn photos_of_the_setup() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        kyse_core::i18n::set_language(kyse_core::Language::Spanish);
        for (theme, look) in [(UiTheme::KyseDark, "oscuro"), (UiTheme::KyseLight, "claro")] {
            for kind in KINDS {
                for (i, step) in steps().into_iter().enumerate() {
                    let mut s = setup(kind);
                    s.pal = Palette::with(&AppearanceConfig { theme, ..Default::default() });
                    s.resize(2.0).unwrap();
                    s.step = step;
                    s.knob = f32::from(s.option_on());
                    s.blades = s.blade_targets().map(Spring::new);
                    s.render();
                    s.surface.save(&dir.join(format!("instalador-{kind:?}-{i}-{look}.bmp")));
                }
            }
        }
        // How the pocket knife opens.
        for i in 0..=5 {
            let mut s = setup(Kind::Install);
            s.resize(1.0).unwrap();
            s.step = Step::Working;
            let t = i as f32 * 20.0;
            s.blades = [Spring::new(t), Spring::new(t)];
            s.render();
            s.surface.save(&dir.join(format!("instalador-navaja-{i}.bmp")));
        }
    }

    /// The installer for the README: in target/fotos (`photo_for_the_readme --
    /// --ignored --test-threads=1`).
    #[test]
    #[ignore]
    fn setup_photo_for_the_readme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        for (language, name) in [(kyse_core::Language::Spanish, "es"), (kyse_core::Language::English, "en")] {
            kyse_core::i18n::set_language(language);
            let mut s = setup(Kind::Install);
            s.resize(2.0).unwrap();
            s.knob = 1.0;
            s.render();
            s.surface.save(&dir.join(format!("readme-instalador-{name}.bmp")));
        }
    }

    #[test]
    fn the_name_is_kyse() {
        // The titles have the name written in them so they can be translated whole.
        assert!(heading(Kind::Install, &Step::Ready).contains(kyse_core::APP_NAME));
    }
}
