//! A song's details as the shared database keeps them: `track_metadata` (the phone's
//! db/metadata.ts and metadataRows.ts), `track_tags` (db/tags.ts) and what the plays add up to
//! (db/history.ts listeningFor), statement for statement, so that what one side keeps the other
//! reads as its own. An edit is `manual` and no lookup writes over it.

use rusqlite::{Connection, OptionalExtension, params};

use crate::order::canonical_label;

/// What a lookup or an edit said of a song (TrackMetadata): `manual` is an edit somebody typed
/// and outranks any lookup; `not_found` a miss kept so it is not asked again.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Row {
    pub track_id: String,
    pub status: String,
    pub source: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// An edit may hold an empty string: somebody saying the record names nobody.
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub artwork_url: Option<String>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub cover_removed_at: Option<i64>,
    pub latin_title: Option<String>,
    pub latin_artist: Option<String>,
    pub native_title: Option<String>,
    pub native_artist: Option<String>,
    /// When a cover was searched for and none was found (markCoverSearched); a run passes it
    /// over until asked for covers in so many words. Not written by [save], which clears it.
    pub cover_searched_at: Option<i64>,
}

impl Row {
    pub fn manual(&self) -> bool {
        self.status == "manual"
    }

    pub fn not_found(&self) -> bool {
        self.status == "not_found"
    }
}

/// The columns of a row, in the order [row_of] reads them.
const COLUMNS: &str = "track_id, status, source, title, artist, album, album_artist, genre, year, artwork_url,
                track_number, disc_number, cover_removed_at, latin_title, latin_artist, native_title, native_artist,
                cover_searched_at";

fn row_of(row: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        track_id: row.get(0)?,
        status: row.get(1)?,
        source: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        album_artist: row.get(6)?,
        genre: row.get(7)?,
        year: row.get(8)?,
        artwork_url: row.get(9)?,
        track_number: row.get(10)?,
        disc_number: row.get(11)?,
        cover_removed_at: row.get(12)?,
        latin_title: row.get(13)?,
        latin_artist: row.get(14)?,
        native_title: row.get(15)?,
        native_artist: row.get(16)?,
        cover_searched_at: row.get(17)?,
    })
}

/// One song's row (readMetadata).
pub fn read(db: &Connection, track: &str) -> rusqlite::Result<Option<Row>> {
    db.query_row(&format!("SELECT {COLUMNS} FROM track_metadata WHERE track_id = ?"), [track], row_of).optional()
}

/// Every song's row, by song (readAllMetadata).
pub fn read_all(db: &Connection) -> rusqlite::Result<std::collections::HashMap<String, Row>> {
    let mut query = db.prepare(&format!("SELECT {COLUMNS} FROM track_metadata"))?;
    let rows = query.query_map([], row_of)?;
    rows.map(|row| row.map(|row| (row.track_id.clone(), row))).collect()
}

/// Writes a row, never a lookup's over an edit (saveMetadataTo): a cover taken off by hand
/// takes the one the record gave it off too. Answers whether it was written.
pub fn save(db: &Connection, entry: &Row, now: i64) -> rusqlite::Result<bool> {
    // What it was, for the paired devices to be told what changed (src/sync/edits.rs).
    let before = crate::sync::edits::before(db, &entry.track_id);
    let written = db.execute(
        "INSERT INTO track_metadata
           (track_id, status, source, title, artist, album, album_artist, genre, year,
            artwork_url, track_number, disc_number, cover_removed_at, fetched_at,
            latin_title, latin_artist, native_title, native_artist)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(track_id) DO UPDATE SET
           status = excluded.status, source = excluded.source, title = excluded.title,
           artist = excluded.artist, album = excluded.album,
           album_artist = excluded.album_artist, genre = excluded.genre,
           year = excluded.year, artwork_url = excluded.artwork_url,
           track_number = excluded.track_number, disc_number = excluded.disc_number,
           cover_removed_at = excluded.cover_removed_at,
           fetched_at = excluded.fetched_at, cover_searched_at = NULL,
           latin_title = excluded.latin_title, latin_artist = excluded.latin_artist,
           native_title = excluded.native_title, native_artist = excluded.native_artist
         WHERE excluded.status = 'manual' OR track_metadata.status <> 'manual'",
        params![
            entry.track_id,
            entry.status,
            entry.source,
            entry.title,
            entry.artist,
            entry.album,
            entry.album_artist,
            entry.genre,
            entry.year,
            entry.artwork_url,
            entry.track_number,
            entry.disc_number,
            entry.cover_removed_at,
            now,
            entry.latin_title,
            entry.latin_artist,
            entry.native_title,
            entry.native_artist,
        ],
    )? > 0;
    if written && entry.cover_removed_at.is_some() {
        db.execute("DELETE FROM shared_covers WHERE track_id = ?", [&entry.track_id])?;
    }
    if written {
        crate::sync::edits::after(db, &entry.track_id, before);
    }
    Ok(written)
}

