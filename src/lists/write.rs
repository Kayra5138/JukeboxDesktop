//! The lists changed as the phone changes them (src/lib/db/playlists.ts, playlists/members.ts
//! and playlists/recent.ts in the Android repo): made, renamed, pinned, copied and deleted; songs
//! put in, taken out, put back and moved within; Favorites made where there is none; a smart
//! list's rules, a list following a tag, a list's cover, and the lists' own order. Each the
//! phone's statements to the column, so that the phone reading the shared database sees the
//! same lists: the same positions, nought upwards with no gaps, Favorites newest first, the same
//! `updated_at` and `used_at`. The test runs the phone's own steps over made-up lists and holds
//! the tables to what the phone's code left after each (data/list-edits.json).

use rusqlite::{Connection, OptionalExtension, params};

/// How many lists the picker remembers having put something in: past it, the tab's own order is
/// as good (KEPT).
const KEPT: usize = 30;

/// A new list of chosen songs under [name], made at [at] (createPlaylist); answers its id.
pub fn create_list(database: &Connection, name: &str, at: i64) -> rusqlite::Result<i64> {
    database.execute(
        "INSERT INTO playlists (name, created_at, updated_at, tag) VALUES (?, ?, ?, ?)",
        params![name.trim(), at, at, None::<String>],
    )?;
    let id = database.last_insert_rowid();
    crate::sync::lists::list_changed(database, id);
    Ok(id)
}

/// A list following [tag], whose members are the tag's answer and never written down
/// (createPlaylist with a tag).
pub fn create_tag_list(database: &Connection, name: &str, tag: &str, at: i64) -> rusqlite::Result<i64> {
    database.execute(
        "INSERT INTO playlists (name, created_at, updated_at, tag) VALUES (?, ?, ?, ?)",
        params![name.trim(), at, at, tag],
    )?;
    let id = database.last_insert_rowid();
    crate::sync::lists::list_changed(database, id);
    Ok(id)
}

/// A smart list of [rules] under [name] (createSmartList).
pub fn create_smart_list(database: &Connection, name: &str, rules: &str, at: i64) -> rusqlite::Result<i64> {
    database.execute(
        "INSERT INTO playlists (name, created_at, updated_at, kind, rules) VALUES (?, ?, ?, 'smart', ?)",
        params![name.trim(), at, at, rules],
    )?;
    let id = database.last_insert_rowid();
    crate::sync::lists::list_changed(database, id);
    Ok(id)
}

/// Smart list [id] given new [rules]; a list of any other kind is left as it is (setSmartRules).
pub fn set_smart_rules(database: &Connection, id: i64, rules: &str, at: i64) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET rules = ?, updated_at = ? WHERE id = ? AND kind = 'smart'", params![rules, at, id])?;
    crate::sync::lists::list_changed(database, id);
    Ok(())
}

/// List [id]'s cover pinned to song [track], or let go back to its first four (setPlaylistCover).
/// A picture chosen goes as it does: the two are alternatives. Not counted as touching the list,
/// whose `updated_at` orders the tab by work on what is in it.
pub fn set_list_cover(database: &Connection, id: i64, track: Option<&str>) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET cover_track_id = ?, cover_uri = NULL WHERE id = ?", params![track, id])?;
    crate::sync::lists::list_changed(database, id);
    Ok(())
}

/// A picture chosen for list [id], where it is kept (a `file://` address), or none to go back to
/// its songs' (setPlaylistImage).
pub fn set_list_picture(database: &Connection, id: i64, uri: Option<&str>) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET cover_uri = ?, cover_track_id = NULL WHERE id = ?", params![uri, id])?;
    crate::sync::lists::list_changed(database, id);
    Ok(())
}

/// An order of somebody's own: [ids] in the order they are to stand, each given its place, in one
/// change (setListPositions).
pub fn set_list_positions(database: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    let work = crate::db::work(database)?;
    for (at, id) in ids.iter().enumerate() {
        work.execute("UPDATE playlists SET position = ? WHERE id = ?", params![at as i64, id])?;
    }
    work.commit()
}

/// List [id] called [name] from [at] on (renamePlaylist).
pub fn rename_list(database: &Connection, id: i64, name: &str, at: i64) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET name = ?, updated_at = ? WHERE id = ?", params![name.trim(), at, id])?;
    crate::sync::lists::list_changed(database, id);
    Ok(())
}

