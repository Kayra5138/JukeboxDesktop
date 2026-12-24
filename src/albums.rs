//! Records, assembled from what the songs say about themselves, the phone's way
//! (src/lib/media/albums.ts): gathered by the record's name, a name shared by records of
//! different album artists parted by them, never by the songs' own artists (a compilation names
//! another on every song); each record's songs in the order it plays. Held by a test to the
//! phone's own grouping of songs chosen to try it (data/library.json).

use std::collections::HashMap;

use crate::credit::split_credit;
use crate::library::Track;
use crate::order::{SortOrder, added_of, compare_names, latest_of, name_key, newest_first, rank_key};
use crate::text::fold_for_match;

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    /// Unique within a library, what its page is opened with (albumKey).
    pub key: String,
    pub name: String,
    /// Whoever it is by, as shown: its album artist, else the artist most of its songs share,
    /// None where they disagree.
    pub artist: Option<String>,
    /// The album artist its songs name, as most of them spell it.
    pub album_artist: Option<String>,
    /// A record of many artists.
    pub compilation: bool,
    /// Its year: the first of its songs, in its order, to say one.
    pub year: Option<i32>,
    pub tracks: Vec<Track>,
}

/// What separates a record's name from its artist inside a key: a unit separator, which no name
/// has in it.
const BETWEEN: char = '\u{1f}';

/// Who an album artist is, for telling records apart: the first artist in the credit, folded
/// (artistKey). Empty for a credit that says nobody.
pub fn artist_key(credit: Option<&str>) -> String {
    split_credit(credit, None).first().map(|first| fold_for_match(first)).unwrap_or_default()
}

/// What a record's songs say when they say it is by many people, in the app's languages and
/// those taggers write it in (MANY_ARTISTS).
const MANY_ARTISTS: &[&str] = &[
    "Various Artists", "Various Artist", "Various", "VA", "V.A.", "V/A",
    "Varios Artistas", "Varios", "Artistas Varios", "Varios Intérpretes",
    "Vários Artistas", "Diversos Artistas", "Vários Intérpretes",
    "Verschiedene Interpreten", "Verschiedene Künstler", "Diverse Interpreten", "Diverse",
    "Artistes Divers", "Artistes Variés", "Divers", "Compilation",
    "Artisti Vari", "Artisti Diversi", "AA.VV.", "AA VV",
    "Çeşitli Sanatçılar", "Çeşitli", "Karışık", "Karışık Sanatçılar",
    "Различные исполнители", "Разные исполнители", "Сборник", "Va",
    "ヴァリアス・アーティスト", "オムニバス", "V.A",
    "群星", "多位艺术家", "合辑", "羣星",
];

/// Whether an album artist says the record is by many people (isCompilationArtist).
pub fn is_compilation_artist(credit: Option<&str>) -> bool {
    let folded = fold_for_match(credit.unwrap_or(""));
    !folded.is_empty() && MANY_ARTISTS.iter().any(|name| fold_for_match(name) == folded)
}

/// The key a record is opened with: its name, and its album artist where that is a person
/// (albumKey).
pub fn album_key(name: &str, album_artist: Option<&str>) -> String {
    let record = name.trim().to_lowercase();
    let Some(album_artist) = album_artist.filter(|a| !a.is_empty() && !is_compilation_artist(Some(a))) else {
        return record;
    };
    let by = artist_key(Some(album_artist));
    if by.is_empty() { record } else { format!("{record}{BETWEEN}{by}") }
}

/// The records holding any of [shown], holding only those, each under its own key
/// (narrowAlbums): a search narrows the records as it narrows the songs.
pub fn narrow_albums(albums: &[Album], shown: &[Track]) -> Vec<Album> {
    let ids: std::collections::HashSet<&str> = shown.iter().map(|track| track.id.as_str()).collect();
    let mut narrowed = Vec::new();
    for album in albums {
        let tracks: Vec<Track> = album.tracks.iter().filter(|t| ids.contains(t.id.as_str())).cloned().collect();
        if tracks.len() == album.tracks.len() {
            narrowed.push(album.clone());
        } else if !tracks.is_empty() {
            narrowed.push(Album { tracks, ..album.clone() });
        }
    }
    narrowed
}

