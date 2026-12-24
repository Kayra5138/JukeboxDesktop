//! Tapes between devices and fetching by itself over loopback (docs/sync-protocol.md §8.1
//! "Tapes", §8.2b): a tape of the phone's lands in the desktop's own tapes folder, at the same
//! path within it, and where it was left, its marks and its listening, which waited, are made
//! real once it is bound; songs that came into the phone's library after the two met come by
//! themselves, older ones and those whose about says nothing of when they came never, even when
//! their about is logged after the meeting; nothing comes with the switch off, and a file that
//! failed twice is left to the page.

use super::*;
use crate::sync::auto;

impl Phone {
    /// A file the phone has at [path], its about saying when it came ([added]), listed as a
    /// tape where [tape].
    fn has_file(&mut self, path: &str, title: &str, bytes: Vec<u8>, dur_s: i64, added: Option<i64>, tape: bool) -> String {
        let sid = crypto::uuid();
        let mut about = json!({"title": title, "artist": "Phone Band", "dur_s": dur_s, "size": bytes.len(), "tail": fingerprint::tail_of(&bytes), "path": path});
        if let Some(added) = added {
            about["added"] = added.into();
        }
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
            tape,
        });
        self.songs.insert(sid.clone(), bytes);
        sid
    }
}

/// Waits until the desktop says a fetch has ended, answering the phone's part meanwhile.
fn fetched(phone: &mut Phone, meeting: &mut Meeting, desktop: &Desktop) -> Fetching {
    phone.serve(meeting, &desktop.events, |events| last_fetching(events).is_some_and(|f| f.ended));
    last_fetching(&desktop.events.lock().unwrap()).unwrap()
}

fn paired(desktop: &Desktop, phone: &mut Phone) -> Meeting {
    desktop.server().pair();
    let qr = Qr::read(&desktop.server().status().pair.unwrap().qr).unwrap();
    phone.meet(desktop.server().port(), Some(&qr.secret)).unwrap()
}

#[test]
fn a_tape_lands_in_the_tapes_folder_and_what_waited_for_it_is_made_real() {
    let desktop = desktop_with_files();
    // The desktop's tapes folder goes by its Turkish name.
    std::fs::create_dir_all(desktop.folder.path().join("Music/Jukebox/Kasetler")).unwrap();
    let mut phone = Phone::new();
    let part = phone.has_file("Tapes/The Book/Part 1.mp3", "Part 1", song(51, 2500), 300, None, true);
    // Said a tape, though under no tapes folder on the phone: under the tapes folder here.
    let loose = phone.has_file("Stories/Part 2.mp3", "Part 2", song(53, 2600), 310, None, true);
    phone.record("tape.place", &part, json!({"p": 61_000, "d": 300_000, "u": 9000, "f": false}));
    let mark = crypto::uuid();
    phone.record("tape.mark", &mark, json!({"sid": part, "at": 42_000, "note": "the good bit"}));
    phone.record("tape.listen", &part, json!({"at": 8000, "heard": 60_000}));

    let mut meeting = paired(&desktop, &mut phone);
    phone.catch_up(&mut meeting);
    assert_eq!(desktop.count("SELECT count(*) FROM tape_listens"), 0);
    assert_eq!(
        desktop.count("SELECT count(*) FROM sync_log WHERE kind IN ('tape.place', 'tape.mark', 'tape.listen') AND applied = 0"),
        3,
        "each waits for the part to come"
    );

    desktop.events.lock().unwrap().clear();
    assert!(desktop.server().fetch(&phone.id, phone.offered.clone()));
    let done = fetched(&mut phone, &mut meeting, &desktop);
    assert_eq!((done.done, done.failed, done.auto), (2, 0, false), "{done:?}");
    assert_eq!(desktop.file("Kasetler/The Book/Part 1.mp3").unwrap(), song(51, 2500), "in the tapes folder here, at the same path in it");
    assert_eq!(desktop.file("Kasetler/Stories/Part 2.mp3").unwrap(), song(53, 2600));
    assert!(desktop.file("Tapes/The Book/Part 1.mp3").is_none() && desktop.file("Stories/Part 2.mp3").is_none());
    let _ = loose;

    let track = desktop.text(&format!("SELECT track_id FROM sync_songs WHERE sid = '{part}'")).unwrap();
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM tape_listens WHERE track_id = '{track}' AND started_at = 8000")), 1);
    assert_eq!(desktop.count(&format!("SELECT count(*) FROM tape_marks WHERE track_id = '{track}'")), 1);
    let left = crate::tapes::places::with_file(&desktop.folder.path().join("tape-places.json"), |places| places.get(&track));
    assert_eq!(left.map(|place| place.position_ms), Some(61_000), "where it was left");
    assert_eq!(desktop.count("SELECT count(*) FROM sync_log WHERE applied = 0"), 0, "nothing waits any more");
    drop(meeting);
    desktop.server.unwrap().stop();
}

