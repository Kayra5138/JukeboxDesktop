//! The stretches of time a listening history is read in, and the columns a chart of one is drawn
//! from: the phone's src/lib/stats/period.ts, function for function, its calendar asked through
//! `Calendar` as the phone asks `Date`. The tests hold every answer to the phone's own over
//! made-up listens (data/stats.json).

use chrono::TimeZone;

use super::clock::{Calendar, js_round};
use super::words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodId {
    Day,
    Week,
    Month,
    Year,
    All,
}

/// In the order they are offered (PERIODS).
pub const PERIODS: [PeriodId; 5] = [PeriodId::Day, PeriodId::Week, PeriodId::Month, PeriodId::Year, PeriodId::All];

impl PeriodId {
    /// As the phone's setting writes it (`stats:period`).
    pub fn id(self) -> &'static str {
        match self {
            PeriodId::Day => "day",
            PeriodId::Week => "week",
            PeriodId::Month => "month",
            PeriodId::Year => "year",
            PeriodId::All => "all",
        }
    }

    pub fn named(id: &str) -> Option<PeriodId> {
        PERIODS.into_iter().find(|period| period.id() == id)
    }
}

/// Which reading of a period: the one being lived through, the one before it, or as much time as
/// it holds counted back from now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    This,
    Last,
    Rolling,
}

/// In the order they are offered: what was, what is, and the stretch that runs up to now.
pub const WHICH: [Which; 3] = [Which::Last, Which::This, Which::Rolling];

impl Which {
    /// As the phone's setting writes it (`stats:which`).
    pub fn id(self) -> &'static str {
        match self {
            Which::This => "this",
            Which::Last => "last",
            Which::Rolling => "rolling",
        }
    }

    pub fn named(id: &str) -> Option<Which> {
        WHICH.into_iter().find(|which| which.id() == id)
    }
}

/// How many days a rolling month is.
const ROLLING_MONTH_DAYS: i32 = 30;

/// Past this many columns a monthly chart is redrawn a year at a time.
pub const MAX_COLUMNS: i32 = 36;

/// Half open: a play at `since` is in, a play at `until` belongs to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub since: i64,
    pub until: i64,
}

/// JavaScript's Number.MAX_SAFE_INTEGER, the end of all time.
pub const ALL_TIME: Range = Range { since: 0, until: 9_007_199_254_740_991 };

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bucket {
    pub start: i64,
    pub end: i64,
    pub label: String,
    /// Whether the label is worth the room.
    pub major: bool,
}

/// What the chart is drawn from, and what the raw history is reduced to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listen {
    pub at: i64,
    pub seconds: f64,
    pub completed: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Tally {
    pub plays: i64,
    pub seconds: f64,
}

/// The calendar's questions, as period.ts asks them of `Date`.
impl<Z: TimeZone> Calendar<Z> {
    fn start_of_day(&self, at: i64) -> i64 {
        self.with(at, |f| (f.hour, f.minute, f.second, f.milli) = (0, 0, 0, 0))
    }

    /// The Monday on or before [at].
    fn start_of_week(&self, at: i64) -> i64 {
        let day = self.start_of_day(at);
        self.with(day, |f| f.day -= (f.weekday + 6) % 7)
    }

    fn start_of_month(&self, at: i64) -> i64 {
        let f = self.fields(at);
        self.make(f.year, f.month, 1, 0, 0, 0, 0)
    }

    fn start_of_year(&self, at: i64) -> i64 {
        self.make(self.fields(at).year, 0, 1, 0, 0, 0, 0)
    }

    /// The last moment of the period before the one [now] is in.
    fn last_of(&self, id: PeriodId, now: i64) -> i64 {
        self.range_of(id, now, Which::This).since - 1
    }

    /// [at] moved by whole hours, days or months on the calendar, the time of day kept (moved).
    fn moved(&self, at: i64, hours: i32, days: i32, months: i32) -> i64 {
        let mut at = at;
        if months != 0 {
            at = self.with(at, |f| f.month += months);
        }
        if days != 0 {
            at = self.with(at, |f| f.day += days);
        }
        if hours != 0 {
            at = self.with(at, |f| f.hour += hours);
        }
        at
    }

    /// A stretch counted back from [now] (rolling).
    fn rolling(&self, id: PeriodId, now: i64) -> Range {
        match id {
            PeriodId::Day => Range { since: self.moved(now, -24, 0, 0), until: now + 1 },
            PeriodId::Week => {
                let today = self.start_of_day(now);
                Range { since: self.moved(today, 0, -6, 0), until: self.moved(today, 0, 1, 0) }
            }
            PeriodId::Month => {
                let today = self.start_of_day(now);
                Range { since: self.moved(today, 0, 1 - ROLLING_MONTH_DAYS, 0), until: self.moved(today, 0, 1, 0) }
            }
            PeriodId::Year => {
                let month = self.start_of_month(now);
                Range { since: self.moved(month, 0, 0, -11), until: self.moved(month, 0, 0, 1) }
            }
            PeriodId::All => ALL_TIME,
        }
    }

