//! Settings › Sync in a window of Slint's own that draws nothing, over a database and a sync of
//! the test's own, listening on loopback only: Bring new songs by themselves switched and kept
//! (`sync:autoFetch`, §8.2b); Sync now a button that is pressed only with a phone connected (the
//! note under the card saying why it is not), shows a round under way and is not pressed twice.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use serde_json::{Value, json};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle};

use super::*;
use crate::Settings;
use jukebox_logic::sync::crypto::{self, Way};
use jukebox_logic::sync::pairing::Qr;
use jukebox_logic::sync::wire;

fn found(window: &AppWindow, label: &str, role: AccessibleRole) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all()
}

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = found(window, label, role);
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

fn status() -> Status {
    SERVER.with(|server| server.borrow().as_ref().map(Server::status)).expect("listening")
}

/// Waits (a few seconds at most) for the sync to stand as [wanted] says, then shows the page.
fn until(window: &AppWindow, what: &str, wanted: impl Fn(&Status) -> bool) {
    let began = Instant::now();
    while !wanted(&status()) {
        assert!(began.elapsed() < Duration::from_secs(10), "never {what}: {:?}", status());
        std::thread::sleep(Duration::from_millis(20));
    }
    shown(window);
}

/// A phone that pairs by the QR shown and confirms the keys (docs/sync-protocol.md §3).
struct Phone {
    stream: TcpStream,
    reading: Way,
    writing: Way,
}

impl Phone {
    fn pair(qr: &Qr, port: u16) -> Phone {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let client: [u8; 32] = crypto::random_bytes();
        let hi = json!({"t": "hi", "v": 1, "id": crypto::uuid(), "name": "Test phone", "kind": "phone",
            "n": crypto::b64(&client), "pair": crypto::pair_tag(&qr.secret)});
        wire::write_plain(&mut stream, &hi).unwrap();
        let answer = wire::read_plain(&mut stream).unwrap();
        let server = crypto::from_b64(answer["n"].as_str().unwrap()).unwrap();
        let (cs, sc) = crypto::session_keys(&crypto::pair_key(&qr.secret), &client, &server);
        let mut phone = Phone { stream, reading: Way::new(&sc), writing: Way::new(&cs) };
        let ready = json!({"t": "ready", "n": [crypto::b64(&client), crypto::b64(&server)]});
        phone.send(ready.clone());
        assert_eq!(phone.hear(), ready);
        phone
    }

    fn send(&mut self, said: Value) {
        wire::write_sealed(&mut self.stream, &mut self.writing, &said).unwrap();
    }

    fn hear(&mut self) -> Value {
        wire::read_sealed(&mut self.stream, &mut self.reading).unwrap().expect("a frame that opens")
    }

    /// Its side of a round: where it stands (nothing held), and even.
    fn even(&mut self) {
        self.send(json!({"t": "have", "v": {}}));
        self.send(json!({"t": "even"}));
    }

    /// The desktop heard until its even, its batches acknowledged; the kinds heard.
    fn until_even(&mut self) -> Vec<String> {
        let mut heard = Vec::new();
        loop {
            let said = self.hear();
            heard.push(said["t"].as_str().unwrap_or("").to_string());
            match said["t"].as_str().unwrap_or("") {
                "even" => return heard,
                "ops" => self.send(json!({"t": "ack", "v": {}})),
                _ => {}
            }
        }
    }
}

#[test]
fn the_switch_is_kept_and_sync_now_is_a_button() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("jukebox.db");
    crate::settings::keep_in(&database);
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    attach(&window, true);
    window.set_tab(3);
    window.global::<Settings>().set_page("settings-sync".into());
    crate::columns::page_size(&window, 1200., 1600.);
    window.show().unwrap();

    // Bring new songs by themselves: on unless switched off, kept as the local key says.
    let switch = only(&window, "Bring new songs by themselves", AccessibleRole::Switch);
    assert_eq!(switch.accessible_checked(), Some(true));
    switch.mock_single_click(PointerEventButton::Left);
    assert_eq!(crate::settings::read(auto::AUTO_FETCH).as_deref(), Some("false"));
    assert_eq!(switch.accessible_checked(), Some(false));
    switch.mock_single_click(PointerEventButton::Left);
    assert_eq!(crate::settings::read(auto::AUTO_FETCH).as_deref(), Some("true"));
    // Off again for the rest: the phone here answers no asks for its songs.
    switch.mock_single_click(PointerEventButton::Left);

    // Listening, on loopback, in the test's own folder; no phone yet: not to be pressed.
    let config = Config {
        database: database.clone(),
        kept: folder.path().join("sync.json"),
        home: folder.path().into(),
        artwork: folder.path().join("album-artwork"),
        tape_places: folder.path().join("tape-places.json"),
        name: "Test desktop".into(),
        bind: vec!["127.0.0.1:0".parse().unwrap()],
        announce: false,
        library_cache: None,
    };
    assert!(listening(&window, config));
    shown(&window);
    let button = || only(&window, "Sync now", AccessibleRole::Button);
    assert_eq!(button().accessible_enabled(), Some(false), "no phone connected");

    // Paired and connected, its first round under way: running, and not pressed.
    SERVER.with(|server| server.borrow().as_ref().map(Server::pair));
    let qr = Qr::read(&status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::pair(&qr, status().port);
    until(&window, "connected", |status| status.peers.iter().any(|peer| peer.connected && peer.catching_up));
    let page = window.global::<SyncPage>();
    assert!(page.get_connected() && page.get_syncing());
    assert_eq!(button().accessible_enabled(), Some(false), "running");

    // Caught up: pressed, it runs again, and cannot be pressed twice.
    phone.even();
    phone.until_even();
    until(&window, "caught up", |status| status.peers.iter().all(|peer| !peer.catching_up));
    assert!(!page.get_syncing());
    assert_eq!(button().accessible_enabled(), Some(true));
    assert!(found(&window, &own("syncWaiting"), AccessibleRole::Text).is_empty(), "no note while one is connected");
    button().mock_single_click(PointerEventButton::Left);
    assert!(page.get_syncing(), "running at once");
    assert_eq!(button().accessible_enabled(), Some(false));
    assert_eq!(phone.until_even().first().map(String::as_str), Some("have"), "the desktop catches up again");
    phone.even();
    until(&window, "caught up again", |status| status.peers.iter().all(|peer| !peer.catching_up));
    assert_eq!(button().accessible_enabled(), Some(true));

    // Gone: not to be pressed, and the note says why.
    drop(phone);
    until(&window, "gone", |status| status.peers.iter().all(|peer| !peer.connected));
    assert_eq!(button().accessible_enabled(), Some(false));
    assert_eq!(found(&window, &own("syncWaiting"), AccessibleRole::Text).len(), 1, "why it is not pressed");

    stop();
    stop_recording();
}
