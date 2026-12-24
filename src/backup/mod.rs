//! A backup of everything kept, taken out and brought in, as the phone's src/lib/backup does it:
//! either app brings in the other's backup, the desktop's written as the phone writes its own.
//! Brought in, its file is read, its songs found in the desktop's library, its tables
//! re-addressed to the desktop's ids and merged into the shared database, its covers kept beside
//! the database; taken out, everything the tables mention is described for the other side to find
//! (export).
//!
//! The decisions are in the files beside this one, ported from the phone's and tried by its
//! tests: what a backup is (format), which song is which (matching), what is kept when two
//! versions disagree (apply), how tables are read and written (store), what goes out (export);
//! the zip is archive. This file is the errands, in the order the phone runs them
//! (openBackup, then applyBackup once asked); asking and saying so are the window's (crates/app,
//! backup/).
//!
//! As on the phone, a backup is opened and looked at first and nothing changes until the question
//! is answered (BackupSheet): a database holding something is asked whether to merge the backup in
//! (nothing here is removed) or to replace what is here with it; one holding nothing is asked only
//! whether to import it, which is the replace. Importing the same backup twice by merging changes
//! nothing the second time. Of what the player keeps for itself, the sound (crossfade, effects,
//! equalizer, loudness) is brought in with a backup that replaces, as the phone brings its sound in
//! only then (writeSound); where tapes were left is brought in either way, beside what is here or in
//! its place, and the tapes' switches with a backup that replaces (writeTapes).

pub mod apply;
pub mod archive;
pub mod export;
pub mod format;
pub mod matching;
pub mod store;

use std::path::Path;

use rusqlite::{Connection, TransactionBehavior};
use unicode_normalization::UnicodeNormalization;

use apply::Summary;
pub use apply::join_songs;
pub use format::{Cell, Row, Tables};
pub use store::Mode;

use crate::audio::shaping;
use crate::audio::transitions::Transitions;
use crate::library::Track;
use crate::tapes::places::{Places, TapePlace};
use crate::{db, library, places};

/// JavaScript's trim(): its white space and line ends, and the byte-order mark, which Rust's
/// does not count, without the next-line character, which Rust's does.
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// Text as the backup compares it (fold in match.ts and apply.ts): the same letters written
/// one way (NFKC), the ends trimmed, lowered. Nothing is the empty text.
pub(crate) fn fold(value: Option<&str>) -> String {
    let composed: String = value.unwrap_or("").nfkc().collect();
    js_trim(&composed).to_lowercase()
}

/// What an import did.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub summary: Summary,
    pub mode: Mode,
}

/// Why an import did not happen: a backup that will not be read (said as it is), or one that
/// could not be written (said as the phone says it: nothing was changed).
#[derive(Debug, Clone, PartialEq)]
pub enum Refused {
    Unread(String),
    Unwritten(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unread(reason) => f.write_str(reason),
            // t.settings.importBackup.refused, of this computer: the desktop's own words.
            Refused::Unwritten(reason) => f.write_str(&crate::words::put(&crate::words::own("refused"), &[("reason", reason)])),
        }
    }
}

/// The words of a backup taken out and brought in (the words' `backup`: the phone's own).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub export_all: DataRow,
    pub import_backup: DataRow,
    pub saved: String,
    pub imported: String,
    pub importing: String,
    pub question: String,
    pub made: Made,
    pub listens: crate::words::Counted,
    pub tagged: crate::words::Counted,
    pub with_lyrics: crate::words::Counted,
    pub followed: crate::words::Counted,
    pub songs: crate::words::Counted,
    pub merge: String,
    pub replace: String,
    pub import: String,
    pub not_a_backup: String,
    pub newer: String,
    pub unreadable: String,
    pub failed: String,
}

/// A row of Your data: its name and what it does (settings.exportAll, settings.importBackup);
/// what is said when it fails, where it says so.
#[derive(serde::Deserialize)]
pub struct DataRow {
    pub title: String,
    pub note: String,
    #[serde(default)]
    pub failed: String,
}

