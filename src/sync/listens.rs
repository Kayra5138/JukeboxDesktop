//! This device's listening put into the change log (docs/sync-protocol.md §5.2: `play`, `skip`,
//! `tape.listen`), as the phone does it (src/lib/sync/store.ts, logListening): read from the
//! history itself, from the last row logged on (local keys `sync:logged:plays`, `…:skips`,
//! `…:tapes`), rather than told at each place a listen is written, so that the player, a backup
//! brought in and anything else that writes there are all caught. A listen already in the log,
//! by its kind, its song and the moment it began, is not logged twice: a backup restored writes
//! the same listens under new rows, and a listen that came from the phone is in the history too.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{Me, songs};

/// Each table read, its watermark's name, its kind, and how a row is read: the track, the
/// moment it began, and its value.
struct Watched {
    mark: &'static str,
    table: &'static str,
    kind: &'static str,
    sql: &'static str,
}

const WATCHED: [Watched; 3] = [
    Watched {
        mark: "sync:logged:plays",
        table: "plays",
        kind: "play",
        sql: "SELECT id, track_id, started_at, seconds_played, completed, source FROM plays WHERE id > ?1 ORDER BY id LIMIT 500",
    },
    Watched {
        mark: "sync:logged:skips",
        table: "skips",
        kind: "skip",
        sql: "SELECT id, track_id, started_at, seconds_played, 0, NULL FROM skips WHERE id > ?1 ORDER BY id LIMIT 500",
    },
    Watched {
        mark: "sync:logged:tapes",
        table: "tape_listens",
        kind: "tape.listen",
        sql: "SELECT id, track_id, started_at, seconds_played, 0, NULL FROM tape_listens WHERE id > ?1 ORDER BY id LIMIT 500",
    },
];

fn mark(db: &Connection, key: &str) -> rusqlite::Result<i64> {
    let said: Option<String> = db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(said.and_then(|said| said.parse().ok()).unwrap_or(0))
}

fn set_mark(db: &Connection, key: &str, at: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, at.to_string()],
    )?;
    Ok(())
}

