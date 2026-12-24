//! A headphone correction read out of AutoEQ's text (the phone's equalizer/autoeq.ts).
//!
//! AutoEQ publishes, for a few thousand headphones, the filters that bring each one to a neutral
//! target, as a `ParametricEQ.txt` in the format Equalizer APO reads:
//!
//! ```text
//! Preamp: -6.2 dB
//! Filter 1: ON PK Fc 105 Hz Gain -3.4 dB Q 0.70
//! Filter 2: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70
//! ```
//!
//! The phone does not fetch it (ImportSheet.tsx): which headphone, measured by whom, against which
//! target, is a choice made on AutoEQ's own pages, and what arrives is the text, pasted or in a
//! file chosen. It is read forgivingly: any line endings, any spacing, either case, a decimal
//! comma. What cannot be read is counted rather than guessed at. AutoEQ's other file, the
//! `GraphicEQ.txt` of a hundred-odd fixed points, is recognised and named, not read.
//!
//! JavaScript's regular expressions are ported as they behave, not as they read: its `\s` is a
//! set of its own (with U+FEFF, without U+0085), its `\d` and `\b` are ASCII, its `.` stops at
//! four line ends, and its `i` does not take the Kelvin sign for a K; each is spelled out below.

use regex::Regex;
use serde::Deserialize;

use super::equalizer::{Band, Kind, MAX_BANDS, MAX_GAIN_DB, MAX_HZ, MAX_Q, MIN_HZ, MIN_Q};
use crate::words::Counted;

/// What a text came to: its own preamp, if it gives one, the bands, and what was left behind.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Read {
    pub preamp_db: Option<f64>,
    pub bands: Vec<Band>,
    /// Filters switched on that are of a kind this equalizer has not got.
    pub unsupported: usize,
    /// Filters past the twelfth, which there is no band left for.
    pub dropped: usize,
    /// Filters whose numbers were outside the limits and were brought in.
    pub adjusted: usize,
    /// The text is AutoEQ's GraphicEQ file, the commonest way to end up with nothing.
    pub graphic: bool,
}

/// JavaScript's `\s` (and what `trim` takes off): its white space and its line ends.
const SPACE: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// JavaScript's `trim`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(js_space)
}

/// A word in either case, letter by letter, as JavaScript's `i` matches ASCII.
fn either_case(word: &str) -> String {
    word.chars().map(|c| if c.is_ascii_alphabetic() { format!("[{}{}]", c.to_ascii_uppercase(), c.to_ascii_lowercase()) } else { c.to_string() }).collect()
}

/// A number as either convention writes it: only one separator, the decimal one, since these
/// files never group thousands and "3,4" is three point four.
const NUMBER: &str = r"([-+\x{2212}]?[0-9]+(?:[.,][0-9]+)?|[-+\x{2212}]?[.,][0-9]+)";

fn number(text: &str) -> f64 {
    text.replacen('\u{2212}', "-", 1).replacen(',', ".", 1).parse().unwrap_or(f64::NAN)
}

struct Patterns {
    graphic: Regex,
    preamp: Regex,
    filter: Regex,
    fc: Regex,
    gain: Regex,
    q: Regex,
    octaves: Regex,
}

fn patterns() -> &'static Patterns {
    static MADE: std::sync::OnceLock<Patterns> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let s = SPACE;
        let w = either_case;
        // JavaScript's \b, between an ASCII word character and anything else.
        let edge = r"(?-u:\b)";
        let made = |pattern: String| Regex::new(&pattern).expect("an AutoEQ pattern");
        Patterns {
            graphic: made(format!("^{}{s}*:", w("GraphicEQ"))),
            preamp: made(format!("^{}{s}*:{s}*{NUMBER}{s}*(?:{})?", w("Preamp"), w("dB"))),
            filter: made(format!(
                "^{}{s}*[0-9]*{s}*:{s}*({}|{}){s}+([A-Za-z]+)([^\\n\\r\\x{{2028}}\\x{{2029}}]*)$",
                w("Filter"),
                w("ON"),
                w("OFF")
            )),
            fc: made(format!("{edge}{}{s}+{NUMBER}{s}*({}?){}", w("Fc"), w("k"), w("Hz"))),
            gain: made(format!("{edge}{}{s}+{NUMBER}{s}*{}", w("Gain"), w("dB"))),
            q: made(format!("{edge}{}{s}+{NUMBER}", w("Q"))),
            octaves: made(format!("{edge}{}{s}+{}{s}+{NUMBER}", w("BW"), w("Oct"))),
        }
    })
}

