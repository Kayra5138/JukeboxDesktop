//! Where Discover's list is written down, held to the phone's rows: a list the phone wrote is
//! read and written back to the letter, the pool apart from it, the one row of before moved into
//! the two, and the songs kept away for as long as the phone keeps them.

use rusqlite::Connection;
use serde_json::{Value, json};

use super::replay::{PHONE, kept_json, state_from};
use crate::discover::core::{AwayReason, Song, State, song_key};
use crate::discover::policy::DAY;
use crate::discover::store::*;

fn shared() -> Connection {
    let shared = Connection::open_in_memory().unwrap();
    crate::db::migrate(&shared).unwrap();
    shared
}

fn row(shared: &Connection, id: &str) -> Option<Value> {
    shared
        .query_row("SELECT data FROM discover_state WHERE id = ?1", [id], |row| row.get::<_, String>(0))
        .ok()
        .map(|data| serde_json::from_str(&data).unwrap())
}

fn put(shared: &Connection, id: &str, value: &Value) {
    shared.execute("INSERT INTO discover_state (id, data) VALUES (?1, ?2)", (id, value.to_string())).unwrap();
}

/// A list the phone made: the last state of one of its walks.
fn phones_state() -> State {
    let scenario = PHONE.raw["scenarios"].as_array().unwrap().iter().find(|scenario| scenario["name"] == "walk 7").unwrap();
    let mut whole = Value::Null;
    for step in scenario["steps"].as_array().unwrap() {
        for key in ["set", "after"] {
            if let Some(patch) = step.get(key) {
                let mut out = whole.as_object().cloned().unwrap_or_default();
                for (field, value) in PHONE.whole(patch).as_object().unwrap() {
                    out.insert(field.clone(), value.clone());
                }
                if out.get("jobs") == Some(&json!("$event")) {
                    out.insert("jobs".into(), PHONE.whole(&step["event"]["jobs"]));
                }
                whole = Value::Object(out);
            }
        }
    }
    state_from(&whole)
}

#[test]
fn a_list_the_phone_wrote_is_read_and_written_back_to_the_letter() {
    let state = phones_state();
    let kept = kept_json(&state.kept());
    assert!(kept["list"].as_array().unwrap().len() >= 5);
    let shared = shared();
    // As the phone's saveList and savePool write them.
    let mut written = kept.as_object().unwrap().clone();
    let pool = written.remove("pool").unwrap();
    written.insert("version".into(), json!(2));
    let written = Value::Object(written);
    put(&shared, "list", &written);
    put(&shared, "pool", &pool);
    let read = read_kept(&shared, 5);
    assert_eq!(read, state.kept());
    save_list(&shared, &read).unwrap();
    save_pool(&shared, &read.pool).unwrap();
    assert_eq!(row(&shared, "list"), Some(written));
    assert_eq!(row(&shared, "pool"), Some(pool));
}

#[test]
fn nothing_written_is_an_empty_list_and_a_list_from_before_is_moved_into_the_two_rows() {
    let shared = shared();
    assert_eq!(read_kept(&shared, 1), crate::discover::core::empty());
    let song = |n: usize| json!({ "recordingMbid": format!("r-{n}"), "title": format!("S {n}"), "artist": "A", "artistMbid": "a",
        "release": null, "coverUrl": null, "because": "B", "familiar": true, "score": 3 });
    put(&shared, "current", &json!({ "entries": [song(1)], "pool": [song(2)], "pending": [song(3)], "refreshedAt": 7 }));
    let kept = read_kept(&shared, 99);
    assert_eq!(kept.list.len(), 1);
    assert_eq!(kept.staged.as_ref().map(|staged| staged.since), Some(99));
    assert_eq!(kept.refreshed_at, 7);
    assert_eq!(row(&shared, "current"), None);
    assert_eq!(row(&shared, "pool"), Some(json!([song(2)])));
    // Read again, it is what was moved.
    assert_eq!(read_kept(&shared, 1000), kept);
}

#[test]
fn an_unreadable_row_is_no_list() {
    let shared = shared();
    shared.execute("INSERT INTO discover_state (id, data) VALUES ('list', 'not json')", []).unwrap();
    assert_eq!(read_kept(&shared, 1), crate::discover::core::empty());
}

fn song(n: usize) -> Song {
    serde_json::from_value(json!({ "recordingMbid": format!("r-{n}"), "title": format!("Song {n}"), "artist": format!("Artist {n}"),
        "artistMbid": format!("a-{n}"), "release": null, "coverUrl": null, "because": "", "familiar": false, "score": 1 }))
    .unwrap()
}

#[test]
fn a_song_is_kept_away_for_as_long_as_why_it_went_says() {
    let shared = shared();
    let now = 1_000_000_000_000;
    let reasons = [AwayReason::Blocked, AwayReason::Saved, AwayReason::Played, AwayReason::Unplayed, AwayReason::Unmatched];
    for (n, reason) in reasons.iter().enumerate() {
        exclude(&shared, &song(n), *reason, now).unwrap();
    }
    let until = |n: usize| -> Option<i64> {
        shared.query_row("SELECT until_at FROM discover_exclusions WHERE id = ?1", [format!("r-{n}")], |row| row.get(0)).unwrap()
    };
    assert_eq!([until(0), until(1), until(2), until(3), until(4)], [None, None, Some(now + 90 * DAY), Some(now + 14 * DAY), Some(now + 30 * DAY)]);
    let away = exclusions(&shared, now + 20 * DAY);
    // The fortnight is over; the rest are still away, by id and by name.
    assert!(!away.contains("r-3"));
    for n in [0, 1, 2, 4] {
        assert!(away.contains(&format!("r-{n}")));
        assert!(away.contains(&song_key(&song(n))));
    }
    assert_eq!(blocked_songs(&shared), [Blocked { id: "r-0".into(), title: "Song 0".into(), artist: "Artist 0".into() }]);
    // Said again, it is said today and for the new reason.
    exclude(&shared, &song(3), AwayReason::Blocked, now + DAY).unwrap();
    assert_eq!(blocked_songs(&shared).len(), 2);
    // Only a song sent away by name is let back by name.
    unblock(&shared, "r-1").unwrap();
    unblock(&shared, "r-0").unwrap();
    assert!(exclusions(&shared, now).contains("r-1"));
    assert!(!exclusions(&shared, now).contains("r-0"));
}

#[test]
fn the_settings_are_kept_under_the_phones_key_made_safe() {
    let folder = tempfile::tempdir().unwrap();
    crate::settings::keep_in(&folder.path().join("jukebox.db"));
    let mut value = read_discover_settings();
    assert_eq!((value.count, value.ready, value.wifi_only), (20, 3, true));
    value.count = 30;
    value.preview = Some(false);
    save_discover_settings(&value);
    assert_eq!(read_discover_settings(), value);
    let stored: Value = serde_json::from_str(&crate::settings::read(SETTINGS_KEY).unwrap()).unwrap();
    assert_eq!(stored["count"], 30);
    assert_eq!(stored["preview"], false);
    // What was stored before `ready` was a choice reads as the phone reads it.
    crate::settings::write(SETTINGS_KEY, r#"{"autoDownload":true,"count":500}"#);
    let read = read_discover_settings();
    assert_eq!((read.count, read.ready), (20, 10));
}
