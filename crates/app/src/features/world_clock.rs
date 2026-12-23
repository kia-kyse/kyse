//! What time it is somewhere else, with Windows' time zones (and clock
//! changes).

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::{
    EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, TzSpecificLocalTimeToSystemTimeEx, DYNAMIC_TIME_ZONE_INFORMATION,
};

use super::calendar::{seconds_from_st, st_from_seconds};

fn zone(name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let wanted: Vec<u16> = name.encode_utf16().chain([0]).collect();
    (0..).map_while(|i| {
        let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
        (unsafe { EnumDynamicTimeZoneInformation(i, &mut info) } == 0).then_some(info)
    })
    .find(|info| info.TimeZoneKeyName.starts_with(&wanted))
}

/// The time there for a moment, in seconds "as if it were UTC".
pub fn there(name: &str, utc: i64) -> Option<i64> {
    let (info, st) = (zone(name)?, st_from_seconds(utc)?);
    let mut local = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&info), &st, &mut local) }.ok()?;
    seconds_from_st(&local)
}

/// The moment (UTC) when it is that many minutes past midnight there, on their
/// today.
pub fn when(name: &str, minutes: u32, now: i64) -> Option<i64> {
    let info = zone(name)?;
    let local = there(name, now)?.div_euclid(86_400) * 86_400 + i64::from(minutes) * 60;
    let mut utc = SYSTEMTIME::default();
    unsafe { TzSpecificLocalTimeToSystemTimeEx(Some(&info), &st_from_seconds(local)?, &mut utc) }.ok()?;
    seconds_from_st(&utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_summer_and_winter() {
        // 2026-12-22 and 2026-07-01, at 12:00 UTC.
        let (winter, summer) = (1_797_940_800, 1_782_907_200);
        let off = |zone: &str, at: i64| (there(zone, at).unwrap() - at) / 60;
        assert_eq!((off("Romance Standard Time", winter), off("Romance Standard Time", summer)), (60, 120));
        assert_eq!(off("Tokyo Standard Time", winter), 540);
        assert_eq!(off("India Standard Time", winter), 330);
        assert_eq!(when("Tokyo Standard Time", 9 * 60, winter), Some(1_797_897_600));
        assert!(there("Nothing", winter).is_none());
    }

    #[test]
    fn every_place_has_a_zone() {
        for (_, _, name) in kyse_core::convert::PLACES {
            assert!(zone(name).is_some(), "{name}");
        }
    }
}