/// When a backup was made and by which app, as far as it says (backup.made).
#[derive(serde::Deserialize)]
pub struct Made {
    pub both: String,
    pub undated: String,
    pub unsigned: String,
    pub neither: String,
}

/// The words of Your data's backup, in the language in use.
pub fn said() -> std::sync::Arc<Said> {
    crate::words::part("backup")
}

/// The import failed (settings.importBackup.failed).
fn failed() -> String {
    crate::words::part::<Said>("backup").failed.clone()
}

/// A backup that has been read and looked at, and not yet acted on (Opened): its pictures wait in
/// the staging folder it was opened into.
pub struct Opened {
    backup: format::Backup,
    /// Which library track each of the backup's songs is here.
    to: std::collections::HashMap<String, String>,
    pub summary: Summary,
    /// Whether the database already holds something an import could overwrite.
    pub occupied: bool,
}

/// Reads the backup at [file], leaving its pictures in [staging], and says what is in it and how
/// many of its songs are among [library] (openBackup). Nothing is changed.
pub fn open(file: &Path, shared: &Connection, library: &[Track], staging: &Path) -> Result<Opened, Refused> {
    let _ = std::fs::remove_dir_all(staging);
    std::fs::create_dir_all(staging).map_err(|_| Refused::Unread(failed()))?;
    let opened = (|| {
        let document = archive::read(file, staging)?;
        format::parse_backup(&document)
    })();
    let backup = match opened {
        Ok(backup) => backup,
        Err(error) => {
            let _ = std::fs::remove_dir_all(staging);
            return Err(Refused::Unread(error.0));
        }
    };
    // Matched against everything under the music folder, tapes too.
    let local: Vec<matching::LocalTrack> = library.iter().map(matching::LocalTrack::from).collect();
    let to = matching::match_tracks(&backup.tracks, &local);
    let summary = apply::summarise(&backup.tables, &to);
    let occupied = store::holds_anything(shared).map_err(|error| {
        eprintln!("the database could not be read for the import: {error}");
        Refused::Unwritten(failed())
    })?;
    Ok(Opened { backup, to, summary, occupied })
}

/// Brings an opened backup into [shared] (applyBackup): merged in, or in place of what is here;
/// with no [mode], replacing where the database holds nothing and merging where it holds
/// something, which is what the one question the phone asks of an empty one comes to. Its
/// pictures go to [artwork] from [staging] first: a cover that turns up without its row is
/// harmless, a row without its cover is not. Everything written to the database is written in
/// one transaction or not at all.
pub fn bring_in(opened: Opened, mode: Option<Mode>, shared: &mut Connection, artwork: &Path, staging: &Path, kept: &Kept) -> Result<Outcome, Refused> {
    let Opened { backup, to, summary, .. } = opened;
    let home = artwork_home(artwork);
    let remapped = apply::remap_tables(&backup.tables, &to, &backup.tracks, &home);
    archive::adopt(&apply::referenced_artwork(&remapped.tables), staging, artwork);

    let written = (|| -> rusqlite::Result<Mode> {
        let transaction = shared.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let occupied = store::holds_anything(&transaction)?;
        let mode = mode.unwrap_or(if occupied { Mode::Merge } else { Mode::Replace });
        match mode {
            Mode::Merge => {
                let here = store::read_tables(&transaction)?;
                let merged = apply::merge_tables(&here, &remapped.tables);
                store::restore(&transaction, &merged, &backup.settings, mode, true)?;
            }
            Mode::Replace => store::restore(&transaction, &remapped.tables, &backup.settings, mode, false)?,
        }
        transaction.commit()?;
        Ok(mode)
    })();
    match written {
        Ok(mode) => {
            if mode == Mode::Replace
                && let Some(given) = &backup.transitions
                && let Err(error) = Transitions::of(given).write(&kept.transitions)
            {
                eprintln!("the backup's crossfade could not be kept: {error}");
            }
            // The rest of its sound beside the crossfade, in the phone's files (writeSound).
            if mode == Mode::Replace {
                let (equalizer, effects, loudness) = (kept.beside(places::EQUALIZER_FILE), kept.beside(places::EFFECTS_FILE), kept.beside(places::LOUDNESS_FILE));
                shaping::restore(&backup.sound, &shaping::Places { equalizer: &equalizer, effects: &effects, loudness: &loudness });
            }
            if let Some(tapes) = &backup.tapes {
                write_tapes(tapes, &to, mode, kept);
            }
            let Summary { songs, found, listens, lists, tagged, lyrics, followed } = &summary;
            eprintln!(
                "backup by Jukebox {} at {}: {found} of {songs} songs here, {listens} listens, {lists} lists, \
                 {tagged} songs tagged, {lyrics} with lyrics, {followed} shows; {} rows had no song here; {mode:?}",
                backup.app, backup.exported_at, remapped.dropped
            );
            Ok(Outcome { summary, mode })
        }
        Err(error) => {
            eprintln!("the backup could not be written: {error}");
            Err(Refused::Unwritten(failed()))
        }
    }
}

