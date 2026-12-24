//! The languages words can be read out of and put into, and what language a text is in, as the
//! phone has them (languages.ts, identify.ts, target.ts). The tables are the phone's own, written
//! out by scripts/export-phone.mjs (data/translate.json).

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::franc::{UNDETERMINED, franc};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    /// franc's ISO 639-3 answer → the translator's tag (LANGUAGE_OF_GUESS).
    language_of_guess: HashMap<String, String>,
    /// What lyrics can be put into: every language there is a model for reading (TARGETS).
    targets: Vec<String>,
    default_target: String,
    /// What romanised Japanese is called (ROMAJI).
    romaji_tag: String,
}

static TABLES: LazyLock<Tables> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../data/translate.json")).expect("data/translate.json is the phone's"));

/// English: the one target a single model reaches (DEFAULT_TARGET); `target_from` falls to it.
#[cfg(any(test, feature = "testing"))]
pub fn default_target() -> &'static str {
    &TABLES.default_target
}

/// The targets, in the phone's order; the Language page lists them as each language names them.
#[cfg(any(test, feature = "testing"))]
pub fn targets() -> &'static [String] {
    &TABLES.targets
}

/// What romanised Japanese is called here: recognised, and not something a model reads.
pub fn romaji() -> &'static str {
    &TABLES.romaji_tag
}

/// The target a stored setting means; one there is no model for is no choice (targetFrom).
pub fn target_from(stored: Option<&str>) -> String {
    match stored {
        Some(tag) if TABLES.targets.iter().any(|known| known == tag) => tag.to_string(),
        _ => TABLES.default_target.clone(),
    }
}

/// Characters that are only ever traditional Chinese: any one of them settles which model
/// (TRADITIONAL_ONLY).
const TRADITIONAL_ONLY: &str = "個們這時說來國學會灣還過點發當機對開關體萬車東買賣愛歲頭麼誰經濟語邊變";

/// The tag for franc's [guess], or none when nothing here can translate it (languageOf).
pub fn language_of(guess: &str, text: &str) -> Option<String> {
    let tag = TABLES.language_of_guess.get(guess)?;
    if tag == "zh-Hans" && text.chars().any(|c| TRADITIONAL_ONLY.contains(c)) {
        return Some("zh-Hant".into());
    }
    Some(tag.clone())
}

/// The tag for what [text] is written in, or none: too little of it, no guess, or a language
/// nothing here translates (identifyLanguage).
pub fn identify_language(text: &str) -> Option<String> {
    let guess = franc(text);
    if guess == UNDETERMINED {
        return None;
    }
    language_of(&guess, text)
}

/// Compares the part of a tag that names the language: `en-US` is English (sameLanguage).
pub fn same_language(a: &str, b: &str) -> bool {
    let head = |tag: &str| tag.split('-').next().unwrap_or("").to_lowercase();
    head(a) == head(b)
}
