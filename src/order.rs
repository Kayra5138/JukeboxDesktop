//! The library's orders, the phone's (src/lib/media/sort.ts in the Android repo): by name in the
//! alphabet as Turkish reads it, or newest first by when a song came or was last played. Its
//! rules are the phone's to the letter, and the tests hold them to the phone's own sorting of
//! names chosen to try them (data/order.json, from scripts/export-phone.mjs).

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use crate::library::Track;

/// The orders a list of songs comes in (SortOrder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Name,
    Added,
    Played,
}

impl SortOrder {
    /// The order a press lands on, round from the last to the first (nextSort).
    pub fn next(self) -> SortOrder {
        match self {
            SortOrder::Name => SortOrder::Added,
            SortOrder::Added => SortOrder::Played,
            SortOrder::Played => SortOrder::Name,
        }
    }

    /// As the phone's setting writes it (library:sort), and its sign (OrderIcon).
    pub fn word(self) -> &'static str {
        match self {
            SortOrder::Name => "name",
            SortOrder::Added => "added",
            SortOrder::Played => "played",
        }
    }

    /// The order a setting means; by name for anything else (asSortOrder).
    pub fn from_word(word: &str) -> SortOrder {
        [SortOrder::Name, SortOrder::Added, SortOrder::Played].into_iter().find(|o| o.word() == word).unwrap_or(SortOrder::Name)
    }
}

/// The alphabet as Turkish reads it; q, w and x where the Latin world has them, for the anime and
/// game music a shelf is full of.
const ALPHABET: &str = "abcçdefgğhıijklmnoöpqrsştuüvwxyz";

/// Where the alphabet begins, clear of every ASCII character that is not a letter of it.
const LETTER: u32 = 0x80;

/// A name without its case, as the phone takes it off (canonicalLabel): composed, the dotted
/// capital made a plain i first (lowered as it is, it is an i with a dot of its own), lowered,
/// composed again, trimmed.
pub fn canonical_label(value: &str) -> String {
    let composed: String = value.nfc().collect::<String>().replace('İ', "i");
    composed.to_lowercase().nfc().collect::<String>().trim().to_string()
}

/// Where one character sits (rankOf): space, digits and punctuation in their ASCII order; then
/// the alphabet, a letter it does not have but recognises under an accent ranked as that
/// letter; then every other script by code point, so that at least it is stable.
fn rank_of(character: char) -> u32 {
    if let Some(at) = ALPHABET.chars().position(|letter| letter == character) {
        return LETTER + at as u32;
    }
    let bare = character.nfd().next().unwrap_or(character);
    if bare != character {
        if let Some(at) = ALPHABET.chars().position(|letter| letter == bare) {
            return LETTER + at as u32;
        }
    }
    let code = character as u32;
    if code < LETTER { code } else { LETTER + ALPHABET.chars().count() as u32 + code }
}

/// A name as the ranks of its characters (rankKey): compared as they are, the shorter of two
/// that agree as far as they go first.
pub fn rank_key(folded: &str) -> Vec<u32> {
    folded.chars().map(rank_of).collect()
}

/// Two names in the order a Turkish reader expects them (compareNames): the case taken off as
/// for grouping, then rank by rank.
pub fn compare_names(left: &str, right: &str) -> std::cmp::Ordering {
    rank_key(&canonical_label(left)).cmp(&rank_key(&canonical_label(right)))
}

/// A name as it is put in order: without its case, as ranks (rankKey of canonicalLabel).
pub fn name_key(name: &str) -> Vec<u32> {
    rank_key(&canonical_label(name))
}

/// The letters of the alphabet the library is ordered by, each filed as itself (fastLabels.ts).
const OWN: &str = "abcdefghijklmnopqrstuvwxyzçğıöşü";

/// The letter [name] is filed under in the library's order, upper case (letterLabel): `#` for
/// one that begins with anything but a letter; a letter with an accent the alphabet does not have
/// as the letter under it; the two i's apart. The heading a song stands under on the wall of
/// songs ordered by name.
pub fn letter_label(name: &str) -> String {
    let Some(first) = canonical_label(name).chars().next().filter(|c| c.is_alphabetic()) else { return "#".into() };
    let bare = first.nfd().next().unwrap_or(first);
    let letter = if OWN.contains(first) || !OWN.contains(bare) { first } else { bare };
    match letter {
        'i' => "İ".into(),
        'ı' => "I".into(),
        _ => letter.to_uppercase().collect(),
    }
}

