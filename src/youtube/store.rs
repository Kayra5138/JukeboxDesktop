//! The queue kept and worked through (the phone's DownloadStore.kt and DownloadService.kt): the
//! jobs in `youtube-downloads.json` beside the database and the queue's state in
//! `youtube-queue.json`, written whole at every change worth writing; one worker thread that
//! fetches one job at a time as the queue says, tells the window as it goes, and puts each song
//! in the music folder, tagged, where the library is read again at once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::failure::{Failure, Trouble};
use super::queue::{Next, Outside, Queue, Stop};
use crate::{db, library, places};

struct Store {
    queue: Queue,
    loaded: bool,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| {
    Mutex::new(Store {
        queue: Queue::new(library::now_ms, || new_uuid()),
        loaded: false,
    })
});

/// Whether the worker is up.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The job being fetched and how to stop it.
static CURRENT: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);
/// Told of every change worth showing; a percentage at most four times a second.
static TOLD: Mutex<Vec<Box<dyn Fn(bool) + Send>>> = Mutex::new(Vec::new());
static LAST_PERCENT: Mutex<Option<Instant>> = Mutex::new(None);

/// An id as the phone's UUID.randomUUID() writes one.
pub fn new_uuid() -> String {
    let n = fastrand::u128(..);
    let hex = format!("{n:032x}");
    // Version 4, the variant of RFC 4122.
    format!("{}-{}-4{}-{:x}{}-{}", &hex[0..8], &hex[8..12], &hex[13..16], 8 + (n >> 60 & 3) as u8, &hex[17..20], &hex[20..32])
}

/// Beside the database, as the phone keeps them beside its own files (`noBackupFilesDir`). A
/// test reads none: the queue a test makes is its own.
fn beside_database(name: &str) -> PathBuf {
    if cfg!(any(test, feature = "testing")) {
        return std::env::temp_dir().join(format!("jukebox-test-{}-none", std::process::id())).join(name);
    }
    places::database().with_file_name(name)
}

pub fn jobs_file() -> PathBuf {
    beside_database("youtube-downloads.json")
}

fn state_file() -> PathBuf {
    beside_database("youtube-queue.json")
}

/// Whether the jobs changed while the store was held, whole or by a percentage: told once it is
/// let go (Held). Those told read the jobs again (Discover, the Search tab), which takes the
/// store's lock; told while it was still held, the worker locked itself out and the window waited
/// on it for good (the app did not answer a click).
static TELL_WHOLE: AtomicBool = AtomicBool::new(false);
static TELL_PART: AtomicBool = AtomicBool::new(false);

/// The store, held: let go before anyone is told what changed in it.
struct Held(Option<std::sync::MutexGuard<'static, Store>>);

impl std::ops::Deref for Held {
    type Target = Store;
    fn deref(&self) -> &Store {
        self.0.as_ref().expect("held until dropped")
    }
}

impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Store {
        self.0.as_mut().expect("held until dropped")
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.0.take());
        if TELL_WHOLE.swap(false, Ordering::AcqRel) {
            TELL_PART.store(false, Ordering::Release);
            tell(true);
        } else if TELL_PART.swap(false, Ordering::AcqRel) {
            tell(false);
        }
    }
}

fn store() -> Held {
    let mut store = Held(Some(STORE.lock().unwrap_or_else(|p| p.into_inner())));
    if !store.loaded {
        store.loaded = true;
        if let Ok(written) = std::fs::read_to_string(jobs_file()) {
            store.queue.read(&written);
        }
        if let Ok(written) = std::fs::read_to_string(state_file()) {
            store.queue.read_state(&written);
        }
        // A worker that died left its job half done: tried again in its turn, or found in the
        // library where its file got there.
        store.queue.recover(&|job| published(job));
        store.queue.compact();
        persist(&mut store);
    }
    store
}

/// Whether a job's file is in the music folder: its track is still where the library saw it.
fn published(job: &Value) -> bool {
    let Some(track) = job.get("trackId").and_then(Value::as_str) else { return false };
    if track.starts_with("listen:") || track.starts_with("discover:") {
        return job.get("id").and_then(Value::as_str).is_some_and(|id| super::discover_files::track(id).is_some());
    }
    let Ok(shared) = db::open(&places::database()) else { return false };
    let found: Option<(String, String)> = shared
        .query_row("SELECT folder, filename FROM track_files WHERE track_id = ?1", [track], |row| Ok((row.get(0)?, row.get(1)?)))
        .ok();
    found.is_some_and(|(folder, filename)| {
        folder.split('/').filter(|p| !p.is_empty()).fold(places::home(), |path, part| path.join(part)).join(filename).exists()
    })
}

fn persist(store: &mut Store) {
    let jobs = std::mem::take(&mut store.queue.changed);
    let state = std::mem::take(&mut store.queue.state_changed);
    if jobs && let Err(error) = places::write_whole(&jobs_file(), &store.queue.written()) {
        eprintln!("downloads: the queue could not be written: {error}");
    }
    if state {
        let _ = places::write_whole(&state_file(), &store.queue.state_written());
    }
    if jobs || state {
        TELL_WHOLE.store(true, Ordering::Release);
    }
}