/// The songs grouped into the records they belong to (albumsOf): only songs that name a record
/// take part; by whoever it is by, then its name, then its key.
pub fn albums_of(tracks: &[Track]) -> Vec<Album> {
    // In the order each name is first met, as the phone's Map keeps them.
    let mut groups: Vec<(String, Vec<&Track>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for track in tracks {
        let Some(name) = track.album.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { continue };
        let id = album_key(name, None);
        match at.get(&id) {
            Some(&i) => groups[i].1.push(track),
            None => {
                at.insert(id.clone(), groups.len());
                groups.push((id, vec![track]));
            }
        }
    }
    let mut albums = Vec::new();
    for (id, members) in groups {
        for part in records_in(&members) {
            albums.push(assemble(&id, part));
        }
    }
    let mut filed: Vec<(Vec<u32>, Vec<u32>, Album)> = albums
        .into_iter()
        .map(|album| (name_key(album.artist.as_deref().unwrap_or("")), name_key(&album.name), album))
        .collect();
    filed.sort_by(|l, r| l.0.cmp(&r.0).then_with(|| l.1.cmp(&r.1)).then_with(|| l.2.key.cmp(&r.2.key)));
    filed.into_iter().map(|(_, _, album)| album).collect()
}

/// One record's songs and the album artist it is keyed by, or None for its name alone.
struct Part<'a> {
    by: Option<String>,
    tracks: Vec<&'a Track>,
}

/// The records among songs that all name one record (recordsIn): each rule leaning towards
/// keeping songs together.
fn records_in<'a>(members: &[&'a Track]) -> Vec<Part<'a>> {
    let mut named: Vec<(String, Vec<&'a Track>)> = Vec::new();
    let mut loose = Vec::new();
    let mut rest = Vec::new();
    for &track in members {
        let Some(album_artist) = track.album_artist.as_deref().map(str::trim).filter(|a| !a.is_empty()) else {
            loose.push(track);
            continue;
        };
        if is_compilation_artist(Some(album_artist)) {
            rest.push(track);
            continue;
        }
        let by = artist_key(Some(album_artist));
        if by.is_empty() {
            loose.push(track);
            continue;
        }
        match named.iter_mut().find(|(key, _)| *key == by) {
            Some((_, held)) => held.push(track),
            None => named.push((by, vec![track])),
        }
    }
    if named.is_empty() || (named.len() >= 2 && tagged_track_by_track(&named)) {
        return vec![Part { by: None, tracks: members.to_vec() }];
    }
    // Where each record has songs already, read before anybody joins one.
    let folders: Vec<(String, Vec<String>)> = named
        .iter()
        .map(|(by, tracks)| (by.clone(), tracks.iter().map(|t| t.folder.clone()).filter(|f| !f.is_empty()).collect()))
        .collect();
    for track in loose {
        match home_of(track, &named, &folders) {
            Some(home) => {
                if let Some((_, held)) = named.iter_mut().find(|(key, _)| *key == home) {
                    held.push(track);
                }
            }
            None => rest.push(track),
        }
    }
    let mut parts: Vec<Part> = named.into_iter().map(|(by, tracks)| Part { by: Some(by), tracks }).collect();
    if !rest.is_empty() {
        parts.push(Part { by: None, tracks: rest });
    }
    parts
}

