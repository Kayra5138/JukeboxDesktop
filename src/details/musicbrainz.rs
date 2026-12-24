//! MusicBrainz, asked as the phone asks it (metadata/musicbrainz.ts): one request a second and
//! a little over, a refusal waited out and asked again; the artist found first and the recording
//! searched under it, the name read every way it can be, and the earliest recording of the
//! ones that agree taken. For the details' names only one search a reading
//! ([lookup_track_named]); for its tags the whole of it, genres from the recording, its record
//! and its artist ([lookup_track]).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

use super::genres::{Weighted, rank_genres};
use super::{Asked, Asking};
use crate::copies::version_words_of;
use crate::credit::{split_credit, without_brackets};
use crate::identify::{Identity, readings};
use crate::text::{Candidate, fold_for_match, js_round, match_score, trim_js};
use crate::web::{Failure, encode};

pub const ENDPOINT: &str = "https://musicbrainz.org/ws/2";

/// The service asks for no more than one request a second; a little more, as its window is
/// its own (REQUEST_INTERVAL_MS).
pub const REQUEST_INTERVAL: Duration = Duration::from_millis(1_400);

/// A 503 is "slow down": tried again after this, then twice and three times this, four goes
/// in all (THROTTLE_BACKOFF_MS, THROTTLE_TRIES; measured on the phone).
const THROTTLE_BACKOFF: Duration = Duration::from_millis(1_500);
const THROTTLE_TRIES: u32 = 4;

/// How close to the best hit an artist has to rank to be believed (MIN_ARTIST_SCORE).
const MIN_ARTIST_SCORE: f64 = 90.;

/// How many names out of one credit are tried (NAMES_TRIED).
const NAMES_TRIED: usize = 4;

/// Releases that are the package and not the song (REPACKAGED).
const REPACKAGED: &[&str] = &["Compilation", "Live", "Remix", "DJ-mix", "Mixtape/Street"];

/// Within this much of a file's length, in milliseconds, a recording of the artist's is taken
/// for it when its name finds nothing (SAME_LENGTH_MS).
const SAME_LENGTH_MS: f64 = 1_000.;

/// What MusicBrainz knows of a song (MusicBrainzMatch).
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub title: String,
    pub artist: String,
    /// Ranked, best first.
    pub genres: Vec<String>,
    pub year: Option<i64>,
    /// Whether the credit is one artist, where finding the song settled it.
    pub one_artist: Option<bool>,
    /// The release the recording is from, as far as the search said: for telling that two songs
    /// looked up together came off one record, not a record to file them under.
    pub release: Option<Release>,
}

/// A release group, by its id and the title it goes by (MusicBrainzMatch.release).
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub group_id: String,
    pub title: Option<String>,
}

/// What is kept between lookups: an artist found by its name, a record's genres by its id
/// (artistCache, releaseGroupCache). A library repeats itself.
#[derive(Default)]
pub struct Caches {
    artists: HashMap<String, Option<Resolved>>,
    groups: HashMap<String, Vec<Weighted>>,
}

#[derive(Clone)]
struct Resolved {
    id: String,
    genres: Vec<Weighted>,
}

/// What a lookup asks MusicBrainz with, and what it keeps.
pub struct MusicBrainz<'a> {
    pub asking: Asking<'a>,
    pub caches: &'a Mutex<Caches>,
}

/// The year a date starts with, where it is a year anybody recorded in (parseYear's test).
pub fn year_of(date: Option<&str>) -> Option<i64> {
    let year: f64 = trim_js(&date?.chars().take(4).collect::<String>()).parse().ok()?;
    (year.fract() == 0. && year > 1900.).then_some(year as i64)
}

/// Lucene's syntax taken out of a name, which would fail the whole query (escapeLucene).
pub fn escape_lucene(value: &str) -> String {
    static SYNTAX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"[+\-!(){}\[\]^"~*?:\\/]|&&|\|\|"#).expect("the phone's pattern")
    });
    trim_js(&SYNTAX.replace_all(value, " ")).to_string()
}

fn labels_of(entity: &Value) -> Vec<Weighted> {
    ["genres", "tags"]
        .iter()
        .flat_map(|key| entity[key].as_array().into_iter().flatten())
        .filter_map(|label| {
            Some(Weighted { name: label["name"].as_str()?.to_string(), count: label["count"].as_f64().unwrap_or(0.) })
        })
        .collect()
}

fn text<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value[key].as_str()
}

/// The release a recording is from: the first that is not a package of others (releaseGroupOf).
fn release_group_of(recording: &Value) -> Option<&Value> {
    let groups: Vec<&Value> = recording["releases"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|release| &release["release-group"])
        .filter(|group| group.is_object())
        .collect();
    let repackaged = |kind: &str| REPACKAGED.contains(&kind);
    let original = groups.iter().find(|group| {
        !repackaged(text(group, "primary-type").unwrap_or(""))
            && !group["secondary-types"].as_array().into_iter().flatten().any(|kind| kind.as_str().is_some_and(repackaged))
    });
    original.or(groups.first()).copied()
}

