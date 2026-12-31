//! The rest of a record (the phone's album-rest.tsx; the rest of Silksong's
//! soundtrack found on the phone, wanted here too; every such work the same as the phone's): its
//! tracks as MusicBrainz lists the pressing the library's own fit best (album::rest), or, where
//! MusicBrainz cannot say what the record is, as YouTube's playlist of it (album::youtube); the
//! ones here and the missing ones, ticked to be downloaded through the one queue of downloads
//! (album::fetch), each filed under the record once it is in (album::placement, by the downloads
//! themselves); the library's own tracks put in the record's order, to be undone (album::order).
//!
//! Nothing here is kept but what was ticked and that order: each row reads off the job asked for
//! its place how it is getting on, whether the page was open the whole time or not. The answers of
//! both are kept for as long as the app runs, so that the library read again (a download in, a
//! song come from the phone) is matched against the record again without asking again.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, VecModel};

use jukebox_logic::album::fetch::{SlotState, download_for, find_for, job_for_video, jobs_for_places, slot_state, unsought};
use jukebox_logic::album::order::{Listing, Move, out_of_place, placed_by_app, placed_key, vouched_for};
use jukebox_logic::album::placement::Placement;
use jukebox_logic::album::rest::{AlbumRest as Found, OwnedTrack, RestFailure, RestTrack, find_album_rest, match_tracks};
use jukebox_logic::album::youtube::{By, Stage, TubeOutcome, find_album_on_youtube};
use jukebox_logic::web::Failure;
use jukebox_logic::youtube::data::Video;
use jukebox_logic::youtube::{self, data, innertube, store};

use crate::albums::{Album, albums_of};
use crate::{AlbumRest, AppWindow, ButtonKind, CardAction, CardRowData, CheckShape, FootBarData, ListCardData};

/// MusicBrainz's answers by the path asked (the phone's `remembering`), and YouTube's by what was
/// asked of it (a search's words, a playlist's address).
static ANSWERS: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Mutex::default);
static TUBE: LazyLock<Mutex<HashMap<String, Vec<Video>>>> = LazyLock::new(Mutex::default);
/// Which asking is the page's: one asked for another record, or before the page was left, is
/// called off and its answer let go.
static ASKING: AtomicU64 = AtomicU64::new(0);
static TUBE_ASKING: AtomicU64 = AtomicU64::new(0);

/// The list on screen, whichever of the two it was read from.
#[derive(Clone)]
struct Shown {
    youtube: bool,
    /// Which list it is, so that one showing of it can be told from the next.
    id: String,
    /// What vouches for a playlist: the library's tracks on it, or none (taken on trust).
    by_tracks: bool,
    tracks: Vec<(RestTrack, Option<Video>)>,
    discs: usize,
    year: Option<i32>,
    covered: usize,
    rivals: usize,
    /// Where it was read from, said over it.
    source: String,
}

