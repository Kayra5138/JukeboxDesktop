//! Discover as a screen is to show it (the phone's discover/view.ts).
//!
//! Everything a screen needs and nothing it has to work out: each song with the one state it is
//! in, and the list's own state beside them. The words are put in here, from codes, in the
//! language the app is speaking when the view is read — nothing that is kept is a sentence, so a
//! list built in one language reads in another.
//!
//! A song's view is the same `Arc` for as long as nothing shown of it has changed, and the list
//! of them is the same `Arc` for as long as none of them has and none has moved. A row can be
//! remembered by its song and is then drawn again only when that song is (`Arc::ptr_eq`).

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::core::{
    FILE_MISSING, Item, KEEP_FAILED, Live, NEEDS_BUILD, NOT_A_SONG, Notice, PreviewPhase, ProblemCode, STOPPED, Stage, State,
    Track, UNSORTED, WaitingFor, seen_of, staged_progress,
};
use super::js::write_maybe_number;
use super::policy::{DiscoverSettings, NO_MATCH_CODE, WAITING_WIFI};
use super::why::{Why, explain_entry_in, words_in};
use crate::words::counted::Counted;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryState {
    Idle,
    Waiting,
    Finding,
    Fetching,
    Ready,
    WaitingWifi,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhyKind {
    Familiar,
    New,
}

/// Why it is on the list. `seeds` are the artists of the listener's that led to it; `text` is
/// that as one line, already in words. `detail` is whatever more the catalogue kept, for a screen
/// that wants to say more.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryWhy {
    pub kind: WhyKind,
    pub seeds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Why>,
}

/// For `failed` and `waitingWifi`: which failure, and what to say of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FailureView {
    pub code: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    /// The recording's id. The same for as long as the song is on the list, and the key to draw its row by.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    /// The record it is on, as the list has it: what a paper sleeve is drawn for where there is no cover.
    pub release: Option<String>,
    #[serde(serialize_with = "write_maybe_number")]
    pub duration_sec: Option<f64>,
    pub why: EntryWhy,
    pub state: EntryState,
    /// For `waiting`: to be asked of the queue, to be looked for, to be fetched, or to be tried again after a failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<WaitingFor>,
    /// For `fetching`: how far along, and for `downloading` the percentage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "write_maybe_number")]
    pub progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureView>,
    /// The state as one line for under the title, whatever the state.
    pub said: String,
    /// The file's id in the player, once there is a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<String>,
    /// The file itself, once there is one: its picture is the cover where the list has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<Track>,
    /// It is what the player has on now, playing or paused.
    pub is_playing: bool,
    /// Somebody tapped it and it will start by itself when it is in.
    pub will_play: bool,
    /// Thirty seconds of it are being heard now, while the song itself is fetched: `state` is
    /// still whatever the fetching has got to. A tap stops the preview and leaves the song coming.
    pub previewing: bool,
    /// Somebody pressed keep, and it is on its way into the library.
    pub keeping: bool,
    /// Whether a tap does anything: always, now, a row being only ever a song that can be fetched. Kept for what still asks.
    pub can_play: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemView {
    pub code: ProblemCode,
    pub text: String,
    /// For `throttled`: when asking again will be answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<i64>,
}

/// The catalogue is being asked for songs. `total` is None until it is known how many artists there are to ask about.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BuildingView {
    pub refresh: bool,
    pub done: i64,
    pub total: Option<i64>,
    pub label: String,
    pub text: String,
}

/// A new list is being got ready behind the one on show: how many of the songs it is waited for are in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PreparingView {
    pub ready: usize,
    pub target: usize,
    pub count: usize,
    pub since: i64,
    pub text: String,
}

