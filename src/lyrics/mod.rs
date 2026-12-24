//! The words of the song the player shows, as the phone has them (src/lib/lyrics/useLyrics.ts):
//! words somebody chose win; then words in the file itself and a `.lrc` beside it, looked at
//! every time a song is shown, being cheap and how a `.lrc` copied in yesterday comes to replace
//! what LRCLIB said last month; then LRCLIB, asked once and kept, a miss for a month and a
//! failure to reach it for an hour. All of it is kept in the shared database as the phone keeps
//! it (store.rs), and asked only while the words are shown, as on the phone.
//!
//! The deciding is ported from the phone file for file and held to its answers (data/lyrics.json):
//! lrc.rs, local.rs, decode.rs, offset.rs, lrclib.rs; the reading of a file's tags (embedded.rs)
//! is the phone's native reader, with lofty for TagLib. The errands, a thread for each song
//! shown, what it finds handed to the window, the line sung worked out as the song goes, are the
//! window's (crates/app, lyrics/).

mod decode;
mod embedded;
pub mod local;
pub mod lrc;
pub mod lrclib;
pub mod offset;
pub mod store;
pub mod translate;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::library::{Track, is_tape};
use crate::{db, places, settings};
pub use local::Lyrics;
use local::{FolderFile, Found, Kept, Settled, Source};
use store::Stored;

/// The phone's key for the folders of `.lrc` files (SETTINGS.lyricsFolders), chosen in Settings
/// (crates/app, lyrics/folders.rs).
pub const FOLDERS: &str = "lyrics:folders";

/// The largest file beside a song that is read as its words (LARGEST_WORDS on the phone).
pub const LARGEST_WORDS: u64 = 512 * 1024;

/// Which song's words are wanted now, counted: a thread asking about one gone by stops at its
/// next request and says nothing (the phone's AbortController).
pub static ASKING: AtomicU64 = AtomicU64::new(0);

/// How many timed lines words have, as the phone counts them under its Lyrics tab (parseLrc).
pub fn timed_lines(synced: &str) -> usize {
    lrc::parse_lrc(synced).len()
}


