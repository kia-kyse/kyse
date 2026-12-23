//! La isla abierta (con un clic): una fila de pestañas arriba y debajo la
//! página elegida: música, calendario, sistema, temporizador, estante,
//! portapapeles, agentes de IA y vigilar una zona de la pantalla.
//!
//! Aquí solo se dibuja y se decide qué hay debajo del ratón; la isla guarda
//! el estado y la app hace lo que haga falta.

use kyse_core::i18n::percent;
use kyse_core::{IslandPage, IslandPart};

use crate::gfx::{rect, Align, Font, Painter, Rect};
use crate::glyph;
use crate::media::MediaCmd;
use crate::panel::{rate_label, SystemStats};
use crate::theme::island::{AWAKE, CONTROL, ON_LIGHT, PLAYING, TEXT, TEXT_SECONDARY};
use crate::{AgentsView, EventView, WatchView};

pub const OPEN_W: f32 = 480.0;
const HEADER: f32 = 46.0;
const PAD: f32 = 16.0;
const TAB: f32 = 30.0;
const TAB_GAP: f32 = 4.0;
const ART: f32 = 84.0;
const ROW_EVENT: f32 = 42.0;
const ROW_FILE: f32 = 30.0;
const ROW_CLIP: f32 = 34.0;
const ROW_AGENT: f32 = 34.0;
const ROW_LIMIT: f32 = 26.0;
const ROW_ACCESSORY: f32 = 24.0;
const MAX_ROWS: usize = 5;
const MAX_LIMITS: usize = 4;
const MAX_ACCESSORIES: usize = 4;

/// Lo que suena, para la página de música.
pub struct MusicView {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub has_art: bool,
    /// De la vista previa de Ajustes: un hueco en vez de una carátula.
    pub sample: bool,
    /// Posición y duración (ms); duración 0 si no se sabe.
    pub position: u64,
    pub duration: u64,
    /// Línea anterior, la que suena y la siguiente.
    pub lyrics: Option<[String; 3]>,
}

/// Todo lo que dibuja la isla abierta.
pub struct OpenView {
    pub pages: Vec<IslandPage>,
    pub page: IslandPage,
    /// Lo que se ve en esa página, en orden (Ajustes › Isla abierta).
    pub parts: Vec<IslandPart>,
    pub music: Option<MusicView>,
    /// Volumen (0–1), silencio y nombre de la salida.
    pub volume: Option<(f32, bool, String)>,
    pub events: Vec<EventView>,
    /// Hay un calendario conectado.
    pub calendar_ready: bool,
    pub stats: Option<SystemStats>,
    /// Lo que queda ("12:34") y la fase ("Trabajo"), si corre.
    pub timer: Option<(String, Option<String>)>,
    /// (es carpeta, nombre) de cada archivo del estante.
    pub shelf: Vec<(bool, String)>,
    pub clips: Vec<crate::Clip>,
    pub agents: Option<AgentsView>,
    /// (nombre, nivel) de los accesorios con batería.
    pub accessories: Vec<(String, u8)>,
    pub watch: Option<WatchView>,
}

/// Lo que hay debajo del ratón en la isla abierta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Tab(IslandPage),
    Media(MediaCmd),
    /// Punto de la pista (0–1).
    Seek(f32),
    /// Volumen (0–1).
    Volume(f32),
    Mute,
    Output,
    /// Empezar el temporizador (minutos; 0 = pomodoro) o pararlo.
    StartTimer(u32),
    StopTimer,
    ShelfRow(usize),
    ClearShelf,
    ShareShelf,
    Clip(u64),
    WatchPick,
    WatchStop,
}

/// Alto de la isla abierta en esta página.
pub fn height(v: &OpenView) -> f32 {
    let parts = || layout(v, &rect(0.0, 0.0, OPEN_W - 2.0 * PAD, 0.0)).1.max(60.0);
    let body = match v.page {
        IslandPage::Music if v.music.is_none() => 60.0,
        IslandPage::Music | IslandPage::System => parts(),
        IslandPage::Calendar => v.events.len().clamp(1, 4) as f32 * ROW_EVENT,
        IslandPage::Timer => 100.0,
        IslandPage::Files if v.shelf.is_empty() => 60.0,
        IslandPage::Files => v.shelf.len().min(MAX_ROWS) as f32 * ROW_FILE + 36.0,
        IslandPage::Clipboard if v.clips.is_empty() => 60.0,
        IslandPage::Clipboard => v.clips.len().min(MAX_ROWS) as f32 * ROW_CLIP,
        IslandPage::Agents => match &v.agents {
            Some(a) if !a.sessions.is_empty() || !a.limits.is_empty() => parts(),
            _ => 60.0,
        },
        IslandPage::Watch => 110.0,
    };
    HEADER + body + 12.0
}

pub fn page_glyph(page: IslandPage) -> char {
    match page {
        IslandPage::Music => glyph::MUSIC,
        IslandPage::Calendar => glyph::CALENDAR,
        IslandPage::System => glyph::DIAGNOSTIC,
        IslandPage::Timer => glyph::STOPWATCH,
        IslandPage::Files => glyph::BOOKSHELF,
        IslandPage::Clipboard => glyph::HISTORY,
        IslandPage::Agents => glyph::EFFECTS,
        IslandPage::Watch => glyph::EYE,
    }
}

// ---------------------------------------------------------------------------
// Geometría compartida por el dibujo y el ratón

fn content(r: &Rect) -> Rect {
    rect(r.left + PAD, r.top + HEADER, r.right - PAD, r.bottom - 12.0)
}

/// Centro de cada pestaña (a la derecha de la cabecera).
fn tabs(r: &Rect, n: usize) -> (f32, Vec<f32>) {
    let total = n as f32 * (TAB + TAB_GAP) - TAB_GAP;
    let start = r.right - 14.0 - total;
    (start, (0..n).map(|i| start + TAB / 2.0 + i as f32 * (TAB + TAB_GAP)).collect())
}

