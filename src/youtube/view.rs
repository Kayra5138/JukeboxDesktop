//! What the screens say of the jobs (the phone's youtube/types.ts, queueView.ts and owned.ts):
//! whether a job is under way or waits, which job a video found has, how its row stands, where it
//! came from, the queue's count, and which videos the library has already by a file no job knows
//! of. Pure, and held to the phone's own outputs (`data/youtube/phone.json`).

use std::collections::HashMap;

use serde_json::Value;

use crate::copies::{SongName, name_of_file, same_song, song_name_of};
use crate::credit::without_packaging;
use crate::text::fold_for_match;

fn status(job: &Value) -> &str {
    job.get("status").and_then(Value::as_str).unwrap_or("")
}

fn video(job: &Value) -> &Value {
    job.get("video").unwrap_or(&Value::Null)
}

pub fn is_active(job: &Value) -> bool {
    super::queue::ACTIVE.contains(&status(job))
}

/// A song listened to and not kept: its own key, and the video saying `listen` (isListenJob).
pub fn is_listen_job(job: &Value) -> bool {
    video(job).get("listen").and_then(Value::as_bool) == Some(true) && job.get("discoverKey").is_some_and(|k| !k.is_null())
}

pub fn is_under_way(job: &Value) -> bool {
    ["finding", "preparing", "downloading", "converting", "saving", "cancelling"].contains(&status(job))
}

pub fn is_waiting(job: &Value) -> bool {
    status(job) == "queued"
}

pub fn is_finished(job: &Value) -> bool {
    ["done", "failed", "cancelled", "missing"].contains(&status(job))
}

fn is_automatic(job: &Value) -> bool {
    job.get("automatic").and_then(Value::as_bool) == Some(true)
}

/// The job a video found has: one done or under way before an older one that failed (jobForVideo).
pub fn job_for_video<'a>(jobs: &'a [Value], video_id: &str) -> Option<&'a Value> {
    let matching: Vec<&Value> = jobs.iter().filter(|job| video(job).get("id").and_then(Value::as_str) == Some(video_id)).collect();
    matching.iter().find(|job| status(job) == "done" || is_active(job)).or(matching.first()).copied()
}

/// How a video's download action stands (jobState): under way and how far, or in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Ready,
    Busy(Option<i64>),
    Done,
}

pub fn job_state(job: Option<&Value>) -> Action {
    let Some(job) = job else { return Action::Ready };
    if is_active(job) {
        let percent = (status(job) == "downloading").then(|| job.get("progress").and_then(Value::as_f64).unwrap_or(0.) as i64);
        return Action::Busy(percent);
    }
    if status(job) == "done" { Action::Done } else { Action::Ready }
}

/// A length as the rows write it, `4:05` or `1:02:03` (durationLabel).
pub fn duration_label(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s >= 0.) else { return String::new() };
    let total = seconds.floor() as i64;
    let minutes = total / 60;
    let rest = total % 60;
    if minutes >= 60 { format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60) } else { format!("{minutes}:{rest:02}") }
}

/// The queue's count (tallyOf): under way, waiting, and of those Discover's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub under_way: usize,
    pub waiting: usize,
    pub automatic: usize,
}

pub fn tally_of(all: &[Value]) -> Tally {
    let mut tally = Tally::default();
    for job in all {
        if is_under_way(job) {
            tally.under_way += 1;
        } else if is_waiting(job) {
            tally.waiting += 1;
            if is_automatic(job) {
                tally.automatic += 1;
            }
        }
    }
    tally
}

/// What is under way, then what waits (people's, then Discover's) (queueOf).
pub fn queue_of(all: &[Value]) -> Vec<Value> {
    let now = all.iter().filter(|j| is_under_way(j));
    let asked = all.iter().filter(|j| !is_under_way(j) && is_waiting(j) && !is_automatic(j));
    let automatic = all.iter().filter(|j| !is_under_way(j) && is_waiting(j) && is_automatic(j));
    now.chain(asked).chain(automatic).cloned().collect()
}