fn tell(whole: bool) {
    if !whole {
        let mut last = LAST_PERCENT.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|at| at.elapsed() < Duration::from_millis(250)) {
            return;
        }
        *last = Some(Instant::now());
    }
    for told in TOLD.lock().unwrap_or_else(|p| p.into_inner()).iter() {
        told(whole);
    }
}

/// [told] is called, on the worker's thread or the caller's, whenever the jobs change; `true`
/// for a change worth reading the whole of them again for, `false` for a percentage. Each who
/// asks is told: the Search tab, listening, Discover.
pub fn when_told(told: impl Fn(bool) + Send + 'static) {
    TOLD.lock().unwrap_or_else(|p| p.into_inner()).push(Box::new(told));
}

/// Does [change] to the queue, writes down what it changed, and wakes the worker for it.
fn kept<T>(change: impl FnOnce(&mut Queue) -> T) -> T {
    let mut store = store();
    let out = change(&mut store.queue);
    persist(&mut store);
    out
}

/// Every job, in the order they are worked through.
pub fn jobs() -> Vec<Value> {
    store().queue.jobs.clone()
}

pub fn paused() -> bool {
    store().queue.paused
}

/// The music folder as the phone writes it, `Music/Jukebox`, which a job's `folder` is.
fn library_root() -> String {
    db::open(&places::database()).map(|shared| places::root(&shared)).unwrap_or_else(|_| "Music/Jukebox".into())
}

/// Whether a finished job's file is still there: one of Discover's or a song listened to in its
/// private folder, any other in the library (exists).
fn exists(job: &Value) -> bool {
    if job.get("discoverKey").is_some_and(|key| !key.is_null()) {
        return job.get("id").and_then(Value::as_str).is_some_and(|id| super::discover_files::track(id).is_some());
    }
    published(job)
}

pub fn enqueue(video: Value, format: &str) -> Result<String, Trouble> {
    let root = library_root();
    let id = kept(|queue| queue.enqueue(video, format, &root, None, &exists))?;
    wake();
    Ok(id)
}

pub fn enqueue_batch(videos: Vec<Value>, format: &str) -> Result<Vec<String>, Trouble> {
    let root = library_root();
    let ids = kept(|queue| queue.enqueue_batch(videos, format, &root, &exists))?;
    wake();
    Ok(ids)
}

/// [videos] fetched into [folder] (as the phone writes one, `Music/Jukebox/Tapes/<show>`), not
/// the music folder: a podcast's episodes, tapes of its folder (enqueueBatchAsync's folder).
pub fn enqueue_batch_into(videos: Vec<Value>, format: &str, folder: &str) -> Result<Vec<String>, Trouble> {
    let ids = kept(|queue| queue.enqueue_batch(videos, format, folder, &exists))?;
    wake();
    Ok(ids)
}

pub fn cancel(id: &str) {
    if kept(|queue| queue.cancel(id)) == Stop::Download {
        stop_current(id);
    }
}

pub fn cancel_all() {
    for (id, stop) in kept(Queue::cancel_all) {
        if stop == Stop::Download {
            stop_current(&id);
        }
    }
}

fn stop_current(id: &str) {
    if let Some((current, stop)) = CURRENT.lock().unwrap_or_else(|p| p.into_inner()).as_ref()
        && current == id
    {
        stop.store(true, Ordering::SeqCst);
    }
}

pub fn retry(id: &str) -> Result<(), Trouble> {
    kept(|queue| queue.retry(id))?;
    wake();
    Ok(())
}

pub fn move_before(id: &str, before: Option<&str>) {
    kept(|queue| queue.move_before(id, before));
}

/// A search somebody made has ended (DownloadStore.touched): Discover's own wait after it.
pub fn touched() {
    kept(Queue::touch);
}

pub fn set_paused(paused: bool) {
    kept(|queue| queue.set_paused(paused));
    if !paused {
        wake();
    }
}

pub fn clear_finished() {
    kept(Queue::clear_finished);
}

/// The covers downloads brought, by song (DownloadStore.artwork): the picture a job kept for
/// the file it made, where it is still there; the newest job's where a song has several.
pub fn artworks() -> std::collections::HashMap<String, PathBuf> {
    let mut found = std::collections::HashMap::new();
    for job in store().queue.jobs.iter() {
        if job.get("status").and_then(Value::as_str) != Some("done") {
            continue;
        }
        let (Some(track), Some(uri)) = (job.get("trackId").and_then(Value::as_str), job.get("artworkUri").and_then(Value::as_str)) else { continue };
        let Some(path) = url::Url::parse(uri).ok().filter(|u| u.scheme() == "file").and_then(|u| u.to_file_path().ok()) else { continue };
        if path.is_file() {
            found.insert(track.to_string(), path);
        }
    }
    found
}

