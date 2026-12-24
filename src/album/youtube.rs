//! The rest of a record as YouTube has it (the phone's lib/album/youtube.ts): its playlist of the
//! record found by a search and read, for the records MusicBrainz cannot say what they are (a
//! game's music, a soundtrack, an artist it has never heard of). The tracks come with their
//! videos, and are downloaded as those.
//!
//! Held to the same comparison with the library as MusicBrainz's list (rest::match_tracks), and
//! to more besides: a playlist is anybody's. A record is taken for the one the library holds where
//! half of the library's tracks are on it; where the library has a track or two of it and none can
//! be read off the list, only YouTube's one album of that name by that artist, and the page says
//! so.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::rest::{OwnedTrack, RestTrack, match_tracks};
use crate::lookup::records::{same_record_name, without_edition};
use crate::text::{bare_title, fold_for_match, without_upload_notes};
use crate::youtube::data::Video;
use crate::youtube::failure::{Failure, Trouble};

/// A track of the list with the video that is it.
#[derive(Debug, Clone, PartialEq)]
pub struct TubeTrack {
    pub track: RestTrack,
    pub video: Video,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
}

/// What vouches for the list: the library's own tracks on it (`Tracks`), or its being YouTube's
/// one album of the name, taken on trust (`Album`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Tracks,
    Album,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TubeAlbum {
    pub playlist: Playlist,
    pub by: By,
    pub tracks: Vec<TubeTrack>,
    /// How many of the library's tracks were found on it.
    pub covered: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TubeOutcome {
    Found(TubeAlbum),
    /// No name, or no one artist to search under.
    Unnamed,
    NotFound,
    Failed(Trouble),
    /// Called off: nothing to say.
    Stopped,
}

/// How far asking has got, for the words beside the spinner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Searching,
    Reading,
}

/// Playlists read at the most: a fan's playlist of the record is often near the top, and each
/// reading takes seconds.
const MOST_READ: usize = 3;
/// Past this many videos a playlist is no record.
const LONGEST: usize = 150;
/// A video longer than two hours is no track.
const LONGEST_VIDEO: f64 = 7200.;

/// A place in front of a title: `07. Faint`, `7) Faint`, `7 - Faint`.
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^0*(\d{1,3})(?:\s*[.)]|\s+-)\s+(\S.*)$").expect("a numbered title"));

fn is_own_album(id: &str) -> bool {
    id.starts_with("OLAK5uy_")
}

fn is_mix(id: &str) -> bool {
    id.starts_with("RD")
}

/// Words that say a playlist is something other than the record, unless the record's own name
/// says them too.
const NOT_THE_RECORD: [&str; 13] = ["live", "cover", "covers", "tribute", "karaoke", "instrumental", "instrumentals", "remix", "remixes", "remixed", "nightcore", "sped", "reaction"];

static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[–—]\s+").expect("a long dash"));
static TOPIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+-\s+Topic$").expect("a topic channel"));

/// A long dash between words as the short one.
fn dashed(text: &str) -> String {
    DASH.replace_all(text, " - ").trim().to_string()
}

/// A channel YouTube made for an artist's songs (`Linkin Park - Topic`) as the artist.
fn without_topic(channel: &str) -> String {
    TOPIC.replace(channel, "").trim().to_string()
}

/// Whether [text] names [name] as words of its own.
fn names(text: &str, name: &str) -> bool {
    let wanted = fold_for_match(name);
    !wanted.is_empty() && format!(" {} ", fold_for_match(text)).contains(&format!(" {wanted} "))
}