/// Each of [moves]' songs given its place on a record (placeTracks): the number and disc of the
/// row it has, or a row of nothing else where it has none or only a note that nothing was found.
pub fn place_tracks(db: &Connection, moves: &[crate::album::order::Move], now: i64) -> rusqlite::Result<()> {
    for placed in moves {
        let before = crate::sync::edits::before(db, &placed.track_id);
        let changed = db.execute(
            "UPDATE track_metadata SET track_number = ?, disc_number = ? WHERE track_id = ? AND status != 'not_found'",
            params![placed.track_number, placed.disc_number, placed.track_id],
        )?;
        if changed == 0 {
            db.execute(
                "INSERT INTO track_metadata (track_id, status, track_number, disc_number, fetched_at)
                 VALUES (?, 'matched', ?, ?, ?)
                 ON CONFLICT(track_id) DO UPDATE SET
                   status = 'matched', track_number = excluded.track_number, disc_number = excluded.disc_number",
                params![placed.track_id, placed.track_number, placed.disc_number, now],
            )?;
        }
        crate::sync::edits::after(db, &placed.track_id, before);
    }
    Ok(())
}

/// A row that is a place on a record and nothing more: what [place_tracks] makes.
const BARE: &str = "status = 'matched' AND source IS NULL AND title IS NULL AND artist IS NULL
  AND album IS NULL AND album_artist IS NULL AND genre IS NULL AND year IS NULL AND artwork_url IS NULL";

/// [moves] taken back (unplaceTracks): only a number that is still the one put there, back to
/// what the row said, or the row it made gone; anything added to it since staying.
pub fn unplace_tracks(db: &Connection, moves: &[crate::album::order::Move]) -> rusqlite::Result<()> {
    let still = "track_id = ? AND track_number IS ? AND disc_number IS ?";
    for placed in moves {
        let before = crate::sync::edits::before(db, &placed.track_id);
        let row = params![placed.track_id, placed.track_number, placed.disc_number];
        let status = placed.was.status.as_deref();
        if matches!(status, Some("matched" | "manual")) {
            db.execute(
                &format!("UPDATE track_metadata SET track_number = ?, disc_number = ? WHERE {still}"),
                params![placed.was.track_number, placed.was.disc_number, placed.track_id, placed.track_number, placed.disc_number],
            )?;
        } else {
            let undone = if status == Some("not_found") {
                db.execute(&format!("UPDATE track_metadata SET status = 'not_found', track_number = NULL, disc_number = NULL WHERE {still} AND {BARE}"), row)?
            } else {
                db.execute(&format!("DELETE FROM track_metadata WHERE {still} AND {BARE}"), row)?
            };
            if undone == 0 {
                db.execute(&format!("UPDATE track_metadata SET track_number = NULL, disc_number = NULL WHERE {still}"), row)?;
            }
        }
        crate::sync::edits::after(db, &placed.track_id, before);
    }
    Ok(())
}

/// Writes several rows together, as one (saveMetadataMany): the edit of a run of songs.
pub fn save_many(db: &Connection, entries: &[Row], now: i64) -> rusqlite::Result<()> {
    let transaction = crate::db::work(db)?;
    for entry in entries {
        save(&transaction, entry, now)?;
    }
    transaction.commit()
}

