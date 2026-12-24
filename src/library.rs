//! The library: the music files in a folder, with what their tags say. The phone reads its
//! library from Android's MediaStore on every scan and keeps it in a cache (library-cache.db);
//! the desktop walks its music folder instead and keeps the same in library.db, which can be
//! thrown away and made again. What is not to be lost is a song's id, which plays, lists and
//! everything else are kept under: that is in the database shared with the phone (track_files,
//! where the phone keeps each song's last address), never in the cache.
//!
//! The music is a folder (~/Music/Jukebox, copied from the phone);
//! a song is known by its place in it, its moves told as the phone tells them (size and
//! length, src/lib/identity/plan.ts), and matched to the phone's by the phone's rules
//! (src/lib/backup/match.ts); the tags read are the phone's (title, artist, album, album artist,
//! track number, length) and, for the records, the disc and the year; its cover the one in
//! the file, else the folder's.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

/// A song's id on the desktop: the prefix keeps it apart from the phone's, which are
/// MediaStore's numbers (and `absent:`, `discover:`… for what has no file).
pub const ID_PREFIX: &str = "desktop:";

/// The files read as music, by their extension: what Android's MediaStore lists as audio on
/// the phone, and lofty reads.
pub const AUDIO: &[&str] = &["mp3", "flac", "m4a", "mp4", "aac", "ogg", "oga", "opus", "wav", "wv", "ape", "mpc", "aiff", "aif"];

/// One song as the library has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub id: String,
    /// Where it is, under the music folder.
    pub path: PathBuf,
    /// Its name and its folder as the phone writes them (DISPLAY_NAME, RELATIVE_PATH): the
    /// folder from the home folder down, with a slash at its end, `Music/Jukebox/`.
    pub filename: String,
    pub folder: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track: Option<u32>,
    /// Which disc of its record and in which year, as the file says: the phone has these only
    /// from its lookups (`track_metadata`), which come first where they say (albums::catalogued).
    pub disc: Option<u32>,
    pub year: Option<i32>,
    /// What kind of music the file says it is, or its corrections (the artists' map gathers
    /// artists by it).
    pub genre: Option<String>,
    pub duration_sec: f64,
    pub size: u64,
    /// When the file was last changed, in seconds: read again when it differs.
    pub modified: i64,
    /// When it came into the library, in milliseconds (DATE_ADDED on the phone): the file's own
    /// time, which a copy from the phone keeps, or when it was first seen if that is later.
    pub added_at: i64,
}

/// The cache of what the tags say (library.db), made again from the files whenever it is lost.
pub struct Cache {
    database: Connection,
}

/// The cache's shape, counted up whenever it changes: a cache of another shape is thrown away and
/// made again from the files (the disc and the year were added; the genre).
const CACHE_VERSION: i64 = 3;

const CACHE_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS files (
        id TEXT PRIMARY KEY NOT NULL,
        path TEXT NOT NULL UNIQUE,
        filename TEXT NOT NULL,
        folder TEXT NOT NULL,
        title TEXT NOT NULL,
        artist TEXT,
        album TEXT,
        album_artist TEXT,
        track INTEGER,
        disc INTEGER,
        year INTEGER,
        genre TEXT,
        duration_sec REAL NOT NULL,
        size INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        added_at INTEGER NOT NULL
    );
";

/// The cache made in its present shape ([CACHE_VERSION]): one of an older shape, which would not
/// read, thrown away first, every file read again on the next scan (the songs' ids are the
/// shared database's, not the cache's, and stay).
fn shape(database: &Connection) -> rusqlite::Result<()> {
    let version: i64 = database.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version != CACHE_VERSION {
        database.execute_batch("DROP TABLE IF EXISTS files")?;
    }
    database.execute_batch(CACHE_SCHEMA)?;
    database.execute_batch(&format!("PRAGMA user_version = {CACHE_VERSION}"))
}

