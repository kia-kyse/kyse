//! Visual editors in Settings: what is shown in the quick panel and in the open
//! island, and in what order, by touching their own drawing.
//!
//! Here is what doesn't depend on the window: where each item falls, what
//! change each gesture asks for and how it is drawn. The mouse, the focus and
//! the screen reader are handled by [`crate::settings`]; the changes are
//! applied by [`apply`].
//!
//! What is hidden goes to a tray below the preview: that way the preview always
//! shows exactly what will be seen. Features that are off or not installed
//! appear as in the real panel and island, with a note that explains it.

use kyse_core::modules::Module;
use kyse_core::{Config, IslandPage, IslandPart};

use crate::gfx::{contains, inflate, lines, rect, width, Align, Font, Painter, Rect};
use crate::glyph;
use crate::island_open::{self, MusicView, OpenView, OPEN_W};
use crate::panel::{self, QuickAction, SystemStats, Tab};
use crate::theme::{size, Palette};
use crate::{AgentLimit, AgentSession, AgentsView, Clip, EventView};

/// What is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Panel,
    Island,
}

/// Something that can be moved or hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Tab, row (by its name) and action button of the quick panel.
    Tab(Tab),
    Row(&'static str),
    Quick(QuickAction),
    /// Tab and item of the open island.
    Page(IslandPage),
    Part(IslandPart),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Hide, or show again.
    Toggle(Slot),
    /// Put it next to another one in its group (if it was hidden, it comes back).
    Move { slot: Slot, anchor: Slot, after: bool },
    /// Back to the default.
    Reset(Kind),
}

/// What is being dragged (in DIPs of the window).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub slot: Slot,
    pub from: (f32, f32),
    pub at: (f32, f32),
    /// It has moved enough not to be a click.
    pub moving: bool,
}

/// What is being shown in the previews.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    tab: Tab,
    page: IslandPage,
    pub drag: Option<Drag>,
}

impl Default for State {
    fn default() -> Self {
        Self { tab: Tab::General, page: IslandPage::Music, drag: None }
    }
}

impl State {
    /// The open tab: the chosen one or, if it is no longer shown, the first.
    fn tab(&self, cfg: &Config) -> Tab {
        let tabs = panel::shown_tabs(cfg);
        if tabs.contains(&self.tab) { self.tab } else { tabs.first().copied().unwrap_or(self.tab) }
    }

    fn page(&self, cfg: &Config) -> IslandPage {
        let pages = &cfg.island.pages;
        if pages.contains(&self.page) { self.page } else { pages.first().copied().unwrap_or(self.page) }
    }

    /// Opens the tab of `slot`, to see it.
    pub fn select(&mut self, cfg: &Config, slot: Slot) {
        match slot {
            Slot::Tab(tab) => self.tab = tab,
            Slot::Row(id) => self.tab = panel::row_info(cfg, id).map_or(self.tab, |(tab, ..)| tab),
            Slot::Quick(_) => self.tab = Tab::Tools,
            Slot::Page(page) => self.page = page,
            Slot::Part(part) => self.page = part.page(),
        }
    }

