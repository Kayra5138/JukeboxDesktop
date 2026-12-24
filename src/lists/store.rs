//! The lists as the shared database keeps them, read as the phone reads them
//! (src/lib/db/playlists.ts, tags.ts, history.ts, metadata.ts): the same columns, the same
//! orders, the same counts. Written to only where the phone writes from what the desktop does
//! too: a list played brought to the top of the tab (markListPlayed), and the order chosen.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};

use super::smart::Stats;
use crate::order::canonical_label;

/// A list as the tab reads it (Playlist).
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    /// How many members are written down, which is not always how many can be played; the tab
    /// counts against the library once it has it.
    pub track_count: i64,
    /// Whose cover stands for the list, none for the first four in a square.
    pub cover_track_id: Option<String>,
    /// A picture chosen for it, which outranks both.
    pub cover_uri: Option<String>,
    /// The tag a list follows, its members read from the tag every time.
    pub tag: Option<String>,
    /// `favorites` for the list the heart fills, `smart` for a list of rules.
    pub kind: Option<String>,
    pub rules: Option<String>,
    /// When it was pinned to the head of the tab; Favorites is pinned from the start, at nought.
    pub pinned_at: Option<i64>,
    /// Its place in an order of somebody's own.
    pub position: Option<i64>,
}

impl List {
    pub fn favorites(&self) -> bool {
        self.kind.as_deref() == Some("favorites")
    }

    pub fn smart(&self) -> bool {
        self.kind.as_deref() == Some("smart")
    }
}

impl super::order::Orderable for List {
    fn id(&self) -> i64 {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn created_at(&self) -> i64 {
        self.created_at
    }
    fn position(&self) -> Option<i64> {
        self.position
    }
}

/// What is read of a list, counted from whichever side holds its members (LIST_COLUMNS).
const LIST_COLUMNS: &str = "p.id, p.name, p.created_at, p.cover_track_id, p.cover_uri, p.tag, p.kind, p.rules,
    p.pinned_at, p.position,
    CASE WHEN p.kind = 'smart' THEN 0
      WHEN p.tag IS NULL THEN (SELECT COUNT(*) FROM playlist_tracks t WHERE t.playlist_id = p.id)
      ELSE (SELECT COUNT(DISTINCT t.track_id) FROM track_tags t WHERE t.tag = p.tag)
    END";

fn list_of(row: &rusqlite::Row) -> rusqlite::Result<List> {
    Ok(List {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
        cover_track_id: row.get(3)?,
        cover_uri: row.get(4)?,
        tag: row.get(5)?,
        kind: row.get(6)?,
        rules: row.get(7)?,
        pinned_at: row.get(8)?,
        position: row.get(9)?,
        track_count: row.get(10)?,
    })
}

/// The lists, most recently touched first (playlists): the order the tab calls Played.
pub fn lists(database: &Connection) -> rusqlite::Result<Vec<List>> {
    let mut query = database.prepare(&format!(
        "SELECT {LIST_COLUMNS} FROM playlists p ORDER BY COALESCE(p.used_at, p.updated_at) DESC, p.id DESC"
    ))?;
    let rows = query.query_map([], list_of)?;
    rows.collect()
}

/// Every list's members, in each list's order (playlistMembers).
pub fn members(database: &Connection) -> rusqlite::Result<HashMap<i64, Vec<String>>> {
    let mut query = database.prepare("SELECT playlist_id, track_id FROM playlist_tracks ORDER BY playlist_id, position")?;
    let mut by_list: HashMap<i64, Vec<String>> = HashMap::new();
    let rows = query.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (list, track) = row?;
        by_list.entry(list).or_default().push(track);
    }
    Ok(by_list)
}

/// The songs carrying [tag] (trackIdsWithTag), the tag taken without its case as it is kept.
pub fn tagged(database: &Connection, tag: &str) -> rusqlite::Result<Vec<String>> {
    let wanted = canonical_label(tag);
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = database.prepare("SELECT track_id FROM track_tags WHERE tag = ?")?;
    let rows = query.query_map([wanted], |row| row.get(0))?;
    rows.collect()
}

/// Each tag and how many songs carry it, the most carried first, then by the tag (tagCounts).
pub fn tag_counts(database: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    let mut query = database.prepare("SELECT tag, COUNT(*) AS c FROM track_tags GROUP BY tag ORDER BY c DESC, tag ASC")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

/// Every song's tags, most descriptive first (allTags).
pub fn tags(database: &Connection) -> rusqlite::Result<HashMap<String, Vec<String>>> {
    let mut query = database.prepare("SELECT track_id, tag FROM track_tags ORDER BY track_id, position")?;
    let mut by_track: HashMap<String, Vec<String>> = HashMap::new();
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (track, tag) = row?;
        by_track.entry(track).or_default().push(tag);
    }
    Ok(by_track)
}

