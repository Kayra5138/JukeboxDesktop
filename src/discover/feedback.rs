//! `discover_exclusions`, as the three things taste.rs does to it (the phone's
//! discover/feedback.ts).
//!
//! The table already holds every song that was kept, sent away, shown and not kept, or never
//! found. An artist somebody never wants to hear of again goes in the same table as a row of its
//! own kind, reason `artist`, with no end, and needs nothing new made for it: the table's
//! `reason` is free text, the backup carries every row as it is, and a row with no end is kept
//! over any other when two devices' tables are merged. Because the set of things to keep away
//! from is read from every row's `id` and `song_key`, an artist's row is in that set from the
//! moment it is written, and `select_songs` reads it there.

use std::collections::HashSet;

use rusqlite::{Connection, params};

use super::taste::{BlockedArtist, ExclusionRow, ExclusionStore, block_artist_in, blocked_artists_in, unblock_artist_in};

/// The shared database's table, as taste.rs's store (the phone's `table`).
pub struct Table<'a>(pub &'a Connection);

/// The time now, in milliseconds since the epoch, as the phone's Date.now().
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}

impl ExclusionStore for Table<'_> {
    /// Every column, so that a `created_at` is read from the day there is one.
    fn all(&self) -> Vec<ExclusionRow> {
        let read = || -> rusqlite::Result<Vec<ExclusionRow>> {
            let mut query = self.0.prepare("SELECT * FROM discover_exclusions")?;
            let rows = query.query_map([], |row| {
                Ok(ExclusionRow {
                    id: row.get("id")?,
                    song_key: row.get("song_key")?,
                    title: row.get("title")?,
                    artist: row.get("artist")?,
                    reason: row.get("reason")?,
                    until_at: row.get("until_at")?,
                    created_at: row.get("created_at").ok().flatten(),
                })
            })?;
            rows.collect()
        };
        read().unwrap_or_default()
    }

    fn put(&mut self, row: ExclusionRow) {
        // Every row written from here is written now.
        let created_at = row.created_at.unwrap_or_else(now_ms);
        let written = self.0.execute(
            "INSERT INTO discover_exclusions (id, song_key, title, artist, reason, until_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               song_key = excluded.song_key, artist = excluded.artist,
               reason = excluded.reason, until_at = excluded.until_at, created_at = excluded.created_at",
            params![row.id, row.song_key, row.title, row.artist, row.reason, row.until_at, created_at],
        );
        if let Err(error) = written {
            eprintln!("could not keep what was said of {}: {error}", row.artist);
        }
    }

    fn remove(&mut self, id: &str) {
        if let Err(error) = self.0.execute("DELETE FROM discover_exclusions WHERE id = ?", [id]) {
            eprintln!("could not take back what was said: {error}");
        }
    }
}

/// Everything the table holds, for the build to read what was said out of (exclusionRows).
pub fn exclusion_rows(shared: &Connection) -> Vec<ExclusionRow> {
    Table(shared).all()
}

/// Never this artist again (blockArtist): by the first name of the credit, and by the
/// catalogue's id for them where the song that prompted it had one, since a name is spelled
/// `Sigur Rós` here and `Sigur Ros` there and the id is the same artist either way.
pub fn block_artist(shared: &Connection, artist: &str, mbid: Option<&str>) {
    block_artist_in(&mut Table(shared), artist, mbid);
}

/// By name, or by the `id` [blocked_artists] gave (unblockArtist).
pub fn unblock_artist(shared: &Connection, name_or_id: &str) {
    unblock_artist_in(&mut Table(shared), name_or_id);
}

pub fn blocked_artists(shared: &Connection) -> Vec<BlockedArtist> {
    blocked_artists_in(&Table(shared))
}

/// The catalogue ids of the blocked, for whoever keeps away by id (blockedArtistIds).
pub fn blocked_artist_ids(shared: &Connection) -> HashSet<String> {
    blocked_artists(shared).into_iter().filter_map(|artist| artist.mbid).collect()
}