/// What has finished and not been cleared, the newest first (historyOf).
pub fn history_of(all: &[Value]) -> Vec<Value> {
    let mut dated = Vec::new();
    let mut undated = Vec::new();
    for job in all {
        if !is_finished(job) || job.get("cleared").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        match job.get("finishedAt").and_then(Value::as_f64) {
            Some(_) => dated.push(job.clone()),
            None => undated.push(job.clone()),
        }
    }
    dated.sort_by(|a, b| {
        let at = |job: &Value| job.get("finishedAt").and_then(Value::as_f64).unwrap_or(0.);
        at(b).partial_cmp(&at(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    dated.extend(undated);
    dated
}

/// Where a job came from (sourceOf).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Discover,
    Listen,
    Album(String),
    Playlist(String),
    Tape(String),
    Search,
}

pub fn source_of(job: &Value) -> Source {
    if is_listen_job(job) {
        return Source::Listen;
    }
    if job.get("discoverKey").is_some_and(|k| !k.is_null()) {
        return Source::Discover;
    }
    let named = |value: Option<&Value>| value.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let video = video(job);
    if let Some(album) = named(video.pointer("/placement/album")) {
        return Source::Album(album);
    }
    if let Some(list) = named(video.pointer("/sourcePlaylist/name")) {
        return Source::Playlist(list);
    }
    if let Some(tape) = named(video.pointer("/tape/name")) {
        return Source::Tape(tape);
    }
    Source::Search
}

/// The song's name and whose it is, as the queue's rows show them (namesOf).
pub fn names_of(job: &Value) -> (String, String) {
    let video = video(job);
    let said = |value: Option<&Value>| value.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let title = said(video.get("discoveryTitle")).or_else(|| said(video.pointer("/placement/title"))).or_else(|| said(video.get("title")));
    let artist = said(video.get("discoveryArtist")).or_else(|| said(video.pointer("/placement/artist"))).or_else(|| said(video.get("channel")));
    (title.unwrap_or_default(), artist.unwrap_or_default())
}

/// Why a job waiting for its second try failed the first time, where it is (retryOf).
pub fn retry_of(job: &Value) -> Option<Option<String>> {
    if job.get("retrying").and_then(Value::as_bool) != Some(true) || !is_waiting(job) {
        return None;
    }
    Some(job.get("retryText").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}

pub fn can_move(job: &Value) -> bool {
    is_waiting(job) && !is_automatic(job)
}

pub fn can_retry(job: &Value) -> bool {
    ["failed", "cancelled"].contains(&status(job))
}

pub fn can_cancel(job: &Value) -> bool {
    is_active(job) && status(job) != "saving" && status(job) != "cancelling"
}

/// A video, as owned.ts compares it, and a song of the library.
pub struct OwnedVideo<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub duration: Option<f64>,
}

pub struct OwnedTrack<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub filename: Option<&'a str>,
    pub duration_sec: f64,
    pub artist: Option<&'a str>,
}

const SAME_AUDIO_AS_VIDEO: f64 = 1.;
const LENGTH_SLACK: f64 = 3.;

fn key_of(name: &str) -> String {
    fold_for_match(&without_packaging(name))
}

/// The video's id yt-dlp puts between brackets at the end of a file's name.
fn id_in(filename: &str) -> Option<String> {
    static ID: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\[([A-Za-z0-9_-]{11})\](?:\.[^.]+)?$").unwrap());
    ID.captures(filename).map(|found| found[1].to_string())
}

/// For each video the library has, the song that is it (ownedVideos): by the id in a file's
/// name, by the title against a file's name or a song's title within a few seconds, or by the
/// song a name says it is.
pub fn owned_videos(videos: &[OwnedVideo], tracks: &[OwnedTrack]) -> HashMap<String, String> {
    let mut by_id: HashMap<String, &str> = HashMap::new();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    let file = |key: String, at: usize, by_name: &mut HashMap<String, Vec<usize>>| {
        if key.is_empty() {
            return;
        }
        let held = by_name.entry(key).or_default();
        if !held.contains(&at) {
            held.push(at);
        }
    };
    for (at, track) in tracks.iter().enumerate() {
        if let Some(filename) = track.filename {
            if let Some(id) = id_in(filename) {
                by_id.insert(id, track.id);
            }
            file(fold_for_match(&name_of_file(filename)), at, &mut by_name);
            file(key_of(&name_of_file(filename)), at, &mut by_name);
        }
        file(fold_for_match(track.title), at, &mut by_name);
        file(key_of(track.title), at, &mut by_name);
    }
    let mut by_song: HashMap<String, Vec<(usize, SongName)>> = HashMap::new();
    for (at, track) in tracks.iter().enumerate() {
        let song = song_name_of(track.title, track.artist);
        if song.bare.is_empty() {
            continue;
        }
        by_song.entry(song.bare.clone()).or_default().push((at, song));
    }
    let mut owned = HashMap::new();
    for video in videos {
        if let Some(named) = by_id.get(video.id) {
            owned.insert(video.id.to_string(), named.to_string());
            continue;
        }
        let Some(duration) = video.duration.filter(|d| *d > 0.) else { continue };
        let mut alike: Vec<usize> = Vec::new();
        for key in [fold_for_match(video.title), key_of(video.title)] {
            for at in by_name.get(&key).into_iter().flatten() {
                if !alike.contains(at) {
                    alike.push(*at);
                }
            }
        }
        if let Some(at) = alike.into_iter().find(|at| tracks[*at].duration_sec > 0. && (tracks[*at].duration_sec - duration).abs() <= LENGTH_SLACK) {
            owned.insert(video.id.to_string(), tracks[at].id.to_string());
            continue;
        }
        let song = song_name_of(video.title, None);
        let same = by_song.get(&song.bare).into_iter().flatten().find(|(at, theirs)| {
            tracks[*at].duration_sec > 0. && same_song(&song, theirs, (tracks[*at].duration_sec - duration).abs(), SAME_AUDIO_AS_VIDEO)
        });
        if let Some((at, _)) = same {
            owned.insert(video.id.to_string(), tracks[*at].id.to_string());
        }
    }
    owned
}

/// The songs downloads brought in, the newest first, each once (autoLists.ts `downloaded`).
pub fn downloaded(jobs: &[Value], limit: usize) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for job in jobs.iter().rev() {
        let track = job.get("trackId").and_then(Value::as_str);
        let hold = job.get("hold").and_then(Value::as_bool) == Some(true);
        let Some(track) = track.filter(|_| status(job) == "done" && !hold) else { continue };
        if !seen.insert(track.to_string()) {
            continue;
        }
        out.push(track.to_string());
        if out.len() >= limit {
            break;
        }
    }
    out
}

// ---- the run of the queue the floating button speaks of (batchOf) ----

/// Two jobs apart for no longer than this are one run of the queue (RUN_GRACE_MS).
pub const RUN_GRACE_MS: i64 = 2 * 60_000;
/// How long a run that ended with a failure nobody has looked at is still spoken of.
pub const RUN_LINGER_MS: i64 = 5 * 60_000;
/// And one that ended well: long enough to be seen to have finished (DONE_LINGER_MS).
pub const DONE_LINGER_MS: i64 = 8_000;
/// The furthest back one of Discover's own is taken to have been running (AUTOMATIC_REACH_MS).
pub const AUTOMATIC_REACH_MS: i64 = 10 * 60_000;

/// The recent downloads: the run of the queue going on, or just ended (Batch).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    /// The job being fetched; none while paused, waiting or all done.
    pub current: Option<Value>,
    pub under_way: usize,
    pub waiting: usize,
    pub done: usize,
    pub failed: usize,
    /// The failed that nobody has looked at yet.
    pub unseen: usize,
    /// Every job of the run, the cancelled too; nought is no run at all.
    pub total: usize,
    /// When the run ended; none while it goes on.
    pub ended_at: Option<i64>,
    /// When a run that has ended stops being spoken of.
    pub goes_at: Option<i64>,
}