/// Each song's genre and year where a lookup or somebody's word gave them (mergeMetadata: none
/// where the lookup found nothing).
pub fn genres_and_years(database: &Connection) -> rusqlite::Result<HashMap<String, (Option<String>, Option<i64>)>> {
    let mut query = database.prepare("SELECT track_id, genre, year FROM track_metadata WHERE status != 'not_found'")?;
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, (row.get(1)?, row.get(2)?))))?;
    rows.collect()
}

/// What has been listened to, for a smart list's rules (readSmartStats): three queries for the
/// whole library.
pub fn stats(database: &Connection) -> rusqlite::Result<Stats> {
    let by_track = |sql: &str| -> rusqlite::Result<HashMap<String, i64>> {
        let mut query = database.prepare(sql)?;
        let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
        rows.collect()
    };
    Ok(Stats {
        plays: by_track("SELECT track_id, COUNT(*) FROM plays GROUP BY track_id")?,
        last_played: by_track("SELECT track_id, MAX(started_at) FROM plays GROUP BY track_id")?,
        skips: by_track("SELECT track_id, COUNT(*) FROM skips GROUP BY track_id")?,
    })
}

/// List [id] was just played, which brings it to the top of the tab as putting something in it
/// does; nothing about the list itself changes (markListPlayed).
pub fn mark_played(database: &Connection, id: i64, at: i64) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET used_at = ? WHERE id = ?", params![at, id])?;
    Ok(())
}

/// A setting as the phone keeps it (readSetting).
pub fn setting(database: &Connection, key: &str) -> Option<String> {
    database.query_row("SELECT value FROM settings WHERE key = ?", [key], |row| row.get(0)).optional().ok().flatten()
}

/// A setting written as the phone writes it (writeSetting).
pub fn write_setting(database: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    database.execute(
        "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    crate::sync::setting_changed(database, key, value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's database, made the phone's way, with made-up lists in it.
    fn made() -> Connection {
        let database = Connection::open_in_memory().unwrap();
        crate::db::migrate(&database).unwrap();
        database
            .execute_batch(
                "INSERT INTO playlists (id, name, created_at, updated_at, used_at, kind, pinned_at) VALUES
                   (1, 'Favorites', 1, 50, NULL, 'favorites', 0),
                   (2, 'Road', 1, 10, 70, NULL, NULL),
                   (3, 'rock', 1, 60, NULL, NULL, NULL),
                   (4, 'Loud', 1, 5, NULL, 'smart', NULL);
                 UPDATE playlists SET tag = 'rock' WHERE id = 3;
                 UPDATE playlists SET rules = '{\"v\":1}' WHERE id = 4;
                 INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES
                   (1, 'b', 1, 5), (1, 'a', 0, 5), (2, 'c', 0, 5);
                 INSERT INTO track_tags (track_id, tag, position, source) VALUES
                   ('a', 'rock', 0, 'manual'), ('b', 'rock', 1, 'manual'), ('b', 'live', 0, 'manual');
                 INSERT INTO plays (track_id, title, started_at, seconds_played, completed) VALUES
                   ('a', 'A', 100, 10, 1), ('a', 'A', 300, 10, 1), ('b', 'B', 200, 10, 0);
                 INSERT INTO skips (track_id, title, started_at, seconds_played, duration_sec) VALUES ('b', 'B', 250, 3, 100);",
            )
            .unwrap();
        database
    }

    #[test]
    fn reads_the_lists_as_the_phone_does() {
        let database = made();
        let read = lists(&database).unwrap();
        // Most recently touched first: played (used_at) counting over changed (updated_at).
        assert_eq!(read.iter().map(|l| l.id).collect::<Vec<_>>(), [2, 3, 1, 4]);
        let count = |id: i64| read.iter().find(|l| l.id == id).unwrap().track_count;
        assert_eq!((count(1), count(2), count(3), count(4)), (2, 1, 2, 0));
        assert!(read.iter().find(|l| l.id == 1).unwrap().favorites());
        assert_eq!(members(&database).unwrap()[&1], ["a", "b"]);
        assert_eq!(tagged(&database, " ROCK ").unwrap().len(), 2);
        assert_eq!(tags(&database).unwrap()["b"], ["live", "rock"]);
        assert_eq!(tag_counts(&database).unwrap(), [("rock".to_string(), 2), ("live".to_string(), 1)]);
        let stats = stats(&database).unwrap();
        assert_eq!((stats.plays["a"], stats.last_played["a"], stats.skips["b"]), (2, 300, 1));
        mark_played(&database, 4, 1000).unwrap();
        assert_eq!(lists(&database).unwrap()[0].id, 4);
        assert_eq!(setting(&database, "lists:order"), None);
        write_setting(&database, "lists:order", "name").unwrap();
        write_setting(&database, "lists:order", "songs").unwrap();
        assert_eq!(setting(&database, "lists:order").as_deref(), Some("songs"));
    }
}