    /// What [id] covers around [now], read as [which] (rangeOf).
    pub fn range_of(&self, id: PeriodId, now: i64, which: Which) -> Range {
        if id != PeriodId::All && which == Which::Last {
            return self.range_of(id, self.last_of(id, now), Which::This);
        }
        if id != PeriodId::All && which == Which::Rolling {
            return self.rolling(id, now);
        }
        match id {
            PeriodId::Day => {
                let start = self.start_of_day(now);
                Range { since: start, until: self.with(start, |f| f.day += 1) }
            }
            PeriodId::Week => {
                let start = self.start_of_week(now);
                Range { since: start, until: self.with(start, |f| f.day += 7) }
            }
            PeriodId::Month => {
                let start = self.fields(self.start_of_month(now));
                Range {
                    since: self.make(start.year, start.month, 1, 0, 0, 0, 0),
                    until: self.make(start.year, start.month + 1, 1, 0, 0, 0, 0),
                }
            }
            PeriodId::Year => {
                let start = self.fields(self.start_of_year(now));
                Range { since: self.make(start.year, 0, 1, 0, 0, 0, 0), until: self.make(start.year + 1, 0, 1, 0, 0, 0, 0) }
            }
            PeriodId::All => ALL_TIME,
        }
    }

    /// The same period one step back, for the figure a total is compared against; none for all
    /// time (previousRange).
    pub fn previous_range(&self, id: PeriodId, now: i64, which: Which) -> Option<Range> {
        if id == PeriodId::All {
            return None;
        }
        if which == Which::Last {
            return self.previous_range(id, self.last_of(id, now), Which::This);
        }
        if which == Which::Rolling {
            // As long a stretch again, ending where this one begins.
            let since = self.rolling(id, now).since;
            let back = match id {
                PeriodId::Day => self.moved(since, -24, 0, 0),
                PeriodId::Week => self.moved(since, 0, -7, 0),
                PeriodId::Month => self.moved(since, 0, -ROLLING_MONTH_DAYS, 0),
                _ => self.moved(since, 0, 0, -12),
            };
            return Some(Range { since: back, until: since });
        }
        Some(self.range_of(id, self.range_of(id, now, Which::This).since - 1, Which::This))
    }

    /// How the period is named on screen: `Today`, `Last 7 days`, `Sep 2026`, `2025` (titleOf).
    pub fn title_of(&self, id: PeriodId, now: i64, which: Which) -> String {
        if id == PeriodId::All {
            return words::all_time();
        }
        if which == Which::Rolling {
            return words::which(id, Which::Rolling);
        }
        let date = self.fields(if which == Which::Last { self.last_of(id, now) } else { now });
        match id {
            PeriodId::Day | PeriodId::Week => words::which(id, which),
            PeriodId::Month => words::month_of(date),
            _ => date.year.to_string(),
        }
    }