    /// A tab that isn't the open one: it is reached with ← →, not with Tab.
    pub fn idle(&self, cfg: &Config, slot: Slot) -> bool {
        match slot {
            Slot::Tab(tab) => shown(cfg, slot) && tab != self.tab(cfg),
            Slot::Page(page) => shown(cfg, slot) && page != self.page(cfg),
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Changes

pub fn shown(cfg: &Config, slot: Slot) -> bool {
    match slot {
        Slot::Tab(tab) => cfg.panel.tabs.shows(tab.id()),
        Slot::Row(id) => panel::row_shown(cfg, id),
        Slot::Quick(action) => cfg.panel.actions.shows(action.id()),
        Slot::Page(page) => cfg.island.pages.contains(&page),
        // The lyrics already had their own switch.
        Slot::Part(IslandPart::Lyrics) => cfg.island.lyrics,
        Slot::Part(part) => cfg.island.parts.shows(part.id()),
    }
}

fn toggle(cfg: &mut Config, slot: Slot) {
    match slot {
        Slot::Tab(tab) => cfg.panel.tabs.toggle(tab.id()),
        Slot::Row("stats") => cfg.tools.monitor_in_panel = !cfg.tools.monitor_in_panel,
        Slot::Row("actions") => cfg.tools.quick_actions = !cfg.tools.quick_actions,
        Slot::Row(id) => cfg.panel.rows.toggle(id),
        Slot::Quick(action) => cfg.panel.actions.toggle(action.id()),
        Slot::Page(page) => cfg.island.toggle_page(page),
        Slot::Part(IslandPart::Lyrics) => cfg.island.lyrics = !cfg.island.lyrics,
        Slot::Part(part) => cfg.island.parts.toggle(part.id()),
    }
}

pub fn apply(cfg: &mut Config, edit: Edit) {
    match edit {
        Edit::Toggle(slot) => toggle(cfg, slot),
        Edit::Move { slot, anchor, after } => {
            if !same_group(cfg, slot, anchor) {
                return;
            }
            if !shown(cfg, slot) {
                toggle(cfg, slot);
            }
            match (slot, anchor) {
                (Slot::Tab(a), Slot::Tab(b)) => cfg.panel.tabs.move_next_to(&Tab::ALL, Tab::id, a, b, after),
                (Slot::Row(a), Slot::Row(b)) => {
                    let Some((tab, ..)) = panel::row_info(cfg, a) else { return };
                    let ids = panel::row_ids(cfg, tab);
                    cfg.panel.rows.move_next_to(&ids, |id| id, a, b, after);
                }
                (Slot::Quick(a), Slot::Quick(b)) => cfg.panel.actions.move_next_to(&QuickAction::ALL, QuickAction::id, a, b, after),
                (Slot::Page(a), Slot::Page(b)) => cfg.island.move_page(a, b, after),
                (Slot::Part(a), Slot::Part(b)) => {
                    cfg.island.parts.move_next_to(IslandPart::of(a.page()), IslandPart::id, a, b, after);
                }
                _ => {}
            }
        }
        Edit::Reset(Kind::Panel) => {
            cfg.panel = Default::default();
            cfg.tools.monitor_in_panel = cfg.installed(Module::SystemMonitor);
            cfg.tools.quick_actions = cfg.installed(Module::QuickActions);
        }
        Edit::Reset(Kind::Island) => {
            cfg.island.reset_layout();
            cfg.island.lyrics = cfg.installed(Module::Lyrics);
        }
    }
}

/// Only like is sorted with like: tabs with tabs, and rows and items within
/// their own.
fn same_group(cfg: &Config, a: Slot, b: Slot) -> bool {
    match (a, b) {
        (Slot::Tab(_), Slot::Tab(_)) | (Slot::Quick(_), Slot::Quick(_)) | (Slot::Page(_), Slot::Page(_)) => true,
        (Slot::Row(a), Slot::Row(b)) => {
            let tab = |id| panel::row_info(cfg, id).map(|(tab, ..)| tab.id());
            tab(a).is_some() && tab(a) == tab(b)
        }
        (Slot::Part(a), Slot::Part(b)) => a.page() == b.page(),
        _ => false,
    }
}

/// The ones shown in the group of `slot`, in their order.
fn siblings(cfg: &Config, slot: Slot) -> Vec<Slot> {
    match slot {
        Slot::Tab(_) | Slot::Row(_) | Slot::Quick(_) => {
            let mut state = State::default();
            state.select(cfg, slot);
            let slots = panel::preview_slots(cfg, state.tab(cfg)).0;
            slots.into_iter().map(|(s, _)| s).filter(|&s| same_group(cfg, slot, s)).collect()
        }
        Slot::Page(_) => cfg.island.page_slots().into_iter().filter(|s| s.1).map(|s| Slot::Page(s.0)).collect(),
        Slot::Part(part) => {
            let r = rect(0.0, 0.0, OPEN_W, 0.0);
            island_open::parts(&r, &sample(cfg, part.page())).into_iter().map(|(part, _)| Slot::Part(part)).collect()
        }
    }
}

/// The one next to it (`forward`: the next), if there is one.
pub fn neighbour(cfg: &Config, slot: Slot, forward: bool) -> Option<Slot> {
    let list = siblings(cfg, slot);
    let i = list.iter().position(|&s| s == slot)?;
    list.get(if forward { i + 1 } else { i.checked_sub(1)? }).copied()
}

/// One step with the keyboard.
pub fn step(cfg: &Config, slot: Slot, forward: bool) -> Option<Edit> {
    neighbour(cfg, slot, forward).map(|anchor| Edit::Move { slot, anchor, after: forward })
}

// ---------------------------------------------------------------------------
// Names

fn part_name(part: IslandPart) -> String {
    use IslandPart as P;
    match part {
        P::Track => t!("Lo que suena").into(),
        P::Transport => t!("Botones de reproducción").into(),
        P::Volume => t!("Volumen").into(),
        P::Output => t!("Salida de audio").into(),
        P::Lyrics => t!("Letra sincronizada").into(),
        P::Cpu => "CPU".into(),
        P::Gpu => "GPU".into(),
        P::Memory => t!("Memoria").into(),
        P::Battery => t!("Batería").into(),
        P::Download => t!("Bajada").into(),
        P::Upload => t!("Subida").into(),
        P::Accessories => t!("Batería de accesorios").into(),
        P::Timer5 | P::Timer15 | P::Timer25 | P::Timer45 | P::Pomodoro => island_open::timer_label(part),
        P::Phone => t!("Al móvil").into(),
        P::Clear => t!("Vaciar").into(),
        P::AgentsToday => t!("Tokens de hoy").into(),
        P::AgentsLimits => t!("Límites").into(),
        P::AgentsSessions => t!("Sesiones").into(),
    }
}

/// Name and icon. The island's items say which tab they belong to.
fn describe(cfg: &Config, slot: Slot) -> (String, char) {
    match slot {
        Slot::Tab(tab) => (tf!("Pestaña {}", tab.label()), tab.icon()),
        Slot::Row(id) => panel::row_info(cfg, id).map_or((String::new(), glyph::SETTINGS), |(_, name, icon)| (name, icon)),
        Slot::Quick(action) => (action.description().into(), action.icon()),
        Slot::Page(page) => (tf!("Pestaña {}", page.label()), island_open::page_glyph(page)),
        Slot::Part(part) => (format!("{} · {}", part.page().label(), part_name(part)), island_open::page_glyph(part.page())),
    }
}

pub fn name(cfg: &Config, slot: Slot) -> String {
    describe(cfg, slot).0
}

/// For the Settings search: title and other words.
pub fn search_text(kind: Kind) -> (&'static str, &'static str) {
    let title = match kind {
        Kind::Panel => t!("Elegir qué sale en el panel rápido"),
        Kind::Island => t!("Elegir qué sale en la isla abierta"),
    };
    (title, t!("personalizar editar menú rápido expandida ordenar mover esconder ocultar mostrar pestañas botones"))
}

fn hint() -> &'static str {
    t!("Arrastra para cambiar el orden. La × esconde y un clic en lo escondido lo trae de vuelta. Con el teclado: Espacio esconde o enseña, y Ctrl con las flechas mueve.")
}

/// What has to be known to understand the preview.
fn note(cfg: &Config, kind: Kind, state: &State) -> Option<&'static str> {
    if kind == Kind::Panel {
        return panel::shown_tabs(cfg).is_empty().then(|| t!("Sin pestañas, el panel se queda en estos botones."));
    }
    if cfg.island.pages.is_empty() {
        return Some(t!("Sin pestañas, un clic en la isla no la abre."));
    }
    let (module, on) = match state.page(cfg) {
        IslandPage::Music => (Module::Island, cfg.island.show_media),
        IslandPage::Calendar => (Module::Calendar, calendar_ready(cfg)),
        IslandPage::Timer => (Module::Timer, true),
        IslandPage::Files => (Module::Shelf, cfg.island.shelf),
        IslandPage::Clipboard => (Module::ClipboardHistory, cfg.clipboard.history),
        IslandPage::System | IslandPage::Agents | IslandPage::Watch => (Module::Island, true),
    };
    if !cfg.installed(module) {
        Some(t!("La función de esta pestaña no está instalada, así que aquí no hace nada. Se instala en Ajustes › Funciones."))
    } else if !on {
        Some(t!("La función de esta pestaña está apagada o sin configurar, así que sale vacía."))
    } else if !cfg.island.enabled {
        Some(t!("La isla está apagada: los cambios se verán cuando la enciendas."))
    } else {
        None
    }
}

fn calendar_ready(cfg: &Config) -> bool {
    cfg.calendar.enabled && !cfg.calendar.ics_url.trim().is_empty()
}

// ---------------------------------------------------------------------------
// Sample data

fn has_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        let mut status = SYSTEM_POWER_STATUS::default();
        // 128: the PC has no battery.
        unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.BatteryFlag & 128 == 0
    })
}

