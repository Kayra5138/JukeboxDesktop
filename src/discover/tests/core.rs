//! The phone's core.test.ts, case by case: the list, held to with a clock moved by hand, a queue
//! that is whatever each reading says it is, and a player that is whatever it is said to be.
//! Nothing is done here. What would be done is read off the effects. (That the desktop makes the
//! very states the phone makes on these same events, step for step, is `replay`'s.)

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::discover::core::*;
use crate::discover::policy::{DAY, DiscoverSettings};

pub fn song_with(n: usize, familiar: bool) -> Song {
    serde_json::from_value(json!({
        "recordingMbid": format!("recording-{n:03}"),
        "title": format!("Song {n}"),
        "artist": format!("Artist {n}"),
        "artistMbid": format!("artist-{n}"),
        "release": null,
        "coverUrl": null,
        "because": "Seed",
        "familiar": familiar,
        "score": 1000 - n as i64,
    }))
    .unwrap()
}
pub fn song(n: usize) -> Song {
    song_with(n, n % 2 == 0)
}
pub fn id(n: usize) -> String {
    song(n).recording_mbid
}
pub fn track(job_id: &str) -> Track {
    serde_json::from_value(json!({
        "id": format!("discover:{job_id}"), "uri": format!("file:///discover/{job_id}.opus"), "title": job_id, "artist": null,
        "album": null, "artworkUri": null, "durationSec": 200, "trackNumber": null, "filename": format!("{job_id}.opus"), "folder": null,
    }))
    .unwrap()
}
/// [base] with [more]'s fields over it.
pub fn with(base: Value, more: Value) -> Value {
    let mut out = base.as_object().unwrap().clone();
    for (key, value) in more.as_object().unwrap() {
        out.insert(key.clone(), value.clone());
    }
    Value::Object(out)
}
pub fn job(key: &str, status: &str, more: Value) -> Value {
    with(
        json!({
            "id": format!("job-{key}"), "discoverKey": key, "status": status, "progress": 0, "trackId": null, "error": null,
            "described": false, "format": "original", "folder": "Music",
            "video": { "id": "video", "url": "", "title": "", "channel": "", "thumbnail": null, "duration": null },
        }),
        more,
    )
}
pub fn bare(key: &str, status: &str) -> Value {
    job(key, status, json!({}))
}

pub const WIFI: Network = Network { connected: true, wifi: true };
pub const MOBILE: Network = Network { connected: true, wifi: false };
pub const OFFLINE: Network = Network { connected: false, wifi: false };

/// The phone's settings as a test starts them: its defaults, ten songs, and what the test says.
pub fn settings(change: impl FnOnce(&mut DiscoverSettings)) -> DiscoverSettings {
    let mut out = DiscoverSettings { count: 10, ..DiscoverSettings::default() };
    change(&mut out);
    out
}

/// What an effect is, as the phone names it.
pub fn kind(effect: &Effect) -> String {
    serde_json::to_value(effect).unwrap()["kind"].as_str().unwrap().to_string()
}

/// A list being worked through: the state, the time, and everything that was to be done along the way.
pub struct Desk {
    pub state: State,
    pub now: i64,
    pub done: Vec<Effect>,
    /// Whether the songs asked to be looked for ahead are left for the test to answer. Most of
    /// what is held to here is not about that, and for those the phone is taken to answer each
    /// such asking with "not now" at once: the song is as it was, and is not asked about again
    /// that day.
    pub ahead: bool,
}

impl Desk {
    pub fn new(settings: DiscoverSettings) -> Desk {
        Desk::made(settings, 60, true)
    }

    pub fn made(settings: DiscoverSettings, songs: usize, listed: bool) -> Desk {
        let mut kept = empty();
        kept.pool = (0..songs).map(song).collect();
        let mut desk = Desk {
            state: initial(kept, settings, BTreeSet::new(), BTreeSet::new()),
            now: 1_000_000_000_000,
            done: Vec::new(),
            ahead: false,
        };
        if listed {
            desk.send(Event::Tick);
            // Made a moment ago, so that nothing is due, and with the catalogue not asked for anything yet.
            desk.state.refreshed_at = desk.now;
            desk.state.attempt_at = desk.now - DAY;
            desk.state.building = None;
            desk.done.clear();
        }
        desk
    }

    pub fn send(&mut self, event: Event) -> Vec<Effect> {
        let (state, effects) = reduce(&self.state, event, self.now);
        self.state = state;
        self.done.extend(effects.iter().cloned());
        if !self.ahead {
            for effect in &effects {
                if let Effect::Ask { id, hold: true, .. } = effect {
                    self.send(Event::AskFailed { id: id.clone(), code: "ERR_TEST".into(), detail: None, hold: true });
                }
            }
            self.confirm();
        }
        effects
    }

    /// Takes every song there is as confirmed, where it stands: for what is held to here that is
    /// not about songs coming to be seen, the phone is taken to have found each one the moment it
    /// was chosen.
    pub fn confirm(&mut self) {
        for item in &mut self.state.list {
            item.seen = true;
        }
        if let Some(staged) = &mut self.state.staged {
            for item in &mut staged.items {
                item.seen = true;
            }
        }
    }

    pub fn later(&mut self, ms: i64) -> Vec<Effect> {
        self.now += ms;
        self.send(Event::Tick)
    }

    /// The app has just come to the front, on this connection, with the queue read.
    pub fn open_on(&mut self, network: Network, jobs: Vec<Value>) -> Vec<Effect> {
        self.jobs(jobs);
        let away = self.state.away.clone();
        self.send(Event::Maintain { network: Some(network), away, hidden: BTreeSet::new() })
    }

    pub fn open(&mut self) -> Vec<Effect> {
        self.open_on(WIFI, Vec::new())
    }

    pub fn jobs(&mut self, jobs: Vec<Value>) -> Vec<Effect> {
        self.send(Event::Jobs { jobs, paused: false })
    }

    pub fn paused(&mut self, jobs: Vec<Value>, paused: bool) -> Vec<Effect> {
        self.send(Event::Jobs { jobs, paused })
    }

    /// The queue as last read, without the jobs for [key].
    pub fn jobs_but(&self, key: &str) -> Vec<Value> {
        self.state.jobs.iter().filter(|job| job["discoverKey"] != key).cloned().collect()
    }

    /// The phone answers every question it was asked, and every song asked for becomes ready.
    pub fn ready(&mut self, ns: &[usize]) {
        for &n in ns {
            let key = id(n);
            self.send(Event::Asked { id: key.clone(), job_id: format!("job-{key}"), hold: false });
            let mut jobs = self.jobs_but(&key);
            jobs.push(bare(&key, "done"));
            self.jobs(jobs);
            self.send(Event::Track { id: key.clone(), job_id: format!("job-{key}"), track: Some(track(&format!("job-{key}"))) });
        }
    }

    pub fn play(&mut self, key: &str) -> Vec<Effect> {
        self.send(Event::Play { id: key.to_string() })
    }

    pub fn asked(&mut self, key: &str) -> Vec<Effect> {
        self.send(Event::Asked { id: key.to_string(), job_id: format!("job-{key}"), hold: false })
    }

    pub fn ids(&self) -> Vec<String> {
        self.state.list.iter().map(|item| item.id.clone()).collect()
    }
    pub fn problem(&self) -> Option<ProblemCode> {
        self.state.problem.as_ref().map(|problem| problem.code)
    }
    pub fn item(&self, n: usize) -> Item {
        item_of(&self.state, &id(n)).cloned().unwrap()
    }
    pub fn row(&self, key: &str) -> Item {
        item_of(&self.state, key).cloned().unwrap()
    }
    /// The effects of [kind] among [effects], as JSON.
    pub fn of_in(effects: &[Effect], kind_of: &str) -> Vec<Value> {
        effects.iter().filter(|effect| kind(effect) == kind_of).map(|effect| serde_json::to_value(effect).unwrap()).collect()
    }
    pub fn of(&self, kind_of: &str) -> Vec<Value> {
        Desk::of_in(&self.done, kind_of)
    }
    /// What was asked for in earnest, to be fetched: id, front, Wi-Fi only.
    pub fn asks_in(effects: &[Effect]) -> Vec<(String, bool, bool)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Ask { id, front, wifi_only, hold: false, .. } => Some((id.clone(), *front, *wifi_only)),
                _ => None,
            })
            .collect()
    }
    pub fn asks(&self) -> Vec<(String, bool, bool)> {
        Desk::asks_in(&self.done)
    }
    /// What was asked to be looked for ahead, and held: id, front, Wi-Fi only.
    pub fn seeks_in(effects: &[Effect]) -> Vec<(String, bool, bool)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Ask { id, front, wifi_only, hold: true, .. } => Some((id.clone(), *front, *wifi_only)),
                _ => None,
            })
            .collect()
    }
    pub fn seeks(&self) -> Vec<(String, bool, bool)> {
        Desk::seeks_in(&self.done)
    }
}

pub fn ask_ids(asks: &[(String, bool, bool)]) -> Vec<String> {
    asks.iter().map(|(id, _, _)| id.clone()).collect()
}
fn strs(values: &[Value], key: &str) -> Vec<String> {
    values.iter().map(|value| value[key].as_str().unwrap().to_string()).collect()
}
fn play_ids(play: &Value) -> Vec<String> {
    play["tracks"].as_array().unwrap().iter().map(|track| track["id"].as_str().unwrap().to_string()).collect()
}
fn files(ns: &[usize]) -> Vec<String> {
    ns.iter().map(|&n| format!("discover:job-{}", id(n))).collect()
}

/// The first [n] songs of the list, in its order, as numbers.
fn first(desk: &Desk, n: usize) -> Vec<usize> {
    desk.state.list.iter().take(n).map(|item| item.id[item.id.len() - 3..].parse().unwrap()).collect()
}
fn number(key: &str) -> usize {
    key[key.len() - 3..].parse().unwrap()
}

fn played_from(desk: &mut Desk, n: usize, queue: &[String], playing: bool) {
    desk.send(Event::Player { current_id: Some(format!("discover:job-{}", id(n))), queue: queue.to_vec(), playing });
}
fn player(desk: &mut Desk, current: &str, queue: &[&str], playing: bool) -> Vec<Effect> {
    desk.send(Event::Player {
        current_id: Some(current.to_string()),
        queue: queue.iter().map(|one| one.to_string()).collect(),
        playing,
    })
}
fn set(desk: &mut Desk, change: impl FnOnce(&mut DiscoverSettings)) -> Vec<Effect> {
    let mut value = desk.state.settings.clone();
    change(&mut value);
    desk.send(Event::Settings { value })
}

#[test]
fn the_list_is_filled_from_the_pool_to_its_number_and_filling_it_again_changes_nothing() {
    let mut desk = Desk::new(settings(|_| {}));
    assert_eq!(desk.state.list.len(), 10);
    let list = desk.state.list.clone();
    desk.send(Event::Tick);
    assert_eq!(desk.state.list, list);
}

#[test]
fn a_tap_changes_the_row_that_was_tapped_and_no_other() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let before = desk.state.list.clone();
    let a = first(&desk, 1)[0];
    let effects = desk.play(&id(a));
    assert_eq!(Desk::asks_in(&effects).iter().map(|(id, front, _)| (id.clone(), *front)).collect::<Vec<_>>(), vec![(id(a), true)]);
    assert_eq!(desk.state.live.get(&id(a)).map(|live| live.phase), Some(Phase::Waiting));
    // Every other song is what it was, and none has moved.
    for (at, item) in desk.state.list.iter().enumerate().skip(1) {
        assert_eq!(item, &before[at]);
    }
    assert_eq!(desk.ids(), before.iter().map(|item| item.id.clone()).collect::<Vec<_>>());
}

#[test]
fn a_ready_song_plays_at_once_with_the_ready_songs_after_it_and_nothing_is_asked_first() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b, c, d] = first(&desk, 4)[..] else { panic!() };
    desk.ready(&[a, c, d]);
    desk.done.clear();
    let effects = desk.play(&id(c));
    assert_eq!(effects.len(), 1);
    // From the tapped song on in the order of the list, round to the one before it; the one that is not ready is not in it.
    assert_eq!(play_ids(&Desk::of_in(&effects, "play")[0]), files(&[c, d, a]));
    assert_eq!(desk.item(b).track, None);
}

#[test]
fn tapping_another_song_while_one_is_on_its_way_is_asking_for_the_other_one() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.play(&id(a));
    desk.play(&id(b));
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(id(b)));
    desk.done.clear();
    // The first one goes on being fetched, and is ready when it is in. It does not start.
    desk.ready(&[a]);
    assert!(desk.of("play").is_empty());
    assert!(desk.item(a).track.is_some());
    desk.ready(&[b]);
    assert_eq!(play_ids(&desk.of("play")[0]), files(&[b, a]));
    assert_eq!(desk.state.intent, None);
}

#[test]
fn a_song_that_arrives_after_something_else_was_put_on_does_not_take_the_player() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    player(&mut desk, "41", &["41", "42"], true);
    desk.play(&id(a));
    // The same queue moving on to its next track is not something else.
    player(&mut desk, "42", &["41", "42"], true);
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(id(a)));
    player(&mut desk, "7", &["7", "8", "9"], true);
    assert_eq!(desk.state.intent, None);
    desk.done.clear();
    desk.ready(&[a]);
    assert!(desk.of("play").is_empty());
}

#[test]
fn what_the_queue_says_of_a_song_is_read_onto_it_and_a_song_it_says_nothing_new_of_stays_the_same() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.play(&id(a));
    desk.asked(&id(a));
    desk.jobs(vec![job(&id(a), "downloading", json!({ "progress": 10 }))]);
    assert_eq!(
        desk.state.live.get(&id(a)),
        Some(&Live { phase: Phase::Fetching, waiting_for: None, stage: Some(Stage::Downloading), progress: Some(10.), pending: None })
    );
    let list = desk.state.list.clone();
    let other = desk.item(b);
    desk.jobs(vec![job(&id(a), "downloading", json!({ "progress": 55 }))]);
    assert_eq!(desk.state.live.get(&id(a)).and_then(|live| live.progress), Some(55.));
    // A percentage is not part of the list: nothing that is written down has changed.
    assert_eq!(desk.state.list, list);
    assert_eq!(desk.item(b), other);
    // A reading that says what the last one said changes nothing at all.
    let state = desk.state.clone();
    desk.jobs(vec![job(&id(a), "downloading", json!({ "progress": 55 }))]);
    assert_eq!(desk.state, state);
}

