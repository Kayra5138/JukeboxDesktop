//! The phone's view.test.ts, case by case: Discover as a screen is to show it, in the language
//! it is read in. (That every view the phone's tests made is made the same, field for field, is
//! `replay`'s.)

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use super::core_tests::{OFFLINE, WIFI, with};
use super::replay::place;
use crate::discover::core::*;
use crate::discover::policy::{DAY, DiscoverSettings};
use crate::discover::view::*;
use crate::words::counted::Counted;

const NOW: i64 = 1_000_000_000_000;

fn song(n: usize) -> Song {
    serde_json::from_value(json!({
        "recordingMbid": format!("recording-{n}"), "title": format!("Song {n}"), "artist": format!("Artist {n}"),
        "artistMbid": format!("artist-{n}"), "release": null, "coverUrl": format!("https://coverartarchive.org/release/r/{n}-250.jpg"),
        "because": "Seed One · Seed Two", "familiar": n % 2 == 0, "score": 100 - n as i64, "tags": ["dream pop"], "durationSec": 200,
    }))
    .unwrap()
}
fn job(key: &str, more: Value) -> Value {
    with(
        json!({
            "id": format!("job-{key}"), "discoverKey": key, "status": "queued", "progress": 0, "trackId": null, "error": null,
            "described": false, "format": "original", "folder": "Music",
            "video": { "id": "video", "url": "", "title": "", "channel": "", "thumbnail": null, "duration": null },
        }),
        more,
    )
}
fn six(ready: u32) -> DiscoverSettings {
    DiscoverSettings { count: 6, ready, ..DiscoverSettings::default() }
}

/// Discover's words in a language, as the phone's tables have them.
fn said(language: &str) -> Arc<Value> {
    crate::words::part_in::<Value>(place(language), "discover")
}
fn line(language: &str, path: &[&str]) -> String {
    let all = said(language);
    let mut at: &Value = &all;
    for key in path {
        at = &at[*key];
    }
    at.as_str().unwrap_or_else(|| panic!("discover.{} is a line", path.join("."))).to_string()
}
fn counted(language: &str, path: &[&str], counts: &[i64]) -> String {
    let all = said(language);
    let mut at: &Value = &all;
    for key in path {
        at = &at[*key];
    }
    serde_json::from_value::<Counted>(at.clone()).unwrap().say_in(place(language), counts)
}
fn put(said: &str, slot: &str, value: &str) -> String {
    crate::words::put(said, &[(slot, value)])
}
fn search_error(language: &str, key: &str) -> String {
    crate::words::part_in::<Value>(place(language), "youtube")["errors"][key].as_str().unwrap().to_string()
}
fn en() -> usize {
    place("en")
}

fn reduced(state: &State, event: Event) -> State {
    reduce(state, event, NOW).0
}
/// Every song there is taken as found: what is held to here is how a song is shown, not how it comes to be.
fn all_seen(mut state: State) -> State {
    for item in &mut state.list {
        item.seen = true;
    }
    if let Some(staged) = &mut state.staged {
        for item in &mut staged.items {
            item.seen = true;
        }
    }
    state
}
fn after(state: &State, events: Vec<Event>) -> State {
    events.into_iter().fold(state.clone(), |s, event| all_seen(reduced(&s, event)))
}
fn listed() -> State {
    let mut kept = empty();
    kept.pool = (0..30).map(song).collect();
    kept.attempt_at = NOW - DAY;
    kept.refreshed_at = NOW;
    let state = initial(kept, six(0), BTreeSet::new(), BTreeSet::new());
    all_seen(reduced(&state, Event::Jobs { jobs: Vec::new(), paused: false }))
}
fn tapped(a: &str) -> Vec<Event> {
    vec![Event::Play { id: a.into() }, Event::Asked { id: a.into(), job_id: format!("job-{a}"), hold: false }]
}

