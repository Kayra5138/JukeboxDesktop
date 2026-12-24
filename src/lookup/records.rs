//! Which cover a song can take from the rest of its record, and the names a record goes by (the
//! phone's metadata/covers.ts): a run of lookups gives a song the cover its neighbours on the
//! record already have before anything is searched for, searches once for a record and not once
//! for each of its songs, and gives one search's cover to the whole record. The rules are the
//! phone's, all of them on the cautious side: the record is the album a song is shown under with
//! the album artist it is shown with; a song that names no record has no neighbours; only a cover
//! the app holds a copy of counts; where the neighbours disagree, the cover most of them have, the
//! first seen between equals; a record known only by its name gives nothing to a song by somebody
//! other than the artist most of it is by, unless nobody is most of it.

use std::collections::HashMap;

use crate::albums::{album_key, artist_key};
use crate::covers::held;
use crate::details::edit;
use crate::details::store::Row;
use crate::library::Track;
use crate::text::{fold_for_match, trim_js};

/// What separates a record's name from its artist in a key (albums.rs BETWEEN).
const BETWEEN: char = '\u{1f}';

/// The record's name a key was made from (nameOfKey).
pub fn name_of_key(key: &str) -> &str {
    key.split(BETWEEN).next().unwrap_or(key)
}

/// The record a song is shown on (albumShown), from its file and its row.
pub fn album_shown(track: &Track, row: Option<&Row>) -> Option<String> {
    edit::album_shown(&crate::details::file_says(track), row)
}

/// What groups a song with the rest of its record, or None where it names none (recordKey).
pub fn record_key(track: &Track, row: Option<&Row>) -> Option<String> {
    let file = crate::details::file_says(track);
    let name = edit::album_shown(&file, row).unwrap_or_default();
    if trim_js(&name).is_empty() {
        return None;
    }
    Some(album_key(&name, edit::album_artist_shown(&file, row).as_deref()))
}

/// The key of a record known only by the name a catalogue gave it (`recordKey({ album }, null)`).
pub fn named_key(album: &str) -> Option<String> {
    (!trim_js(album).is_empty()).then(|| album_key(album, None))
}

/// The artist a song is shown under, as the merge has it: an edit's first, the file's, a
/// lookup's (artistShown).
pub fn artist_shown(track: &Track, row: Option<&Row>) -> Option<String> {
    match row {
        None => track.artist.clone(),
        Some(row) if row.not_found() => track.artist.clone(),
        Some(row) if row.manual() => row.artist.clone().or_else(|| track.artist.clone()),
        Some(row) => track.artist.clone().or_else(|| row.artist.clone()),
    }
}

/// The cover the app holds for a song: its row's own picture, or else the one its record gave
/// it; a note that nothing was found has none of its own, and one taken off by hand none at all
/// (heldCover).
pub fn held_cover(row: Option<&Row>, shared: Option<&str>) -> Option<String> {
    if let Some(row) = row.filter(|row| !row.not_found() && held::is_stored(row.artwork_url.as_deref())) {
        return row.artwork_url.clone();
    }
    if row.is_some_and(|row| row.cover_removed_at.is_some()) {
        return None;
    }
    shared.filter(|shared| held::is_stored(Some(shared))).map(str::to_string)
}

/// The covers each record's songs have, counted, and who each record is by (CoverIndex).
#[derive(Default)]
pub struct CoverIndex {
    /// Each record's covers in the order they were met, with how many songs wear each.
    held: HashMap<String, Vec<(String, usize)>>,
    /// Who each record's songs are by, counted over all of them, in the order met; and how many.
    by: HashMap<String, (Vec<(String, usize)>, usize)>,
}