/// Dónde va cada elemento de la página dentro de `c`, y el alto de todo. Los
/// anchos ocupan su propia línea; los demás comparten la suya con sus vecinos.
fn layout(v: &OpenView, c: &Rect) -> (Vec<(IslandPart, Rect)>, f32) {
    use IslandPart as P;
    match v.page {
        IslandPage::Music => {
            let lyrics = v.music.as_ref().is_some_and(|m| m.lyrics.is_some());
            let wide = |part| match part {
                P::Track => Some(92.0),
                P::Lyrics => Some(if lyrics { 74.0 } else { 0.0 }),
                _ => None,
            };
            flow(c, &v.parts, wide, (40.0, 0.0), 3, controls_row)
        }
        IslandPage::System => {
            // Sin medir aún se cuenta con lo que tienen todos los equipos.
            let (gpu, battery) = v.stats.as_ref().map_or((false, false), |s| (s.gpu.is_some(), s.battery.is_some()));
            let missing = |part: &P| (*part == P::Gpu && !gpu) || (*part == P::Battery && !battery);
            let parts: Vec<P> = v.parts.iter().copied().filter(|part| !missing(part)).collect();
            let accessories = v.accessories.len().min(MAX_ACCESSORIES) as f32 * ROW_ACCESSORY;
            flow(c, &parts, |part| (part == P::Accessories).then_some(accessories), (58.0, 6.0), 3, |row, r| {
                columns(r, row.len())
            })
        }
        IslandPage::Timer if v.timer.is_none() => {
            let row = rect(c.left, c.top + 12.0, c.right, c.top + 44.0);
            (v.parts.iter().copied().zip(columns(&row, v.parts.len())).collect(), 100.0)
        }
        IslandPage::Files if !v.shelf.is_empty() => {
            // Pegados a la derecha: el último, en la esquina.
            let top = c.top + v.shelf.len().min(MAX_ROWS) as f32 * ROW_FILE + 6.0;
            let n = v.parts.len();
            let place = |i: usize| {
                let right = c.right - (n - 1 - i) as f32 * 98.0;
                rect(right - 90.0, top, right, top + 28.0)
            };
            (v.parts.iter().enumerate().map(|(i, &part)| (part, place(i))).collect(), 0.0)
        }
        IslandPage::Agents => {
            let (limits, sessions) = v.agents.as_ref().map_or((0, 0), |a| (a.limits.len().min(MAX_LIMITS), a.sessions.len().min(3)));
            let wide = |part| {
                Some(match part {
                    P::AgentsToday if sessions > 0 => 48.0,
                    P::AgentsLimits => limits as f32 * ROW_LIMIT,
                    P::AgentsSessions => sessions as f32 * ROW_AGENT,
                    _ => 0.0,
                })
            };
            flow(c, &v.parts, wide, (0.0, 0.0), 1, |_, _| Vec::new())
        }
        _ => (Vec::new(), 0.0),
    }
}

/// Dónde está cada elemento de la página con la isla abierta en `r`.
pub fn parts(r: &Rect, v: &OpenView) -> Vec<(IslandPart, Rect)> {
    layout(v, &content(r)).0
}

/// Dónde está cada pestaña con la isla abierta en `r`.
pub fn tab_rects(r: &Rect, v: &OpenView) -> Vec<(IslandPage, Rect)> {
    let (_, centers) = tabs(r, v.pages.len());
    let (half, cy) = (TAB / 2.0, r.top + 24.0);
    v.pages.iter().zip(centers).map(|(&page, cx)| (page, rect(cx - half, cy - half, cx + half, cy + half))).collect()
}

/// Pone unos debajo de otros los anchos (`wide` dice su alto; 0, no se ve) y
/// en líneas de hasta `per_row` los demás. `row`: alto de esas líneas y separación.
fn flow(
    c: &Rect,
    parts: &[IslandPart],
    wide: impl Fn(IslandPart) -> Option<f32>,
    row: (f32, f32),
    per_row: usize,
    place: impl Fn(&[IslandPart], &Rect) -> Vec<Rect>,
) -> (Vec<(IslandPart, Rect)>, f32) {
    let (mut out, mut top, mut i) = (Vec::new(), c.top, 0);
    while i < parts.len() {
        if let Some(h) = wide(parts[i]) {
            if h > 0.0 {
                out.push((parts[i], rect(c.left, top, c.right, top + h)));
            }
            top += h;
            i += 1;
            continue;
        }
        let line: Vec<IslandPart> = parts[i..].iter().copied().take(per_row).take_while(|&part| wide(part).is_none()).collect();
        let places = place(&line, &rect(c.left, top, c.right, top + row.0));
        i += line.len();
        out.extend(line.into_iter().zip(places));
        top += row.0 + row.1;
    }
    (out, top - c.top)
}

/// La línea de los controles de la música: el volumen se estira y el resto
/// tiene su ancho. Sin volumen, a los lados; uno solo, en el centro.
fn controls_row(row: &[IslandPart], r: &Rect) -> Vec<Rect> {
    const GAP: f32 = 12.0;
    let width = |part: IslandPart| match part {
        IslandPart::Transport => 122.0,
        IslandPart::Output => 144.0,
        _ => 0.0,
    };
    let fixed: f32 = row.iter().map(|&part| width(part)).sum();
    let free = r.right - r.left - fixed - GAP * (row.len() as f32 - 1.0);
    let stretches = row.contains(&IslandPart::Volume);
    let mut left = if row.len() == 1 && !stretches { r.left + free / 2.0 } else { r.left };
    row.iter()
        .map(|&part| {
            let w = if part == IslandPart::Volume { free } else { width(part) };
            let place = rect(left, r.top, left + w, r.bottom);
            left += w + GAP + if stretches { 0.0 } else { free };
            place
        })
        .collect()
}

/// Los tres botones de la música: centro, radio y qué hacen.
fn transport(b: &Rect) -> [(f32, f32, f32, MediaCmd); 3] {
    let cy = (b.top + b.bottom) / 2.0;
    [
        (b.left + 18.0, cy, 16.0, MediaCmd::Previous),
        (b.left + 62.0, cy, 20.0, MediaCmd::PlayPause),
        (b.left + 106.0, cy, 16.0, MediaCmd::Next),
    ]
}

/// Dónde empieza el texto de lo que suena, y su barra.
fn track_geo(b: &Rect, has_art: bool) -> (f32, Rect) {
    let left = if has_art { b.left + ART + 14.0 } else { b.left };
    (left, rect(left, b.top + 68.0, b.right, b.top + 72.0))
}

/// Centro del altavoz y barra del volumen.
fn volume_geo(b: &Rect) -> ((f32, f32), Rect) {
    let cy = (b.top + b.bottom) / 2.0;
    ((b.left + 12.0, cy), rect(b.left + 32.0, cy - 2.0, b.right, cy + 2.0))
}