fn when(job: &Value, key: &str) -> Option<i64> {
    let value = job.get(key)?;
    value.as_f64().map(|n| n as i64).or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

/// The run of the queue the floating button speaks of (batchOf): every job asked for since the
/// queue last stood empty, as the phone counts it; [looked_at] when the downloads were last
/// looked at, before which a failure is not news.
pub fn batch_of(all: &[Value], now: i64, looked_at: i64) -> Batch {
    struct Span<'a> {
        job: &'a Value,
        from: i64,
        to: i64,
    }
    let mut spans: Vec<Span> = Vec::new();
    for job in all {
        if job.get("cleared").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let automatic = is_automatic(job);
        if is_active(job) {
            let asked = when(job, "createdAt").unwrap_or(now);
            let from = if !automatic {
                asked
            } else if is_waiting(job) {
                now
            } else {
                asked.max(now - AUTOMATIC_REACH_MS)
            };
            spans.push(Span { job, from: from.min(now), to: i64::MAX });
        } else if is_finished(job) {
            let Some(to) = when(job, "finishedAt") else { continue };
            let asked = when(job, "createdAt").unwrap_or(to).min(to);
            spans.push(Span { job, from: if automatic { asked.max(to - AUTOMATIC_REACH_MS) } else { asked }, to });
        }
    }
    if spans.is_empty() {
        return Batch::default();
    }
    // By when each began; a stable sort keeps the phone's order among equals.
    spans.sort_by_key(|span| span.from);
    let mut run: Vec<*const Value> = Vec::new();
    let mut until = i64::MIN;
    for span in &spans {
        if until != i64::MIN && span.from > until.saturating_add(RUN_GRACE_MS) {
            run.clear();
        }
        run.push(span.job as *const Value);
        until = until.max(span.to);
    }
    let going = until == i64::MAX;
    if !going && (until < now - RUN_LINGER_MS || looked_at >= until) {
        return Batch::default();
    }
    let mut batch = Batch { total: run.len(), ended_at: (!going).then_some(until), ..Batch::default() };
    // In the queue's own order, so that the one named as fetched is the one its page puts first.
    for job in all.iter().filter(|job| run.contains(&(*job as *const Value))) {
        if is_under_way(job) {
            batch.under_way += 1;
            if batch.current.is_none() {
                batch.current = Some(job.clone());
            }
        } else if is_waiting(job) {
            batch.waiting += 1;
        } else if status(job) == "failed" {
            batch.failed += 1;
            if when(job, "finishedAt").unwrap_or(now) > looked_at {
                batch.unseen += 1;
            }
        } else if status(job) == "done" || status(job) == "missing" {
            // A file removed since was fetched all the same.
            batch.done += 1;
        }
    }
    if !going {
        let goes_at = until + if batch.unseen > 0 { RUN_LINGER_MS } else { DONE_LINGER_MS };
        if goes_at < now {
            return Batch::default();
        }
        batch.goes_at = Some(goes_at);
    }
    batch
}

