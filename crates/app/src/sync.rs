//! Settings › Sync, the window's side (the logic is jukebox_logic's sync): the listener started
//! when a phone is paired, or when one is about to be; the QR drawn and its code shown while a
//! pair waits, counted down; the phones paired, each removed after asking; Sync now; the groups
//! of settings shared with the phone; and what the phone sent read again where it is shown: the
//! library, the lists, Stats, the tapes, and the settings, at once. From a phone's row, the
//! songs only on it, fetched (`songs`).

mod songs;
#[cfg(test)]
mod window_tests;

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedPixelBuffer, SharedString, VecModel};

use crate::{AppWindow, SyncFirewallLine, SyncPage, SyncPeer, SyncWords};
pub use jukebox_logic::sync::*;

thread_local! {
    /// The sync, once listening: on the window's thread, which alone starts and stops it.
    static SERVER: RefCell<Option<Server>> = const { RefCell::new(None) };
    /// Counts the pair down while one is shown.
    static TICKING: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static LATENCY: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// Watches the window come to the front, to say `hello` then (§2).
    static FRONT: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// [work] with the sync, where it listens.
pub fn with_server<T>(work: impl FnOnce(&Server) -> T) -> Option<T> {
    SERVER.with(|server| server.borrow().as_ref().map(work))
}

/// Whether new songs on the phone are fetched by themselves (§8.2b, `sync:autoFetch`, a local
/// key): on unless it says "false".
fn auto_fetch_on() -> bool {
    crate::settings::read(auto::AUTO_FETCH).is_none_or(|said| said != "false")
}

fn own(key: &str) -> String {
    crate::words::own(key)
}

fn words(window: &AppWindow) {
    window.global::<SyncPage>().set_words(SyncWords {
        note: own("syncNote").into(),
        pair: own("syncPair").into(),
        pair_hint: own("syncPairHint").into(),
        code: own("syncCode").into(),
        stop_pairing: own("syncStopPairing").into(),
        paired: own("syncPaired").into(),
        none: own("syncNone").into(),
        remove: own("syncRemove").into(),
        now: own("syncNow").into(),
        now_hint: own("syncNowHint").into(),
        addresses: own("syncAddresses").into(),
        shared: own("syncShared").into(),
        theme: own("syncTheme").into(),
        theme_hint: own("syncThemeHint").into(),
        language: own("syncLanguage").into(),
        language_hint: own("syncLanguageHint").into(),
        playing: own("syncPlaying").into(),
        playing_hint: own("syncPlayingHint").into(),
        shared_note: own("syncSharedNote").into(),
        firewall: own("syncFirewallTitle").into(),
        firewall_note: own(if cfg!(target_os = "windows") {
            "syncFirewallWindows"
        } else if cfg!(target_os = "macos") {
            "syncFirewallMac"
        } else {
            "syncFirewallLinux"
        })
        .into(),
        copy: own("syncCopy").into(),
        songs: own("syncSongs").into(),
        songs_hint: own("syncSongsHint").into(),
        songs_open_hint: own("syncSongsOpenHint").into(),
        auto_fetch: own("syncAutoFetch").into(),
        auto_fetch_hint: own("syncAutoFetchHint").into(),
        waiting: own("syncWaiting").into(),
    });
}

/// What lets the phone in on [port]: on Linux the commands for ufw and firewalld, for the home
/// network this computer is on; elsewhere the system asks by itself, and the note says where.
fn firewall(window: &AppWindow, port: u16) {
    let lines: Vec<SyncFirewallLine> = if cfg!(target_os = "linux") {
        firewall::linux(&firewall::home_networks(), port)
            .into_iter()
            .flat_map(|opening| {
                opening.commands.into_iter().map(move |command| SyncFirewallLine { tool: opening.tool.into(), command: command.into() })
            })
            .collect()
    } else {
        Vec::new()
    };
    window.global::<SyncPage>().set_firewall(ModelRc::new(VecModel::from(lines)));
}

/// The page's words for Settings' search.
pub fn words_of() -> Vec<String> {
    ["syncNote", "syncPair", "syncPairHint", "syncPaired", "syncSongs", "syncSongsHint", "syncNow", "syncNowHint", "syncAutoFetch", "syncAutoFetchHint", "syncAddresses", "syncFirewallTitle", "syncShared", "syncTheme", "syncLanguage", "syncPlaying", "syncSharedNote"]
        .iter()
        .map(|key| own(key))
        .collect()
}

/// The QR of [text], a module to a pixel with the four modules of white round it that a camera
/// needs, dark on white whatever the theme (drawn `pixelated`, so it stays sharp at any size).
fn qr_picture(text: &str) -> slint::Image {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return slint::Image::default() };
    let width = code.width();
    let quiet = 4;
    let side = width + 2 * quiet;
    let colours = code.to_colors();
    let mut picture = SharedPixelBuffer::<slint::Rgb8Pixel>::new(side as u32, side as u32);
    let pixels = picture.make_mut_slice();
    for y in 0..side {
        for x in 0..side {
            let dark = x >= quiet
                && y >= quiet
                && x < quiet + width
                && y < quiet + width
                && colours[(y - quiet) * width + (x - quiet)] == qrcode::Color::Dark;
            let level = if dark { 0 } else { 255 };
            pixels[y * side + x] = slint::Rgb8Pixel { r: level, g: level, b: level };
        }
    }
    slint::Image::from_rgb8(picture)
}

