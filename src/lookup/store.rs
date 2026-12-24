//! What a run of lookups writes, statement for statement as the phone writes it (db/metadata.ts
//! filterUnenriched, manualTrackIds, markCoverSearched, chooseCovers, forgetMetadata;
//! db/tags.ts saveLookupTags; db/credits.ts saveCredit), so that a backup back to the phone
//! carries every row as the phone's own. The row itself and a cover filled in go through the
//! details' `store::save` and the covers' `spread::fill_covers`, which the phone shares too.

use std::collections::HashSet;

use rusqlite::{Connection, params};

use crate::details::store::TagSource;
use crate::order::canonical_label;
use crate::text::fold_for_match;

/// The songs of [ids] never looked up, in the order given (filterUnenriched).
pub fn filter_unenriched(db: &Connection, ids: &[String]) -> rusqlite::Result<Vec<String>> {
    let mut query = db.prepare("SELECT track_id FROM track_metadata")?;
    let known: HashSet<String> = query.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids.iter().filter(|id| !known.contains(*id)).cloned().collect())
}

/// The songs somebody edited by hand, which lookups leave alone (manualTrackIds).
pub fn manual_track_ids(db: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut query = db.prepare("SELECT track_id FROM track_metadata WHERE status = 'manual'")?;
    let rows = query.query_map([], |row| row.get(0))?;
    rows.collect()
}

/// Writes down that a cover was searched for these songs and none was found
/// (markCoverSearchedIn).
pub fn mark_cover_searched(db: &Connection, ids: &[String], now: i64) -> rusqlite::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let transaction = db.unchecked_transaction()?;
    for id in ids {
        transaction.execute("UPDATE track_metadata SET cover_searched_at = ? WHERE track_id = ?", params![now, id])?;
    }
    transaction.commit()
}

/// Puts one cover on every one of [ids] but [keep], over whatever each wore, and answers which
/// took it (chooseCoversIn): for the cover a lookup of a whole record found.
pub fn choose_covers(db: &Connection, ids: &[String], uri: &str, now: i64, keep: &HashSet<String>) -> rusqlite::Result<Vec<String>> {
    let mut chosen = Vec::new();
    if ids.is_empty() {
        return Ok(chosen);
    }
    let transaction = db.unchecked_transaction()?;
    for id in ids {
        if keep.contains(id) {
            continue;
        }
        let changed = transaction.execute(
            "UPDATE track_metadata SET artwork_url = ?, cover_removed_at = NULL
             WHERE track_id = ? AND status != 'not_found'",
            params![uri, id],
        )?;
        if changed > 0 {
            // A cover given earlier would only be the one the row now outranks.
            transaction.execute("DELETE FROM shared_covers WHERE track_id = ?", [id])?;
        } else {
            transaction.execute(
                "INSERT INTO shared_covers (track_id, artwork_url, shared_at) VALUES (?, ?, ?)
                 ON CONFLICT(track_id) DO UPDATE SET
                   artwork_url = excluded.artwork_url, shared_at = excluded.shared_at",
                params![id, uri, now],
            )?;
        }
        chosen.push(id.clone());
    }
    transaction.commit()?;
    crate::sync::found_covers(db, &chosen, uri);
    Ok(chosen)
}

/// Forgets what lookups found for these songs, an edit kept, so they are asked about afresh
/// (forgetMetadata without includeManual).
pub fn forget_found(db: &Connection, ids: &[String]) -> rusqlite::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let listed = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    db.execute(
        "DELETE FROM track_metadata WHERE track_id IN (SELECT value FROM json_each(?)) AND status != 'manual'",
        [listed],
    )
    .map(|_| ())
}

/// A song's tags from a lookup in place of the last lookup's, those somebody typed kept where
/// they are and in front (saveLookupTags).
pub fn save_lookup_tags(db: &Connection, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()> {
    let transaction = db.unchecked_transaction()?;
    let kept: Vec<(String, i64)> = {
        let mut query = transaction
            .prepare("SELECT tag, position FROM track_tags WHERE track_id = ? AND source = 'manual' ORDER BY position")?;
        query.query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?
    };
    transaction.execute("DELETE FROM track_tags WHERE track_id = ? AND source != 'manual'", [id])?;
    let manual: HashSet<&str> = kept.iter().map(|(tag, _)| tag.as_str()).collect();
    // nextPosition: one past the highest taken, so a typed tag dragged down is not walked over.
    let mut position = kept.iter().map(|(_, at)| *at).max().unwrap_or(-1) + 1;
    for raw in tags {
        let tag = canonical_label(raw);
        if tag.is_empty() || manual.contains(tag.as_str()) {
            continue;
        }
        transaction.execute(
            "INSERT OR IGNORE INTO track_tags (track_id, tag, position, source) VALUES (?, ?, ?, ?)",
            params![id, tag, position, source.column()],
        )?;
        position += 1;
    }
    transaction.commit()
}

/// Writes down whether a credit turned out to be one artist or several (saveCredit).
pub fn save_credit(db: &Connection, credit: &str, one_artist: bool, now: i64) -> rusqlite::Result<()> {
    let key = fold_for_match(credit);
    if key.is_empty() {
        return Ok(());
    }
    db.execute(
        "INSERT INTO artist_credits (credit, one_artist, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT(credit) DO UPDATE SET one_artist = excluded.one_artist, fetched_at = excluded.fetched_at",
        params![key, i64::from(one_artist), now],
    )
    .map(|_| ())
}
