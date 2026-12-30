//! Phase 3 over loopback (docs/sync-protocol.md §7.2–§7.3): what the desktop plays goes to the
//! phone as `now`, by sids each named with its about, at once and every five seconds while it
//! plays, the queue a window from the song playing; what the phone plays is kept for the window
//! with its song here; what the phone asks is told to the window, the unknown answered `no`;
//! the phone's hand.give is answered with the final `now` and `given`; the desktop's hand.give
//! comes back as playing handed here, from where it was plus the time since; play.these both
//! ways; a song handed that is not here is fetched first; and a phone gone takes its playing
//! with it.

use super::*;
use crate::sync::live::{self, Command, Handed, Playing};
use crate::trim::Trim;

/// Waits (answering the phone's part) until the desktop tells the window what [pick] finds.
fn told<T>(phone: &mut Phone, meeting: &mut Meeting, desktop: &Desktop, pick: impl Fn(&Event) -> Option<T>) -> T {
    phone.serve(meeting, &desktop.events, |events| events.iter().any(|event| pick(event).is_some()));
    let events = desktop.events.lock().unwrap();
    events.iter().rev().find_map(pick).unwrap()
}

/// The next frame of kind [t] the phone hears, the rest answered as the phone would.
fn heard(phone: &mut Phone, meeting: &mut Meeting, t: &str) -> Value {
    meeting.stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    loop {
        let said = meeting.hear().unwrap_or_else(|| panic!("no {t} in time"));
        match said["t"].as_str().unwrap() {
            kind if kind == t => return said,
            "ops" => {
                let ops: Vec<Entry> = serde_json::from_value(said["ops"].clone()).unwrap();
                for op in ops {
                    if op.s == phone.seen.get(&op.d).copied().unwrap_or(0) + 1 {
                        phone.seen.insert(op.d.clone(), op.s);
                        phone.log.push(op);
                    }
                }
                meeting.send(json!({"t": "ack", "v": phone.seen}));
            }
            "get" => phone.give(meeting, &said),
            _ => {}
        }
    }
}

fn playing(at: i64) -> Playing {
    Playing {
        track: Some("desktop:2".into()),
        pos: 10_000,
        at,
        playing: true,
        speed: 1.,
        queue: vec!["desktop:2".into(), "desktop:3".into()],
        title: "Desktop Song".into(),
        artist: Some("Desk".into()),
        cover_hash: None,
        dur: Some(200_000),
        trims: [("desktop:3".to_string(), Trim { from: 1200, to: None })].into(),
    }
}