#[derive(Default)]
struct State {
    /// The record's key, as the library groups it, and the record as it was opened.
    key: String,
    album: Option<Album>,
    /// MusicBrainz's answer; None while it is being asked.
    found: Option<Result<Found, RestFailure>>,
    /// YouTube's answer, once it has been asked; kept while the other list is looked at; and how
    /// far asking it has got.
    tube: Option<TubeOutcome>,
    tube_running: bool,
    stage: Option<Stage>,
    /// The list asked for by name: YouTube's (true) or MusicBrainz's (false); until then,
    /// whichever can tell what the record is.
    asked: Option<bool>,
    /// The list the library's tracks were last put in the order of, what that moved (to be undone
    /// by), and every place this has given a track, which are the app's to change again.
    order: Option<(String, Vec<Move>, HashSet<String>)>,
    /// The places whose box has been touched, and how it was left; one that has not is ticked
    /// as the whole list is to begin with.
    choice: HashMap<String, bool>,
    /// Why the queue would not take what was last asked of it.
    refused: Option<String>,
    /// Each card's rows' places and what they are searched for by hand, what the foot's buttons
    /// and the links under the note do, and what Try again asks, as last shown.
    slots: Vec<Vec<(String, String)>>,
    foot: Vec<&'static str>,
    links: Vec<&'static str>,
    again: Option<&'static str>,
    hooked: bool,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

/// The page's buttons answered; once, as the window is made.
pub fn connect(window: &AppWindow) {
    let rest = window.global::<AlbumRest>();
    let weak = window.as_weak();
    rest.on_head_pressed(move || {
        let Some(window) = weak.upgrade() else { return };
        match with(|state| state.again) {
            Some("tube") => with(|state| state.tube = None),
            _ => {
                with(|state| {
                    state.found = None;
                    state.asked = None;
                });
                look_up(&window);
            }
        }
        show(&window);
    });
    let weak = window.as_weak();
    rest.on_link_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        match with(|state| state.links.get(at as usize).copied()) {
            Some("youtube") => with(|state| {
                state.choice.clear();
                state.asked = Some(true);
                if !matches!(state.tube, Some(TubeOutcome::Found(_))) {
                    state.tube = None;
                }
            }),
            Some("musicbrainz") => with(|state| {
                state.choice.clear();
                state.asked = Some(false);
            }),
            Some("undo") => undo(),
            _ => return,
        }
        show(&window);
    });
    let weak = window.as_weak();
    rest.on_row_pressed(move |card, row| {
        let Some(window) = weak.upgrade() else { return };
        let unsure = with(|state| shown_of(state).is_some_and(|shown| shown.covered == 0));
        with(|state| {
            let Some((slot, _)) = state.slots.get(card as usize).and_then(|rows| rows.get(row as usize)).cloned() else { return };
            let on = state.choice.get(&slot).copied().unwrap_or(!unsure);
            state.choice.insert(slot, !on);
        });
        show(&window);
    });
    let weak = window.as_weak();
    rest.on_row_link(move |card, row| {
        let Some(window) = weak.upgrade() else { return };
        let query = with(|state| state.slots.get(card as usize).and_then(|rows| rows.get(row as usize)).map(|(_, query)| query.clone()));
        if let Some(query) = query {
            crate::youtube::page::search_for(&window, &query);
        }
    });
    let weak = window.as_weak();
    rest.on_foot_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        match with(|state| state.foot.get(at as usize).copied()) {
            Some("download") => download(&window),
            Some("stop") => stop(&window),
            _ => {}
        }
    });
}

/// The rest of [album], on a page over the Library's view (its menu's Find the rest).
pub fn open(window: &AppWindow, album: &Album) {
    hook(window);
    with(|state| {
        *state = State { key: album.key.clone(), album: Some(album.clone()), hooked: state.hooked, ..State::default() };
    });
    TUBE_ASKING.fetch_add(1, Ordering::SeqCst);
    let rest = window.global::<AlbumRest>();
    rest.set_title(crate::words::library().rest.title.as_str().into());
    rest.set_page(true);
    look_up(window);
}
/// Told when the downloads or the library change, from the first opening on.
fn hook(window: &AppWindow) {
    if with(|state| std::mem::replace(&mut state.hooked, true)) {
        return;
    }
    let weak = window.as_weak();
    store::when_told(move |_| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade().filter(|w| w.global::<AlbumRest>().get_page()) {
                show(&window);
            }
        });
    });
    let weak = window.as_weak();
    crate::songs::when_read(move || {
        if let Some(window) = weak.upgrade().filter(|w| w.global::<AlbumRest>().get_page()) {
            matched_again();
            show(&window);
        }
    });
}

/// The record as the library holds it now; None once it is gone from it. As it was opened where
/// the library has not been read.
fn album() -> Option<Album> {
    let (key, opened) = with(|state| (state.key.clone(), state.album.clone()));
    let (tracks, _) = crate::songs::library();
    if tracks.is_empty() {
        return opened;
    }
    albums_of(&tracks).into_iter().find(|album| album.key == key)
}

fn owned(album: &Album) -> Vec<OwnedTrack> {
    album
        .tracks
        .iter()
        .map(|track| OwnedTrack {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            track_number: track.track,
            disc_number: track.disc,
        })
        .collect()
}

fn kept(path: &str) -> Option<Value> {
    ANSWERS.lock().unwrap_or_else(|p| p.into_inner()).get(path).cloned()
}

/// The record looked up, away from the window; its answer shown, where the page is still its.
fn look_up(window: &AppWindow) {
    let asking = ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    show(window);
    let Some(album) = album() else { return };
    let (name, artist, tracks) = (album.name.clone(), album.artist.clone(), owned(&album));
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let stopped = move || ASKING.load(Ordering::SeqCst) != asking;
        let mut found = Err(RestFailure::Failed);
        jukebox_logic::details::catalogues_until(&stopped, |brainz, _| {
            let get = |path: &str| {
                if let Some(answer) = kept(path) {
                    return Ok(answer);
                }
                let answer = brainz.get(path)?;
                ANSWERS.lock().unwrap_or_else(|p| p.into_inner()).insert(path.to_string(), answer.clone());
                Ok(answer)
            };
            found = find_album_rest(&name, artist.as_deref(), &tracks, &get);
        });
        let _ = slint::invoke_from_event_loop(move || {
            if ASKING.load(Ordering::SeqCst) != asking {
                return;
            }
            with(|state| state.found = Some(found));
            if let Some(window) = weak.upgrade() {
                show(&window);
            }
        });
    });
}

