//! Discover, done (the phone's discover/engine.ts). `core.rs` decides and this does: an event
//! comes in (a row was clicked, the queue was read, the player moved on) and is handed to the
//! core with the time; what comes back is the state as it now is and what is to be done about
//! it. This holds that state on the window's thread, writes down the part of it that lasts, keeps
//! the one timer, and does the things: the queue of downloads, the database, the player, the
//! catalogue. Whatever a thing done comes to goes back in as another event, from whichever thread
//! did it. There is no deciding here, on purpose: a line in this file that says "if the song is
//! ready" is a line in the wrong file.
//!
//! What the phone's engine does that a computer has no need of is left out: the task that runs
//! with no screen (`maintainDiscoverInBackground`), and the mending of files an older chooser
//! took for the wrong song (`mendWrongFinds`), which no build of the desktop ever fetched.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::core::{self, Effect, Event, Network, ProblemCode, State, Track as KeptTrack};
use super::song::Song;
use super::view::{self, DiscoverView, ViewCache};
use crate::youtube::store;
use crate::{db, places};

struct Engine {
    state: State,
    cache: ViewCache,
    timer: slint::Timer,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    /// Told whenever what is shown may have changed: the page and the bar of what is playing.
    static WATCHERS: RefCell<Vec<Box<dyn Fn()>>> = RefCell::new(Vec::new());
}

/// Whether a build is under way, so that a second is never two.
static BUILDING: AtomicBool = AtomicBool::new(false);

fn now_ms() -> i64 {
    crate::library::now_ms()
}

fn shared() -> Option<rusqlite::Connection> {
    db::open(&places::database()).ok()
}

/// The state as it was written down, with what is kept away and who is hidden: the engine's first
/// state (the phone's `boot`).
fn boot() -> State {
    let now = now_ms();
    let (kept, away, hidden) = match shared() {
        Some(shared) => (
            super::store::read_kept(&shared, now),
            super::store::exclusions(&shared, now),
            super::feedback::blocked_artist_ids(&shared).into_iter().collect::<BTreeSet<_>>(),
        ),
        None => (core::empty(), BTreeSet::new(), BTreeSet::new()),
    };
    core::initial(kept, super::store::read_discover_settings(), away, hidden)
}

fn with_engine<T>(work: impl FnOnce(&mut Engine) -> T) -> Option<T> {
    ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        if engine.is_none() {
            *engine = Some(Engine { state: boot(), cache: view::view_cache(), timer: slint::Timer::default() });
        }
        engine.as_mut().map(work)
    })
}

/// [event] handed to the core, from any thread: taken on the window's, one at a time.
pub fn dispatch(event: Event) {
    let _ = slint::invoke_from_event_loop(move || apply(event));
}

fn apply(event: Event) {
    let now = now_ms();
    let Some(effects) = with_engine(|engine| {
        let (next, effects) = core::reduce(&engine.state, event, now);
        persist(&next, &engine.state);
        engine.state = next;
        effects
    }) else {
        return;
    };
    for effect in effects {
        run(effect);
    }
    arm();
    WATCHERS.with(|watchers| watchers.borrow().iter().for_each(|told| told()));
}

/// Writes down what has changed of what lasts (persist): the list and the pool apart, neither
/// for a percentage or anything else true only this second.
fn persist(now: &State, was: &State) {
    let changed = core::unwritten(now, was);
    if !(changed.pool || changed.list || changed.settings) {
        return;
    }
    let Some(shared) = shared() else { return };
    if changed.pool {
        let _ = super::store::save_pool(&shared, &now.pool);
    }
    if changed.list {
        let kept = core::Kept {
            list: now.list.clone(),
            staged: now.staged.clone(),
            pool: Vec::new(),
            refreshed_at: now.refreshed_at,
            retired: now.retired.clone(),
            attempt_at: now.attempt_at,
            problem: now.problem.clone(),
            fruitless_at: now.fruitless_at,
        };
        let _ = super::store::save_list(&shared, &kept);
    }
    if changed.settings {
        super::store::save_discover_settings(&now.settings);
    }
}