#[test]
fn what_plays_goes_both_ways_and_is_handed_over() {
    let desktop = desktop_with_files();
    desktop.fetching_by_itself(false);
    let mut phone = Phone::new();
    // A song both have, and one only the phone has.
    let kept = phone.has_song("Mine/Kept.mp3", "Kept", song(5, 6000), 180);
    let only_there = phone.has_song("Road/Only There.mp3", "Only There", song(41, 3000), 120);
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut meeting = phone.meet(desktop.server().port(), Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    assert_eq!(phone.nows.first().map(|now| now["sid"].clone()), Some(Value::Null), "nothing plays yet: said at once");

    // The desktop plays: its now names its songs by sids, each with its about.
    let began = crate::library::now_ms();
    desktop.server().playing_is(Some(playing(began)));
    let now = heard(&mut phone, &mut meeting, "now");
    let trimmed = now["queue"][1].as_str().unwrap();
    assert_eq!(live::trims_of(&now), [(trimmed.to_string(), Trim { from: 1200, to: None })].into(), "its trimmed songs named by sid");
    assert!(now.get("cover_hash").is_none(), "none said where the song has no picture of its own");
    let sid = now["sid"].as_str().unwrap().to_string();
    assert_eq!(now["queue"].as_array().unwrap().len(), 2);
    assert_eq!((now["queue"][0].as_str(), now["index"].as_u64()), (Some(sid.as_str()), Some(0)));
    assert!(now["pos"].as_i64().unwrap() >= 10_000 && now["playing"] == true);
    assert_eq!((now["title"].as_str(), now["device"].as_str()), (Some("Desktop Song"), Some("Test desktop")));
    assert_eq!(now["dur"].as_i64(), Some(200_000), "how long the song is, for the seek bar there");
    phone.linger(&mut meeting, Duration::from_millis(2500));
    let about = phone.log.iter().find(|entry| entry.k == "song.about" && entry.key == sid).expect("the song named with its about");
    assert_eq!(about.v["path"], "Rock/Song.mp3");
    assert!(about.v["added"].is_i64(), "{about:?}");

    // Again every five seconds while it plays, further on in the song.
    let again = heard(&mut phone, &mut meeting, "now");
    assert_eq!(again["sid"].as_str(), Some(sid.as_str()));
    assert!(again["pos"].as_i64().unwrap() >= 14_000, "{again}");

    // What the phone plays is kept, with its song here.
    let at = crate::library::now_ms();
    meeting.send(json!({"t": "now", "sid": kept, "pos": 30_000, "at": at - 2000, "playing": true, "speed": 1.0,
        "queue": [kept], "index": 0, "title": "Kept", "artist": "Phone Band", "device": "Pixel"}));
    told(&mut phone, &mut meeting, &desktop, |event| (*event == Event::Now).then_some(()));
    let theirs = desktop.server().theirs();
    assert_eq!(theirs.len(), 1);
    assert_eq!((theirs[0].track.as_deref(), theirs[0].now.device.as_deref()), (Some("desktop:3"), Some("Pixel")));
    assert!(theirs[0].now.pos_at(crate::library::now_ms()) >= 32_000, "elapsed is now less at");

    // Playing a song not here with a cover of its own (§7.2 `cover_hash`): the picture asked
    // for by its hash and kept, and the window told again once it has come, for the strip.
    let cover = song(77, 40_000);
    let cover_hash = crypto::sha256_hex(&cover);
    phone.pictures.insert(cover_hash.clone(), cover.clone());
    desktop.events.lock().unwrap().clear();
    let at = crate::library::now_ms();
    meeting.send(json!({"t": "now", "sid": only_there, "pos": 1000, "at": at, "playing": true, "speed": 1.0,
        "queue": [only_there], "index": 0, "title": "Only There", "device": "Pixel", "cover_hash": cover_hash}));
    phone.linger_until(&mut meeting, Duration::from_secs(1), |phone, _| phone.asked.contains(&cover_hash));
    assert!(phone.asked.contains(&cover_hash), "the cover asked for");
    let picture = desktop.folder.path().join("album-artwork").join(format!("{cover_hash}.jpg"));
    assert_eq!(std::fs::read(&picture).unwrap(), cover, "kept by its hash");
    let theirs = desktop.server().theirs();
    assert_eq!((theirs[0].track.as_deref(), theirs[0].now.cover_hash.as_deref()), (None, Some(cover_hash.as_str())));
    assert!(desktop.events.lock().unwrap().iter().filter(|event| **event == Event::Now).count() >= 2, "told again as it came");
    // Said again, it is not asked for twice.
    phone.asked.clear();
    meeting.send(json!({"t": "now", "sid": only_there, "pos": 2000, "at": at, "playing": true, "speed": 1.0,
        "queue": [only_there], "index": 0, "title": "Only There", "device": "Pixel", "cover_hash": cover_hash}));
    phone.linger(&mut meeting, Duration::from_millis(500));
    assert!(phone.asked.is_empty(), "kept already");

    // Remote control: told to the window; the unknown answered no.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "seek", "pos": 61_000}));
    let command = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, .. } => Some(command.clone()),
        _ => None,
    });
    assert_eq!(command, Command::Seek(61_000));
    meeting.send(json!({"t": "do", "what": "dance"}));
    assert!(heard(&mut phone, &mut meeting, "no")["why"].as_str().unwrap().contains("dance"));
    // The window's doing it answered by the now that follows.
    let own_hash = "c0".repeat(32);
    desktop.server().playing_is(Some(Playing { pos: 61_000, at: crate::library::now_ms(), cover_hash: Some(own_hash.clone()), ..playing(began) }));
    let now = heard(&mut phone, &mut meeting, "now");
    assert!(now["pos"].as_i64().unwrap() >= 61_000);
    assert_eq!(now["cover_hash"].as_str(), Some(own_hash.as_str()), "its picture's hash said");

    // The phone's hand.give: told; the window pauses, then the final now and given.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "hand.give"}));
    let id = phone.id.clone();
    let command = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, peer } if *peer == id => Some(command.clone()),
        _ => None,
    });
    assert_eq!(command, Command::HandGive);
    desktop.server().playing_is(Some(Playing { playing: false, pos: 70_000, at: crate::library::now_ms(), ..playing(began) }));
    assert!(desktop.server().given(&phone.id));
    let given = heard(&mut phone, &mut meeting, "given");
    assert_eq!((given["now"]["sid"].as_str(), given["now"]["playing"].as_bool()), (Some(sid.as_str()), Some(false)));
    assert_eq!(given["now"]["pos"], 70_000, "where it paused");

    // The desktop's hand.give: given back as playing handed here, from where it was plus the
    // time since, its queue's songs found here.
    desktop.events.lock().unwrap().clear();
    assert!(desktop.server().take_over(&phone.id));
    assert_eq!(heard(&mut phone, &mut meeting, "do")["what"], "hand.give");
    let at = crate::library::now_ms();
    meeting.send(json!({"t": "given", "now": {"t": "now", "sid": kept, "pos": 30_000, "at": at - 2000, "playing": true,
        "speed": 1.0, "queue": [kept, only_there], "index": 0, "title": "Kept", "artist": "Phone Band"}}));
    let handed = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Handed(handed) => Some(handed.clone()),
        _ => None,
    });
    assert_eq!(handed.tracks, [Some("desktop:3".to_string()), None]);
    assert!((32_000..34_000).contains(&handed.pos), "{handed:?}");
    assert!(!handed.runs && handed.pos_at(at + 60_000) == handed.pos, "the phone paused as it gave");

    // Continue on the phone: play.these by sids.
    assert!(desktop.server().play_there(&phone.id, vec!["desktop:2".into(), "desktop:4".into()], 0, 5000));
    let asked = heard(&mut phone, &mut meeting, "do");
    assert_eq!((asked["what"].as_str(), asked["pos"].as_i64()), (Some("play.these"), Some(5000)));
    assert_eq!(asked["sids"][0].as_str(), Some(sid.as_str()));
    assert_eq!(asked["sids"].as_array().unwrap().len(), 2);

    // Continue on the computer with a song not here: told with it missing, fetched first.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "play.these", "sids": [only_there, kept], "index": 0, "pos": 1000}));
    let Command::PlayThese(handed) = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, .. } => Some(command.clone()),
        _ => None,
    }) else {
        panic!("play.these")
    };
    assert_eq!(handed, Handed { tracks: vec![None, Some("desktop:3".into())], ..handed.clone() });
    assert!(handed.runs, "the phone plays on until the desktop does");
    let wanted = desktop.server().held_song(&only_there).expect("known by its about");
    assert_eq!(wanted.path, "Road/Only There.mp3");
    assert!(desktop.server().fetch_first(&phone.id, wanted));
    let done = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Fetching(fetching) if fetching.ended => Some(fetching.clone()),
        _ => None,
    });
    assert_eq!((done.done, done.failed), (1, 0));
    assert!(desktop.server().track_of(&only_there).is_some(), "bound, to be played");
    assert_eq!(desktop.file("Road/Only There.mp3").unwrap(), song(41, 3000));

    // Gone, its playing goes with it.
    desktop.events.lock().unwrap().clear();
    drop(meeting);
    let began = Instant::now();
    while !desktop.server().theirs().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(5), "the phone's playing is let go of");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(desktop.events.lock().unwrap().contains(&Event::Now));
    desktop.server.unwrap().stop();
}