/// The kind list [id] is, none for an ordinary one or one that is not there.
fn kind_of(database: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    Ok(database.query_row("SELECT kind FROM playlists WHERE id = ?", [id], |row| row.get(0)).optional()?.flatten())
}

/// List [id] and everything in it gone, in one change or none, and no longer set aside
/// (deletePlaylist). Favorites is never deleted, whoever asks: the heart has to have somewhere
/// to put a song.
pub fn delete_list(database: &Connection, id: i64) -> rusqlite::Result<()> {
    if kind_of(database, id)?.as_deref() == Some("favorites") {
        return Ok(());
    }
    let work = crate::db::work(database)?;
    // Gone from the paired devices too (src/sync).
    crate::sync::lists::list_gone(&work, id);
    work.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?", [id])?;
    work.execute("DELETE FROM playlists WHERE id = ?", [id])?;
    work.execute("DELETE FROM set_aside WHERE kind = 'list' AND key = ?", [id.to_string()])?;
    work.commit()
}

/// Favorites' id, none before it has been made (favoritesId).
pub fn favorites_id(database: &Connection) -> rusqlite::Result<Option<i64>> {
    database.query_row("SELECT id FROM playlists WHERE kind = 'favorites' ORDER BY id LIMIT 1", [], |row| row.get(0)).optional()
}

/// Favorites, made under [name] where there is none yet, pinned from the start at nought; its id
/// either way (ensureFavorites).
pub fn ensure_favorites(database: &Connection, name: &str, at: i64) -> rusqlite::Result<i64> {
    if let Some(had) = favorites_id(database)? {
        return Ok(had);
    }
    database.execute(
        "INSERT INTO playlists (name, created_at, updated_at, kind, pinned_at) VALUES (?, ?, ?, 'favorites', 0)",
        params![name.trim(), at, at],
    )?;
    Ok(database.last_insert_rowid())
}

/// List [id] pinned to the head of the tab after those pinned before it, or taken off there
/// (setPinned).
pub fn set_pinned(database: &Connection, id: i64, pinned: bool, at: i64) -> rusqlite::Result<()> {
    database.execute("UPDATE playlists SET pinned_at = ? WHERE id = ?", params![pinned.then_some(at), id])?;
    crate::sync::lists::list_changed(database, id);
    Ok(())
}

