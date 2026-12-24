//! Phone ↔ desktop sync, the logic (docs/sync-protocol.md, data/sync-vectors.json; the window's
//! side is crates/app/src/sync.rs). Phase 1, the base: the keys and frames (`crypto`, `wire`),
//! pairing by QR or typed code (`pairing`), this device and its peers (`device`), the change log
//! and its clock (`log`, `hlc`), what a received entry means here (`apply`), a song's
//! fingerprint (`fingerprint`), a received file's name (`collide`), the other clock's offset
//! (`clock`), and the listener with its connections (`server`, `session`). Phase 2, the data:
//! what is changed here logged through `note` from the one place each kind is written, a song
//! named by its sid (`songs`), a list by its own (`lists`), the present state logged once at the
//! first meeting (`seed`), pictures fetched by their hash (`files`).

pub mod apply;
pub mod auto;
pub mod clock;
pub mod collide;
pub mod crypto;
pub mod device;
pub mod firewall;
pub mod fingerprint;
pub mod hlc;
pub mod log;
pub mod pairing;
pub mod seed;
pub mod songs;
pub mod lists;
pub mod listens;
pub mod edits;
pub mod files;
pub mod transfer;
pub mod live;
pub mod linked;
pub mod server;
mod session;
pub mod wire;

#[cfg(test)]
mod loopback_tests;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use rusqlite::Connection;
use serde_json::Value;

pub use server::{Config, Event, Server, Status, start};

/// This device as it logs: its id, its clock (the server's), the home folder its songs' folders
/// are written from (a song's fingerprint reads its file) and its artwork folder.
#[derive(Clone)]
pub struct Me {
    pub id: String,
    pub clock: Arc<Mutex<hlc::Hlc>>,
    pub home: PathBuf,
    /// The app's artwork folder, where pictures are kept by their hash (files.rs).
    pub artwork: PathBuf,
    /// The shared database, for what is logged from outside it (where a tape was left).
    pub database: PathBuf,
}

impl Me {
    /// Logs [kind] [key] [value] as a change made here now.
    pub fn log(&self, db: &Connection, kind: &str, key: &str, value: Value) -> rusqlite::Result<log::Entry> {
        let mut clock = self.clock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        log::record(db, &self.id, &mut clock, crate::library::now_ms(), kind, key, value)
    }
}

/// Who logs what is changed here, while a device is paired. A test's is its own thread's, so
/// that tests running side by side never log into each other's databases.
#[cfg(not(test))]
static RECORDING: OnceLock<Mutex<Option<Me>>> = OnceLock::new();
#[cfg(test)]
thread_local! {
    static RECORDING: std::cell::RefCell<Option<Me>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// Who logs on this thread for the moment, over whoever logs otherwise (`as_me`): the
    /// connection's thread seeding the first meeting.
    static ACTING: std::cell::RefCell<Option<Me>> = const { std::cell::RefCell::new(None) };
    /// Set while a received entry is being made real: the building blocks it goes through log
    /// what they change, which must not be logged again as this device's own.
    static APPLYING: Cell<bool> = const { Cell::new(false) };
}

/// Changes made here are logged from now on, under [id] and timed by [clock] (the server's),
/// while a device is paired; `stop_recording` when none is.
pub fn record_as(id: &str, clock: Arc<Mutex<hlc::Hlc>>) {
    record_with(Some(Me { id: id.into(), clock, home: crate::places::home(), artwork: crate::places::artwork(), database: crate::places::database() }));
}

pub fn stop_recording() {
    record_with(None);
}

/// Who logs, or nobody.
pub fn record_with(me: Option<Me>) {
    #[cfg(not(test))]
    {
        *RECORDING.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = me;
    }
    #[cfg(test)]
    RECORDING.with(|recording| *recording.borrow_mut() = me);
}

/// Who logs what is changed here now: nobody while nothing is paired, or while a received entry
/// is being made real.
pub fn recording() -> Option<Me> {
    if APPLYING.get() {
        return None;
    }
    if let Some(me) = ACTING.with(|acting| acting.borrow().clone()) {
        return Some(me);
    }
    #[cfg(not(test))]
    return RECORDING.get()?.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    #[cfg(test)]
    RECORDING.with(|recording| recording.borrow().clone())
}

