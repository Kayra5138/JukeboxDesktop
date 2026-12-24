//! The recap held to the phone's own: its cards made by its buildReport from made-up listens,
//! the later cards by recapMoreOf, the tapes' by tapesRecapOf, the stripes, the colours and the
//! rule that keeps the writing readable (data/recap.json, from scripts/export-phone.mjs), in
//! Berlin's zone as the phone's were worked out in.

use std::collections::HashMap;

use serde_json::Value;

use super::colour;
use super::ground::{listening_stripes, stripe_colours, stripe_of};
use super::more::{self, CreditFirst, HeardPlay, Measures, MoreInput, Record};
use super::palette;
use super::read::entry_of;
use super::report::{self, Colours, Hidden, Input, Look, Size};
use super::tapes::{self, Group, Place};
use crate::credit::Verdicts;
use crate::stats::artists::RankBy;
use crate::stats::clock::Calendar;
use crate::stats::history::Summary;
use crate::stats::period::{Listen, PeriodId, Range, Which};

fn data() -> Value {
    serde_json::from_str(include_str!("../../data/recap.json")).expect("data/recap.json reads")
}

fn berlin() -> Calendar<chrono_tz::Tz> {
    Calendar::new(chrono_tz::Europe::Berlin)
}

/// Whether two JSON values say the same: numbers to a part in a billion, a key left out the same
/// as one that is null.
fn same(ours: &Value, phone: &Value, at: &str) -> Result<(), String> {
    match (ours, phone) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0) { Ok(()) } else { Err(format!("{at}: {a} against the phone's {b}")) }
        }
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys()) {
                let null = Value::Null;
                same(a.get(key).unwrap_or(&null), b.get(key).unwrap_or(&null), &format!("{at}.{key}"))?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Err(format!("{at}: {} against the phone's {}\nours: {ours}\nphone's: {phone}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().try_for_each(|(i, (a, b))| same(a, b, &format!("{at}[{i}]")))
        }
        (a, b) if a == b => Ok(()),
        (a, b) => Err(format!("{at}: {a} against the phone's {b}")),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map(|list| list.iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default()
}

fn summary(value: &Value) -> Summary {
    Summary {
        play_count: value["playCount"].as_i64().unwrap(),
        total_seconds: value["totalSeconds"].as_f64().unwrap(),
        distinct_tracks: value["distinctTracks"].as_i64().unwrap(),
        distinct_artists: value["distinctArtists"].as_i64().unwrap(),
        completed_count: value["completedCount"].as_i64().unwrap(),
    }
}

fn look(value: &Value) -> Look {
    Look {
        hours: value["time"] == "hours",
        plays: value["plays"].as_bool().unwrap(),
        minutes: value["minutes"].as_bool().unwrap(),
        rows: value["rows"].as_u64().unwrap() as usize,
        wall: value["wall"].as_f64().unwrap(),
        name: value["name"].as_bool().unwrap(),
        date: value["date"].as_bool().unwrap(),
        home: value["home"].as_bool().unwrap(),
        colours: Colours::Cover,
        accent: value["accent"].as_str().unwrap().into(),
        backdrop: "gradient",
        size: Size::Story,
        totals: value["totals"].as_bool().unwrap(),
        compare: value["compare"].as_bool().unwrap(),
        daily: value["daily"].as_bool().unwrap(),
    }
}

fn hidden(value: &Value) -> Hidden {
    Hidden { tracks: strings(&value["tracks"]), artists: strings(&value["artists"]) }
}

/// The phone's tapes recap, made again here from its groups.
fn tapes_of(data: &Value) -> super::tapes::TapesRecap {
    let block = &data["tapes"];
    let groups: Vec<Group> = block["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| Group {
            key: group["key"].as_str().unwrap(),
            show: group["kind"] == "show",
            name: group["name"].as_str().unwrap(),
            by: group["by"].as_str(),
            image: group["image"].as_str(),
            parts: group["parts"].as_array().unwrap().iter().map(|part| part["id"].as_str().unwrap()).collect(),
        })
        .collect();
    let heard: HashMap<String, f64> =
        block["heard"].as_array().unwrap().iter().map(|pair| (pair[0].as_str().unwrap().into(), pair[1]["seconds"].as_f64().unwrap())).collect();
    let place_of = |id: &str| {
        let place = &block["places"][id];
        place.is_object().then(|| Place {
            position_sec: place["positionSec"].as_f64().unwrap(),
            duration_sec: place["durationSec"].as_f64().unwrap(),
            finished: place["finished"].as_bool().unwrap(),
        })
    };
    tapes::tapes_recap_of(&groups, &heard, &place_of).unwrap()
}

#[test]
fn sums_the_tapes_as_the_phone_does() {
    let data = data();
    let ours = serde_json::to_value(tapes_of(&data)).unwrap();
    same(&ours, &data["tapes"]["read"], "tapes").unwrap();
}

/// Every card of every scene: the later cards first (recapMoreOf), then the whole report in
/// English and in Japanese (buildReport).
#[test]
fn makes_the_cards_the_phone_makes() {
    let data = data();
    let calendar = berlin();
    let library = &data["library"];
    let now = |id: &str| {
        let track = &library[id];
        track.is_object().then(|| (track["title"].as_str().unwrap().to_string(), track["artist"].as_str().map(str::to_string)))
    };
    let album_of = |id: &str| {
        let track = &library[id];
        let album = track["album"].as_str()?;
        let artist = track["albumArtist"].as_str().or(track["artist"].as_str());
        Some(Record {
            key: format!("{}\u{1}{}", artist.unwrap_or("").to_lowercase(), album.to_lowercase()),
            name: album.into(),
            artist: artist.map(str::to_string),
        })
    };
    let verdicts = Verdicts::default();
    let tapes_read = tapes_of(&data);
    for (at, scene) in data["scenes"].as_array().unwrap().iter().enumerate() {
        let input = &scene["input"];
        let period = PeriodId::named(input["period"].as_str().unwrap()).unwrap();
        let which = Which::named(input["which"].as_str().unwrap()).unwrap();
        let what = format!("scene {at} ({period:?} {which:?})");
        let range = Range { since: scene["range"]["since"].as_i64().unwrap(), until: scene["range"]["until"].as_i64().unwrap() };
        let heard: Vec<HeardPlay> = serde_json::from_value(scene["heard"].clone()).unwrap();
        let firsts: Vec<CreditFirst> = serde_json::from_value(scene["firsts"].clone()).unwrap();
        let hidden = if input["hidden"].is_object() { hidden(&input["hidden"]) } else { Hidden::default() };
        let more = more::recap_more_of(
            &calendar,
            &MoreInput {
                plays: &heard,
                firsts: &firsts,
                range,
                at: input["at"].as_i64().unwrap(),
                period,
                verdicts: &verdicts,
                album_of: &album_of,
                now: &now,
                hidden: &hidden,
            },
        );
        same(&serde_json::to_value(&more).unwrap(), &input["more"], &format!("{what} more")).unwrap();

        let listens: Vec<Listen> = input["listens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Listen { at: l["at"].as_i64().unwrap(), seconds: l["seconds"].as_f64().unwrap(), completed: l["completed"].as_i64().unwrap() })
            .collect();
        let entries = |key: &str| input[key].as_array().unwrap().iter().map(entry_of).collect::<Vec<_>>();
        let (tracks, artists, genres) = (entries("tracks"), entries("artists"), entries("genres"));
        let headings: HashMap<String, String> = serde_json::from_value(input["headings"].clone()).unwrap_or_default();
        let cards_on: HashMap<String, bool> = serde_json::from_value(input["cardsOn"].clone()).unwrap_or_default();
        let before = input["before"].is_object().then(|| summary(&input["before"]));
        let summary = summary(&input["summary"]);
        let look = look(&input["look"]);
        let wall = strings(&input["wall"]);
        let report_input = Input {
            period,
            which,
            at: input["at"].as_i64().unwrap(),
            summary: &summary,
            before: before.as_ref(),
            listens: &listens,
            tracks: &tracks,
            artists: &artists,
            genres: &genres,
            days: input["days"].as_i64().unwrap(),
            rank_by: if input["rankBy"] == "plays" { RankBy::Plays } else { RankBy::Time },
            look: &look,
            headings: &headings,
            hidden: &hidden,
            tapes: input["tapes"].is_object().then_some(&tapes_read),
            more: Some(&more),
            cards_on: &cards_on,
            wall: &wall,
        };
        for language in ["en", "ja"] {
            crate::words::speak(crate::words::place_of(language).unwrap());
            let cards = report::build_report(&calendar, &report_input);
            let result = same(&serde_json::to_value(&cards).unwrap(), &scene[language], &format!("{what} in {language}"));
            crate::words::speak(0);
            result.unwrap();
        }

        let stripes = listening_stripes(&calendar, &listens, range, stripe_of(period), input["at"].as_i64().unwrap());
        assert_eq!(stripe_of(period).id(), scene["stripe"].as_str().unwrap());
        same(&serde_json::to_value(&stripes).unwrap(), &scene["stripes"], &format!("{what} stripes")).unwrap();
        let opening = palette::card_palette("opening");
        assert_eq!(stripe_colours(&stripes, &opening), strings(&scene["stripeColours"]), "{what}");
    }
}

/// What kind of listener every mix of measures makes, and the chips it is shown with.
#[test]
fn names_the_listener_as_the_phone_does() {
    let data = data();
    for case in data["listeners"].as_array().unwrap() {
        let measures: Measures = serde_json::from_value(case[0].clone()).unwrap();
        let ours = more::listener_of(&measures).map(|(kind, chips)| serde_json::json!({ "type": kind, "chips": chips }));
        same(&ours.unwrap_or(Value::Null), &case[1], &format!("{}", case[0])).unwrap();
    }
}

/// The colours' arithmetic and the rule that keeps a card's writing readable, on colours that
/// try it; the palettes as the phone has them.
#[test]
fn works_colours_out_as_the_phone_does() {
    let data = data();
    for case in data["colours"].as_array().unwrap() {
        let one = case["colour"].as_str().unwrap();
        assert_eq!(palette::legible_stop(one), case["legible"].as_str().unwrap(), "{one}");
        assert_eq!(palette::readable_under(one), case["readable"].as_bool().unwrap(), "{one}");
        let lch = colour::to_lch(one);
        // A grey has no hue: what is worked out for it is the last digits' rounding, which
        // differs from one system's arithmetic to another's.
        let hue = if lch.c < 1e-6 { case["lch"]["h"].clone() } else { serde_json::json!(lch.h) };
        same(&serde_json::json!({ "l": lch.l, "c": lch.c, "h": hue }), &case["lch"], one).unwrap();
        assert_eq!(colour::from_lch(lch), case["back"].as_str().unwrap(), "{one}");
        assert_eq!(colour::mix(one, "#ffffff", 0.35), case["mixed"].as_str().unwrap(), "{one}");
        same(&serde_json::json!(colour::contrast(one, "#f6f3ec")), &case["contrast"], one).unwrap();
        assert_eq!(colour::with_alpha(one, 0.28), case["alpha"].as_str().unwrap(), "{one}");
    }
    for (kind, stops) in data["palettes"].as_object().unwrap() {
        assert_eq!(palette::card_palette(kind).to_vec(), strings(stops), "{kind}");
    }
    for (kind, stops) in data["listenerPalettes"].as_object().unwrap() {
        let ours = palette::listener_palette(kind).unwrap();
        assert_eq!(ours.to_vec(), strings(stops), "{kind}");
        assert_eq!(palette::legible_stops(&ours).to_vec(), strings(&data["legiblePalettes"][kind]), "{kind}");
        assert_eq!(palette::listener_accent(kind), data["listenerAccents"][kind].as_str(), "{kind}");
    }
    assert_eq!(palette::CARD_SOFT_ALPHA, data["softAlpha"].as_f64().unwrap());
    assert_eq!(report::GROUNDS.to_vec(), strings(&data["grounds"]));
    for (name, size) in data["sizes"].as_object().unwrap() {
        let (w, h) = Size::named(name).unwrap().pixels();
        assert_eq!((u64::from(w), u64::from(h)), (size["width"].as_u64().unwrap(), size["height"].as_u64().unwrap()));
    }
    let plain = report::plain_look();
    let defaults = &data["defaults"];
    assert_eq!((plain.rows, plain.wall, plain.accent.as_str()), (defaults["rows"].as_u64().unwrap() as usize, defaults["wall"].as_f64().unwrap(), defaults["accent"].as_str().unwrap()));
}

/// The wall's rows by the card's shape, and a song's name said plainly.
#[test]
fn shapes_the_wall_and_names_songs_as_the_phone_does() {
    let data = data();
    for pair in data["wallRows"].as_array().unwrap() {
        assert_eq!(report::wall_rows(pair[0].as_f64().unwrap()), pair[1].as_u64().unwrap() as usize);
    }
    for pair in data["plainTitles"].as_array().unwrap() {
        let title = pair[0].as_str().unwrap();
        assert_eq!(crate::text::plain_title(title, Some("Someone New")), pair[1].as_str().unwrap(), "{title:?}");
    }
}

/// Every kind of card drawn, the tapes' too, in each ground, at a story's shape and a square's,
/// in English and Japanese, without pictures (as before the covers are read): none of it may
/// fail, and every card comes out opaque, its ground under everything.
#[test]
fn draws_every_card() {
    let data = data();
    let calendar = berlin();
    let scene = &data["scenes"][0];
    let input = &scene["input"];
    let heard: Vec<HeardPlay> = serde_json::from_value(scene["heard"].clone()).unwrap();
    let firsts: Vec<CreditFirst> = serde_json::from_value(scene["firsts"].clone()).unwrap();
    let range = Range { since: scene["range"]["since"].as_i64().unwrap(), until: scene["range"]["until"].as_i64().unwrap() };
    let hidden = Hidden::default();
    let verdicts = Verdicts::default();
    let more = more::recap_more_of(
        &calendar,
        &MoreInput { plays: &heard, firsts: &firsts, range, at: input["at"].as_i64().unwrap(), period: PeriodId::Year, verdicts: &verdicts, album_of: &|_| None, now: &|_| None, hidden: &hidden },
    );
    let listens: Vec<Listen> = heard.iter().map(|play| Listen { at: play.at, seconds: play.seconds, completed: play.completed }).collect();
    let entries = |key: &str| input[key].as_array().unwrap().iter().map(entry_of).collect::<Vec<_>>();
    let (tracks, artists, genres) = (entries("tracks"), entries("artists"), entries("genres"));
    let tapes_read = tapes_of(&data);
    let summary = summary(&input["summary"]);
    let mut look = look(&input["look"]);
    look.totals = true;
    look.compare = true;
    let empty = HashMap::new();
    let cards = report::build_report(
        &calendar,
        &Input {
            period: PeriodId::Year,
            which: Which::This,
            at: input["at"].as_i64().unwrap(),
            summary: &summary,
            before: Some(&summary),
            listens: &listens,
            tracks: &tracks,
            artists: &artists,
            genres: &genres,
            days: 300,
            rank_by: RankBy::Time,
            look: &look,
            headings: &empty,
            hidden: &hidden,
            tapes: Some(&tapes_read),
            more: Some(&more),
            cards_on: &HashMap::new(),
            wall: &[],
        },
    );
    assert!(cards.len() >= 14, "{}", cards.len());
    let stripes = listening_stripes(&calendar, &listens, range, stripe_of(PeriodId::Year), input["at"].as_i64().unwrap());
    let assets = super::draw::Assets::default();
    // And every kind of listener, each its own picture.
    let mut cards = cards;
    for kind in ["night", "early", "devoted", "repeat", "explorer", "restless", "whole", "allRounder"] {
        let chips = vec![more::Chip { measure: "finished", share: 0.93 }, more::Chip { measure: "night", share: 0.4 }];
        let pictures = (0..9).map(|_| more::Picture { sample: None, name: None }).collect();
        let listener = more::Listener { kind, chips, pictures, times: Some(6) };
        cards.push(report::Card { tint: None, body: report::Body::Listener { heading: "Your listening type".into(), listener } });
    }
    // Written out where asked (JUKEBOX_RECAP_TEST_PICTURES=<folder>), to be looked at: made-up
    // listening, nobody's.
    let pictures = std::env::var("JUKEBOX_RECAP_TEST_PICTURES").ok();
    for (ground, size, language) in [("gradient", Size::Story, "en"), ("grooves", Size::Square, "ja"), ("stripes", Size::Post, "en"), ("dots", Size::Story, "en"), ("shapes", Size::Story, "en"), ("wave", Size::Story, "en")] {
        crate::words::speak(crate::words::place_of(language).unwrap());
        look.backdrop = ground;
        look.size = size;
        let (w, h) = size.pixels();
        for card in &cards {
            let pixels = super::draw::picture(card, &look, "2026", &stripes, &assets, w / 4, h / 4, true).unwrap();
            assert!(pixels.chunks(4).all(|p| p[3] == 255), "{} on {ground} has a hole in it", card.kind());
            if let Some(folder) = &pictures
                && size == Size::Story
            {
                let at = cards.iter().position(|c| std::ptr::eq(c, card)).unwrap();
                let pixels = super::draw::picture(card, &look, "2026", &stripes, &assets, w, h, true).unwrap();
                image::RgbaImage::from_raw(w, h, pixels).unwrap().save(format!("{folder}/card-{ground}-{at:02}.png")).unwrap();
            }
        }
    }
    crate::words::speak(0);
}
