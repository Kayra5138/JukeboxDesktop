//! Both devices, one control, the window's side (docs/sync-protocol.md §7.4 `linked`;
//! the logic is jukebox_logic's `sync::linked`). Until it is let go, what is done on
//! either device plays on both at the same moment. The phone owns the queue: what is done here
//! by hand is asked of it (`wants`, from the player's own presses in playing.rs) and not done
//! here, but for a pause, made at once too; what it then says (`linked`) is followed here
//! (`follow`): its song started at the moment it sets, less this computer's latency, as a start
//! together is (together.rs); its queue from that song; its fades, and its crossfade where it
//! begins its own (`crossfade_of`), so that both mix a song's end alike. A song not here is
//! fetched first, the phone told (`no fetching`) and told again once it is (`ready`); the next
//! three of its window are fetched ahead. A tape, Let go, the phone's `unlink` or the phone gone
//! ends it; both play on by themselves. Started from the strip of what the phone plays (what it
//! plays goes on) or from the bar's menu (what plays here goes on).

use std::cell::RefCell;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::audio::transitions::Transitions;
use crate::sync::linked::{Linked, Want};
use crate::sync::server::{Fetching, Theirs};
use crate::{AppWindow, handoff, playing};

/// How many songs after the one playing are fetched ahead where they are not here (§7.4).
const AHEAD: usize = 3;
/// How long the phone may play another song than here, without a start, before this computer
/// goes to it: one went on at a song's end a moment before the other.
const MISMATCH_WAIT: Duration = Duration::from_millis(1500);

/// Linked with phone [peer], named [device]; its latest word, none until it has said one.
#[derive(Debug, Clone)]
struct Link {
    peer: String,
    device: String,
    last: Option<Linked>,
}

