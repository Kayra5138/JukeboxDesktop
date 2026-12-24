//! The covers held, worn and handed round as the phone does it, step for step against its own
//! code's answers for one made-up library (data/covers.json, scripts/export-phone.mjs); and the
//! desktop's own part, the fetched picture's name and the covers made again, on folders of
//! their own.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Value;

use super::artwork::{self, download_into, file_for, keep_addressed};
use super::held::{self, read_all, worn};
use super::spread::{Deps, fill_covers, plan_spread, run_spread, shown};
use super::{bare_name, made_name, make_with, small_path_with};
use crate::details::edit::Names;
use crate::details::store;
use crate::library::Track;
use crate::web::Failure;

fn phone() -> Value {
    serde_json::from_str(include_str!("../../data/covers.json")).expect("the phone's covers")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

fn track(id: &str, title: &str, artist: Option<String>, album: Option<String>, album_artist: Option<String>, number: Option<u32>, under: &str) -> Track {
    let folder = if under.is_empty() { "Music/Jukebox/".to_string() } else { format!("Music/Jukebox/{under}/") };
    Track {
        genre: None,
        id: id.to_string(),
        path: PathBuf::from(format!("/nowhere/{folder}{id}.mp3")),
        filename: format!("{id}.mp3"),
        folder,
        title: title.to_string(),
        artist,
        album,
        album_artist,
        track: number,
        duration_sec: 100.,
        size: 1,
        modified: 7,
        added_at: 1,
        disc: None,
        year: None,
    }
}

/// The phone's library and the shared database as it held them, before anything was handed round.
fn library(phone: &Value) -> (Vec<Track>, Connection) {
    let songs = phone["songs"].as_array().unwrap().iter().map(|song| {
        track(
            song[0].as_str().unwrap(),
            song[1].as_str().unwrap(),
            text(&song[2]),
            text(&song[3]),
            text(&song[4]),
            song[5].as_u64().map(|n| n as u32),
            song[6].as_str().unwrap(),
        )
    });
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    for row in phone["rows"].as_array().unwrap() {
        db.execute(
            "INSERT INTO track_metadata (track_id, status, album, album_artist, artist, artwork_url, cover_removed_at, track_number, fetched_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1)",
            rusqlite::params![
                text(&row[0]), text(&row[1]), text(&row[2]), text(&row[3]), text(&row[4]), text(&row[5]), row[6].as_i64(), row[7].as_i64()
            ],
        )
        .unwrap();
    }
    for given in phone["shared"].as_array().unwrap() {
        db.execute("INSERT INTO shared_covers (track_id, artwork_url, shared_at) VALUES (?, ?, 1)", [text(&given[0]), text(&given[1])]).unwrap();
    }
    (songs.collect(), db)
}

fn as_map(value: &Value) -> HashMap<String, String> {
    value.as_object().unwrap().iter().map(|(id, uri)| (id.clone(), uri.as_str().unwrap().to_string())).collect()
}

/// The songs as the library shows them and the cover each wears, as the desktop works them out.
fn shown_and_worn(tracks: &[Track], db: &Connection) -> (Vec<Track>, HashMap<String, String>) {
    let rows = store::read_all(db).unwrap();
    let given = held::shared_covers(db).unwrap();
    let shown: Vec<Track> = tracks.iter().map(|track| shown(track, rows.get(&track.id), Names::Latin)).collect();
    let worn = tracks
        .iter()
        .filter_map(|track| worn(rows.get(&track.id), given.get(&track.id).map(String::as_str)).map(|w| (track.id.clone(), w)))
        .collect();
    (shown, worn)
}

#[test]
fn holds_the_covers_the_phone_holds() {
    let phone = phone();
    let (_, db) = library(&phone);
    assert_eq!(read_all(&db).unwrap(), as_map(&phone["held"]));
}

#[test]
fn shows_songs_wearing_what_the_phone_has_them_wear() {
    let phone = phone();
    let (tracks, db) = library(&phone);
    let (shown, worn) = shown_and_worn(&tracks, &db);
    for (merged, track) in phone["merged"].as_array().unwrap().iter().zip(&shown) {
        let id = merged["id"].as_str().unwrap();
        assert_eq!(track.id, id);
        assert_eq!(track.title, merged["title"].as_str().unwrap(), "{id}'s title");
        assert_eq!(track.artist, text(&merged["artist"]), "{id}'s artist");
        assert_eq!(track.album, text(&merged["album"]), "{id}'s record");
        assert_eq!(track.album_artist, text(&merged["albumArtist"]), "{id}'s record's artist");
        assert_eq!(track.track.map(u64::from), merged["trackNumber"].as_u64(), "{id}'s place");
        assert_eq!(worn.get(id).cloned(), text(&merged["artworkUri"]), "{id}'s cover");
    }
}

fn plans_said(plans: &[super::spread::Plan]) -> Value {
    Value::Array(
        plans
            .iter()
            .map(|plan| {
                serde_json::json!({
                    "key": plan.album.key,
                    "cover": plan.cover,
                    "wanting": plan.wanting.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

#[test]
fn plans_what_each_record_gives_as_the_phone_does() {
    let phone = phone();
    let (tracks, db) = library(&phone);
    let (shown, worn) = shown_and_worn(&tracks, &db);
    let removed = held::removed(&db).unwrap();
    assert_eq!(plans_said(&plan_spread(&shown, &worn, &removed, None, false)), phone["plans"]);
    assert_eq!(plans_said(&plan_spread(&shown, &worn, &removed, None, true)), phone["plansEmbedded"]);
    // Kept to the records of the songs named.
    let only: HashSet<String> = ["q3".to_string()].into();
    let queen = plan_spread(&shown, &worn, &removed, Some(&only), false);
    assert_eq!(queen.len(), 1);
    assert_eq!(queen[0].album.key, "greatest hits\u{1f}queen");
}

#[test]
fn hands_records_covers_round_and_writes_them_as_the_phone_does() {
    let phone = phone();
    let (tracks, db) = library(&phone);
    let (shown, worn) = shown_and_worn(&tracks, &db);
    let removed = held::removed(&db).unwrap();
    let plans = plan_spread(&shown, &worn, &removed, None, true);
    let pictured: HashSet<String> = phone["pictures"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().to_string()).collect();
    let asked = RefCell::new(Vec::new());
    let filled = run_spread(
        &plans,
        Deps {
            pictures: &mut |ids, open| {
                asked.borrow_mut().push(serde_json::json!({ "ids": ids, "open": open }));
                ids.iter().map(|id| (id.clone(), open.then(|| pictured.contains(id)))).collect()
            },
            keep_picture: &mut |id| Some(format!("file:///data/user/0/app/files/album-artwork/from-{id}.jpg")),
            fill: &mut |fills| fill_covers(&db, fills, 2).unwrap(),
        },
    );
    assert_eq!(Value::Array(asked.into_inner()), phone["asked"]);
    assert_eq!(serde_json::json!(filled), phone["filled"]);
    let rows: Vec<Value> = db
        .prepare("SELECT track_id, status, album, artwork_url FROM track_metadata ORDER BY track_id")
        .unwrap()
        .query_map([], |row| {
            Ok(serde_json::json!({
                "track_id": row.get::<_, String>(0)?, "status": row.get::<_, String>(1)?,
                "album": row.get::<_, Option<String>>(2)?, "artwork_url": row.get::<_, Option<String>>(3)?,
            }))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(Value::Array(rows), phone["after"]["rows"]);
    let shared: Vec<Value> = db
        .prepare("SELECT track_id, artwork_url FROM shared_covers ORDER BY track_id")
        .unwrap()
        .query_map([], |row| Ok(serde_json::json!({ "track_id": row.get::<_, String>(0)?, "artwork_url": row.get::<_, String>(1)? })))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(Value::Array(shared), phone["after"]["shared"]);
    assert_eq!(read_all(&db).unwrap(), as_map(&phone["after"]["held"]));
    // Handed round again, nothing more is given: only ever a gap filled.
    let (shown, worn) = shown_and_worn(&tracks, &db);
    let again = plan_spread(&shown, &worn, &removed, None, false);
    let given = run_spread(
        &again,
        Deps {
            pictures: &mut |ids, open| ids.iter().map(|id| (id.clone(), open.then(|| pictured.contains(id)))).collect(),
            keep_picture: &mut |_| None,
            fill: &mut |fills| fill_covers(&db, fills, 3).unwrap(),
        },
    );
    assert!(given.is_empty(), "{given:?}");
}

/// A picture's bytes, [side] across.
fn picture(side: u32, colour: [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbImage::from_pixel(side, side, image::Rgb(colour))
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[test]
fn names_a_fetched_picture_as_the_phone_does() {
    // SHA-256 of the address's bytes in lower-case hexadecimal (AlbumArtwork.fileFor); "abc"'s is
    // the standard's own example.
    let folder = Path::new("/art");
    assert_eq!(
        file_for(folder, "abc"),
        folder.join("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad.jpg")
    );
}

#[test]
fn fetches_pictures_only_from_the_phones_places() {
    let allowed = |address: &str| artwork::allowed(&url::Url::parse(address).unwrap());
    assert!(allowed("https://is1-ssl.mzstatic.com/image/thumb/a/600x600bb.jpg"));
    assert!(allowed("https://i.ytimg.com/vi/x/hqdefault.jpg"));
    assert!(allowed("https://upload.wikimedia.org/a.jpg"));
    assert!(!allowed("http://is1-ssl.mzstatic.com/a.jpg"), "not over https");
    assert!(!allowed("https://mzstatic.com.example.org/a.jpg"));
    assert!(!allowed("https://example.org/a.jpg"));
    assert!(!allowed("https://someone:secret@is1-ssl.mzstatic.com/a.jpg"));
}

#[test]
fn keeps_a_fetched_picture_once() {
    let folder = tempfile::tempdir().unwrap();
    let address = "https://is1-ssl.mzstatic.com/image/thumb/a/600x600bb.jpg";
    let asked = RefCell::new(0);
    let fetch = |_: &str| {
        *asked.borrow_mut() += 1;
        Ok(picture(4, [200, 30, 30]))
    };
    let kept = download_into(folder.path(), address, &fetch).unwrap();
    assert_eq!(kept, file_for(folder.path(), address));
    assert_eq!(std::fs::read(&kept).unwrap(), picture(4, [200, 30, 30]));
    assert_eq!(download_into(folder.path(), address, &fetch).unwrap(), kept);
    assert_eq!(*asked.borrow(), 1, "fetched once");
    // Not a picture, too large a one, or from elsewhere: nothing kept.
    let other = "https://is2-ssl.mzstatic.com/b.jpg";
    assert_eq!(download_into(folder.path(), other, &|_| Ok(b"<html>".to_vec())), Err(Failure::Unreadable));
    assert_eq!(download_into(folder.path(), other, &|_| Ok(picture(8193, [0, 0, 0]))), Err(Failure::Unreadable));
    assert_eq!(download_into(folder.path(), "https://example.org/c.jpg", &|_| Ok(picture(4, [0, 0, 0]))), Err(Failure::Unreadable));
    assert!(!file_for(folder.path(), other).exists());
}

#[test]
fn a_cover_known_by_its_address_is_kept_and_its_row_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    let address = "https://is1-ssl.mzstatic.com/image/thumb/a/600x600bb.jpg";
    for id in ["s1", "s2", "s3"] {
        db.execute(
            "INSERT INTO track_metadata (track_id, status, album, artwork_url, fetched_at) VALUES (?, 'matched', 'Kept', ?, 1)",
            [id, address],
        )
        .unwrap();
    }
    let tracks: Vec<Track> = ["s1", "s2", "s3"].iter().map(|id| track(id, id, None, None, None, None, "")).collect();
    let fetch = |address: &str| download_into(folder.path(), address, &|_| Ok(picture(4, [1, 2, 3])));
    // The third's file has a picture of its own, which the phone shows before an address.
    let changed = keep_addressed(&db, &tracks, &|track| track.id == "s3", &fetch, 5).unwrap();
    assert_eq!(changed, ["s1", "s2"]);
    let kept = url::Url::from_file_path(file_for(folder.path(), address)).unwrap().to_string();
    let held = read_all(&db).unwrap();
    assert_eq!(held["s1"], kept);
    assert_eq!(held["s2"], kept);
    assert_eq!(held["s3"], address);
    let status: String = db.query_row("SELECT status FROM track_metadata WHERE track_id = 's1'", [], |r| r.get(0)).unwrap();
    assert_eq!(status, "matched", "a fill says nothing else of the song");
    // Asked again, nothing left to fetch.
    assert!(keep_addressed(&db, &tracks, &|track| track.id == "s3", &|_| Err(Failure::Unreachable), 6).unwrap().is_empty());
}

#[test]
fn a_songs_cover_is_made_again_when_what_it_shows_changes() {
    let cache = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let pictures = tempfile::tempdir().unwrap();
    let one = pictures.path().join("one.jpg");
    let two = pictures.path().join("two.jpg");
    std::fs::write(&one, picture(8, [250, 0, 0])).unwrap();
    std::fs::write(&two, picture(8, [0, 0, 250])).unwrap();
    // A song whose file is not there: nothing of its own, its sleeve.
    let song = track("desktop:1", "Song", Some("Someone".into()), Some("Record".into()), None, Some(1), "");
    let songs = [song.clone()];
    let files = |folder: &str| -> HashSet<String> {
        std::fs::read_dir(cache.path().join(folder))
            .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default()
    };
    let colour_of = |path: PathBuf| image::open(path).unwrap().to_rgb8().get_pixel(64, 64).0;

    assert_eq!(make_with(cache.path(), root.path(), &songs, &HashMap::new()), 1);
    let bare = bare_name(&made_name(&song, None));
    assert_eq!(files("covers"), HashSet::from(["root".to_string(), bare.clone()]));
    assert!(super::sleeve_path(cache.path(), &song).is_file());
    assert_eq!(make_with(cache.path(), root.path(), &songs, &HashMap::new()), 0, "its file not opened again");

    // A cover held for it: made from that, the note that it had nothing cleared away.
    let held = HashMap::from([(song.id.clone(), one.clone())]);
    assert_eq!(make_with(cache.path(), root.path(), &songs, &held), 1);
    let first = small_path_with(cache.path(), &song, Some(&one));
    assert!(colour_of(first.clone())[0] > 200);
    assert_eq!(files("covers"), HashSet::from(["root".to_string(), made_name(&song, Some(&one))]));

    // Another held in its place, a large one made of the first meanwhile: both made again.
    std::fs::create_dir_all(cache.path().join("covers-large")).unwrap();
    std::fs::write(cache.path().join("covers-large").join(made_name(&song, Some(&one))), b"").unwrap();
    let held = HashMap::from([(song.id.clone(), two.clone())]);
    assert_eq!(make_with(cache.path(), root.path(), &songs, &held), 1);
    assert!(colour_of(small_path_with(cache.path(), &song, Some(&two)))[2] > 200);
    assert!(!first.exists());
    assert!(files("covers-large").is_empty(), "the large one of the first cleared away");

    // Taken off: back to its sleeve.
    assert_eq!(make_with(cache.path(), root.path(), &songs, &HashMap::new()), 1);
    assert_eq!(files("covers"), HashSet::from(["root".to_string(), bare]));
}

#[test]
fn a_song_with_a_picture_is_never_given_its_records_sleeve() {
    // Two songs of one record, the first with nothing, the second with a picture in its folder:
    // the record's sleeve made for the first does not stand for the second.
    let cache = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let record = root.path().join("Record");
    std::fs::create_dir_all(&record).unwrap();
    let mut bare = track("desktop:1", "One", Some("A".into()), Some("Record".into()), None, Some(1), "Record");
    bare.path = record.join("one.mp3");
    let mut pictured = track("desktop:2", "Two", Some("A".into()), Some("Record".into()), None, Some(2), "Record");
    pictured.path = record.join("two.mp3");
    assert_eq!(make_with(cache.path(), root.path(), std::slice::from_ref(&bare), &HashMap::new()), 1);
    std::fs::write(record.join("cover.png"), picture(8, [0, 250, 0])).unwrap();
    // The folder's picture is the first song's too now; its note says otherwise until its file changes.
    let both = [bare.clone(), pictured.clone()];
    make_with(cache.path(), root.path(), &both, &HashMap::new());
    assert!(small_path_with(cache.path(), &pictured, None).is_file());
}