fn output_geo(b: &Rect) -> Rect {
    let cy = (b.top + b.bottom) / 2.0;
    rect(b.left, cy - 14.0, b.right, cy + 14.0)
}

/// Columnas iguales que reparten el ancho.
fn columns(r: &Rect, n: usize) -> Vec<Rect> {
    let gap = 8.0;
    let w = ((r.right - r.left) - gap * (n as f32 - 1.0)) / n as f32;
    (0..n)
        .map(|i| {
            let left = r.left + i as f32 * (w + gap);
            rect(left, r.top, left + w, r.bottom)
        })
        .collect()
}

/// Minutos de un botón del temporizador (0 = pomodoro).
fn timer_minutes(part: IslandPart) -> u32 {
    match part {
        IslandPart::Timer5 => 5,
        IslandPart::Timer15 => 15,
        IslandPart::Timer25 => 25,
        IslandPart::Timer45 => 45,
        _ => 0,
    }
}

pub fn timer_label(part: IslandPart) -> String {
    match timer_minutes(part) {
        0 => "Pomodoro".into(),
        minutes => tf!("{minutes} min"),
    }
}

fn watch_chips(c: &Rect, active: bool) -> Vec<(Rect, Hit)> {
    let top = c.bottom - 32.0;
    if active {
        let row = columns(&rect(c.left, top, c.right, top + 32.0), 2);
        vec![(row[0], Hit::WatchPick), (row[1], Hit::WatchStop)]
    } else {
        vec![(rect(c.left, top, c.left + 160.0, top + 32.0), Hit::WatchPick)]
    }
}

fn inside(r: &Rect, x: f32, y: f32, slack: f32) -> bool {
    x >= r.left - slack && x <= r.right + slack && y >= r.top - slack && y <= r.bottom + slack
}

/// Qué hay en (x, y) (DIPs dentro de la ventana) con la isla abierta en `r`.
pub fn hit(r: &Rect, v: &OpenView, x: f32, y: f32) -> Option<Hit> {
    let (_, centers) = tabs(r, v.pages.len());
    for (cx, page) in centers.iter().zip(&v.pages) {
        if (x - cx).abs() <= TAB / 2.0 + 2.0 && (y - (r.top + 24.0)).abs() <= TAB / 2.0 + 2.0 {
            return Some(Hit::Tab(*page));
        }
    }
    let c = content(r);
    match v.page {
        IslandPage::Music => {
            let m = v.music.as_ref()?;
            for (part, b) in layout(v, &c).0 {
                match part {
                    IslandPart::Track => {
                        let (_, seek) = track_geo(&b, m.has_art);
                        if m.duration > 0 && inside(&seek, x, y, 8.0) {
                            return Some(Hit::Seek(((x - seek.left) / (seek.right - seek.left)).clamp(0.0, 1.0)));
                        }
                    }
                    IslandPart::Transport => {
                        for (cx, cy, radius, cmd) in transport(&b) {
                            if (x - cx).powi(2) + (y - cy).powi(2) <= (radius + 4.0).powi(2) {
                                return Some(Hit::Media(cmd));
                            }
                        }
                    }
                    IslandPart::Volume if v.volume.is_some() => {
                        let ((ix, iy), track) = volume_geo(&b);
                        if inside(&track, x, y, 9.0) {
                            let frac = (x - track.left) / (track.right - track.left);
                            return Some(Hit::Volume(frac.clamp(0.0, 1.0)));
                        }
                        if (x - ix).abs() <= 14.0 && (y - iy).abs() <= 14.0 {
                            return Some(Hit::Mute);
                        }
                    }
                    IslandPart::Output if v.volume.is_some() && inside(&output_geo(&b), x, y, 0.0) => return Some(Hit::Output),
                    _ => {}
                }
            }
            None
        }
        IslandPage::Timer => {
            if v.timer.is_some() {
                let stop = rect(c.right - 100.0, c.top + 14.0, c.right, c.top + 46.0);
                return inside(&stop, x, y, 0.0).then_some(Hit::StopTimer);
            }
            layout(v, &c).0.iter().find(|(_, b)| inside(b, x, y, 0.0)).map(|&(part, _)| Hit::StartTimer(timer_minutes(part)))
        }
        IslandPage::Files => {
            let rows = v.shelf.len().min(MAX_ROWS);
            if let Some((part, _)) = layout(v, &c).0.iter().find(|(_, b)| inside(b, x, y, 0.0)) {
                return Some(if *part == IslandPart::Phone { Hit::ShareShelf } else { Hit::ClearShelf });
            }
            let row = ((y - c.top) / ROW_FILE).floor();
            (row >= 0.0 && (row as usize) < rows && x >= c.left && x <= c.right).then_some(Hit::ShelfRow(row as usize))
        }
        IslandPage::Clipboard => {
            let row = ((y - c.top) / ROW_CLIP).floor();
            if row < 0.0 || x < c.left || x > c.right {
                return None;
            }
            v.clips.get(row as usize).filter(|_| (row as usize) < MAX_ROWS).map(|clip| Hit::Clip(clip.id))
        }
        IslandPage::Watch => {
            let active = v.watch.as_ref().is_some_and(|w| w.active);
            watch_chips(&c, active).into_iter().find(|(r, _)| inside(r, x, y, 0.0)).map(|(_, h)| h)
        }
        IslandPage::Calendar | IslandPage::System | IslandPage::Agents => None,
    }
}

// ---------------------------------------------------------------------------
// Dibujo

pub fn draw(p: &Painter, r: &Rect, v: &OpenView, o: f32) {
    let (start, centers) = tabs(r, v.pages.len());
    p.text(v.page.label(), Font::Body, rect(r.left + 20.0, r.top + 8.0, start - 8.0, r.top + 40.0), Align::Left, TEXT, o);
    for (cx, page) in centers.iter().zip(&v.pages) {
        let cy = r.top + 24.0;
        let selected = *page == v.page;
        if selected {
            p.fill_circle(*cx, cy, TAB / 2.0, CONTROL, o);
        }
        let area = rect(cx - TAB / 2.0, cy - TAB / 2.0, cx + TAB / 2.0, cy + TAB / 2.0);
        p.text(&page_glyph(*page).to_string(), Font::IconSmall, area, Align::Center, if selected { TEXT } else { TEXT_SECONDARY }, o);
    }
    let c = content(r);
    match v.page {
        IslandPage::Music => draw_music(p, &c, v, o),
        IslandPage::Calendar => draw_calendar(p, &c, v, o),
        IslandPage::System => draw_system(p, &c, v, o),
        IslandPage::Timer => draw_timer(p, &c, v, o),
        IslandPage::Files => draw_files(p, &c, v, o),
        IslandPage::Clipboard => draw_clips(p, &c, v, o),
        IslandPage::Agents => draw_agents(p, &c, v, o),
        IslandPage::Watch => draw_watch(p, &c, v, o),
    }
}