impl CoverIndex {
    /// The index of [tracks] as their [rows] and the covers their records [shared] show them
    /// (coverIndex).
    pub fn of(tracks: &[Track], rows: &HashMap<String, Row>, shared: &HashMap<String, String>) -> CoverIndex {
        let mut index = CoverIndex::default();
        for track in tracks {
            let row = rows.get(&track.id);
            let Some(key) = record_key(track, row) else { continue };
            let (counts, total) = index.by.entry(key.clone()).or_default();
            *total += 1;
            let who = artist_key(artist_shown(track, row).as_deref());
            if !who.is_empty() {
                match counts.iter_mut().find(|(name, _)| *name == who) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((who, 1)),
                }
            }
            if let Some(cover) = held_cover(row, shared.get(&track.id).map(String::as_str)) {
                index.add(&key, &cover);
            }
        }
        index
    }

    /// One more song of the record has this cover.
    pub fn add(&mut self, key: &str, uri: &str) {
        let covers = self.held.entry(key.to_string()).or_default();
        match covers.iter_mut().find(|(said, _)| said == uri) {
            Some((_, count)) => *count += 1,
            None => covers.push((uri.to_string(), 1)),
        }
    }

    /// Whether a song by [artist] may wear a cover of the record known by [key] at all; None is
    /// the phone's `undefined`, a song nobody asked about (fits).
    pub fn fits(&self, key: &str, artist: Option<Option<&str>>) -> bool {
        let Some(artist) = artist else { return true };
        // A record with an album artist is that artist's, whoever sings.
        if name_of_key(key) != key {
            return true;
        }
        let Some((counts, total)) = self.by.get(key) else { return true };
        let mut most = 0;
        let mut leader = "";
        for (who, count) in counts {
            if *count > most {
                most = *count;
                leader = who;
            }
        }
        // Nobody on more than half of them: a compilation, whose cover is everybody's.
        if most * 2 <= *total {
            return true;
        }
        artist_key(artist) == leader
    }

    /// The cover most songs of the record have, or None where none has one or a song by
    /// [artist] may not wear it (pick).
    pub fn pick(&self, key: &str, artist: Option<Option<&str>>) -> Option<String> {
        if !self.fits(key, artist) {
            return None;
        }
        let mut best: Option<&str> = None;
        let mut most = 0;
        for (uri, count) in self.held.get(key).into_iter().flatten() {
            if *count > most {
                best = Some(uri);
                most = *count;
            }
        }
        best.map(str::to_string)
    }
}

/// The order a run takes its songs in: each record's songs together, the record where its first
/// song stood, the rest brought up to join it, and songs that name no record where they were
/// (byRecord).
pub fn by_record<T>(items: Vec<T>, key_of: impl Fn(&T) -> Option<String>) -> Vec<T> {
    let mut first: HashMap<String, usize> = HashMap::new();
    let mut placed: Vec<(usize, usize, T)> = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let at = match key_of(&item) {
                Some(key) => *first.entry(key).or_insert(index),
                None => index,
            };
            (at, index, item)
        })
        .collect();
    placed.sort_by_key(|(at, index, _)| (*at, *index));
    placed.into_iter().map(|(_, _, item)| item).collect()
}

/// A record's name without what a shop adds to say which pressing it is, still as it was
/// written (withoutEdition): `Ruins - Single` and `Ruins (Deluxe Edition)` are `Ruins`.
pub fn without_edition(name: &str) -> String {
    use std::sync::LazyLock;
    static SINGLE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\s+-\s+(single|ep)\s*$").expect("the phone's pattern"));
    static BRACKET: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\s*[(\[][^)\]]*[)\]]\s*$").expect("the phone's pattern"));
    let once = SINGLE.replace(name, "");
    trim_js(&BRACKET.replace(&once, "")).to_string()
}

fn plain_record_name(name: &str) -> String {
    fold_for_match(&without_edition(name))
}

/// Whether two catalogues are naming the same record (sameRecordName).
pub fn same_record_name(left: Option<&str>, right: Option<&str>) -> bool {
    let (Some(left), Some(right)) = (left.filter(|l| !l.is_empty()), right.filter(|r| !r.is_empty())) else { return false };
    let one = plain_record_name(left);
    !one.is_empty() && one == plain_record_name(right)
}