/// Opens the backup at [file] and brings it in without asking: replacing into a database that
/// holds nothing, merging into one that holds something.
pub fn import(file: &Path, shared: &mut Connection, library: &[Track], artwork: &Path, staging: &Path, kept: &Kept) -> Result<Outcome, Refused> {
    let opened = open(file, shared, library, staging)?;
    bring_in(opened, None, shared, artwork, staging, kept)
}

/// The files beside the database that the phone's player keeps for itself and a backup brings:
/// how songs give way to each other, where tapes were left and the tapes' switches.
pub struct Kept {
    pub transitions: std::path::PathBuf,
    /// A file of places of its own; none for the app's, which it holds while it runs.
    pub tape_places: Option<std::path::PathBuf>,
    pub tape_settings: std::path::PathBuf,
}

impl Kept {
    /// The app's own (places.rs).
    pub fn here() -> Kept {
        Kept { transitions: places::transitions(), tape_places: None, tape_settings: places::tape_settings() }
    }

    /// The player's file [name] beside these: the equalizer's, the effects', loudness's.
    pub fn beside(&self, name: &str) -> std::path::PathBuf {
        self.transitions.with_file_name(name)
    }
}

/// Where tapes were left handed to the places under the ids their songs have here, beside
/// those here or, replacing, in their place; and, replacing, the switches as well (writeTapes).
/// The app's own places are the ones it holds, brought in through them; another's, its file.
fn write_tapes(tapes: &format::BackupTapes, to: &std::collections::HashMap<String, String>, mode: Mode, kept: &Kept) {
    let given: std::collections::HashMap<String, TapePlace> = apply::remap_places(&tapes.places, to)
        .into_iter()
        .map(|(id, place)| {
            let place = TapePlace {
                position_ms: (place.position_sec * 1000.) as i64,
                duration_ms: (place.duration_sec * 1000.) as i64,
                at: place.at as i64,
                finished: place.finished,
            };
            (id, place)
        })
        .collect();
    let replace = mode == Mode::Replace;
    match &kept.tape_places {
        Some(file) => Places::open(file).bring(&given, replace),
        None => crate::tapes::places::with(|here| here.bring(&given, replace)),
    }
    if replace {
        let mut switches: Vec<(&str, bool)> = tapes.flags.clone();
        if let Some(on) = tapes.smart_rewind {
            switches.insert(0, ("smartRewind", on));
        }
        crate::tapes::places::bring_switches(&kept.tape_settings, &switches);
    }
}

/// The artwork folder as a picture's address begins (artworkHome): a file URL with the slash at
/// its end, so a picture's name can simply be put after it; the phone's import takes a picture
/// by its name after `/album-artwork/`, so one exported from here again is found the same way.
fn artwork_home(artwork: &Path) -> String {
    url::Url::from_directory_path(artwork).map_or_else(|_| format!("file://{}/", artwork.display()), |url| url.to_string())
}


