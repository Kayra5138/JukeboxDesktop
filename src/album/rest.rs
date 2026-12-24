//! The rest of a record (the phone's lib/album/rest.ts): the record found in MusicBrainz by its
//! name and its artist, the pressing whose track list holds most of what the library has of it,
//! and that list with which of its tracks the library has. What is missing is what the page
//! offers to fetch (crates/app, album_rest.rs).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::details::musicbrainz::escape_lucene;
use crate::lookup::records::{same_record_name, without_edition};
use crate::text::{VARIANT_MARKERS, bare_title, fold_for_match};
use crate::web::Failure;

/// A song of the library's on the record: its id, its name, who it is by, and where on the
/// record its file says it sits.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnedTrack {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
}

/// A track of the record as the catalogue lists it, and which of the library's songs is it.
#[derive(Debug, Clone, PartialEq)]
pub struct RestTrack {
    pub disc: u32,
    pub position: u32,
    pub title: String,
    pub length_sec: Option<f64>,
    /// Who it is by, only where that is not the record's artist.
    pub artist: Option<String>,
    pub have: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pressing {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlbumRest {
    pub group_id: String,
    pub release: Pressing,
    pub discs: usize,
    pub tracks: Vec<RestTrack>,
    pub covered: usize,
    /// Other records of the same name the catalogue has.
    pub rivals: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestFailure {
    Unnamed,
    NotFound,
    Offline,
    Throttled,
    Failed,
}

/// How many records of the name are looked through (GROUPS_TRIED).
const GROUPS_TRIED: usize = 3;

#[derive(Debug, Clone, PartialEq)]
struct Listed {
    disc: u32,
    position: u32,
    title: String,
    length_sec: Option<f64>,
    credit: String,
}

fn credit_of(credits: &Value) -> String {
    credits
        .as_array()
        .into_iter()
        .flatten()
        .map(|credit| format!("{}{}", credit["name"].as_str().unwrap_or(""), credit["joinphrase"].as_str().unwrap_or("")))
        .collect::<String>()
        .trim()
        .to_string()
}

fn listing_of(release: &Value) -> Vec<Listed> {
    static VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)video|vhs").expect("the phone's pattern"));
    let mut listed = Vec::new();
    for (index, medium) in release["media"].as_array().into_iter().flatten().enumerate() {
        if VIDEO.is_match(medium["format"].as_str().unwrap_or("")) {
            continue;
        }
        let disc = medium["position"].as_u64().map_or(index as u32 + 1, |p| p as u32);
        for (at, track) in medium["tracks"].as_array().into_iter().flatten().enumerate() {
            if track["recording"]["video"].as_bool() == Some(true) {
                continue;
            }
            let title = track["title"].as_str().or_else(|| track["recording"]["title"].as_str()).unwrap_or("").trim().to_string();
            if title.is_empty() {
                continue;
            }
            let length = track["length"].as_f64().or_else(|| track["recording"]["length"].as_f64()).filter(|l| *l > 0.);
            listed.push(Listed {
                disc,
                position: track["position"].as_u64().map_or(at as u32 + 1, |p| p as u32),
                title,
                length_sec: length.map(|l| (l / 1000.).round()),
                credit: credit_of(&track["artist-credit"]),
            });
        }
    }
    listed
}

/// A title without what a guest or a remaster adds to it, but with what makes it another take
/// (looseTitle): `Numb (feat. Jay-Z)` and `Faint [2011 Remaster]` are `numb` and `faint`, `Magic
/// (Live)` stays itself.
pub fn loose_title(title: &str) -> String {
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[]([^)\]]*)[)\]]").expect("the phone's pattern"));
    static GUEST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s+(feat|ft|featuring)\.?\s[^(\[]*").expect("the phone's pattern"));
    let another = |inside: &str| fold_for_match(inside).split(' ').any(|word| VARIANT_MARKERS.contains(&word) || word == "acoustic");
    let stripped = BRACKETS.replace_all(title, |caps: &regex::Captures| if another(&caps[1]) { caps[0].to_string() } else { String::new() });
    let stripped = GUEST.replace(&stripped, "");
    let loose = fold_for_match(&stripped);
    if loose.is_empty() { fold_for_match(title) } else { loose }
}

fn pair(listing: &[(u32, u32, String)], owned: &[OwnedTrack], held: &mut [Option<String>], used: &mut HashSet<String>, key_of: &dyn Fn(&str) -> String) {
    let mut waiting: HashMap<String, Vec<&OwnedTrack>> = HashMap::new();
    for track in owned {
        if used.contains(&track.id) {
            continue;
        }
        let key = key_of(&bare_title(&track.title, track.artist.as_deref()));
        if key.is_empty() {
            continue;
        }
        waiting.entry(key).or_default().push(track);
    }
    for placed in [true, false] {
        for (index, (disc, position, title)) in listing.iter().enumerate() {
            if held[index].is_some() {
                continue;
            }
            let Some(candidates) = waiting.get_mut(&key_of(title)) else { continue };
            if candidates.is_empty() {
                continue;
            }
            let at = if placed {
                candidates.iter().position(|track| track.track_number == Some(*position) && track.disc_number.unwrap_or(1) == *disc)
            } else {
                Some(0)
            };
            let Some(at) = at else { continue };
            let found = candidates.remove(at);
            held[index] = Some(found.id.clone());
            used.insert(found.id.clone());
        }
    }
}

/// Which of the library's songs each place on a list is (matchTracks): by the title as written,
/// then loosely; a song given to one place only; between two of one title, where the library
/// says its copy sits first.
pub fn match_tracks(listing: &[(u32, u32, String)], owned: &[OwnedTrack]) -> Vec<Option<String>> {
    let mut held = vec![None; listing.len()];
    let mut used = HashSet::new();
    pair(listing, owned, &mut held, &mut used, &fold_for_match);
    pair(listing, owned, &mut held, &mut used, &loose_title);
    held
}

/// The pressing read off (chooseRelease): the one with most of the library on it; then an
/// official one, the shortest, the earliest, the first listed.
#[derive(Debug, Clone)]
pub struct Chosen {
    pub release: Value,
    listing: Vec<Listed>,
    pub held: Vec<Option<String>>,
    pub covered: usize,
}

impl Chosen {
    pub fn listing_len(&self) -> usize {
        self.listing.len()
    }
}

pub fn choose_release(releases: &[Value], owned: &[OwnedTrack]) -> Option<Chosen> {
    let official = |release: &Value| if release["status"].as_str() == Some("Official") { 0 } else { 1 };
    let dated = |release: &Value| release["date"].as_str().filter(|d| !d.is_empty()).unwrap_or("9999").to_string();
    let mut best: Option<(Chosen, usize)> = None;
    for (at, release) in releases.iter().enumerate() {
        let listing = listing_of(release);
        if listing.is_empty() {
            continue;
        }
        let places: Vec<(u32, u32, String)> = listing.iter().map(|l| (l.disc, l.position, l.title.clone())).collect();
        let held = match_tracks(&places, owned);
        let covered = held.iter().filter(|h| h.is_some()).count();
        let entry = Chosen { release: release.clone(), listing, held, covered };
        let better = match &best {
            None => true,
            Some((other, other_at)) => {
                let order = (other.covered as i64 - entry.covered as i64)
                    .cmp(&0)
                    .then((official(&entry.release)).cmp(&official(&other.release)))
                    .then(entry.listing.len().cmp(&other.listing.len()))
                    .then(dated(&entry.release).cmp(&dated(&other.release)))
                    .then(at.cmp(other_at));
                order.is_lt()
            }
        };
        if better {
            best = Some((entry, at));
        }
    }
    best.map(|(chosen, _)| chosen)
}

/// The kind of record its name says it is (kindNamed): `Ruins - Single`, `Ruins - EP`, else an
/// album.
fn kind_named(name: &str) -> &'static str {
    static KIND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s-\s+(single|ep)\s*$").expect("the phone's pattern"));
    match KIND.captures(name).map(|c| c[1].to_lowercase()) {
        Some(kind) if kind == "single" => "Single",
        Some(kind) if kind == "ep" => "EP",
        _ => "Album",
    }
}