/// Whether a listen of [kind] of [sid] begun [at] is in the log already.
fn logged(db: &Connection, kind: &str, sid: &str, at: i64) -> rusqlite::Result<bool> {
    Ok(db
        .query_row(
            "SELECT 1 FROM sync_log WHERE kind = ?1 AND key = ?2 AND json_extract(value, '$.at') = ?3 LIMIT 1",
            params![kind, sid, at],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The listening written here since it was last looked at, logged by [me]; how many entries.
pub fn log_listening(db: &Connection, me: &Me) -> rusqlite::Result<usize> {
    let mut count = 0;
    for watched in &WATCHED {
        loop {
            let from = mark(db, watched.mark)?;
            type Row = (i64, String, i64, f64, bool, Option<String>);
            let rows: Vec<Row> = db
                .prepare(watched.sql)?
                .query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let Some(last) = rows.last().map(|row| row.0) else { break };
            let work = crate::db::work(db)?;
            for (_, track, at, heard, done, source) in rows {
                let sid = songs::sid_of(&work, me, &track)?;
                if logged(&work, watched.kind, &sid, at)? {
                    continue;
                }
                let ms = (heard * 1000.).round() as i64;
                let value = match watched.kind {
                    "play" => {
                        let mut value = json!({"at": at, "heard": ms, "done": done, "from": "desktop"});
                        if let Some(source) = source {
                            value["source"] = Value::from(source);
                        }
                        value
                    }
                    "skip" => json!({"at": at, "after": ms}),
                    _ => json!({"at": at, "heard": ms}),
                };
                me.log(&work, watched.kind, &sid, value)?;
                count += 1;
            }
            set_mark(&work, watched.mark, last)?;
            work.commit()?;
        }
    }
    // And the words found here: looked at as often as the listening, by its own mark.
    count += log_lyrics(db, me)?;
    // And the covers lookups found here.
    count += log_found_covers(db, me)?;
    Ok(count)
}

/// The local key under which the words last looked at were fetched (`sync:logged:lyrics`).
const LYRICS_MARK: &str = "sync:logged:lyrics";

/// The words found or chosen here since last looked at (by when they were fetched), logged as
/// `cache.lyrics`: those a lookup found and those somebody chose, not those read from a song's own
/// file or a .lrc beside it, which the other device reads from its own (the phone's logLyrics).
/// Nothing is logged that is what the latest held entry already says. How many entries.
pub fn log_lyrics(db: &Connection, me: &Me) -> rusqlite::Result<usize> {
    let mut count = 0;
    loop {
        let from = mark(db, LYRICS_MARK)?;
        type Row = (String, Option<String>, Option<String>, Option<String>, i64);
        let rows: Vec<Row> = db
            .prepare(
                "SELECT track_id, plain, synced, source, fetched_at FROM track_lyrics
                 WHERE fetched_at > ?1 AND (plain IS NOT NULL OR synced IS NOT NULL) AND COALESCE(source, 'lookup') IN ('lookup', 'manual')
                 ORDER BY fetched_at LIMIT 500",
            )?
            .query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(last) = rows.last().map(|row| row.4) else { break };
        let work = crate::db::work(db)?;
        for (track, plain, synced, source, _) in rows {
            let sid = songs::sid_of(&work, me, &track)?;
            let mut now = json!({"source": source.unwrap_or_else(|| "lookup".into())});
            if let Some(synced) = synced {
                now["synced"] = Value::from(synced);
            }
            if let Some(plain) = plain {
                now["plain"] = Value::from(plain);
            }
            if super::log::latest(&work, "cache.lyrics", &sid, None)?.map(|entry| entry.v) == Some(now.clone()) {
                continue;
            }
            me.log(&work, "cache.lyrics", &sid, now)?;
            count += 1;
        }
        set_mark(&work, LYRICS_MARK, last)?;
        work.commit()?;
    }
    Ok(count)
}

/// The local key under which the covers lookups found were last looked at (by when the song was
/// looked up).
const COVERS_MARK: &str = "sync:logged:foundCovers";

/// The covers lookups found here since last looked at (the phone's cover for a song
/// never reached the computer, found by a lookup and kept by the phone alone), logged as
/// `cache.lookup` `sid/cover` with the picture's hash, the picture travelling as a chosen one's
/// does: every song wearing a picture of the app's own in its row, edited or not (an edited
/// song's looked-up cover went nowhere: The Emptiness Machine), but for one that went already as
/// a chosen cover (`song.cover` of the same picture). The first time, every one there is.
/// Nothing is logged that is what the latest held entry already says. How many entries.
pub fn log_found_covers(db: &Connection, me: &Me) -> rusqlite::Result<usize> {
    let mut count = 0;
    loop {
        let from = mark(db, COVERS_MARK)?;
        let rows: Vec<(String, String, i64)> = db
            .prepare(
                "SELECT track_id, artwork_url, fetched_at FROM track_metadata
                 WHERE fetched_at > ?1 AND artwork_url LIKE 'file://%' AND cover_removed_at IS NULL
                 ORDER BY fetched_at LIMIT 500",
            )?
            .query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(last) = rows.last().map(|row| row.2) else { break };
        let work = crate::db::work(db)?;
        for (track, uri, _) in rows {
            count += usize::from(note_found_cover_in(&work, me, &track, &uri)?);
        }
        set_mark(&work, COVERS_MARK, last)?;
        work.commit()?;
    }
    // And the covers given to songs (a record's cover search, a record's cover spread to its bare
    // songs), as the phone logs them: for a song with no edit, no cover taken off and no picture
    // of its own in its row, by when each was given.
    loop {
        let from = mark(db, SHARED_MARK)?;
        let rows: Vec<(String, String, i64)> = db
            .prepare(
                "SELECT s.track_id, s.artwork_url, s.shared_at FROM shared_covers s
                 LEFT JOIN track_metadata m ON m.track_id = s.track_id
                 WHERE s.shared_at > ?1 AND s.artwork_url LIKE 'file://%'
                   AND (m.track_id IS NULL OR (m.cover_removed_at IS NULL
                        AND (m.artwork_url IS NULL OR m.artwork_url NOT LIKE 'file://%')))
                 ORDER BY s.shared_at LIMIT 500",
            )?
            .query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(last) = rows.last().map(|row| row.2) else { break };
        let work = crate::db::work(db)?;
        for (track, uri, _) in rows {
            count += usize::from(note_found_cover_in(&work, me, &track, &uri)?);
        }
        set_mark(&work, SHARED_MARK, last)?;
        work.commit()?;
    }
    count += log_download_sleeves(db, me, &crate::youtube::store::artworks())?;
    Ok(count)
}

/// What each download's sleeve was when it was last said, by song (DOWNLOADS_MARK).
const DOWNLOADS_MARK: &str = "sync:logged:downloadSleeves";

/// The sleeves the computer's own downloads kept ([sleeves], by song: DownloadStore.artwork, the
/// phone's the same of its own), said as covers found (§5.2 `cache.lookup` `sid/cover`:
/// songs downloaded here wore their cover here and none on the phone). For a song whose row
/// has no cover of the app's own and none taken off; once, and again only where it changed.
pub fn log_download_sleeves(db: &Connection, me: &Me, sleeves: &HashMap<String, std::path::PathBuf>) -> rusqlite::Result<usize> {
    let said: Option<String> = db.query_row("SELECT value FROM settings WHERE key = ?1", [DOWNLOADS_MARK], |r| r.get(0)).optional()?;
    let mut said: HashMap<String, String> = said.and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default();
    let mut count = 0;
    let work = crate::db::work(db)?;
    let mut ids: Vec<&String> = sleeves.keys().collect();
    ids.sort();
    for track in ids {
        let Some(uri) = url::Url::from_file_path(&sleeves[track]).ok().map(String::from) else { continue };
        if said.get(track) == Some(&uri) {
            continue;
        }
        let own: Option<(Option<String>, Option<i64>)> = work
            .query_row("SELECT artwork_url, cover_removed_at FROM track_metadata WHERE track_id = ?1", [track], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let wears_own = own.as_ref().is_some_and(|(url, removed)| removed.is_some() || url.as_deref().is_some_and(|url| url.starts_with("file://")));
        // One wearing its own is passed over, not marked: should that be taken off, the sleeve is
        // said then.
        if !wears_own {
            count += usize::from(note_found_cover_in(&work, me, track, &uri)?);
            said.insert(track.clone(), uri);
        }
    }
    work.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![DOWNLOADS_MARK, serde_json::to_string(&said).unwrap_or_default()],
    )?;
    work.commit()?;
    Ok(count)
}

/// The same for the covers given to songs, by when each was given.
const SHARED_MARK: &str = "sync:logged:sharedCovers";

/// The cover at [uri] found for [track] by a lookup, logged unless the latest entry says it
/// already; whether it was.
pub fn note_found_cover_in(db: &Connection, me: &Me, track: &str, uri: &str) -> rusqlite::Result<bool> {
    let Some(hash) = super::files::hash_of_picture(&me.artwork, uri) else { return Ok(false) };
    let sid = songs::sid_of(db, me, track)?;
    // The song's sids: one of them may be an alias of the other, joined since.
    let mut sids: Vec<String> = db.prepare("SELECT sid FROM sync_songs WHERE track_id = ?1")?.query_map([track], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    sids.push(sid.clone());
    let aliases: Vec<String> = db
        .prepare("SELECT key FROM sync_log WHERE kind = 'song.alias' AND json_extract(value, '$.to') IN (SELECT value FROM json_each(?1))")?
        .query_map([serde_json::to_string(&sids).unwrap_or_default()], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    sids.extend(aliases);
    // Nothing logged that the latest chosen or found cover of the song says already, under any
    // of its sids (as the phone checks).
    for one in &sids {
        if super::log::latest(db, "song.cover", one, None)?.is_some_and(|entry| entry.v["hash"] == hash.as_str())
            || super::log::latest(db, "cache.lookup", &format!("{one}/cover"), None)?.is_some_and(|entry| entry.v["hash"] == hash.as_str())
        {
            return Ok(false);
        }
    }
    let key = format!("{sid}/cover");
    let now = json!({"hash": hash});
    me.log(db, "cache.lookup", &key, now)?;
    Ok(true)
}

/// The words just kept from the other device are its own, already in the log: the mark raised
/// past them, so that they are not read again as this device's.
pub fn raise_lyrics_mark(db: &Connection) -> rusqlite::Result<()> {
    let last: Option<i64> = db.query_row("SELECT MAX(fetched_at) FROM track_lyrics", [], |r| r.get(0))?;
    let last = last.unwrap_or(0);
    if last > mark(db, LYRICS_MARK)? {
        set_mark(db, LYRICS_MARK, last)?;
    }
    Ok(())
}

/// Whether there is listening not yet looked at: a cheap question, asked often while connected.
pub fn unlogged(db: &Connection) -> rusqlite::Result<bool> {
    for watched in &WATCHED {
        let last: Option<i64> = db.query_row(&format!("SELECT MAX(id) FROM {}", watched.table), [], |r| r.get(0))?;
        if last.unwrap_or(0) > mark(db, watched.mark)? {
            return Ok(true);
        }
    }
    let words: Option<i64> = db.query_row("SELECT MAX(fetched_at) FROM track_lyrics", [], |r| r.get(0))?;
    Ok(words.unwrap_or(0) > mark(db, LYRICS_MARK)?)
}

/// The listening just written from the phone's is the phone's, already in the log: the
/// watermarks raised past it, so that it is not read again as this device's own. Called after
/// [log_listening] has taken everything of this device's before it.
pub fn raise_marks(db: &Connection) -> rusqlite::Result<()> {
    for watched in &WATCHED {
        let last: Option<i64> = db.query_row(&format!("SELECT MAX(id) FROM {}", watched.table), [], |r| r.get(0))?;
        let last = last.unwrap_or(0);
        if last > mark(db, watched.mark)? {
            set_mark(db, watched.mark, last)?;
        }
    }
    Ok(())
}
