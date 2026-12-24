//! Finding the video for a job that was asked for by name (the phone's youtube/finder.ts, with
//! the native half it asks: DownloadStore.awaitFind, the queue's search and resolveFind).
//!
//! Such a job waits in the queue like any other, and the queue decides when its turn to be
//! looked for has come: after whatever is ahead of it, never beside a download. What the queue
//! cannot do is choose. Which of twenty results is the same recording (not the live take, not the
//! cover, not something else of the same name) is `choose_video`'s to say (discover/video.rs).
//! So finding is three questions asked one job at a time: which job may be looked for now, what
//! a search for it finds, and which of those it is to fetch. One finder, however many ask; it
//! goes on while names are waiting and ends when none is, or the queue is paused, and is set
//! going again by whoever next has reason to think there is something to find (`kick`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::failure::{Failure, Trouble};
use super::{data, innertube, store};

/// Whether the finder is at work.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Whether it is standing there asking for a name this moment: rule 6 of the queue, what keeps
/// a worker up for names to come.
static WAITING: AtomicBool = AtomicBool::new(false);
/// The job being searched for, and how to stop its search (a tap does not wait for a search that
/// was only being made on the chance of one: `store::enqueue_find`'s give way).
static SEARCHING: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

/// How long a claim is held before the finder asks itself whether to go on (FIND_WAIT_MS's
/// patience): answered at once by a name whose turn it is.
const PATIENCE: Duration = Duration::from_secs(25);
/// How often a claim that found nothing is asked again while names wait (POLL_MS).
const POLL: Duration = Duration::from_millis(250);

pub fn waiting() -> bool {
    WAITING.load(Ordering::SeqCst)
}

/// Whether job [id] is being searched for now: the queue leaves its claim alone meanwhile.
pub fn searching(id: &str) -> bool {
    SEARCHING.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|(current, _)| current == id)
}

/// Stops the search for job [id], where it is the one under way.
pub fn stop_search(id: &str) {
    if let Some((current, stop)) = SEARCHING.lock().unwrap_or_else(|p| p.into_inner()).as_ref()
        && current == id
    {
        stop.store(true, Ordering::SeqCst);
    }
}

/// There may be something to find (kickFinder): starts the finder unless it is at work already.
pub fn kick() {
    if cfg!(any(test, feature = "testing")) || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new().name("jukebox-finder".into()).spawn(|| {
        find_while_waiting();
        RUNNING.store(false, Ordering::SeqCst);
    });
    if started.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Asks for a name to look for, holding the question until one's turn comes, no name is left to
/// wait for, or the patience is up (awaitFind): standing here is what tells the worker there is
/// somebody to do the finding.
fn await_find() -> Option<Value> {
    let deadline = Instant::now() + PATIENCE;
    WAITING.store(true, Ordering::SeqCst);
    let found = loop {
        if let Some(job) = store::claim_find() {
            break Some(job);
        }
        let jobs = store::jobs();
        let names = jobs.iter().any(|j| j.get("status").and_then(Value::as_str) == Some("queued") && j.get("video").and_then(|v| v.get("find")).is_some_and(Value::is_object));
        if Instant::now() >= deadline || store::paused() || !names {
            break None;
        }
        std::thread::sleep(POLL);
    };
    WAITING.store(false, Ordering::SeqCst);
    found
}

/// Looks for the video of every job asked for by name, each in its turn, for as long as any is
/// waiting (findWhileWaiting).
fn find_while_waiting() {
    loop {
        match await_find() {
            Some(job) => find_one(&job),
            None => {
                let jobs = store::jobs();
                let names = jobs.iter().any(|j| j.get("status").and_then(Value::as_str) == Some("queued") && j.get("video").and_then(|v| v.get("find")).is_some_and(Value::is_object));
                if store::paused() || !names {
                    return;
                }
            }
        }
    }
}

/// Sees one claimed job through (findOne): a search for what it says to look for, the choosing,
/// and what that came to told to the queue. A search that fails is written on its job, with why.
fn find_one(job: &Value) {
    let Some(id) = job.get("id").and_then(Value::as_str).map(str::to_string) else { return };
    let Some(find) = job.get("video").and_then(|v| v.get("find")).cloned() else { return };
    let query = find.get("query").and_then(Value::as_str).unwrap_or("").to_string();
    let stop = Arc::new(AtomicBool::new(false));
    *SEARCHING.lock().unwrap_or_else(|p| p.into_inner()) = Some((id.clone(), stop.clone()));
    let answer = if store::is_finding(&id) { search(&query, &|| stop.load(Ordering::SeqCst)) } else { Err(Failure::Failed.into()) };
    *SEARCHING.lock().unwrap_or_else(|p| p.into_inner()) = None;
    match answer {
        // Given way to a tap: the job has been put back in its place already.
        Err(_) if stop.load(Ordering::SeqCst) => {}
        Err(trouble) => store::fail_find(&id, &trouble),
        Ok(videos) => {
            store::searched(&id);
            // Results it could not read are results with nothing in them that fits.
            let chosen = choose(&find, &videos);
            store::resolve_find(&id, chosen.as_ref());
        }
    }
}

/// What a search for [query] finds, as the videos the chooser reads (the queue's search: twenty
/// results, videos only).
fn search(query: &str, stopped: &dyn Fn() -> bool) -> Result<Vec<Value>, Trouble> {
    let answer = innertube::search(query, innertube::VIDEOS_ONLY, 20, stopped)?;
    Ok(data::results(&answer, 20).into_iter().filter_map(|video| serde_json::to_value(video).ok()).collect())
}

/// Which of [videos] is the song [find] asks for, if any (chooseVideo, discover/video.rs).
fn choose(find: &Value, videos: &[Value]) -> Option<Value> {
    let said = |key: &str| find.get(key).and_then(Value::as_str).unwrap_or("");
    let wanted = crate::discover::video::Wanted {
        title: said("title"),
        artist: said("artist"),
        duration_sec: find.get("durationSec").and_then(Value::as_f64),
        loose: find.get("loose").and_then(Value::as_bool).unwrap_or(false),
    };
    crate::discover::video::choose_video(&wanted, videos).cloned()
}
