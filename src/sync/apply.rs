//! What a received entry means here (docs/sync-protocol.md §4, §5.2): its song found among the
//! local ones by its sid (songs.rs), and the change made through the same building blocks the
//! app makes it with (lists::write, details::store, tapes::marks, tapes::places, the settings
//! table), quietly, so that nothing made real is logged again as this device's own. An entry
//! whose song is not known here yet, or whose picture has not come, waits (`applied = 0`) and is
//! made real again once it can be (`retry`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use super::log::{self, Entry};
use super::{Me, files, lists, songs};
use crate::details::store;

/// Which setting keys travel (data/sync-settings.json, the phone's file, the one copy): each
/// `shared`, `local` or the name of a group (`theme`, `language`, `playing`), which travels
/// unless this device keeps it apart.
struct Sharing {
    groups: Vec<String>,
    keys: HashMap<String, String>,
}

static SETTINGS: LazyLock<Sharing> = LazyLock::new(|| {
    let file: Value = serde_json::from_str(include_str!("../../data/sync-settings.json")).expect("data/sync-settings.json reads");
    Sharing {
        groups: serde_json::from_value(file["groups"].clone()).expect("its groups are names"),
        keys: serde_json::from_value(file["keys"].clone()).expect("its keys are key: shared|local|group"),
    }
});

/// The local key a device keeps its groups apart under: a JSON list of their names (§5.2,
/// "Setting groups").
pub const APART: &str = "sync:apart";

/// The groups of settings, in the file's order.
pub fn groups() -> &'static [String] {
    &SETTINGS.groups
}

/// The group setting [key] is of, none for one always shared or never.
pub fn group_of(key: &str) -> Option<&'static str> {
    SETTINGS.keys.get(key).map(String::as_str).filter(|said| SETTINGS.groups.iter().any(|group| group == said))
}

/// The keys of [group].
pub fn keys_in(group: &str) -> Vec<&'static str> {
    SETTINGS.keys.iter().filter(|(_, said)| *said == group).map(|(key, _)| key.as_str()).collect()
}

/// Whether the setting [key] can travel between paired devices: always, or with its group; a
/// key not listed is local.
pub fn is_shared(key: &str) -> bool {
    SETTINGS.keys.get(key).is_some_and(|said| said != "local")
}

/// The groups this device keeps apart.
pub fn apart(db: &Connection) -> Vec<String> {
    let said: Option<String> =
        db.query_row("SELECT value FROM settings WHERE key = ?1", [APART], |row| row.get(0)).optional().ok().flatten();
    said.and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default()
}

/// Whether the setting [key] travels now: always shared, or of a group not kept apart here.
pub fn travels(db: &Connection, key: &str) -> bool {
    match SETTINGS.keys.get(key).map(String::as_str) {
        Some("shared") => true,
        Some("local") | None => false,
        Some(group) => !apart(db).iter().any(|kept| kept == group),
    }
}

/// What came of an entry.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Applied {
    /// Made real, or an older entry that changes nothing.
    Done,
    /// Kept to be made real later: its song is not known here yet, its list not made, its
    /// picture not come.
    Waits,
}

/// Where what is applied goes: the home folder `track_files`' folders are written from, the
/// artwork folder pictures are kept in, the file where the tapes were left; and who notes an
/// alias found while matching (none in a test that logs nothing).
pub struct Here {
    pub home: PathBuf,
    pub artwork: PathBuf,
    pub tape_places: PathBuf,
    pub me: Option<Me>,
}

impl Here {
    /// The app's own places.
    pub fn of_the_app(home: PathBuf, me: Option<Me>) -> Here {
        Here { home, artwork: crate::places::artwork(), tape_places: crate::places::tape_places(), me }
    }
}