/// The cover the app holds for one song (readArtwork): its row's own picture, else the one its
/// record gave it unless its cover was taken off by hand, else its row's address; a note that
/// nothing was found holds none of its own.
pub fn read_artwork(db: &Connection, track: &str) -> rusqlite::Result<Option<String>> {
    let (own, shared): (Option<String>, Option<String>) = db.query_row(
        "SELECT (SELECT artwork_url FROM track_metadata WHERE track_id = ?1 AND status != 'not_found'),
                (SELECT artwork_url FROM shared_covers WHERE track_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM track_metadata
                                   WHERE track_id = ?1 AND cover_removed_at IS NOT NULL))",
        [track],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(if own.as_deref().is_some_and(|own| own.starts_with("file://")) { own } else { shared.or(own) })
}

/// Forgets what was found or typed for a song, so it is looked up afresh (forgetMetadata with
/// includeManual: the details' Discard my edit).
pub fn forget(db: &Connection, track: &str) -> rusqlite::Result<()> {
    let before = crate::sync::edits::before(db, track);
    db.execute("DELETE FROM track_metadata WHERE track_id = ?", [track])?;
    crate::sync::edits::after(db, track, before);
    Ok(())
}

/// Forgets what lookups found for [tracks], an edit of somebody's kept (forgetMetadata): looked
/// up afresh by the next lookup, or reset (the selection's Look up details and Reset).
pub fn forget_found(db: &Connection, tracks: &[String]) -> rusqlite::Result<()> {
    let tx = crate::db::work(db)?;
    for track in tracks {
        tx.execute("DELETE FROM track_metadata WHERE track_id = ? AND status != 'manual'", [track])?;
    }
    tx.commit()
}

/// Each of [tracks]' genre made its first tag again, where it has a row that is no miss
/// (refreshGenres): tags put on or taken off several at once change what they are counted under.
pub fn refresh_genres(db: &Connection, tracks: &[String]) -> rusqlite::Result<()> {
    let tx = crate::db::work(db)?;
    for track in tracks {
        tx.execute(
            "UPDATE track_metadata SET genre = (SELECT tag FROM track_tags WHERE track_id = ?1 ORDER BY position LIMIT 1)
             WHERE track_id = ?1 AND status != 'not_found'",
            [track],
        )?;
    }
    tx.commit()
}

/// One tag put on every one of [tracks], after the tags each has (addTagToTracks): somebody's
/// own, in the one spelling tags are kept in; nothing where it is blank.
pub fn add_tag_to(db: &Connection, tracks: &[String], tag: &str) -> rusqlite::Result<()> {
    let tag = canonical_label(tag);
    if tag.is_empty() {
        return Ok(());
    }
    let tx = crate::db::work(db)?;
    let before = crate::sync::edits::tags_before(&tx, tracks);
    for track in tracks {
        // nextPosition: one past the highest taken.
        let next: i64 = tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM track_tags WHERE track_id = ?", [track], |row| row.get(0))?;
        tx.execute(
            "INSERT OR IGNORE INTO track_tags (track_id, tag, position, source) VALUES (?, ?, ?, 'manual')",
            params![track, tag, next],
        )?;
    }
    crate::sync::edits::tags_after(&tx, tracks, before);
    tx.commit()
}

/// One tag taken off every one of [tracks], whoever put it there (removeTagFromTracks).
pub fn remove_tag_from(db: &Connection, tracks: &[String], tag: &str) -> rusqlite::Result<()> {
    let tag = canonical_label(tag);
    let tx = crate::db::work(db)?;
    let before = crate::sync::edits::tags_before(&tx, tracks);
    for track in tracks {
        tx.execute("DELETE FROM track_tags WHERE track_id = ? AND tag = ?", params![track, tag])?;
    }
    crate::sync::edits::tags_after(&tx, tracks, before);
    tx.commit()
}

/// The tags any of [tracks] carry, with how many of them carry each, the most worn first
/// (tagsAmong: by count, then by name as JavaScript's localeCompare puts them, which the library's
/// own order stands in for).
pub fn tags_among(db: &Connection, tracks: &[String]) -> rusqlite::Result<Vec<(String, usize)>> {
    let wanted: std::collections::HashSet<&str> = tracks.iter().map(String::as_str).collect();
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut query = db.prepare("SELECT track_id, tag FROM track_tags")?;
    for row in query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
        let (track, tag) = row?;
        if wanted.contains(track.as_str()) {
            *counts.entry(tag).or_default() += 1;
        }
    }
    let mut counted: Vec<(String, usize)> = counts.into_iter().collect();
    counted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| crate::order::compare_names(&a.0, &b.0)));
    Ok(counted)
}