/// The rest of the record named [name] by [artist], whose songs the library has are [tracks]
/// (findAlbumRest); [get] asks MusicBrainz for a path of its web service.
pub fn find_album_rest(name: &str, artist: Option<&str>, tracks: &[OwnedTrack], get: &dyn Fn(&str) -> Result<Value, Failure>) -> Result<AlbumRest, RestFailure> {
    let bare = without_edition(name);
    let wanted_name = escape_lucene(if bare.is_empty() { name } else { &bare });
    let wanted_artist = escape_lucene(artist.unwrap_or(""));
    if wanted_name.is_empty() || wanted_artist.is_empty() {
        return Err(RestFailure::Unnamed);
    }
    // No connection, told to slow down (MusicBrainz's 503), any other refusal (isNetworkError,
    // isThrottle).
    let failed = |failure: Failure| match failure {
        Failure::Unreachable => RestFailure::Offline,
        Failure::Refused(503 | 429) => RestFailure::Throttled,
        _ => RestFailure::Failed,
    };
    let kind = kind_named(name);
    let search = |query: &str| -> Result<Vec<Value>, RestFailure> {
        let path = format!("/release-group?query={}&fmt=json&limit=5", urlencoding(query));
        let found = get(&path).map_err(failed)?;
        let mut agreeing: Vec<Value> = found["release-groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|group| same_record_name(group["title"].as_str(), Some(name)))
            .cloned()
            .collect();
        agreeing.sort_by_key(|group| if group["primary-type"].as_str() == Some(kind) { 0 } else { 1 });
        Ok(agreeing)
    };
    let mut groups = search(&format!("releasegroup:\"{wanted_name}\" AND artist:\"{wanted_artist}\""))?;
    let vouched = !groups.is_empty();
    if !vouched {
        groups = search(&format!("releasegroup:\"{wanted_name}\""))?;
    }
    let mut best: Option<(Value, Chosen)> = None;
    for group in groups.iter().take(GROUPS_TRIED) {
        let id = group["id"].as_str().unwrap_or("");
        let browsed = get(&format!("/release?release-group={id}&inc=recordings+media+artist-credits&fmt=json&limit=100")).map_err(failed)?;
        let Some(chosen) = choose_release(browsed["releases"].as_array().map(Vec::as_slice).unwrap_or(&[]), tracks) else { continue };
        let all = chosen.covered == tracks.len();
        if best.as_ref().is_none_or(|(_, held)| chosen.covered > held.covered) {
            best = Some((group.clone(), chosen));
        }
        if all {
            break;
        }
    }
    let Some((group, chosen)) = best else { return Err(RestFailure::NotFound) };
    if !vouched && chosen.covered < tracks.len().min(2) {
        return Err(RestFailure::NotFound);
    }
    let by = credit_of(&chosen.release["artist-credit"]);
    let year = chosen.release["date"].as_str().and_then(|d| d.get(..4)).and_then(|y| y.parse::<i32>().ok()).filter(|y| *y > 1900);
    let title = [chosen.release["title"].as_str(), group["title"].as_str()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|t| !t.is_empty())
        .unwrap_or(name)
        .to_string();
    let discs = chosen.listing.iter().map(|l| l.disc).collect::<HashSet<_>>().len();
    let tracks = chosen
        .listing
        .iter()
        .zip(&chosen.held)
        .map(|(entry, have)| RestTrack {
            disc: entry.disc,
            position: entry.position,
            title: entry.title.clone(),
            length_sec: entry.length_sec,
            artist: (!entry.credit.is_empty() && fold_for_match(&entry.credit) != fold_for_match(&by)).then(|| entry.credit.clone()),
            have: have.clone(),
        })
        .collect();
    Ok(AlbumRest {
        group_id: group["id"].as_str().unwrap_or("").to_string(),
        release: Pressing { id: chosen.release["id"].as_str().unwrap_or("").to_string(), title, artist: by, year },
        discs,
        tracks,
        covered: chosen.covered,
        rivals: groups.len().saturating_sub(1),
    })
}

/// [text] as a URL's query writes it (encodeURIComponent).
fn urlencoding(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>().replace('+', "%20")
}