fn stats() -> SystemStats {
    SystemStats { cpu: 12.0, memory: 48.0, down: 1_200_000, up: 80_000, battery: has_battery().then_some((82, false)), gpu: Some(31.0) }
}

/// The open island on `page` with something to show for each feature that is
/// on.
fn sample(cfg: &Config, page: IslandPage) -> OpenView {
    let island = &cfg.island;
    let limit = |label: &str, used: f32, resets: &str| AgentLimit { label: label.into(), used, resets_at: 0, resets: resets.into() };
    let clip = |id, text: &str| Clip { id, text: text.into(), thumb: None };
    OpenView {
        pages: island.page_slots().into_iter().filter(|s| s.1).map(|s| s.0).collect(),
        page,
        parts: island.shown_parts(page),
        music: island.show_media.then(|| MusicView {
            title: t!("Título de la canción").into(),
            artist: t!("Artista").into(),
            app: "Spotify".into(),
            playing: true,
            has_art: true,
            sample: true,
            position: 72_000,
            duration: 214_000,
            lyrics: island.lyrics.then(|| ["♪".into(), t!("La línea que suena").into(), "♪".into()]),
        }),
        volume: Some((0.6, false, t!("Altavoces").into())),
        events: if calendar_ready(cfg) {
            vec![EventView { title: t!("Reunión").into(), when: "10:00–10:30".into(), now: false }]
        } else {
            Vec::new()
        },
        calendar_ready: calendar_ready(cfg),
        stats: Some(stats()),
        timer: None,
        shelf: if island.shelf { vec![(true, t!("Fotos").into()), (false, "Kyse.pdf".into())] } else { Vec::new() },
        clips: if cfg.clipboard.history { vec![clip(1, "https://kyse.app"), clip(2, t!("Lo último que copiaste"))] } else { Vec::new() },
        agents: Some(AgentsView {
            limits: vec![limit("Claude Code · 5 h", 24.0, "16:30"), limit("Codex · 5 h", 61.0, "18:05")],
            today_tokens: 2_500_000,
            today_cost: 12.5,
            sessions: vec![AgentSession { tool: "Claude Code".into(), project: "Kyse".into(), active: true, tokens: 1_250_000 }],
        }),
        accessories: vec![(t!("Auriculares").into(), 80)],
        watch: None,
    }
}