/// `Mar 2025` for a time in milliseconds, in the [months] given and the system's own zone, as
/// JavaScript's Date reads it (monthLabel); a dash for none.
pub fn month_label(at: Option<i64>, months: &[String]) -> String {
    let Some(at) = at.filter(|&at| at != 0) else { return "—".into() };
    let when = crate::stats::clock::Calendar::here().fields(at);
    format!("{} {}", months.get(when.month as usize).map_or("", String::as_str), when.year)
}

/// The most recent of a set of dates, or None when none of them is one (latestOf): what a
/// record, an artist and a folder are dated by.
pub fn latest_of(dates: impl IntoIterator<Item = Option<i64>>) -> Option<i64> {
    dates.into_iter().flatten().max()
}

/// When a song came, in milliseconds; None where nothing can be said (a time of nought).
pub fn added_of(track: &Track) -> Option<i64> {
    Some(track.added_at).filter(|&at| at > 0)
}

/// Newest first by [left] and [right]'s dates, those with none after every one with one
/// (byDate): Equal for two with none, for the names to settle.
pub fn newest_first(left: Option<i64>, right: Option<i64>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (left, right) {
        (Some(l), Some(r)) => r.cmp(&l),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (None, None) => Ordering::Equal,
    }
}

/// The songs in [order] (sortTracks): by title, then by whoever it is by, then by id, so that no
/// two ever draw; newest first by when they came or were last played ([last_played], by id),
/// those with no date after every one with one.
pub fn sort_tracks(tracks: &mut [Track], order: SortOrder, last_played: &HashMap<String, i64>) {
    let mut keyed: Vec<(Option<i64>, [Vec<u32>; 3], usize)> = tracks
        .iter()
        .enumerate()
        .map(|(at, track)| {
            let date = match order {
                SortOrder::Name => None,
                SortOrder::Added => added_of(track),
                SortOrder::Played => last_played.get(&track.id).copied(),
            };
            let names = [
                rank_key(&canonical_label(&track.title)),
                rank_key(&canonical_label(track.artist.as_deref().unwrap_or(""))),
                rank_key(&track.id),
            ];
            (date, names, at)
        })
        .collect();
    keyed.sort_by(|(left_at, left, _), (right_at, right, _)| {
        let by_date = match order {
            SortOrder::Name => std::cmp::Ordering::Equal,
            _ => newest_first(*left_at, *right_at),
        };
        by_date.then_with(|| left.cmp(right))
    });
    let ordered: Vec<Track> = keyed.iter().map(|(_, _, at)| tracks[*at].clone()).collect();
    tracks.clone_from_slice(&ordered);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own order of names chosen to try it (data/order.json): Turkish letters and
    /// the dotted and dotless i, accents, other scripts, case, spaces, and names that tie.
    #[test]
    fn sorts_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../data/order.json")).unwrap();
        let tracks: Vec<Track> = data["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| Track {
                genre: None,
                id: t["id"].as_str().unwrap().into(),
                path: Default::default(),
                filename: String::new(),
                folder: String::new(),
                title: t["title"].as_str().unwrap().into(),
                artist: t["artist"].as_str().map(String::from),
                album: None,
                album_artist: None,
                track: None,
                duration_sec: 0.,
                size: 0,
                modified: 0,
                added_at: t["addedAt"].as_i64().unwrap_or(0),
                disc: None,
                year: None,
            })
            .collect();
        for (order, key) in [(SortOrder::Name, "byName"), (SortOrder::Added, "byAdded")] {
            let mut sorted = tracks.clone();
            sort_tracks(&mut sorted, order, &HashMap::new());
            let ids: Vec<&str> = sorted.iter().map(|t| t.id.as_str()).collect();
            let phone: Vec<&str> = data[key].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(ids, phone, "{key}");
        }
    }

    #[test]
    fn takes_the_case_off_as_the_phone_does() {
        assert_eq!(canonical_label("  İSTANBUL "), "istanbul");
        assert_eq!(canonical_label("Işık"), "işık");
    }
}
