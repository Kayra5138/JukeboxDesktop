//! Turning several lists of "people like this" into one list worth reading (the phone's
//! discover/rank.ts).
//!
//! Nothing here talks to a catalogue or to the database. The recommendations arrive from one
//! service and the library from another, and what has to be got right is the arithmetic between
//! them: which names are already owned, which suggestion came up under more than one thing
//! listened to, and in what order the survivors should be read.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::js;
use crate::credit::split_credit;
use crate::text::{fold_for_match, trim_js};

/// An artist some service thinks goes with something already listened to (Candidate). The score
/// is the service's own number, comparable within one seed and not across seeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub mbid: String,
    pub name: String,
    pub score: f64,
}

/// A seed and what came back for it, kept together so the weight can be used (Suggested). The
/// weight, between 0 and 1, is how much the seed counts: the artist listened to most should pull
/// harder than the fifth one down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub struct Suggested {
    pub seed: String,
    pub weight: f64,
    pub candidates: Vec<Candidate>,
}

/// One suggestion, with every seed that led here, best first (Suggestion). Two is a much
/// stronger signal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub struct Suggestion {
    pub mbid: String,
    pub name: String,
    pub because: Vec<String>,
    pub score: f64,
}

/// Within one seed the service's scores are a long tail, the top match ten times the tenth: rank
/// is used instead, first place worth 1 and the rest falling away gently enough that the
/// twentieth still counts for something (worth).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
fn worth(rank: usize) -> f64 {
    1. / (1. + rank as f64 * 0.35)
}

/// The suggestions, best first, with what is already owned taken out (rankSuggestions). A
/// candidate several seeds agree on is scored above one a single seed loved, because the first is
/// a direction and the second a neighbour. `owned` holds folded names ([owned_artists]), which is
/// what stops `Sigur Rós` being recommended to somebody who has `Sigur Ros`.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn rank_suggestions(suggested: &[Suggested], owned: &HashSet<String>, limit: usize) -> Vec<Suggestion> {
    struct Merged {
        mbid: String,
        name: String,
        score: f64,
        seen: Vec<(String, f64)>,
    }
    let mut merged: Vec<Merged> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for Suggested { seed, weight, candidates } in suggested {
        for (rank, candidate) in candidates.iter().enumerate() {
            if candidate.mbid.is_empty() || trim_js(&candidate.name).is_empty() {
                continue;
            }
            if owned.contains(&fold_for_match(&candidate.name)) {
                continue;
            }
            let gain = weight * worth(rank);
            match at.get(&candidate.mbid) {
                Some(&index) => {
                    merged[index].score += gain;
                    merged[index].seen.push((seed.clone(), gain));
                }
                None => {
                    at.insert(candidate.mbid.clone(), merged.len());
                    merged.push(Merged {
                        mbid: candidate.mbid.clone(),
                        name: candidate.name.clone(),
                        score: gain,
                        seen: vec![(seed.clone(), gain)],
                    });
                }
            }
        }
    }

    // By the name as it is spelled where two score the same: an order that is the same on every
    // machine, whatever language it is in.
    merged.sort_by(|left, right| js::by_difference(right.score - left.score).then_with(|| js::order(&left.name, &right.name)));
    merged.truncate(limit);
    merged
        .into_iter()
        .map(|Merged { mbid, name, score, mut seen }| {
            seen.sort_by(|left, right| js::by_difference(right.1 - left.1));
            // One seed can only lead here once, but two seeds spelled differently are two reasons
            // and both are worth saying.
            let mut because: Vec<String> = Vec::new();
            for (seed, _) in seen {
                if !because.contains(&seed) {
                    because.push(seed);
                }
            }
            Suggestion { mbid, name, because, score }
        })
        .collect()
}

/// Every artist name the library already has, folded for comparison (ownedArtists): the credit as
/// written, and each name in it, since somebody who is only ever a guest in this library is still
/// somebody whose music is already here. From the library rather than the listening history: a
/// record owned and never played is still owned.
pub fn owned_artists<'a>(artists: impl IntoIterator<Item = Option<&'a str>>) -> HashSet<String> {
    let mut owned = HashSet::new();
    for artist in artists {
        let names = std::iter::once(artist.unwrap_or("").to_string()).chain(split_credit(artist, None));
        for name in names {
            let folded = fold_for_match(&name);
            if !folded.is_empty() {
                owned.insert(folded);
            }
        }
    }
    owned
}

/// How much each seed counts, from how much it was listened to (weighSeeds): shares of the most
/// listened to, flattened by the square root, so that a favourite at four times the next one does
/// not take four times the say. With nothing listened to, all alike. The weights, in order.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn weigh_seeds<T>(seeds: &[T], total_seconds: impl Fn(&T) -> f64) -> Vec<f64> {
    let top = seeds.iter().map(&total_seconds).fold(0., js::max);
    if top <= 0. {
        return vec![1.; seeds.len()];
    }
    seeds.iter().map(|seed| (total_seconds(seed) / top).sqrt()).collect()
}