/// A copy of list [id] under [name] (copyPlaylist): a smart list's rules, a followed tag, or the
/// songs of a list of chosen ones in their order; Favorites' copy is a list like any other. Its
/// id, none where there was no list.
pub fn copy_list(database: &Connection, id: i64, name: &str, at: i64) -> rusqlite::Result<Option<i64>> {
    let from: Option<(Option<String>, Option<String>, Option<String>)> = database
        .query_row("SELECT kind, rules, tag FROM playlists WHERE id = ?", [id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    let Some((kind, rules, tag)) = from else { return Ok(None) };
    if kind.as_deref() == Some("smart") {
        return create_smart_list(database, name, rules.as_deref().unwrap_or(""), at).map(Some);
    }
    if let Some(tag) = tag.filter(|tag| !tag.is_empty()) {
        return create_tag_list(database, name, &tag, at).map(Some);
    }
    let copy = create_list(database, name, at)?;
    add_to_list(database, copy, &list_track_ids(database, id)?, at)?;
    Ok(Some(copy))
}

/// A new list of [track_ids], each once, in the order given (playlistOf); its id.
pub fn list_of(database: &Connection, name: &str, track_ids: &[String], at: i64) -> rusqlite::Result<i64> {
    let id = create_list(database, name, at)?;
    let mut seen = std::collections::HashSet::new();
    let once: Vec<String> = track_ids.iter().filter(|track| seen.insert(track.as_str())).cloned().collect();
    add_to_list(database, id, &once, at)?;
    Ok(id)
}

/// Whether [track] is in list [id] (inPlaylist).
pub fn in_list(database: &Connection, id: i64, track: &str) -> rusqlite::Result<bool> {
    Ok(database
        .query_row("SELECT 1 FROM playlist_tracks WHERE playlist_id = ? AND track_id = ?", params![id, track], |_| Ok(()))
        .optional()?
        .is_some())
}

/// List [id]'s songs in its order (playlistTrackIds).
pub fn list_track_ids(database: &Connection, id: i64) -> rusqlite::Result<Vec<String>> {
    let mut query = database.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ? ORDER BY position")?;
    let rows = query.query_map([id], |row| row.get(0))?;
    rows.collect()
}

/// [track_ids] put at the end of list [id], those it holds already skipped; Favorites' at its
/// top, newest first, several at once keeping their order there (addToPlaylist). How many were
/// new, which is what is said: an album half added last week reports the half it added.
pub fn add_to_list(database: &Connection, id: i64, track_ids: &[String], at: i64) -> rusqlite::Result<usize> {
    if track_ids.is_empty() {
        return Ok(0);
    }
    let favorites = kind_of(database, id)?.as_deref() == Some("favorites");
    let work = crate::db::work(database)?;
    let next: Option<i64> = work.query_row(
        if favorites {
            "SELECT MIN(position) - 1 FROM playlist_tracks WHERE playlist_id = ?"
        } else {
            "SELECT MAX(position) + 1 FROM playlist_tracks WHERE playlist_id = ?"
        },
        [id],
        |row| row.get(0),
    )?;
    let mut position = next.unwrap_or(0);
    let mut added = 0;
    // Taken from the end where each goes above the last.
    let ordered: Vec<&String> = if favorites { track_ids.iter().rev().collect() } else { track_ids.iter().collect() };
    for track in ordered {
        // One there already is neither a failure nor a second copy: where it was put is where it belongs.
        let changed = work.execute(
            "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (?, ?, ?, ?)",
            params![id, track, position, at],
        )?;
        if changed > 0 {
            added += 1;
            position += if favorites { -1 } else { 1 };
            if favorites {
                crate::sync::lists::fav_changed(&work, track, true);
            }
        }
    }
    if added > 0 {
        // Back to nought upwards, as positions are kept everywhere else.
        if favorites {
            renumber(&work, id)?;
        }
        work.execute("UPDATE playlists SET updated_at = ?, used_at = ? WHERE id = ?", params![at, at, id])?;
        crate::sync::lists::list_changed(&work, id);
    }
    work.commit()?;
    Ok(added)
}

/// Where a song was in a list and since when, to be put back (ListPlace).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ListPlace {
    pub position: i64,
    pub added_at: i64,
}

/// [track] taken out of list [id], the gap it leaves closed at once (a reorder writes positions
/// back as nought upwards, and a stale gap would make the two disagree); where it was, none
/// where it was not in it (removeFromPlaylist). The list counts as changed either way.
pub fn remove_from_list(database: &Connection, id: i64, track: &str, at: i64) -> rusqlite::Result<Option<ListPlace>> {
    let work = crate::db::work(database)?;
    let place = work
        .query_row(
            "SELECT position, added_at FROM playlist_tracks WHERE playlist_id = ? AND track_id = ?",
            params![id, track],
            |row| Ok(ListPlace { position: row.get(0)?, added_at: row.get(1)? }),
        )
        .optional()?;
    work.execute("DELETE FROM playlist_tracks WHERE playlist_id = ? AND track_id = ?", params![id, track])?;
    renumber(&work, id)?;
    work.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![at, id])?;
    changed_songs(&work, id, track, false)?;
    work.commit()?;
    Ok(place)
}

/// [track] put back in list [id] where it was and with the date it was first put in, whatever
/// else has changed since left as it is; nothing where the list has gone or holds it again
/// (putBackInPlaylist). The Undo offered after a song is taken out (notice::offer_undo).
pub fn put_back(database: &Connection, id: i64, track: &str, place: ListPlace, at: i64) -> rusqlite::Result<()> {
    let work = crate::db::work(database)?;
    let there = work.query_row("SELECT 1 FROM playlists WHERE id = ?", [id], |_| Ok(())).optional()?.is_some();
    if !there || in_list(&work, id, track)? {
        return Ok(());
    }
    work.execute(
        "UPDATE playlist_tracks SET position = position + 1 WHERE playlist_id = ? AND position >= ?",
        params![id, place.position],
    )?;
    work.execute(
        "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (?, ?, ?, ?)",
        params![id, track, place.position, place.added_at],
    )?;
    renumber(&work, id)?;
    work.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![at, id])?;
    changed_songs(&work, id, track, true)?;
    work.commit()
}

/// [moved] put on the row [target] holds in list [id], what is between shifting towards where it
/// came from (reorderPlaylist). By id rather than by row: the rows shown are only the members the
/// library has, so a row is not a position in the list; and the whole list written again rather
/// than the range between patched.
pub fn reorder(database: &Connection, id: i64, moved: &str, target: &str, at: i64) -> rusqlite::Result<()> {
    let work = crate::db::work(database)?;
    let Some(order) = move_onto(&list_track_ids(&work, id)?, moved, target) else { return Ok(()) };
    write_positions(&work, id, &order)?;
    work.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![at, id])?;
    crate::sync::lists::list_changed(&work, id);
    work.commit()
}

