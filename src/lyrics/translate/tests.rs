//! The translation's pure parts held to the phone's own answers (data/translate-tests.json,
//! written by scripts/export-phone.mjs from identify.ts, segments.ts, partners.ts and target.ts),
//! and its errand with a stand-in for the models.

use std::cell::RefCell;

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::Value;

use super::engine::Translator;
use super::languages::{default_target, identify_language, language_of, target_from, targets};
use super::partners::{partners_by_order, partners_by_time};
use super::segments::{Segment, is_written_japanese, looks_like_romaji, segments_of};
use super::{Outcome, franc::franc, store, translate_lines};
use crate::lyrics::lrc::LyricLine;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    identified: Vec<Identified>,
    guesses: Vec<Guess>,
    segmented: Vec<Segmented>,
    romaji: Vec<Romaji>,
    japanese: Vec<Japanese>,
    by_time: Vec<ByTime>,
    by_order: Vec<ByOrder>,
    targets_from: Vec<TargetFrom>,
}

#[derive(Deserialize)]
struct Identified {
    text: String,
    franc: String,
    language: Option<String>,
}

#[derive(Deserialize)]
struct Guess {
    guess: String,
    text: String,
    language: Option<String>,
}

#[derive(Deserialize)]
struct Segmented {
    lines: Vec<String>,
    segments: Vec<PhoneSegment>,
}

#[derive(Deserialize)]
struct PhoneSegment {
    language: Option<String>,
    indexes: Vec<usize>,
}

#[derive(Deserialize)]
struct Romaji {
    text: String,
    romaji: bool,
}

#[derive(Deserialize)]
struct Japanese {
    text: String,
    written: bool,
}

#[derive(Deserialize)]
struct ByTime {
    lines: Vec<String>,
    times: Vec<f64>,
    other: Vec<Value>,
    partners: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ByOrder {
    lines: Vec<String>,
    other: Vec<String>,
    partners: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct TargetFrom {
    stored: Option<String>,
    target: String,
}

fn phone() -> Phone {
    serde_json::from_str(include_str!("../../../data/translate-tests.json")).expect("the phone's answers")
}

#[test]
fn franc_names_each_language_as_the_phone_does() {
    for case in phone().identified {
        assert_eq!(franc(&case.text), case.franc, "{:?}", case.text);
    }
}

#[test]
fn the_language_of_words_is_the_phones() {
    for case in phone().identified {
        assert_eq!(identify_language(&case.text), case.language, "{:?}", case.text);
    }
    for case in phone().guesses {
        assert_eq!(language_of(&case.guess, &case.text), case.language, "{} {}", case.guess, case.text);
    }
}

#[test]
fn a_songs_parts_are_the_phones() {
    for case in phone().segmented {
        let made: Vec<Segment> = segments_of(&case.lines);
        let phone: Vec<Segment> = case.segments.into_iter().map(|s| Segment { language: s.language, indexes: s.indexes }).collect();
        assert_eq!(made, phone, "{:?}", case.lines);
    }
}

#[test]
fn romaji_and_kana_are_told_as_the_phone_tells_them() {
    for case in phone().romaji {
        assert_eq!(looks_like_romaji(&case.text), case.romaji, "{:?}", case.text);
    }
    for case in phone().japanese {
        assert_eq!(is_written_japanese(&case.text), case.written, "{:?}", case.text);
    }
}

#[test]
fn lines_pair_as_the_phone_pairs_them() {
    for case in phone().by_time {
        let other: Vec<LyricLine> = case
            .other
            .iter()
            .map(|line| LyricLine { at: line["at"].as_f64().unwrap(), text: line["text"].as_str().unwrap().to_string() })
            .collect();
        assert_eq!(partners_by_time(&case.lines, &case.times, &other), case.partners, "{:?}", case.lines);
    }
    for case in phone().by_order {
        assert_eq!(partners_by_order(&case.lines, &case.other), case.partners, "{:?}", case.lines);
    }
}

#[test]
fn the_target_is_the_phones() {
    assert_eq!(default_target(), "en");
    for case in phone().targets_from {
        assert_eq!(target_from(case.stored.as_deref()), case.target, "{:?}", case.stored);
    }
}

#[test]
fn every_language_names_every_target() {
    #[derive(Deserialize)]
    struct Named {
        tag: String,
    }
    for language in crate::words::languages() {
        let path = format!("{}/data/words/{}.json", env!("CARGO_MANIFEST_DIR"), language.id);
        let words: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let named: Vec<Named> = serde_json::from_value(words["translate"]["targets"].clone()).unwrap();
        let mut tags: Vec<&str> = named.iter().map(|n| n.tag.as_str()).collect();
        tags.sort_unstable();
        let mut all: Vec<&str> = targets().iter().map(String::as_str).collect();
        all.sort_unstable();
        assert_eq!(tags, all, "{}", language.id);
    }
}

/// The models, stood in for: every language but Esperanto can be read; each line comes back in
/// capitals with the pair it went through; what was asked is written down.
struct StandIn {
    asked: RefCell<Vec<(Vec<String>, String, String)>>,
    short: bool,
}

impl StandIn {
    fn new() -> StandIn {
        StandIn { asked: RefCell::new(Vec::new()), short: false }
    }
}

impl Translator for StandIn {
    fn pair_supported(&self, source: &str, _target: &str) -> bool {
        source != "eo"
    }

    fn translate_lines(&self, lines: &[String], source: &str, target: &str) -> Result<Vec<String>, String> {
        self.asked.borrow_mut().push((lines.to_vec(), source.into(), target.into()));
        let mut said: Vec<String> = lines.iter().map(|line| format!("{} ({source}>{target})", line.to_uppercase())).collect();
        if self.short {
            said.pop();
        }
        Ok(said)
    }
}

fn shared() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    crate::db::migrate(&db).unwrap();
    db
}

fn lines(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| t.to_string()).collect()
}