/// What the queue is told of the world each time it is asked: whether the finder is standing
/// there asking for a name and which job it is searching for. A computer's connection is taken
/// to be one Discover may use however it is told to keep to Wi-Fi: the desktop knows of no
/// metered one.
fn outside_now(work: impl FnOnce(&Outside) -> Next) -> Next {
    let searching = |id: &str| super::finder::searching(id);
    let outside = Outside { finder_waiting: super::finder::waiting(), searching: Some(&searching), ..Default::default() };
    work(&outside)
}

fn wants_now(queue: &mut Queue) -> bool {
    let searching = |id: &str| super::finder::searching(id);
    let outside = Outside { finder_waiting: super::finder::waiting(), searching: Some(&searching), ..Default::default() };
    queue.wants(&outside)
}

/// A video listened to without keeping it (listenAsync): fetched first, into Discover's own
/// files; answers with its job. Its picture is fetched meanwhile, so that it is a file when the
/// song is stored.
pub fn listen(video: Value) -> Result<String, Trouble> {
    let root = library_root();
    super::sleeve::thumbnail_ahead(&video);
    let id = kept(|queue| queue.listen(video, "original", &root, &exists))?;
    wake();
    Ok(id)
}

/// A song to fetch by name (enqueueFindAsync). [front] is a song somebody tapped in Discover and
/// is waiting to hear (rule 9): a search made only on the chance of a tap gives way to it. [hold]
/// is one to be looked for and kept until it is wanted (rule 10). The sleeve's address is known
/// already, and is fetched from now.
pub fn enqueue_find(video: Value, format: &str, discover_key: Option<&str>, front: bool, hold: bool) -> Result<String, Trouble> {
    if discover_key.is_some() {
        super::sleeve::ahead(video.get("discoverCover").and_then(Value::as_str));
    }
    let root = library_root();
    let id = kept(|queue| queue.enqueue_find(video, format, &root, discover_key, &exists, front, hold))?;
    if front {
        for stopped in kept(Queue::give_way) {
            super::finder::stop_search(&stopped);
        }
    }
    wake();
    Ok(id)
}

/// The finder's question (claimFindAsync): the job whose video it may look for now.
pub fn claim_find() -> Option<Value> {
    let searching = |id: &str| super::finder::searching(id);
    let job = kept(|queue| queue.claim_find(&Outside { finder_waiting: true, searching: Some(&searching), ..Default::default() }));
    if job.is_some() {
        wake();
    }
    job
}

/// Whether job [id] is the one being looked for: a search is made only while it is.
pub fn is_finding(id: &str) -> bool {
    store().queue.is_finding(id)
}

pub fn searched(id: &str) {
    kept(|queue| queue.searched(id));
}

pub fn fail_find(id: &str, trouble: &Trouble) {
    kept(|queue| queue.fail_find(id, trouble));
}

/// What looking for job [id] came to (resolveFindAsync).
pub fn resolve_find(id: &str, video: Option<&Value>) {
    let _ = kept(|queue| queue.resolve_find(id, video, &exists));
    wake();
}

/// Job [id]'s song put in the library (keepDiscoverAsync): copied there under its name, and a
/// receipt written for it as for any download, its sleeve with it, so that the Downloaded list
/// has it and the library's cover is the one it was shown with. Answers the song it became.
pub fn keep_discover(id: &str) -> Result<String, Trouble> {
    let sleeve = super::discover_files::sleeve_of(id);
    let track = super::discover_files::promote(id)?;
    record_promotion(id, &track, sleeve.as_deref());
    Ok(track)
}

/// The receipt of a song kept from Discover's own (recordPromotion): a finished job of the
/// library's, the video as it was without `listen`, so that it is looked up as any download is
/// and never let go again.
fn record_promotion(id: &str, track: &str, sleeve: Option<&Path>) {
    let root = library_root();
    kept(|queue| {
        if queue.jobs.iter().any(|j| j.get("trackId").and_then(Value::as_str) == Some(track) && j.get("discoverKey").is_none_or(Value::is_null)) {
            return;
        }
        let Some(source) = queue.jobs.iter().find(|j| j.get("id").and_then(Value::as_str) == Some(id)).cloned() else { return };
        let now = library::now_ms();
        let mut receipt = source;
        for (name, value) in [
            ("id", Value::String(new_uuid())),
            ("discoverKey", Value::Null),
            ("trackId", Value::String(track.to_string())),
            ("folder", Value::String(root.clone())),
            ("status", Value::String("done".into())),
            ("progress", Value::from(100)),
            ("described", Value::Bool(false)),
            ("artworkUri", sleeve.and_then(|p| url::Url::from_file_path(p).ok()).map_or(Value::Null, |u| Value::String(u.to_string()))),
            ("createdAt", Value::from(now)),
            ("finishedAt", Value::from(now)),
            ("automatic", Value::Bool(false)),
            ("cleared", Value::Bool(false)),
        ] {
            receipt[name] = value;
        }
        if let Some(video) = receipt.get_mut("video").and_then(Value::as_object_mut) {
            video.remove("listen");
        }
        queue.jobs.push(receipt);
        queue.changed = true;
    });
}

