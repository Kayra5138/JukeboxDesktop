//! Lists nobody made, read out of what has been listened to (src/lib/db/autoLists.ts in the
//! Android repo, its queries as they are written there): queries rather than rows, with nothing
//! to keep in step and no way to disagree with the history they come from. The phone's own
//! clock arithmetic (an hour of the day, the start of a month or a year, so many months back by
//! the calendar) is asked of SQLite in the computer's own time, as the phone's queries already
//! ask it the hour and the day of the week.

use std::collections::HashSet;

use rusqlite::{Connection, ToSql};

/// The lists made from listening, in the order they are shown (AUTO_LISTS): what is played most
/// and last and what is new; by the time; looking back; how things are listened to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoList {
    MostPlayed,
    RecentlyPlayed,
    RecentlyFound,
    RecentlyAdded,
    Downloaded,
    ThisHour,
    Morning,
    Evening,
    Night,
    Weekend,
    ThisYear,
    LastYearThisMonth,
    NotLately,
    Forgotten,
    NeverPlayed,
    NeverSkipped,
    HeardOnce,
    LovedRarely,
    Skipped,
}

pub const AUTO_LISTS: [AutoList; 19] = [
    AutoList::MostPlayed,
    AutoList::RecentlyPlayed,
    AutoList::RecentlyFound,
    AutoList::RecentlyAdded,
    AutoList::Downloaded,
    AutoList::ThisHour,
    AutoList::Morning,
    AutoList::Evening,
    AutoList::Night,
    AutoList::Weekend,
    AutoList::ThisYear,
    AutoList::LastYearThisMonth,
    AutoList::NotLately,
    AutoList::Forgotten,
    AutoList::NeverPlayed,
    AutoList::NeverSkipped,
    AutoList::HeardOnce,
    AutoList::LovedRarely,
    AutoList::Skipped,
];

impl AutoList {
    /// Its id where the phone names it (AutoListId): its words, a shuffle button set to play it.
    pub fn key(self) -> &'static str {
        match self {
            AutoList::MostPlayed => "mostPlayed",
            AutoList::RecentlyPlayed => "recentlyPlayed",
            AutoList::RecentlyFound => "recentlyFound",
            AutoList::NeverPlayed => "neverPlayed",
            AutoList::Forgotten => "forgotten",
            AutoList::Skipped => "skipped",
            AutoList::ThisHour => "thisHour",
            AutoList::Morning => "morning",
            AutoList::Evening => "evening",
            AutoList::Night => "night",
            AutoList::Weekend => "weekend",
            AutoList::RecentlyAdded => "recentlyAdded",
            AutoList::Downloaded => "downloaded",
            AutoList::LastYearThisMonth => "lastYearThisMonth",
            AutoList::ThisYear => "thisYear",
            AutoList::NotLately => "notLately",
            AutoList::NeverSkipped => "neverSkipped",
            AutoList::HeardOnce => "heardOnce",
            AutoList::LovedRarely => "lovedRarely",
        }
    }

    /// The list the phone names [key], if it is one.
    pub fn of_key(key: &str) -> Option<AutoList> {
        AUTO_LISTS.into_iter().find(|list| list.key() == key)
    }

    /// Its name and the line under it (lists.auto), in the language in use.
    pub fn words(self) -> (String, String) {
        let said = crate::words::tab().auto.get(self.key()).cloned().unwrap_or_default();
        (said.name, said.hint)
    }
}
/// Long enough that not hearing something is a lapse rather than a gap.
const FORGOTTEN_AFTER_MONTHS: i64 = 6;
/// Below this, not playing something for six months is not much of a story.
const FORGOTTEN_MINIMUM_PLAYS: i64 = 5;
/// Past this a list stops being a list and starts being the library again.
const LIMIT: i64 = 100;
/// Below this, pressing next is a mood rather than an opinion.
const SKIPPED_AT_LEAST: i64 = 2;
/// How far back the lists by the time of day and of the week look.
const RECENT_MS: i64 = 90 * 24 * 60 * 60 * 1000;
/// How often a song is to have been played to have dropped away lately.
const NOT_LATELY_MINIMUM_PLAYS: i64 = 3;
/// How often a song is to have been heard to have been heard through every time.
const NEVER_SKIPPED_AT_LEAST: i64 = 3;
/// How often, at most, a favourite has been played to be one played rarely.
const LOVED_RARELY_AT_MOST: i64 = 2;

