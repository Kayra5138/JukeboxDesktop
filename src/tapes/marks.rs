//! Places marked in tapes as they are listened to (the phone's tapes/marks.ts): a line worth
//! coming back to, where a chapter really begins, each with a note of what is there if one was
//! written. In the shared database's `tape_marks`, written as the phone writes it; shown on a
//! tape's bar in the player, in a card of the tape's own there, and all together on a page of
//! their own (MarksPage), a tape at a time.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, params};

use crate::library::Track;

/// A place marked in a tape (TapeMark).
#[derive(Debug, Clone, PartialEq)]
pub struct TapeMark {
    pub id: i64,
    pub track_id: String,
    pub position_sec: f64,
    pub note: Option<String>,
    pub created_at: i64,
}

/// Counted up whenever a mark is made, changed or taken away: what shows them reads them again.
static CHANGED: AtomicU64 = AtomicU64::new(0);

pub fn generation() -> u64 {
    CHANGED.load(Ordering::Acquire)
}

fn changed() {
    CHANGED.fetch_add(1, Ordering::AcqRel);
}

/// Every mark, latest made first (readAll); none where the table cannot be read.
pub fn all(shared: &Connection) -> Vec<TapeMark> {
    let read = || -> rusqlite::Result<Vec<TapeMark>> {
        let mut query = shared.prepare("SELECT id, track_id, position_sec, note, created_at FROM tape_marks ORDER BY created_at DESC")?;
        let rows = query.query_map([], |row| {
            Ok(TapeMark { id: row.get(0)?, track_id: row.get(1)?, position_sec: row.get(2)?, note: row.get(3)?, created_at: row.get(4)? })
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// A blank note is no note (noteOf); a note kept without the space round it.
pub fn note_of(note: Option<&str>) -> Option<String> {
    note.map(str::trim).filter(|note| !note.is_empty()).map(String::from)
}

/// [track_id] marked at [position_sec] (never before its start), with [note], made [now]
/// (addMark); its id.
pub fn add(shared: &Connection, track_id: &str, position_sec: f64, note: Option<&str>, now: i64) -> rusqlite::Result<i64> {
    shared.execute(
        "INSERT INTO tape_marks (track_id, position_sec, note, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![track_id, position_sec.max(0.), note_of(note), now],
    )?;
    let id = shared.last_insert_rowid();
    changed();
    crate::sync::lists::mark_changed(shared, id);
    Ok(id)
}

/// The note of the mark [id] written again; blank, none (setMarkNote).
pub fn set_note(shared: &Connection, id: i64, note: Option<&str>) -> rusqlite::Result<()> {
    shared.execute("UPDATE tape_marks SET note = ?1 WHERE id = ?2", params![note_of(note), id])?;
    changed();
    crate::sync::lists::mark_changed(shared, id);
    Ok(())
}

/// The mark [id] taken away (removeMark).
pub fn remove(shared: &Connection, id: i64) -> rusqlite::Result<()> {
    shared.execute("DELETE FROM tape_marks WHERE id = ?1", params![id])?;
    changed();
    crate::sync::lists::mark_changed(shared, id);
    Ok(())
}

/// [track_id]'s marks in the order they come in it (useMarks).
pub fn of_track(marks: &[TapeMark], track_id: &str) -> Vec<TapeMark> {
    let mut mine: Vec<TapeMark> = marks.iter().filter(|mark| mark.track_id == track_id).cloned().collect();
    mine.sort_by(|a, b| a.position_sec.total_cmp(&b.position_sec));
    mine
}

/// Every mark a tape at a time, as the page of them lists them (MarksPage's sections): the tape
/// marked last first, its marks in the order they come in it; a tape no longer in [tapes] left
/// out, its marks kept for when it comes back. [marks] latest made first, as [all] reads them.
pub fn by_tape(marks: &[TapeMark], tapes: &[Track]) -> Vec<(Track, Vec<TapeMark>)> {
    let by_id: HashMap<&str, &Track> = tapes.iter().map(|track| (track.id.as_str(), track)).collect();
    let mut sections: Vec<(Track, Vec<TapeMark>)> = Vec::new();
    for mark in marks {
        let Some(track) = by_id.get(mark.track_id.as_str()) else { continue };
        match sections.iter_mut().find(|(tape, _)| tape.id == mark.track_id) {
            Some((_, list)) => list.push(mark.clone()),
            None => sections.push(((*track).clone(), vec![mark.clone()])),
        }
    }
    for (_, list) in &mut sections {
        list.sort_by(|a, b| a.position_sec.total_cmp(&b.position_sec));
    }
    sections
}

/// A place in a tape as a mark says it (durationLabel, which the downloads' rows say it with).
pub fn time_label(seconds: f64) -> String {
    crate::youtube::view::duration_label(Some(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Connection {
        let shared = Connection::open_in_memory().unwrap();
        crate::db::migrate(&shared).unwrap();
        shared
    }

    fn tape(id: &str) -> Track {
        Track { id: id.into(), title: id.to_uppercase(), ..Track::default() }
    }

    /// Made, written again and taken away as the phone does it, in its table: a blank note is no
    /// note, a place never before the start, the latest made first.
    #[test]
    fn keeps_marks_as_the_phone_does() {
        let shared = shared();
        let before = generation();
        add(&shared, "a", 61.5, Some("  the line  "), 10).unwrap();
        add(&shared, "a", -3., Some("   "), 20).unwrap();
        add(&shared, "b", 5., None, 30).unwrap();
        assert!(generation() >= before + 3);
        let marks = all(&shared);
        assert_eq!(marks.iter().map(|m| m.created_at).collect::<Vec<_>>(), [30, 20, 10]);
        assert_eq!(marks[2].note.as_deref(), Some("the line"));
        assert_eq!(marks[1].note, None);
        assert_eq!(marks[1].position_sec, 0.);
        set_note(&shared, marks[1].id, Some(" start ")).unwrap();
        remove(&shared, marks[0].id).unwrap();
        let marks = all(&shared);
        assert_eq!(marks.len(), 2);
        assert_eq!(of_track(&marks, "a").iter().map(|m| m.note.clone()).collect::<Vec<_>>(), [Some("start".into()), Some("the line".into())]);
    }

    /// The page of marks: the tape marked last first, each tape's marks in the order they come in
    /// it, a tape not in the library left out.
    #[test]
    fn lists_marks_a_tape_at_a_time() {
        let mark = |id: i64, track: &str, at: f64| TapeMark { id, track_id: track.into(), position_sec: at, note: None, created_at: id };
        // Latest made first, as they are read.
        let marks = [mark(5, "b", 90.), mark(4, "gone", 1.), mark(3, "a", 30.), mark(2, "b", 10.), mark(1, "a", 20.)];
        let sections = by_tape(&marks, &[tape("a"), tape("b")]);
        let said: Vec<(String, Vec<f64>)> = sections.iter().map(|(t, list)| (t.id.clone(), list.iter().map(|m| m.position_sec).collect())).collect();
        assert_eq!(said, [("b".into(), vec![10., 90.]), ("a".into(), vec![20., 30.])]);
        assert_eq!(time_label(61.9), "1:01");
        assert_eq!(time_label(3725.), "1:02:05");
    }
}
