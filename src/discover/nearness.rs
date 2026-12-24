//! How near one artist is to another, from two witnesses that do not know of each other (the
//! phone's discover/nearness.ts).
//!
//! The first is ListenBrainz: how often two artists turned up in one sitting. It is what people
//! did, and it has a fault that was the whole of what was wrong with Discover's lists: everybody
//! shares sittings with the artists everybody plays, so the raw count puts Coldplay beside
//! anything. Divided by how many people play the neighbour at all, it is how much likelier
//! somebody is to play the neighbour for playing this artist, which is what "similar" was meant
//! to mean. The second is Deezer's own list of related artists: a shop's opinion, in order. It
//! knows small and recent artists ListenBrainz has too few listens for. Either is believed alone;
//! both together are believed more. Arithmetic only.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::deezer::DeezerArtist;
use super::js;
use super::policy::Popularity;
use super::rank::Candidate;

/// How hard being well known is counted against a neighbour: the exponent on the neighbour's
/// listeners (ALPHA). At nought it is the raw count and the megastars; at one it is pure lift and
/// the nearest are artists a few hundred people play. The setting somebody chose for songs is
/// taken to mean the same of artists.
pub fn alpha(popularity: Popularity) -> f64 {
    match popularity {
        Popularity::Known => 0.35,
        Popularity::Any => 0.6,
        Popularity::Deep => 0.85,
    }
}

/// A neighbour that shared less than this share of the nearest's sittings is a coincidence.
pub const SCORE_FLOOR: f64 = 0.12;
/// Fewer listeners than this and the division is noise: three people with one odd habit.
pub const USERS_FLOOR: f64 = 300.;
/// How many of an artist's neighbours are kept from each witness.
pub const NEIGHBOURS_KEPT: usize = 30;
/// How far one witness alone is believed, out of one.
pub const WITNESS: f64 = 0.8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListenedNear {
    pub mbid: String,
    pub name: String,
    pub near: f64,
}

/// ListenBrainz's neighbours of one artist, nearest first, each from nought to one: one is the
/// nearest of all once fame has been taken out (listenedNear). With no listener counts at all,
/// that request having failed, the raw score is used; a worse order is better than none. With
/// counts for some, a neighbour without one is left out: too little played to say anything
/// about, or not a performer at all (the index holds songwriters and producers too).
pub fn listened_near(rows: &[Candidate], users: &HashMap<String, f64>, popularity: Popularity) -> Vec<ListenedNear> {
    let strongest = js::max_from_zero(rows.iter().map(|row| row.score));
    if strongest <= 0. {
        return Vec::new();
    }
    let blind = users.is_empty();
    let mut lifted: Vec<(String, String, f64)> = rows
        .iter()
        .filter(|row| row.score >= SCORE_FLOOR * strongest)
        .map(|row| (row, users.get(&row.mbid).copied().unwrap_or(0.)))
        .filter(|(_, heard)| blind || *heard >= USERS_FLOOR)
        .map(|(row, heard)| {
            let lift = if blind { row.score } else { row.score / heard.powf(alpha(popularity)) };
            (row.mbid.clone(), row.name.clone(), lift)
        })
        .collect();
    lifted.sort_by(|left, right| js::by_difference(right.2 - left.2).then_with(|| js::order(&left.0, &right.0)));
    lifted.truncate(NEIGHBOURS_KEPT);
    let top = lifted.first().map_or(0., |entry| entry.2);
    if !(top > 0.) {
        return Vec::new();
    }
    lifted.into_iter().map(|(mbid, name, lift)| ListenedNear { mbid, name, near: lift / top }).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FiledNear {
    pub artist: DeezerArtist,
    pub near: f64,
}

/// Deezer's related artists as nearness: one for the first, falling by a twentieth a place
/// (filedNear).
pub fn filed_near(rows: &[DeezerArtist]) -> Vec<FiledNear> {
    rows.iter().take(20).enumerate().map(|(index, artist)| FiledNear { artist: artist.clone(), near: 1. - index as f64 / 20. }).collect()
}

/// What the two say together (together): each a chance of being right, worth eight tenths at its
/// surest, the two taken as independent. An artist only one of them names can reach 0.8, one
/// both name first 0.96, and a weak mention by the second still lifts a strong one by the first.
pub fn together(listened: f64, filed: f64) -> f64 {
    1. - (1. - WITNESS * listened) * (1. - WITNESS * filed)
}

/// [places] shared out by weight, in whole places, by largest remainder (sharePlaces): each
/// weight's exact share rounded down and the places left over to whoever lost most by the
/// rounding, ties to the earlier, which is the heavier. Somebody with no weight gets nothing.
pub fn share_places(weights: &[f64], places: usize) -> Vec<usize> {
    let total = weights.iter().fold(0., |sum, &weight| sum + js::max(0., weight));
    if !(total > 0.) || places == 0 {
        return vec![0; weights.len()];
    }
    let exact: Vec<f64> = weights.iter().map(|&weight| places as f64 * js::max(0., weight) / total).collect();
    let mut given: Vec<usize> = exact.iter().map(|share| share.floor() as usize).collect();
    let mut left = places as i64 - given.iter().sum::<usize>() as i64;
    let mut order: Vec<(usize, f64)> = exact.iter().enumerate().map(|(index, share)| (index, share - given[index] as f64)).collect();
    order.sort_by(|a, b| js::by_difference(b.1 - a.1).then(a.0.cmp(&b.0)));
    for (index, _) in order {
        if left <= 0 {
            break;
        }
        if exact[index] <= 0. {
            continue;
        }
        given[index] += 1;
        left -= 1;
    }
    given
}
