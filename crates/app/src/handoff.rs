//! Playing handed between the phone and this computer, the window's side (docs/sync-protocol.md
//! §7.2–§7.3, phase 3; the logic is jukebox_logic's `sync::live` and the connection's). What
//! plays here is told to a phone connected on every change (`playing_changed`, from the player's
//! `shown`); what a phone plays stands in a strip right over the bar of what is playing while it
//! plays, exactly as the phone shows the computer's (its ThereStrip): the phone's
//! mark where the bar's cover is, over the song's cover (this computer's own where the song is
//! here, else the phone's, fetched by its hash), its song's name and artist, Continue here, and
//! a cross that puts it away until the phone's song changes (`HandoffStrip`, `Handoff` global in
//! ui/handoff.slint). The tray offers the same. What plays here is told with its own picture's
//! hash where it has one kept, for the phone to show the same way. Continue here asks the phone to give its playing (`hand.give`); what it gives is
//! played here with the same queue from where it was, a song that is not here fetched first and
//! the queue's others not here left out, said so. What the phone asks of this computer is done
//! on its player and answered by the `now` that follows; Continue on the phone (the bar's menu)
//! hands what plays here to the phone (`play.these`), and pauses here once it plays there.
//! While the two play together (together.rs) the strip stays, says so under the song, and its
//! word is Play apart.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use slint::ComponentHandle;

use crate::library::Track;
use crate::sync::live::{self, Command, Handed, Playing, Put};
use crate::sync::server::{Fetching, Theirs};
use crate::{AppWindow, Handoff, playing};