#[test]
fn a_song_is_shown_with_what_it_is_why_it_is_here_and_the_one_state_it_is_in() {
    let state = listed();
    let view = view_of(&state, &mut view_cache(), en());
    assert_eq!(view.entries.len(), 6);
    let first = &view.entries[0];
    assert_eq!(first.id, state.list[0].id);
    assert_eq!(first.state, EntryState::Idle);
    assert_eq!(first.said, line("en", &["state", "idle"]));
    assert_eq!(first.why.seeds, ["Seed One", "Seed Two"]);
    assert_eq!(first.why.kind, if state.list[0].song.familiar { WhyKind::Familiar } else { WhyKind::New });
    assert!(first.why.text.contains("Seed One"));
    assert!(!first.is_playing);
    assert_eq!(view.status.vacancies, 0);
    assert_eq!(view.status.updated_at, Some(NOW));
}

#[test]
fn a_song_nothing_happened_to_is_the_same_in_the_next_view_and_so_is_the_list_when_no_song_changed() {
    let mut cache = view_cache();
    let mut state = listed();
    let a = state.list[0].id.clone();
    let before = view_of(&state, &mut cache, en());
    let mut events = tapped(&a);
    events.push(Event::Jobs { jobs: vec![job(&a, json!({ "status": "downloading", "progress": 40 }))], paused: false });
    state = after(&state, events);
    let during = view_of(&state, &mut cache, en());
    assert!(!Arc::ptr_eq(&during.entries[0], &before.entries[0]));
    for at in 1..6 {
        assert!(Arc::ptr_eq(&during.entries[at], &before.entries[at]));
    }
    assert_eq!(during.entries[0].state, EntryState::Fetching);
    assert_eq!(during.entries[0].stage, Some(Stage::Downloading));
    assert_eq!(during.entries[0].progress, Some(40.));
    assert!(during.entries[0].will_play);
    assert!(during.entries[0].said.contains("40"));

    // Something about the list as a whole changes, and no song does: the same list of the same songs.
    state = after(&state, vec![
        Event::BuildProgress { label: "ignored, nothing is being built".into(), done: None, total: None },
        Event::Network { network: Some(WIFI) },
    ]);
    assert!(Arc::ptr_eq(&view_of(&state, &mut cache, en()).entries, &during.entries));
    // Read twice with nothing changed, it is the same view.
    let once = view_of(&state, &mut cache, en());
    assert!(Arc::ptr_eq(&once, &view_of(&state, &mut cache, en())));
    // And a state that changed in nothing a screen shows is the same view too: nothing is drawn again for it.
    let shown = view_of(&state, &mut cache, en());
    let noted = after(&state, vec![
        Event::Cleaned { removed: Vec::new() },
        Event::Jobs { jobs: vec![job(&a, json!({ "status": "downloading", "progress": 40 }))], paused: false },
    ]);
    assert!(Arc::ptr_eq(&view_of(&noted, &mut cache, en()), &shown));
}

#[test]
fn a_failure_is_kept_as_a_code_and_said_in_the_language_the_view_is_read_in() {
    let mut state = listed();
    let a = state.list[0].id.clone();
    let mut events = tapped(&a);
    events.push(Event::Jobs {
        jobs: vec![job(&a, json!({ "status": "failed", "error": "Could not reach YouTube.", "errorText": "x", "errorCode": "ERR_YOUTUBE_NETWORK" }))],
        paused: false,
    });
    state = after(&state, events);
    let mut cache = view_cache();
    let english = view_of(&state, &mut cache, en()).entries[0].clone();
    let turkish = view_of(&state, &mut cache, place("tr")).entries[0].clone();
    assert_eq!(english.state, EntryState::Failed);
    let failure = english.failure.clone().unwrap();
    assert_eq!(failure.code, "ERR_YOUTUBE_NETWORK");
    assert_eq!(failure.text, put(&line("en", &["failure", "retry"]), "reason", &search_error("en", "unreachable")));
    assert_eq!(turkish.failure.clone().unwrap().text, put(&line("tr", &["failure", "retry"]), "reason", &search_error("tr", "unreachable")));
    assert_ne!(failure.text, turkish.failure.as_ref().unwrap().text);
    assert_eq!(english.said, failure.text);
}