/// Nothing new is listed for after a round: new songs come by what their abouts say, never by
/// asking for the phone's whole list (the phone names every new song itself).
#[test]
fn a_round_asks_for_no_list() {
    let desktop = desktop_with_files();
    let mut phone = Phone::new();
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut meeting = phone.meet(desktop.server().port(), Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    meeting.stream.set_read_timeout(Some(Duration::from_millis(1500))).unwrap();
    while let Some(said) = meeting.hear() {
        assert_ne!(said["t"], "songs?", "no list asked for after a round");
        if said["t"] == "ops" {
            meeting.send(json!({"t": "ack", "v": phone.seen}));
        }
    }
    drop(meeting);
    desktop.server.unwrap().stop();
}

/// Both at once (§7.3 `together`): the phone's `together` told to the window with its song and
/// queue found here, `apart` told; this desktop's output latency said as the link opens and again
/// once it moves; what is done here by hand asked of the phone as `do`; a start set ahead said
/// with its `at` ahead.
#[test]
fn together_goes_both_ways() {
    let desktop = desktop_with_files();
    desktop.fetching_by_itself(false);
    // Known before the phone comes: said as the link opens.
    desktop.server().latency_is(42);
    let mut phone = Phone::new();
    let kept = phone.has_song("Mine/Kept.mp3", "Kept", song(5, 6000), 180);
    let only_there = phone.has_song("Road/Only There.mp3", "Only There", song(41, 3000), 120);
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut meeting = phone.meet(desktop.server().port(), Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    assert_eq!(phone.latencies.first().map(|said| said["ms"].clone()), Some(json!(42)), "said as the link opens");

    // Said again once the phone's own now shows it listens.
    meeting.send(json!({"t": "now", "sid": null, "device": "Pixel"}));
    assert_eq!(heard(&mut phone, &mut meeting, "latency")["ms"], 42, "said again once the phone listens");

    // Moved: said again; told the same, not.
    desktop.server().latency_is(180);
    assert_eq!(heard(&mut phone, &mut meeting, "latency")["ms"], 180);
    desktop.server().latency_is(180);
    desktop.server().playing_is(None);
    let next = heard(&mut phone, &mut meeting, "now");
    assert_eq!(next["sid"], Value::Null, "the latency told the same is not said twice");

    // together: its song and queue found here, the start on this desktop's clock.
    desktop.events.lock().unwrap().clear();
    let start = crate::library::now_ms() + 1500;
    meeting.send(json!({"t": "do", "what": "together", "sid": kept, "pos": 61_000, "start": start, "queue": [kept, only_there], "index": 0}));
    let id = phone.id.clone();
    let Command::Together(together) = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, peer } if *peer == id => Some(command.clone()),
        _ => None,
    }) else {
        panic!("together")
    };
    assert_eq!((together.sid.as_str(), together.pos, together.start), (kept.as_str(), 61_000, start));
    assert_eq!(together.tracks, [Some("desktop:3".to_string()), None]);
    assert_eq!(together.peer, phone.id);

    // Started held until a moment ahead: said with its at then, where it will be.
    let ahead = crate::library::now_ms() + 1380;
    desktop.server().playing_is(Some(Playing { pos: 61_000, at: ahead, ..playing(ahead) }));
    let now = heard(&mut phone, &mut meeting, "now");
    assert_eq!((now["pos"].as_i64(), now["at"].as_i64()), (Some(61_000), Some(ahead)));

    // Done here by hand: asked of the phone.
    assert!(desktop.server().do_there(&phone.id, &Command::Pause));
    assert_eq!(heard(&mut phone, &mut meeting, "do")["what"], "pause");
    assert!(desktop.server().do_there(&phone.id, &Command::Seek(90_500)));
    let seek = heard(&mut phone, &mut meeting, "do");
    assert_eq!((seek["what"].as_str(), seek["pos"].as_i64()), (Some("seek"), Some(90_500)));
    assert!(desktop.server().do_there(&phone.id, &Command::Next));
    assert_eq!(heard(&mut phone, &mut meeting, "do")["what"], "next");
    assert!(desktop.server().do_there(&phone.id, &Command::Apart));
    assert_eq!(heard(&mut phone, &mut meeting, "do")["what"], "apart");
    assert!(!desktop.server().do_there(&phone.id, &Command::HandGive), "only the remote control's and apart go this way");

    // The phone's apart, told; a together without its start refused.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "apart"}));
    let command = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, .. } => Some(command.clone()),
        _ => None,
    });
    assert_eq!(command, Command::Apart);
    meeting.send(json!({"t": "do", "what": "together", "sid": kept}));
    assert!(heard(&mut phone, &mut meeting, "no")["why"].as_str().unwrap().contains("start"));
    // Its own latency heard and let be.
    meeting.send(json!({"t": "latency", "ms": 90}));
    phone.linger(&mut meeting, Duration::from_millis(300));
    drop(meeting);
    desktop.server.unwrap().stop();
}

