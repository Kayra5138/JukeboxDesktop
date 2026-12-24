//! The readings of the listening history Stats is made from: the phone's src/lib/db/history.ts
//! (summarize, listens, topTracks, topArtists, firstPlayAt, playsMark) and topGenres from
//! db/metadata.ts, their SQL as the phone writes it, over the database the two share. Every
//! query takes a half-open range and compares it the same way, which keeps the chart's columns
//! adding up to the summary above them.

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use super::artists::{CreditListens, RankBy, count_artists, heavier_in_sql, tally_artists};
use super::period::{Listen, Range};
use crate::credit::Verdicts;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    pub play_count: i64,
    pub total_seconds: f64,
    pub distinct_tracks: i64,
    pub distinct_artists: i64,
    /// Listens that ran to the end, for the share of a period spent skipping.
    pub completed_count: i64,
}

/// A line of a chart of the most played (TopEntry): [key] what it is grouped by, unique in the
/// list; [label] what it is called.
#[derive(Debug, Clone, PartialEq)]
pub struct TopEntry {
    pub key: String,
    pub label: String,
    /// A second line where there is one: a track's artist.
    pub detail: Option<String>,
    pub play_count: i64,
    pub total_seconds: f64,
    /// A track this row can borrow a cover from.
    pub sample: Option<String>,
}

/// Something that changes whenever a listen is written down or taken away (playsMark): a screen
/// come back to finds out cheaply whether it must read the history again.
pub fn plays_mark(database: &Connection) -> rusqlite::Result<String> {
    database.query_row("SELECT COUNT(*) AS n, MAX(id) AS last FROM plays", [], |row| {
        Ok(format!("{}:{}", row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?.unwrap_or(0)))
    })
}

/// The listens of [skip] left out of a reading, as SQL and its values (leavingOut): the recap
/// reads the music without the tapes, whose own cards come at its end.
pub fn leaving_out(skip: &[String], column: &str) -> (String, Vec<Value>) {
    if skip.is_empty() {
        return (String::new(), Vec::new());
    }
    let marks = vec!["?"; skip.len()].join(", ");
    (format!(" AND {column} NOT IN ({marks})"), skip.iter().map(|id| Value::Text(id.clone())).collect())
}

/// A range's two ends and then [more], as one list of values for a query.
fn with_range(range: Range, more: &[Value]) -> Vec<Value> {
    let mut values = vec![Value::Integer(range.since), Value::Integer(range.until)];
    values.extend_from_slice(more);
    values
}

pub fn summarize(database: &Connection, range: Range, verdicts: &Verdicts, skip: &[String]) -> rusqlite::Result<Summary> {
    let (out, values) = leaving_out(skip, "track_id");
    let (play_count, total_seconds, distinct_tracks, completed_count) = database.query_row(
        &format!("SELECT COUNT(*)                  AS play_count,
                SUM(seconds_played)       AS total_seconds,
                COUNT(DISTINCT track_id)  AS distinct_tracks,
                SUM(completed)            AS completed_count
         FROM plays WHERE started_at >= ? AND started_at < ?{out}"),
        params_from_iter(with_range(range, &values)),
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<f64>>(1)?, row.get::<_, i64>(2)?, row.get::<_, Option<i64>>(3)?)),
    )?;
    // Artists are counted from the names in the credits rather than from the credits, or
    // `Eminem, Rihanna` would be a third artist beside the two of them.
    let mut query = database.prepare(&format!(
        "SELECT DISTINCT artist, title FROM plays
         WHERE started_at >= ? AND started_at < ? AND artist IS NOT NULL{out}"
    ))?;
    let credits: Vec<(String, Option<String>)> =
        query.query_map(params_from_iter(with_range(range, &values)), |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(Summary {
        play_count,
        total_seconds: total_seconds.unwrap_or(0.0),
        distinct_tracks,
        distinct_artists: count_artists(credits.iter().map(|(artist, title)| (artist.as_str(), title.as_deref())), verdicts) as i64,
        completed_count: completed_count.unwrap_or(0),
    })
}

/// The listens themselves, for what a GROUP BY cannot answer: the chart's columns are local days
/// and months, worked out in `period` where they can be checked.
pub fn listens(database: &Connection, range: Range, skip: &[String]) -> rusqlite::Result<Vec<Listen>> {
    let (out, values) = leaving_out(skip, "track_id");
    let mut query = database.prepare(&format!(
        "SELECT started_at AS at, seconds_played AS seconds, completed
         FROM plays WHERE started_at >= ? AND started_at < ?{out}
         ORDER BY started_at"
    ))?;
    query
        .query_map(params_from_iter(with_range(range, &values)), |row| Ok(Listen { at: row.get(0)?, seconds: row.get(1)?, completed: row.get(2)? }))?
        .collect()
}