    /// The columns of a chart of [id] (bucketsOf); [first_at] is when the history starts, which
    /// only all time needs.
    pub fn buckets_of(&self, id: PeriodId, now: i64, first_at: Option<i64>, which: Which) -> Vec<Bucket> {
        if id != PeriodId::All && which == Which::Last {
            return self.buckets_of(id, self.last_of(id, now), first_at, Which::This);
        }
        if id != PeriodId::All && which == Which::Rolling {
            return self.rolling_buckets(id, now);
        }
        match id {
            PeriodId::Day => {
                let start = self.start_of_day(now);
                steps(24, |index| Bucket {
                    start: self.with(start, |f| f.hour = index),
                    end: self.with(start, |f| f.hour = index + 1),
                    label: format!("{index:02}"),
                    major: index % 6 == 0,
                })
            }
            PeriodId::Week => {
                let start = self.start_of_week(now);
                steps(7, |index| Bucket {
                    start: self.with(start, |f| f.day += index),
                    end: self.with(start, |f| f.day += index + 1),
                    label: words::weekday_short(index as usize).into(),
                    major: true,
                })
            }
            PeriodId::Month => {
                let start = self.fields(self.start_of_month(now));
                let days = self.fields(self.make(start.year, start.month + 1, 0, 0, 0, 0, 0)).day;
                steps(days, |index| Bucket {
                    start: self.make(start.year, start.month, index + 1, 0, 0, 0, 0),
                    end: self.make(start.year, start.month, index + 2, 0, 0, 0, 0),
                    // A marker a week apart: the 1st, 8th, 15th, 22nd and 29th.
                    label: (index + 1).to_string(),
                    major: index % 7 == 0,
                })
            }
            PeriodId::Year => {
                let year = self.fields(now).year;
                steps(12, |index| Bucket {
                    start: self.make(year, index, 1, 0, 0, 0, 0),
                    end: self.make(year, index + 1, 1, 0, 0, 0, 0),
                    label: narrow_month(&words::month_short(index as usize)),
                    major: true,
                })
            }
            PeriodId::All => {
                let from = self.fields(self.start_of_month(first_at.unwrap_or(now)));
                let to = self.fields(self.start_of_month(now));
                let months = (to.year - from.year) * 12 + (to.month - from.month) + 1;
                // Beyond a few years of months the columns are thinner than the gaps between
                // them, so the whole thing is redrawn a year at a time.
                if months > MAX_COLUMNS {
                    return steps(to.year - from.year + 1, |index| {
                        let year = from.year + index;
                        Bucket {
                            start: self.make(year, 0, 1, 0, 0, 0, 0),
                            end: self.make(year + 1, 0, 1, 0, 0, 0, 0),
                            label: year.to_string(),
                            major: true,
                        }
                    });
                }
                steps(months.max(1), |index| {
                    let start = self.make(from.year, from.month + index, 1, 0, 0, 0, 0);
                    let on = self.fields(start);
                    Bucket {
                        start,
                        end: self.make(from.year, from.month + index + 1, 1, 0, 0, 0, 0),
                        label: if on.month == 0 { on.year.to_string() } else { words::month_short(on.month as usize).into() },
                        // Januaries carry the year; the rest thinned out so the labels have room.
                        major: on.month == 0 || index % 3 == 0,
                    }
                })
            }
        }
    }

    /// The columns of a stretch counted back from now (rollingBuckets). Twenty-four hours is
    /// drawn in hours of the clock all the same, its first and last column the part of an hour
    /// the stretch reaches into.
    fn rolling_buckets(&self, id: PeriodId, now: i64) -> Vec<Bucket> {
        let range = self.rolling(id, now);
        match id {
            PeriodId::Day => {
                let mut buckets: Vec<Bucket> = Vec::new();
                let mut from = range.since;
                while from < range.until {
                    let hour = self.with(from, |f| (f.minute, f.second, f.milli) = (0, 0, 0));
                    let next = self.with(hour, |f| f.hour += 1);
                    let to = next.min(range.until);
                    let on = self.fields(hour).hour;
                    buckets.push(Bucket { start: from, end: to, label: format!("{on:02}"), major: on % 6 == 0 });
                    // Never in place, whatever the clocks do.
                    if to <= from {
                        break;
                    }
                    from = to;
                }
                // On the hour, the moment kept past now belongs to the hour before.
                if buckets.len() > 1 && buckets.last().is_some_and(|last| last.end - last.start <= 1) {
                    let last = buckets.pop().unwrap_or_else(|| unreachable!());
                    if let Some(before) = buckets.last_mut() {
                        before.end = last.end;
                    }
                }
                buckets
            }
            PeriodId::Week => steps(7, |index| {
                let from = self.moved(range.since, 0, index, 0);
                Bucket {
                    start: from,
                    end: self.moved(range.since, 0, index + 1, 0),
                    label: words::weekday_short(((self.fields(from).weekday + 6) % 7) as usize).into(),
                    major: true,
                }
            }),
            PeriodId::Month => steps(ROLLING_MONTH_DAYS, |index| {
                let from = self.moved(range.since, 0, index, 0);
                Bucket {
                    start: from,
                    end: self.moved(range.since, 0, index + 1, 0),
                    label: self.fields(from).day.to_string(),
                    // A week apart counting back from today, so that today is one of those named.
                    major: (ROLLING_MONTH_DAYS - 1 - index) % 7 == 0,
                }
            }),
            PeriodId::Year => steps(12, |index| {
                let from = self.moved(range.since, 0, 0, index);
                Bucket {
                    start: from,
                    end: self.moved(range.since, 0, 0, index + 1),
                    label: narrow_month(&words::month_short(self.fields(from).month as usize)),
                    major: true,
                }
            }),
            PeriodId::All => Vec::new(),
        }
    }

    /// Seconds listened in each hour of the day, whichever day they fell on (byHour).
    pub fn by_hour(&self, listens: &[Listen]) -> [f64; 24] {
        let mut hours = [0.0; 24];
        for listen in listens {
            hours[self.fields(listen.at).hour as usize] += listen.seconds;
        }
        hours
    }

    /// The hour the most was listened in, or none when nothing was (busiestHour).
    pub fn busiest_hour(&self, listens: &[Listen]) -> Option<usize> {
        let hours = self.by_hour(listens);
        let mut best: Option<usize> = None;
        for (hour, &seconds) in hours.iter().enumerate() {
            if seconds > 0.0 && best.is_none_or(|best| seconds > hours[best]) {
                best = Some(hour);
            }
        }
        best
    }

