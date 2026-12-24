//! Finding the downloads that are not the song they are filed as (the phone's discover/verify.ts).
//!
//! Until the chooser was made strict (see `video::in_other_writing`), a video could be taken for a
//! song on its length alone, from the artist's own channel, and the file was then tagged with the
//! name the song was asked for by and not the video's. That is how `bôa – Twilight` came to be in
//! the library as `Frozen`, with nothing on any screen to say so. The files it did it to are still
//! there, and their jobs are kept, which is how they are found again: a finished job says both
//! what the video was called and what the file was tagged as.
//!
//! The test is the chooser's own first one, read the other way: a file is doubted when not every
//! meaningful word of the song's title is among the video's, and the video's title is in the same
//! writing as the song's, so that not finding the words in it says that it is another song and
//! not that it could not be read. A file tagged with the video's own name is never doubted: it
//! says what it is, and if that is wrong it is wrong in plain sight. Jobs and videos are JSON, as
//! the Search tab keeps them (`src/youtube`).

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::js;
use super::video::in_other_writing;
use crate::credit::{featured_in, without_brackets, without_packaging};
use crate::lookup::placement::placement_of;
use crate::text::{fold_for_match, tokens, trim_js};

/// What a download was tagged as: a title and an artist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub title: String,
    pub artist: String,
}

/// What a download was tagged as, where that was not the video's own name: a song of Discover's,
/// or a place on a record (taggedAs).
pub fn tagged_as(video: &Value) -> Option<Label> {
    let place = placement_of(video);
    let said = |key: &str| js::text(video.get(key)).map(trim_js).filter(|text| !text.is_empty()).map(str::to_string);
    let title = said("discoveryTitle").or_else(|| place.as_ref().map(|place| place.title.clone())).unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let artist = said("discoveryArtist").or_else(|| place.and_then(|place| place.artist)).unwrap_or_default();
    Some(Label { title, artist })
}

/// Whether a video's title names the song, by the rule `choose_video` takes a video by its name
/// with: every meaningful word of the song's title among the video's (namesSong). The song's
/// title is read without its guests, anything about an upload and whatever else is in brackets,
/// so that `Numb (feat. Jay-Z)` is named by `Linkin Park - Numb (Official Audio)`, and a
/// catalogue's `(from the series …)` by a video's `(from Arcane Season 2)`.
pub fn names_song(song_title: &str, video_title: &str) -> bool {
    let (bare, _) = featured_in(&without_packaging(song_title));
    let bare = without_brackets(if bare.is_empty() { song_title } else { &bare });
    let wanted = tokens(&bare);
    if wanted.is_empty() {
        return fold_for_match(video_title).contains(&fold_for_match(&bare));
    }
    let have = tokens(video_title);
    wanted.iter().all(|word| have.contains(word))
}

/// Whether a file labelled with [title] by [artist] is, by its video's title, some other song
/// (namesAnother). A label with no title says nothing, and is not doubted.
pub fn names_another(title: &str, artist: Option<&str>, video_title: &str) -> bool {
    if trim_js(title).is_empty() || trim_js(video_title).is_empty() {
        return false;
    }
    if names_song(title, video_title) {
        return false;
    }
    !in_other_writing(title, video_title, artist.unwrap_or(""))
}

#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
fn status(job: &Value) -> &str {
    job.get("status").and_then(Value::as_str).unwrap_or("")
}

fn video(job: &Value) -> &Value {
    job.get("video").unwrap_or(&Value::Null)
}

fn video_title(video: &Value) -> &str {
    video.get("title").and_then(Value::as_str).unwrap_or("")
}

/// Whether a finished job's file was tagged as a song its video's title says it is not
/// (isSuspect).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn is_suspect(job: &Value) -> bool {
    if status(job) != "done" {
        return false;
    }
    let video = video(job);
    tagged_as(video).is_some_and(|tagged| names_another(&tagged.title, Some(&tagged.artist), video_title(video)))
}

/// The states of a job of Discover's that has its video and is doing nothing with it (AT_REST).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
const AT_REST: &[&str] = &["done", "found", "failed", "cancelled"];

/// Discover's own jobs whose video is another song, and which are still Discover's: finished,
/// with the file in its private folder; found and held with nothing fetched yet; or failed or
/// stopped on the way, which a tap would otherwise put back with the same video (wrongFinds).
/// None is anybody's file, and all are put right by being let go and looked for again. One under
/// way is left to finish, and is found finished.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn wrong_finds(jobs: &[Value]) -> Vec<&Value> {
    jobs.iter()
        .filter(|job| job.get("discoverKey").is_some_and(js::truthy) && AT_REST.contains(&status(job)) && found_another(job))
        .collect()
}

