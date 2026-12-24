//! The details held to the phone's own answers (data/details.json): genres, a lookup's tags put
//! into a list, what the boxes take, what a song is shown as and what Save keeps, the lookups
//! themselves against MusicBrainz and Apple played by a table of made-up answers, and what goes
//! into a file. No network here, but in the one test that asks the catalogues themselves
//! (`--ignored`).

use std::collections::HashMap;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use serde_json::Value;

use super::edit::{self, FileSays, Names};
use super::filetags::{self, FileDetails, FileWrite, Shown};
use super::genres::{Weighted, from_itunes_genre, rank_genres};
use super::itunes::Itunes;
use super::musicbrainz::{Caches, MusicBrainz};
use super::single::{self, FoundGeneral, FoundTags, Source};
use super::store::{self, Row, TagEdit, TagSource};
use super::{Asked, Asking};
use crate::copies::version_words_of;
use crate::credit::without_brackets;
use crate::web::Failure;

fn data() -> Value {
    serde_json::from_str(include_str!("../../data/details.json")).unwrap()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(String::from)
}

fn number(value: &Value) -> Option<i64> {
    value.as_i64()
}

fn weighted(source: &Value) -> Option<Vec<Weighted>> {
    source.as_array().map(|labels| {
        labels.iter().map(|l| Weighted { name: l["name"].as_str().unwrap().into(), count: l["count"].as_f64().unwrap() }).collect()
    })
}

#[test]
fn ranks_genres_as_the_phone_does() {
    let data = data();
    for case in data["ranked"].as_array().unwrap() {
        let sources: Vec<Option<Vec<Weighted>>> = case["sources"].as_array().unwrap().iter().map(weighted).collect();
        let borrowed: Vec<Option<&[Weighted]>> = sources.iter().map(|s| s.as_deref()).collect();
        let phone: Vec<String> = serde_json::from_value(case["genres"].clone()).unwrap();
        assert_eq!(rank_genres(&borrowed), phone, "{}", case["sources"]);
    }
    for case in data["itunesGenres"].as_array().unwrap() {
        let phone: Vec<String> = serde_json::from_value(case["genres"].clone()).unwrap();
        assert_eq!(from_itunes_genre(case["label"].as_str().unwrap()), phone, "{}", case["label"]);
    }
}

fn tag_edits(list: &Value) -> Vec<TagEdit> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|t| TagEdit { tag: t["tag"].as_str().unwrap().into(), source: TagSource::of(t["source"].as_str().unwrap()) })
        .collect()
}

fn found_tags(found: &Value) -> FoundTags {
    FoundTags {
        tags: serde_json::from_value(found["tags"].clone()).unwrap(),
        source: TagSource::of(found["source"].as_str().unwrap()),
    }
}

#[test]
fn puts_a_lookups_tags_in_as_the_phone_does() {
    for case in data()["lookupTags"].as_array().unwrap() {
        let tags = single::with_lookup_tags(&tag_edits(&case["current"]), &found_tags(&case["found"]));
        assert_eq!(tags, tag_edits(&case["tags"]), "{}", case["found"]);
    }
}

#[test]
fn reads_typed_numbers_as_the_phone_does() {
    for case in data()["typed"].as_array().unwrap() {
        let typed = case["text"].as_str().unwrap();
        assert_eq!(single::typed_year(typed, 2026), number(&case["year"]), "year {typed:?}");
        assert_eq!(single::typed_place(typed), number(&case["place"]), "place {typed:?}");
    }
    for case in data()["versions"].as_array().unwrap() {
        let title = case["title"].as_str().unwrap();
        let phone: Vec<String> = serde_json::from_value(case["words"].clone()).unwrap();
        assert_eq!(version_words_of(title), phone, "{title}");
        assert_eq!(without_brackets(title), case["bare"].as_str().unwrap(), "{title}");
    }
}

fn file_of(song: &Value) -> FileSays {
    FileSays {
        title: song["title"].as_str().unwrap().into(),
        artist: text(&song["artist"]),
        album: text(&song["album"]),
        album_artist: text(&song["albumArtist"]),
        track_number: number(&song["trackNumber"]),
    }
}