/// Album artists that only ever repeat each song's own artist, on small records or many, in one
/// folder: one record tagged song by song (taggedTrackByTrack).
fn tagged_track_by_track(named: &[(String, Vec<&Track>)]) -> bool {
    for (by, tracks) in named {
        if tracks.iter().any(|track| artist_key(track.artist.as_deref()) != *by) {
            return false;
        }
    }
    let small = named.iter().all(|(_, tracks)| tracks.len() <= 2);
    if named.len() < 3 && !small {
        return false;
    }
    let mut seen: HashMap<&str, &str> = HashMap::new();
    for (by, tracks) in named {
        for track in tracks {
            if track.folder.is_empty() {
                continue;
            }
            if let Some(other) = seen.get(track.folder.as_str())
                && *other != by.as_str()
            {
                return true;
            }
            seen.insert(&track.folder, by);
        }
    }
    false
}

/// Which record a song naming no album artist joins (homeOf): its first artist's, its whole
/// credit's, the one guest's that has one, the one with songs in its folder; else None.
fn home_of(track: &Track, named: &[(String, Vec<&Track>)], folders: &[(String, Vec<String>)]) -> Option<String> {
    let has = |key: &str| named.iter().any(|(by, _)| by == key);
    let credited: Vec<String> =
        split_credit(track.artist.as_deref(), None).iter().map(|n| fold_for_match(n)).filter(|k| !k.is_empty()).collect();
    if let Some(first) = credited.first()
        && has(first)
    {
        return Some(first.clone());
    }
    let whole = fold_for_match(track.artist.as_deref().unwrap_or(""));
    if !whole.is_empty() && has(&whole) {
        return Some(whole);
    }
    let mut guests: Vec<&String> = Vec::new();
    for key in credited.iter().skip(1) {
        if has(key) && !guests.contains(&key) {
            guests.push(key);
        }
    }
    if guests.len() == 1 {
        return Some(guests[0].clone());
    }
    if !track.folder.is_empty() {
        let near: Vec<&String> = folders.iter().filter(|(_, held)| held.contains(&track.folder)).map(|(by, _)| by).collect();
        if near.len() == 1 {
            return Some(near[0].clone());
        }
    }
    None
}

/// A record out of its part of the songs that share its name (assemble).
fn assemble(id: &str, part: Part) -> Album {
    let ordered = order_within(part.tracks.into_iter().cloned().collect());
    let name = ordered[0].album.as_deref().map(|a| a.trim().to_string()).unwrap_or_else(|| id.to_string());
    let album_artist = match &part.by {
        Some(by) => most_said(&ordered, |t| (artist_key(t.album_artist.as_deref()) == *by).then(|| t.album_artist.clone()).flatten()),
        None => most_said(&ordered, |t| is_compilation_artist(t.album_artist.as_deref()).then(|| t.album_artist.clone()).flatten()),
    };
    let common = common_artist(&ordered);
    Album {
        key: match &part.by {
            Some(by) => format!("{id}{BETWEEN}{by}"),
            None => id.to_string(),
        },
        name,
        artist: album_artist.clone().or_else(|| common.clone()),
        compilation: part.by.is_none() && (album_artist.is_some() || common.is_none()),
        album_artist,
        year: ordered.iter().find_map(|t| t.year),
        tracks: ordered,
    }
}

/// The spelling most of [tracks] give, the first met between equals (mostSaid).
fn most_said(tracks: &[Track], said: impl Fn(&Track) -> Option<String>) -> Option<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut best: Option<usize> = None;
    for track in tracks {
        let Some(value) = said(track).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else { continue };
        let at = match counts.iter().position(|(v, _)| *v == value) {
            Some(at) => {
                counts[at].1 += 1;
                at
            }
            None => {
                counts.push((value, 1));
                counts.len() - 1
            }
        };
        if best.is_none_or(|b| counts[at].1 > counts[b].1) {
            best = Some(at);
        }
    }
    best.map(|b| counts[b].0.clone())
}