// ---------------------------------------------------------------------------
// Layout

pub struct Placed {
    pub slot: Slot,
    pub rect: Rect,
    /// In the preview; if not, in the tray of hidden things.
    pub shown: bool,
}

/// Where everything is inside the editor's row.
pub struct Stage {
    hint: Rect,
    /// The background of the preview.
    desk: Rect,
    /// The corner of the panel or the island, and its scale.
    origin: (f32, f32, f32),
    note: Option<(Rect, &'static str)>,
    tray: Rect,
    pub slots: Vec<Placed>,
    pub bottom: f32,
}

const PAD: f32 = 16.0;
const LINE: f32 = 16.0;
const CHIP_H: f32 = 30.0;
const CHIP_GAP: f32 = 8.0;

/// What is hidden, from all the tabs.
fn hidden(cfg: &Config, kind: Kind) -> Vec<Slot> {
    let mut out = Vec::new();
    match kind {
        Kind::Panel => {
            // A tab with nothing installed can't be shown.
            let usable = |tab: &Tab| panel::installed_rows(cfg, *tab) > 0;
            out.extend(Tab::ALL.into_iter().filter(usable).map(Slot::Tab));
            out.extend(panel::hidden_rows(cfg).into_iter().map(|(_, id)| Slot::Row(id)));
            if cfg.installed(Module::QuickActions) {
                out.extend(QuickAction::ALL.map(Slot::Quick));
            }
        }
        Kind::Island => {
            out.extend(cfg.island.page_slots().into_iter().map(|s| Slot::Page(s.0)));
            for page in IslandPage::ALL {
                out.extend(IslandPart::of(page).iter().map(|&part| Slot::Part(part)));
            }
            if !cfg.installed(Module::Lyrics) {
                out.retain(|slot| *slot != Slot::Part(IslandPart::Lyrics));
            }
        }
    }
    out.retain(|&slot| !shown(cfg, slot));
    out
}

pub fn stage(cfg: &Config, kind: Kind, state: &State, (left, right): (f32, f32), top: f32) -> Stage {
    let (x0, x1) = (left + PAD, right - PAD);
    let w = x1 - x0;
    let hint_h = LINE * lines(Font::Caption, hint(), w) as f32;
    let hint = rect(x0, top + 14.0, x1, top + 14.0 + hint_h);
    let desk_top = hint.bottom + 12.0;
    let mut slots: Vec<Placed> = Vec::new();
    let (places, origin, desk_h) = match kind {
        Kind::Panel => {
            let (places, h) = panel::preview_slots(cfg, state.tab(cfg));
            let k = ((w - 2.0 * panel::PREVIEW_GRIP - 24.0) / panel::PREVIEW_W).min(1.0);
            (places, ((x0 + x1 - panel::PREVIEW_W * k) / 2.0, desk_top + 24.0, k), h * k + 52.0)
        }
        Kind::Island => {
            let k = ((w - 24.0) / OPEN_W).min(1.0);
            let v = sample(cfg, state.page(cfg));
            let r = rect(0.0, 0.0, OPEN_W, island_open::height(&v));
            let mut places: Vec<(Slot, Rect)> = Vec::new();
            if !v.pages.is_empty() {
                places.extend(island_open::tab_rects(&r, &v).into_iter().map(|(page, r)| (Slot::Page(page), r)));
                places.extend(island_open::parts(&r, &v).into_iter().map(|(part, r)| (Slot::Part(part), r)));
            }
            // The height of the tallest tab, so nothing jumps when switching.
            let tallest = v.pages.iter().map(|&page| island_open::height(&sample(cfg, page))).fold(120.0, f32::max);
            (places, ((x0 + x1 - OPEN_W * k) / 2.0, desk_top + 20.0, k), tallest * k + 40.0)
        }
    };
    let (ox, oy, k) = origin;
    slots.extend(places.into_iter().map(|(slot, r)| Placed {
        slot,
        rect: rect(ox + r.left * k, oy + r.top * k, ox + r.right * k, oy + r.bottom * k),
        shown: true,
    }));
    let desk = rect(x0, desk_top, x1, desk_top + desk_h);
    let mut y = desk.bottom + 12.0;
    let note = note(cfg, kind, state).map(|text| {
        let r = rect(x0, y, x1, y + LINE * lines(Font::Caption, text, w - 24.0) as f32);
        y = r.bottom + 12.0;
        (r, text)
    });
    // The tray: a title and a label for each hidden thing.
    let tray_top = y;
    let (cx0, cx1) = (x0 + 12.0, x1 - 12.0);
    let mut x = cx0;
    y += 34.0;
    for slot in hidden(cfg, kind) {
        let chip = (width(Font::Caption, &name(cfg, slot)) + 58.0).ceil().min(cx1 - cx0);
        if x > cx0 && x + chip > cx1 {
            x = cx0;
            y += CHIP_H + CHIP_GAP;
        }
        slots.push(Placed { slot, rect: rect(x, y, x + chip, y + CHIP_H), shown: false });
        x += chip + CHIP_GAP;
    }
    let tray = rect(x0, tray_top, x1, y + CHIP_H + 12.0);
    Stage { hint, desk, origin, note, tray, slots, bottom: tray.bottom + PAD }
}

/// An item's × button, in its corner.
pub fn badge(slot: Slot, r: Rect) -> Rect {
    let (cx, cy) = match slot {
        // With its buttons on the right, the actions row has it in the handle.
        Slot::Row("actions") => (r.left + 11.0, r.top + 13.0),
        _ => (r.right - 3.0, r.top + 3.0),
    };
    rect(cx - 9.0, cy - 9.0, cx + 9.0, cy + 9.0)
}

/// What happens when dropping there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drop {
    pub edit: Edit,
    /// The line that marks the place.
    line: Option<Rect>,
}

