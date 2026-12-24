//! The screens' rules held to the phone's own outputs on made-up jobs and videos
//! (`data/youtube/phone.json`, written by scripts/export-phone.mjs from youtube/types.ts,
//! queueView.ts and owned.ts).

use serde_json::Value;

use super::view;

fn phone() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/youtube/phone.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn ids(jobs: &[Value]) -> Vec<String> {
    jobs.iter().map(|job| job["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn the_queues_order_and_count_are_the_phones() {
    let phone = phone();
    let jobs = phone["jobs"].as_array().unwrap().clone();
    assert_eq!(ids(&view::queue_of(&jobs)), serde_json::from_value::<Vec<String>>(phone["queue"].clone()).unwrap());
    assert_eq!(ids(&view::history_of(&jobs)), serde_json::from_value::<Vec<String>>(phone["history"].clone()).unwrap());
    let tally = view::tally_of(&jobs);
    assert_eq!(
        (tally.under_way as u64, tally.waiting as u64, tally.automatic as u64),
        (phone["tally"]["underWay"].as_u64().unwrap(), phone["tally"]["waiting"].as_u64().unwrap(), phone["tally"]["automatic"].as_u64().unwrap())
    );
    let found: Vec<Option<String>> = jobs.iter().map(|job| view::job_for_video(&jobs, job["video"]["id"].as_str().unwrap()).map(|j| j["id"].as_str().unwrap().to_string())).collect();
    assert_eq!(found, serde_json::from_value::<Vec<Option<String>>>(phone["jobForVideo"].clone()).unwrap());
}

#[test]
fn each_jobs_row_says_what_the_phones_says() {
    let phone = phone();
    let jobs = phone["jobs"].as_array().unwrap();
    for (job, said) in jobs.iter().zip(phone["per"].as_array().unwrap()) {
        let id = &said["id"];
        assert_eq!(view::is_active(job), said["active"].as_bool().unwrap(), "{id}");
        assert_eq!(view::is_listen_job(job), said["listen"].as_bool().unwrap(), "{id}");
        let (state, percent) = match view::job_state(Some(job)) {
            view::Action::Busy(percent) => (Some("busy"), percent),
            view::Action::Done => (Some("done"), None),
            view::Action::Ready => (None, None),
        };
        assert_eq!(state, said["action"]["state"].as_str(), "{id}");
        assert_eq!(percent, said["action"]["percent"].as_i64(), "{id}");
        let source = match view::source_of(job) {
            view::Source::Discover => serde_json::json!({"kind": "discover"}),
            view::Source::Listen => serde_json::json!({"kind": "listen"}),
            view::Source::Album(name) => serde_json::json!({"kind": "album", "name": name}),
            view::Source::Playlist(name) => serde_json::json!({"kind": "playlist", "name": name}),
            view::Source::Tape(name) => serde_json::json!({"kind": "tape", "name": name}),
            view::Source::Search => serde_json::json!({"kind": "search"}),
        };
        assert_eq!(source, said["source"], "{id}");
        let (title, artist) = view::names_of(job);
        assert_eq!((title.as_str(), artist.as_str()), (said["names"]["title"].as_str().unwrap(), said["names"]["artist"].as_str().unwrap()), "{id}");
        let retry = view::retry_of(job).map(|why| serde_json::json!({ "why": why }));
        assert_eq!(retry.unwrap_or(Value::Null), said["retry"], "{id}");
        assert_eq!(view::can_move(job), said["canMove"].as_bool().unwrap(), "{id}");
        assert_eq!(view::can_retry(job), said["canRetry"].as_bool().unwrap(), "{id}");
        assert_eq!(view::can_cancel(job), said["canCancel"].as_bool().unwrap(), "{id}");
    }
}

#[test]
fn a_jobs_state_is_said_in_the_phones_words() {
    let phone = phone();
    for (job, said) in phone["jobs"].as_array().unwrap().iter().zip(phone["per"].as_array().unwrap()) {
        assert_eq!(super::status_label(job), said["state"].as_str().unwrap(), "{}", said["id"]);
    }
}

#[test]
fn lengths_are_written_as_the_phone_writes_them() {
    for pair in phone()["durations"].as_array().unwrap() {
        assert_eq!(view::duration_label(pair[0].as_f64()), pair[1].as_str().unwrap(), "{}", pair[0]);
    }
}

#[test]
fn the_library_has_the_videos_the_phone_says_it_has() {
    let phone = phone();
    let owned = &phone["owned"];
    let videos: Vec<view::OwnedVideo> = owned["videos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| view::OwnedVideo { id: v["id"].as_str().unwrap(), title: v["title"].as_str().unwrap(), duration: v["duration"].as_f64() })
        .collect();
    let tracks: Vec<view::OwnedTrack> = owned["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| view::OwnedTrack {
            id: t["id"].as_str().unwrap(),
            title: t["title"].as_str().unwrap(),
            filename: t["filename"].as_str(),
            duration_sec: t["durationSec"].as_f64().unwrap(),
            artist: t["artist"].as_str(),
        })
        .collect();
    let found = view::owned_videos(&videos, &tracks);
    let expected: std::collections::HashMap<String, String> = serde_json::from_value(owned["owned"].clone()).unwrap();
    assert_eq!(found, expected);
}

#[test]
fn the_downloaded_list_is_the_newest_done_first() {
    let jobs = phone()["jobs"].as_array().unwrap().clone();
    // Jobs 9 (listened) and 7 (done, the same song as 1) and 1, newest last in the file.
    assert_eq!(view::downloaded(&jobs, 100), vec!["listen:9".to_string(), "desktop:1".to_string()]);
}