#[cfg(test)]
mod batch_tests {
    //! The phone's own (queueView.test.ts), one for one.
    use super::*;
    use serde_json::json;

    const MIN: i64 = 60_000;
    const NOW: i64 = 1_800_000_000_000;
    const NEVER: i64 = i64::MIN;

    fn job(id: &str, status: &str, more: Value) -> Value {
        let mut job = json!({"id": id, "video": {"id": id, "title": id, "url": "", "channel": "Channel", "thumbnail": null, "duration": null},
            "trackId": null, "status": status, "format": "mp3", "folder": "Music", "progress": 0, "error": null, "described": false});
        for (key, value) in more.as_object().unwrap() {
            job[key] = value.clone();
        }
        job
    }

    fn id(batch: &Batch) -> Option<&str> {
        batch.current.as_ref().and_then(|job| job["id"].as_str())
    }

    #[test]
    fn no_jobs_no_run() {
        assert_eq!(batch_of(&[], NOW, NEVER), Batch::default());
    }

    #[test]
    fn a_run_is_everything_asked_for_since_the_queue_last_stood_empty() {
        let all = [
            job("m1", "done", json!({"createdAt": NOW - 300 * MIN, "finishedAt": NOW - 298 * MIN})),
            job("m2", "failed", json!({"createdAt": NOW - 299 * MIN, "finishedAt": NOW - 297 * MIN})),
            job("a", "done", json!({"createdAt": NOW - 6 * MIN, "finishedAt": NOW - 4 * MIN})),
            job("b", "failed", json!({"createdAt": NOW - 6 * MIN, "finishedAt": NOW - 3 * MIN})),
            job("c", "downloading", json!({"createdAt": NOW - 6 * MIN, "progress": 40})),
            job("d", "queued", json!({"createdAt": NOW - MIN})),
        ];
        let batch = batch_of(&all, NOW, NEVER);
        assert_eq!(id(&batch), Some("c"));
        assert_eq!((batch.under_way, batch.waiting, batch.done, batch.failed, batch.total, batch.ended_at), (1, 1, 1, 1, 4, None));
    }

    #[test]
    fn jobs_that_adjoin_within_the_grace_are_one_run_and_beyond_it_two() {
        let first = job("a", "done", json!({"createdAt": NOW - 10 * MIN, "finishedAt": NOW - 8 * MIN}));
        let near = job("b", "done", json!({"createdAt": NOW - 8 * MIN + RUN_GRACE_MS, "finishedAt": NOW - MIN}));
        let far = job("b", "done", json!({"createdAt": NOW - 8 * MIN + RUN_GRACE_MS + 1, "finishedAt": NOW - MIN}));
        let soon = NOW - MIN + 1_000;
        assert_eq!(batch_of(&[first.clone(), near], soon, NEVER).done, 2);
        assert_eq!(batch_of(&[first, far], soon, NEVER).done, 1);
    }

    #[test]
    fn a_run_that_ended_well_is_spoken_of_for_some_seconds_and_then_not() {
        let all = [
            job("a", "done", json!({"createdAt": NOW - 20 * MIN, "finishedAt": NOW - 19 * MIN})),
            job("b", "cancelled", json!({"createdAt": NOW - 20 * MIN, "finishedAt": NOW - 18 * MIN})),
        ];
        let ended = NOW - 18 * MIN;
        let fresh = batch_of(&all, ended + DONE_LINGER_MS, NEVER);
        assert_eq!((fresh.done, fresh.total, fresh.ended_at, fresh.goes_at, id(&fresh)), (1, 2, Some(ended), Some(ended + DONE_LINGER_MS), None));
        assert_eq!(batch_of(&all, ended + DONE_LINGER_MS + 1, NEVER).total, 0);
    }

