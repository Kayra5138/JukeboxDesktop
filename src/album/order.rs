//! The library's tracks of a record put in the record's order (the phone's lib/album/order.ts):
//! each given the number, and on a record of more than one disc the disc, of its place on the list
//! read for it, as a correction of its own, kept to be undone while the page is open.
//!
//! Only off a list the library's own tracks vouch for, and never over a number somebody gave a
//! track by hand: one this did is the app's to change again.

use std::collections::HashSet;

use serde_json::Value;

use super::fetch::on_record;
use super::placement::{placement_of, slot_of};
use crate::details::store::Row;

/// Where the list was read off, what vouches for it, and its tracks' places with the library's
/// track at each.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    pub youtube: bool,
    /// For a playlist: whether the library's tracks vouch for it (not one taken on trust).
    pub by_tracks: bool,
    pub covered: usize,
    pub discs: usize,
    pub tracks: Vec<(u32, u32, Option<String>)>,
}

/// One track given a place, and what its row said before, to be undone by.
#[derive(Debug, Clone, PartialEq)]
pub struct Move {
    pub track_id: String,
    pub track_number: i64,
    pub disc_number: Option<i64>,
    pub was: Was,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Was {
    pub status: Option<String>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
}

/// Whether the list may put the library's tracks in its order (vouchedFor): the library's tracks
/// found on it, off MusicBrainz or a playlist they vouch for.
pub fn vouched_for(list: &Listing) -> bool {
    list.covered > 0 && (!list.youtube || list.by_tracks)
}

/// A track at a place, as a word (placedKey).
pub fn placed_key(track_id: &str, disc: Option<i64>, track: i64) -> String {
    format!("{track_id}@{}", slot_of(disc.and_then(|d| u32::try_from(d).ok()), u32::try_from(track).unwrap_or(0)))
}

/// The places downloads of record [album] gave their songs (placedByApp): the app's own numbers.
pub fn placed_by_app(jobs: &[Value], album: &str) -> HashSet<String> {
    jobs.iter()
        .filter(|job| job.get("status").and_then(Value::as_str) == Some("done"))
        .filter_map(|job| {
            let track = job.get("trackId").and_then(Value::as_str)?;
            let place = job.get("video").and_then(placement_of)?;
            on_record(&place, album).then(|| placed_key(track, place.disc.map(i64::from), i64::from(place.track)))
        })
        .collect()
}

/// The library's tracks on [list] not at their place on it (outOfPlace), with where they go: a
/// track numbered by hand left alone unless the number is one the app gave ([own]).
pub fn out_of_place(list: &Listing, owned: &[(String, Option<u32>, Option<u32>)], row_of: &dyn Fn(&str) -> Option<Row>, own: &HashSet<String>) -> Vec<Move> {
    if !vouched_for(list) {
        return Vec::new();
    }
    let several = list.discs > 1;
    let mut moves = Vec::new();
    for (disc, position, have) in &list.tracks {
        let Some(have) = have else { continue };
        let Some((id, number, own_disc)) = owned.iter().find(|(id, _, _)| id == have) else { continue };
        let own_disc = own_disc.map(i64::from);
        let disc_fits = own_disc.unwrap_or(1) == if several { i64::from(*disc) } else { 1 };
        if *number == Some(*position) && disc_fits {
            continue;
        }
        let row = row_of(id);
        if let Some(row) = row.as_ref().filter(|row| row.manual()) {
            if let Some(number) = row.track_number {
                if !own.contains(&placed_key(id, row.disc_number, number)) {
                    continue;
                }
            }
        }
        moves.push(Move {
            track_id: id.clone(),
            track_number: i64::from(*position),
            disc_number: if several { Some(i64::from(*disc)) } else if disc_fits { own_disc } else { None },
            was: Was { status: row.as_ref().map(|r| r.status.clone()), track_number: row.as_ref().and_then(|r| r.track_number), disc_number: row.as_ref().and_then(|r| r.disc_number) },
        });
    }
    moves
}
