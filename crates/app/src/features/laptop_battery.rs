//! Batería del portátil: un aviso en la isla al enchufar o desenchufar (con la
//! carga y el tiempo que queda) y cuando baja del 20 % y del 10 %.

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Sin batería (PC de sobremesa) o estado desconocido.
const NO_BATTERY: u8 = 128;
const UNKNOWN: u8 = 255;
const LOW: [u8; 2] = [20, 10];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub plugged: bool,
    pub percent: u8,
    /// Segundos que quedan con batería (si Windows lo sabe).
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

/// Qué avisar, comparando con la lectura anterior.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Plugged(u8),
    Unplugged(u8, Option<u32>),
    Low(u8),
}

#[derive(Default)]
pub struct Watch {
    last: Option<Reading>,
    /// Avisos de batería baja ya dados en esta descarga.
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
        let last = last?; // la primera lectura no avisa
        if now.plugged && !last.plugged {
            return Some(Notice::Plugged(now.percent));
        }
        if !now.plugged && last.plugged {
            // Según la carga al desenchufar, los avisos de batería baja ya pasados no se repiten.
            self.warned = LOW.iter().take_while(|&&l| now.percent <= l).count();
            return Some(Notice::Unplugged(now.percent, now.seconds_left));
        }
        if !now.plugged {
            if let Some(&level) = LOW.get(self.warned) {
                if now.percent <= level {
                    // Al despertar puede haber bajado de los dos: con un aviso basta.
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
        assert_eq!(w.step(r(true, 80)), None, "la primera lectura no avisa");
        assert_eq!(w.step(r(false, 80)), Some(Notice::Unplugged(80, None)));
        assert_eq!(w.step(r(false, 21)), None);
        assert_eq!(w.step(r(false, 20)), Some(Notice::Low(20)));
        assert_eq!(w.step(r(false, 19)), None, "una sola vez");
        assert_eq!(w.step(r(false, 10)), Some(Notice::Low(10)));
        assert_eq!(w.step(r(false, 5)), None);
        assert_eq!(w.step(r(true, 5)), Some(Notice::Plugged(5)));
        w.step(r(false, 40));
        assert_eq!(w.step(r(false, 8)), Some(Notice::Low(8)));
        assert_eq!(w.step(r(false, 8)), None, "bajó de los dos a la vez: un aviso");
        assert_eq!(w.step(None), None, "sin batería, nada");
        assert_eq!(pretty_time(3 * 3600 + 600), "3 h 10 min");
        assert_eq!(pretty_time(45 * 60), "45 min");
    }
}