/// The groups this computer keeps apart (`sync:apart`).
fn kept_apart() -> Vec<String> {
    crate::settings::read(apply::APART).and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default()
}

/// The groups' switches as they are kept.
fn shared_shown(window: &AppWindow) {
    let page = window.global::<SyncPage>();
    page.set_auto_fetch(auto_fetch_on());
    let apart = kept_apart();
    let on = |group: &str| !apart.iter().any(|kept| kept == group);
    page.set_share_theme(on("theme"));
    page.set_share_language(on("language"));
    page.set_share_playing(on("playing"));
}

/// Group [at] (of data/sync-settings.json's) shared with the phone or kept apart; shared again,
/// the phone's latest of it is taken, or this computer's sent.
fn share(window: &AppWindow, at: usize, on: bool) {
    let Some(group) = apply::groups().get(at).cloned() else { return };
    let mut apart = kept_apart();
    apart.retain(|kept| *kept != group);
    if !on {
        apart.push(group.clone());
    }
    crate::settings::write(apply::APART, &serde_json::to_string(&apart).unwrap_or_default());
    if on {
        let changed = SERVER.with(|server| server.borrow().as_ref().map(|server| server.rejoined(&group))).unwrap_or_default();
        settings_arrived(window, &changed);
    }
    shared_shown(window);
}

/// Settings the phone sent, read again where the window holds them, at once: the theme and its
/// corners, the language, the player's repeat, looks and jumps, what plays next. The rest are
/// read where they are used.
fn settings_arrived(window: &AppWindow, keys: &[String]) {
    let any = |pick: &dyn Fn(&str) -> bool| keys.iter().any(|key| pick(key));
    if any(&|key| apply::group_of(key) == Some("theme")) {
        crate::look::kept_changed(window);
    }
    if any(&|key| key == crate::words::LANGUAGE)
        && let Some(place) = crate::settings::read(crate::words::LANGUAGE).and_then(|id| crate::words::place_of(&id))
        && place != crate::words::now()
    {
        crate::words::speak(place);
    }
    if any(&|key| key.starts_with("player:") || key.starts_with("tapes:")) {
        crate::playing::repeat_arrived(window);
        crate::playing::jump_changed(window);
        crate::face::looks_arrived(window);
        crate::next::pages::shown(window);
    }
}

/// What the phone sent, read again where it is shown.
fn data_arrived(window: &AppWindow, changed: &apply::Changed) {
    crate::stalls::timed("sync arrived", || data_arrived_now(window, changed));
}

fn data_arrived_now(window: &AppWindow, changed: &apply::Changed) {
    if changed.plays {
        crate::songs::plays_changed();
        crate::stats::plays_arrived(window);
    }
    if changed.lists {
        crate::lists::changed_elsewhere();
    }
    if changed.songs {
        crate::songs::aside_changed();
        crate::songs::read_again(|_| crate::songs::covers_changed());
    }
    if changed.trims {
        crate::trimming::read_again(window);
    }
    if changed.tapes {
        crate::sections::places_moved();
    }
    settings_arrived(window, &changed.settings);
}

/// The library read again: what waited for a song not known here is tried again.
pub fn library_read() {
    // A song's trim may have moved with it to another file.
    if let Some(window) = crate::youtube::page::the_window() {
        crate::trimming::read_again(&window);
    }
    SERVER.with(|server| {
        if let Some(server) = server.borrow().as_ref() {
            server.songs_known();
        }
    });
}