/// The one timer: set for whenever the core says something will next be so by the clock alone.
fn arm() {
    with_engine(|engine| {
        let now = now_ms();
        engine.timer.stop();
        if let Some(at) = core::wake_at(&engine.state, now) {
            // Never sooner than a moment from now, and never so far off that a computer asleep
            // for a day wakes to a timer still running.
            let wait = ((at - now).max(0) + 50).min(6 * 3_600_000) as u64;
            engine.timer.start(slint::TimerMode::SingleShot, Duration::from_millis(wait), || apply(Event::Tick));
        }
    });
}

/// The song as the queue is asked for it, by name (the phone's `ask`): what to look for, and what
/// the file is to be called and shown with, which is the catalogue's and not the video's.
fn video_for(song: &Song, front: bool, wifi_only: bool) -> Value {
    let duration = song.duration_sec.flatten();
    json!({
        "id": "", "url": "", "title": song.title, "channel": song.artist, "thumbnail": null, "duration": duration,
        "find": {
            "query": super::video::find_query(&song.artist, &song.title),
            "artist": song.artist, "title": song.title, "durationSec": duration, "loose": true,
        },
        "discoveryTitle": song.title, "discoveryArtist": song.artist, "discoveryAlbum": song.release,
        "discoverCover": song.cover_url, "discoverAutomatic": !front, "discoverWifiOnly": wifi_only,
    })
}

/// A track the core handed back, as the player takes one: its file read where it is now.
fn player_track(track: &KeptTrack) -> Option<crate::library::Track> {
    crate::youtube::discover_files::track_from(&serde_json::to_value(track).ok()?)
}

fn save_tags(track: &str, tags: &[String]) {
    if tags.is_empty() {
        return;
    }
    if let Some(shared) = shared() {
        let _ = crate::lookup::store::save_lookup_tags(&shared, track, tags, crate::details::store::TagSource::MusicBrainz);
    }
}

fn window() -> Option<crate::AppWindow> {
    crate::youtube::page::the_window()
}

/// The player's queue by track id, for what keeps a file while the queue has it.
fn queue_now() -> Vec<String> {
    let mut queue = crate::listen::queued_now();
    if let Some(theirs) = with_engine(|engine| engine.state.player.queue.clone()) {
        queue.extend(theirs);
    }
    queue
}

