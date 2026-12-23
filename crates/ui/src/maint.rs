//! Mantenimiento en Ajustes: limpieza, espacio en disco, rendimiento,
//! actualizaciones, duplicados, salud del PC y desinstalar.
//!
//! La app mide, borra y aplica en sus hilos y manda aquí un [`MaintView`]
//! con lo que hay que enseñar. Esta parte solo dibuja las filas y dice qué
//! se pulsó ([`MaintAction`]).

use crate::app_icons::{self, AppIcon};
use crate::gfx::{inflate, rect, Align, Font, Painter, Rect};
use crate::glyph;
use crate::theme::{size, Palette};
use crate::widgets;

/// Las páginas de mantenimiento de Ajustes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaintPage {
    Clean,
    Disk,
    Performance,
    Updates,
    Duplicates,
    Health,
    Uninstall,
}

/// Lo que se pulsó en una página de mantenimiento. Los índices son los de
/// las listas del último [`MaintView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaintAction {
    /// Se abrió una página: la app mide lo que haga falta.
    Opened(MaintPage),
    ScanClean,
    ToggleClean(u16),
    Clean,
    ScanDrive(u16),
    PickFolder,
    DiskEnter(u16),
    DiskUp,
    DiskReveal(u16),
    DiskRecycle(u16),
    DiskStop,
    Startup(u16),
    Tweak(u16),
    RestorePoint,
    CheckUpdates,
    Update(u16),
    UpdateAll,
    /// Duplicados: buscar en las carpetas del usuario, en otra o parar.
    DupHome,
    DupPick,
    DupStop,
    /// Grupo y archivo.
    DupRecycle(u16, u16),
    DupReveal(u16, u16),
    HealthRefresh,
    /// Temperaturas y desgaste de los discos (pide permiso).
    HealthDetails,
    AppsRefresh,
    Uninstall(u16),
    /// Restos tras desinstalar: a la Papelera o dejarlos.
    LeftoversClean,
    LeftoversKeep,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaintView {
    pub clean: Vec<CleanRow>,
    /// Qué se está haciendo ("Limpiando…"); mientras, no se puede pulsar.
    pub clean_busy: Option<String>,
    /// Resultado de lo último ("Liberados 3,2 GB").
    pub clean_status: Option<String>,
    pub drives: Vec<DriveRow>,
    pub disk: Option<DiskView>,
    pub startup: Vec<StartupRow>,
    pub tweaks: Vec<TweakRow>,
    pub perf_busy: Option<String>,
    pub perf_status: Option<String>,
    pub updates: Vec<UpdateRow>,
    /// Ya se buscó (si no, la lista vacía es "buscando…").
    pub updates_checked: bool,
    pub updates_busy: Option<String>,
    pub updates_status: Option<String>,
    /// Grupos de archivos iguales, de los que más sobra a los que menos.
    pub dups: Vec<DupGroup>,
    /// Dónde se buscó ("Tus carpetas", "D:\Fotos").
    pub dup_scope: Option<String>,
    pub dup_busy: Option<String>,
    pub dup_status: Option<String>,
    pub health: Vec<HealthRow>,
    pub health_busy: Option<String>,
    pub health_status: Option<String>,
    pub apps: Vec<AppRow>,
    pub apps_busy: Option<String>,
    pub apps_status: Option<String>,
    /// Lo que dejó la última app desinstalada.
    pub leftovers: Option<Leftovers>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DupGroup {
    /// Lo que ocupa cada copia.
    pub size: u64,
    pub files: Vec<DupFile>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DupFile {
    pub name: String,
    /// Carpeta y fecha.
    pub sub: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HealthRow {
    pub icon: char,
    pub label: String,
    pub value: String,
    pub sub: String,
    /// Algo va mal (se pinta en rojo).
    pub warn: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppRow {
    pub name: String,
    pub icon: AppIcon,
    /// Editor y versión.
    pub sub: String,
    pub size: u64,
    /// "Desinstalando…", "Desinstalada".
    pub status: Option<String>,
    /// Ya no está en el disco: solo queda su entrada en la lista.
    pub lost: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Leftovers {
    pub app: String,
    /// Ruta (o clave del registro) y lo que ocupa.
    pub items: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpdateRow {
    pub name: String,
    pub icon: AppIcon,
    pub version: String,
    pub available: String,
    /// "Actualizando…", "Actualizada", "No se pudo".
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CleanRow {
    pub label: String,
    pub sub: String,
    /// Lo que ocupa; `None` si no se puede saber antes de limpiar.
    pub size: Option<u64>,
    pub measuring: bool,
    /// Hay partes que no se pudieron leer (sin permiso): es "al menos".
    pub partial: bool,
    pub admin: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DriveRow {
    pub label: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiskView {
    pub path: String,
    pub total: u64,
    /// De mayor a menor.
    pub entries: Vec<DiskEntry>,
    /// Analizando: archivos y bytes vistos hasta ahora.
    pub scanning: Option<(u64, u64)>,
    pub can_up: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiskEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    /// Archivos que contiene (carpetas) o 0.
    pub items: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StartupRow {
    pub name: String,
    pub icon: AppIcon,
    pub command: String,
    pub enabled: bool,
    pub admin: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TweakRow {
    pub label: String,
    pub sub: String,
    pub on: bool,
    pub admin: bool,
}

/// Una fila de mantenimiento dentro de una tarjeta de Ajustes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MaintRow {
    Clean { index: u16, row: CleanRow, busy: bool },
    CleanTotal { selected: u64, unknown: bool, count: usize, busy: Option<String> },
    Drive { index: u16, row: DriveRow },
    DiskHeader { path: String, sub: String, can_up: bool, scanning: bool },
    DiskMap { entries: Vec<DiskEntry>, total: u64 },
    DiskEntry { index: u16, entry: DiskEntry, frac: f32 },
    Startup { index: u16, row: StartupRow, busy: bool },
    Tweak { index: u16, row: TweakRow, busy: bool },
    UpdatesHeader { count: usize, checked: bool, busy: Option<String> },
    Update { index: u16, row: UpdateRow, busy: bool },
    DupHeader { scope: Option<String>, busy: Option<String>, groups: usize, wasted: u64 },
    DupGroupHead { size: u64, count: usize },
    DupFile { group: u16, index: u16, file: DupFile },
    HealthHeader { busy: Option<String> },
    Health { row: HealthRow },
    AppsHeader { count: usize, busy: Option<String> },
    App { index: u16, row: AppRow, busy: bool },
    LeftoversHead { app: String, count: usize, size: u64 },
    Leftover { path: String, size: u64 },
}

/// Un botón dentro de una fila.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ButtonKind {
    /// Botón con icono y texto.
    Text { icon: char, label: &'static str, primary: bool },
    /// Solo icono (con su nombre para lectores de pantalla).
    Icon { icon: char, name: &'static str },
    /// Un bloque del mapa del disco (no se dibuja: lo pinta el mapa).
    Tile { name: String },
}

/// Alto del mapa del disco.
const MAP_H: f32 = 320.0;
/// Bloques como mucho en el mapa (el resto, juntos).
const MAP_TILES: usize = 60;

impl MaintRow {
    pub(crate) fn height(&self) -> f32 {
        match self {
            MaintRow::DiskMap { .. } => MAP_H,
            MaintRow::DiskEntry { .. } | MaintRow::DupFile { .. } | MaintRow::Leftover { .. } => 52.0,
            MaintRow::DupGroupHead { .. } => 40.0,
            _ => 64.0,
        }
    }

    /// Lo que hace un clic en la fila entera (si hace algo).
    pub(crate) fn action(&self) -> Option<MaintAction> {
        match self {
            MaintRow::Clean { index, busy: false, .. } => Some(MaintAction::ToggleClean(*index)),
            MaintRow::Drive { index, .. } => Some(MaintAction::ScanDrive(*index)),
            MaintRow::DiskEntry { index, entry, .. } => {
                Some(if entry.is_dir { MaintAction::DiskEnter(*index) } else { MaintAction::DiskReveal(*index) })
            }
            MaintRow::Startup { index, busy: false, .. } => Some(MaintAction::Startup(*index)),
            MaintRow::Tweak { index, busy: false, .. } => Some(MaintAction::Tweak(*index)),
            _ => None,
        }
    }

    /// Los botones de la fila, con su sitio.
    pub(crate) fn buttons(&self, r: Rect) -> Vec<(Rect, MaintAction, ButtonKind)> {
        let cy = (r.top + r.bottom) / 2.0;
        let mut out = Vec::new();
        // De derecha a izquierda.
        let mut right = r.right - 16.0;
        let text = |out: &mut Vec<_>, right: &mut f32, w: f32, action, icon, label: &'static str, primary| {
            let w = widgets::button_width(label, w);
            let b = rect(*right - w, cy - 16.0, *right, cy + 16.0);
            *right -= w + 8.0;
            out.push((b, action, ButtonKind::Text { icon, label, primary }));
        };
        match self {
            MaintRow::CleanTotal { busy: None, selected, unknown, count, .. } => {
                if *count > 0 && (*selected > 0 || *unknown) {
                    text(&mut out, &mut right, 112.0, MaintAction::Clean, glyph::DELETE, t!("Limpiar"), true);
                }
                text(&mut out, &mut right, 112.0, MaintAction::ScanClean, glyph::REFRESH, t!("Analizar"), false);
            }
            MaintRow::DiskHeader { can_up, scanning, .. } => {
                if *scanning {
                    text(&mut out, &mut right, 96.0, MaintAction::DiskStop, glyph::CLOSE, t!("Parar"), false);
                } else {
                    text(&mut out, &mut right, 150.0, MaintAction::PickFolder, glyph::FOLDER, t!("Otra carpeta…"), false);
                }
                if *can_up {
                    text(&mut out, &mut right, 96.0, MaintAction::DiskUp, glyph::CHEVRON_UP, t!("Subir"), false);
                }
            }
            MaintRow::UpdatesHeader { count, busy: None, .. } => {
                if *count > 0 {
                    text(&mut out, &mut right, 170.0, MaintAction::UpdateAll, glyph::DOWNLOAD, t!("Actualizar todas"), true);
                }
                text(&mut out, &mut right, 112.0, MaintAction::CheckUpdates, glyph::REFRESH, t!("Buscar"), false);
            }
            MaintRow::Update { index, row, busy: false } if row.status.is_none() => {
                text(&mut out, &mut right, 124.0, MaintAction::Update(*index), glyph::DOWNLOAD, t!("Actualizar"), false);
            }
            MaintRow::DupHeader { busy, .. } => {
                if busy.is_some() {
                    text(&mut out, &mut right, 96.0, MaintAction::DupStop, glyph::CLOSE, t!("Parar"), false);
                } else {
                    text(&mut out, &mut right, 150.0, MaintAction::DupPick, glyph::FOLDER, t!("Otra carpeta…"), false);
                    text(&mut out, &mut right, 150.0, MaintAction::DupHome, glyph::SEARCH, t!("Mis carpetas"), true);
                }
            }
            MaintRow::DupFile { group, index, .. } => {
                let icon = |out: &mut Vec<_>, right: &mut f32, action, icon, name| {
                    let b = rect(*right - 32.0, cy - 16.0, *right, cy + 16.0);
                    *right -= 40.0;
                    out.push((b, action, ButtonKind::Icon { icon, name }));
                };
                icon(&mut out, &mut right, MaintAction::DupRecycle(*group, *index), glyph::DELETE, t!("Mandar esta copia a la Papelera"));
                icon(&mut out, &mut right, MaintAction::DupReveal(*group, *index), glyph::FOLDER, t!("Mostrar en el Explorador"));
            }
            MaintRow::HealthHeader { busy: None } => {
                text(&mut out, &mut right, 150.0, MaintAction::HealthDetails, glyph::SHIELD, t!("Más detalles"), false);
                text(&mut out, &mut right, 124.0, MaintAction::HealthRefresh, glyph::REFRESH, t!("Actualizar"), false);
            }
            MaintRow::AppsHeader { busy: None, .. } => {
                text(&mut out, &mut right, 124.0, MaintAction::AppsRefresh, glyph::REFRESH, t!("Actualizar"), false);
            }
            MaintRow::App { index, row, busy: false } if row.status.is_none() => {
                if row.lost {
                    text(&mut out, &mut right, 160.0, MaintAction::Uninstall(*index), glyph::CLOSE, t!("Quitar de la lista"), false);
                } else {
                    text(&mut out, &mut right, 130.0, MaintAction::Uninstall(*index), glyph::DELETE, t!("Desinstalar"), false);
                }
            }
            MaintRow::LeftoversHead { count, .. } => {
                text(&mut out, &mut right, 96.0, MaintAction::LeftoversKeep, glyph::CLOSE, if *count > 0 { t!("Dejar") } else { t!("Cerrar") }, false);
                if *count > 0 {
                    text(&mut out, &mut right, 160.0, MaintAction::LeftoversClean, glyph::DELETE, t!("A la Papelera"), true);
                }
            }
            MaintRow::DiskEntry { index, .. } => {
                let icon = |out: &mut Vec<_>, right: &mut f32, action, icon, name| {
                    let b = rect(*right - 32.0, cy - 16.0, *right, cy + 16.0);
                    *right -= 40.0;
                    out.push((b, action, ButtonKind::Icon { icon, name }));
                };
                icon(&mut out, &mut right, MaintAction::DiskRecycle(*index), glyph::DELETE, t!("Mandar a la Papelera"));
                icon(&mut out, &mut right, MaintAction::DiskReveal(*index), glyph::FOLDER, t!("Mostrar en el Explorador"));
            }
            MaintRow::DiskMap { entries, total } => {
                let area = map_area(r);
                for (i, tile) in treemap(area, entries, *total).into_iter().enumerate() {
                    let e = &entries[i];
                    let action = if e.is_dir { MaintAction::DiskEnter(i as u16) } else { MaintAction::DiskReveal(i as u16) };
                    let name = format!("{}, {}", e.name, fmt_bytes(e.size));
                    out.push((tile, action, ButtonKind::Tile { name }));
                }
            }
            _ => {}
        }
        out
    }

    /// Nombre y ayuda para lectores de pantalla.
    pub(crate) fn access(&self) -> (String, String) {
        match self {
            MaintRow::Clean { row, .. } => {
                let state = if row.selected { t!("marcado") } else { t!("sin marcar") };
                (format!("{}: {}, {state}", row.label, size_text(row)), row.sub.clone())
            }
            MaintRow::CleanTotal { selected, count, busy, .. } => match busy {
                Some(b) => (b.clone(), String::new()),
                None => (tf!("Marcado: {} en {count} categorías", fmt_bytes(*selected)), String::new()),
            },
            MaintRow::Drive { row, .. } => (tf!("Analizar {}", row.label), drive_sub(row)),
            MaintRow::DiskHeader { path, sub, .. } => (path.clone(), sub.clone()),
            MaintRow::DiskMap { .. } => (t!("Mapa del disco").into(), t!("Cada bloque mide lo que ocupa").into()),
            MaintRow::DiskEntry { entry, .. } => {
                let kind = if entry.is_dir { t!("carpeta") } else { t!("archivo") };
                (format!("{}, {kind}, {}", entry.name, fmt_bytes(entry.size)), String::new())
            }
            MaintRow::Startup { row, .. } => {
                (format!("{}: {}", row.name, if row.enabled { t!("se abre al iniciar") } else { t!("no se abre") }), row.command.clone())
            }
            MaintRow::Tweak { row, .. } => (format!("{}: {}", row.label, if row.on { t!("activado") } else { t!("desactivado") }), row.sub.clone()),
            MaintRow::UpdatesHeader { count, busy, .. } => match busy {
                Some(b) => (b.clone(), String::new()),
                None => (tf!("{count} apps con versión nueva"), String::new()),
            },
            MaintRow::Update { row, .. } => (tf!("{}: {} a {}", row.name, row.version, row.available), row.status.clone().unwrap_or_default()),
            MaintRow::DupHeader { busy, groups, wasted, .. } => match busy {
                Some(b) => (b.clone(), String::new()),
                None => (tf!("{groups} grupos de archivos repetidos, {} de sobra", fmt_bytes(*wasted)), String::new()),
            },
            MaintRow::DupGroupHead { size, count } => (tf!("{count} copias de {}", fmt_bytes(*size)), String::new()),
            MaintRow::DupFile { file, .. } => (file.name.clone(), file.sub.clone()),
            MaintRow::HealthHeader { busy } => (busy.clone().unwrap_or_else(|| t!("Salud del PC").into()), String::new()),
            MaintRow::Health { row } => (format!("{}: {}", row.label, row.value), row.sub.clone()),
            MaintRow::AppsHeader { count, busy } => (busy.clone().unwrap_or_else(|| tf!("{count} apps instaladas")), String::new()),
            MaintRow::App { row, .. } => (format!("{}, {}", row.name, fmt_bytes(row.size)), row.status.clone().unwrap_or_else(|| row.sub.clone())),
            MaintRow::LeftoversHead { app, count, size } => (tf!("{app} dejó {count} restos, {}", fmt_bytes(*size)), String::new()),
            MaintRow::Leftover { path, size } => (format!("{path}, {}", fmt_bytes(*size)), String::new()),
        }
    }

    /// Texto por el que se encuentra en el buscador de Ajustes.
    pub(crate) fn search_text(&self) -> Option<(String, String)> {
        match self {
            MaintRow::Tweak { row, .. } => Some((row.label.clone(), tf!("{} rendimiento optimizar", row.sub))),
            MaintRow::Clean { row, .. } => Some((row.label.clone(), tf!("{} limpiar borrar caché", row.sub))),
            MaintRow::App { row, .. } => Some((row.name.clone(), tf!("{} desinstalar quitar", row.sub))),
            MaintRow::Health { row } => Some((row.label.clone(), tf!("{} {} salud", row.value, row.sub))),
            _ => None,
        }
    }
}

pub(crate) fn draw_row(p: &Painter, pal: &Palette, r: Rect, row: &MaintRow) {
    let cy = (r.top + r.bottom) / 2.0;
    let text_l = r.left + 52.0;
    let icon_r = rect(r.left + 16.0, cy - 10.0, r.left + 36.0, cy + 10.0);
    // El texto acaba donde empiece el primer botón, mida lo que mida.
    let buttons_l = match row {
        MaintRow::DiskMap { .. } => r.right,
        _ => row.buttons(r).iter().map(|(b, ..)| b.left - 12.0).fold(r.right, f32::min),
    };
    let two_lines = |label: &str, sub: &str, right: f32, enabled: bool| {
        let right = right.min(buttons_l);
        let fg = if enabled { pal.text } else { pal.text_disabled };
        widgets::row_text(p, label, sub, (text_l, right), cy, fg, pal.text_tertiary);
    };
    // El icono de verdad de la app; mientras no se encuentre, uno genérico.
    let app_icon = |icon: &AppIcon| {
        if !app_icons::draw(p, icon, rect(r.left + 14.0, cy - 12.0, r.left + 38.0, cy + 12.0), 1.0) {
            p.text(&glyph::APP.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
        }
    };
    let shield = |right: f32| {
        // Necesita administrador: Windows pedirá permiso.
        p.text(&glyph::SHIELD.to_string(), Font::IconSmall, rect(right - 18.0, cy - 9.0, right, cy + 9.0), Align::Center, pal.text_secondary, 1.0);
    };
    match row {
        MaintRow::Clean { row: c, busy, .. } => {
            checkbox(p, pal, rect(r.left + 17.0, cy - 9.0, r.left + 35.0, cy + 9.0), c.selected, !busy);
            let size = size_text(c);
            p.text(&size, Font::Label, rect(r.right - 150.0, r.top, r.right - 20.0, r.bottom), Align::Right, pal.text, 1.0);
            let mut right = r.right - 20.0 - p.measure(Font::Label, &size) - 12.0;
            if c.admin {
                shield(right);
                right -= 26.0;
            }
            two_lines(&c.label, &c.sub, right, !busy);
        }
        MaintRow::CleanTotal { selected, unknown, count, busy } => {
            p.text(&glyph::BROOM.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 16.0 - 112.0 * 2.0 - 24.0;
            match busy {
                Some(b) => two_lines(b, t!("Puedes seguir usando el PC mientras tanto"), right, true),
                None if *count == 0 => two_lines(t!("Marca lo que quieras borrar"), t!("Nada se borra hasta que pulses Limpiar"), right, true),
                None => {
                    let total = if *unknown && *selected == 0 { t!("tamaño por saber").to_string() } else { fmt_bytes(*selected) };
                    two_lines(&tf!("Marcado: {total}"), &if *count == 1 { t!("1 categoría. Lo que esté en uso se salta").to_string() } else { tf!("{count} categorías. Lo que esté en uso se salta") }, right, true);
                }
            }
        }
        MaintRow::Drive { row: d, .. } => {
            p.text(&glyph::DRIVE.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 56.0;
            two_lines(&d.label, &drive_sub(d), right - 140.0, true);
            // Barra de lo usado.
            let bar = rect(right - 120.0, cy - 3.0, right, cy + 3.0);
            p.fill_round_rect(bar, 3.0, pal.control_strong, 1.0);
            let used = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
            let fill = rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * used.clamp(0.0, 1.0), bar.bottom);
            p.fill_round_rect(fill, 3.0, if used > 0.9 { pal.danger } else { pal.accent }, 1.0);
            let chevron = rect(r.right - 44.0, r.top, r.right - 16.0, r.bottom);
            p.text(&glyph::CHEVRON_RIGHT.to_string(), Font::IconSmall, chevron, Align::Center, pal.text_secondary, 1.0);
        }
        MaintRow::DiskHeader { path, sub, .. } => {
            p.text(&glyph::FOLDER.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            two_lines(path, sub, r.right - 16.0 - 260.0, true);
        }
        MaintRow::DiskMap { entries, total } => {
            let area = map_area(r);
            p.fill_round_rect(area, size::RADIUS_CONTROL, pal.control, 1.0);
            for (i, tile) in treemap(area, entries, *total).into_iter().enumerate() {
                let e = &entries[i];
                // Carpetas en el color de énfasis, más claras cuanto más abajo;
                // los archivos, neutros.
                let inner = inflate(tile, -1.0);
                if e.is_dir {
                    let alpha = (0.85 - i as f32 * 0.035).max(0.3);
                    p.fill_round_rect(inner, 4.0, pal.accent, alpha);
                } else {
                    p.fill_round_rect(inner, 4.0, pal.control_strong, 1.0);
                }
                let (w, h) = (tile.right - tile.left, tile.bottom - tile.top);
                if w > 64.0 && h > 36.0 {
                    let fg = if e.is_dir { pal.on_accent } else { pal.text };
                    let t = rect(inner.left + 8.0, inner.top + 6.0, inner.right - 6.0, inner.top + 24.0);
                    p.text(&e.name, Font::Caption, t, Align::Left, fg, 1.0);
                    let s = rect(t.left, t.bottom, t.right, t.bottom + 16.0);
                    p.text(&fmt_bytes(e.size), Font::Caption, s, Align::Left, fg, 0.8);
                }
            }
        }
        MaintRow::DiskEntry { entry, frac, .. } => {
            let icon = if entry.is_dir { glyph::FOLDER } else { glyph::DOCUMENT };
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let size_right = r.right - 16.0 - 80.0;
            let size = fmt_bytes(entry.size);
            p.text(&size, Font::Label, rect(size_right - 110.0, r.top, size_right - 8.0, r.bottom), Align::Right, pal.text, 1.0);
            let right = size_right - 120.0;
            let sub = if entry.is_dir { tf!("{} archivos", fmt_count(entry.items)) } else { t!("Archivo").to_string() };
            two_lines(&entry.name, &sub, right - 90.0, true);
            let bar = rect(right - 80.0, cy - 3.0, right, cy + 3.0);
            p.fill_round_rect(bar, 3.0, pal.control_strong, 1.0);
            p.fill_round_rect(rect(bar.left, bar.top, bar.left + 80.0 * frac.clamp(0.0, 1.0), bar.bottom), 3.0, pal.accent, 1.0);
        }
        MaintRow::Startup { row: s, busy, .. } => {
            app_icon(&s.icon);
            let mut right = r.right - 80.0;
            if s.admin {
                shield(right);
                right -= 26.0;
            }
            two_lines(&s.name, &s.command, right, !busy);
            let k = if s.enabled { 1.0 } else { 0.0 };
            widgets::toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), k, !busy);
        }
        MaintRow::UpdatesHeader { count, checked, busy } => {
            p.text(&glyph::DOWNLOAD.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 16.0;
            match busy {
                Some(b) => two_lines(b, t!("Puedes seguir usando el PC; algunas apps pedirán permiso"), right, true),
                None if !checked => two_lines(t!("Buscando versiones nuevas…"), t!("Con winget, el gestor de apps de Windows"), right, true),
                None if *count == 0 => two_lines(t!("Todo al día"), t!("Ninguna app de winget tiene versión nueva"), right, true),
                None => {
                    two_lines(&if *count == 1 { t!("1 app tiene versión nueva").to_string() } else { tf!("{count} apps tienen versión nueva") }, t!("Se actualizan sin ventanas; algunas pedirán permiso"), right, true);
                }
            }
        }
        MaintRow::Update { row: u, busy, .. } => {
            app_icon(&u.icon);
            let sub = match &u.status {
                Some(s) => s.clone(),
                None => format!("{} → {}", u.version, u.available),
            };
            let right = if u.status.is_none() && !busy { r.right - 16.0 - 124.0 - 12.0 } else { r.right - 16.0 };
            two_lines(&u.name, &sub, right, true);
        }
        MaintRow::DupHeader { scope, busy, groups, wasted } => {
            p.text(&glyph::COPIES.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 16.0 - 150.0 * 2.0 - 24.0;
            match (busy, scope) {
                (Some(b), _) => two_lines(b, t!("Puedes seguir usando el PC mientras tanto"), r.right - 16.0 - 96.0 - 12.0, true),
                (None, None) => two_lines(t!("Busca archivos repetidos"), t!("Compara el contenido. Nada se borra sin preguntar"), right, true),
                (None, Some(scope)) if *groups == 0 => two_lines(t!("Ningún archivo repetido"), scope, right, true),
                (None, Some(scope)) => two_lines(&tf!("{} de sobra en {groups} grupos", fmt_bytes(*wasted)), scope, right, true),
            }
        }
        MaintRow::DupGroupHead { size, count } => {
            let text = tf!("{count} copias de {}", fmt_bytes(*size));
            p.text(&text, Font::Caption, rect(r.left + 16.0, r.top + 12.0, r.right - 16.0, r.bottom), Align::Left, pal.text_secondary, 1.0);
        }
        MaintRow::DupFile { file, .. } => {
            p.text(&glyph::DOCUMENT.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            two_lines(&file.name, &file.sub, r.right - 16.0 - 80.0 - 8.0, true);
        }
        MaintRow::HealthHeader { busy } => {
            p.text(&glyph::HEART.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 16.0;
            match busy {
                Some(b) => two_lines(b, t!("Tarda unos segundos"), right, true),
                None => two_lines(t!("Discos, batería y temperaturas"), t!("«Más detalles» pide permiso para leer el desgaste y la temperatura de los discos"), right, true),
            }
        }
        MaintRow::Health { row: h } => {
            p.text(&h.icon.to_string(), Font::Icon, icon_r, Align::Center, if h.warn { pal.danger } else { pal.text_secondary }, 1.0);
            let value_w = p.measure(Font::Label, &h.value).min(220.0);
            p.text(&h.value, Font::Label, rect(r.right - 20.0 - value_w - 4.0, r.top, r.right - 20.0, r.bottom), Align::Right, if h.warn { pal.danger } else { pal.text }, 1.0);
            two_lines(&h.label, &h.sub, r.right - 20.0 - value_w - 16.0, true);
        }
        MaintRow::AppsHeader { count, busy } => {
            p.text(&glyph::UNINSTALL.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let right = r.right - 16.0;
            match busy {
                Some(b) => two_lines(b, t!("Sigue los pasos del desinstalador de la app"), right, true),
                None => two_lines(&tf!("{count} apps instaladas"), t!("Al acabar, Kyse busca las carpetas que dejan y te las enseña"), right, true),
            }
        }
        MaintRow::App { row: a, busy, .. } => {
            app_icon(&a.icon);
            let sub = a.status.clone().unwrap_or_else(|| a.sub.clone());
            let button = a.status.is_none() && !busy;
            let size_right = if button { buttons_l } else { r.right - 16.0 };
            if a.size > 0 {
                let size = fmt_bytes(a.size);
                p.text(&size, Font::Label, rect(size_right - 110.0, r.top, size_right, r.bottom), Align::Right, pal.text, 1.0);
            }
            two_lines(&a.name, &sub, size_right - 120.0, !busy);
        }
        MaintRow::LeftoversHead { app, count, size } => {
            p.text(&glyph::WARNING.to_string(), Font::Icon, icon_r, Align::Center, pal.accent, 1.0);
            let right = r.right - 16.0;
            if *count == 0 {
                two_lines(&tf!("{app} no dejó nada"), t!("Ni carpetas ni claves del registro"), right, true);
            } else {
                two_lines(&tf!("{app} dejó {count} restos ({})", fmt_bytes(*size)), t!("Las carpetas van a la Papelera; las claves del registro se guardan antes en un .reg"), right, true);
            }
        }
        MaintRow::Leftover { path, size } => {
            let icon = if path.starts_with("HKEY") { glyph::DEVELOPER } else { glyph::FOLDER };
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let size_text = if *size > 0 { fmt_bytes(*size) } else { String::new() };
            p.text(&size_text, Font::Label, rect(r.right - 130.0, r.top, r.right - 20.0, r.bottom), Align::Right, pal.text, 1.0);
            p.text(path, Font::Body, rect(text_l, r.top, r.right - 140.0, r.bottom), Align::Left, pal.text, 1.0);
        }
        MaintRow::Tweak { row: t, busy, .. } => {
            p.text(&glyph::SPARKLE.to_string(), Font::Icon, icon_r, Align::Center, pal.text_secondary, 1.0);
            let mut right = r.right - 80.0;
            if t.admin {
                shield(right);
                right -= 26.0;
            }
            two_lines(&t.label, &t.sub, right, !busy);
            let k = if t.on { 1.0 } else { 0.0 };
            widgets::toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), k, !busy);
        }
    }
}

/// Dibuja un botón de fila.
pub(crate) fn draw_button(p: &Painter, pal: &Palette, r: Rect, kind: &ButtonKind, hovered: bool) {
    match kind {
        ButtonKind::Text { icon, label, primary: true } => {
            p.fill_round_rect(r, size::RADIUS_CONTROL, pal.accent, if hovered { 0.9 } else { 1.0 });
            let w = 16.0 + 6.0 + p.measure(Font::Body, label);
            let x = (r.left + r.right - w) / 2.0;
            let cy = (r.top + r.bottom) / 2.0;
            p.text(&icon.to_string(), Font::IconSmall, rect(x, cy - 8.0, x + 16.0, cy + 8.0), Align::Center, pal.on_accent, 1.0);
            p.text(label, Font::Body, rect(x + 22.0, r.top, r.right, r.bottom), Align::Left, pal.on_accent, 1.0);
        }
        ButtonKind::Text { icon, label, primary: false } => widgets::button(p, pal, r, *icon, label, hovered),
        ButtonKind::Icon { icon, .. } => {
            if hovered {
                p.fill_round_rect(r, size::RADIUS_CONTROL, pal.control_strong, 1.0);
            }
            p.text(&icon.to_string(), Font::IconSmall, r, Align::Center, pal.text_secondary, 1.0);
        }
        ButtonKind::Tile { .. } => {
            if hovered {
                p.stroke_round_rect(inflate(r, -1.5), 4.0, pal.text, 1.0, 2.0);
            }
        }
    }
}

fn checkbox(p: &Painter, pal: &Palette, r: Rect, on: bool, enabled: bool) {
    let o = if enabled { 1.0 } else { 0.45 };
    if on {
        p.fill_round_rect(r, 4.0, pal.accent, o);
        p.text(&glyph::CHECK.to_string(), Font::IconSmall, r, Align::Center, pal.on_accent, o);
    } else {
        p.stroke_round_rect(inflate(r, -0.5), 3.5, pal.text_secondary, o, 1.0);
    }
}

fn map_area(r: Rect) -> Rect {
    rect(r.left + 12.0, r.top + 12.0, r.right - 12.0, r.bottom - 12.0)
}

fn size_text(c: &CleanRow) -> String {
    match (c.measuring, c.size) {
        (true, _) => t!("Midiendo…").into(),
        (false, None) => t!("Por saber").into(),
        // Sin permiso para mirar dentro, cero no es un dato.
        (false, Some(0)) if c.partial => t!("Por saber").into(),
        (false, Some(0)) if !c.partial => t!("Vacío").into(),
        (false, Some(b)) if c.partial => format!("≥ {}", fmt_bytes(b)),
        (false, Some(b)) => fmt_bytes(b),
    }
}

fn drive_sub(d: &DriveRow) -> String {
    tf!("{} libres de {}", fmt_bytes(d.free), fmt_bytes(d.total))
}

/// "1,4 GB", "820 MB", "12 KB".
pub fn fmt_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if b < 1024 {
        return format!("{b} bytes");
    }
    let mut v = b as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    format!("{} {}", kyse_core::i18n::decimal(v, usize::from(v < 100.0)), UNITS[unit])
}

pub use kyse_core::i18n::thousands as fmt_count;

/// Mapa de bloques "squarified" (Bruls, Huizing y van Wijk): cada entrada un
/// rectángulo con área proporcional a su tamaño, lo más cuadrados posible.
/// Las entradas vienen de mayor a menor; se devuelven en el mismo orden.
pub(crate) fn treemap(area: Rect, entries: &[DiskEntry], total: u64) -> Vec<Rect> {
    let n = entries.len().min(MAP_TILES);
    let sum: u64 = entries[..n].iter().map(|e| e.size).sum();
    let total = total.max(sum).max(1) as f64;
    let (w, h) = ((area.right - area.left) as f64, (area.bottom - area.top) as f64);
    if n == 0 || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    // Áreas en píxeles. Lo que no entra en el mapa (otras entradas) queda
    // como hueco al final, para que los bloques sigan siendo proporcionales.
    let scale = w * h / total;
    let areas: Vec<f64> = entries[..n].iter().map(|e| (e.size as f64 * scale).max(0.0)).collect();
    let mut out = vec![rect(0.0, 0.0, 0.0, 0.0); n];
    let (mut x, mut y, mut rw, mut rh) = (area.left as f64, area.top as f64, w, h);
    let mut i = 0;
    while i < n {
        let side = rw.min(rh);
        if side <= 0.5 {
            break;
        }
        // Se van añadiendo a la fila mientras el peor aspecto mejore.
        let mut j = i + 1;
        let mut row_sum = areas[i];
        let mut best = worst(&areas[i..j], row_sum, side);
        while j < n {
            let next_sum = row_sum + areas[j];
            let next = worst(&areas[i..=j], next_sum, side);
            if next > best {
                break;
            }
            best = next;
            row_sum = next_sum;
            j += 1;
        }
        // Se coloca la fila a lo largo del lado corto.
        let thick = if side > 0.0 { row_sum / side } else { 0.0 };
        let mut offset = 0.0;
        for k in i..j {
            let len = if row_sum > 0.0 { areas[k] / row_sum * side } else { 0.0 };
            out[k] = if rw >= rh {
                rect(x as f32, (y + offset) as f32, (x + thick) as f32, (y + offset + len) as f32)
            } else {
                rect((x + offset) as f32, y as f32, (x + offset + len) as f32, (y + thick) as f32)
            };
            offset += len;
        }
        if rw >= rh {
            x += thick;
            rw -= thick;
        } else {
            y += thick;
            rh -= thick;
        }
        i = j;
    }
    out
}

/// El peor aspecto (lado largo / corto) de una fila de bloques.
fn worst(row: &[f64], sum: f64, side: f64) -> f64 {
    if sum <= 0.0 {
        return f64::MAX;
    }
    let (min, max) = row.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &a| (lo.min(a), hi.max(a)));
    let s2 = side * side;
    let sum2 = sum * sum;
    (s2 * max / sum2).max(sum2 / (s2 * min.max(1e-9)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(sizes: &[u64]) -> Vec<DiskEntry> {
        sizes.iter().map(|&size| DiskEntry { name: String::new(), size, is_dir: true, items: 0 }).collect()
    }

    #[test]
    fn treemap_areas_are_proportional_and_inside() {
        let area = rect(0.0, 0.0, 600.0, 400.0);
        let e = entries(&[600, 300, 200, 100, 50, 30, 20]);
        let total = 1300;
        let tiles = treemap(area, &e, total);
        assert_eq!(tiles.len(), e.len());
        let full = 600.0 * 400.0;
        for (t, entry) in tiles.iter().zip(&e) {
            let a = (t.right - t.left) * (t.bottom - t.top);
            let want = full * entry.size as f32 / total as f32;
            assert!((a - want).abs() < want * 0.02 + 1.0, "{a} vs {want}");
            assert!(t.left >= -0.01 && t.top >= -0.01 && t.right <= 600.01 && t.bottom <= 400.01);
        }
        // El mayor no es una tira: aspecto razonable.
        let big = tiles[0];
        let (w, h) = (big.right - big.left, big.bottom - big.top);
        assert!(w.max(h) / w.min(h) < 3.0);
    }

    #[test]
    fn treemap_leaves_room_for_what_is_not_shown() {
        let area = rect(0.0, 0.0, 100.0, 100.0);
        let tiles = treemap(area, &entries(&[50]), 100);
        let a = (tiles[0].right - tiles[0].left) * (tiles[0].bottom - tiles[0].top);
        assert!((a - 5000.0).abs() < 1.0);
        assert!(treemap(area, &[], 0).is_empty());
    }

    #[test]
    fn sizes_and_counts_read_well() {
        assert_eq!(fmt_bytes(512), "512 bytes");
        assert_eq!(fmt_bytes(1536), "1,5 KB");
        assert_eq!(fmt_bytes(3 * 1024 * 1024 * 1024), "3,0 GB");
        assert_eq!(fmt_bytes(250 * 1024 * 1024), "250 MB");
        assert_eq!(fmt_count(1234567), "1.234.567");
        assert_eq!(fmt_count(12), "12");
    }
}
