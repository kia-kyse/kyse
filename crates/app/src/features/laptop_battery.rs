//! Laptop battery: an alert on the island when it is plugged in or unplugged
//! (with the charge and the time left) and when it drops below 20 % and 10 %.

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// No battery (desktop PC) or unknown state.
const NO_BATTERY: u8 = 128;
const UNKNOWN: u8 = 255;
const LOW: [u8; 2] = [20, 10];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub plugged: bool,
    pub percent: u8,
    /// Seconds left on battery (if Windows knows).
    pub seconds_left: Option<u32>,
}

pub fn read() -> Option<Reading> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    if s.BatteryFlag & NO_BATTERY != 0 || s.BatteryFlag == UNKNOWN || s.BatteryLifePercent == UNKNOWN || s.ACLineStatus == UNKNOWN {
        return None;
    }
    Some(Reading {
        plugged: s.ACLineStatus == 1,
        percent: s.BatteryLifePercent.min(100),
        seconds_left: (s.BatteryLifeTime != u32::MAX && s.BatteryLifeTime > 0).then_some(s.BatteryLifeTime),
    })
}

/// "3 h 10 min", "45 min".
pub fn pretty_time(seconds: u32) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => tf!("{m} min"),
        (h, 0) => tf!("{h} h"),
        (h, m) => tf!("{h} h {m} min"),
    }
}

/// What to announce, compared with the previous reading.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Plugged(u8),
    Unplugged(u8, Option<u32>),
    Low(u8),
}

#[derive(Default)]
pub struct Watch {
    last: Option<Reading>,
    /// Low battery alerts already given in this discharge.
    warned: usize,
}

impl Watch {
    pub fn poll(&mut self) -> Option<Notice> {
        self.step(read())
    }

    fn step(&mut self, now: Option<Reading>) -> Option<Notice> {
        let now = now?;
        let last = self.last.replace(now);
        if now.plugged {
            self.warned = 0;
        }
        let last = last?; // the first reading doesn't alert
        if now.plugged && !last.plugged {
            return Some(Notice::Plugged(now.percent));
        }
        if !now.plugged && last.plugged {
            // Depending on the charge when unplugged, low battery alerts already past
            // aren't repeated.
            self.warned = LOW.iter().take_while(|&&l| now.percent <= l).count();
            return Some(Notice::Unplugged(now.percent, now.seconds_left));
        }
        if !now.plugged {
            if let Some(&level) = LOW.get(self.warned) {
                if now.percent <= level {
                    // On waking it may have gone below both: one alert is enough.
                    self.warned = LOW.iter().take_while(|&&l| now.percent <= l).count();
                    return Some(Notice::Low(now.percent));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(plugged: bool, percent: u8) -> Option<Reading> {
        Some(Reading { plugged, percent, seconds_left: None })
    }

    #[test]
    fn warns_on_plug_changes_and_low_levels_once() {
        let mut w = Watch::default();
        assert_eq!(w.step(r(true, 80)), None, "the first reading doesn't alert");
        assert_eq!(w.step(r(false, 80)), Some(Notice::Unplugged(80, None)));
        assert_eq!(w.step(r(false, 21)), None);
        assert_eq!(w.step(r(false, 20)), Some(Notice::Low(20)));
        assert_eq!(w.step(r(false, 19)), None, "only once");
        assert_eq!(w.step(r(false, 10)), Some(Notice::Low(10)));
        assert_eq!(w.step(r(false, 5)), None);
        assert_eq!(w.step(r(true, 5)), Some(Notice::Plugged(5)));
        w.step(r(false, 40));
        assert_eq!(w.step(r(false, 8)), Some(Notice::Low(8)));
        assert_eq!(w.step(r(false, 8)), None, "it went below both at once: one alert");
        assert_eq!(w.step(None), None, "no battery, nothing");
        assert_eq!(pretty_time(3 * 3600 + 600), "3 h 10 min");
        assert_eq!(pretty_time(45 * 60), "45 min");
    }
}