fn run(effect: Effect) {
    match effect {
        Effect::Ask { id, song, front, wifi_only, hold } => {
            std::thread::spawn(move || {
                let video = video_for(&song, front, wifi_only);
                // The audio as YouTube has it: nothing converted, which was most of the wait.
                match store::enqueue_find(video, "original", Some(&song.recording_mbid), front, hold) {
                    Ok(job_id) => dispatch(Event::Asked { id, job_id, hold }),
                    Err(trouble) => dispatch(Event::AskFailed { id, code: trouble.failure.code().to_string(), detail: Some(trouble.detail.clone()), hold }),
                }
            });
        }
        Effect::Track { id, job_id, tags } => {
            std::thread::spawn(move || {
                let track: Option<KeptTrack> = crate::youtube::discover_files::track(&job_id).and_then(|row| serde_json::from_value(row).ok());
                if let Some(track) = &track {
                    save_tags(&track.id, &tags);
                }
                dispatch(Event::Track { id, job_id, track });
            });
        }
        Effect::Play { tracks } => {
            if let Some(window) = window() {
                let tracks: Vec<_> = tracks.iter().filter_map(player_track).collect();
                if !tracks.is_empty() {
                    crate::playing::play_list(&window, tracks, 0);
                }
            }
        }
        Effect::Preview { id, song } => {
            std::thread::spawn(move || preview(id, song));
        }
        Effect::StopPreview => crate::audio::preview::stop(),
        Effect::Append { tracks } => {
            if let Some(window) = window() {
                for track in tracks.iter().filter_map(player_track) {
                    crate::playing::insert(&window, track, crate::playing::Place::End);
                }
            }
        }
        Effect::Dequeue { track_ids } => {
            if let Some(window) = window() {
                crate::playing::take_out_songs(&window, &track_ids);
            }
        }
        Effect::Away { song, reason } => {
            if let Some(shared) = shared() {
                let _ = super::store::exclude(&shared, &song, reason, now_ms());
            }
        }
        Effect::Allow { id } => {
            if let Some(shared) = shared() {
                let _ = super::store::unblock(&shared, &id);
            }
        }
        Effect::HideArtist { song } => {
            if let Some(shared) = shared() {
                super::feedback::block_artist(&shared, &song.artist, Some(&song.artist_mbid));
            }
        }
        Effect::ShowArtist { artist_mbid } => {
            if let Some(shared) = shared()
                && let Some(row) = super::feedback::blocked_artists(&shared).into_iter().find(|artist| artist.mbid.as_deref() == Some(artist_mbid.as_str()))
            {
                super::feedback::unblock_artist(&shared, &row.id);
            }
        }
        Effect::Keep { id, job_id, tags } => {
            std::thread::spawn(move || match store::keep_discover(&job_id) {
                Ok(kept) => {
                    // Until now the song was `discover:<job>`, and that is what its plays, skips and
                    // tags were written under. Kept, it is a song of the library, and all of that
                    // goes with it, by the road a file's history takes when it is moved.
                    if let Some(shared) = shared() {
                        let from = format!("discover:{job_id}");
                        if let Err(error) = crate::upkeep::merge::merge_songs(&shared, &[(from, kept.clone())], |_| false) {
                            eprintln!("discover: a kept song's history stays where it was: {error}");
                        }
                    }
                    save_tags(&kept, &tags);
                    dispatch(Event::Kept { id });
                    let _ = slint::invoke_from_event_loop(|| crate::songs::read_again(|_| crate::songs::covers_changed()));
                }
                Err(trouble) => {
                    eprintln!("discover: a song could not be kept: {trouble}");
                    dispatch(Event::KeepFailed { id, code: core::KEEP_FAILED.to_string() });
                }
            });
        }
        Effect::Mend { id, job_id } => {
            let queue = queue_now();
            std::thread::spawn(move || {
                let removed = store::clean_discover(std::slice::from_ref(&job_id), &queue).contains(&job_id);
                dispatch(Event::Mended { id, job_id, removed });
            });
        }
        Effect::Cancel { job_id } => {
            std::thread::spawn(move || store::cancel(&job_id));
        }
        Effect::Clean { ids } => {
            let queue = queue_now();
            std::thread::spawn(move || {
                let removed = store::clean_discover(&ids, &queue);
                if !removed.is_empty() {
                    dispatch(Event::Cleaned { removed });
                }
            });
        }
        Effect::Build { refresh } => build(refresh),
        Effect::Network => dispatch(Event::Network { network: Some(network()) }),
    }
}

/// The connection as the core reads it. A computer's is taken to be there and unmetered: the
/// system is not asked, and requests that went nowhere are the services' trouble as far as
/// anything here can tell (`fault::confirmed`).
fn network() -> Network {
    Network { connected: true, wifi: true }
}

/// How long the catalogue is given to answer before the asking is stopped (BUILD_MS).
const BUILD_MS: Duration = Duration::from_secs(2 * 60);

/// The pool, built from the library and the history (the phone's `build`): on a thread of its
/// own, under a deadline, its progress said as it goes.
fn build(refresh: bool) {
    if BUILDING.swap(true, Ordering::SeqCst) {
        return;
    }
    // The library is the window's, kept on its thread: read here and handed over. Read on the
    // builder's own thread it was always empty, and Discover said there was no music.
    let library = crate::songs::library();
    std::thread::spawn(move || {
        let outcome = build_now(refresh, library);
        BUILDING.store(false, Ordering::SeqCst);
        dispatch(outcome);
    });
}