/// Whom a record is searched under: its one artist, or whoever most of its tracks are by
/// (searchArtist).
pub fn search_artist(artist: Option<&str>, tracks: &[OwnedTrack]) -> Option<String> {
    if let Some(artist) = artist.map(str::trim).filter(|a| !a.is_empty()) {
        return Some(artist.to_string());
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut best: Option<&str> = None;
    for by in tracks.iter().filter_map(|t| t.artist.as_deref().map(str::trim)).filter(|a| !a.is_empty()) {
        let count = counts.entry(by).or_default();
        *count += 1;
        let count = *count;
        if best.is_none_or(|b| count > counts[b]) {
            best = Some(by);
        }
    }
    best.map(str::to_string)
}

/// A video's title as the song is called (songTitle): whose it is in front taken off, by the
/// record's spelling or the channel's; a number in front taken for its place only where it is
/// that place; the notes about the upload taken off.
pub fn song_title(title: &str, channel: &str, artist: Option<&str>, position: Option<u32>) -> String {
    let mut title = dashed(title);
    if let Some(caught) = NUMBERED.captures(&title) {
        if position.is_some_and(|position| caught[1].parse::<u32>().ok() == Some(position)) {
            title = caught[2].to_string();
        }
    }
    for by in [artist.map(str::to_string), Some(without_topic(channel))] {
        let by = by.filter(|b| !b.is_empty());
        title = bare_title(&title, by.as_deref());
    }
    without_upload_notes(&title)
}

/// The tracks of a playlist, in the order they play (tracksOf): no playlist inside it, nothing
/// unplayable, nothing over two hours, nor the whole record as one long video among its songs.
pub fn tracks_of(videos: &[Video], artist: Option<&str>) -> Vec<TubeTrack> {
    let playable: Vec<&Video> = videos.iter().filter(|v| !v.is_playlist() && !v.id.is_empty() && v.duration.is_some_and(|d| d > 0. && d <= LONGEST_VIDEO)).collect();
    let mut lengths: Vec<f64> = playable.iter().filter_map(|v| v.duration).collect();
    lengths.sort_by(f64::total_cmp);
    let usual = lengths.get((lengths.len().max(1) - 1) / 2).copied().unwrap_or(0.);
    playable
        .into_iter()
        .filter(|v| {
            let d = v.duration.unwrap_or(0.);
            !(d >= 1200. && d >= usual * 4.)
        })
        .enumerate()
        .map(|(index, v)| {
            let position = index as u32 + 1;
            TubeTrack {
                track: RestTrack { disc: 1, position, title: song_title(&v.title, &v.channel, artist, Some(position)), length_sec: v.duration.map(f64::round), artist: None, have: None },
                // Its own few fields: what it was read off is not carried on.
                video: Video { id: v.id.clone(), url: v.url.clone(), title: v.title.clone(), channel: v.channel.clone(), thumbnail: v.thumbnail.clone(), duration: v.duration, kind: None, source_playlist: None },
            }
        })
        .collect()
}

/// A playlist that may be the record, as a search lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
    /// YouTube's own album of an artist.
    pub own: bool,
    /// 2: the record's name; 1: the same record by its name; 0: a list with its name in it.
    pub named: u8,
    /// Its name or channel says the artist.
    pub credited: bool,
}

/// The playlists a search found that may be the record, likeliest first (candidatesOf):
/// YouTube's own albums over anybody's, the name as asked over another edition, credited over
/// not; never a mix, nor what says it is a live take, a tribute or the like.
pub fn candidates_of(found: &[Video], album: &str, artist: &str) -> Vec<Candidate> {
    let asked: HashSet<String> = fold_for_match(album).split(' ').map(str::to_string).collect();
    let mut seen = HashSet::new();
    let mut ranked: Vec<(Candidate, u32, usize)> = Vec::new();
    for (at, entry) in found.iter().enumerate() {
        if !entry.is_playlist() || entry.id.is_empty() || entry.url.is_empty() || is_mix(&entry.id) || !seen.insert(entry.id.clone()) {
            continue;
        }
        let title = dashed(&entry.title);
        let lower = title.to_lowercase();
        let title = if lower.starts_with("album - ") { title[8..].to_string() } else { title };
        let plain = without_upload_notes(&bare_title(&title, Some(artist)));
        let folded = fold_for_match(&plain);
        if folded.split(' ').any(|word| NOT_THE_RECORD.contains(&word) && !asked.contains(word)) {
            continue;
        }
        let edition = without_edition(album);
        let named = if folded == fold_for_match(album) {
            2
        } else if same_record_name(Some(&plain), Some(album)) {
            1
        } else if names(&plain, if edition.is_empty() { album } else { &edition }) {
            0
        } else {
            continue;
        };
        let own = is_own_album(&entry.id);
        let credited = names(&entry.channel, artist) || names(&entry.title, artist);
        let weight = if own { 3 } else { 0 } + u32::from(named) * 2 + u32::from(credited);
        ranked.push((Candidate { id: entry.id.clone(), url: entry.url.clone(), title: entry.title.clone(), channel: entry.channel.clone(), own, named, credited }, weight, at));
    }
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    ranked.into_iter().map(|(candidate, _, _)| candidate).collect()
}

