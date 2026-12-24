//! Turning the tracks a record is missing into downloads (the phone's lib/album/fetch.ts).
//!
//! Each is asked for by name, into the one queue of downloads, as a job with no video yet, and
//! looked for when its turn comes, held to Discover's test: a track that fails it is said to have
//! no match and is not downloaded. Nothing is kept here: the job carries the place it is for, and
//! a row reads off it how its track is getting on, whether the page was open the whole time or
//! the app was closed in the middle.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::placement::{Placement, placement_of};
use super::rest::loose_title;
use crate::albums::album_key;
use crate::discover::policy::NO_MATCH_CODE;
use crate::discover::video::find_query;
use crate::lookup::records::name_of_key;
use crate::youtube::view::is_active;

/// What the queue is asked for (findFor): the song by name, and what to do with the file once
/// there is one. The file is tagged with the record's spelling of both, not the video's.
pub fn find_for(place: &Placement, length_sec: Option<f64>) -> Value {
    let artist = place.artist.clone().unwrap_or_default();
    let mut video = json!({
        "id": "", "url": "", "title": place.title, "channel": artist, "thumbnail": null, "duration": length_sec,
        "find": {"query": find_query(&artist, &place.title), "artist": artist, "title": place.title, "durationSec": length_sec},
        "discoveryTitle": place.title,
        "placement": place.to_value(),
    });
    if let Some(artist) = &place.artist {
        video["discoveryArtist"] = json!(artist);
    }
    video
}

/// The same for a track whose video is known, the record read off a playlist of it
/// (downloadFor): a download like any other of that video, with the place it is for, made of the
/// video's own few fields (one that says which playlist it came off would be put in that list).
pub fn download_for(video: &crate::youtube::data::Video, place: &Placement) -> Value {
    let mut asked = json!({
        "id": video.id, "url": video.url, "title": video.title, "channel": video.channel,
        "thumbnail": video.thumbnail, "duration": video.duration,
        "discoveryTitle": place.title,
        "placement": place.to_value(),
    });
    if let Some(artist) = &place.artist {
        asked["discoveryArtist"] = json!(artist);
    }
    asked
}

/// The job of [video_id], whatever it was asked for (jobForVideo): the latest.
pub fn job_for_video<'a>(jobs: &'a [Value], video_id: &str) -> Option<&'a Value> {
    jobs.iter().rev().find(|job| job.get("video").and_then(|v| v.get("id")).and_then(Value::as_str) == Some(video_id))
}

/// Whether [place] is on the record keyed [key] (onRecord): by its name and artist, or by its
/// name alone where it was given no artist of the record.
pub fn on_record(place: &Placement, key: &str) -> bool {
    album_key(&place.album, place.album_artist.as_deref()) == key
        || (place.album_artist.is_none() && album_key(&place.album, None) == name_of_key(key))
}

fn status(job: &Value) -> &str {
    job.get("status").and_then(Value::as_str).unwrap_or("")
}

/// The download asked for each place on record [album], in the order first asked (jobsBySlot):
/// one done or on its way over one that failed or was cancelled.
pub fn jobs_by_slot<'a>(jobs: &'a [Value], album: &str) -> Vec<(String, &'a Value)> {
    let settled = |job: &Value| status(job) == "done" || is_active(job);
    let mut found: Vec<(String, &Value)> = Vec::new();
    for job in jobs {
        let Some(place) = job.get("video").and_then(placement_of) else { continue };
        if !on_record(&place, album) {
            continue;
        }
        let slot = place.slot();
        match found.iter_mut().find(|(at, _)| *at == slot) {
            None => found.push((slot, job)),
            Some(held) if !settled(held.1) && settled(job) => held.1 = job,
            Some(_) => {}
        }
    }
    found
}

/// The download that was asked for each of [places] on a record (jobsForPlaces). A job is for a
/// song: the one at a row's own place is that row's only when it is of the same title, and a
/// job left over is then the row's of that title wherever it sits. A job is only ever one row's.
pub fn jobs_for_places<'a>(jobs: &'a [Value], album: &str, places: &[Placement]) -> HashMap<String, &'a Value> {
    let titled = |job: &Value| job.get("video").and_then(placement_of).map(|place| loose_title(&place.title)).unwrap_or_default();
    let mut waiting = jobs_by_slot(jobs, album);
    let mut found = HashMap::new();
    for place in places {
        let slot = place.slot();
        let Some(at) = waiting.iter().position(|(at, _)| *at == slot) else { continue };
        if titled(waiting[at].1) != loose_title(&place.title) {
            continue;
        }
        found.insert(slot, waiting.remove(at).1);
    }
    for place in places {
        let slot = place.slot();
        if found.contains_key(&slot) {
            continue;
        }
        let title = loose_title(&place.title);
        if let Some(at) = waiting.iter().position(|(_, job)| titled(job) == title) {
            found.insert(slot, waiting.remove(at).1);
        }
    }
    found
}

/// How a missing track is getting on, by the job that was asked for it (SlotState).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    /// In the queue, its video not looked for yet.
    Waiting,
    /// Being looked for now.
    Searching,
    /// Found, and waiting to be downloaded or being downloaded.
    Fetching,
    /// In the library by now.
    Here,
    /// Looked for, and nothing that fits.
    NotFound,
    /// Failed some other way, cancelled, or its file since removed.
    Stopped,
}

/// None where nothing has been asked (slotState).
pub fn slot_state(job: Option<&Value>) -> Option<SlotState> {
    let job = job?;
    let to_find = job.get("video").and_then(|video| video.get("find")).is_some_and(|find| !find.is_null());
    Some(match status(job) {
        "finding" => SlotState::Searching,
        "queued" if to_find => SlotState::Waiting,
        _ if is_active(job) => SlotState::Fetching,
        "done" => SlotState::Here,
        "failed" if job.get("errorCode").and_then(Value::as_str) == Some(NO_MATCH_CODE) => SlotState::NotFound,
        _ => SlotState::Stopped,
    })
}

/// The jobs of record [album] not looked for yet (unsought): what Stop searching gives up on. One
/// being looked for now is seen through, and a download is the queue's own to stop.
pub fn unsought(jobs: &[Value], album: &str) -> Vec<String> {
    jobs.iter()
        .filter(|job| slot_state(Some(job)) == Some(SlotState::Waiting))
        .filter(|job| job.get("video").and_then(placement_of).is_some_and(|place| on_record(&place, album)))
        .filter_map(|job| job.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}
