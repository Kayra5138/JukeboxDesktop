//! Phase 4 over loopback (docs/sync-protocol.md §6 the open link, §8 files): the desktop
//! catches up again mid-link both ways; it lists its songs to the phone page by page, each given
//! a sid, and sends a file from where it is asked; it asks the phone for its songs page by page,
//! leaves out what it has, and fetches what is ticked one file at a time, going on from the
//! part it holds after the connection breaks, keeping a song whose place is taken beside it and
//! never over it, matching the same song in its place, binding each to its sid so that the plays
//! and list entries that waited for it are made real. Every file in a folder of the test's own.

use std::collections::BTreeSet;
use std::time::Instant;

use super::*;
use crate::sync::server::Fetching;
use crate::sync::transfer::Offered;
use crate::sync::{files, fingerprint};

fn song(seed: u32, n: usize) -> Vec<u8> {
    (0..n as u32).map(|i| ((i.wrapping_mul(seed) + 7) % 253) as u8).collect()
}

impl Phone {
    /// A song asked for by its sid, sent from [from] as §8.2 says: in chunks, then `got`; only
    /// the first chunk where the phone is to break off.
    pub(super) fn give_song(&mut self, meeting: &mut Meeting, sid: &str, from: u64) {
        self.gets.push((sid.to_string(), from));
        let Some(bytes) = self.songs.get(sid).cloned() else {
            meeting.send(json!({"t": "no", "sid": sid, "why": "not here"}));
            return;
        };
        let mut at = from as usize;
        for chunk in bytes[at..].chunks(files::CHUNK) {
            meeting.send(json!({"t": "chunk", "sid": sid, "at": at, "data": crypto::data_b64(chunk)}));
            at += chunk.len();
            if self.cut {
                return;
            }
        }
        meeting.send(json!({"t": "got", "sid": sid, "size": bytes.len(), "sha256": crypto::sha256_hex(&bytes)}));
    }

    /// A song the phone has, at [path] within its library, logged as the phone logs one (its
    /// `song.about` with its fingerprint) and listed.
    fn has_song(&mut self, path: &str, title: &str, bytes: Vec<u8>, dur_s: i64) -> String {
        let sid = crypto::uuid();
        let about = json!({"title": title, "artist": "Phone Band", "dur_s": dur_s, "size": bytes.len(), "tail": fingerprint::tail_of(&bytes), "path": path});
        self.record("song.about", &sid, about);
        self.offered.push(Offered {
            sid: sid.clone(),
            path: path.into(),
            size: bytes.len() as u64,
            dur_s,
            title: title.into(),
            artist: Some("Phone Band".into()),
            album: None,
            cover_hash: None,
            tape: false,
        });
        self.songs.insert(sid.clone(), bytes);
        sid
    }

    /// Answers the desktop until [done] says so of what it told the window: its asks for songs
    /// two at a time (a page may hold fewer than the most), for files, its entries acked; true
    /// once the phone has broken off a file (`cut`), to drop the connection.
    fn serve(&mut self, meeting: &mut Meeting, events: &Arc<Mutex<Vec<Event>>>, done: impl Fn(&[Event]) -> bool) -> bool {
        meeting.stream.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let began = Instant::now();
        loop {
            if done(&events.lock().unwrap()) {
                meeting.stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                return false;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "the desktop never got there: {:?}", events.lock().unwrap());
            let Some(said) = meeting.hear() else { continue };
            match said["t"].as_str().unwrap() {
                "now" => self.nows.push(said),
                "do" | "given" | "no" => self.told.push(said),
                "songs?" => {
                    let from = said["from"].as_u64().unwrap() as usize;
                    let page: Vec<&Offered> = self.offered.iter().skip(from).take(2).collect();
                    let next = (from + 2 < self.offered.len()).then_some(from + 2);
                    meeting.send(json!({"t": "songs", "items": page, "next": next}));
                }
                "get" => {
                    let cut = self.cut;
                    self.give(meeting, &said);
                    if cut && said["sid"].is_string() {
                        self.cut = false;
                        return true;
                    }
                }
                "ops" => {
                    let ops: Vec<Entry> = serde_json::from_value(said["ops"].clone()).unwrap();
                    for op in ops {
                        if op.s == self.seen.get(&op.d).copied().unwrap_or(0) + 1 {
                            self.seen.insert(op.d.clone(), op.s);
                            self.log.push(op);
                        }
                    }
                    meeting.send(json!({"t": "ack", "v": self.seen}));
                }
                _ => {}
            }
        }
    }
}