    /// The longest run of days of the calendar with something listened to (longestStreak):
    /// local days, so that a Saturday night and a Sunday morning are two.
    pub fn longest_streak(&self, listens: &[Listen]) -> i64 {
        if listens.is_empty() {
            return 0;
        }
        let mut days: Vec<i64> = listens.iter().map(|listen| self.start_of_day(listen.at)).collect();
        days.sort_unstable();
        days.dedup();
        let mut longest = 1;
        let mut run = 1;
        for pair in days.windows(2) {
            let expected = self.with(pair[0], |f| f.day += 1);
            run = if expected == pair[1] { run + 1 } else { 1 };
            longest = longest.max(run);
        }
        longest
    }

    /// The days of the calendar from [since] to [until], today counted as one however little of
    /// it has gone (calendarDays in ListeningScreen.tsx).
    pub fn calendar_days(&self, since: i64, until: i64) -> i64 {
        let mut day = self.start_of_day(since);
        let mut days = 0;
        while day < until && days < 100_000 {
            days += 1;
            day = self.with(day, |f| f.day += 1);
        }
        days
    }

    /// How many days the average is over (countedDays): a period still running counted up to
    /// today, and from the first listen where the history begins inside it.
    pub fn counted_days(&self, buckets: &[Bucket], now: i64, first: Option<i64>) -> i64 {
        let (Some(head), Some(tail)) = (buckets.first(), buckets.last()) else { return 0 };
        let since = first.map_or(head.start, |first| head.start.max(first));
        let until = now.min(tail.end);
        self.calendar_days(since, until).max(1)
    }

    /// How many days a finished period covers (daysIn).
    pub fn days_in(&self, range: Range) -> i64 {
        self.calendar_days(range.since, range.until).max(1)
    }
}

/// What a total is being compared against, in words: `vs yesterday` (comparisonOf).
pub fn comparison_of(id: PeriodId, which: Which) -> String {
    words::versus(id, which)
}

/// A month in as little room as a twelfth of a phone's width: its first letter, or its number
/// where it is counted (narrowMonth).
pub fn narrow_month(short: &str) -> String {
    let digits: String = short.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() { digits } else { short.chars().next().map(String::from).unwrap_or_default() }
}

fn steps(count: i32, make: impl FnMut(i32) -> Bucket) -> Vec<Bucket> {
    (0..count).map(make).collect()
}

/// Adds every listen into the column it falls in (tally), found by search because the columns
/// are not all the same width.
pub fn tally(listens: &[Listen], buckets: &[Bucket]) -> Vec<Tally> {
    let mut totals = vec![Tally::default(); buckets.len()];
    for listen in listens {
        if let Some(index) = bucket_index(listen.at, buckets) {
            totals[index].plays += 1;
            totals[index].seconds += listen.seconds;
        }
    }
    totals
}

/// Which column holds a pinned moment, or none (columnHolding): a column picked on the chart is
/// remembered as the moment it covers, which every chart can be asked about.
pub fn column_holding(at: Option<i64>, buckets: &[Bucket]) -> Option<usize> {
    bucket_index(at?, buckets)
}

fn bucket_index(at: i64, buckets: &[Bucket]) -> Option<usize> {
    let (mut low, mut high) = (0i64, buckets.len() as i64 - 1);
    while low <= high {
        let middle = (low + high) >> 1;
        let bucket = &buckets[middle as usize];
        if at < bucket.start {
            high = middle - 1;
        } else if at >= bucket.end {
            low = middle + 1;
        } else {
            return Some(middle as usize);
        }
    }
    None
}

/// `4h 12m`, `38m`, `45s` (formatDuration).
pub fn format_duration(seconds: f64) -> String {
    let whole = js_round(seconds).max(0.0);
    if whole < 60.0 {
        return words::seconds(whole as i64);
    }
    let minutes = js_round(whole / 60.0) as i64;
    if minutes < 60 {
        return words::minutes(minutes);
    }
    let (hours, rest) = (minutes / 60, minutes % 60);
    if rest == 0 { words::hours(hours) } else { words::hours_minutes(hours, rest) }
}

/// `07:00`, for an hour of the day (formatHour).
pub fn format_hour(hour: usize) -> String {
    format!("{hour:02}:00")
}

/// How this period compares with the one before, as a percentage; none where there is nothing
/// to compare against (changeBetween).
pub fn change_between(now: f64, before: f64) -> Option<i64> {
    if before <= 0.0 {
        return None;
    }
    Some(js_round((now - before) / before * 100.0) as i64)
}