/// The page from how the sync stands.
fn shown(window: &AppWindow) {
    let page = window.global::<SyncPage>();
    shared_shown(window);
    let status = SERVER.with(|server| server.borrow().as_ref().map(Server::status));
    firewall(window, status.as_ref().map_or(server::PORT, |status| status.port));
    let Some(status) = status else {
        page.set_connected(false);
        page.set_syncing(false);
        page.set_pairing(false);
        page.set_peers(ModelRc::default());
        page.set_addresses(SharedString::default());
        page.set_port(SharedString::default());
        return;
    };
    let peers: Vec<SyncPeer> = status
        .peers
        .iter()
        .map(|peer| SyncPeer {
            id: peer.id.as_str().into(),
            name: peer.name.as_str().into(),
            said: if peer.connected {
                own("syncConnected")
            } else if let Some(at) = peer.last_sync {
                crate::words::put(&own("syncLast"), &[("when", &crate::words::format::date_time_at(at))])
            } else {
                own("syncNever")
            }
            .into(),
        })
        .collect();
    page.set_peers(ModelRc::new(VecModel::from(peers)));
    // Sync now: pressed only with a phone connected, running while a round is under way.
    page.set_connected(status.peers.iter().any(|peer| peer.connected));
    page.set_syncing(status.peers.iter().any(|peer| peer.catching_up));
    let hosts: Vec<String> =
        status.addresses.iter().map(|address| address.rsplit_once(':').map_or(address.as_str(), |(host, _)| host).to_string()).collect();
    page.set_addresses(hosts.join(", ").into());
    page.set_port(crate::words::put(&own("syncFirewall"), &[("port", &status.port.to_string())]).into());
    match status.pair {
        Some(pair) => {
            if page.get_code() != pair.code.as_str() || !page.get_pairing() {
                page.set_qr(qr_picture(&pair.qr));
                page.set_code(pair.code.as_str().into());
            }
            let left = format!("{}:{:02}", pair.left_s / 60, pair.left_s % 60);
            page.set_left(crate::words::put(&own("syncLeft"), &[("time", &left)]).into());
            page.set_pairing(true);
            tick(window);
        }
        None => {
            page.set_pairing(false);
            TICKING.with(|ticking| ticking.borrow_mut().take());
        }
    }
    // What is changed here is logged while a phone is paired to receive it.
    SERVER.with(|server| {
        if let Some(server) = server.borrow().as_ref() {
            if status.peers.is_empty() {
                stop_recording();
            } else {
                record_with(server.me());
            }
        }
    });
}

/// The pair counted down every second while it is shown; gone when its time is up.
fn tick(window: &AppWindow) {
    TICKING.with(|ticking| {
        if ticking.borrow().is_some() {
            return;
        }
        let timer = slint::Timer::default();
        let weak = window.as_weak();
        timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(window) = weak.upgrade() {
                shown(&window);
            }
        });
        *ticking.borrow_mut() = Some(timer);
    });
}

/// Starts listening if it is not yet; false (and said on the page) where it cannot.
fn listening(window: &AppWindow, config: Config) -> bool {
    if SERVER.with(|server| server.borrow().is_some()) {
        return true;
    }
    let weak = window.as_weak();
    match start(config, move |event| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            match event {
                Event::Data(changed) => data_arrived(&window, &changed),
                Event::Offered { peer, songs } => return songs::offered(&window, &peer, songs),
                Event::Fetching(fetching) => {
                    crate::handoff::fetching(&window, &fetching);
                    crate::together::fetching(&window, &fetching);
                    crate::linked::fetching(&window, &fetching);
                    return songs::fetching(&window, fetching);
                }
                Event::Now => return crate::handoff::theirs_changed(&window),
                Event::Asked { peer, command } => return crate::handoff::asked(&window, &peer, command),
                Event::Handed(handed) => return crate::handoff::handed(&window, handed, false),
                Event::Refused { peer, why } => return crate::handoff::refused(&window, &peer, &why),
                Event::Linked(linked) => return crate::linked::follow(&window, linked),
                Event::Status => {}
            }
            shown(&window);
        });
    }) {
        Ok(server) => {
            SERVER.with(|kept| *kept.borrow_mut() = Some(server));
            // What plays here, for a phone as soon as one connects (§7.2).
            crate::handoff::playing_changed(true);
            latency_watched();
            front_watched(window);
            true
        }
        Err(error) => {
            eprintln!("the sync could not listen: {error}");
            let page = window.global::<SyncPage>();
            page.set_note(own("syncNoNetwork").into());
            page.set_note_bad(true);
            false
        }
    }
}

/// `hello` said again each time the window comes to the front (§2): the phone, its app opened a
/// moment before, connects at once. Slint tells no event of it, so the window's own active state
/// is looked at twice a second.
fn front_watched(window: &AppWindow) {
    let weak = window.as_weak();
    let was = std::cell::Cell::new(true);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        let Some(window) = weak.upgrade() else { return };
        let now = i_slint_core::window::WindowInner::from_pub(window.window()).active();
        if now && !was.get() {
            SERVER.with(|server| server.borrow().as_ref().map(Server::hello));
        }
        was.set(now);
    });
    FRONT.with(|front| *front.borrow_mut() = Some(timer));
}