fn empty(p: &Painter, c: &Rect, text: &str, o: f32) {
    p.text(text, Font::Caption, rect(c.left, c.top, c.right, c.top + 48.0), Align::Center, TEXT_SECONDARY, o);
}

/// Lo que se ve en una página sin nada que enseñar.
fn nothing(p: &Painter, c: &Rect, o: f32) {
    empty(p, c, t!("Nada que mostrar en esta pestaña"), o);
}

fn chip(p: &Painter, r: &Rect, label: &str, primary: bool, o: f32) {
    let radius = (r.bottom - r.top) / 2.0;
    p.fill_round_rect(*r, radius, if primary { TEXT } else { CONTROL }, o);
    p.text(label, Font::Caption, *r, Align::Center, if primary { ON_LIGHT } else { TEXT }, o);
}

fn bar(p: &Painter, track: Rect, frac: f32, color: crate::gfx::Color, o: f32) {
    let radius = (track.bottom - track.top) / 2.0;
    p.fill_round_rect(track, radius, CONTROL, o);
    let w = (track.right - track.left) * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        p.fill_round_rect(rect(track.left, track.top, track.left + w.max(track.bottom - track.top), track.bottom), radius, color, o);
    }
}

fn mm_ss(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn draw_music(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    let Some(m) = &v.music else {
        empty(p, c, t!("No suena nada ahora"), o);
        return;
    };
    let blocks = layout(v, c).0;
    if blocks.is_empty() {
        return nothing(p, c, o);
    }
    for (part, b) in blocks {
        match part {
            IslandPart::Track => draw_track(p, &b, m, o),
            IslandPart::Transport => draw_transport(p, &b, m.playing, o),
            IslandPart::Lyrics => {
                let Some([before, now, after]) = &m.lyrics else { continue };
                let line = |from: f32, to: f32| rect(b.left, b.top + from, b.right, b.top + to);
                p.text(before, Font::Caption, line(6.0, 28.0), Align::Center, TEXT_SECONDARY, o);
                let current = if now.trim().is_empty() { "\u{266A}" } else { now.as_str() };
                p.text(current, Font::Body, line(28.0, 54.0), Align::Center, TEXT, o);
                p.text(after, Font::Caption, line(54.0, 76.0), Align::Center, TEXT_SECONDARY, o);
            }
            _ => {
                let Some((volume, muted, output)) = &v.volume else { continue };
                if part == IslandPart::Volume {
                    let ((ix, iy), track) = volume_geo(&b);
                    let level = crate::audio::Level { volume: *volume, muted: *muted };
                    let icon = rect(ix - 12.0, iy - 12.0, ix + 12.0, iy + 12.0);
                    p.text(&crate::audio::glyph(level).to_string(), Font::IconSmall, icon, Align::Center, TEXT, o);
                    bar(p, track, *volume, if *muted { TEXT_SECONDARY } else { TEXT }, o);
                } else {
                    let g = output_geo(&b);
                    p.fill_round_rect(g, 14.0, CONTROL, o);
                    p.text(&glyph::SPEAKERS.to_string(), Font::IconSmall, rect(g.left + 8.0, g.top, g.left + 28.0, g.bottom), Align::Center, TEXT, o);
                    let name = if output.is_empty() { t!("Salida de audio") } else { output.as_str() };
                    p.text(name, Font::Tiny, rect(g.left + 30.0, g.top, g.right - 10.0, g.bottom), Align::Left, TEXT, o);
                }
            }
        }
    }
}

fn draw_track(p: &Painter, b: &Rect, m: &MusicView, o: f32) {
    let art = rect(b.left, b.top, b.left + ART, b.top + ART);
    if m.sample {
        p.fill_round_rect(art, 12.0, CONTROL, o);
        p.text(&glyph::MUSIC.to_string(), Font::Icon, art, Align::Center, TEXT_SECONDARY, o);
    }
    let has_art = m.sample || (m.has_art && p.art(art, 12.0, o));
    let (left, seek) = track_geo(b, has_art);
    let line = |from: f32, to: f32| rect(left, b.top + from, b.right, b.top + to);
    p.text(&m.app, Font::Tiny, line(0.0, 16.0), Align::Left, TEXT_SECONDARY, o);
    p.text(&m.title, Font::Title, line(16.0, 40.0), Align::Left, TEXT, o);
    p.text(&m.artist, Font::Caption, line(40.0, 58.0), Align::Left, TEXT_SECONDARY, o);
    if m.duration > 0 {
        bar(p, seek, m.position as f32 / m.duration as f32, TEXT, o);
        p.text(&mm_ss(m.position), Font::Tiny, line(75.0, 89.0), Align::Left, TEXT_SECONDARY, o);
        let rest = format!("−{}", mm_ss(m.duration.saturating_sub(m.position)));
        p.text(&rest, Font::Tiny, line(75.0, 89.0), Align::Right, TEXT_SECONDARY, o);
    }
}

fn draw_transport(p: &Painter, b: &Rect, playing: bool, o: f32) {
    for (cx, cy, radius, cmd) in transport(b) {
        let icon = match cmd {
            MediaCmd::Previous => glyph::PREVIOUS,
            MediaCmd::Next => glyph::NEXT,
            _ if playing => glyph::PAUSE,
            _ => glyph::PLAY,
        };
        let area = rect(cx - radius, cy - radius, cx + radius, cy + radius);
        let main = matches!(cmd, MediaCmd::PlayPause);
        p.fill_circle(cx, cy, radius, if main { TEXT } else { CONTROL }, o);
        p.text(&icon.to_string(), Font::Icon, area, Align::Center, if main { ON_LIGHT } else { TEXT }, o);
    }
}

fn draw_calendar(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    if v.events.is_empty() {
        let text = if v.calendar_ready {
            t!("Sin reuniones en los próximos dos días")
        } else {
            t!("Conecta tu calendario en Ajustes › Dynamic Island")
        };
        empty(p, c, text, o);
        return;
    }
    for (i, e) in v.events.iter().take(4).enumerate() {
        let top = c.top + i as f32 * ROW_EVENT;
        p.fill_round_rect(rect(c.left, top + 6.0, c.left + 3.0, top + 36.0), 1.5, if e.now { AWAKE } else { PLAYING }, o);
        p.text(&e.title, Font::Body, rect(c.left + 14.0, top + 2.0, c.right, top + 22.0), Align::Left, TEXT, o);
        p.text(&e.when, Font::Caption, rect(c.left + 14.0, top + 22.0, c.right, top + 40.0), Align::Left, TEXT_SECONDARY, o);
    }
}

fn draw_system(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    let Some(s) = &v.stats else {
        empty(p, c, t!("Midiendo…"), o);
        return;
    };
    let blocks = layout(v, c).0;
    if blocks.is_empty() {
        return nothing(p, c, o);
    }
    for (part, b) in blocks {
        let (label, value, frac) = match part {
            IslandPart::Cpu => ("CPU", percent(s.cpu.round() as u32), Some(s.cpu / 100.0)),
            IslandPart::Gpu => {
                let gpu = s.gpu.unwrap_or(0.0);
                ("GPU", percent(gpu.round() as u32), Some(gpu / 100.0))
            }
            IslandPart::Memory => (t!("Memoria"), percent(s.memory.round() as u32), Some(s.memory / 100.0)),
            IslandPart::Battery => {
                let (level, charging) = s.battery.unwrap_or((0, false));
                let label = if charging { t!("Batería (cargando)") } else { t!("Batería") };
                (label, percent(level), Some(level as f32 / 100.0))
            }
            IslandPart::Download => (t!("Bajada"), rate_label(s.down), None),
            IslandPart::Upload => (t!("Subida"), rate_label(s.up), None),
            _ => {
                draw_accessories(p, &b, v, o);
                continue;
            }
        };
        p.fill_round_rect(b, 12.0, CONTROL, o * 0.7);
        p.text(label, Font::Tiny, rect(b.left + 12.0, b.top + 6.0, b.right - 8.0, b.top + 22.0), Align::Left, TEXT_SECONDARY, o);
        p.text(&value, Font::Title, rect(b.left + 12.0, b.top + 20.0, b.right - 8.0, b.top + 44.0), Align::Left, TEXT, o);
        if let Some(f) = frac {
            bar(p, rect(b.left + 12.0, b.top + 47.0, b.right - 12.0, b.top + 50.0), f, TEXT, o);
        }
    }
}

fn draw_accessories(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    for (i, (name, level)) in v.accessories.iter().take(MAX_ACCESSORIES).enumerate() {
        let top = c.top + i as f32 * ROW_ACCESSORY;
        let icon = if *level <= 20 { glyph::BATTERY_LOW } else { glyph::BATTERY_FULL };
        p.text(&icon.to_string(), Font::IconSmall, rect(c.left, top, c.left + 20.0, top + ROW_ACCESSORY), Align::Center, TEXT_SECONDARY, o);
        p.text(name, Font::Caption, rect(c.left + 28.0, top, c.right - 60.0, top + ROW_ACCESSORY), Align::Left, TEXT, o);
        p.text(&percent(u32::from(*level)), Font::Caption, rect(c.right - 56.0, top, c.right, top + ROW_ACCESSORY), Align::Right, TEXT_SECONDARY, o);
    }
}

fn draw_timer(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    if let Some((left, phase)) = &v.timer {
        p.text(left, Font::Clock, rect(c.left, c.top, c.right - 110.0, c.top + 44.0), Align::Left, AWAKE, o);
        let sub = phase.as_deref().unwrap_or(t!("Cuenta atrás"));
        p.text(sub, Font::Caption, rect(c.left, c.top + 46.0, c.right - 110.0, c.top + 66.0), Align::Left, TEXT_SECONDARY, o);
        chip(p, &rect(c.right - 100.0, c.top + 14.0, c.right, c.top + 46.0), t!("Parar"), false, o);
        return;
    }
    let blocks = layout(v, c).0;
    if blocks.is_empty() {
        return nothing(p, c, o);
    }
    for (part, b) in blocks {
        chip(p, &b, &timer_label(part), part == IslandPart::Pomodoro, o);
    }
    let hint = t!("La cuenta atrás se ve en la isla cerrada y avisa con un sonido");
    p.text(hint, Font::Caption, rect(c.left, c.top + 56.0, c.right, c.top + 76.0), Align::Left, TEXT_SECONDARY, o);
}

fn draw_files(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    if v.shelf.is_empty() {
        empty(p, c, t!("Arrastra archivos a la isla para dejarlos aquí"), o);
        return;
    }
    let rows = v.shelf.len().min(MAX_ROWS);
    for (i, (folder, name)) in v.shelf.iter().take(rows).enumerate() {
        let top = c.top + i as f32 * ROW_FILE;
        let icon = if *folder { glyph::FOLDER } else { glyph::DOCUMENT };
        p.text(&icon.to_string(), Font::IconSmall, rect(c.left, top, c.left + 20.0, top + ROW_FILE), Align::Center, TEXT_SECONDARY, o);
        p.text(name, Font::Body, rect(c.left + 30.0, top, c.right, top + ROW_FILE), Align::Left, TEXT, o);
    }
    let blocks = layout(v, c).0;
    let top = c.top + rows as f32 * ROW_FILE + 6.0;
    let right = blocks.first().map_or(c.right, |(_, b)| b.left - 8.0);
    let (left, text) = if v.shelf.len() > rows {
        (c.left + 30.0, tf!("y {} más", v.shelf.len() - rows))
    } else {
        (c.left, t!("Arrástralos fuera para usarlos").to_string())
    };
    p.text(&text, Font::Caption, rect(left, top, right, top + 28.0), Align::Left, TEXT_SECONDARY, o);
    for (part, b) in blocks {
        chip(p, &b, if part == IslandPart::Phone { t!("Al móvil") } else { t!("Vaciar") }, false, o);
    }
}

fn draw_clips(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    if v.clips.is_empty() {
        empty(p, c, t!("Lo que copies aparecerá aquí"), o);
        return;
    }
    for (i, clip) in v.clips.iter().take(MAX_ROWS).enumerate() {
        let top = c.top + i as f32 * ROW_CLIP;
        p.fill_round_rect(rect(c.left, top + 2.0, c.right, top + ROW_CLIP - 2.0), 10.0, CONTROL, o * 0.55);
        match &clip.thumb {
            Some(thumb) => thumb.draw(p, rect(c.left + 5.0, top + ROW_CLIP / 2.0 - 11.0, c.left + 27.0, top + ROW_CLIP / 2.0 + 11.0), o),
            None => p.text(&glyph::PASTE.to_string(), Font::IconSmall, rect(c.left + 6.0, top, c.left + 26.0, top + ROW_CLIP), Align::Center, TEXT_SECONDARY, o),
        }
        p.text(&clip.text, Font::Body, rect(c.left + 34.0, top, c.right - 10.0, top + ROW_CLIP), Align::Left, TEXT, o);
    }
}

/// "1,2 M", "340 K", "820".
pub fn tokens_label(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{} M", kyse_core::i18n::decimal(n as f64 / 1e6, 1)),
        n if n >= 1_000 => format!("{} K", n / 1000),
        n => n.to_string(),
    }
}

