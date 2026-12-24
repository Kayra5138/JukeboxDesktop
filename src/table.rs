//! The song table (one list of songs on every screen, the desktop's own, its
//! columns as the screen needs them; Tracks first): the columns there are, how each is laid and
//! what a press on its head sorts by, which a screen shows and how it was last sorted, kept for
//! each screen on its own.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::library::Track;
use crate::order::{added_of, canonical_label, rank_key};

/// One column: a width of its own (`fixed`, in the window's units at the phone's font scale) or
/// a share of what the fixed leave (`stretch`); figures stand at its right (`end`); whether its
/// head sorts by it, and which way first (`down_first`: the most, the newest first).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    pub key: &'static str,
    pub fixed: f32,
    pub stretch: f32,
    pub end: bool,
    pub sorts: bool,
    pub down_first: bool,
}

const fn fixed(key: &'static str, width: f32, sorts: bool, down_first: bool) -> Column {
    Column { key, fixed: width, stretch: 0., end: true, sorts, down_first }
}

const fn shared(key: &'static str, stretch: f32) -> Column {
    Column { key, fixed: 0., stretch, end: false, sorts: true, down_first: false }
}

/// Every column there is, in the order they stand.
pub const COLUMNS: [Column; 9] = [
    fixed("number", 28., false, false),
    // As wide as the cover drawn in it (Sizes.table-cover).
    Column { key: "cover", fixed: 40., stretch: 0., end: false, sorts: false, down_first: false },
    shared("title", 3.),
    shared("artist", 2.),
    shared("album", 2.),
    fixed("year", 84., true, true),
    fixed("plays", 72., true, true),
    fixed("added", 96., true, true),
    fixed("length", 56., true, false),
];

/// A column that is never taken away: the song's name.
pub const ALWAYS: &str = "title";

pub fn column(key: &str) -> Option<&'static Column> {
    COLUMNS.iter().find(|column| column.key == key)
}

/// What a screen offers and shows to begin with.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    /// Under which it is kept (`desktop:table:<name>`).
    pub name: &'static str,
    pub offered: &'static [&'static str],
    pub shown: &'static [&'static str],
}

/// Tracks: the songs of the whole library.
pub const TRACKS: Screen = Screen {
    name: "tracks",
    offered: &["cover", "title", "artist", "album", "year", "plays", "added", "length"],
    shown: &["cover", "title", "artist", "album", "length"],
};

/// A record's page: its songs in its order, numbered as it numbers them.
pub const ALBUM_PAGE: Screen = Screen {
    name: "album",
    offered: &["number", "cover", "title", "artist", "year", "plays", "added", "length"],
    shown: &["number", "title", "length"],
};

/// An artist's page: their songs, the record each is on.
pub const ARTIST_PAGE: Screen = Screen {
    name: "artist",
    offered: &["cover", "title", "artist", "album", "year", "plays", "added", "length"],
    shown: &["cover", "title", "album", "length"],
};

/// A folder's page: what is in it, whoever it is by.
pub const FOLDER_PAGE: Screen = Screen {
    name: "folder",
    offered: &["cover", "title", "artist", "album", "year", "plays", "added", "length"],
    shown: &["cover", "title", "artist", "album", "length"],
};

/// A list's page: its songs in the list's own order, which its heads do not change.
pub const LIST_PAGE: Screen = Screen {
    name: "list",
    offered: &["cover", "title", "artist", "album", "year", "plays", "added", "length"],
    shown: &["cover", "title", "artist", "album", "length"],
};

/// How a screen's table was left: the columns shown, and the column sorted by, which way.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Kept {
    pub columns: Vec<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub down: bool,
}