const TURKISH: &[&str] = &["Yine de düşüyor kar", "", "Kalbim senin için atıyor", "Gece bitmeden dön bana", "Seni burada bekliyorum hâlâ"];

#[test]
fn a_translation_is_made_once_and_kept() {
    let db = shared();
    let models = StandIn::new();
    let words = lines(TURKISH);
    let outcome = translate_lines(&db, "desktop:1", &words, "en", &models, &|| None);
    let Outcome::Translated { lines: made, source } = &outcome else { panic!("{outcome:?}") };
    assert_eq!(source.as_deref(), Some("tr"));
    assert_eq!(made.len(), words.len());
    assert_eq!(made[1], "", "a silence has nothing under it");
    assert_eq!(made[0], "YINE DE DÜŞÜYOR KAR (tr>en)");
    // Asked again, the kept one is the answer and the models are not.
    let again = translate_lines(&db, "desktop:1", &words, "en", &models, &|| None);
    assert_eq!(again, outcome);
    assert_eq!(models.asked.borrow().len(), 1);
    // Kept as the phone keeps it, and refused against words of another length.
    assert!(store::read(&db, "desktop:1", "en", words.len()).is_some());
    assert!(store::read(&db, "desktop:1", "en", words.len() + 1).is_none());
}

#[test]
fn words_in_the_language_asked_for_are_left_alone() {
    let db = shared();
    let words = lines(TURKISH);
    assert_eq!(translate_lines(&db, "desktop:2", &words, "tr", &StandIn::new(), &|| None), Outcome::SameLanguage);
}

#[test]
fn a_language_without_a_model_says_so() {
    let db = shared();
    let words = lines(&["La mondo estas bela kaj la vivo estas mallonga sed ni kantas"]);
    // franc names Esperanto, which nothing here translates: no language at all.
    assert_eq!(translate_lines(&db, "desktop:3", &words, "en", &StandIn::new(), &|| None), Outcome::Unsupported { language: None });
}

#[test]
fn a_short_answer_is_not_laid_against_the_words() {
    let db = shared();
    let mut models = StandIn::new();
    models.short = true;
    let outcome = translate_lines(&db, "desktop:4", &lines(TURKISH), "en", &models, &|| None);
    assert_eq!(outcome, Outcome::Failed { misaligned: true });
    assert!(store::read(&db, "desktop:4", "en", TURKISH.len()).is_none(), "nothing kept");
}

#[test]
fn romanised_words_are_translated_through_the_song_as_written() {
    let db = shared();
    let romanised = lines(&[
        "Kimi no namae wo yonde miru",
        "Yoru no machi ni hibiku koe",
        "Ashita mo kitto hareru darou",
        "Tooku hanarete ite mo",
        "Boku wa koko de matte iru yo",
    ]);
    let models = StandIn::new();
    // Without the original, nothing: the words cannot be read.
    let none = translate_lines(&db, "desktop:5", &romanised, "en", &models, &|| None);
    assert_eq!(none, Outcome::Unsupported { language: Some("ja-Latn".into()) });
    let original = lines(&["君の名前を呼んでみる", "夜の街に響く声", "明日もきっと晴れるだろう", "遠く離れていても", "僕はここで待っているよ"]);
    let outcome = translate_lines(&db, "desktop:5", &romanised, "en", &models, &|| Some(original.clone()));
    let Outcome::Translated { lines: made, source } = outcome else { panic!() };
    assert_eq!(source.as_deref(), Some("ja"));
    assert_eq!(made[0], "君の名前を呼んでみる (ja>en)");
}

#[test]
fn a_song_in_two_languages_has_each_part_read_in_its_own() {
    let db = shared();
    let song = lines(&[
        "君の名前を呼んでみる",
        "夜の街に響く声",
        "Yine de düşüyor kar",
        "Kalbim senin için atıyor",
        "Gece bitmeden dön bana",
        "Seni burada bekliyorum hâlâ",
        "Bir daha dönmeyecek misin",
        "明日もきっと晴れるだろう",
    ]);
    let models = StandIn::new();
    let Outcome::Translated { lines: made, source } = translate_lines(&db, "desktop:6", &song, "en", &models, &|| None) else { panic!() };
    // The Turkish has more letters, so it is the first pile and the first asked.
    assert_eq!(source.as_deref(), Some("tr+ja"));
    assert!(made[0].ends_with("(ja>en)") && made[2].ends_with("(tr>en)"));
    let asked = models.asked.borrow();
    assert_eq!(asked.iter().map(|(lines, from, _)| (lines.len(), from.as_str())).collect::<Vec<_>>(), vec![(5, "tr"), (3, "ja")]);
}
