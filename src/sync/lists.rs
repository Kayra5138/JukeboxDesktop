//! Lists, favourites and tapes' marks between devices (docs/sync-protocol.md §5.2): things whose
//! local ids are numbers counted on each device, named between them by a UUIDv4 of their own
//! (`sync_ids`). A list travels as two latest-wins entries, `list` (what it is) and `list.items`
//! (its songs, the whole order); Favorites is no list between devices but a heart on each song
//! (`song.fav`), so that two hearts given on two devices both stay. Logged from the lists' own
//! building blocks (lists::write), made real through them.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::log::{self, Entry};
use super::{Me, files, songs};
use crate::lists::write;

/// The shared id of local thing [local] of [kind] (`list`, `mark`), none where it has none.
pub fn gid_of(db: &Connection, kind: &str, local: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT gid FROM sync_ids WHERE kind = ?1 AND local = ?2", params![kind, local], |row| row.get(0)).optional()
}

/// The local thing shared id [gid] of [kind] is, none where it is nothing here yet.
pub fn local_of(db: &Connection, kind: &str, gid: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT local FROM sync_ids WHERE kind = ?1 AND gid = ?2", params![kind, gid], |row| row.get(0)).optional()
}

pub fn bind(db: &Connection, kind: &str, gid: &str, local: &str) -> rusqlite::Result<()> {
    db.execute("INSERT OR REPLACE INTO sync_ids (kind, gid, local) VALUES (?1, ?2, ?3)", params![kind, gid, local])?;
    Ok(())
}

fn unbind(db: &Connection, kind: &str, gid: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM sync_ids WHERE kind = ?1 AND gid = ?2", params![kind, gid])?;
    Ok(())
}

thread_local! {
    /// Lists joined to one of this device's own in the batch being applied: their songs, when they
    /// come, are put together with those the local list had (see [join_list]).
    static JOINED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
}

/// A batch begins: nothing joined in it yet.
pub fn batch_begins() {
    JOINED.with(|joined| joined.borrow_mut().clear());
}