fn build_now(refresh: bool, (everything, root): (Vec<crate::library::Track>, String)) -> Event {
    let began = Instant::now();
    let timed_out = || began.elapsed() >= BUILD_MS;
    if everything.is_empty() {
        return Event::BuildFailed { code: ProblemCode::NoLibrary };
    }
    // From the music alone: a book's reader is not an artist somebody wants more of.
    let music: Vec<_> = everything.iter().filter(|t| !crate::library::is_tape(&t.folder, &root)).cloned().collect();
    let Some(shared) = shared() else { return Event::BuildFailed { code: ProblemCode::Failed } };
    let label = std::sync::Mutex::new(String::new());
    let said = |text: &str| {
        *label.lock().unwrap_or_else(|p| p.into_inner()) = text.to_string();
        dispatch(Event::BuildProgress { label: text.to_string(), done: None, total: None });
    };
    let step = |step: &super::pool::Step| {
        let label = label.lock().unwrap_or_else(|p| p.into_inner()).clone();
        dispatch(Event::BuildProgress { label, done: Some(step.done as i64), total: Some(step.total as i64) });
    };
    let options = super::catalogue::BuildOptions { on_step: Some(&step), ..Default::default() };
    match super::catalogue::build_pool(&music, &shared, now_ms(), &said, &timed_out, &options) {
        Ok(gathered) => {
            // What is already owned is not recommended, by whichever of its spellings.
            let owned: std::collections::HashSet<String> =
                everything.iter().map(|t| super::policy::song_key(&t.title, t.artist.as_deref())).collect();
            let pool: Vec<Song> = gathered
                .iter()
                .filter_map(|one| serde_json::to_value(one).ok().and_then(|v| serde_json::from_value::<Song>(v).ok()))
                .filter(|song| !owned.contains(&core::song_key(song)))
                .collect();
            Event::Built { refresh, pool }
        }
        Err(error) => {
            let fault = match &error {
                super::catalogue::BuildError::Stopped => super::fault::Fault { aborted: true, ..Default::default() },
                super::catalogue::BuildError::Failed { code, .. } => super::fault::Fault {
                    discover: code.map(|code| match code {
                        super::catalogue::Code::Taste => "taste".to_string(),
                        super::catalogue::Code::Fault(fault) => match fault {
                            super::pool::BuildFault::Offline => "offline",
                            super::pool::BuildFault::Unreachable => "unreachable",
                            super::pool::BuildFault::Throttled => "throttled",
                            super::pool::BuildFault::Nothing => "nothing",
                        }
                        .to_string(),
                    }),
                    ..Default::default()
                },
            };
            Event::BuildFailed { code: super::fault::confirmed(super::fault::problem_of(&fault, timed_out()), Some(network().connected)) }
        }
    }
}

/// Thirty seconds of a song, played while it is fetched (the phone's `preview`): a song that came
/// from Deezer asked for by its number there, any other searched for by its name and taken only
/// where a track is surely the same recording. Whatever goes wrong goes wrong quietly: no preview,
/// and the song on its way as if none had been asked for.
fn preview(id: String, song: Song) {
    let found = match super::preview::shop_track_of(&song.recording_mbid) {
        Some(number) => super::deezer::track_by_id(number, &|| false).ok().flatten(),
        None => super::deezer::search_tracks(&super::preview::preview_query(&song.artist, &song.title), &|| false)
            .ok()
            .and_then(|tracks| super::preview::pick_preview(&song.artist, &song.title, song.duration_sec.flatten(), &tracks).cloned()),
    };
    let address = found.and_then(|track| track.preview).filter(|a| super::preview::is_preview_address(Some(a)));
    let Some(address) = address else {
        return dispatch(Event::Previewed { id, state: core::PreviewState::None });
    };
    let _ = slint::invoke_from_event_loop(move || {
        // Looked at again before anything is played: the song may have come, or another been
        // clicked, in the moment this took.
        let wanted = with_engine(|engine| engine.state.preview.as_ref().is_some_and(|p| p.id == id)).unwrap_or(false);
        if !wanted {
            return;
        }
        if crate::audio::preview::start(&id, &address) {
            crate::playing::give_speaker();
        } else {
            apply(Event::Previewed { id, state: core::PreviewState::None });
        }
    });
}