pub fn drop_at(cfg: &Config, stage: &Stage, slot: Slot, (x, y): (f32, f32)) -> Option<Drop> {
    let visible = shown(cfg, slot);
    if contains(&stage.tray, x, y) {
        return visible.then_some(Drop { edit: Edit::Toggle(slot), line: None });
    }
    if !contains(&inflate(stage.desk, 12.0), x, y) {
        return None;
    }
    let away = |r: &Rect| (r.left - x).max(x - r.right).max(0.0).hypot((r.top - y).max(y - r.bottom).max(0.0));
    let nearest = stage
        .slots
        .iter()
        .filter(|p| p.shown && same_group(cfg, slot, p.slot))
        .min_by(|a, b| away(&a.rect).total_cmp(&away(&b.rect)));
    let Some(near) = nearest else {
        // It belongs to another tab: it goes back to its previous place.
        return (!visible).then_some(Drop { edit: Edit::Toggle(slot), line: None });
    };
    if near.slot == slot {
        return None;
    }
    let r = near.rect;
    // What takes the full width is sorted vertically; the rest, horizontally.
    let wide = r.right - r.left > (stage.desk.right - stage.desk.left) * 0.45;
    let after = if wide { y > (r.top + r.bottom) / 2.0 } else { x > (r.left + r.right) / 2.0 };
    let line = if wide {
        let at = if after { r.bottom + 1.0 } else { r.top - 1.0 };
        rect(r.left, at - 1.5, r.right, at + 1.5)
    } else {
        let at = if after { r.right + 2.0 } else { r.left - 2.0 };
        rect(at - 1.5, r.top, at + 1.5, r.bottom)
    };
    Some(Drop { edit: Edit::Move { slot, anchor: near.slot, after }, line: Some(line) })
}

