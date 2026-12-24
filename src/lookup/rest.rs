//! A record as MusicBrainz lists it, and which of the library's songs are on it (the phone's
//! album/rest.ts findAlbumRest): asked for the record by its name and artist, the pressing the
//! library's songs came off chosen, and each song on that pressing said to be here or not. Two or
//! three requests as a rule and never more than five. Nothing here reaches out for itself: what
//! it asks goes through [Get], the one paced door to MusicBrainz in the app and a list of answers
//! in a test.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::records::{same_record_name, without_edition};
use crate::details::musicbrainz::{escape_lucene, year_of};
use crate::text::{VARIANT_MARKERS, bare_title, fold_for_match, js_round, trim_js};
use crate::web::{Failure, encode};

/// One question to MusicBrainz: a path under its endpoint, answered with the body (Get).
pub type Get<'a> = &'a dyn Fn(&str) -> Result<Value, Failure>;

/// A song of the record the library already has, as far as this needs to know it (OwnedTrack).
#[derive(Clone, Debug, PartialEq)]
pub struct Owned {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
}

/// A song of the pressing (RestTrack): who it is by only where that is not the record's artist,
/// and the library's own song that is it, if any.
#[derive(Clone, Debug, PartialEq)]
pub struct RestTrack {
    pub disc: i64,
    pub position: i64,
    pub title: String,
    pub length_sec: Option<f64>,
    pub artist: Option<String>,
    pub have: Option<String>,
}

/// The pressing a list was read off (AlbumRest.release).
#[derive(Clone, Debug, PartialEq)]
pub struct Pressing {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
}

/// The record found (AlbumRest).
#[derive(Clone, Debug, PartialEq)]
pub struct AlbumRest {
    pub group_id: String,
    pub release: Pressing,
    /// How many discs it is on.
    pub discs: usize,
    pub tracks: Vec<RestTrack>,
    pub covered: usize,
    pub rivals: usize,
}

/// Why there is no answer (RestFailure), and a stop passed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestFailure {
    Unnamed,
    NotFound,
    Offline,
    Throttled,
    Failed,
    Stopped,
}

/// Records of one name looked into before the best so far is kept (GROUPS_TRIED).
const GROUPS_TRIED: usize = 3;

/// A track of a pressing as it was listed (Listed).
#[derive(Clone, Debug)]
struct Listed {
    disc: i64,
    position: i64,
    title: String,
    length_sec: Option<f64>,
    credit: String,
}

/// A credit as it is printed: the names with whatever joins them (creditOf).
fn credit_of(credits: &Value) -> String {
    let printed: String = credits
        .as_array()
        .into_iter()
        .flatten()
        .map(|credit| format!("{}{}", credit["name"].as_str().unwrap_or(""), credit["joinphrase"].as_str().unwrap_or("")))
        .collect();
    trim_js(&printed).to_string()
}

static VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)video|vhs").expect("the phone's pattern"));

/// The tracks of one pressing in the order they play, only what can be listened to (listingOf).
fn listing_of(release: &Value) -> Vec<Listed> {
    let mut listed = Vec::new();
    for (index, medium) in release["media"].as_array().into_iter().flatten().enumerate() {
        if VIDEO.is_match(medium["format"].as_str().unwrap_or("")) {
            continue;
        }
        let disc = medium["position"].as_i64().unwrap_or(index as i64 + 1);
        for (at, track) in medium["tracks"].as_array().into_iter().flatten().enumerate() {
            let recording = &track["recording"];
            if recording["video"].as_bool() == Some(true) {
                continue;
            }
            let title = trim_js(track["title"].as_str().or_else(|| recording["title"].as_str()).unwrap_or("")).to_string();
            if title.is_empty() {
                continue;
            }
            let length = track["length"].as_f64().or_else(|| recording["length"].as_f64()).filter(|l| *l != 0.);
            listed.push(Listed {
                disc,
                position: track["position"].as_i64().unwrap_or(at as i64 + 1),
                title,
                length_sec: length.map(|length| js_round(length / 1000.)),
                credit: credit_of(&track["artist-credit"]),
            });
        }
    }
    listed
}