/// A song's name, artist, file name and length as the plays table keeps them: its file's, or
/// for a song with no file, what its `song.about` says.
fn named(db: &Connection, track: &str, sid: &str) -> rusqlite::Result<(String, Option<String>, Option<String>, f64)> {
    let file = db
        .query_row("SELECT title, artist, filename, duration_sec FROM track_files WHERE track_id = ?1", [track], |r| {
            Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?;
    if let Some(file) = file {
        return Ok(file);
    }
    let about = log::latest(db, "song.about", &songs::followed(db, sid)?, None)?.map(|entry| entry.v).unwrap_or_default();
    Ok((
        about["title"].as_str().unwrap_or("").to_string(),
        about["artist"].as_str().map(str::to_string),
        None,
        about["dur_s"].as_f64().unwrap_or(0.),
    ))
}

/// Whether song [sid] has a file on the other device, as its `song.about` says (a size): one
/// that can still come here, unlike a song known only from a history.
fn has_file_there(db: &Connection, sid: &str) -> rusqlite::Result<bool> {
    Ok(log::latest(db, "song.about", &songs::followed(db, sid)?, None)?.is_some_and(|entry| entry.v["size"].as_i64().is_some()))
}

fn seconds(value: &Value, field: &str) -> f64 {
    value[field].as_f64().unwrap_or(0.) / 1000.
}

/// Whether the listen of [track] begun at [at] is in [table] already (the phone's rule: the same
/// song, begun at the same moment): a backup brought in before pairing holds the same listens.
fn heard_already(db: &Connection, table: &str, track: &str, at: i64, title: &str) -> rusqlite::Result<bool> {
    // By the song, or by the moment and the name it is written down under (everyListen, as a
    // backup brought in counts one): the same listen kept here under another id, a song matched
    // since or a name for a song not here, is the same listen. By the id alone, the phone's whole
    // history came in a second time beside the one a backup had brought (212 hours
    // this year where the phone said 137).
    let by_name = table != "tape_listens" && !title.is_empty();
    let sql = if by_name {
        format!("SELECT 1 FROM {table} WHERE started_at = ?2 AND (track_id = ?1 OR lower(title) = lower(?3)) LIMIT 1")
    } else {
        format!("SELECT 1 FROM {table} WHERE track_id = ?1 AND started_at = ?2 AND ?3 = ?3 LIMIT 1")
    };
    Ok(db.query_row(&sql, params![track, at, title], |_| Ok(())).optional()?.is_some())
}

/// Makes [entry] real here, if its song is known. Called once it is kept in the log, inside
/// the batch's transaction, quietly (`take`).
pub fn apply(db: &Connection, here: &Here, entry: &Entry) -> rusqlite::Result<Applied> {
    let v = &entry.v;
    match entry.k.as_str() {
        "play" | "skip" | "tape.listen" => {
            // A play of a song not here goes into the history by its name; a skip or a tape
            // listen of one says nothing here and is let go (the phone's rule).
            let Some(track) = songs::heard_as(db, &here.home, here.me.as_ref(), &entry.key)? else { return Ok(Applied::Waits) };
            let table = match entry.k.as_str() {
                "play" => "plays",
                "skip" => "skips",
                _ => "tape_listens",
            };
            let at = v["at"].as_i64().unwrap_or(0);
            // A tape listen of a part that has a file on the other device waits for it: tapes
            // come over too (§8.1), and their listening is made real once the part is bound.
            if table == "tape_listens" && track.starts_with("absent:") && has_file_there(db, &entry.key)? {
                return Ok(Applied::Waits);
            }
            if table != "plays" && track.starts_with("absent:") {
                return Ok(Applied::Done);
            }
            let (title, artist, filename, duration) = named(db, &track, &entry.key)?;
            // A skip is early or not by what is played of the song (§5.4).
            let duration = crate::trim::Part::from(crate::trim::kept(db, &track)?.and_then(|trim| trim.within(duration))).length(duration);
            if heard_already(db, table, &track, at, &title)? {
                return Ok(Applied::Done);
            }
            match table {
                // `source` is the phone's for a listen brought in from another app; one heard in
                // Jukebox, on either device, has none.
                "plays" => db.execute(
                    "INSERT INTO plays (track_id, title, artist, filename, started_at, seconds_played, completed, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![track, title, artist, filename, at, seconds(v, "heard"), v["done"].as_bool().unwrap_or(false), v["source"].as_str()],
                )?,
                "skips" => db.execute(
                    "INSERT INTO skips (track_id, title, artist, started_at, seconds_played, duration_sec) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![track, title, artist, at, seconds(v, "after"), duration],
                )?,
                _ => db.execute(
                    "INSERT INTO tape_listens (track_id, started_at, seconds_played) VALUES (?1, ?2, ?3)",
                    params![track, at, seconds(v, "heard")],
                )?,
            };
            Ok(Applied::Done)
        }
        // Hints only, read where a sid is matched.
        "song.about" | "song.alias" => Ok(Applied::Done),
        // A cover a lookup found there (`sid/cover`): worn here as a cover given to the song,
        // where it has none of its own, a picture of the app's or one somebody took off. Other
        // looked-up answers are not made real yet.
        "cache.lookup" => {
            if !log::is_latest(db, entry)? {
                return Ok(Applied::Done);
            }
            let Some((track, "cover")) = keyed(db, here, &entry.key)? else { return Ok(Applied::Waits) };
            let Some(hash) = entry.v["hash"].as_str() else { return Ok(Applied::Done) };
            let Some(uri) = files::picture_uri(&here.artwork, hash) else { return Ok(Applied::Waits) };
            let own = store::read(db, &track)?.is_some_and(|row| row.cover_removed_at.is_some() || row.artwork_url.as_deref().is_some_and(|url| url.starts_with("file://")));
            if !own {
                db.execute(
                    "INSERT INTO shared_covers (track_id, artwork_url, shared_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(track_id) DO UPDATE SET artwork_url = excluded.artwork_url, shared_at = excluded.shared_at",
                    params![track, uri, crate::details::now_ms()],
                )?;
            }
            Ok(Applied::Done)
        }
        _ => {
            if !log::is_latest(db, entry)? {
                return Ok(Applied::Done);
            }
            latest_row(db, here, entry)
        }
    }
}

/// The track a latest-wins entry keyed `<sid>` or `<sid>/<rest>` is about, and the rest.
fn keyed<'a>(db: &Connection, here: &Here, key: &'a str) -> rusqlite::Result<Option<(String, &'a str)>> {
    let (sid, rest) = key.split_once('/').unwrap_or((key, ""));
    Ok(songs::track_of(db, &here.home, here.me.as_ref(), sid)?.map(|track| (track, rest)))
}

/// A song's row of edits as it stands, to be changed: its own where it has one, else a new one
/// of somebody's holding what the row there was kept of its cover (manualEntry).
fn edit_row(db: &Connection, track: &str) -> rusqlite::Result<store::Row> {
    let kept = store::read(db, track)?;
    Ok(match kept {
        Some(row) if row.manual() => row,
        kept => store::Row {
            track_id: track.to_string(),
            status: "manual".into(),
            source: Some("manual".into()),
            genre: kept.as_ref().and_then(|k| k.genre.clone()),
            artwork_url: kept.as_ref().and_then(|k| k.artwork_url.clone()),
            cover_removed_at: kept.as_ref().and_then(|k| k.cover_removed_at),
            ..store::Row::default()
        },
    })
}

/// A number as a field holds one: a number, or the same written as words.
fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_f64().map(|f| f as i64)).or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

