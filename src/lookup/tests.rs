//! Runs of lookups held to the phone's own runs on the same made-up library and the same made-up
//! answers (data/lookup.json, scripts/export-phone.mjs): what was written, table by table, how
//! each run ended and what it said last; a record looked up as a whole, the questions asked of
//! MusicBrainz too; and the names a record goes by. No network: the catalogues answer from the
//! phone's tables, a picture is kept under the last part of its address.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::DbStore;
use super::album::{AlbumDeps, AlbumToLookUp, look_up_album};
use super::pipeline::{Catalogues, Covers, Mode, Outcome, Progress, Service, run};
use super::records::{by_record, same_record_name, without_edition};
use super::rest::{AlbumRest, Owned, RestFailure, find_album_rest, loose_title};
use crate::details::Asked;
use crate::details::itunes::Match as AppleMatch;
use crate::details::musicbrainz::{Match as BrainzMatch, Release};
use crate::details::store::{Row, TagSource};
use crate::library::Track;
use crate::web::Failure;

fn phone() -> Value {
    serde_json::from_str(include_str!("../../data/lookup.json")).expect("the phone's runs")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

fn track(song: &Value) -> Track {
    let id = song[0].as_str().unwrap();
    Track {
        genre: None,
        id: id.to_string(),
        path: PathBuf::from(format!("/nowhere/{id}.mp3")),
        filename: format!("{id}.mp3"),
        folder: "Music/Jukebox/".into(),
        title: song[1].as_str().unwrap().into(),
        artist: text(&song[2]),
        album: text(&song[3]),
        album_artist: text(&song[4]),
        track: song[5].as_u64().map(|n| n as u32),
        duration_sec: song[6].as_f64().unwrap(),
        size: 1,
        modified: 1,
        added_at: 1,
        disc: None,
        year: None,
    }
}

/// A database of its own on the disk, for a run's store and the test to read alike.
fn database() -> PathBuf {
    static MADE: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!("jukebox-lookup-{}-{}.db", std::process::id(), MADE.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_file(&path);
    crate::db::migrate(&Connection::open(&path).unwrap()).unwrap();
    path
}

const TABLES: [&str; 4] = ["track_metadata", "shared_covers", "track_tags", "artist_credits"];

/// The rows the phone's runs began from (its `fresh`).
fn fresh(db: &Connection, phone: &Value) {
    for table in TABLES {
        db.execute(&format!("DELETE FROM {table}"), []).unwrap();
    }
    for row in phone["rows"].as_array().unwrap() {
        db.execute(
            "INSERT INTO track_metadata (track_id, status, title, artist, album, artwork_url, cover_removed_at, cover_searched_at, fetched_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1)",
            rusqlite::params![text(&row[0]), text(&row[1]), text(&row[2]), text(&row[3]), text(&row[4]), text(&row[5]), row[6].as_i64(), row[7].as_i64()],
        )
        .unwrap();
    }
    for tag in phone["tags"].as_array().unwrap() {
        db.execute(
            "INSERT INTO track_tags (track_id, tag, position, source) VALUES (?, ?, ?, ?)",
            rusqlite::params![text(&tag[0]), text(&tag[1]), tag[2].as_i64(), text(&tag[3])],
        )
        .unwrap();
    }
}

fn rows_of(db: &Connection, sql: &str) -> Value {
    let mut query = db.prepare(sql).unwrap();
    let names: Vec<String> = query.column_names().map(str::to_string).collect();
    let rows = query
        .query_map([], |row| {
            let mut object = Map::new();
            for (at, name) in names.iter().enumerate() {
                let value = match row.get_ref(at)? {
                    rusqlite::types::ValueRef::Integer(n) => json!(n),
                    rusqlite::types::ValueRef::Real(n) => json!(n),
                    rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    rusqlite::types::ValueRef::Null | rusqlite::types::ValueRef::Blob(_) => Value::Null,
                };
                object.insert(name.clone(), value);
            }
            Ok(Value::Object(object))
        })
        .unwrap();
    Value::Array(rows.map(Result::unwrap).collect())
}

/// What the phone's runs read back after each (its `tables`).
fn tables(db: &Connection) -> Value {
    json!({
        "rows": rows_of(db, "SELECT track_id, status, source, title, artist, album, album_artist, genre, year, artwork_url, track_number,
                                    disc_number, cover_removed_at, cover_searched_at IS NOT NULL AS searched,
                                    latin_title, latin_artist, native_title, native_artist
                             FROM track_metadata ORDER BY track_id"),
        "shared": rows_of(db, "SELECT track_id, artwork_url FROM shared_covers ORDER BY track_id"),
        "tags": rows_of(db, "SELECT track_id, tag, position, source FROM track_tags ORDER BY track_id, position"),
        "credits": rows_of(db, "SELECT credit, one_artist FROM artist_credits ORDER BY credit"),
    })
}

/// The catalogues as the phone's run was answered, by the title asked about.
struct Fake<'a> {
    phone: &'a Value,
    musicbrainz_down: bool,
    apple_down: bool,
}

impl Catalogues for Fake<'_> {
    fn musicbrainz(&self, asked: &Asked) -> Result<Option<BrainzMatch>, Failure> {
        if self.musicbrainz_down {
            return Err(Failure::Unreachable);
        }
        let said = &self.phone["musicbrainz"][&asked.title];
        if said.is_null() {
            return Ok(None);
        }
        if let Some(status) = said["refused"].as_u64() {
            return Err(Failure::Refused(status as u16));
        }
        Ok(Some(BrainzMatch {
            title: said["title"].as_str().unwrap().into(),
            artist: said["artist"].as_str().unwrap().into(),
            genres: said["genres"].as_array().unwrap().iter().map(|g| g.as_str().unwrap().to_string()).collect(),
            year: said["year"].as_i64(),
            one_artist: said["oneArtist"].as_bool(),
            release: said["release"]
                .as_object()
                .map(|release| Release { group_id: release["groupId"].as_str().unwrap().into(), title: text(&release["title"]) }),
        }))
    }

    fn itunes(&self, asked: &Asked) -> Result<Option<AppleMatch>, Failure> {
        if self.apple_down {
            return Err(Failure::Unreachable);
        }
        let said = &self.phone["apple"][&asked.title];
        if said.is_null() {
            return Ok(None);
        }
        Ok(Some(AppleMatch {
            title: said["title"].as_str().unwrap().into(),
            artist: said["artist"].as_str().unwrap().into(),
            album: text(&said["album"]),
            album_artist: text(&said["albumArtist"]),
            genre: text(&said["genre"]),
            year: said["year"].as_i64(),
            artwork_url: text(&said["artworkUrl"]),
            track_number: said["trackNumber"].as_i64(),
            disc_number: said["discNumber"].as_i64(),
            score: 1.,
            storefront: "TR".into(),
            ..AppleMatch::default()
        }))
    }

    fn download(&self, url: &str) -> Result<String, Failure> {
        Ok(kept(url))
    }

    fn pause(&self, _: std::time::Duration, _: &dyn Fn() -> bool) {}
}

fn kept(url: &str) -> String {
    format!("file:///kept/{}", url.rsplit('/').next().unwrap())
}

fn outcome_json(outcome: &Outcome) -> Value {
    let mut said = json!({
        "matched": outcome.matched,
        "missed": outcome.missed,
        "coversSaved": outcome.covers_saved,
        "cancelled": outcome.cancelled,
    });
    if outcome.offline {
        said["stopped"] = json!("offline");
    }
    if let Some(service) = outcome.unreachable {
        said["unreachable"] = json!(if service == Service::Apple { "apple" } else { "musicbrainz" });
    }
    said
}

fn progress_json(progress: &Progress) -> Value {
    let mut said = json!({
        "done": progress.done,
        "total": progress.total,
        "matched": progress.matched,
        "covers": progress.covers,
        "throttled": progress.throttled,
    });
    if progress.offline {
        said["offline"] = json!(true);
    }
    said
}

#[test]
fn a_run_writes_what_the_phones_run_wrote() {
    let phone = phone();
    let library: Vec<Track> = phone["songs"].as_array().unwrap().iter().map(track).collect();
    let pictures: HashSet<String> = phone["pictures"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().to_string()).collect();
    let own = |id: &str| pictures.contains(id);
    let path = database();
    let db = Connection::open(&path).unwrap();
    for asked in phone["runs"].as_array().unwrap() {
        let name = asked["name"].as_str().unwrap();
        if asked["kept"] != json!(true) {
            fresh(&db, &phone);
        }
        let chosen: Vec<Track> = match asked["ids"].as_array() {
            Some(ids) => library.iter().filter(|t| ids.iter().any(|id| id.as_str() == Some(t.id.as_str()))).cloned().collect(),
            None => library.clone(),
        };
        let mode = if asked["mode"] == json!("covers") { Mode::Covers } else { Mode::Everything };
        let fake = Fake {
            phone: &phone,
            musicbrainz_down: asked["down"]["musicbrainz"] == json!(true),
            apple_down: asked["down"]["apple"] == json!(true),
        };
        let last = Mutex::new(Progress::default());
        let outcome = run(
            &chosen,
            &|progress| *last.lock().unwrap() = *progress,
            &|| false,
            DbStore { db: Connection::open(&path).unwrap() },
            &fake,
            Some(Covers { library: &library, has_own_picture: &own }),
            mode,
        )
        .unwrap();
        assert_eq!(outcome_json(&outcome), asked["outcome"], "{name}: how it ended");
        let mut last = progress_json(&last.lock().unwrap());
        let mut theirs = asked["last"].clone();
        // How many were finished before nothing answered depends on which question failed when.
        if name == "offline" {
            last["done"] = Value::Null;
            theirs["done"] = Value::Null;
        }
        assert_eq!(last, theirs, "{name}: what it said last");
        let mine = tables(&db);
        for part in ["rows", "shared", "tags", "credits"] {
            assert_eq!(mine[part], asked["after"][part], "{name}: {part}");
        }
    }
    let _ = std::fs::remove_file(&path);
}

/// A record looked up as a whole, with the phone's answers.
struct Record<'a> {
    phone: &'a Value,
    db: Connection,
    path: PathBuf,
    asked: Vec<String>,
    library: Vec<Track>,
}