fn offered_of(events: &[Event]) -> Option<Vec<Offered>> {
    events.iter().rev().find_map(|event| match event {
        Event::Offered { songs, .. } => Some(songs.clone().expect("the phone's songs matched")),
        _ => None,
    })
}

fn last_fetching(events: &[Event]) -> Option<Fetching> {
    events.iter().rev().find_map(|event| match event {
        Event::Fetching(fetching) => Some(fetching.clone()),
        _ => None,
    })
}

/// The desktop with a song file in a place the phone also has one, another the phone has too,
/// and the twin of one of the phone's in its place.
fn desktop_with_files() -> Desktop {
    let desktop = Desktop::start();
    let music = desktop.folder.path().join("Music").join("Jukebox");
    for folder in ["Rock", "Same", "Mine"] {
        std::fs::create_dir_all(music.join(folder)).unwrap();
    }
    std::fs::write(music.join("Rock").join("Song.mp3"), song(3, 5000)).unwrap();
    std::fs::write(music.join("Mine").join("Kept.mp3"), song(5, 6000)).unwrap();
    std::fs::write(music.join("Same").join("Twin.mp3"), song(9, 4000)).unwrap();
    desktop
        .db()
        .execute_batch(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at) VALUES
             ('desktop:2', 'Song.mp3', 'Music/Jukebox/Rock/', 'Desktop Song', 'Desk', 200, 5000, 1),
             ('desktop:3', 'Kept.mp3', 'Music/Jukebox/Mine/', 'Kept', 'Desk', 180, 6000, 1),
             ('desktop:4', 'Twin.mp3', 'Music/Jukebox/Same/', 'Twin', 'Desk', 150, 4000, 1);",
        )
        .unwrap();
    desktop
}

#[test]
fn the_open_link_catches_up_again_both_ways() {
    let desktop = desktop_with_files();
    // Frame by frame: no asking for the phone's songs after each round (§8.2b).
    desktop.fetching_by_itself(false);
    let port = desktop.server().port();
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);

    // The phone catches up again over the open link: a have, answered with the desktop's own
    // have, what the phone lacks and even.
    desktop.record("setting", "ui:theme", json!("sunset"));
    phone.record("setting", "ui:roundness", json!("4"));
    let got = phone.catch_up(&mut meeting);
    assert!(got.iter().any(|e| e.key == "ui:theme"), "{got:?}");
    assert_eq!(desktop.setting("ui:roundness").as_deref(), Some("4"));

    // The desktop's Sync now: its have, what the phone lacks, even; answered in kind.
    desktop.record("setting", "ui:theme", json!("glass"));
    desktop.server().sync_now();
    meeting.stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut saw = Vec::new();
    while !saw.contains(&"even".to_string()) {
        let said = meeting.hear().expect("the desktop catches up again");
        let kind = said["t"].as_str().unwrap().to_string();
        if kind == "have" {
            meeting.send(json!({"t": "have", "v": phone.seen}));
            meeting.send(json!({"t": "even"}));
        }
        if kind == "ops" {
            meeting.send(json!({"t": "ack", "v": phone.seen}));
        }
        saw.push(kind);
    }
    assert_eq!(saw.first().map(String::as_str), Some("have"), "{saw:?}");
    // Nothing loops: after even the desktop is quiet but for what is new.
    meeting.stream.set_read_timeout(Some(Duration::from_millis(600))).unwrap();
    while let Some(said) = meeting.hear() {
        assert_ne!(said["t"], "have", "the desktop answered a have with a have again");
    }

    // Covers by their hash over the open link, both ways (§8.2): a cover chosen on the phone for
    // a song the desktop has is asked for and kept; one the desktop keeps is sent when asked.
    let picture = song(41, 70_000);
    let hash = crypto::sha256_hex(&picture);
    phone.pictures.insert(hash.clone(), picture.clone());
    let sid = crypto::uuid();
    let rock = song(3, 5000);
    let from = phone.log.len();
    phone.record("song.about", &sid, json!({"title": "Desktop Song", "artist": "Desk", "dur_s": 200, "size": 5000, "tail": fingerprint::tail_of(&rock)}));
    phone.record("song.cover", &sid, json!({"hash": hash}));
    phone.push(&mut meeting, from);
    phone.linger_until(&mut meeting, Duration::from_secs(1), |phone, _| phone.asked.contains(&hash));
    assert!(phone.asked.contains(&hash), "the desktop asked for the cover");
    let kept = desktop.folder.path().join("album-artwork").join(format!("{hash}.jpg"));
    assert_eq!(std::fs::read(&kept).unwrap(), picture);
    let own = song(43, 600_000);
    let own_hash = crypto::sha256_hex(&own);
    std::fs::write(desktop.folder.path().join("album-artwork").join(format!("{own_hash}.jpg")), &own).unwrap();
    meeting.send(json!({"t": "get", "hash": own_hash, "from": 0}));
    let mut received = Vec::new();
    loop {
        let said = meeting.hear().expect("the picture");
        match said["t"].as_str().unwrap() {
            "chunk" if said["hash"] == own_hash.as_str() => received.extend(crypto::from_data_b64(said["data"].as_str().unwrap()).unwrap()),
            "got" => {
                assert_eq!(said["sha256"], own_hash.as_str());
                break;
            }
            "ops" => meeting.send(json!({"t": "ack", "v": phone.seen})),
            _ => {}
        }
    }
    assert_eq!(received, own);
    drop(meeting);
    desktop.server.unwrap().stop();
}