#[test]
fn a_job_the_queue_is_trying_again_is_waiting_not_failed() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.play(&id(a));
    desk.asked(&id(a));
    desk.jobs(vec![job(&id(a), "queued", json!({ "retrying": true, "retryText": "Could not reach YouTube." }))]);
    assert_eq!(desk.state.live.get(&id(a)), Some(&Live { phase: Phase::Waiting, waiting_for: Some(WaitingFor::Retry), stage: None, progress: None, pending: None }));
    assert_eq!(desk.item(a).failure, None);
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(id(a)));
}

#[test]
fn a_job_that_failed_for_good_says_which_failure_as_a_code_and_the_tap_that_waited_for_it_is_over() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.play(&id(a));
    desk.asked(&id(a));
    desk.jobs(vec![job(
        &id(a),
        "failed",
        json!({ "error": "Could not reach YouTube.", "errorText": "YouTube’a ulaşılamadı.", "errorCode": "ERR_YOUTUBE_NETWORK" }),
    )]);
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some("ERR_YOUTUBE_NETWORK".into()));
    // No sentence is kept, in any language.
    assert!(!serde_json::to_string(&desk.item(a)).unwrap().contains("ulaşılamadı"));
    assert!(!desk.state.live.contains_key(&id(a)));
    assert_eq!(desk.state.intent, None);
    // Tapped again, it is asked for again, at the front.
    let effects = desk.play(&id(a));
    assert!(Desk::asks_in(&effects)[0].1);
    assert_eq!(desk.item(a).failure, None);
}

const TO_FIND: fn() -> Value = || {
    json!({ "id": "", "url": "", "title": "", "channel": "", "thumbnail": null, "duration": null,
        "find": { "query": "q", "artist": "a", "title": "t", "durationSec": null } })
};

#[test]
fn a_song_on_the_screen_that_turns_out_to_have_no_recording_stays_as_a_row_that_failed() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let before = desk.ids();
    let a = first(&desk, 1)[0];
    desk.play(&id(a));
    desk.asked(&id(a));
    let effects = desk.jobs(vec![job(&id(a), "failed", json!({ "errorCode": "ERR_DOWNLOAD_NO_MATCH", "video": TO_FIND() }))]);
    // Somebody tapped it. It says it could not be fetched; it is not put away, and no other song slips into its place.
    assert!(Desk::of_in(&effects, "away").is_empty());
    assert_eq!(NO_MATCH_SHOWN_MS, 0);
    assert_eq!(desk.ids(), before);
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some("ERR_DOWNLOAD_NO_MATCH".into()));
    assert_eq!(desk.item(a).gone_at, None);
    assert_eq!(desk.state.intent, None);
}

#[test]
fn the_next_few_songs_are_asked_for_as_discovers_own_on_wifi_and_no_more_than_that() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    let effects = desk.open();
    let [a, b, c, d] = first(&desk, 4)[..] else { panic!() };
    assert_eq!(Desk::asks_in(&effects), [a, b, c].iter().map(|&n| (id(n), false, true)).collect::<Vec<_>>());
    // Asked once: another pass with the phone not yet answered asks for nothing.
    assert!(Desk::asks_in(&desk.send(Event::Tick)).is_empty());
    desk.done.clear();
    desk.ready(&[a, b, c]);
    // All three in, and the fourth is not fetched because of it.
    assert!(desk.asks().is_empty());
    assert_eq!(desk.item(d).job_id, None);
}

#[test]
fn on_mobile_data_they_wait_and_the_reason_is_one_thing_said_of_the_list() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    let effects = desk.open_on(MOBILE, Vec::new());
    assert!(Desk::asks_in(&effects).is_empty());
    assert_eq!(desk.state.held, Some(Held::Wifi));
    assert!(desk.state.list.iter().all(|item| item.failure.is_none()));
    // The connection is looked at again while they wait, and they are asked for when it allows.
    assert_eq!(Desk::of_in(&desk.later(30_000), "network").len(), 1);
    assert_eq!(Desk::asks_in(&desk.send(Event::Network { network: Some(WIFI) })).len(), 3);
    assert_eq!(desk.state.held, None);
}

#[test]
fn with_wifi_only_switched_off_they_are_fetched_on_whatever_there_is() {
    let mut desk = Desk::new(settings(|s| {
        s.ready = 3;
        s.wifi_only = false;
    }));
    assert_eq!(Desk::asks_in(&desk.open_on(MOBILE, Vec::new())).iter().map(|ask| ask.2).collect::<Vec<_>>(), [false, false, false]);
    let mut offline = Desk::new(settings(|s| {
        s.ready = 3;
        s.wifi_only = false;
    }));
    assert!(Desk::asks_in(&offline.open_on(OFFLINE, Vec::new())).is_empty());
    assert_eq!(offline.state.held, Some(Held::Connection));
}

#[test]
fn a_song_the_phone_would_not_fetch_off_wifi_is_not_asked_for_again_until_there_is_some() {
    let mut desk = Desk::new(settings(|s| s.ready = 1));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.asked(&id(a));
    desk.done.clear();
    // Wi-Fi went since the connection was last read. The phone says so by failing the job.
    desk.jobs(vec![job(&id(a), "failed", json!({ "errorCode": "ERR_DOWNLOAD_WAITING_WIFI" }))]);
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.held, Some(Held::Wifi));
    desk.send(Event::Tick);
    assert!(desk.asks().is_empty());
    assert_eq!(Desk::asks_in(&desk.send(Event::Network { network: Some(WIFI) })).len(), 1);
}

#[test]
fn while_discover_is_playing_the_songs_after_the_one_playing_are_the_ones_kept_ready() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    let [a, b, c, d, e] = first(&desk, 5)[..] else { panic!() };
    desk.ready(&[a, b]);
    desk.done.clear();
    // Playing the first: the second is ready, the third is wanted — from the tap, before the player has said it started.
    desk.play(&id(a));
    assert_eq!(ask_ids(&desk.asks()), [id(c)]);
    played_from(&mut desk, a, &files(&[a, b]), true);
    assert_eq!(desk.asks().len(), 1);
    desk.ready(&[c]);
    // In, and so added to what is playing, after what was there.
    let appended: Vec<String> = desk.of("append").iter().flat_map(play_ids).collect();
    assert_eq!(appended, files(&[c]));
    desk.done.clear();
    played_from(&mut desk, b, &files(&[a, b, c]), true);
    assert_eq!(ask_ids(&desk.asks()), [id(d)]);
    assert_eq!(desk.item(e).job_id, None);
    // What was offered is offered once: a file taken out of the queue by hand is not put back.
    desk.done.clear();
    played_from(&mut desk, b, &files(&[a, b]), true);
    assert!(desk.of("append").is_empty());
}

#[test]
fn taking_a_song_off_the_list_stops_nothing_but_that_song() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    let [a, b, c, d] = first(&desk, 4)[..] else { panic!() };
    desk.ready(&[a, b]);
    desk.play(&id(a));
    played_from(&mut desk, a, &files(&[a, b]), true);
    desk.asked(&id(c));
    desk.jobs(vec![bare(&id(a), "done"), bare(&id(b), "done"), job(&id(c), "downloading", json!({ "progress": 30 }))]);
    desk.done.clear();
    desk.send(Event::Exclude { id: id(b), artist: false });
    // Out of the player's queue, and nothing cancelled: the song being fetched is still being fetched.
    assert_eq!(desk.of("dequeue")[0]["trackIds"], json!(files(&[b])));
    assert!(desk.of("cancel").is_empty());
    assert_eq!(desk.state.live.get(&id(c)).map(|live| live.phase), Some(Phase::Fetching));
    // And the songs kept ready go on: the window has moved one down the list.
    assert_eq!(ask_ids(&desk.asks()), [id(d)]);
}

#[test]
fn a_song_taken_off_leaves_its_place_to_the_rows_below_the_newcomer_goes_last_and_undo_puts_it_back() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let before = desk.ids();
    let effects = desk.send(Event::Exclude { id: before[3].clone(), artist: false });
    assert_eq!(strs(&Desk::of_in(&effects, "away"), "reason"), ["blocked"]);
    let mut without = before.clone();
    without.remove(3);
    assert_eq!(desk.ids()[..9], without[..]);
    assert_eq!(desk.ids().len(), 10);
    let newcomer = desk.ids()[9].clone();
    assert!(!before.contains(&newcomer));
    assert!(matches!(desk.state.notice, Some(Notice::Excluded { .. })));
    let undone = desk.send(Event::Undo);
    assert_eq!(strs(&Desk::of_in(&undone, "allow"), "id"), [before[3].clone()]);
    assert_eq!(desk.ids(), before);
    assert!(!desk.state.away.contains(&before[3]));
}

#[test]
fn the_offer_to_undo_is_taken_down_after_ten_seconds_and_the_exclusion_stands() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let gone = desk.ids()[0].clone();
    desk.send(Event::Exclude { id: gone.clone(), artist: false });
    assert_eq!(wake_at(&desk.state, desk.now), Some(desk.now + UNDO_MS));
    desk.later(UNDO_MS);
    assert_eq!(desk.state.notice, None);
    desk.send(Event::Undo);
    assert!(!desk.ids().contains(&gone));
}

#[test]
fn nothing_more_by_an_artist_comes_off_the_pool_once_the_artist_is_sent_away() {
    let mut pool: Vec<Song> = (0..30).map(song).collect();
    let mut extra = song_with(99, false);
    extra.artist_mbid = "artist-0".into();
    extra.score = 5000.;
    pool.push(extra);
    let mut desk = Desk::made(settings(|s| s.ready = 0), 0, false);
    desk.state.pool = std::sync::Arc::new(pool);
    desk.send(Event::Tick);
    let target = desk.state.list.iter().find(|item| item.song.artist_mbid == "artist-0").cloned().expect("an artist-0 song on the list");
    let effects = desk.send(Event::Exclude { id: target.id.clone(), artist: true });
    assert_eq!(Desk::of_in(&effects, "hideArtist").len(), 1);
    assert!(desk.state.pool.iter().all(|other| other.artist_mbid != "artist-0"));
    assert!(matches!(&desk.state.notice, Some(Notice::Excluded { artist: Some(artist), .. }) if *artist == target.song.artist));
    // Taken back, the artist is allowed again with the song.
    assert_eq!(Desk::of_in(&desk.send(Event::Undo), "showArtist").len(), 1);
    assert!(!desk.state.hidden.contains("artist-0"));
}

#[test]
fn keeping_a_song_that_is_not_ready_fetches_it_first_at_the_front_and_keeps_it_when_it_is_in() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let before = desk.ids();
    let a = first(&desk, 1)[0];
    let effects = desk.send(Event::Keep { id: id(a) });
    assert!(Desk::asks_in(&effects)[0].1);
    assert!(Desk::of_in(&effects, "keep").is_empty());
    desk.done.clear();
    desk.ready(&[a]);
    // Kept, and not played: nobody asked to hear it.
    assert_eq!(strs(&desk.of("keep"), "jobId"), [format!("job-{}", id(a))]);
    assert!(desk.of("play").is_empty());
    // Asked once, however many readings of the queue go by before the library answers.
    desk.send(Event::Tick);
    assert_eq!(desk.of("keep").len(), 1);
    let kept = desk.send(Event::Kept { id: id(a) });
    assert_eq!(strs(&Desk::of_in(&kept, "away"), "reason"), ["saved"]);
    assert_eq!(desk.ids()[..9], before[1..]);
    assert_eq!(desk.ids().len(), 10);
    assert!(matches!(desk.state.notice, Some(Notice::Kept { .. })));
    // Its file is given up, to be removed when the player has no more use for it.
    assert!(desk.state.retired.contains(&format!("job-{}", id(a))));
}

#[test]
fn a_song_that_could_not_be_kept_stays_on_the_list_and_says_so() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.ready(&[a]);
    desk.send(Event::Keep { id: id(a) });
    desk.send(Event::KeepFailed { id: id(a), code: "ERR_DOWNLOAD_NOT_HERE".into() });
    assert!(!desk.item(a).keep);
    assert!(matches!(desk.state.notice, Some(Notice::KeepFailed { .. })));
}

/// A finished job for song [n] whose video, by its title, is another song.
fn wrong_job(n: usize, job_id: &str) -> Value {
    job(
        &id(n),
        "done",
        json!({
            "id": job_id, "trackId": format!("discover:{job_id}"),
            "video": { "id": format!("video-{job_id}"), "url": "", "title": format!("Artist {n} - Twilight"), "channel": format!("Artist {n}"),
                "thumbnail": null, "duration": 200, "discoveryTitle": format!("Song {n}"), "discoveryArtist": format!("Artist {n}") },
        }),
    )
}

/// Song [n] ready, from [found]: the phone answering, the queue read, the file handed over.
fn ready_with(desk: &mut Desk, n: usize, found: Value) {
    let job_id = found["id"].as_str().unwrap().to_string();
    desk.send(Event::Asked { id: id(n), job_id: job_id.clone(), hold: false });
    let mut jobs = desk.jobs_but(&id(n));
    jobs.push(found);
    desk.jobs(jobs);
    desk.send(Event::Track { id: id(n), job_id: job_id.clone(), track: Some(track(&job_id)) });
}

fn mends(desk: &Desk) -> Vec<(String, String)> {
    desk.of("mend").iter().map(|mend| (mend["id"].as_str().unwrap().into(), mend["jobId"].as_str().unwrap().into())).collect()
}