impl AlbumDeps for Record<'_> {
    fn release(&mut self, name: &str, artist: Option<&str>, tracks: &[Owned]) -> Result<AlbumRest, RestFailure> {
        let paths = &self.phone["album"]["paths"];
        let asked = std::cell::RefCell::new(Vec::new());
        let found = find_album_rest(name, artist, tracks, &|path| {
            asked.borrow_mut().push(path.to_string());
            let key = paths.as_object().unwrap().keys().find(|start| path.starts_with(start.as_str()));
            Ok(key.map_or(json!({}), |key| paths[key].clone()))
        });
        self.asked.extend(asked.into_inner());
        found
    }
    fn genres(&mut self, _: &str) -> Result<Vec<String>, Failure> {
        Ok(vec!["indie".into(), "pop".into()])
    }
    fn cover(&mut self, _: &str, _: Option<&str>, _: usize) -> Result<Option<String>, Failure> {
        Ok(Some("https://is1-ssl.mzstatic.com/image/albumy.jpg".into()))
    }
    fn download(&mut self, url: &str) -> Result<String, Failure> {
        Ok(kept(url))
    }
    fn pictures(&mut self, ids: &[String]) -> HashMap<String, bool> {
        ids.iter().map(|id| (id.clone(), id == "b2")).collect()
    }
    fn read_all_metadata(&mut self) -> rusqlite::Result<HashMap<String, Row>> {
        crate::details::store::read_all(&self.db)
    }
    fn save_metadata(&mut self, entry: &Row) -> rusqlite::Result<bool> {
        crate::details::store::save(&self.db, entry, 1)
    }
    fn save_lookup_tags(&mut self, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()> {
        super::store::save_lookup_tags(&self.db, id, tags, source)
    }
    fn choose_covers(&mut self, ids: &[String], uri: &str, keep: &HashSet<String>) -> rusqlite::Result<Vec<String>> {
        super::store::choose_covers(&self.db, ids, uri, 1, keep)
    }
    fn forget_metadata(&mut self, ids: &[String]) -> rusqlite::Result<()> {
        super::store::forget_found(&self.db, ids)
    }
    fn look_up_each(&mut self, tracks: &[Track], on_progress: &(dyn Fn(&Progress) + Sync)) -> rusqlite::Result<Outcome> {
        let fake = Fake { phone: self.phone, musicbrainz_down: false, apple_down: false };
        // The phone's run beside the record's has the library's pictures, which are not b2's.
        let pictures: Vec<&str> = self.phone["pictures"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
        let own = |id: &str| pictures.contains(&id);
        let store = DbStore { db: Connection::open(&self.path)? };
        run(tracks, on_progress, &|| false, store, &fake, Some(Covers { library: &self.library, has_own_picture: &own }), Mode::Everything)
    }
    fn stopped(&self) -> bool {
        false
    }
}

#[test]
fn a_record_is_looked_up_as_the_phone_looks_it_up() {
    let phone = phone();
    let album = &phone["album"];
    let songs: Vec<Track> = album["songs"].as_array().unwrap().iter().map(track).collect();
    let path = database();
    let db = Connection::open(&path).unwrap();
    for row in album["rows"].as_array().unwrap() {
        db.execute(
            "INSERT INTO track_metadata (track_id, status, title, artist, album, fetched_at) VALUES (?, ?, ?, ?, ?, 1)",
            rusqlite::params![text(&row[0]), text(&row[1]), text(&row[2]), text(&row[3]), text(&row[4])],
        )
        .unwrap();
    }
    let asked = AlbumToLookUp { name: "Albumy".into(), artist: Some("Bea".into()), tracks: songs.iter().map(|t| (t.clone(), None)).collect() };
    let mut deps = Record { phone: &phone, db: Connection::open(&path).unwrap(), path: path.clone(), asked: Vec::new(), library: songs.clone() };
    let last = Mutex::new(Progress::default());
    let outcome = look_up_album(&asked, &|progress| *last.lock().unwrap() = *progress, &mut deps).unwrap();
    assert_eq!(json!(deps.asked), album["asked"], "the questions MusicBrainz was asked");
    assert_eq!(outcome_json(&outcome), album["outcome"]);
    assert_eq!(progress_json(&last.lock().unwrap()), album["last"]);
    let mine = tables(&db);
    for part in ["rows", "shared", "tags", "credits"] {
        assert_eq!(mine[part], album["after"][part], "{part}");
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_records_names_are_read_as_the_phone_reads_them() {
    let phone = phone();
    for case in phone["withoutEdition"].as_array().unwrap() {
        assert_eq!(without_edition(case[0].as_str().unwrap()), case[1].as_str().unwrap(), "{case}");
    }
    for case in phone["sameRecordName"].as_array().unwrap() {
        assert_eq!(same_record_name(case[0].as_str(), case[1].as_str()), case[2].as_bool().unwrap(), "{case}");
    }
    for case in phone["looseTitle"].as_array().unwrap() {
        assert_eq!(loose_title(case[0].as_str().unwrap()), case[1].as_str().unwrap(), "{case}");
    }
    let keys: HashMap<&str, Option<&str>> =
        [("a", Some("x")), ("b", None), ("c", Some("y")), ("d", Some("x")), ("e", Some("y")), ("f", None)].into_iter().collect();
    let ordered = by_record(vec!["a", "b", "c", "d", "e", "f"], |item| keys[item].map(String::from));
    assert_eq!(json!(ordered), phone["byRecord"]);
}