// ---------------------------------------------------------------------------
// Drawing

/// The whole row, except what changes under the mouse ([`draw_slot`]).
pub fn draw(p: &Painter, cfg: &Config, pal: &Palette, kind: Kind, state: &State, row: Rect) {
    let s = stage(cfg, kind, state, (row.left, row.right), row.top);
    p.paragraph(hint(), Font::Caption, rect(s.hint.left, s.hint.top, s.hint.right, s.hint.bottom + 4.0), pal.text_secondary, 1.0);
    p.fill_round_rect(s.desk, size::RADIUS_CONTROL, pal.control, 1.0);
    let (x, y, k) = s.origin;
    match kind {
        Kind::Panel => p.placed(x, y, k, |p| panel::draw_preview(p, cfg, pal, state.tab(cfg), stats())),
        Kind::Island if cfg.island.pages.is_empty() => {}
        Kind::Island => p.placed(x, y, k, |p| {
            use crate::theme::island::{BORDER, FILL};
            let v = sample(cfg, state.page(cfg));
            let r = rect(0.0, 0.0, OPEN_W, island_open::height(&v));
            let radius = crate::island::corner_radius(r.bottom, cfg.island.roundness);
            crate::island::pill_background(p, r, radius, FILL, BORDER);
            island_open::draw(p, &r, &v, 1.0);
        }),
    }
    if let Some((r, text)) = &s.note {
        let icon = rect(r.left, r.top, r.left + 16.0, r.top + LINE);
        p.text(&glyph::INFO.to_string(), Font::IconSmall, icon, Align::Center, pal.text_secondary, 1.0);
        p.paragraph(text, Font::Caption, rect(r.left + 24.0, r.top, r.right, r.bottom + 4.0), pal.text_secondary, 1.0);
    }
    let dropping = state.drag.is_some_and(|d| d.moving && shown(cfg, d.slot) && contains(&s.tray, d.at.0, d.at.1));
    p.fill_round_rect(s.tray, size::RADIUS_CONTROL, if dropping { pal.hover } else { pal.control }, 0.7);
    let border = if dropping { pal.accent } else { pal.stroke };
    p.stroke_round_rect(inflate(s.tray, -0.5), size::RADIUS_CONTROL - 0.5, border, 1.0, 1.0);
    let line = |top: f32, h: f32| rect(s.tray.left + 12.0, top, s.tray.right - 12.0, top + h);
    p.text(t!("Escondido"), Font::Body, line(s.tray.top + 6.0, 24.0), Align::Left, pal.text, 1.0);
    if s.slots.iter().all(|slot| slot.shown) {
        let text = t!("Nada. Arrastra aquí lo que no quieras ver.");
        p.text(text, Font::Caption, line(s.tray.top + 34.0, CHIP_H), Align::Left, pal.text_tertiary, 1.0);
    }
}

