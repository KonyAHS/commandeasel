//! Calendar arithmetic plus the time zone database built into Windows.
//! Civil times are plain minutes since 1970-01-01 00:00 of whatever zone they are in.

use super::from_wide;
use std::collections::HashMap;
use std::sync::OnceLock;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Time::*;
use windows::core::PCWSTR;

pub type Minutes = i64;
pub const DAY: i64 = 1440;

pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 0 = Sunday.
pub fn weekday(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Tue 22 Dec"
pub fn short_date(t: Minutes) -> String {
    let days = t.div_euclid(DAY);
    let (_, m, d) = civil_from_days(days);
    format!("{} {d} {}", WEEKDAYS[weekday(days) as usize], MONTHS[m as usize - 1])
}

/// The time of day the way the user's Windows writes it ("3:05 PM").
pub fn clock(t: Minutes) -> String {
    let st = to_system(t);
    let mut buf = [0u16; 32];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), PCWSTR::null(), Some(&mut buf)) };
    if n > 1 { from_wide(&buf) } else { format!("{:02}:{:02}", st.wHour, st.wMinute) }
}

pub fn utc_now() -> Minutes {
    from_system(&unsafe { GetSystemTime() })
}

fn to_system(t: Minutes) -> SYSTEMTIME {
    let (days, min) = (t.div_euclid(DAY), t.rem_euclid(DAY));
    let (y, m, d) = civil_from_days(days);
    SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDayOfWeek: weekday(days) as u16,
        wDay: d as u16,
        wHour: (min / 60) as u16,
        wMinute: (min % 60) as u16,
        wSecond: 0,
        wMilliseconds: 0,
    }
}

fn from_system(s: &SYSTEMTIME) -> Minutes {
    days_from_civil(s.wYear as i64, s.wMonth as u32, s.wDay as u32) * DAY + s.wHour as i64 * 60 + s.wMinute as i64
}

#[derive(Clone, Copy)]
pub enum Zone {
    Fixed(i64),
    Windows(&'static DYNAMIC_TIME_ZONE_INFORMATION),
}

impl Zone {
    pub const UTC: Zone = Zone::Fixed(0);

    /// By registry name, e.g. "Arab Standard Time".
    pub fn find(name: &str) -> Option<Zone> {
        zones().get(name).map(Zone::Windows)
    }

    pub fn local() -> Zone {
        static UNLISTED: OnceLock<DYNAMIC_TIME_ZONE_INFORMATION> = OnceLock::new();
        // Asked every time, because laptops travel.
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        unsafe { GetDynamicTimeZoneInformation(&mut z) };
        Zone::find(&from_wide(&z.TimeZoneKeyName)).unwrap_or_else(|| Zone::Windows(UNLISTED.get_or_init(|| z)))
    }

    pub fn from_utc(&self, t: Minutes) -> Minutes {
        match self {
            Zone::Fixed(o) => t + o,
            Zone::Windows(z) => {
                let mut out = SYSTEMTIME::default();
                unsafe {
                    let _ = SystemTimeToTzSpecificLocalTimeEx(Some(*z), &to_system(t), &mut out);
                }
                from_system(&out)
            }
        }
    }

    pub fn to_utc(&self, t: Minutes) -> Minutes {
        match self {
            Zone::Fixed(o) => t - o,
            Zone::Windows(z) => {
                let mut out = SYSTEMTIME::default();
                unsafe {
                    let _ = TzSpecificLocalTimeToSystemTimeEx(Some(*z), &to_system(t), &mut out);
                }
                from_system(&out)
            }
        }
    }

    /// Official name in force at that UTC time ("Eastern Daylight Time").
    pub fn name_at(&self, utc: Minutes) -> String {
        match self {
            Zone::Fixed(0) => "Coordinated Universal Time".into(),
            Zone::Fixed(_) => "fixed offset".into(),
            Zone::Windows(z) => {
                let standard = -(z.Bias as i64 + z.StandardBias as i64);
                from_wide(if self.from_utc(utc) - utc == standard { &z.StandardName } else { &z.DaylightName })
            }
        }
    }

    pub fn same_as(&self, other: &Zone) -> bool {
        match (self, other) {
            (Zone::Fixed(a), Zone::Fixed(b)) => a == b,
            (Zone::Windows(a), Zone::Windows(b)) => a.TimeZoneKeyName == b.TimeZoneKeyName,
            _ => false,
        }
    }
}

/// Reads all zones ahead of the first conversion (some 15 ms of registry access).
pub fn preload() {
    zones();
}

fn zones() -> &'static HashMap<String, DYNAMIC_TIME_ZONE_INFORMATION> {
    static ZONES: OnceLock<HashMap<String, DYNAMIC_TIME_ZONE_INFORMATION>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let mut map = HashMap::new();
        for i in 0.. {
            let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
                break;
            }
            map.insert(from_wide(&z.TimeZoneKeyName), z);
        }
        map
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil_round_trip() {
        for d in [-800_000, -1, 0, 59, 60, 20_809, 100_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(days_from_civil(2026, 12, 22)), 2);
    }
    #[test]
    fn daylight_saving() {
        let ny = Zone::find("Eastern Standard Time").unwrap();
        let summer = days_from_civil(2026, 7, 1) * DAY + 720;
        let winter = days_from_civil(2026, 12, 1) * DAY + 720;
        assert_eq!(ny.from_utc(summer) - summer, -240);
        assert_eq!(ny.from_utc(winter) - winter, -300);
        assert_eq!(ny.to_utc(ny.from_utc(summer)), summer);
        assert_eq!(ny.name_at(summer), "Eastern Daylight Time");
    }
}
