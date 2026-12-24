//! The whole base over loopback: the desktop's server, and a phone written from the spec alone
//! (docs/sync-protocol.md §3, §6), sharing only the crypto that the vectors hold to the bytes.
//! They pair, swap entries both ways, meet again and go on from where they were; a phone
//! removed is refused without a word.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::crypto::{self, Key, Way};
use super::log::{self, Entry};
use super::pairing::{self, Qr};
use super::server::{self, Config, Event};
use super::wire;

/// A phone as the spec describes one: its own id, its log and vector in memory.
struct Phone {
    id: String,
    key: Option<Key>,
    log: Vec<Entry>,
    seen: BTreeMap<String, i64>,
    clock: super::hlc::Hlc,
    /// The pictures it has, by hash, and those the desktop asked for.
    pictures: BTreeMap<String, Vec<u8>>,
    asked: Vec<String>,
    /// Its song files by sid, the songs it lists (§8.1), and each song asked for, from where.
    songs: BTreeMap<String, Vec<u8>>,
    offered: Vec<super::transfer::Offered>,
    gets: Vec<(String, u64)>,
    /// The next song asked for is sent only its first chunk, as if the connection then broke.
    cut: bool,
    /// Every `now` the desktop sent (§7.2), and every `do` and `given`, in order.
    nows: Vec<Value>,
    told: Vec<Value>,
    /// Every `latency` the desktop said (§7.1).
    latencies: Vec<Value>,
}

/// One meeting's channel, after the key confirmation.
struct Meeting {
    stream: TcpStream,
    reading: Way,
    writing: Way,
}

impl Meeting {
    fn send(&mut self, said: Value) {
        wire::write_sealed(&mut self.stream, &mut self.writing, &said).unwrap();
    }

    fn hear(&mut self) -> Option<Value> {
        match wire::read_sealed(&mut self.stream, &mut self.reading) {
            Ok(said) => said,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => None,
            Err(error) => panic!("the connection ended: {error}"),
        }
    }
}

impl Phone {
    fn new() -> Phone {
        Phone {
            id: crypto::uuid(),
            key: None,
            log: Vec::new(),
            seen: BTreeMap::new(),
            clock: Default::default(),
            pictures: BTreeMap::new(),
            asked: Vec::new(),
            songs: BTreeMap::new(),
            offered: Vec::new(),
            gets: Vec::new(),
            cut: false,
            nows: Vec::new(),
            latencies: Vec::new(),
            told: Vec::new(),
        }
    }

    fn record(&mut self, k: &str, key: &str, v: Value) {
        let s = self.seen.get(&self.id).copied().unwrap_or(0) + 1;
        self.clock = self.clock.local(crate::library::now_ms());
        self.log.push(Entry { d: self.id.clone(), s, c: self.clock.to_string(), k: k.into(), key: key.into(), v });
        self.seen.insert(self.id.clone(), s);
    }

    /// Greets the desktop at [port]: with [secret] to pair, else with the key kept. None when
    /// the desktop closes without a word.
    fn meet(&mut self, port: u16, secret: Option<&[u8]>) -> Option<Meeting> {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let client: [u8; 32] = crypto::random_bytes();
        let mut hi = json!({"t": "hi", "v": 1, "id": self.id, "name": "Test phone", "kind": "phone", "n": crypto::b64(&client)});
        let key = match secret {
            Some(secret) => {
                hi["pair"] = crypto::pair_tag(secret).into();
                crypto::pair_key(secret)
            }
            None => self.key.unwrap(),
        };
        wire::write_plain(&mut stream, &hi).unwrap();
        let answer = wire::read_plain(&mut stream).ok()?;
        assert_eq!((answer["t"].as_str(), answer["kind"].as_str()), (Some("hi"), Some("desktop")));
        let server = crypto::from_b64(answer["n"].as_str().unwrap()).unwrap();
        let (cs, sc) = crypto::session_keys(&key, &client, &server);
        let mut meeting = Meeting { stream, reading: Way::new(&sc), writing: Way::new(&cs) };
        let ready = json!({"t": "ready", "n": [crypto::b64(&client), crypto::b64(&server)]});
        meeting.send(ready.clone());
        match wire::read_sealed(&mut meeting.stream, &mut meeting.reading) {
            Ok(Some(said)) if said == ready => {}
            // A wrong key: the desktop's ready does not open, and it closes.
            _ => return None,
        }
        self.key = Some(key);
        Some(meeting)
    }