impl Kept {
    /// As [json] kept it for [screen]: only the columns it offers, in their own order, the name
    /// always among them; as it begins where nothing is kept.
    pub fn of(screen: &Screen, json: Option<&str>) -> Kept {
        let kept: Kept = json.and_then(|json| serde_json::from_str(json).ok()).unwrap_or_default();
        let wanted: Vec<&str> = if kept.columns.is_empty() { screen.shown.to_vec() } else { kept.columns.iter().map(String::as_str).collect() };
        let columns = COLUMNS
            .iter()
            .map(|column| column.key)
            .filter(|key| screen.offered.contains(key) && (wanted.contains(key) || *key == ALWAYS))
            .map(str::to_string)
            .collect();
        let sort = kept.sort.filter(|key| screen.offered.contains(&key.as_str()) && column(key).is_some_and(|c| c.sorts));
        Kept { columns, down: kept.down && sort.is_some(), sort }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// [key] shown or taken away; the name stays. Taken away while sorted by, sorted no longer.
    pub fn toggled(&self, key: &str) -> Kept {
        let mut next = self.clone();
        if key == ALWAYS {
            return next;
        }
        if next.columns.iter().any(|shown| shown == key) {
            next.columns.retain(|shown| shown != key);
            if next.sort.as_deref() == Some(key) {
                next.sort = None;
                next.down = false;
            }
        } else {
            next.columns.push(key.to_string());
            next.columns.sort_by_key(|shown| COLUMNS.iter().position(|column| column.key == shown));
        }
        next
    }

    /// [key]'s head pressed: sorted by it the way it goes first, the other way when it was
    /// sorted by it already.
    pub fn pressed(&self, key: &str) -> Kept {
        let Some(column) = column(key).filter(|column| column.sorts) else { return self.clone() };
        let down = if self.sort.as_deref() == Some(key) { !self.down } else { column.down_first };
        Kept { sort: Some(key.to_string()), down, ..self.clone() }
    }
}

fn name_of(text: Option<&str>) -> Vec<u32> {
    rank_key(&canonical_label(text.unwrap_or("")))
}

/// [tracks] sorted by column [key], downwards where [down]: ties by name, then artist, then
/// where it stands on its record. [plays]: how often each was listened to, by its id. Songs with
/// nothing to say in the column (no year, no date) after every one that has, either way.
pub fn sort_by(tracks: &mut [Track], key: &str, down: bool, plays: &HashMap<String, i64>) {
    let names = |track: &Track| (name_of(Some(&track.title)), name_of(track.artist.as_deref()));
    let place = |track: &Track| (track.disc.unwrap_or(1), track.track.unwrap_or(u32::MAX));
    let mut keyed: Vec<(Option<Vec<i64>>, Vec<Vec<u32>>, (u32, u32), usize)> = tracks
        .iter()
        .enumerate()
        .map(|(at, track)| {
            let figure = match key {
                "year" => track.year.map(|year| vec![i64::from(year)]),
                "plays" => Some(vec![plays.get(&track.id).copied().unwrap_or(0)]),
                "added" => added_of(track).map(|at| vec![at]),
                "length" => Some(vec![(track.duration_sec * 1000.) as i64]),
                _ => Some(Vec::new()),
            };
            let (title, artist) = names(track);
            let words = match key {
                "artist" => vec![artist, name_of(track.album.as_deref()), Vec::new(), title],
                "album" => vec![name_of(track.album.as_deref()), Vec::new(), title, artist],
                _ => vec![title, artist],
            };
            (figure, words, place(track), at)
        })
        .collect();
    keyed.sort_by(|left, right| {
        let first = match (&left.0, &right.0) {
            (Some(l), Some(r)) => l.cmp(r),
            (None, Some(_)) => return Ordering::Greater,
            (Some(_), None) => return Ordering::Less,
            (None, None) => Ordering::Equal,
        };
        let first = match key {
            "year" | "plays" | "added" | "length" => first,
            "artist" | "album" => left.1[0].cmp(&right.1[0]),
            _ => left.1.cmp(&right.1),
        };
        let first = if down { first.reverse() } else { first };
        // Between equals the record's own order: by its name, then its disc and number.
        let ties = match key {
            "artist" => left.1[1].cmp(&right.1[1]).then(left.2.cmp(&right.2)).then_with(|| left.1.cmp(&right.1)),
            "album" => left.2.cmp(&right.2).then_with(|| left.1.cmp(&right.1)),
            _ => left.1.cmp(&right.1).then(left.2.cmp(&right.2)),
        };
        first.then(ties)
    });
    let ordered: Vec<Track> = keyed.iter().map(|entry| tracks[entry.3].clone()).collect();
    tracks.clone_from_slice(&ordered);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, artist: &str, album: &str, track: u32, year: Option<i32>, seconds: f64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: Some(artist.into()),
            album: Some(album.into()),
            track: Some(track),
            year,
            duration_sec: seconds,
            ..Track::default()
        }
    }

    fn ids(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|t| t.id.as_str()).collect()
    }

    /// Kept for a screen: what it offers, in the columns' own order, the name always there; a
    /// sort by a column it does not offer, or that sorts nothing, not kept.
    #[test]
    fn a_screens_columns_are_kept_as_it_offers_them() {
        assert_eq!(Kept::of(&TRACKS, None).columns, ["cover", "title", "artist", "album", "length"]);
        let kept = Kept::of(&TRACKS, Some(r#"{"columns":["length","number","artist"],"sort":"cover","down":true}"#));
        assert_eq!(kept, Kept { columns: vec!["title".into(), "artist".into(), "length".into()], sort: None, down: false });
        assert_eq!(Kept::of(&TRACKS, Some("not json")), Kept::of(&TRACKS, None));
        let kept = Kept::of(&TRACKS, None).toggled("plays").toggled("cover").toggled("title");
        assert_eq!(kept.columns, ["title", "artist", "album", "plays", "length"]);
        assert_eq!(Kept::of(&TRACKS, Some(&kept.to_json())), kept);
    }

    /// A head pressed sorts by it the way it goes first, pressed again the other way; a column
    /// taken away while sorted by is sorted by no longer.
    /// Each page its own columns to begin with, and only those it offers.
    #[test]
    fn each_page_has_columns_of_its_own() {
        assert_eq!(Kept::of(&ALBUM_PAGE, None).columns, ["number", "title", "length"]);
        assert_eq!(Kept::of(&ARTIST_PAGE, None).columns, ["cover", "title", "album", "length"]);
        assert_eq!(Kept::of(&FOLDER_PAGE, Some(r#"{"columns":["number","title"]}"#)).columns, ["title"], "a folder has no numbers");
    }

    #[test]
    fn a_head_pressed_sorts_by_its_column() {
        let kept = Kept::of(&TRACKS, None).pressed("artist");
        assert_eq!((kept.sort.as_deref(), kept.down), (Some("artist"), false));
        assert!(kept.pressed("artist").down);
        let plays = Kept::of(&TRACKS, None).toggled("plays").pressed("plays");
        assert_eq!((plays.sort.as_deref(), plays.down), (Some("plays"), true), "the most first");
        assert_eq!(plays.toggled("plays").sort, None);
        assert_eq!(Kept::of(&TRACKS, None).pressed("cover").sort, None);
    }

    #[test]
    fn songs_are_sorted_by_a_column() {
        let library = vec![
            song("a", "Ink", "Coldplay", "Ghost Stories", 3, Some(2014), 228.),
            song("b", "Faint", "Linkin Park", "Meteora", 7, Some(2003), 162.),
            song("c", "Magic", "Coldplay", "Ghost Stories", 2, Some(2014), 285.),
            song("d", "Ägypten", "Anonymous", "Untitled", 1, None, 100.),
        ];
        let sorted = |key: &str, down: bool| {
            let mut tracks = library.clone();
            let plays = HashMap::from([("b".to_string(), 9), ("c".to_string(), 3)]);
            sort_by(&mut tracks, key, down, &plays);
            ids(&tracks).join("")
        };
        assert_eq!(sorted("title", false), "dbac", "by name, Ä with A");
        assert_eq!(sorted("title", true), "cabd");
        assert_eq!(sorted("artist", false), "dcab", "a record's songs in its order");
        assert_eq!(sorted("album", false), "cabd");
        assert_eq!(sorted("year", true), "acbd", "no year last either way");
        assert_eq!(sorted("year", false), "bacd");
        assert_eq!(sorted("plays", true), "bcda");
        assert_eq!(sorted("length", false), "dbac");
    }
}
