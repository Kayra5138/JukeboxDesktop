//! The equalizer's curves kept under names of one's own (the phone's equalizer/presets.ts):
//! saved, renamed and taken away, beside the curves that come with the app (equalizer::built_in).
//! They are kept where the phone keeps them, `parametric.presets` in effects.json, which is the
//! player's file and not a setting: nothing of it goes to a paired phone (data/sync-settings.json
//! lists only the database's settings).
//!
//! Names are compared without regard to case or the spaces round them, as JavaScript's `trim` and
//! `toLowerCase` do: two chips reading "Car" and "car" are one name to anybody looking. A name is
//! cut to forty of JavaScript's UTF-16 units; a cut through the middle of a pair, which JavaScript
//! would leave half of, leaves neither half here.

use std::collections::BTreeMap;

use super::autoeq::js_trim;
use super::equalizer::{Band, MAX_PREAMP_DB, MIN_PREAMP_DB, Preset, built_in};

/// The longest a name may be, about what fits on a chip.
pub const MAX_NAME: usize = 40;
/// How many curves of one's own are kept; the oldest go to make room.
pub const MAX_PRESETS: usize = 40;

/// The words names are made with: what a curve with no name is called, and the built-ins'
/// names in the language in use, by their English ones.
pub struct Naming<'a> {
    pub my_curve: &'a str,
    pub built_in: &'a BTreeMap<String, String>,
}

impl Naming<'_> {
    /// What a curve is called on screen: one's own what it was called, a built-in its name in
    /// the language in use (labelOf).
    pub fn label_of(&self, name: &str) -> String {
        if built_in().iter().any(|preset| preset.name == name) {
            self.built_in.get(name).cloned().unwrap_or_else(|| name.into())
        } else {
            name.into()
        }
    }

    /// Every name a built-in answers to: the one it is kept under and the one it is shown as.
    fn built_in_names(&self) -> Vec<String> {
        built_in().into_iter().flat_map(|preset| [preset.name.clone(), self.label_of(&preset.name)]).collect()
    }
}

/// The first [units] of JavaScript's UTF-16 units of [text] (`slice(0, units)`).
fn js_slice(text: &str, units: usize) -> &str {
    let mut taken = 0;
    for (at, c) in text.char_indices() {
        taken += c.len_utf16();
        if taken > units {
            return &text[..at];
        }
    }
    text
}

fn key(name: &str) -> String {
    js_trim(name).to_lowercase()
}

/// A preamp somewhere a filter can take it, none where it is not a number (heldPreamp).
pub fn held_preamp(preamp_db: Option<f64>) -> Option<f64> {
    preamp_db.filter(|p| p.is_finite()).map(|p| p.clamp(MIN_PREAMP_DB, MAX_PREAMP_DB))
}

/// A name nothing in [taken] has, made from [wanted] by counting (freeName).
pub fn free_name(wanted: &str, taken: &[String], naming: &Naming) -> String {
    let cut = js_slice(js_trim(wanted), MAX_NAME);
    let base = if cut.is_empty() { naming.my_curve } else { cut };
    let used: std::collections::HashSet<String> = taken.iter().map(|name| key(name)).collect();
    if !used.contains(&key(base)) {
        return base.to_string();
    }
    (2..)
        .map(|count| format!("{} {count}", js_slice(base, MAX_NAME - 3)))
        .find(|next| !used.contains(&key(next)))
        .expect("a free name")
}

/// [presets] with the curve [bands] and [preamp_db] kept under [name], and the name it got
/// (saved): one's own of that name is replaced, a built-in's is not taken, the oldest give way.
pub fn saved(presets: &[Preset], name: &str, bands: &[Band], preamp_db: Option<f64>, naming: &Naming) -> (Vec<Preset>, String) {
    let wanted = js_slice(js_trim(name), MAX_NAME);
    let entry = |name: &str| Preset { name: name.into(), preamp_db: held_preamp(preamp_db), bands: bands.iter().map(|band| band.held()).collect() };
    let existing = presets.iter().position(|preset| key(&preset.name) == key(wanted));
    if let Some(at) = existing.filter(|_| !wanted.is_empty()) {
        let mut next = presets.to_vec();
        next[at] = entry(&presets[at].name);
        return (next, presets[at].name.clone());
    }
    let taken: Vec<String> = naming.built_in_names().into_iter().chain(presets.iter().map(|preset| preset.name.clone())).collect();
    let free = free_name(wanted, &taken, naming);
    let mut next = presets.to_vec();
    next.push(entry(&free));
    let skip = next.len().saturating_sub(MAX_PRESETS);
    (next.split_off(skip), free)
}