#[test]
fn only_what_came_after_the_meeting_comes_by_itself() {
    let desktop = desktop_with_files();
    let mut phone = Phone::new();
    // Before they meet: a song the desktop lacks, which stays on the page.
    let before = phone.has_file("Old/Before.mp3", "Before", song(61, 1500), 100, Some(1_000), false);
    let mut meeting = paired(&desktop, &mut phone);
    phone.catch_up(&mut meeting);
    let met = auto::met(&desktop.db(), &phone.id).unwrap().expect("the meeting kept");
    assert!(met > crate::library::now_ms() - 60_000);
    phone.linger(&mut meeting, Duration::from_millis(800));

    // After they met, the phone names songs: one that came long before (its about logged now,
    // its clock after the meeting), one whose about says nothing of when it came, and two
    // that came since, one of which the phone fails to send.
    let later = crate::library::now_ms() + 60_000;
    let from = phone.log.len();
    let old = phone.has_file("Old/Named Late.mp3", "Named Late", song(63, 1600), 101, Some(met - 86_400_000), false);
    let unsaid = phone.has_file("Old/Unsaid.mp3", "Unsaid", song(65, 1700), 102, None, false);
    let new = phone.has_file("New/Fresh.mp3", "Fresh", song(67, 1800), 103, Some(later), false);
    let broken = phone.has_file("New/Broken.mp3", "Broken", song(69, 1900), 104, Some(later), false);
    phone.songs.remove(&broken);
    desktop.events.lock().unwrap().clear();
    phone.push(&mut meeting, from);
    let done = fetched(&mut phone, &mut meeting, &desktop);
    assert!(done.auto, "{done:?}");
    assert_eq!((done.done, done.failed), (1, 1), "{done:?}");
    assert_eq!(desktop.file("New/Fresh.mp3").unwrap(), song(67, 1800));
    for sid in [&before, &old, &unsaid] {
        assert!(!phone.gets.iter().any(|(got, _)| got == sid), "an older song never comes by itself");
    }
    assert!(desktop.text(&format!("SELECT track_id FROM sync_songs WHERE sid = '{new}'")).is_some(), "bound");

    // Caught up again: the one that failed is asked once more, then left to the page.
    for _ in 0..2 {
        desktop.events.lock().unwrap().clear();
        phone.catch_up(&mut meeting);
        phone.linger(&mut meeting, Duration::from_millis(1500));
    }
    assert_eq!(phone.gets.iter().filter(|(got, _)| *got == broken).count(), 2, "failed twice, then left: {:?}", phone.gets);

    // The switch off: a song new since is not fetched.
    desktop.fetching_by_itself(false);
    let from = phone.log.len();
    let newer = phone.has_file("New/Newer.mp3", "Newer", song(71, 2000), 105, Some(later), false);
    phone.push(&mut meeting, from);
    phone.catch_up(&mut meeting);
    phone.linger(&mut meeting, Duration::from_millis(1500));
    assert!(!phone.gets.iter().any(|(got, _)| *got == newer), "not with the switch off");
    assert!(desktop.file("New/Newer.mp3").is_none());

    // Still listed on the page, ticked by hand.
    desktop.events.lock().unwrap().clear();
    assert!(desktop.server().ask_songs(&phone.id));
    phone.serve(&mut meeting, &desktop.events, |events| offered_of(events).is_some());
    let offered = offered_of(&desktop.events.lock().unwrap()).unwrap();
    let left: BTreeSet<&str> = offered.iter().map(|song| song.sid.as_str()).collect();
    assert_eq!(left, BTreeSet::from([before.as_str(), old.as_str(), unsaid.as_str(), broken.as_str(), newer.as_str()]));
    drop(meeting);
    desktop.server.unwrap().stop();
}

/// A song the phone corrected the moment it fetched it, before it had the file
/// (the rest of a record found on the phone): its about names no file and is never said again,
/// and its correction waits here. The desktop looks for it in the phone's list, once, fetches it
/// by itself, and the correction is made real on it.
#[test]
fn a_song_waited_for_that_the_phone_named_no_file_for_is_found_in_its_list() {
    let desktop = desktop_with_files();
    let mut phone = Phone::new();
    let mut meeting = paired(&desktop, &mut phone);
    phone.catch_up(&mut meeting);
    phone.linger(&mut meeting, Duration::from_millis(800));

    let from = phone.log.len();
    let sid = crypto::uuid();
    let bytes = song(81, 2100);
    phone.record("song.about", &sid, json!({"title": ""}));
    phone.record("song.field", &format!("{sid}/album"), json!("Hollow Record"));
    phone.offered.push(Offered {
        sid: sid.clone(),
        path: "Found/Rest.mp3".into(),
        size: bytes.len() as u64,
        dur_s: 120,
        title: "Rest".into(),
        artist: Some("Phone Band".into()),
        album: None,
        cover_hash: None,
        tape: false,
    });
    phone.songs.insert(sid.clone(), bytes.clone());
    desktop.events.lock().unwrap().clear();
    phone.push(&mut meeting, from);
    phone.catch_up(&mut meeting);
    let done = fetched(&mut phone, &mut meeting, &desktop);
    assert_eq!((done.done, done.failed), (1, 0), "{done:?}");
    assert_eq!(desktop.file("Found/Rest.mp3").unwrap(), bytes);
    let track = desktop.text(&format!("SELECT track_id FROM sync_songs WHERE sid = '{sid}'")).expect("bound");
    assert_eq!(desktop.text(&format!("SELECT album FROM track_metadata WHERE track_id = '{track}'")).as_deref(), Some("Hollow Record"));
    assert_eq!(desktop.count("SELECT count(*) FROM sync_log WHERE kind = 'song.field' AND applied = 0"), 0, "nothing waits");
    drop(meeting);
    desktop.server.unwrap().stop();
}