/// Both devices, one control (§7.4 `linked`): the phone's `linked` told to the window with its
/// window's songs found here; its `link` and `unlink` told; what is asked of it goes as `do` by
/// sids (a link from here with what plays here), and a song a start waits for is said to be
/// fetched and then ready.
#[test]
fn linked_goes_both_ways() {
    use crate::sync::linked::Want;
    let desktop = desktop_with_files();
    desktop.fetching_by_itself(false);
    let mut phone = Phone::new();
    let kept = phone.has_song("Mine/Kept.mp3", "Kept", song(5, 6000), 180);
    let only_there = phone.has_song("Road/Only There.mp3", "Only There", song(41, 3000), 120);
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut meeting = phone.meet(desktop.server().port(), Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    let id = phone.id.clone();

    // The phone links, then says its state.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "link"}));
    let command = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, peer } if *peer == id => Some(command.clone()),
        _ => None,
    });
    assert_eq!(command, Command::Link);
    let start = crate::library::now_ms() + 500;
    meeting.send(json!({"t": "linked", "rev": 1, "sid": kept, "pos": 1000, "start": start, "playing": true,
        "queue": [kept, only_there], "index": 0, "shuffle": false, "repeat": "off", "speed": 1.0, "pitch": 1.0,
        "fade_at": 172_000, "fade": {"auto_ms": 8000, "manual_ms": 0, "pause_ms": 300, "seek_ms": 0, "equal_power": true}}));
    let linked = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Linked(linked) => Some(linked.clone()),
        _ => None,
    });
    assert_eq!((linked.peer.as_str(), linked.rev, linked.start), (id.as_str(), 1, Some(start)));
    assert_eq!(linked.tracks, [Some("desktop:3".to_string()), None], "its window found here");
    assert_eq!(linked.crossfade(), Some((172., 8.)));

    // Asked of it: by sids, each named first.
    assert!(desktop.server().want(&id, Want::Link { tracks: vec!["desktop:2".into()], index: 0, pos: 5000, at: 99, playing: true }));
    let link = heard(&mut phone, &mut meeting, "do");
    assert_eq!((link["what"].as_str(), link["pos"].as_i64(), link["playing"].as_bool()), (Some("link"), Some(5000), Some(true)));
    let sid = link["sids"][0].as_str().unwrap().to_string();
    assert!(phone.log.iter().any(|entry| entry.k == "song.about" && entry.key == sid), "named before it went");
    assert!(desktop.server().want(&id, Want::QueueMove { from: 1, to: 3 }));
    let moved = heard(&mut phone, &mut meeting, "do");
    assert_eq!((moved["what"].as_str(), moved["from"].as_u64(), moved["to"].as_u64()), (Some("queue.move"), Some(1), Some(3)));

    // A start's song not here: said to be fetched, then ready.
    assert!(desktop.server().fetching_first(&id, &only_there));
    let no = heard(&mut phone, &mut meeting, "no");
    assert_eq!((no["why"].as_str(), no["sid"].as_str()), (Some("fetching"), Some(only_there.as_str())));
    assert!(desktop.server().ready(&id, &only_there));
    assert_eq!(heard(&mut phone, &mut meeting, "ready")["sid"].as_str(), Some(only_there.as_str()));

    // Let go there.
    desktop.events.lock().unwrap().clear();
    meeting.send(json!({"t": "do", "what": "unlink"}));
    let command = told(&mut phone, &mut meeting, &desktop, |event| match event {
        Event::Asked { command, .. } => Some(command.clone()),
        _ => None,
    });
    assert_eq!(command, Command::Unlink);
    drop(meeting);
    desktop.server.unwrap().stop();
}
