//! UTC wall-clock formatting for the clock scene.
//!
//! G-Master shows **UTC** here on purpose: the renderer has no timezone
//! database and the host's local zone belongs to the data provider, not to a
//! deterministic drawing layer. When the Windows provider lands it can pass
//! local time in `Sample::wall_secs`; the scene itself only formats seconds.

/// Civil UTC time, derived from a Unix timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UtcTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday … 6 = Saturday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl UtcTime {
    pub fn from_unix(epoch_secs: u64) -> Self {
        let days = (epoch_secs / 86_400) as i64;
        let seconds_of_day = epoch_secs % 86_400;
        let (year, month, day) = civil_from_days(days);
        // 1970-01-01 was a Thursday; Sunday is index 0.
        let weekday = (days + 4).rem_euclid(7) as u32;
        Self {
            year,
            month,
            day,
            weekday,
            hour: (seconds_of_day / 3_600) as u32,
            minute: ((seconds_of_day / 60) % 60) as u32,
            second: (seconds_of_day % 60) as u32,
        }
    }

    /// `21:47`
    pub fn hhmm(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// `38`
    pub fn seconds(&self) -> String {
        format!("{:02}", self.second)
    }

    /// `FRI 04 DEC 2026`
    pub fn date_label(&self) -> String {
        format!(
            "{} {:02} {} {}",
            weekday_name(self.weekday),
            self.day,
            month_name(self.month),
            self.year
        )
    }
}

pub fn weekday_name(weekday: u32) -> &'static str {
    const NAMES: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    NAMES[(weekday % 7) as usize]
}

pub fn month_name(month: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
    ];
    NAMES[(month.clamp(1, 12) - 1) as usize]
}

/// Days since 1970-01-01 → (year, month, day). Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year as i32, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_is_a_thursday() {
        let time = UtcTime::from_unix(0);
        assert_eq!(
            (time.year, time.month, time.day, time.weekday),
            (1970, 1, 1, 4)
        );
        assert_eq!(time.hhmm(), "00:00");
    }

    #[test]
    fn known_timestamp_matches_a_calendar() {
        // 2026-12-04T21:47:38Z, a Friday.
        let time = UtcTime::from_unix(1_796_420_858);
        assert_eq!(time.date_label(), "FRI 04 DEC 2026");
        assert_eq!(time.hhmm(), "21:47");
        assert_eq!(time.seconds(), "38");
    }

    #[test]
    fn leap_day_is_formatted() {
        let time = UtcTime::from_unix(1_709_164_800); // 2024-02-29T00:00:00Z
        assert_eq!(time.date_label(), "THU 29 FEB 2024");
    }

    #[test]
    fn end_of_day_rolls_over() {
        let time = UtcTime::from_unix(1_796_428_799); // 2026-12-04T23:59:59Z
        assert_eq!(time.hhmm(), "23:59");
        let next = UtcTime::from_unix(1_796_428_800);
        assert_eq!((next.hour, next.minute, next.second), (0, 0, 0));
        assert_eq!(next.day, 5);
    }
}
