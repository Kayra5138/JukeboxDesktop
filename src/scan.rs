//! Reading the music folder into the library: every audio file under it, its tags read again
//! only when it has changed (its size or its time), what has gone taken out of the cache. A
//! song's id is the shared database's (library.rs, Ids); where each file was seen is noted
//! there as the phone notes it, for a move to be told later as the phone tells one.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::prelude::*;
use rayon::prelude::*;
use rusqlite::Connection;
use walkdir::WalkDir;

use crate::library::{AUDIO, Cache, Ids, Track, folder_of, now_ms};

/// What a scan did.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    /// Files read for the first time or again.
    pub read: usize,
    /// Files as they were, not read.
    pub kept: usize,
    /// Files gone since the last scan.
    pub gone: usize,
    /// Files whose tags could not be read: listed by their name, as MediaStore lists them.
    pub unread: Vec<PathBuf>,
}

/// Reads the music folder [root] into [cache], ids from [shared]; [home] is where folders are
/// written from (`Music/Jukebox/`).
pub fn scan(root: &Path, home: &Path, shared: &Connection, cache: &mut Cache) -> rusqlite::Result<Report> {
    let mut report = Report::default();
    let known = cache.known()?;
    let found: Vec<(PathBuf, u64, i64)> = WalkDir::new(root)
        .follow_links(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && is_audio(entry.path()))
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            Some((entry.into_path(), meta.len(), modified))
        })
        .collect();

    // What changed, read side by side: the tags are most of the time a scan takes.
    let changed: Vec<&(PathBuf, u64, i64)> = found
        .iter()
        .filter(|(path, size, modified)| {
            !matches!(known.get(path), Some((s, m, _, _)) if s == size && m == modified)
        })
        .collect();
    let read: Vec<(PathBuf, Result<Tags, ()>)> =
        changed.par_iter().map(|(path, _, _)| (path.clone(), read_tags(path).map_err(|_| ()))).collect();

    let now = now_ms();
    let mut ids = Ids::new(shared)?;
    shared.execute_batch("BEGIN")?;
    let written = cache.transaction(|cache| {
        for ((path, size, modified), (_, tags)) in changed.iter().zip(&read) {
            let filename = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let folder = folder_of(path, home);
            let id = ids.of(&folder, &filename)?;
            // When it came: its own time (a copy from the phone keeps the phone's), or when it
            // was first seen, if that was earlier.
            let first_seen = known.get(path).map_or(now, |(_, _, _, added)| *added);
            let added_at = (modified * 1000).min(first_seen);
            let tags = tags.clone().unwrap_or_else(|()| {
                report.unread.push(path.clone());
                Tags::default()
            });
            let track = Track {
                id,
                path: path.clone(),
                title: tags.title.unwrap_or_else(|| stem(&filename)),
                filename,
                folder,
                artist: tags.artist,
                album: tags.album,
                album_artist: tags.album_artist,
                track: tags.track,
                disc: tags.disc,
                year: tags.year,
                genre: tags.genre,
                duration_sec: tags.duration_sec,
                size: *size,
                modified: *modified,
                added_at,
            };
            cache.put(&track)?;
            ids.seen(&track, now)?;
            report.read += 1;
        }
        report.kept = found.len() - changed.len();
        let present: HashSet<&PathBuf> = found.iter().map(|(path, _, _)| path).collect();
        for path in known.keys().filter(|path| !present.contains(path)) {
            cache.forget(path)?;
            report.gone += 1;
        }
        Ok(())
    });
    match written {
        Ok(()) => shared.execute_batch("COMMIT")?,
        Err(error) => {
            let _ = shared.execute_batch("ROLLBACK");
            return Err(error);
        }
    }
    Ok(report)
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO.iter().any(|a| a.eq_ignore_ascii_case(e)))
}

/// A file's name without its extension: its title where its tags have none, as MediaStore
/// gives one.
fn stem(filename: &str) -> String {
    Path::new(filename).file_stem().map_or(filename.to_string(), |s| s.to_string_lossy().into_owned())
}

