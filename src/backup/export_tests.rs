//! Taking a backup out, held to the phone's own: the made-up data of data/backup-export.json, on
//! which scripts/export-phone.mjs ran the phone's gather and its import, put into the desktop's
//! database, files and library and written out by the desktop; the backup brought back into an
//! empty desktop; and the phone's made-up backup of data/backup.json brought in, taken out again
//! and brought in again. With `--ignored`, the phone's own import (scripts/check-backup.mjs, in
//! Node) reads what the desktop wrote.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::apply::{remap_places, remap_tables};
use super::export::{export, file_name};
use super::format::{BackupPlace, Cell, Tables, parse_backup};
use super::matching::{LocalTrack, match_tracks};
use super::store::{read_settings, read_tables, restore};
use super::tests::{archive, assert_tables, same_numbers};
use super::*;
use crate::audio::effects::Effects;
use crate::audio::equalizer::Parametric;
use crate::audio::shaping::{self, Tone};
use crate::tapes::places::{Places as TapePlaces, TapePlace, bring_switches, switch_at};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../data/backup-export.json")).unwrap()
}

/// Two JSON documents the same, numbers by their value and nothing else let go.
fn alike(ours: &Value, theirs: &Value, at: &str) {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => assert_eq!(a.as_f64(), b.as_f64(), "{at}"),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: how many");
            for (n, (a, b)) in a.iter().zip(b).enumerate() {
                alike(a, b, &format!("{at}[{n}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let (mut ours, mut theirs): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
            ours.sort();
            theirs.sort();
            assert_eq!(ours, theirs, "{at}: which keys");
            for (key, value) in a {
                alike(value, &b[key], &format!("{at}.{key}"));
            }
        }
        _ => assert_eq!(ours, theirs, "{at}"),
    }
}

fn track(given: &Value) -> Track {
    let text = |key: &str| given[key].as_str().map(String::from);
    Track {
        genre: None,
        id: text("id").unwrap(),
        path: text("filename").unwrap().into(),
        filename: text("filename").unwrap(),
        folder: text("folder").unwrap(),
        title: text("title").unwrap(),
        artist: text("artist"),
        album: None,
        album_artist: None,
        track: None,
        duration_sec: given["durationSec"].as_f64().unwrap(),
        size: 1,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    }
}

fn local(given: &Value) -> LocalTrack {
    LocalTrack::from(&track(given))
}

/// Where a desktop keeps what a backup is made of: its database, its pictures, its player's files.
struct Desktop {
    folder: tempfile::TempDir,
    database: Connection,
    kept: Kept,
}

impl Desktop {
    fn empty() -> Desktop {
        let folder = tempfile::tempdir().unwrap();
        let database = Connection::open(folder.path().join("jukebox.db")).unwrap();
        crate::db::migrate(&database).unwrap();
        let kept = Kept {
            transitions: folder.path().join("transitions.json"),
            tape_places: Some(folder.path().join("tape-places.json")),
            tape_settings: folder.path().join("tapes.json"),
        };
        Desktop { folder, database, kept }
    }

    fn artwork(&self) -> PathBuf {
        self.folder.path().join("album-artwork")
    }

    fn staging(&self) -> PathBuf {
        self.folder.path().join("cache").join("backup-import")
    }

    /// Holding what the phone held when its gather ran: its rows, every setting (those that stay
    /// behind too), the player's answers in the player's files, the tapes' places and switches,
    /// and the pictures the rows point at.
    fn as_the_fixture(fixture: &Value) -> Desktop {
        let desktop = Desktop::empty();
        let tables = parse_backup(&json!({ "format": 1, "tables": fixture["tables"] }).to_string()).unwrap().tables;
        restore(&desktop.database, &tables, &BTreeMap::new(), Mode::Replace, false).unwrap();
        for (key, value) in fixture["settings"].as_object().unwrap() {
            desktop.database.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", [key, value.as_str().unwrap()]).unwrap();
        }

        let sound = &fixture["sound"];
        let kept = &desktop.kept;
        Effects::of(&sound["effects"]).write(&kept.beside(places::EFFECTS_FILE)).unwrap();
        Transitions::of(&sound["transitions"]).write(&kept.transitions).unwrap();
        crate::audio::loudness::write_enabled(&kept.beside(places::LOUDNESS_FILE), sound["loudness"]["enabled"].as_bool().unwrap()).unwrap();
        let equalizer = &sound["equalizer"];
        shaping::write_equalizer(&kept.beside(places::EQUALIZER_FILE), Tone::of(equalizer), Some(&Parametric::of_json(&equalizer["parametric"]))).unwrap();

        let tapes = &fixture["tapes"];
        let given: HashMap<String, TapePlace> = tapes["places"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, place)| {
                let ms = |key: &str| (place[key].as_f64().unwrap() * 1000.) as i64;
                let at = place["at"].as_i64().unwrap();
                (id.clone(), TapePlace { position_ms: ms("positionSec"), duration_ms: ms("durationSec"), at, finished: place["finished"].as_bool().unwrap() })
            })
            .collect();
        TapePlaces::open(kept.tape_places.as_ref().unwrap()).bring(&given, true);
        let flags = &tapes["flags"];
        let switches: Vec<(&str, bool)> = ["skipSilence", "voiceClarity", "skipSponsors"].iter().map(|name| (*name, flags[name].as_bool().unwrap())).collect();
        bring_switches(&kept.tape_settings, &[&[("smartRewind", tapes["smartRewind"].as_bool().unwrap())][..], &switches].concat());

        std::fs::create_dir_all(desktop.artwork()).unwrap();
        for name in fixture["pictures"].as_array().unwrap() {
            std::fs::write(desktop.artwork().join(name.as_str().unwrap()), format!("picture {name}")).unwrap();
        }
        desktop
    }

    fn export(&self, library: &[Track], at: i64) -> (PathBuf, Value) {
        let file = self.folder.path().join(file_name(at));
        let document = export(&file, &self.database, library, &self.artwork(), &self.kept, at).unwrap();
        (file, document)
    }

    fn import(&mut self, file: &Path, library: &[Track]) -> Outcome {
        let (artwork, staging) = (self.artwork(), self.staging());
        import(file, &mut self.database, library, &artwork, &staging, &self.kept).unwrap()
    }
}

