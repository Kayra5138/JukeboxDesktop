//! The library by who made it, the phone's way (src/lib/media/artists.ts): a song under every
//! artist it names (its credit taken apart as everywhere, credit.rs), a record's album artist
//! having the whole record; the songs that name nobody under one heading at the end.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

use crate::albums::{Album, albums_of, sort_albums};
use crate::credit::{Verdicts, names_on};
use crate::library::Track;
use crate::order::{SortOrder, added_of, compare_names, latest_of, sort_tracks};
use crate::text::fold_for_match;

/// Where the songs that name nobody are kept: no folded name can be this.
pub const UNKNOWN_ARTIST: &str = "?";

#[derive(Debug, Clone)]
pub struct Artist {
    /// Unique within a library, what their page is opened with.
    pub key: String,
    pub name: String,
    /// Everything they are credited on, by title.
    pub tracks: Vec<Track>,
    /// The records those are on: whole where all its songs are theirs, else their part.
    pub albums: Vec<Album>,
}

impl Artist {
    /// The songs whose one cover stands for them (sleeve): their first record's, else their own;
    /// the nearest thing to a picture of them the library holds.
    pub fn sleeve(&self) -> &[Track] {
        self.albums.first().map_or(&self.tracks[..], |album| &album.tracks[..])
    }
}

/// The orders of artists (ArtistSort): by name, by how many songs, by how often listened to,
/// by their newest song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistSort {
    Name,
    Tracks,
    Played,
    Added,
}

impl ArtistSort {
    pub const ALL: [ArtistSort; 4] = [ArtistSort::Name, ArtistSort::Tracks, ArtistSort::Played, ArtistSort::Added];

    /// The order a press lands on, round from the last to the first (nextArtistSort).
    pub fn next(self) -> ArtistSort {
        let at = Self::ALL.iter().position(|&o| o == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// As the phone's setting writes it (library:sort:artists).
    pub fn word(self) -> &'static str {
        match self {
            ArtistSort::Name => "name",
            ArtistSort::Tracks => "tracks",
            ArtistSort::Played => "played",
            ArtistSort::Added => "added",
        }
    }

    pub fn from_word(word: &str) -> ArtistSort {
        Self::ALL.into_iter().find(|o| o.word() == word).unwrap_or(ArtistSort::Name)
    }
}

/// Each artist's songs as they are gathered: the songs, and each spelling of their name with
/// how many songs use it, in the order met.
#[derive(Default)]
struct Gathering {
    tracks: Vec<Track>,
    ids: HashSet<String>,
    spellings: Vec<(String, usize)>,
}

/// The songs under every artist each names (artistsOf); [unknown] is what the heading of those
/// that name nobody is called.
pub fn artists_of(tracks: &[Track], verdicts: &Verdicts, unknown: &str) -> Vec<Artist> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Gathering> = HashMap::new();
    let mut file = |key: &str, name: &str, track: &Track| {
        let group = groups.entry(key.to_string()).or_insert_with(|| {
            order.push(key.to_string());
            Gathering::default()
        });
        if !group.ids.insert(track.id.clone()) {
            return;
        }
        group.tracks.push(track.clone());
        match group.spellings.iter_mut().find(|(s, _)| s == name) {
            Some(held) => held.1 += 1,
            None => group.spellings.push((name.to_string(), 1)),
        }
    };
    for track in tracks {
        let mut counted: HashSet<String> = HashSet::new();
        for name in names_on(track.artist.as_deref(), Some(&track.title), verdicts) {
            let key = fold_for_match(&name);
            if key.is_empty() || !counted.insert(key.clone()) {
                continue;
            }
            file(&key, name.trim(), track);
        }
        if counted.is_empty() {
            file(UNKNOWN_ARTIST, unknown, track);
        }
    }
    // Records once, for the whole library: which record a song is on takes the rest to know.
    let records = albums_of(tracks);
    let mut record_of: HashMap<&str, usize> = HashMap::new();
    for (at, album) in records.iter().enumerate() {
        for track in &album.tracks {
            record_of.insert(&track.id, at);
        }
        let Some(album_artist) = album.album_artist.as_deref().filter(|_| !album.compilation) else { continue };
        for name in names_on(Some(album_artist), None, verdicts) {
            let key = fold_for_match(&name);
            if key.is_empty() {
                continue;
            }
            for track in &album.tracks {
                file(&key, name.trim(), track);
            }
        }
    }

