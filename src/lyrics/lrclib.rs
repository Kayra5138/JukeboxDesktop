//! LRCLIB, the open lyrics database made for players (no key, no account), asked as the phone
//! asks it in lrclib.ts: the exact lookup with the album and the length, then the length alone,
//! then the name alone, each by the song's own name before the tagged one; last a search whose
//! answers are refused unless their length is within four seconds and their names agree. An
//! instrumental is nothing found. One request a second, as the phone paces itself, whoever asks.

use std::time::Duration;

use serde_json::Value;

use super::local::{Lyrics, js_round};
use super::lrc::is_synced;
use crate::credit::without_packaging;
use crate::identify::identify;
use crate::text::{self, bare_title, match_score};
use crate::web::{self, Pacer, encode};

const ENDPOINT: &str = "https://lrclib.net/api";

/// The phone's REQUEST_INTERVAL_MS: a second between requests, whoever asks.
static PACE: Pacer = Pacer::new(Duration::from_secs(1));

/// Two versions of a song within this many seconds are the same recording.
const DURATION_TOLERANCE_SEC: f64 = 4.;

/// What a song is asked about by (LyricsQuery).
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_sec: Option<f64>,
}

/// Why no answer came: LRCLIB not reached (kept an hour), it answered with something other than
/// an answer (nothing kept), or the asking was called off for another song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Refused,
    Stopped,
}

/// What asks LRCLIB: a path and its query (`/get?…`) in, the answer out, none for a 404.
pub type Ask<'a> = dyn FnMut(&str) -> Result<Option<Value>, Failure> + 'a;

/// The query of a request: what is known, each `key=value`, the empty left out (query).
fn query(params: &[(&str, Option<&str>)]) -> String {
    params
        .iter()
        .filter_map(|(key, value)| value.filter(|v| !v.is_empty()).map(|v| format!("{key}={}", encode(v))))
        .collect::<Vec<_>>()
        .join("&")
}

/// The song's name as a lyrics site has it: no artist in front, nothing about the upload (songOf).
fn song_of(track: &Query) -> String {
    without_packaging(&bare_title(&track.title, track.artist.as_deref()))
}

/// A file with no artist, named `Artist - Title` as a download is, asked about by that artist (named).
fn named(track: &Query) -> Query {
    if track.artist.as_deref().is_some_and(|a| !a.is_empty()) {
        return track.clone();
    }
    let identity = identify(&track.title, None);
    match identity.artist.filter(|a| !a.is_empty()) {
        Some(artist) => Query { artist: Some(artist), title: identity.title, ..track.clone() },
        None => track.clone(),
    }
}

/// An entry's words, none for an instrumental or an entry with neither kind (toLyrics).
fn to_lyrics(record: &Value) -> Option<Lyrics> {
    if record["instrumental"].as_bool() == Some(true) {
        return None;
    }
    let plain = record["plainLyrics"].as_str();
    let synced = record["syncedLyrics"].as_str();
    if plain.is_none_or(str::is_empty) && synced.is_none_or(str::is_empty) {
        return None;
    }
    Some(Lyrics { plain: plain.map(String::from), synced: synced.filter(|s| is_synced(Some(s))).map(String::from) })
}

/// A whole number of seconds, written as JavaScript writes it.
fn seconds(duration: Option<f64>) -> Option<String> {
    duration.filter(|d| *d != 0. && !d.is_nan()).map(|d| format!("{}", js_round(d) as i64))
}

/// The words for one song, none where LRCLIB has none (fetchLyrics).
pub fn fetch_lyrics(asked: &Query, ask: &mut Ask) -> Result<Option<Lyrics>, Failure> {
    let track = named(asked);
    let Some(artist) = track.artist.clone().filter(|a| !a.is_empty()) else { return search_lyrics(&track, ask) };
    let duration = seconds(track.duration_sec);
    let mut titles: Vec<String> = Vec::new();
    for title in [song_of(&track), bare_title(&track.title, Some(&artist)), track.title.clone()] {
        if !titles.contains(&title) {
            titles.push(title);
        }
    }
    let with = |title: &str, album: Option<&str>, duration: Option<&str>| {
        query(&[("artist_name", Some(&artist)), ("track_name", Some(title)), ("album_name", album), ("duration", duration)])
    };
    let mut attempts: Vec<String> = Vec::new();
    let all = titles
        .iter()
        .map(|t| with(t, track.album.as_deref(), duration.as_deref()))
        .chain(titles.iter().map(|t| with(t, None, duration.as_deref())))
        .chain(titles.iter().map(|t| with(t, None, None)));
    // The same address asked once: with nothing to narrow by, the narrower ones are the same.
    for attempt in all {
        if !attempts.contains(&attempt) {
            attempts.push(attempt);
        }
    }
    for params in attempts {
        let Some(found) = ask(&format!("/get?{params}"))? else { continue };
        // An instrumental or an empty entry is about that entry, not the song: the next has words.
        if let Some(lyrics) = to_lyrics(&found) {
            return Ok(Some(lyrics));
        }
    }
    search_lyrics(&track, ask)
}

