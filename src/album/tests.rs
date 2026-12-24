//! The phone's lib/album/__tests__/rest.test.ts and placement.test.ts, case for case where the
//! desktop has the same rule: a record as MusicBrainz lists it and a library holding some of it,
//! nothing reaching the network.

use std::cell::RefCell;

use serde_json::{Value, json};

use super::placement::{Placement, file_under_album, placed_row, placement_of};
use super::rest::{OwnedTrack, RestFailure, choose_release, find_album_rest};
use crate::web::Failure;

const STANDARD: [&str; 9] = ["Always in My Head", "Magic", "Ink", "True Love", "Midnight", "Another's Arms", "Oceans", "A Sky Full of Stars", "O"];
const BONUS: [&str; 3] = ["All Your Friends", "Ghost Story", "O (Reprise)"];

fn release_of(id: &str, discs: &[Vec<&str>], fields: Value, formats: &[&str], by: &[&str]) -> Value {
    let media: Vec<Value> = discs
        .iter()
        .enumerate()
        .map(|(index, disc)| {
            json!({
                "position": index + 1,
                "format": formats.get(index).copied().unwrap_or("CD"),
                "tracks": disc.iter().enumerate().map(|(at, title)| json!({
                    "position": at + 1, "title": title, "length": 200_000 + at * 1000,
                    "artist-credit": [{"name": by.get(at).copied().unwrap_or("Coldplay"), "joinphrase": ""}],
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut release = json!({"id": id, "title": "Ghost Stories", "status": "Official", "date": "2014-05-16",
        "artist-credit": [{"name": "Coldplay", "joinphrase": ""}], "media": media});
    if let Some(fields) = fields.as_object() {
        for (key, value) in fields {
            release[key] = value.clone();
        }
    }
    release
}

fn release(id: &str, titles: &[&str]) -> Value {
    release_of(id, &[titles.to_vec()], json!({}), &[], &[])
}

fn joined(parts: &[&[&str]]) -> Vec<&'static str> {
    parts.iter().flat_map(|p| p.iter().map(|t| Box::leak(t.to_string().into_boxed_str()) as &str)).collect()
}

thread_local!(static NEXT: RefCell<u32> = const { RefCell::new(0) });

fn owned(title: &str) -> OwnedTrack {
    let n = NEXT.with(|next| {
        *next.borrow_mut() += 1;
        *next.borrow()
    });
    OwnedTrack { id: format!("t{n}"), title: title.into(), artist: Some("Coldplay".into()), ..OwnedTrack::default() }
}

fn ids(tracks: &[OwnedTrack]) -> Vec<Option<String>> {
    tracks.iter().map(|t| Some(t.id.clone())).collect()
}

#[test]
fn which_pressing_a_record_is_read_off() {
    let all = joined(&[&STANDARD, &BONUS]);
    let library = [owned("Magic"), owned("Midnight"), owned("O")];
    let chosen = choose_release(&[release("deluxe", &all), release("standard", &STANDARD)], &library).unwrap();
    assert_eq!((chosen.release["id"].as_str(), chosen.covered), (Some("standard"), 3), "the album over the box");
    let library = [owned("Magic"), owned("Ghost Story")];
    assert_eq!(choose_release(&[release("standard", &STANDARD), release("deluxe", &all)], &library).unwrap().release["id"], "deluxe");
    let library = [owned("Magic")];
    let chosen = choose_release(
        &[
            release_of("bootleg", &[STANDARD[..5].to_vec()], json!({"status": "Bootleg", "date": "2013"}), &[], &[]),
            release_of("promo", &[STANDARD[..4].to_vec()], json!({"status": "Promotion"}), &[], &[]),
            release("official", &STANDARD),
        ],
        &library,
    )
    .unwrap();
    assert_eq!(chosen.release["id"], "official");
    let more = joined(&[&STANDARD, &["Rarity"]]);
    let library = [owned("Magic"), owned("Rarity")];
    let chosen = choose_release(&[release("official", &STANDARD), release_of("bootleg", &[more], json!({"status": "Bootleg"}), &[], &[])], &library).unwrap();
    assert_eq!(chosen.release["id"], "bootleg");
    let library = [owned("Magic")];
    let releases = [
        release_of("undated", &[STANDARD.to_vec()], json!({"date": null}), &[], &[]),
        release_of("reissue", &[STANDARD.to_vec()], json!({"date": "2020-01-01"}), &[], &[]),
        release_of("first", &[STANDARD.to_vec()], json!({"date": "2014"}), &[], &[]),
        release_of("same-day", &[STANDARD.to_vec()], json!({"date": "2014"}), &[], &[]),
    ];
    assert_eq!(choose_release(&releases, &library).unwrap().release["id"], "first");
    let boxed = release_of("box", &[STANDARD.to_vec(), vec!["Magic (video)", "Midnight (video)"]], json!({}), &["CD", "DVD-Video"], &[]);
    assert_eq!(choose_release(&[boxed], &[owned("Magic")]).unwrap().listing_len(), STANDARD.len(), "no DVD of videos");
    assert!(choose_release(&[json!({"id": "bare", "media": []}), json!({"id": "barer"})], &[owned("Magic")]).is_none());
}

#[test]
fn which_tracks_of_it_the_library_has() {
    let have = |titles: &[&str], library: &[OwnedTrack]| choose_release(&[release("r", titles)], library).unwrap().held;
    let library = [owned("ŞIMARIK"), owned("another’s arms"), owned("Cafe del Mar")];
    let mut want = ids(&library);
    want.push(None);
    assert_eq!(have(&["Şımarık", "Another's Arms", "Café del Mar", "Oceans"], &library), want);
    let library = [owned("Numb (feat. Jay-Z)"), owned("Faint"), owned("Crawling ft. Somebody")];
    let mut want = ids(&library);
    want.push(None);
    assert_eq!(have(&["Numb", "Faint [2011 Remaster]", "Crawling", "Runaway"], &library), want);
    let library = [owned("Magic")];
    assert_eq!(have(&["Magic", "Magic (Live)"], &library), [Some(library[0].id.clone()), None]);
    let live = [owned("Magic (Live at the Royal Albert Hall)")];
    assert_eq!(have(&["Magic", "Magic (Live)"], &live), [None, None]);
    let library = [owned("Numb (feat. Jay-Z)"), owned("Numb")];
    assert_eq!(have(&["Numb", "Numb (feat. Jay-Z)"], &library), [Some(library[1].id.clone()), Some(library[0].id.clone())]);
    let library = [owned("Coldplay - Magic")];
    assert_eq!(have(&["Magic"], &library), [Some(library[0].id.clone())]);
    let library = [owned("Intro")];
    assert_eq!(have(&["Intro", "Song", "Intro"], &library), [Some(library[0].id.clone()), None, None]);
    let second = OwnedTrack { track_number: Some(1), disc_number: Some(2), ..owned("Intro") };
    let two = || release_of("r", &[vec!["Intro", "One"], vec!["Intro", "Two"]], json!({}), &[], &[]);
    assert_eq!(choose_release(&[two()], std::slice::from_ref(&second)).unwrap().held, [None, None, Some(second.id.clone()), None]);
    let first = OwnedTrack { track_number: Some(1), disc_number: Some(1), ..owned("Intro") };
    assert_eq!(
        choose_release(&[two()], &[second.clone(), first.clone()]).unwrap().held,
        [Some(first.id), None, Some(second.id), None]
    );
}

/// Answers from [route], and the paths asked for, unescaped.
fn catalogue(route: impl Fn(&str) -> Result<Value, Failure>) -> (impl Fn(&str) -> Result<Value, Failure>, std::rc::Rc<RefCell<Vec<String>>>) {
    let asked = std::rc::Rc::new(RefCell::new(Vec::new()));
    let kept = asked.clone();
    let get = move |path: &str| {
        let plain = unescaped(path);
        kept.borrow_mut().push(plain.clone());
        route(&plain)
    };
    (get, asked)
}

fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3)).flatten().and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(byte) => (out.push(byte), at += 3),
            None => (out.push(bytes[at]), at += 1),
        };
    }
    String::from_utf8(out).unwrap()
}

fn groups(found: &[(&str, &str, &str)]) -> Value {
    json!({"release-groups": found.iter().map(|(id, title, kind)| json!({"id": id, "title": title, "primary-type": kind})).collect::<Vec<_>>()})
}

fn group(id: &str) -> Value {
    groups(&[(id, "Ghost Stories", "Album")])
}

#[test]
fn looking_a_record_up() {
    let all = joined(&[&STANDARD, &BONUS]);
    let library = [owned("Magic"), owned("Midnight")];
    let (get, asked) = catalogue(|path| {
        Ok(if path.starts_with("/release-group?") { group("rg-1") } else { json!({"releases": [release("deluxe", &all), release("standard", &STANDARD)]}) })
    });
    let rest = find_album_rest("Ghost Stories", Some("Coldplay"), &library, &get).unwrap();
    let asked = asked.borrow().clone();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].starts_with("/release-group?query=releasegroup:\"Ghost Stories\" AND artist:\"Coldplay\"&fmt=json"), "{}", asked[0]);
    assert!(asked[1].starts_with("/release?release-group=rg-1&inc=recordings+media+artist-credits&fmt=json"), "{}", asked[1]);
    assert_eq!((rest.group_id.as_str(), rest.release.id.as_str(), rest.release.year, rest.discs, rest.covered, rest.rivals), ("rg-1", "standard", Some(2014), 1, 2, 0));
    let held: Vec<(u32, &str, Option<&str>)> = rest.tracks.iter().map(|t| (t.position, t.title.as_str(), t.have.as_deref())).collect();
    assert_eq!(held[1], (2, "Magic", Some(library[0].id.as_str())));
    assert_eq!(held[4], (5, "Midnight", Some(library[1].id.as_str())));
    assert_eq!(held.iter().filter(|t| t.2.is_some()).count(), 2);
    assert_eq!((rest.tracks[1].length_sec, rest.tracks[1].disc), (Some(201.), 1));

    // A track's artist only where it is not the record's.
    let (get, _) = catalogue(|path| {
        Ok(if path.starts_with("/release-group?") {
            group("rg-1")
        } else {
            json!({"releases": [release_of("r", &[vec!["Magic", "Guest"]], json!({}), &[], &["Coldplay", "Coldplay & Rihanna"])]})
        })
    });
    let rest = find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic")], &get).unwrap();
    assert_eq!(rest.tracks.iter().map(|t| t.artist.clone()).collect::<Vec<_>>(), [None, Some("Coldplay & Rihanna".into())]);

    // Without the edition a shop added, nothing of Lucene's own syntax left.
    let (get, asked) = catalogue(|path| Ok(if path.starts_with("/release-group?") { group("rg-1") } else { json!({"releases": [release("r", &STANDARD)]}) }));
    assert!(find_album_rest("Ghost Stories (Deluxe Edition)", Some("AC/DC \"live\""), &[owned("Magic")], &get).is_ok());
    assert!(asked.borrow()[0].contains("query=releasegroup:\"Ghost Stories\" AND artist:\"AC DC  live\"&"), "{}", asked.borrow()[0]);

    // No name, no one artist: nothing asked.
    let (get, asked) = catalogue(|_| Ok(group("rg-1")));
    assert_eq!(find_album_rest("Ghost Stories", None, &[owned("Magic")], &get), Err(RestFailure::Unnamed));
    assert_eq!(find_album_rest("  ", Some("Coldplay"), &[owned("Magic")], &get), Err(RestFailure::Unnamed));
    assert_eq!(find_album_rest("Ghost Stories", Some("!!"), &[owned("Magic")], &get), Err(RestFailure::Unnamed));
    assert!(asked.borrow().is_empty());

    // None such, asked by name as well; a name only close not believed.
    let (get, asked) = catalogue(|_| Ok(groups(&[])));
    assert_eq!(find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic")], &get), Err(RestFailure::NotFound));
    assert!(asked.borrow()[1].contains("query=releasegroup:\"Ghost Stories\"&"));
    let (get, asked) = catalogue(|_| Ok(groups(&[("live", "Ghost Stories Live 2014", "Album")])));
    assert_eq!(find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic")], &get), Err(RestFailure::NotFound));
    assert!(asked.borrow().iter().all(|p| p.starts_with("/release-group?")));

    // Found by name alone, believed only where the library's tracks are on it.
    let route = |path: &str| {
        Ok(if path.contains("AND artist:") {
            groups(&[])
        } else if path.starts_with("/release-group?") {
            group("rg-kanji")
        } else {
            json!({"releases": [release("r", &STANDARD)]})
        })
    };
    let by = |title: &str| OwnedTrack { artist: Some("Yousei Teikoku".into()), ..owned(title) };
    let (get, _) = catalogue(route);
    assert_eq!(find_album_rest("Ghost Stories", Some("Yousei Teikoku"), &[by("Magic"), by("Ink")], &get).unwrap().covered, 2);
    let (get, _) = catalogue(route);
    assert_eq!(find_album_rest("Ghost Stories", Some("Yousei Teikoku"), &[owned("Something Else"), owned("Magic")], &get), Err(RestFailure::NotFound));

    // Among records of one name, the one the tracks are on; the others said.
    let (get, asked) = catalogue(|path| {
        if path.starts_with("/release-group?") {
            return Ok(groups(&[("remixes", "Ghost Stories", "Album"), ("album", "Ghost Stories", "Album"), ("never", "Ghost Stories", "Album")]));
        }
        if path.contains("release-group=remixes") {
            return Ok(json!({"releases": [release("x", &["Magic (Remix)", "Ink (Remix)"])]}));
        }
        if path.contains("release-group=album") {
            return Ok(json!({"releases": [release("a", &STANDARD)]}));
        }
        panic!("asked about a record after one had everything")
    });
    let rest = find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic"), owned("Ink")], &get).unwrap();
    assert_eq!((rest.group_id.as_str(), rest.rivals, asked.borrow().len()), ("album", 2, 3));

    // The kind of record its name says first.
    let magic_and = joined(&[&["Magic"], &STANDARD]);
    let (get, asked) = catalogue(|path| {
        Ok(if path.starts_with("/release-group?") {
            groups(&[("the-album", "Magic", "Album"), ("the-single", "Magic", "Single")])
        } else if path.contains("the-single") {
            json!({"releases": [release("s", &["Magic"])]})
        } else {
            json!({"releases": [release("a", &magic_and)]})
        })
    });
    let rest = find_album_rest("Magic - Single", Some("Coldplay"), &[owned("Magic")], &get).unwrap();
    assert_eq!((rest.group_id.as_str(), rest.tracks.len(), asked.borrow().len()), ("the-single", 1, 2));

    // Never more than five asks.
    let (get, asked) = catalogue(|path| {
        Ok(if path.contains("AND artist:") {
            groups(&[])
        } else if path.starts_with("/release-group?") {
            groups(&(0..5).map(|i| (Box::leak(format!("rg-{i}").into_boxed_str()) as &str, "Ghost Stories", "Album")).collect::<Vec<_>>())
        } else {
            json!({"releases": [release("r", &["Nothing the library has", "Magic"])]})
        })
    });
    let _ = find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic"), owned("Ink"), owned("O")], &get);
    assert_eq!(asked.borrow().len(), 5);

    // No connection, told to slow down, any other refusal; a failure half way a failure.
    for (failure, why) in [
        (Failure::Unreachable, RestFailure::Offline),
        (Failure::Refused(503), RestFailure::Throttled),
        (Failure::Refused(429), RestFailure::Throttled),
        (Failure::Refused(500), RestFailure::Failed),
    ] {
        let (get, _) = catalogue(move |_| Err(failure.clone()));
        assert_eq!(find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic")], &get), Err(why));
    }
    let (get, _) = catalogue(|path| if path.starts_with("/release-group?") { Ok(group("rg-1")) } else { Err(Failure::Unreachable) });
    assert_eq!(find_album_rest("Ghost Stories", Some("Coldplay"), &[owned("Magic")], &get), Err(RestFailure::Offline));
}

/// A download's place read off its video whole or not at all; the song it became filed under its
/// record, its place and names, but never over a correction made by hand.
#[test]
fn a_download_is_filed_under_its_record() {
    let video = json!({"placement": {"album": "Meteora", "albumArtist": "Linkin Park", "title": "Faint", "artist": "Linkin Park", "track": 7, "disc": null, "year": 2003}});
    let place = placement_of(&video).unwrap();
    assert_eq!(place, Placement { album: "Meteora".into(), album_artist: Some("Linkin Park".into()), title: "Faint".into(), artist: Some("Linkin Park".into()), track: 7, year: Some(2003), ..Placement::default() });
    assert!(placement_of(&json!({"placement": {"album": "Meteora", "title": "Faint"}})).is_none(), "no number, no place");
    assert!(placement_of(&json!({"placement": {"album": " ", "title": "Faint", "track": 7}})).is_none());
    let row = placed_row("t:1", &place, None).unwrap();
    assert_eq!((row.status.as_str(), row.album.as_deref(), row.track_number, row.year), ("manual", Some("Meteora"), Some(7), Some(2003)));
    let by_hand = crate::details::store::Row { status: "manual".into(), ..crate::details::store::Row::default() };
    assert!(placed_row("t:1", &place, Some(&by_hand)).is_none(), "a hand's correction stands");

    let db = rusqlite::Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    assert!(file_under_album(&db, "t:1", &video));
    let kept = crate::details::store::read(&db, "t:1").unwrap().unwrap();
    assert_eq!((kept.album.as_deref(), kept.album_artist.as_deref(), kept.track_number), (Some("Meteora"), Some("Linkin Park"), Some(7)));
    assert!(!file_under_album(&db, "t:1", &video), "filed already, by then a correction of its own");
    assert!(!file_under_album(&db, "t:2", &json!({"title": "no place"})));
}

/// The phone's fetch.test.ts: the queue asked for a record's missing tracks, and each row's job.
mod fetching {
    use serde_json::{Value, json};

    use super::super::fetch::{SlotState, find_for, jobs_by_slot, jobs_for_places, slot_state, unsought};
    use super::super::placement::{Placement, placement_of};
    use crate::albums::album_key;

    fn place(track: u32, title: &str, album: &str) -> Placement {
        Placement { album: album.into(), title: title.into(), artist: Some("Linkin Park".into()), track, year: Some(2003), ..Placement::default() }
    }

    fn job(id: &str, video: &Value, status: &str, more: Value) -> Value {
        let mut job = json!({"id": id, "video": video, "format": "mp3", "status": status, "progress": 0, "trackId": null});
        for (key, value) in more.as_object().unwrap() {
            job[key] = value.clone();
        }
        job
    }

    /// As a job is left once its video has been found.
    fn found(video: &Value) -> Value {
        let mut video = video.clone();
        video.as_object_mut().unwrap().remove("find");
        video["id"] = json!("abcdefghijk");
        video
    }

    #[test]
    fn the_queue_is_asked_by_name_with_the_place_the_file_is_for() {
        let asked = find_for(&place(7, "Faint", "Meteora"), Some(162.));
        assert_eq!(asked["find"], json!({"query": "Linkin Park Faint official audio", "artist": "Linkin Park", "title": "Faint", "durationSec": 162.}));
        assert_eq!((asked["id"].as_str(), asked["title"].as_str(), asked["channel"].as_str()), (Some(""), Some("Faint"), Some("Linkin Park")));
        assert_eq!((asked["discoveryTitle"].as_str(), asked["discoveryArtist"].as_str()), (Some("Faint"), Some("Linkin Park")));
        assert_eq!(placement_of(&asked), Some(place(7, "Faint", "Meteora")));
        let bare = find_for(&Placement { artist: None, ..place(1, "Foreword", "Meteora") }, None);
        assert_eq!((bare["find"]["query"].as_str(), bare["find"]["durationSec"].is_null()), (Some("Foreword official audio"), true));
        assert!(bare.get("discoveryArtist").is_none());
    }

    #[test]
    fn a_missing_tracks_state_is_read_off_its_job() {
        let asked = find_for(&place(7, "Faint", "Meteora"), Some(162.));
        assert_eq!(slot_state(None), None);
        assert_eq!(slot_state(Some(&job("a", &asked, "queued", json!({})))), Some(SlotState::Waiting));
        assert_eq!(slot_state(Some(&job("a", &asked, "finding", json!({})))), Some(SlotState::Searching));
        assert_eq!(slot_state(Some(&job("a", &found(&asked), "queued", json!({})))), Some(SlotState::Fetching));
        assert_eq!(slot_state(Some(&job("a", &found(&asked), "downloading", json!({"progress": 40})))), Some(SlotState::Fetching));
        assert_eq!(slot_state(Some(&job("a", &found(&asked), "done", json!({"trackId": "9"})))), Some(SlotState::Here));
        let failed = |code: &str| job("a", &asked, "failed", json!({"error": "x", "errorCode": code}));
        assert_eq!(slot_state(Some(&failed("ERR_DOWNLOAD_NO_MATCH"))), Some(SlotState::NotFound));
        assert_eq!(slot_state(Some(&failed("ERR_YOUTUBE_NETWORK"))), Some(SlotState::Stopped));
        assert_eq!(slot_state(Some(&job("a", &asked, "cancelled", json!({})))), Some(SlotState::Stopped));
        assert_eq!(slot_state(Some(&job("a", &found(&asked), "missing", json!({})))), Some(SlotState::Stopped));

        let key = album_key("Meteora", None);
        let waiting = job("w", &asked, "queued", json!({}));
        let other = job("o", &find_for(&place(7, "Faint", "Live in Texas"), Some(170.)), "queued", json!({}));
        let jobs = [other, waiting];
        let by_slot = jobs_by_slot(&jobs, &key);
        assert_eq!((by_slot.len(), by_slot[0].0.as_str(), by_slot[0].1["id"].as_str()), (1, "1:7", Some("w")));
        let before = failed("ERR_DOWNLOAD_NO_MATCH");
        let again = job("again", &asked, "queued", json!({}));
        for jobs in [[before.clone(), again.clone()], [again.clone(), before.clone()]] {
            assert_eq!(jobs_by_slot(&jobs, &key)[0].1["id"], "again", "a new try over the one that found nothing");
        }
    }

    #[test]
    fn stopping_gives_up_on_this_records_jobs_not_looked_for_yet() {
        let asked = |track, title, album, length| find_for(&place(track, title, album), Some(length));
        let jobs = [
            job("waiting", &asked(1, "Foreword", "Meteora", 13.), "queued", json!({})),
            job("looking", &asked(2, "Dont Stay", "Meteora", 188.), "finding", json!({})),
            job("fetching", &found(&asked(3, "Somewhere I Belong", "Meteora", 214.)), "queued", json!({})),
            job("elsewhere", &asked(1, "Elsewhere", "Another", 100.), "queued", json!({})),
            job("typed", &json!({"id": "abcdefghijk", "title": "x"}), "queued", json!({})),
        ];
        assert_eq!(unsought(&jobs, &album_key("Meteora", None)), ["waiting"]);
    }

    #[test]
    fn a_records_downloads_are_found_whichever_list_it_is_read_off() {
        let key = album_key("Meteora", None);
        let row = |disc: Option<u32>, track, title: &str| Placement { disc, ..place(track, title, "Meteora") };
        let faint = [job("faint", &find_for(&place(7, "Faint", "Meteora"), Some(162.)), "queued", json!({}))];
        let found = jobs_for_places(&faint, &key, &[row(None, 7, "Faint (2011 Remaster)"), row(None, 8, "Figure.09")]);
        assert_eq!((found.len(), found["1:7"]["id"].as_str()), (1, Some("faint")));
        let found = jobs_for_places(&faint, &key, &[row(None, 7, "Easier to Run"), row(None, 8, "Faint")]);
        assert_eq!((found.len(), found["1:8"]["id"].as_str()), (1, Some("faint")), "followed to the other list's place");
        let intro = [job("intro", &find_for(&Placement { disc: Some(1), ..place(1, "Intro", "Meteora") }, None), "queued", json!({}))];
        let found = jobs_for_places(&intro, &key, &[row(Some(1), 1, "Intro"), row(Some(2), 1, "Intro")]);
        assert_eq!((found.len(), found["1:1"]["id"].as_str()), (1, Some("intro")), "one row's only");
    }
}

/// The phone's youtube.test.ts: a record read off YouTube's playlists.
mod on_youtube {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::super::rest::OwnedTrack;
    use super::super::youtube::{By, Stage, TubeOutcome, candidates_of, find_album_on_youtube, search_artist, song_title, tracks_of};
    use crate::youtube::data::Video;
    use crate::youtube::failure::{Failure, Trouble};

    fn listed(id: &str, title: &str, channel: &str) -> Video {
        Video { kind: Some("playlist".into()), id: id.into(), url: format!("https://www.youtube.com/playlist?list={id}"), title: title.into(), channel: channel.into(), ..Video::default() }
    }

    thread_local!(static MADE: RefCell<u32> = const { RefCell::new(0) });

    fn video(title: &str, channel: &str, duration: Option<f64>) -> Video {
        let n = MADE.with(|m| {
            *m.borrow_mut() += 1;
            *m.borrow()
        });
        let id = format!("v{n:010}");
        Video { url: format!("https://www.youtube.com/watch?v={id}"), id, title: title.into(), channel: channel.into(), duration, ..Video::default() }
    }

    fn topic(titles: &[&str]) -> Vec<Video> {
        titles.iter().map(|t| video(t, "Linkin Park - Topic", Some(200.))).collect()
    }

    const METEORA: [&str; 7] = ["Foreword", "Don't Stay", "Somewhere I Belong", "Lying From You", "Hit the Floor", "Easier to Run", "Faint"];

    fn owned(titles: &[&str]) -> Vec<OwnedTrack> {
        titles.iter().enumerate().map(|(i, t)| OwnedTrack { id: format!("t{}", i + 1), title: t.to_string(), artist: Some("Linkin Park".into()), ..OwnedTrack::default() }).collect()
    }

    /// YouTube as answers: what a search says, what each playlist holds; and what was asked.
    fn ask(found: Vec<Video>, held: HashMap<&'static str, Result<Vec<Video>, Failure>>, name: &str, artist: Option<&str>, tracks: &[OwnedTrack]) -> (TubeOutcome, Vec<String>, Vec<Stage>) {
        let asked = RefCell::new(Vec::new());
        let stages = RefCell::new(Vec::new());
        let search = |query: &str| {
            asked.borrow_mut().push(format!("search {query}"));
            Ok(found.clone())
        };
        let read = |url: &str| {
            let id = url.split("list=").nth(1).unwrap().to_string();
            asked.borrow_mut().push(format!("read {id}"));
            held.get(id.as_str()).cloned().unwrap_or(Ok(Vec::new())).map_err(Trouble::from)
        };
        let outcome = find_album_on_youtube(name, artist, tracks, &search, &read, &|| false, &|stage| stages.borrow_mut().push(stage));
        (outcome, asked.into_inner(), stages.into_inner())
    }

    #[test]
    fn a_video_title_as_the_song_is_called() {
        assert_eq!(song_title("Linkin Park - Numb", "x", Some("Linkin Park"), None), "Numb");
        assert_eq!(song_title("LINKIN PARK – Numb", "x", Some("Linkin Park"), None), "Numb");
        assert_eq!(song_title("Hikaru Nara - TV Size", "x", Some("Goose house"), None), "Hikaru Nara - TV Size");
        for title in ["Numb (Official Audio)", "Numb [Official Video]", "Numb (Lyrics)", "Numb [HD]", "Numb - Official Audio", "Linkin Park - Numb (Official Video)"] {
            assert_eq!(song_title(title, "Linkin Park", Some("Linkin Park"), None), "Numb", "{title}");
        }
        for title in ["Numb (Live)", "Numb (Acoustic)", "Numb (Remix)", "Numb (feat. Jay-Z)"] {
            assert_eq!(song_title(title, "x", Some("Linkin Park"), None), title);
        }
        assert_eq!(song_title("07. Faint", "x", None, Some(7)), "Faint");
        assert_eq!(song_title("7 - Faint", "x", None, Some(7)), "Faint");
        assert_eq!(song_title("7 - Faint", "x", None, Some(3)), "7 - Faint");
        assert_eq!(song_title("1979", "x", None, Some(1)), "1979");
        assert_eq!(song_title("7 Rings", "x", None, Some(7)), "7 Rings");
    }

    #[test]
    fn the_tracks_of_a_playlist() {
        let tracks = tracks_of(&[video("Foreword", "Linkin Park - Topic", Some(13.4)), video("Linkin Park - Don't Stay (Official Audio)", "Linkin Park", Some(188.))], Some("Linkin Park"));
        let read: Vec<(u32, u32, &str, Option<f64>)> = tracks.iter().map(|t| (t.track.disc, t.track.position, t.track.title.as_str(), t.track.length_sec)).collect();
        assert_eq!(read, [(1, 1, "Foreword", Some(13.)), (1, 2, "Don't Stay", Some(188.))]);
        assert!(tracks[1].video.source_playlist.is_none() && tracks[1].video.kind.is_none());
        let tracks = tracks_of(
            &[video("Meteora (Full Album)", "somebody", Some(2200.)), video("Foreword", "x", Some(200.)), video("Unplayable", "x", None), listed("PLx", "A playlist", ""), video("Don't Stay", "x", Some(200.)), video("Twelve hours of rain", "x", Some(43200.))],
            Some("Linkin Park"),
        );
        assert_eq!(tracks.iter().map(|t| t.track.title.as_str()).collect::<Vec<_>>(), ["Foreword", "Don't Stay"]);
        assert_eq!(tracks_of(&[video("Part I", "x", Some(1300.)), video("Part II", "x", Some(1500.)), video("Part III", "x", Some(900.))], None).len(), 3, "a long song among long songs");
    }

    #[test]
    fn which_playlists_could_be_the_record() {
        let found = [
            listed("RDCLAK5uy_mix", "Meteora", ""),
            listed("PLfan", "Linkin Park - Meteora (Full Album)", "somebody"),
            listed("PLbest", "Best of Linkin Park", "Linkin Park"),
            listed("PLlive", "Meteora Live Around the World", "Linkin Park"),
            listed("PLtribute", "Meteora - A Tribute", "x"),
            listed("OLAK5uy_deluxe", "Meteora (20th Anniversary Edition)", "Linkin Park"),
            listed("OLAK5uy_album", "Meteora", "Linkin Park"),
            listed("OLAK5uy_album", "Meteora", "Linkin Park"),
            listed("PLwithin", "my meteora favourites", ""),
        ];
        let candidates = candidates_of(&found, "Meteora", "Linkin Park");
        assert_eq!(candidates.iter().map(|c| (c.id.as_str(), c.own, c.named, c.credited)).collect::<Vec<_>>(), [
            ("OLAK5uy_album", true, 2, true),
            ("OLAK5uy_deluxe", true, 1, true),
            ("PLfan", false, 2, true),
            ("PLwithin", false, 0, false),
        ]);
        assert_eq!(candidates_of(&[listed("PLx", "Live in Texas", "")], "Live in Texas", "Linkin Park").len(), 1, "a live record the library has");
        let tracks = [
            OwnedTrack { id: "a".into(), title: "x".into(), artist: Some("A feat. B".into()), ..OwnedTrack::default() },
            OwnedTrack { id: "b".into(), title: "y".into(), artist: Some("A".into()), ..OwnedTrack::default() },
            OwnedTrack { id: "c".into(), title: "z".into(), artist: Some("A".into()), ..OwnedTrack::default() },
        ];
        assert_eq!(search_artist(Some("Linkin Park"), &tracks).as_deref(), Some("Linkin Park"));
        assert_eq!(search_artist(None, &tracks).as_deref(), Some("A"));
        assert_eq!(search_artist(None, &[OwnedTrack::default()]), None);
    }

    #[test]
    fn a_record_is_looked_up_on_youtube() {
        let found = vec![listed("PLfan", "Linkin Park - Meteora (Full Album)", "somebody"), listed("OLAK5uy_album", "Meteora", "")];
        let held = HashMap::from([("OLAK5uy_album", Ok(topic(&METEORA))), ("PLfan", Ok(topic(&METEORA)))]);
        let (outcome, asked, stages) = ask(found, held, "Meteora (Deluxe Edition)", Some("Linkin Park"), &owned(&["Faint", "Hit The Floor", "Numb"]));
        assert_eq!(asked, ["search Linkin Park Meteora", "read OLAK5uy_album"]);
        assert_eq!(stages, [Stage::Searching, Stage::Reading]);
        let TubeOutcome::Found(album) = outcome else { panic!("{outcome:?}") };
        assert_eq!((album.by, album.covered, album.playlist.channel.as_str()), (By::Tracks, 2, "Linkin Park"));
        let have: Vec<Option<&str>> = album.tracks.iter().map(|t| t.track.have.as_deref()).collect();
        assert_eq!(have, [None, None, None, None, Some("t2"), None, Some("t1")]);

        // Three read at the most, and not found sooner than a guess.
        let wrong = || Ok(topic(&["One", "Two", "Three"]));
        let found = vec![listed("OLAK5uy_1", "Meteora", ""), listed("OLAK5uy_2", "Meteora", ""), listed("PL3", "Meteora", ""), listed("PL4", "Meteora", "")];
        let held = HashMap::from([("OLAK5uy_1", wrong()), ("OLAK5uy_2", wrong()), ("PL3", wrong()), ("PL4", Ok(topic(&METEORA)))]);
        let (outcome, asked, _) = ask(found, held, "Meteora", Some("Linkin Park"), &owned(&["Faint", "Foreword", "Numb"]));
        assert_eq!(outcome, TubeOutcome::NotFound);
        assert_eq!(asked.len(), 4);

        // Half the library's tracks, and never one of three.
        let one = || (vec![listed("OLAK5uy_album", "Meteora", "Linkin Park")], HashMap::from([("OLAK5uy_album", Ok(topic(&METEORA)))]));
        let (found, held) = one();
        assert_eq!(ask(found, held, "Meteora", Some("Linkin Park"), &owned(&["Faint", "Numb", "Breaking the Habit"])).0, TubeOutcome::NotFound);
        let (found, held) = one();
        assert!(matches!(ask(found, held, "Meteora", Some("Linkin Park"), &owned(&["Faint", "Foreword", "Numb", "Session"])).0, TubeOutcome::Found(album) if album.covered == 2));

        // YouTube's one album of the name taken on trust for a track or two, and said so.
        let mine = owned(&["05 hit_the_floor_final"]);
        let found = vec![listed("PLfan", "Linkin Park - Meteora", "a fan"), listed("OLAK5uy_album", "Meteora", "")];
        let held = HashMap::from([("OLAK5uy_album", Ok(topic(&METEORA))), ("PLfan", Ok(topic(&METEORA)))]);
        let (outcome, asked, _) = ask(found, held, "Meteora", Some("Linkin Park"), &mine);
        assert!(matches!(outcome, TubeOutcome::Found(ref album) if album.by == By::Album && album.covered == 0), "{outcome:?}");
        assert_eq!(asked, ["search Linkin Park Meteora", "read OLAK5uy_album"]);
        let found = vec![listed("OLAK5uy_album", "Meteora", ""), listed("OLAK5uy_deluxe", "Meteora (Deluxe Edition)", "")];
        let held = HashMap::from([("OLAK5uy_album", Ok(topic(&METEORA))), ("OLAK5uy_deluxe", Ok(topic(&METEORA)))]);
        assert_eq!(ask(found, held, "Meteora", Some("Linkin Park"), &mine).0, TubeOutcome::NotFound, "two albums of the name");

        // No name, no artist: nothing asked.
        let nobody: Vec<OwnedTrack> = owned(&["Faint"]).into_iter().map(|t| OwnedTrack { artist: None, ..t }).collect();
        let (outcome, asked, _) = ask(Vec::new(), HashMap::new(), "Meteora", None, &nobody);
        assert_eq!((outcome, asked.len()), (TubeOutcome::Unnamed, 0));

        // A playlist taken down passed over; another failure said.
        let found = vec![listed("OLAK5uy_gone", "Meteora", ""), listed("PLfan", "Linkin Park - Meteora", "")];
        let held = HashMap::from([("OLAK5uy_gone", Err(Failure::Unavailable)), ("PLfan", Ok(topic(&METEORA)))]);
        let mine = owned(&["Faint", "Foreword"]);
        assert!(matches!(ask(found.clone(), held, "Meteora", Some("Linkin Park"), &mine).0, TubeOutcome::Found(album) if album.playlist.id == "PLfan"));
        let held = HashMap::from([("OLAK5uy_gone", Err(Failure::Refused)), ("PLfan", Ok(topic(&METEORA)))]);
        assert!(matches!(ask(found, held, "Meteora", Some("Linkin Park"), &mine).0, TubeOutcome::Failed(_)));
    }
}

/// The phone's order.test.ts: the library's tracks put in the record's order.
mod in_order {
    use std::collections::HashSet;

    use serde_json::json;

    use super::super::order::{Listing, Move, Was, out_of_place, placed_by_app, placed_key, vouched_for};
    use crate::details::store::Row;

    fn list(lines: &[(u32, u32, Option<&str>)], youtube: bool, by_tracks: bool) -> Listing {
        let covered = lines.iter().filter(|l| l.2.is_some()).count();
        let discs = lines.iter().map(|l| l.0).collect::<HashSet<_>>().len();
        Listing { youtube, by_tracks, covered, discs, tracks: lines.iter().map(|(d, p, h)| (*d, *p, h.map(String::from))).collect() }
    }

    fn row(id: &str, status: &str, number: Option<i64>, disc: Option<i64>) -> Row {
        Row { track_id: id.into(), status: status.into(), track_number: number, disc_number: disc, ..Row::default() }
    }

    fn rows(held: Vec<Row>) -> impl Fn(&str) -> Option<Row> {
        move |id: &str| held.iter().find(|r| r.track_id == id).cloned()
    }

    fn owned(id: &str, number: Option<u32>, disc: Option<u32>) -> (String, Option<u32>, Option<u32>) {
        (id.into(), number, disc)
    }

    fn moved(id: &str, number: i64, disc: Option<i64>, was: Was) -> Move {
        Move { track_id: id.into(), track_number: number, disc_number: disc, was }
    }

    #[test]
    fn which_lists_may_renumber_the_library() {
        assert!(vouched_for(&list(&[(1, 1, Some("a"))], false, false)));
        assert!(!vouched_for(&list(&[(1, 1, None)], false, false)));
        assert!(vouched_for(&list(&[(1, 1, Some("a"))], true, true)));
        assert!(!vouched_for(&list(&[(1, 1, Some("a"))], true, false)), "taken on trust");
        let here = [owned("a", None, None), owned("b", None, None)];
        let lines = [(1, 1, Some("a")), (1, 2, Some("b"))];
        assert!(out_of_place(&list(&lines, true, false), &here, &rows(vec![]), &HashSet::new()).is_empty());
        assert_eq!(out_of_place(&list(&lines, true, true), &here, &rows(vec![]), &HashSet::new()).len(), 2);
    }

    #[test]
    fn which_tracks_are_out_of_place() {
        let moves = out_of_place(&list(&[(1, 1, Some("none")), (1, 2, Some("wrong")), (1, 3, None)], false, false), &[owned("none", None, None), owned("wrong", Some(7), None)], &rows(vec![row("wrong", "matched", Some(7), None)]), &HashSet::new());
        assert_eq!(moves, [moved("none", 1, None, Was::default()), moved("wrong", 2, None, Was { status: Some("matched".into()), track_number: Some(7), disc_number: None })]);
        assert!(out_of_place(&list(&[(1, 1, Some("row")), (1, 2, Some("file"))], false, false), &[owned("row", Some(1), None), owned("file", Some(2), None)], &rows(vec![]), &HashSet::new()).is_empty());
        let moves = out_of_place(&list(&[(1, 4, Some("a"))], false, false), &[owned("a", Some(1), None)], &rows(vec![row("a", "not_found", None, None)]), &HashSet::new());
        assert_eq!(moves, [moved("a", 4, None, Was { status: Some("not_found".into()), ..Was::default() })]);
    }

    #[test]
    fn a_number_somebody_typed_stays_unless_the_app_gave_it() {
        let typed = || rows(vec![row("a", "manual", Some(9), None)]);
        let lines = [(1, 2, Some("a"))];
        let here = [owned("a", Some(9), None)];
        assert!(out_of_place(&list(&lines, false, false), &here, &typed(), &HashSet::new()).is_empty());
        let ours = HashSet::from([placed_key("a", None, 9)]);
        assert_eq!(out_of_place(&list(&lines, false, false), &here, &typed(), &ours)[0].track_number, 2);
        let older = HashSet::from([placed_key("a", None, 5)]);
        assert!(out_of_place(&list(&lines, false, false), &here, &typed(), &older).is_empty());
        let edit = rows(vec![row("a", "manual", None, None)]);
        assert_eq!(out_of_place(&list(&lines, false, false), &[owned("a", None, None)], &edit, &HashSet::new()).len(), 1);
    }

    #[test]
    fn the_downloads_the_app_numbered_and_the_disc() {
        let job = |id: &str, track: Option<&str>, status: &str, place: serde_json::Value| json!({"id": id, "trackId": track, "status": status, "video": {"placement": place}});
        let place = |n: u32, album: &str, disc: Option<u32>| json!({"album": album, "title": "Faint", "artist": "Linkin Park", "track": n, "disc": disc});
        let jobs = [
            job("1", Some("a"), "done", place(7, "Meteora", None)),
            job("2", Some("b"), "done", place(2, "Meteora", Some(2))),
            job("3", None, "downloading", place(3, "Meteora", None)),
            job("4", Some("d"), "done", place(4, "Hybrid Theory", None)),
            job("5", Some("e"), "done", json!(null)),
        ];
        let placed = placed_by_app(&jobs, &crate::albums::album_key("Meteora", None));
        assert_eq!(placed, HashSet::from([placed_key("a", None, 7), placed_key("b", Some(2), 2)]));
        let none = || rows(vec![]);
        let moves = out_of_place(&list(&[(1, 1, Some("a")), (2, 1, Some("b"))], false, false), &[owned("a", Some(1), None), owned("b", Some(1), None)], &none(), &HashSet::new());
        assert_eq!(moves, [moved("b", 1, Some(2), Was::default())]);
        let moves = out_of_place(&list(&[(1, 1, Some("unsaid")), (1, 2, Some("one"))], false, false), &[owned("unsaid", Some(5), None), owned("one", Some(6), Some(1))], &none(), &HashSet::new());
        assert_eq!(moves.iter().map(|m| m.disc_number).collect::<Vec<_>>(), [None, Some(1)]);
        let moves = out_of_place(&list(&[(1, 1, Some("a")), (1, 2, Some("b"))], false, false), &[owned("a", Some(1), Some(2)), owned("b", Some(2), None)], &none(), &HashSet::new());
        assert_eq!(moves, [moved("a", 1, None, Was::default())], "a disc that would play it after the whole record taken away");
    }

    /// Put in order and taken back: the rows as they were, a cover added since kept.
    #[test]
    fn placing_is_written_and_undone() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        let store = crate::details::store::save;
        store(&db, &Row { track_id: "kept".into(), status: "matched".into(), genre: Some("rock".into()), track_number: Some(4), ..Row::default() }, 1).unwrap();
        let moves = [moved("kept", 1, None, Was { status: Some("matched".into()), track_number: Some(4), disc_number: None }), moved("bare", 2, None, Was::default())];
        crate::details::store::place_tracks(&db, &moves, 2).unwrap();
        let read = |id: &str| crate::details::store::read(&db, id).unwrap();
        assert_eq!(read("kept").unwrap().track_number, Some(1));
        assert_eq!(read("kept").unwrap().genre.as_deref(), Some("rock"), "nothing else changed");
        assert_eq!(read("bare").unwrap().track_number, Some(2));
        crate::details::store::unplace_tracks(&db, &moves).unwrap();
        assert_eq!(read("kept").unwrap().track_number, Some(4));
        assert!(read("bare").is_none(), "the row it made gone");
    }
}
