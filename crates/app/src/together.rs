//! Both at once, the window's side (docs/sync-protocol.md §7.3 `together`, agreed with the phone;
//! the logic is jukebox_logic's `sync::live`): the phone asks this computer to play its
//! song from a place at a moment set on this computer's clock, and both play it then. The phone
//! does the clock's work and puts right any drift; this computer only starts where and when it
//! is told, less its own output latency (`Together::begin`), handed to the card at that moment
//! by the player (`playing::play_held`); a song it already plays is moved only where it is more
//! than 40 ms out (`playing::seek_at`). While together, a pause, a play, a seek, Next or Previous
//! done here by hand is asked of the phone too (`by_hand`, before it is done here, so that the
//! phone hears it before the `now` that says it), and what the phone asks is done here without
//! being asked back (`quietly`). Another song begun here by hand, Play apart on the strip, the
//! phone's `apart`, the phone gone or playing another song for a while ends it. The strip of what
//! the phone plays says so meanwhile (handoff.rs).

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::AppWindow;
use crate::sync::live::{self, Command, Together};
use crate::sync::server::{Fetching, Theirs};
use crate::{handoff, playing};

/// How long the phone may play another song than this computer before they are apart: a step
/// both take is heard on one side a moment before the other.
const MISMATCH_WAIT: Duration = Duration::from_secs(2);
/// How long after a `do` sent from here a `no` is taken as its answer, not said as a failure (a
/// phone that does not know `apart` yet answers it so).
const ANSWER_WAIT_MS: i64 = 3000;

/// Playing together with phone [peer], named [device].
#[derive(Debug, Clone, PartialEq)]
pub struct With {
    pub peer: String,
    pub device: String,
}

#[derive(Default)]
struct State {
    with: Option<With>,
    /// Asked to play together, its song being fetched first.
    waiting: Option<Together>,
    /// A look again at a phone playing another song, a moment on.
    looking: Option<slint::Timer>,
    /// The moment the phone is told what plays once it plays here.
    answering: Option<slint::Timer>,
    /// When a `do` was last sent from here.
    asked_at: i64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// How deep in doing what the phone asked (or the player did by itself) this is: nothing done
    /// meanwhile is asked of the phone.
    static QUIET: Cell<u32> = const { Cell::new(0) };
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

/// The phone this computer plays together with, if any.
pub fn with_whom() -> Option<With> {
    with(|state| state.with.clone())
}

/// [work] done without what it does being asked of the phone: what the phone itself asked.
pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
    QUIET.with(|quiet| quiet.set(quiet.get() + 1));
    let done = work();
    QUIET.with(|quiet| quiet.set(quiet.get() - 1));
    done
}

/// Whether what is done now is done by hand here: not quietly.
pub fn by_hand_now() -> bool {
    QUIET.with(Cell::get) == 0
}

/// [command] done here by hand (pause, play, seek, next, previous): asked of the phone too
/// while the two play together.
pub fn by_hand(command: Command) {
    let Some(together) = with_whom().filter(|_| by_hand_now()) else { return };
    send(&together.peer, &command);
}

fn send(peer: &str, command: &Command) {
    with(|state| state.asked_at = crate::library::now_ms());
    crate::sync::with_server(|server| server.do_there(peer, command));
}

/// Another song begun here by hand: no longer together, and the phone told (`apart`).
pub fn new_song_by_hand(window: &AppWindow) {
    if by_hand_now() && with_whom().is_some() {
        play_apart(window);
    }
}

/// Play apart (the strip): ended here, and the phone told.
pub fn play_apart(window: &AppWindow) {
    if let Some(together) = end() {
        send(&together.peer, &Command::Apart);
    }
    handoff::shown(window);
}

/// Ended here without a word to the phone: linked now (linked.rs), which takes it over.
pub fn play_apart_quietly() {
    end();
}

/// The phone said `apart`: ended here.
pub fn apart_asked(window: &AppWindow, peer: &str) {
    if with_whom().is_some_and(|together| together.peer == peer) {
        end();
    }
    with(|state| state.waiting.take_if(|waiting| waiting.peer == peer));
    handoff::shown(window);
}

fn end() -> Option<With> {
    with(|state| {
        state.looking = None;
        state.waiting = None;
        state.with.take()
    })
}

/// Whether a `no` from the phone just now answers a `do` sent from here while together, not a
/// hand-over asked of it.
pub fn answers_a_do() -> bool {
    with(|state| crate::library::now_ms() - state.asked_at < ANSWER_WAIT_MS)
}

/// The phone [peer]'s name as it says it, or as it was paired.
fn device_of(peer: &str) -> String {
    let theirs = crate::sync::with_server(|server| server.theirs()).unwrap_or_default();
    theirs
        .into_iter()
        .find(|theirs| theirs.peer == peer)
        .map(|theirs| theirs.now.device.filter(|device| !device.is_empty()).unwrap_or(theirs.name))
        .unwrap_or_default()
}