/// Whether most of the list is the artist's, by its channels or its titles.
fn mostly_by(tracks: &[TubeTrack], artist: &str) -> bool {
    let theirs = tracks.iter().filter(|t| names(&t.video.channel, artist) || names(&t.video.title, artist)).count();
    theirs > 0 && theirs * 2 >= tracks.len()
}

/// Whoever most of the videos are by, for a playlist the search said nothing of.
fn uploader_of(tracks: &[TubeTrack]) -> String {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut best = String::new();
    for track in tracks {
        let by = without_topic(&track.video.channel);
        if by.is_empty() {
            continue;
        }
        let count = counts.entry(by.clone()).or_default();
        *count += 1;
        let count = *count;
        if best.is_empty() || count > counts[&best] {
            best = by;
        }
    }
    best
}

/// The record [name] by [artist] that the library holds [tracks] of, found on YouTube
/// (findAlbumOnYouTube): searched for once, and up to three of its playlists read; [stopped]
/// when called off, [stage] told how far it has got.
pub fn find_album_on_youtube(
    name: &str,
    artist: Option<&str>,
    tracks: &[OwnedTrack],
    search: &dyn Fn(&str) -> Result<Vec<Video>, Trouble>,
    read: &dyn Fn(&str) -> Result<Vec<Video>, Trouble>,
    stopped: &dyn Fn() -> bool,
    stage: &dyn Fn(Stage),
) -> TubeOutcome {
    let edition = without_edition(name);
    let wanted = if edition.trim().is_empty() { name.trim() } else { edition.trim() }.to_string();
    let Some(by) = search_artist(artist, tracks).filter(|_| !wanted.is_empty()) else { return TubeOutcome::Unnamed };
    let owned = tracks.len();
    let few = owned <= 2;
    let needed = owned.min(2).max(owned.div_ceil(2));
    let failed = |trouble: Trouble| if stopped() { TubeOutcome::Stopped } else { TubeOutcome::Failed(trouble) };
    stage(Stage::Searching);
    let found = match search(&format!("{by} {wanted}")) {
        Ok(found) => found,
        Err(trouble) => return failed(trouble),
    };
    let candidates = candidates_of(&found, name, &by);
    let albums: Vec<&Candidate> = candidates.iter().filter(|c| c.own && c.named >= 1).collect();
    let only = if albums.len() == 1 { Some(albums[0].id.clone()) } else { None };
    for candidate in candidates.iter().take(MOST_READ) {
        stage(Stage::Reading);
        let videos = match read(&candidate.url) {
            Ok(videos) => videos,
            // Taken down since it was listed: the next.
            Err(trouble) if !stopped() && trouble.failure == Failure::Unavailable => continue,
            Err(trouble) => return failed(trouble),
        };
        let listed = tracks_of(&videos, Some(artist.unwrap_or(&by)));
        if listed.is_empty() || listed.len() > LONGEST {
            continue;
        }
        let listing: Vec<(u32, u32, String)> = listed.iter().map(|t| (t.track.disc, t.track.position, t.track.title.clone())).collect();
        let held = match_tracks(&listing, tracks);
        let covered = held.iter().filter(|h| h.is_some()).count();
        let vouched = candidate.credited || mostly_by(&listed, &by);
        let by = if covered >= needed && (!few || vouched || candidate.own) {
            By::Tracks
        } else if few && only.as_deref() == Some(candidate.id.as_str()) && vouched {
            By::Album
        } else {
            continue;
        };
        let channel = if candidate.channel.is_empty() { uploader_of(&listed) } else { candidate.channel.clone() };
        let tracks = listed.into_iter().zip(held).map(|(mut track, have)| {
            track.track.have = have;
            track
        });
        return TubeOutcome::Found(TubeAlbum {
            playlist: Playlist { id: candidate.id.clone(), url: candidate.url.clone(), title: candidate.title.clone(), channel },
            by,
            tracks: tracks.collect(),
            covered,
        });
    }
    if stopped() { TubeOutcome::Stopped } else { TubeOutcome::NotFound }
}
