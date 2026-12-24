//! What language a text is in, as the phone tells it: `franc` 6.2 (with `trigram-utils`, `n-gram`
//! and `collapse-white-space`, which it is made of), ported whole. The phone gave up ML Kit's
//! identifier for it (identify.ts); whatever it decides here decides which model is asked for, so
//! the port answers as it does, to the letter, and is held to its answers (data/translate-tests.json).
//!
//! JavaScript counts a string in UTF-16 units, and franc's lengths, its cut at 2,048 and its
//! trigrams are all in those, so they are here too. Its trigrams and the code points each of its
//! scripts takes come from its own files (data/franc.json, written by scripts/export-phone.mjs).

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::text::is_js_space as js_space;

/// franc's answer when it cannot tell: too little text, or no letters it knows.
pub const UNDETERMINED: &str = "und";

/// The longest sample looked at, in UTF-16 units (MAX_LENGTH).
const MAX_LENGTH: usize = 2048;
/// The shortest that is looked at at all (MIN_LENGTH).
const MIN_LENGTH: usize = 10;
/// What a trigram a language's model does not have adds to its distance (MAX_DIFFERENCE).
const MAX_DIFFERENCE: u64 = 300;

#[derive(Deserialize)]
struct Data {
    /// Each script with the code points it takes, in franc's order (which decides between equals).
    scripts: Vec<(String, Vec<(u32, u32)>)>,
    /// For each script several languages share, each language's trigrams, the commonest first.
    models: Vec<(String, Vec<(String, String)>)>,
}

struct Franc {
    scripts: Vec<(String, Vec<(u32, u32)>)>,
    /// A trigram's place in a language's list is its weight, as franc's `numericData` has it.
    models: HashMap<String, Vec<(String, HashMap<[u16; 3], u64>)>>,
}

/// Read once, the first time words are asked about: a few megabytes nobody else needs.
static FRANC: LazyLock<Franc> = LazyLock::new(|| {
    let data: Data = serde_json::from_str(include_str!("../../../data/franc.json")).expect("data/franc.json is franc's");
    let models = data
        .models
        .into_iter()
        .map(|(script, languages)| {
            let languages = languages
                .into_iter()
                .map(|(name, model)| {
                    let trigrams = model
                        .split('|')
                        .enumerate()
                        .filter_map(|(weight, trigram)| Some((units3(trigram)?, weight as u64)))
                        .collect();
                    (name, trigrams)
                })
                .collect();
            (script, languages)
        })
        .collect();
    Franc { scripts: data.scripts, models }
});

/// A trigram as three UTF-16 units; none for anything else, which no window of three could be.
fn units3(text: &str) -> Option<[u16; 3]> {
    let units: Vec<u16> = text.encode_utf16().collect();
    units.try_into().ok()
}

/// The most probable language of [value], as an ISO 639-3 code, or `und` (franc).
pub fn franc(value: &str) -> String {
    let franc = &*FRANC;
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() < MIN_LENGTH {
        return UNDETERMINED.into();
    }
    // `value.slice(0, MAX_LENGTH)`: a pair cut in two leaves half of it, which no script takes.
    let units = &units[..units.len().min(MAX_LENGTH)];
    let value: String = char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')).collect();

    // The script most of it is written in; the first of equals, as `>` over franc's order keeps.
    let mut top: Option<(&str, f64)> = None;
    for (name, ranges) in &franc.scripts {
        let count = value.chars().filter(|c| takes(ranges, *c as u32)).count();
        let share = count as f64 / units.len() as f64;
        if top.is_none_or(|(_, best)| share > best) {
            top = Some((name, share));
        }
    }
    let Some((script, share)) = top else { return UNDETERMINED.into() };
    let Some(languages) = franc.models.get(script) else {
        // A script only one language is written in names it.
        return if share == 0. { UNDETERMINED.into() } else { script.into() };
    };

    // The nearest model; the first of equals, as a stable sort leaves it.
    let trigrams = as_dictionary(&value);
    let mut best: Option<(&str, u64)> = None;
    for (name, model) in languages {
        let distance = trigrams
            .iter()
            .map(|(trigram, count)| match model.get(trigram) {
                Some(weight) => (*count as i64 - *weight as i64 - 1).unsigned_abs(),
                None => MAX_DIFFERENCE,
            })
            .sum::<u64>();
        if best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((name, distance));
        }
    }
    best.map_or_else(|| UNDETERMINED.into(), |(name, _)| name.to_string())
}

fn takes(ranges: &[(u32, u32)], point: u32) -> bool {
    ranges.binary_search_by(|&(from, to)| {
        if to < point {
            std::cmp::Ordering::Less
        } else if from > point {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

/// Each trigram of the text, cleaned, with how often it comes (trigram-utils' asDictionary): the
/// text padded with a space at each end and cut into every run of three UTF-16 units.
fn as_dictionary(value: &str) -> HashMap<[u16; 3], u64> {
    let padded: Vec<u16> = format!(" {} ", clean(value)).encode_utf16().collect();
    let mut dictionary = HashMap::new();
    for window in padded.windows(3) {
        *dictionary.entry([window[0], window[1], window[2]]).or_insert(0) += 1;
    }
    dictionary
}

/// trigram-utils' clean: every run of `!` to `@` (punctuation and figures) a space, every run of
/// white space one space, the ends trimmed, the letters lower case.
fn clean(value: &str) -> String {
    let mut spaced = String::with_capacity(value.len());
    let mut in_run = false;
    for c in value.chars() {
        let blank = ('\u{21}'..='\u{40}').contains(&c) || js_space(c);
        if blank {
            if !in_run {
                spaced.push(' ');
            }
        } else {
            spaced.push(c);
        }
        in_run = blank;
    }
    spaced.trim_matches(js_space).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_is_trigram_utils() {
        assert_eq!(clean("  Hello, World!!  1999 "), "hello world");
        assert_eq!(clean("a\u{A0}\u{3000}b"), "a b");
    }
}
