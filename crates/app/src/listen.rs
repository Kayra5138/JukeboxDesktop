//! Listening without keeping (the phone's lib/listen: index.ts, kept.ts, rules.ts, preview.ts and
//! Listening.tsx): a video found on the Search tab played at once, without its becoming a song of
//! the library. It is fetched first of everything waiting, into the app's own files as a song of
//! Discover's is, and plays the moment it is in, in the bar of what is playing. Kept (hearted, put
//! in a list, or kept from its menu) it is copied into the library and its history goes with it;
//! not kept, it is let go some days after it was fetched (a week unless set otherwise), unless it
//! is in the player's queue. While it is fetched, Deezer's thirty seconds of it are heard where
//! they are surely the same recording, and the bar of what is playing says so (`heard`).

use std::sync::Mutex;

use serde_json::Value;

use crate::youtube::failure::Trouble;
use crate::youtube::{discover_files, store};
use crate::{AppWindow, db, places};

/// What a song listened to and not kept is known by in the player and the history: its job's id
/// after this (LISTEN_PREFIX).
pub const LISTEN_PREFIX: &str = "listen:";

pub fn is_listened(track_id: &str) -> bool {
    track_id.starts_with(LISTEN_PREFIX)
}

/// The job a song listened to came from, or none for any other track (listenJobOf).
pub fn listen_job_of(track_id: &str) -> Option<&str> {
    let id = track_id.strip_prefix(LISTEN_PREFIX)?;
    crate::youtube::queue::is_key(id).then_some(id)
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Of [jobs], the songs listened to and fetched more than [days] ago, by their jobs: what is let
/// go (listenDue). Only those that came in; one still on its way, or that failed, is the queue's.
pub fn listen_due(jobs: &[Value], days: i64, now: i64) -> Vec<String> {
    jobs.iter()
        .filter(|job| {
            crate::youtube::view::is_listen_job(job)
                && job.get("status").and_then(Value::as_str) == Some("done")
                && job.get("finishedAt").and_then(Value::as_i64).is_some_and(|at| now - at > days * DAY_MS)
        })
        .filter_map(|job| job.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// The video being waited for to play, by its job: one at a time, the latest asked for. [cover]
/// is the video's own picture's address, for the player until the song has it as a file;
/// [previewing] is that a preview of it plays meanwhile, which the bar of what is playing then
/// names by [title] and [artist] (the phone's `listening` store).
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub job_id: String,
    pub video_id: String,
    pub cover: String,
    pub title: String,
    pub artist: String,
    pub previewing: bool,
}

static LISTENING: Mutex<Option<Waiting>> = Mutex::new(None);

pub fn listening() -> Option<Waiting> {
    LISTENING.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_listening(waiting: Option<Waiting>) {
    *LISTENING.lock().unwrap_or_else(|p| p.into_inner()) = waiting;
    let _ = slint::invoke_from_event_loop(|| {
        if let Some(window) = crate::youtube::page::the_window() {
            check(&window);
            crate::heard::show(&window);
        }
    });
}

/// The picture the app keeps for a song listened to, as an address: the one the video was found
/// with, or else YouTube's own (coverOf).
fn cover_of(video: &Value) -> String {
    let id = video.get("id").and_then(Value::as_str).unwrap_or("");
    video.get("thumbnail").and_then(Value::as_str).filter(|t| t.starts_with("https://")).map_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), str::to_string)
}

/// [video] listened to: fetched first, to be played the moment it is in, a preview of it
/// meanwhile where one is found (listenTo). [named] is the song as whoever asked knows it, where
/// that is better than what the video is called: a song shared from Spotify, say.
pub fn listen_to(video: Value, named: Option<(String, Option<String>)>) -> Result<String, Trouble> {
    let job_id = store::listen(video.clone())?;
    let said = |key: &str| video.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let (title, artist) = match named {
        Some((title, artist)) if !title.is_empty() => (title, artist.filter(|a| !a.is_empty()).unwrap_or_else(|| said("channel"))),
        _ => (said("title"), said("channel")),
    };
    set_listening(Some(Waiting { job_id: job_id.clone(), video_id: said("id"), cover: cover_of(&video), title, artist, previewing: false }));
    let still = job_id.clone();
    std::thread::spawn(move || preview_while_waiting(&video, &still));
    Ok(job_id)
}

/// How many readings of a video's name are asked of Deezer (MOST_ASKED).
const MOST_ASKED: usize = 2;
/// The preview's own name for the player of previews: one at a time, so the same each time.
const PREVIEW_ID: &str = "listen";

/// Something to hear while a song listened to is fetched (previewWhileWaiting): Deezer's thirty
/// seconds of it, as Discover plays of a song tapped before it is in, on the same player of its
/// own. A YouTube video's name is not a song's, so it is read the ways a name can be
/// (`identify::readings`) and each reading asked of Deezer in turn, the first two at most; a
/// preview is taken only where a track is surely the same recording. Off where Discover's
/// previews are turned off.
fn preview_while_waiting(video: &Value, job_id: &str) {
    let still = || listening().is_some_and(|w| w.job_id == job_id);
    if !crate::discover::policy::previews_on(&crate::discover::store::read_discover_settings()) {
        return;
    }
    let Some(address) = preview_of(video) else { return };
    if !still() || !crate::audio::preview::start(PREVIEW_ID, &address) {
        return;
    }
    // In already in the moment that took, or something else asked for: let go at once.
    if !still() {
        return crate::audio::preview::stop();
    }
    let _ = slint::invoke_from_event_loop(crate::playing::give_speaker);
    if let Some(mut waiting) = listening().filter(|w| w.job_id == job_id) {
        waiting.previewing = true;
        set_listening(Some(waiting));
    }
}

/// Deezer's preview of [video], by the readings of its name, or none where none is surely it
/// (previewOf).
fn preview_of(video: &Value) -> Option<String> {
    use crate::discover::preview::{is_preview_address, pick_preview, preview_query};
    let title = video.get("title").and_then(Value::as_str).unwrap_or("");
    let channel = video.get("channel").and_then(Value::as_str).unwrap_or("");
    let duration = video.get("duration").and_then(Value::as_f64);
    let named: Vec<(String, String)> = crate::identify::readings(title, None)
        .into_iter()
        // A reading with nobody named is taken as the channel's, which is whose a song's official
        // upload is.
        .map(|one| (one.artist.unwrap_or_else(|| channel.to_string()), one.title))
        .filter(|(artist, title)| !artist.is_empty() && !title.is_empty())
        .take(MOST_ASKED)
        .collect();
    for (artist, title) in named {
        let tracks = crate::discover::deezer::search_tracks(&preview_query(&artist, &title), &|| false).ok()?;
        // Held to the video's length first; then, since a video is often longer or shorter than
        // the record, to the same name by the same artist and no version of it.
        let found = pick_preview(&artist, &title, duration, &tracks).or_else(|| pick_preview(&artist, &title, None, &tracks));
        if let Some(found) = found
            && is_preview_address(found.preview.as_deref())
        {
            return found.preview.clone();
        }
    }
    None
}

/// The preview playing while a song is fetched, stopped (stopListenPreview); the song goes on
/// being fetched and plays when it is in.
pub fn stop_listen_preview() {
    if let Some(mut waiting) = listening() {
        waiting.previewing = false;
        set_listening(Some(waiting));
    }
    crate::audio::preview::stop();
}

/// How many days a song listened to and not kept stays (LISTEN_DAYS_RANGE, the default a week).
pub const LISTEN_DAYS_RANGE: (i64, i64) = (1, 60);
const DEFAULT_LISTEN_DAYS: i64 = 7;
const LISTEN_DAYS: &str = "listen:days";
const LISTEN_KEPT: &str = "listen:kept";

pub fn listen_days() -> i64 {
    crate::settings::read(LISTEN_DAYS)
        .and_then(|said| said.trim().parse::<f64>().ok())
        .filter(|days| days.fract() == 0. && (LISTEN_DAYS_RANGE.0 as f64..=LISTEN_DAYS_RANGE.1 as f64).contains(days))
        .map_or(DEFAULT_LISTEN_DAYS, |days| days as i64)
}

pub fn set_listen_days(days: i64) {
    crate::settings::write(LISTEN_DAYS, &days.to_string());
}

/// How many of the songs listened to and kept are remembered by what they became (kept.ts MOST).
const MOST_KEPT: usize = 50;

fn kept_map() -> serde_json::Map<String, Value> {
    crate::settings::read(LISTEN_KEPT).and_then(|said| serde_json::from_str::<Value>(&said).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// [track_id] as the song of the library it became, where it is a song listened to and kept; as
/// it is otherwise (keptAs). A song kept while it plays goes on playing from its own copy under
/// its old name; whatever is asked of it meanwhile is asked of the song it is now.
pub fn kept_as(track_id: &str) -> String {
    if !is_listened(track_id) {
        return track_id.to_string();
    }
    kept_map().get(track_id).and_then(Value::as_str).map_or_else(|| track_id.to_string(), str::to_string)
}

/// [listened] noted as kept as [kept] (noteKept): the latest few, since nothing else knows the
/// one from the other.
fn note_kept(listened: &str, kept: &str) {
    let mut all = kept_map();
    all.remove(listened);
    all.insert(listened.to_string(), Value::String(kept.to_string()));
    let skip = all.len().saturating_sub(MOST_KEPT);
    let latest: serde_json::Map<String, Value> = all.into_iter().skip(skip).collect();
    crate::settings::write(LISTEN_KEPT, &Value::Object(latest).to_string());
}

/// The keepings under way, so that a song hearted twice in a moment is copied once.
static KEEPING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// [track_id], a song listened to, kept (keepListened): copied into the library, its history,
/// lists and details moved over to the song it now is. Answers with that song's id, or none
/// where it could not be kept. Done on the thread it is asked on: ask it off the window's.
pub fn keep_listened(track_id: &str) -> Option<String> {
    let job = listen_job_of(track_id)?.to_string();
    {
        let mut keeping = KEEPING.lock().unwrap_or_else(|p| p.into_inner());
        if keeping.iter().any(|one| one == track_id) {
            return None;
        }
        keeping.push(track_id.to_string());
    }
    let kept = (|| {
        let kept = store::keep_discover(&job).map_err(|e| eprintln!("A song listened to could not be kept: {e}")).ok()?;
        if let Ok(shared) = db::open(&places::database())
            && let Err(error) = crate::upkeep::merge::merge_songs(&shared, &[(track_id.to_string(), kept.clone())], |_| false)
        {
            eprintln!("A song listened to was kept and its history stays where it was: {error}");
        }
        note_kept(track_id, &kept);
        let _ = slint::invoke_from_event_loop(|| crate::songs::read_again(|_| crate::songs::covers_changed()));
        // The private copy goes once nothing is playing from it; the queue keeps it while it is there.
        store::clean_discover(&[job.clone()], &queued_now());
        Some(kept)
    })();
    KEEPING.lock().unwrap_or_else(|p| p.into_inner()).retain(|one| one != track_id);
    kept
}

/// The player's queue by track id as last shown, for the files kept while they are in it.
pub fn queued_now() -> Vec<String> {
    QUEUED.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// The queue as the window last said it, readable from any thread.
static QUEUED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Told by the player whenever its queue changes.
pub fn queue_changed(ids: Vec<String>) {
    *QUEUED.lock().unwrap_or_else(|p| p.into_inner()) = ids;
}

/// The songs listened to that are in a list, Favorites among them (keepListed): kept, each, as
/// being in a list is keeping.
pub fn keep_listed() {
    for track_id in listed() {
        keep_listened(&track_id);
    }
}

fn listed() -> Vec<String> {
    let Ok(shared) = db::open(&places::database()) else { return Vec::new() };
    let Ok(mut asked) = shared.prepare("SELECT DISTINCT track_id FROM playlist_tracks WHERE track_id LIKE ?1") else { return Vec::new() };
    asked
        .query_map([format!("{LISTEN_PREFIX}%")], |row| row.get::<_, String>(0))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

/// The songs listened to and not kept, fetched longer ago than they stay, let go, those not in
/// the queue (letGoOfListened). Those in a list are kept first, as keeping does at every start.
pub fn let_go_of_listened(now: i64) {
    keep_listed();
    let listed: Vec<String> = listed().iter().filter_map(|id| listen_job_of(id).map(str::to_string)).collect();
    let due: Vec<String> = listen_due(&store::jobs(), listen_days(), now).into_iter().filter(|id| !listed.contains(id)).collect();
    if due.is_empty() {
        return;
    }
    let gone = store::clean_discover(&due, &queued_now());
    if !gone.is_empty()
        && let Ok(shared) = db::open(&places::database())
    {
        let ids: Vec<String> = gone.iter().map(|id| format!("{LISTEN_PREFIX}{id}")).collect();
        let _ = crate::upkeep::remove::forget_tracks(&shared, &ids);
    }
}

/// Plays a song listened to the moment it is in (Listening.tsx): the moment is the queue saying
/// its job is done, read from the downloads already being followed; and for as long as the app
/// runs, keeps what is put in a list and lets go of what has stayed long enough.
pub fn attach(window: &AppWindow) {
    let _ = window;
    store::when_told(|_| {
        let _ = slint::invoke_from_event_loop(|| {
            if let Some(window) = crate::youtube::page::the_window() {
                check(&window);
            }
        });
    });
    std::thread::spawn(|| let_go_of_listened(crate::library::now_ms()));
    crate::lists::when_changed(|| {
        std::thread::spawn(keep_listed);
    });
}

/// Whether the song waited for has come, or come to nothing.
fn check(window: &AppWindow) {
    let Some(waiting) = listening() else { return };
    let jobs = store::jobs();
    let Some(job) = jobs.iter().find(|job| job.get("id").and_then(Value::as_str) == Some(waiting.job_id.as_str())) else { return };
    let status = job.get("status").and_then(Value::as_str).unwrap_or("");
    let done = status == "done";
    let failed = ["failed", "cancelled", "missing"].contains(&status);
    if !done && !failed {
        return;
    }
    // No longer waited for: what follows is not undone by anything drawn meanwhile.
    *LISTENING.lock().unwrap_or_else(|p| p.into_inner()) = None;
    crate::heard::show(window);
    // The preview, if one played meanwhile, gives way: to the song itself, or to nothing.
    if waiting.previewing {
        crate::audio::preview::stop();
    }
    if failed {
        if let Some(said) = crate::youtube::error_text(job, "error", "errorCode") {
            crate::notice::tell(window, &said, true);
        }
        return;
    }
    // Into the bar of what is playing, where its preview stood: not the whole player opened over
    // whatever is on the screen.
    if let Some(track) = discover_files::track_of(&waiting.job_id) {
        crate::playing::play_list(window, vec![track], 0);
    }
}

#[derive(serde::Deserialize, Default, Clone)]
struct PlayerWords {
    kept: String,
}

#[derive(serde::Deserialize, Default, Clone)]
struct DiscoverWords {
    player: PlayerWords,
}

/// What is said once a song is kept: "Saved to Library" (discover.player.kept).
pub fn kept_words() -> String {
    crate::words::part::<DiscoverWords>("discover").player.kept.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const JOB: &str = "00000000-0000-4000-8000-000000000007";

    #[test]
    fn a_song_listened_to_is_known_by_its_job() {
        assert!(is_listened(&format!("listen:{JOB}")));
        assert_eq!(listen_job_of(&format!("listen:{JOB}")), Some(JOB));
        assert_eq!(listen_job_of("listen:nope"), None);
        assert_eq!(listen_job_of(&format!("discover:{JOB}")), None);
        assert_eq!(kept_as("desktop:4"), "desktop:4");
    }

    #[test]
    fn what_came_in_more_than_its_days_ago_is_due() {
        let job = |id: &str, status: &str, finished: i64, listen: bool| {
            json!({"id": id, "status": status, "finishedAt": finished, "discoverKey": if listen { json!(JOB) } else { Value::Null }, "video": {"listen": listen}})
        };
        let now = 100 * DAY_MS;
        let jobs = vec![
            job("old", "done", now - 8 * DAY_MS, true),
            job("new", "done", now - 6 * DAY_MS, true),
            job("failed", "failed", now - 9 * DAY_MS, true),
            job("library", "done", now - 9 * DAY_MS, false),
        ];
        assert_eq!(listen_due(&jobs, 7, now), vec!["old".to_string()]);
    }
}