/// An item: its mark when pointed at or, in the tray, its label.
pub fn draw_slot(p: &Painter, cfg: &Config, pal: &Palette, slot: Slot, r: Rect, visible: bool, hovered: bool, dragged: bool) {
    if !visible {
        let (label, icon) = describe(cfg, slot);
        let opacity = if dragged { 0.4 } else { 1.0 };
        chip(p, pal, r, &label, icon, hovered, opacity);
        p.text(&glyph::ADD.to_string(), Font::IconCaption, rect(r.right - 26.0, r.top, r.right - 8.0, r.bottom), Align::Center, pal.text_secondary, opacity);
        return;
    }
    if slot == Slot::Row("actions") {
        let grip = rect(r.left, r.top + 26.0, r.left + 22.0, r.bottom);
        p.text(&glyph::MOVE.to_string(), Font::IconSmall, grip, Align::Center, pal.text_tertiary, 1.0);
    }
    if dragged {
        p.fill_round_rect(r, size::RADIUS_CONTROL, pal.accent, 0.25);
    } else if hovered {
        p.fill_round_rect(r, size::RADIUS_CONTROL, pal.accent, 0.10);
        p.stroke_round_rect(inflate(r, -0.5), size::RADIUS_CONTROL, pal.accent, 1.0, 1.0);
    }
}

pub fn draw_badge(p: &Painter, pal: &Palette, r: Rect, hovered: bool) {
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    p.fill_circle(cx, cy, 9.0, if hovered { pal.danger } else { pal.text }, 1.0);
    p.text(&glyph::CLOSE.to_string(), Font::IconCaption, r, Align::Center, pal.surface, 1.0);
}

fn chip(p: &Painter, pal: &Palette, r: Rect, label: &str, icon: char, hovered: bool, opacity: f32) {
    let radius = (r.bottom - r.top) / 2.0;
    p.fill_round_rect(r, radius, pal.surface, opacity);
    if hovered {
        p.fill_round_rect(r, radius, pal.hover, opacity);
    }
    p.stroke_round_rect(inflate(r, -0.5), radius - 0.5, if hovered { pal.accent } else { pal.stroke }, opacity, 1.0);
    p.text(&icon.to_string(), Font::IconSmall, rect(r.left + 8.0, r.top, r.left + 26.0, r.bottom), Align::Center, pal.text_secondary, opacity);
    p.text(label, Font::Caption, rect(r.left + 30.0, r.top, r.right - 26.0, r.bottom), Align::Left, pal.text, opacity);
}

