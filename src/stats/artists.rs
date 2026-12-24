//! Counting listens by artist when a listen can have more than one: the phone's
//! src/lib/stats/artists.ts. Each name in a credit, and each guest its title names, is given the
//! whole listen: four minutes of `Eminem, Rihanna` are four minutes of Eminem and four of
//! Rihanna, so the artists' minutes do not add up to the minutes listened, and are not meant to.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::credit::{Verdicts, names_on};
use crate::order::compare_names;
use crate::text::fold_for_match;

/// One credit's listens to one track (CreditListens).
#[derive(Debug, Clone, PartialEq)]
pub struct CreditListens {
    pub artist: String,
    /// What the track was called when it was played, for the guests it names.
    pub title: Option<String>,
    pub track_id: String,
    pub plays: i64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistTally {
    /// Unique in the list, and the name as it was first met.
    pub key: String,
    pub label: String,
    pub play_count: i64,
    pub total_seconds: f64,
    /// Whichever of theirs was played most, to borrow a cover from.
    pub sample: Option<String>,
}

/// Which comes first in a chart: the most played, or the most listened to (RankBy). Stats ranks
/// by plays, the recap by time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankBy {
    Plays,
    // The recap's, which is still to come; the tests hold the order to the phone's already.
    #[cfg_attr(not(test), allow(dead_code))]
    Time,
}

/// Heaviest first, by [by], the other measure breaking a tie (heavier).
pub fn heavier(by: RankBy, a: (i64, f64), b: (i64, f64)) -> Ordering {
    let plays = b.0.cmp(&a.0);
    let seconds = b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal);
    match by {
        RankBy::Time => seconds.then(plays),
        RankBy::Plays => plays.then(seconds),
    }
}

/// The same order in SQL, for rows that count `playCount` and `totalSeconds` (heavierInSql).
pub fn heavier_in_sql(by: RankBy) -> &'static str {
    match by {
        RankBy::Time => "totalSeconds DESC, playCount DESC",
        RankBy::Plays => "playCount DESC, totalSeconds DESC",
    }
}

struct Running {
    label: String,
    plays: i64,
    seconds: f64,
    /// Each track's share, in the order first met.
    tracks: Vec<(String, i64, f64)>,
}

/// The most listened-to artists, each credited with every listen they are on (tallyArtists):
/// names matched folded, the spelling with the most listens behind it kept. Who a listen names is
/// its credit's artists, as the catalogues have said ([verdicts]), then the guests its title names.
pub fn tally_artists(rows: &[CreditListens], verdicts: &Verdicts, limit: usize, by: RankBy) -> Vec<ArtistTally> {
    let mut artists: Vec<Running> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    // Heaviest first, so the spelling that is kept is the commonest one.
    let mut ordered: Vec<&CreditListens> = rows.iter().collect();
    ordered.sort_by(|a, b| b.plays.cmp(&a.plays).then(b.seconds.partial_cmp(&a.seconds).unwrap_or(Ordering::Equal)));

    for row in ordered {
        let mut counted = HashSet::new();
        for name in names_on(Some(&row.artist), row.title.as_deref(), verdicts) {
            let key = fold_for_match(&name);
            // Once per listen even if they are named twice, or in both places.
            if key.is_empty() || !counted.insert(key.clone()) {
                continue;
            }
            let index = *at.entry(key).or_insert_with(|| {
                artists.push(Running { label: name.clone(), plays: 0, seconds: 0.0, tracks: Vec::new() });
                artists.len() - 1
            });
            let artist = &mut artists[index];
            artist.plays += row.plays;
            artist.seconds += row.seconds;
            match artist.tracks.iter_mut().find(|(id, _, _)| *id == row.track_id) {
                Some(track) => {
                    track.1 += row.plays;
                    track.2 += row.seconds;
                }
                None => artist.tracks.push((row.track_id.clone(), row.plays, row.seconds)),
            }
        }
    }

    artists.sort_by(|a, b| heavier(by, (a.plays, a.seconds), (b.plays, b.seconds)).then_with(|| compare_names(&a.label, &b.label)));
    artists
        .into_iter()
        .take(limit)
        .map(|artist| {
            let mut sample = None;
            let mut best = (-1, -1.0);
            for (id, plays, seconds) in &artist.tracks {
                if *plays > best.0 || (*plays == best.0 && *seconds > best.1) {
                    sample = Some(id.clone());
                    best = (*plays, *seconds);
                }
            }
            ArtistTally { key: artist.label.clone(), label: artist.label, play_count: artist.plays, total_seconds: artist.seconds, sample }
        })
        .collect()
}

/// How many different artists a set of listens names between them (countArtists).
pub fn count_artists<'a>(listens: impl IntoIterator<Item = (&'a str, Option<&'a str>)>, verdicts: &Verdicts) -> usize {
    let mut names = HashSet::new();
    for (artist, title) in listens {
        for name in names_on(Some(artist), title, verdicts) {
            let key = fold_for_match(&name);
            if !key.is_empty() {
                names.insert(key);
            }
        }
    }
    names.len()
}