/// The row of a latest-wins kind, now that [entry] is its latest.
fn latest_row(db: &Connection, here: &Here, entry: &Entry) -> rusqlite::Result<Applied> {
    let v = &entry.v;
    let at = entry.clock().ms;
    match entry.k.as_str() {
        "setting" => {
            // Kept apart here: held, to be made real if the group is joined again.
            if travels(db, &entry.key) {
                write_setting(db, &entry.key, v)?;
            }
        }
        "aside" => {
            let Some((kind, key)) = entry.key.split_once('/') else { return Ok(Applied::Done) };
            let key = match kind {
                "track" => match songs::track_of(db, &here.home, here.me.as_ref(), key)? {
                    Some(track) => track,
                    None => return Ok(Applied::Waits),
                },
                "folder" => crate::upkeep::aside::folder_path(&songs::under_root(db, key)),
                "album" | "artist" | "tag" => key.to_string(),
                _ => return Ok(Applied::Done),
            };
            crate::upkeep::aside::set_aside(db, kind, &[key], !v.is_null(), at)?;
        }
        "song.tags" => {
            let Some((track, tag)) = keyed(db, here, &entry.key)? else { return Ok(Applied::Waits) };
            if v.is_null() {
                db.execute("DELETE FROM track_tags WHERE track_id = ?1 AND tag = ?2 AND source = 'manual'", params![track, tag])?;
            } else {
                db.execute(
                    "INSERT OR REPLACE INTO track_tags (track_id, tag, position, source) VALUES (?1, ?2, ?3, 'manual')",
                    params![track, tag, v["at"].as_i64().unwrap_or(0)],
                )?;
            }
            store::refresh_genres(db, std::slice::from_ref(&track))?;
        }
        "song.field" => {
            let Some((track, field)) = keyed(db, here, &entry.key)? else { return Ok(Applied::Waits) };
            let mut row = edit_row(db, &track)?;
            let text = v.as_str().map(str::to_string);
            match field {
                "title" => row.title = text,
                "artist" => row.artist = text,
                "album" => row.album = text,
                "albumArtist" => row.album_artist = text,
                "genre" => row.genre = text,
                "year" => row.year = whole(v),
                "track" => row.track_number = whole(v),
                "disc" => row.disc_number = whole(v),
                _ => return Ok(Applied::Done),
            }
            store::save(db, &row, at)?;
        }
        "song.cover" => {
            let Some((track, _)) = keyed(db, here, &entry.key)? else { return Ok(Applied::Waits) };
            let mut row = edit_row(db, &track)?;
            match v["hash"].as_str() {
                Some(hash) => {
                    let Some(uri) = files::picture_uri(&here.artwork, hash) else { return Ok(Applied::Waits) };
                    row.artwork_url = Some(uri);
                    row.cover_removed_at = None;
                }
                // No cover of somebody's: back to the song's own.
                None => {
                    row.artwork_url = None;
                    row.cover_removed_at = None;
                }
            }
            store::save(db, &row, at)?;
        }
        "song.fav" => return lists::apply_fav(db, here, entry),
        "list" => return lists::apply_list(db, here, entry),
        "list.items" => return lists::apply_items(db, here, entry),
        "tape.mark" => return lists::apply_mark(db, here, entry),
        "tape.place" => {
            let Some(track) = songs::track_of(db, &here.home, here.me.as_ref(), &entry.key)? else { return Ok(Applied::Waits) };
            let long = |field: &str| v[field].as_f64().map_or(0, |n| n as i64);
            let place = (!v.is_null()).then(|| crate::tapes::places::TapePlace {
                position_ms: long("p"),
                duration_ms: long("d"),
                at: long("u"),
                finished: v["f"].as_bool().unwrap_or(false),
            });
            crate::tapes::places::with_file(&here.tape_places, |places| {
                // A place later than what was received stays: it is logged too, and wins there.
                if place.is_none() || places.get(&track).is_none_or(|mine| place.is_some_and(|got| got.at >= mine.at)) {
                    places.put(&track, place);
                }
            });
        }
        "tape.follow" => {
            if v.is_null() {
                // Let go of there: its episodes as last seen go with it, and what it was fetching
                // by itself and has not begun (the phone's applyTapes, as unfollow does here).
                let folder: Option<String> = db
                    .query_row("SELECT COALESCE(folder, title) FROM podcasts WHERE feed_url = ?1", [&entry.key], |r| r.get(0))
                    .optional()?;
                if let Some(folder) = folder {
                    crate::podcasts::refresh::drop_waiting(&folder);
                }
                db.execute("DELETE FROM podcasts WHERE feed_url = ?1", [&entry.key])?;
                db.execute("DELETE FROM podcast_episodes WHERE feed_url = ?1", [&entry.key])?;
            } else {
                let title = v["title"].as_str().unwrap_or("");
                db.execute(
                    "INSERT INTO podcasts (feed_url, title, author, image, summary, subscribed_at, next_count, folder)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(feed_url) DO UPDATE SET title = excluded.title, author = COALESCE(excluded.author, author),
                       image = COALESCE(excluded.image, image), summary = COALESCE(excluded.summary, summary),
                       next_count = excluded.next_count, folder = excluded.folder",
                    params![
                        entry.key,
                        title,
                        v["author"].as_str(),
                        v["image"].as_str(),
                        v["summary"].as_str(),
                        v["subscribed_at"].as_i64().unwrap_or(at),
                        v["next"].as_i64().unwrap_or(3),
                        v["folder"].as_str().unwrap_or(title),
                    ],
                )?;
            }
        }
        "cache.lyrics" => {
            let Some(track) = songs::track_of(db, &here.home, here.me.as_ref(), &entry.key)? else { return Ok(Applied::Waits) };
            // Never over words read from the song's own file or a .lrc beside it, which are this
            // device's (the phone's applyLyrics).
            let own: Option<Option<String>> =
                db.query_row("SELECT source FROM track_lyrics WHERE track_id = ?1", [&track], |r| r.get(0)).optional()?;
            if matches!(own.flatten().as_deref(), Some("file" | "lrc")) {
                return Ok(Applied::Done);
            }
            if v.is_null() {
                db.execute("DELETE FROM track_lyrics WHERE track_id = ?1", [&track])?;
            } else {
                let source = if v["source"].as_str() == Some("manual") { "manual" } else { "lookup" };
                db.execute(
                    "INSERT INTO track_lyrics (track_id, plain, synced, fetched_at, source) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(track_id) DO UPDATE SET plain = excluded.plain, synced = excluded.synced,
                       fetched_at = excluded.fetched_at, source = excluded.source, unreachable_at = NULL",
                    params![track, v["plain"].as_str(), v["synced"].as_str(), at, source],
                )?;
            }
            // Translations made of the words that were there are of other words now.
            db.execute("DELETE FROM lyric_translations WHERE track_id = ?1", [&track])?;
        }
        // Where the song starts and stops being played (§5.4), kept as it was said: whether it
        // holds for the file here is asked where it is played.
        "song.trim" => {
            let Some(track) = songs::track_of(db, &here.home, here.me.as_ref(), &entry.key)? else { return Ok(Applied::Waits) };
            crate::trim::write(db, &track, crate::trim::Trim::read(v))?;
        }
        // A kind of a later version, kept as it is for the version that knows it to make real.
        _ => return Ok(Applied::Waits),
    }
    Ok(Applied::Done)
}