/// The phone's own gather, on the same data, wrote the same document, but for which app it says
/// wrote it; the zip holds it and the pictures its rows point at, as the phone's does.
#[test]
fn writes_what_the_phone_writes() {
    let fixture = fixture();
    let library: Vec<Track> = fixture["library"].as_array().unwrap().iter().map(track).collect();
    let desktop = Desktop::as_the_fixture(&fixture);
    let at = fixture["exportedAt"].as_i64().unwrap();
    let (file, document) = desktop.export(&library, at);

    assert_eq!(file.file_name().unwrap().to_str().unwrap(), fixture["name"].as_str().unwrap(), "the phone's name for it");
    assert_eq!(document["app"].as_str().unwrap(), format!("Desktop {}", env!("CARGO_PKG_VERSION")));
    let mut ours = document.clone();
    let mut theirs = fixture["document"].clone();
    ours.as_object_mut().unwrap().remove("app");
    theirs.as_object_mut().unwrap().remove("app");
    alike(&ours, &theirs, "document");
    assert!(!desktop.folder.path().join(format!("{}.part", fixture["name"].as_str().unwrap())).exists());

    let unpacked = desktop.folder.path().join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    let read = archive::read(&file, &unpacked).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&read).unwrap(), document);
    let mut pictures: Vec<String> = std::fs::read_dir(&unpacked).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    pictures.sort();
    let wanted: Vec<&str> = fixture["pictures"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert_eq!(pictures, wanted);
    assert_eq!(std::fs::read(unpacked.join("airbag.jpg")).unwrap(), std::fs::read(desktop.artwork().join("airbag.jpg")).unwrap());
}

