//! The covers the app holds for its songs, as the phone reads them out of the shared database:
//! a song's own row in `track_metadata` (a cover a lookup found and kept, or one chosen by hand),
//! else the one its record gave it in `shared_covers`, else the address a lookup answered with
//! (db/metadata.ts readAllArtwork); and the cover a song is shown wearing in a list of records
//! (media/enriched.ts mergeMetadata's artworkUri), which is what a record's cover is counted from.
//! Held to the phone's own answers for the same rows (data/covers.json).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use rusqlite::Connection;

use crate::details::store::Row;

/// A cover the app holds its own copy of, as against an address on the internet (isStoredCover).
pub fn is_stored(address: Option<&str>) -> bool {
    address.is_some_and(|address| address.starts_with("file://"))
}

/// An address on the internet a lookup answered with, which the app has no copy of yet.
pub fn is_address(address: &str) -> bool {
    address.starts_with("https://") || address.starts_with("http://")
}

/// The file a `file://` cover is, where it is one there is: the phone's addresses a backup did
/// not bring a picture for are no cover here.
pub fn stored_path(address: &str) -> Option<PathBuf> {
    if !address.starts_with("file://") {
        return None;
    }
    url::Url::parse(address).ok()?.to_file_path().ok().filter(|path| path.is_file())
}

/// Every cover a song was given by its record, by song (readSharedCovers).
pub fn shared_covers(db: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut query = db.prepare("SELECT track_id, artwork_url FROM shared_covers")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

/// The songs somebody took the cover off by hand, which nothing is to give one again
/// (coverRemovedIds).
pub fn removed(db: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut query = db.prepare("SELECT track_id FROM track_metadata WHERE cover_removed_at IS NOT NULL")?;
    let rows = query.query_map([], |row| row.get(0))?;
    rows.collect()
}

/// The cover the app holds for every song that has one, by song (readAllArtwork): a picture of
/// its own on its row first, then the one its record gave it (unless its cover was taken off),
/// then the address its row has; a note that nothing was found holds none of its own.
pub fn read_all(db: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let shared = shared_covers(db)?;
    let mut out = HashMap::new();
    let mut seen = HashSet::new();
    let mut query = db.prepare("SELECT track_id, artwork_url, status, cover_removed_at FROM track_metadata")?;
    let rows = query.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?, row.get::<_, Option<i64>>(3)?))
    })?;
    for row in rows {
        let (id, address, status, removed) = row?;
        seen.insert(id.clone());
        let own = address.filter(|_| status != "not_found");
        let given = if removed.is_some() { None } else { shared.get(&id).cloned() };
        // `own?.startsWith('file://') ? own : (given ?? own ?? null)`, an empty one being none.
        let cover = if is_stored(own.as_deref()) { own } else { given.or(own) };
        if let Some(cover) = cover.filter(|cover| !cover.is_empty()) {
            out.insert(id, cover);
        }
    }
    // Those with no row of their own, which wear what their record gave them.
    for (id, given) in shared {
        if !seen.contains(&id) {
            out.insert(id, given);
        }
    }
    Ok(out)
}

/// The cover a song is shown wearing in the library (mergeMetadata's artworkUri; a song from the
/// files has none of its own there): an edit's or a lookup's picture of the app's own first,
/// else the one its record gave it, unless somebody took its cover off by hand, else the
/// address its row has.
pub fn worn(row: Option<&Row>, given: Option<&str>) -> Option<String> {
    let given = given.map(str::to_string);
    let Some(row) = row.filter(|row| !row.not_found()) else { return given };
    let own = row.artwork_url.clone();
    if is_stored(own.as_deref()) {
        return own;
    }
    if row.manual() {
        return given.filter(|_| row.cover_removed_at.is_none()).or(own);
    }
    given.or(own)
}