/// The kinds of filter Equalizer APO names, as the bands this equalizer has (TYPES).
fn kind_of(name: &str) -> Option<Kind> {
    match name.to_ascii_uppercase().as_str() {
        "PK" | "PEQ" | "MODAL" => Some(Kind::Peak),
        "LS" | "LSC" | "LSQ" => Some(Kind::LowShelf),
        "HS" | "HSC" | "HSQ" => Some(Kind::HighShelf),
        _ => None,
    }
}

/// The width a shelf gets where the file gives none: a Butterworth shelf, as steep as it can be
/// with no bump at the corner; and a peak, about an octave and a third.
const DEFAULT_SHELF_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
const DEFAULT_PEAK_Q: f64 = 1.;

/// A bandwidth in octaves as the Q that means the same, by the cookbook's formula.
fn q_from_octaves(octaves: f64) -> f64 {
    let ratio = 2f64.powf(octaves);
    ratio.sqrt() / (ratio - 1.)
}

/// What [text] holds (parseAutoEq).
pub fn parse(text: &str) -> Read {
    let at = patterns();
    let mut result = Read::default();
    // A file saved by Windows starts with a mark that is not part of any line.
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let lines = text.split("\r\n").flat_map(|line| line.split(['\r', '\n']));
    for raw in lines {
        let line = js_trim(raw);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if at.graphic.is_match(line) {
            result.graphic = true;
            continue;
        }
        if let Some(preamp) = at.preamp.captures(line) {
            let value = number(&preamp[1]);
            if value.is_finite() {
                result.preamp_db = Some(value);
            }
            continue;
        }
        let Some(filter) = at.filter.captures(line) else { continue };
        // Switched off in the file: left out of the curve, not carried as a band at nought.
        if filter[1].eq_ignore_ascii_case("OFF") {
            continue;
        }
        let kind = kind_of(&filter[2]);
        let rest = &filter[3];
        let (fc, gain) = (at.fc.captures(rest), at.gain.captures(rest));
        let (Some(kind), Some(fc), Some(gain)) = (kind, fc, gain) else {
            // NONE is what some editors write for an empty slot; every other kind is a filter
            // being lost.
            if !filter[2].eq_ignore_ascii_case("NONE") {
                result.unsupported += 1;
            }
            continue;
        };
        let octaves = at.octaves.captures(rest).map(|o| number(&o[1])).filter(|o| *o > 0.);
        let q = match (at.q.captures(rest), octaves) {
            (Some(q), _) => number(&q[1]),
            (None, Some(octaves)) => q_from_octaves(octaves),
            (None, None) if kind == Kind::Peak => DEFAULT_PEAK_Q,
            (None, None) => DEFAULT_SHELF_Q,
        };
        let wanted = Band { kind, hz: number(&fc[1]) * if fc[2].is_empty() { 1. } else { 1_000. }, gain_db: number(&gain[1]), q };
        if result.bands.len() >= MAX_BANDS {
            result.dropped += 1;
            continue;
        }
        if wanted.hz < MIN_HZ || wanted.hz > MAX_HZ || wanted.gain_db.abs() > MAX_GAIN_DB || wanted.q < MIN_Q || wanted.q > MAX_Q {
            result.adjusted += 1;
        }
        result.bands.push(wanted.held());
    }
    result
}

/// A name for a correction from the name of its file: AutoEQ names them after the headphone,
/// `Sennheiser HD 650 ParametricEQ.txt`, so what is left without the last two words is offered
/// (nameFromFile).
pub fn name_from_file(file_name: Option<&str>) -> String {
    static EXTENSION: std::sync::OnceLock<(Regex, Regex)> = std::sync::OnceLock::new();
    let (extension, parametric) = EXTENSION.get_or_init(|| {
        (
            Regex::new(r"\.[A-Za-z0-9]{1,5}$").expect("a pattern"),
            Regex::new(&format!("(?:{SPACE}|[_-])*{}{SPACE}*{}$", either_case("Parametric"), either_case("EQ"))).expect("a pattern"),
        )
    });
    let Some(name) = file_name.filter(|name| !name.is_empty()) else { return String::new() };
    let name = extension.replace(name, "");
    let name = parametric.replace(&name, "");
    js_trim(&name.replace('_', " ")).to_string()
}