/// YouTube asked about the record, away from the window, where the page wants its list and it
/// has not been asked: its playlists searched for and read, each answer kept.
fn look_up_tube(window: &AppWindow) {
    let Some(album) = album() else { return };
    if with(|state| std::mem::replace(&mut state.tube_running, true)) {
        return;
    }
    let asking = TUBE_ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    let (name, artist, tracks) = (album.name.clone(), album.artist.clone(), owned(&album));
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let stopped = move || TUBE_ASKING.load(Ordering::SeqCst) != asking;
        let kept_or = |key: String, ask: &dyn Fn() -> Result<Vec<Video>, youtube::failure::Trouble>| {
            if let Some(answer) = TUBE.lock().unwrap_or_else(|p| p.into_inner()).get(&key).cloned() {
                return Ok(answer);
            }
            let answer = ask()?;
            TUBE.lock().unwrap_or_else(|p| p.into_inner()).insert(key, answer.clone());
            Ok(answer)
        };
        let search = |query: &str| kept_or(format!("search {query}"), &|| Ok(data::playlists(&innertube::search(query, innertube::PLAYLISTS_ONLY, 20, &stopped)?)));
        let read = |url: &str| {
            let id = url.split_once("list=").map_or("", |(_, id)| id).to_string();
            kept_or(format!("read {id}"), &|| Ok(data::results(&innertube::playlist(&id, &stopped)?, 500)))
        };
        let staged = weak.clone();
        let stage = move |stage: Stage| {
            let weak = staged.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if TUBE_ASKING.load(Ordering::SeqCst) != asking {
                    return;
                }
                with(|state| state.stage = Some(stage));
                if let Some(window) = weak.upgrade() {
                    show(&window);
                }
            });
        };
        let outcome = find_album_on_youtube(&name, artist.as_deref(), &tracks, &search, &read, &stopped, &stage);
        let _ = slint::invoke_from_event_loop(move || {
            if TUBE_ASKING.load(Ordering::SeqCst) != asking {
                return;
            }
            with(|state| {
                state.tube_running = false;
                state.stage = None;
                state.tube = (outcome != TubeOutcome::Stopped).then_some(outcome);
            });
            if let Some(window) = weak.upgrade() {
                show(&window);
            }
        });
    });
}

/// The library read again: what is here matched against the record again, from the answers
/// kept, MusicBrainz's and YouTube's list alike.
fn matched_again() {
    let Some(album) = album() else { return };
    let tracks = owned(&album);
    if matches!(with(|state| state.found.clone()), Some(Ok(_))) {
        let get = |path: &str| kept(path).ok_or(Failure::Unreachable);
        if let Ok(found) = find_album_rest(&album.name, album.artist.as_deref(), &tracks, &get) {
            with(|state| state.found = Some(Ok(found)));
        }
    }
    with(|state| {
        if let Some(TubeOutcome::Found(found)) = &mut state.tube {
            let listing: Vec<(u32, u32, String)> = found.tracks.iter().map(|t| (t.track.disc, t.track.position, t.track.title.clone())).collect();
            let held = match_tracks(&listing, &tracks);
            found.covered = held.iter().filter(|h| h.is_some()).count();
            for (track, have) in found.tracks.iter_mut().zip(held) {
                track.track.have = have;
            }
        }
    });
}

/// Whether MusicBrainz cannot say what the record is: none by this name, no one artist to ask
/// with, or one none of the library's tracks are on. Then YouTube is asked without being asked
/// for; not where MusicBrainz could not be reached, which is said.
fn stuck(state: &State) -> bool {
    match &state.found {
        Some(Ok(found)) => found.covered == 0,
        Some(Err(why)) => matches!(why, RestFailure::NotFound | RestFailure::Unnamed),
        None => false,
    }
}

fn wants_tube(state: &State) -> bool {
    state.asked.unwrap_or_else(|| stuck(state))
}

/// YouTube is being asked and has not answered.
fn pending(state: &State) -> bool {
    wants_tube(state) && state.tube.is_none()
}