    /// Catches up as §6 says, until both sides are even and every batch sent is acknowledged.
    /// What was received, in order.
    fn catch_up(&mut self, meeting: &mut Meeting) -> Vec<Entry> {
        meeting.send(json!({"t": "have", "v": self.seen}));
        let (mut got, mut heard_even, mut sent_even, mut unacked) = (Vec::new(), false, false, 0);
        while !(heard_even && sent_even && unacked == 0) {
            let said = meeting.hear().expect("the desktop answers in time");
            match said["t"].as_str().unwrap() {
                "have" => {
                    let theirs: BTreeMap<String, i64> = serde_json::from_value(said["v"].clone()).unwrap();
                    let lacking: Vec<&Entry> =
                        self.log.iter().filter(|e| e.s > theirs.get(&e.d).copied().unwrap_or(0)).collect();
                    for batch in lacking.chunks(super::session::BATCH) {
                        meeting.send(json!({"t": "ops", "ops": batch}));
                        unacked += 1;
                    }
                    meeting.send(json!({"t": "even"}));
                    sent_even = true;
                }
                "ops" => {
                    let ops: Vec<Entry> = serde_json::from_value(said["ops"].clone()).unwrap();
                    for op in ops {
                        let next = self.seen.get(&op.d).copied().unwrap_or(0) + 1;
                        assert!(op.s <= next, "a gap: {op:?}");
                        if op.s == next {
                            self.seen.insert(op.d.clone(), op.s);
                            self.clock = self.clock.seen(op.clock());
                            self.log.push(op.clone());
                            got.push(op);
                        }
                    }
                    meeting.send(json!({"t": "ack", "v": self.seen}));
                }
                "ack" => {
                    let acked: BTreeMap<String, i64> = serde_json::from_value(said["v"].clone()).unwrap();
                    assert!(acked.get(&self.id).copied().unwrap_or(0) <= self.seen[&self.id]);
                    unacked -= 1;
                }
                "even" => heard_even = true,
                "get" => self.give(meeting, &said),
                "songs?" => self.list_songs(meeting, &said),
                "now" => self.nows.push(said),
                "do" | "given" | "no" => self.told.push(said),
                "latency" => self.latencies.push(said),
                other => panic!("unexpected {other}"),
            }
        }
        got
    }

    /// Its songs listed as §8.1 says, every one on the page asked for: the desktop asks after
    /// each round to fetch what is new by itself (§8.2b).
    fn list_songs(&mut self, meeting: &mut Meeting, said: &Value) {
        let from = said["from"].as_u64().unwrap_or(0) as usize;
        let page: Vec<&super::transfer::Offered> = self.offered.iter().skip(from).collect();
        meeting.send(json!({"t": "songs", "items": page, "next": null}));
    }

    /// A picture the desktop asked for, sent as §8.2 says.
    fn give(&mut self, meeting: &mut Meeting, said: &Value) {
        if let Some(sid) = said["sid"].as_str() {
            return self.give_song(meeting, sid, said["from"].as_u64().unwrap());
        }
        let hash = said["hash"].as_str().unwrap().to_string();
        self.asked.push(hash.clone());
        let bytes = self.pictures[&hash].clone();
        let from = said["from"].as_u64().unwrap() as usize;
        meeting.send(json!({"t": "chunk", "hash": hash, "at": from, "data": crypto::data_b64(&bytes[from..])}));
        meeting.send(json!({"t": "got", "hash": hash, "size": bytes.len(), "sha256": crypto::sha256_hex(&bytes)}));
    }

    /// What else the desktop says within [wait] (pushed entries, asks for pictures), answered;
    /// the entries received.
    fn linger(&mut self, meeting: &mut Meeting, wait: Duration) -> Vec<Entry> {
        self.linger_until(meeting, wait, |_, _| true)
    }

    /// The same where something is to come, told by [come]: waited for as long as a slow machine
    /// takes, and [wait] of silence after it. A wait of its own length for what the desktop sends
    /// a little over two seconds after a change was too short on one.
    fn linger_until(&mut self, meeting: &mut Meeting, wait: Duration, come: impl Fn(&Self, &[Entry]) -> bool) -> Vec<Entry> {
        let mut got = Vec::new();
        loop {
            let patience = if come(self, &got) { wait } else { Duration::from_secs(20) };
            meeting.stream.set_read_timeout(Some(patience)).unwrap();
            let Some(said) = meeting.hear() else { break };
            match said["t"].as_str().unwrap() {
                "get" => self.give(meeting, &said),
                "songs?" => self.list_songs(meeting, &said),
                "now" => self.nows.push(said),
                "do" | "given" | "no" => self.told.push(said),
                "ops" => {
                    let ops: Vec<Entry> = serde_json::from_value(said["ops"].clone()).unwrap();
                    for op in ops {
                        if op.s == self.seen.get(&op.d).copied().unwrap_or(0) + 1 {
                            self.seen.insert(op.d.clone(), op.s);
                            self.clock = self.clock.seen(op.clock());
                            self.log.push(op.clone());
                            got.push(op);
                        }
                    }
                    meeting.send(json!({"t": "ack", "v": self.seen}));
                }
                _ => {}
            }
        }
        meeting.stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        got
    }