/// The list is filling in: songs that were chosen are being confirmed, and each is shown as it
/// is. `known` are on the screen, of `total` chosen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FillingView {
    pub known: usize,
    pub total: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitingReason {
    Wifi,
    Connection,
    Paused,
    Later,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WaitingView {
    pub reason: WaitingReason,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub building: Option<BuildingView>,
    pub preparing: Option<PreparingView>,
    /// Why there is no list, or not a whole one. Stands until it is no longer so, or is dismissed.
    pub problem: Option<ProblemView>,
    /// None once every song that can be confirmed today has been.
    pub filling: Option<FillingView>,
    /// Why songs are not coming when they would be: the ones kept ready not being fetched
    /// (`wifi`, `connection`, `paused`), or the ones chosen not being confirmed — no connection,
    /// the queue paused, or (`later`) they could not be checked just now and are tried again
    /// tomorrow or on asking.
    pub waiting: Option<WaitingView>,
    /// How many songs are on the screen, and how many are chosen and not yet confirmed.
    pub shown: usize,
    pub unconfirmed: usize,
    /// When the list on show was made, or None for none yet.
    pub updated_at: Option<i64>,
    /// How many songs the list is meant to have, and how many places have no song chosen for them at all.
    pub count: i64,
    pub vacancies: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    Kept,
    Excluded,
    Restored,
    Refreshed,
    KeepFailed,
    WrongFile,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeView {
    pub kind: NoticeKind,
    pub text: String,
    /// The song it is about, where it is about one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Whether an undo takes it back, and until when it is offered.
    pub can_undo: bool,
    pub until: i64,
}

/// The preview that is being heard, for whatever shows what is playing: it is not in the player and the player does not know of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiscoverView {
    pub entries: Arc<Vec<Arc<EntryView>>>,
    /// None unless a preview has sound coming out of it now.
    pub preview: Option<Arc<PreviewView>>,
    pub status: Arc<Status>,
    pub notice: Option<Arc<NoticeView>>,
    pub settings: DiscoverSettings,
}

/// What a song's view is made from, kept so that the same things make the same view.
#[derive(Clone, PartialEq)]
struct Inputs {
    item: Item,
    live: Option<Live>,
    is_playing: bool,
    will_play: bool,
    previewing: bool,
    keeping: bool,
    place: usize,
}

#[derive(Clone)]
struct Made {
    inputs: Inputs,
    view: Arc<EntryView>,
}

/// What the last view was made from. Handing the same one each time is what keeps a song's view
/// the same while nothing shown of it changed; it is written to by `view_of` and belongs to
/// whoever holds it.
#[derive(Default)]
pub struct ViewCache {
    made: HashMap<String, Made>,
    entries: Arc<Vec<Arc<EntryView>>>,
    by_track: HashMap<String, Arc<EntryView>>,
    state: Option<State>,
    place: Option<usize>,
    view: Option<Arc<DiscoverView>>,
}

pub fn view_cache() -> ViewCache {
    ViewCache::default()
}

impl ViewCache {
    /// The song whose file this is, as last shown.
    #[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
    pub fn by_track(&self, track_id: &str) -> Option<Arc<EntryView>> {
        self.by_track.get(track_id).cloned()
    }
}

// ---- the words, the phone's `discover` part ----

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct StateWords {
    idle: String,
    starting: String,
    waiting_find: String,
    waiting_download: String,
    waiting_retry: String,
    finding: String,
    preparing: String,
    downloading: Counted,
    converting: String,
    saving: String,
    ready: String,
    playing: String,
    will_play: String,
    preview: String,
    will_keep: String,
    keeping: String,
    waiting_wifi: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct StatusWords {
    building: String,
    filling: Counted,
    finding_offline: String,
    finding_paused: String,
    finding_later: String,
    building_artists: Counted,
    preparing: Counted,
    offline: String,
    offline_empty: String,
    no_library: String,
    no_taste: String,
    unreachable: String,
    unreachable_empty: String,
    exhausted: String,
    exhausted_empty: String,
    timed_out: String,
    throttled: String,
    failed: String,
    waiting_wifi: String,
    waiting_connection: String,
    paused: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct FailureWords {
    generic: String,
    file_missing: String,
    no_recording: String,
    not_a_song: String,
    stopped: String,
    needs_build: String,
    retry: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct NoticeWords {
    kept: String,
    excluded: String,
    excluded_artist: String,
    restored: String,
    refreshed: String,
    keep_failed: String,
    wrong_file: String,
}

#[derive(Deserialize, Default, Clone)]
struct GatheringWords {
    throttled: String,
    nothing: String,
}

/// The parts of Discover's words a view is made of.
#[derive(Deserialize, Default, Clone)]
struct Said {
    state: StateWords,
    status: StatusWords,
    failure: FailureWords,
    notice: NoticeWords,
    gathering: GatheringWords,
}

fn said_in(place: usize) -> Arc<Said> {
    crate::words::part_in(place, "discover")
}

fn put(line: &str, slot: &str, value: &str) -> String {
    crate::words::put(line, &[(slot, value)])
}

/// A failure in words, in the language at [place]. The queue's own are answered with the sentences the search screen has for them.
pub fn failure_text(code: &str, detail: Option<&str>, place: usize) -> String {
    let said = said_in(place);
    let words = &said.failure;
    let retry = |reason: &str| put(&words.retry, "reason", reason);
    match code {
        // Only ever of a song that was on the screen, and so had been found once: one that never was found never had a row.
        NO_MATCH_CODE => return retry(&words.no_recording),
        NOT_A_SONG => return retry(&words.not_a_song),
        WAITING_WIFI => return said.state.waiting_wifi.clone(),
        NEEDS_BUILD => return words.needs_build.clone(),
        FILE_MISSING => return retry(&words.file_missing),
        STOPPED => return retry(&words.stopped),
        KEEP_FAILED => return words.generic.clone(),
        _ => {}
    }
    // The one failure with no name is known by the extractor's last line, which `youtube_error` reads as it always has.
    let message = if code == UNSORTED { detail.unwrap_or("") } else { "" };
    retry(&crate::youtube::youtube_error_in(place, Some(code), message, &words.generic))
}

fn state_of(item: &Item, live: Option<&Live>) -> EntryState {
    if let Some(live) = live {
        return match live.phase {
            super::core::Phase::Waiting => EntryState::Waiting,
            super::core::Phase::Finding => EntryState::Finding,
            super::core::Phase::Fetching => EntryState::Fetching,
        };
    }
    if item.track.is_some() {
        return EntryState::Ready;
    }
    match &item.failure {
        Some(failure) if failure.code == WAITING_WIFI => EntryState::WaitingWifi,
        Some(_) => EntryState::Failed,
        None => EntryState::Idle,
    }
}

fn doing(state: EntryState, live: Option<&Live>, said: &StateWords, place: usize) -> String {
    if state == EntryState::Finding {
        return said.finding.clone();
    }
    if state == EntryState::Waiting {
        return match live.and_then(|live| live.waiting_for) {
            Some(WaitingFor::Find) => said.waiting_find.clone(),
            Some(WaitingFor::Download) => said.waiting_download.clone(),
            Some(WaitingFor::Retry) => said.waiting_retry.clone(),
            _ => said.starting.clone(),
        };
    }
    match live.and_then(|live| live.stage) {
        Some(Stage::Downloading) => {
            let percent = live.and_then(|live| live.progress).unwrap_or(0.);
            said.downloading.say_in(place, &[percent.round() as i64])
        }
        Some(Stage::Converting) => said.converting.clone(),
        Some(Stage::Saving) => said.saving.clone(),
        _ => said.preparing.clone(),
    }
}

fn entry(inputs: &Inputs) -> EntryView {
    let Inputs { item, live, is_playing, will_play, previewing, keeping, place } = inputs;
    let (live, place) = (live.as_ref(), *place);
    let all = said_in(place);
    let said = &all.state;
    let song = &item.song;
    let state = state_of(item, live);
    let failure = match (&item.failure, state) {
        (Some(failure), EntryState::Failed | EntryState::WaitingWifi) => Some(FailureView {
            code: failure.code.clone(),
            text: failure_text(&failure.code, failure.detail.as_ref().and_then(|detail| detail.as_deref()), place),
        }),
        _ => None,
    };
    let busy = matches!(state, EntryState::Waiting | EntryState::Finding | EntryState::Fetching);
    let line = if busy { doing(state, live, said, place) } else { String::new() };
    let detail = song.why.clone();
    let line_said = if let Some(failure) = &failure {
        failure.text.clone()
    } else if *keeping && state == EntryState::Ready {
        said.keeping.clone()
    } else if busy {
        if item.keep {
            put(&said.will_keep, "doing", &line)
        } else if *previewing {
            put(&said.preview, "doing", &line)
        } else if *will_play {
            put(&said.will_play, "doing", &line)
        } else {
            line
        }
    } else if state == EntryState::Ready {
        if *is_playing { said.playing.clone() } else { said.ready.clone() }
    } else {
        said.idle.clone()
    };
    let seeds = detail.as_ref().map(|why| why.seeds.clone()).unwrap_or_else(|| {
        if song.because.is_empty() { Vec::new() } else { song.because.split(" · ").map(str::to_string).collect() }
    });
    EntryView {
        id: item.id.clone(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        cover_url: song.cover_url.clone(),
        release: song.release.clone(),
        duration_sec: song.duration().or_else(|| item.track.as_ref().and_then(|track| track.duration_sec)),
        why: EntryWhy {
            kind: if song.familiar { WhyKind::Familiar } else { WhyKind::New },
            seeds,
            tags: detail.as_ref().map(|why| why.tags.clone()).or_else(|| song.tags.clone()),
            text: explain_entry_in(detail.as_ref(), &song.because, song.familiar, &words_in(place)),
            detail,
        },
        state,
        waiting_for: if state == EntryState::Waiting { Some(live.and_then(|live| live.waiting_for).unwrap_or(WaitingFor::Queue)) } else { None },
        stage: if state == EntryState::Fetching { Some(live.and_then(|live| live.stage).unwrap_or(Stage::Preparing)) } else { None },
        progress: if state == EntryState::Fetching { live.and_then(|live| live.progress) } else { None },
        failure,
        said: line_said,
        track_id: item.track.as_ref().map(|track| track.id.clone()),
        track: item.track.clone(),
        is_playing: *is_playing,
        will_play: *will_play,
        previewing: *previewing,
        keeping: *keeping || item.keep,
        can_play: true,
    }
}

fn problem_text(code: ProblemCode, said: &Said, has_list: bool) -> String {
    let status = &said.status;
    match code {
        ProblemCode::Offline => (if has_list { &status.offline } else { &status.offline_empty }).clone(),
        ProblemCode::NoLibrary => status.no_library.clone(),
        ProblemCode::NoTaste => status.no_taste.clone(),
        ProblemCode::Unreachable => (if has_list { &status.unreachable } else { &status.unreachable_empty }).clone(),
        // Said by the part of Discover that asks the services, in its own words for what they answered.
        ProblemCode::SlowDown => said.gathering.throttled.clone(),
        ProblemCode::Nothing => said.gathering.nothing.clone(),
        ProblemCode::Exhausted => (if has_list { &status.exhausted } else { &status.exhausted_empty }).clone(),
        ProblemCode::TimedOut => status.timed_out.clone(),
        ProblemCode::Throttled => status.throttled.clone(),
        ProblemCode::Failed => status.failed.clone(),
    }
}

fn status_of(s: &State, place: usize) -> Status {
    let all = said_in(place);
    let said = &all.status;
    let chosen: Vec<&Item> = s.list.iter().filter(|item| item.gone_at.is_none()).collect();
    let shown = seen_of(&s.list).len();
    let unconfirmed = chosen.len() - shown;
    // Looked for and come to nothing today: not being looked for now. The rest are, or are about to be.
    let later = chosen
        .iter()
        .filter(|item| !item.seen && item.sought_at.is_some() && item.job_id.is_none() && !s.seeking.contains(&item.id))
        .count();
    let coming = unconfirmed - later;
    let offline = s.network.is_some_and(|network| !network.connected);
    let progress = staged_progress(s);
    let someone_waits =
        s.list.iter().any(|item| s.live.get(&item.id).is_some_and(|live| live.phase == super::core::Phase::Waiting));
    // One reason, and the truest: a queue that is paused stops everything, no connection stops
    // the looking as well as the fetching, and only then what holds back the songs kept ready, or
    // that some could not be checked.
    let reason = if s.paused && (someone_waits || coming > 0) {
        Some(WaitingReason::Paused)
    } else if offline && unconfirmed > 0 {
        Some(WaitingReason::Connection)
    } else if let Some(held) = s.held {
        Some(match held {
            super::core::Held::Wifi => WaitingReason::Wifi,
            super::core::Held::Connection => WaitingReason::Connection,
        })
    } else if later > 0 && coming == 0 {
        Some(WaitingReason::Later)
    } else {
        None
    };
    let confirming =
        unconfirmed > 0 && matches!(reason, Some(WaitingReason::Paused | WaitingReason::Connection | WaitingReason::Later));
    Status {
        building: s.building.as_ref().map(|building| BuildingView {
            refresh: building.refresh,
            done: building.done,
            total: building.total,
            label: building.label.clone(),
            text: if !building.label.is_empty() {
                building.label.clone()
            } else if let Some(total) = building.total.filter(|total| *total != 0) {
                said.building_artists.say_in(place, &[building.done, total])
            } else {
                said.building.clone()
            },
        }),
        preparing: match (&s.staged, progress) {
            (Some(staged), Some(progress)) => Some(PreparingView {
                ready: progress.ready,
                target: progress.target,
                count: staged.items.len(),
                since: staged.since,
                text: said.preparing.say_in(place, &[progress.ready as i64, progress.target as i64]),
            }),
            _ => None,
        },
        problem: s.problem.as_ref().map(|problem| ProblemView {
            code: problem.code,
            text: problem_text(problem.code, &all, shown > 0),
            retry_at: problem.retry_at,
        }),
        filling: (coming > 0 && !offline && !s.paused).then(|| FillingView {
            known: shown,
            total: chosen.len(),
            text: said.filling.say_in(place, &[shown as i64, chosen.len() as i64]),
        }),
        waiting: reason.map(|reason| WaitingView {
            reason,
            text: match reason {
                WaitingReason::Paused => {
                    (if confirming && !someone_waits { &said.finding_paused } else { &said.paused }).clone()
                }
                WaitingReason::Connection => {
                    (if confirming { &said.finding_offline } else { &said.waiting_connection }).clone()
                }
                WaitingReason::Later => said.finding_later.clone(),
                WaitingReason::Wifi => said.waiting_wifi.clone(),
            },
        }),
        shown,
        unconfirmed,
        updated_at: (s.refreshed_at != 0).then_some(s.refreshed_at),
        count: i64::from(s.settings.count),
        vacancies: (i64::from(s.settings.count) - chosen.len() as i64).max(0),
    }
}

fn notice_of(s: &State, place: usize) -> Option<NoticeView> {
    let notice = s.notice.as_ref()?;
    let all = said_in(place);
    let said = &all.notice;
    let title = |title: &Option<String>| title.clone().unwrap_or_default();
    let (kind, text) = match notice {
        Notice::Kept { title: t, .. } => (NoticeKind::Kept, put(&said.kept, "title", &title(t))),
        Notice::Restored { title: t, .. } => (NoticeKind::Restored, put(&said.restored, "title", &title(t))),
        Notice::Refreshed { .. } => (NoticeKind::Refreshed, said.refreshed.clone()),
        Notice::KeepFailed { title, .. } => (NoticeKind::KeepFailed, put(&said.keep_failed, "title", title)),
        Notice::WrongFile { title: t, .. } => (NoticeKind::WrongFile, put(&said.wrong_file, "title", &title(t))),
        Notice::Excluded { title, artist, .. } => (
            NoticeKind::Excluded,
            match artist.as_deref().filter(|artist| !artist.is_empty()) {
                Some(artist) => put(&said.excluded_artist, "artist", artist),
                None => put(&said.excluded, "title", title),
            },
        ),
    };
    Some(NoticeView {
        kind,
        text,
        id: notice.id().map(str::to_string),
        can_undo: kind == NoticeKind::Excluded && s.undo.is_some(),
        until: notice.until(),
    })
}

/// The view of [s], in the language at [place].
///
/// [cache] is what the last view was made from. Handing the same one each time is what keeps a
/// song's view the same while nothing shown of it changed.
pub fn view_of(s: &State, cache: &mut ViewCache, place: usize) -> Arc<DiscoverView> {
    if let Some(view) = &cache.view
        && cache.place == Some(place)
        && cache.state.as_ref() == Some(s)
    {
        return view.clone();
    }

    let current = s.player.current_id.as_deref().filter(|id| !id.is_empty());
    let mut made: HashMap<String, Made> = HashMap::new();
    let mut entries: Vec<Arc<EntryView>> = Vec::new();
    // Only the songs that are known to be there: see WHAT IS SHOWN in `core`.
    for item in seen_of(&s.list) {
        let live = s.live.get(&item.id).cloned();
        let is_playing = current.is_some() && item.track.as_ref().map(|track| track.id.as_str()) == current;
        let will_play = s.intent.as_ref().is_some_and(|intent| intent.id == item.id);
        let previewing =
            s.preview.as_ref().is_some_and(|preview| preview.phase == PreviewPhase::Playing && preview.id == item.id);
        let keeping = s.keeping.contains(&item.id);
        let inputs = Inputs { item: item.clone(), live, is_playing, will_play, previewing, keeping, place };
        let kept = match cache.made.get(&item.id) {
            Some(was) if was.inputs == inputs => was.clone(),
            _ => Made { view: Arc::new(entry(&inputs)), inputs },
        };
        entries.push(kept.view.clone());
        made.insert(item.id.clone(), kept);
    }
    let unchanged = entries.len() == cache.entries.len()
        && entries.iter().zip(cache.entries.iter()).all(|(view, was)| Arc::ptr_eq(view, was));
    cache.made = made;
    if !unchanged {
        cache.by_track = entries
            .iter()
            .filter_map(|view| view.track_id.as_ref().map(|track| (track.clone(), view.clone())))
            .collect();
        cache.entries = Arc::new(entries);
    }
    cache.state = Some(s.clone());
    cache.place = Some(place);
    // The state changes for things no screen shows — a reading of the queue noted, a file given
    // up — and a header that was drawn again for each would be drawn for nothing. Both of these
    // are a handful of words and numbers, so they are compared as that, and kept when they say
    // what they said.
    let was = cache.view.clone();
    let status = status_of(s, place);
    let status = match &was {
        Some(was) if *was.status == status => was.status.clone(),
        _ => Arc::new(status),
    };
    let notice = notice_of(s, place);
    let notice = match (&was, notice) {
        (Some(was), Some(notice)) if was.notice.as_deref() == Some(&notice) => was.notice.clone(),
        (_, notice) => notice.map(Arc::new),
    };
    // The same for as long as it is the same song's preview, so that what shows it is drawn once.
    let heard = s
        .preview
        .as_ref()
        .filter(|preview| preview.phase == PreviewPhase::Playing)
        .and_then(|preview| cache.made.get(&preview.id))
        .map(|made| made.view.clone());
    let preview = heard.map(|heard| match was.as_ref().and_then(|was| was.preview.clone()) {
        Some(before) if before.id == heard.id && before.title == heard.title => before,
        _ => Arc::new(PreviewView {
            id: heard.id.clone(),
            title: heard.title.clone(),
            artist: heard.artist.clone(),
            cover_url: heard.cover_url.clone(),
        }),
    });
    if let Some(was) = &was
        && Arc::ptr_eq(&was.entries, &cache.entries)
        && Arc::ptr_eq(&was.status, &status)
        && opt_ptr_eq(&was.notice, &notice)
        && was.settings == s.settings
        && opt_ptr_eq(&was.preview, &preview)
    {
        return was.clone();
    }
    let view = Arc::new(DiscoverView { entries: cache.entries.clone(), preview, status, notice, settings: s.settings.clone() });
    cache.view = Some(view.clone());
    view
}

fn opt_ptr_eq<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}