    let mut artists: Vec<Artist> = order
        .into_iter()
        .map(|key| {
            let group = groups.remove(&key).unwrap_or_default();
            // The spelling most use, the first met on a draw.
            let mut name = String::new();
            let mut most = 0;
            for (spelling, count) in &group.spellings {
                if *count > most {
                    name = spelling.clone();
                    most = *count;
                }
            }
            let mut met: HashSet<usize> = HashSet::new();
            let mut theirs = Vec::new();
            for track in &group.tracks {
                let Some(&at) = record_of.get(track.id.as_str()) else { continue };
                if !met.insert(at) {
                    continue;
                }
                let album = &records[at];
                if album.tracks.iter().all(|t| group.ids.contains(&t.id)) {
                    theirs.push(album.clone());
                } else {
                    let tracks = album.tracks.iter().filter(|t| group.ids.contains(&t.id)).cloned().collect();
                    theirs.push(Album { tracks, ..album.clone() });
                }
            }
            sort_albums(&mut theirs, SortOrder::Name, &HashMap::new());
            let mut tracks = group.tracks;
            sort_tracks(&mut tracks, SortOrder::Name, &HashMap::new());
            Artist { key, name, tracks, albums: theirs }
        })
        .collect();
    artists.sort_by(by_name);
    artists
}

/// Two artists by name, nobody last, then by key (byName).
fn by_name(left: &Artist, right: &Artist) -> std::cmp::Ordering {
    (left.key == UNKNOWN_ARTIST)
        .cmp(&(right.key == UNKNOWN_ARTIST))
        .then_with(|| compare_names(&left.name, &right.name))
        .then_with(|| left.key.cmp(&right.key))
}

/// The artists in [order] (sortArtists): by the sum of [plays] of their songs, how many songs,
/// or their newest; nobody last whatever is asked, a draw settled by name.
pub fn sort_artists<A: Borrow<Artist> + Clone>(artists: &mut [A], order: ArtistSort, plays: &HashMap<String, i64>) {
    if order == ArtistSort::Name {
        artists.sort_by(|l, r| by_name(l.borrow(), r.borrow()));
        return;
    }
    let weigh = |artist: &Artist| -> Option<i64> {
        match order {
            ArtistSort::Tracks => Some(artist.tracks.len() as i64),
            ArtistSort::Added => latest_of(artist.tracks.iter().map(added_of)),
            _ => Some(artist.tracks.iter().map(|t| plays.get(&t.id).copied().unwrap_or(0)).sum()),
        }
    };
    // Weighed once each rather than inside the comparison.
    let mut weighed: Vec<(Option<i64>, A)> = artists.iter().map(|a| (weigh(a.borrow()), a.clone())).collect();
    weighed.sort_by(|(lw, l), (rw, r)| {
        let (l, r) = (l.borrow(), r.borrow());
        (l.key == UNKNOWN_ARTIST)
            .cmp(&(r.key == UNKNOWN_ARTIST))
            .then(lw.is_none().cmp(&rw.is_none()))
            .then(rw.unwrap_or(0).cmp(&lw.unwrap_or(0)))
            .then_with(|| by_name(l, r))
    });
    for (slot, (_, artist)) in artists.iter_mut().zip(weighed) {
        *slot = artist;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::phone::{data, ids, music_and_tapes, strings};

    /// The phone's own artists of a library made to try them (data/library.json): a song under
    /// everyone it names, guests in its title too, an album artist's whole record, those naming
    /// nobody last; and the orders by songs, by listening and by what is newest.
    #[test]
    fn gathers_artists_as_the_phone_does() {
        let (music, _) = music_and_tapes();
        let artists = artists_of(&music, &Verdicts::default(), "Unknown artist");
        let phone = data();
        let theirs = phone["artists"].as_array().unwrap();
        let keys: Vec<&str> = artists.iter().map(|a| a.key.as_str()).collect();
        let phone_keys: Vec<&str> = theirs.iter().map(|a| a["key"].as_str().unwrap()).collect();
        assert_eq!(keys, phone_keys);
        for (ours, theirs) in artists.iter().zip(theirs) {
            assert_eq!(ours.name, theirs["name"].as_str().unwrap(), "{}", ours.key);
            assert_eq!(ids(&ours.tracks), strings(&theirs["tracks"]), "{}", ours.key);
            let albums: Vec<(String, Vec<String>)> = ours.albums.iter().map(|a| (a.key.clone(), ids(&a.tracks))).collect();
            let phone_albums: Vec<(String, Vec<String>)> = theirs["albums"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| (a["key"].as_str().unwrap().to_string(), strings(&a["tracks"])))
                .collect();
            assert_eq!(albums, phone_albums, "{}", ours.key);
        }
        let plays: HashMap<String, i64> = phone["plays"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_i64().unwrap()))
            .collect();
        for (order, key) in [(ArtistSort::Tracks, "artistsByTracks"), (ArtistSort::Played, "artistsByPlayed"), (ArtistSort::Added, "artistsByAdded")] {
            let mut sorted = artists.clone();
            sort_artists(&mut sorted, order, &plays);
            let keys: Vec<String> = sorted.iter().map(|a| a.key.clone()).collect();
            assert_eq!(keys, strings(&phone[key]), "{key}");
        }
    }
}