/// A setting received written as it is kept: text as it is, anything else as its JSON; a
/// tombstone takes it away.
fn write_setting(db: &Connection, key: &str, value: &Value) -> rusqlite::Result<()> {
    match value {
        Value::Null => db.execute("DELETE FROM settings WHERE key = ?1", [key])?,
        value => {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
            db.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, text],
            )?
        }
    };
    Ok(())
}

/// Group [group] shared again on this device (Settings › Sync, §5.2 "Joining again"): the
/// latest entry held for each of its keys made real; a key with none held has this device's own
/// value logged, so that the other device takes it. The keys whose values changed.
pub fn rejoined(db: &Connection, group: &str) -> rusqlite::Result<Vec<String>> {
    let mut changed = Vec::new();
    let me = super::recording();
    for key in keys_in(group) {
        match log::latest(db, "setting", key, None)? {
            Some(entry) => {
                let had: Option<String> = db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
                let text = entry.v.as_str().map_or_else(|| (!entry.v.is_null()).then(|| entry.v.to_string()), |s| Some(s.to_string()));
                if had != text {
                    write_setting(db, key, &entry.v)?;
                    changed.push(key.to_string());
                }
            }
            None => {
                let own: Option<String> = db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
                if let (Some(own), Some(me)) = (own, &me) {
                    me.log(db, "setting", key, Value::from(own))?;
                }
            }
        }
    }
    Ok(changed)
}

/// What a batch changed, for the window to read again.
#[derive(Debug, Default, PartialEq, Clone)]
pub struct Changed {
    pub entries: usize,
    /// Plays, skips or tape listens.
    pub plays: bool,
    /// The settings whose values changed.
    pub settings: Vec<String>,
    /// Lists, their songs, Favorites.
    pub lists: bool,
    /// Songs' details, covers, tags, things set aside.
    pub songs: bool,
    /// Songs' own starts and ends.
    pub trims: bool,
    /// Tapes' places, marks, shows followed.
    pub tapes: bool,
    /// Pictures asked for, by hash: wanted by entries that wait for them.
    pub pictures: Vec<String>,
}