/// The search, asked broadly and then mostly refused (searchLyrics): the length decides, the
/// names have only to agree.
fn search_lyrics(track: &Query, ask: &mut Ask) -> Result<Option<Lyrics>, Failure> {
    let song = song_of(track);
    let artist = track.artist.as_deref().filter(|a| !a.is_empty());
    let params = match artist {
        Some(artist) => query(&[("artist_name", Some(artist)), ("track_name", Some(&song))]),
        None => query(&[("q", Some(&song))]),
    };
    let results = ask(&format!("/search?{params}"))?;
    let Some(results) = results.as_ref().and_then(Value::as_array) else { return Ok(None) };
    let wanted = track.duration_sec.filter(|d| *d != 0. && !d.is_nan()).map(js_round);
    let asked = [artist, Some(track.title.as_str()).filter(|t| !t.is_empty())]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    for record in results {
        if let Some(wanted) = wanted {
            let Some(duration) = record["duration"].as_f64() else { continue };
            if (duration - wanted).abs() > DURATION_TOLERANCE_SEC {
                continue;
            }
        }
        let candidate = text::Candidate {
            title: record["trackName"].as_str().unwrap_or_default(),
            artist: record["artistName"].as_str(),
            album: None,
        };
        if match_score(&asked, &candidate) == 0. {
            continue;
        }
        if let Some(lyrics) = to_lyrics(record) {
            return Ok(Some(lyrics));
        }
    }
    Ok(None)
}

/// Every entry LRCLIB has of the song at its length, each with words (fetchLyricsVersions): the
/// catalogue files a Japanese song as written and romanised, and whoever asks picks by writing.
/// By name and artist, then by name alone, the second only if the first had none; nothing for a
/// song whose length is not known, as length is what tells one recording from another.
pub fn fetch_lyrics_versions(asked: &Query, ask: &mut Ask) -> Result<Vec<Lyrics>, Failure> {
    let Some(duration) = asked.duration_sec.filter(|d| *d != 0. && !d.is_nan()) else { return Ok(Vec::new()) };
    let wanted = js_round(duration);
    let track = named(asked);
    let title = song_of(&track);
    let searches = match track.artist.as_deref().filter(|a| !a.is_empty()) {
        Some(artist) => vec![query(&[("artist_name", Some(artist)), ("track_name", Some(&title))]), query(&[("track_name", Some(&title))])],
        None => vec![query(&[("q", Some(&title))])],
    };
    let mut versions = Vec::new();
    let mut seen = Vec::new();
    for params in searches {
        let results = ask(&format!("/search?{params}"))?;
        for record in results.as_ref().and_then(Value::as_array).into_iter().flatten() {
            let id = record["id"].as_i64();
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let Some(length) = record["duration"].as_f64() else { continue };
            if (length - wanted).abs() > DURATION_TOLERANCE_SEC {
                continue;
            }
            if let Some(lyrics) = to_lyrics(record) {
                versions.push(lyrics);
            }
        }
        if !versions.is_empty() {
            break;
        }
    }
    Ok(versions)
}

/// Words a person may choose from, as LRCLIB has them (LyricsCandidate): which entry, its names,
/// its length, whether it is timed, and the words themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_sec: Option<f64>,
    pub synced: bool,
    pub lyrics: Lyrics,
}