/// The genre a song is counted under, changed on its own (saveGenre): only that column of a row
/// there is; where there is none, or only a miss, a row of somebody's own holding it.
pub fn save_genre(db: &Connection, track: &str, genre: Option<&str>, now: i64) -> rusqlite::Result<()> {
    let before = crate::sync::edits::before(db, track);
    let changed =
        db.execute("UPDATE track_metadata SET genre = ? WHERE track_id = ? AND status != 'not_found'", params![genre, track])?;
    crate::sync::edits::after(db, track, before);
    let Some(genre) = genre.filter(|_| changed == 0) else { return Ok(()) };
    let entry = Row {
        track_id: track.to_string(),
        status: "manual".into(),
        source: Some("manual".into()),
        genre: Some(genre.to_string()),
        ..Row::default()
    };
    save(db, &entry, now).map(|_| ())
}

/// Where a tag came from: a catalogue, or somebody typing it (TagSource).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagSource {
    MusicBrainz,
    Itunes,
    Manual,
}

impl TagSource {
    pub fn column(self) -> &'static str {
        match self {
            TagSource::MusicBrainz => "musicbrainz",
            TagSource::Itunes => "itunes",
            TagSource::Manual => "manual",
        }
    }

    pub fn of(column: &str) -> TagSource {
        match column {
            "musicbrainz" => TagSource::MusicBrainz,
            "itunes" => TagSource::Itunes,
            _ => TagSource::Manual,
        }
    }
}

/// A tag as it is edited: its place is its place in the list (TagEdit).
#[derive(Clone, Debug, PartialEq)]
pub struct TagEdit {
    pub tag: String,
    pub source: TagSource,
}

/// A song's tags in their order (tagsFor).
pub fn tags(db: &Connection, track: &str) -> rusqlite::Result<Vec<TagEdit>> {
    let mut query = db.prepare("SELECT tag, source FROM track_tags WHERE track_id = ? ORDER BY position")?;
    let rows = query.query_map([track], |row| {
        Ok(TagEdit { tag: row.get(0)?, source: TagSource::of(&row.get::<_, String>(1)?) })
    })?;
    rows.collect()
}

/// A song's tags as somebody arranged them, in place of what it had (saveManualTags): each in
/// the one spelling tags are kept in, a blank left out, a second spelling of one folded into it.
pub fn save_tags(db: &Connection, track: &str, tags: &[TagEdit]) -> rusqlite::Result<()> {
    let tx = crate::db::work(db)?;
    let one = [track.to_string()];
    let before = crate::sync::edits::tags_before(&tx, &one);
    tx.execute("DELETE FROM track_tags WHERE track_id = ?", [track])?;
    for (position, entry) in tags.iter().enumerate() {
        let tag = canonical_label(&entry.tag);
        if tag.is_empty() {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO track_tags (track_id, tag, position, source) VALUES (?, ?, ?, ?)",
            params![track, tag, position as i64, entry.source.column()],
        )?;
    }
    crate::sync::edits::tags_after(&tx, &one, before);
    tx.commit()
}

/// What one song's plays add up to (TrackListening, listeningFor).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Listening {
    pub play_count: i64,
    pub completed_count: i64,
    pub total_seconds: f64,
    pub first_played: Option<i64>,
    pub last_played: Option<i64>,
}

pub fn listening(db: &Connection, track: &str) -> rusqlite::Result<Listening> {
    db.query_row(
        "SELECT COUNT(*), SUM(completed), SUM(seconds_played), MIN(started_at), MAX(started_at)
         FROM plays WHERE track_id = ?",
        [track],
        |row| {
            Ok(Listening {
                play_count: row.get(0)?,
                completed_count: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                total_seconds: row.get::<_, Option<f64>>(2)?.unwrap_or(0.),
                first_played: row.get(3)?,
                last_played: row.get(4)?,
            })
        },
    )
}