impl Cache {
    pub fn open(path: &Path) -> rusqlite::Result<Cache> {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let database = Connection::open(path)?;
        database.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        shape(&database)?;
        Ok(Cache { database })
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn in_memory() -> rusqlite::Result<Cache> {
        let database = Connection::open_in_memory()?;
        shape(&database)?;
        Ok(Cache { database })
    }

    /// Every song, in the order they are kept (by path): the library's own orders sort them.
    pub fn tracks(&self) -> rusqlite::Result<Vec<Track>> {
        let mut query = self.database.prepare(
            "SELECT id, path, filename, folder, title, artist, album, album_artist, track,
                    duration_sec, size, modified, added_at, disc, year, genre FROM files ORDER BY path",
        )?;
        let rows = query.query_map([], |row| {
            Ok(Track {
                id: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
                filename: row.get(2)?,
                folder: row.get(3)?,
                title: row.get(4)?,
                artist: row.get(5)?,
                album: row.get(6)?,
                album_artist: row.get(7)?,
                track: row.get(8)?,
                duration_sec: row.get(9)?,
                size: row.get::<_, i64>(10)? as u64,
                modified: row.get(11)?,
                added_at: row.get(12)?,
                disc: row.get(13)?,
                year: row.get(14)?,
                genre: row.get(15)?,
            })
        })?;
        rows.collect()
    }

    /// The size and change time it has for each path, to tell what to read again.
    pub fn known(&self) -> rusqlite::Result<std::collections::HashMap<PathBuf, (u64, i64, String, i64)>> {
        let mut query = self.database.prepare("SELECT path, size, modified, id, added_at FROM files")?;
        let rows = query.query_map([], |row| {
            Ok((
                PathBuf::from(row.get::<_, String>(0)?),
                (row.get::<_, i64>(1)? as u64, row.get(2)?, row.get(3)?, row.get(4)?),
            ))
        })?;
        rows.collect()
    }

    pub fn put(&self, track: &Track) -> rusqlite::Result<()> {
        self.database.execute(
            "INSERT INTO files (id, path, filename, folder, title, artist, album, album_artist, track,
                                duration_sec, size, modified, added_at, disc, year, genre)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(path) DO UPDATE SET id = ?1, filename = ?3, folder = ?4, title = ?5,
                artist = ?6, album = ?7, album_artist = ?8, track = ?9, duration_sec = ?10,
                size = ?11, modified = ?12, added_at = ?13, disc = ?14, year = ?15, genre = ?16",
            params![
                track.id,
                track.path.to_string_lossy(),
                track.filename,
                track.folder,
                track.title,
                track.artist,
                track.album,
                track.album_artist,
                track.track,
                track.duration_sec,
                track.size as i64,
                track.modified,
                track.added_at,
                track.disc,
                track.year,
                track.genre
            ],
        )?;
        Ok(())
    }

