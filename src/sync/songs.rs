//! Songs by their shared ids (docs/sync-protocol.md §4): the sid this device names a local song
//! by, made the first time something about the song is logged, with a `song.about` that carries
//! its fingerprint; and the local song a sid stands for, found by the fingerprint, by size and
//! length, or by name for a song with no file. Where two sids turn out to be one song, the
//! larger is logged as an alias of the smaller.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{Me, fingerprint, log};

/// The library's folder as `track_files` writes it ([folder], `Music/Jukebox/Sub/`) seen from
/// the library's root, as the spec names paths and set-aside folders: `Sub`.
pub fn within_root(db: &Connection, folder: &str) -> String {
    let root = crate::places::root(db);
    let root = root.trim_matches('/');
    let folder = folder.trim_matches('/');
    if root.is_empty() {
        return folder.to_string();
    }
    if folder.eq_ignore_ascii_case(root) {
        return String::new();
    }
    match folder.get(..root.len() + 1) {
        Some(head) if head[..root.len()].eq_ignore_ascii_case(root) && head.ends_with('/') => folder[root.len() + 1..].to_string(),
        _ => folder.to_string(),
    }
}

/// [within] (a path seen from the library's root) as `track_files` and the set-aside folders
/// write it here, from the home folder.
pub fn under_root(db: &Connection, within: &str) -> String {
    let root = crate::places::root(db);
    let root = root.trim_matches('/');
    let within = within.trim_matches('/');
    match (root.is_empty(), within.is_empty()) {
        (true, _) => within.to_string(),
        (false, true) => root.to_string(),
        (false, false) => format!("{root}/{within}"),
    }
}

pub fn path_of(home: &Path, folder: &str, filename: &str) -> PathBuf {
    folder.split('/').filter(|part| !part.is_empty()).fold(home.to_path_buf(), |path, part| path.join(part)).join(filename)
}

/// What a local song is, as `song.about` says it (§4), as the phone says it: for a song with a
/// file its name, artist, length, size, the tail's hash and its path within the library; for a
/// song known only from the history (an `absent:` one, or one whose file is gone) its name and
/// artist.
pub fn about_of(db: &Connection, home: &Path, track: &str) -> rusqlite::Result<Value> {
    let file: Option<(Option<String>, Option<String>, f64, Option<i64>, String, String)> = db
        .query_row("SELECT title, artist, duration_sec, size, folder, filename FROM track_files WHERE track_id = ?1", [track], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, Option<String>>(4)?.unwrap_or_default(), r.get::<_, Option<String>>(5)?.unwrap_or_default()))
        })
        .optional()?;
    if let Some((title, artist, seconds, size, folder, filename)) = file {
        let dur_s = seconds.round() as i64;
        let file = path_of(home, &folder, &filename);
        let print = fingerprint::of_file(&file, dur_s).ok();
        let within = within_root(db, &folder);
        let path = if within.is_empty() { filename.clone() } else { format!("{within}/{filename}") };
        return Ok(json!({
            "title": title.unwrap_or_else(|| filename.clone()),
            "artist": artist,
            "dur_s": dur_s,
            "size": print.as_ref().map(|p| p.size as i64).or(size),
            "tail": print.map(|p| p.tail),
            "path": path,
            "added": added_of(&file),
        }));
    }
    // From the history: the latest name it was heard under.
    let heard: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT title, artist FROM (SELECT title, artist, started_at FROM plays WHERE track_id = ?1
               UNION ALL SELECT title, artist, started_at FROM skips WHERE track_id = ?1) ORDER BY started_at DESC LIMIT 1",
            [track],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (title, artist) = heard.unwrap_or_default();
    Ok(json!({"title": title, "artist": artist}))
}