/// The list to show (shown): YouTube's where it is wanted and found; MusicBrainz's where it has
/// one, unless YouTube is being asked for one MusicBrainz could not vouch for.
fn shown_of(state: &State) -> Option<Shown> {
    let words = &crate::words::library().rest;
    if wants_tube(state) {
        if let Some(TubeOutcome::Found(found)) = &state.tube {
            let whose = [found.playlist.title.as_str(), found.playlist.channel.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
            return Some(Shown {
                youtube: true,
                id: format!("youtube:{}", found.playlist.id),
                by_tracks: found.by == By::Tracks,
                tracks: found.tracks.iter().map(|t| (t.track.clone(), Some(t.video.clone()))).collect(),
                discs: 1,
                year: None,
                covered: found.covered,
                rivals: 0,
                source: crate::words::put(&words.source.youtube, &[("list", &whose)]),
            });
        }
    }
    let Some(Ok(found)) = &state.found else { return None };
    if pending(state) && state.asked != Some(true) {
        return None;
    }
    Some(Shown {
        youtube: false,
        id: format!("musicbrainz:{}", found.release.id),
        by_tracks: false,
        tracks: found.tracks.iter().map(|t| (t.clone(), None)).collect(),
        discs: found.discs,
        year: found.release.year,
        covered: found.covered,
        rivals: found.rivals,
        source: words.source.musicbrainz.clone(),
    })
}

/// Where on the record each of its tracks goes, as the download of it is to be filed.
fn places(album: &Album, shown: &Shown) -> Vec<Placement> {
    shown
        .tracks
        .iter()
        .map(|(track, _)| Placement {
            album: album.name.clone(),
            album_artist: album.album_artist.clone(),
            title: track.title.clone(),
            artist: track.artist.clone().or_else(|| album.artist.clone()),
            track: track.position,
            disc: (shown.discs > 1).then_some(track.disc),
            year: album.year.or(shown.year),
            genre: None,
        })
        .collect()
}

/// The tracks that are here put where the list has them: once for each showing of a list, and
/// only of one the library's own tracks vouch for. Undoing does not make it go over it again.
fn put_in_order(album: &Album, shown: &Shown) {
    let listing = Listing {
        youtube: shown.youtube,
        by_tracks: shown.by_tracks,
        covered: shown.covered,
        discs: shown.discs,
        tracks: shown.tracks.iter().map(|(t, _)| (t.disc, t.position, t.have.clone())).collect(),
    };
    if !vouched_for(&listing) || with(|state| state.order.as_ref().is_some_and(|(list, _, _)| *list == shown.id)) {
        return;
    }
    let Ok(db) = crate::db::open(&crate::settings::database()) else { return };
    let mut own = placed_by_app(&store::jobs(), &album.key);
    own.extend(with(|state| state.order.as_ref().map(|(_, _, own)| own.clone()).unwrap_or_default()));
    let owned: Vec<(String, Option<u32>, Option<u32>)> = album.tracks.iter().map(|t| (t.id.clone(), t.track, t.disc)).collect();
    let row_of = |id: &str| jukebox_logic::details::store::read(&db, id).ok().flatten();
    let moves = out_of_place(&listing, &owned, &row_of, &own);
    if !moves.is_empty() && jukebox_logic::details::store::place_tracks(&db, &moves, jukebox_logic::details::now_ms()).is_ok() {
        own.extend(moves.iter().map(|m| placed_key(&m.track_id, m.disc_number, m.track_number)));
        // The library shown again with its new places, once this showing is done.
        let _ = slint::invoke_from_event_loop(crate::songs::metadata_changed);
    }
    with(|state| state.order = Some((shown.id.clone(), moves, own)));
}

/// The order last put taken back; the list is not gone over again for having been undone.
fn undo() {
    let moves = with(|state| state.order.as_mut().map(|(_, moves, _)| std::mem::take(moves)).unwrap_or_default());
    if moves.is_empty() {
        return;
    }
    if let Ok(db) = crate::db::open(&crate::settings::database()) {
        if jukebox_logic::details::store::unplace_tracks(&db, &moves).is_ok() {
            let _ = slint::invoke_from_event_loop(crate::songs::metadata_changed);
        }
    }
}

/// What a row is: here already, on its way (nothing to tick while it is), or the user's to tick.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Have,
    Busy,
    Open,
}