/// Discover's own jobs as the queue has them now.
fn own_jobs() -> Event {
    let jobs: Vec<Value> = store::jobs().into_iter().filter(|job| job.get("discoverKey").is_some_and(|key| !key.is_null())).collect();
    Event::Jobs { jobs, paused: store::paused() }
}

/// Starts Discover for the window: the queue followed, previews heard, the list looked over.
pub fn attach() {
    store::when_told(|_| dispatch(own_jobs()));
    crate::audio::preview::when_told(Box::new(|id, state| {
        let state = match state {
            "playing" => core::PreviewState::Playing,
            "ended" => core::PreviewState::Ended,
            "failed" => core::PreviewState::Failed,
            "stopped" => core::PreviewState::Stopped,
            _ => return,
        };
        // The preview of a song listened to is listening's.
        if id != "listen" {
            dispatch(Event::Previewed { id: id.to_string(), state });
        }
    }));
    dispatch(own_jobs());
    maintain();
}

/// Looks over the list (maintainDiscover): is a refresh due, is it short, are there files nobody
/// needs. What is kept away is read afresh, since a backup brought in rewrites it.
pub fn maintain() {
    std::thread::spawn(|| {
        let Some(shared) = shared() else { return };
        let away = Arc::new(super::store::exclusions(&shared, now_ms()));
        let hidden = super::feedback::blocked_artist_ids(&shared).into_iter().collect();
        dispatch(Event::Maintain { network: Some(network()), away, hidden });
    });
}

/// The library has been read (Rows::on_read): where Discover found none before, it is built
/// now, as the phone's does once its library is confirmed (engine.ts, `noLibrary`).
pub fn library_read() {
    let waiting = with_engine(|engine| engine.state.building.is_none() && engine.state.problem.as_ref().is_some_and(|problem| problem.code == ProblemCode::NoLibrary));
    if waiting == Some(true) && !crate::songs::library().0.is_empty() {
        maintain();
    }
}

/// [told] whenever what Discover shows may have changed, on the window's thread.
pub fn when_changed(told: impl Fn() + 'static) {
    WATCHERS.with(|watchers| watchers.borrow_mut().push(Box::new(told)));
}

/// Discover as it is to be shown, in the language of the moment (discoverView).
pub fn view() -> Option<Arc<DiscoverView>> {
    let place = crate::words::now();
    with_engine(|engine| view::view_of(&engine.state, &mut engine.cache, place))
}

/// What the player is doing, told by the player (playerChanged).
pub fn player_changed(current: Option<String>, queue: Vec<String>, playing: bool) {
    let same = ENGINE.with(|engine| {
        engine.borrow().as_ref().is_some_and(|engine| {
            engine.state.player.current_id == current && engine.state.player.queue == queue && engine.state.player.playing == playing
        })
    });
    // Later, not now: told from inside the player's own changes, which an effect may be.
    if !same {
        dispatch(Event::Player { current_id: current, queue, playing });
    }
}

/// The preview being heard of a song of the list, for the bar of what is playing.
pub struct HeardPreview {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
}

pub fn heard_preview() -> Option<HeardPreview> {
    if !ENGINE.with(|engine| engine.borrow().is_some()) {
        return None;
    }
    let view = view()?;
    view.preview.as_ref().map(|p| HeardPreview { id: p.id.clone(), title: p.title.clone(), artist: p.artist.clone(), cover_url: p.cover_url.clone() })
}

// What can be done to Discover (discoverActions).

/// Plays the song: at once if it is ready, and as soon as it is if not.
pub fn play(id: &str) {
    apply(Event::Play { id: id.to_string() });
}
pub fn keep(id: &str) {
    apply(Event::Keep { id: id.to_string() });
}
pub fn exclude(id: &str, artist: bool) {
    apply(Event::Exclude { id: id.to_string(), artist });
}
pub fn undo() {
    apply(Event::Undo);
}
pub fn refresh() {
    apply(Event::Refresh);
}
pub fn find_more() {
    apply(Event::FindMore);
}
pub fn dismiss(what: core::Dismissed) {
    apply(Event::Dismiss { what });
}
pub fn configure(value: super::policy::DiscoverSettings) {
    apply(Event::Settings { value });
}

