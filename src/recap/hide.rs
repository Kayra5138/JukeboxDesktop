//! What a few letters find to keep off the recap (stats/hideSearch.ts): looked for in the whole
//! library and added, not picked from what the charts show already.

use std::collections::HashSet;

use crate::credit::split_credit;
use crate::text::fold_for_match;

/// How many letters are typed before anything is looked for: one finds half the library (LEAST).
const LEAST: usize = 2;
/// How many of each are shown (`most`).
const MOST_ARTISTS: usize = 3;
const MOST_SONGS: usize = 6;

/// A song of the library as it is looked for: its id, name and credit.
pub struct Song<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub artist: Option<&'a str>,
}

/// Something found to keep off the recap: a song by its id, or an artist by name (HideMatch).
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Song { id: String, title: String, artist: Option<String> },
    Artist { name: String },
}

/// The artists and songs [query] finds (hideMatches): artists first, by every name of every
/// credit, then songs by their name or their credit; what is hidden already left out ([songs] by
/// id, [artists] by name), and a name that begins with the letters before one that has them
/// inside. Names the same rank are in the library's own order, which stands in for JavaScript's
/// localeCompare.
pub fn hide_matches(query: &str, tracks: &[Song], songs: &[String], artists: &[String]) -> Vec<Found> {
    let wanted = fold_for_match(query).trim().to_string();
    if wanted.chars().count() < LEAST {
        return Vec::new();
    }
    let gone_songs: HashSet<&str> = songs.iter().map(String::as_str).collect();
    let gone_artists: HashSet<String> = artists.iter().map(|name| fold_for_match(name)).collect();
    let rank = |text: &str| usize::from(!text.starts_with(&wanted));

    let mut found_artists: Vec<(String, String)> = Vec::new();
    for track in tracks {
        for name in split_credit(track.artist, None) {
            let key = fold_for_match(&name);
            if key.contains(&wanted) && !gone_artists.contains(&key) && !found_artists.iter().any(|(known, _)| *known == key) {
                found_artists.push((key, name));
            }
        }
    }
    found_artists.sort_by(|(a, _), (b, _)| rank(a).cmp(&rank(b)).then_with(|| crate::order::compare_names(a, b)));

    let mut found_songs: Vec<(String, &Song)> = tracks
        .iter()
        .filter(|track| !gone_songs.contains(track.id))
        .map(|track| (fold_for_match(track.title), fold_for_match(track.artist.unwrap_or("")), track))
        .filter(|(title, by, _)| title.contains(&wanted) || by.contains(&wanted))
        .map(|(title, _, track)| (title, track))
        .collect();
    found_songs.sort_by(|(a, _), (b, _)| rank(a).cmp(&rank(b)).then_with(|| crate::order::compare_names(a, b)));

    found_artists
        .into_iter()
        .take(MOST_ARTISTS)
        .map(|(_, name)| Found::Artist { name })
        .chain(found_songs.into_iter().take(MOST_SONGS).map(|(_, track)| Found::Song {
            id: track.id.to_string(),
            title: track.title.to_string(),
            artist: track.artist.map(str::to_string),
        }))
        .collect()
}