/// The songs of list [id] at [now], by id, in its order (autoListTrackIds). [library] is the
/// library's songs (the tapes left out), for the lists made of what the history has not got.
pub fn auto_list_track_ids(database: &Connection, id: AutoList, now: i64, library: &[String]) -> rusqlite::Result<Vec<String>> {
    match id {
        AutoList::ThisHour => {
            // The hour it is now and the one either side, in the computer's own time.
            let hour = clock(database, "CAST(strftime('%H', ?1 / 1000.0, 'unixepoch', 'localtime') AS INTEGER)", now)?;
            let hours: Vec<String> = [hour - 1, hour, hour + 1].iter().map(|at| format!("{:02}", (at + 24) % 24)).collect();
            by_hours(database, &hours, now)
        }
        AutoList::Morning => by_hours(database, &range(5, 11), now),
        AutoList::Evening => by_hours(database, &range(17, 21), now),
        AutoList::Night => by_hours(database, &[range(22, 23), range(0, 4)].concat(), now),
        // Saturday and Sunday; SQLite numbers the days from Sunday, nought.
        AutoList::Weekend => ids(
            database,
            "SELECT track_id FROM plays
             WHERE started_at >= ? AND strftime('%w', started_at / 1000, 'unixepoch', 'localtime') IN ('0', '6')
             GROUP BY track_id ORDER BY COUNT(*) DESC, MAX(started_at) DESC LIMIT ?",
            &[&(now - RECENT_MS), &LIMIT],
        ),
        AutoList::RecentlyAdded => Ok(newest_first(library.iter().cloned().collect())),
        // What came in by a download, newest first: the jobs as the downloads keep them.
        AutoList::Downloaded => Ok(crate::youtube::view::downloaded(&crate::youtube::store::jobs(), LIMIT as usize)),
        AutoList::ThisYear => {
            let since = clock(database, "CAST(strftime('%s', ?1 / 1000.0, 'unixepoch', 'localtime', 'start of year', 'utc') AS INTEGER) * 1000", now)?;
            ids(
                database,
                "SELECT track_id FROM plays WHERE started_at >= ?
                 GROUP BY track_id ORDER BY COUNT(*) DESC, SUM(seconds_played) DESC LIMIT ?",
                &[&since, &LIMIT],
            )
        }
        AutoList::LastYearThisMonth => {
            // The same month a year ago, by the calendar.
            let start = "?1 / 1000.0, 'unixepoch', 'localtime', 'start of month', '-1 years'";
            let from = clock(database, &format!("CAST(strftime('%s', {start}, 'utc') AS INTEGER) * 1000"), now)?;
            let to = clock(database, &format!("CAST(strftime('%s', {start}, '+1 months', 'utc') AS INTEGER) * 1000"), now)?;
            ids(
                database,
                "SELECT track_id FROM plays WHERE started_at >= ? AND started_at < ?
                 GROUP BY track_id ORDER BY COUNT(*) DESC, MAX(started_at) DESC LIMIT ?",
                &[&from, &to, &LIMIT],
            )
        }
        // Played often, last a month to half a year ago: what has dropped away lately.
        AutoList::NotLately => ids(
            database,
            "SELECT track_id FROM plays GROUP BY track_id
             HAVING COUNT(*) >= ? AND MAX(started_at) < ? AND MAX(started_at) >= ?
             ORDER BY COUNT(*) DESC LIMIT ?",
            &[
                &NOT_LATELY_MINIMUM_PLAYS,
                &months_before(database, now, 1)?,
                &months_before(database, now, FORGOTTEN_AFTER_MONTHS)?,
                &LIMIT,
            ],
        ),
        AutoList::NeverSkipped => ids(
            database,
            "SELECT track_id FROM plays WHERE track_id NOT IN (SELECT track_id FROM skips)
             GROUP BY track_id HAVING COUNT(*) >= ? ORDER BY COUNT(*) DESC LIMIT ?",
            &[&NEVER_SKIPPED_AT_LEAST, &LIMIT],
        ),
        AutoList::HeardOnce => ids(
            database,
            "SELECT track_id FROM plays GROUP BY track_id HAVING COUNT(*) = 1 ORDER BY MAX(started_at) DESC LIMIT ?",
            &[&LIMIT],
        ),
        AutoList::LovedRarely => ids(
            database,
            "SELECT t.track_id AS track_id FROM playlist_tracks t
             JOIN playlists p ON p.id = t.playlist_id AND p.kind = 'favorites'
             LEFT JOIN plays l ON l.track_id = t.track_id
             GROUP BY t.track_id HAVING COUNT(l.id) <= ?
             ORDER BY COUNT(l.id) ASC, MIN(t.position) ASC LIMIT ?",
            &[&LOVED_RARELY_AT_MOST, &LIMIT],
        ),
        AutoList::RecentlyPlayed => ids(
            database,
            "SELECT track_id FROM plays GROUP BY track_id ORDER BY MAX(started_at) DESC LIMIT ?",
            &[&LIMIT],
        ),
        AutoList::NeverPlayed => {
            let played: HashSet<String> = ids(database, "SELECT DISTINCT track_id FROM plays", &[])?.into_iter().collect();
            Ok(newest_first(library.iter().filter(|id| !played.contains(*id)).cloned().collect()))
        }
        AutoList::MostPlayed => ids(
            database,
            "SELECT track_id FROM plays GROUP BY track_id ORDER BY COUNT(*) DESC, SUM(seconds_played) DESC LIMIT ?",
            &[&LIMIT],
        ),
        // By the first time a song was ever played: what turned up this month.
        AutoList::RecentlyFound => {
            let since = clock(database, "CAST(strftime('%s', ?1 / 1000.0, 'unixepoch', 'localtime', 'start of month', 'utc') AS INTEGER) * 1000", now)?;
            ids(
                database,
                "SELECT track_id FROM plays GROUP BY track_id HAVING MIN(started_at) >= ?
                 ORDER BY MIN(started_at) DESC LIMIT ?",
                &[&since, &LIMIT],
            )
        }
        AutoList::Forgotten => ids(
            database,
            "SELECT track_id FROM plays GROUP BY track_id HAVING COUNT(*) >= ? AND MAX(started_at) < ?
             ORDER BY COUNT(*) DESC LIMIT ?",
            &[&FORGOTTEN_MINIMUM_PLAYS, &months_before(database, now, FORGOTTEN_AFTER_MONTHS)?, &LIMIT],
        ),
        // Twice at least; by how often, then by how soon.
        AutoList::Skipped => ids(
            database,
            "SELECT track_id FROM skips GROUP BY track_id HAVING COUNT(*) >= ?
             ORDER BY COUNT(*) DESC, AVG(seconds_played) ASC LIMIT ?",
            &[&SKIPPED_AT_LEAST, &LIMIT],
        ),
    }
}