/// List [id]'s songs changed by [track] going in ([on]) or out: a heart given or taken away
/// where it is Favorites, the list's songs otherwise, logged for the paired devices (src/sync).
fn changed_songs(database: &Connection, id: i64, track: &str, on: bool) -> rusqlite::Result<()> {
    if kind_of(database, id)?.as_deref() == Some("favorites") {
        crate::sync::lists::fav_changed(database, track, on);
    } else {
        crate::sync::lists::list_changed(database, id);
    }
    Ok(())
}

/// List [id] holding exactly [tracks], in that order: those it holds and [tracks] does not
/// taken out, the rest put in from [at], everything numbered from nought (the sync making a
/// list's songs as another device has them, src/sync/lists.rs).
pub fn set_members(database: &Connection, id: i64, tracks: &[String], at: i64) -> rusqlite::Result<()> {
    let work = crate::db::work(database)?;
    let order = serde_json::to_string(tracks).unwrap_or_default();
    work.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ? AND track_id NOT IN (SELECT value FROM json_each(?))",
        params![id, order],
    )?;
    for (position, track) in tracks.iter().enumerate() {
        work.execute(
            "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (?, ?, ?, ?)",
            params![id, track, position as i64, at],
        )?;
    }
    write_positions(&work, id, tracks)?;
    work.execute("UPDATE playlists SET updated_at = ? WHERE id = ?", params![at, id])?;
    crate::sync::lists::list_changed(&work, id);
    work.commit()
}

/// The order after [moved] is dragged onto the row holding [target]: it takes the target's
/// place, the target shifting towards where it came from, the members not on show keeping their
/// places among the rest; none where there is nothing to do (moveOnto).
pub fn move_onto(ids: &[String], moved: &str, target: &str) -> Option<Vec<String>> {
    let from = ids.iter().position(|id| id == moved)?;
    let to = ids.iter().position(|id| id == target)?;
    if from == to {
        return None;
    }
    let mut order = ids.to_vec();
    let taken = order.remove(from);
    order.insert(to, taken);
    Some(order)
}