#[test]
fn every_failure_has_words_and_none_of_them_is_a_raw_message() {
    let retry = |language: &str, reason: &str| put(&line(language, &["failure", "retry"]), "reason", reason);
    assert_eq!(failure_text(FILE_MISSING, None, en()), retry("en", &line("en", &["failure", "fileMissing"])));
    assert_eq!(failure_text("ERR_DOWNLOAD_WAITING_WIFI", None, en()), line("en", &["state", "waitingWifi"]));
    assert_eq!(failure_text("ERR_DOWNLOAD_NO_MATCH", None, place("tr")), retry("tr", &line("tr", &["failure", "noRecording"])));
    assert_eq!(failure_text("ERR_YOUTUBE_NOT_A_SONG", None, en()), retry("en", &line("en", &["failure", "notASong"])));
    // The extractor's own line is read for what it is about and is not shown.
    let unsorted = failure_text("ERR_DOWNLOAD_FAILED", Some("ERROR: [youtube] abc: HTTP Error 403: Forbidden"), en());
    assert_eq!(unsorted, retry("en", &search_error("en", "refused")));
    assert_eq!(
        failure_text("ERR_DOWNLOAD_FAILED", Some("java.lang.IllegalStateException: boom"), en()),
        retry("en", &line("en", &["failure", "generic"]))
    );
    assert_eq!(failure_text("ERR_SOMETHING_NEW", None, en()), retry("en", &line("en", &["failure", "generic"])));
}

#[test]
fn what_is_so_of_the_list_as_a_whole_is_one_thing_at_a_time_with_its_words() {
    let mut state = listed();
    state = after(&state, vec![
        Event::Maintain { network: Some(OFFLINE), away: Default::default(), hidden: BTreeSet::new() },
        Event::Refresh,
    ]);
    let view = view_of(&state, &mut view_cache(), en());
    let problem = view.status.problem.clone().unwrap();
    assert_eq!(problem.code, ProblemCode::Offline);
    // There is a list, and the words say it is kept. With none they could not.
    assert_eq!(problem.text, line("en", &["status", "offline"]));
    let empty_state = after(&initial(empty(), DiscoverSettings::default(), BTreeSet::new(), BTreeSet::new()), vec![
        Event::Network { network: Some(OFFLINE) },
        Event::FindMore,
    ]);
    let empty_view = view_of(&empty_state, &mut view_cache(), en());
    assert_eq!(empty_view.status.problem.clone().unwrap().text, line("en", &["status", "offlineEmpty"]));
    assert_eq!(empty_view.status.vacancies, i64::from(DiscoverSettings::default().count));

    state = after(&state, vec![
        Event::Network { network: Some(WIFI) },
        Event::Refresh,
        Event::BuildProgress { label: String::new(), done: Some(3), total: Some(12) },
    ]);
    let view = view_of(&state, &mut view_cache(), en());
    assert_eq!(view.status.problem, None);
    let building = view.status.building.clone().unwrap();
    assert_eq!(building.text, counted("en", &["status", "buildingArtists"], &[3, 12]));
    assert!(building.refresh);
}