/// The outcome as one short line, the phone's: what came in (backup.imported, backup.listens,
/// common.lists), and how many of the backup's songs are in the library here (backup.songs, as
/// far as its first sentence: the rest is of the phone).
pub fn told(outcome: &Outcome) -> String {
    let Summary { songs, found, listens, lists, .. } = outcome.summary;
    let said: std::sync::Arc<Said> = crate::words::part("backup");
    let mut line = format!(
        "{}: {}, {}.",
        said.imported,
        said.listens.say(listens as i64),
        crate::words::common().lists.say(lists as i64)
    );
    if songs > 0 {
        line.push(' ');
        line.push_str(&said.songs.say2(found as i64, songs as i64));
    }
    line
}

/// What is said of an opened backup before it is brought in (BackupSheet): when and by which app
/// it was made, what is in it, and how many of its songs are in the library here.
pub fn described(opened: &Opened) -> String {
    let said: std::sync::Arc<Said> = crate::words::part("backup");
    let Summary { songs, found, listens, lists, tagged, lyrics, followed } = opened.summary;
    let app = &opened.backup.app;
    let when = (opened.backup.exported_at > 0.).then(|| {
        use chrono::{Datelike, TimeZone, Timelike};
        chrono::Local.timestamp_millis_opt(opened.backup.exported_at as i64).single().map(|at| {
            crate::words::format::now_format().date_time(at.year(), at.month(), at.day(), at.hour(), at.minute())
        })
    });
    let made = match (when.flatten(), app.is_empty()) {
        (Some(when), false) => crate::words::put(&said.made.both, &[("when", &when), ("app", app)]),
        (None, false) => crate::words::put(&said.made.undated, &[("app", app)]),
        (Some(when), true) => crate::words::put(&said.made.unsigned, &[("when", &when)]),
        (None, true) => said.made.neither.clone(),
    };
    let mut facts = vec![
        said.listens.say(listens as i64),
        crate::words::common().lists.say(lists as i64),
        said.tagged.say(tagged as i64),
        said.with_lyrics.say(lyrics as i64),
    ];
    if followed > 0 {
        facts.push(said.followed.say(followed as i64));
    }
    let mut lines = vec![made, facts.join(" · ")];
    if songs > 0 {
        lines.push(said.songs.say2(found as i64, songs as i64));
    }
    lines.join("\n")
}

/// Asks before an opened backup changes anything, as the phone's BackupSheet does: where
/// something is here, merge it in or replace what is here with it (that one cannot be undone and
/// is never the first); where nothing is, only whether to import it. The answer brings it in.
/// The shared database and the library as its cache has it, for an import.
pub fn shared_and_library() -> Result<(Connection, Vec<Track>), Refused> {
    let opened = (|| -> rusqlite::Result<(Connection, Vec<Track>)> {
        let shared = db::open(&places::database())?;
        // The library is being read beside it at the start: wait for its writes, not fail.
        shared.busy_timeout(std::time::Duration::from_secs(30))?;
        let tracks = library::Cache::open(&places::library_cache())?.tracks()?;
        Ok((shared, tracks))
    })();
    opened.map_err(|error| {
        eprintln!("the database could not be opened for the import: {error}");
        Refused::Unwritten(failed())
    })
}

/// [open] in the app's own places.
pub fn open_from_places(file: &Path) -> Result<Opened, Refused> {
    let (shared, tracks) = shared_and_library()?;
    open(file, &shared, &tracks, &places::backup_staging())
}

/// [bring_in] into the app's own places: the shared database, the artwork beside it, the
/// player's files.
pub fn bring_into_places(opened: Opened, mode: Mode) -> Result<Outcome, Refused> {
    let (mut shared, _) = shared_and_library()?;
    let outcome = bring_in(opened, Some(mode), &mut shared, &places::artwork(), &places::backup_staging(), &Kept::here());
    // The backup read whole (tens of megabytes of tables for a year's listening) let go of.
    crate::memory::give_back();
    outcome
}

/// [import] into the app's own places, without asking (`JUKEBOX_IMPORT`).
pub fn import_into_places(file: &Path) -> Result<Outcome, Refused> {
    let (mut shared, tracks) = shared_and_library()?;
    let outcome = import(file, &mut shared, &tracks, &places::artwork(), &places::backup_staging(), &Kept::here());
    crate::memory::give_back();
    outcome
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod export_tests;
