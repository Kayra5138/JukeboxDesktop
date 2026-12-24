//! A song's details, to read and to put right, as the phone has them (its details screen,
//! components/details, lib/metadata, db/metadata.ts, db/tags.ts, lib/filetags): what the file
//! says, what the shared database keeps over it (`track_metadata`, `track_tags`), how it has been
//! listened to, and the file's own facts; a lookup of its names (Apple and MusicBrainz asked at
//! once, Apple's answer put in while MusicBrainz is still asked) and of its tags; Save writing
//! the row the phone writes, as somebody's own; and, on a button of its own, the details written
//! into the file itself.
//!
//! The deciding is the phone's, ported file for file and held to its answers (data/details.json):
//! genres.rs, musicbrainz.rs, itunes.rs, single.rs, edit.rs, store.rs, filetags.rs. The errands,
//! the page opened over the tab the song was in, the lookups on threads of their own, what they
//! found handed to the window, are the window's (crates/app, details/).
//!
//! The way in, for whatever opens a song's details (the song menu): `Details.open(id)` in Slint,
//! [open] in Rust.

pub mod artist_photo;
pub mod cover;
pub mod edit;
pub mod filetags;
pub mod genres;
pub mod itunes;
pub mod musicbrainz;
pub mod single;
pub mod store;
pub mod words;
#[cfg(test)]
mod tests;

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::library::Track;
use crate::settings;
use crate::web::{self, Failure, Pacer};
use edit::{FileSays, Names};

/// What a song is looked up by: its names as they stand, and its length.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Asked {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_sec: f64,
}

/// How a catalogue is asked: a request for an address, and a wait that can be called off.
/// Passed in, so that the deciding can be held to the phone's answers without the network.
#[derive(Clone, Copy)]
pub struct Asking<'a> {
    pub ask: &'a (dyn Fn(&str) -> Result<Value, Failure> + Sync),
    pub wait: &'a (dyn Fn(Duration) -> Result<(), Failure> + Sync),
}

/// Each service's turns, whoever asks, for as long as the app runs.
static BRAINZ_TURNS: Pacer = Pacer::new(musicbrainz::REQUEST_INTERVAL);
static APPLE_TURNS: Pacer = Pacer::new(itunes::REQUEST_INTERVAL);
static BRAINZ_KEPT: LazyLock<Mutex<musicbrainz::Caches>> = LazyLock::new(Mutex::default);

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Which writing a name found in two is shown in, as the phone's setting says (`ui:scriptNames`).
pub fn names() -> Names {
    if settings::read("ui:scriptNames").as_deref() == Some("original") { Names::Original } else { Names::Latin }
}

/// What each song's file says, by its id, as the library was last read: the library itself is
/// shown as the corrections and lookups say (library_shown), and whatever weighs a correction
/// against the file reads the file's own words here.
static FILES: LazyLock<std::sync::RwLock<std::collections::HashMap<String, FileSays>>> = LazyLock::new(Default::default);

/// What [track]'s file says: as it was read, where the library has been shown since (its
/// corrections laid over it), else what [track] itself says.
pub fn file_says(track: &Track) -> FileSays {
    if let Some(said) = FILES.read().unwrap_or_else(|p| p.into_inner()).get(&track.id) {
        return said.clone();
    }
    own_says(track)
}

fn own_says(track: &Track) -> FileSays {
    FileSays {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        album_artist: track.album_artist.clone(),
        track_number: track.track.map(i64::from),
    }
}

/// The library as it is shown (the rest of a record found and corrected on the
/// phone stood outside its record here): each song as its corrections and lookups say, as the
/// phone's mergeMetadata has it everywhere (covers::spread::shown, which the details' rules make
/// up), its disc and year from them too where they say one; what the files themselves said kept
/// for file_says. [tracks] as read from the files.
pub fn library_shown(tracks: Vec<Track>, db: &rusqlite::Connection) -> Vec<Track> {
    let rows = store::read_all(db).unwrap_or_default();
    let names = names();
    let mut files = std::collections::HashMap::with_capacity(tracks.len());
    let shown = tracks
        .into_iter()
        .map(|track| {
            files.insert(track.id.clone(), own_says(&track));
            let row = rows.get(&track.id);
            let said = row.filter(|row| !row.not_found());
            let mut shown = crate::covers::spread::shown_from(&track, &own_says(&track), row, names);
            shown.disc = said.and_then(|row| row.disc_number).and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0).or(track.disc);
            shown.year = said.and_then(|row| row.year).and_then(|n| i32::try_from(n).ok()).filter(|&n| n > 0).or(track.year);
            shown.genre = said.and_then(|row| row.genre.clone()).filter(|genre| !genre.trim().is_empty()).or(track.genre.clone());
            shown
        })
        .collect();
    *FILES.write().unwrap_or_else(|p| p.into_inner()) = files;
    shown
}

/// The two catalogues as the app asks them, each at its own pace whoever asks (the details, a
/// run of lookups), all of it called off once [stopped] says so.
pub fn catalogues_until(
    stopped: &(dyn Fn() -> bool + Sync),
    work: impl FnOnce(&musicbrainz::MusicBrainz, &itunes::Itunes),
) {
    let brainz = move |url: &str| {
        BRAINZ_TURNS.turn(&stopped)?;
        web::get_json(url)
    };
    let apple = move |url: &str| {
        APPLE_TURNS.turn(&stopped)?;
        web::get_json(url)
    };
    let wait = move |how_long: Duration| web::wait(how_long, &stopped);
    let brainz = musicbrainz::MusicBrainz { asking: Asking { ask: &brainz, wait: &wait }, caches: &BRAINZ_KEPT };
    let apple = itunes::Itunes { asking: Asking { ask: &apple, wait: &wait } };
    work(&brainz, &apple);
}