/// A record's songs in the order it plays (orderWithin): numbered ones by disc and number, then
/// the rest by file name.
pub fn order_within(tracks: Vec<Track>) -> Vec<Track> {
    let (mut numbered, rest): (Vec<Track>, Vec<Track>) = tracks.into_iter().partition(|t| position_of(t).is_some());
    numbered.sort_by(|l, r| {
        let (ld, lt) = position_of(l).unwrap_or_default();
        let (rd, rt) = position_of(r).unwrap_or_default();
        ld.cmp(&rd).then(lt.cmp(&rt)).then_with(|| compare_names(&l.title, &r.title))
    });
    let mut unplaced: Vec<(Vec<u32>, Track)> = rest.into_iter().map(|t| (name_key(&t.filename), t)).collect();
    unplaced.sort_by(|l, r| l.0.cmp(&r.0));
    numbered.extend(unplaced.into_iter().map(|(_, t)| t));
    numbered
}

/// Where a song sits on its record, by disc (the first where none is said) and number; None
/// where nothing says (positionOf).
fn position_of(track: &Track) -> Option<(u32, u32)> {
    track.track.filter(|&n| n > 0).map(|n| (track.disc.unwrap_or(1), n))
}

/// What the phone's lookups say of a song's place and year (`track_metadata`), where they found
/// it: its number, its disc, its year.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Catalogued {
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<i32>,
}

