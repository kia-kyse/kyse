//! Automatic light/dark mode: with the sun (coordinates from the configuration
//! or, if there are none, the center of the country set in Windows) or at fixed
//! times.
//!
//! It only changes the theme when crossing a boundary (or when turned on): if
//! the user changes it by hand in between, that is respected until the next
//! change.

use kyse_core::sun::{is_light, parse_hhmm, sunrise_sunset};
use kyse_core::AutoThemeConfig;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, SYSTEMTIME, WPARAM};
use windows::Win32::Globalization::{GetGeoInfoEx, GetUserDefaultGeoName, GEO_LATITUDE, GEO_LONGITUDE, SYSGEOTYPE};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
use windows::Win32::System::Time::SystemTimeToFileTime;
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

#[derive(Default)]
pub struct AutoTheme {
    /// Last phase applied (`true` = light).
    last: Option<bool>,
}

impl AutoTheme {
    /// Checks the time; if a change is due, makes it and returns the new mode.
    pub fn tick(&mut self, cfg: &AutoThemeConfig) -> Option<bool> {
        if !cfg.enabled {
            self.last = None;
            return None;
        }
        let want = wants_light(cfg);
        if self.last == Some(want) {
            return None;
        }
        self.last = Some(want);
        if current_light() == Some(want) {
            return None;
        }
        apply(want);
        Some(want)
    }
}

fn minutes(t: &SYSTEMTIME) -> u32 {
    t.wHour as u32 * 60 + t.wMinute as u32
}

fn wants_light(cfg: &AutoThemeConfig) -> bool {
    let now = unsafe { GetLocalTime() };
    let (light, dark) = schedule(cfg, &now);
    is_light(minutes(&now), light, dark)
}

/// Minutes of the day at which light and dark mode begin.
fn schedule(cfg: &AutoThemeConfig, now: &SYSTEMTIME) -> (u32, u32) {
    let fixed = (parse_hhmm(&cfg.light_at).unwrap_or(7 * 60), parse_hhmm(&cfg.dark_at).unwrap_or(20 * 60));
    if !cfg.follow_sun {
        return fixed;
    }
    let Some((lat, lon)) = cfg.latitude.zip(cfg.longitude).or_else(country_center) else {
        return fixed;
    };
    match sunrise_sunset(day_of_year(now), lat, lon, utc_offset_minutes()) {
        Some((rise, set)) => (rise.round().rem_euclid(1440.0) as u32, set.round().rem_euclid(1440.0) as u32),
        None => fixed,
    }
}

fn day_of_year(t: &SYSTEMTIME) -> u32 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let y = t.wYear as u32;
    let leap = (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    let m = (t.wMonth as usize).clamp(1, 12);
    BEFORE[m - 1] + t.wDay as u32 + u32::from(leap && m > 2)
}

/// Difference between local time and UTC (with daylight saving time).
fn utc_offset_minutes() -> i32 {
    unsafe {
        let (local, utc) = (GetLocalTime(), GetSystemTime());
        let (mut a, mut b) = Default::default();
        if SystemTimeToFileTime(&local, &mut a).is_err() || SystemTimeToFileTime(&utc, &mut b).is_err() {
            return 0;
        }
        let ticks = |f: windows::Win32::Foundation::FILETIME| ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
        ((ticks(a) - ticks(b)) as f64 / 600_000_000.0).round() as i32
    }
}

/// Center of the country chosen in Settings › Time & language › Region.
fn country_center() -> Option<(f64, f64)> {
    unsafe {
        let mut name = [0u16; 16];
        let n = GetUserDefaultGeoName(&mut name);
        if n <= 1 {
            return None;
        }
        let name = PCWSTR(name.as_ptr());
        let read = |kind: SYSGEOTYPE| -> Option<f64> {
            let mut buf = [0u16; 32];
            let len = GetGeoInfoEx(name, kind, Some(&mut buf));
            String::from_utf16_lossy(&buf[..(len.max(1) - 1) as usize]).trim().parse().ok()
        };
        Some((read(GEO_LATITUDE)?, read(GEO_LONGITUDE)?))
    }
}

pub fn current_light() -> Option<bool> {
    let mut value = 0u32;
    let mut size = 4u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    ok.is_ok().then_some(value != 0)
}

pub fn apply(light: bool) {
    let value = u32::from(light);
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let result = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD.0, Some(&value as *const u32 as *const _), 4)
        };
        if result.is_err() {
            tracing::warn!("no pude cambiar el tema: {result:?}");
        }
    }
    // Tells the taskbar, Explorer and the apps.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    tracing::info!("tema automático: {}", if light { "claro" } else { "oscuro" });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_of_year_counts_leap_days() {
        let t = |y, m, d| SYSTEMTIME { wYear: y, wMonth: m, wDay: d, ..Default::default() };
        assert_eq!(day_of_year(&t(2026, 1, 1)), 1);
        assert_eq!(day_of_year(&t(2026, 12, 31)), 365);
        assert_eq!(day_of_year(&t(2028, 3, 1)), 61);
    }
}