#[test]
fn a_song_whose_file_is_another_song_is_not_kept_the_file_is_let_go_and_the_song_fetched_again() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    let first_job = format!("job-{}", id(a));
    ready_with(&mut desk, a, wrong_job(a, &first_job));
    desk.done.clear();
    desk.send(Event::Keep { id: id(a) });
    assert!(desk.of("keep").is_empty());
    assert_eq!(mends(&desk), [(id(a), first_job.clone())]);
    assert!(matches!(&desk.state.notice, Some(Notice::WrongFile { id: Some(which), .. }) if *which == id(a)));
    assert!(desk.item(a).keep);
    // Asked to be let go once, however many readings of the queue go by before the phone answers.
    desk.send(Event::Tick);
    let jobs = desk.state.jobs.clone();
    desk.jobs(jobs);
    assert_eq!(desk.of("mend").len(), 1);
    assert!(desk.of("keep").is_empty());

    // Gone: the song is asked for again at once, at the front, still to be kept.
    desk.done.clear();
    desk.send(Event::Mended { id: id(a), job_id: first_job, removed: true });
    assert_eq!(desk.item(a).track, None);
    assert_eq!(desk.asks().iter().map(|ask| (ask.0.clone(), ask.1)).collect::<Vec<_>>(), [(id(a), true)]);
    assert!(desk.item(a).keep);

    // The right file this time, and it is kept.
    desk.done.clear();
    ready_with(&mut desk, a, job(&id(a), "done", json!({ "id": "job-again" })));
    assert_eq!(strs(&desk.of("keep"), "jobId"), ["job-again"]);
    assert!(desk.of("mend").is_empty());
}

#[test]
fn every_way_of_keeping_goes_through_the_same_check() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.send(Event::Keep { id: id(a) });
    desk.done.clear();
    ready_with(&mut desk, a, wrong_job(a, &format!("job-{}", id(a))));
    assert!(desk.of("keep").is_empty());
    assert_eq!(desk.of("mend").len(), 1);
}

#[test]
fn the_wrong_file_that_is_playing_is_let_go_when_the_player_has_moved_on() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    let first_job = format!("job-{}", id(a));
    ready_with(&mut desk, a, wrong_job(a, &first_job));
    let playing = format!("discover:{first_job}");
    player(&mut desk, &playing, &[&playing, "7"], true);
    desk.done.clear();
    desk.send(Event::Keep { id: id(a) });
    // Said at once, and nothing cut off: the file is not let go while it is heard.
    assert!(matches!(desk.state.notice, Some(Notice::WrongFile { .. })));
    assert!(desk.of("mend").is_empty());
    assert!(desk.of("keep").is_empty());
    player(&mut desk, "7", &[&playing, "7"], true);
    assert_eq!(desk.of("mend").len(), 1);

    // The phone would not let it go after all. Nothing is asked of it again, here or at every reading.
    desk.send(Event::Mended { id: id(a), job_id: first_job.clone(), removed: false });
    desk.send(Event::Tick);
    assert_eq!(desk.of("mend").len(), 1);
    assert_eq!(desk.item(a).job_id, Some(first_job));

    // The mending when the app comes to the front took it: read as gone, the song is asked for again.
    desk.done.clear();
    desk.now += GRACE_MS + 1;
    let jobs = desk.jobs_but(&id(a));
    desk.jobs(jobs);
    assert_eq!(desk.asks().iter().map(|ask| (ask.0.clone(), ask.1)).collect::<Vec<_>>(), [(id(a), true)]);
    assert!(desk.item(a).keep);
}

#[test]
fn a_song_whose_second_file_is_another_song_as_well_is_not_looked_for_a_third_time() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    let first_job = format!("job-{}", id(a));
    ready_with(&mut desk, a, wrong_job(a, &first_job));
    desk.send(Event::Keep { id: id(a) });
    desk.send(Event::Mended { id: id(a), job_id: first_job, removed: true });
    desk.done.clear();
    ready_with(&mut desk, a, wrong_job(a, "job-again"));
    assert!(desk.of("keep").is_empty());
    assert!(desk.of("mend").is_empty());
    assert!(!desk.item(a).keep);
    assert!(matches!(desk.state.notice, Some(Notice::KeepFailed { .. })));
}

#[test]
fn a_failed_song_is_tried_once_more_by_the_songs_kept_ready_after_a_while_and_then_not_again_that_day() {
    let mut desk = Desk::new(settings(|s| s.ready = 1));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.asked(&id(a));
    desk.done.clear();
    desk.jobs(vec![job(&id(a), "failed", json!({ "errorCode": "ERR_YOUTUBE_TIMED_OUT" }))]);
    // It keeps its place among the next few. The song after it is not fetched in its stead.
    assert!(desk.asks().is_empty());
    assert_eq!(desk.item(b).job_id, None);
    assert_eq!(wake_at(&desk.state, desk.now), Some(desk.now + RETRY_AFTER_MS));
    desk.later(RETRY_AFTER_MS);
    assert_eq!(ask_ids(&desk.asks()), [id(a)]);
    // It fails again, under a new job.
    desk.send(Event::Asked { id: id(a), job_id: "second".into(), hold: false });
    desk.jobs(vec![job(&id(a), "failed", json!({ "id": "second", "errorCode": "ERR_YOUTUBE_TIMED_OUT" }))]);
    desk.done.clear();
    desk.later(RETRY_AFTER_MS * 3);
    assert!(desk.asks().is_empty());
    desk.later(DAY);
    assert_eq!(ask_ids(&desk.asks()), [id(a)]);
}

#[test]
fn a_bad_quarter_of_an_hour_does_not_walk_the_songs_kept_ready_down_the_whole_list() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.open();
    let [a, b, c] = first(&desk, 3)[..] else { panic!() };
    let failing: Vec<Value> = [a, b, c].iter().map(|&n| job(&id(n), "failed", json!({ "errorCode": "ERR_YOUTUBE_REFUSED" }))).collect();
    for n in [a, b, c] {
        desk.asked(&id(n));
    }
    desk.done.clear();
    // YouTube refuses all three. The window is those three still, and nothing below them is touched.
    desk.jobs(failing.clone());
    desk.send(Event::Tick);
    desk.later(60_000);
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.list.iter().filter(|item| item.job_id.is_some()).count(), 3);
    // A failure that will never mend gives its place up, as a row with no recording does.
    desk.jobs(vec![failing[0].clone(), failing[1].clone(), job(&id(c), "failed", json!({ "errorCode": "ERR_YOUTUBE_UNAVAILABLE" }))]);
    assert!(desk.asks().is_empty(), "the code is read once per job");
    let mut lasting = Desk::new(settings(|s| s.ready = 1));
    lasting.open();
    let [x, y] = first(&lasting, 2)[..] else { panic!() };
    lasting.asked(&id(x));
    lasting.done.clear();
    lasting.jobs(vec![job(&id(x), "failed", json!({ "errorCode": "ERR_YOUTUBE_UNAVAILABLE" }))]);
    assert_eq!(ask_ids(&lasting.asks()), [id(y)]);
    lasting.later(DAY * 2);
    assert!(!lasting.asks().iter().any(|ask| ask.0 == id(x)));
}

#[test]
fn a_download_somebody_stopped_from_the_queue_waits_to_be_tapped_however_long_that_is() {
    let mut desk = Desk::new(settings(|s| s.ready = 1));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.asked(&id(a));
    desk.done.clear();
    desk.jobs(vec![bare(&id(a), "cancelled")]);
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some(STOPPED.into()));
    // Its place among the next few goes to the song after it: it is not coming back by itself.
    assert_eq!(ask_ids(&desk.asks()), [id(b)]);
    desk.ready(&[b]);
    desk.done.clear();
    desk.later(RETRY_AFTER_MS * 2);
    desk.later(DAY * 3);
    assert!(desk.asks().is_empty());
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some(STOPPED.into()));
    // Tapped, it is fetched.
    let tapped = desk.play(&id(a));
    assert_eq!(Desk::asks_in(&tapped).iter().map(|ask| (ask.0.clone(), ask.1)).collect::<Vec<_>>(), [(id(a), true)]);
}

#[test]
fn a_refresh_shows_the_new_list_at_once_where_nothing_is_fetched_ahead() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let old = desk.ids();
    let a = first(&desk, 1)[0];
    desk.ready(&[a]);
    let file = files(&[a]);
    player(&mut desk, &file[0], &[&file[0]], true);
    assert_eq!(Desk::of_in(&desk.send(Event::Refresh), "build"), [json!({ "kind": "build", "refresh": true })]);
    assert!(desk.state.building.is_some());
    desk.done.clear();
    let pool = desk.state.pool.as_ref().clone();
    desk.send(Event::Built { refresh: true, pool });
    assert_eq!(desk.state.staged, None);
    assert_eq!(desk.ids().len(), 10);
    assert!(desk.ids().iter().all(|other| !old.contains(other)));
    assert_eq!(desk.state.refreshed_at, desk.now);
    // A song that was heard stays away a season; one that never was, a fortnight.
    let away: std::collections::HashMap<String, String> = desk
        .of("away")
        .iter()
        .map(|effect| (effect["song"]["recordingMbid"].as_str().unwrap().into(), effect["reason"].as_str().unwrap().into()))
        .collect();
    assert_eq!(away.get(&id(a)).map(String::as_str), Some("played"));
    assert_eq!(away.get(&old[1]).map(String::as_str), Some("unplayed"));
    assert_eq!(away.len(), 10);
    // The old list's file is given up, not removed from under the player.
    assert!(desk.state.retired.contains(&format!("job-{}", id(a))));
}

fn rebuild(desk: &mut Desk) {
    let pool = desk.state.pool.as_ref().clone();
    desk.send(Event::Built { refresh: true, pool });
}
fn staged_ids(desk: &Desk) -> Vec<String> {
    desk.state.staged.as_ref().unwrap().items.iter().map(|item| item.id.clone()).collect()
}

#[test]
fn with_songs_fetched_ahead_the_new_list_waits_behind_the_old_until_its_first_few_are_ready() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    let old = desk.ids();
    desk.send(Event::Refresh);
    desk.done.clear();
    rebuild(&mut desk);
    assert_eq!(desk.ids(), old);
    let staged = staged_ids(&desk);
    assert_eq!(staged.len(), 10);
    // The new list's first two are what is fetched now.
    assert_eq!(ask_ids(&desk.asks()), staged[..2]);
    desk.ready(&[number(&staged[0])]);
    assert_eq!(desk.ids(), old);
    desk.ready(&[number(&staged[1])]);
    // Two of ten, and that is enough.
    assert_eq!(desk.ids(), staged);
    assert_eq!(desk.state.staged, None);
    assert!(matches!(desk.state.notice, Some(Notice::Refreshed { .. })));
}

#[test]
fn a_refresh_lets_go_of_the_songs_of_the_old_list_that_were_only_being_fetched_ahead() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.open();
    let [a, b, c] = first(&desk, 3)[..] else { panic!() };
    for n in [a, b, c] {
        desk.asked(&id(n));
    }
    desk.jobs(vec![bare(&id(a), "downloading"), bare(&id(b), "queued"), bare(&id(c), "queued")]);
    // One of them tapped: its download is somebody's, and stays.
    desk.play(&id(b));
    desk.done.clear();
    desk.send(Event::Refresh);
    let mut cancelled = strs(&desk.of("cancel"), "jobId");
    cancelled.sort();
    let mut expected = vec![format!("job-{}", id(a)), format!("job-{}", id(c))];
    expected.sort();
    assert_eq!(cancelled, expected);
    assert_eq!(desk.item(a).job_id, None);
    assert_eq!(desk.item(b).job_id, Some(format!("job-{}", id(b))));
    // Nothing more of the old list is asked for while the new one is being found.
    desk.done.clear();
    desk.jobs(vec![bare(&id(b), "queued")]);
    desk.later(RETRY_AFTER_MS * 2);
    assert!(desk.asks().is_empty());
}

#[test]
fn a_refresh_while_the_old_list_is_being_played_from_leaves_its_next_few_fetching() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    let [a, b, c] = first(&desk, 3)[..] else { panic!() };
    desk.ready(&[a]);
    let file = files(&[a]);
    player(&mut desk, &file[0], &[&file[0]], true);
    for n in [b, c] {
        desk.asked(&id(n));
    }
    desk.done.clear();
    desk.send(Event::Refresh);
    assert!(desk.of("cancel").is_empty());
}

#[test]
fn a_new_list_that_is_slow_to_get_ready_is_shown_anyway_after_a_few_minutes_or_when_pressed_again() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.open();
    desk.send(Event::Refresh);
    rebuild(&mut desk);
    let staged = staged_ids(&desk);
    assert_eq!(wake_at(&desk.state, desk.now), Some(desk.now + STAGE_WAIT_MS));
    desk.later(STAGE_WAIT_MS - 1);
    assert!(desk.state.staged.is_some());
    desk.later(1);
    assert_eq!(desk.ids(), staged);

    let mut pressed = Desk::new(settings(|s| s.ready = 3));
    pressed.open();
    pressed.send(Event::Refresh);
    rebuild(&mut pressed);
    let waiting = staged_ids(&pressed);
    pressed.send(Event::Refresh);
    assert_eq!(pressed.ids(), waiting);
}

#[test]
fn a_new_list_in_the_making_outlives_a_song_being_taken_off_a_song_being_kept_and_the_settings_changed() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    desk.send(Event::Refresh);
    rebuild(&mut desk);
    let staged = staged_ids(&desk);
    let gone = desk.ids()[0].clone();
    desk.send(Event::Exclude { id: gone, artist: false });
    assert_eq!(staged_ids(&desk), staged);
    // The song that took the place is not one the new list already has.
    assert!(!staged.contains(&desk.ids()[9]));
    set(&mut desk, |s| s.refresh_days = 7);
    assert_eq!(staged_ids(&desk), staged);
    set(&mut desk, |s| s.count = 20);
    assert_eq!(staged_ids(&desk)[..10], staged[..]);
    assert_eq!(staged_ids(&desk).len(), 20);
    // Nothing is fetched ahead any more, so there is nothing to wait for.
    set(&mut desk, |s| s.ready = 0);
    assert_eq!(desk.state.staged, None);
    assert_eq!(desk.ids()[..10], staged[..]);
}