/// What a phone makes of the backup the desktop wrote, by the port of its import that the
/// phone's own outputs hold (data/backup.json): its songs found under the phone's numbers, the
/// song deleted on the desktop among them, its rows under those numbers, as the phone's own
/// import made of the phone's own backup of the same data.
#[test]
fn a_phone_finds_its_songs_in_what_the_desktop_wrote() {
    let fixture = fixture();
    let library: Vec<Track> = fixture["library"].as_array().unwrap().iter().map(track).collect();
    let desktop = Desktop::as_the_fixture(&fixture);
    let (_, document) = desktop.export(&library, fixture["exportedAt"].as_i64().unwrap());

    let phone = &fixture["phone"];
    let backup = parse_backup(&document.to_string()).unwrap();
    let theirs: Vec<LocalTrack> = phone["library"].as_array().unwrap().iter().map(local).collect();
    let to = match_tracks(&backup.tracks, &theirs);
    let matched: serde_json::Map<String, Value> = to.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    assert_eq!(Value::Object(matched), phone["matched"]);
    let remapped = remap_tables(&backup.tables, &to, &backup.tracks, phone["home"].as_str().unwrap());
    assert_eq!(remapped.dropped as u64, phone["dropped"].as_u64().unwrap());
    assert_tables(&remapped.tables, &phone["remapped"], "on the phone");
    let tapes = backup.tapes.as_ref().unwrap();
    assert!(same_numbers(&places_json(&remap_places(&tapes.places, &to)), &phone["tapePlaces"]));
}

fn places_json(places: &BTreeMap<String, BackupPlace>) -> Value {
    Value::Object(
        places
            .iter()
            .map(|(id, p)| (id.clone(), json!({ "positionSec": p.position_sec, "durationSec": p.duration_sec, "at": p.at, "finished": p.finished })))
            .collect(),
    )
}

/// [tables] with the pictures of the app's own pointed at [home], as an import points them.
fn at_home(tables: &Tables, home: &str) -> Tables {
    let mut tables = tables.clone();
    for (name, column) in [("track_metadata", "artwork_url"), ("playlists", "cover_uri")] {
        for row in tables.of_mut(name) {
            if let Some(name) = super::apply::artwork_name(row.get(column)) {
                row.set(column, Cell::Text(format!("{home}{name}")));
            }
        }
    }
    tables
}

/// Everything the player keeps in its files, as read back.
fn sound_of(kept: &Kept) -> (Effects, Transitions, bool, (Tone, Parametric)) {
    (
        Effects::load(&kept.beside(places::EFFECTS_FILE)),
        Transitions::read(&kept.transitions),
        crate::audio::loudness::enabled(&kept.beside(places::LOUDNESS_FILE)),
        shaping::read_equalizer(&kept.beside(places::EQUALIZER_FILE)),
    )
}

fn switches_of(kept: &Kept) -> Vec<bool> {
    [("smartRewind", true), ("skipSilence", false), ("voiceClarity", false), ("skipSponsors", true)]
        .iter()
        .map(|(name, otherwise)| switch_at(&kept.tape_settings, name, *otherwise))
        .collect()
}

/// A backup the desktop wrote, brought into an empty desktop with every song of it in the library,
/// is what was there: the same rows (the pictures pointed at where they are now), the settings
/// that travel, the sound, the tapes' places and switches, the pictures themselves.
#[test]
fn comes_back_into_an_empty_desktop_as_it_went() {
    let fixture = fixture();
    let mut library: Vec<Track> = fixture["library"].as_array().unwrap().iter().map(track).collect();
    // The songs left out of the fixture's library, here after all.
    for (id, name) in [("desktop:6", "six.mp3"), ("desktop:7", "gone.mp3"), ("desktop:8", "eight.mp3"), ("desktop:9", "nine.mp3")] {
        library.push(track(&json!({ "id": id, "filename": name, "folder": "Music/Jukebox/", "title": name, "artist": null, "durationSec": 60 })));
    }
    let there = Desktop::as_the_fixture(&fixture);
    let (file, _) = there.export(&library, 1_800_000_000_000);

    let mut here = Desktop::empty();
    let outcome = here.import(&file, &library);
    assert_eq!(outcome.mode, Mode::Replace);
    let home = artwork_home(&here.artwork());
    // But for one thing, which the phone's backup loses as well: a song set aside and mentioned
    // nowhere else is not described (referencedIds reads track_id and cover_track_id, not the key
    // of set_aside), so nothing finds it again and its row is left out (desktop:9).
    let mut wanted = at_home(&read_tables(&there.database).unwrap(), &home);
    wanted.of_mut("set_aside").retain(|row| row.text("key") != Some("desktop:9"));
    assert_eq!(read_tables(&here.database).unwrap(), wanted);
    assert_eq!(read_settings(&here.database).unwrap(), read_settings(&there.database).unwrap());
    assert_eq!(sound_of(&here.kept), sound_of(&there.kept));
    let places = |kept: &Kept| TapePlaces::open(kept.tape_places.as_ref().unwrap()).all().clone();
    assert_eq!(places(&here.kept), places(&there.kept));
    assert_eq!(switches_of(&here.kept), switches_of(&there.kept));
    for name in fixture["pictures"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        assert_eq!(std::fs::read(here.artwork().join(name)).unwrap(), std::fs::read(there.artwork().join(name)).unwrap(), "{name}");
    }

    // Merged into what it came from, it changes nothing.
    let before = read_tables(&here.database).unwrap();
    assert_eq!(here.import(&file, &library).mode, Mode::Merge);
    assert_eq!(read_tables(&here.database).unwrap(), before);
}