/// Whether the video a job found is, by its title, some other song than the one it is for,
/// whatever the job is doing with it (foundAnother): what [wrong_finds] asks of each job at rest,
/// and what keeping a song asks of its file before it goes into the library. A job whose video is
/// still to be looked for says nothing yet: what it shows is the song's own name.
pub fn found_another(job: &Value) -> bool {
    let video = video(job);
    if video.get("find").is_some_and(js::truthy) || !video.get("id").is_some_and(js::truthy) {
        return false;
    }
    tagged_as(video).is_some_and(|tagged| names_another(&tagged.title, Some(&tagged.artist), video_title(video)))
}

/// What "It is right" is remembered by: the file and the video, so that the same file fetched
/// again from another video is asked about afresh (rightKey).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn right_key(track_id: &str, video_id: &str) -> String {
    format!("{track_id}:{video_id}")
}

/// A track of the library, as far as this needs one (LabelledTrack).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub trait Labelled {
    fn id(&self) -> &str;
    fn title(&self) -> &str;
    fn artist(&self) -> Option<&str>;
}

impl Labelled for crate::library::Track {
    fn id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn artist(&self) -> Option<&str> {
        self.artist.as_deref()
    }
}

/// A file in the library that may be the wrong song, with the job that fetched it (Mistake).
#[derive(Debug)]
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub struct Mistake<'a, T> {
    pub track: &'a T,
    pub job: &'a Value,
}

/// When a job was last heard of: finished, or else made.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
fn job_time(job: &Value) -> f64 {
    let at = |key: &str| job.get(key).filter(|value| !value.is_null());
    at("finishedAt").or_else(|| at("createdAt")).and_then(Value::as_f64).unwrap_or(0.)
}

/// The files in the library that may be the wrong song (libraryMistakes): a finished download
/// that is a file of the library's (a song kept from Discover, a track fetched to complete a
/// record, one asked for by name) tagged with a name other than its video's, whose name as the
/// library shows it now does not name the video. A file put right by hand drops out by itself;
/// [right] are the ones somebody has said are right as they are, by [right_key]. One entry for a
/// file, by the newest job that fetched it, newest first.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn library_mistakes<'a, T: Labelled>(jobs: &'a [Value], tracks: &'a [T], right: &HashSet<String>) -> Vec<Mistake<'a, T>> {
    let by_id: HashMap<&str, &T> = tracks.iter().map(|track| (track.id(), track)).collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut found = Vec::new();
    let mut newest_first: Vec<&Value> = jobs.iter().collect();
    newest_first.sort_by(|a, b| js::by_difference(job_time(b) - job_time(a)));
    for job in newest_first {
        let Some(track_id) = job.get("trackId").and_then(Value::as_str).filter(|id| !id.is_empty()) else { continue };
        if job.get("discoverKey").is_some_and(js::truthy) || status(job) != "done" || track_id.starts_with("discover:") || seen.contains(track_id) {
            continue;
        }
        let Some(&track) = by_id.get(track_id) else { continue };
        seen.insert(track_id);
        let video = video(job);
        let Some(tagged) = tagged_as(video) else { continue };
        let Some(video_id) = video.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) else { continue };
        if right.contains(&right_key(track_id, video_id)) {
            continue;
        }
        if !names_another(track.title(), Some(track.artist().unwrap_or(&tagged.artist)), video_title(video)) {
            continue;
        }
        found.push(Mistake { track, job });
    }
    found
}

/// The name a file would have if it were called what its video is (nameOfVideo): the video's
/// title read the way a file's is when it has no artist, `Artist - Title` taken apart at the first
/// dash, what is said about the upload and any guests taken off; where the title names nobody,
/// the channel without YouTube's ` - Topic`; and where there is no channel either, the artist the
/// file was tagged with. The share page's reading of a video is the same with no such artist
/// (`share::foreign::name_of_video`), and is this.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn name_of_video(title: &str, channel: &str, fallback_artist: Option<&str>) -> Label {
    let (title, artist) = crate::share::foreign::name_of_video(title, channel);
    let artist = if artist.is_empty() { fallback_artist.map(|artist| trim_js(artist).to_string()).unwrap_or_default() } else { artist };
    Label { title, artist }
}
