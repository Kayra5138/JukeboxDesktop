//! The phone's Search tab and its downloads: songs found on YouTube and saved into the music
//! folder, tagged, as the phone saves them, the library reading each at once, and the queue they
//! wait in. How the phone does it, part by part: what is typed and what YouTube answers read as
//! its YouTubeData.kt (`data`), YouTube asked as its yt-dlp asks (`innertube`), the queue's rules
//! its DownloadQueue.kt (`queue`), kept and worked through as its DownloadStore and DownloadService
//! do (`store`), what a file is tagged as its DownloadMetadata and ArtworkMatch (`metadata`) with
//! Apple asked as its DownloadArtwork asks (`catalogue`), the sound fetched and made the format
//! asked for as yt-dlp and FFmpeg make it (`fetch`, `convert`), the file named and put as its
//! LibraryImport puts it (`save`), what the screens say of a job its types.ts and queueView.ts
//! (`view`), the failures its Failure.kt (`failure`); the window's side is crates/app's
//! youtube/page.rs.

pub mod catalogue;
pub mod convert;
pub mod data;
pub mod direct;
pub mod discover_files;
pub mod failure;
pub mod fetch;
pub mod finder;
pub mod innertube;
pub mod metadata;
pub mod playlists;
pub mod queue;
pub mod save;
pub mod sleeve;
pub mod solver;
pub mod store;
pub mod view;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::words::counted::Counted;

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub downloads: String,
    pub settings_note: String,
    pub search: String,
    pub cancel: String,
    pub modes: Modes,
    pub intro: ByKind,
    pub input_label: ByKind,
    pub search_short: ByKind,
    pub formats: ByFormat,
    pub format_hint: ByFormat,
    pub searching: String,
    pub results: Counted,
    pub empty: Empty,
    pub playlist: String,
    pub back_to_results: String,
    pub open_playlist_label: String,
    pub download_label: String,
    pub adding: String,
    /// Listening without keeping: a result played at once (lib/listen).
    pub listen_label: String,
    pub readying: String,
    pub adding_playlist: String,
    pub download_listed: ByFormat,
    pub listed_hint: String,
    pub list_created: String,
    pub in_library: String,
    pub already_have: Counted,
    pub unnamed_playlist: String,
    pub status: HashMap<String, String>,
    pub failed: HashMap<String, String>,
    pub errors: HashMap<String, String>,
    pub queue: QueueWords,
    pub failures: failure::Sentences,
}

