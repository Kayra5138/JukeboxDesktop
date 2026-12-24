//! Which of a podcast's episodes its page shows, by when they came out (the phone's
//! podcasts/when.ts): all of them, the latest few weeks or months, or one year of them; newest or
//! oldest first. Hundreds of episodes are a long way to scroll for either end.

use chrono::{Datelike, TimeZone};

use super::episodes::Episode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    All,
    Week,
    Month,
    Quarter,
    Year(i32),
}

const DAY: i64 = 24 * 60 * 60 * 1000;

impl When {
    fn span(self) -> Option<i64> {
        match self {
            When::Week => Some(7 * DAY),
            When::Month => Some(31 * DAY),
            When::Quarter => Some(92 * DAY),
            _ => None,
        }
    }
}

fn year_of(ms: i64) -> i32 {
    chrono::Local.timestamp_millis_opt(ms).earliest().map_or(1970, |d| d.year())
}

/// The years [episodes] came out in, latest first, for a chip each (yearsOf).
pub fn years_of(episodes: &[Episode]) -> Vec<i32> {
    let mut years: Vec<i32> = episodes.iter().filter_map(|e| e.published_at).map(year_of).collect();
    years.sort_unstable_by(|a, b| b.cmp(a));
    years.dedup();
    years
}

/// [episodes] that came out [when], newest first or [oldest] first (episodesWhen). One without a
/// date is in "all" alone: nothing says it is recent, nor of which year; it is last either way,
/// and episodes of one moment keep the feed's order between them.
pub fn episodes_when(episodes: &[Episode], when: When, oldest: bool, now: i64) -> Vec<Episode> {
    let mut kept: Vec<Episode> = episodes
        .iter()
        .filter(|e| match (when, e.published_at) {
            (When::All, _) => true,
            (_, None) => false,
            (When::Year(year), Some(at)) => year_of(at) == year,
            (when, Some(at)) => at >= now - when.span().unwrap_or(0),
        })
        .cloned()
        .collect();
    kept.sort_by(|a, b| match (a.published_at, b.published_at) {
        (Some(a), Some(b)) => if oldest { a.cmp(&b) } else { b.cmp(&a) },
        (a, b) => a.is_none().cmp(&b.is_none()),
    });
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own cases (when.test.ts).
    #[test]
    fn shows_the_episodes_of_a_time() {
        let now = chrono::Utc.with_ymd_and_hms(2026, 10, 29, 12, 0, 0).unwrap().timestamp_millis();
        let at = |days: Option<i64>, guid: &str| Episode { guid: guid.into(), published_at: days.map(|d| now - d * DAY), ..Episode::default() };
        let all = [at(Some(2), "a"), at(Some(20), "b"), at(Some(60), "c"), at(Some(400), "d"), at(None, "e")];
        let ids = |list: Vec<Episode>| list.into_iter().map(|e| e.guid).collect::<Vec<_>>();
        assert_eq!(ids(episodes_when(&all, When::All, false, now)), ["a", "b", "c", "d", "e"]);
        assert_eq!(ids(episodes_when(&all, When::Week, false, now)), ["a"]);
        assert_eq!(ids(episodes_when(&all, When::Month, false, now)), ["a", "b"]);
        assert_eq!(ids(episodes_when(&all, When::Quarter, false, now)), ["a", "b", "c"]);
        assert_eq!(ids(episodes_when(&all, When::Year(2025), false, now)), ["d"]);
        assert_eq!(ids(episodes_when(&all, When::Year(2026), true, now)), ["c", "b", "a"]);
        assert_eq!(ids(episodes_when(&all, When::All, true, now))[..4], ["d", "c", "b", "a"]);
        assert_eq!(years_of(&all), [2026, 2025]);
    }
}
