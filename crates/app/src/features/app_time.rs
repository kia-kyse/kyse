//! Tiempo por app: cuánto rato estuvo delante cada programa. Apagado de
//! fábrica. Solo se guarda el nombre del programa y los segundos de cada día,
//! en este PC: ni títulos de ventanas ni páginas.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kyse_ui::{glyph, IconSource, PickerItem};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use super::{calendar, quit_app};

/// Sin tocar nada tanto rato, ya no se está usando (un vídeo sí deja ver
/// este tiempo entero antes de dejar de contar).
const IDLE: u32 = 10 * 60;
const KEEP_DAYS: i64 = 30;
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// Un hueco mayor entre dos miradas es que el PC estuvo suspendido.
const GAP: Duration = Duration::from_secs(20);
/// La pantalla de bloqueo y la propia Kyse no cuentan.
const SKIP: &[&str] = &["lockapp", "logonui", "kyse"];
pub const FORGET: u64 = u64::MAX - 1;

/// Segundos por día (desde 1970, hora local) y programa.
type Days = BTreeMap<i64, BTreeMap<String, u32>>;

#[derive(Default)]
pub struct AppTime {
    days: Option<Days>,
    last: Option<Instant>,
    saved: Option<Instant>,
    /// Lo que falta para un segundo entero.
    rest: Duration,
}

fn file() -> PathBuf {
    kyse_core::paths::data_dir().join("tiempo-por-app.txt")
}

fn today() -> i64 {
    calendar::utc_to_local(calendar::now_utc()).div_euclid(86_400)
}

pub fn idle_seconds() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        unsafe { GetTickCount() }.wrapping_sub(info.dwTime) / 1000
    } else {
        0
    }
}

impl AppTime {
    fn days(&mut self) -> &mut Days {
        self.days.get_or_insert_with(|| std::fs::read_to_string(file()).map(|t| read(&t, today())).unwrap_or_default())
    }

    /// Cada pocos segundos, mientras esté encendido.
    pub fn tick(&mut self) {
        let now = Instant::now();
        let passed = self.last.replace(now).map(|t| now - t).filter(|p| *p <= GAP).unwrap_or_default();
        if passed.is_zero() || idle_seconds() > IDLE {
            return;
        }
        let Some(name) = quit_app::program_of(unsafe { GetForegroundWindow() }).filter(|n| !SKIP.contains(&n.to_lowercase().as_str())) else { return };
        self.rest += passed;
        let whole = self.rest.as_secs() as u32;
        self.rest -= Duration::from_secs(u64::from(whole));
        *self.days().entry(today()).or_default().entry(name).or_default() += whole;
        if self.saved.is_none_or(|t| t.elapsed() > SAVE_EVERY) {
            self.save();
        }
    }

    /// Al dejar de contar (apagado o en pausa): se guarda lo que haya.
    pub fn stop(&mut self) {
        if self.last.take().is_some() {
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.saved = Some(Instant::now());
        let Some(days) = &mut self.days else { return };
        days.retain(|day, _| *day > today() - KEEP_DAYS);
        let done = kyse_core::paths::write_atomic(&file(), write(days));
        if let Err(err) = done {
            tracing::warn!("guardar el tiempo por app: {err}");
        }
    }

    pub fn forget(&mut self) {
        self.days = Some(Days::new());
        let _ = std::fs::remove_file(file());
    }

    pub fn rows(&mut self) -> Vec<PickerItem> {
        rows(self.days(), today())
    }
}

fn rows(days: &Days, today: i64) -> Vec<PickerItem> {
    let mut apps: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for (day, list) in days.range(today - 6..=today) {
        for (name, secs) in list {
            let entry = apps.entry(name).or_default();
            entry.1 += secs;
            if *day == today {
                entry.0 += secs;
            }
        }
    }
    let mut apps: Vec<(&str, (u32, u32))> = apps.into_iter().filter(|(_, (_, week))| *week >= 60).collect();
    if apps.is_empty() {
        return Vec::new();
    }
    apps.sort_by_key(|(_, seconds)| std::cmp::Reverse(*seconds));
    let all = apps.iter().fold((0, 0), |t, (_, s)| (t.0 + s.0, t.1 + s.1));
    let line = |(day, week): (u32, u32)| tf!("Hoy {}, en 7 días {}", pretty(day), pretty(week));
    let mut out = vec![PickerItem::new(glyph::STOPWATCH, t!("En total"), line(all), u64::MAX - 2)];
    out.extend(apps.iter().enumerate().map(|(i, (name, s))| PickerItem::new(glyph::APP, quit_app::pretty_name(name), line(*s), i as u64).of_app([IconSource::Program(name.to_string())])));
    out.push(PickerItem::new(glyph::DELETE, t!("Borrar lo apuntado"), t!("Se guarda 30 días, solo en este PC"), FORGET));
    out
}

fn pretty(seconds: u32) -> String {
    let minutes = seconds / 60;
    if minutes < 60 {
        tf!("{} min", minutes)
    } else {
        tf!("{} h {} min", minutes / 60, minutes % 60)
    }
}

fn write(days: &Days) -> String {
    days.iter().flat_map(|(day, list)| list.iter().map(move |(name, secs)| format!("{day}\t{secs}\t{name}\n"))).collect()
}

fn read(text: &str, today: i64) -> Days {
    let mut days = Days::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(day), Some(secs), Some(name)) = (parts.next().and_then(|d| d.parse().ok()), parts.next().and_then(|s| s.parse::<u32>().ok()), parts.next()) else { continue };
        if day > today - KEEP_DAYS {
            *days.entry(day).or_default().entry(name.to_string()).or_default() += secs;
        }
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_today_and_the_week() {
        let days = read("100\t600\tcode\n99\t3600\tcode\n93\t9999\tcode\n100\t30\tcalc\n20\t60\tviejo\nroto\n", 100);
        assert_eq!(read(&write(&days), 100), days);
        assert!(!days.contains_key(&20), "más de 30 días");
        let rows = rows(&days, 100);
        assert_eq!(rows.len(), 3, "lo de menos de un minuto no sale");
        assert_eq!(rows[1].sub, "Hoy 10 min, en 7 días 1 h 10 min");
        assert!(super::rows(&Days::new(), 100).is_empty());
    }
}
