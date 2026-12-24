//! Which of an artist's songs to offer (the phone's discover/songs.ts).
//!
//! Two different questions, and they were being answered as one. Somebody who has never heard an
//! artist should meet them by a song people know them for: it is the best case the artist can
//! make. Somebody who already plays an artist has those songs, and wants the next ones down. Both
//! used to get the same even draw from the upper half of everything ever played under the
//! artist's name, which is how a new artist came to be introduced by a concert bootleg. So an
//! artist's songs are first put in order of how much they are played and cleared of everything
//! that is not the song as it was made, and then a stretch of that order is taken: the top of it
//! for a new artist, further down for one already played. Arithmetic only: the lists are handed
//! in.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::deezer::{DeezerArtist, DeezerTrack};
use super::js;
use super::policy::Popularity;
use super::variants::{another_take, doubtful_record, is_song_length, is_talk, loose_song_key, plain_title, record_of_takes};
use crate::text::{fold_for_match, trim_js};

/// A recording as ListenBrainz describes it (the phone's listenbrainz.ts `Recording`, which reads
/// it; here because this is the first file to need one). `caa_id` is the Cover Art Archive's id,
/// how the sleeve is addressed; `artists` is everybody in the credit in the order written, absent
/// where the answer did not say.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    pub release: Option<String>,
    pub caa_id: Option<i64>,
    pub caa_release_mbid: Option<String>,
    pub duration_sec: Option<f64>,
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<Credited>>,
}

/// One name in a recording's credit, with its catalogue id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Credited {
    pub mbid: String,
    pub name: String,
}

/// One song that could be offered, and how much it is wanted beside the artist's others (Offer).
/// `id` is what it is known by from here on: [shop_song_id] for one from Deezer, a recording id
/// from ListenBrainz. `place` is where it stands among the artist's usable songs, the most played
/// nought; `weight`, from nought to one, one for the song this stretch wants most.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub id: String,
    pub title: String,
    /// The credit as written.
    pub credit: String,
    pub release: Option<String>,
    pub cover: Option<String>,
    pub duration_sec: Option<f64>,
    pub tags: Vec<String>,
    pub place: usize,
    pub weight: f64,
    pub listens: Option<f64>,
}

/// The stretch of an artist's order a new artist is introduced from, by what somebody chose: the
/// first two, the first four, or the fourth to the twelfth (FIRST_SONGS).
pub fn first_songs_of(popularity: Popularity) -> (usize, usize) {
    match popularity {
        Popularity::Known => (0, 2),
        Popularity::Any => (0, 4),
        Popularity::Deep => (3, 12),
    }
}

/// As many followers on Deezer as make an artist's best-known song one everybody has heard
/// already: `Take Me to Church` is no discovery (MEGASTAR_FANS).
pub const MEGASTAR_FANS: f64 = 1_000_000.;
/// How many of a new artist's songs go into the pool: the list takes one, the rest are there for
/// the next list.
pub const FIRST_KEPT: usize = 3;
/// How many of a played artist's.
pub const MORE_KEPT: usize = 8;

/// Brackets a shop puts on a track that make it another take, beyond what a title says of itself
/// (SHOP_TAKE; JavaScript's `\b` and `i` without `u` are ASCII's).
static SHOP_TAKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i-u)\b(live|demo|remix|remixed|acoustic|instrumental|edit|session|sessions|karaoke|cover|mix|a cappella|acapella|sped up|slowed|reprise|interlude|intro|outro|commentary|rehearsal|stripped|piano|orchestral|unplugged)\b",
    )
    .expect("a shop's brackets")
});

/// Why a track of a shop's list is not the song as it was made, or None (shopTake): the shop's
/// own bracket first, the one place the shop says what the track is; then the title, by the app's
/// own rules; then the record it is on and how long it is.
pub fn shop_take(track: &DeezerTrack) -> Option<String> {
    if let Some(said) = SHOP_TAKE.captures(&track.version) {
        return Some(said[1].to_lowercase());
    }
    if let Some(take) = another_take(&track.title).or_else(|| another_take(trim_js(&format!("{} {}", track.short, track.version)))) {
        return Some(take);
    }
    if record_of_takes(track.album.as_deref()) {
        return Some("takes".into());
    }
    if !is_song_length(track.duration_sec) {
        return Some("length".into());
    }
    None
}

/// A shop's list for one artist, as songs: theirs, the song itself, not owned, each once, in the
/// order they are played (shopSongs). A guest spot is filed under whoever's song it is, and is no
/// way to meet the guest.
pub fn shop_songs<'a>(tracks: &'a [DeezerTrack], artist: &DeezerArtist, owned: &HashSet<String>) -> Vec<&'a DeezerTrack> {
    let mut seen = HashSet::new();
    tracks
        .iter()
        .filter(|track| {
            if track.artist_id != Some(artist.id) || shop_take(track).is_some() {
                return false;
            }
            let key = loose_song_key(&plain_title(&track.short, Some(&artist.name)), Some(&artist.name));
            if owned.contains(&key) || seen.contains(&key) {
                return false;
            }
            seen.insert(key);
            true
        })
        .collect()
}