/// Newest first by the number each song was given as it came, which goes up as songs are added:
/// the phone's media store id, the desktop's `desktop:<n>` (its own numbers, given the same
/// way); one with none after the rest, as it came.
fn newest_first(mut songs: Vec<String>) -> Vec<String> {
    let number = |id: &String| id.strip_prefix("desktop:").unwrap_or(id).parse::<i64>().unwrap_or(0);
    songs.sort_by_key(|id| std::cmp::Reverse(number(id)));
    songs.truncate(LIMIT as usize);
    songs
}

/// The hours from [from] to [to], both in, as SQLite writes them.
fn range(from: i64, to: i64) -> Vec<String> {
    (from..=to).map(|hour| format!("{hour:02}")).collect()
}

/// What is played most in [hours] of the day, over the last few months.
fn by_hours(database: &Connection, hours: &[String], now: i64) -> rusqlite::Result<Vec<String>> {
    let marks = vec!["?"; hours.len()].join(",");
    let sql = format!(
        "SELECT track_id FROM plays
         WHERE started_at >= ? AND strftime('%H', started_at / 1000, 'unixepoch', 'localtime') IN ({marks})
         GROUP BY track_id ORDER BY COUNT(*) DESC, MAX(started_at) DESC LIMIT ?"
    );
    let since = now - RECENT_MS;
    let mut parameters: Vec<&dyn ToSql> = vec![&since];
    parameters.extend(hours.iter().map(|hour| hour as &dyn ToSql));
    parameters.push(&LIMIT);
    ids(database, &sql, &parameters)
}

