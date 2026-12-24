//! A list written by a version from before, as it is kept now (the phone's discover/before.ts).
//!
//! A song on the list used to carry its own job, file and error, the list and the pool being made
//! of the same thing (`Entry`: a song with `jobId`, `track`, `error`, `errorCode`). Nothing sets
//! those now; they are read here so that a list written by such a version, on the phone, opens
//! here as it is kept now.

use serde_json::{Map, Value};

use super::core::{FILE_MISSING, Item, ItemFailure, Kept, Song, Staged, Track};
use super::policy::{NO_MATCH_CODE, WAITING_WIFI, is_no_match, is_waiting_wifi};

/// The fields a song on the list used to carry, which a song as the catalogue hands it over has not.
const CARRIED: &[&str] = &["jobId", "track", "error", "errorCode"];

fn text<'a>(entry: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

/// An old entry as the song it was, without what it carried.
fn song(entry: &Map<String, Value>) -> Option<Song> {
    let rest: Map<String, Value> = entry.iter().filter(|(key, _)| !CARRIED.contains(&key.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    serde_json::from_value(Value::Object(rest)).ok()
}

/// A list written by a version from before, as it is kept now.
///
/// A song's error was kept as the sentence it was told, in the language of the day it failed.
/// What it meant is read back out of it where it can be — the code beside it, or the two
/// sentences that were ever recognised by their wording — and the sentence is then dropped. A
/// song whose failure cannot be named is left with none: it is tapped, and says again.
///
/// A new list that was being got ready is carried over as one still being got ready. It used to
/// wait for every song; it now waits for the first few, so it will most likely be shown the first
/// time it is looked at.
pub fn migrated(value: &Value, now: i64) -> Kept {
    let empty = Map::new();
    let before = value.as_object().unwrap_or(&empty);
    let item = |entry: &Map<String, Value>| -> Option<Item> {
        let song = song(entry)?;
        let id = text(entry, "recordingMbid")?.to_string();
        let job_id = text(entry, "jobId").filter(|job| !job.is_empty()).map(str::to_string);
        let track = entry.get("track").filter(|track| track.is_object()).and_then(|track| serde_json::from_value::<Track>(track.clone()).ok());
        let error = text(entry, "error");
        let error_code = text(entry, "errorCode");
        let failure = |code: &str| Some(ItemFailure { code: code.to_string(), detail: None, at: now, job: None });
        let failure = if track.is_some() {
            None
        } else if is_no_match(error) {
            failure(NO_MATCH_CODE)
        } else if is_waiting_wifi(error, error_code) {
            failure(WAITING_WIFI)
        } else if let Some(code) = error_code.filter(|code| !code.is_empty()) {
            failure(code)
        } else if error.is_some_and(|error| !error.is_empty()) && job_id.is_some() {
            failure(FILE_MISSING)
        } else {
            None
        };
        Some(Item {
            id,
            song,
            added_at: now,
            job_id,
            job_at: None,
            track,
            asked: false,
            keep: false,
            failure,
            retried_at: None,
            heard_at: None,
            gone_at: None,
            ahead: None,
            sought_at: None,
            seen: false,
            called: false,
            rest: Map::new(),
        })
    };
    let listed = |key: &str| -> Vec<Item> {
        before
            .get(key)
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_object)
                    .filter(|entry| entry.get("recordingMbid").is_some_and(Value::is_string))
                    .filter_map(item)
                    .collect()
            })
            .unwrap_or_default()
    };
    let pending = listed("pending");
    let staged = (!pending.is_empty()).then(|| Staged { items: pending, since: now });
    Kept {
        list: listed("entries"),
        staged,
        pool: before
            .get("pool")
            .and_then(Value::as_array)
            .map(|pool| pool.iter().filter_map(Value::as_object).filter_map(song).collect())
            .unwrap_or_default(),
        refreshed_at: before.get("refreshedAt").and_then(Value::as_i64).unwrap_or(0),
        retired: before
            .get("retired")
            .and_then(Value::as_array)
            .map(|retired| retired.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default(),
        attempt_at: 0,
        problem: None,
        fruitless_at: 0,
    }
}