/// What a song from Deezer is known by (SHOP_ID): everything downstream keys a song on one
/// string, and the phone's download queue takes only a key shaped like a MusicBrainz id, so
/// Deezer's number is written in that shape under a first group no real id will ever have. It
/// names the song and nothing more: nothing may look it up on MusicBrainz or the Cover Art
/// Archive, which is why the sleeve and the length travel with the song.
pub const SHOP_ID: &str = "dee2e500-0000-4000-8000-";

pub fn shop_song_id(track: i64) -> String {
    format!("{SHOP_ID}{:012x}", track.max(0))
}

/// Whether a song's id is one of those, and so not a recording MusicBrainz knows (isShopSong).
pub fn is_shop_song(id: &str) -> bool {
    id.starts_with(SHOP_ID)
}

fn offered(track: &DeezerTrack, artist: &DeezerArtist, place: usize, weight: f64) -> Offer {
    Offer {
        id: shop_song_id(track.id),
        title: plain_title(&track.short, Some(&artist.name)),
        credit: artist.name.clone(),
        release: track.album.clone(),
        cover: track.cover.clone(),
        duration_sec: track.duration_sec,
        tags: Vec::new(),
        place,
        weight,
        listens: None,
    }
}

/// The stretch for a new artist, as places in the order, from and up to (firstStretch): one down
/// for an artist everybody has heard, unless well-known songs are what was asked for.
pub fn first_stretch(popularity: Popularity, megastar: bool) -> (usize, usize) {
    let (from, to) = first_songs_of(popularity);
    if megastar && popularity == Popularity::Any { (from + 1, to + 1) } else { (from, to) }
}

/// How much each place of a stretch is wanted: the first in full, then two thirds, then less.
fn down_the_stretch(index: usize) -> f64 {
    1.5 / (index as f64 + 1.5)
}

/// A song with its place in the artist's order and how much it is wanted.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed<T> {
    pub song: T,
    pub place: usize,
    pub weight: f64,
}

/// The songs a new artist is introduced by (firstSongs). Where the artist has too few songs to
/// reach the stretch, the best they have is used instead: a short catalogue is no reason to leave
/// somebody out.
pub fn first_songs<T: Clone>(songs: &[T], popularity: Popularity, megastar: bool) -> Vec<Placed<T>> {
    let (from, to) = first_stretch(popularity, megastar);
    let stretch: Vec<(T, usize)> =
        songs.iter().enumerate().skip(from).take(to - from).map(|(place, song)| (song.clone(), place)).collect();
    let chosen = if stretch.is_empty() {
        songs.iter().take(FIRST_KEPT).enumerate().map(|(place, song)| (song.clone(), place)).collect()
    } else {
        stretch
    };
    chosen
        .into_iter()
        .take(FIRST_KEPT.max(to - from))
        .enumerate()
        .map(|(index, (song, place))| Placed { song, place, weight: down_the_stretch(index) })
        .collect()
}

/// The songs to offer of an artist already played (moreSongs): what the library has is gone
/// already, and of the rest the better known count for more, gently, by the root of the place, so
/// that the thirtieth is still a third as likely as the first. With lesser-known songs asked for,
/// every place counts the same.
pub fn more_songs<T: Clone>(songs: &[T], popularity: Popularity) -> Vec<Placed<T>> {
    songs
        .iter()
        .enumerate()
        .map(|(place, song)| Placed {
            song: song.clone(),
            place,
            weight: match popularity {
                Popularity::Deep => 1.,
                Popularity::Known => 2. / (place as f64 + 2.),
                Popularity::Any => std::f64::consts::SQRT_2 / (place as f64 + 2.).sqrt(),
            },
        })
        .collect()
}

/// An artist's songs from a shop's list, as offers (shopOffers).
pub fn shop_offers(tracks: &[DeezerTrack], artist: &DeezerArtist, owned: &HashSet<String>, familiar: bool, popularity: Popularity) -> Vec<Offer> {
    let songs = shop_songs(tracks, artist, owned);
    let megastar = artist.fans.unwrap_or(0.) >= MEGASTAR_FANS;
    let chosen = if familiar { more_songs(&songs, popularity) } else { first_songs(&songs, popularity, megastar) };
    chosen.into_iter().map(|Placed { song, place, weight }| offered(song, artist, place, weight)).collect()
}

/* The same from ListenBrainz, for an artist the shop has nothing for. */

/// What MusicBrainz says a recording was issued as (Issued): on a record that was officially
/// released as an album, a single or an EP and is nothing else besides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issued {
    pub studio: bool,
}

const ISSUED_AS: &[&str] = &["Album", "Single", "EP"];
/// A soundtrack is a record like another: for somebody who writes for games it is every record
/// they have (HARMLESS).
const HARMLESS: &[&str] = &["Soundtrack"];

