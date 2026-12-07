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

    /// The current month from the system clock (UTC is close enough for a month).
    pub fn today() -> Ym {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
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

impl fmt::Display for Ym {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}