/// Everything LRCLIB has for a freely typed search, for a person to choose from
/// (findLyricsCandidates). Nothing is ruled out by its length, unlike the automatic lookup: a
/// song whose length is recorded oddly never finds its words there, and choosing by hand is the
/// way round that. An instrumental, or an entry with no words, is left out; nothing typed asks
/// nothing.
pub fn find_candidates(search: &str, ask: &mut Ask) -> Result<Vec<Candidate>, Failure> {
    let trimmed = text::trim_js(search);
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let results = ask(&format!("/search?{}", query(&[("q", Some(trimmed))])))?;
    let Some(results) = results.as_ref().and_then(Value::as_array) else { return Ok(Vec::new()) };
    Ok(results
        .iter()
        .filter_map(|record| {
            let lyrics = to_lyrics(record)?;
            Some(Candidate {
                id: record["id"].as_i64().unwrap_or_default(),
                title: record["trackName"].as_str().unwrap_or_default().to_string(),
                artist: record["artistName"].as_str().unwrap_or_default().to_string(),
                album: record["albumName"].as_str().map(String::from),
                duration_sec: record["duration"].as_f64(),
                synced: lyrics.synced.is_some(),
                lyrics,
            })
        })
        .collect())
}

/// Whether [candidate] is as long as a song of [duration] (sameLength); no, where either length
/// is not known.
pub fn same_length(candidate: &Candidate, duration: Option<f64>) -> bool {
    match (duration, candidate.duration_sec) {
        (Some(song), Some(theirs)) => song > 0. && (theirs - song).abs() <= DURATION_TOLERANCE_SEC,
        _ => false,
    }
}

/// Candidates as a person is shown them: as long as the song first, since those are the same
/// recording, the timed before the plain, the rest in the database's order (rankCandidates).
pub fn rank_candidates(found: &[Candidate], duration: Option<f64>) -> Vec<Candidate> {
    let worth = |c: &Candidate| (if same_length(c, duration) { 0 } else { 2 }) + if c.synced { 0 } else { 1 };
    let mut ranked = found.to_vec();
    ranked.sort_by_key(worth);
    ranked
}

