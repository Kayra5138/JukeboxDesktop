//! The artists' photographs held to the phone's own (data/artist-photos.json, from
//! scripts/export-phone.mjs): its chain run on a table of made-up answers, what it asked and what
//! it found; the credit each card owes, in every language; what a few letters find to hide. No
//! request goes out: every answer is the table's.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

use super::hide::{Found, Song, hide_matches};
use super::more::{Listener, NewFaces, Picture, Stuck};
use super::photos::{self, Finding, Photo};
use super::report::{Body, Card, RankedEntry};
use crate::details::Asking;
use crate::details::artist_photo::{self, Source};
use crate::details::musicbrainz::{Caches, MusicBrainz};
use crate::web::Failure;

fn data() -> Value {
    serde_json::from_str(include_str!("../../data/artist-photos.json")).expect("data/artist-photos.json reads")
}

/// The scene's answer for [url]: an answer, or the status it was refused with.
fn answer(said: &Value) -> Result<Value, Failure> {
    match said.as_u64() {
        Some(status) => Err(Failure::Refused(status as u16)),
        None => Ok(if said.is_null() { serde_json::json!({}) } else { said.clone() }),
    }
}

#[test]
fn looks_a_photograph_up_as_the_phone_does() {
    for scene in data()["lookups"].as_array().unwrap() {
        let name = scene["name"].as_str().unwrap();
        let asked = Mutex::new(Vec::<String>::new());
        let ask = |url: &str| {
            asked.lock().unwrap().push(url.to_string());
            if url.contains("/ws/2/artist/?") { answer(&scene["search"]) } else { answer(&scene["relations"]) }
        };
        let commons = |url: &str| {
            asked.lock().unwrap().push(url.to_string());
            answer(&scene["commons"])
        };
        let wait = |_: Duration| Ok(());
        let caches = Mutex::new(Caches::default());
        let brainz = MusicBrainz { asking: Asking { ask: &ask, wait: &wait }, caches: &caches };
        let found = artist_photo::lookup(name, &brainz, &commons);
        let phone: Vec<String> = scene["asked"].as_array().unwrap().iter().map(|url| url.as_str().unwrap().to_string()).collect();
        assert_eq!(*asked.lock().unwrap(), phone, "{name}: what was asked");
        match scene["refused"].as_u64() {
            Some(status) => assert_eq!(found, Err(Failure::Refused(status as u16)), "{name}"),
            None => {
                let ours = found.unwrap_or_else(|_| panic!("{name} failed"));
                let theirs = scene["found"].as_object().map(|found| Source {
                    url: found["url"].as_str().unwrap().into(),
                    credit: found["credit"].as_str().map(str::to_string),
                    licence: found["licence"].as_str().unwrap().into(),
                });
                assert_eq!(ours, theirs, "{name}");
            }
        }
    }
}

#[test]
fn reads_commons_as_the_phone_does() {
    let pure = &data()["pure"];
    for case in pure["strip"].as_array().unwrap() {
        assert_eq!(artist_photo::strip_markup(case[0].as_str().unwrap()), case[1].as_str().unwrap());
    }
    for case in pure["queries"].as_array().unwrap() {
        assert_eq!(artist_photo::commons_query(case[0].as_str().unwrap()), case[1].as_str().unwrap());
    }
}

