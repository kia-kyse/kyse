//! Time per app: how long each program was in front. Off by default. Only the
//! program's name and each day's seconds are saved, on this PC: no window
//! titles or pages.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kyse_ui::{glyph, IconSource, PickerItem};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use super::{calendar, quit_app};

/// After this long without touching anything, it is no longer in use (a video
/// does allow this whole time before it stops counting).
const IDLE: u32 = 10 * 60;
const KEEP_DAYS: i64 = 30;
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// A bigger gap between two looks means the PC was asleep.
const GAP: Duration = Duration::from_secs(20);
/// The lock screen and Kyse itself don't count.
const SKIP: &[&str] = &["lockapp", "logonui", "kyse"];
pub const FORGET: u64 = u64::MAX - 1;

/// Seconds per day (since 1970, local time) and program.
type Days = BTreeMap<i64, BTreeMap<String, u32>>;

#[derive(Default)]
pub struct AppTime {
    days: Option<Days>,
    last: Option<Instant>,
    saved: Option<Instant>,
    /// What is missing for a whole second.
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

    /// Every few seconds, while it is on.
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

    /// When it stops counting (off or paused): whatever there is gets saved.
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
            tracing::warn!("save the time per app: {err}");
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
    let line = |(day, week): (u32, u32)| tf!("Today {}, in 7 days {}", pretty(day), pretty(week));
    let mut out = vec![PickerItem::new(glyph::STOPWATCH, t!("In total"), line(all), u64::MAX - 2)];
    out.extend(apps.iter().enumerate().map(|(i, (name, s))| PickerItem::new(glyph::APP, quit_app::pretty_name(name), line(*s), i as u64).of_app([IconSource::Program(name.to_string())])));
    out.push(PickerItem::new(glyph::DELETE, t!("Delete the history"), t!("Kept for 30 days, only on this PC"), FORGET));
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
        let days = read("100\t600\tcode\n99\t3600\tcode\n93\t9999\tcode\n100\t30\tcalc\n20\t60\told\nbroken\n", 100);
        assert_eq!(read(&write(&days), 100), days);
        assert!(!days.contains_key(&20), "more than 30 days");
        let rows = rows(&days, 100);
        assert_eq!(rows.len(), 3, "less than a minute isn't shown");
        assert_eq!(rows[1].sub, "Today 10 min, in 7 days 1 h 10 min");
        assert!(super::rows(&Days::new(), 100).is_empty());
    }
}
