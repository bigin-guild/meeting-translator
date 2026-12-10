//! The machine's local time, as Python's `time.localtime` gives it, without a time-zone crate.

use std::time::{SystemTime, UNIX_EPOCH};

use mt_core::pricing::LocalTime;

/// Seconds since the epoch, now.
pub fn now_epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// `epoch_s` (seconds since the epoch) as a local time, floored to the second. Windows: the zone's offset now
/// (`GetLocalTime` against `GetSystemTime`), so a time across a daylight-saving change is off by that hour; elsewhere
/// UTC.
pub fn local_time(epoch_s: f64) -> LocalTime {
    civil((epoch_s.floor() as i64) + utc_offset())
}

#[cfg(windows)]
fn utc_offset() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    // SAFETY: both only fill the structure they return
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let secs = |y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16| {
        days(i64::from(y), i64::from(mo), i64::from(d)) * 86_400
            + i64::from(h) * 3600
            + i64::from(mi) * 60
            + i64::from(s)
    };
    let l = secs(
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
        local.wSecond,
    );
    let u = secs(
        utc.wYear,
        utc.wMonth,
        utc.wDay,
        utc.wHour,
        utc.wMinute,
        utc.wSecond,
    );
    // whole minutes: the two reads may straddle a second
    ((l - u) as f64 / 60.0).round() as i64 * 60
}

#[cfg(not(windows))]
fn utc_offset() -> i64 {
    0
}

// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil(secs: i64) -> LocalTime {
    let (z, rem) = (secs.div_euclid(86_400) + 719_468, secs.rem_euclid(86_400));
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    LocalTime {
        year: year as u32,
        month: month as u32,
        day: day as u32,
        hour: (rem / 3600) as u32,
        minute: (rem / 60 % 60) as u32,
        second: (rem % 60) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        let t = civil(1_765_360_913);
        assert_eq!(
            (t.year, t.month, t.day, t.hour, t.minute, t.second),
            (2025, 12, 10, 10, 1, 53)
        );
        let leap = civil(951_782_400); // 2000-02-29
        assert_eq!((leap.year, leap.month, leap.day), (2000, 2, 29));
        assert_eq!(days(2000, 2, 29) * 86_400, 951_782_400);
        assert_eq!(civil(0).year, 1970);
    }

    #[test]
    fn the_offset_is_whole_minutes() {
        assert_eq!(utc_offset() % 60, 0);
        let now = now_epoch();
        let local = local_time(now);
        assert!(local.year >= 2025, "{local:?}");
    }
}