/// The phone's made-up cards (only what decides their credit) as the desktop's.
fn card_of(value: &Value) -> Card {
    let names = |list: &Value| -> Vec<String> { list.as_array().unwrap().iter().map(|entry| entry["key"].as_str().unwrap().to_string()).collect() };
    let body = match value["kind"].as_str().unwrap() {
        "ranking" => Body::Ranking {
            of: if value["of"] == "artists" { "artists" } else { "tracks" },
            heading: String::new(),
            lead: String::new(),
            entries: names(&value["entries"])
                .into_iter()
                .map(|key| RankedEntry { label: key.clone(), key, detail: None, plays: 1, seconds: 60.0, share: 1.0, sample: None })
                .collect(),
            total: 0.0,
        },
        "closing" => Body::Closing {
            title: String::new(),
            seconds: 0.0,
            track: None,
            artist: value["artist"].as_str().map(str::to_string),
            track_seconds: 0.0,
            artist_seconds: 0.0,
            sample: None,
            artist_sample: None,
        },
        "newFaces" => Body::NewFaces {
            heading: String::new(),
            faces: NewFaces { count: 1, stuck: Some(Stuck { name: value["stuck"]["name"].as_str().unwrap().into(), seconds: 0.0, sample: None }) },
        },
        "listener" => Body::Listener {
            heading: String::new(),
            listener: Listener {
                kind: "explorer",
                chips: Vec::new(),
                pictures: value["pictures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|picture| Picture { sample: None, name: picture["name"].as_str().map(str::to_string) })
                    .collect(),
                times: None,
            },
        },
        _ => Body::Clock { heading: String::new(), lead: String::new(), hours: Vec::new(), peak: None, daily: None, total: 0.0 },
    };
    Card { tint: None, body }
}

#[test]
fn owes_each_card_the_credit_the_phone_owes() {
    let data = data();
    let photos: HashMap<String, Photo> = data["photos"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, photo)| {
            let photo = Photo {
                path: "/p.jpg".into(),
                credit: photo["credit"].as_str().map(str::to_string),
                licence: photo["licence"].as_str().unwrap().into(),
            };
            (name.clone(), photo)
        })
        .collect();
    let cards: Vec<Card> = data["cards"].as_array().unwrap().iter().map(card_of).collect();
    for (language, said) in data["credits"].as_object().unwrap() {
        let place = crate::words::place_of(language).unwrap_or_else(|| panic!("{language} is a language"));
        let words: std::sync::Arc<super::words::Words> = crate::words::part_in(place, "recap");
        for (card, phone) in cards.iter().zip(said.as_array().unwrap()) {
            assert_eq!(photos::credits_on(card, &photos, &words).as_deref(), phone.as_str(), "{language}: {}", card.kind());
        }
    }
}

#[test]
fn finds_what_to_hide_as_the_phone_does() {
    let data = data();
    let tracks: Vec<Song> = data["hide"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| Song { id: track["id"].as_str().unwrap(), title: track["title"].as_str().unwrap(), artist: track["artist"].as_str() })
        .collect();
    let strings = |list: &Value| -> Vec<String> { list.as_array().unwrap().iter().map(|one| one.as_str().unwrap().to_string()).collect() };
    for case in data["hide"]["cases"].as_array().unwrap() {
        let query = case["query"].as_str().unwrap();
        let found = hide_matches(query, &tracks, &strings(&case["hidden"]["songs"]), &strings(&case["hidden"]["artists"]));
        let phone: Vec<Found> = case["found"]
            .as_array()
            .unwrap()
            .iter()
            .map(|found| match found["kind"].as_str().unwrap() {
                "artist" => Found::Artist { name: found["name"].as_str().unwrap().into() },
                _ => Found::Song {
                    id: found["id"].as_str().unwrap().into(),
                    title: found["title"].as_str().unwrap().into(),
                    artist: found["artist"].as_str().map(str::to_string),
                },
            })
            .collect();
        assert_eq!(found, phone, "{query:?} with {}", case["hidden"]);
    }
}

/// The phone's three answers about an artist, kept in the shared table: a photograph, none, and
/// not asked about; asked of the network only for the last, a refusal kept, nobody answering not.
#[test]
fn keeps_what_was_found_as_the_phone_keeps_it() {
    let folder = tempfile::tempdir().unwrap();
    let db = crate::db::open(&folder.path().join("jukebox.db")).unwrap();
    let picture = folder.path().join("kept.jpg");
    std::fs::write(&picture, b"a picture").unwrap();
    photos::forget_found();
    let asked = Mutex::new(Vec::<String>::new());
    let lookup = |name: &str| -> Result<Option<Source>, Failure> {
        asked.lock().unwrap().push(name.to_string());
        match name {
            "Found Artist" => Ok(Some(Source { url: "https://upload.wikimedia.org/x.jpg".into(), credit: Some("Jane".into()), licence: "CC BY 4.0".into() })),
            "Refused Artist" => Err(Failure::Refused(404)),
            "Throttled Artist" => Err(Failure::Refused(429)),
            "Offline Artist" => Err(Failure::Unreachable),
            _ => Ok(None),
        }
    };
    let keep = |_: &str| Ok(picture.clone());
    let finding = Finding { lookup: &lookup, keep: &keep, now_ms: 1 };
    let found = photos::photo_for(&db, "Found Artist", Some(&finding)).expect("a photograph");
    assert_eq!((found.path.as_path(), found.credit.as_deref(), found.licence.as_str()), (picture.as_path(), Some("Jane"), "CC BY 4.0"));
    for name in ["Nobody Artist", "Refused Artist", "Throttled Artist", "Offline Artist"] {
        assert_eq!(photos::photo_for(&db, name, Some(&finding)), None, "{name}");
    }
    // Read afresh, as the next run reads them: by the folded name, however it is spelt.
    photos::forget_found();
    assert_eq!(photos::read(&db, "found artist").and_then(|photo| photo.map(|photo| photo.path)), Some(picture.clone()));
    assert_eq!(photos::read(&db, "Nobody Artist"), Some(None));
    assert_eq!(photos::read(&db, "Refused Artist"), Some(None));
    assert_eq!(photos::read(&db, "Throttled Artist"), None, "a throttle is not an answer");
    assert_eq!(photos::read(&db, "Offline Artist"), None, "offline is not an answer");
    // Nothing kept is asked again; what was not, is; and without leave to ask, nothing is.
    asked.lock().unwrap().clear();
    for name in ["Found Artist", "Nobody Artist", "Refused Artist", "Offline Artist"] {
        photos::photo_for(&db, name, Some(&finding));
    }
    assert_eq!(*asked.lock().unwrap(), ["Offline Artist"]);
    photos::forget_found();
    assert_eq!(photos::photo_for(&db, "Offline Artist", None), None);
    // A photograph whose copy has gone is one not asked about.
    std::fs::remove_file(&picture).unwrap();
    assert_eq!(photos::read(&db, "Found Artist"), None);
    photos::forget_found();
}

