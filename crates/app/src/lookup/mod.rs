//! Looking many songs up at once, as the phone does only when asked (the phone's
//! metadata/bulk.ts, pipeline.ts, albumLookup.ts, album/rest.ts and covers.ts): Tags' "Look up
//! missing" over the whole library, covers alone for the whole library (Tags' Select all and
//! Look up covers), and a record's page's "Look up this album". One run at a time for the whole
//! app, as on the phone: two would share the services' pace and double what is asked of them. It
//! goes on behind whatever page is open, says how far it has got where a run is shown, and is
//! stopped by Stop; what was found before a stop stays written, and a run begun again passes over
//! what was tried, so it carries on where it stopped.
//!
//! Every row, tag and cover is written as the phone writes it (`store`, the details' and the
//! covers' writes), so a backup back to the phone carries them; a cover is kept in
//! `album-artwork` under the phone's name for it (`covers::artwork`), and the covers are made
//! again as soon as some have landed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use slint::ComponentHandle;

use crate::albums::Album;
use crate::library::Track;
use crate::words::counted::Counted;
use crate::{AppWindow, Lookup, LookupWords, db, places};
pub use jukebox_logic::lookup::*;
use album::AlbumToLookUp;
use pipeline::{Covers, Mode, Outcome, Progress};

/// How often, at most, the library is told that covers have landed (TELL_LIBRARY_EVERY_MS): a
/// run writes in bursts, and Apple is asked a question every three and a half seconds.
const TELL_LIBRARY_EVERY: Duration = Duration::from_secs(4);

/// What a run is finding (BulkKind): details and covers, or covers alone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Details,
    Covers,
}

/// How a run ended (BulkOutcome).
#[derive(Clone)]
enum Ended {
    Result(Outcome),
    Error(String),
}

/// The one run there is (BulkState): what it is finding, how far it has got while it goes, how
/// the last ended, and the record where it is one record looked up as a whole.
#[derive(Clone)]
struct Bulk {
    kind: Kind,
    progress: Option<Progress>,
    last: Option<Ended>,
    album: Option<(String, String)>,
}

static BULK: Mutex<Bulk> = Mutex::new(Bulk { kind: Kind::Details, progress: None, last: None, album: None });
static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// Whether the run going says how it ended where it was started (sayRuns: one started from songs
/// chosen in the library, where nothing else says it).
static SAYS_END: AtomicBool = AtomicBool::new(false);

thread_local! {
    static WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
    /// The record whose page is open, for its link.
    static OPENED: RefCell<Option<Album>> = const { RefCell::new(None) };
}

fn bulk() -> std::sync::MutexGuard<'static, Bulk> {
    BULK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