#[derive(Default)]
struct State {
    link: Option<Link>,
    /// The song of a `linked` start being fetched first, by sid: `ready` said once it is here.
    fetching_first: Option<String>,
    /// Songs of the window asked for ahead, each once.
    asked_ahead: Vec<String>,
    /// A look again at the phone playing another song, a moment on.
    looking: Option<slint::Timer>,
    /// The moment what plays is told once it plays.
    answering: Option<slint::Timer>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

/// Whether this computer is linked with a phone.
pub fn is_linked() -> bool {
    with(|state| state.link.is_some())
}

/// The phone linked with, and its name.
pub fn with_whom() -> Option<(String, String)> {
    with(|state| state.link.as_ref().map(|link| (link.peer.clone(), link.device.clone())))
}

/// The phone's transitions while linked (§7.4: both use its fades), once it has said them.
pub fn transitions() -> Option<Transitions> {
    with(|state| state.link.as_ref()?.last.as_ref().map(Linked::transitions))
}

/// Whether the phone's queue is shuffled, as it last said.
pub fn shuffled() -> bool {
    with(|state| state.link.as_ref().and_then(|link| link.last.as_ref()).is_some_and(|last| last.shuffle))
}

/// The crossfade out of song [track] as the phone booked it (start and length in seconds), where
/// it is the song the phone last said it plays; none: gapless.
pub fn crossfade_of(track: &str) -> Option<(f64, f64)> {
    with(|state| {
        let last = state.link.as_ref()?.last.as_ref()?;
        (last.tracks.first()?.as_deref() == Some(track)).then(|| last.crossfade()).flatten()
    })
}

/// What is played of [track] while linked, by the phone's word (§5.4): its trim there, or all of
/// it; none where not linked, or the song is not in the phone's window.
pub fn trim_of(track: &crate::library::Track) -> Option<Option<crate::trim::Trim>> {
    let said = with(|state| state.link.as_ref()?.last.as_ref()?.trim_of(&track.id))?;
    Some(said.and_then(|trim| trim.within(track.duration_sec)))
}

/// [want] done here by hand while linked: asked of the phone, which answers with what both do.
/// True where it was (and is not to be done here).
pub fn wants(want: Want) -> bool {
    if !crate::together::by_hand_now() {
        return false;
    }
    let Some((peer, _)) = with_whom() else { return false };
    crate::sync::with_server(|server| server.want(&peer, want));
    true
}

fn connected_phone() -> Option<(String, String)> {
    crate::sync::with_server(|server| {
        let peer = server.status().peers.into_iter().find(|peer| peer.connected)?;
        Some((peer.id, peer.name))
    })
    .flatten()
}

/// Whether Play on both devices can be offered from the bar: a phone connected, something in the
/// player, not linked already.
pub fn can_link_here() -> bool {
    !is_linked() && connected_phone().is_some() && playing::onward().is_some()
}

/// The phone's name as its latest `now` says it, else as it was paired.
fn device_of(peer: &str, paired: &str) -> String {
    let theirs = crate::sync::with_server(|server| server.theirs()).unwrap_or_default();
    theirs
        .into_iter()
        .find(|theirs| theirs.peer == peer)
        .and_then(|theirs| theirs.now.device.filter(|device| !device.is_empty()))
        .unwrap_or_else(|| paired.to_string())
}

fn begin_link(window: &AppWindow, peer: String, paired: &str) {
    let device = device_of(&peer, paired);
    // Playing together is a part of it now.
    crate::together::play_apart_quietly();
    with(|state| {
        state.link = Some(Link { peer, device, last: None });
        state.asked_ahead.clear();
    });
    handoff::shown(window);
}

/// Play on both devices from the bar's menu: what plays here goes on, on both (§7.4 `link` with
/// its songs).
pub fn link_here(window: &AppWindow) {
    let (Some((peer, name)), Some((queue, at))) = (connected_phone(), playing::onward()) else { return };
    let tape = playing::tracks_of(&[queue.first().cloned()]).pop().flatten().is_some_and(|track| playing::is_tape(&track));
    if tape {
        return crate::notice::tell(window, &crate::words::own("syncNotHanded"), true);
    }
    let live = playing::live();
    let want = Want::Link {
        tracks: queue,
        index: 0,
        pos: (at * 1000.).round() as i64,
        at: crate::library::now_ms(),
        playing: live.is_some_and(|live| live.playing),
    };
    crate::sync::with_server(|server| server.want(&peer, want));
    begin_link(window, peer, &name);
}

/// Song [track] played on both devices from its start (a song's On the phone): played here and
/// linked with it (`link` naming it, the phone joining it); already linked, asked of the phone as
/// any song chosen here is (`play.these`). False where no phone is connected.
pub fn play_on_both(window: &AppWindow, track: crate::library::Track) -> bool {
    if connected_phone().is_none() {
        return false;
    }
    let linked = is_linked();
    playing::play_list(window, vec![track], 0);
    if !linked {
        link_here(window);
    }
    true
}

/// Play on both devices from the strip of what the phone plays: what plays there goes on, on
/// both (§7.4 `link` without songs).
pub fn link_there(window: &AppWindow, theirs: &Theirs) {
    crate::sync::with_server(|server| server.want(&theirs.peer, Want::LinkThere));
    begin_link(window, theirs.peer.clone(), &theirs.name);
}

/// The phone asks to be linked (`do link`): what it plays goes on; its `linked` follows.
pub fn asked(window: &AppWindow, peer: &str) {
    let name = crate::sync::with_server(|server| server.status().peers.into_iter().find(|p| p.id == peer).map(|p| p.name)).flatten();
    begin_link(window, peer.to_string(), &name.unwrap_or_default());
}

/// Let go (the strip, the bar's menu, a tape begun here): the phone told; both play on.
pub fn let_go(window: &AppWindow) {
    if let Some(link) = end(window) {
        crate::sync::with_server(|server| server.want(&link.peer, Want::Unlink));
    }
}

/// The phone let go (`do unlink`), or went: both play on, each by itself.
pub fn let_go_there(window: &AppWindow, peer: &str) {
    if with_whom().is_some_and(|(linked, _)| linked == peer) {
        end(window);
    }
}

fn end(window: &AppWindow) -> Option<Link> {
    let link = with(|state| {
        state.looking = None;
        state.answering = None;
        state.fetching_first = None;
        state.link.take()
    })?;
    // This computer's own fades again, and its own way of going on at the queue's end.
    playing::transitions_changed(crate::audio::transitions::Transitions::read(&crate::places::transitions()));
    crate::together::quietly(|| playing::music_speed_to(crate::audio::music_speed::MusicSpeed::read(&crate::places::music_speed())));
    handoff::shown(window);
    Some(link)
}

/// What the phones play changed: linked with one that has gone, let go of.
pub fn theirs_changed(window: &AppWindow, theirs: &[Theirs]) {
    if let Some((peer, _)) = with_whom()
        && !theirs.iter().any(|theirs| theirs.peer == peer)
    {
        end(window);
    }
}

/// The phone's state (`linked`), followed here: done without being asked back of it.
pub fn follow(window: &AppWindow, linked: Linked) {
    let known = with(|state| {
        let link = state.link.as_mut()?;
        if link.peer != linked.peer {
            return None;
        }
        // An older word come late is passed over; one from a phone that started again is not.
        if link.last.as_ref().is_some_and(|last| linked.rev < last.rev && last.rev - linked.rev < 1000) {
            return None;
        }
        link.last = Some(linked.clone());
        Some(())
    });
    if known.is_none() {
        // A phone that linked without this computer having heard its `link`: linked now.
        if !is_linked() {
            asked(window, &linked.peer);
            with(|state| {
                if let Some(link) = state.link.as_mut() {
                    link.last = Some(linked.clone());
                }
            });
        } else {
            return;
        }
    }
    crate::together::quietly(|| follow_here(window, &linked));
    fetch_ahead(&linked);
    handoff::shown(window);
}

fn follow_here(window: &AppWindow, linked: &Linked) {
    playing::transitions_changed(linked.transitions());
    playing::music_speed_to(crate::audio::music_speed::MusicSpeed { speed: linked.speed as f32, pitch: linked.pitch as f32 });
    let Some(sid) = linked.sid.clone() else {
        return playing::set_playing(window, false);
    };
    let first = linked.tracks.first().cloned().flatten();
    let Some(first) = first.filter(|first| playing::tracks_of(&[Some(first.clone())]).pop().flatten().is_some()) else {
        return fetch_first(linked, &sid);
    };
    let found: Vec<_> = playing::tracks_of(&linked.tracks).into_iter().flatten().collect();
    if linked.start.is_some() {
        return start(window, linked, found);
    }
    // No start: the same song plays on, what comes after it and the flags taken; paused where
    // the phone paused.
    if playing::current_id().as_deref() == Some(first.as_str()) {
        playing::follow_queue(window, found);
        with(|state| state.looking = None);
        if !linked.playing {
            playing::pause_at(window, linked.pos as f64 / 1000.);
        }
        return;
    }
    // Another song than here: one went on at its end a moment before the other. Looked at
    // again a moment on; still another, it is gone to where the phone is.
    if with(|state| state.looking.is_some()) {
        return;
    }
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, MISMATCH_WAIT, move || {
        with(|state| state.looking = None);
        let Some(window) = weak.upgrade() else { return };
        let Some(last) = with(|state| state.link.as_ref().and_then(|link| link.last.clone())) else { return };
        let first = last.tracks.first().cloned().flatten();
        if first.is_none() || playing::current_id() == first {
            return;
        }
        let theirs = crate::sync::with_server(|server| server.theirs()).unwrap_or_default();
        let pos = theirs.iter().find(|theirs| theirs.peer == last.peer).map_or(last.pos, |theirs| theirs.now.pos_at(crate::library::now_ms()));
        let found: Vec<_> = playing::tracks_of(&last.tracks).into_iter().flatten().collect();
        crate::together::quietly(|| {
            playing::play_from(&window, found, 0, pos as f64 / 1000.);
            if !last.playing {
                playing::set_playing(&window, false);
            }
        });
    });
    with(|state| state.looking = Some(timer));
}