fn row_of(row: &Value) -> Option<Row> {
    row.as_object()?;
    Some(Row {
        track_id: row["trackId"].as_str().unwrap().into(),
        status: row["status"].as_str().unwrap().into(),
        source: text(&row["source"]),
        title: text(&row["title"]),
        artist: text(&row["artist"]),
        album: text(&row["album"]),
        album_artist: text(&row["albumArtist"]),
        genre: text(&row["genre"]),
        year: number(&row["year"]),
        artwork_url: text(&row["artworkUrl"]),
        track_number: number(&row["trackNumber"]),
        disc_number: number(&row["discNumber"]),
        cover_removed_at: number(&row["coverRemovedAt"]),
        latin_title: text(&row["latinTitle"]),
        latin_artist: text(&row["latinArtist"]),
        native_title: text(&row["nativeTitle"]),
        native_artist: text(&row["nativeArtist"]),
        cover_searched_at: number(&row["coverSearchedAt"]),
    })
}

fn fields_from(fields: &Value) -> edit::Fields {
    ["title", "artist", "albumArtist", "album", "year", "trackNumber", "discNumber"].map(|key| fields[key].as_str().unwrap().to_string())
}

#[test]
fn shows_a_song_as_the_phone_does() {
    for case in data()["shown"].as_array().unwrap() {
        let file = file_of(&case["song"]);
        let row = row_of(&case["row"]);
        let row = row.as_ref();
        let name = &case["song"]["title"];
        assert_eq!(edit::title_shown(&file, row, Names::Latin), case["latin"]["title"].as_str().unwrap(), "{name}");
        assert_eq!(edit::artist_shown(&file, row, Names::Latin), text(&case["latin"]["artist"]), "{name}");
        assert_eq!(edit::album_shown(&file, row), text(&case["latin"]["album"]), "{name}");
        assert_eq!(edit::album_artist_shown(&file, row), text(&case["latin"]["albumArtist"]), "{name}");
        assert_eq!(edit::title_shown(&file, row, Names::Original), case["original"]["title"].as_str().unwrap(), "{name}");
        assert_eq!(edit::artist_shown(&file, row, Names::Original), text(&case["original"]["artist"]), "{name}");
        assert_eq!(edit::fields_of(&file, row), fields_from(&case["fields"]), "{name}");
    }
}

#[test]
fn saves_an_edit_as_the_phone_does() {
    for case in data()["edits"].as_array().unwrap() {
        let file = file_of(&case["song"]);
        let kept = row_of(&case["kept"]);
        let entry = edit::manual_entry(
            "desktop:1",
            &file,
            kept.as_ref(),
            &fields_from(&case["fields"]),
            case["genre"].as_str(),
            2026,
        );
        let phone = &case["entry"];
        let expected = Row {
            track_id: "desktop:1".into(),
            status: "manual".into(),
            source: Some("manual".into()),
            title: text(&phone["title"]),
            artist: text(&phone["artist"]),
            album: text(&phone["album"]),
            album_artist: text(&phone["albumArtist"]),
            genre: text(&phone["genre"]),
            year: number(&phone["year"]),
            artwork_url: text(&phone["artworkUrl"]),
            track_number: number(&phone["trackNumber"]),
            disc_number: number(&phone["discNumber"]),
            cover_removed_at: number(&phone["coverRemovedAt"]),
            ..Row::default()
        };
        assert_eq!(entry, expected, "{}", case["fields"]);
    }
}

/// The catalogues played by the export's table of answers: the first rule whose service, path
/// and words agree answers, as often as it says; else an empty answer.
struct Table {
    rules: Vec<Value>,
    used: Mutex<Vec<u64>>,
    asked: Mutex<HashMap<&'static str, Vec<String>>>,
}

impl Table {
    fn new(rules: &Value) -> Table {
        let rules = rules.as_array().unwrap().clone();
        Table { used: Mutex::new(vec![0; rules.len()]), rules, asked: Mutex::default() }
    }