/// [presets] with [from] renamed [to], and the name it actually got (renamed).
pub fn renamed(presets: &[Preset], from: &str, to: &str, naming: &Naming) -> (Vec<Preset>, String) {
    let Some(at) = presets.iter().position(|preset| preset.name == from) else { return (presets.to_vec(), from.into()) };
    let others: Vec<String> = naming
        .built_in_names()
        .into_iter()
        .chain(presets.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, preset)| preset.name.clone()))
        .collect();
    let name = free_name(to, &others, naming);
    let mut next = presets.to_vec();
    next[at].name = name.clone();
    (next, name)
}

/// [presets] without [name] (removed).
pub fn removed(presets: &[Preset], name: &str) -> Vec<Preset> {
    presets.iter().filter(|preset| preset.name != name).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::equalizer::Kind;
    use serde::Deserialize;
    use serde_json::{Value, json};

    fn band_of(json: &Value) -> Band {
        Band {
            kind: Kind::of(json["type"].as_str().unwrap()),
            hz: json["frequencyHz"].as_f64().unwrap(),
            gain_db: json["gainDb"].as_f64().unwrap(),
            q: json["q"].as_f64().unwrap(),
        }
    }

    fn bands_of(json: &Value) -> Vec<Band> {
        json.as_array().unwrap().iter().map(band_of).collect()
    }

    fn presets_of(json: &Value) -> Vec<Preset> {
        json.as_array()
            .unwrap()
            .iter()
            .map(|p| Preset { name: p["name"].as_str().unwrap().into(), preamp_db: p["preampDb"].as_f64(), bands: bands_of(&p["bands"]) })
            .collect()
    }

    fn names(json: &Value) -> Vec<String> {
        json.as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect()
    }

    /// Curves saved, renamed, taken away and named afresh as the phone does it, in English and in
    /// Turkish (whose built-ins' own names are taken too): the same list, the same name.
    #[test]
    fn names_curves_as_the_phone_does() {
        let phone: Value = serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/shaping.json"))).unwrap();
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Shaping {
            my_curve: String,
            built_in: BTreeMap<String, String>,
        }
        let cases = phone["presets"].as_array().unwrap();
        assert!(cases.len() > 40);
        for case in cases {
            let place = crate::words::place_of(case["language"].as_str().unwrap()).unwrap();
            let words = crate::words::part_in::<Shaping>(place, "shaping");
            let naming = Naming { my_curve: &words.my_curve, built_in: &words.built_in };
            let args = case["args"].as_array().unwrap();
            let answer = &case["answer"];
            let text = |at: usize| args[at].as_str().unwrap();
            match case["op"].as_str().unwrap() {
                "saved" => {
                    let (list, name) = saved(&presets_of(&args[0]), text(1), &bands_of(&args[2]), args[3].as_f64(), &naming);
                    assert_eq!((list, name.as_str()), (presets_of(&answer["presets"]), answer["name"].as_str().unwrap()), "{case}");
                }
                "renamed" => {
                    let (list, name) = renamed(&presets_of(&args[0]), text(1), text(2), &naming);
                    assert_eq!((list, name.as_str()), (presets_of(&answer["presets"]), answer["name"].as_str().unwrap()), "{case}");
                }
                "removed" => assert_eq!(removed(&presets_of(&args[0]), text(1)), presets_of(&answer["presets"]), "{case}"),
                _ => assert_eq!(free_name(text(0), &names(&args[1]), &naming), answer["name"].as_str().unwrap(), "{case}"),
            }
        }
        assert_eq!(json!(js_slice("ab😀c", 3)), json!("ab"));
    }
}