/// What is being dragged, stuck to the mouse, and the line where it will fall.
pub fn draw_drag(p: &Painter, cfg: &Config, pal: &Palette, kind: Kind, state: &State, row: Rect) {
    let Some(drag) = state.drag.filter(|d| d.moving) else { return };
    let s = stage(cfg, kind, state, (row.left, row.right), row.top);
    if let Some(line) = drop_at(cfg, &s, drag.slot, drag.at).and_then(|d| d.line) {
        p.fill_round_rect(line, 1.5, pal.accent, 1.0);
    }
    let (label, icon) = describe(cfg, drag.slot);
    let w = width(Font::Caption, &label) + 58.0;
    let (x, y) = drag.at;
    chip(p, pal, rect(x + 10.0, y + 8.0, x + 10.0 + w, y + 8.0 + CHIP_H), &label, icon, true, 0.95);
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: (f32, f32) = (0.0, 604.0);

    fn center(r: Rect) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    fn at(cfg: &Config, kind: Kind, state: &State, slot: Slot) -> Option<(Rect, bool)> {
        stage(cfg, kind, state, X, 0.0).slots.into_iter().find(|p| p.slot == slot).map(|p| (p.rect, p.shown))
    }

    #[test]
    fn hiding_moves_things_to_the_tray_and_back() {
        let state = State::default();
        for (kind, slot) in [
            (Kind::Panel, Slot::Tab(Tab::Input)),
            (Kind::Panel, Slot::Row("keep_awake")),
            (Kind::Island, Slot::Page(IslandPage::Timer)),
            (Kind::Island, Slot::Part(IslandPart::Output)),
            (Kind::Island, Slot::Part(IslandPart::Lyrics)),
        ] {
            let mut cfg = Config::default();
            assert_eq!(at(&cfg, kind, &state, slot).map(|a| a.1), Some(true), "{slot:?}");
            apply(&mut cfg, Edit::Toggle(slot));
            assert_eq!(at(&cfg, kind, &state, slot).map(|a| a.1), Some(false), "{slot:?}");
            apply(&mut cfg, Edit::Toggle(slot));
            assert_eq!(cfg, Config::default(), "{slot:?}: como estaba");
        }
    }

    #[test]
    fn dropping_moves_hides_and_brings_back() {
        let mut cfg = Config::default();
        let state = State::default();
        // The last row, over the top half of the first one.
        let s = stage(&cfg, Kind::Panel, &state, X, 0.0);
        let first = at(&cfg, Kind::Panel, &state, Slot::Row("profile")).unwrap().0;
        let drop = drop_at(&cfg, &s, Slot::Row("autostart"), (center(first).0, first.top + 4.0)).unwrap();
        assert_eq!(drop.edit, Edit::Move { slot: Slot::Row("autostart"), anchor: Slot::Row("profile"), after: false });
        apply(&mut cfg, drop.edit);
        assert_eq!(cfg.panel.rows.order.first().map(String::as_str), Some("autostart"));
        // To the tray, and back in another place.
        let tray = center(s.tray);
        let slot = Slot::Tab(Tab::Tools);
        let drop = drop_at(&cfg, &s, slot, tray).unwrap();
        apply(&mut cfg, drop.edit);
        assert!(!shown(&cfg, slot));
        let s = stage(&cfg, Kind::Panel, &state, X, 0.0);
        let general = at(&cfg, Kind::Panel, &state, Slot::Tab(Tab::General)).unwrap().0;
        let drop = drop_at(&cfg, &s, slot, (general.left + 2.0, center(general).1)).unwrap();
        apply(&mut cfg, drop.edit);
        assert_eq!(panel::shown_tabs(&cfg)[0], Tab::Tools);
        assert_eq!(drop_at(&cfg, &s, slot, (-500.0, 0.0)), None, "fuera no hace nada");
        apply(&mut cfg, Edit::Reset(Kind::Panel));
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn keyboard_moves_among_what_is_seen() {
        let mut cfg = Config::default();
        apply(&mut cfg, Edit::Toggle(Slot::Page(IslandPage::Calendar)));
        // With the calendar hidden, one step takes the music after System.
        let edit = step(&cfg, Slot::Page(IslandPage::Music), true).unwrap();
        apply(&mut cfg, edit);
        assert_eq!(cfg.island.pages[..2], [IslandPage::System, IslandPage::Music]);
        assert_eq!(step(&cfg, Slot::Page(IslandPage::System), false), None, "ya es la primera");
        let edit = step(&cfg, Slot::Part(IslandPart::Memory), false).unwrap();
        apply(&mut cfg, edit);
        assert_eq!(cfg.island.shown_parts(IslandPage::System)[..3], [IslandPart::Cpu, IslandPart::Memory, IslandPart::Gpu]);
        apply(&mut cfg, Edit::Reset(Kind::Island));
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn missing_functions_keep_their_place() {
        let mut cfg = Config::default();
        apply(&mut cfg, step(&Config::default(), Slot::Tab(Tab::Alerts), false).unwrap());
        cfg.set_installed(Module::Island, false);
        let state = State::default();
        assert_eq!(at(&cfg, Kind::Panel, &state, Slot::Tab(Tab::Alerts)), None, "ni en la vista previa ni en la bandeja");
        // With nothing anywhere it doesn't fail either.
        for tab in panel::shown_tabs(&cfg) {
            apply(&mut cfg, Edit::Toggle(Slot::Tab(tab)));
        }
        cfg.island.pages.clear();
        for kind in [Kind::Panel, Kind::Island] {
            let s = stage(&cfg, kind, &state, (0.0, 364.0), 0.0);
            assert!(s.note.is_some() && s.slots.iter().all(|p| p.rect.right <= 364.0));
        }
        cfg.panel.tabs.hidden.clear();
        cfg.set_installed(Module::Island, true);
        let tabs = panel::shown_tabs(&cfg);
        assert_eq!(tabs[1..3], [Tab::Alerts, Tab::Island], "al reinstalarla vuelve a su sitio");
    }
}
