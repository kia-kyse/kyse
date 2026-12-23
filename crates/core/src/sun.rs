//! Sunrise and sunset (NOAA algorithm, accurate to a couple of minutes) and
//! `"HH:MM"` times, for the automatic theme change.

/// `"07:30"` → 450 minutes since midnight.
pub fn parse_hhmm(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Local minutes (since midnight) of sunrise and sunset. `None` on days of
/// midnight sun or polar night.
pub fn sunrise_sunset(day_of_year: u32, latitude: f64, longitude: f64, utc_offset_min: i32) -> Option<(f64, f64)> {
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (day_of_year as f64 - 1.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos() - 0.032077 * gamma.sin() - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin() - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let lat = latitude.to_radians();
    let zenith = 90.833_f64.to_radians();
    let cos_ha = zenith.cos() / (lat.cos() * decl.cos()) - lat.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha = cos_ha.acos().to_degrees();
    let noon = 720.0 - 4.0 * longitude - eqtime + utc_offset_min as f64;
    Some((noon - 4.0 * ha, noon + 4.0 * ha))
}

/// Is light mode due? `light` and `dark` are minutes since midnight.
pub fn is_light(now: u32, light: u32, dark: u32) -> bool {
    if light <= dark {
        now >= light && now < dark
    } else {
        now >= light || now < dark
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hours() {
        assert_eq!(parse_hhmm("07:30"), Some(450));
        assert_eq!(parse_hhmm(" 20:00 "), Some(1200));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("siete"), None);
    }

    #[test]
    fn madrid_summer_solstice() {
        // June 21 in Madrid (UTC+2): sunrise ~06:45 and sunset ~21:48.
        let (rise, set) = sunrise_sunset(172, 40.4168, -3.7038, 120).unwrap();
        assert!((rise - 405.0).abs() < 5.0, "amanecer {rise}");
        assert!((set - 1308.0).abs() < 5.0, "atardecer {set}");
    }

    #[test]
    fn buenos_aires_winter() {
        // June 21 in Buenos Aires (UTC−3): ~08:00 and ~17:50.
        let (rise, set) = sunrise_sunset(172, -34.6037, -58.3816, -180).unwrap();
        assert!((rise - 481.0).abs() < 6.0, "amanecer {rise}");
        assert!((set - 1070.0).abs() < 6.0, "atardecer {set}");
    }

    #[test]
    fn polar_night_has_no_sunrise() {
        assert!(sunrise_sunset(355, 78.2, 15.6, 60).is_none());
    }

    #[test]
    fn light_window_wraps_midnight() {
        assert!(is_light(12 * 60, 7 * 60, 20 * 60));
        assert!(!is_light(21 * 60, 7 * 60, 20 * 60));
        assert!(is_light(23 * 60, 22 * 60, 6 * 60), "turno de noche");
        assert!(!is_light(12 * 60, 22 * 60, 6 * 60));
    }
}