/// What the asking has to say to the window.
pub enum Said {
    Looking,
    Nothing,
    Words(Stored),
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The phone's cascade for one song (useLyrics), told to the window as it goes.
pub fn words_for(track: &Track, asking: u64, tell: &dyn Fn(Said)) -> rusqlite::Result<()> {
    let shared = db::open(&places::database())?;
    // A tape has no words to look up: its captions are shown there, where it has some.
    if is_tape(&track.folder, &places::root(&shared)) {
        let lines = crate::tapes::captions::source_of(&track.id).and_then(|source| crate::tapes::captions::read(&track.id, &source));
        let words = lines.as_deref().and_then(crate::tapes::captions::words_of);
        tell(words.map_or(Said::Nothing, |lyrics| Said::Words(Stored { lyrics, fetched_at: 0, source: Source::Manual, offset_ms: 0 })));
        return Ok(());
    }
    let stored = store::read(&shared, &track.id)?;
    // Words somebody chose are the end of it: nothing here or off it replaces them.
    if let Some(stored) = stored.clone().filter(|s| s.source == Source::Manual) {
        tell(Said::Words(stored));
        return Ok(());
    }
    // What is stored is shown at once while the file and its folder are looked at.
    tell(stored.clone().map_or(Said::Looking, Said::Words));
    let found = read_local(track);
    let kept = stored.as_ref().map(|s| Kept { lyrics: &s.lyrics, source: s.source });
    match local::settle(kept, found) {
        Settled::Write(found) => {
            store::write_local(&shared, &track.id, &found, now_ms())?;
            tell(store::read(&shared, &track.id)?.map_or(Said::Nothing, Said::Words));
            return Ok(());
        }
        Settled::Keep => {
            tell(stored.map_or(Said::Nothing, Said::Words));
            return Ok(());
        }
        // Words from a file that no longer has them go, and the song is asked about as new.
        Settled::Forget => store::clear(&shared, &track.id)?,
        Settled::Ask => {}
    }
    if !store::should_fetch(&shared, &track.id, now_ms())? {
        tell(Said::Nothing);
        return Ok(());
    }
    tell(Said::Looking);
    let query = lrclib::Query {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_sec: Some(track.duration_sec).filter(|d| *d > 0.),
    };
    let stopped = || ASKING.load(Ordering::SeqCst) != asking;
    match lrclib::fetch_lyrics(&query, &mut |path| lrclib::ask_lrclib(path, &stopped)) {
        Ok(found) => {
            // Kept even when empty, so a song without words is asked about once, not every play.
            store::write_lookup(&shared, &track.id, found.as_ref(), now_ms())?;
            let words = found.map(|lyrics| Stored { lyrics, fetched_at: now_ms(), source: Source::Lookup, offset_ms: 0 });
            tell(words.map_or(Said::Nothing, Said::Words));
        }
        // Not an answer about the song, but kept, so a computer offline does not ask on every play.
        Err(lrclib::Failure::Unreachable) => {
            store::write_unreachable(&shared, &track.id, now_ms())?;
            tell(Said::Nothing);
        }
        Err(lrclib::Failure::Refused) => tell(Said::Nothing),
        Err(lrclib::Failure::Stopped) => {}
    }
    Ok(())
}

/// The words of a song that has just come into the library, found as the phone's describeTrack
/// finds them after a download: words somebody chose are left alone; words on the computer (the
/// file's own, or a `.lrc` beside it) come before LRCLIB, which is not asked about a song whose
/// words are already in hand; LRCLIB's answer is kept, even an empty one. Best-effort: nothing
/// here fails the download, and a song LRCLIB could not be reached for is asked about when it is
/// played. Done on the thread it is asked on.
pub fn describe_words(track: &Track) {
    let Ok(shared) = db::open(&places::database()) else { return };
    if is_tape(&track.folder, &places::root(&shared)) {
        return;
    }
    if store::read(&shared, &track.id).ok().flatten().is_some_and(|stored| stored.source == Source::Manual) {
        return;
    }
    if let Some(found) = read_local(track) {
        let _ = store::write_local(&shared, &track.id, &found, now_ms());
        return;
    }
    let query = lrclib::Query {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_sec: Some(track.duration_sec).filter(|d| *d > 0.),
    };
    if let Ok(found) = lrclib::fetch_lyrics(&query, &mut |path| lrclib::ask_lrclib(path, &|| false)) {
        let _ = store::write_lookup(&shared, &track.id, found.as_ref(), now_ms());
    }
}

/// The words on the computer for [track], none where there are none (readLocalLyrics): its own
/// file first, then a `.lrc` beside it. Never fails: a source that cannot be read has nothing to
/// say. Also what a search by hand offers first, on the song's Lyrics tab.
pub fn read_local(track: &Track) -> Option<Found> {
    let in_file = embedded::read(&track.path).and_then(|said| local::embedded_lyrics(Some(&said)));
    if let Some(lyrics) = in_file {
        return Some(Found { lyrics, source: Source::File });
    }
    beside(track).map(|lyrics| Found { lyrics, source: Source::Lrc })
}

/// A folder named in `lyrics:folders` as a place on this computer: a `file://` address or a
/// path. The phone's own (`content://`) are its, and nothing here.
pub fn folder_path(uri: &str) -> Option<PathBuf> {
    if uri.starts_with("file:") {
        return url::Url::parse(uri).ok()?.to_file_path().ok();
    }
    Some(PathBuf::from(uri)).filter(|path| path.is_absolute())
}

/// The words in the file beside [track] that holds them, if its folder is one of those the
/// setting names (the phone reads only folders it was given).
pub fn beside(track: &Track) -> Option<local::Lyrics> {
    let raw = settings::read(FOLDERS);
    let folder = track.path.parent()?;
    let granted = local::read_folders(raw.as_deref())
        .iter()
        .filter_map(|f| folder_path(&f.uri))
        .any(|granted| folder.starts_with(&granted));
    if !granted {
        return None;
    }
    let files = siblings(folder);
    let file = local::sibling_for(&track.filename, &files)?;
    let bytes = read_small(&folder.join(&file.name))?;
    local::as_lyrics(&decode::decode_lyrics_file(&bytes)?)
}

/// The files in [folder] that could be a song's words: a `.lrc` or a `.txt` no larger than
/// any words are (mayHoldWords).
pub fn siblings(folder: &Path) -> Vec<FolderFile> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            let name = entry.file_name().into_string().ok()?;
            let lower = name.to_lowercase();
            let words = (lower.ends_with(".lrc") || lower.ends_with(".txt")) && meta.len() <= LARGEST_WORDS;
            words.then_some(FolderFile { name, size: Some(meta.len()) })
        })
        .collect()
}

/// A file's bytes, none where it cannot be read or is too large to be anybody's words.
pub fn read_small(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut held = Vec::new();
    std::fs::File::open(path).ok()?.take(LARGEST_WORDS + 1).read_to_end(&mut held).ok()?;
    (held.len() as u64 <= LARGEST_WORDS).then_some(held)
}

/// Where the words came from, under the last of them (`lyrics.from`), in the language in use;
/// none for words somebody chose.
pub fn origin(source: Source) -> String {
    let key = match source {
        Source::File => "file",
        Source::Lrc => "lrc",
        Source::Lookup => "lookup",
        Source::Manual => return String::new(),
    };
    crate::words::tab().lyrics_from.get(key).cloned().unwrap_or_default()
}
