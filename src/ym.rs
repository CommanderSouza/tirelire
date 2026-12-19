//! A calendar month, the unit every budget figure belongs to. Stored as `YYYY-MM`.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ym {
    pub year: i32,
    pub month: u32,
}

const NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Ym {
    pub fn new(year: i32, month: u32) -> Ym {
        Ym { year, month }
    }

    pub fn parse(text: &str) -> Option<Ym> {
        let (y, m) = text.trim().split_once('-')?;
        let year: i32 = y.parse().ok()?;
        let month: u32 = m.parse().ok()?;
        (1..=12).contains(&month).then_some(Ym { year, month })
    }

    fn index(self) -> i64 {
        self.year as i64 * 12 + (self.month as i64 - 1)
    }

    fn from_index(i: i64) -> Ym {
        Ym {
            year: i.div_euclid(12) as i32,
            month: (i.rem_euclid(12) + 1) as u32,
        }
    }

    pub fn plus(self, months: i64) -> Ym {
        Ym::from_index(self.index() + months)
    }

    pub fn next(self) -> Ym {
        self.plus(1)
    }

    pub fn prev(self) -> Ym {
        self.plus(-1)
    }

    /// Months from `self` to `later` (0 when equal, negative when `later` is earlier).
    pub fn until(self, later: Ym) -> i64 {
        later.index() - self.index()
    }

    /// `Dec 26`, for tabs.
    pub fn short(self) -> String {
        format!("{} {:02}", NAMES[self.month as usize - 1], self.year.rem_euclid(100))
    }

    /// `December 2026`-style label with the short month name: `Dec 2026`.
    pub fn long(self) -> String {
        format!("{} {}", NAMES[self.month as usize - 1], self.year)
    }

    /// The current month in the local time zone (UTC when it cannot be read), so the last
    /// evening of a month in Brazil is still that month.
    pub fn today() -> Ym {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        local_month(secs).unwrap_or_else(|| Ym::utc(secs))
    }

    /// The month of `secs` (seconds since 1970) in UTC.
    fn utc(secs: i64) -> Ym {
        let days = secs.div_euclid(86_400);
        // Civil-from-days (Howard Hinnant's algorithm).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32;
        Ym { year, month }
    }
}

#[cfg(unix)]
fn local_month(secs: i64) -> Option<Ym> {
    let t = secs as libc::time_t;
    // SAFETY: localtime_r only writes to the `tm` it is given; a zeroed `tm` is a valid value.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    let month = u32::try_from(tm.tm_mon + 1).ok().filter(|m| (1..=12).contains(m))?;
    ok.then_some(Ym { year: tm.tm_year + 1900, month })
}

#[cfg(not(unix))]
fn local_month(_secs: i64) -> Option<Ym> {
    None
}

impl fmt::Display for Ym {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_months() {
        assert_eq!(Ym::utc(0), Ym::new(1970, 1));
        // 2026-12-31 23:59:59 UTC and a second later.
        assert_eq!(Ym::utc(1_798_761_599), Ym::new(2026, 12));
        assert_eq!(Ym::utc(1_798_761_600), Ym::new(2027, 1));
    }

    #[cfg(unix)]
    #[test]
    fn local_month_follows_tz() {
        // 2027-01-01 01:00 UTC is still December 31 in São Paulo (UTC-3).
        // SAFETY: the only test that changes TZ; the value is read right below.
        unsafe { std::env::set_var("TZ", "America/Sao_Paulo") };
        if std::path::Path::new("/usr/share/zoneinfo/America/Sao_Paulo").exists() {
            assert_eq!(local_month(1_798_765_200), Some(Ym::new(2026, 12)));
        }
    }
}
