//! The first meeting (docs/sync-protocol.md §6): before the first exchange, this device's present
//! state turned into entries once, in the order plays, lists, edits, tapes, settings, each kind
//! through the same function that logs it when it changes (listens, lists, edits, the tapes'
//! places and marks, the settings), so that a seeded entry is the one a change would have made.
//! Once per database: a mark in `sync_ids` (kind `seeded`, this device's id) written in the same
//! transaction, so that meeting again never seeds twice, and a database brought back from a
//! backup made before (which has no mark) is seeded again.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{Me, edits, lists, listens, log};

/// Whether this device's state has been seeded into the log already.
pub fn seeded(db: &Connection, me: &Me) -> rusqlite::Result<bool> {
    Ok(lists::local_of(db, "seeded", &me.id)?.is_some())
}

/// Seeds the present state once; how many entries it made (none where it was seeded before).
pub fn once(db: &Connection, me: &Me, tape_places: &std::path::Path) -> rusqlite::Result<usize> {
    if seeded(db, me)? {
        return Ok(0);
    }
    let before = log::vector(db)?.get(&me.id).copied().unwrap_or(0);
    super::as_me(me, || -> rusqlite::Result<()> {
        let work = crate::db::work(db)?;
        // Plays, skips and tape listens: everything the history holds, from its first row.
        listens::log_listening(&work, me)?;
        // Lists, and Favorites as hearts.
        let ids: Vec<(i64, Option<String>)> =
            work.prepare("SELECT id, kind FROM playlists ORDER BY id")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (id, kind) in ids {
            if kind.as_deref() == Some("favorites") {
                for track in crate::lists::write::list_track_ids(&work, id)? {
                    lists::fav_changed(&work, &track, true);
                }
            } else {
                lists::list_changed(&work, id);
            }
        }
        // Edits: each song's own fields and cover, its own tags, what is set aside.
        let edited: Vec<String> =
            work.prepare("SELECT track_id FROM track_metadata WHERE status = 'manual' ORDER BY track_id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for track in &edited {
            edits::after(&work, track, Some(None));
        }
        let tagged: Vec<String> = work
            .prepare("SELECT DISTINCT track_id FROM track_tags WHERE source = 'manual' ORDER BY track_id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        edits::tags_after(&work, &tagged, Some(vec![Default::default(); tagged.len()]));
        let trims: Vec<String> = work.prepare("SELECT track_id FROM song_trims ORDER BY track_id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for track in &trims {
            edits::trimmed(&work, track, crate::trim::kept(&work, track)?);
        }
        let aside: Vec<(String, String)> =
            work.prepare("SELECT kind, key FROM set_aside ORDER BY kind, key")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (kind, key) in aside {
            super::aside_changed(&work, &kind, &key, true);
        }
        // Tapes: where each was left, its marks, the shows followed.
        let mut places: Vec<(String, crate::tapes::places::TapePlace)> =
            crate::tapes::places::with_file(tape_places, |kept| kept.all().iter().map(|(id, place)| (id.clone(), *place)).collect());
        places.sort_by_key(|(_, place)| place.at);
        for (track, place) in places {
            super::note_song(&work, "tape.place", &track, None, json!({"p": place.position_ms, "d": place.duration_ms, "u": place.at, "f": place.finished}));
        }
        let marks: Vec<i64> = work.prepare("SELECT id FROM tape_marks ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for mark in marks {
            lists::mark_changed(&work, mark);
        }
        // The shows followed, as a follow made here is logged (the phone's logTapes).
        let shows: Vec<String> = work
            .prepare("SELECT feed_url FROM podcasts ORDER BY subscribed_at")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for feed in shows {
            lists::follow_changed(&work, &feed);
        }
        // Settings that travel.
        let settings: Vec<(String, String)> =
            work.prepare("SELECT key, value FROM settings ORDER BY key")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (key, value) in settings {
            if super::apply::travels(&work, &key) {
                super::note(&work, "setting", &key, Value::from(value));
            }
        }
        work.execute(
            "INSERT OR REPLACE INTO sync_ids (kind, gid, local) VALUES ('seeded', ?1, ?2)",
            params![me.id, crate::library::now_ms().to_string()],
        )?;
        work.commit()
    })?;
    let after: Option<i64> = db.query_row("SELECT seq FROM sync_seen WHERE device = ?1", [&me.id], |r| r.get(0)).optional()?;
    Ok((after.unwrap_or(0) - before) as usize)
}