static BRACKETED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[]([^)\]]*)[)\]]").expect("the phone's pattern"));
static FEATURING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(feat|ft|featuring)\.?\s[^(\[]*").expect("the phone's pattern"));

/// A title without what one shop adds and another leaves off, a bracket kept where it says the
/// take is another one (looseTitle).
pub fn loose_title(title: &str) -> String {
    let another_take = |word: &str| VARIANT_MARKERS.contains(&word) || word == "acoustic";
    let stripped = BRACKETED.replace_all(title, |caught: &regex::Captures| {
        if fold_for_match(&caught[1]).split(' ').any(another_take) { caught[0].to_string() } else { String::new() }
    });
    let stripped = FEATURING.replace(&stripped, "");
    let folded = fold_for_match(&stripped);
    if folded.is_empty() { fold_for_match(title) } else { folded }
}

/// Gives each listed track that has none yet the library's song of the same title, as [key_of]
/// reads titles, those whose place agrees first (pair).
fn pair(listing: &[(i64, i64, String)], owned: &[Owned], held: &mut [Option<String>], used: &mut Vec<String>, key_of: &dyn Fn(&str) -> String) {
    let mut waiting: HashMap<String, Vec<&Owned>> = HashMap::new();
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
            let Some(candidates) = waiting.get_mut(&key_of(title)).filter(|c| !c.is_empty()) else { continue };
            let at = if placed {
                candidates.iter().position(|track| track.track_number == Some(*position) && track.disc_number.unwrap_or(1) == *disc)
            } else {
                Some(0)
            };
            let Some(at) = at else { continue };
            let found = candidates.remove(at);
            held[index] = Some(found.id.clone());
            used.push(found.id.clone());
        }
    }
}

/// Which of the library's songs each listed track is (matchTracks): titles as written first,
/// then by the looser reading.
pub fn match_tracks(listing: &[(i64, i64, String)], owned: &[Owned]) -> Vec<Option<String>> {
    let mut held = vec![None; listing.len()];
    let mut used = Vec::new();
    pair(listing, owned, &mut held, &mut used, &fold_for_match);
    pair(listing, owned, &mut held, &mut used, &loose_title);
    held
}

struct Chosen {
    release: Value,
    listing: Vec<Listed>,
    held: Vec<Option<String>>,
    covered: usize,
    at: usize,
}

/// The one pressing to read a record's list from (chooseRelease): the one most of the library's
/// songs are on, an official one, the shortest, the earliest, the first listed.
fn choose_release(releases: &[Value], owned: &[Owned]) -> Option<Chosen> {
    let official = |release: &Value| usize::from(release["status"].as_str() != Some("Official"));
    let dated = |release: &Value| release["date"].as_str().filter(|d| !d.is_empty()).unwrap_or("9999").to_string();
    let before = |one: &Chosen, other: &Chosen| {
        use std::cmp::Ordering;
        let by = other
            .covered
            .cmp(&one.covered)
            .then_with(|| official(&one.release).cmp(&official(&other.release)))
            .then_with(|| one.listing.len().cmp(&other.listing.len()))
            .then_with(|| dated(&one.release).cmp(&dated(&other.release)))
            .then_with(|| one.at.cmp(&other.at));
        by == Ordering::Less
    };
    let mut best: Option<Chosen> = None;
    for (at, release) in releases.iter().enumerate() {
        let listing = listing_of(release);
        if listing.is_empty() {
            continue;
        }
        let titles: Vec<(i64, i64, String)> = listing.iter().map(|l| (l.disc, l.position, l.title.clone())).collect();
        let held = match_tracks(&titles, owned);
        let covered = held.iter().filter(|h| h.is_some()).count();
        let entry = Chosen { release: release.clone(), listing, held, covered, at };
        if best.as_ref().is_none_or(|best| before(&entry, best)) {
            best = Some(entry);
        }
    }
    best
}