#[test]
fn a_refresh_that_cannot_make_a_whole_new_list_leaves_the_old_one_and_says_why() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 14, true);
    desk.open();
    let old = desk.ids();
    desk.send(Event::Refresh);
    rebuild(&mut desk);
    assert_eq!(desk.ids(), old);
    assert_eq!(desk.problem(), Some(ProblemCode::Exhausted));
    assert_eq!(desk.state.building, None);
}

fn builds(effects: &[Effect]) -> Vec<Value> {
    Desk::of_in(effects, "build")
}

#[test]
fn the_catalogue_is_asked_by_itself_when_short_or_due_and_not_more_than_every_quarter_of_an_hour() {
    let mut desk = Desk::made(
        settings(|s| {
            s.ready = 0;
            s.refresh_days = 7;
        }),
        6,
        true,
    );
    assert_eq!(desk.state.list.len(), 6);
    // Short: asked on opening.
    assert_eq!(builds(&desk.open()).len(), 1);
    assert_eq!(desk.state.attempt_at, desk.now);
    desk.send(Event::BuildFailed { code: ProblemCode::TimedOut });
    assert_eq!(desk.problem(), Some(ProblemCode::TimedOut));
    desk.now += BUILD_EVERY_MS - 1;
    assert!(builds(&desk.open()).is_empty());
    // A quarter of an hour on it is asked again — unless what it said was that there is nothing more, which will be so tomorrow too.
    let mut later = Desk::made(settings(|s| s.ready = 0), 0, false);
    later.state = desk.state.clone();
    later.now = desk.now + 1;
    assert_eq!(builds(&later.open()).len(), 1);
    later.send(Event::Built { refresh: false, pool: Vec::new() });
    assert_eq!(later.problem(), Some(ProblemCode::Exhausted));
    later.done.clear();
    // Dismissed or not: it is the answer that is remembered, not the notice of it.
    later.send(Event::Dismiss { what: Dismissed::Problem });
    later.now += DAY - 1;
    assert!(builds(&later.open()).is_empty());
    later.now += 1;
    assert_eq!(builds(&later.open()).len(), 1);
    // The time of the last asking is part of what is written down, so closing the app does not earn another go.
    let mut reopened = Desk::made(settings(|s| s.ready = 0), 0, false);
    let mut kept = empty();
    kept.list = desk.state.list.clone();
    kept.attempt_at = desk.state.attempt_at;
    reopened.state = initial(kept, desk.state.settings.clone(), BTreeSet::new(), BTreeSet::new());
    reopened.now = desk.now;
    assert!(builds(&reopened.open()).is_empty());

    let mut due = Desk::new(settings(|s| {
        s.ready = 0;
        s.refresh_days = 7;
    }));
    due.open();
    assert!(due.of("build").is_empty());
    // Woken for the day it falls due, whatever else it is woken for on the way.
    let day = due.now + 7 * DAY;
    while let Some(wake) = wake_at(&due.state, due.now).filter(|wake| *wake < day) {
        due.later(wake - due.now);
        assert!(due.of("build").is_empty());
    }
    assert_eq!(wake_at(&due.state, due.now), Some(day));
    due.done.clear();
    due.later(day - due.now);
    assert_eq!(due.of("build"), [json!({ "kind": "build", "refresh": true })]);
}

#[test]
fn pressing_for_more_is_answered_at_once_but_not_twice_in_a_minute() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 6, true);
    desk.open();
    desk.send(Event::BuildFailed { code: ProblemCode::Unreachable });
    desk.done.clear();
    desk.now += BUILD_AGAIN_MS - 1;
    desk.send(Event::FindMore);
    assert!(desk.of("build").is_empty());
    assert_eq!(desk.problem(), Some(ProblemCode::Throttled));
    // Which is so until it is not, and is then taken down by itself.
    desk.later(1);
    assert_eq!(desk.state.problem, None);
    desk.send(Event::FindMore);
    assert_eq!(desk.of("build"), [json!({ "kind": "build", "refresh": false })]);
}

#[test]
fn with_no_connection_nothing_is_asked_of_the_catalogue_and_that_is_said_until_there_is_one() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 6, true);
    assert!(builds(&desk.open_on(OFFLINE, Vec::new())).is_empty());
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    desk.send(Event::Tick);
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    desk.send(Event::Network { network: Some(WIFI) });
    assert_eq!(desk.state.problem, None);
}

#[test]
fn a_problem_that_was_dismissed_is_gone_and_one_still_so_comes_back_when_run_into_again() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 6, true);
    desk.open_on(OFFLINE, Vec::new());
    assert!(desk.send(Event::Dismiss { what: Dismissed::Problem }).is_empty());
    assert_eq!(desk.problem(), None);
    desk.send(Event::FindMore);
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
}

#[test]
fn a_pool_that_arrives_fills_the_empty_places_at_the_end_and_a_list_made_for_the_first_time_is_dated() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 0, false);
    assert_eq!(builds(&desk.open()).len(), 1);
    desk.send(Event::BuildProgress { label: "Listening around Artist".into(), done: None, total: None });
    desk.send(Event::BuildProgress { label: "Listening around Artist".into(), done: Some(3), total: Some(12) });
    assert_eq!(desk.state.building, Some(Building { refresh: false, label: "Listening around Artist".into(), done: 3, total: Some(12) }));
    desk.send(Event::Built { refresh: false, pool: (0..40).map(song).collect() });
    assert_eq!(desk.state.list.len(), 10);
    assert_eq!(desk.state.refreshed_at, desk.now);
    assert_eq!(desk.state.building, None);
    assert_eq!(desk.state.problem, None);
}

#[test]
fn a_shorter_list_loses_its_last_rows_a_longer_one_is_filled_at_the_end_and_no_row_changes_place() {
    let mut desk = Desk::new(settings(|s| {
        s.ready = 0;
        s.count = 20;
    }));
    desk.open();
    let before = desk.ids();
    set(&mut desk, |s| s.count = 10);
    assert_eq!(desk.ids(), before[..10]);
    set(&mut desk, |s| s.count = 20);
    assert_eq!(desk.ids()[..10], before[..10]);
    assert_eq!(desk.ids().len(), 20);
}

#[test]
fn changing_what_is_fetched_ahead_stops_discovers_own_waiting_jobs_and_asks_nothing_until_they_stopped() {
    let mut desk = Desk::new(settings(|s| {
        s.ready = 3;
        s.wifi_only = false;
    }));
    desk.open_on(MOBILE, Vec::new());
    let [a, b, c] = first(&desk, 3)[..] else { panic!() };
    for n in [a, b, c] {
        desk.asked(&id(n));
    }
    desk.play(&id(a));
    desk.asked(&id(a));
    let queue = vec![bare(&id(a), "queued"), bare(&id(b), "queued"), job(&id(c), "downloading", json!({ "progress": 5 }))];
    desk.jobs(queue.clone());
    desk.done.clear();
    set(&mut desk, |s| s.ready = 5);
    // The one waiting that nobody tapped. Not the tapped one, and not the one already coming down.
    assert_eq!(strs(&desk.of("cancel"), "jobId"), [format!("job-{}", id(b))]);
    assert_eq!(desk.item(b).job_id, None);
    // And nothing asked for beside the stopping: the phone answers the two in whichever order it
    // gets to them, and a song asked for first is answered with the job that is then stopped under it.
    assert!(desk.asks().is_empty());
    // Nor on a reading that still has the job in it, made before the stop landed.
    desk.jobs(queue.clone());
    desk.send(Event::Tick);
    assert!(!desk.asks().iter().any(|ask| ask.0 == id(b)));
    assert_eq!(desk.item(b).failure, None);
    // Read as stopped, it is asked for again, under the new rule.
    desk.done.clear();
    desk.jobs(vec![queue[0].clone(), bare(&id(b), "cancelled"), queue[2].clone()]);
    assert_eq!(desk.item(b).failure, None, "not a download somebody cancelled");
    assert_eq!(desk.asks().iter().map(|ask| (ask.0.clone(), ask.1)).collect::<Vec<_>>(), [(id(b), false)]);
}

#[test]
fn a_song_tapped_while_its_old_job_is_being_stopped_is_asked_for_when_the_job_has_stopped() {
    let mut desk = Desk::new(settings(|s| s.ready = 2));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.asked(&id(a));
    desk.jobs(vec![bare(&id(a), "queued")]);
    set(&mut desk, |s| s.wifi_only = false);
    desk.done.clear();
    desk.play(&id(a));
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(id(a)));
    desk.jobs(Vec::new());
    assert_eq!(desk.asks().iter().filter(|ask| ask.0 == id(a)).map(|ask| ask.1).collect::<Vec<_>>(), [true]);
}

#[test]
fn taking_a_song_off_and_putting_it_back_does_not_ask_for_it_while_its_job_is_still_being_stopped() {
    let mut desk = Desk::new(settings(|s| s.ready = 1));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.asked(&id(a));
    let queue = vec![job(&id(a), "downloading", json!({ "progress": 20 }))];
    desk.jobs(queue.clone());
    desk.done.clear();
    desk.send(Event::Exclude { id: id(a), artist: false });
    assert_eq!(strs(&desk.of("cancel"), "jobId"), [format!("job-{}", id(a))]);
    assert!(desk.asks().is_empty());
    desk.send(Event::Undo);
    desk.jobs(queue);
    assert!(!desk.asks().iter().any(|ask| ask.0 == id(a)));
    desk.jobs(vec![bare(&id(a), "cancelled")]);
    assert_eq!(desk.asks().iter().filter(|ask| ask.0 == id(a)).count(), 1);
    assert_eq!(desk.item(a).failure, None);
}

#[test]
fn a_job_found_in_the_queue_for_a_song_on_the_list_is_taken_as_that_songs() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    let a = first(&desk, 1)[0];
    // Asked for the moment before the app was closed: the phone has the job, the list has no note of it.
    desk.open_on(WIFI, vec![bare(&id(a), "done")]);
    assert_eq!(desk.item(a).job_id, Some(format!("job-{}", id(a))));
    assert_eq!(strs(&desk.of("track"), "jobId"), [format!("job-{}", id(a))]);
    // Not a stray to be stopped and tidied away.
    assert_eq!(desk.of("cancel").len() + desk.of("clean").len(), 0);
}

#[test]
fn jobs_no_song_answers_for_are_stopped_and_their_files_removed_and_a_file_that_is_gone_says_so() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.ready(&[a]);
    let stray = "99999999-0000-0000-0000-000000000000";
    let failed = "88888888-0000-0000-0000-000000000000";
    let effects = desk.open_on(WIFI, vec![bare(&id(a), "done"), bare(stray, "downloading"), bare(failed, "failed")]);
    assert_eq!(strs(&Desk::of_in(&effects, "cancel"), "jobId"), [format!("job-{stray}")]);
    let mut cleaned: Vec<String> = serde_json::from_value(Desk::of_in(&effects, "clean")[0]["ids"].clone()).unwrap();
    cleaned.sort();
    assert_eq!(cleaned, [format!("job-{failed}"), format!("job-{stray}")]);
    desk.send(Event::Cleaned { removed: vec![format!("job-{failed}")] });
    assert_eq!(desk.state.retired, [format!("job-{stray}")]);

    desk.jobs(vec![bare(&id(a), "missing")]);
    assert_eq!(desk.item(a).track, None);
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some(FILE_MISSING.into()));
}

#[test]
fn a_file_that_was_not_where_its_job_said_is_asked_for_once_not_at_every_reading() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.play(&id(a));
    desk.asked(&id(a));
    desk.done.clear();
    desk.jobs(vec![bare(&id(a), "done")]);
    desk.jobs(vec![bare(&id(a), "done")]);
    assert_eq!(desk.of("track").len(), 1);
    desk.send(Event::Track { id: id(a), job_id: format!("job-{}", id(a)), track: None });
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some(FILE_MISSING.into()));
    desk.jobs(vec![bare(&id(a), "done")]);
    assert_eq!(desk.of("track").len(), 1);
}

#[test]
fn a_reading_of_the_queue_older_than_the_asking_does_not_lose_a_song_its_job_or_have_it_asked_twice() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.open();
    let a = first(&desk, 1)[0];
    for key in desk.ids().into_iter().take(3) {
        desk.asked(&key);
    }
    desk.play(&id(a));
    // Read before the job was made, and arriving after the answer that made it.
    desk.asked(&id(a));
    desk.done.clear();
    desk.jobs(Vec::new());
    assert_eq!(desk.item(a).job_id, Some(format!("job-{}", id(a))));
    // Still waiting, to the screen — and to the songs kept ready, which do not ask for it again as one of their own.
    assert_eq!(desk.state.live.get(&id(a)).map(|live| live.phase), Some(Phase::Waiting));
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(id(a)));
    desk.now += 60_000;
    desk.jobs(Vec::new());
    assert_eq!(desk.item(a).job_id, None);
}

#[test]
fn a_song_put_away_meanwhile_by_a_backup_restored_leaves_the_list_the_next_time_it_is_looked_over() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let before = desk.ids();
    let away: BTreeSet<String> = [before[2].clone(), song_key(&desk.state.list[4].song)].into_iter().collect();
    desk.send(Event::Maintain { network: Some(WIFI), away: std::sync::Arc::new(away), hidden: BTreeSet::new() });
    assert!(!desk.ids().contains(&before[2]) && !desk.ids().contains(&before[4]));
    assert_eq!(desk.ids().len(), 10);
}

#[test]
fn paused_nothing_is_asked_for_by_itself_and_what_is_wanted_is_still_known() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.paused(Vec::new(), true);
    let effects = desk.send(Event::Maintain { network: Some(WIFI), away: Default::default(), hidden: BTreeSet::new() });
    assert!(Desk::asks_in(&effects).is_empty());
    assert_eq!(wanted(&desk.state, desk.now).len(), 3);
    assert_eq!(Desk::asks_in(&desk.paused(Vec::new(), false)).len(), 3);
}

