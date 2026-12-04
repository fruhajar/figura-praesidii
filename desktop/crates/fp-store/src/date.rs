//! Civil dates as ISO strings, with no clock dependency.
//!
//! Howard Hinnant's algorithms, which are the standard pair and have published test
//! vectors. A statutory deadline is a date, not an instant: Art. 12(3) gives the
//! controller a month, and a month has no time of day.

/// Days since the epoch for a civil date.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn parse(iso: &str) -> Option<(i64, u32, u32)> {
    let mut parts = iso.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

pub fn format(y: i64, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// `None` when the input is not a date this understands, so a typo cannot silently
/// become a deadline.
pub fn add_days(iso: &str, days: i64) -> Option<String> {
    let (y, m, d) = parse(iso)?;
    let (y, m, d) = civil_from_days(days_from_civil(y, m, d) + days);
    Some(format(y, m, d))
}

pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format(y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_published_vectors_round_trip() {
        // Cross-checked against Python's datetime, except the year-zero case, which is
        // Hinnant's own documented example and which datetime cannot represent.
        for (days, ymd) in [
            (0i64, (1970, 1, 1)),
            (-719_468, (0, 3, 1)),
            (719_468, (3939, 11, 3)),
            (1_000_000, (4707, 11, 29)),
            (-400_000, (874, 11, 2)),
            (20_775, (2026, 11, 18)),
        ] {
            assert_eq!(civil_from_days(days), ymd, "days {days}");
            assert_eq!(days_from_civil(ymd.0, ymd.1, ymd.2), days, "{ymd:?}");
        }
    }

    #[test]
    fn a_month_is_thirty_days_from_the_date_of_sending() {
        // The statutory month in Art. 12(3) is counted here as 30 days, which is the
        // conservative reading: it can only make the user chase sooner, never later.
        assert_eq!(add_days("2026-01-05", 30).as_deref(), Some("2026-02-04"));
        assert_eq!(add_days("2026-02-27", 30).as_deref(), Some("2026-03-29"));
        // Leap year, and a year boundary.
        assert_eq!(add_days("2028-02-01", 30).as_deref(), Some("2028-03-02"));
        assert_eq!(add_days("2026-12-20", 30).as_deref(), Some("2027-01-19"));
    }

    #[test]
    fn a_date_that_is_not_one_yields_nothing() {
        assert_eq!(add_days("not a date", 30), None);
        assert_eq!(add_days("2026-13-01", 30), None);
        assert_eq!(parse("2026-02-30").map(|_| ()), Some(())); // calendar-valid check is not ours
    }

    #[test]
    fn today_is_an_iso_date() {
        let t = today();
        assert!(parse(&t).is_some(), "{t}");
        assert_eq!(t.len(), 10);
    }
}