/// What a missing track's row says under its name, and whether it is bad news (saidOf).
fn said_of(job: Option<&Value>) -> (Kind, String, bool) {
    let words = &crate::words::library().rest;
    let Some(state) = slot_state(job) else { return (Kind::Open, String::new(), false) };
    let job = job.expect("a state is a job's");
    match state {
        SlotState::Waiting => (Kind::Busy, words.waiting.clone(), false),
        SlotState::Searching => (Kind::Busy, words.searching.clone(), false),
        SlotState::Fetching => (Kind::Busy, youtube::status_label(job), false),
        SlotState::Here => (Kind::Have, youtube::status_label(job), false),
        SlotState::NotFound => (Kind::Open, words.no_match.clone(), true),
        SlotState::Stopped => {
            let failed = job.get("status").and_then(Value::as_str) == Some("failed");
            let text = youtube::error_text(job, "error", "errorCode").unwrap_or_else(|| youtube::status_label(job));
            (Kind::Open, text, failed)
        }
    }
}

/// Each row's place, its track and video, and how it is getting on.
struct RowNow {
    slot: String,
    place: Placement,
    track: RestTrack,
    video: Option<Video>,
    kind: Kind,
    status: String,
    bad: bool,
}

fn rows_now(album: &Album, shown: &Shown, jobs: &[Value], key: &str) -> Vec<RowNow> {
    let places = places(album, shown);
    let queued = jobs_for_places(jobs, key, &places);
    let done = youtube::status_label(&json!({"status": "done"}));
    shown
        .tracks
        .iter()
        .zip(places)
        .map(|((track, video), place)| {
            let slot = place.slot();
            // A video here already or on its way for some other reason, downloaded by hand before
            // the record was looked up: the queue answers a second asking with that job.
            let twin = video.as_ref().and_then(|v| job_for_video(jobs, &v.id)).filter(|job| matches!(slot_state(Some(job)), Some(SlotState::Here | SlotState::Fetching)));
            let (kind, status, bad) = if track.have.is_some() { (Kind::Have, done.clone(), false) } else { said_of(queued.get(&slot).copied().or(twin)) };
            RowNow { slot, place, track: track.clone(), video: video.clone(), kind, status, bad }
        })
        .collect()
}