/// [work] done with [me] logging what it changes, on this thread.
pub fn as_me<T>(me: &Me, work: impl FnOnce() -> T) -> T {
    let before = ACTING.with(|acting| acting.replace(Some(me.clone())));
    let done = work();
    ACTING.with(|acting| *acting.borrow_mut() = before);
    done
}

/// [work] done as the sync making received entries real: nothing it changes is logged.
pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
    let before = APPLYING.replace(true);
    let done = work();
    APPLYING.set(before);
    done
}

/// The one way a change made here is logged (docs/sync-protocol.md §5.2): [kind] [key]
/// [value], if a device is paired to receive it. A failure is said and let go: the change
/// itself is made.
pub fn note(db: &Connection, kind: &str, key: &str, value: Value) {
    let Some(me) = recording() else { return };
    if let Err(error) = me.log(db, kind, key, value) {
        eprintln!("{kind} {key} could not be logged for the sync: {error}");
    }
}

/// A change to song [track] logged under its sid (made, with its `song.about`, the first
/// time), and [rest] after it (`<sid>/<rest>`) where the key has one.
pub fn note_song(db: &Connection, kind: &str, track: &str, rest: Option<&str>, value: Value) {
    let Some(me) = recording() else { return };
    match songs::sid_of(db, &me, track) {
        Ok(sid) => {
            let key = rest.map_or_else(|| sid.clone(), |rest| format!("{sid}/{rest}"));
            if let Err(error) = me.log(db, kind, &key, value) {
                eprintln!("{kind} {key} could not be logged for the sync: {error}");
            }
        }
        Err(error) => eprintln!("song {track} could not be named for the sync: {error}"),
    }
}

/// Covers a lookup of a whole record put on [tracks] here (lookup::store::choose_covers), which
/// writes past the rows' own logging: logged as found covers.
pub fn found_covers(db: &Connection, tracks: &[String], uri: &str) {
    let Some(me) = recording() else { return };
    for track in tracks {
        if let Err(error) = listens::note_found_cover_in(db, &me, track, uri) {
            eprintln!("the cover found for {track} could not be logged for the sync: {error}");
        }
    }
}

/// A setting changed here, logged if it travels: shared, or of a group this device does not
/// keep apart (settings::write).
pub fn setting_changed(db: &Connection, key: &str, value: &str) {
    if recording().is_some() && apply::travels(db, key) {
        note(db, "setting", key, Value::from(value));
    }
}

/// Where tape [track] was left, changed here (tapes::places): the database opened for it, the
/// places being kept in a file of their own.
pub fn tape_place_changed(track: &str, place: Option<Value>) {
    let Some(me) = recording() else { return };
    match crate::db::open(&me.database) {
        Ok(db) => note_song(&db, "tape.place", track, None, place.unwrap_or(Value::Null)),
        Err(error) => eprintln!("where {track} was left could not be logged for the sync: {error}"),
    }
}

/// Something set aside here or brought back (upkeep::aside): a song by its sid, a folder by its
/// path within the library, a record, an artist or a tag by its key; a list is this device's.
pub fn aside_changed(db: &Connection, kind: &str, key: &str, aside: bool) {
    let value = if aside { Value::Bool(true) } else { Value::Null };
    match kind {
        "track" => note_song(db, "aside", key, None, value),
        "folder" => {
            if recording().is_some() {
                note(db, "aside", &format!("folder/{}", songs::within_root(db, key)), value);
            }
        }
        "album" | "artist" | "tag" => note(db, "aside", &format!("{kind}/{key}"), value),
        _ => {}
    }
}

/// The shared test vectors (data/sync-vectors.json, a copy of the notes' sync-vectors.json).
#[cfg(test)]
pub(crate) fn vectors() -> &'static Value {
    static READ: OnceLock<Value> = OnceLock::new();
    READ.get_or_init(|| serde_json::from_str(include_str!("../../data/sync-vectors.json")).expect("the vectors read"))
}