/// What is read from a file's tags: the phone's fields (MediaStore's TITLE, ARTIST, ALBUM,
/// album_artist, TRACK, DURATION), and the disc and year its records are ordered and dated by
/// where its lookups have said nothing (albums::catalogued); its genre (GENRE), which the artists'
/// map gathers by.
#[derive(Debug, Clone, Default)]
struct Tags {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    track: Option<u32>,
    disc: Option<u32>,
    year: Option<i32>,
    genre: Option<String>,
    duration_sec: f64,
}

/// How long the audio file at [path] is, in seconds, as a scan reads it; none where it does not
/// read (a received file meeting one in its place, sync::transfer).
pub fn duration_of(path: &Path) -> Option<f64> {
    read_tags(path).ok().map(|tags| tags.duration_sec)
}

fn read_tags(path: &Path) -> Result<Tags, lofty::error::FileParseError> {
    let file = lofty::read_from_path(path)?;
    let duration_sec = file.properties().duration().as_secs_f64();
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Ok(Tags { duration_sec, ..Tags::default() });
    };
    let text = |value: Option<std::borrow::Cow<str>>| {
        value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    };
    Ok(Tags {
        title: text(tag.title()),
        artist: text(tag.artist()),
        album: text(tag.album()),
        album_artist: tag.get_string(ItemKey::AlbumArtist).map(str::trim).filter(|v| !v.is_empty()).map(String::from),
        track: tag.track(),
        disc: tag.disk().filter(|&n| n > 0),
        year: tag.date().map(|date| i32::from(date.year)).filter(|&year| year > 0),
        genre: text(tag.genre()),
        duration_sec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of silence as a WAV file: audio with no tags, which lofty reads.
    fn wav(path: &Path) {
        let rate: u32 = 8000;
        let data = vec![0u8; rate as usize];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes()); // a byte a sample
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn reads_what_changed_and_keeps_ids_when_the_cache_is_lost() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("Music/Jukebox");
        std::fs::create_dir_all(root.join("Tapes")).unwrap();
        wav(&root.join("One Song.wav"));
        wav(&root.join("Tapes/A Tape.wav"));
        std::fs::write(root.join("cover.txt"), "not music").unwrap();

        let shared = Connection::open_in_memory().unwrap();
        crate::db::migrate(&shared).unwrap();
        let mut cache = Cache::in_memory().unwrap();

        let first = scan(&root, home.path(), &shared, &mut cache).unwrap();
        assert_eq!((first.read, first.kept, first.gone), (2, 0, 0));
        let tracks = cache.tracks().unwrap();
        let song = tracks.iter().find(|t| t.filename == "One Song.wav").unwrap();
        // No tags: its name from the file's, as MediaStore gives it; its folder as the phone writes it.
        assert_eq!(song.title, "One Song");
        assert_eq!(song.folder, "Music/Jukebox/");
        assert!((song.duration_sec - 1.).abs() < 0.01, "{}", song.duration_sec);
        let tape = tracks.iter().find(|t| t.filename == "A Tape.wav").unwrap();
        assert_eq!(tape.folder, "Music/Jukebox/Tapes/");

        // Nothing changed: nothing read again.
        let second = scan(&root, home.path(), &shared, &mut cache).unwrap();
        assert_eq!((second.read, second.kept, second.gone), (0, 2, 0));

        // The cache lost: made again from the files, every song with the id it had.
        let mut fresh = Cache::in_memory().unwrap();
        scan(&root, home.path(), &shared, &mut fresh).unwrap();
        let ids = |c: &Cache| {
            let mut v: Vec<(String, String)> = c.tracks().unwrap().into_iter().map(|t| (t.filename, t.id)).collect();
            v.sort();
            v
        };
        assert_eq!(ids(&cache), ids(&fresh));

        // A file gone: out of the library, its id still noted where it was last seen.
        std::fs::remove_file(root.join("One Song.wav")).unwrap();
        let third = scan(&root, home.path(), &shared, &mut cache).unwrap();
        assert_eq!(third.gone, 1);
        assert_eq!(cache.tracks().unwrap().len(), 1);
        let noted: i64 = shared
            .query_row("SELECT count(*) FROM track_files WHERE filename = 'One Song.wav'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(noted, 1);
    }
}