#[test]
fn the_desktop_lists_its_songs_and_sends_a_file() {
    let desktop = desktop_with_files();
    let music = desktop.folder.path().join("Music").join("Jukebox");
    // More songs than a page holds, and a tape, listed too (§8.1, "Tapes").
    std::fs::create_dir_all(music.join("Many")).unwrap();
    std::fs::create_dir_all(music.join("Tapes")).unwrap();
    std::fs::write(music.join("Tapes").join("Book.mp3"), song(13, 900)).unwrap();
    {
        let db = desktop.db();
        let work = crate::db::work(&db).unwrap();
        for n in 0..1001 {
            let name = format!("{n:04}.mp3");
            std::fs::write(music.join("Many").join(&name), song(n + 20, 100)).unwrap();
            work.execute(
                "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at)
                 VALUES (?1, ?2, 'Music/Jukebox/Many/', ?2, NULL, 1, 100, 1)",
                rusqlite::params![format!("desktop:{}", 10 + n), name],
            )
            .unwrap();
        }
        work.execute(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at)
             VALUES ('desktop:9', 'Book.mp3', 'Music/Jukebox/Tapes/', 'Book', NULL, 60, 900, 1)",
            [],
        )
        .unwrap();
        work.commit().unwrap();
    }
    // A big song, sent in more than one chunk.
    let big = song(17, files::CHUNK * 2 + 1234);
    std::fs::write(music.join("Mine").join("Kept.mp3"), &big).unwrap();

    let port = desktop.server().port();
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);

    let mut items: Vec<Offered> = Vec::new();
    let mut from = Some(0u64);
    let mut pages = Vec::new();
    while let Some(at) = from {
        meeting.send(json!({"t": "songs?", "from": at}));
        let page = loop {
            let said = meeting.hear().expect("a page");
            if said["t"] == "songs" {
                break said;
            }
            if said["t"] == "ops" {
                meeting.send(json!({"t": "ack", "v": phone.seen}));
            }
        };
        let got: Vec<Offered> = serde_json::from_value(page["items"].clone()).unwrap();
        pages.push(got.len());
        items.extend(got);
        from = page["next"].as_u64();
    }
    assert_eq!(pages, [1000, 5], "1001 + Rock, Mine, Same and the tape; no song without its file");
    assert!(items.iter().all(|item| !item.sid.is_empty()));
    let tape = items.iter().find(|item| item.path == "Tapes/Book.mp3").expect("the tape, its path kept under the root");
    assert!(tape.tape && items.iter().filter(|item| item.tape).count() == 1, "said a tape, and only it");
    let page = serde_json::to_value(items.iter().find(|item| item.path == "Rock/Song.mp3").unwrap()).unwrap();
    assert!(page.get("tape").is_none(), "absent for a song: {page}");
    let sids: BTreeSet<&str> = items.iter().map(|item| item.sid.as_str()).collect();
    assert_eq!(sids.len(), items.len(), "a sid each");
    let kept = items.iter().find(|item| item.path == "Mine/Kept.mp3").expect("listed by its path within the root");
    assert_eq!((kept.size, kept.dur_s, kept.title.as_str()), (big.len() as u64, 180, "Kept"));
    let abouts: i64 = desktop.count("SELECT count(*) FROM sync_log WHERE kind = 'song.about'");
    assert_eq!(abouts, 1005, "each song's song.about logged as it was given its sid");
    // Its about names it as the list does, from the library's root, and says when it came
    // (§5.2: the phone fetches by itself what came after the two met).
    let about: Value = serde_json::from_str(
        &desktop.text(&format!("SELECT value FROM sync_log WHERE kind = 'song.about' AND key = '{}'", kept.sid)).unwrap(),
    )
    .unwrap();
    assert_eq!(about["path"], "Mine/Kept.mp3", "{about}");
    assert!(about["added"].as_i64().is_some_and(|added| added > 1_000_000_000_000), "{about}");

    // The file, whole, then from where a broken transfer left off.
    for from in [0, files::CHUNK as u64 + 10] {
        meeting.send(json!({"t": "get", "sid": kept.sid, "from": from}));
        let mut received = Vec::new();
        let got = loop {
            let said = meeting.hear().expect("the file");
            match said["t"].as_str().unwrap() {
                "chunk" => {
                    assert_eq!(said["at"].as_u64().unwrap(), from + received.len() as u64);
                    received.extend(crypto::from_data_b64(said["data"].as_str().unwrap()).unwrap());
                }
                "got" => break said,
                "ops" => meeting.send(json!({"t": "ack", "v": phone.seen})),
                _ => {}
            }
        };
        assert_eq!(received, big[from as usize..]);
        assert_eq!(got["size"].as_u64().unwrap(), big.len() as u64);
        assert_eq!(got["sha256"], crypto::sha256_hex(&big), "the whole file's hash");
    }
    meeting.send(json!({"t": "get", "sid": "no-such-song", "from": 0}));
    let refused = loop {
        let said = meeting.hear().expect("an answer");
        if said["t"] == "no" {
            break said;
        }
    };
    assert_eq!(refused["sid"], "no-such-song");
    drop(meeting);
    desktop.server.unwrap().stop();
}