#[test]
fn a_new_list_in_the_making_says_how_far_it_has_got() {
    let mut state = listed();
    let mut value = state.settings.clone();
    value.ready = 3;
    state = after(&state, vec![
        Event::Settings { value },
        Event::Maintain { network: Some(WIFI), away: Default::default(), hidden: BTreeSet::new() },
    ]);
    let later = NOW + 120_000;
    let pool = state.pool.as_ref().clone();
    for event in [Event::Refresh, Event::Built { refresh: true, pool }] {
        state = all_seen(reduce(&state, event, later).0);
    }
    let view = view_of(&state, &mut view_cache(), en());
    let preparing = view.status.preparing.clone().unwrap();
    assert_eq!((preparing.ready, preparing.target, preparing.count), (0, 3, 6));
    assert_eq!(preparing.text, counted("en", &["status", "preparing"], &[0, 3]));
    // The list on show is still the old one.
    assert_eq!(
        view.entries.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(),
        state.list.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn the_last_thing_done_is_said_and_can_be_undone_only_while_it_is_offered() {
    let mut state = listed();
    let gone = state.list[1].clone();
    state = after(&state, vec![Event::Exclude { id: gone.id.clone(), artist: false }]);
    let notice = view_of(&state, &mut view_cache(), en()).notice.clone().unwrap();
    assert_eq!(notice.kind, NoticeKind::Excluded);
    assert!(notice.can_undo);
    assert_eq!(notice.text, put(&line("en", &["notice", "excluded"]), "title", &gone.song.title));
    state = after(&state, vec![Event::Undo]);
    let notice = view_of(&state, &mut view_cache(), place("tr")).notice.clone().unwrap();
    assert_eq!(notice.kind, NoticeKind::Restored);
    assert!(!notice.can_undo);
    assert_eq!(notice.text, put(&line("tr", &["notice", "restored"]), "title", &gone.song.title));
}

#[test]
fn a_paused_queue_is_said_once_when_a_song_is_waiting_on_it() {
    let mut state = listed();
    let a = state.list[0].id.clone();
    let paused = after(&state, vec![Event::Jobs { jobs: Vec::new(), paused: true }]);
    assert_eq!(view_of(&paused, &mut view_cache(), en()).status.waiting, None);
    let mut events = tapped(&a);
    events.push(Event::Jobs { jobs: vec![job(&a, json!({}))], paused: true });
    state = after(&state, events);
    assert_eq!(view_of(&state, &mut view_cache(), en()).status.waiting.clone().map(|waiting| waiting.reason), Some(WaitingReason::Paused));
}

#[test]
fn a_list_written_by_the_version_before_is_read_as_it_is_kept_now_with_none_of_its_words() {
    let entry = |n: usize, more: Value| with(serde_json::to_value(song(n)).unwrap(), more);
    let before = json!({
        "entries": [
            entry(1, json!({ "jobId": "a", "track": { "id": "discover:a" } })),
            entry(2, json!({ "jobId": "b", "error": "Wi-Fi bekleniyor.", "errorCode": "ERR_DOWNLOAD_WAITING_WIFI" })),
            entry(3, json!({ "jobId": "c", "error": "No matching studio recording was found. Another song is taking its place." })),
            entry(4, json!({ "error": "Bir şeyler ters gitti." })),
            entry(5, json!({ "jobId": "e", "error": "İndirme başarısız oldu.", "errorCode": "ERR_YOUTUBE_NETWORK" })),
        ],
        "pool": [song(7), entry(8, json!({ "error": "old" }))],
        "pending": [song(6)],
        "pendingRejected": ["x"],
        "refreshedAt": 123,
        "retired": ["old-job"],
    });
    let kept = crate::discover::before::migrated(&before, 999);
    assert_eq!(kept.list.iter().map(|item| item.id.clone()).collect::<Vec<_>>(), (1..=5).map(|n| format!("recording-{n}")).collect::<Vec<_>>());
    assert_eq!(kept.list[0].track.as_ref().map(|track| track.id.as_str()), Some("discover:a"));
    assert_eq!(
        kept.list.iter().map(|item| item.failure.as_ref().map(|failure| failure.code.clone())).collect::<Vec<_>>(),
        [None, Some("ERR_DOWNLOAD_WAITING_WIFI".into()), Some("ERR_DOWNLOAD_NO_MATCH".into()), None, Some("ERR_YOUTUBE_NETWORK".into())]
    );
    let written = serde_json::to_string(&super::replay::kept_json(&kept)).unwrap();
    assert!(!written.contains("bekleniyor"));
    assert!(!written.contains("ters gitti"));
    let staged = kept.staged.clone().unwrap();
    assert_eq!(staged.since, 999);
    assert_eq!(serde_json::to_value(&staged.items).unwrap(), json!([{ "id": "recording-6", "song": song(6), "addedAt": 999 }]));
    assert_eq!(kept.pool, [song(7), song(8)]);
    assert_eq!(kept.refreshed_at, 123);
    assert_eq!(kept.retired, ["old-job"]);
    // Nothing readable is nothing kept, and not a crash.
    assert!(crate::discover::before::migrated(&Value::Null, 1).list.is_empty());
    assert!(crate::discover::before::migrated(&json!({ "entries": "no" }), 1).list.is_empty());
}

#[test]
fn each_way_the_catalogue_comes_back_with_nothing_is_its_own_problem() {
    use crate::discover::fault::{Fault, confirmed, problem_of};
    let said = |discover: &str| Fault { discover: Some(discover.into()), ..Fault::default() };
    assert_eq!(problem_of(&said("taste"), false), ProblemCode::NoTaste);
    assert_eq!(problem_of(&said("nothing"), false), ProblemCode::Nothing);
    assert_eq!(problem_of(&said("throttled"), false), ProblemCode::SlowDown);
    assert_eq!(problem_of(&said("unreachable"), false), ProblemCode::Unreachable);
    assert_eq!(problem_of(&said("offline"), false), ProblemCode::Offline);
    assert_eq!(problem_of(&Fault { aborted: true, ..Fault::default() }, false), ProblemCode::TimedOut);
    assert_eq!(problem_of(&said("nothing"), true), ProblemCode::TimedOut);
    // Something from underneath that got out as it was.
    assert_eq!(problem_of(&Fault { network: true, ..Fault::default() }, false), ProblemCode::Offline);
    assert_eq!(problem_of(&Fault { network: true, slow: true, ..Fault::default() }, false), ProblemCode::Unreachable);
    assert_eq!(problem_of(&Fault::from(crate::web::Failure::Refused(400)), false), ProblemCode::Failed);
    assert_eq!(problem_of(&Fault::default(), false), ProblemCode::Failed);

    // Offline is the system's to say. With a connection it has checked, what went nowhere is the services' trouble.
    assert_eq!(confirmed(ProblemCode::Offline, Some(true)), ProblemCode::Unreachable);
    assert_eq!(confirmed(ProblemCode::Offline, Some(false)), ProblemCode::Offline);
    assert_eq!(confirmed(ProblemCode::Offline, None), ProblemCode::Offline);
    assert_eq!(confirmed(ProblemCode::Nothing, Some(true)), ProblemCode::Nothing);
}

#[test]
fn each_of_those_problems_has_words_of_its_own() {
    let mut texts = std::collections::HashMap::new();
    for code in [
        ProblemCode::Offline,
        ProblemCode::Unreachable,
        ProblemCode::SlowDown,
        ProblemCode::Nothing,
        ProblemCode::NoTaste,
        ProblemCode::NoLibrary,
        ProblemCode::Exhausted,
        ProblemCode::TimedOut,
        ProblemCode::Failed,
    ] {
        let state = after(&listed(), vec![Event::Refresh, Event::BuildFailed { code }]);
        let problem = view_of(&state, &mut view_cache(), en()).status.problem.clone().unwrap();
        assert_eq!(problem.code, code);
        assert!(problem.text.len() > 10, "{code:?}");
        texts.insert(format!("{code:?}"), problem.text);
    }
    let distinct: BTreeSet<&String> = texts.values().collect();
    assert_eq!(distinct.len(), texts.len());
    assert_eq!(texts["SlowDown"], line("en", &["gathering", "throttled"]));
    assert_eq!(texts["Nothing"], line("en", &["gathering", "nothing"]));
}

#[test]
fn a_song_being_previewed_says_so_on_its_row_and_as_what_is_playing_for_as_long_as_there_is_sound() {
    let mut state = listed();
    let a = state.list[0].clone();
    state = after(&state, vec![Event::Play { id: a.id.clone() }]);
    let mut cache = view_cache();
    // Looked for, and not yet heard: nothing says "preview" of a silence.
    let view = view_of(&state, &mut cache, en());
    assert_eq!(view.preview, None);
    assert!(!view.entries[0].previewing);
    state = after(&state, vec![Event::Previewed { id: a.id.clone(), state: PreviewState::Playing }]);
    let view = view_of(&state, &mut cache, en());
    assert_eq!(
        view.preview.as_deref(),
        Some(&PreviewView { id: a.id.clone(), title: a.song.title.clone(), artist: a.song.artist.clone(), cover_url: a.song.cover_url.clone() })
    );
    assert!(view.entries[0].previewing);
    assert!(!view.entries[0].is_playing);
    assert!(view.entries[0].said.starts_with(put(&line("en", &["state", "preview"]), "doing", "").trim()));
    assert!(view_of(&state, &mut view_cache(), place("tr")).entries[0].said.contains("Ön dinleme"));
    // The same while it is the same preview, whatever the download says meanwhile.
    let shown = view.preview.clone().unwrap();
    state = after(&state, vec![
        Event::Asked { id: a.id.clone(), job_id: format!("job-{}", a.id), hold: false },
        Event::Jobs { jobs: vec![job(&a.id, json!({ "status": "downloading", "progress": 30 }))], paused: false },
    ]);
    let view = view_of(&state, &mut cache, en());
    assert!(Arc::ptr_eq(view.preview.as_ref().unwrap(), &shown));
    assert_eq!(view.entries[0].state, EntryState::Fetching);
    state = after(&state, vec![Event::Previewed { id: a.id.clone(), state: PreviewState::Ended }]);
    let view = view_of(&state, &mut cache, en());
    assert_eq!(view.preview, None);
    assert!(!view.entries[0].previewing);
    assert!(view.entries[0].will_play);
}

// ---- What is drawn is what is known to be there. ----

fn held(key: &str, status: &str, more: Value) -> Value {
    job(key, with(json!({ "status": status, "hold": true, "automatic": true }), more))
}
fn to_find() -> Value {
    json!({ "id": "", "url": "", "title": "", "channel": "", "thumbnail": null, "duration": null,
        "find": { "query": "q", "artist": "a", "title": "t", "durationSec": null } })
}
/// A list just chosen, of which nothing is confirmed, with the app in front.
fn chosen(network: Network, paused: bool) -> State {
    let mut kept = empty();
    kept.pool = (0..30).map(song).collect();
    kept.attempt_at = NOW - DAY;
    kept.refreshed_at = NOW;
    let mut state = initial(kept, six(0), BTreeSet::new(), BTreeSet::new());
    for event in [
        Event::Jobs { jobs: Vec::new(), paused },
        Event::Maintain { network: Some(network), away: Default::default(), hidden: BTreeSet::new() },
    ] {
        state = reduced(&state, event);
    }
    state
}
fn step(state: &State, events: Vec<Event>) -> State {
    events.into_iter().fold(state.clone(), |s, event| reduced(&s, event))
}
fn answered(state: &State) -> State {
    let asked: Vec<Event> =
        state.seeking.iter().map(|key| Event::Asked { id: key.clone(), job_id: format!("job-{key}"), hold: true }).collect();
    step(state, asked)
}

#[test]
fn a_list_that_has_just_been_chosen_draws_no_rows_and_says_it_is_finding_songs() {
    let mut state = chosen(WIFI, false);
    let ids: Vec<String> = state.list.iter().map(|item| item.id.clone()).collect();
    assert_eq!(ids.len(), 6);
    let view = view_of(&state, &mut view_cache(), en());
    assert!(view.entries.is_empty());
    assert_eq!(view.status.filling, Some(FillingView { known: 0, total: 6, text: "Finding songs · 0 of 6".into() }));
    assert_eq!(view.status.shown, 0);
    assert_eq!(view.status.unconfirmed, 6);
    // No place is empty: six songs are chosen. And nothing is wrong.
    assert_eq!(view.status.vacancies, 0);
    assert_eq!(view.status.problem, None);
    assert_eq!(view.status.waiting, None);

    let mut cache = view_cache();
    let mut jobs: Vec<Value> = Vec::new();
    for found in 1..=6 {
        state = answered(&state);
        jobs.push(held(&ids[found - 1], "found", json!({})));
        let mut reading = jobs.clone();
        reading.extend(ids.iter().skip(found).take(2).map(|key| held(key, "queued", json!({ "video": to_find() }))));
        state = step(&state, vec![Event::Jobs { jobs: reading, paused: false }]);
        let view = view_of(&state, &mut cache, en());
        assert_eq!(view.entries.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(), ids[..found]);
        assert_eq!(view.entries[found - 1].state, EntryState::Idle);
        let expected = (found < 6).then(|| format!("Finding songs · {found} of 6"));
        assert_eq!(view.status.filling.as_ref().map(|filling| filling.text.clone()), expected);
    }
    assert_eq!(view_of(&state, &mut cache, place("tr")).status.filling, None);
}

#[test]
fn with_no_connection_or_the_queue_paused_the_confirmed_rows_stay_and_the_reason_the_rest_wait_is_said_once() {
    let mut state = chosen(WIFI, false);
    let ids: Vec<String> = state.list.iter().map(|item| item.id.clone()).collect();
    state = answered(&state);
    state = step(&state, vec![Event::Jobs {
        jobs: vec![held(&ids[0], "found", json!({})), held(&ids[1], "found", json!({})), held(&ids[2], "queued", json!({ "video": to_find() }))],
        paused: false,
    }]);
    assert_eq!(view_of(&state, &mut view_cache(), en()).entries.len(), 2);

    let offline = view_of(&step(&state, vec![Event::Network { network: Some(OFFLINE) }]), &mut view_cache(), en());
    assert_eq!(offline.entries.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(), ids[..2]);
    assert_eq!(offline.status.filling, None);
    assert_eq!(offline.status.waiting, Some(WaitingView { reason: WaitingReason::Connection, text: line("en", &["status", "findingOffline"]) }));

    let paused = view_of(&step(&state, vec![Event::Jobs { jobs: state.jobs.clone(), paused: true }]), &mut view_cache(), place("tr"));
    assert_eq!(paused.entries.len(), 2);
    assert_eq!(paused.status.filling, None);
    assert_eq!(paused.status.waiting, Some(WaitingView { reason: WaitingReason::Paused, text: line("tr", &["status", "findingPaused"]) }));

    // Never online at all: no rows, and the reason and not "there is no list".
    let never = view_of(&chosen(OFFLINE, false), &mut view_cache(), en());
    assert!(never.entries.is_empty());
    assert_eq!(never.status.waiting.clone().map(|waiting| waiting.reason), Some(WaitingReason::Connection));
    assert_eq!(never.status.unconfirmed, 6);
}

#[test]
fn songs_that_could_not_be_checked_just_now_are_said_to_be_tried_again_later() {
    let mut state = chosen(WIFI, false);
    let ids: Vec<String> = state.list.iter().map(|item| item.id.clone()).collect();
    let mut round = 0;
    while round < 6 && !state.seeking.is_empty() {
        let failed: Vec<Event> = state
            .seeking
            .iter()
            .map(|key| Event::AskFailed { id: key.clone(), code: "ERR_YOUTUBE_REFUSED".into(), detail: None, hold: true })
            .collect();
        state = step(&state, failed);
        round += 1;
    }
    let view = view_of(&state, &mut view_cache(), en());
    assert!(view.entries.is_empty());
    assert_eq!(view.status.filling, None);
    assert_eq!(view.status.waiting, Some(WaitingView { reason: WaitingReason::Later, text: line("en", &["status", "findingLater"]) }));
    // Asked for again by hand, they are coming once more.
    let again = view_of(&step(&state, vec![Event::FindMore]), &mut view_cache(), en());
    assert_eq!(again.status.filling.as_ref().map(|filling| filling.total), Some(6));
    assert_eq!(again.status.waiting, None);
    assert_eq!(ids.len(), 6);
}