impl Changed {
    fn note(&mut self, entry: &Entry, applied: Applied) {
        if applied != Applied::Done {
            return;
        }
        match entry.k.as_str() {
            "play" | "skip" | "tape.listen" => self.plays = true,
            "setting" if is_shared(&entry.key) => self.settings.push(entry.key.clone()),
            "list" | "list.items" | "song.fav" => self.lists = true,
            "song.field" | "song.cover" | "song.tags" | "aside" | "cache.lyrics" | "cache.lookup" => self.songs = true,
            "song.trim" => self.trims = true,
            "tape.place" | "tape.mark" | "tape.follow" => self.tapes = true,
            _ => {}
        }
    }

    pub fn any(&self) -> bool {
        self.plays || self.lists || self.songs || self.trims || self.tapes || !self.settings.is_empty()
    }
}

/// The kinds made real by being the latest, which a later entry of supersedes before it
/// could be made real: one superseded while waiting waits no more.
fn superseded(db: &Connection, entry: &Entry) -> rusqlite::Result<bool> {
    Ok(!log::APPENDED.contains(&entry.k.as_str()) && !matches!(entry.k.as_str(), "song.about" | "song.alias") && !log::is_latest(db, entry)?)
}

/// Takes a batch received ([`log::new_in`] already found it whole): keeps each entry, makes
/// real what can be, then tries again what waited on a song, a list or a picture this batch
/// made known. One transaction, so a batch is in whole or not at all.
pub fn take(db: &Connection, here: &Here, fresh: &[Entry]) -> rusqlite::Result<Changed> {
    super::quietly(|| {
        // Everything of this device's own heard before these logged first, so that what is
        // written now is not taken for it (the phone's applyWaiting).
        if let Some(me) = &here.me
            && fresh.iter().any(|entry| log::APPENDED.contains(&entry.k.as_str()))
        {
            super::listens::log_listening(db, me)?;
        }
        let work = crate::db::work(db)?;
        super::lists::batch_begins();
        let mut changed = Changed { entries: fresh.len(), ..Changed::default() };
        for entry in fresh {
            log::keep(&work, entry, false)?;
            let applied = apply(&work, here, entry)?;
            if applied == Applied::Done {
                log::set_applied(&work, entry)?;
            }
            changed.note(entry, applied);
        }
        if fresh.iter().any(|entry| matches!(entry.k.as_str(), "song.about" | "song.alias" | "list")) {
            again(&work, here, &mut changed)?;
        }
        changed.pictures = wanted_pictures(&work, &here.artwork)?;
        // Words kept from the other device are its own: not read again as this device's.
        super::listens::raise_lyrics_mark(&work)?;
        if changed.plays {
            super::listens::raise_marks(&work)?;
        }
        // A setting of a group kept apart was held, not written.
        changed.settings.retain(|key| travels(&work, key));
        work.commit()?;
        Ok(changed)
    })
}

fn again(db: &Connection, here: &Here, changed: &mut Changed) -> rusqlite::Result<()> {
    for entry in log::waiting(db)? {
        let applied = if superseded(db, &entry)? { Applied::Done } else { apply(db, here, &entry)? };
        if applied == Applied::Done {
            log::set_applied(db, &entry)?;
            changed.note(&entry, applied);
        }
    }
    Ok(())
}

/// Every entry waiting tried again: a song came into the library, a picture arrived.
pub fn retry(db: &Connection, here: &Here) -> rusqlite::Result<Changed> {
    super::quietly(|| {
        if let Some(me) = &here.me {
            super::listens::log_listening(db, me)?;
        }
        let work = crate::db::work(db)?;
        let mut changed = Changed::default();
        again(&work, here, &mut changed)?;
        changed.pictures = wanted_pictures(&work, &here.artwork)?;
        // Words kept from the other device are its own: not read again as this device's.
        super::listens::raise_lyrics_mark(&work)?;
        if changed.plays {
            super::listens::raise_marks(&work)?;
        }
        work.commit()?;
        Ok(changed)
    })
}