    /// New entries of its own sent while connected, and the desktop's ack waited for.
    fn push(&mut self, meeting: &mut Meeting, from: usize) {
        let new: Vec<&Entry> = self.log[from..].iter().filter(|e| e.d == self.id).collect();
        meeting.send(json!({"t": "ops", "ops": new}));
        loop {
            let said = meeting.hear().expect("an ack");
            match said["t"].as_str().unwrap() {
                "ack" => return,
                "now" => self.nows.push(said),
                "get" => self.give(meeting, &said),
                "songs?" => self.list_songs(meeting, &said),
                _ => {}
            }
        }
    }
}

/// The desktop's side, in a folder of its own, on loopback.
struct Desktop {
    folder: tempfile::TempDir,
    server: Option<server::Server>,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Desktop {
    fn start() -> Desktop {
        let folder = tempfile::tempdir().unwrap();
        let config = Config {
            database: folder.path().join("jukebox.db"),
            kept: folder.path().join("sync.json"),
            home: folder.path().into(),
            artwork: folder.path().join("album-artwork"),
            tape_places: folder.path().join("tape-places.json"),
            name: "Test desktop".into(),
            bind: vec!["127.0.0.1:0".parse().unwrap()],
            announce: false,
            library_cache: None,
        };
        let database = crate::db::open(&config.database).unwrap();
        database
            .execute(
                "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at)
                 VALUES ('desktop:1', 'a.mp3', 'Music/Jukebox/', 'Glass River', 'Nobody Real', 187, 5000, 1)",
                [],
            )
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let told = events.clone();
        let server = server::start(config, move |event| told.lock().unwrap().push(event)).unwrap();
        Desktop { folder, server: Some(server), events }
    }

    fn server(&self) -> &server::Server {
        self.server.as_ref().unwrap()
    }

    fn db(&self) -> rusqlite::Connection {
        crate::db::open(&self.folder.path().join("jukebox.db")).unwrap()
    }

    /// A change made on the desktop, timed by its server's clock.
    fn record(&self, k: &str, key: &str, v: Value) -> Entry {
        let id = self.server().status().id;
        let clock = self.server().clock();
        let mut clock = clock.lock().unwrap();
        log::record(&self.db(), &id, &mut clock, crate::library::now_ms(), k, key, v).unwrap()
    }

    /// The switch for fetching by itself (§8.2b), on unless set.
    fn fetching_by_itself(&self, on: bool) {
        self.db()
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [super::auto::AUTO_FETCH, if on { "true" } else { "false" }],
            )
            .unwrap();
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.db().query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    fn plays(&self) -> i64 {
        self.db().query_row("SELECT count(*) FROM plays WHERE track_id = 'desktop:1'", [], |r| r.get(0)).unwrap()
    }
}

#[test]
fn a_phone_pairs_swaps_both_ways_and_meets_again() {
    let desktop = Desktop::start();
    // Frame by frame: no asking for the phone's songs after each round (§8.2b).
    desktop.fetching_by_itself(false);
    let port = desktop.server().port();
    desktop.record("setting", "ui:theme", json!("glass"));
    desktop.record("setting", "ui:roundness", json!("3"));

    // Nobody paired, nothing pending: refused without a word.
    let mut stranger = Phone::new();
    stranger.key = Some([9; 32]);
    assert!(stranger.meet(port, None).is_none());

    // Three wrong codes drop the pair shown and show a new one.
    desktop.server().pair();
    let first = desktop.server().status().pair.unwrap();
    let mut phone = Phone::new();
    let code = pairing::read_typed(&first.code).unwrap();
    for _ in 0..3 {
        // The right tag but the wrong key: as if the code were mistyped after the tag was sent.
        let mut wrong = Phone::new();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let client: [u8; 32] = crypto::random_bytes();
        let hi = json!({"t": "hi", "v": 1, "id": wrong.id, "name": "x", "kind": "phone", "n": crypto::b64(&client), "pair": crypto::pair_tag(&code)});
        wire::write_plain(&mut stream, &hi).unwrap();
        let answer = wire::read_plain(&mut stream).unwrap();
        let server = crypto::from_b64(answer["n"].as_str().unwrap()).unwrap();
        let (cs, _) = crypto::session_keys(&[1; 32], &client, &server);
        wire::write_sealed(&mut stream, &mut Way::new(&cs), &json!({"t": "ready", "n": []})).unwrap();
        // The desktop closes once it has read it; reading till then keeps the count in order.
        let mut rest = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stream, &mut rest);
        wrong.key = None;
    }
    let second = desktop.server().status().pair.unwrap();
    assert_ne!(second.code, first.code, "a new pair after three failures");
    assert!(phone.meet(port, Some(&code)).is_none(), "the old code is gone");