/// The phone asks to play together (`do together`): its song played here at the moment set,
/// fetched first where it is not here (and begun then as far on as the phone has played).
pub fn asked(window: &AppWindow, together: Together) {
    let first = together.tracks.first().cloned().flatten();
    if playing::tracks_of(&[first]).pop().flatten().is_some() {
        return begin(window, together);
    }
    let song = crate::sync::with_server(|server| server.held_song(&together.sid)).flatten();
    let fetching = song.is_some_and(|song| crate::sync::with_server(|server| server.fetch_first(&together.peer, song)).unwrap_or(false));
    if !fetching {
        crate::sync::with_server(|server| server.refuse(&together.peer, "the song is not on this computer"));
        return;
    }
    with(|state| state.waiting = Some(together));
}

/// How fetching from a phone goes: the song waited for to play together, once it has come, begun.
pub fn fetching(window: &AppWindow, fetching: &Fetching) {
    if !fetching.ended {
        return;
    }
    let Some(mut together) = with(|state| state.waiting.take_if(|waiting| waiting.peer == fetching.peer)) else { return };
    let Some(track) = crate::sync::with_server(|server| server.track_of(&together.sid)).flatten() else {
        crate::sync::with_server(|server| server.refuse(&together.peer, "the song is not on this computer"));
        return;
    };
    together.tracks[0] = Some(track);
    // The library read again, for the song come to be in it, then begun.
    let weak = window.as_weak();
    crate::songs::read_again(move |_| {
        if let Some(window) = weak.upgrade() {
            begin(&window, together);
        }
    });
}

/// Begun together: the song here held and set going at `start` less this computer's latency;
/// or, where it already plays here, kept, and moved only where it would be more than 40 ms out
/// then. The phone told what plays now and again once it plays.
fn begin(window: &AppWindow, together: Together) {
    let latency = crate::audio::player::output_latency_ms().unwrap_or(0);
    let now = crate::library::now_ms();
    let begin = together.begin(now, latency);
    let at = Instant::now() + Duration::from_millis(begin.wait as u64);
    let at_ms = now + begin.wait;
    let seconds = begin.pos as f64 / 1000.;
    let first = together.tracks.first().cloned().flatten();
    let here = playing::live().filter(|here| here.playing && here.track == first);
    quietly(|| match here {
        // Already playing it: where it will be heard at the start (what plays is said as the
        // sound handed on, latency ahead of what is heard).
        Some(here) => {
            if !together.keeps(here.pos_at(together.start) - latency) {
                playing::seek_at(seconds, at, at_ms);
            }
        }
        None => {
            let found = playing::tracks_of(&together.tracks);
            let Some((queue, index, _)) = live::start_of(&found, together.index) else { return };
            playing::play_held(window, queue, index, seconds, at, at_ms);
        }
    });
    let device = device_of(&together.peer);
    with(|state| {
        state.waiting = None;
        state.with = Some(With { peer: together.peer.clone(), device });
    });
    handoff::playing_changed(true);
    // Answered again once it plays (§7.3: `now` once playing), a moment after it is heard.
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(begin.wait as u64 + latency.max(0) as u64 + 50), || {
        handoff::playing_changed(true);
    });
    with(|state| state.answering = Some(timer));
    handoff::shown(window);
}

/// What the phones play changed: together ends where the phone has gone, or where it plays
/// another song than this computer still a moment on (one took a step the other has not yet).
pub fn theirs_changed(window: &AppWindow, theirs: &[Theirs]) {
    let Some(together) = with_whom() else { return };
    let Some(phone) = theirs.iter().find(|theirs| theirs.peer == together.peer) else {
        end();
        return;
    };
    if same_song(phone) {
        with(|state| state.looking = None);
        return;
    }
    if with(|state| state.looking.is_some()) {
        return;
    }
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, MISMATCH_WAIT, move || {
        with(|state| state.looking = None);
        let Some(window) = weak.upgrade() else { return };
        let Some(together) = with_whom() else { return };
        let theirs = crate::sync::with_server(|server| server.theirs()).unwrap_or_default();
        if theirs.iter().find(|theirs| theirs.peer == together.peer).is_none_or(|phone| !same_song(phone)) {
            play_apart(&window);
        }
    });
    with(|state| state.looking = Some(timer));
}

/// Whether the phone plays the song in the player here.
fn same_song(phone: &Theirs) -> bool {
    phone.track.is_some() && phone.track == playing::live().and_then(|here| here.track)
}

#[cfg(test)]
pub fn set_with(together: Option<With>) {
    with(|state| state.with = together);
}
