//! Songs as files between devices (docs/sync-protocol.md §8.1, §8.2). Answering: the songs here
//! listed page by page (`songs_page`), each given its sid first, and a song's file sent in
//! chunks from where it was asked (`send_file`). Asking: what the other device listed, less what
//! is here already by the usual matching (`lacking`); where a song received goes (the same path
//! under the library's root, the same song there matched, another kept beside it as
//! `name (2).ext`, never written over: `landing_of`), its `.part` made whole (`put`), and the
//! song bound to its sid with what waited for it made real (`bind_received`).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::apply::{self, Changed, Here};
use super::collide::{self, Landing as Collision};
use super::{Me, crypto, files, fingerprint, log, songs};
use crate::library::{self, Ids, Track};

/// The most songs in one `songs` page (§8.1).
pub const PAGE: usize = 1000;

/// A song the other device has, as its `songs` page lists it (§8.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offered {
    pub sid: String,
    /// Its path within the library's root, `/` between folders.
    pub path: String,
    pub size: u64,
    pub dur_s: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_hash: Option<String>,
    /// A book's or a show's part, kept in the tapes folder (§8.1, "Tapes"); absent for a song.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tape: bool,
}

impl Offered {
    /// Song [sid] as its latest `song.about` names it (§5.2), for fetching it without asking for
    /// the other device's list: one with no file there (no size or path) is none.
    pub fn of_about(sid: &str, about: &Value) -> Option<Offered> {
        let path = about["path"].as_str().filter(|path| !path.is_empty())?;
        Some(Offered {
            sid: sid.into(),
            path: path.into(),
            size: about["size"].as_u64()?,
            dur_s: about["dur_s"].as_f64().unwrap_or(0.) as i64,
            title: about["title"].as_str().unwrap_or("").into(),
            artist: about["artist"].as_str().map(str::to_string),
            album: about["album"].as_str().map(str::to_string),
            cover_hash: None,
            tape: about["tape"].as_bool().unwrap_or(false),
        })
    }

    /// Song [sid] of the other device by the latest about held of it, none where none says
    /// where its file is.
    pub fn held(db: &Connection, sid: &str) -> rusqlite::Result<Option<Offered>> {
        let sid = songs::followed(db, sid)?;
        Ok(log::latest(db, "song.about", &sid, None)?.and_then(|about| Offered::of_about(&sid, &about.v)))
    }

    /// Whether it is a tape: said so, or its path's first folder is a tapes folder (§8.1).
    pub fn is_tape(&self) -> bool {
        self.tape || first_is_tapes(&self.path)
    }
}

/// Whether [path]'s first folder (seen from the library's root) is one of the tapes' names.
fn first_is_tapes(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    match (parts.next(), parts.next()) {
        (Some(first), Some(_)) => library::TAPE_FOLDERS.contains(&first.to_lowercase().as_str()),
        _ => false,
    }
}

/// A song file here, as `track_files` has it.
struct FileHere {
    track: String,
    folder: String,
    filename: String,
    title: Option<String>,
    artist: Option<String>,
    seconds: f64,
    tape: bool,
}

/// Every song file here: the desktop's own, their files there, tapes too (§8.1;
/// `absent:` songs never), in the order of their paths.
fn files_here(db: &Connection, home: &Path) -> rusqlite::Result<Vec<FileHere>> {
    let root = crate::places::root(db);
    let mut query = db.prepare(
        "SELECT track_id, folder, filename, title, artist, duration_sec FROM track_files
         WHERE track_id LIKE ?1 ORDER BY folder, filename, track_id",
    )?;
    let rows = query.query_map([format!("{}%", library::ID_PREFIX)], |r| {
        Ok(FileHere {
            track: r.get(0)?,
            folder: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            filename: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            title: r.get(3)?,
            artist: r.get(4)?,
            seconds: r.get::<_, Option<f64>>(5)?.unwrap_or(0.),
            tape: false,
        })
    })?;
    let all: Vec<FileHere> = rows.collect::<rusqlite::Result<_>>()?;
    Ok(all
        .into_iter()
        .map(|file| FileHere { tape: library::is_tape(&file.folder, &root), ..file })
        .filter(|file| !file.filename.is_empty())
        .filter(|file| songs::path_of(home, &file.folder, &file.filename).is_file())
        .collect())
}