    pub fn forget(&self, path: &Path) -> rusqlite::Result<()> {
        self.database.execute("DELETE FROM files WHERE path = ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    pub fn transaction<T>(&mut self, work: impl FnOnce(&Cache) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        self.database.execute_batch("BEGIN")?;
        match work(self) {
            Ok(done) => {
                self.database.execute_batch("COMMIT")?;
                Ok(done)
            }
            Err(error) => {
                let _ = self.database.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }
}

/// The ids the shared database holds: each song's last address (track_files), so that a file
/// keeps its id however often the cache is made again. A file the database has not had gets
/// the next desktop id.
pub struct Ids<'a> {
    database: &'a Connection,
    next: i64,
}

impl<'a> Ids<'a> {
    pub fn new(database: &'a Connection) -> rusqlite::Result<Ids<'a>> {
        // The highest number anything was ever filed under, not only what a file holds now: a
        // song deleted leaves its listens kept on purpose (and its being set aside), and a new
        // file given its number would take them as its own.
        let highest: Option<i64> = database.query_row(
            "SELECT max(CAST(substr(id, ?1) AS INTEGER)) FROM (
                SELECT track_id AS id FROM track_files UNION ALL SELECT track_id FROM plays
                UNION ALL SELECT track_id FROM skips UNION ALL SELECT track_id FROM playlist_tracks
                UNION ALL SELECT key FROM set_aside WHERE kind = 'track' UNION ALL SELECT track_id FROM tape_listens
             ) WHERE id LIKE ?2",
            params![ID_PREFIX.len() as i64 + 1, format!("{ID_PREFIX}%")],
            |row| row.get(0),
        )?;
        Ok(Ids { database, next: highest.unwrap_or(0) + 1 })
    }

    /// The id of the file [filename] in [folder]: the one it had, or a new one.
    pub fn of(&mut self, folder: &str, filename: &str) -> rusqlite::Result<String> {
        let known: Option<String> = self
            .database
            .query_row(
                "SELECT track_id FROM track_files WHERE folder = ?1 AND filename = ?2 AND track_id LIKE ?3",
                params![folder, filename, format!("{ID_PREFIX}%")],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = known {
            return Ok(id);
        }
        let id = format!("{ID_PREFIX}{}", self.next);
        self.next += 1;
        Ok(id)
    }

    /// Notes where [track] was seen now (track_files, as the phone keeps it).
    pub fn seen(&self, track: &Track, now_ms: i64) -> rusqlite::Result<()> {
        self.database.execute(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(track_id) DO UPDATE SET filename = ?2, folder = ?3, title = ?4, artist = ?5,
                duration_sec = ?6, size = ?7, seen_at = ?8",
            params![
                track.id,
                track.filename,
                track.folder,
                track.title,
                track.artist,
                track.duration_sec,
                track.size as i64,
                now_ms
            ],
        )?;
        Ok(())
    }
}

/// The names a folder of tapes goes by, in the app's languages (TAPE_FOLDERS on the phone).
pub const TAPE_FOLDERS: &[&str] =
    &["tapes", "kasetler", "kassetten", "casetes", "cassettes", "cassette", "fitas", "カセット", "кассеты", "磁带"];

/// Whether a song in [folder] is a tape (isTapeFolder, src/lib/tapes/rule.ts): the first folder
/// under the library's [root] is one of the tapes' names, whatever is under that.
pub fn is_tape(folder: &str, root: &str) -> bool {
    let base = root.trim_matches('/').to_lowercase();
    let path = folder.trim_start_matches('/').to_lowercase();
    let under = if base.is_empty() { Some(path.as_str()) } else { path.strip_prefix(&format!("{base}/")) };
    let Some(under) = under else { return false };
    let first = under.split('/').next().unwrap_or("");
    TAPE_FOLDERS.contains(&first)
}

/// The folder a file is in, as the phone writes it: from the home folder down, slashes between,
/// one at the end (`Music/Jukebox/`); from the root where it is not under the home folder.
pub fn folder_of(file: &Path, home: &Path) -> String {
    let parent = file.parent().unwrap_or(Path::new(""));
    let from = parent.strip_prefix(home).unwrap_or(parent);
    let mut folder: String = from
        .components()
        .filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    folder.push('/');
    folder
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The library made to try the views (data/library.json, from scripts/export-phone.mjs), with
/// what the phone made of it, for the tests of albums.rs, artists.rs, folders.rs and tapes.rs.
#[cfg(any(test, feature = "testing"))]
pub mod phone {
    use super::Track;

    pub fn data() -> serde_json::Value {
        serde_json::from_str(include_str!("../data/library.json")).expect("data/library.json reads")
    }

    /// Its songs as the desktop reads them, the tapes among them.
    pub fn tracks() -> Vec<Track> {
        data()["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| Track {
                genre: None,
                id: t["id"].as_str().unwrap().into(),
                path: Default::default(),
                filename: t["filename"].as_str().unwrap().into(),
                folder: t["folder"].as_str().unwrap().into(),
                title: t["title"].as_str().unwrap().into(),
                artist: t["artist"].as_str().map(String::from),
                album: t["album"].as_str().map(String::from),
                album_artist: t["albumArtist"].as_str().map(String::from),
                track: t["trackNumber"].as_u64().map(|n| n as u32),
                duration_sec: t["durationSec"].as_f64().unwrap(),
                size: 0,
                modified: 0,
                added_at: t["addedAt"].as_i64().unwrap_or(0),
                disc: t["discNumber"].as_u64().map(|n| n as u32),
                year: t["year"].as_i64().map(|n| n as i32),
            })
            .collect()
    }

    /// The songs, and the tapes apart, as the phone parts them.
    pub fn music_and_tapes() -> (Vec<Track>, Vec<Track>) {
        let root = data()["root"].as_str().unwrap().to_string();
        tracks().into_iter().partition(|t| !super::is_tape(&t.folder, &root))
    }

    /// The ids of [tracks].
    pub fn ids(tracks: &[Track]) -> Vec<String> {
        tracks.iter().map(|t| t.id.clone()).collect()
    }

    /// A list of strings in the phone's answer.
    pub fn strings(value: &serde_json::Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_folder_as_the_phone_does() {
        let home = Path::new("/home/someone");
        assert_eq!(folder_of(Path::new("/home/someone/Music/Jukebox/a.mp3"), home), "Music/Jukebox/");
        assert_eq!(folder_of(Path::new("/home/someone/Music/Jukebox/Tapes/b.mp3"), home), "Music/Jukebox/Tapes/");
        assert_eq!(folder_of(Path::new("/srv/music/c.mp3"), home), "srv/music/");
    }

    /// Windows' backslashes and drive become the phone's slashes, as on Linux.
    #[test]
    #[cfg(windows)]
    fn writes_a_windows_folder_as_the_phone_does() {
        let home = Path::new(r"C:\Users\someone");
        assert_eq!(folder_of(Path::new(r"C:\Users\someone\Music\Jukebox\a.mp3"), home), "Music/Jukebox/");
        assert_eq!(folder_of(Path::new(r"D:\Music\Tapes\b.mp3"), home), "Music/Tapes/");
    }

    /// The phone's rule, as its tests try it: under the root, the first folder, any language,
    /// any case; not deeper, not outside the root.
    #[test]
    fn tells_a_tape_as_the_phone_does() {
        assert!(is_tape("Music/Jukebox/Tapes/", "Music/Jukebox"));
        assert!(is_tape("Music/Jukebox/Tapes/The Art of War/", "Music/Jukebox"));
        assert!(is_tape("Music/Jukebox/KASETLER/", "/Music/Jukebox/"));
        assert!(is_tape("Music/Jukebox/カセット/a/", "Music/Jukebox"));
        assert!(!is_tape("Music/Jukebox/", "Music/Jukebox"));
        assert!(!is_tape("Music/Jukebox/Rock/Tapes/", "Music/Jukebox"));
        assert!(!is_tape("Music/Tapes/", "Music/Jukebox"));
        assert!(is_tape("Tapes/", ""));
    }

    /// A cache of an older shape (before the disc and the year) is made again, not read wrong.
    #[test]
    fn a_cache_of_another_shape_is_made_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE files (id TEXT PRIMARY KEY NOT NULL, path TEXT NOT NULL UNIQUE, filename TEXT NOT NULL,
                folder TEXT NOT NULL, title TEXT NOT NULL, artist TEXT, album TEXT, album_artist TEXT, track INTEGER,
                duration_sec REAL NOT NULL, size INTEGER NOT NULL, modified INTEGER NOT NULL, added_at INTEGER NOT NULL);
             INSERT INTO files VALUES ('desktop:1', '/a.mp3', 'a.mp3', 'Music/', 'A', NULL, NULL, NULL, 1, 1, 1, 1, 1);",
        )
        .unwrap();
        drop(old);
        let cache = Cache::open(&path).unwrap();
        assert!(cache.tracks().unwrap().is_empty(), "read again from the files");
        let song = Track { id: "desktop:1".into(), path: "/a.mp3".into(), title: "A".into(), disc: Some(2), year: Some(1999), ..Track::default() };
        cache.put(&song).unwrap();
        drop(cache);
        assert_eq!(Cache::open(&path).unwrap().tracks().unwrap(), vec![song], "and kept in its new shape");
    }

    #[test]
    fn keeps_an_id_and_gives_the_next_to_what_is_new() {
        let database = Connection::open_in_memory().unwrap();
        crate::db::migrate(&database).unwrap();
        // A phone's id in the shared table is never taken for the desktop's.
        database
            .execute("INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at) VALUES ('5123', 'x.mp3', 'Music/Jukebox/', 'X', NULL, 1, 1, 1)", [])
            .unwrap();
        let mut ids = Ids::new(&database).unwrap();
        let first = ids.of("Music/Jukebox/", "a.mp3").unwrap();
        assert_eq!(first, "desktop:1");
        let track = Track {
            genre: None,
            id: first.clone(),
            path: "a.mp3".into(),
            filename: "a.mp3".into(),
            folder: "Music/Jukebox/".into(),
            title: "A".into(),
            artist: None,
            album: None,
            album_artist: None,
            track: None,
            duration_sec: 1.,
            size: 1,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        };
        ids.seen(&track, 1).unwrap();
        let mut again = Ids::new(&database).unwrap();
        assert_eq!(again.of("Music/Jukebox/", "a.mp3").unwrap(), "desktop:1");
        assert_eq!(again.of("Music/Jukebox/", "x.mp3").unwrap(), "desktop:2");
        // A song deleted is written down no more, but its listens are kept: its number is not
        // given again.
        database.execute("INSERT INTO plays (track_id, title, started_at, seconds_played, completed) VALUES ('desktop:7', 'Gone', 1, 1, 1)", []).unwrap();
        database.execute("DELETE FROM track_files WHERE track_id = 'desktop:1'", []).unwrap();
        assert_eq!(Ids::new(&database).unwrap().of("Music/Jukebox/", "new.mp3").unwrap(), "desktop:8");
    }
}