/// Whether anything was logged under shared id [gid] by a device other than [me]: it is shared.
fn shared_elsewhere(db: &Connection, me: Option<&Me>, kinds: &[&str], gid: &str) -> rusqlite::Result<bool> {
    let Some(me) = me else { return Ok(true) };
    for kind in kinds {
        let other: Option<i64> = db
            .query_row("SELECT 1 FROM sync_log WHERE kind = ?1 AND key = ?2 AND device != ?3 LIMIT 1", params![kind, gid, me.id], |r| r.get(0))
            .optional()?;
        if other.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A thing of [kind] that arrived under shared id [gid] unknown here, joined to local [local]
/// where that is not yet shared: its own shared id, if it had one, logged gone (the other device
/// made a copy of it, which this deletes) and let go. The phone's joinKnown: both devices seeded
/// their own lists under their own ids at their first meeting, and each made the other's again,
/// every list twice.
fn join(db: &Connection, here: &super::apply::Here, kind: &str, kinds: &[&str], gid: &str, local: i64) -> rusqlite::Result<bool> {
    let local = local.to_string();
    let own = gid_of(db, kind, &local)?;
    if let Some(own) = &own {
        if shared_elsewhere(db, here.me.as_ref(), kinds, own)? {
            return Ok(false);
        }
        if let Some(me) = &here.me {
            for each in kinds {
                me.log(db, each, own, Value::Null)?;
            }
        }
        unbind(db, kind, own)?;
    }
    bind(db, kind, gid, &local)?;
    Ok(true)
}

/// A list arrived under [gid], unknown here: joined to a list of this device's of the same name,
/// kind and tag that is not yet shared, if there is one. Its id.
fn join_list(db: &Connection, here: &super::apply::Here, gid: &str, name: &str, smart: bool, tag: Option<&str>) -> rusqlite::Result<Option<i64>> {
    let candidates: Vec<i64> = db
        .prepare(
            "SELECT id FROM playlists WHERE name = ?1 AND (COALESCE(kind, '') = 'smart') = ?2
             AND COALESCE(kind, '') != 'favorites' AND COALESCE(tag, '') = ?3 ORDER BY id",
        )?
        .query_map(params![name, smart, tag.unwrap_or("")], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in candidates {
        if join(db, here, "list", &["list", "list.items"], gid, id)? {
            JOINED.with(|joined| joined.borrow_mut().insert(gid.to_string()));
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// [local]'s shared id, made now where it has none.
fn gid_made(db: &Connection, kind: &str, local: &str) -> rusqlite::Result<String> {
    if let Some(gid) = gid_of(db, kind, local)? {
        return Ok(gid);
    }
    let gid = super::crypto::uuid();
    bind(db, kind, &gid, local)?;
    Ok(gid)
}

/// The fields of `list` this device knows; any other a value carries is kept as it is.
const LIST_FIELDS: [&str; 7] = ["name", "smart", "rule", "tag", "pinned", "cover_sid", "cover_hash"];

/// What list [id] is and its songs in order, as they travel; none for Favorites or a list that
/// is not there.
fn state_of(db: &Connection, me: &Me, id: i64) -> rusqlite::Result<Option<(Map<String, Value>, Vec<Value>)>> {
    type Row = (String, Option<String>, Option<String>, Option<String>, Option<i64>, Option<String>, Option<String>);
    let row: Option<Row> = db
        .query_row("SELECT name, kind, rules, tag, pinned_at, cover_track_id, cover_uri FROM playlists WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })
        .optional()?;
    let Some((name, kind, rules, tag, pinned, cover_track, cover_uri)) = row else { return Ok(None) };
    if kind.as_deref() == Some("favorites") {
        return Ok(None);
    }
    let mut what = Map::new();
    what.insert("name".into(), name.into());
    if kind.as_deref() == Some("smart") {
        what.insert("smart".into(), true.into());
        what.insert("rule".into(), rules.unwrap_or_default().into());
    }
    if let Some(tag) = tag.filter(|tag| !tag.is_empty()) {
        what.insert("tag".into(), tag.into());
    }
    if pinned.is_some() {
        what.insert("pinned".into(), true.into());
    }
    if let Some(track) = cover_track {
        what.insert("cover_sid".into(), songs::sid_of(db, me, &track)?.into());
    }
    if let Some(hash) = cover_uri.as_deref().and_then(|uri| files::hash_of_picture(&me.artwork, uri)) {
        what.insert("cover_hash".into(), hash.into());
    }
    let mut items = Vec::new();
    for track in write::list_track_ids(db, id)? {
        items.push(Value::from(songs::sid_of(db, me, &track)?));
    }
    Ok(Some((what, items)))
}

/// List [id] changed here (lists::write): what it is and its songs logged, each only where it
/// differs from the latest held, the fields of `list` this device does not know carried on.
pub fn list_changed(db: &Connection, id: i64) {
    let Some(me) = super::recording() else { return };
    let logged = (|| -> rusqlite::Result<()> {
        let Some((mut what, items)) = state_of(db, &me, id)? else { return Ok(()) };
        let gid = gid_made(db, "list", &id.to_string())?;
        let held = log::latest(db, "list", &gid, None)?.map(|entry| entry.v);
        if let Some(Value::Object(held)) = &held {
            for (field, value) in held {
                if !LIST_FIELDS.contains(&field.as_str()) {
                    what.insert(field.clone(), value.clone());
                }
            }
        }
        let what = Value::Object(what);
        if held.as_ref() != Some(&what) {
            me.log(db, "list", &gid, what)?;
        }
        let held_items = log::latest(db, "list.items", &gid, None)?.map(|entry| entry.v);
        let items = Value::Array(kept_unknown(db, &me, items, held_items.as_ref())?);
        if held_items != Some(items.clone()) {
            me.log(db, "list.items", &gid, items)?;
        }
        Ok(())
    })();
    if let Err(error) = logged {
        eprintln!("list {id} could not be logged for the sync: {error}");
    }
}

/// [items], the list's songs here, with every song of the latest held order that this device does
/// not have put back, each after the song it followed there: a list edited here must not drop the
/// songs only the other device has (the phone's rule).
fn kept_unknown(db: &Connection, me: &Me, items: Vec<Value>, held: Option<&Value>) -> rusqlite::Result<Vec<Value>> {
    let Some(held) = held.and_then(Value::as_array) else { return Ok(items) };
    let mut out = items;
    let mut after: Option<Value> = None;
    for sid in held {
        let Some(name) = sid.as_str() else { continue };
        if out.contains(sid) {
            after = Some(sid.clone());
            continue;
        }
        if songs::track_of(db, &me.home, None, name)?.is_some() {
            // Here, and taken out of the list here: gone.
            continue;
        }
        let at = after.as_ref().and_then(|a| out.iter().position(|v| v == a)).map_or(0, |i| i + 1);
        out.insert(at, sid.clone());
        after = Some(sid.clone());
    }
    Ok(out)
}

/// List [id] about to be deleted here: gone on the paired devices too, its songs with it.
pub fn list_gone(db: &Connection, id: i64) {
    let Some(me) = super::recording() else { return };
    let logged = (|| -> rusqlite::Result<()> {
        let Some(gid) = gid_of(db, "list", &id.to_string())? else { return Ok(()) };
        me.log(db, "list", &gid, Value::Null)?;
        me.log(db, "list.items", &gid, Value::Null)?;
        unbind(db, "list", &gid)
    })();
    if let Err(error) = logged {
        eprintln!("list {id} could not be logged as gone for the sync: {error}");
    }
}

/// [track] hearted here or its heart taken away (Favorites' songs).
pub fn fav_changed(db: &Connection, track: &str, on: bool) {
    super::note_song(db, "song.fav", track, None, if on { Value::Bool(true) } else { Value::Null });
}

/// A received `list` made real: made, changed or deleted here through the lists' building
/// blocks. Favorites' own id is no list here.
pub fn apply_list(db: &Connection, here: &super::apply::Here, entry: &Entry) -> rusqlite::Result<super::apply::Applied> {
    use super::apply::Applied;
    if entry.key == "favorites" {
        return Ok(Applied::Done);
    }
    let at = entry.clock().ms;
    let local = local_of(db, "list", &entry.key)?.and_then(|local| local.parse::<i64>().ok());
    let Value::Object(what) = &entry.v else {
        if let Some(id) = local {
            write::delete_list(db, id)?;
            unbind(db, "list", &entry.key)?;
        }
        return Ok(Applied::Done);
    };
    let name = what.get("name").and_then(Value::as_str).unwrap_or("");
    let smart = what.get("smart").and_then(Value::as_bool).unwrap_or(false);
    let rule = what.get("rule").and_then(Value::as_str).unwrap_or("");
    let tag = what.get("tag").and_then(Value::as_str).filter(|tag| !tag.is_empty());
    let id = match local {
        Some(id) => {
            write::rename_list(db, id, name, at)?;
            if smart {
                write::set_smart_rules(db, id, rule, at)?;
            }
            db.execute("UPDATE playlists SET tag = ?1 WHERE id = ?2", params![tag, id])?;
            id
        }
        None if let Some(id) = join_list(db, here, &entry.key, name, smart, tag)? => {
            write::rename_list(db, id, name, at)?;
            id
        }
        None => {
            let id = if smart {
                write::create_smart_list(db, name, rule, at)?
            } else if let Some(tag) = tag {
                write::create_tag_list(db, name, tag, at)?
            } else {
                write::create_list(db, name, at)?
            };
            bind(db, "list", &entry.key, &id.to_string())?;
            id
        }
    };
    let pinned = what.get("pinned").and_then(Value::as_bool).unwrap_or(false);
    let was_pinned: bool = db.query_row("SELECT pinned_at IS NOT NULL FROM playlists WHERE id = ?1", [id], |r| r.get(0))?;
    if pinned != was_pinned {
        write::set_pinned(db, id, pinned, at)?;
    }
    let mut waits = false;
    if let Some(sid) = what.get("cover_sid").and_then(Value::as_str) {
        match songs::track_of(db, &here.home, here.me.as_ref(), sid)? {
            Some(track) => write::set_list_cover(db, id, Some(&track))?,
            None => waits = true,
        }
    } else if let Some(hash) = what.get("cover_hash").and_then(Value::as_str) {
        match files::picture_uri(&here.artwork, hash) {
            Some(uri) => write::set_list_picture(db, id, Some(&uri))?,
            None => waits = true,
        }
    } else {
        write::set_list_cover(db, id, None)?;
    }
    // A list whose songs arrived before it: they can be put in it now.
    for items in log::waiting(db)?.into_iter().filter(|e| e.k == "list.items" && e.key == entry.key) {
        if apply_items(db, here, &items)? == Applied::Done {
            log::set_applied(db, &items)?;
        }
    }
    Ok(if waits { Applied::Waits } else { Applied::Done })
}

/// A received `list.items` made real: the list holds exactly those of its songs known here, in
/// that order. Waits while the list is not here, or while some of its songs are not known yet
/// (made real again once they are).
pub fn apply_items(db: &Connection, here: &super::apply::Here, entry: &Entry) -> rusqlite::Result<super::apply::Applied> {
    use super::apply::Applied;
    if entry.key == "favorites" || entry.v.is_null() {
        return Ok(Applied::Done);
    }
    let Some(id) = local_of(db, "list", &entry.key)?.and_then(|local| local.parse::<i64>().ok()) else { return Ok(Applied::Waits) };
    let mut tracks = Vec::new();
    let mut unknown = false;
    for sid in entry.v.as_array().into_iter().flatten().filter_map(Value::as_str) {
        match songs::track_of(db, &here.home, here.me.as_ref(), sid)? {
            Some(track) if !tracks.contains(&track) => tracks.push(track),
            Some(_) => {}
            None => unknown = true,
        }
    }
    // A list just joined to one of this device's: the songs that one had kept too, after these,
    // and the whole sent back, so that neither device loses a song added on it alone.
    if JOINED.with(|joined| joined.borrow_mut().remove(&entry.key)) {
        let had = write::list_track_ids(db, id)?;
        let sent = tracks.clone();
        for track in had {
            if !tracks.contains(&track) {
                tracks.push(track);
            }
        }
        if tracks != sent
            && let Some(me) = &here.me
        {
            let mut sids = Vec::new();
            for track in &tracks {
                sids.push(Value::from(songs::sid_of(db, me, track)?));
            }
            let all = kept_unknown(db, me, sids, Some(&entry.v))?;
            me.log(db, "list.items", &entry.key, Value::Array(all))?;
        }
    }
    write::set_members(db, id, &tracks, entry.clock().ms)?;
    Ok(if unknown { Applied::Waits } else { Applied::Done })
}

/// A received heart made real: [entry]'s song in Favorites (made where there is none) or out.
pub fn apply_fav(db: &Connection, here: &super::apply::Here, entry: &Entry) -> rusqlite::Result<super::apply::Applied> {
    use super::apply::Applied;
    let Some(track) = songs::track_of(db, &here.home, here.me.as_ref(), &entry.key)? else { return Ok(Applied::Waits) };
    let at = entry.clock().ms;
    if entry.v.as_bool() == Some(true) {
        let favorites = write::ensure_favorites(db, "Favorites", at)?;
        write::add_to_list(db, favorites, &[track], at)?;
    } else if let Some(favorites) = write::favorites_id(db)? {
        write::remove_from_list(db, favorites, &track, at)?;
    }
    Ok(Applied::Done)
}

/// A mark made, its note changed or the mark taken away here (tapes::marks): logged under its
/// shared id, made the first time.
pub fn mark_changed(db: &Connection, id: i64) {
    let Some(me) = super::recording() else { return };
    let logged = (|| -> rusqlite::Result<()> {
        let row: Option<(String, f64, Option<String>)> = db
            .query_row("SELECT track_id, position_sec, note FROM tape_marks WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let local = id.to_string();
        match row {
            Some((track, at, note)) => {
                let gid = gid_made(db, "mark", &local)?;
                let sid = songs::sid_of(db, &me, &track)?;
                me.log(db, "tape.mark", &gid, json!({"sid": sid, "at": (at * 1000.).round() as i64, "note": note.unwrap_or_default()}))?;
            }
            None => {
                if let Some(gid) = gid_of(db, "mark", &local)? {
                    me.log(db, "tape.mark", &gid, Value::Null)?;
                    unbind(db, "mark", &gid)?;
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = logged {
        eprintln!("mark {id} could not be logged for the sync: {error}");
    }
}

/// A show followed here, changed or let go (podcasts::store), logged as the phone logs one
/// (logTapes, `tape.follow`): its name, how many episodes ahead are fetched, its folder and when
/// it was followed, its author and picture where it has them, and what else the latest held entry
/// carries kept as it is; null once it is no longer followed. Not logged again where the latest
/// held entry says the same.
pub fn follow_changed(db: &Connection, feed: &str) {
    if super::recording().is_none() {
        return;
    }
    let logged = (|| -> rusqlite::Result<()> {
        let Some(me) = super::recording() else { return Ok(()) };
        type Row = (String, Option<String>, Option<String>, i64, i64, Option<String>);
        let row: Option<Row> = db
            .query_row(
                "SELECT title, author, image, subscribed_at, next_count, folder FROM podcasts WHERE feed_url = ?1",
                [feed],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let held = log::latest(db, "tape.follow", feed, None)?.map(|entry| entry.v);
        let now = match row {
            None if held.as_ref().is_none_or(Value::is_null) => return Ok(()),
            None => Value::Null,
            Some((title, author, image, since, next, folder)) => {
                let mut now = Map::new();
                if let Some(Value::Object(held)) = &held {
                    for (field, value) in held {
                        if !FOLLOW_FIELDS.contains(&field.as_str()) {
                            now.insert(field.clone(), value.clone());
                        }
                    }
                }
                now.insert("folder".into(), json!(folder.unwrap_or_else(|| title.clone())));
                now.insert("title".into(), json!(title));
                now.insert("next".into(), json!(next));
                now.insert("subscribed_at".into(), json!(since));
                if let Some(author) = author.filter(|a| !a.is_empty()) {
                    now.insert("author".into(), json!(author));
                }
                if let Some(image) = image.filter(|i| !i.is_empty()) {
                    now.insert("image".into(), json!(image));
                }
                Value::Object(now)
            }
        };
        if held.as_ref() != Some(&now) {
            me.log(db, "tape.follow", feed, now)?;
        }
        Ok(())
    })();
    if let Err(error) = logged {
        eprintln!("show {feed} could not be logged for the sync: {error}");
    }
}

/// The fields of `tape.follow` this device writes: any other is the other device's, kept.
const FOLLOW_FIELDS: [&str; 6] = ["title", "next", "folder", "subscribed_at", "author", "image"];

/// A received mark made real through the marks' building blocks.
pub fn apply_mark(db: &Connection, here: &super::apply::Here, entry: &Entry) -> rusqlite::Result<super::apply::Applied> {
    use super::apply::Applied;
    use crate::tapes::marks;
    let local = local_of(db, "mark", &entry.key)?.and_then(|local| local.parse::<i64>().ok());
    if entry.v.is_null() {
        if let Some(id) = local {
            marks::remove(db, id)?;
            unbind(db, "mark", &entry.key)?;
        }
        return Ok(Applied::Done);
    }
    let Some(track) = songs::track_of(db, &here.home, here.me.as_ref(), entry.v["sid"].as_str().unwrap_or(""))? else {
        return Ok(Applied::Waits);
    };
    let note = entry.v["note"].as_str();
    let seconds = entry.v["at"].as_f64().unwrap_or(0.) / 1000.;
    match local {
        Some(id) => {
            db.execute("UPDATE tape_marks SET track_id = ?1, position_sec = ?2 WHERE id = ?3", params![track, seconds.max(0.), id])?;
            marks::set_note(db, id, note)?;
        }
        None => {
            // The same mark made here, not yet shared: joined (the phone's joinKnown), else made.
            let alike: Vec<i64> = db
                .prepare("SELECT id FROM tape_marks WHERE track_id = ?1 AND COALESCE(note, '') = ?2 AND abs(position_sec - ?3) <= 1 ORDER BY id")?
                .query_map(params![track, note.unwrap_or(""), seconds], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut joined = None;
            for id in alike {
                if join(db, here, "mark", &["tape.mark"], &entry.key, id)? {
                    joined = Some(id);
                    break;
                }
            }
            match joined {
                Some(id) => {
                    db.execute("UPDATE tape_marks SET position_sec = ?1 WHERE id = ?2", params![seconds.max(0.), id])?;
                }
                None => {
                    let id = marks::add(db, &track, seconds, note, entry.clock().ms)?;
                    bind(db, "mark", &entry.key, &id.to_string())?;
                }
            }
        }
    }
    Ok(Applied::Done)
}