/// The phone's made-up backup (data/backup.json) brought into the desktop, taken out again and
/// read as the phone reads a backup: the same rows and settings as the desktop holds, every song
/// they mention described, those in the library as they are there; and that backup brought into
/// another empty desktop holds the same.
#[test]
fn a_phones_backup_goes_on_from_the_desktop_as_it_came() {
    let phone: Value = serde_json::from_str(include_str!("../../data/backup.json")).unwrap();
    let library: Vec<Track> = phone["library"].as_array().unwrap().iter().map(track).collect();
    let mut first = Desktop::empty();
    let given = first.folder.path().join("from-the-phone.zip");
    archive(&given, &phone["document"].to_string(), &[("abc123.jpg", b"jpeg"), ("mix.jpg", b"jpeg")]);
    first.import(&given, &library);
    let held = read_tables(&first.database).unwrap();
    assert!(!held.of("plays").is_empty() && !held.of("playlists").is_empty());

    let (file, document) = first.export(&library, 1_800_000_000_000);
    let backup = parse_backup(&document.to_string()).unwrap();
    assert_eq!(backup.tables, held);
    assert_eq!(backup.settings, read_settings(&first.database).unwrap());
    let described: HashMap<&str, &super::format::BackupTrack> = backup.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    for id in super::apply::referenced_ids(&held) {
        assert!(described.contains_key(id.as_str()), "{id} is described");
    }
    for song in &library {
        if let Some(said) = described.get(song.id.as_str()) {
            let as_it_is = (Some(song.filename.as_str()), Some(song.folder.as_str()), Some(song.title.as_str()), song.artist.as_deref(), Some(song.duration_sec));
            assert_eq!((said.filename.as_deref(), said.folder.as_deref(), said.title.as_deref(), said.artist.as_deref(), said.duration_sec), as_it_is);
        }
    }

    let mut second = Desktop::empty();
    assert_eq!(second.import(&file, &library).mode, Mode::Replace);
    assert_eq!(read_tables(&second.database).unwrap(), at_home(&held, &artwork_home(&second.artwork())));
    assert_eq!(read_settings(&second.database).unwrap(), read_settings(&first.database).unwrap());
}