/// What every song's lookup said, by its id: those it found (or a hand set right), not those it
/// did not (mergeMetadata's `not_found`, which keeps the file's word).
pub fn catalogue(shared: &rusqlite::Connection) -> HashMap<String, Catalogued> {
    let read = || -> rusqlite::Result<HashMap<String, Catalogued>> {
        let mut query = shared.prepare("SELECT track_id, track_number, disc_number, year FROM track_metadata WHERE status != 'not_found'")?;
        let rows = query.query_map([], |row| {
            let track: Option<i64> = row.get(1)?;
            let disc: Option<i64> = row.get(2)?;
            let year: Option<i64> = row.get(3)?;
            Ok((
                row.get::<_, String>(0)?,
                Catalogued {
                    track: track.filter(|&n| n > 0).map(|n| n as u32),
                    disc: disc.filter(|&n| n > 0).map(|n| n as u32),
                    year: year.filter(|&n| n > 0).map(|n| n as i32),
                },
            ))
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// [tracks] with what the lookups said of them (mergeMetadata): the catalogue's number, disc and
/// year where it says one, as the phone asks it first ("a file downloaded on its own carries
/// whatever number the downloader felt like"); the file's where it says nothing. The phone reads
/// no disc or year from a file at all; the desktop's are its tags', which fill only what the
/// catalogue leaves empty.
pub fn catalogued(tracks: Vec<Track>, found: &HashMap<String, Catalogued>) -> Vec<Track> {
    if found.is_empty() {
        return tracks;
    }
    tracks
        .into_iter()
        .map(|mut track| {
            if let Some(said) = found.get(&track.id) {
                track.track = said.track.or(track.track);
                track.disc = said.disc.or(track.disc);
                track.year = said.year.or(track.year);
            }
            track
        })
        .collect()
}

/// The artist of the record, None where no one artist is on half its songs (commonArtist).
fn common_artist(tracks: &[Track]) -> Option<String> {
    let mut counts: Vec<(String, String, usize)> = Vec::new();
    for track in tracks {
        let Some(name) = track.artist.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { continue };
        let id = name.to_lowercase();
        match counts.iter_mut().find(|(key, _, _)| *key == id) {
            Some(held) => held.2 += 1,
            None => counts.push((id, name.to_string(), 1)),
        }
    }
    // The most, the first met between equals (a stable sort, as the phone's).
    counts.sort_by(|l, r| r.2.cmp(&l.2));
    let (_, name, count) = counts.into_iter().next()?;
    (count * 2 >= tracks.len()).then_some(name)
}

/// The records in [order] (sortAlbums): by name then whoever it is by; or newest first by their
/// newest song's coming or playing, those with no date after.
pub fn sort_albums(albums: &mut Vec<Album>, order: SortOrder, last_played: &HashMap<String, i64>) {
    let mut keyed: Vec<(Option<i64>, [Vec<u32>; 3], Album)> = std::mem::take(albums)
        .into_iter()
        .map(|album| {
            let at = match order {
                SortOrder::Name => None,
                SortOrder::Added => latest_of(album.tracks.iter().map(added_of)),
                SortOrder::Played => latest_of(album.tracks.iter().map(|t| last_played.get(&t.id).copied())),
            };
            let names = [
                name_key(&album.name),
                name_key(album.artist.as_deref().unwrap_or("")),
                rank_key(&album.key),
            ];
            (at, names, album)
        })
        .collect();
    keyed.sort_by(|l, r| {
        let by_date = if order == SortOrder::Name { std::cmp::Ordering::Equal } else { newest_first(l.0, r.0) };
        by_date.then_with(|| l.1.cmp(&r.1))
    });
    *albums = keyed.into_iter().map(|(_, _, album)| album).collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::phone::{data, ids, music_and_tapes, strings};

    /// The phone's own records of a library made to try them (data/library.json): one name of
    /// two album artists, a compilation, one tagged song by song, songs naming no album artist
    /// finding their record, a name in two cases, numbered songs and the rest by file name.
    #[test]
    fn groups_records_as_the_phone_does() {
        let (music, _) = music_and_tapes();
        let albums = albums_of(&music);
        let phone = data();
        let theirs = phone["albums"].as_array().unwrap();
        assert_eq!(albums.len(), theirs.len());
        for (ours, theirs) in albums.iter().zip(theirs) {
            assert_eq!(ours.key, theirs["key"].as_str().unwrap());
            assert_eq!(ours.name, theirs["name"].as_str().unwrap(), "{}", ours.key);
            assert_eq!(ours.artist.as_deref(), theirs["artist"].as_str(), "{}", ours.key);
            assert_eq!(ours.album_artist.as_deref(), theirs["albumArtist"].as_str(), "{}", ours.key);
            assert_eq!(ours.compilation, theirs["compilation"].as_bool().unwrap(), "{}", ours.key);
            assert_eq!(ours.year.map(i64::from), theirs["year"].as_i64(), "{}", ours.key);
            assert_eq!(ids(&ours.tracks), strings(&theirs["tracks"]), "{}", ours.key);
        }
        for (order, key) in [(SortOrder::Name, "albumsByName"), (SortOrder::Added, "albumsByAdded")] {
            let mut sorted = albums.clone();
            sort_albums(&mut sorted, order, &HashMap::new());
            let keys: Vec<String> = sorted.iter().map(|a| a.key.clone()).collect();
            assert_eq!(keys, strings(&phone[key]), "{key}");
        }
    }

    /// What the lookups said comes first (mergeMetadata), the file's tags only where they said
    /// nothing; and the record is then ordered by disc and dated by its first song with a year.
    #[test]
    fn the_catalogue_comes_before_the_file() {
        let song = |id: &str, track: u32, disc: Option<u32>, year: Option<i32>| Track {
            id: id.into(),
            title: id.into(),
            album: Some("Record".into()),
            track: Some(track),
            disc,
            year,
            ..Track::default()
        };
        let tracks = vec![song("a", 1, Some(1), Some(2001)), song("b", 2, None, None), song("c", 1, None, Some(1999))];
        let found = HashMap::from([
            ("a".to_string(), Catalogued { track: None, disc: Some(2), year: None }),
            ("b".to_string(), Catalogued { track: Some(1), disc: None, year: Some(1990) }),
        ]);
        let tracks = catalogued(tracks, &found);
        assert_eq!((tracks[0].track, tracks[0].disc, tracks[0].year), (Some(1), Some(2), Some(2001)));
        assert_eq!((tracks[1].track, tracks[1].disc, tracks[1].year), (Some(1), None, Some(1990)));
        let albums = albums_of(&tracks);
        assert_eq!(ids(&albums[0].tracks), ["b", "c", "a"], "disc one's by number and name, then disc two");
        assert_eq!(albums[0].year, Some(1990));
    }
}