    #[test]
    fn a_failure_nobody_has_looked_at_is_spoken_of_for_minutes_and_not_once_looked_at() {
        let all = [
            job("a", "done", json!({"createdAt": NOW - 20 * MIN, "finishedAt": NOW - 19 * MIN})),
            job("b", "failed", json!({"createdAt": NOW - 20 * MIN, "finishedAt": NOW - 18 * MIN})),
        ];
        let ended = NOW - 18 * MIN;
        assert_eq!(batch_of(&all, ended + RUN_LINGER_MS, NEVER).total, 2);
        assert_eq!(batch_of(&all, ended + RUN_LINGER_MS, NEVER).goes_at, Some(ended + RUN_LINGER_MS));
        assert_eq!(batch_of(&all, ended + RUN_LINGER_MS + 1, NEVER).total, 0);
        assert_eq!(batch_of(&all, ended + 1_000, ended + 500).total, 0);
        assert_eq!(batch_of(&all, ended + 1_000, ended - 500).total, 2);
    }

    #[test]
    fn a_run_still_going_is_spoken_of_however_long_ago_it_was_looked_at() {
        let all = [job("a", "downloading", json!({"createdAt": NOW - MIN}))];
        assert_eq!(batch_of(&all, NOW, NOW).total, 1);
        assert_eq!(batch_of(&all, NOW, NOW).goes_at, None);
    }

    #[test]
    fn a_job_with_no_times_counts_while_going_and_not_once_finished() {
        let all = [job("old", "done", json!({})), job("older", "failed", json!({})), job("going", "converting", json!({}))];
        let batch = batch_of(&all, NOW, NEVER);
        assert_eq!((batch.total, batch.done, batch.failed, id(&batch)), (1, 0, 0, Some("going")));
        assert_eq!(batch_of(&all[..2], NOW, NEVER).total, 0);
    }

    #[test]
    fn what_has_been_cleared_is_no_longer_counted() {
        let all = [
            job("a", "done", json!({"createdAt": NOW - 3 * MIN, "finishedAt": NOW - 2 * MIN, "cleared": true})),
            job("b", "done", json!({"createdAt": NOW - 3 * MIN, "finishedAt": NOW - MIN})),
        ];
        assert_eq!(batch_of(&all, NOW - MIN + 1_000, NEVER).done, 1);
    }

    #[test]
    fn one_of_discovers_own_that_waited_for_days_does_not_join_those_days() {
        let days = 3 * 24 * 60 * MIN;
        let all = [
            job("monday", "done", json!({"createdAt": NOW - days + MIN, "finishedAt": NOW - days + 2 * MIN})),
            job("waited", "done", json!({"automatic": true, "createdAt": NOW - days, "finishedAt": NOW - MIN})),
            job("going", "downloading", json!({"automatic": true, "createdAt": NOW - days})),
            job("waiting", "queued", json!({"automatic": true, "createdAt": NOW - days})),
        ];
        let batch = batch_of(&all, NOW, NEVER);
        assert_eq!((batch.total, batch.done, batch.waiting, id(&batch)), (3, 1, 1, Some("going")));
        let recent = job("new", "done", json!({"automatic": true, "createdAt": NOW - MIN, "finishedAt": NOW}));
        let before = job("before", "done", json!({"createdAt": NOW - AUTOMATIC_REACH_MS, "finishedAt": NOW - AUTOMATIC_REACH_MS + MIN}));
        assert_eq!(batch_of(&[before, recent], NOW, NEVER).total, 1);
    }

    #[test]
    fn only_an_automatic_job_waiting_is_a_run_of_that_one_job() {
        let all = [
            job("a", "done", json!({"createdAt": NOW - 60 * MIN, "finishedAt": NOW - 59 * MIN})),
            job("auto", "queued", json!({"automatic": true, "createdAt": NOW - 60 * MIN})),
        ];
        let batch = batch_of(&all, NOW, NEVER);
        assert_eq!((batch.total, batch.waiting, batch.done), (1, 1, 0));
    }

    #[test]
    fn times_written_as_text_are_read() {
        let all = [job("a", "downloading", json!({"createdAt": (NOW - MIN).to_string()}))];
        assert_eq!(batch_of(&all, NOW, NEVER).total, 1);
    }
}
