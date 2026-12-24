//! Phase 2 over loopback (docs/sync-protocol.md §4–§6): what is changed on the desktop through
//! its own building blocks arrives at the phone, seeded at the first meeting and live after it;
//! what the phone sends is made real on the desktop through the same building blocks; the latest
//! wins under crossing edits, tombstones take things away, two sids of one song are joined, and
//! the first meeting is seeded exactly once.

use std::collections::BTreeSet;

use rusqlite::Connection;

use super::*;
use crate::sync::{Me, apply, fingerprint, hlc::Hlc, record_with};

fn song(seed: u32, n: u32) -> Vec<u8> {
    (0..n).map(|i| ((i * seed + 3) % 251) as u8).collect()
}

impl Phone {
    /// A change made on the phone at its clock's [ms].
    fn record_at(&mut self, ms: i64, k: &str, key: &str, v: Value) {
        let s = self.seen.get(&self.id).copied().unwrap_or(0) + 1;
        self.clock = self.clock.local(ms);
        self.log.push(Entry { d: self.id.clone(), s, c: self.clock.to_string(), k: k.into(), key: key.into(), v });
        self.seen.insert(self.id.clone(), s);
    }
}

/// The desktop with two songs whose files are there (b.mp3, c.mp3), beside the one of the base
/// test whose file is not.
fn desktop_with_songs() -> (Desktop, Vec<Vec<u8>>) {
    let desktop = Desktop::start();
    let music = desktop.folder.path().join("Music").join("Jukebox");
    std::fs::create_dir_all(&music).unwrap();
    let songs = vec![song(7, 90_000), song(11, 80_000)];
    std::fs::write(music.join("b.mp3"), &songs[0]).unwrap();
    std::fs::write(music.join("c.mp3"), &songs[1]).unwrap();
    desktop
        .db()
        .execute_batch(&format!(
            "INSERT INTO track_files (track_id, filename, folder, title, artist, duration_sec, size, seen_at) VALUES
             ('desktop:2', 'b.mp3', 'Music/Jukebox/', 'Blue Hour', 'Nobody Real', 200, {}, 1),
             ('desktop:3', 'c.mp3', 'Music/Jukebox/', 'Night Drive', 'Somebody Else', 210, {}, 1);",
            songs[0].len(),
            songs[1].len()
        ))
        .unwrap();
    (desktop, songs)
}

impl Desktop {
    fn me(&self) -> Me {
        Me {
            id: self.server().status().id,
            clock: self.server().clock(),
            home: self.folder.path().into(),
            artwork: self.folder.path().join("album-artwork"),
            database: self.folder.path().join("jukebox.db"),
        }
    }

    /// What is changed on this thread logged as the window logs it once a phone is paired.
    fn recording(&self) {
        record_with(Some(self.me()));
        crate::settings::keep_in(&self.folder.path().join("jukebox.db"));
    }