/// This computer's output latency said to the phones (§7.1 `latency`) as it is first known and
/// whenever it moves (a route changing: Bluetooth on or off, another card), looked at every second.
fn latency_watched() {
    LATENCY.with(|watching| {
        let said = std::cell::Cell::new(None);
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            let now = crate::audio::player::output_latency_ms();
            if crate::sync::live::latency_moved(said.get(), now)
                && let Some(ms) = now
            {
                said.set(Some(ms));
                with_server(|server| server.latency_is(ms));
            }
        });
        *watching.borrow_mut() = Some(timer);
    });
}

/// Whether a phone is paired, read without making the device's file.
fn paired(kept: &Path) -> bool {
    std::fs::read_to_string(kept)
        .ok()
        .and_then(|text| serde_json::from_str::<device::Kept>(&text).ok())
        .is_some_and(|kept| !kept.peers.is_empty())
}

/// Wires Settings › Sync. Listening starts with the app where a phone is paired; otherwise
/// when Pair a phone is pressed. Never in a run for pictures or measures ([testing]), but for
/// JUKEBOX_SYNC_PAIR=1: a pair shown, listening on loopback only.
pub fn attach(window: &AppWindow, testing: bool) {
    words(window);
    songs::attach(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            words(&window);
            shown(&window);
            songs::shown(&window);
        }
    });
    let config = if testing {
        Config { bind: vec!["127.0.0.1:0".parse().expect("an address")], announce: false, ..Config::of_the_app() }
    } else {
        Config::of_the_app()
    };
    let page = window.global::<SyncPage>();
    let weak = window.as_weak();
    let pairing = config.clone();
    page.on_pair(move || {
        let Some(window) = weak.upgrade() else { return };
        if listening(&window, pairing.clone()) {
            SERVER.with(|server| server.borrow().as_ref().map(Server::pair));
        }
        shown(&window);
    });
    page.on_stop_pairing(|| {
        SERVER.with(|server| server.borrow().as_ref().map(Server::stop_pairing));
    });
    let weak = window.as_weak();
    page.on_remove(move |id| {
        let Some(window) = weak.upgrade() else { return };
        let name = window.global::<SyncPage>().get_peers().iter().find(|peer| peer.id == id).map(|peer| peer.name.to_string()).unwrap_or_default();
        let title = crate::words::put(&own("syncRemoveTitle"), &[("name", &name)]);
        let id = id.to_string();
        crate::menu::ask(&window, &title, &own("syncRemoveBody"), &own("syncRemove"), true, move || {
            SERVER.with(|server| server.borrow().as_ref().map(|server| server.remove(&id)));
        });
    });
    let weak = window.as_weak();
    page.on_share(move |at, on| {
        if let Some(window) = weak.upgrade() {
            share(&window, at.max(0) as usize, on);
        }
    });
    let weak = window.as_weak();
    page.on_copy(move |command| {
        let Some(window) = weak.upgrade() else { return };
        let copied = jukebox_logic::share::copy(&command);
        crate::notice::tell(&window, &own(if copied { "syncCopied" } else { "syncNotCopied" }), !copied);
    });
    let weak = window.as_weak();
    page.on_sync_now(move || {
        let Some(window) = weak.upgrade() else { return };
        SERVER.with(|server| server.borrow().as_ref().map(Server::sync_now));
        shown(&window);
    });
    let weak = window.as_weak();
    page.on_auto_fetch_changed(move |on| {
        crate::settings::write(auto::AUTO_FETCH, if on { "true" } else { "false" });
        if on {
            SERVER.with(|server| server.borrow().as_ref().map(Server::auto_fetch_changed));
        }
        if let Some(window) = weak.upgrade() {
            shared_shown(&window);
        }
    });
    let shows_a_pair = std::env::var_os("JUKEBOX_SYNC_PAIR").is_some();
    // A run for pictures listens only in a data folder of its own, never the user's.
    let shows_a_pair = shows_a_pair && (!testing || std::env::var_os("JUKEBOX_DATA_DIR").is_some());
    if (!testing && paired(&config.kept)) || (testing && shows_a_pair) {
        listening(window, config);
    }
    if shows_a_pair {
        page.invoke_pair();
    }
    shown(window);
}

/// Stops listening as the app closes, so the port and the announcement go with it.
pub fn stop() {
    TICKING.with(|ticking| ticking.borrow_mut().take());
    if let Some(server) = SERVER.with(|server| server.borrow_mut().take()) {
        server.stop();
    }
}