/// When the history starts, which is how wide a chart of all of it has to be.
pub fn first_play_at(database: &Connection) -> rusqlite::Result<Option<i64>> {
    database.query_row("SELECT MIN(started_at) AS first FROM plays", [], |row| row.get(0))
}

pub fn top_tracks(database: &Connection, limit: i64, range: Range, by: RankBy, skip: &[String]) -> rusqlite::Result<Vec<TopEntry>> {
    let (out, values) = leaving_out(skip, "track_id");
    // A track renamed part way through its history is called what it was called last.
    let mut query = database.prepare(&format!(
        "SELECT track_id AS \"key\",
                track_id AS sample,
                (SELECT title FROM plays newest
                 WHERE newest.track_id = plays.track_id
                 ORDER BY started_at DESC, id DESC LIMIT 1) AS label,
                (SELECT artist FROM plays newest
                 WHERE newest.track_id = plays.track_id
                 ORDER BY started_at DESC, id DESC LIMIT 1) AS detail,
                COUNT(*) AS playCount,
                SUM(seconds_played) AS totalSeconds
         FROM plays WHERE started_at >= ? AND started_at < ?{out}
         GROUP BY track_id
         ORDER BY {}
         LIMIT ?",
        heavier_in_sql(by)
    ))?;
    let mut values = with_range(range, &values);
    values.push(Value::Integer(limit));
    query
        .query_map(params_from_iter(values), |row| {
            Ok(TopEntry {
                key: row.get(0)?,
                sample: row.get(1)?,
                label: row.get(2)?,
                detail: row.get(3)?,
                play_count: row.get(4)?,
                total_seconds: row.get(5)?,
            })
        })?
        .collect()
}

/// The artists listened to most, each given every listen they are credited on: the database
/// gathers the listens by credit and track, `artists` counts them.
pub fn top_artists(database: &Connection, limit: usize, range: Range, by: RankBy, verdicts: &Verdicts, skip: &[String]) -> rusqlite::Result<Vec<TopEntry>> {
    let (out, values) = leaving_out(skip, "track_id");
    let mut query = database.prepare(&format!(
        "SELECT artist,
                title,
                track_id AS trackId,
                COUNT(*) AS plays,
                SUM(seconds_played) AS seconds
         FROM plays WHERE started_at >= ? AND started_at < ? AND artist IS NOT NULL{out}
         GROUP BY artist, title, track_id"
    ))?;
    let rows: Vec<CreditListens> = query
        .query_map(params_from_iter(with_range(range, &values)), |row| {
            Ok(CreditListens { artist: row.get(0)?, title: row.get(1)?, track_id: row.get(2)?, plays: row.get(3)?, seconds: row.get(4)? })
        })?
        .collect::<Result<_, _>>()?;
    Ok(tally_artists(&rows, verdicts, limit, by)
        .into_iter()
        .map(|artist| TopEntry {
            key: artist.key,
            label: artist.label,
            detail: None,
            play_count: artist.play_count,
            total_seconds: artist.total_seconds,
            sample: artist.sample,
        })
        .collect())
}

/// The genres listened to most, from what lookups have written down (topGenres): each genre's
/// tracks counted and ranked within it in one reading, the most played its sample.
pub fn top_genres(database: &Connection, limit: i64, range: Range, by: RankBy, skip: &[String]) -> rusqlite::Result<Vec<TopEntry>> {
    let (out, values) = leaving_out(skip, "p.track_id");
    let mut query = database.prepare(&format!(
        "WITH per AS (
           SELECT m.genre AS genre, p.track_id AS track_id, COUNT(*) AS c, SUM(p.seconds_played) AS s
           FROM plays p
           JOIN track_metadata m ON m.track_id = p.track_id
           WHERE p.started_at >= ? AND p.started_at < ? AND m.genre IS NOT NULL{out}
           GROUP BY m.genre, p.track_id
         ),
         ranked AS (
           SELECT genre, track_id, c, s,
                  ROW_NUMBER() OVER (PARTITION BY genre ORDER BY c DESC, s DESC, track_id) AS rn,
                  SUM(c) OVER (PARTITION BY genre) AS pc,
                  SUM(s) OVER (PARTITION BY genre) AS ts
           FROM per
         )
         SELECT genre AS \"key\",
                genre,
                pc AS playCount,
                ts AS totalSeconds,
                track_id AS sample
         FROM ranked
         WHERE rn = 1
         ORDER BY {}
         LIMIT ?",
        heavier_in_sql(by)
    ))?;
    let mut values = with_range(range, &values);
    values.push(Value::Integer(limit));
    query
        .query_map(params_from_iter(values), |row| {
            Ok(TopEntry {
                key: row.get(0)?,
                label: row.get(1)?,
                detail: None,
                play_count: row.get(2)?,
                total_seconds: row.get(3)?,
                sample: row.get(4)?,
            })
        })?
        .collect()
}