    fn answer(&self, url: &str) -> Result<Value, Failure> {
        let service = if url.contains("musicbrainz.org") { "musicbrainz" } else { "itunes" };
        self.asked.lock().unwrap().entry(service).or_default().push(url.to_string());
        let address = url::Url::parse(url).unwrap();
        let read = percent_decoded(url);
        let mut used = self.used.lock().unwrap();
        let at = self.rules.iter().enumerate().position(|(index, rule)| {
            rule["service"] == service
                && rule["path"].as_str().is_none_or(|path| address.path().ends_with(&format!("/ws/2{path}")))
                && rule["has"].as_str().is_none_or(|has| read.contains(has))
                && rule["times"].as_u64().is_none_or(|times| used[index] < times)
        });
        let Some(at) = at else {
            return Ok(if service == "musicbrainz" { serde_json::json!({}) } else { serde_json::json!({ "results": [] }) });
        };
        used[at] += 1;
        let rule = &self.rules[at];
        if rule["fail"] == "network" {
            return Err(Failure::Unreachable);
        }
        match rule["status"].as_u64() {
            Some(status) if status >= 400 => Err(Failure::Refused(status as u16)),
            _ => Ok(rule["body"].clone()),
        }
    }

    fn asked(&self, service: &str) -> Vec<String> {
        self.asked.lock().unwrap().get(service).cloned().unwrap_or_default()
    }
}