fn draw_agents(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    let Some(a) = v.agents.as_ref().filter(|a| !a.sessions.is_empty() || !a.limits.is_empty()) else {
        empty(p, c, t!("No hay sesiones de Claude Code ni Codex de hoy en este PC"), o);
        return;
    };
    let blocks = layout(v, c).0;
    if blocks.is_empty() {
        return nothing(p, c, o);
    }
    for (part, b) in blocks {
        match part {
            IslandPart::AgentsToday => {
                let value = tf!("{} tokens", tokens_label(a.today_tokens));
                let line = rect(b.left, b.top + 14.0, b.right, b.top + 40.0);
                p.text(t!("Hoy"), Font::Tiny, rect(b.left, b.top, b.right, b.top + 16.0), Align::Left, TEXT_SECONDARY, o);
                p.text(&value, Font::Title, line, Align::Left, TEXT, o);
                if a.today_cost > 0.0 {
                    let cost = tf!("≈ {} $ a precio de API", kyse_core::i18n::decimal(a.today_cost, 2));
                    p.text(&cost, Font::Caption, line, Align::Right, TEXT_SECONDARY, o);
                }
            }
            IslandPart::AgentsLimits => draw_limits(p, &b, a, o),
            _ => draw_sessions(p, &b, a, o),
        }
    }
}