#[test]
fn the_song_that_is_playing_is_marked_as_heard_once() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.ready(&[a]);
    let file = files(&[a]);
    played_from(&mut desk, a, &file, false);
    assert_eq!(desk.item(a).heard_at, None);
    played_from(&mut desk, a, &file, true);
    let heard = desk.item(a);
    assert_eq!(heard.heard_at, Some(desk.now));
    desk.now += 5_000;
    played_from(&mut desk, a, &file, true);
    assert_eq!(desk.item(a), heard);
}

#[test]
fn a_refresh_that_falls_due_and_cannot_be_made_is_asked_for_once_a_day() {
    let mut desk = Desk::made(
        settings(|s| {
            s.ready = 0;
            s.refresh_days = 1;
        }),
        14,
        true,
    );
    desk.open();
    let mut made = 0;
    // Two days with the app open, looked over every quarter of an hour.
    for _ in 0..2 * 96 + 8 {
        desk.now += BUILD_EVERY_MS;
        desk.done.clear();
        desk.open();
        desk.later(0);
        if !desk.of("build").is_empty() {
            made += desk.of("build").len();
            rebuild(&mut desk);
            assert_eq!(desk.problem(), Some(ProblemCode::Exhausted));
        }
    }
    assert_eq!(made, 2);
    // Written down, so that a run with no window, a new process each time, is held to the same.
    assert!(desk.state.fruitless_at > 0);
    let mut again = Desk::made(
        settings(|s| {
            s.ready = 0;
            s.refresh_days = 1;
        }),
        0,
        false,
    );
    let mut kept = empty();
    kept.list = desk.state.list.clone();
    kept.pool = desk.state.pool.as_ref().clone();
    kept.refreshed_at = desk.state.refreshed_at;
    kept.attempt_at = desk.state.attempt_at;
    kept.fruitless_at = desk.state.fruitless_at;
    again.state = initial(kept, desk.state.settings.clone(), BTreeSet::new(), BTreeSet::new());
    again.now = desk.now + BUILD_EVERY_MS;
    assert!(builds(&again.open()).is_empty());
    // Pressed by hand it is asked whenever.
    assert_eq!(builds(&again.send(Event::Refresh)).len(), 1);
}

#[test]
fn pressing_refresh_with_no_connection_says_so_until_a_reading_says_otherwise() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    // Connected when the app came to the front, which is what is known.
    desk.open();
    desk.send(Event::Refresh);
    desk.send(Event::BuildFailed { code: ProblemCode::Offline });
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    assert_eq!(desk.state.building, None);
    // It stands through whatever else happens.
    desk.send(Event::Tick);
    desk.jobs(Vec::new());
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    // Pressed again, the answer is immediate and the same, and the connection is looked at again now.
    desk.now += BUILD_AGAIN_MS;
    let pressed = desk.send(Event::Refresh);
    assert!(builds(&pressed).is_empty());
    assert_eq!(Desk::of_in(&pressed, "network").len(), 1);
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    desk.send(Event::Network { network: Some(OFFLINE) });
    assert_eq!(desk.problem(), Some(ProblemCode::Offline));
    desk.send(Event::Network { network: Some(WIFI) });
    assert_eq!(desk.problem(), None);
}

#[test]
fn the_connection_is_looked_at_again_at_a_time_that_is_kept_however_much_else_is_going_on() {
    let mut desk = Desk::new(settings(|s| s.ready = 3));
    desk.open_on(MOBILE, Vec::new());
    assert_eq!(desk.state.held, Some(Held::Wifi));
    let at = desk.state.network_at.unwrap();
    assert_eq!(at, desk.now + 30_000);
    // A reading of the queue every second, as while something else downloads. The time does not move.
    for second in 1..30 {
        desk.now += 1_000;
        desk.jobs(vec![job("77777777-0000-0000-0000-000000000000", "downloading", json!({ "progress": second }))]);
        assert_eq!(desk.state.network_at, Some(at));
        assert_eq!(wake_at(&desk.state, desk.now), Some(at));
    }
    desk.done.clear();
    desk.later(1_000);
    assert_eq!(desk.of("network").len(), 1);
    assert_eq!(desk.state.network_at, Some(desk.now + 30_000));
    // With nothing waiting on the connection it is not looked at.
    desk.send(Event::Network { network: Some(WIFI) });
    assert_eq!(desk.state.network_at, None);
}

#[test]
fn a_song_being_kept_goes_with_the_new_list_when_the_old_one_is_replaced() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    // One still coming down with keep pressed, one whose copy into the library is under way.
    desk.send(Event::Keep { id: id(a) });
    desk.asked(&id(a));
    desk.ready(&[b]);
    desk.send(Event::Keep { id: id(b) });
    assert!(desk.state.keeping.contains(&id(b)));
    desk.jobs(vec![job(&id(a), "downloading", json!({ "progress": 50 })), bare(&id(b), "done")]);
    desk.done.clear();
    desk.send(Event::Refresh);
    rebuild(&mut desk);
    // The new list, and the two at the end of it: not stopped, not given up, not put away as never played.
    assert_eq!(desk.ids()[10..], [id(a), id(b)]);
    assert!(desk.of("cancel").is_empty());
    assert!(!desk.state.retired.contains(&format!("job-{}", id(a))));
    assert!(!desk.of("away").iter().any(|effect| effect["song"]["recordingMbid"] == id(a) || effect["song"]["recordingMbid"] == id(b)));
    // Each leaves when it is in the library, as saved.
    assert_eq!(strs(&Desk::of_in(&desk.send(Event::Kept { id: id(b) }), "away"), "reason"), ["saved"]);
    desk.done.clear();
    desk.ready(&[a]);
    assert_eq!(strs(&desk.of("keep"), "id"), [id(a)]);
    desk.send(Event::Kept { id: id(a) });
    assert_eq!(desk.ids().len(), 10);
}

#[test]
fn a_shorter_list_does_not_drop_a_song_that_is_being_kept() {
    let mut desk = Desk::new(settings(|s| {
        s.ready = 0;
        s.count = 20;
    }));
    desk.open();
    let last = desk.state.list[19].clone();
    desk.send(Event::Keep { id: last.id.clone() });
    desk.done.clear();
    set(&mut desk, |s| s.count = 10);
    assert_eq!(desk.ids().len(), 11);
    assert_eq!(desk.ids()[10], last.id);
    assert!(desk.of("cancel").is_empty());
}

#[test]
fn a_song_on_the_screen_whose_video_is_not_a_song_stays_failed_and_is_never_fetched_behind_anybodys_back() {
    let mut desk = Desk::new(settings(|s| s.ready = 1));
    desk.open();
    let before = desk.ids();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.asked(&id(a));
    desk.done.clear();
    // What the phone says of a live stream or a two-hour video, found out only when it came to be fetched.
    desk.jobs(vec![job(&id(a), "failed", json!({ "errorCode": "ERR_YOUTUBE_NOT_A_SONG" }))]);
    assert!(desk.of("away").is_empty());
    assert_eq!(desk.ids(), before);
    assert_eq!(desk.item(a).failure.map(|failure| failure.code), Some("ERR_YOUTUBE_NOT_A_SONG".into()));
    // Its place among the songs kept ready goes to the next, and it waits to be tapped or taken off.
    assert_eq!(ask_ids(&desk.asks()), [id(b)]);
    desk.later(DAY * 2);
    assert!(!desk.asks().iter().any(|ask| ask.0 == id(a)));
}

// ---- Songs looked for ahead, and held — and shown only once they are found. ----

/// A desk on which nothing is taken as confirmed: the list is chosen and nobody can see any of
/// it, and the songs asked to be looked for are the test's to answer.
fn seeking(settings: DiscoverSettings, songs: usize) -> Desk {
    let mut desk = Desk::made(settings, songs, false);
    desk.ahead = true;
    desk.send(Event::Tick);
    desk.state.refreshed_at = desk.now;
    desk.state.attempt_at = desk.now - DAY;
    desk.state.building = None;
    desk.done.clear();
    desk
}
fn held_job(key: &str, status: &str, more: Value) -> Value {
    job(key, status, with(json!({ "hold": true, "automatic": true }), more))
}
fn held(key: &str, status: &str) -> Value {
    held_job(key, status, json!({}))
}
fn to_find(key: &str, status: &str) -> Value {
    held_job(key, status, json!({ "video": TO_FIND() }))
}
fn failing(key: &str, code: &str) -> Value {
    held_job(key, "failed", json!({ "errorCode": code, "video": TO_FIND() }))
}
/// The phone answers an asking-ahead with a job, which then waits to be looked for.
fn answer(desk: &mut Desk, keys: &[String]) {
    for key in keys {
        desk.send(Event::Asked { id: key.clone(), job_id: format!("job-{key}"), hold: true });
    }
}
/// What is on the screen: the confirmed songs, in their order.
fn seen(desk: &Desk) -> Vec<String> {
    seen_of(&desk.state.list).into_iter().map(|item| item.id).collect()
}
/// The phone finds every song it has been asked to look for, until there is nothing more to ask. Answers the jobs as it leaves them.
fn find_all(desk: &mut Desk, mut jobs: Vec<Value>) -> Vec<Value> {
    let mut round = 0;
    while round < 50 && !desk.state.seeking.is_empty() {
        let keys: Vec<String> = desk.state.seeking.iter().cloned().collect();
        answer(desk, &keys);
        jobs.retain(|other| !keys.iter().any(|key| other["discoverKey"] == *key));
        jobs.extend(keys.iter().map(|key| held(key, "found")));
        desk.jobs(jobs.clone());
        round += 1;
    }
    jobs
}
fn ask_failed(desk: &mut Desk, key: &str) {
    desk.send(Event::AskFailed { id: key.to_string(), code: "ERR_TEST".into(), detail: None, hold: true });
}
fn fail_every_seeking(desk: &mut Desk) {
    while let Some(key) = desk.state.seeking.iter().next().cloned() {
        ask_failed(desk, &key);
    }
}

#[test]
fn a_new_list_shows_nothing_until_a_song_is_found_and_then_the_songs_one_by_one_in_order() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    let effects = desk.open();
    let ids = desk.ids();
    assert_eq!(ids.len(), 10);
    // Chosen, and nobody can see any of it. The first three are being looked for.
    assert!(seen(&desk).is_empty());
    assert_eq!(Desk::seeks_in(&effects), ids[..3].iter().map(|key| (key.clone(), false, false)).collect::<Vec<_>>());
    assert!(desk.asks().is_empty());
    answer(&mut desk, &ids[..3]);
    desk.jobs(ids[..3].iter().map(|key| to_find(key, "queued")).collect());
    assert!(seen(&desk).is_empty());
    // Waiting and being looked for are nothing to see either, and nothing is said of them.
    desk.jobs(vec![to_find(&ids[0], "finding"), to_find(&ids[1], "queued"), to_find(&ids[2], "queued")]);
    assert!(seen(&desk).is_empty());
    assert!(desk.state.live.is_empty());
    // Found: the first row. And the fourth song is asked for, so that three are always under way.
    desk.done.clear();
    desk.jobs(vec![held(&ids[0], "found"), to_find(&ids[1], "queued"), to_find(&ids[2], "queued")]);
    assert_eq!(seen(&desk), ids[..1]);
    assert_eq!(ask_ids(&desk.seeks()), ids[3..4]);
    desk.jobs(vec![held(&ids[0], "found"), held(&ids[1], "found"), to_find(&ids[2], "queued")]);
    assert_eq!(seen(&desk), ids[..2]);
    // To the end of the list, and no further: every song found is every song shown, in the order it was chosen in.
    find_all(&mut desk, ids[..3].iter().map(|key| held(key, "found")).collect());
    assert_eq!(seen(&desk), ids);
    assert_eq!(desk.ids(), ids);
    desk.done.clear();
    desk.later(DAY * 3);
    assert!(desk.seeks().is_empty());
}

#[test]
fn a_song_with_no_recording_is_never_seen_it_gives_its_place_up_unseen() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let before = desk.ids();
    answer(&mut desk, &before[..3]);
    desk.done.clear();
    desk.jobs(vec![failing(&before[0], "ERR_DOWNLOAD_NO_MATCH"), held(&before[1], "found"), to_find(&before[2], "queued")]);
    // Gone in the same breath, with nothing said, and never on the screen. Another is chosen in its stead, at the end, unseen.
    let away: Vec<(String, String)> = desk
        .of("away")
        .iter()
        .map(|effect| (effect["song"]["recordingMbid"].as_str().unwrap().into(), effect["reason"].as_str().unwrap().into()))
        .collect();
    assert_eq!(away, [(before[0].clone(), "unmatched".to_string())]);
    assert!(!desk.ids().contains(&before[0]));
    assert_eq!(desk.ids().len(), 10);
    let newcomer = desk.ids().into_iter().find(|key| !before.contains(key)).unwrap();
    assert_eq!(seen(&desk), before[1..2]);
    assert_eq!(desk.state.notice, None);
    // And it is looked for in its turn, after the songs that were chosen before it.
    find_all(&mut desk, vec![held(&before[1], "found"), held(&before[2], "found")]);
    let mut expected = before[1..].to_vec();
    expected.push(newcomer.clone());
    assert_eq!(seen(&desk), expected);
    assert!(desk.seeks().iter().any(|ask| ask.0 == newcomer));
}

#[test]
fn a_row_never_appears_above_rows_already_on_the_screen() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let ids = desk.ids();
    answer(&mut desk, &ids[..3]);
    // The first could not be looked for just now; the second and third are found.
    desk.jobs(vec![failing(&ids[0], "ERR_YOUTUBE_NETWORK"), held(&ids[1], "found"), held(&ids[2], "found")]);
    assert_eq!(seen(&desk), ids[1..3]);
    let shown_before = seen(&desk);
    let jobs = find_all(&mut desk, vec![held(&ids[1], "found"), held(&ids[2], "found")]);
    assert_eq!(seen(&desk), ids[1..]);
    // A day on it is looked for again and found. Everything that was on the screen is where it was; it is the last row.
    desk.later(DAY);
    find_all(&mut desk, jobs);
    let mut expected = ids[1..].to_vec();
    expected.push(ids[0].clone());
    assert_eq!(seen(&desk), expected);
    assert_eq!(seen(&desk)[..2], shown_before[..]);
}

