//! The calendar as the phone's JavaScript reads it: a moment's local fields, and a moment made
//! from fields that may run past their ends (`new Date(y, m, d, …)`, `setDate`, `setHours`).
//!
//! The phone's period.ts does all its arithmetic through `Date` so that the calendar is asked
//! rather than assumed (a day is not always 24 hours, a month never a length); its port asks the
//! same questions of this, answered as JavaScript answers them, so that every boundary falls
//! where the phone's does. A zone is given rather than always the system's, for the tests to ask
//! one with summer time whatever the machine's.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone, Timelike};

/// A moment's local reading, as `Date`'s getters give it: the month from nought, the weekday
/// from Sunday as nought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub milli: i32,
    pub weekday: i32,
}

/// The calendar of one zone.
#[derive(Clone)]
pub struct Calendar<Z: TimeZone> {
    zone: Z,
}

impl Calendar<chrono::Local> {
    /// The system's own zone, as the phone reads its own.
    pub fn here() -> Self {
        Calendar { zone: chrono::Local }
    }
}

impl<Z: TimeZone> Calendar<Z> {
    /// Another zone than the system's: one with summer time, for the tests.
    #[cfg(any(test, feature = "testing"))]
    pub fn new(zone: Z) -> Self {
        Calendar { zone }
    }

    /// [at] (milliseconds since 1970) read in the zone.
    pub fn fields(&self, at: i64) -> Fields {
        let local = DateTime::from_timestamp_millis(at)
            .unwrap_or_default()
            .with_timezone(&self.zone)
            .naive_local();
        Fields {
            year: local.year(),
            month: local.month0() as i32,
            day: local.day() as i32,
            hour: local.hour() as i32,
            minute: local.minute() as i32,
            second: local.second() as i32,
            milli: (local.nanosecond() / 1_000_000).min(999) as i32,
            weekday: local.weekday().num_days_from_sunday() as i32,
        }
    }

    /// The moment the fields name (`new Date(year, month, day, hour, minute, second, milli)`):
    /// a month past the year's carried into the next, days and times past theirs added on, as
    /// JavaScript's MakeDay and MakeTime do, then read in the zone.
    #[allow(clippy::too_many_arguments)]
    pub fn make(&self, year: i32, month: i32, day: i32, hour: i32, minute: i32, second: i32, milli: i32) -> i64 {
        let year = year + month.div_euclid(12);
        let month = month.rem_euclid(12);
        let first = NaiveDate::from_ymd_opt(year, month as u32 + 1, 1)
            .unwrap_or_default()
            .and_hms_opt(0, 0, 0)
            .unwrap_or_default();
        let time = i64::from(hour) * 3_600_000 + i64::from(minute) * 60_000 + i64::from(second) * 1000 + i64::from(milli);
        self.resolve(first + Duration::days(i64::from(day) - 1) + Duration::milliseconds(time))
    }

    /// [fields] made a moment again, with what [change] changes in them: one of `Date`'s setters.
    pub fn with(&self, at: i64, change: impl FnOnce(&mut Fields)) -> i64 {
        let mut f = self.fields(at);
        change(&mut f);
        self.make(f.year, f.month, f.day, f.hour, f.minute, f.second, f.milli)
    }

    /// A wall-clock time as a moment, as JavaScript disambiguates one: a time that comes twice,
    /// as the clocks go back, is the first of the two; a time that never comes, as they go
    /// forward, is read with the offset before the gap, which lands as far past it.
    fn resolve(&self, local: NaiveDateTime) -> i64 {
        match self.zone.from_local_datetime(&local) {
            LocalResult::Single(at) => at.timestamp_millis(),
            LocalResult::Ambiguous(earlier, _) => earlier.timestamp_millis(),
            LocalResult::None => {
                let offset = |by: Duration| {
                    let utc = (local + by).and_utc().naive_utc();
                    i64::from(self.zone.offset_from_utc_datetime(&utc).fix().local_minus_utc())
                };
                let gap = offset(Duration::days(1)) - offset(Duration::days(-1));
                match self.zone.from_local_datetime(&(local + Duration::seconds(gap))) {
                    LocalResult::Single(at) => at.timestamp_millis(),
                    LocalResult::Ambiguous(_, later) => later.timestamp_millis(),
                    // A gap after a gap, which no zone has: read as if it were universal time.
                    LocalResult::None => local.and_utc().timestamp_millis(),
                }
            }
        }
    }
}

/// `Math.round`: halves up, towards the larger, where Rust's `round` takes them away from nought.
pub fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_makes_as_javascript_does() {
        let berlin = Calendar::new(chrono_tz::Europe::Berlin);
        // 2026-03-29 02:30 never comes in Berlin: JavaScript makes it 03:30.
        let gap = berlin.make(2026, 2, 29, 2, 30, 0, 0);
        assert_eq!(gap, 1774747800000);
        assert_eq!(berlin.fields(gap).hour, 3);
        // 2026-10-25 02:30 comes twice: the first.
        assert_eq!(berlin.make(2026, 9, 25, 2, 30, 0, 0), 1792888200000);
        // Past their ends: the 0th of March is the last of February, month 12 next January.
        assert_eq!(berlin.fields(berlin.make(2024, 2, 0, 0, 0, 0, 0)).day, 29);
        assert_eq!(berlin.fields(berlin.make(2026, 12, 1, 0, 0, 0, 0)).year, 2027);
        assert_eq!(berlin.fields(berlin.make(2026, 0, 1, -1, 0, 0, 0)).year, 2025);
        assert_eq!(js_round(0.5), 1.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
    }
}