fn draw_limits(p: &Painter, c: &Rect, a: &AgentsView, o: f32) {
    for (i, limit) in a.limits.iter().take(MAX_LIMITS).enumerate() {
        let top = c.top + i as f32 * ROW_LIMIT;
        let row = |left: f32, right: f32| rect(left, top, right, top + ROW_LIMIT);
        let color = if limit.used >= 80.0 { crate::theme::island::toast_tint(glyph::WARNING) } else { TEXT };
        p.text(&limit.label, Font::Caption, row(c.left, c.left + 142.0), Align::Left, TEXT, o);
        let mid = top + ROW_LIMIT / 2.0;
        bar(p, rect(c.left + 150.0, mid - 2.0, c.right - 172.0, mid + 2.0), limit.used / 100.0, color, o);
        p.text(&percent(limit.used.round() as u32), Font::Caption, row(c.right - 164.0, c.right - 120.0), Align::Right, color, o);
        p.text(&limit.resets, Font::Caption, row(c.right - 114.0, c.right), Align::Right, TEXT_SECONDARY, o);
    }
}

fn draw_sessions(p: &Painter, c: &Rect, a: &AgentsView, o: f32) {
    for (i, s) in a.sessions.iter().take(3).enumerate() {
        let top = c.top + i as f32 * ROW_AGENT;
        let cy = top + ROW_AGENT / 2.0;
        p.fill_circle(c.left + 5.0, cy, 4.0, if s.active { PLAYING } else { CONTROL }, o);
        let name = format!("{} · {}", s.tool, s.project);
        p.text(&name, Font::Body, rect(c.left + 18.0, top, c.right - 120.0, top + ROW_AGENT), Align::Left, TEXT, o);
        let detail = if s.active { tf!("trabajando · {}", tokens_label(s.tokens)) } else { tokens_label(s.tokens) };
        p.text(&detail, Font::Caption, rect(c.right - 120.0, top, c.right, top + ROW_AGENT), Align::Right, TEXT_SECONDARY, o);
    }
}