#[test]
fn a_search_that_came_to_nothing_for_a_passing_reason_leaves_the_song_unseen_until_tomorrow() {
    let mut desk = seeking(settings(|s| s.ready = 0), 10);
    desk.open();
    let ids = desk.ids();
    answer(&mut desk, &ids[..1]);
    desk.jobs(vec![failing(&ids[0], "ERR_YOUTUBE_NETWORK")]);
    let row = desk.row(&ids[0]);
    assert_eq!(row.failure, None);
    assert_eq!(row.job_id, None);
    assert!(!row.seen);
    assert_eq!(row.sought_at, Some(desk.now));
    // The phone could not be asked at all for another: the same. And so for the rest, so that nothing is left under way.
    fail_every_seeking(&mut desk);
    assert!(seen(&desk).is_empty());
    assert!(desk.state.list.iter().all(|item| !confirmable(&desk.state, item, desk.now)));
    desk.done.clear();
    desk.later(DAY - 1);
    assert!(desk.seeks().is_empty());
    // Asked for by hand, they are looked for again now, and the catalogue is not troubled for songs it has already given.
    let pressed = desk.send(Event::FindMore);
    assert_eq!(ask_ids(&Desk::seeks_in(&pressed)), ids[..3]);
    assert!(builds(&pressed).is_empty());
    // Left alone they would have been looked for again when the day was up.
    let mut left = seeking(settings(|s| s.ready = 0), 10);
    left.open();
    fail_every_seeking(&mut left);
    left.done.clear();
    left.later(DAY);
    assert_eq!(left.seeks().len(), 3);
}

#[test]
fn a_job_left_by_an_older_version_that_fails_while_still_being_looked_for_is_forgotten_the_same_way() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let ids = desk.ids();
    fail_every_seeking(&mut desk);
    // One of Discover's own from before songs were held: looked for and fetched in one job.
    desk.jobs(vec![job(&ids[0], "queued", json!({ "automatic": true, "video": TO_FIND() }))]);
    assert!(seen(&desk).is_empty());
    assert!(desk.state.live.is_empty());
    desk.jobs(vec![job(&ids[0], "failed", json!({ "errorCode": "ERR_YOUTUBE_TIMED_OUT", "video": TO_FIND() }))]);
    let row = desk.row(&ids[0]);
    assert_eq!(row.failure, None);
    assert!(!row.seen);
    // And one that got as far as having a video is a song that can be shown, whatever became of the fetching.
    desk.jobs(vec![job(&ids[1], "queued", json!({ "automatic": true }))]);
    assert_eq!(seen(&desk), ids[1..2]);
    desk.jobs(vec![job(&ids[1], "failed", json!({ "errorCode": "ERR_YOUTUBE_NETWORK" }))]);
    assert_eq!(seen(&desk), ids[1..2]);
    assert_eq!(desk.state.list[0].failure.as_ref().map(|failure| failure.code.as_str()), Some("ERR_YOUTUBE_NETWORK"));
}

#[test]
fn a_tap_on_a_song_goes_straight_to_fetching_its_video_was_found_before_it_was_ever_shown() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let jobs = find_all(&mut desk, Vec::new());
    let a = seen(&desk)[0].clone();
    desk.done.clear();
    desk.play(&a);
    // The same asking as any tap: the phone lets the held job go, to the front. Nothing is looked for.
    let asked: Vec<(String, bool, bool)> = desk
        .done
        .iter()
        .filter_map(|effect| match effect {
            Effect::Ask { id, front, hold, .. } => Some((id.clone(), *front, *hold)),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [(a.clone(), true, false)]);
    assert_eq!(desk.state.list[0].ahead, None);
    assert_eq!(desk.state.live.get(&a).map(|live| live.phase), Some(Phase::Waiting));
    desk.asked(&a);
    let mut queue = vec![job(&a, "downloading", json!({ "progress": 10 }))];
    queue.extend(jobs.into_iter().filter(|other| other["discoverKey"] != a));
    desk.jobs(queue);
    assert_eq!(desk.state.live.get(&a), Some(&Live { phase: Phase::Fetching, waiting_for: None, stage: Some(Stage::Downloading), progress: Some(10.), pending: None }));
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(a));
}

#[test]
fn nothing_reaches_a_song_that_is_not_on_the_screen() {
    let mut desk = seeking(settings(|s| s.ready = 2), 60);
    desk.open();
    let ids = desk.ids();
    // With songs to keep ready and none confirmed, nothing is fetched: there is nothing shown to fetch.
    assert!(desk.asks().is_empty());
    assert!(wanted(&desk.state, desk.now).is_empty());
    for event in [Event::Play { id: ids[5].clone() }, Event::Keep { id: ids[5].clone() }, Event::Exclude { id: ids[5].clone(), artist: false }] {
        let state = desk.state.clone();
        assert!(desk.send(event).is_empty());
        assert_eq!(desk.state, state);
    }
    // The first and third are found; the second could not be looked for today.
    answer(&mut desk, &ids[..3]);
    desk.done.clear();
    desk.jobs(vec![held(&ids[0], "found"), failing(&ids[1], "ERR_YOUTUBE_NETWORK"), held(&ids[2], "found")]);
    assert_eq!(seen(&desk), [ids[0].clone(), ids[2].clone()]);
    // The songs kept ready are the first two on the screen, and they only have to be let go: found already.
    let asked: Vec<(String, bool, bool)> = desk
        .done
        .iter()
        .filter_map(|effect| match effect {
            Effect::Ask { id, front, hold: false, .. } => Some((id.clone(), *front, false)),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [(ids[0].clone(), false, false), (ids[2].clone(), false, false)]);
    for key in [&ids[0], &ids[2]] {
        desk.asked(key);
        desk.send(Event::Track { id: key.clone(), job_id: format!("job-{key}"), track: Some(track(&format!("job-{key}"))) });
    }
    desk.done.clear();
    // Played through, it goes from the first to the third. The second is not there to go to.
    desk.play(&ids[0]);
    assert_eq!(play_ids(&desk.of("play")[0]), [format!("discover:job-{}", ids[0]), format!("discover:job-{}", ids[2])]);
    assert!(!desk.asks().iter().any(|ask| ask.0 == ids[1]));
}

#[test]
fn a_song_that_leaves_the_list_has_its_held_search_stopped() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let ids = desk.ids();
    answer(&mut desk, &ids[..3]);
    desk.jobs(vec![held(&ids[0], "found"), to_find(&ids[1], "queued"), to_find(&ids[2], "finding")]);
    desk.done.clear();
    desk.send(Event::Exclude { id: ids[0].clone(), artist: false });
    assert_eq!(strs(&desk.of("cancel"), "jobId"), [format!("job-{}", ids[0])]);
    assert!(desk.state.retired.contains(&format!("job-{}", ids[0])));
}

#[test]
fn on_mobile_data_the_songs_kept_ready_wait_for_wifi_and_the_looking_goes_on() {
    let mut desk = seeking(
        settings(|s| {
            s.ready = 2;
            s.wifi_only = true;
        }),
        60,
    );
    let effects = desk.open_on(MOBILE, Vec::new());
    assert_eq!(
        Desk::seeks_in(&effects).iter().map(|ask| (ask.0.clone(), ask.2)).collect::<Vec<_>>(),
        desk.ids()[..3].iter().map(|key| (key.clone(), false)).collect::<Vec<_>>()
    );
    find_all(&mut desk, Vec::new());
    // Every song is on the screen; the two that would be kept ready are held for Wi-Fi, and a tap fetches on what there is.
    assert_eq!(seen(&desk).len(), 10);
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.held, Some(Held::Wifi));
    let mut offline = seeking(settings(|s| s.ready = 2), 60);
    assert!(Desk::seeks_in(&offline.open_on(OFFLINE, Vec::new())).is_empty());
    let mut paused = seeking(settings(|s| s.ready = 0), 60);
    paused.paused(Vec::new(), true);
    let effects = paused.send(Event::Maintain { network: Some(WIFI), away: Default::default(), hidden: BTreeSet::new() });
    assert!(Desk::seeks_in(&effects).is_empty());
}

#[test]
fn with_no_connection_the_songs_already_on_the_screen_stay_and_the_rest_wait_unseen() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let ids = desk.ids();
    answer(&mut desk, &ids[..3]);
    let jobs: Vec<Value> = ids[..3].iter().map(|key| held(key, "found")).collect();
    desk.jobs(jobs.clone());
    assert_eq!(seen(&desk), ids[..3]);
    // Three more were asked for as those came in. The connection goes before they are looked for.
    let pending: Vec<String> = desk.state.seeking.iter().cloned().collect();
    answer(&mut desk, &pending);
    desk.send(Event::Network { network: Some(OFFLINE) });
    let mut queue = jobs.clone();
    queue.extend(pending.iter().map(|key| failing(key, "ERR_YOUTUBE_NETWORK")));
    desk.jobs(queue);
    desk.done.clear();
    desk.later(60_000);
    assert_eq!(seen(&desk), ids[..3]);
    assert!(desk.seeks().is_empty());
    assert_eq!(desk.ids().len(), 10);
    // Back: the songs that had not been looked for yet are, at once. The ones that failed for want of it wait for tomorrow —
    let back = desk.send(Event::Network { network: Some(WIFI) });
    assert_eq!(Desk::seeks_in(&back).len(), 3);
    assert!(Desk::seeks_in(&back).iter().all(|ask| !pending.contains(&ask.0)));
    // — or for somebody to ask, which forgets that they failed.
    desk.send(Event::FindMore);
    assert!(desk.state.list.iter().all(|item| item.sought_at.is_none()));
}

#[test]
fn a_list_kept_by_a_version_from_before_songs_were_confirmed_keeps_what_is_ready_or_found() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 0, false);
    desk.ahead = true;
    let songs: Vec<Song> = (0..6).map(song).collect();
    let mut stored: Vec<Item> = songs.iter().map(|one| serde_json::from_value(json!({ "id": one.recording_mbid, "song": one, "addedAt": 1 })).unwrap()).collect();
    let job_of = |item: &Item| format!("job-{}", item.id);
    stored[1].job_id = Some(job_of(&stored[1]));
    stored[1].track = Some(track(&job_of(&stored[1])));
    stored[3].job_id = Some(job_of(&stored[3]));
    stored[3].ahead = Some(Ahead::Found);
    stored[4].job_id = Some(job_of(&stored[4]));
    stored[4].failure = Some(ItemFailure { code: "ERR_YOUTUBE_NETWORK".into(), detail: None, at: 1, job: Some(job_of(&stored[4])) });
    let mut kept = empty();
    kept.list = stored.clone();
    kept.pool = songs;
    kept.refreshed_at = desk.now;
    kept.attempt_at = desk.now;
    desk.state = initial(kept, settings(|s| {
        s.count = 6;
        s.ready = 0;
    }), BTreeSet::new(), BTreeSet::new());
    let queue = vec![bare(&stored[1].id, "done"), held(&stored[3].id, "found"), job(&stored[4].id, "failed", json!({ "errorCode": "ERR_YOUTUBE_NETWORK" }))];
    let effects = desk.open_on(WIFI, queue.clone());
    // The three the phone can vouch for are on the screen, in the order they were in. Nothing has been taken off the list.
    assert_eq!(seen(&desk), [stored[1].id.clone(), stored[3].id.clone(), stored[4].id.clone()]);
    assert_eq!(desk.ids().len(), 6);
    assert!(desk.of("away").is_empty());
    // The other three are looked for, in their order, and join below as each is found.
    assert_eq!(ask_ids(&Desk::seeks_in(&effects)), [stored[0].id.clone(), stored[2].id.clone(), stored[5].id.clone()]);
    find_all(&mut desk, queue);
    assert_eq!(seen(&desk), [1, 3, 4, 0, 2, 5].map(|at| stored[at].id.clone()));
}

#[test]
fn a_song_with_a_job_of_any_kind_is_not_looked_for_ahead() {
    let mut desk = Desk::made(settings(|s| s.ready = 0), 10, true);
    desk.open();
    let ids = desk.ids();
    desk.ready(&[number(&ids[0])]);
    desk.play(&ids[1]);
    desk.asked(&ids[2]);
    desk.jobs(vec![bare(&ids[0], "done"), job(&ids[2], "failed", json!({ "errorCode": "ERR_YOUTUBE_TIMED_OUT" }))]);
    desk.ahead = true;
    desk.done.clear();
    desk.later(DAY * 2);
    assert!(desk.seeks().is_empty());
}

// ---- A new list, and when it is worth showing. ----

#[test]
fn a_refresh_keeps_the_old_list_up_until_the_new_one_has_confirmed_songs() {
    let mut desk = seeking(settings(|s| s.ready = 0), 60);
    desk.open();
    let jobs = find_all(&mut desk, Vec::new());
    let old = seen(&desk);
    assert_eq!(old.len(), 10);
    desk.send(Event::Refresh);
    desk.done.clear();
    rebuild(&mut desk);
    let chosen = staged_ids(&desk);
    // Chosen is not confirmed. Nothing is fetched ahead, and still the old list stays: there is nothing to show in its place.
    assert_eq!(seen(&desk), old);
    assert_eq!(staged_progress(&desk.state), Some(StagedProgress { ready: 0, target: 5 }));
    assert_eq!(ask_ids(&desk.seeks()), chosen[..3]);
    // Pressed again with nothing confirmed, it is not shown either; nor when the wait is up.
    desk.send(Event::Refresh);
    desk.later(STAGE_WAIT_MS + 1);
    assert_eq!(seen(&desk), old);
    assert!(desk.state.staged.is_some());
    // Four confirmed is not five.
    answer(&mut desk, &chosen[..3]);
    let mut queue = jobs.clone();
    queue.extend(chosen[..3].iter().map(|key| held(key, "found")));
    desk.state.staged.as_mut().unwrap().since = desk.now;
    desk.jobs(queue.clone());
    answer(&mut desk, &chosen[3..4]);
    queue.push(held(&chosen[3], "found"));
    desk.jobs(queue.clone());
    assert_eq!(staged_progress(&desk.state), Some(StagedProgress { ready: 4, target: 5 }));
    assert_eq!(seen(&desk), old);
    // The fifth: the new list, as far as it is confirmed, and the rest of it filling in below.
    answer(&mut desk, &chosen[4..5]);
    desk.done.clear();
    queue.push(held(&chosen[4], "found"));
    desk.jobs(queue);
    assert_eq!(desk.state.staged, None);
    assert_eq!(seen(&desk), chosen[..5]);
    assert_eq!(desk.ids().len(), 10);
    // The old songs are put away as never played; the old list's held jobs are stopped.
    assert_eq!(desk.of("away").iter().filter(|effect| effect["reason"] == "unplayed").count(), 10);
    assert_eq!(desk.of("cancel").len(), 10);
}

