//! Small formatting helpers for what the window shows: sizes, dates and long paths.

use std::time::{SystemTime, UNIX_EPOCH};

use em4_core::Lang;

/// "812 B", "34.5 KB", "1.2 GB" (a decimal comma in German).
pub fn format_size(lang: Lang, bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let value = bytes as f64;
    let (scaled, unit) = if value >= KB * KB * KB {
        (value / (KB * KB * KB), "GB")
    } else if value >= KB * KB {
        (value / (KB * KB), "MB")
    } else if value >= KB {
        (value / KB, "KB")
    } else {
        return format!("{bytes} B");
    };
    let text = if scaled >= 100.0 {
        format!("{scaled:.0}")
    } else {
        format!("{scaled:.1}")
    };
    let text = match lang {
        Lang::De => text.replace('.', ","),
        Lang::En => text,
    };
    format!("{text} {unit}")
}

/// "2026-12-20" in English, "20.12.2026" in German; empty for times before 1970.
pub fn format_date(lang: Lang, time: SystemTime) -> String {
    let Ok(since_epoch) = time.duration_since(UNIX_EPOCH) else {
        return String::new();
    };
    let secs = i64::try_from(since_epoch.as_secs()).unwrap_or(0);
    let (year, month, day) = local_date(secs);
    match lang {
        Lang::De => format!("{day:02}.{month:02}.{year}"),
        Lang::En => format!("{year}-{month:02}-{day:02}"),
    }
}

/// The calendar date of a Unix time in the user's time zone (UTC if that cannot be asked).
fn local_date(secs: i64) -> (i64, u32, u32) {
    #[cfg(windows)]
    if let Some(date) = windows_local_date(secs) {
        return date;
    }
    civil_from_days(secs.div_euclid(86_400))
}

#[cfg(windows)]
fn windows_local_date(secs: i64) -> Option<(i64, u32, u32)> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    // FILETIME counts 100 ns ticks since 1601
    let ticks = u64::try_from(secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?).ok()?;
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: both structs are plain data owned by this frame; the null time zone means "the
    // current one"; both calls only write into the output structs passed by reference.
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut local: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToSystemTime(&file_time, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
        Some((
            i64::from(local.wYear),
            u32::from(local.wMonth),
            u32::from(local.wDay),
        ))
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Shortens `path` to at most `max` characters by cutting out the middle ("E:\Steam…\Em4.exe").
pub fn shorten_path(path: &str, max: usize) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max || max < 8 {
        return path.to_owned();
    }
    let tail = (max - 1) * 2 / 3;
    let head = max - 1 - tail;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sizes_use_the_right_unit_and_decimal_mark() {
        assert_eq!(format_size(Lang::En, 0), "0 B");
        assert_eq!(format_size(Lang::En, 1023), "1023 B");
        assert_eq!(format_size(Lang::En, 1536), "1.5 KB");
        assert_eq!(format_size(Lang::En, 5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_size(Lang::De, 1_288_490_189), "1,2 GB");
        assert_eq!(format_size(Lang::En, 250 * 1024 * 1024), "250 MB");
    }

    #[test]
    fn civil_dates_are_right_around_leap_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_807), (2026, 12, 20));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn dates_follow_the_language() {
        // noon UTC stays on the same calendar day in every time zone
        let noon = UNIX_EPOCH + Duration::from_secs(20_807 * 86_400 + 12 * 3600);
        assert_eq!(format_date(Lang::En, noon), "2026-12-20");
        assert_eq!(format_date(Lang::De, noon), "20.12.2026");
    }

    #[test]
    fn long_paths_lose_their_middle() {
        assert_eq!(shorten_path("short", 20), "short");
        let shortened = shorten_path(
            r"E:\SteamLibrary\steamapps\common\EMERGENCY 4 Deluxe\Em4.exe",
            30,
        );
        assert_eq!(shortened.chars().count(), 30);
        assert!(shortened.starts_with(r"E:\Steam"));
        assert!(shortened.ends_with(r"Deluxe\Em4.exe"));
        assert!(shortened.contains('…'));
    }
}