    pub(super) fn count(&self, sql: &str) -> i64 {
        self.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    pub(super) fn text(&self, sql: &str) -> Option<String> {
        self.db().query_row(sql, [], |r| r.get(0)).ok()
    }

    fn own_seq(&self) -> i64 {
        log::vector(&self.db()).unwrap().get(&self.server().status().id).copied().unwrap_or(0)
    }
}

/// State made on the desktop before any phone is paired, through the app's building blocks.
fn state_before_pairing(db: &Connection, tape_places: &std::path::Path) -> i64 {
    use crate::lists::write;
    let list = write::create_list(db, "Road", 10).unwrap();
    write::add_to_list(db, list, &["desktop:2".into(), "desktop:3".into()], 11).unwrap();
    let favorites = write::ensure_favorites(db, "Favorites", 12).unwrap();
    write::add_to_list(db, favorites, &["desktop:2".into()], 12).unwrap();
    let edit = crate::details::store::Row {
        track_id: "desktop:3".into(),
        status: "manual".into(),
        source: Some("manual".into()),
        title: Some("Night Version".into()),
        year: Some(1999),
        ..Default::default()
    };
    crate::details::store::save(db, &edit, 13).unwrap();
    crate::details::store::add_tag_to(db, &["desktop:2".into()], "calm").unwrap();
    crate::upkeep::aside::set_aside(db, "artist", &["Nobody Real".into()], true, 14).unwrap();
    crate::tapes::marks::add(db, "desktop:3", 12.5, Some("the turn"), 15).unwrap();
    crate::tapes::places::with_file(tape_places, |places| {
        places.put("desktop:3", Some(crate::tapes::places::TapePlace { position_ms: 30_000, duration_ms: 210_000, at: 16, finished: false }))
    });
    db.execute_batch(
        "INSERT INTO settings (key, value) VALUES ('ui:theme', 'glass'), ('ui:hiddenTabs', '[]');
         INSERT INTO plays (track_id, title, artist, started_at, seconds_played, completed) VALUES ('desktop:2', 'Blue Hour', 'Nobody Real', 5000, 200, 1);
         INSERT INTO track_lyrics (track_id, plain, fetched_at, source) VALUES ('desktop:2', 'found words', 17, 'lookup'), ('desktop:3', 'the file''s words', 18, 'file');",
    )
    .unwrap();
    list
}

fn sid_of_path(got: &[Entry], path: &str) -> String {
    got.iter().find(|e| e.k == "song.about" && e.v["path"] == path).unwrap_or_else(|| panic!("no song.about for {path}")).key.clone()
}

#[test]
fn every_kind_goes_both_ways() {
    let (desktop, songs) = desktop_with_songs();
    let port = desktop.server().port();
    let tape_places = desktop.folder.path().join("tape-places.json");
    let list = state_before_pairing(&desktop.db(), &tape_places);

    // Paired: the first meeting brings the desktop's whole state, plays first.
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    let got = phone.catch_up(&mut meeting);
    let kinds: BTreeSet<&str> = got.iter().map(|e| e.k.as_str()).collect();
    for kind in ["song.about", "play", "list", "list.items", "song.fav", "song.field", "song.tags", "aside", "tape.mark", "tape.place", "setting"] {
        assert!(kinds.contains(kind), "{kind} was not seeded: {kinds:?}");
    }
    let first_listening = got.iter().position(|e| e.k == "play").unwrap();
    let first_list = got.iter().position(|e| e.k == "list").unwrap();
    let first_setting = got.iter().position(|e| e.k == "setting").unwrap();
    assert!(first_listening < first_list && first_list < first_setting, "plays, lists, …, settings");
    let (b, c) = (sid_of_path(&got, "b.mp3"), sid_of_path(&got, "c.mp3"));
    let b_about = &got.iter().find(|e| e.key == b && e.k == "song.about").unwrap().v;
    assert_eq!((b_about["size"].as_u64(), b_about["dur_s"].as_i64()), (Some(90_000), Some(200)));
    assert_eq!(b_about["tail"], fingerprint::tail_of(&songs[0]));
    let play = got.iter().find(|e| e.k == "play").unwrap();
    assert_eq!((play.key.as_str(), play.v["at"].as_i64(), play.v["from"].as_str()), (b.as_str(), Some(5000), Some("desktop")));
    assert!(got.iter().any(|e| e.k == "song.field" && e.key == format!("{c}/title") && e.v == "Night Version"));
    assert!(got.iter().any(|e| e.k == "song.field" && e.key == format!("{c}/year") && e.v == 1999));
    assert!(got.iter().any(|e| e.k == "song.tags" && e.key == format!("{b}/calm")));
    assert!(got.iter().any(|e| e.k == "song.fav" && e.key == b && e.v == true));
    assert!(got.iter().any(|e| e.k == "aside" && e.key == "artist/Nobody Real"));
    assert!(got.iter().any(|e| e.k == "setting" && e.key == "ui:theme" && e.v == "glass"));
    // Words found by a lookup go; those read from the song's own file stay its own.
    assert!(got.iter().any(|e| e.k == "cache.lyrics" && e.key == b && e.v["plain"] == "found words" && e.v["source"] == "lookup"));
    assert!(!got.iter().any(|e| e.k == "cache.lyrics" && e.key == c), "the file's words are not sent");
    assert!(!got.iter().any(|e| e.k == "setting" && e.key == "ui:hiddenTabs"), "a local setting stays");
    let list_gid = got.iter().find(|e| e.k == "list").unwrap().key.clone();
    let items = &got.iter().find(|e| e.k == "list.items").unwrap().v;
    assert_eq!(items, &json!([b, c]));
    let mark_gid = got.iter().find(|e| e.k == "tape.mark").unwrap().key.clone();
    assert!(got.iter().any(|e| e.k == "tape.place" && e.key == c && e.v["p"] == 30_000));

    // A list made on both devices between syncs, by the same name, each with a song of its own.
    let twin_here = crate::lists::write::create_list(&desktop.db(), "Twin", 20).unwrap();
    crate::lists::write::add_to_list(&desktop.db(), twin_here, &["desktop:2".into()], 21).unwrap();

    // The phone's own changes, made with the desktop's sids and some of its own.
    let now = crate::library::now_ms();
    let from = phone.log.len();
    let picture = b"a cover, as bytes".to_vec();
    let hash = crypto::sha256_hex(&picture);
    phone.pictures.insert(hash.clone(), picture.clone());
    // A cover a lookup found on the phone, for c, which has none of its own here.
    let found = b"a found cover".to_vec();
    let found_hash = crypto::sha256_hex(&found);
    phone.pictures.insert(found_hash.clone(), found.clone());
    // The same song as the desktop's b.mp3, under a sid the phone made before they met.
    let own_b = "00000000-0000-4000-8000-00000000000b".to_string();
    phone.record_at(now, "song.about", &own_b, json!({"title": "Blue Hour", "artist": "Nobody Real", "dur_s": 200, "size": 90_000, "tail": fingerprint::tail_of(&songs[0]), "path": "b.mp3"}));
    phone.record_at(now, "play", &own_b, json!({"at": 7000, "heard": 150_000, "done": false, "from": "phone"}));
    phone.record_at(now, "play", &c, json!({"at": 8000, "heard": 210_000, "done": true, "from": "phone"}));
    phone.record_at(now, "song.about", "S9", json!({"title": "Elsewhere", "artist": "Somebody"}));
    phone.record_at(now, "play", "S9", json!({"at": 9000, "heard": 60_000, "done": true, "from": "phone"}));
    phone.record_at(now, "skip", "S9", json!({"at": 9500, "after": 3000}));
    phone.record_at(now, "song.field", &format!("{b}/artist"), json!("Phone Artist"));
    phone.record_at(now, "song.cover", &b, json!({"hash": hash}));
    phone.record_at(now, "song.tags", &format!("{b}/rainy"), json!({"at": 1}));
    phone.record_at(now, "song.tags", &format!("{b}/calm"), Value::Null);
    phone.record_at(now, "song.fav", &c, json!(true));
    phone.record_at(now, "song.fav", &b, Value::Null);
    let phone_list = "11111111-0000-4000-8000-000000000001";
    phone.record_at(now, "list", phone_list, json!({"name": "From phone", "pinned": true, "colour": "teal"}));
    phone.record_at(now, "list.items", phone_list, json!([c]));
    let twin = "22222222-0000-4000-8000-000000000002";
    phone.record_at(now, "list", twin, json!({"name": "Twin"}));
    phone.record_at(now, "list.items", twin, json!([c]));
    // The desktop's list, with a song only the phone has after c.
    phone.record_at(now, "list.items", &list_gid, json!([c, "S9"]));
    phone.record_at(now, "tape.mark", &mark_gid, Value::Null);
    phone.record_at(now, "tape.follow", "https://example.org/feed", json!({"title": "A Show", "next": 2, "folder": "A Show"}));
    phone.record_at(now, "tape.place", &c, json!({"p": 60_000, "d": 210_000, "u": now, "f": false}));
    phone.record_at(now, "aside", "artist/Nobody Real", Value::Null);
    phone.record_at(now, "aside", &format!("track/{c}"), json!(true));
    phone.record_at(now, "setting", "ui:roundness", json!("4"));
    phone.record_at(now, "cache.lyrics", &c, json!({"source": "lookup", "plain": "the phone's words"}));
    phone.record_at(now, "cache.lookup", &format!("{c}/cover"), json!({"hash": found_hash}));
    phone.record_at(now, "setting", "player:repeat", json!("one"));
    phone.record_at(now, "setting", "ui:tabFloating", json!("false"));
    phone.push(&mut meeting, from);
    let pushed = phone.linger_until(&mut meeting, Duration::from_millis(3500), |phone, got| phone.asked.len() >= 2 && got.iter().any(|e| e.k == "song.alias"));
    assert_eq!(phone.asked, [hash.clone(), found_hash.clone()], "the covers were fetched by their hash");

    // Listening: both songs' plays and the play of a song not here, under the phone's absent id.
    assert_eq!(desktop.count("SELECT count(*) FROM plays WHERE track_id = 'desktop:2'"), 2, "the alias's play landed on b");
    assert_eq!(desktop.count("SELECT count(*) FROM plays WHERE track_id = 'desktop:3'"), 1);
    let absent = crate::sync::songs::absent_id("Elsewhere", Some("Somebody"));
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM plays WHERE track_id = '{absent}' AND title = 'Elsewhere'")), 1);
    assert_eq!(desktop.count("SELECT count(*) FROM skips"), 0, "a skip of a song not here is let go");
    // The two sids of b joined: the larger an alias of the smaller, sent to the phone.
    let (larger, smaller) = if own_b > b { (own_b.clone(), b.clone()) } else { (b.clone(), own_b.clone()) };
    assert!(pushed.iter().any(|e| e.k == "song.alias" && e.key == larger && e.v["to"] == smaller.as_str()), "{pushed:?}");
    // Edits, cover, tags.
    assert_eq!(desktop.text("SELECT artist FROM track_metadata WHERE track_id = 'desktop:2' AND status = 'manual'").as_deref(), Some("Phone Artist"));
    let cover = desktop.text("SELECT artwork_url FROM track_metadata WHERE track_id = 'desktop:2'").unwrap();
    assert!(cover.ends_with(&format!("{hash}.jpg")), "{cover}");
    assert_eq!(std::fs::read(desktop.folder.path().join("album-artwork").join(format!("{hash}.jpg"))).unwrap(), picture);
    assert_eq!(desktop.text("SELECT group_concat(tag) FROM track_tags WHERE track_id = 'desktop:2'").as_deref(), Some("rainy"));
    // The cover the phone's lookup found, worn as one given to the song.
    let given = desktop.text("SELECT artwork_url FROM shared_covers WHERE track_id = 'desktop:3'").unwrap();
    assert!(given.ends_with(&format!("{found_hash}.jpg")), "{given}");
    // Hearts, lists.
    let favorites = crate::lists::write::favorites_id(&desktop.db()).unwrap().unwrap();
    assert_eq!(crate::lists::write::list_track_ids(&desktop.db(), favorites).unwrap(), ["desktop:3"]);
    assert_eq!(crate::lists::write::list_track_ids(&desktop.db(), list).unwrap(), ["desktop:3"]);
    let made: i64 = desktop.count("SELECT id FROM playlists WHERE name = 'From phone' AND pinned_at IS NOT NULL");
    assert_eq!(crate::lists::write::list_track_ids(&desktop.db(), made).unwrap(), ["desktop:3"]);
    // The twin joined, not made again: one list, the songs of both, and the whole sent back.
    assert_eq!(desktop.count("SELECT count(*) FROM playlists WHERE name = 'Twin'"), 1, "the phone's Twin joined to the desktop's");
    assert_eq!(crate::lists::write::list_track_ids(&desktop.db(), twin_here).unwrap(), ["desktop:3", "desktop:2"]);
    let (_, smaller_b) = if own_b > b { (own_b.clone(), b.clone()) } else { (b.clone(), own_b.clone()) };
    assert!(pushed.iter().any(|e| e.k == "list.items" && e.key == twin && e.v == json!([c, smaller_b])), "{pushed:?}");
    // Tapes.
    assert_eq!(desktop.count("SELECT count(*) FROM tape_marks"), 0, "the tombstone took the mark away");
    assert_eq!(desktop.text("SELECT title FROM podcasts WHERE feed_url = 'https://example.org/feed'").as_deref(), Some("A Show"));
    let place = crate::tapes::places::with_file(&tape_places, |places| places.get("desktop:3")).unwrap();
    assert_eq!(place.position_ms, 60_000);
    // Set aside, settings.
    assert_eq!(desktop.text("SELECT group_concat(kind || '/' || key) FROM set_aside").as_deref(), Some("track/desktop:3"));
    assert_eq!(desktop.setting("ui:roundness").as_deref(), Some("4"));
    assert_eq!(desktop.text("SELECT plain FROM track_lyrics WHERE track_id = 'desktop:3'").as_deref(), Some("the file's words"), "never over a file's words");
    assert_eq!(desktop.setting("player:repeat").as_deref(), Some("one"));
    assert_eq!(desktop.setting("ui:tabFloating"), None, "a local setting is never written");
    // Nothing the phone sent came back as the desktop's own, but the alias.
    assert!(pushed.iter().all(|e| e.k == "song.alias" || (e.k == "list.items" && e.key == twin)), "echoed: {pushed:?}");
    let events = desktop.events.lock().unwrap().clone();
    let told = |pick: fn(&apply::Changed) -> bool| events.iter().any(|e| matches!(e, Event::Data(changed) if pick(changed)));
    assert!(told(|c| c.plays) && told(|c| c.lists) && told(|c| c.songs) && told(|c| c.tapes));
    assert!(told(|c| c.settings.iter().any(|k| k == "ui:roundness")));

    // Live, while connected: a list renamed and a song heard on the desktop arrive by themselves.
    desktop.recording();
    crate::lists::write::rename_list(&desktop.db(), list, "Road again", now).unwrap();
    // Edited here, the list keeps the song only the phone has, where it was (the phone's rule).
    crate::lists::write::add_to_list(&desktop.db(), list, &["desktop:2".to_string()], now).unwrap();
    desktop.db().execute("INSERT INTO plays (track_id, title, started_at, seconds_played, completed) VALUES ('desktop:3', 'Night Drive', 99000, 40, 0)", []).unwrap();
    let live = phone.linger_until(&mut meeting, Duration::from_millis(5500), |_, got| ["list", "list.items", "play"].iter().all(|k| got.iter().any(|e| e.k == *k)));
    assert!(live.iter().any(|e| e.k == "list" && e.key == list_gid && e.v["name"] == "Road again"), "{live:?}");
    let items = &live.iter().rev().find(|e| e.k == "list.items" && e.key == list_gid).expect("the list's songs, edited here, sent").v;
    assert_eq!(items, &json!([c, "S9", smaller]), "the phone's own song kept after the one it followed");
    let heard: Vec<&Entry> = live.iter().filter(|e| e.k == "play").collect();
    assert_eq!(heard.len(), 1, "only the new play, not the phone's plays written here: {heard:?}");
    assert_eq!(heard[0].v["at"], 99000);
    record_with(None);
    drop(meeting);
    let Desktop { server, .. } = desktop;
    server.unwrap().stop();
}

#[test]
fn the_latest_wins_under_crossing_edits() {
    let (desktop, _) = desktop_with_songs();
    let port = desktop.server().port();
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    desktop.recording();
    let now = crate::library::now_ms();
    let edit = crate::details::store::Row {
        track_id: "desktop:2".into(),
        status: "manual".into(),
        source: Some("manual".into()),
        title: Some("Desktop's".into()),
        ..Default::default()
    };
    crate::details::store::save(&desktop.db(), &edit, now).unwrap();
    crate::settings::write("ui:theme", "sunset");
    let favorites = crate::lists::write::ensure_favorites(&desktop.db(), "Favorites", now).unwrap();
    crate::lists::write::add_to_list(&desktop.db(), favorites, &["desktop:2".into()], now).unwrap();
    let got = phone.linger_until(&mut meeting, Duration::from_millis(3000), |_, got| ["song.about", "song.field"].iter().all(|k| got.iter().any(|e| e.k == *k)));
    let b = got.iter().find(|e| e.k == "song.about" && e.v["path"] == "b.mp3").unwrap().key.clone();
    assert!(got.iter().any(|e| e.k == "song.field" && e.key == format!("{b}/title")));

    // Crossing: the phone's edits made before the desktop's, arriving after them, change nothing.
    let from = phone.log.len();
    phone.clock = Hlc::default();
    phone.record_at(now - 60_000, "song.field", &format!("{b}/title"), json!("Phone's, older"));
    phone.record_at(now - 60_000, "setting", "ui:theme", json!("glass"));
    phone.record_at(now - 60_000, "song.fav", &b, Value::Null);
    phone.push(&mut meeting, from);
    assert_eq!(desktop.text("SELECT title FROM track_metadata WHERE track_id = 'desktop:2'").as_deref(), Some("Desktop's"));
    assert_eq!(desktop.setting("ui:theme").as_deref(), Some("sunset"));
    assert_eq!(crate::lists::write::list_track_ids(&desktop.db(), favorites).unwrap(), ["desktop:2"]);

    // Later ones win: the title, the setting, the heart's tombstone.
    let from = phone.log.len();
    phone.record_at(now + 60_000, "song.field", &format!("{b}/title"), json!("Phone's, later"));
    phone.record_at(now + 60_000, "setting", "ui:theme", json!("glass"));
    phone.record_at(now + 60_000, "song.fav", &b, Value::Null);
    phone.push(&mut meeting, from);
    assert_eq!(desktop.text("SELECT title FROM track_metadata WHERE track_id = 'desktop:2'").as_deref(), Some("Phone's, later"));
    assert_eq!(desktop.setting("ui:theme").as_deref(), Some("glass"));
    assert!(crate::lists::write::list_track_ids(&desktop.db(), favorites).unwrap().is_empty());
    // None of it was logged again as the desktop's own.
    assert!(phone.linger(&mut meeting, Duration::from_millis(2500)).is_empty());
    record_with(None);
    drop(meeting);
    let Desktop { server, .. } = desktop;
    server.unwrap().stop();
}

#[test]
fn the_first_meeting_is_seeded_once() {
    let (desktop, _) = desktop_with_songs();
    let port = desktop.server().port();
    state_before_pairing(&desktop.db(), &desktop.folder.path().join("tape-places.json"));
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    let first = phone.catch_up(&mut meeting);
    assert!(first.len() > 10);
    let seq = desktop.own_seq();
    assert_eq!(seq as usize, first.len());
    drop(meeting);
    for _ in 0..2 {
        let mut again = phone.meet(port, None).unwrap();
        assert!(phone.catch_up(&mut again).is_empty(), "nothing seeded twice");
        drop(again);
    }
    assert_eq!(desktop.own_seq(), seq);
    assert_eq!(desktop.count("SELECT count(*) FROM sync_ids WHERE kind = 'seeded'"), 1);
    let Desktop { server, .. } = desktop;
    server.unwrap().stop();
}

/// A show followed on the desktop reaches the phone as the phone logs one (`tape.follow`: its
/// name, how many ahead, its folder, when, by whom, its picture), its episodes ahead changed and
/// its letting go after it; one followed on the phone is followed here, and none of what came
/// from the phone goes back as the desktop's own.
#[test]
fn shows_followed_go_both_ways() {
    let (desktop, _) = desktop_with_songs();
    let port = desktop.server().port();
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    let mut phone = Phone::new();
    let mut meeting = phone.meet(port, Some(&qr.secret)).unwrap();
    phone.catch_up(&mut meeting);
    desktop.recording();
    let show = crate::podcasts::episodes::Show {
        title: "Talk: A Show?".into(),
        author: Some("Ada".into()),
        image: Some("https://talk.example/cover.jpg".into()),
        ..Default::default()
    };
    crate::podcasts::store::subscribe(&desktop.db(), "https://talk.example/feed", &show, 1234).unwrap();
    crate::podcasts::store::set_next_count(&desktop.db(), "https://talk.example/feed", 5).unwrap();
    let told_of = |_: &Phone, got: &[Entry]| got.iter().any(|e| e.k == "tape.follow");
    let got = phone.linger_until(&mut meeting, Duration::from_millis(3000), |_, got| got.iter().filter(|e| e.k == "tape.follow").count() >= 2);
    let follows: Vec<&Entry> = got.iter().filter(|e| e.k == "tape.follow").collect();
    assert_eq!(follows.len(), 2, "followed, then its episodes ahead changed: {got:?}");
    assert_eq!(
        follows[1].v,
        json!({"title": "Talk: A Show?", "next": 5, "folder": "Talk: A Show?", "subscribed_at": 1234, "author": "Ada", "image": "https://talk.example/cover.jpg"})
    );
    // Its settings that do not travel, and its details read again unchanged, log nothing.
    crate::podcasts::store::set_keep(&desktop.db(), "https://talk.example/feed", 7).unwrap();
    crate::podcasts::store::note_checked(&desktop.db(), "https://talk.example/feed", &show, 99).unwrap();
    assert!(phone.linger(&mut meeting, Duration::from_millis(2500)).iter().all(|e| e.k != "tape.follow"));
    crate::podcasts::store::unsubscribe(&desktop.db(), "https://talk.example/feed").unwrap();
    let gone = phone.linger_until(&mut meeting, Duration::from_millis(2500), told_of);
    assert!(gone.iter().any(|e| e.k == "tape.follow" && e.key == "https://talk.example/feed" && e.v.is_null()), "{gone:?}");

    // Followed on the phone, with a field of its own kept; then let go there.
    let from = phone.log.len();
    let now = crate::library::now_ms();
    phone.record_at(now, "tape.follow", "https://phone.example/feed", json!({"title": "Phone Show", "next": 4, "folder": "Phone Show", "subscribed_at": 77, "theirs": 1}));
    phone.push(&mut meeting, from);
    let followed = crate::podcasts::store::subscription(&desktop.db(), "https://phone.example/feed").expect("followed here");
    assert_eq!((followed.show.title.as_str(), followed.next_count, followed.folder.as_str(), followed.subscribed_at), ("Phone Show", 4, "Phone Show", 77));
    assert!(phone.linger(&mut meeting, Duration::from_millis(2500)).iter().all(|e| e.k != "tape.follow"), "not sent back");
    // Changed here after, the phone's own field goes back with it.
    crate::podcasts::store::set_next_count(&desktop.db(), "https://phone.example/feed", 2).unwrap();
    let back = phone.linger_until(&mut meeting, Duration::from_millis(2500), told_of);
    let sent = back.iter().find(|e| e.k == "tape.follow").expect("the change sent");
    assert_eq!((sent.v["next"].clone(), sent.v["theirs"].clone()), (json!(2), json!(1)));
    let from = phone.log.len();
    phone.record_at(now + 1000, "tape.follow", "https://phone.example/feed", Value::Null);
    phone.push(&mut meeting, from);
    assert!(crate::podcasts::store::subscription(&desktop.db(), "https://phone.example/feed").is_none());
    record_with(None);
    drop(meeting);
    let Desktop { server, .. } = desktop;
    server.unwrap().stop();
}