#[test]
fn a_new_list_that_is_slow_to_confirm_is_shown_after_the_wait_and_one_pressed_for_again_at_once() {
    let mut waited = seeking(settings(|s| s.ready = 0), 60);
    waited.open();
    find_all(&mut waited, Vec::new());
    waited.send(Event::Refresh);
    rebuild(&mut waited);
    let chosen = staged_ids(&waited);
    answer(&mut waited, &chosen[..1]);
    let mut jobs = waited.state.jobs.clone();
    jobs.push(held(&chosen[0], "found"));
    waited.jobs(jobs);
    assert!(waited.state.staged.is_some());
    waited.later(STAGE_WAIT_MS);
    assert_eq!(waited.state.staged, None);
    assert_eq!(seen(&waited), chosen[..1]);

    let mut pressed = seeking(settings(|s| s.ready = 0), 60);
    pressed.open();
    find_all(&mut pressed, Vec::new());
    pressed.send(Event::Refresh);
    rebuild(&mut pressed);
    let other = staged_ids(&pressed);
    answer(&mut pressed, &other[..1]);
    let mut jobs = pressed.state.jobs.clone();
    jobs.push(held(&other[0], "found"));
    pressed.jobs(jobs);
    pressed.send(Event::Refresh);
    assert_eq!(seen(&pressed), other[..1]);
}

#[test]
fn with_songs_kept_ready_the_new_list_is_worth_showing_when_the_first_confirmed_have_their_files() {
    let mut desk = seeking(settings(|s| s.ready = 2), 60);
    desk.open();
    let mut jobs = find_all(&mut desk, Vec::new());
    let old = seen(&desk);
    desk.send(Event::Refresh);
    desk.done.clear();
    rebuild(&mut desk);
    let chosen = staged_ids(&desk);
    assert_eq!(staged_progress(&desk.state), Some(StagedProgress { ready: 0, target: 2 }));
    // Looked for first. Found, the first two are what is kept ready, and are fetched.
    answer(&mut desk, &chosen[..3]);
    jobs.extend(chosen[..3].iter().map(|key| held(key, "found")));
    desk.done.clear();
    desk.jobs(jobs);
    assert_eq!(ask_ids(&desk.asks()), chosen[..2]);
    assert_eq!(seen(&desk), old);
    for key in &chosen[..2] {
        desk.asked(key);
        desk.send(Event::Track { id: key.clone(), job_id: format!("job-{key}"), track: Some(track(&format!("job-{key}"))) });
    }
    assert_eq!(desk.state.staged, None);
    assert_eq!(seen(&desk)[..3], chosen[..3]);
}

#[test]
fn a_new_list_of_which_nothing_can_be_confirmed_is_given_up_the_old_one_stays_and_why_is_said() {
    let mut desk = seeking(settings(|s| s.ready = 0), 12);
    desk.open();
    find_all(&mut desk, Vec::new());
    let old = seen(&desk);
    desk.send(Event::Refresh);
    // Two songs are all the pool has beyond the list, and the list was two long when it was asked.
    desk.state.list.truncate(2);
    desk.state.settings.count = 2;
    let pool: Vec<Song> = desk.state.pool.iter().filter(|one| !old[2..].contains(&one.recording_mbid)).cloned().collect();
    desk.send(Event::Built { refresh: true, pool });
    let chosen = staged_ids(&desk);
    assert_eq!(chosen.len(), 2);
    answer(&mut desk, &chosen);
    let mut jobs = desk.state.jobs.clone();
    jobs.extend(chosen.iter().map(|key| failing(key, "ERR_DOWNLOAD_NO_MATCH")));
    desk.jobs(jobs);
    // Neither has a recording. There is no new list, and the old one is what is on the screen.
    assert_eq!(desk.state.staged, None);
    assert_eq!(seen(&desk), old[..2]);
    assert_eq!(desk.problem(), Some(ProblemCode::Exhausted));
}

#[test]
fn the_phone_saying_a_song_is_stored_starts_it_and_the_queue_catching_up_changes_nothing() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.play(&a);
    desk.asked(&a);
    desk.jobs(vec![job(&a, "downloading", json!({ "progress": 90 }))]);
    desk.done.clear();
    // Ahead of the queue's own record of it: the last reading still says it is coming down.
    desk.send(Event::Track { id: a.clone(), job_id: format!("job-{a}"), track: Some(track(&format!("job-{a}"))) });
    assert_eq!(play_ids(&desk.of("play")[0]), [format!("discover:job-{a}")]);
    assert!(!desk.state.live.contains_key(&a));
    // The readings that follow say "saving" and then "done". Neither puts the row back to fetching, or asks for the file again.
    desk.jobs(vec![job(&a, "saving", json!({ "progress": 100 }))]);
    assert!(!desk.state.live.contains_key(&a));
    desk.jobs(vec![bare(&a, "done")]);
    assert!(desk.of("track").is_empty());
    assert_eq!(desk.of("play").len(), 1);
}

#[test]
fn a_sleeve_that_came_after_its_song_has_the_track_read_once_more_and_once_only() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.ready(&[number(&a)]);
    desk.done.clear();
    let sleeve = "file:///data/album-artwork/abc.jpg";
    desk.jobs(vec![job(&a, "done", json!({ "artworkUri": sleeve }))]);
    assert_eq!(strs(&desk.of("track"), "jobId"), [format!("job-{a}")]);
    // Read, and it has it.
    let mut with_sleeve = track(&format!("job-{a}"));
    with_sleeve.artwork_uri = Some(Some(sleeve.into()));
    desk.send(Event::Track { id: a.clone(), job_id: format!("job-{a}"), track: Some(with_sleeve) });
    assert_eq!(desk.state.list[0].track.as_ref().and_then(Track::artwork), Some(sleeve));
    desk.jobs(vec![job(&a, "done", json!({ "artworkUri": sleeve, "progress": 100 }))]);
    assert_eq!(desk.of("track").len(), 1);
}

// ---- Thirty seconds of a song, while it is fetched. ----

fn previews(effects: &[Effect]) -> Vec<String> {
    strs(&Desk::of_in(effects, "preview"), "id")
}
fn stops(effects: &[Effect]) -> usize {
    Desk::of_in(effects, "stopPreview").len()
}
fn previewed(desk: &mut Desk, key: &str, state: PreviewState) -> Vec<Effect> {
    desk.send(Event::Previewed { id: key.to_string(), state })
}

#[test]
fn a_tap_on_a_song_not_ready_asks_for_its_preview_and_the_song_takes_over_from_its_start_when_in() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    let tapped = desk.play(&a);
    assert_eq!(Desk::asks_in(&tapped).iter().map(|ask| (ask.0.clone(), ask.1)).collect::<Vec<_>>(), [(a.clone(), true)]);
    assert_eq!(previews(&tapped), [a.clone()]);
    assert_eq!(desk.state.preview, Some(Preview { id: a.clone(), phase: PreviewPhase::Finding }));
    previewed(&mut desk, &a, PreviewState::Playing);
    assert_eq!(desk.state.preview, Some(Preview { id: a.clone(), phase: PreviewPhase::Playing }));
    desk.asked(&a);
    desk.jobs(vec![job(&a, "downloading", json!({ "progress": 40 }))]);
    assert_eq!(desk.state.preview.as_ref().map(|preview| preview.phase), Some(PreviewPhase::Playing));
    desk.done.clear();
    // The file is in. The preview is stopped and then the song is started, in that order, and from the song's beginning.
    desk.send(Event::Track { id: a.clone(), job_id: format!("job-{a}"), track: Some(track(&format!("job-{a}"))) });
    let kinds: Vec<String> = desk.done.iter().map(kind).filter(|kind| kind == "stopPreview" || kind == "play").collect();
    assert_eq!(kinds, ["stopPreview", "play"]);
    assert_eq!(desk.state.preview, None);
    assert_eq!(play_ids(&desk.of("play")[0]), [format!("discover:job-{a}")]);
}

#[test]
fn a_ready_song_is_played_and_never_previewed_and_with_previews_off_nothing_is() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let ids = desk.ids();
    desk.ready(&[number(&ids[0])]);
    desk.done.clear();
    desk.play(&ids[0]);
    assert!(previews(&desk.done).is_empty());
    let mut off = Desk::new(settings(|s| {
        s.ready = 0;
        s.preview = Some(false);
    }));
    off.open();
    let first = off.ids()[0].clone();
    assert!(previews(&off.play(&first)).is_empty());
    assert_eq!(off.state.preview, None);
    // And nothing is tried with no connection to play it from.
    let mut offline = Desk::new(settings(|s| s.ready = 0));
    offline.open_on(OFFLINE, Vec::new());
    let first = offline.ids()[0].clone();
    assert!(previews(&offline.play(&first)).is_empty());
}

#[test]
fn where_there_is_no_preview_to_be_had_or_it_runs_its_length_first_the_tap_is_what_it_always_was() {
    for state in [PreviewState::None, PreviewState::Ended, PreviewState::Failed, PreviewState::Stopped] {
        let mut desk = Desk::new(settings(|s| s.ready = 0));
        desk.open();
        let a = desk.ids()[0].clone();
        desk.play(&a);
        if state != PreviewState::None {
            previewed(&mut desk, &a, PreviewState::Playing);
        }
        desk.done.clear();
        previewed(&mut desk, &a, state);
        assert_eq!(desk.state.preview, None, "{state:?}");
        // Nothing to stop: it is over by itself. The song is still wanted, and starts when it is in.
        assert_eq!(stops(&desk.done), 0, "{state:?}");
        assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(a.clone()), "{state:?}");
        desk.ready(&[number(&a)]);
        assert_eq!(desk.of("play").len(), 1, "{state:?}");
        assert_eq!(stops(&desk.done), 0, "{state:?}");
    }
}

#[test]
fn the_song_arriving_before_its_preview_has_been_found_means_there_is_no_preview() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.play(&a);
    desk.done.clear();
    desk.ready(&[number(&a)]);
    // Told to stop, which is also what keeps a looking-up still under way from starting one.
    assert_eq!(stops(&desk.done), 1);
    assert_eq!(desk.state.preview, None);
    // What the phone says of it afterwards is about nothing there is.
    previewed(&mut desk, &a, PreviewState::Playing);
    assert_eq!(desk.state.preview, None);
}

#[test]
fn a_download_that_fails_stops_the_preview_and_says_so_on_the_row() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.play(&a);
    previewed(&mut desk, &a, PreviewState::Playing);
    desk.asked(&a);
    desk.done.clear();
    desk.jobs(vec![job(&a, "failed", json!({ "errorCode": "ERR_YOUTUBE_UNAVAILABLE" }))]);
    assert_eq!(stops(&desk.done), 1);
    assert_eq!(desk.state.preview, None);
    assert_eq!(desk.state.list[0].failure.as_ref().map(|failure| failure.code.as_str()), Some("ERR_YOUTUBE_UNAVAILABLE"));
    // The same for a song that turns out to have no recording.
    let mut other = Desk::new(settings(|s| s.ready = 0));
    other.open();
    let b = other.ids()[0].clone();
    other.play(&b);
    previewed(&mut other, &b, PreviewState::Playing);
    other.asked(&b);
    other.done.clear();
    other.jobs(vec![job(&b, "failed", json!({ "errorCode": "ERR_DOWNLOAD_NO_MATCH" }))]);
    assert_eq!(stops(&other.done), 1);
}

#[test]
fn tapping_the_row_being_previewed_stops_the_preview_and_leaves_the_song_coming() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.play(&a);
    previewed(&mut desk, &a, PreviewState::Playing);
    desk.asked(&a);
    desk.jobs(vec![job(&a, "downloading", json!({ "progress": 10 }))]);
    desk.done.clear();
    desk.play(&a);
    assert_eq!(stops(&desk.done), 1);
    assert_eq!(desk.state.preview, None);
    // Nothing about the download is touched, and the song still starts when it is in.
    assert_eq!(desk.asks().len() + desk.of("cancel").len(), 0);
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(a.clone()));
    assert_eq!(previews(&desk.play(&a)), [a.clone()]);
    desk.done.clear();
    desk.send(Event::Track { id: a.clone(), job_id: format!("job-{a}"), track: Some(track(&format!("job-{a}"))) });
    assert_eq!(desk.of("play").len(), 1);
}

#[test]
fn tapping_another_row_moves_the_preview_to_it() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let ids = desk.ids();
    let (a, b) = (ids[0].clone(), ids[1].clone());
    desk.play(&a);
    previewed(&mut desk, &a, PreviewState::Playing);
    desk.done.clear();
    desk.play(&b);
    assert_eq!(stops(&desk.done), 1);
    assert_eq!(previews(&desk.done), [b.clone()]);
    assert_eq!(desk.state.preview, Some(Preview { id: b.clone(), phase: PreviewPhase::Finding }));
    // The first row's is over, and what is said of it late changes nothing.
    previewed(&mut desk, &a, PreviewState::Stopped);
    assert_eq!(desk.state.preview.as_ref().map(|preview| preview.id.clone()), Some(b.clone()));
    // The first song, in when it is in, does not start: the second is the one wanted.
    desk.done.clear();
    desk.ready(&[number(&a)]);
    assert!(desk.of("play").is_empty());
    assert_eq!(desk.state.preview.as_ref().map(|preview| preview.id.clone()), Some(b));
}