/// What kind of record the library's name says it is (kindNamed).
fn kind_named(name: &str) -> &'static str {
    static SAID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s-\s+(single|ep)\s*$").expect("the phone's pattern"));
    match SAID.captures(name).map(|c| c[1].to_lowercase()).as_deref() {
        Some("single") => "Single",
        Some("ep") => "EP",
        _ => "Album",
    }
}

/// Looks a record up and says what is on it (findAlbumRest).
pub fn find_album_rest(name: &str, artist: Option<&str>, tracks: &[Owned], get: Get) -> Result<AlbumRest, RestFailure> {
    let plain = without_edition(name);
    let asked = escape_lucene(if plain.is_empty() { name } else { &plain });
    let by = escape_lucene(artist.unwrap_or(""));
    if asked.is_empty() || by.is_empty() {
        return Err(RestFailure::Unnamed);
    }
    let failed = |failure: Failure| match failure {
        Failure::Stopped => RestFailure::Stopped,
        Failure::Unreachable => RestFailure::Offline,
        Failure::Refused(429 | 503) => RestFailure::Throttled,
        _ => RestFailure::Failed,
    };
    let search = |query: &str| -> Result<Vec<Value>, RestFailure> {
        let found = get(&format!("/release-group?query={}&fmt=json&limit=5", encode(query))).map_err(failed)?;
        let mut agreeing: Vec<Value> = found["release-groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|group| same_record_name(group["title"].as_str(), Some(name)))
            .cloned()
            .collect();
        let kind = kind_named(name);
        // Stable, so within a kind they stay in the order they were ranked.
        agreeing.sort_by_key(|group| usize::from(group["primary-type"].as_str() != Some(kind)));
        Ok(agreeing)
    };
    let mut groups = search(&format!("releasegroup:\"{asked}\" AND artist:\"{by}\""))?;
    let vouched = !groups.is_empty();
    if !vouched {
        groups = search(&format!("releasegroup:\"{asked}\""))?;
    }
    let mut best: Option<(&Value, Chosen)> = None;
    for group in groups.iter().take(GROUPS_TRIED) {
        let id = group["id"].as_str().unwrap_or("");
        let browsed =
            get(&format!("/release?release-group={id}&inc=recordings+media+artist-credits&fmt=json&limit=100")).map_err(failed)?;
        let releases: Vec<Value> = browsed["releases"].as_array().cloned().unwrap_or_default();
        let Some(chosen) = choose_release(&releases, tracks) else { continue };
        let all = chosen.covered == tracks.len();
        if best.as_ref().is_none_or(|(_, best)| chosen.covered > best.covered) {
            best = Some((group, chosen));
        }
        if all {
            break;
        }
    }
    let Some((group, chosen)) = best else { return Err(RestFailure::NotFound) };
    if !vouched && chosen.covered < 2.min(tracks.len()) {
        return Err(RestFailure::NotFound);
    }
    let by = credit_of(&chosen.release["artist-credit"]);
    let trimmed = |value: &Value| value.as_str().map(trim_js).filter(|t| !t.is_empty()).map(String::from);
    let mut discs: Vec<i64> = chosen.listing.iter().map(|entry| entry.disc).collect();
    discs.sort_unstable();
    discs.dedup();
    Ok(AlbumRest {
        group_id: group["id"].as_str().unwrap_or("").to_string(),
        release: Pressing {
            id: chosen.release["id"].as_str().unwrap_or("").to_string(),
            title: trimmed(&chosen.release["title"]).or_else(|| trimmed(&group["title"])).unwrap_or_else(|| name.to_string()),
            artist: by.clone(),
            year: year_of(chosen.release["date"].as_str()),
        },
        discs: discs.len(),
        tracks: chosen
            .listing
            .iter()
            .zip(&chosen.held)
            .map(|(entry, have)| RestTrack {
                disc: entry.disc,
                position: entry.position,
                title: entry.title.clone(),
                length_sec: entry.length_sec,
                artist: Some(entry.credit.clone()).filter(|credit| !credit.is_empty() && fold_for_match(credit) != fold_for_match(&by)),
                have: have.clone(),
            })
            .collect(),
        covered: chosen.covered,
        rivals: groups.len().saturating_sub(1),
    })
}