#[derive(Deserialize, Default, Clone)]
pub struct Modes {
    pub discover: String,
    pub download: String,
    pub videos: String,
    pub playlists: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct ByKind {
    pub videos: String,
    pub playlist: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct ByFormat {
    pub mp3: String,
    pub original: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct Empty {
    pub none: String,
    pub videos: String,
    pub playlist: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueueWords {
    pub short: Tallied,
    pub state: Tallied,
    pub paused_note: String,
    pub pause: String,
    pub resume: String,
    pub cancel_all: String,
    pub cancel_all_question: String,
    pub cancel_all_hint: String,
    pub keep: String,
    pub sections: Sections,
    pub clear: String,
    pub clear_label: String,
    pub source: HashMap<String, String>,
    pub automatic: String,
    pub retrying: String,
    pub retrying_why: String,
    pub do_next: String,
    pub cancel_label: String,
    pub retry_label: String,
    pub empty: EmptyQueue,
}

/// The queue in a few words, each case with `{n}` under way and `{m}` waiting.
#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tallied {
    pub none: String,
    pub under_way: String,
    pub waiting: String,
    pub both: String,
    pub paused: String,
    pub paused_waiting: String,
}

impl Tallied {
    /// The phone's downloads.short / downloads.state for [tally].
    pub fn say(&self, tally: view::Tally, paused: bool) -> String {
        let line = match (paused, tally.under_way > 0, tally.waiting > 0) {
            (true, _, true) => &self.paused_waiting,
            (true, _, false) => &self.paused,
            (false, true, true) => &self.both,
            (false, true, false) => &self.under_way,
            (false, false, true) => &self.waiting,
            (false, false, false) => &self.none,
        };
        let n = crate::words::format::number(tally.under_way as f64);
        let m = crate::words::format::number(tally.waiting as f64);
        crate::words::put(line, &[("n", &n), ("m", &m)])
    }
}

#[derive(Deserialize, Default, Clone)]
pub struct Sections {
    pub now: String,
    pub next: String,
    pub history: String,
}

#[derive(Deserialize, Default, Clone)]
pub struct EmptyQueue {
    pub heading: String,
    pub body: String,
}

pub fn words() -> Arc<Words> {
    crate::words::part("youtube")
}

/// Which of the screens' sentences each failure's code is answered with (the phone's
/// youtube/errors.ts BY_CODE); one that is not listed has no sentence of its own and is answered
/// with whatever the caller would have said.
const BY_CODE: &[(&str, &str)] = &[
    ("ERR_YOUTUBE_OUTDATED", "update"),
    ("ERR_YOUTUBE_REFUSED", "refused"),
    ("ERR_YOUTUBE_VERIFICATION", "refused"),
    ("ERR_YOUTUBE_UNAVAILABLE", "unavailable"),
    ("ERR_YOUTUBE_NETWORK", "unreachable"),
    ("ERR_YOUTUBE_TIMED_OUT", "unreachable"),
    ("ERR_YOUTUBE_PLAYLIST_LINK", "playlistLink"),
    ("ERR_YOUTUBE_NO_PLAYLIST", "playlistLink"),
    ("ERR_YOUTUBE_PLAYLIST_QUERY", "playlistLink"),
    ("ERR_YOUTUBE_VIDEO_LINK", "videoLink"),
    ("ERR_YOUTUBE_NOT_A_VIDEO", "videoLink"),
    ("ERR_YOUTUBE_QUERY", "videoLink"),
    ("ERR_DOWNLOAD_QUEUE_FULL", "queueFull"),
    ("ERR_DOWNLOAD_BATCH", "queueFull"),
];

/// What the extractor's own English line is about, for the one failure that is nothing in
/// particular, or a failure from before there were codes: reading that line is still the only
/// way to tell a dropped connection from anything else.
static BY_WORDS: std::sync::LazyLock<Vec<(regex::Regex, &str)>> = std::sync::LazyLock::new(|| {
    [
        (r"(?i)does not contain a playlist|paste a YouTube playlist link|Illegal character in", "playlistLink"),
        (r"(?i)single video link|Use a video link|YouTube video link", "videoLink"),
        (r"(?i)queue is full|up to 500", "queueFull"),
        (r"(?i)update Jukebox", "update"),
        (r"(?i)private|unavailable|does not exist", "unavailable"),
        (r"(?i)network|resolve|connection|timed out|too long", "unreachable"),
        (r"(?i)Sign in|verification|\bbot\b|403", "refused"),
    ]
    .into_iter()
    .map(|(pattern, said)| (regex::Regex::new(pattern).expect("a failure's wording reads"), said))
    .collect()
});

/// The phone's youtubeError, in the language at [place]: the sentence a failure is answered
/// with, known by its code (one of the queue's, `ERR_YOUTUBE_*` or `ERR_DOWNLOAD_*`), and for
/// the one failure with no name (`ERR_DOWNLOAD_FAILED`) or none at all by what [message], the
/// extractor's English, is about; otherwise [fallback].
pub fn youtube_error_in(place: usize, code: Option<&str>, message: &str, fallback: &str) -> String {
    let said = crate::words::part_in::<Words>(place, "youtube");
    let sentence = |key: &str| said.errors.get(key).cloned().unwrap_or_else(|| fallback.to_string());
    let code = code.filter(|code| code.starts_with("ERR_YOUTUBE_") || code.starts_with("ERR_DOWNLOAD_"));
    if let Some(code) = code.filter(|code| *code != failure::Failure::Failed.code()) {
        return BY_CODE.iter().find(|(known, _)| *known == code).map_or_else(|| fallback.to_string(), |(_, key)| sentence(key));
    }
    BY_WORDS.iter().find(|(words, _)| words.is_match(message)).map_or_else(|| fallback.to_string(), |(_, key)| sentence(key))
}

/// A job's state as its row says it (statusLabel).
pub fn status_label(job: &serde_json::Value) -> String {
    let w = words();
    let status = job.get("status").and_then(serde_json::Value::as_str).unwrap_or("");
    let say = |key: &str| w.status.get(key).cloned().unwrap_or_default();
    if status == "found" {
        return say("queued");
    }
    if status == "done" && view::is_listen_job(job) {
        return say("listened");
    }
    if status == "downloading" {
        let progress = job.get("progress").and_then(serde_json::Value::as_f64).unwrap_or(0.) as i64;
        return crate::words::put(&say("downloading"), &[("n", &progress.to_string())]);
    }
    say(status)
}

/// What a job that failed says, in the app's language (DownloadStore.errorText): the sentence of
/// its failure, or, where it has none, what was written.
pub fn error_text(job: &serde_json::Value, words_key: &str, code_key: &str) -> Option<String> {
    let error = job.get(words_key).and_then(serde_json::Value::as_str)?;
    let code = job.get(code_key).and_then(serde_json::Value::as_str);
    let Some(failure) = failure::Failure::of(code).or_else(|| failure::Failure::saying(Some(error))) else {
        return Some(error.to_string());
    };
    Some(if error == failure.english() { failure.said() } else { error.to_string() })
}

/// A job as the screens read it (DownloadStore.said): with `errorText` beside its `error`,
/// `retrying` for one on its second try, and why the first failed as `retryText`, each in the
/// app's language as it is now.
pub fn said(job: &serde_json::Value) -> serde_json::Value {
    let mut out = job.clone();
    let active = view::is_active(job);
    out["errorText"] = error_text(job, "error", "errorCode").map_or(serde_json::Value::Null, serde_json::Value::String);
    out["retrying"] = serde_json::Value::Bool(job.get("retried").and_then(serde_json::Value::as_bool) == Some(true) && active);
    out["retryText"] = error_text(job, "retryError", "retryErrorCode").map_or(serde_json::Value::Null, serde_json::Value::String);
    out
}