/// Lets go of the private files of jobs [ids], all but those the player's queue has
/// ([protected], by track id: the caller, on the window's thread, names its queue) or that are
/// still under way; their jobs are forgotten with them (cleanDiscoverAsync, forgetDiscovery).
/// Answers which went.
pub fn clean_discover(ids: &[String], protected: &[String]) -> Vec<String> {
    let keep: Vec<String> = protected.to_vec();
    let active: Vec<String> = jobs()
        .iter()
        .filter(|j| j.get("status").and_then(Value::as_str).is_some_and(|s| super::queue::ACTIVE.contains(&s)))
        .filter_map(|j| j.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let removed = super::discover_files::clean(ids, &keep, &active);
    if !removed.is_empty() {
        kept(|queue| {
            let before = queue.jobs.len();
            queue.jobs.retain(|j| {
                let id = j.get("id").and_then(Value::as_str).unwrap_or("");
                !(removed.iter().any(|r| r == id)
                    && j.get("discoverKey").is_some_and(|k| !k.is_null())
                    && !j.get("status").and_then(Value::as_str).is_some_and(|s| super::queue::ACTIVE.contains(&s)))
            });
            if queue.jobs.len() != before {
                queue.changed = true;
            }
        });
    }
    removed
}

/// Starts the worker where the queue has something for it (DownloadService.wake), and the
/// finder where a name is waiting to be looked for.
pub fn wake() {
    if kept(|queue| queue.names_waiting()) {
        super::finder::kick();
    }
    let wants = kept(wants_now);
    if !wants || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("jukebox-downloads".into())
        .spawn(|| {
            loop {
                match kept(|queue| outside_now(|outside| queue.next(outside))) {
                    Next::Take(job) => fetch(job),
                    Next::Wait(millis) => std::thread::sleep(Duration::from_millis(millis.clamp(50, 1000) as u64)),
                    Next::Idle => break,
                }
            }
            RUNNING.store(false, Ordering::SeqCst);
            // Something may have been asked for after the queue was last looked at.
            if kept(wants_now) {
                wake();
            }
        })
        .map_or_else(|_| RUNNING.store(false, Ordering::SeqCst), |_| ());
}

fn change(id: &str, status: &str, progress: i64) {
    let mut store = store();
    store.queue.change(id, status, progress, None, None);
    let whole = store.queue.changed;
    persist(&mut store);
    if !whole {
        TELL_PART.store(true, Ordering::Release);
    }
}

/// Where a job's files are made before the one kept goes into the music folder.
fn work_folder(id: &str) -> PathBuf {
    places::library_cache().parent().map_or_else(|| PathBuf::from("youtube"), |cache| cache.join("youtube")).join(id)
}

/// Fetches the sleeve of a song that was stored without one, and joins it to the song when it
/// comes (pictureLater, DownloadStore.pictured); on a thread of its own, as nothing waits for it.
fn picture_later(id: &str, video: Value) {
    let id = id.to_string();
    let _ = std::thread::Builder::new().name("jukebox-sleeve".into()).spawn(move || {
        let cover = video.get("discoverCover").and_then(Value::as_str);
        let Some(sleeve) = super::sleeve::carried(cover, &video, &|| false) else { return };
        if super::discover_files::picture(&id, &sleeve) {
            let uri = url::Url::from_file_path(&sleeve).map(|u| u.to_string()).ok();
            kept(|queue| {
                if let Some(at) = queue.jobs.iter().position(|j| j.get("id").and_then(Value::as_str) == Some(id.as_str())) {
                    queue.jobs[at]["artworkUri"] = uri.map_or(Value::Null, Value::String);
                    queue.changed = true;
                }
            });
        }
    });
}

fn fetch(job: Value) {
    let id = job.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let cancelled = Arc::new(AtomicBool::new(store().queue.is_cancelling(&id)));
    *CURRENT.lock().unwrap_or_else(|p| p.into_inner()) = Some((id.clone(), cancelled.clone()));
    let folder = work_folder(&id);
    let outcome = fetch_into(&job, &folder, &cancelled);
    *CURRENT.lock().unwrap_or_else(|p| p.into_inner()) = None;
    // A podcast's episode that broke off keeps what came, for Retry to carry on from (direct);
    // anything else, and anything cancelled, is cleared away.
    let direct = job["video"]["direct"].as_bool() == Some(true);
    if outcome.is_ok() || !direct || cancelled.load(Ordering::SeqCst) {
        let _ = std::fs::remove_dir_all(&folder);
    }
    match outcome {
        Ok((track, artwork)) => {
            let private = track.starts_with("listen:") || track.starts_with("discover:");
            let bare = artwork.is_none();
            kept(|queue| {
                if let Some(at) = queue.jobs.iter().position(|j| j.get("id").and_then(Value::as_str) == Some(id.as_str())) {
                    queue.jobs[at]["artworkUri"] = artwork.map_or(Value::Null, Value::String);
                }
                queue.complete(&id, &track);
            });
            if private {
                // Its sleeve had not come in time: fetched now, and given to the song when it does.
                if bare {
                    picture_later(&id, job.get("video").cloned().unwrap_or(Value::Null));
                }
            } else {
                // Fetched for a place on a record (the rest of a record, Discover's songs of
                // one): filed there before the library reads it (fileUnderAlbum).
                if let Ok(db) = crate::db::open(&crate::places::database()) {
                    crate::album::placement::file_under_album(&db, &track, &job["video"]);
                }
                arrived(&track);
            }
        }
        Err(trouble) => {
            let was_cancelled = cancelled.load(Ordering::SeqCst) || trouble.detail.as_deref() == Some("Cancelled");
            if !was_cancelled {
                eprintln!("downloads: {id}: {trouble}");
            }
            let mut store = store();
            if was_cancelled {
                store.queue.change(&id, "cancelled", 0, None, None);
            } else {
                store.queue.change(&id, "failed", 0, Some(&trouble), None);
            }
            persist(&mut store);
        }
    }
}

/// The lists brought in from YouTube brought up to date by what has arrived (the phone's reading
/// of the jobs, syncYouTubePlaylists): the library's own jobs only, not Discover's, nor a song
/// listened to, which is no song of a playlist's until it is kept.
pub fn sync_lists() {
    let own: Vec<Value> = jobs().into_iter().filter(|j| j.get("discoverKey").is_none_or(Value::is_null)).collect();
    if let Ok(shared) = db::open(&places::database())
        && super::playlists::sync(&shared, &own, library::now_ms()).unwrap_or(false)
    {
        let _ = slint::invoke_from_event_loop(crate::lists::changed_elsewhere);
    }
}

/// A song that has just come: the library read again for it, its cover made, and it described
/// as the phone describes a download (describeTrack: looked up, as Tags' Look up missing does).
fn arrived(track: &str) {
    let track = track.to_string();
    let _ = slint::invoke_from_event_loop(move || {
        crate::songs::read_again(move |_| {
            crate::songs::covers_changed();
            sync_lists();
            crate::lookup::describe(&track);
        });
    });
}

/// The phone's `fetch`: what the video is, then what it is to be tagged as (Apple asked for its
/// credits and sleeve), then its sound, made the format asked for, tagged, and put in the music
/// folder; answers with the song it became and the sleeve kept for it.
fn fetch_into(job: &Value, folder: &Path, cancelled: &AtomicBool) -> Result<(String, Option<String>), Trouble> {
    let id = job.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let video = job.get("video").cloned().unwrap_or(Value::Null);
    let video_id = video.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let format = job.get("format").and_then(Value::as_str).unwrap_or("mp3").to_string();
    // A file of its own, a podcast's episode, fetched as it is into its show's folder.
    if video.get("direct").and_then(Value::as_bool) == Some(true) && video.get("tape").is_some_and(Value::is_object) {
        return fetch_tape(&id, job, &video, folder, cancelled);
    }
    super::data::url(&video_id)?;
    let stopped = || cancelled.load(Ordering::SeqCst);
    let cancelled_trouble = || Trouble::with(Failure::Failed, "Cancelled");
    change(&id, "preparing", 0);

    let player = super::innertube::player(&video_id)?;
    let info = player.info;
    if super::data::video(&info).is_none() {
        return Err(Failure::Live.into());
    }
    if info.get("duration").and_then(Value::as_f64).unwrap_or(0.) > 7200. {
        return Err(Failure::TooLong.into());
    }
    std::fs::create_dir_all(folder).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    if job.get("discoverKey").is_some_and(|key| !key.is_null()) {
        return fetch_known(&id, &player.streams, &video, &info, folder, cancelled);
    }
    let mut meta = super::metadata::prepare(&info);
    let thumbnail = video.get("thumbnail").and_then(Value::as_str);
    let artwork = super::catalogue::resolve(&info, &mut meta, &video_id, thumbnail, &stopped);
    if stopped() {
        return Err(cancelled_trouble());
    }
    let said = |key: &str| video.get(key).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(str::to_string);
    if let Some(title) = said("discoveryTitle") {
        meta.title = title;
    }
    if let Some(artist) = said("discoveryArtist") {
        meta.artist = artist;
    }

    let fetched = fetch_sound(&video_id, &player.streams, folder, cancelled, &|percent| change(&id, "downloading", percent.clamp(0, 100)))?;
    change(&id, "converting", 100);
    let track = make_and_save(&id, &fetched, &format, &meta, &info, folder, cancelled)?;
    let artwork = artwork.and_then(|path| url::Url::from_file_path(path).ok()).map(|uri| uri.to_string());
    Ok((track, artwork))
}

/// The best of [streams] fetched into [folder] as `source.<ext>`; where YouTube refuses it (403),
/// the best of the other client's streams for [video_id] (innertube::other_streams): one client's
/// streams were refused whole while its player said OK.
fn fetch_sound(video_id: &str, streams: &[super::innertube::Stream], folder: &Path, cancelled: &AtomicBool, progress: &dyn Fn(i64)) -> Result<PathBuf, Trouble> {
    let fetch = |stream: &super::innertube::Stream| {
        let fetched = folder.join(format!("source.{}", stream.ext));
        super::fetch::fetch(stream, &fetched, cancelled, progress).map(|()| fetched)
    };
    let stream = streams.first().ok_or(Trouble::from(Failure::NoAudio))?;
    match fetch(stream) {
        Err(trouble) if trouble.failure == Failure::Refused && !video_id.is_empty() => {
            eprintln!("downloads: the stream refused; the other client's asked");
            let other = super::innertube::other_streams(video_id).ok().and_then(|other| other.into_iter().next());
            match other {
                Some(other) => fetch(&other),
                None => Err(trouble),
            }
        }
        fetched => fetched,
    }
}

/// A podcast's episode (the phone's fetchTape, for a file of its own): nothing of a song's asked,
/// no catalogue; its show's picture fetched from wherever the feed keeps it; the file fetched as
/// it is, from where it got to should it break off (direct), kept as it came, tagged with its
/// name, its show and whose it is; named by the day it came out ahead of its title, so that the
/// show's episodes stand in the order they go; and put in its show's folder of the Tapes folder.
fn fetch_tape(id: &str, job: &Value, video: &Value, folder: &Path, cancelled: &AtomicBool) -> Result<(String, Option<String>), Trouble> {
    let tape = &video["tape"];
    let said = |value: &Value| value.as_str().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let address = super::data::direct(video.get("url").and_then(Value::as_str).unwrap_or(""))?;
    change(id, "preparing", 0);
    let title = said(&tape["title"]).or_else(|| said(&video["title"])).unwrap_or_else(|| "YouTube audio".into());
    let artist = said(&video["channel"]).unwrap_or_default();
    let album = said(&tape["album"]).or_else(|| said(&tape["name"])).unwrap_or_else(|| artist.clone());
    // A podcast's episode wears its show's picture, from wherever the feed keeps it.
    let artwork = said(&video["thumbnail"]).and_then(|cover| {
        crate::covers::artwork::keep_into(&places::artwork(), &cover, &|url| crate::web::secure(url).is_some(), &|address| {
            crate::web::get_secure(address, 10 << 20, "image/*")
        })
        .ok()
    });
    if cancelled.load(Ordering::SeqCst) {
        return Err(Trouble::with(Failure::Failed, "Cancelled"));
    }
    let ending = {
        let path = address.split(['?', '#']).next().unwrap_or("");
        let last = path.rsplit('/').next().unwrap_or("");
        let ending = last.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        if TAPE_AUDIO.contains(&ending.as_str()) { ending } else { "mp3".into() }
    };
    // Fetched where it is kept between tries and between runs of the app: a fetch cut off carries
    // on from where it got to when it is taken up again.
    std::fs::create_dir_all(folder).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let whole = folder.join(format!("whole.{ending}"));
    super::direct::fetch(&address, &whole, cancelled, &|share| change(id, "downloading", share.clamp(0, 100)))?;
    change(id, "converting", 100);
    let meta = super::metadata::Meta { title: title.clone(), artist, album };
    super::save::tag(&whole, &meta, &serde_json::json!({}))?;
    {
        let mut store = store();
        if store.queue.is_cancelling(id) {
            return Err(Trouble::with(Failure::Failed, "Cancelled"));
        }
        store.queue.change(id, "saving", 100, None, None);
        persist(&mut store);
    }
    // A part of a book named by its place in it, an episode by its day.
    let day = tape["date"].as_str().filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-');
    let part = tape["part"].as_i64().filter(|p| *p > 0);
    let name = match (part, day) {
        (Some(part), _) => format!("{part:02} - {title}"),
        (None, Some(day)) => format!("{day} - {title}"),
        _ => title,
    };
    let into = job.get("folder").and_then(Value::as_str).unwrap_or("Music/Jukebox/Tapes");
    let track = publish_into(&whole, &name, into, false)?;
    Ok((track, artwork.and_then(|path| url::Url::from_file_path(path).ok()).map(|uri| uri.to_string())))
}

/// What a tape's file may be, by its ending (the extractor's AUDIO): anything else is taken for an mp3.
const TAPE_AUDIO: &[&str] = &["mp3", "m4a", "opus", "ogg", "aac", "flac", "wav", "mp4"];

/// One of Discover's songs, or one listened to, fetched the short way (fetchKnown): what it is
/// is written on the job already (the catalogue's names, or the video's), so nothing is asked of
/// Apple; the audio as YouTube has it, nothing converted, which was most of the wait; and the song
/// is stored where Discover keeps its own, not in the library, its sleeve whatever has arrived.
fn fetch_known(id: &str, streams: &[super::innertube::Stream], video: &Value, info: &Value, folder: &Path, cancelled: &AtomicBool) -> Result<(String, Option<String>), Trouble> {
    let said = |key: &str| video.get(key).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(str::to_string);
    let title = said("discoveryTitle").or_else(|| said("title")).unwrap_or_else(|| "YouTube audio".into());
    let artist = said("discoveryArtist").or_else(|| said("channel")).unwrap_or_default();
    let album = said("discoveryAlbum").unwrap_or_default();
    let meta = super::metadata::Meta { title: title.clone(), artist: artist.clone(), album: album.clone() };
    let video_id = video.get("id").and_then(Value::as_str).unwrap_or_default();
    let fetched = fetch_sound(video_id, streams, folder, cancelled, &|percent| change(id, "downloading", percent.clamp(0, 100)))?;
    change(id, "converting", 100);
    let audio = if fetched.extension().is_some_and(|e| e == "webm") {
        let opus = folder.join("audio.opus");
        super::convert::webm_to_opus(&fetched, &opus)?;
        opus
    } else {
        let m4a = folder.join("audio.m4a");
        std::fs::rename(&fetched, &m4a).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
        m4a
    };
    if cancelled.load(Ordering::SeqCst) {
        return Err(Trouble::with(Failure::Failed, "Cancelled"));
    }
    super::save::tag(&audio, &meta, info)?;
    {
        let mut store = store();
        if store.queue.is_cancelling(id) {
            return Err(Trouble::with(Failure::Failed, "Cancelled"));
        }
        store.queue.change(id, "saving", 100, None, None);
        persist(&mut store);
    }
    let row = super::discover_files::store(id, &audio, video, &title, &artist, Some(&album))?;
    let track = row.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    Ok((track, row.get("artworkUri").and_then(Value::as_str).map(str::to_string)))
}

/// The fetched stream made the format asked for, tagged, put in the music folder and read by the
/// library: the song it became.
fn make_and_save(id: &str, fetched: &Path, format: &str, meta: &super::metadata::Meta, info: &Value, folder: &Path, cancelled: &AtomicBool) -> Result<String, Trouble> {
    let cancelled_trouble = || Trouble::with(Failure::Failed, "Cancelled");
    let opus = folder.join("audio.opus");
    let kept_as = if fetched.extension().is_some_and(|e| e == "webm") {
        super::convert::webm_to_opus(fetched, &opus)?;
        opus
    } else {
        let m4a = folder.join("audio.m4a");
        std::fs::rename(fetched, &m4a).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
        m4a
    };
    let audio = if format == "mp3" {
        let mp3 = folder.join("audio.mp3");
        super::convert::to_mp3(&kept_as, &mp3, cancelled)?;
        mp3
    } else {
        kept_as
    };
    if cancelled.load(Ordering::SeqCst) {
        return Err(cancelled_trouble());
    }
    super::save::tag(&audio, meta, info)?;

    // Saving is short and not cancelled, as the phone's publication is not.
    {
        let mut store = store();
        if store.queue.is_cancelling(id) {
            return Err(cancelled_trouble());
        }
        store.queue.change(id, "saving", 100, None, None);
        persist(&mut store);
    }
    publish(&audio, &meta.title, false)
}

/// [audio] put in the music folder under [title], and read by the library: the song it became.
/// [copy] where the file stays where it was (a song kept from Discover's own, which the player
/// may be playing from this moment); moved otherwise.
pub fn publish(audio: &Path, title: &str, copy: bool) -> Result<String, Trouble> {
    let shared = db::open(&places::database()).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let music = places::music(&shared);
    put_in(&shared, audio, title, &music, copy)
}

/// [audio] put in [folder], written as the phone writes one (`Music/Jukebox/Tapes/<show>`) from
/// the home folder, and read by the library (LibraryImport.fromDownload with a folder).
pub fn publish_into(audio: &Path, title: &str, folder: &str, copy: bool) -> Result<String, Trouble> {
    let shared = db::open(&places::database()).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let checked = super::data::folder(folder)?;
    let target = checked.split('/').fold(places::home(), |path, part| path.join(part));
    put_in(&shared, audio, title, &target, copy)
}

fn put_in(shared: &rusqlite::Connection, audio: &Path, title: &str, music: &Path, copy: bool) -> Result<String, Trouble> {
    let music = music.to_path_buf();
    std::fs::create_dir_all(&music).map_err(|e| Trouble { failure: Failure::Failed, detail: Some(e.to_string()), lasting: true })?;
    let ext = audio.extension().and_then(|e| e.to_str()).unwrap_or("mp3");
    let name = super::save::safe_name(&format!("{title}.{ext}"));
    let place = super::save::free_place(&music, &name);
    if copy || std::fs::rename(audio, &place).is_err() {
        std::fs::copy(audio, &place).map_err(|e| Trouble { failure: Failure::Failed, detail: Some(e.to_string()), lasting: true })?;
    }
    // The library reads the new file now, so that the job can say which song it became.
    let mut cache = library::Cache::open(&places::library_cache()).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    crate::scan::scan(&music, &places::home(), &shared, &mut cache).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let filename = place.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    shared
        .query_row(
            "SELECT track_id FROM track_files WHERE folder = ?1 AND filename = ?2",
            [library::folder_of(&place, &places::home()), filename],
            |row| row.get(0),
        )
        .map_err(|e| Trouble::with(Failure::Failed, format!("the library did not take the file: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Those told of a change read the jobs again, which takes the store's lock: told while it was
    /// held, the worker locked itself out and the window waited on it for good. So the
    /// only place anyone is told is Held's drop, after the lock is let go.
    #[test]
    fn nobody_is_told_while_the_store_is_held() {
        let whole = include_str!("store.rs");
        let source = &whole[..whole.find("#[cfg(test)]").expect("the tests come last")];
        let calls: Vec<&str> = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//") && !line.starts_with("fn tell(") && line.contains("tell("))
            .collect();
        assert_eq!(calls, ["tell(true);", "tell(false);"], "tell( only in Held's drop: {calls:?}");
        let dropped = source.find("impl Drop for Held").expect("Held lets go before telling");
        let told = source.find("tell(true);").unwrap();
        assert!(told > dropped && source[dropped..told].contains("drop(self.0.take());"));
    }

    #[test]
    fn ids_are_written_as_the_phones() {
        let id = new_uuid();
        assert!(regex::Regex::new(r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$").unwrap().is_match(&id), "{id}");
    }

    #[test]
    fn a_job_reads_back_as_written() {
        let job = json!({"id": "a", "video": {"id": "BaW_jenozKc"}, "status": "done"});
        let mut queue = Queue::new(|| 0, new_uuid);
        queue.read(&Value::Array(vec![job.clone()]).to_string());
        assert_eq!(queue.jobs, vec![job]);
    }

    /// One song fetched from YouTube as the phone fetches it, into JUKEBOX_HOME's music folder
    /// with JUKEBOX_DATA_DIR's database (both must be set: nothing goes near the real ones), in
    /// JUKEBOX_FORMAT (mp3, else original). `cargo test --release -- --ignored fetches_a_song`.
    #[test]
    #[ignore]
    fn fetches_a_song_as_the_phone_saves_it() {
        assert!(std::env::var_os("JUKEBOX_DATA_DIR").is_some() && std::env::var_os("JUKEBOX_HOME").is_some(), "set JUKEBOX_DATA_DIR and JUKEBOX_HOME");
        let format = std::env::var("JUKEBOX_FORMAT").unwrap_or_else(|_| "mp3".into());
        let job = json!({"id": "test-job", "format": format, "folder": "Music/Jukebox",
            "video": {"id": "5fc1hPIEKY0", "url": "https://www.youtube.com/watch?v=5fc1hPIEKY0", "title": "Barış Manço - Dağlar Dağlar",
                "channel": "Emre Müzik Official", "thumbnail": null, "duration": 202}});
        let folder = std::env::temp_dir().join(format!("jukebox-fetch-{}", std::process::id()));
        let (track, artwork) = fetch_into(&job, &folder, &AtomicBool::new(false)).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        eprintln!("became {track}, sleeve {artwork:?}");
        assert!(track.starts_with("desktop:"));
    }

    /// A stream already fetched (JUKEBOX_WEBM: YouTube's WebM, its first pieces will do) made a
    /// song as a download makes one, into JUKEBOX_HOME's music folder with JUKEBOX_DATA_DIR's
    /// database, in JUKEBOX_FORMAT. Asks nobody anything.
    #[test]
    #[ignore]
    fn saves_a_fetched_stream_as_the_phone_saves_it() {
        assert!(std::env::var_os("JUKEBOX_DATA_DIR").is_some() && std::env::var_os("JUKEBOX_HOME").is_some(), "set JUKEBOX_DATA_DIR and JUKEBOX_HOME");
        let webm = std::path::PathBuf::from(std::env::var_os("JUKEBOX_WEBM").expect("JUKEBOX_WEBM"));
        let format = std::env::var("JUKEBOX_FORMAT").unwrap_or_else(|_| "mp3".into());
        let folder = std::env::temp_dir().join(format!("jukebox-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let fetched = folder.join("source.webm");
        std::fs::copy(&webm, &fetched).unwrap();
        let info = json!({"title": "Barış Manço - Dağlar Dağlar", "channel": "Emre Müzik Official", "upload_date": "20160601",
            "description": "A description", "webpage_url": "https://www.youtube.com/watch?v=5fc1hPIEKY0"});
        let meta = super::super::metadata::prepare(&info);
        let track = make_and_save("test-job", &fetched, &format, &meta, &info, &folder, &AtomicBool::new(false)).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        eprintln!("became {track}: {meta:?}");
    }
}
