//! Which episodes of the followed podcasts have been heard to the end long enough ago to go, for
//! somebody who would rather not keep what they have heard (the phone's podcasts/played.ts and
//! cleanup.ts): episodes of followed shows only, a book or anything else put in the Tapes folder
//! never taken away unasked. Off unless a number of days is set (`podcasts:deletePlayedDays`,
//! the phone's own, kept on each device). The taking away is the window's (crates/app's
//! tapes::feeds), which knows what is playing and queued.

use std::collections::{HashMap, HashSet};

use crate::folders::folder_key;
use crate::tapes::places::TapePlace;

/// The phone's key for how many days after it was heard an episode goes.
pub const DELETE_DAYS_SETTING: &str = "podcasts:deletePlayedDays";
/// At most a month (DELETE_DAYS_RANGE).
pub const DELETE_DAYS_RANGE: (i64, i64) = (1, 30);
const DAY: i64 = 24 * 60 * 60 * 1000;

/// The days a stored setting means; none for never, which is anything that is not a whole
/// number of days in the range (deleteDaysFrom, wholeIn).
pub fn delete_days_from(saved: Option<&str>) -> Option<i64> {
    let number: f64 = saved?.trim().parse().ok().filter(|_| !saved.unwrap_or("").trim().is_empty())?;
    (number.fract() == 0.0 && number >= DELETE_DAYS_RANGE.0 as f64 && number <= DELETE_DAYS_RANGE.1 as f64).then_some(number as i64)
}

/// Of [tapes] (id, folder), the ones in a followed show's folder of [series_folders] heard to the
/// end more than [days] days before [now] (playedLongAgo).
pub fn played_long_ago<'a>(
    tapes: &'a [(String, String)],
    places: &HashMap<String, TapePlace>,
    series_folders: &HashSet<String>,
    days: i64,
    now: i64,
) -> Vec<&'a (String, String)> {
    tapes
        .iter()
        .filter(|(id, folder)| {
            let Some(place) = places.get(id) else { return false };
            place.finished && now - place.at >= days * DAY && series_folders.contains(&folder_key(folder).to_lowercase())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own cases (played.test.ts).
    #[test]
    fn heard_long_enough_ago() {
        let now = 100 * DAY;
        let place = |finished: bool, days: i64| TapePlace { position_ms: 60_000, duration_ms: 60_000, at: now - days * DAY, finished };
        let tapes: Vec<(String, String)> =
            [("old", "Music/Tapes/Show/"), ("recent", "Music/Tapes/Show/"), ("unheard", "Music/Tapes/Show/"), ("book", "Music/Tapes/A Book/")]
                .into_iter()
                .map(|(id, folder)| (id.to_string(), folder.to_string()))
                .collect();
        let places: HashMap<String, TapePlace> =
            [("old", place(true, 10)), ("recent", place(true, 2)), ("unheard", place(false, 10)), ("book", place(true, 10))]
                .into_iter()
                .map(|(id, place)| (id.to_string(), place))
                .collect();
        let series: HashSet<String> = ["music/tapes/show".to_string()].into();
        let ids = |found: Vec<&(String, String)>| found.into_iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(played_long_ago(&tapes, &places, &series, 7, now)), ["old"]);
        assert_eq!(ids(played_long_ago(&tapes, &places, &series, 1, now)), ["old", "recent"]);
        assert_eq!(delete_days_from(Some("7")), Some(7));
        assert_eq!(delete_days_from(None), None);
        assert_eq!(delete_days_from(Some("0")), None);
        assert_eq!(delete_days_from(Some("soon")), None);
        assert_eq!(delete_days_from(Some("7.5")), None);
        assert_eq!(delete_days_from(Some(" ")), None);
    }
}