/// [months] before [now], by the calendar rather than by arithmetic, as JavaScript's setMonth
/// counts them (a day past the month's end runs on into the next, as SQLite's months do too).
fn months_before(database: &Connection, now: i64, months: i64) -> rusqlite::Result<i64> {
    let seconds = clock(
        database,
        &format!("CAST(strftime('%s', ?1 / 1000.0, 'unixepoch', 'localtime', '-{months} months', 'utc') AS INTEGER)"),
        now,
    )?;
    Ok(seconds * 1000 + now.rem_euclid(1000))
}

/// A time worked out by SQLite from [now] in its milliseconds.
fn clock(database: &Connection, expression: &str, now: i64) -> rusqlite::Result<i64> {
    database.query_row(&format!("SELECT {expression}"), [now], |row| row.get(0))
}

fn ids(database: &Connection, sql: &str, parameters: &[&dyn ToSql]) -> rusqlite::Result<Vec<String>> {
    let mut query = database.prepare(sql)?;
    let rows = query.query_map(parameters, |row| row.get(0))?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up listening in the phone's tables: every list asked, and those that can be told
    /// apart without the computer's own time answering as their rules say.
    #[test]
    fn reads_the_listening_as_the_phone_does() {
        let database = Connection::open_in_memory().unwrap();
        crate::db::migrate(&database).unwrap();
        let day = 24 * 60 * 60 * 1000;
        let now: i64 = 1_790_000_000_000;
        let mut plays = String::new();
        // a: six plays long ago; b: one play yesterday; c: three plays two months back; d: in Favorites, never played.
        for (track, ago, times) in [("a", 300 * day, 6), ("b", day, 1), ("c", 60 * day, 3)] {
            for at in 0..times {
                plays.push_str(&format!("INSERT INTO plays (track_id, title, started_at, seconds_played, completed) VALUES ('{track}', 'x', {}, 60, 1);", now - ago - at * 1000));
            }
        }
        database.execute_batch(&plays).unwrap();
        database
            .execute_batch(
                "INSERT INTO skips (track_id, title, started_at, seconds_played, duration_sec) VALUES ('c', 'x', 1, 3, 100), ('c', 'x', 2, 1, 100);
                 INSERT INTO playlists (id, name, created_at, updated_at, kind) VALUES (1, 'Favorites', 1, 1, 'favorites');
                 INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (1, 'd', 0, 1), (1, 'b', 1, 1), (1, 'a', 2, 1);",
            )
            .unwrap();
        let library: Vec<String> = ["desktop:2", "desktop:10", "a", "desktop:3"].map(String::from).to_vec();
        let ask = |id| auto_list_track_ids(&database, id, now, &library).unwrap();
        assert_eq!(ask(AutoList::MostPlayed), ["a", "c", "b"]);
        assert_eq!(ask(AutoList::RecentlyPlayed), ["b", "c", "a"]);
        assert_eq!(ask(AutoList::Forgotten), ["a"]);
        assert_eq!(ask(AutoList::NotLately), ["c"]);
        assert_eq!(ask(AutoList::HeardOnce), ["b"]);
        assert_eq!(ask(AutoList::NeverSkipped), ["a"]);
        assert_eq!(ask(AutoList::Skipped), ["c"]);
        assert_eq!(ask(AutoList::LovedRarely), ["d", "b"]);
        assert_eq!(ask(AutoList::RecentlyAdded), ["desktop:10", "desktop:3", "desktop:2", "a"]);
        assert_eq!(ask(AutoList::NeverPlayed), ["desktop:10", "desktop:3", "desktop:2"]);
        assert!(ask(AutoList::Downloaded).is_empty());
        // By the calendar: nought to the end of a month, then into the next.
        assert_eq!(months_before(&database, now, 0).unwrap(), now);
        assert!(months_before(&database, now, 1).unwrap() < now - 27 * day);
        for id in AUTO_LISTS {
            ask(id);
        }
    }
}