/// A MusicBrainz search for recordings by id, read for what each was issued on (readIssued).
/// `Bootleg`, `Promotion` and `Pseudo-Release` are the fan compilations and the concert tapes;
/// `Live`, `Compilation`, `Remix`, `Demo` and the rest are what they say. A recording on one
/// honest record is a song, whatever else it has also been put on.
pub fn read_issued(body: &Value) -> HashMap<String, Issued> {
    let mut issued = HashMap::new();
    let rows = body.get("recordings").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) else { continue };
        let releases = row.get("releases").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let studio = releases.iter().any(|release| {
            let group = release.get("release-group");
            let primary = group.and_then(|group| group.get("primary-type")).and_then(Value::as_str).unwrap_or("");
            let secondary = group.and_then(|group| group.get("secondary-types")).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            release.get("status").and_then(Value::as_str) == Some("Official")
                && ISSUED_AS.contains(&primary)
                && secondary.iter().all(|kind| kind.as_str().is_some_and(|kind| HARMLESS.contains(&kind)))
        });
        issued.insert(id.to_string(), Issued { studio });
    }
    issued
}

/// A recording played less than this share of the artist's most played is not offered to
/// somebody new to them.
pub const NEW_LISTEN_SHARE: f64 = 0.05;
/// The same for an artist already played, where further down is the point.
pub const OWN_LISTEN_SHARE: f64 = 0.01;
/// And never fewer than this, whoever the artist.
pub const FEWEST_LISTENS: f64 = 20.;

/// Why a ListenBrainz recording is not the song as it was made, or None (recordingTake):
/// everything the shop's list did not need, whether it is the artist's own (the Frozen dubs are
/// credited to the singer of each language first), what its record is called, whether it is
/// somebody talking, and what MusicBrainz says it was issued on, where that could be asked.
pub fn recording_take(recording: &Recording, artist_mbid: &str, issued: Option<&Issued>) -> Option<String> {
    let lead = recording.artists.as_ref().and_then(|artists| artists.first()).map(|lead| lead.mbid.as_str());
    if lead.is_some_and(|lead| !lead.is_empty() && lead != artist_mbid) {
        return Some("guest".into());
    }
    if let Some(take) = another_take(&recording.title) {
        return Some(take);
    }
    if let Some(record) = doubtful_record(recording.release.as_deref()) {
        return Some(record);
    }
    if is_talk(&recording.tags) {
        return Some("talk".into());
    }
    if !is_song_length(recording.duration_sec) {
        return Some("length".into());
    }
    if issued.is_some_and(|issued| !issued.studio) {
        return Some("issue".into());
    }
    None
}

/// A recording and how often it was listened to, as ListenBrainz's radio answers it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Played {
    pub mbid: String,
    pub listens: f64,
}

/// An artist's songs from ListenBrainz, as offers (listenedOffers): in order of how much they are
/// played, a recording hardly played beside the artist's most played left out, each cleared as
/// [recording_take] says, what the library has left out by either credit.
#[allow(clippy::too_many_arguments)]
pub fn listened_offers(
    rows: &[Played],
    details: &HashMap<String, Recording>,
    issued: &HashMap<String, Issued>,
    artist_mbid: &str,
    artist_name: &str,
    owned: &HashSet<String>,
    familiar: bool,
    popularity: Popularity,
    cover: impl Fn(&Recording) -> Option<String>,
) -> Vec<Offer> {
    let most = js::max_from_zero(rows.iter().map(|row| row.listens));
    let floor = js::max(FEWEST_LISTENS, most * if familiar { OWN_LISTEN_SHARE } else { NEW_LISTEN_SHARE });
    let mut sorted: Vec<&Played> = rows.iter().collect();
    sorted.sort_by(|left, right| js::by_difference(right.listens - left.listens).then_with(|| js::order(&left.mbid, &right.mbid)));
    let mut seen = HashSet::new();
    let songs: Vec<(&Played, &Recording, String)> = sorted
        .into_iter()
        .filter_map(|row| {
            let recording = details.get(&row.mbid)?;
            if row.listens < floor || recording_take(recording, artist_mbid, issued.get(&row.mbid)).is_some() {
                return None;
            }
            let title = plain_title(&recording.title, Some(&recording.artist));
            let key = loose_song_key(&title, Some(artist_name));
            if owned.contains(&key) || owned.contains(&loose_song_key(&title, Some(&recording.artist))) || seen.contains(&key) {
                return None;
            }
            seen.insert(key);
            Some((row, recording, title))
        })
        .collect();
    let chosen = if familiar { more_songs(&songs, popularity) } else { first_songs(&songs, popularity, false) };
    chosen
        .into_iter()
        .map(|Placed { song: (row, recording, title), place, weight }| Offer {
            id: recording.mbid.clone(),
            title,
            credit: if recording.artist.is_empty() { artist_name.to_string() } else { recording.artist.clone() },
            release: recording.release.clone(),
            cover: cover(recording),
            duration_sec: recording.duration_sec,
            tags: recording.tags.clone(),
            place,
            weight,
            listens: Some(row.listens),
        })
        .collect()
}

/// One name for an artist however two catalogues write it: `Florence + the Machine`, `blink‐182`
/// (artistName).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn artist_name(name: &str) -> String {
    fold_for_match(name)
}