/// The phone's own code on what the desktop wrote: scripts/check-backup.mjs reads it with the
/// phone's parseBackup, matchTracks, remapTables and remapPlaces, and what comes of it is what the
/// desktop's port of them makes of it. Wants Node and the Android repository beside this one (or
/// at JUKEBOX_ANDROID).
#[test]
#[ignore = "runs the phone's code in Node"]
fn the_phones_own_import_reads_what_the_desktop_writes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let android = std::env::var_os("JUKEBOX_ANDROID")
        .map(PathBuf::from)
        .into_iter()
        .chain(["../jukebox", "../../../../jukebox"].map(|place| root.join(place)))
        .find(|place| place.join("src/lib/backup/format.ts").is_file())
        .expect("the Android repository");

    let fixture = fixture();
    let phone = &fixture["phone"];
    let library: Vec<Track> = fixture["library"].as_array().unwrap().iter().map(track).collect();
    let from_the_fixture = Desktop::as_the_fixture(&fixture);
    let (_, written) = from_the_fixture.export(&library, fixture["exportedAt"].as_i64().unwrap());

    // And a phone's backup that went through the desktop.
    let made_up: Value = serde_json::from_str(include_str!("../../data/backup.json")).unwrap();
    let made_up_library: Vec<Track> = made_up["library"].as_array().unwrap().iter().map(track).collect();
    let mut through = Desktop::empty();
    let given = through.folder.path().join("from-the-phone.zip");
    archive(&given, &made_up["document"].to_string(), &[]);
    through.import(&given, &made_up_library);
    let (_, passed_on) = through.export(&made_up_library, 1_800_000_000_000);

    for (what, document) in [("the fixture's", &written), ("the phone's passed on", &passed_on)] {
        let folder = tempfile::tempdir().unwrap();
        let (document_file, library_file) = (folder.path().join("document.json"), folder.path().join("library.json"));
        std::fs::write(&document_file, document.to_string()).unwrap();
        std::fs::write(&library_file, phone["library"].to_string()).unwrap();
        let home = phone["home"].as_str().unwrap();
        let ran = std::process::Command::new("node")
            .arg("--no-warnings")
            .arg(root.join("scripts/check-backup.mjs"))
            .args([android.as_os_str(), document_file.as_os_str(), library_file.as_os_str(), std::ffi::OsStr::new(home)])
            .output()
            .expect("node");
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let theirs: Value = serde_json::from_slice(&ran.stdout).unwrap();

        let backup = parse_backup(&document.to_string()).unwrap();
        assert_tables(&backup.tables, &theirs["tables"], &format!("{what}: read"));
        let tracks: Vec<Value> = backup
            .tracks
            .iter()
            .map(|t| json!({ "id": t.id, "filename": t.filename, "folder": t.folder, "title": t.title, "artist": t.artist, "durationSec": t.duration_sec }))
            .collect();
        alike(&Value::Array(tracks), &theirs["tracks"], &format!("{what}: tracks"));
        let settings: serde_json::Map<String, Value> = backup.settings.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        assert_eq!(Value::Object(settings), theirs["settings"], "{what}: settings");
        alike(&document["sound"], &theirs["sound"], &format!("{what}: sound"));

        let local: Vec<LocalTrack> = phone["library"].as_array().unwrap().iter().map(local).collect();
        let to = match_tracks(&backup.tracks, &local);
        let matched: serde_json::Map<String, Value> = to.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        assert_eq!(Value::Object(matched), theirs["matched"], "{what}: matched");
        let remapped = remap_tables(&backup.tables, &to, &backup.tracks, home);
        assert_eq!(remapped.dropped as u64, theirs["dropped"].as_u64().unwrap(), "{what}: dropped");
        assert_tables(&remapped.tables, &theirs["remapped"], &format!("{what}: remapped"));
        let places = backup.tapes.as_ref().map(|tapes| places_json(&remap_places(&tapes.places, &to))).unwrap_or(json!({}));
        assert!(same_numbers(&places, &theirs["tapePlaces"]), "{what}: places");
    }
}

/// Your data and its question speak of what either app keeps, never of a phone
/// (the backup's rows are not the phone's): the phone's words for them as exported, and the
/// desktop's own where the phone's say "this phone" (the hints of Merge and Replace).
#[test]
fn your_datas_words_do_not_speak_of_a_phone() {
    let own: Value = serde_json::from_str(include_str!("../../data/words/desktop.json")).unwrap();
    for (language, phone) in [("en", "phone"), ("tr", "telefon"), ("fr", "téléphone"), ("de", "handy")] {
        let words: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/data/words/{language}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
        let mut said = words["backup"].to_string();
        for key in ["mergeHint", "replaceHint", "backupFile", "refused"] {
            said.push_str(&own[key][language].to_string());
        }
        assert!(!said.to_lowercase().contains(phone), "{language}: {said}");
    }
}