#[test]
fn a_preview_ends_when_the_player_is_started_the_row_goes_previews_are_switched_off_or_the_app_is_left() {
    let previewing = || {
        let mut desk = Desk::new(settings(|s| s.ready = 0));
        desk.open();
        let a = desk.ids()[0].clone();
        player(&mut desk, "41", &["41", "42"], true);
        desk.play(&a);
        previewed(&mut desk, &a, PreviewState::Playing);
        // The app's player gives way to it, as the phone makes it.
        player(&mut desk, "41", &["41", "42"], false);
        assert_eq!(desk.state.preview.as_ref().map(|preview| preview.phase), Some(PreviewPhase::Playing));
        desk.done.clear();
        (desk, a)
    };
    let (mut desk, a) = previewing();
    player(&mut desk, "41", &["41", "42"], true);
    assert_eq!(stops(&desk.done), 1, "the player was started again");
    // The song is still on its way, and takes the player when it is in, as a tap always meant.
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(a));

    let (mut desk, _) = previewing();
    player(&mut desk, "7", &["7", "8"], true);
    assert_eq!(stops(&desk.done), 1, "something else was put on");
    assert_eq!(desk.state.intent, None);

    let (mut desk, a) = previewing();
    desk.send(Event::Exclude { id: a, artist: false });
    assert_eq!(stops(&desk.done), 1, "the row was taken off");

    let (mut desk, _) = previewing();
    set(&mut desk, |s| s.preview = Some(false));
    assert_eq!(stops(&desk.done), 1, "previews were switched off");

    let (mut desk, a) = previewing();
    desk.send(Event::Background);
    assert_eq!(stops(&desk.done), 1, "the app was left");
    assert_eq!(desk.state.intent.as_ref().map(|intent| intent.id.clone()), Some(a));
    assert!(desk.of("cancel").is_empty());
}

#[test]
fn a_preview_is_nothing_that_is_written_down() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = desk.ids()[0].clone();
    desk.play(&a);
    let list = desk.state.list.clone();
    previewed(&mut desk, &a, PreviewState::Playing);
    previewed(&mut desk, &a, PreviewState::Ended);
    assert_eq!(desk.state.list, list);
    assert_eq!(desk.state.list[0].heard_at, None);
}

#[test]
fn finding_no_music_holds_nothing_up_and_the_next_look_asks_again_at_once() {
    // A new install: the first look is made as the app opens, before it may read the music, and finds none.
    let mut desk = Desk::made(settings(|s| s.ready = 0), 0, false);
    assert_eq!(builds(&desk.open()).len(), 1);
    desk.send(Event::BuildFailed { code: ProblemCode::NoLibrary });
    assert_eq!(desk.problem(), Some(ProblemCode::NoLibrary));
    assert_eq!(desk.state.fruitless_at, 0);
    // A minute later the library has been read, and looking over the list is a new asking.
    desk.now += 60_000;
    assert_eq!(builds(&desk.open()).len(), 1);

    // Whereas a library with nothing in it to go on is the same answer all day.
    desk.send(Event::BuildFailed { code: ProblemCode::NoTaste });
    desk.now += 60_000;
    assert!(builds(&desk.open()).is_empty());
}

// ---- The player's similar songs. ----

/// A song of the pool that is not on the list, as a number.
fn unlisted(desk: &Desk, skip: usize) -> usize {
    let listed: BTreeSet<String> = desk.ids().into_iter().collect();
    (0..60).filter(|&n| !listed.contains(&id(n))).nth(skip).unwrap()
}

#[test]
fn a_song_the_player_asks_for_is_fetched_as_discovers_own_though_no_songs_are_kept_ready() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let a = first(&desk, 1)[0];
    desk.done.clear();
    desk.send(Event::Call { songs: vec![song(a)] });
    assert_eq!(desk.asks(), [(id(a), false, true)]);
    assert!(desk.state.called.contains(&id(a)));
    assert!(wanted(&desk.state, desk.now).is_empty(), "asked for, and so no longer waiting to be");
}

#[test]
fn a_song_still_in_the_pool_is_brought_onto_the_end_of_the_list_for_the_player_and_fetched() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let n = unlisted(&desk, 0);
    let mut before = desk.ids();
    desk.done.clear();
    desk.send(Event::Call { songs: vec![song(n)] });
    before.push(id(n));
    assert_eq!(desk.ids(), before);
    assert!(desk.item(n).called);
    assert_eq!(ask_ids(&desk.asks()), [id(n)]);
}

#[test]
fn the_songs_the_player_asks_for_wait_for_wifi_where_discovers_songs_do() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open_on(MOBILE, Vec::new());
    desk.done.clear();
    let a = first(&desk, 1)[0];
    desk.send(Event::Call { songs: vec![song(a)] });
    assert!(desk.asks().is_empty());
    assert_eq!(desk.state.held, Some(Held::Wifi));
    assert_eq!(Desk::asks_in(&desk.send(Event::Network { network: Some(WIFI) })).len(), 1);
}

#[test]
fn songs_put_away_or_by_an_artist_nobody_wants_are_never_brought_on() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let n = unlisted(&desk, 0);
    let m = unlisted(&desk, 1);
    desk.state.away = std::sync::Arc::new([id(n)].into_iter().collect());
    desk.state.hidden = [song(m).artist_mbid].into_iter().collect();
    desk.send(Event::Call { songs: vec![song(n), song(m)] });
    assert!(!desk.ids().contains(&id(n)) && !desk.ids().contains(&id(m)));
    assert!(desk.state.called.is_empty());
}

#[test]
fn discover_does_not_go_on_with_its_list_from_a_file_the_player_put_on() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b] = first(&desk, 2)[..] else { panic!() };
    desk.ready(&[a, b]);
    let file_a = files(&[a])[0].clone();
    desk.send(Event::Lend { track_ids: vec![file_a.clone()] });
    desk.done.clear();
    player(&mut desk, &file_a, &["7", &file_a], true);
    assert!(desk.of("append").is_empty());
    // Heard all the same, as any song of the list is.
    assert!(desk.item(a).heard_at.is_some());

    // Played from the list, the same file is Discover's own again, and the list goes on from it.
    desk.play(&id(a));
    assert!(!desk.state.lent.contains(&file_a));
}

#[test]
fn the_songs_brought_on_for_the_player_give_their_places_up_once_heard_when_the_list_has_run_its_room() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let extra: Vec<usize> = (0..CALLED_ROOM).map(|k| unlisted(&desk, k)).collect();
    desk.send(Event::Call { songs: extra.iter().map(|&n| song(n)).collect() });
    assert_eq!(desk.state.list.len(), desk.state.settings.count as usize + CALLED_ROOM);
    // The first of them is fetched and heard, and the player moves on past it.
    let heard = extra[0];
    desk.ready(&[heard]);
    let file = files(&[heard])[0].clone();
    player(&mut desk, &file, &[&file], true);
    player(&mut desk, "9", &["9"], true);
    desk.done.clear();
    let next = unlisted(&desk, 0);
    desk.send(Event::Call { songs: vec![song(next)] });
    assert!(!desk.ids().contains(&id(heard)));
    assert!(desk.ids().contains(&id(next)));
    let away: Vec<(String, String)> = desk
        .of("away")
        .iter()
        .map(|effect| (effect["song"]["recordingMbid"].as_str().unwrap().into(), effect["reason"].as_str().unwrap().into()))
        .collect();
    assert_eq!(away, [(id(heard), "played".to_string())]);
}

#[test]
fn a_song_still_in_the_queue_keeps_its_place_however_full_the_list_is() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let extra: Vec<usize> = (0..CALLED_ROOM).map(|k| unlisted(&desk, k)).collect();
    desk.send(Event::Call { songs: extra.iter().map(|&n| song(n)).collect() });
    let heard = extra[0];
    desk.ready(&[heard]);
    let file = files(&[heard])[0].clone();
    player(&mut desk, &file, &[&file, "9"], true);
    let next = unlisted(&desk, 0);
    desk.send(Event::Call { songs: vec![song(next)] });
    assert!(desk.ids().contains(&id(heard)));
    assert_eq!(desk.state.list.len(), desk.state.settings.count as usize + CALLED_ROOM);
}

#[test]
fn songs_gathered_for_the_player_join_the_pool_without_what_is_there_or_put_away() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let had = desk.state.pool.len();
    let mut fresh = song(100);
    fresh.recording_mbid = "recording-new".into();
    // The same song by another recording's id is the same song.
    let mut again = song(1);
    again.recording_mbid = "recording-other-take".into();
    let mut away = song(101);
    away.recording_mbid = "recording-away".into();
    let mut put = desk.state.away.as_ref().clone();
    put.insert("recording-away".into());
    desk.state.away = std::sync::Arc::new(put);
    desk.send(Event::Grown { pool: vec![fresh, again, away] });
    assert_eq!(desk.state.pool[had..].iter().map(|one| one.recording_mbid.clone()).collect::<Vec<_>>(), ["recording-new"]);
    // Not into a pool that is being made again: that one will be the whole of it.
    desk.state.building = Some(Building { refresh: true, done: 0, total: None, label: String::new() });
    let pool = desk.state.pool.clone();
    let mut later = song(102);
    later.recording_mbid = "recording-later".into();
    desk.send(Event::Grown { pool: vec![later] });
    assert!(std::sync::Arc::ptr_eq(&desk.state.pool, &pool));
}

#[test]
fn a_song_that_can_no_longer_be_had_is_not_playable_one_with_its_file_always_is() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open();
    let [a, b, c] = first(&desk, 3)[..] else { panic!() };
    desk.ready(&[a]);
    assert!(playable(&desk.item(a)));
    // A failure that may pass leaves it playable; one that will not, not.
    for (n, code, can) in [(b, "ERR_DOWNLOAD_FAILED", true), (c, "ERR_YOUTUBE_UNAVAILABLE", false)] {
        desk.play(&id(n));
        desk.asked(&id(n));
        let mut jobs = desk.jobs_but(&id(n));
        jobs.push(job(&id(n), "failed", json!({ "errorCode": code })));
        desk.jobs(jobs);
        assert_eq!(desk.item(n).failure.map(|failure| failure.code), Some(code.to_string()));
        assert_eq!(playable(&desk.item(n)), can);
    }
}

#[test]
fn a_song_brought_on_for_the_player_that_nobody_saw_and_nothing_was_started_for_makes_way_first() {
    let mut desk = Desk::new(settings(|s| s.ready = 0));
    desk.open_on(MOBILE, Vec::new());
    // Held for Wi-Fi, so nothing is fetched; and nothing is found ahead, so nothing is seen.
    desk.ahead = true;
    let extra: Vec<usize> = (0..CALLED_ROOM).map(|k| unlisted(&desk, k)).collect();
    desk.send(Event::Call { songs: extra.iter().map(|&n| song(n)).collect() });
    for key in ask_ids(&desk.seeks()) {
        ask_failed(&mut desk, &key);
    }
    assert_eq!(desk.state.list.len(), desk.state.settings.count as usize + CALLED_ROOM);
    let next = unlisted(&desk, 0);
    desk.done.clear();
    desk.send(Event::Call { songs: vec![song(next)] });
    assert!(desk.ids().contains(&id(next)));
    assert!(!desk.ids().contains(&id(extra[0])));
    // Never seen, so never offered: nothing is put away for it.
    assert!(desk.of("away").is_empty());
}

// ---- What is written down, and when (the phone's loop.test.ts, its second half). ----

#[test]
fn what_is_written_down_is_the_list_when_it_changes_the_pool_when_the_catalogue_answers_and_not_a_percentage() {
    let mut now = 1_000_000_000_000;
    let mut kept = empty();
    kept.attempt_at = now;
    let mut state = initial(kept, settings(|s| {
        s.count = 6;
        s.ready = 0;
    }), BTreeSet::new(), BTreeSet::new());
    let mut wrote: Vec<&str> = Vec::new();
    let step = |state: &mut State, event: Event, now: i64, wrote: &mut Vec<&str>| {
        let (next, _) = reduce(state, event, now);
        let changed = unwritten(&next, state);
        for (piece, is) in [("list", changed.list), ("pool", changed.pool), ("settings", changed.settings)] {
            if is {
                wrote.push(piece);
            }
        }
        *state = next;
    };
    step(&mut state, Event::Jobs { jobs: Vec::new(), paused: false }, now, &mut wrote);
    assert!(wrote.is_empty());
    step(&mut state, Event::Built { refresh: false, pool: (0..30).map(song).collect() }, now, &mut wrote);
    wrote.sort();
    assert_eq!(wrote, ["list", "pool"]);
    wrote.clear();
    let a = state.list[0].id.clone();
    // Its video is found, which is what puts it on the screen to be tapped: a change to the list, and written once.
    let found = with(job(&a, "found", json!({ "hold": true })), json!({ "id": "job-a" }));
    step(&mut state, Event::Jobs { jobs: vec![found], paused: false }, now, &mut wrote);
    assert_eq!(wrote, ["list"]);
    wrote.clear();
    step(&mut state, Event::Play { id: a.clone() }, now, &mut wrote);
    assert_eq!(wrote, ["list"]);
    wrote.clear();
    // Answered with the job it was handed when it was clicked, at the same moment: the phone
    // writes a list made again with the same song in it (its `unwritten` asks whether the list is
    // another object); here the list is compared as it is, and one that says the same is not
    // written again.
    step(&mut state, Event::Asked { id: a.clone(), job_id: "job-a".into(), hold: false }, now, &mut wrote);
    assert!(wrote.is_empty());
    wrote.clear();
    for percent in 1..=60 {
        now += 1_000;
        let downloading = with(job(&a, "downloading", json!({ "progress": percent })), json!({ "id": "job-a" }));
        step(&mut state, Event::Jobs { jobs: vec![downloading], paused: false }, now, &mut wrote);
    }
    // A minute of a download: the database not once.
    assert!(wrote.is_empty());
    let mut value = state.settings.clone();
    value.refresh_days = 7;
    step(&mut state, Event::Settings { value }, now, &mut wrote);
    assert_eq!(wrote, ["settings"]);
}