impl Desktop {
    fn file(&self, within: &str) -> Option<Vec<u8>> {
        std::fs::read(within.split('/').fold(self.folder.path().join("Music").join("Jukebox"), |path, part| path.join(part))).ok()
    }
}

#[test]
fn the_desktop_fetches_what_only_the_phone_has() {
    let desktop = desktop_with_files();
    let port = desktop.server().port();
    let mut phone = Phone::new();
    // A big song new to the desktop, which the connection breaks in; one whose place is taken
    // by another song; the twin of one the desktop has, matched and left out; two more, for
    // pages; and one in a place that climbs out of the library.
    let big = song(21, files::CHUNK * 2 + 777);
    let road = phone.has_song("Road/Glass Song.mp3", "Glass Song", big.clone(), 240);
    let rock = phone.has_song("Rock/Song.mp3", "Phone Song", song(23, 3000), 200);
    phone.has_song("Elsewhere/Kept.mp3", "Kept", std::fs::read(desktop.folder.path().join("Music/Jukebox/Mine/Kept.mp3")).unwrap(), 180);
    let more = phone.has_song("More/One.mp3", "One", song(29, 1200), 61);
    phone.has_song("More/Two.mp3", "Two", song(31, 1300), 62);
    let climbing = phone.has_song("../Outside.mp3", "Outside", song(37, 800), 30);
    // Heard and listed on the phone before the desktop has the file.
    phone.record("play", &road, json!({"at": 7000, "heard": 240000, "done": true, "from": "phone"}));
    let list = crypto::uuid();
    phone.record("list", &list, json!({"name": "Road trip"}));
    phone.record("list.items", &list, json!([road, rock]));

    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    let absent = crate::sync::songs::absent_id("Glass Song", Some("Phone Band"));
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM plays WHERE track_id = '{absent}'")), 1, "kept by its name until the file comes");
    assert_eq!(desktop.count("SELECT count(*) FROM sync_log WHERE kind = 'list.items' AND applied = 0"), 1, "waits for its songs");

    // The phone's songs, every page, less the one the desktop has.
    assert!(desktop.server().ask_songs(&phone.id));
    phone.serve(&mut meeting, &desktop.events, |events| offered_of(events).is_some());
    let offered = offered_of(&desktop.events.lock().unwrap()).unwrap();
    let paths: Vec<&str> = offered.iter().map(|song| song.path.as_str()).collect();
    assert_eq!(paths, ["../Outside.mp3", "More/One.mp3", "More/Two.mp3", "Road/Glass Song.mp3", "Rock/Song.mp3"]);

    // Fetched: the big one broken off after its first chunk.
    let ticked: Vec<Offered> = offered.iter().filter(|song| [&road, &rock, &climbing].contains(&&song.sid)).cloned().collect();
    phone.cut = true;
    assert!(desktop.server().fetch(&phone.id, ticked));
    let broke = phone.serve(&mut meeting, &desktop.events, |_| false);
    assert!(broke);
    drop(meeting);
    let dropped = {
        let began = Instant::now();
        loop {
            if let Some(fetching) = last_fetching(&desktop.events.lock().unwrap()).filter(|f| f.dropped) {
                break fetching;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "the desktop never saw the phone go");
            std::thread::yield_now();
        }
    };
    assert!(dropped.ended && dropped.done == 0, "{dropped:?}");
    assert_eq!(dropped.failed, 1, "the path out of the library is let go");
    let part = desktop.folder.path().join("Music/Jukebox/Road/Glass Song.mp3.part");
    assert_eq!(std::fs::metadata(&part).unwrap().len(), files::CHUNK as u64, "the part held");

    // Back: caught up, the fetch goes on by itself from the part held.
    desktop.events.lock().unwrap().clear();
    let mut meeting = phone.meet(port, None).unwrap();
    phone.catch_up(&mut meeting);
    phone.serve(&mut meeting, &desktop.events, |events| last_fetching(events).is_some_and(|f| f.ended));
    assert_eq!(phone.gets.iter().filter(|(sid, _)| *sid == road).map(|(_, from)| *from).collect::<Vec<_>>(), [0, files::CHUNK as u64]);
    let done = last_fetching(&desktop.events.lock().unwrap()).unwrap();
    assert_eq!((done.done, done.failed, done.dropped), (2, 0, false), "{done:?}");
    assert!(!part.exists());
    assert_eq!(desktop.file("Road/Glass Song.mp3").unwrap(), big, "in the same place under the root");
    assert_eq!(desktop.file("Rock/Song (2).mp3").unwrap(), song(23, 3000), "beside the song whose place it is");
    assert_eq!(desktop.file("Rock/Song.mp3").unwrap(), song(3, 5000), "which is never written over");
    assert!(!desktop.folder.path().join("Music/Outside.mp3").exists());

    // Bound to their sids, the play moved to the song, the list made with both.
    let track_of = |sid: &str| desktop.text(&format!("SELECT track_id FROM sync_songs WHERE sid = '{sid}'")).unwrap();
    let road_track = track_of(&road);
    let rock_track = track_of(&rock);
    assert_eq!(desktop.text(&format!("SELECT filename FROM track_files WHERE track_id = '{rock_track}'")).as_deref(), Some("Song (2).mp3"));
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM plays WHERE track_id = '{road_track}' AND started_at = 7000")), 1);
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM plays WHERE track_id = '{absent}'")), 0);
    assert_eq!(desktop.count("SELECT count(*) FROM sync_log WHERE kind = 'list.items' AND applied = 0"), 0, "made real");
    let listed: Vec<String> = {
        let db = desktop.db();
        let mut query = db
            .prepare("SELECT track_id FROM playlist_tracks JOIN playlists ON playlists.id = playlist_id WHERE playlists.name = 'Road trip' ORDER BY playlist_tracks.position")
            .unwrap();
        query.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(listed, [road_track.clone(), rock_track]);
    assert!(desktop.events.lock().unwrap().iter().any(|e| matches!(e, Event::Data(changed) if changed.songs)), "the library is read again");

    // Asked again, the songs fetched are here and left out.
    desktop.events.lock().unwrap().clear();
    assert!(desktop.server().ask_songs(&phone.id));
    phone.serve(&mut meeting, &desktop.events, |events| offered_of(events).is_some());
    let left: Vec<String> = offered_of(&desktop.events.lock().unwrap()).unwrap().into_iter().map(|song| song.path).collect();
    assert_eq!(left, ["../Outside.mp3", "More/One.mp3", "More/Two.mp3"]);

    // A song whose twin is already in its place (the same size, the length within a second) is
    // matched there: nothing asked for, nothing written.
    let twin = phone.has_song("Same/Twin.mp3", "Twin", song(9, 4000), 151);
    let gets = phone.gets.len();
    let offered_twin = phone.offered.last().cloned().unwrap();
    assert!(desktop.server().fetch(&phone.id, vec![offered_twin]));
    phone.serve(&mut meeting, &desktop.events, |events| last_fetching(events).is_some_and(|f| f.ended && f.done == 1));
    assert_eq!(phone.gets.len(), gets);
    assert_eq!(track_of(&twin), "desktop:4");
    assert!(!desktop.folder.path().join("Music/Jukebox/Same/Twin (2).mp3").exists());
    let _ = more;
    drop(meeting);
    desktop.server.unwrap().stop();
}

/// Tapes between devices, and songs fetched by themselves (§8.1 "Tapes", §8.2b).
mod auto;

/// Phase 3: what plays, both ways, and handed over.
mod live;