/// When the file at [path] came into the library, in ms (§5.2, `song.about`'s `added`): when the
/// scan first saw it, as the library's cache keeps it (scan.rs: its own time where that is
/// earlier, which a copy from the phone keeps), else the file's own time. None where neither
/// says. The other device fetches by itself only a song that came after they met (§8.2b).
pub fn added_of(path: &Path) -> Option<i64> {
    #[cfg(not(test))]
    {
        let cache = crate::places::library_cache();
        if cache.is_file()
            && let Ok(db) = Connection::open_with_flags(&cache, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
            && let Ok(Some(added)) = db
                .query_row("SELECT added_at FROM files WHERE path = ?1", [path.to_string_lossy()], |r| r.get::<_, i64>(0))
                .optional()
            && added > 0
        {
            return Some(added);
        }
    }
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let ms = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
    (ms > 0).then_some(ms)
}

/// The sid local song [track] goes by: the one it was matched to or made under (the smallest,
/// where two came to name it: the one an alias leads to); made now where there is none, and
/// its `song.about` logged by [me].
pub fn sid_of(db: &Connection, me: &Me, track: &str) -> rusqlite::Result<String> {
    if let Some(sid) = known_sid(db, track)? {
        return Ok(sid);
    }
    let about = about_of(db, &me.home, track)?;
    let sid = super::crypto::uuid();
    db.execute(
        "INSERT INTO sync_songs (sid, track_id, size, dur_s, tail) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![sid, track, about["size"].as_i64(), about["dur_s"].as_i64(), about["tail"].as_str()],
    )?;
    me.log(db, "song.about", &sid, about)?;
    Ok(sid)
}

/// The sid [track] is known by, none where it has none yet.
pub fn known_sid(db: &Connection, track: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT sid FROM sync_songs WHERE track_id = ?1 ORDER BY sid LIMIT 1", [track], |row| row.get(0)).optional()
}

/// The sid an alias stands for (§4: `song.alias` from the larger to the smaller, never undone).
pub fn followed(db: &Connection, sid: &str) -> rusqlite::Result<String> {
    let mut sid = sid.to_string();
    for _ in 0..16 {
        match log::latest(db, "song.alias", &sid, None)?.and_then(|alias| alias.v["to"].as_str().map(str::to_string)) {
            Some(to) if to != sid => sid = to,
            _ => break,
        }
    }
    Ok(sid)
}

/// The id a song not here goes by in the history, made from its name as the phone makes it for
/// an imported history's songs (absentId: `absent:` and the FNV-1a of looseSongKey), so that the
/// same song heard on either device is one song in Stats and Recap.
pub fn absent_id(title: &str, artist: Option<&str>) -> String {
    format!("absent:{}", crate::backup::apply::hash(&crate::discover::variants::loose_song_key(title, artist)))
}

/// The local song [sid] is, matched once and remembered (§4, "Matching"): the same size and
/// tail; else the same size and length within a second; a song with no file by its title and
/// artist. None where nothing here answers, or more than one does (the phone's songHere). A sid
/// matched to a song another sid already names is one song under two names: the larger is
/// logged by [me] as an alias of the smaller.
pub fn track_of(db: &Connection, home: &Path, me: Option<&Me>, sid: &str) -> rusqlite::Result<Option<String>> {
    let sid = followed(db, sid)?;
    let known: Option<Option<String>> =
        db.query_row("SELECT track_id FROM sync_songs WHERE sid = ?1", [&sid], |row| row.get(0)).optional()?;
    if let Some(Some(track)) = known {
        return Ok(Some(track));
    }
    let Some(about) = log::latest(db, "song.about", &sid, None)?.map(|entry| entry.v) else { return Ok(None) };
    let found = match about["size"].as_i64() {
        Some(size) => by_file(db, home, &about, size)?,
        None => by_name(db, &about)?,
    };
    let Some(track) = found else { return Ok(None) };
    bind(db, me, &sid, &track, about["size"].as_i64(), about["dur_s"].as_i64(), about["tail"].as_str())?;
    Ok(Some(track))
}

/// [sid] bound to local song [track] with its fingerprint, remembered from now on. A song
/// another sid already names is one song under two names: the larger is logged by [me] as an
/// alias of the smaller (§4, "Aliases").
pub fn bind(db: &Connection, me: Option<&Me>, sid: &str, track: &str, size: Option<i64>, dur_s: Option<i64>, tail: Option<&str>) -> rusqlite::Result<()> {
    let other = db
        .query_row("SELECT sid FROM sync_songs WHERE track_id = ?1 AND sid != ?2 LIMIT 1", params![track, sid], |r| r.get::<_, String>(0))
        .optional()?;
    db.execute(
        "INSERT OR REPLACE INTO sync_songs (sid, track_id, size, dur_s, tail) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![sid, track, size, dur_s, tail],
    )?;
    if let (Some(other), Some(me)) = (other, me) {
        let other = followed(db, &other)?;
        if other != sid {
            let (from, to) = if other.as_str() > sid { (other, sid.to_string()) } else { (sid.to_string(), other) };
            me.log(db, "song.alias", &from, json!({"to": to}))?;
        }
    }
    Ok(())
}

/// Where a listen of [sid] goes here: its song, or where none here is it, a place in the history
/// by its name (`absent_id`), not remembered, so that its file, sent later, is matched then.
/// None only where nothing about it has come.
pub fn heard_as(db: &Connection, home: &Path, me: Option<&Me>, sid: &str) -> rusqlite::Result<Option<String>> {
    if let Some(track) = track_of(db, home, me, sid)? {
        return Ok(Some(track));
    }
    let about = log::latest(db, "song.about", &followed(db, sid)?, None)?.map(|entry| entry.v);
    Ok(about
        .as_ref()
        .and_then(|about| about["title"].as_str().filter(|title| !title.is_empty()).map(|title| absent_id(title, about["artist"].as_str()))))
}

fn by_file(db: &Connection, home: &Path, about: &Value, size: i64) -> rusqlite::Result<Option<String>> {
    let dur = about["dur_s"].as_i64().unwrap_or(-10);
    let mut query = db.prepare("SELECT track_id, folder, filename, duration_sec FROM track_files WHERE size = ?1")?;
    let same_size: Vec<(String, String, String, f64)> = query
        .query_map([size], |r| {
            Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?.unwrap_or_default(), r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let tail = about["tail"].as_str();
    let by_tail: Vec<&String> = same_size
        .iter()
        .filter(|(_, folder, name, seconds)| {
            tail.is_some_and(|tail| {
                fingerprint::of_file(&path_of(home, folder, name), seconds.round() as i64).is_ok_and(|print| print.tail == tail)
            })
        })
        .map(|(id, ..)| id)
        .collect();
    let by_length: Vec<&String> = same_size.iter().filter(|(.., seconds)| (seconds - dur as f64).abs() <= 1.).map(|(id, ..)| id).collect();
    Ok(match (by_tail.as_slice(), by_length.as_slice()) {
        ([one], _) | ([], [one]) => Some((*one).clone()),
        _ => None,
    })
}

/// A song with no file, by `foldForMatch` of its title and of its artist among the files.
fn by_name(db: &Connection, about: &Value) -> rusqlite::Result<Option<String>> {
    let fold = |value: Option<&str>| crate::text::fold_for_match(value.unwrap_or(""));
    let (title, artist) = (fold(about["title"].as_str()), fold(about["artist"].as_str()));
    if title.is_empty() {
        return Ok(None);
    }
    let mut query = db.prepare("SELECT track_id, title, artist FROM track_files")?;
    let named: Vec<String> = query
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)))?
        .filter_map(Result::ok)
        .filter(|(_, t, a)| fold(t.as_deref()) == title && fold(a.as_deref()) == artist)
        .map(|(id, ..)| id)
        .collect();
    Ok(if let [one] = named.as_slice() { Some(one.clone()) } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song not here is filed under the id the phone gives it (absentId), worked out by the
    /// phone's own code for these names (node, src/lib/history/import.ts).
    #[test]
    fn a_song_not_here_has_the_phones_absent_id() {
        for (title, artist, id) in [
            ("Elsewhere", Some("Somebody"), "absent:e3712aad"),
            ("Numb [2011 Remaster]", Some("Linkin Park feat. Jay-Z"), "absent:e6a2e51c"),
            ("Kilitli Kapılar Açılsa", Some("Melike Şahin"), "absent:0065cef8"),
            ("Silhouette", None, "absent:5a696f01"),
        ] {
            assert_eq!(absent_id(title, artist), id, "{title}");
        }
    }

    #[test]
    fn paths_are_seen_from_the_librarys_root() {
        let db = log::database();
        assert_eq!(within_root(&db, "Music/Jukebox/Sub/"), "Sub");
        assert_eq!(within_root(&db, "music/jukebox"), "");
        assert_eq!(within_root(&db, "Elsewhere/x"), "Elsewhere/x");
        assert_eq!(under_root(&db, "Sub"), "Music/Jukebox/Sub");
    }
}