/// The page as things stand: the record's tracks and how each is getting on, or why there are
/// none, and the bar along its foot.
fn show(window: &AppWindow) {
    let rest = window.global::<AlbumRest>();
    let words = crate::words::library().rest.clone();
    rest.set_head(CardAction::default());
    rest.set_links(ModelRc::default());
    rest.set_footed(false);
    rest.set_loading(false);
    let empty = |text: &str| {
        rest.set_cards(ModelRc::default());
        rest.set_empty(text.into());
    };
    let Some(album) = album() else {
        rest.set_note("".into());
        return empty(&words.failed.gone);
    };
    // YouTube asked where the page wants its list.
    if with(|state| pending(state) && !state.tube_running) {
        look_up_tube(window);
    }
    let (shown, pending, stage) = with(|state| (shown_of(state), pending(state), state.stage));
    let (tube, found) = with(|state| (state.tube.clone(), state.found.clone()));
    let passing = matches!(found, Some(Err(RestFailure::Offline | RestFailure::Throttled | RestFailure::Failed)));
    let failed_said = |why: &RestFailure| match why {
        RestFailure::Unnamed => words.failed.unnamed.clone(),
        RestFailure::NotFound => words.failed.not_found.clone(),
        RestFailure::Offline => words.failed.offline.clone(),
        RestFailure::Throttled => words.failed.throttled.clone(),
        RestFailure::Failed => words.failed.failed.clone(),
    };
    let tube_said = |outcome: &TubeOutcome| match outcome {
        TubeOutcome::Failed(trouble) => Some(trouble.failure.said()).filter(|s| !s.is_empty()).unwrap_or_else(|| words.failed.tube.clone()),
        _ => words.tube_not_found.clone(),
    };
    let wants = with(|state| wants_tube(state));
    let trouble = tube.as_ref().filter(|outcome| wants && !matches!(outcome, TubeOutcome::Found(_)));
    // The way to the other list: to YouTube from MusicBrainz's, unless YouTube has just said it
    // has nothing, and from MusicBrainz being out of reach; back only where MusicBrainz had one.
    let other = if pending {
        None
    } else if shown.as_ref().is_some_and(|s| s.youtube) {
        matches!(found, Some(Ok(_))).then_some("musicbrainz")
    } else if shown.is_some() {
        (trouble.is_none() || matches!(trouble, Some(TubeOutcome::Failed(_)))).then_some("youtube")
    } else {
        (passing && trouble.is_none()).then_some("youtube")
    };
    let mut links: Vec<(&'static str, String)> = Vec::new();
    if let Some(other) = other {
        links.push((other, if other == "youtube" { words.other.youtube.clone() } else { words.other.musicbrainz.clone() }));
    }
    let Some(shown) = shown else {
        // What is said in place of a list, and whether asking again could be answered otherwise.
        let notice: Option<(String, Option<&'static str>)> = if pending {
            None
        } else if let Some(trouble) = trouble {
            Some(match trouble {
                TubeOutcome::Failed(_) => (tube_said(trouble), Some("tube")),
                TubeOutcome::Unnamed => (words.failed.unnamed.clone(), None),
                _ if matches!(found, Some(Err(RestFailure::NotFound))) => (words.failed.neither.clone(), None),
                _ => (words.tube_not_found.clone(), passing.then_some("musicbrainz")),
            })
        } else {
            found.as_ref().and_then(|found| found.as_ref().err()).map(|why| (failed_said(why), passing.then_some("musicbrainz")))
        };
        rest.set_note(album.name.as_str().into());
        let looking = if pending {
            if stage == Some(Stage::Reading) { words.reading_tube.clone() } else { words.looking_tube.clone() }
        } else {
            words.looking.clone()
        };
        let (text, again) = notice.unwrap_or((looking, None));
        with(|state| state.again = again);
        if again.is_some() {
            rest.set_head(CardAction { label: words.try_again.as_str().into(), kind: ButtonKind::Secondary, ..CardAction::default() });
        }
        set_links(&rest, links);
        return empty(&text);
    };
    with(|state| state.again = None);
    if !pending {
        put_in_order(&album, &shown);
    }
    let key = with(|state| state.key.clone());
    let jobs = store::jobs();
    let rows = rows_now(&album, &shown, &jobs, &key);
    let unsure = shown.covered == 0;
    let mut cards: Vec<Vec<CardRowData>> = Vec::new();
    let mut slots: Vec<Vec<(String, String)>> = Vec::new();
    let (mut missing, mut ticked) = (0, 0);
    let mut disc = None;
    for row in &rows {
        missing += usize::from(row.kind != Kind::Have);
        let on = row.kind == Kind::Open && with(|state| state.choice.get(&row.slot).copied()).unwrap_or(!unsure);
        ticked += usize::from(on);
        // A card to a disc, on a record of more than one, its number over its first row.
        let heading = shown.discs > 1 && disc.replace(row.track.disc) != Some(row.track.disc);
        if heading || cards.is_empty() {
            cards.push(Vec::new());
            slots.push(Vec::new());
        }
        let detail = [jukebox_logic::youtube::view::duration_label(row.track.length_sec), row.track.artist.clone().unwrap_or_default()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let open = row.kind == Kind::Open;
        cards.last_mut().expect("a card").push(CardRowData {
            caption: if heading { words.disc.say(i64::from(row.track.disc)).into() } else { "".into() },
            title: format!("{}. {}", row.track.position, row.track.title).into(),
            subtitle: detail.into(),
            extra: row.status.as_str().into(),
            extra_bad: row.bad,
            choice: open,
            on,
            shape: CheckShape::Box,
            pressable: open,
            said: if open { words.ticks.as_str().into() } else { "".into() },
            link: if open { words.by_hand.as_str().into() } else { "".into() },
            ..CardRowData::default()
        });
        let query = [row.place.artist.clone().unwrap_or_default(), row.place.title.clone()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        slots.last_mut().expect("a card's places").push((row.slot.clone(), query));
    }
    let total = shown.tracks.len() as i64;
    let release = match album.year.or(shown.year) {
        Some(year) => crate::words::put(&words.release_year.say(total), &[("year", &year.to_string())]),
        None => words.release.say(total),
    };
    let have = if missing == 0 { words.complete.clone() } else { words.have.say2(total - missing as i64, total) };
    let mut note = vec![album.name.clone(), shown.source.clone(), format!("{release} · {have}")];
    let moved = with(|state| state.order.as_ref().filter(|(list, _, _)| *list == shown.id).map_or(0, |(_, moves, _)| moves.len()));
    if moved > 0 {
        note.push(words.ordered.say(moved as i64));
        links.push(("undo", words.undo_order.clone()));
    }
    if unsure {
        note.push(words.unsure.clone());
    }
    if shown.youtube && !shown.by_tracks {
        note.push(words.on_trust.clone());
    }
    if shown.rivals > 0 {
        note.push(words.rivals.clone());
    }
    // Under MusicBrainz's list, what came of asking YouTube as well.
    if let Some(trouble) = trouble.filter(|_| !shown.youtube) {
        if !matches!(trouble, TubeOutcome::Unnamed) {
            note.push(tube_said(trouble));
        }
    }
    rest.set_note(note.join("\n").into());
    rest.set_empty("".into());
    set_links(&rest, links);
    let cards: Vec<ListCardData> = cards.into_iter().map(|rows| ListCardData { rows: ModelRc::new(VecModel::from(rows)), ..ListCardData::default() }).collect();
    crate::models::put_cards(rest.get_cards(), cards, |cards| rest.set_cards(cards));
    let waiting = !unsought(&jobs, &key).is_empty();
    let mut foot = Vec::new();
    let mut actions = Vec::new();
    if waiting {
        foot.push("stop");
        actions.push(CardAction { label: words.stop.as_str().into(), kind: ButtonKind::Secondary, ..CardAction::default() });
    }
    foot.push("download");
    actions.push(CardAction {
        label: if ticked > 0 { words.download.say(ticked as i64) } else { words.nothing_ticked.clone() }.into(),
        kind: ButtonKind::Primary,
        disabled: ticked == 0,
        ..CardAction::default()
    });
    rest.set_footed(missing > 0);
    let bar = FootBarData {
        text: "".into(),
        note: with(|state| state.refused.clone()).unwrap_or_default().into(),
        actions: ModelRc::new(VecModel::from(actions)),
    };
    rest.set_foot(crate::models::kept(rest.get_foot(), bar));
    with(|state| {
        state.slots = slots;
        state.foot = foot;
    });
}

fn set_links(rest: &AlbumRest, links: Vec<(&'static str, String)>) {
    let actions: Vec<CardAction> = links.iter().map(|(_, said)| CardAction { label: said.as_str().into(), ..CardAction::default() }).collect();
    rest.set_links(ModelRc::new(VecModel::from(actions)));
    with(|state| state.links = links.into_iter().map(|(key, _)| key).collect());
}

/// The ticked tracks asked of the queue, MP3 as the phone asks them: off a playlist each its
/// video, off the catalogue each by name; their ticks taken off, the rows saying from then on how
/// each is getting on.
fn download(window: &AppWindow) {
    let Some(album) = album() else { return };
    let Some(shown) = with(|state| shown_of(state)) else { return };
    let key = with(|state| state.key.clone());
    let rows = rows_now(&album, &shown, &store::jobs(), &key);
    let unsure = shown.covered == 0;
    let mut refused = None;
    for row in rows.iter().filter(|row| row.kind == Kind::Open) {
        if !with(|state| state.choice.get(&row.slot).copied()).unwrap_or(!unsure) {
            continue;
        }
        with(|state| state.choice.insert(row.slot.clone(), false));
        let sent = match &row.video {
            Some(video) => store::enqueue(download_for(video, &row.place), "mp3"),
            None => store::enqueue_find(find_for(&row.place, row.track.length_sec), "mp3", None, false, false),
        };
        if let Err(trouble) = sent {
            refused = Some(trouble.failure.said());
        }
    }
    with(|state| state.refused = refused);
    show(window);
}

/// The record's downloads not looked for yet given up on; one being looked for is seen through.
fn stop(window: &AppWindow) {
    let key = with(|state| state.key.clone());
    for id in unsought(&store::jobs(), &key) {
        store::cancel(&id);
    }
    show(window);
}

#[cfg(test)]
mod tests {
    use slint::{ComponentHandle, Model};

    use jukebox_logic::album::rest::{AlbumRest as Found, Pressing, RestTrack};

    use super::{State, show, with};
    use crate::sections::View;
    use crate::AlbumRest;

    fn track(disc: u32, position: u32, title: &str, have: Option<&str>) -> RestTrack {
        RestTrack { disc, position, title: title.into(), length_sec: Some(185.), artist: None, have: have.map(str::to_string) }
    }

    /// A record of two discs, one of its four tracks here: a card to each disc, its number over
    /// it; the missing three ticked to be downloaded, one taken off by a press of its row; the
    /// one here not to be ticked; the button along the foot counting the ticked.
    #[test]
    fn the_missing_tracks_of_a_record_are_ticked_to_be_downloaded() {
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = crate::sections::zoom_tests::library(&folder, View::Albums, false);
        let album = sections.album_at(0).expect("a record");
        super::connect(&window);
        let found = Found {
            group_id: "rg".into(),
            release: Pressing { id: "r".into(), title: album.name.clone(), artist: "Artist".into(), year: Some(2014) },
            discs: 2,
            tracks: vec![track(1, 1, "One", Some(&album.tracks[0].id)), track(1, 2, "Two", None), track(2, 1, "Three", None), track(2, 2, "Four", None)],
            covered: 1,
            rivals: 0,
        };
        with(|state| {
            *state = State { key: album.key.clone(), album: Some(album.clone()), found: Some(Ok(found)), ..State::default() };
        });
        show(&window);
        let rest = window.global::<AlbumRest>();
        let cards = rest.get_cards();
        assert_eq!(cards.row_count(), 2, "a card to a disc");
        let rows = |card: usize| cards.row_data(card).unwrap().rows.iter().collect::<Vec<_>>();
        assert!(!rows(0)[0].caption.is_empty() && !rows(1)[0].caption.is_empty(), "each disc's number over it");
        assert!(!rows(0)[0].choice, "the one here is not to be ticked");
        assert!(rows(0)[1].on && rows(1)[0].on && rows(1)[1].on, "the missing ticked");
        assert!(rest.get_footed());
        let download = || rest.get_foot().actions.iter().last().unwrap();
        assert!(download().label.contains('3'), "{}", download().label);
        rest.invoke_row_pressed(1, 1);
        let cards = rest.get_cards();
        assert!(!cards.row_data(1).unwrap().rows.row_data(1).unwrap().on, "taken off");
        assert!(download().label.contains('2'), "{}", download().label);
        assert!(rest.get_note().contains(&*album.name));
    }

    /// The record as YouTube's playlist has it: its videos the rows, the library's tracks put in
    /// its order (the second here, numbered first) and undone; the way back to MusicBrainz's
    /// list offered where it had one; a missing row searched for by hand.
    #[test]
    fn the_record_read_off_youtube_puts_the_tracks_in_its_order() {
        use jukebox_logic::album::youtube::{By, Playlist, TubeAlbum, TubeOutcome, TubeTrack};
        use jukebox_logic::youtube::data::Video;
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = crate::sections::zoom_tests::library(&folder, View::Albums, false);
        let album = sections.album_at(0).expect("a record");
        super::connect(&window);
        // Its second song first on the playlist, and a song it has not got.
        let tube = |position: u32, title: &str, have: Option<&str>| TubeTrack {
            track: track(1, position, title, have),
            video: Video { id: format!("vid{position:08}"), url: format!("https://www.youtube.com/watch?v=vid{position:08}"), title: title.into(), duration: Some(185.), ..Video::default() },
        };
        let second = &album.tracks[1];
        let found = TubeAlbum {
            playlist: Playlist { id: "OLAK5uy_x".into(), url: "https://www.youtube.com/playlist?list=OLAK5uy_x".into(), title: album.name.clone(), channel: "Artist".into() },
            by: By::Tracks,
            tracks: vec![tube(1, &second.title, Some(&second.id)), tube(2, "Elsewhere", None)],
            covered: 1,
        };
        with(|state| {
            *state = State { key: album.key.clone(), album: Some(album.clone()), asked: Some(true), tube: Some(TubeOutcome::Found(found)), ..State::default() };
        });
        let rest = window.global::<AlbumRest>();
        rest.set_page(true);
        show(&window);
        assert_eq!(rest.get_cards().row_count(), 1);
        let db = || crate::db::open(&crate::settings::database()).unwrap();
        let number = || jukebox_logic::details::store::read(&db(), &second.id).unwrap().and_then(|row| row.track_number);
        assert_eq!(number(), Some(1), "put in the playlist's order");
        let links = || rest.get_links().iter().map(|l| l.label.to_string()).collect::<Vec<_>>();
        assert_eq!(links().len(), 1, "Undo; no other list to go back to, MusicBrainz having none");
        rest.invoke_link_pressed(0);
        assert_eq!(number(), None, "undone");
        let row = rest.get_cards().row_data(0).unwrap().rows.row_data(1).unwrap();
        assert!(row.choice && row.on && !row.link.is_empty(), "the missing one ticked, and searched for by hand");
        // Its link clicked as a mouse clicks it: the search asked for, the row left as it was
        // (the link inside the row ticked the row and did nothing else).
        let asked = std::rc::Rc::new(std::cell::Cell::new(None));
        let told = asked.clone();
        rest.on_row_link(move |card, row| told.set(Some((card, row))));
        let link = i_slint_backend_testing::ElementQuery::from_root(&window)
            .match_accessible_label(row.link.as_str())
            .find_first()
            .expect("the link drawn");
        link.mock_single_click(slint::platform::PointerEventButton::Left);
        assert_eq!(asked.get(), Some((0, 1)), "the search asked for");
        assert!(rest.get_cards().row_data(0).unwrap().rows.row_data(1).unwrap().on, "the row not ticked off");
    }
}