/// An address read back as JavaScript's decodeURIComponent reads it.
fn percent_decoded(url: &str) -> String {
    let bytes = url.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn asked_of(track: &Value) -> Asked {
    Asked {
        title: track["title"].as_str().unwrap().into(),
        artist: text(&track["artist"]),
        album: text(&track["album"]),
        duration_sec: track["durationSec"].as_f64().unwrap_or(0.),
    }
}

fn found_general(found: &Value) -> Option<FoundGeneral> {
    found.as_object()?;
    Some(FoundGeneral {
        sources: found["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| if s == "itunes" { Source::Apple } else { Source::MusicBrainz })
            .collect(),
        title: text(&found["title"]),
        artist: text(&found["artist"]),
        album: text(&found["album"]),
        album_artist: text(&found["albumArtist"]),
        year: number(&found["year"]),
        track_number: number(&found["trackNumber"]),
        disc_number: number(&found["discNumber"]),
        artwork_url: text(&found["artworkUrl"]),
        credit: None,
        // The desktop's own (the Cover Art Archive's record): not in the phone's answers.
        release_group: None,
    })
}

fn by_service(asked: &Value, service: &str) -> Vec<String> {
    asked.as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).filter(|u| u.contains(service)).collect()
}

/// The phone's own lookups of made-up songs' names against the same table: what each catalogue
/// was asked, in order, what was told early and what came of it.
#[test]
fn looks_names_up_as_the_phone_does() {
    for case in data()["general"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let table = Table::new(&case["rules"]);
        let ask = |url: &str| table.answer(url);
        let wait = |_: Duration| Ok(());
        let caches = Mutex::new(Caches::default());
        let brainz = MusicBrainz { asking: Asking { ask: &ask, wait: &wait }, caches: &caches };
        let apple = Itunes { asking: Asking { ask: &ask, wait: &wait } };
        let asked = asked_of(&case["track"]);
        // Apple's answer first and MusicBrainz's after it, as the export had them: after it was
        // told, where there is something to tell, or MusicBrainz could be done before that.
        let (done, after_apple) = mpsc::channel::<()>();
        let first = Mutex::new(None);
        let (named, asking) = (&brainz, &asked);
        let outcome = single::look_up_general(
            move || {
                let _ = after_apple.recv();
                let (brainz, asked) = (named, asking);
                brainz.lookup_track_named(&asked)
            },
            || {
                let answer = apple.lookup_track(&asked);
                if !matches!(answer, Ok(Some(_))) {
                    let _ = done.send(());
                }
                answer
            },
            &|early| {
                *first.lock().unwrap() = Some(early);
                let _ = done.send(());
            },
        );
        assert_eq!(table.asked("musicbrainz"), by_service(&case["asked"], "musicbrainz"), "{name}: MusicBrainz asked");
        assert_eq!(table.asked("itunes"), by_service(&case["asked"], "itunes"), "{name}: Apple asked");
        assert_eq!(first.into_inner().unwrap(), found_general(&case["first"]), "{name}: told early");
        match &case["failed"] {
            Value::Object(_) => assert!(outcome.is_err(), "{name}: failed"),
            _ => assert_eq!(outcome, Ok(found_general(&case["found"])), "{name}"),
        }
    }
}

#[test]
fn looks_tags_up_as_the_phone_does() {
    for case in data()["tags"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let table = Table::new(&case["rules"]);
        let ask = |url: &str| table.answer(url);
        let wait = |_: Duration| Ok(());
        let caches = Mutex::new(Caches::default());
        let brainz = MusicBrainz { asking: Asking { ask: &ask, wait: &wait }, caches: &caches };
        let apple = Itunes { asking: Asking { ask: &ask, wait: &wait } };
        let asked = asked_of(&case["track"]);
        let outcome = single::look_up_tags(|| brainz.lookup_track(&asked), || apple.lookup_track(&asked));
        let mut all = table.asked("musicbrainz");
        all.extend(table.asked("itunes"));
        let phone: Vec<String> = serde_json::from_value(case["asked"].clone()).unwrap();
        assert_eq!(all, phone, "{name}: asked");
        match &case["failed"] {
            Value::Object(_) => assert!(outcome.is_err(), "{name}: failed"),
            _ => assert_eq!(outcome, Ok(case["found"].as_object().map(|_| found_tags(&case["found"]))), "{name}"),
        }
    }
}

#[test]
fn plans_what_goes_into_a_file_as_the_phone_does() {
    let data = data();
    for case in data["details"].as_array().unwrap() {
        let song = &case["song"];
        let shown = Shown {
            title: song["title"].as_str().unwrap().into(),
            artist: text(&song["artist"]),
            album: text(&song["album"]),
            album_artist: text(&song["albumArtist"]),
            tags: serde_json::from_value(song["tags"].clone()).unwrap(),
            year: song["year"].as_f64(),
            track_number: song["trackNumber"].as_f64(),
            disc_number: song["discNumber"].as_f64(),
        };
        let phone = &case["details"];
        let expected = FileDetails {
            title: text(&phone["title"]),
            artist: text(&phone["artist"]),
            album: text(&phone["album"]),
            album_artist: text(&phone["albumArtist"]),
            genre: text(&phone["genre"]),
            year: number(&phone["year"]),
            track: number(&phone["track"]),
            disc: number(&phone["disc"]),
            cover: text(&phone["cover"]),
        };
        assert_eq!(filetags::details_for(&shown, case["cover"].as_str()), expected, "{song}");
    }
    for case in data["writable"].as_array().unwrap() {
        assert_eq!(filetags::writable(case["filename"].as_str()), case["writable"].as_bool().unwrap(), "{}", case["filename"]);
    }
    for case in data["lines"].as_array().unwrap() {
        let result = &case["result"];
        let changed: Vec<&'static str> = result["changed"]
            .as_array()
            .map(|names| names.iter().map(|n| &*Box::leak(n.as_str().unwrap().to_string().into_boxed_str())).collect())
            .unwrap_or_default();
        let ours = match result["status"].as_str().unwrap() {
            "written" => FileWrite::Written(changed),
            "unchanged" => FileWrite::Unchanged,
            "skipped" if result["why"] == "playing" => FileWrite::SkippedPlaying,
            "skipped" => FileWrite::SkippedFormat,
            _ => FileWrite::Failed(result["reason"].as_str().unwrap().into()),
        };
        assert_eq!(filetags::line_for(&ours), case["line"].as_str().unwrap());
    }
}

/// Save and the tags written into a database made as the phone makes it, read back.
#[test]
fn keeps_details_as_the_phone_keeps_them() {
    let database = rusqlite::Connection::open_in_memory().unwrap();
    crate::db::migrate(&database).unwrap();
    let looked = Row { track_id: "desktop:1".into(), status: "matched".into(), source: Some("itunes".into()), title: Some("A".into()), ..Row::default() };
    assert!(store::save(&database, &looked, 1).unwrap());
    let mine = Row { status: "manual".into(), source: Some("manual".into()), title: Some("Mine".into()), ..looked.clone() };
    assert!(store::save(&database, &mine, 2).unwrap());
    // A lookup never writes over an edit.
    assert!(!store::save(&database, &looked, 3).unwrap());
    assert_eq!(store::read(&database, "desktop:1").unwrap().unwrap().title.as_deref(), Some("Mine"));

    let tags = [("Rock", TagSource::Manual), ("rock", TagSource::MusicBrainz), ("  ", TagSource::Manual), ("İndie", TagSource::Itunes)]
        .map(|(tag, source)| TagEdit { tag: tag.into(), source });
    store::save_tags(&database, "desktop:1", &tags).unwrap();
    let kept = store::tags(&database, "desktop:1").unwrap();
    assert_eq!(kept.iter().map(|t| t.tag.as_str()).collect::<Vec<_>>(), ["rock", "indie"]);
    store::save_genre(&database, "desktop:1", Some("rock"), 4).unwrap();
    assert_eq!(store::read(&database, "desktop:1").unwrap().unwrap().genre.as_deref(), Some("rock"));
    // A song with no row is given one of somebody's own, holding the genre alone.
    store::save_genre(&database, "desktop:2", Some("jazz"), 5).unwrap();
    let made = store::read(&database, "desktop:2").unwrap().unwrap();
    assert_eq!((made.status.as_str(), made.genre.as_deref(), made.title), ("manual", Some("jazz"), None));
    store::forget(&database, "desktop:1").unwrap();
    assert!(store::read(&database, "desktop:1").unwrap().is_none());
}

/// MusicBrainz and Apple themselves, once each, for a song they are sure to have: over the
/// network, at their pace, so only with `--ignored`.
#[test]
#[ignore]
fn asks_the_catalogues_themselves() {
    let pace = crate::web::Pacer::new(Duration::from_millis(1_400));
    let ask = |url: &str| {
        pace.turn(&|| false)?;
        crate::web::get_json(url)
    };
    let wait = |how_long: Duration| crate::web::wait(how_long, &|| false);
    let caches = Mutex::new(Caches::default());
    let brainz = MusicBrainz { asking: Asking { ask: &ask, wait: &wait }, caches: &caches };
    let apple = Itunes { asking: Asking { ask: &ask, wait: &wait } };
    let asked = Asked { title: "Bohemian Rhapsody".into(), artist: Some("Queen".into()), album: None, duration_sec: 354. };
    let found = single::look_up_general(|| brainz.lookup_track_named(&asked), || apple.lookup_track(&asked), &|_| {}).unwrap().unwrap();
    assert_eq!(found.sources, [Source::MusicBrainz, Source::Apple]);
    // The earliest of the five recordings the search returns, as the phone takes it: not always
    // the first release (1975), which may not be among them.
    assert!(found.year.is_some_and(|year| year >= 1975));
    assert_eq!(found.title.as_deref(), Some("Bohemian Rhapsody"));
    assert!(found.album.is_some() && found.artwork_url.is_some(), "Apple's record and cover");
}

fn shared_field(key: &str) -> edit::SharedField {
    edit::SHARED_FIELDS.into_iter().find(|field| field.key() == key).unwrap()
}

#[test]
fn edits_several_songs_as_the_phone_does() {
    let shared = &data()["shared"];
    let order: Vec<&str> = shared["fields"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert_eq!(order, edit::SHARED_FIELDS.map(edit::SharedField::key));
    for field in edit::SHARED_FIELDS {
        assert_eq!(field.clears_to_own(), shared["clears"][field.key()] == "own", "{}", field.key());
    }
    for run in shared["runs"].as_array().unwrap() {
        let name = &run["name"];
        let songs: Vec<(String, FileSays, Option<Row>)> = run["songs"]
            .as_array()
            .unwrap()
            .iter()
            .zip(run["rows"].as_array().unwrap())
            .map(|(song, row)| (song["id"].as_str().unwrap().to_string(), file_of(song), row_of(row)))
            .collect();
        let pairs: Vec<(FileSays, Option<Row>)> = songs.iter().map(|(_, file, row)| (file.clone(), row.clone())).collect();
        let said = edit::shared_fields(&pairs);
        for (at, field) in edit::SHARED_FIELDS.into_iter().enumerate() {
            assert_eq!(said[at], text(&run["shared"][field.key()]), "{name} {}", field.key());
            let faint = edit::shared_placeholder(said[at].as_deref(), "{keepEach}", "{empty}");
            assert_eq!(faint, run["placeholders"][field.key()].as_str().unwrap(), "{name} {}", field.key());
        }
        for case in run["edits"].as_array().unwrap() {
            let edit_of = &case["edit"];
            let edit = edit::SharedEdit {
                typed: edit::SHARED_FIELDS.map(|field| edit_of[field.key()].as_str().unwrap_or("").to_string()),
                cleared: edit_of["cleared"].as_array().map(|c| c.iter().map(|f| shared_field(f.as_str().unwrap())).collect()).unwrap_or_default(),
            };
            let set: Vec<&str> = case["set"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
            assert_eq!(edit.fields_set().into_iter().map(edit::SharedField::key).collect::<Vec<_>>(), set, "{name} {edit_of}");
            for ((id, file, kept), phone) in songs.iter().zip(case["entries"].as_array().unwrap()) {
                let genre = (id == "desktop:1").then_some("rock");
                let entry = edit::shared_edit_entry(id, file, kept.as_ref(), &edit, genre, 2026);
                let expected = phone.as_object().map(|_| Row {
                    track_id: id.clone(),
                    status: "manual".into(),
                    source: Some("manual".into()),
                    title: text(&phone["title"]),
                    artist: text(&phone["artist"]),
                    album: text(&phone["album"]),
                    album_artist: text(&phone["albumArtist"]),
                    genre: text(&phone["genre"]),
                    year: number(&phone["year"]),
                    artwork_url: text(&phone["artworkUrl"]),
                    track_number: number(&phone["trackNumber"]),
                    disc_number: number(&phone["discNumber"]),
                    cover_removed_at: number(&phone["coverRemovedAt"]),
                    ..Row::default()
                });
                assert_eq!(entry, expected, "{name} {id} {edit_of}");
            }
        }
    }
}

/// A run of files said as the phone's English says it (details.write.summary): only what happened,
/// in its order, and the line for nothing.
#[test]
fn says_a_run_of_files_as_the_phone_does() {
    let run = [
        FileWrite::Written(vec!["title"]),
        FileWrite::SkippedPlaying,
        FileWrite::Unchanged,
        FileWrite::Written(vec![]),
        FileWrite::SkippedFormat,
    ];
    assert_eq!(filetags::summarise(&run), "Wrote 2 files. 1 file already matched. Skipped 2 files.");
    assert_eq!(filetags::summarise(&[FileWrite::Failed("full".into())]), "1 file failed.");
    assert_eq!(filetags::summarise(&[]), "Nothing to write.");
}

/// The library is shown as its corrections say, as the phone shows its own (the
/// rest of a record corrected on the phone stood outside its record here): a song whose file
/// names no record shown on the one its correction names, its number and year with it; one with
/// none as its file says; and what the file said kept for whatever weighs a correction against it.
#[test]
fn the_library_is_shown_as_its_corrections_say() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    let corrected = Row {
        track_id: "t:found".into(),
        status: "manual".into(),
        source: Some("manual".into()),
        title: Some("Songclave".into()),
        artist: Some("Christopher Larkin".into()),
        album: Some("Hollow Knight: Silksong (Original Soundtrack)".into()),
        album_artist: Some("Christopher Larkin".into()),
        track_number: Some(31),
        year: Some(2025),
        ..Row::default()
    };
    store::save(&db, &corrected, 1).unwrap();
    let song = |id: &str, album: Option<&str>| crate::library::Track {
        id: id.into(),
        title: "Songclave".into(),
        artist: Some("Christopher Larkin".into()),
        album: album.map(str::to_string),
        ..crate::library::Track::default()
    };
    let shown = super::library_shown(vec![song("t:found", None), song("t:plain", Some("Own Record"))], &db);
    assert_eq!(shown[0].album.as_deref(), Some("Hollow Knight: Silksong (Original Soundtrack)"));
    assert_eq!(shown[0].album_artist.as_deref(), Some("Christopher Larkin"));
    assert_eq!((shown[0].track, shown[0].year), (Some(31), Some(2025)));
    assert_eq!(shown[1].album.as_deref(), Some("Own Record"), "no correction, the file's word");
    assert_eq!(super::file_says(&shown[0]).album, None, "the file's own word kept");
}