/// A `linked` start: its song from `pos`, handed to the card at `start` less this computer's
/// latency; paused there where the phone is paused.
fn start(window: &AppWindow, linked: &Linked, found: Vec<crate::library::Track>) {
    let latency = crate::audio::player::output_latency_ms().unwrap_or(0);
    let now = crate::library::now_ms();
    let Some(begin) = linked.begin(now, latency) else { return };
    let seconds = begin.pos as f64 / 1000.;
    if !linked.playing {
        // Loaded where it is, held, and paused there: nothing heard.
        let far = Instant::now() + Duration::from_secs(3600);
        playing::play_held(window, found, 0, seconds, far, now + 3_600_000);
        playing::set_playing(window, false);
        return;
    }
    let at = Instant::now() + Duration::from_millis(begin.wait as u64);
    playing::play_held(window, found, 0, seconds, at, now + begin.wait);
    // Told once it plays (§7.3: `now` once playing).
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(begin.wait as u64 + latency.max(0) as u64 + 50), || {
        handoff::playing_changed(true);
    });
    with(|state| state.answering = Some(timer));
}

/// The song of a start not here: fetched first, the phone told it is (`no fetching`), and
/// `ready` once it has come; the phone then sets a new start.
fn fetch_first(linked: &Linked, sid: &str) {
    if with(|state| state.fetching_first.as_deref() == Some(sid)) {
        return;
    }
    let song = crate::sync::with_server(|server| server.held_song(sid)).flatten();
    let fetching = song.is_some_and(|song| crate::sync::with_server(|server| server.fetch_first(&linked.peer, song)).unwrap_or(false));
    if !fetching {
        crate::sync::with_server(|server| server.refuse(&linked.peer, "the song is not on this computer"));
        return;
    }
    with(|state| state.fetching_first = Some(sid.to_string()));
    crate::sync::with_server(|server| server.fetching_first(&linked.peer, sid));
}

