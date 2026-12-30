//! A song's own start and end (docs/sync-protocol.md §5.4): the file is never touched, only that
//! part of it is played. Places are the file's, in whole milliseconds, wherever they are kept or
//! sent; the trimmed song's own time is only shown.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, RwLock};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::library::Track;

pub mod ear;
pub mod reader;
pub mod shape;
pub mod wave;

/// The least that is left of a song.
pub const LEAST_MS: i64 = 1000;

/// Where a song starts and stops being played; no `to`, the file's own end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trim {
    pub from: i64,
    pub to: Option<i64>,
}

impl Trim {
    /// The trim [from]–[to] of a file of [duration_ms]; none where it leaves the song whole or
    /// too little of it, which is then played whole. An end past the file's is the file's.
    /// A length of nought is not knowing it: the end is taken at its word.
    pub fn of(from: i64, to: Option<i64>, duration_ms: i64) -> Option<Trim> {
        let to = to.filter(|&to| duration_ms <= 0 || to < duration_ms);
        let end = to.or((duration_ms > 0).then_some(duration_ms));
        let kept = from >= 0 && end.is_none_or(|end| end - from >= LEAST_MS);
        (kept && (from > 0 || to.is_some())).then_some(Trim { from, to })
    }

    /// What of this holds for a file of [seconds] (`of`).
    pub fn within(self, seconds: f64) -> Option<Trim> {
        Trim::of(self.from, self.to, (seconds * 1000.).round() as i64)
    }

    /// A trim as it is sent (`{from, to}`), taken at its word: whether it holds for the file here
    /// is asked where it is played (`within`). None for null.
    pub fn read(said: &Value) -> Option<Trim> {
        let ms = |value: &Value| value.as_f64().map(|ms| ms.round() as i64);
        said.is_object().then(|| Trim { from: ms(&said["from"]).unwrap_or(0), to: ms(&said["to"]) })
    }

    pub fn json(&self) -> Value {
        json!({"from": self.from, "to": self.to})
    }
}

/// The part of a file that is played, in seconds: the whole of it, or a [`Trim`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Part {
    pub from: f64,
    pub to: Option<f64>,
}

impl From<Option<Trim>> for Part {
    fn from(trim: Option<Trim>) -> Part {
        trim.map_or(Part::default(), |trim| Part { from: trim.from as f64 / 1000., to: trim.to.map(|to| to as f64 / 1000.) })
    }
}

impl Part {
    /// The same as a trim is said; none for the whole song.
    pub fn trim(&self) -> Option<Trim> {
        let ms = |seconds: f64| (seconds * 1000.).round() as i64;
        (self.from > 0. || self.to.is_some()).then(|| Trim { from: ms(self.from), to: self.to.map(ms) })
    }

    /// Where it ends in a file of [duration] seconds.
    pub fn end(&self, duration: f64) -> f64 {
        self.to.unwrap_or(duration)
    }

    /// How long it is.
    pub fn length(&self, duration: f64) -> f64 {
        (self.end(duration) - self.from).max(0.)
    }

    /// Where a song asked to be started at [seconds] into the file starts: a place outside the
    /// part, before it (`pos` 0) or past its end, is its start.
    pub fn start_at(&self, seconds: f64) -> f64 {
        if seconds < self.from || self.to.is_some_and(|to| seconds >= to) { self.from } else { seconds }
    }

    /// Where a seek to [seconds] into the file goes: no further out than its ends.
    pub fn held(&self, seconds: f64) -> f64 {
        let seconds = seconds.max(self.from);
        self.to.map_or(seconds, |to| seconds.min(to))
    }
}

/// Every song's trim as its table has it, read once and kept for whoever plays or shows a song.
/// Kept as it was written, whether or not it holds for the file here ([`of`] says).
static HELD: LazyLock<RwLock<HashMap<String, Trim>>> = LazyLock::new(Default::default);

/// The table read again, after anything but [`set`] wrote it: the start, a sync, a backup brought
/// in, a song's things moved to another. The songs whose trim is another than it was.
pub fn read_again(db: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut query = db.prepare("SELECT track_id, from_ms, to_ms FROM song_trims")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, Trim { from: row.get(1)?, to: row.get(2)? })))?;
    let fresh: HashMap<String, Trim> = rows.collect::<rusqlite::Result<_>>()?;
    let mut held = HELD.write().unwrap_or_else(|p| p.into_inner());
    let changed = held.keys().chain(fresh.keys()).filter(|id| held.get(*id) != fresh.get(*id)).cloned().collect();
    *held = fresh;
    Ok(changed)
}

