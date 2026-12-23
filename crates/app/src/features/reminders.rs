//! Recordatorios que se escriben en el buscador («en 20 min sacar la pizza»).
//! Se guardan en un archivo, así que sobreviven a cerrar Kyse: los que
//! vencieron mientras tanto avisan al volver.

use std::path::PathBuf;

use kyse_core::reminders::When;
use kyse_ui::{glyph, PickerItem};

use super::calendar;

/// Lo que añade «10 min más».
pub const SNOOZE: i64 = 10 * 60;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq)]
pub struct Reminder {
    /// Cuándo, en segundos UTC.
    pub due: i64,
    pub text: String,
}

#[derive(Default)]
pub struct Reminders {
    list: Vec<Reminder>,
}

fn file() -> PathBuf {
    kyse_core::paths::config_dir().join("recordatorios.txt")
}

/// El momento exacto, contando desde `now` (UTC).
pub fn due(when: When, now: i64) -> i64 {
    match when {
        When::In(seconds) => now + seconds,
        When::At { minutes, tomorrow } => {
            let today = calendar::utc_to_local(now).div_euclid(DAY);
            let on = |day: i64| calendar::local_to_utc(day * DAY + i64::from(minutes) * 60);
            if tomorrow || on(today) <= now {
                on(today + 1)
            } else {
                on(today)
            }
        }
    }
}

impl Reminders {
    pub fn load() -> Self {
        Self { list: std::fs::read_to_string(file()).map(|t| read(&t)).unwrap_or_default() }
    }

    fn save(&self) {
        let text: String = self.list.iter().map(|r| format!("{}\t{}\n", r.due, r.text)).collect();
        if let Err(err) = kyse_core::paths::write_atomic(&file(), text) {
            tracing::warn!("guardar los recordatorios: {err}");
        }
    }

    pub fn add(&mut self, due: i64, text: &str) {
        self.list.push(Reminder { due, text: text.split_whitespace().collect::<Vec<_>>().join(" ") });
        self.list.sort_by_key(|r| r.due);
        self.save();
    }

    pub fn remove(&mut self, index: usize) -> Option<Reminder> {
        let gone = (index < self.list.len()).then(|| self.list.remove(index));
        if gone.is_some() {
            self.save();
        }
        gone
    }

    /// Los que ya tocan, que dejan de estar en la lista.
    pub fn take_due(&mut self, now: i64) -> Vec<Reminder> {
        let n = self.list.iter().take_while(|r| r.due <= now).count();
        if n == 0 {
            return Vec::new();
        }
        let out = self.list.drain(..n).collect();
        self.save();
        out
    }

    pub fn rows(&self, now: i64) -> Vec<PickerItem> {
        let mut rows: Vec<PickerItem> = self
            .list
            .iter()
            .enumerate()
            .map(|(i, r)| PickerItem::new(glyph::BELL, r.text.clone(), calendar::day_clock(r.due, now), i as u64))
            .collect();
        rows.push(PickerItem::new(glyph::ADD, t!("Recordar"), t!("Escribe cuándo y qué: en 20 min sacar la pizza"), PickerItem::CREATE));
        rows
    }
}

fn read(text: &str) -> Vec<Reminder> {
    let mut list: Vec<Reminder> = text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(due, text)| Some(Reminder { due: due.parse().ok()?, text: text.to_string() }))
        .collect();
    list.sort_by_key(|r| r.due);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_that_passed_are_for_tomorrow() {
        let now = calendar::local_to_utc(20_000 * DAY + 12 * 3600);
        let at = |h: u32, tomorrow| due(When::At { minutes: h * 60, tomorrow }, now) - now;
        assert_eq!(due(When::In(90), now), now + 90);
        // Un cambio de hora puede mover una, no un día.
        assert!((at(18, false) - 6 * 3600).abs() <= 3600);
        assert!((at(9, false) - 21 * 3600).abs() <= 3600);
        assert!((at(18, true) - 30 * 3600).abs() <= 3600);
    }

    #[test]
    fn reads_what_it_writes_and_skips_the_rest() {
        let list = read("200\tb\nroto\n100\ta: con \u{f1}\nx\ty\n");
        assert_eq!(list, [Reminder { due: 100, text: "a: con ñ".into() }, Reminder { due: 200, text: "b".into() }]);
    }
}