/// Asks LRCLIB itself, a second after the last request, unless [stopped] says the song is gone
/// by: a 404 is no words, a failure to reach it is unreachable, anything else refused.
pub fn ask_lrclib(path: &str, stopped: &dyn Fn() -> bool) -> Result<Option<Value>, Failure> {
    PACE.turn(stopped).map_err(|_| Failure::Stopped)?;
    match web::get_json(&format!("{ENDPOINT}{path}")) {
        Ok(answer) => Ok(Some(answer)),
        Err(web::Failure::Refused(404)) => Ok(None),
        Err(web::Failure::Unreachable) => Err(Failure::Unreachable),
        Err(web::Failure::Stopped) => Err(Failure::Stopped),
        Err(web::Failure::Refused(_) | web::Failure::Unreadable) => Err(Failure::Refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/lyrics.json")).unwrap()
    }

    /// LRCLIB played by the export's table of answers: the first rule whose endpoint and
    /// parameters agree answers; else a 404 from /get, nothing from /search.
    fn answer(rules: &[Value], path: &str) -> Result<Option<Value>, Failure> {
        let address = url::Url::parse(&format!("{ENDPOINT}{path}")).unwrap();
        let endpoint = if address.path().ends_with("/search") { "search" } else { "get" };
        let params: Vec<(String, String)> = address.query_pairs().map(|(k, v)| (k.into(), v.into())).collect();
        let agrees = |rule: &&Value| {
            rule["path"] == endpoint
                && rule["when"].as_object().is_none_or(|when| {
                    when.iter().all(|(k, v)| params.iter().any(|(pk, pv)| pk == k && Some(pv.as_str()) == v.as_str()))
                })
        };
        let Some(rule) = rules.iter().find(agrees) else {
            return Ok(if endpoint == "get" { None } else { Some(Value::Array(Vec::new())) });
        };
        if rule["fail"] == "network" {
            return Err(Failure::Unreachable);
        }
        match rule["status"].as_u64() {
            Some(404) => Ok(None),
            Some(status) if status >= 400 => Err(Failure::Refused),
            _ => Ok(Some(rule["body"].clone())),
        }
    }

    /// The phone's own lookups of made-up songs against the same table: every address asked, in
    /// order, and what came of it (data/lyrics.json).
    #[test]
    fn asks_lrclib_as_the_phone_does() {
        for case in data()["fetches"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let track = &case["track"];
            let query = Query {
                title: track["title"].as_str().unwrap().into(),
                artist: track["artist"].as_str().map(String::from),
                album: track["album"].as_str().map(String::from),
                duration_sec: track["durationSec"].as_f64(),
            };
            let rules = case["rules"].as_array().unwrap().clone();
            let mut asked = Vec::new();
            let mut ask = |path: &str| {
                asked.push(format!("{ENDPOINT}{path}"));
                answer(&rules, path)
            };
            let outcome = fetch_lyrics(&query, &mut ask);
            let phone: Vec<&str> = case["asked"].as_array().unwrap().iter().map(|u| u.as_str().unwrap()).collect();
            assert_eq!(asked, phone, "{name}");
            match case["failed"].as_str() {
                Some("unreachable") => assert_eq!(outcome, Err(Failure::Unreachable), "{name}"),
                Some(_) => assert_eq!(outcome, Err(Failure::Refused), "{name}"),
                None => {
                    let found = &case["found"];
                    let phone = found.as_object().map(|_| Lyrics {
                        plain: found["plain"].as_str().map(String::from),
                        synced: found["synced"].as_str().map(String::from),
                    });
                    assert_eq!(outcome, Ok(phone), "{name}");
                }
            }
        }
    }

    /// LRCLIB itself, once, for a song it is sure to have: asks over the network, so only with
    /// `--ignored`.
    #[test]
    #[ignore]
    fn asks_lrclib_itself() {
        let query = Query {
            title: "Bohemian Rhapsody".into(),
            artist: Some("Queen".into()),
            album: Some("A Night at the Opera".into()),
            duration_sec: Some(354.),
        };
        let found = fetch_lyrics(&query, &mut |path| ask_lrclib(path, &|| false)).unwrap();
        assert!(found.is_some_and(|words| is_synced(words.synced.as_deref())));
    }

    #[test]
    fn ranks_candidates_as_the_phone_does() {
        let candidates: Vec<Candidate> = [(1, Some(100.), false), (2, Some(240.), false), (3, Some(238.), true), (4, None, true),
            (5, Some(244.5), true), (6, Some(236.), false), (7, Some(300.), true)]
            .into_iter()
            .map(|(id, duration_sec, synced)| Candidate {
                id,
                title: format!("t{id}"),
                artist: "a".into(),
                album: None,
                duration_sec,
                synced,
                lyrics: Lyrics { plain: Some("p".into()), synced: synced.then(|| "[00:01.00]s".into()) },
            })
            .collect();
        for case in data()["ranked"].as_array().unwrap() {
            let duration = case["duration"].as_f64();
            let order: Vec<i64> = rank_candidates(&candidates, duration).iter().map(|c| c.id).collect();
            let phone: Vec<i64> = case["order"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            assert_eq!(order, phone, "{duration:?}");
            let same: Vec<bool> = candidates.iter().map(|c| same_length(c, duration)).collect();
            let phone: Vec<bool> = case["same"].as_array().unwrap().iter().map(|v| v.as_bool().unwrap()).collect();
            assert_eq!(same, phone, "{duration:?}");
        }
    }

    /// The phone's own searches by hand against the same table: the address asked and every
    /// entry it offered, or how it failed (data/lyrics.json `searches`).
    #[test]
    fn searches_by_hand_as_the_phone_does() {
        for case in data()["searches"].as_array().unwrap() {
            let typed = case["query"].as_str().unwrap();
            let rules = case["rules"].as_array().unwrap().clone();
            let mut asked = Vec::new();
            let mut ask = |path: &str| {
                asked.push(format!("{ENDPOINT}{path}"));
                answer(&rules, path)
            };
            let outcome = find_candidates(typed, &mut ask);
            let phone: Vec<&str> = case["asked"].as_array().unwrap().iter().map(|u| u.as_str().unwrap()).collect();
            assert_eq!(asked, phone, "{typed}");
            match case["failed"].as_str() {
                Some("unreachable") => assert_eq!(outcome, Err(Failure::Unreachable), "{typed}"),
                Some(_) => assert_eq!(outcome, Err(Failure::Refused), "{typed}"),
                None => {
                    let phone: Vec<Candidate> = case["found"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|c| Candidate {
                            id: c["id"].as_i64().unwrap(),
                            title: c["title"].as_str().unwrap().into(),
                            artist: c["artist"].as_str().unwrap().into(),
                            album: c["album"].as_str().map(String::from),
                            duration_sec: c["durationSec"].as_f64(),
                            synced: c["synced"].as_bool().unwrap(),
                            lyrics: Lyrics {
                                plain: c["lyrics"]["plain"].as_str().map(String::from),
                                synced: c["lyrics"]["synced"].as_str().map(String::from),
                            },
                        })
                        .collect();
                    assert_eq!(outcome, Ok(phone), "{typed}");
                }
            }
        }
    }
}