/// The pictures entries wait for, by hash: songs' covers and lists' pictures that are not here.
pub fn wanted_pictures(db: &Connection, artwork: &std::path::Path) -> rusqlite::Result<Vec<String>> {
    let mut wanted = Vec::new();
    for entry in log::waiting(db)? {
        let hash = match entry.k.as_str() {
            "song.cover" | "cache.lookup" => entry.v["hash"].as_str(),
            "list" => entry.v["cover_hash"].as_str(),
            _ => None,
        };
        if let Some(hash) = hash.filter(|hash| files::is_hash(hash) && files::picture_uri(artwork, hash).is_none())
            && !wanted.iter().any(|had: &String| had == hash)
        {
            wanted.push(hash.to_string());
        }
    }
    Ok(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::fingerprint;
    use serde_json::json;

    fn here_in(home: &std::path::Path) -> Here {
        Here { home: home.into(), artwork: home.join("album-artwork"), tape_places: home.join("tape-places.json"), me: None }
    }

    fn entry(d: &str, s: i64, c: &str, k: &str, key: &str, v: Value) -> Entry {
        Entry { d: d.into(), s, c: c.into(), k: k.into(), key: key.into(), v }
    }

    /// A play of a song not yet known waits; the song's description arrives, matches the
    /// library's file by size and tail, and the play is written under the local id.
    #[test]
    fn a_play_waits_for_its_song_and_lands_on_it() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("Music").join("Jukebox");
        std::fs::create_dir_all(&folder).unwrap();
        let bytes: Vec<u8> = (0..90_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(folder.join("a.mp3"), &bytes).unwrap();
        // Another file of the same size and length: only the tail tells them apart.
        std::fs::write(folder.join("b.mp3"), vec![7u8; bytes.len()]).unwrap();
        let db = log::database();
        db.execute_batch(&format!(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at) VALUES
             ('desktop:1', 'a.mp3', 'Music/Jukebox/', 'Glass River', 'Nobody Real', 187.2, {n}, 1),
             ('desktop:2', 'b.mp3', 'Music/Jukebox/', 'Other', 'Nobody Real', 187.0, {n}, 1);",
            n = bytes.len()
        ))
        .unwrap();
        let here = here_in(home.path());
        let play = entry("p", 1, "10.0", "play", "S1", json!({"at": 5000, "heard": 120000, "done": true, "from": "phone"}));
        assert_eq!(take(&db, &here, std::slice::from_ref(&play)).unwrap().plays, false);
        let plays = |db: &Connection| -> Vec<(String, String, f64)> {
            let mut q = db.prepare("SELECT track_id, title, seconds_played FROM plays").unwrap();
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
        };
        assert!(plays(&db).is_empty());
        let tail = fingerprint::tail_of(&bytes);
        let about = entry("p", 2, "11.0", "song.about", "S1", json!({"title": "Glass River", "size": bytes.len(), "dur_s": 187, "tail": tail}));
        let changed = take(&db, &here, &[about]).unwrap();
        assert!(changed.plays);
        assert_eq!(plays(&db), [("desktop:1".to_string(), "Glass River".to_string(), 120.)]);
        assert!(log::waiting(&db).unwrap().is_empty());
        let mapped: String = db.query_row("SELECT track_id FROM sync_songs WHERE sid = 'S1'", [], |r| r.get(0)).unwrap();
        assert_eq!(mapped, "desktop:1");
    }

    /// A listen the history has already at that moment, under the same name but another id (a
    /// backup brought it in under the song's name, the song matched since), is not written again.
    #[test]
    fn a_listen_kept_under_another_id_is_not_written_twice() {
        let home = tempfile::tempdir().unwrap();
        let db = log::database();
        db.execute_batch(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at) VALUES
               ('desktop:1', 'a.mp3', 'Music/Jukebox/', 'Glass River', 'Nobody Real', 187.2, 1000, 1);
             INSERT INTO sync_songs (sid, track_id) VALUES ('S1', 'desktop:1');
             INSERT INTO plays (track_id, title, artist, started_at, seconds_played, completed) VALUES
               ('absent:glass', 'Glass River', 'Nobody Real', 5000, 120, 1);",
        )
        .unwrap();
        let here = here_in(home.path());
        let play = entry("p", 1, "10.0", "play", "S1", json!({"at": 5000, "heard": 120000, "done": true, "from": "phone"}));
        take(&db, &here, &[play]).unwrap();
        let count: i64 = db.query_row("SELECT count(*) FROM plays", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
        // Another moment is another listen.
        let later = entry("p", 2, "11.0", "play", "S1", json!({"at": 9000, "heard": 60000, "done": false, "from": "phone"}));
        take(&db, &here, &[later]).unwrap();
        let count: i64 = db.query_row("SELECT count(*) FROM plays", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 2);
    }

    /// A shared setting is written, a later one over it, an older one arriving late changes
    /// nothing, and a local one is never written.
    #[test]
    fn shared_settings_follow_the_latest() {
        let db = log::database();
        let here = here_in(std::path::Path::new("/nonexistent-jukebox-test"));
        take(&db, &here, &[entry("p", 1, "10.0", "setting", "ui:theme", json!("glass"))]).unwrap();
        take(&db, &here, &[entry("q", 1, "9.0", "setting", "ui:theme", json!("sunset"))]).unwrap();
        let changed = take(&db, &here, &[entry("p", 2, "11.0", "setting", "library:root", json!("/elsewhere"))]).unwrap();
        assert!(changed.settings.is_empty());
        assert_eq!(crate::places::root(&db), "Music/Jukebox");
        let theme: String = db.query_row("SELECT value FROM settings WHERE key = 'ui:theme'", [], |r| r.get(0)).unwrap();
        assert_eq!(theme, "glass");
        assert!(is_shared("ui:theme") && !is_shared("library:root") && !is_shared("never:heard"));
    }

    /// Set aside, a tag of one's own and its removal, by the latest.
    #[test]
    fn rows_follow_the_latest() {
        let db = log::database();
        db.execute_batch("INSERT INTO sync_songs (sid, track_id) VALUES ('S1', 'desktop:4');").unwrap();
        let here = here_in(std::path::Path::new("/nonexistent-jukebox-test"));
        take(
            &db,
            &here,
            &[
                entry("p", 1, "10.0", "aside", "artist/Nobody Real", json!(true)),
                entry("p", 2, "11.0", "aside", "track/S1", json!(true)),
                entry("p", 3, "12.0", "song.tags", "S1/calm", json!({"at": 2})),
                entry("p", 4, "13.0", "aside", "artist/Nobody Real", Value::Null),
            ],
        )
        .unwrap();
        let aside: Vec<(String, String)> = db
            .prepare("SELECT kind, key FROM set_aside")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(aside, [("track".to_string(), "desktop:4".to_string())]);
        let tag: (String, i64, String) =
            db.query_row("SELECT tag, position, source FROM track_tags WHERE track_id = 'desktop:4'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(tag, ("calm".into(), 2, "manual".into()));
    }

    /// A song's own start and end: kept as it was said, the latest standing, taken away by null;
    /// one of a song not here waits for it, and a kind not known waits for the version that is.
    #[test]
    fn a_trim_follows_the_latest_and_waits_for_its_song() {
        let db = log::database();
        db.execute_batch("INSERT INTO sync_songs (sid, track_id) VALUES ('S1', 'desktop:4');").unwrap();
        let here = here_in(std::path::Path::new("/nonexistent-jukebox-test"));
        let trim = |from, to| Some(crate::trim::Trim { from, to });
        let kept = || crate::trim::kept(&db, "desktop:4").unwrap();
        let changed = take(&db, &here, &[entry("p", 1, "10.0", "song.trim", "S1", json!({"from": 1500, "to": null}))]).unwrap();
        assert!(changed.trims && changed.any());
        assert_eq!(kept(), trim(1500, None));
        take(&db, &here, &[entry("p", 2, "12.0", "song.trim", "S1", json!({"from": 0, "to": 90_000}))]).unwrap();
        take(&db, &here, &[entry("q", 1, "11.0", "song.trim", "S1", Value::Null)]).unwrap();
        assert_eq!(kept(), trim(0, Some(90_000)), "an older one come late changes nothing");
        take(&db, &here, &[entry("p", 3, "13.0", "song.trim", "S1", Value::Null)]).unwrap();
        assert_eq!(kept(), None);
        let later = [entry("p", 4, "14.0", "song.trim", "S9", json!({"from": 1, "to": null})), entry("p", 5, "15.0", "song.dance", "S1", json!(1))];
        assert!(!take(&db, &here, &later).unwrap().any());
        let waiting: Vec<String> = log::waiting(&db).unwrap().into_iter().map(|entry| entry.k).collect();
        assert_eq!(waiting, ["song.trim", "song.dance"]);
    }

    /// A group kept apart takes in nothing of its own (held, still), and logs nothing; joined
    /// again, the latest held is made real; a group with nothing held logs this device's value.
    #[test]
    fn a_group_apart_waits_and_joins_again() {
        let db = log::database();
        let here = here_in(std::path::Path::new("/nonexistent-jukebox-test"));
        assert_eq!(group_of("ui:theme"), Some("theme"));
        assert_eq!(group_of("recap:album"), None);
        assert!(groups().iter().any(|g| g == "playing") && keys_in("language").contains(&"ui:language"));
        db.execute("INSERT INTO settings (key, value) VALUES ('sync:apart', '[\"theme\"]'), ('ui:language', 'tr')", []).unwrap();
        assert!(!travels(&db, "ui:theme") && travels(&db, "ui:language") && travels(&db, "recap:album") && !travels(&db, "sync:apart"));
        let changed = take(&db, &here, &[entry("p", 1, "10.0", "setting", "ui:theme", json!("glass"))]).unwrap();
        assert!(changed.settings.is_empty());
        let theme = |db: &Connection| db.query_row("SELECT value FROM settings WHERE key = 'ui:theme'", [], |r| r.get::<_, String>(0)).ok();
        assert_eq!(theme(&db), None, "kept apart");
        assert_eq!(log::vector(&db).unwrap()["p"], 1, "held and acknowledged all the same");
        db.execute("UPDATE settings SET value = '[]' WHERE key = 'sync:apart'", []).unwrap();
        assert_eq!(rejoined(&db, "theme").unwrap(), ["ui:theme"]);
        assert_eq!(theme(&db).as_deref(), Some("glass"));
        // Nothing held of the language: this device's own is logged for the other to take.
        let me = Me {
            id: "me".into(),
            clock: Default::default(),
            home: PathBuf::new(),
            artwork: PathBuf::new(),
            database: PathBuf::new(),
        };
        crate::sync::record_with(Some(me));
        assert!(rejoined(&db, "language").unwrap().is_empty());
        crate::sync::record_with(None);
        assert_eq!(log::latest(&db, "setting", "ui:language", None).unwrap().unwrap().v, "tr");
    }

    /// A cover a lookup found here goes, once, by its picture's hash; one somebody chose does not
    /// (it goes as `song.cover`); nothing goes again that already went.
    #[test]
    fn a_cover_a_lookup_found_is_logged_once() {
        let folder = tempfile::tempdir().unwrap();
        let db = Connection::open(folder.path().join("jukebox.db")).unwrap();
        crate::db::migrate(&db).unwrap();
        let picture = folder.path().join("found.jpg");
        std::fs::write(&picture, b"a found cover").unwrap();
        let uri = url::Url::from_file_path(&picture).unwrap().to_string();
        db.execute_batch(&format!(
            "INSERT INTO track_files (track_id, filename, folder, title, duration_sec, size, seen_at) VALUES
               ('desktop:1', 'a.mp3', 'Music/Jukebox/', 'A', 1, 1, 1), ('desktop:2', 'b.mp3', 'Music/Jukebox/', 'B', 1, 1, 1);
             INSERT INTO track_metadata (track_id, status, artwork_url, fetched_at) VALUES
               ('desktop:1', 'matched', '{uri}', 10), ('desktop:2', 'manual', '{uri}', 11);"
        ))
        .unwrap();
        let me = Me { id: "me".into(), clock: Default::default(), home: folder.path().into(), artwork: folder.path().into(), database: PathBuf::new() };
        // The edited song's goes as well (an edited song's looked-up cover went nowhere),
        // unless it went as its chosen cover already.
        let sid2 = crate::sync::songs::sid_of(&db, &me, "desktop:2").unwrap();
        me.log(&db, "song.cover", &sid2, serde_json::json!({"hash": crate::sync::crypto::sha256_hex(b"a found cover")})).unwrap();
        assert_eq!(crate::sync::listens::log_found_covers(&db, &me).unwrap(), 1, "the lookup's; the edit's went as its chosen cover");
        let sid = crate::sync::songs::sid_of(&db, &me, "desktop:1").unwrap();
        let logged = log::latest(&db, "cache.lookup", &format!("{sid}/cover"), None).unwrap().unwrap();
        assert_eq!(logged.v["hash"], crate::sync::crypto::sha256_hex(b"a found cover"));
        db.execute("UPDATE track_metadata SET fetched_at = 20 WHERE track_id = 'desktop:1'", []).unwrap();
        assert_eq!(crate::sync::listens::log_found_covers(&db, &me).unwrap(), 0, "the same cover not again");
        // A cover given to a song with no row, as the phone logs it too.
        db.execute_batch(&format!(
            "INSERT INTO track_files (track_id, filename, folder, title, duration_sec, size, seen_at) VALUES ('desktop:3', 'c.mp3', 'Music/Jukebox/', 'C', 1, 1, 1);
             INSERT INTO shared_covers (track_id, artwork_url, shared_at) VALUES ('desktop:3', '{uri}', 30);"
        ))
        .unwrap();
        assert_eq!(crate::sync::listens::log_found_covers(&db, &me).unwrap(), 1, "the given cover");
    }

    /// A song downloaded here is said with its download's sleeve as a cover found, once, and again
    /// where that changed; one with a cover of the app's own is passed over (songs
    /// downloaded on the computer had no cover on the phone).
    #[test]
    fn a_downloads_sleeve_is_said_as_a_cover_found() {
        let folder = tempfile::tempdir().unwrap();
        let db = Connection::open(folder.path().join("jukebox.db")).unwrap();
        crate::db::migrate(&db).unwrap();
        let picture = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let own = url::Url::from_file_path(picture("own.jpg", b"its own")).unwrap().to_string();
        db.execute_batch(&format!(
            "INSERT INTO track_files (track_id, filename, folder, title, duration_sec, size, seen_at) VALUES
               ('desktop:1', 'a.mp3', 'Music/Jukebox/', 'A', 1, 1, 1), ('desktop:2', 'b.mp3', 'Music/Jukebox/', 'B', 1, 1, 1);
             INSERT INTO track_metadata (track_id, status, source, artwork_url, fetched_at) VALUES
               ('desktop:1', 'manual', 'manual', NULL, 1), ('desktop:2', 'manual', 'manual', '{own}', 1);"
        ))
        .unwrap();
        let me = Me { id: "me".into(), clock: Default::default(), home: folder.path().into(), artwork: folder.path().into(), database: PathBuf::new() };
        let mut sleeves = std::collections::HashMap::new();
        sleeves.insert("desktop:1".to_string(), picture("sleeve.jpg", b"a sleeve"));
        sleeves.insert("desktop:2".to_string(), picture("other.jpg", b"another sleeve"));
        assert_eq!(crate::sync::listens::log_download_sleeves(&db, &me, &sleeves).unwrap(), 1, "the bare song's; the other wears its own");
        let sid = crate::sync::songs::sid_of(&db, &me, "desktop:1").unwrap();
        let logged = log::latest(&db, "cache.lookup", &format!("{sid}/cover"), None).unwrap().unwrap();
        assert_eq!(logged.v["hash"], crate::sync::crypto::sha256_hex(b"a sleeve"));
        assert_eq!(crate::sync::listens::log_download_sleeves(&db, &me, &sleeves).unwrap(), 0, "not again");
        sleeves.insert("desktop:1".to_string(), picture("sleeve2.jpg", b"a new sleeve"));
        assert_eq!(crate::sync::listens::log_download_sleeves(&db, &me, &sleeves).unwrap(), 1, "again once changed");
    }

    /// Every key of the list is shared or local, and every key the desktop keeps a choice under
    /// is listed.
    #[test]
    fn every_setting_is_listed() {
        assert!(SETTINGS.keys.values().all(|said| said == "shared" || said == "local" || SETTINGS.groups.contains(said)));
        for key in [crate::settings::THEME, crate::settings::ROUNDNESS, crate::settings::COVER_ROUNDNESS, crate::settings::LIBRARY_ROOT, crate::settings::JUMP_SECONDS, crate::settings::STATS_PERIOD, crate::settings::STATS_WHICH] {
            assert!(SETTINGS.keys.contains_key(key), "{key} is not in data/sync-settings.json");
        }
    }
}