fn draw_watch(p: &Painter, c: &Rect, v: &OpenView, o: f32) {
    let active = v.watch.as_ref().is_some_and(|w| w.active);
    match v.watch.as_ref().filter(|w| w.active) {
        Some(w) => {
            let lines: Vec<&str> = w.text.lines().filter(|l| !l.trim().is_empty()).take(2).collect();
            let shown = if lines.is_empty() { t!("(sin texto en la zona)").to_string() } else { lines.join("  ·  ") };
            p.text(&shown, Font::Body, rect(c.left, c.top, c.right, c.top + 24.0), Align::Left, TEXT, o);
            let sub = w.changed.as_deref().unwrap_or(t!("Sin cambios desde que empezaste a vigilar"));
            p.text(sub, Font::Caption, rect(c.left, c.top + 26.0, c.right, c.top + 46.0), Align::Left, TEXT_SECONDARY, o);
        }
        None => {
            let text = t!("Marca una parte de la pantalla (una barra de progreso, un marcador…)");
            p.text(text, Font::Caption, rect(c.left, c.top, c.right, c.top + 20.0), Align::Left, TEXT_SECONDARY, o);
            let text = t!("y la isla te avisa cuando cambie lo que pone");
            p.text(text, Font::Caption, rect(c.left, c.top + 20.0, c.right, c.top + 40.0), Align::Left, TEXT_SECONDARY, o);
        }
    }
    for (r, hit) in watch_chips(c, active) {
        let label = match (hit, active) {
            (Hit::WatchPick, true) => t!("Otra zona"),
            (Hit::WatchPick, false) => t!("Elegir zona"),
            _ => t!("Dejar de vigilar"),
        };
        chip(p, &r, label, !active, o);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(page: IslandPage) -> OpenView {
        OpenView {
            pages: IslandPage::ALL.to_vec(),
            page,
            parts: IslandPart::of(page).to_vec(),
            music: Some(MusicView {
                title: "Tema".into(),
                artist: "Grupo".into(),
                app: "Spotify".into(),
                playing: true,
                has_art: true,
                sample: false,
                position: 30_000,
                duration: 120_000,
                lyrics: Some(["a".into(), "b".into(), "c".into()]),
            }),
            volume: Some((0.5, false, "Altavoces".into())),
            events: Vec::new(),
            calendar_ready: false,
            stats: None,
            timer: None,
            shelf: vec![(false, "a.txt".into()); 7],
            clips: (0..3).map(|id| crate::Clip { id, text: format!("texto {id}"), thumb: None }).collect(),
            agents: None,
            accessories: Vec::new(),
            watch: None,
        }
    }

    /// Fotos de la isla abierta en target/fotos.
    #[test]
    #[ignore]
    fn photos_of_the_island() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gfx = crate::gfx::Gfx::new(144.0).unwrap();
        let limit = |label: &str, used: f32, resets: &str| crate::AgentLimit { label: label.into(), used, resets_at: 0, resets: resets.into() };
        let limits = vec![limit("Claude Code · 5 h", 23.5, "hasta 16:30"), limit("Claude Code · semana", 81.2, "hasta Mié 16:30"), limit("Codex · 5 h", 96.0, "hasta 18:05")];
        let session = |tool: &str, active: bool| crate::AgentSession { tool: tool.into(), project: "Kyse".into(), active, tokens: 1_250_000 };
        for (name, sessions) in [("agentes", vec![session("Claude Code", true), session("Codex", false)]), ("agentes-solo-limites", Vec::new())] {
            let mut v = view(IslandPage::Agents);
            v.agents = Some(AgentsView { limits: limits.clone(), today_tokens: 2_500_000, today_cost: 12.5, sessions });
            shoot(&mut gfx, &v, &dir.join(format!("isla-{name}.bmp")));
        }
        let mut v = view(IslandPage::System);
        v.stats = Some(SystemStats { cpu: 12.0, memory: 48.0, down: 1_200_000, up: 80_000, battery: None, gpu: Some(31.0) });
        v.accessories = vec![("Redmi Buds 6 Pro".into(), 80), ("G305 LIGHTSPEED".into(), 15)];
        shoot(&mut gfx, &v, &dir.join("isla-sistema.bmp"));
    }

    /// Todas las páginas, con datos y vacías, en cada idioma: una hoja por
    /// idioma en target/fotos, para ver si algún texto se corta o se monta.
    #[test]
    #[ignore]
    fn photos_of_every_island_page() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        let (cell_w, cell_h) = (OPEN_W + 16.0, 300.0);
        for language in kyse_core::Language::ALL {
            kyse_core::i18n::set_language(language);
            let mut gfx = crate::gfx::Gfx::new(96.0).unwrap();
            let surface = crate::gfx::Surface::new((cell_w * 4.0) as i32, (cell_h * 4.0) as i32).unwrap();
            gfx.frame(&surface, |p| {
                for (i, page) in IslandPage::ALL.into_iter().enumerate() {
                    for empty in [false, true] {
                        let mut v = view(page);
                        if empty {
                            (v.music, v.volume, v.shelf, v.clips) = (None, None, Vec::new(), Vec::new());
                        } else {
                            v.stats = Some(SystemStats { cpu: 12.0, memory: 48.0, down: 1_200_000, up: 80_000, battery: Some((76, true)), gpu: Some(31.0) });
                            v.accessories = vec![("Redmi Buds 6 Pro".into(), 80)];
                            v.timer = Some(("12:34".into(), Some(t!("Trabajo").into())));
                        }
                        let row = (i / 4) * 2 + usize::from(empty);
                        p.placed((i % 4) as f32 * cell_w, row as f32 * cell_h, 1.0, |p| {
                            let r = rect(0.0, 0.0, OPEN_W, height(&v));
                            p.fill_round_rect(r, 24.0, crate::gfx::rgba(0.0, 0.0, 0.0, 1.0), 1.0);
                            draw(p, &r, &v, 1.0);
                        });
                    }
                }
            })
            .unwrap();
            surface.save(&dir.join(format!("isla-paginas-{}.bmp", language.code())));
        }
        kyse_core::i18n::set_language(kyse_core::Language::Spanish);
    }

    /// La imagen de la isla que sale en el README, en español y en inglés, con
    /// datos inventados: en target/fotos.
    #[test]
    #[ignore]
    fn photo_for_the_readme() {
        use kyse_core::Language;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
        std::fs::create_dir_all(&dir).unwrap();
        for (language, name) in [(Language::Spanish, "es"), (Language::English, "en")] {
            kyse_core::i18n::set_language(language);
            let es = language == Language::Spanish;
            let say = |a: &str, b: &str| if es { a.to_string() } else { b.to_string() };
            let shots = [IslandPage::Music, IslandPage::System, IslandPage::Calendar, IslandPage::Timer].map(|page| {
                let mut v = view(page);
                if let Some(m) = &mut v.music {
                    (m.title, m.artist, m.has_art) = (say("Lluvia en el patio", "Rain in the yard"), say("Los Ejemplos", "The Examples"), false);
                    m.lyrics = Some([say("La tarde se va despacio", "The evening slowly fades"), say("y suena el agua en el patio", "and water sings in the yard"), say("como una radio encendida", "like a radio left on")]);
                }
                v.volume = Some((0.5, false, say("Altavoces", "Speakers")));
                v.stats = Some(SystemStats { cpu: 12.0, memory: 48.0, down: 1_200_000, up: 80_000, battery: Some((76, true)), gpu: Some(31.0) });
                v.accessories = vec![(say("Auriculares", "Headphones"), 80)];
                v.timer = Some(("18:42".into(), Some(t!("Trabajo").into())));
                v.calendar_ready = true;
                let event = |title: String, when: String, now| crate::EventView { title, when, now };
                v.events = vec![
                    event(say("Revisión de diseño", "Design review"), say("Ahora, hasta las 10:45", "Now, until 10:45"), true),
                    event(say("Almuerzo con Sol", "Lunch with Sol"), say("Hoy 13:00–14:00", "Today 13:00–14:00"), false),
                    event(say("Clase de guaraní", "Guarani class"), say("Mañana 18:30–20:00", "Tomorrow 18:30–20:00"), false),
                ];
                v
            });
            let gap = 28.0;
            let row = |a: usize| height(&shots[a]).max(height(&shots[a + 1]));
            let (w, h) = (OPEN_W * 2.0 + gap * 3.0, row(0) + row(2) + gap * 3.0);
            let mut gfx = crate::gfx::Gfx::new(192.0).unwrap();
            let surface = crate::gfx::Surface::new((w * 2.0) as i32, (h * 2.0) as i32).unwrap();
            gfx.frame(&surface, |p| {
                p.fill_round_rect(rect(0.0, 0.0, w, h), 0.0, crate::gfx::rgba(0.996, 0.969, 0.898, 1.0), 1.0);
                for (i, v) in shots.iter().enumerate() {
                    let at = (gap + (i % 2) as f32 * (OPEN_W + gap), if i < 2 { gap } else { gap * 2.0 + row(0) });
                    p.placed(at.0, at.1, 1.0, |p| {
                        let r = rect(0.0, 0.0, OPEN_W, height(v));
                        p.fill_round_rect(r, 24.0, crate::gfx::rgba(0.0, 0.0, 0.0, 1.0), 1.0);
                        draw(p, &r, v, 1.0);
                    });
                }
            })
            .unwrap();
            surface.save(&dir.join(format!("readme-isla-{name}.bmp")));
        }
    }

    fn shoot(gfx: &mut crate::gfx::Gfx, v: &OpenView, path: &std::path::Path) {
        let r = rect(0.0, 0.0, OPEN_W, height(v));
        let surface = crate::gfx::Surface::new((r.right * 1.5) as i32, (r.bottom * 1.5) as i32).unwrap();
        gfx.frame(&surface, |p| {
            p.fill_round_rect(r, 24.0, crate::gfx::rgba(0.0, 0.0, 0.0, 1.0), 1.0);
            draw(p, &r, v, 1.0);
        })
        .unwrap();
        surface.save(path);
    }

    #[test]
    fn tabs_and_controls_are_hit() {
        let r = rect(0.0, 0.0, OPEN_W, 300.0);
        let v = view(IslandPage::Music);
        let (_, centers) = tabs(&r, v.pages.len());
        assert_eq!(hit(&r, &v, centers[2], 24.0), Some(Hit::Tab(IslandPage::System)));
        let c = content(&r);
        let place = |v: &OpenView, part| layout(v, &c).0.into_iter().find(|b| b.0 == part).unwrap().1;
        let (_, seek) = track_geo(&place(&v, IslandPart::Track), true);
        let mid = (seek.left + seek.right) / 2.0;
        assert!(matches!(hit(&r, &v, mid, seek.top + 2.0), Some(Hit::Seek(f)) if (f - 0.5).abs() < 0.01));
        let (px, py, _, _) = transport(&place(&v, IslandPart::Transport))[1];
        assert_eq!(hit(&r, &v, px, py), Some(Hit::Media(MediaCmd::PlayPause)));
        let out = place(&v, IslandPart::Output);
        assert_eq!(hit(&r, &v, out.left + 5.0, out.top + 10.0), Some(Hit::Output));
        // Movido, el botón responde en su sitio nuevo; escondido, no está.
        let mut moved = view(IslandPage::Music);
        moved.parts = vec![IslandPart::Output, IslandPart::Volume, IslandPart::Track];
        let out = place(&moved, IslandPart::Output);
        assert_eq!((out.left, out.top), (c.left, c.top));
        assert_eq!(hit(&r, &moved, out.left + 5.0, out.top + 10.0), Some(Hit::Output));
        assert_eq!(hit(&r, &moved, px, py), None);
        let mut timer = view(IslandPage::Timer);
        timer.parts = vec![IslandPart::Pomodoro, IslandPart::Timer5];
        assert_eq!(hit(&r, &timer, c.right - 20.0, c.top + 20.0), Some(Hit::StartTimer(5)));
    }

    /// Sin tocar nada, cada cosa está donde ha estado siempre.
    #[test]
    fn factory_layout_is_the_one_it_always_had() {
        let c = rect(0.0, 0.0, 448.0, 0.0);
        let v = view(IslandPage::Music);
        let at = |v: &OpenView| layout(v, &c).0.into_iter().map(|(_, b)| (b.left, b.top, b.right)).collect::<Vec<_>>();
        assert_eq!(at(&v), [(0.0, 0.0, 448.0), (0.0, 92.0, 122.0), (134.0, 92.0, 292.0), (304.0, 92.0, 448.0), (0.0, 132.0, 448.0)]);
        assert_eq!(height(&v), HEADER + 206.0 + 12.0);
        let mut v = view(IslandPage::System);
        v.accessories = vec![("Ratón".into(), 50)];
        assert_eq!(height(&v), HEADER + 128.0 + ROW_ACCESSORY + 12.0);
        let shelf = view(IslandPage::Files);
        assert_eq!(at(&shelf), [(260.0, 156.0, 350.0), (358.0, 156.0, 448.0)]);
    }

    /// Ni con el peor orden se sale de la ventana de la isla.
    #[test]
    fn any_order_fits_the_window() {
        use IslandPart as P;
        let mut music = view(IslandPage::Music);
        music.parts = vec![P::Transport, P::Track, P::Volume, P::Lyrics, P::Output];
        let mut system = view(IslandPage::System);
        system.stats = Some(SystemStats { cpu: 1.0, memory: 1.0, down: 0, up: 0, battery: Some((50, false)), gpu: Some(1.0) });
        system.accessories = vec![("Ratón".into(), 50); 9];
        system.parts = vec![P::Cpu, P::Accessories, P::Gpu, P::Memory, P::Battery, P::Download, P::Upload];
        for v in [music, system] {
            assert!(height(&v) <= crate::island::MAX_OPEN_H, "{:?}: {}", v.page, height(&v));
        }
    }

    #[test]
    fn rows_and_heights() {
        let r = rect(0.0, 0.0, OPEN_W, 300.0);
        let c = content(&r);
        let files = view(IslandPage::Files);
        assert_eq!(hit(&r, &files, c.left + 40.0, c.top + ROW_FILE * 1.5), Some(Hit::ShelfRow(1)));
        assert_eq!(hit(&r, &files, c.left + 40.0, c.top + ROW_FILE * 6.5), None, "solo 5 filas");
        let clips = view(IslandPage::Clipboard);
        assert_eq!(hit(&r, &clips, c.left + 40.0, c.top + ROW_CLIP * 2.5), Some(Hit::Clip(2)));
        // Ninguna página pasa del alto de la ventana de la isla.
        for page in IslandPage::ALL {
            assert!(height(&view(page)) <= 276.0, "{page:?}");
        }
    }
}