/// A photograph is made from as many pixels as a card written out draws it at, its shorter side
/// (cut to a round, its middle square) and no more; a smaller one as it is.
#[test]
fn a_photograph_is_made_from_enough_pixels() {
    let folder = tempfile::tempdir().unwrap();
    let wide = folder.path().join("wide.png");
    image::RgbImage::from_pixel(1000, 600, image::Rgb([10, 200, 30])).save(&wide).unwrap();
    let small = folder.path().join("small.png");
    image::RgbImage::from_pixel(200, 300, image::Rgb([10, 200, 30])).save(&small).unwrap();
    let card = card_of(&serde_json::json!({ "kind": "ranking", "of": "artists", "entries": [{ "key": "A" }, { "key": "B" }] }));
    let widths = super::pictures::photo_widths(std::slice::from_ref(&card));
    // A podium's first step, 132 units, written out at three pixels a unit.
    assert_eq!(widths.get("A"), Some(&396));
    let made = super::pictures::photo_image(&wide, 396).unwrap();
    assert_eq!((made.width(), made.height()), (660, 396));
    let kept = super::pictures::photo_image(&small, 396).unwrap();
    assert_eq!((kept.width(), kept.height()), (200, 300));
}

/// A row about an artist is drawn by their photograph where there is one, by the cover of their
/// song where there is not (pictureFor).
#[test]
fn an_artist_is_drawn_by_a_photograph_rather_than_a_cover() {
    let folder = tempfile::tempdir().unwrap();
    let db = crate::db::open(&folder.path().join("jukebox.db")).unwrap();
    let look = super::read::choices(&db, "#3366cc").look;
    let entry = |key: &str| RankedEntry { key: key.into(), label: key.into(), detail: None, plays: 3, seconds: 600.0, share: 1.0, sample: Some(format!("{key}-song")) };
    let card = Card {
        tint: None,
        body: Body::Ranking { of: "artists", heading: "Top".into(), lead: String::new(), entries: vec![entry("A"), entry("B"), entry("C")], total: 0.0 },
    };
    let solid = |rgb: [u8; 3]| {
        let mut written = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(64, 64, image::Rgb(rgb)).write_to(&mut written, image::ImageFormat::Png).unwrap();
        skia_safe::Image::from_encoded(skia_safe::Data::new_copy(written.get_ref())).unwrap()
    };
    let (green, blue) = ([0, 255, 0], [0, 0, 255]);
    let count = |pixels: &[u8], rgb: [u8; 3]| pixels.chunks(4).filter(|px| px[..3].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) < 12)).count();
    let mut assets = super::draw::Assets::default();
    for key in ["A-song", "B-song", "C-song"] {
        assets.covers.insert(key.into(), solid(blue));
    }
    let covers = super::draw::picture(&card, &look, "2026", &[], &assets, 360, 640, true).unwrap();
    assert!(count(&covers, blue) > 500 && count(&covers, green) == 0, "the covers, where there are no photographs");
    assets.photos.insert("A".into(), solid(green));
    let photographed = super::draw::picture(&card, &look, "2026", &[], &assets, 360, 640, true).unwrap();
    assert!(count(&photographed, green) > 500, "the first is drawn by the photograph");
    assert!(count(&photographed, blue) > 200, "the others by their covers still");
}
