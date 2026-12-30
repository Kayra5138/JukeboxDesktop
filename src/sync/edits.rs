//! A song's edits logged (docs/sync-protocol.md §5.2): its fields as somebody typed them
//! (`song.field`, the phone's eight), a cover of somebody's choosing (`song.cover`, by the hash
//! of its picture) and the tags somebody put on it (`song.tags`, only those of their own). Each
//! found by comparing the song as it was with the song as it is, around the one place each is
//! written (details::store), so that the Details page, editing several at once and anything else
//! that saves there are all caught.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::details::store::{self, Row};

/// The fields that travel, by the phone's names, as [row] says them: an edit's own, nothing of
/// a lookup's (a lookup is no edit, and each device looks up for itself).
fn fields(row: Option<&Row>) -> [(&'static str, Value); 8] {
    let row = row.filter(|row| row.manual());
    let text = |pick: fn(&Row) -> &Option<String>| row.and_then(|row| pick(row).clone()).map_or(Value::Null, Value::from);
    let number = |pick: fn(&Row) -> Option<i64>| row.and_then(pick).map_or(Value::Null, Value::from);
    [
        ("title", text(|r| &r.title)),
        ("artist", text(|r| &r.artist)),
        ("album", text(|r| &r.album)),
        ("genre", text(|r| &r.genre)),
        ("year", number(|r| r.year)),
        ("track", number(|r| r.track_number)),
        ("disc", number(|r| r.disc_number)),
        ("albumArtist", text(|r| &r.album_artist)),
    ]
}

/// The cover of somebody's choosing [row] holds: a picture of the app's own, by address.
fn chosen_cover(row: Option<&Row>) -> Option<&str> {
    row.filter(|row| row.manual()).and_then(|row| row.artwork_url.as_deref()).filter(|url| url.starts_with("file://"))
}

/// Song [track]'s row as it stands, to compare with after a change; none while nothing logs.
pub fn before(db: &Connection, track: &str) -> Option<Option<Row>> {
    super::recording()?;
    store::read(db, track).ok()
}

/// Song [track] changed from [before] (`before`): each field that is not what it was, and its
/// cover, logged.
pub fn after(db: &Connection, track: &str, before: Option<Option<Row>>) {
    let (Some(before), Some(me)) = (before, super::recording()) else { return };
    let Ok(now) = store::read(db, track) else { return };
    for ((field, was), (_, is)) in fields(before.as_ref()).into_iter().zip(fields(now.as_ref())) {
        if was != is {
            super::note_song(db, "song.field", track, Some(field), is);
        }
    }
    let (was, is) = (chosen_cover(before.as_ref()), chosen_cover(now.as_ref()));
    if was != is {
        let value = is.and_then(|uri| super::files::hash_of_picture(&me.artwork, uri)).map_or(Value::Null, |hash| json!({"hash": hash}));
        super::note_song(db, "song.cover", track, None, value);
    }
}

/// Song [track] trimmed, or made whole again (trim::set): logged (§5.4).
pub fn trimmed(db: &Connection, track: &str, trim: Option<crate::trim::Trim>) {
    super::note_song(db, "song.trim", track, None, trim.map_or(Value::Null, |trim| trim.json()));
}

/// The tags of somebody's own on [track], by their place.
pub fn own_tags(db: &Connection, track: &str) -> BTreeMap<String, i64> {
    let read = || -> rusqlite::Result<BTreeMap<String, i64>> {
        let mut query = db.prepare("SELECT tag, position FROM track_tags WHERE track_id = ?1 AND source = 'manual'")?;
        let rows = query.query_map([track], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// [tracks]' own tags as they are before a change; none while nothing logs.
pub fn tags_before(db: &Connection, tracks: &[String]) -> Option<Vec<BTreeMap<String, i64>>> {
    super::recording()?;
    Some(tracks.iter().map(|track| own_tags(db, track)).collect())
}

/// [tracks]' own tags changed from [before]: each put on or moved logged with its place, each
/// taken off as gone.
pub fn tags_after(db: &Connection, tracks: &[String], before: Option<Vec<BTreeMap<String, i64>>>) {
    let Some(before) = before else { return };
    for (track, was) in tracks.iter().zip(before) {
        let is = own_tags(db, track);
        for (tag, at) in &is {
            if was.get(tag) != Some(at) {
                super::note_song(db, "song.tags", track, Some(tag), json!({"at": at}));
            }
        }
        for tag in was.keys().filter(|tag| !is.contains_key(*tag)) {
            super::note_song(db, "song.tags", track, Some(tag), Value::Null);
        }
    }
}