/// Positions written again as nought upwards in the order held (renumber).
/// Takes songs whose files are gone out of every list they were in (dropFromEveryList), each
/// list numbered from nought again without a gap, and a list wearing one's cover left without.
pub fn drop_from_every_list(database: &Connection, track_ids: &[String]) -> rusqlite::Result<()> {
    if track_ids.is_empty() {
        return Ok(());
    }
    // The ids as one value rather than one each, which past some thirty thousand SQLite would not take.
    let ids = serde_json::to_string(track_ids).unwrap_or_default();
    let touched: Vec<i64> = {
        let mut query = database.prepare("SELECT DISTINCT playlist_id FROM playlist_tracks WHERE track_id IN (SELECT value FROM json_each(?))")?;
        let rows = query.query_map([&ids], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    database.execute("DELETE FROM playlist_tracks WHERE track_id IN (SELECT value FROM json_each(?))", [&ids])?;
    for id in touched {
        renumber(database, id)?;
    }
    database.execute("UPDATE playlists SET cover_track_id = NULL WHERE cover_track_id IN (SELECT value FROM json_each(?))", [&ids])?;
    Ok(())
}

fn renumber(database: &Connection, id: i64) -> rusqlite::Result<()> {
    let ids = list_track_ids(database, id)?;
    write_positions(database, id, &ids)
}

/// Each of [ids] given its place in that order, in one statement (write).
fn write_positions(database: &Connection, id: i64, ids: &[String]) -> rusqlite::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let order = serde_json::to_string(ids).unwrap_or_default();
    database.execute(
        "UPDATE playlist_tracks
         SET position = (SELECT CAST(key AS INTEGER) FROM json_each(?) WHERE value = playlist_tracks.track_id)
         WHERE playlist_id = ? AND track_id IN (SELECT value FROM json_each(?))",
        params![order, id, order],
    )?;
    Ok(())
}

/// The lists last put into, most recent first, as the setting `lists:recent` keeps them; anything
/// unreadable as none (recentFrom).
pub fn recent_from(words: Option<&str>) -> Vec<i64> {
    let Ok(serde_json::Value::Array(kept)) = serde_json::from_str::<serde_json::Value>(words.unwrap_or("[]")) else {
        return Vec::new();
    };
    // Whole numbers only, as JavaScript's Number.isInteger: 6 and 6.0 alike, not 5.5 or "4".
    kept.iter()
        .filter_map(|id| id.as_i64().or_else(|| id.as_f64().filter(|f| f.is_finite() && f.fract() == 0.).map(|f| f as i64)))
        .collect()
}

/// [recent] with [id] put first, as the one just used (usedNow).
pub fn used_now(recent: &[i64], id: i64) -> Vec<i64> {
    std::iter::once(id).chain(recent.iter().copied().filter(|&one| one != id)).take(KEPT).collect()
}

/// [lists] in the order of [recent], those never used after them as they came (byRecent).
pub fn by_recent<T>(lists: &[T], recent: &[i64], id: impl Fn(&T) -> i64) -> Vec<T>
where
    T: Clone,
{
    let rank = |list: &T| recent.iter().position(|&one| one == id(list)).unwrap_or(usize::MAX);
    let mut ordered = lists.to_vec();
    ordered.sort_by_key(|list| rank(list));
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/list-edits.json")).unwrap()
    }

    /// JavaScript's Math.round of a time, as the phone rounds each before it writes it.
    fn at(value: &Value) -> i64 {
        (value.as_f64().unwrap() + 0.5).floor() as i64
    }

    fn ids(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
    }

    /// The tables as the phone's test wrote them down, read the same way here.
    fn tables(database: &Connection) -> Value {
        let lists: Vec<Value> = database
            .prepare("SELECT id, name, created_at, updated_at, used_at, cover_track_id, cover_uri, tag, kind, rules, pinned_at, position FROM playlists ORDER BY id")
            .unwrap()
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?, "name": row.get::<_, String>(1)?, "created_at": row.get::<_, i64>(2)?,
                    "updated_at": row.get::<_, i64>(3)?, "used_at": row.get::<_, Option<i64>>(4)?,
                    "cover_track_id": row.get::<_, Option<String>>(5)?, "cover_uri": row.get::<_, Option<String>>(6)?,
                    "tag": row.get::<_, Option<String>>(7)?, "kind": row.get::<_, Option<String>>(8)?,
                    "rules": row.get::<_, Option<String>>(9)?, "pinned_at": row.get::<_, Option<i64>>(10)?,
                    "position": row.get::<_, Option<i64>>(11)?,
                }))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let members: Vec<Value> = database
            .prepare("SELECT playlist_id, track_id, position, added_at FROM playlist_tracks ORDER BY playlist_id, position")
            .unwrap()
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "playlist_id": row.get::<_, i64>(0)?, "track_id": row.get::<_, String>(1)?,
                    "position": row.get::<_, i64>(2)?, "added_at": row.get::<_, i64>(3)?,
                }))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let aside: Vec<Value> = database
            .prepare("SELECT key FROM set_aside WHERE kind = 'list' ORDER BY key")
            .unwrap()
            .query_map([], |row| Ok(Value::String(row.get(0)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        serde_json::json!({ "lists": lists, "members": members, "aside": aside })
    }

    /// Every step the phone took, taken here on the phone's schema, leaves the tables as the
    /// phone's left them and answers as the phone answered.
    #[test]
    fn changes_the_lists_as_the_phone_does() {
        let database = Connection::open_in_memory().unwrap();
        crate::db::migrate(&database).unwrap();
        let data = data();
        for (at_step, step) in data["steps"].as_array().unwrap().iter().enumerate() {
            let op = step["op"].as_str().unwrap();
            let args = step["args"].as_array().unwrap();
            let id = || args[0].as_i64().unwrap();
            let answer: Value = match op {
                "create" => create_list(&database, args[0].as_str().unwrap(), at(&args[1])).unwrap().into(),
                "ensureFavorites" => ensure_favorites(&database, args[0].as_str().unwrap(), at(&args[1])).unwrap().into(),
                "add" => add_to_list(&database, id(), &ids(&args[1]), at(&args[2])).unwrap().into(),
                "remove" => remove_from_list(&database, id(), args[1].as_str().unwrap(), at(&args[2]))
                    .unwrap()
                    .map_or(Value::Null, |place| serde_json::json!({ "position": place.position, "addedAt": place.added_at })),
                "putBack" => {
                    let place = ListPlace { position: args[2]["position"].as_i64().unwrap(), added_at: args[2]["addedAt"].as_i64().unwrap() };
                    put_back(&database, id(), args[1].as_str().unwrap(), place, at(&args[3])).unwrap();
                    Value::Null
                }
                "reorder" => {
                    reorder(&database, id(), args[1].as_str().unwrap(), args[2].as_str().unwrap(), at(&args[3])).unwrap();
                    Value::Null
                }
                "rename" => {
                    rename_list(&database, id(), args[1].as_str().unwrap(), at(&args[2])).unwrap();
                    Value::Null
                }
                "pin" => {
                    set_pinned(&database, id(), args[1].as_bool().unwrap(), at(&args[2])).unwrap();
                    Value::Null
                }
                "played" => {
                    super::super::store::mark_played(&database, id(), at(&args[1])).unwrap();
                    Value::Null
                }
                "copy" => copy_list(&database, id(), args[1].as_str().unwrap(), at(&args[2])).unwrap().map_or(Value::Null, Value::from),
                "listOf" => list_of(&database, args[0].as_str().unwrap(), &ids(&args[1]), at(&args[2])).unwrap().into(),
                "delete" => {
                    // What the phone's test set aside before deleting, set aside here too.
                    if at_step > 0 && database.query_row("SELECT COUNT(*) FROM set_aside", [], |row| row.get::<_, i64>(0)).unwrap() == 0 {
                        database
                            .execute("INSERT INTO set_aside (kind, key, added_at) VALUES ('list', ?, 1), ('list', '77', 1)", [id().to_string()])
                            .unwrap();
                    }
                    delete_list(&database, id()).unwrap();
                    Value::Null
                }
                "createSmart" => create_smart_list(&database, args[0].as_str().unwrap(), args[1].as_str().unwrap(), at(&args[2])).unwrap().into(),
                "setRules" => {
                    set_smart_rules(&database, id(), args[1].as_str().unwrap(), at(&args[2])).unwrap();
                    Value::Null
                }
                "createTag" => create_tag_list(&database, args[0].as_str().unwrap(), args[1].as_str().unwrap(), at(&args[2])).unwrap().into(),
                "cover" => {
                    set_list_cover(&database, id(), args[1].as_str()).unwrap();
                    Value::Null
                }
                "image" => {
                    set_list_picture(&database, id(), args[1].as_str()).unwrap();
                    Value::Null
                }
                "positions" => {
                    let ids: Vec<i64> = serde_json::from_value(args[0].clone()).unwrap();
                    set_list_positions(&database, &ids).unwrap();
                    Value::Null
                }
                other => panic!("no step {other}"),
            };
            assert_eq!(answer, step["answer"], "step {at_step} ({op}) answers");
            let had = tables(&database);
            for part in ["lists", "members", "aside"] {
                assert_eq!(had[part], step[part], "step {at_step} ({op}): {part}");
            }
        }
        for held in data["held"].as_array().unwrap() {
            let id = held["id"].as_i64().unwrap();
            for pair in held["holds"].as_array().unwrap() {
                assert_eq!(in_list(&database, id, pair[0].as_str().unwrap()).unwrap(), pair[1].as_bool().unwrap());
            }
        }
    }

    /// The picker's lists in the order last put into, read from its setting as the phone reads
    /// it; and a drag's order, as the phone works it out.
    #[test]
    fn orders_as_the_phone_does() {
        let data = data();
        let recent = &data["recent"];
        for pair in recent["read"].as_array().unwrap() {
            let read: Vec<i64> = serde_json::from_value(pair[1].clone()).unwrap();
            assert_eq!(recent_from(pair[0].as_str()), read, "{}", pair[0]);
        }
        for case in recent["used"].as_array().unwrap() {
            let had: Vec<i64> = serde_json::from_value(case[0].clone()).unwrap();
            let now: Vec<i64> = serde_json::from_value(case[2].clone()).unwrap();
            assert_eq!(used_now(&had, case[1].as_i64().unwrap()), now);
        }
        for case in recent["ordered"].as_array().unwrap() {
            let kept: Vec<i64> = serde_json::from_value(case[0].clone()).unwrap();
            let ordered: Vec<i64> = serde_json::from_value(case[1].clone()).unwrap();
            assert_eq!(by_recent(&[1, 2, 3, 4, 5], &kept, |&id| id), ordered);
        }
        for case in data["moves"].as_array().unwrap() {
            let after = (!case[3].is_null()).then(|| ids(&case[3]));
            assert_eq!(move_onto(&ids(&case[0]), case[1].as_str().unwrap(), case[2].as_str().unwrap()), after);
        }
    }
}