/// What is played of [track], by this device's own table; none where it is played whole.
pub fn of(track: &Track) -> Option<Trim> {
    let held = *HELD.read().unwrap_or_else(|p| p.into_inner()).get(&track.id)?;
    held.within(track.duration_sec)
}

/// How long [track] plays for, in seconds, as it is shown.
pub fn length_of(track: &Track) -> f64 {
    Part::from(of(track)).length(track.duration_sec)
}

/// The trim [track] has in [db], as it was written.
pub fn kept(db: &Connection, track: &str) -> rusqlite::Result<Option<Trim>> {
    db.query_row("SELECT from_ms, to_ms FROM song_trims WHERE track_id = ?1", [track], |row| Ok(Trim { from: row.get(0)?, to: row.get(1)? })).optional()
}

/// [trim] written for [track], or the song made whole again; nothing is logged or read again.
pub fn write(db: &Connection, track: &str, trim: Option<Trim>) -> rusqlite::Result<()> {
    match trim {
        Some(trim) => db.execute("INSERT OR REPLACE INTO song_trims (track_id, from_ms, to_ms) VALUES (?1, ?2, ?3)", params![track, trim.from, trim.to])?,
        None => db.execute("DELETE FROM song_trims WHERE track_id = ?1", [track])?,
    };
    Ok(())
}

/// [track] trimmed here by hand, or made whole again: kept and logged for the sync; whoever asked
/// has the table read again. Whether it is another trim than it had.
pub fn set(db: &Connection, track: &str, trim: Option<Trim>) -> rusqlite::Result<bool> {
    let work = crate::db::work(db)?;
    if kept(&work, track)? == trim {
        return Ok(false);
    }
    write(&work, track, trim)?;
    crate::sync::edits::trimmed(&work, track, trim);
    work.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trim_is_one_only_where_it_leaves_a_part() {
        assert_eq!(Trim::of(0, None, 60_000), None, "nothing trimmed");
        assert_eq!(Trim::of(2_000, None, 60_000), Some(Trim { from: 2_000, to: None }));
        assert_eq!(Trim::of(0, Some(50_000), 60_000), Some(Trim { from: 0, to: Some(50_000) }));
        assert_eq!(Trim::of(0, Some(60_000), 60_000), None, "an end at the file's own");
        assert_eq!(Trim::of(5_000, Some(90_000), 60_000), Some(Trim { from: 5_000, to: None }));
        assert_eq!(Trim::of(-1, Some(9_000), 60_000), None);
        assert_eq!(Trim::of(9_000, Some(10_000), 60_000), Some(Trim { from: 9_000, to: Some(10_000) }), "a second is enough");
        assert_eq!(Trim::of(9_001, Some(10_000), 60_000), None);
        assert_eq!(Trim::of(59_500, None, 60_000), None);
        assert_eq!(Trim::of(5_000, Some(9_000), 0), Some(Trim { from: 5_000, to: Some(9_000) }), "a length not known");
    }

    #[test]
    fn a_trim_is_sent_and_read_as_itself() {
        for trim in [Trim { from: 1_500, to: None }, Trim { from: 0, to: Some(30_000) }] {
            assert_eq!(Trim::read(&trim.json()), Some(trim));
        }
        assert_eq!(Trim { from: 1, to: None }.json(), json!({"from": 1, "to": null}));
        assert_eq!(Trim::read(&Value::Null), None);
    }

    #[test]
    fn places_outside_the_part_are_brought_into_it() {
        let part = Part::from(Some(Trim { from: 2_000, to: Some(10_000) }));
        assert_eq!((part.length(60.), part.end(60.)), (8., 10.));
        assert_eq!([0., 2., 5., 10., 40.].map(|at| part.start_at(at)), [2., 2., 5., 2., 2.]);
        assert_eq!([0., 5., 40.].map(|at| part.held(at)), [2., 5., 10.]);
        let whole = Part::from(None);
        assert_eq!((whole.length(60.), whole.start_at(0.), whole.held(70.)), (60., 0., 70.));
    }

    #[test]
    fn a_trim_is_kept_as_it_was_written_and_taken_back() {
        let db = Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        let trim = Trim { from: 1_200, to: Some(9_000) };
        assert!(set(&db, "a trimmed song", Some(trim)).unwrap());
        assert!(!set(&db, "a trimmed song", Some(trim)).unwrap(), "the same again is no change");
        assert_eq!(kept(&db, "a trimmed song").unwrap(), Some(trim));
        assert!(set(&db, "a trimmed song", None).unwrap());
        assert_eq!(kept(&db, "a trimmed song").unwrap(), None);
    }
}