/// Lets a song that was excluded be recommended again (allowAgain), by its id and its name.
pub fn allow_again(id: &str, key: &str) {
    apply(Event::Allow { id: id.to_string(), key: key.to_string() });
}

// What the player's similar songs is given (autoplaySource, callForAutoplay, lendToAutoplay,
// growForAutoplay).

/// One song of the list as the player's similar songs chooses from it.
pub struct SourceItem {
    pub song: Song,
    pub track: Option<crate::library::Track>,
    pub heard: bool,
    pub lost: bool,
}

/// The list and the pool as the player's similar songs chooses from them (autoplaySource): a new
/// list in the making is not offered, its songs being got ready for the list's own sake.
pub struct Source {
    pub network: Option<(bool, bool)>,
    pub wifi_only: bool,
    pub items: Vec<SourceItem>,
    pub pool: Vec<Song>,
}

pub fn autoplay_source() -> Option<Source> {
    with_engine(|engine| {
        let s = &engine.state;
        Source {
            network: s.network.as_ref().map(|n| (n.connected, n.wifi)),
            wifi_only: s.settings.wifi_only,
            items: s
                .list
                .iter()
                .map(|item| SourceItem {
                    song: item.song.clone(),
                    track: item.track.as_ref().and_then(player_track),
                    heard: item.heard_at.is_some(),
                    lost: !core::playable(item),
                })
                .collect(),
            pool: s.pool.as_ref().clone(),
        }
    })
}

/// Has these songs got ready for the player (callForAutoplay): see `call` in the core.
pub fn call_for_autoplay(songs: Vec<Song>) {
    dispatch(Event::Call { songs });
}

/// Says these files were put in the queue by the player's similar songs (lendToAutoplay).
pub fn lend_to_autoplay(track_ids: Vec<String>) {
    dispatch(Event::Lend { track_ids });
}

/// When songs were last gathered around what was playing.
static GROWN_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Gathers songs around the artists playing, into the pool, for when nothing Discover has is near
/// them (growForAutoplay): the same asking a list is built by, started from these artists, held
/// to Discover's own restraint (not while a list is built, no oftener than a quarter of an hour).
/// Whatever goes wrong goes wrong quietly; the library plays meanwhile.
pub fn grow_for_autoplay(artists: Vec<String>) {
    let building = with_engine(|engine| engine.state.building.is_some()).unwrap_or(true);
    let since = now_ms() - GROWN_AT.load(Ordering::SeqCst);
    if building || artists.is_empty() || (0..core::BUILD_EVERY_MS).contains(&since) || BUILDING.swap(true, Ordering::SeqCst) {
        return;
    }
    GROWN_AT.store(now_ms(), Ordering::SeqCst);
    // The window's library, read on its thread (build).
    let (everything, root) = crate::songs::library();
    std::thread::spawn(move || {
        let began = Instant::now();
        let music: Vec<_> = everything.iter().filter(|t| !crate::library::is_tape(&t.folder, &root)).cloned().collect();
        let options = super::catalogue::BuildOptions { around: artists, ..Default::default() };
        let answer = shared().map(|shared| super::catalogue::build_pool(&music, &shared, now_ms(), &|_| {}, &|| began.elapsed() >= BUILD_MS, &options));
        BUILDING.store(false, Ordering::SeqCst);
        if let Some(Ok(gathered)) = answer {
            let owned: std::collections::HashSet<String> = everything.iter().map(|t| super::policy::song_key(&t.title, t.artist.as_deref())).collect();
            let pool: Vec<Song> = gathered
                .iter()
                .filter_map(|one| serde_json::to_value(one).ok().and_then(|v| serde_json::from_value::<Song>(v).ok()))
                .filter(|song| !owned.contains(&core::song_key(song)))
                .collect();
            dispatch(Event::Grown { pool });
        }
    });
}