/// What an import is said to have done, in the language at [place] (describeImport's words).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub title: String,
    pub about: String,
    pub text_label: String,
    pub choose_file: String,
    pub graphic: String,
    pub none_supported: String,
    pub none_found: String,
    pub imported: Counted,
    pub left_out: Counted,
    pub unsupported: Counted,
    pub adjusted: Counted,
}

/// Whether anything was brought in, and what to tell somebody about it in a sentence or two,
/// in the language at [place]: each part a whole sentence, set side by side (describeImport).
pub fn describe(read: &Read, said: &Said, place: usize) -> (bool, String) {
    if read.bands.is_empty() {
        let why = if read.graphic {
            &said.graphic
        } else if read.unsupported > 0 {
            &said.none_supported
        } else {
            &said.none_found
        };
        return (false, why.clone());
    }
    let count = |n: usize| n as i64;
    let mut parts = vec![said.imported.say_in(place, &[count(read.bands.len())])];
    if read.dropped > 0 {
        parts.push(said.left_out.say_in(place, &[count(read.dropped), count(MAX_BANDS)]));
    }
    if read.unsupported > 0 {
        parts.push(said.unsupported.say_in(place, &[count(read.unsupported)]));
    }
    if read.adjusted > 0 {
        parts.push(said.adjusted.say_in(place, &[count(read.adjusted)]));
    }
    (true, parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn phone() -> Value {
        serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/shaping.json"))).unwrap()
    }

    fn band_of(json: &Value) -> Band {
        Band {
            kind: Kind::of(json["type"].as_str().unwrap()),
            hz: json["frequencyHz"].as_f64().unwrap(),
            gain_db: json["gainDb"].as_f64().unwrap(),
            q: json["q"].as_f64().unwrap(),
        }
    }

    /// Every text the phone was given is read as the phone reads it: the same preamp, the same
    /// bands to the last bit, the same counts of what was left behind.
    #[test]
    fn reads_a_correction_as_the_phone_does() {
        let phone = phone();
        let texts = phone["autoEq"]["texts"].as_array().unwrap();
        assert!(texts.len() > 30);
        for case in texts {
            let text = case["text"].as_str().unwrap();
            let theirs = &case["read"];
            let ours = parse(text);
            assert_eq!(ours.preamp_db, theirs["preampDb"].as_f64(), "{text:?}");
            let bands: Vec<Band> = theirs["bands"].as_array().unwrap().iter().map(band_of).collect();
            assert_eq!(ours.bands, bands, "{text:?}");
            let counts = [ours.unsupported, ours.dropped, ours.adjusted].map(|n| n as u64);
            let theirs_counts = ["unsupported", "dropped", "adjusted"].map(|key| theirs[key].as_u64().unwrap());
            assert_eq!(counts, theirs_counts, "{text:?}");
            assert_eq!(ours.graphic, theirs["graphic"].as_bool().unwrap(), "{text:?}");
        }
    }

    /// What is said of each import is the phone's sentence in every language, and the name
    /// offered from a file's name is the phone's.
    #[test]
    fn says_what_was_brought_in_as_the_phone_does() {
        let phone = phone();
        #[derive(Deserialize)]
        struct Shaping {
            #[serde(rename = "autoEq")]
            auto_eq: Said,
        }
        let languages = phone["autoEq"]["texts"][0]["said"].as_object().unwrap();
        assert_eq!(languages.len(), 10);
        for id in languages.keys() {
            let place = crate::words::place_of(id).unwrap();
            let said = crate::words::part_in::<Shaping>(place, "shaping");
            for case in phone["autoEq"]["texts"].as_array().unwrap() {
                let theirs = &case["said"][id];
                let (ok, message) = describe(&parse(case["text"].as_str().unwrap()), &said.auto_eq, place);
                assert_eq!(ok, theirs["ok"].as_bool().unwrap(), "{id} {case}");
                assert_eq!(message, theirs["message"].as_str().unwrap(), "{id}");
            }
        }
        for case in phone["autoEq"]["names"].as_array().unwrap() {
            assert_eq!(name_from_file(case[0].as_str()), case[1].as_str().unwrap(), "{case}");
        }
    }
}