// ---- words ----

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Words {
    tags: String,
    tags_note: String,
    look_up_missing: String,
    look_up_covers: String,
    look_up_covers_hint: String,
    stop: String,
    looking_up: String,
    looking_up_progress: Counted,
    looking_up_album: Counted,
    covers_progress: Counted,
    so_far: Counted,
    rate_limited: String,
    nothing_answered: String,
    stopped_unexpectedly: String,
    covers_saved: Counted,
    stopped_offline: Counted,
    service_unreachable: String,
    covers_none: String,
    matched: Counted,
    edited: Counted,
    not_found: Counted,
    untried: Counted,
    album: AlbumWords,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AlbumWords {
    look_up: String,
    look_up_hint: String,
    stop: String,
    looking_up: Counted,
    offline: String,
    failed: String,
    nothing_new: String,
    details: Counted,
    cover: Counted,
    both: Counted,
}

fn words() -> std::sync::Arc<Words> {
    crate::words::part("lookup")
}

/// The page's name in Settings' tree, the phone's Tags.
pub fn title_of() -> String {
    words().tags.clone()
}

/// The words the Tags page shows, for Settings' search.
pub fn words_of() -> Vec<String> {
    let w = words();
    vec![w.look_up_missing.clone(), w.look_up_covers.clone(), w.look_up_covers_hint.clone()]
}

/// How the library stands, as the Tags screen counts it (summary): what was matched, edited, not
/// found, and the rest of the songs untried.
fn summary_of(songs: usize, (matched, not_found, manual): (i64, i64, i64)) -> String {
    let w = words();
    let untried = (songs as i64 - matched - not_found - manual).max(0);
    let mut pieces = vec![w.matched.say(matched)];
    if manual > 0 {
        pieces.push(w.edited.say(manual));
    }
    pieces.push(w.not_found.say(not_found));
    pieces.push(w.untried.say(untried));
    pieces.join(" · ")
}

/// The line that says how far a run has got (the Tags screen's, and the notification's title).
fn progress_said(state: &Bulk, progress: &Progress) -> String {
    let w = words();
    let (done, total) = (progress.done as i64, progress.total as i64);
    if progress.offline {
        w.nothing_answered.clone()
    } else if let Some((_, name)) = &state.album {
        crate::words::put(&w.looking_up_album.say2(done, total), &[("album", name)])
    } else if total == 0 {
        w.looking_up.clone()
    } else if state.kind == Kind::Covers {
        w.covers_progress.say2(done, total)
    } else {
        w.looking_up_progress.say2(done, total)
    }
}

/// The line that says how a run ended, where that is worth saying (describeOutcome); and whether
/// it went wrong.
fn outcome_said(kind: Kind, last: &Ended) -> (String, bool) {
    let w = words();
    let result = match last {
        Ended::Error(error) => return (if error.is_empty() { w.stopped_unexpectedly.clone() } else { error.clone() }, true),
        Ended::Result(result) => result,
    };
    let said = if result.offline {
        w.stopped_offline.say(result.matched as i64)
    } else if let Some(service) = result.unreachable {
        crate::words::put(&w.service_unreachable, &[("service", service.name())])
    } else if result.covers_saved > 0 {
        w.covers_saved.say(result.covers_saved as i64)
    } else if kind == Kind::Covers && !result.cancelled {
        w.covers_none.clone()
    } else {
        String::new()
    };
    (said, false)
}

/// What a record's page says under its head about looking it up (useAlbumTools): its link, whether
/// it can be pressed, the line under it and whether that says something went wrong.
fn album_said(state: &Bulk, key: &str) -> (String, bool, String, bool) {
    let w = &words().album;
    let busy = state.progress.is_some();
    let ours = state.album.as_ref().is_some_and(|(album, _)| album == key);
    let mut status = String::new();
    let mut bad = false;
    if let (true, Some(progress)) = (busy && ours, &state.progress) {
        status = w.looking_up.say2(progress.done as i64, progress.total as i64);
    } else if let (false, true, Some(last)) = (busy, ours, &state.last) {
        match last {
            Ended::Error(_) => {
                status = w.failed.clone();
                bad = true;
            }
            Ended::Result(result) if result.offline => status = w.offline.clone(),
            Ended::Result(result) if !result.cancelled => {
                let (found, covers) = (result.matched as i64, result.covers_saved as i64);
                status = match (found, covers) {
                    (0, 0) => w.nothing_new.clone(),
                    (found, 0) => w.details.say(found),
                    (0, covers) => w.cover.say(covers),
                    (found, covers) => w.both.say2(found, covers),
                };
            }
            Ended::Result(_) => {}
        }
    }
    if busy && ours {
        (w.stop.clone(), true, status, bad)
    } else {
        (w.look_up.clone(), !busy, status, bad)
    }
}

fn put_words(window: &AppWindow) {
    let w = words();
    window.global::<Lookup>().set_words(LookupWords {
        tags: w.tags.as_str().into(),
        tags_note: w.tags_note.as_str().into(),
        look_up_missing: w.look_up_missing.as_str().into(),
        look_up_covers: w.look_up_covers.as_str().into(),
        look_up_covers_hint: w.look_up_covers_hint.as_str().into(),
        stop: w.stop.as_str().into(),
        album_look_up: w.album.look_up.as_str().into(),
        album_look_up_hint: w.album.look_up_hint.as_str().into(),
        album_stop: w.album.stop.as_str().into(),
    });
}

// ---- the window ----

/// Shows the run as it stands wherever it is shown: the Tags page and a record's page.
fn show(window: &AppWindow) {
    let state = bulk().clone();
    let lookup = window.global::<Lookup>();
    lookup.set_running(state.progress.is_some());
    if let Some(progress) = &state.progress {
        lookup.set_progress(progress_said(&state, progress).into());
        lookup.set_so_far(words().so_far.say2(progress.matched as i64, progress.covers as i64).into());
        lookup.set_throttled(if progress.throttled { words().rate_limited.as_str().into() } else { "".into() });
    }
    let (outcome, bad) = state.last.as_ref().map_or((String::new(), false), |last| outcome_said(state.kind, last));
    lookup.set_outcome(outcome.into());
    lookup.set_outcome_bad(bad);
    let opened = OPENED.with(|opened| opened.borrow().as_ref().map(|album| album.key.clone()));
    let (link, enabled, note, note_bad) = match opened {
        Some(key) => album_said(&state, &key),
        None => (String::new(), false, String::new(), false),
    };
    lookup.set_album_link(link.into());
    lookup.set_album_link_enabled(enabled);
    lookup.set_album_note(note.into());
    lookup.set_album_note_bad(note_bad);
}

/// Tells the window, from whichever thread, that the run has moved.
fn moved() {
    let _ = slint::invoke_from_event_loop(|| {
        let window = WINDOW.with(|window| window.borrow().as_ref().and_then(slint::Weak::upgrade));
        if let Some(window) = window {
            show(&window);
        }
    });
}

/// The library's count read again, as the Tags screen reads it each time it is come back to.
fn count_library(window: &AppWindow) {
    let songs = music().0.len();
    let counts = db::open(&places::database())
        .and_then(|db| {
            db.query_row(
                "SELECT COALESCE(SUM(status = 'matched'), 0), COALESCE(SUM(status = 'not_found'), 0),
                        COALESCE(SUM(status = 'manual'), 0) FROM track_metadata",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .unwrap_or_default();
    window.global::<Lookup>().set_summary(summary_of(songs, counts).into());
}

/// The library's songs, the tapes left out (a book is not looked up in a catalogue of songs), and
/// the music folder.
fn music() -> (Vec<Track>, PathBuf) {
    let (library, root) = crate::songs::library();
    let folder = db::open(&places::database()).map(|db| places::music(&db)).unwrap_or_default();
    (library.into_iter().filter(|track| !crate::library::is_tape(&track.folder, &root)).collect(), folder)
}

/// A record's page was opened, or left ([album] None): its link and line shown for it.
pub fn album_opened(window: &AppWindow, album: Option<&Album>) {
    OPENED.with(|opened| *opened.borrow_mut() = album.cloned());
    show(window);
}

pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    put_words(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            put_words(&window);
            count_library(&window);
            show(&window);
        }
    });
    let lookup = window.global::<Lookup>();
    let weak = window.as_weak();
    lookup.on_opened(move || {
        if let Some(window) = weak.upgrade() {
            count_library(&window);
            show(&window);
        }
    });
    lookup.on_look_up_missing(|| {
        let (songs, root) = music();
        start(Kind::Details, None, move |stop| run_tracks(&songs, &songs, &root, Mode::Everything, stop));
    });
    lookup.on_look_up_covers(|| {
        let (songs, root) = music();
        start(Kind::Covers, None, move |stop| run_tracks(&songs, &songs, &root, Mode::Covers, stop));
    });
    lookup.on_stop(|| STOP.store(true, Ordering::SeqCst));
    lookup.on_album_pressed(|| {
        let Some(album) = OPENED.with(|opened| opened.borrow().clone()) else { return };
        let state = bulk().clone();
        // The link says Stop while this record is the one being looked up, and cannot be
        // pressed while anything else is.
        if state.progress.is_some() {
            if state.album.is_some_and(|(key, _)| key == album.key) {
                STOP.store(true, Ordering::SeqCst);
            }
            return;
        }
        look_up_record(&album);
    });
    // JUKEBOX_LOOKUP_PROGRESS=<done>,<total> draws a run under way, a service resting, for a
    // picture of the window: nothing is asked.
    if let Some((done, total)) = std::env::var("JUKEBOX_LOOKUP_PROGRESS").ok().and_then(|said| {
        let (done, total) = said.split_once(',')?;
        Some((done.parse().ok()?, total.parse().ok()?))
    }) {
        let progress = Progress { done, total, matched: done / 2, covers: done / 3, throttled: true, offline: false };
        *bulk() = Bulk { kind: Kind::Details, progress: Some(progress), last: None, album: None };
    }
    show(window);
}

/// A song that has just been downloaded, looked up as the phone describes a download
/// (describeTrack: enrichLibrary of the one song, as Tags' Look up missing looks each up), on a
/// thread of its own; not while a run of many is going, which shares the services' pace and
/// reaches it anyway.
pub fn describe(id: &str) {
    let (songs, root) = music();
    let Some(track) = songs.iter().find(|track| track.id == id).cloned() else { return };
    if RUNNING.load(Ordering::SeqCst) {
        // What it is is looked up by the run; its words are this song's own to find.
        std::thread::spawn(move || crate::lyrics::describe_words(&track));
        return;
    }
    std::thread::spawn(move || {
        if let Err(error) = run_tracks(std::slice::from_ref(&track), &songs, &root, Mode::Everything, &|| false) {
            eprintln!("lookup: {} not described: {error}", track.id);
        }
        // And its words, as the phone's describeTrack finds them after what it is.
        crate::lyrics::describe_words(&track);
        let _ = slint::invoke_from_event_loop(|| {
            crate::songs::metadata_changed();
            crate::songs::covers_changed();
        });
    });
}

/// Whether a run is under way (bulkLookupRunning): another cannot be started meanwhile.
pub fn running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

/// [tracks] chosen in the library looked up (the selection's Look up details: what was found
/// for them before forgotten first, an edit of somebody's kept and left alone) or their covers
/// alone ([covers]: Look up covers), how it ended said once it has; false where another run is
/// under way, which is not to be started over.
pub fn look_up_chosen(tracks: Vec<Track>, covers: bool) -> bool {
    if running() || tracks.is_empty() {
        return false;
    }
    if !covers {
        let ids: Vec<String> = tracks.iter().map(|track| track.id.clone()).collect();
        if let Ok(db) = db::open(&places::database()) {
            let _ = crate::details::store::forget_found(&db, &ids);
        }
    }
    let (songs, root) = music();
    let (kind, mode) = if covers { (Kind::Covers, Mode::Covers) } else { (Kind::Details, Mode::Everything) };
    SAYS_END.store(true, Ordering::SeqCst);
    start(kind, None, move |stop| run_tracks(&tracks, &songs, &root, mode, stop));
    true
}

/// Begins a run unless one is under way (startTrackRun, startAlbumLookup): [work] does it on a
/// thread of its own, told when to stop.
fn start(kind: Kind, album: Option<(String, String)>, work: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> Result<Outcome, String> + Send + 'static) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP.store(false, Ordering::SeqCst);
    let total = 0;
    *bulk() = Bulk { kind, progress: Some(Progress { total, ..Progress::default() }), last: None, album: album.clone() };
    moved();
    std::thread::spawn(move || {
        let ended = match work(&stopped) {
            Ok(outcome) => Ended::Result(outcome),
            Err(error) => {
                eprintln!("lookup: {error}");
                Ended::Error(error)
            }
        };
        *bulk() = Bulk { kind, progress: None, last: Some(ended.clone()), album };
        RUNNING.store(false, Ordering::SeqCst);
        moved();
        if SAYS_END.swap(false, Ordering::SeqCst) {
            let _ = slint::invoke_from_event_loop(move || {
                let window = WINDOW.with(|window| window.borrow().as_ref().and_then(slint::Weak::upgrade));
                let (said, bad) = outcome_said(kind, &ended);
                if let (Some(window), false) = (window, said.is_empty()) {
                    crate::notice::tell(&window, &said, bad);
                }
            });
        }
        // Once more at the end, for whatever landed since the library was last told; the records'
        // covers handed to their bare songs with it (spreadCovers).
        let _ = slint::invoke_from_event_loop(|| {
            crate::songs::metadata_changed();
            crate::songs::covers_changed();
        });
    });
}

/// What a run's progress does besides being shown: the library told now and then that covers
/// have landed.
fn progress_teller() -> impl Fn(&Progress) + Sync {
    let told = Mutex::new((Instant::now(), 0usize));
    move |progress: &Progress| {
        if let Some(shown) = bulk().progress.as_mut() {
            *shown = *progress;
        }
        moved();
        let mut told = told.lock().unwrap_or_else(|p| p.into_inner());
        if progress.covers > told.1 && told.0.elapsed() >= TELL_LIBRARY_EVERY {
            *told = (Instant::now(), progress.covers);
            let _ = slint::invoke_from_event_loop(|| {
                crate::songs::metadata_changed();
                crate::songs::covers_changed();
            });
        }
    }
}

/// A run over [tracks] with the real catalogues and database, [library] for their neighbours.
fn run_tracks(tracks: &[Track], library: &[Track], root: &Path, mode: Mode, stop: &(dyn Fn() -> bool + Sync)) -> Result<Outcome, String> {
    let shared = db::open(&places::database()).map_err(|e| e.to_string())?;
    let told = progress_teller();
    let by_id: HashMap<&str, &Track> = library.iter().chain(tracks).map(|track| (track.id.as_str(), track)).collect();
    let own = |id: &str| by_id.get(id).is_some_and(|track| crate::covers::shows_own_picture(track, root));
    let mut outcome = Err(String::new());
    crate::details::catalogues_until(stop, |brainz, apple| {
        let web = Web { brainz, apple };
        let covers = Covers { library, has_own_picture: &own };
        outcome = pipeline::run(tracks, &told, stop, DbStore { db: shared }, &web, Some(covers), mode).map_err(|e| e.to_string());
    });
    outcome
}

/// [album] looked up as one, from its menu (AlbumMenu's lookUp): not while another run is going,
/// which its page's link would stop. Whether it began.
pub fn look_up_album(album: &Album) -> bool {
    if bulk().progress.is_some() {
        return false;
    }
    look_up_record(album);
    true
}

/// Looks the record up as one (lookUpRecord): whoever it is by as the library shows it, its
/// songs as they are shown.
fn look_up_record(album: &Album) {
    let rows = db::open(&places::database()).and_then(|db| crate::details::store::read_all(&db)).unwrap_or_default();
    let names = crate::details::names();
    let tracks: Vec<(Track, Option<i64>)> = album
        .tracks
        .iter()
        .map(|track| {
            let row = rows.get(&track.id);
            let disc = row.filter(|row| !row.not_found()).and_then(|row| row.disc_number);
            (crate::covers::spread::shown(track, row, names), disc)
        })
        .collect();
    let asked = AlbumToLookUp { name: album.name.clone(), artist: album.album_artist.clone().or_else(|| album.artist.clone()), tracks };
    let (songs, root) = music();
    start(Kind::Details, Some((album.key.clone(), album.name.clone())), move |stop| {
        let shared = db::open(&places::database()).map_err(|e| e.to_string())?;
        let told = progress_teller();
        let by_id: HashMap<String, Track> = songs.iter().chain(asked.tracks.iter().map(|(t, _)| t)).map(|t| (t.id.clone(), t.clone())).collect();
        let own = |id: &str| by_id.get(id).is_some_and(|track| crate::covers::shows_own_picture(track, &root));
        let mut outcome = Err(String::new());
        crate::details::catalogues_until(stop, |brainz, apple| {
            let web = Web { brainz, apple };
            let mut deps = RecordDeps { db: shared, web: &web, stop, library: &songs, own: &own };
            outcome = album::look_up_album(&asked, &told, &mut deps).map_err(|e| e.to_string());
        });
        outcome
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_says_a_run() {
        for place in 0..crate::words::languages().len() {
            let words = crate::words::part_in::<Words>(place, "lookup");
            assert!(!words.look_up_missing.is_empty() && !words.album.look_up.is_empty(), "language {place}");
            assert!(words.looking_up_progress.say_in(place, &[3, 40]).contains('3'), "language {place}");
        }
    }

    /// On the network, at most twelve songs of the data folder's library still wearing a sleeve,
    /// looked up for covers alone as Tags' Look up covers looks them up, with the real catalogues,
    /// pace and database: `JUKEBOX_DATA_DIR=<folder> cargo test --release -- --ignored sleeves`.
    #[test]
    #[ignore]
    fn finds_covers_for_sleeves_on_the_network() {
        let shared = crate::db::open(&crate::places::database()).unwrap();
        let root = crate::places::music(&shared);
        let setting = crate::places::root(&shared);
        let library: Vec<Track> = crate::library::Cache::open(&crate::places::library_cache())
            .unwrap()
            .tracks()
            .unwrap()
            .into_iter()
            .filter(|track| !crate::library::is_tape(&track.folder, &setting))
            .collect();
        let rows = crate::details::store::read_all(&shared).unwrap();
        let given = crate::covers::held::shared_covers(&shared).unwrap();
        let held = |track: &Track| records::held_cover(rows.get(&track.id), given.get(&track.id).map(String::as_str)).is_some();
        let sleeves: Vec<Track> = library
            .iter()
            .filter(|track| !held(track) && rows.get(&track.id).is_none_or(|row| row.cover_removed_at.is_none()))
            .filter(|track| !crate::covers::shows_own_picture(track, &root))
            .take(12)
            .cloned()
            .collect();
        let outcome = run_tracks(&sleeves, &library, &root, Mode::Covers, &|| false).unwrap();
        let rows = crate::details::store::read_all(&shared).unwrap();
        let given = crate::covers::held::shared_covers(&shared).unwrap();
        let found = sleeves
            .iter()
            .filter(|track| records::held_cover(rows.get(&track.id), given.get(&track.id).map(String::as_str)).is_some())
            .count();
        eprintln!("{} sleeves looked up: {found} have a cover now ({outcome:?})", sleeves.len());
    }
}