/// The albums the library's cache read from the files' tags, by folder and name: `track_files`
/// has none. Empty where there is no cache (a test).
fn albums_of(cache: Option<&Path>) -> HashMap<(String, String), String> {
    let Some(cache) = cache.filter(|cache| cache.is_file()) else { return HashMap::new() };
    let read = || -> rusqlite::Result<HashMap<(String, String), String>> {
        let db = Connection::open_with_flags(cache, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let mut query = db.prepare("SELECT folder, filename, album FROM files WHERE album IS NOT NULL")?;
        let rows = query.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// The page of `songs` that begins at [from] (§8.1): every song file here, each given a sid
/// (and its `song.about` logged by [me]) before the first page is answered, at most [PAGE] of
/// them, and where the next page begins, none after the last.
pub fn songs_page(db: &Connection, me: &Me, cache: Option<&Path>, from: usize) -> rusqlite::Result<Value> {
    let here = files_here(db, &me.home)?;
    if from == 0 {
        let work = crate::db::work(db)?;
        for file in &here {
            songs::sid_of(&work, me, &file.track)?;
        }
        work.commit()?;
    }
    let albums = albums_of(cache);
    let mut items = Vec::new();
    for file in here.iter().skip(from).take(PAGE) {
        let sid = songs::sid_of(db, me, &file.track)?;
        let path = songs::path_of(&me.home, &file.folder, &file.filename);
        let within = songs::within_root(db, &file.folder);
        let cover_hash = log::latest(db, "song.cover", &sid, None)?
            .and_then(|entry| entry.v["hash"].as_str().map(str::to_string))
            .filter(|hash| files::picture_uri(&me.artwork, hash).is_some());
        let offered = Offered {
            sid,
            path: if within.is_empty() { file.filename.clone() } else { format!("{within}/{}", file.filename) },
            size: std::fs::metadata(&path).map_or(0, |m| m.len()),
            dur_s: file.seconds.round() as i64,
            title: file.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| file.filename.clone()),
            artist: file.artist.clone(),
            album: albums.get(&(file.folder.clone(), file.filename.clone())).cloned(),
            cover_hash,
            tape: file.tape,
        };
        items.push(serde_json::to_value(offered).unwrap_or_default());
    }
    let next = (from + PAGE < here.len()).then_some(from + PAGE);
    Ok(json!({"t": "songs", "items": items, "next": next}))
}

/// The file song [sid] is here, none where it is no song here or its file is gone.
pub fn song_file(db: &Connection, home: &Path, sid: &str) -> rusqlite::Result<Option<PathBuf>> {
    let sid = songs::followed(db, sid)?;
    let track: Option<String> =
        db.query_row("SELECT track_id FROM sync_songs WHERE sid = ?1", [&sid], |r| r.get(0)).optional()?.flatten();
    let Some(track) = track else { return Ok(None) };
    let file: Option<(Option<String>, Option<String>)> = db
        .query_row("SELECT folder, filename FROM track_files WHERE track_id = ?1", [&track], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(file
        .and_then(|(folder, name)| Some(songs::path_of(home, &folder.unwrap_or_default(), &name.filter(|n| !n.is_empty())?)))
        .filter(|path| path.is_file()))
}

/// Reads into [buffer] until it is full or the file ends; how much was read.
fn read_full(file: &mut std::fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// The file at [path] sent as song [sid] from byte [from] (§8.2): `chunk` frames of at most
/// 512 KiB through [send], then `got` with the whole file's size and SHA-256 (the part before
/// [from] read for the hash only). Stops without a word once [stop] is raised: another file was
/// asked for, or the connection ended.
pub fn send_file(
    path: &Path,
    sid: &str,
    from: u64,
    stop: &AtomicBool,
    mut send: impl FnMut(&Value) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0u8; files::CHUNK];
    let mut at = 0u64;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        // The first chunk sent begins exactly at [from].
        let want = if at < from { ((from - at) as usize).min(files::CHUNK) } else { files::CHUNK };
        let read = read_full(&mut file, &mut buffer[..want])?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        if at >= from {
            send(&json!({"t": "chunk", "sid": sid, "at": at, "data": crypto::data_b64(&buffer[..read])}))?;
        }
        at += read as u64;
    }
    send(&json!({"t": "got", "sid": sid, "size": at, "sha256": crypto::hex(hash.finish().as_ref())}))
}

/// The SHA-256 of the file at [path], read a piece at a time.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0u8; files::CHUNK];
    loop {
        let read = read_full(&mut file, &mut buffer)?;
        if read == 0 {
            return Ok(crypto::hex(hash.finish().as_ref()));
        }
        hash.update(&buffer[..read]);
    }
}

/// The songs [offered] by the other device that are not here (§8.1, "Who decides"): a sid
/// mapped here, or matched by the usual §4 rules on its `song.about` (size and tail, else size
/// and length), is here; one whose `song.about` has not come is matched on the item's own size
/// and length within a second, bound where exactly one file answers. In the order of their paths.
pub fn lacking(db: &Connection, home: &Path, me: Option<&Me>, offered: Vec<Offered>) -> rusqlite::Result<Vec<Offered>> {
    let work = crate::db::work(db)?;
    let mut lacking = Vec::new();
    for item in offered {
        if item.sid.is_empty() {
            continue;
        }
        if songs::track_of(&work, home, me, &item.sid)?.is_some() {
            continue;
        }
        let mut query = work.prepare(
            "SELECT track_id, folder, filename FROM track_files WHERE size = ?1 AND abs(duration_sec - ?2) <= 1",
        )?;
        let same: Vec<(String, PathBuf)> = query
            .query_map(params![item.size as i64, item.dur_s as f64], |r| {
                let folder: Option<String> = r.get(1)?;
                let name: Option<String> = r.get(2)?;
                Ok((r.get(0)?, songs::path_of(home, &folder.unwrap_or_default(), &name.unwrap_or_default())))
            })?
            .filter_map(Result::ok)
            .filter(|(_, path)| path.is_file())
            .collect();
        drop(query);
        match same.as_slice() {
            [] => lacking.push(item),
            [(track, path)] => {
                let tail = fingerprint::of_file(path, item.dur_s).ok().map(|print| print.tail);
                songs::bind(&work, me, &item.sid, track, Some(item.size as i64), Some(item.dur_s), tail.as_deref())?;
            }
            // More than one file here could be it: here, though which is not known.
            _ => {}
        }
    }
    work.commit()?;
    lacking.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(lacking)
}

/// Where a song received goes (§8.1): the file already in its place, the same song (the same
/// size, the length within a second), which is matched and nothing written; or the file to
/// write.
#[derive(Debug, PartialEq)]
pub enum Landing {
    Have(PathBuf),
    Write(PathBuf),
}

/// The parts of [path] from the other device, none where it could climb out of the library or
/// is no song file: it is the other device's word, and only ever names a place under the root.
fn parts_of(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let unsafe_part = |part: &&str| {
        *part == ".." || part.contains('\\') || part.contains('\0') || (cfg!(windows) && part.contains([':', '*', '?', '"', '<', '>', '|']))
    };
    if parts.is_empty() || parts.iter().any(unsafe_part) || !crate::scan::is_audio(Path::new(parts.last()?)) {
        return None;
    }
    Some(parts)
}

/// How long the file at [path] is here, in whole seconds: as the library last saw it, else as
/// its tags say; none where neither says.
fn seconds_here(db: &Connection, home: &Path, path: &Path) -> Option<i64> {
    let folder = library::folder_of(path, home);
    let name = path.file_name()?.to_string_lossy().into_owned();
    let seen: Option<f64> = db
        .query_row("SELECT duration_sec FROM track_files WHERE folder = ?1 AND filename = ?2", params![folder, name], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    seen.or_else(|| crate::scan::duration_of(path)).map(|seconds| seconds.round() as i64)
}

/// The folders a tape lands in here (§8.1, "Tapes"): under this library's own tapes folder
/// (whichever of the tapes' names it goes by here), at the same path within it; a tape whose
/// path is not under a tapes folder there is put under one. A song's folders stay as they are.
fn tapes_placed(db: &Connection, home: &Path, offered: &Offered, folders: &[&str]) -> Vec<String> {
    let mut placed: Vec<String> = folders.iter().map(|part| part.to_string()).collect();
    if !offered.is_tape() {
        return placed;
    }
    let root = songs::path_of(home, &songs::under_root(db, ""), "");
    let own = std::fs::read_dir(&root).ok().and_then(|entries| {
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| library::TAPE_FOLDERS.contains(&name.to_lowercase().as_str()))
            .collect();
        names.sort();
        names.into_iter().next()
    });
    match placed.first() {
        Some(first) if library::TAPE_FOLDERS.contains(&first.to_lowercase().as_str()) => {
            if let Some(own) = own {
                placed[0] = own;
            }
        }
        _ => placed.insert(0, own.unwrap_or_else(|| "Tapes".into())),
    }
    placed
}

/// Where [offered] lands here (§8.1, under the home folder [home]); none where its path is not
/// one to write.
pub fn landing_of(db: &Connection, home: &Path, offered: &Offered) -> Option<Landing> {
    let parts = parts_of(&offered.path)?;
    let (name, folders) = parts.split_last()?;
    let folders = tapes_placed(db, home, offered, folders);
    let within = songs::under_root(db, &folders.join("/"));
    let folder = within.split('/').filter(|part| !part.is_empty()).fold(home.to_path_buf(), |path, part| path.join(part));
    let target = folder.join(name);
    if !target.exists() {
        return Some(Landing::Write(target));
    }
    let size = std::fs::metadata(&target).map_or(u64::MAX, |m| m.len());
    // A length unknown never matches: the file there is kept apart from, never taken for, it.
    let seconds = seconds_here(db, home, &target).unwrap_or(i64::MIN / 2);
    Some(match collide::landing((size, seconds), (offered.size, offered.dur_s), name, |taken| folder.join(taken).exists()) {
        Collision::Match => Landing::Have(target),
        Collision::Beside(beside) => Landing::Write(folder.join(beside)),
    })
}

/// The file a song being received is written to until it is whole: `<name>.part` beside where
/// it goes (§8.2).
pub fn part_of(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

/// How much of [part] is here already, to go on from (§8.2, resuming).
pub fn part_len(part: &Path) -> u64 {
    std::fs::metadata(part).map_or(0, |m| m.len())
}

/// [part] made whole as [offered]: checked against the [size] and [sha256] `got` said, then put
/// where it lands, never over a file (a link made only where no file is, the part let go after);
/// where the same song has come to be in its place meanwhile, the part is let go and that one
/// is the song. The file it is now; an error, the part let go, where what came is not the file.
pub fn put(db: &Connection, home: &Path, offered: &Offered, part: &Path, size: u64, sha256: &str) -> Result<PathBuf, String> {
    let whole = part_len(part) == size && sha256_of(part).is_ok_and(|hash| hash.eq_ignore_ascii_case(sha256));
    if !whole {
        let _ = std::fs::remove_file(part);
        return Err("the file did not come whole".into());
    }
    for _ in 0..8 {
        match landing_of(db, home, offered) {
            None => break,
            Some(Landing::Have(there)) => {
                let _ = std::fs::remove_file(part);
                return Ok(there);
            }
            Some(Landing::Write(target)) => {
                if let Some(folder) = target.parent() {
                    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
                }
                match std::fs::hard_link(part, &target) {
                    Ok(()) => {
                        let _ = std::fs::remove_file(part);
                        return Ok(target);
                    }
                    // Taken since it was looked at: look again.
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    // A system without links: renamed, once nothing is there.
                    Err(_) if !target.exists() => {
                        return std::fs::rename(part, &target).map(|()| target).map_err(|error| error.to_string());
                    }
                    Err(_) => continue,
                }
            }
        }
    }
    let _ = std::fs::remove_file(part);
    Err("no place for the file".into())
}

/// The plays of [sid] made real before its file came, kept under the history's name for a song
/// not here (`absent:`, songs::heard_as), moved to [track] now that it is here: each by the
/// moment it began, so that nothing else under that name moves.
fn plays_found(db: &Connection, offered: &Offered, track: &str, filename: &str) -> rusqlite::Result<usize> {
    let about = log::latest(db, "song.about", &offered.sid, None)?.map(|entry| entry.v).unwrap_or_default();
    let title = about["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(&offered.title).to_string();
    let artist = about["artist"].as_str().map(str::to_string).or_else(|| offered.artist.clone());
    if title.is_empty() {
        return Ok(0);
    }
    let absent = songs::absent_id(&title, artist.as_deref());
    // Its own plays, and those logged under a sid that turned out to be it.
    let mut keys = vec![offered.sid.clone()];
    let mut aliases = db.prepare("SELECT key, value FROM sync_log WHERE kind = 'song.alias'")?;
    let found: Vec<(String, Option<String>)> = aliases.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(Result::ok).collect();
    for (from, value) in found {
        let to = value.and_then(|v| serde_json::from_str::<Value>(&v).ok()).and_then(|v| v["to"].as_str().map(str::to_string));
        if to.as_deref() == Some(offered.sid.as_str()) {
            keys.push(from);
        }
    }
    let mut moved = 0;
    for key in keys {
        let mut plays = db.prepare("SELECT value FROM sync_log WHERE kind = 'play' AND key = ?1")?;
        let ats: Vec<i64> = plays
            .query_map([&key], |r| r.get::<_, Option<String>>(0))?
            .filter_map(Result::ok)
            .flatten()
            .filter_map(|v| serde_json::from_str::<Value>(&v).ok()?["at"].as_i64())
            .collect();
        for at in ats {
            moved += db.execute(
                "UPDATE plays SET track_id = ?1, filename = ?2 WHERE track_id = ?3 AND started_at = ?4",
                params![track, filename, absent, at],
            )?;
        }
    }
    Ok(moved)
}

/// Song [offered], now the file at [path], bound to its sid (§8.2, "Binding"): given its
/// desktop id where the library has not seen it yet (the one its next reading keeps), its
/// fingerprint remembered, its plays from before moved to it, and every entry that waited for
/// it made real. What changed, the songs always (the library is read again).
pub fn bind_received(db: &Connection, here: &Here, offered: &Offered, path: &Path) -> rusqlite::Result<Changed> {
    let folder = library::folder_of(path, &here.home);
    let filename = path.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned());
    let size = std::fs::metadata(path).map_or(offered.size, |m| m.len());
    let work = crate::db::work(db)?;
    let known: Option<String> = work
        .query_row("SELECT track_id FROM track_files WHERE folder = ?1 AND filename = ?2", params![folder, filename], |r| r.get(0))
        .optional()?;
    let track = match known {
        Some(track) => track,
        None => {
            let mut ids = Ids::new(&work)?;
            let id = ids.of(&folder, &filename)?;
            let track = Track {
                id: id.clone(),
                path: path.to_path_buf(),
                filename: filename.clone(),
                folder: folder.clone(),
                title: offered.title.clone(),
                artist: offered.artist.clone(),
                album: offered.album.clone(),
                duration_sec: offered.dur_s as f64,
                size,
                ..Track::default()
            };
            ids.seen(&track, library::now_ms())?;
            id
        }
    };
    let tail = fingerprint::of_file(path, offered.dur_s).ok().map(|print| print.tail);
    songs::bind(&work, here.me.as_ref(), &offered.sid, &track, Some(size as i64), Some(offered.dur_s), tail.as_deref())?;
    let moved = plays_found(&work, offered, &track, &filename)?;
    work.commit()?;
    let mut changed = apply::retry(db, here)?;
    changed.songs = true;
    changed.plays |= moved > 0;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_never_leaves_the_library() {
        assert_eq!(parts_of("Rock/Band/Song.mp3"), Some(vec!["Rock", "Band", "Song.mp3"]));
        assert_eq!(parts_of("/Rock//./Song.flac"), Some(vec!["Rock", "Song.flac"]));
        assert_eq!(parts_of("../Song.mp3"), None);
        assert_eq!(parts_of("Rock/../../Song.mp3"), None);
        assert_eq!(parts_of("Rock\\..\\Song.mp3"), None);
        assert_eq!(parts_of("Rock/notes.txt"), None, "only song files");
        assert_eq!(parts_of(""), None);
    }

    #[test]
    fn a_part_is_beside_its_file() {
        assert_eq!(part_of(Path::new("/m/Song (2).mp3")), PathBuf::from("/m/Song (2).mp3.part"));
    }
}
