//! Which of a catalogue's labels are genres, and in what order (the phone's metadata/genres.ts):
//! MusicBrainz's own vocabulary decides, as the phone bundles it (data/genres.json, CC0), and
//! Apple's names are said the way MusicBrainz says them, so that both land in one spelling.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::order::canonical_label;
use crate::text::{js_length, trim_js};

/// A label and how many said it (WeightedGenre).
#[derive(Clone, Debug, PartialEq)]
pub struct Weighted {
    pub name: String,
    pub count: f64,
}

/// MusicBrainz's genres, each as tags are kept (the phone's vocabulary, made the first time).
static VOCABULARY: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let names: Vec<String> = serde_json::from_str(include_str!("../../data/genres.json")).expect("the phone's genres");
    names.iter().map(|name| canonical_label(name)).collect()
});

/// Whether a label is a genre rather than a description of one (isGenre).
pub fn is_genre(label: &str) -> bool {
    VOCABULARY.contains(&canonical_label(label))
}

/// Apple's genre names as MusicBrainz says them; those that are no genre at all (Anime,
/// Soundtrack) are left out and dropped (ITUNES_ALIASES).
const ITUNES_ALIASES: &[(&str, &[&str])] = &[
    ("hip-hop/rap", &["hip hop"]),
    ("hip-hop", &["hip hop"]),
    ("rap", &["hip hop"]),
    ("r&b/soul", &["r&b", "soul"]),
    ("rhythm and blues", &["r&b"]),
    ("alternative", &["alternative rock"]),
    ("singer/songwriter", &["singer-songwriter"]),
    ("christian & gospel", &["gospel"]),
    ("new age", &["new age"]),
    ("holiday", &["christmas music"]),
    ("electronica", &["electronic"]),
    ("türkçe pop", &["turkish pop"]),
    ("türk halk müziği", &["turkish folk"]),
    ("halk müziği", &["turkish folk"]),
    ("türk sanat müziği", &["turkish classical"]),
    ("sanat müziği", &["turkish classical"]),
    ("özgün", &["özgün müzik"]),
    ("darkwave", &["dark wave"]),
];

fn alias(label: &str) -> Option<Vec<String>> {
    ITUNES_ALIASES.iter().find(|(name, _)| *name == label).map(|(_, said)| said.iter().map(|s| s.to_string()).collect())
}

/// The vocabulary's genres an Apple label stands for, which is often none (fromItunesGenre):
/// the whole label first, then its parts between slashes.
pub fn from_itunes_genre(label: &str) -> Vec<String> {
    let whole = canonical_label(label);
    if let Some(direct) = alias(&whole).or_else(|| VOCABULARY.contains(&whole).then(|| vec![whole.clone()])) {
        return direct;
    }
    let mut parts: Vec<String> = Vec::new();
    for part in whole.split('/') {
        let part = trim_js(part);
        for genre in alias(part).unwrap_or_else(|| vec![part.to_string()]) {
            if VOCABULARY.contains(&genre) && !parts.contains(&genre) {
                parts.push(genre);
            }
        }
    }
    parts
}

/// Every genre worth keeping, best first (rankGenres): the sources' votes added up, an earlier
/// source's counting for more, the longer name first where two weigh the same.
pub fn rank_genres(sources: &[Option<&[Weighted]>]) -> Vec<String> {
    let mut weights: Vec<(String, f64)> = Vec::new();
    for (index, candidates) in sources.iter().enumerate() {
        for entry in candidates.unwrap_or_default() {
            if !is_genre(&entry.name) {
                continue;
            }
            let name = canonical_label(&entry.name);
            let count = if entry.count == 0. || entry.count.is_nan() { 1. } else { entry.count };
            let weight = count * (sources.len() - index) as f64;
            match weights.iter_mut().find(|(n, _)| *n == name) {
                Some((_, sum)) => *sum += weight,
                None => weights.push((name, weight)),
            }
        }
    }
    // Stable, as JavaScript's sort is: names that weigh the same and are as long keep their order.
    weights.sort_by(|(a, wa), (b, wb)| wb.total_cmp(wa).then(js_length(b).cmp(&js_length(a))));
    weights.into_iter().map(|(name, _)| name).collect()
}
