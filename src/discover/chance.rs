//! Chance that can be had again (the phone's lib/chance.ts): numbers that look drawn at random
//! and are the same every time for the same thing. Discover's lists are made with them, so that
//! making a list again gives the same list. Here with Discover, its first user on the desktop;
//! the phone's Cover glass draws its skies from the same two functions.

use serde_json::Value;

/// FNV-1a over the text's UTF-16 code units, as `charCodeAt` reads them, and one more stir: the
/// ends of two ids that differ in a character are close (hash).
fn hash(text: &str) -> u32 {
    let mut value: u32 = 0x811c_9dc5;
    for unit in text.encode_utf16() {
        value ^= u32::from(unit);
        value = value.wrapping_mul(0x0100_0193);
    }
    value ^= value >> 15;
    value = value.wrapping_mul(0x2c1b_3c6d);
    value ^= value >> 12;
    value
}

/// A number from nought to one that is the same every time for the same two things, and has
/// nothing to do with the number for any other two (chance). A list ought to differ from the
/// last one, or there is no reason to refresh it, and making the same list again ought to give
/// the same list: so each song has a number that belongs to it in this edition of the list, and
/// the edition is what changes.
pub fn chance(edition: &str, key: &str) -> f64 {
    f64::from(hash(&format!("{edition}\u{0}{key}"))) / 4_294_967_296.
}

/// The same, as a run of numbers, for where one after another is wanted (seededRandom).
// The bookcase draws its cloth by it (tapes::bookcase::hue_of).
pub fn seeded_random(edition: &str) -> impl FnMut() -> f64 + use<> {
    let mut state = match hash(edition) {
        0 => 1,
        seeded => seeded,
    };
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut value = (state ^ (state >> 15)).wrapping_mul(1 | state);
        value = value.wrapping_add((value ^ (value >> 7)).wrapping_mul(61 | value)) ^ value;
        f64::from(value ^ (value >> 14)) / 4_294_967_296.
    }
}

/// An edition as the phone writes it into the text it hashes (`${edition}`): a string as it is,
/// a number as JavaScript writes one. A list's edition is either, as the phone stored it.
pub fn edition_text(edition: &Value) -> String {
    match edition {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().map_or_else(|| number.to_string(), super::js::number_text),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}