/// Whether the titles really agree, as Lucene's score cannot say (titlesAgree).
fn titles_agree(candidate: &str, wanted: &str) -> bool {
    fold_for_match(candidate) == fold_for_match(wanted)
        || match_score(wanted, &Candidate { title: candidate, artist: None, album: None }) > 0.
}

/// The earliest-dated of [recordings], the first where none has a date (earliest).
fn earliest(recordings: Vec<&Value>) -> Option<Value> {
    let year = |recording: &Value| year_of(text(recording, "first-release-date")).unwrap_or(i64::MAX);
    let mut best: Option<&Value> = None;
    for recording in recordings {
        if best.is_none_or(|best| year(recording) < year(best)) {
            best = Some(recording);
        }
    }
    best.cloned()
}

impl MusicBrainz<'_> {
    /// One request, a refusal to go so fast waited out and asked again (musicBrainzGet).
    pub fn get(&self, path: &str) -> Result<Value, Failure> {
        let mut attempt = 0;
        loop {
            match (self.asking.ask)(&format!("{ENDPOINT}{path}")) {
                Err(Failure::Refused(503)) if attempt < THROTTLE_TRIES - 1 => {
                    attempt += 1;
                    (self.asking.wait)(THROTTLE_BACKOFF * attempt)?;
                }
                answer => return answer,
            }
        }
    }

    fn caches(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.caches.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn resolve_artist(&self, name: &str) -> Result<Option<Resolved>, Failure> {
        let key = fold_for_match(name);
        if let Some(known) = self.caches().artists.get(&key) {
            return Ok(known.clone());
        }
        let escaped = escape_lucene(name);
        if escaped.is_empty() {
            self.caches().artists.insert(key, None);
            return Ok(None);
        }
        let search = self.get(&format!("/artist?query={}&fmt=json&limit=3", encode(&format!("\"{escaped}\""))))?;
        let best = search["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|artist| artist["score"].as_f64().unwrap_or(0.) >= MIN_ARTIST_SCORE);
        let Some(id) = best.and_then(|best| text(best, "id")) else {
            self.caches().artists.insert(key, None);
            return Ok(None);
        };
        let detail = self.get(&format!("/artist/{id}?inc=genres+tags&fmt=json"))?;
        let resolved = Resolved { id: id.to_string(), genres: labels_of(&detail) };
        self.caches().artists.insert(key, Some(resolved.clone()));
        Ok(Some(resolved))
    }

    fn release_group_genres(&self, id: &str) -> Result<Vec<Weighted>, Failure> {
        if let Some(known) = self.caches().groups.get(id) {
            return Ok(known.clone());
        }
        let detail = self.get(&format!("/release-group/{id}?inc=genres+tags&fmt=json"))?;
        let genres = labels_of(&detail);
        self.caches().groups.insert(id.to_string(), genres.clone());
        Ok(genres)
    }

    fn search_recordings(&self, query: &str, wanted: &str) -> Result<Option<Value>, Failure> {
        let search = self.get(&format!("/recording?query={}&fmt=json&limit=5", encode(query)))?;
        let asked = version_words_of(wanted);
        let agreeing = search["recordings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|recording| {
                let title = text(recording, "title").unwrap_or("");
                titles_agree(title, wanted) && version_words_of(title).iter().all(|word| asked.contains(word))
            })
            .collect();
        Ok(earliest(agreeing))
    }

    /// A record's genres, best first, by its release group: one request, kept (recordGenres).
    pub fn record_genres(&self, group_id: &str) -> Result<Vec<String>, Failure> {
        let genres = self.release_group_genres(group_id)?;
        Ok(rank_genres(&[Some(genres.as_slice())]))
    }

    /// One request under MusicBrainz's endpoint, paced and a refusal waited out as every other
    /// (musicBrainzGet): for the record looked up as a whole (album/rest.ts).
    pub fn get_path(&self, path: &str) -> Result<Value, Failure> {
        self.get(path)
    }

    /// Who and what a song is, its genres too (lookupTrack): each reading of its name in turn.
    pub fn lookup_track(&self, track: &Asked) -> Result<Option<Match>, Failure> {
        for identity in readings(&track.title, track.artist.as_deref()) {
            if let Some(found) = self.look_up_reading(&identity, track)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Who and what a song is in as few questions as its names allow: one search for the
    /// recording under the artist's name for each reading, nothing about genres
    /// (lookupTrackNamed).
    pub fn lookup_track_named(&self, track: &Asked) -> Result<Option<Match>, Failure> {
        for Identity { artist, title, .. } in readings(&track.title, track.artist.as_deref()) {
            let phrase = escape_lucene(&title);
            let credit = artist.as_deref().map(escape_lucene).unwrap_or_default();
            if credit.is_empty() || phrase.is_empty() {
                continue;
            }
            let Some(recording) = self.search_recordings(&format!("artist:\"{credit}\" AND recording:\"{phrase}\""), &title)?
            else {
                continue;
            };
            return Ok(Some(Match {
                title: text(&recording, "title").unwrap_or("").to_string(),
                artist: artist.unwrap_or_default(),
                genres: Vec::new(),
                year: year_of(text(&recording, "first-release-date")),
                one_artist: None,
                release: None,
            }));
        }
        Ok(None)
    }

    /// The one song of the artist's as long as the file, where the name found nothing (byLength).
    fn by_length(&self, artist: &str, duration_sec: f64, wanted: &str) -> Result<Option<Value>, Failure> {
        let ms = js_round(duration_sec * 1000.);
        let query = format!("arid:{artist} AND dur:[{} TO {}]", ms - SAME_LENGTH_MS, ms + SAME_LENGTH_MS);
        let search = self.get(&format!("/recording?query={}&fmt=json&limit=15", encode(&query)))?;
        let asked = version_words_of(wanted);
        let near: Vec<&Value> = search["recordings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|recording| {
                recording["length"].as_f64().is_some_and(|length| (length - ms).abs() <= SAME_LENGTH_MS)
                    && version_words_of(text(recording, "title").unwrap_or("")).iter().all(|word| asked.contains(word))
            })
            .collect();
        let mut songs: Vec<String> = near.iter().map(|r| fold_for_match(&without_brackets(text(r, "title").unwrap_or("")))).collect();
        songs.sort();
        songs.dedup();
        if songs.len() != 1 {
            return Ok(None);
        }
        Ok(earliest(near))
    }

    fn look_up_reading(&self, identity: &Identity, track: &Asked) -> Result<Option<Match>, Failure> {
        let Some(artist) = identity.artist.as_deref().filter(|a| !a.is_empty()) else { return Ok(None) };
        let phrase = escape_lucene(&identity.title);
        let mut names: Vec<&str> = Vec::new();
        for name in std::iter::once(artist).chain(identity.artists.iter().map(String::as_str)) {
            if !names.iter().any(|seen| fold_for_match(seen) == fold_for_match(name)) {
                names.push(name);
            }
        }
        names.truncate(NAMES_TRIED);

        let mut recording = None;
        let mut resolved: Option<Resolved> = None;
        let mut under: Option<&str> = None;
        for name in names {
            let found = self.resolve_artist(name)?;
            if resolved.is_none() {
                resolved = found.clone();
            }
            let Some(found) = found.filter(|_| !phrase.is_empty()) else { continue };
            recording = self.search_recordings(&format!("arid:{} AND recording:\"{phrase}\"", found.id), &identity.title)?;
            if recording.is_some() {
                resolved = Some(found);
                under = Some(name);
                break;
            }
        }
        // A work's name rather than a performer's (`Minecraft - C418 Aria Math`), unquoted.
        if recording.is_none() && !phrase.is_empty() {
            let query = format!("recording:({phrase}) AND release:({})", escape_lucene(artist));
            recording = self.search_recordings(&query, &identity.title)?;
        }
        // The artist known and the name not: perhaps in another writing than the catalogue's.
        if recording.is_none() && track.duration_sec > 0. {
            if let Some(resolved) = &resolved {
                recording = self.by_length(&resolved.id, track.duration_sec, &identity.title)?;
                if recording.is_some() {
                    under = Some(artist);
                }
            }
        }
        let Some(recording) = recording else { return Ok(None) };

        let group = release_group_of(&recording);
        let group_genres = match group.and_then(|group| text(group, "id")) {
            Some(id) => Some(self.release_group_genres(id)?),
            None => None,
        };
        let release = group.and_then(|group| {
            let title = text(group, "title").map(trim_js).filter(|t| !t.is_empty()).map(String::from);
            Some(Release { group_id: text(group, "id")?.to_string(), title })
        });
        let ambiguous = split_credit(Some(artist), None).len() > 1;
        let one_artist = match under {
            Some(under) if ambiguous => Some(fold_for_match(under) == fold_for_match(artist)),
            _ => None,
        };
        let own = labels_of(&recording);
        let artist_genres = resolved.map(|r| r.genres);
        Ok(Some(Match {
            title: text(&recording, "title").unwrap_or("").to_string(),
            artist: artist.to_string(),
            genres: rank_genres(&[Some(&own), group_genres.as_deref(), artist_genres.as_deref()]),
            year: year_of(text(&recording, "first-release-date")),
            one_artist,
            release,
        }))
    }
}