/// The next songs of the phone's window not here, fetched ahead (§7.4 prefetch), each once.
fn fetch_ahead(linked: &Linked) {
    let lacking: Vec<String> = linked
        .sids
        .iter()
        .zip(&linked.tracks)
        .skip(1)
        .take(AHEAD)
        .filter(|(_, track)| track.is_none())
        .map(|(sid, _)| sid.clone())
        .filter(|sid| with(|state| !state.asked_ahead.contains(sid)))
        .collect();
    for sid in lacking {
        with(|state| state.asked_ahead.push(sid.clone()));
        if let Some(song) = crate::sync::with_server(|server| server.held_song(&sid)).flatten() {
            crate::sync::with_server(|server| server.fetch(&linked.peer, vec![song]));
        }
    }
}

/// How fetching goes: the song of a start, once it has come, said `ready` (the library read
/// again first, for it to be found).
pub fn fetching(window: &AppWindow, fetching: &Fetching) {
    if !fetching.ended {
        return;
    }
    let Some((peer, _)) = with_whom().filter(|(peer, _)| *peer == fetching.peer) else { return };
    let Some(sid) = with(|state| state.fetching_first.take()) else { return };
    if crate::sync::with_server(|server| server.track_of(&sid)).flatten().is_none() {
        crate::sync::with_server(|server| server.refuse(&peer, "the song is not on this computer"));
        return;
    }
    let weak = window.as_weak();
    crate::songs::read_again(move |_| {
        if weak.upgrade().is_some() {
            crate::sync::with_server(|server| server.ready(&peer, &sid));
        }
    });
}

#[cfg(test)]
pub fn set_linked(peer: Option<(&str, &str)>) {
    with(|state| state.link = peer.map(|(peer, device)| Link { peer: peer.into(), device: device.into(), last: None }));
}