    // Paired by the QR's secret.
    let qr = Qr::read(&second.qr).unwrap();
    assert!(qr.addresses.iter().all(|a| a.ends_with(&format!(":{port}"))));
    phone.record("song.about", "S1", json!({"title": "Glass River", "artist": "Nobody Real", "dur_s": 187, "size": 5000}));
    phone.record("play", "S1", json!({"at": 1000, "heard": 180000, "done": true, "from": "phone"}));
    phone.record("setting", "ui:coverRoundness", json!("1"));
    phone.record("setting", "library:root", json!("/sdcard/Music"));
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    let got = phone.catch_up(&mut meeting);
    let status = desktop.server().status();
    assert!(status.pair.is_none(), "the pair is used once");
    assert_eq!(status.peers.len(), 1);
    assert_eq!(got.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["ui:theme", "ui:roundness"]);
    assert_eq!(desktop.plays(), 1, "the play landed on the desktop's song");
    assert_eq!(desktop.setting("ui:coverRoundness").as_deref(), Some("1"));
    assert_eq!(desktop.setting("library:root"), None, "a local setting stays where it was made");
    let vector = log::vector(&desktop.db()).unwrap();
    assert_eq!(vector[&phone.id], 4);

    // While connected, a change on the desktop arrives by itself, within the debounce.
    desktop.record("setting", "ui:theme", json!("sunset"));
    meeting.stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let pushed = meeting.hear().expect("pushed while connected");
    assert_eq!(pushed["t"], "ops");
    assert_eq!(pushed["ops"][0]["v"], "sunset");
    drop(meeting);

    // Apart, both change; meeting again with the key kept, only what is new travels.
    desktop.record("setting", "player:jumpSeconds", json!("15"));
    phone.record("play", "S1", json!({"at": 9000, "heard": 30000, "done": false, "from": "phone"}));
    let mut again = phone.meet(port, None).expect("the key is kept");
    let got = phone.catch_up(&mut again);
    let keys: Vec<&str> = got.iter().map(|e| e.key.as_str()).collect();
    assert!(keys == ["ui:theme", "player:jumpSeconds"] || keys == ["player:jumpSeconds"], "{keys:?}");
    assert_eq!(desktop.plays(), 2);
    assert!(desktop.server().status().peers[0].last_sync.is_some());
    drop(again);

    // Removed, the phone is refused without a word.
    let id = phone.id.clone();
    desktop.server().remove(&id);
    assert!(phone.meet(port, None).is_none());
    assert!(desktop.events.lock().unwrap().iter().any(|e| matches!(e, Event::Data(changed) if changed.plays)));
    let Desktop { server, .. } = desktop;
    server.unwrap().stop();
}

/// Phase 2: every kind both ways, seeding, aliases, latest-wins.
mod data;

/// Phase 4: the open link, songs listed and fetched both ways.
mod files;

/// A phone that opens a new link while its last is still open stays connected when the old one
/// ends: the old session let go of its own place, and once the phone's id alone, the new one's
/// with it, so the window said the phone was gone while it was there.
#[test]
fn a_newer_link_stays_connected_when_the_old_one_ends() {
    let desktop = Desktop::start();
    desktop.fetching_by_itself(false);
    let port = desktop.server().port();
    desktop.server().pair();
    let qr = super::pairing::Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut first = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut first);
    let mut second = phone.meet(port, None).expect("met again with the kept key");
    phone.catch_up(&mut second);
    drop(first);
    std::thread::sleep(Duration::from_millis(300));
    let connected = |desktop: &Desktop| desktop.server().status().peers.iter().any(|peer| peer.connected);
    assert!(connected(&desktop), "the newer link is still open");
    drop(second);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!connected(&desktop), "and gone once it ends");
}