/// How long Continue on the phone waits for the phone to say it plays before letting it go (the
/// phone's own wait for this computer's answer).
const HANDING_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct State {
    /// What each phone connected plays, as its latest `now` said.
    theirs: Vec<Theirs>,
    /// The strip put away for a phone's song, until its song changes: by phone, its sid.
    put_away: HashMap<String, Option<String>>,
    /// What plays here as a phone was last told it.
    told: Option<Playing>,
    /// Playing handed here whose song is being fetched first, how far that has come (0–1).
    waiting: Option<(Handed, f64)>,
    /// Continue on the phone asked of [peer] for song [track]: paused here once it plays there.
    handing: Option<(String, String)>,
    /// Continue here asked of a phone (`hand.give`), its playing as it last said, until it is given.
    taking: Option<(Theirs, i64)>,
    /// The phone's cover last shown, by its hash, read once.
    their_cover: Option<(String, slint::Image)>,
    /// The hashes of this computer's own pictures, by their place, each read once.
    hashes: HashMap<std::path::PathBuf, String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

fn own(key: &str) -> String {
    crate::words::own(key)
}

/// The strip's presses and the language's changes, wired once.
pub fn attach(window: &AppWindow) {
    let handoff = window.global::<Handoff>();
    let weak = window.as_weak();
    handoff.on_continue_here(move || {
        if let Some(window) = weak.upgrade() {
            if crate::linked::is_linked() {
                crate::linked::let_go(&window);
            } else if crate::together::with_whom().is_some() {
                crate::together::play_apart(&window);
            } else {
                continue_here(&window);
            }
        }
    });
    let weak = window.as_weak();
    handoff.on_also_pressed(move || {
        if let Some(window) = weak.upgrade()
            && let Some(theirs) = with(|state| offered(state))
        {
            crate::linked::link_there(&window, &theirs);
        }
    });
    let weak = window.as_weak();
    handoff.on_put_away(move || {
        if let Some(window) = weak.upgrade() {
            put_away(&window);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    // JUKEBOX_HANDOFF=1: a phone made up to play a song, for a picture of the strip.
    if std::env::var_os("JUKEBOX_HANDOFF").is_some() {
        // JUKEBOX_HANDOFF=cover: with the phone's cover by its hash, as if fetched (the first
        // picture kept by a hash here); otherwise none, the mark alone.
        let cover_hash = (std::env::var("JUKEBOX_HANDOFF").as_deref() == Ok("cover")).then(first_kept_picture).flatten();
        let now = crate::sync::live::Now {
            sid: Some("picture".into()),
            playing: true,
            speed: 1.,
            title: "Bir Tat Bir Doku".into(),
            artist: Some("Cem Yılmaz".into()),
            device: Some("Pixel".into()),
            cover_hash,
            ..Default::default()
        };
        shows(window, vec![Theirs { peer: "picture".into(), name: "Pixel".into(), now, track: None }]);
    }
}

/// The phone whose playing the strip offers: the first that plays, its song not put away.
fn offered(state: &State) -> Option<Theirs> {
    state
        .theirs
        .iter()
        .find(|theirs| theirs.now.is_playing() && state.put_away.get(&theirs.peer).is_none_or(|sid| *sid != theirs.now.sid))
        .cloned()
}

/// "Title · Artist", or the title alone.
fn line_of(title: &str, artist: Option<&str>) -> String {
    match artist.filter(|artist| !artist.trim().is_empty()) {
        Some(artist) => format!("{title} · {artist}"),
        None => title.to_string(),
    }
}

/// The strip and the tray's line as things stand.
pub fn shown(window: &AppWindow) {
    let handoff = window.global::<Handoff>();
    let (offer, waiting) = with(|state| (offered(state), state.waiting.clone()));
    if let Some((handed, share)) = waiting {
        let percent = crate::words::format::percent((share * 100.).floor().clamp(0., 100.));
        let line = crate::words::put(&own("syncBringing"), &[("title", &handed.title), ("percent", &percent)]);
        handoff.set_title(line.clone().into());
        handoff.set_artist(Default::default());
        handoff.set_said(line.into());
        handoff.set_action(Default::default());
        handoff.set_also(Default::default());
        handoff.set_has_cover(false);
        handoff.set_shown(true);
        crate::tray::elsewhere_is(None);
        return;
    }
    if let Some((peer, device)) = crate::linked::with_whom() {
        let theirs = with(|state| state.theirs.iter().find(|theirs| theirs.peer == peer).cloned());
        if let Some(theirs) = theirs {
            return shown_linked(window, &theirs, &device);
        }
    }
    handoff.set_also(Default::default());
    if let Some(together) = crate::together::with_whom() {
        let theirs = with(|state| state.theirs.iter().find(|theirs| theirs.peer == together.peer).cloned());
        if let Some(theirs) = theirs {
            return shown_together(window, &theirs, &together);
        }
    }
    handoff.set_together(false);
    handoff.set_linked(false);
    let Some(theirs) = offer else {
        handoff.set_shown(false);
        crate::tray::elsewhere_is(None);
        return;
    };
    let now = &theirs.now;
    let line = line_of(&now.title, now.artist.as_deref());
    let device = now.device.clone().filter(|device| !device.is_empty()).unwrap_or_else(|| theirs.name.clone());
    handoff.set_title(now.title.as_str().into());
    handoff.set_artist(now.artist.clone().filter(|artist| !artist.trim().is_empty()).unwrap_or_default().into());
    handoff.set_said(crate::words::put(&own("syncPlayingThere"), &[("device", &device), ("song", &line)]).into());
    handoff.set_action(own("syncContinueHere").into());
    handoff.set_also(own("syncPlayBoth").into());
    // This computer's own cover where the song is here; else the phone's, once it has come.
    let here = playing::tracks_of(&[theirs.track.clone()]).pop().flatten();
    let cover = match &here {
        Some(track) => playing::cover_of(track),
        None => now.cover_hash.as_deref().and_then(their_cover),
    };
    handoff.set_has_cover(cover.is_some());
    handoff.set_cover(cover.unwrap_or_default());
    handoff.set_shown(true);
    crate::tray::elsewhere_is(Some(crate::words::put(&own("syncContinueHereSong"), &[("title", &now.title)])));
}

/// The strip while this computer plays together with phone [theirs]: its song, "Together with"
/// it under, Play apart, no cross; nothing offered in the tray, both play it.
fn shown_together(window: &AppWindow, theirs: &Theirs, together: &crate::together::With) {
    let handoff = window.global::<Handoff>();
    let now = &theirs.now;
    let device = Some(together.device.clone()).filter(|device| !device.is_empty()).unwrap_or_else(|| theirs.name.clone());
    let line = line_of(&now.title, now.artist.as_deref());
    handoff.set_together(true);
    handoff.set_linked(false);
    handoff.set_title(now.title.as_str().into());
    handoff.set_artist(crate::words::put(&own("syncTogetherWith"), &[("device", &device)]).into());
    handoff.set_said(crate::words::put(&own("syncPlayingTogether"), &[("device", &device), ("song", &line)]).into());
    handoff.set_action(own("syncPlayApart").into());
    let here = playing::tracks_of(&[theirs.track.clone()]).pop().flatten();
    let cover = match &here {
        Some(track) => playing::cover_of(track),
        None => now.cover_hash.as_deref().and_then(their_cover),
    };
    handoff.set_has_cover(cover.is_some());
    handoff.set_cover(cover.unwrap_or_default());
    handoff.set_shown(true);
    crate::tray::elsewhere_is(None);
}

/// The strip while linked with phone [theirs] (§7.4): "Both devices" and the phone under the
/// song, Let go, no cross, nothing else offered.
fn shown_linked(window: &AppWindow, theirs: &Theirs, device: &str) {
    let together = crate::together::With { peer: theirs.peer.clone(), device: device.to_string() };
    shown_together(window, theirs, &together);
    let handoff = window.global::<Handoff>();
    let device = handoff_device(theirs, device);
    let line = line_of(&theirs.now.title, theirs.now.artist.as_deref());
    handoff.set_artist(crate::words::put(&own("syncBothDevices"), &[("device", &device)]).into());
    handoff.set_said(crate::words::put(&own("syncPlayingBoth"), &[("device", &device), ("song", &line)]).into());
    handoff.set_action(own("syncLetGo").into());
    handoff.set_also(Default::default());
    handoff.set_linked(true);
}

fn handoff_device(theirs: &Theirs, device: &str) -> String {
    Some(device.to_string()).filter(|device| !device.is_empty()).unwrap_or_else(|| theirs.name.clone())
}

/// The first picture kept here by its hash, for a picture of the strip with a cover.
fn first_kept_picture() -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(crate::places::artwork())
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".jpg").map(str::to_string))
        .filter(|name| crate::sync::files::is_hash(name))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// The phone's picture [hash] as the strip draws it, where it has come (fetched by the
/// connection, §7.2); read from its file once.
fn their_cover(hash: &str) -> Option<slint::Image> {
    if let Some(image) = with(|state| state.their_cover.as_ref().filter(|(had, _)| had == hash).map(|(_, image)| image.clone())) {
        return Some(image);
    }
    let artwork = crate::places::artwork();
    crate::sync::files::picture_uri(&artwork, hash)?;
    let path = crate::sync::files::picture_path(&artwork, hash);
    let image = crate::covers::picture(&path, Some(crate::covers::SMALL))?;
    with(|state| state.their_cover = Some((hash.to_string(), image.clone())));
    Some(image)
}

/// What a phone plays changed, or a phone went: the strip again; and where Continue on the phone
/// waits for it, paused here once the phone plays the song handed to it.
pub fn theirs_changed(window: &AppWindow) {
    let theirs = crate::sync::with_server(|server| server.theirs()).unwrap_or_default();
    shows(window, theirs);
}

/// [theirs] what the phones play now: shown, and a song handed to one paused here once it plays
/// there.
pub fn shows(window: &AppWindow, theirs: Vec<Theirs>) {
    let taken = with(|state| {
        // A song put away comes back once the phone's song changes, or it goes.
        state.put_away.retain(|peer, sid| theirs.iter().any(|t| &t.peer == peer && t.now.sid == *sid));
        let taken = state.handing.as_ref().is_some_and(|(peer, track)| {
            theirs.iter().any(|t| &t.peer == peer && t.now.is_playing() && t.track.as_deref() == Some(track))
        });
        if taken {
            state.handing = None;
        }
        taken
    });
    if taken {
        playing::set_playing(window, false);
    }
    crate::together::theirs_changed(window, &theirs);
    crate::linked::theirs_changed(window, &theirs);
    with(|state| state.theirs = theirs);
    shown(window);
}

/// The strip's cross: put away until that phone's song changes.
fn put_away(window: &AppWindow) {
    with(|state| {
        if let Some(theirs) = offered(state) {
            state.put_away.insert(theirs.peer, theirs.now.sid);
        }
    });
    shown(window);
}

/// Continue here (the strip, the tray): the phone asked to give its playing (`hand.give`).
pub fn continue_here(window: &AppWindow) {
    let Some(theirs) = with(|state| offered(state)) else { return };
    let asked = crate::sync::with_server(|server| server.take_over(&theirs.peer)).unwrap_or(false);
    if !asked {
        crate::notice::tell(window, &own("syncNotHanded"), true);
        return;
    }
    // Where `given` does not come (a phone playing in the background paused, and its link went
    // before it answered: the phone stopped and nothing played here), playing
    // carries on here from where the phone last said it was, its queue with it.
    let asked_at = crate::library::now_ms();
    with(|state| state.taking = Some((theirs.clone(), asked_at)));
    let weak = window.as_weak();
    slint::Timer::single_shot(GIVEN_WAIT, move || {
        let Some(window) = weak.upgrade() else { return };
        let Some((asked, asked_at)) = with(|state| state.taking.take()) else { return };
        // The latest it said, where it is still connected; else as it was when asked.
        let latest = with(|state| state.theirs.iter().find(|t| t.peer == asked.peer).cloned()).unwrap_or(asked);
        let tracks = latest.now.onward().iter().map(|sid| crate::sync::with_server(|server| server.track_of(sid)).flatten()).collect();
        // Where it was when asked, which is when the phone paused, not five seconds on.
        let mut given = Handed::given(&latest.peer, &latest.now, tracks, asked_at);
        given.at = crate::library::now_ms();
        handed(&window, given, false);
    });
}

/// How long `given` is waited for before playing on here from the phone's last `now`.
const GIVEN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether Continue on the phone can be offered: a phone connected, something in the player.
pub fn can_continue_there() -> bool {
    connected_phone().is_some() && playing::onward().is_some()
}

/// Whether a phone is connected now.
pub fn phone_connected() -> bool {
    connected_phone().is_some()
}

/// Song [track] played on the phone connected, from its start (`play.these`; its menu's On the
/// phone); this computer plays on. False where no phone is connected.
pub fn play_on_phone(track: &Track) -> bool {
    let Some(peer) = connected_phone() else { return false };
    crate::sync::with_server(|server| server.play_there(&peer, vec![track.id.clone()], 0, 0)).unwrap_or(false)
}

/// Song [track] put in the phone's queue, after what plays there or at its end (`queue.add`).
pub fn queue_on_phone(track: &Track, put: Put) -> bool {
    let Some(peer) = connected_phone() else { return false };
    let want = crate::sync::linked::Want::QueueAdd { tracks: vec![track.id.clone()], put };
    crate::sync::with_server(|server| server.want(&peer, want)).unwrap_or(false)
}

fn connected_phone() -> Option<String> {
    crate::sync::with_server(|server| server.status().peers.into_iter().find(|peer| peer.connected).map(|peer| peer.id)).flatten()
}

/// Continue on the phone (the bar's menu): what plays here, from where it is, handed to the
/// phone connected (`play.these`); paused here once the phone says it plays it, or let be where
/// it does not within [HANDING_WAIT].
pub fn continue_there(window: &AppWindow) {
    let (Some(peer), Some((queue, at))) = (connected_phone(), playing::onward()) else { return };
    let Some(first) = queue.first().cloned() else { return };
    let pos = (at * 1000.).round() as i64;
    if !crate::sync::with_server(|server| server.play_there(&peer, queue, 0, pos)).unwrap_or(false) {
        return crate::notice::tell(window, &own("syncNotHanded"), true);
    }
    with(|state| state.handing = Some((peer, first.clone())));
    slint::Timer::single_shot(HANDING_WAIT, move || {
        with(|state| {
            if state.handing.as_ref().is_some_and(|(_, track)| *track == first) {
                state.handing = None;
            }
        })
    });
}

/// What plays here told to a phone connected, where it changed: another song, played or
/// paused, another speed or queue, or a jump in it; every time where [always] (the answer to
/// what a phone asked).
pub fn playing_changed(always: bool) {
    let now = playing::live().map(|mut now| {
        now.cover_hash = now.track.as_deref().and_then(own_cover_hash);
        now
    });
    let changed = with(|state| {
        let changed = always || moved(state.told.as_ref(), now.as_ref());
        if changed {
            state.told = now.clone();
        }
        changed
    });
    if changed {
        crate::sync::with_server(|server| server.playing_is(now));
    }
}

/// The hash of song [track]'s own picture, where the app keeps one for it (a cover chosen, or
/// found by a lookup, or a download's sleeve: `covers::held_now`), read once for each picture and
/// kept under its hash to be sent when asked for (§7.2, §8.2).
fn own_cover_hash(track: &str) -> Option<String> {
    let path = crate::covers::held_now().get(track).cloned()?;
    if let Some(hash) = with(|state| state.hashes.get(&path).cloned()) {
        return Some(hash);
    }
    let uri = url::Url::from_file_path(&path).ok()?;
    let hash = crate::sync::files::hash_of_picture(&crate::places::artwork(), uri.as_str())?;
    with(|state| state.hashes.insert(path, hash.clone()));
    Some(hash)
}

/// Whether [now] says something [before] did not: not the song going on as it plays.
fn moved(before: Option<&Playing>, now: Option<&Playing>) -> bool {
    match (before, now) {
        (None, None) => false,
        (Some(before), Some(now)) => {
            let same = before.track == now.track
                && before.playing == now.playing
                && before.speed == now.speed
                && before.queue == now.queue
                && before.title == now.title
                && before.cover_hash == now.cover_hash;
            !same || (before.pos_at(now.at) - now.pos).abs() > 1500
        }
        _ => true,
    }
}

/// What phone [peer] asked of this computer (§7.3), done on its player and not asked back of it
/// while the two play together; the `now` that follows answers it.
pub fn asked(window: &AppWindow, peer: &str, command: Command) {
    crate::together::quietly(|| asked_here(window, peer, command));
}

fn asked_here(window: &AppWindow, peer: &str, command: Command) {
    match command {
        Command::Play => playing::set_playing(window, true),
        Command::Pause => playing::set_playing(window, false),
        Command::Next => playing::step(window, true),
        Command::Previous => playing::step(window, false),
        Command::Seek(ms) => playing::seek_to(window, ms as f64 / 1000.),
        Command::Volume(level) => {
            use crate::audio::volume;
            volume::set((level * f64::from(volume::STEPS)).round() as u32);
        }
        Command::QueueAdd { tracks, put } => {
            let found: Vec<Track> = playing::tracks_of(&tracks).into_iter().flatten().collect();
            // Each put straight after the song playing goes before the one put there before it:
            // the last first keeps their order.
            let found: Vec<Track> = if put == Put::Next { found.into_iter().rev().collect() } else { found };
            for track in found {
                playing::insert(window, track, if put == Put::Next { playing::Place::Next } else { playing::Place::End });
            }
        }
        Command::PlayThese(handed) => return self::handed(window, handed, true),
        Command::Together(together) => return crate::together::asked(window, together),
        Command::Apart => return crate::together::apart_asked(window, peer),
        Command::Link => return crate::linked::asked(window, peer),
        Command::Unlink => return crate::linked::let_go_there(window, peer),
        Command::HandGive => {
            playing::set_playing(window, false);
            playing_changed(false);
            crate::sync::with_server(|server| server.given(peer));
            return;
        }
    }
    playing_changed(true);
}

/// Playing handed here: given by the phone as this computer asked, or asked of it by the phone
/// ([answer]: `play.these`, answered `no` where it cannot be played). Its song fetched first where
/// it is not here, then played.
pub fn handed(window: &AppWindow, handed: Handed, answer: bool) {
    // Given as asked: nothing to play on from by itself.
    with(|state| state.taking.take_if(|(t, _)| t.peer == handed.peer));
    if playing::tracks_of(&[handed.tracks.get(handed.index).cloned().flatten()]).pop().flatten().is_some() {
        return start(window, handed);
    }
    let sid = handed.sids.get(handed.index).cloned().unwrap_or_default();
    let song = crate::sync::with_server(|server| server.held_song(&sid)).flatten();
    // Known by its about, it is matched here or fetched; with no file there, it cannot be.
    let fetching = song.is_some_and(|song| crate::sync::with_server(|server| server.fetch_first(&handed.peer, song)).unwrap_or(false));
    if !fetching {
        return not_brought(window, &handed, answer);
    }
    with(|state| state.waiting = Some((handed, 0.)));
    shown(window);
}

/// The song handed could not be brought: said, and the phone answered where it asked.
fn not_brought(window: &AppWindow, handed: &Handed, answer: bool) {
    crate::notice::tell(window, &crate::words::put(&own("syncNotBrought"), &[("title", &handed.title)]), true);
    if answer {
        crate::sync::with_server(|server| server.refuse(&handed.peer, "the song is not on this computer"));
    }
}

/// How fetching from a phone goes: the song waited for, once it has come, played.
pub fn fetching(window: &AppWindow, fetching: &Fetching) {
    let Some((handed, _)) = with(|state| state.waiting.clone()).filter(|(handed, _)| handed.peer == fetching.peer) else { return };
    if !fetching.ended {
        let share = if fetching.bytes_total > 0 { fetching.bytes as f64 / fetching.bytes_total as f64 } else { 0. };
        with(|state| state.waiting = Some((handed, share)));
        return shown(window);
    }
    with(|state| state.waiting = None);
    let sid = handed.sids.get(handed.index).cloned().unwrap_or_default();
    let Some(track) = crate::sync::with_server(|server| server.track_of(&sid)).flatten() else {
        shown(window);
        return not_brought(window, &handed, handed.runs);
    };
    let mut handed = handed;
    handed.tracks[handed.index] = Some(track);
    shown(window);
    // The library read again, for the song come to be in it, then played.
    let weak = window.as_weak();
    crate::songs::read_again(move |_| {
        if let Some(window) = weak.upgrade() {
            start(&window, handed);
        }
    });
}

/// Handed playing begun: the songs here, from the one handed, where it was (on by the time
/// since, where the phone played on); the queue's songs not here left out, and said so.
fn start(window: &AppWindow, handed: Handed) {
    // The queue's songs not matched when the frame came are matched again now: the phone names a
    // song (its song.about) only as it hands it over, and that about may come with the frame or
    // just after it. Matched at once, three songs of a shuffled queue the computer had were left
    // out as "not on this computer".
    let mut handed = handed;
    let unmatched = handed.tracks.iter().filter(|track| track.is_none()).count();
    if unmatched > 0 && !handed.rematched {
        for (sid, track) in handed.sids.iter().zip(handed.tracks.iter_mut()) {
            if track.is_none() {
                *track = crate::sync::with_server(|server| server.track_of(sid)).flatten();
            }
        }
        // Still some: a moment for their abouts to come, then once more.
        if handed.tracks.iter().any(Option::is_none) {
            handed.rematched = true;
            let weak = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
                if let Some(window) = weak.upgrade() {
                    let mut handed = handed;
                    for (sid, track) in handed.sids.iter().zip(handed.tracks.iter_mut()) {
                        if track.is_none() {
                            *track = crate::sync::with_server(|server| server.track_of(sid)).flatten();
                        }
                    }
                    start(&window, handed);
                }
            });
            return;
        }
    }
    let found = playing::tracks_of(&handed.tracks);
    let Some((queue, at, skipped)) = live::start_of(&found, handed.index) else {
        return not_brought(window, &handed, handed.runs);
    };
    let seconds = handed.pos_at(crate::library::now_ms()) as f64 / 1000.;
    playing::play_from(window, queue, at, seconds);
    playing_changed(true);
    if skipped > 0 {
        let said = if skipped == 1 {
            own("syncLeftOutOne")
        } else {
            crate::words::put(&own("syncLeftOut"), &[("count", &crate::words::format::number(skipped as f64))])
        };
        crate::notice::tell(window, &said, false);
    }
}

/// The phone would not do what was asked of it.
pub fn refused(window: &AppWindow, peer: &str, why: &str) {
    eprintln!("the phone said no: {why}");
    // The answer to what was asked of it while together (a phone that does not know `apart`
    // yet), not a hand-over: nothing to say.
    let handing = with(|state| state.handing.is_some() || state.taking.is_some());
    if !handing && crate::together::answers_a_do() {
        return;
    }
    with(|state| state.handing.take_if(|(asked, _)| asked == peer));
    crate::notice::tell(window, &own("syncNotHanded"), true);
}

#[cfg(test)]
#[path = "handoff_tests.rs"]
mod tests;
