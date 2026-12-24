//! Deezer, asked two things ListenBrainz cannot be: who its own catalogue files beside an artist,
//! and which of an artist's songs are the ones people know (the phone's discover/deezer.ts); and
//! thirty seconds of a song somebody tapped, to hear while it is fetched.
//!
//! What leaves the machine, and to whom: to Deezer, which is a company and not a foundation, an
//! artist's name where its Deezer id is not already known, and then artist ids; a song's name
//! only at the moment somebody taps it. Nobody is told what was played, how often, or what is in
//! the library; no account, key or token goes with any of it.
//!
//! These endpoints answer with no key, and that is tolerated and not granted. Deezer's terms
//! (developers.deezer.com/termsofuse, read by the phone's author on 13 October 2026) are written
//! for a registered developer, registration has been closed since 2024, they limit use to a
//! non-commercial purpose and let Deezer restrict or remove access at any time. The owner of the
//! app read that and chose to use it. So nothing here may be relied on: a build must come out
//! whole with every one of these calls refused.
//!
//! What each answered, asked by hand on 13 October 2026 (the phone's notes):
//! `GET /search/artist?q=AURORA&limit=10` the best matches for the words first, which is not
//! always the artist; `GET /artist/{id}/related?limit=20` nearest first, empty for a small
//! artist; `GET /artist/{id}/top?limit=50` most played first, `title_version` the bracket and
//! `artist` who the track is filed under, which for a guest spot is somebody else; `GET
//! /track/{id}` one track, not in a `data` list, its `preview` thirty seconds as an MP3 at an
//! address signed for a short while; `GET /search/track?q=…&limit=8` the words as they come (the
//! form with fields in it answered nothing for a title with commas). A refusal is a 200 with
//! `{ "error": { "code": … } }`; code 4 is the quota, fifty requests in five seconds by the
//! unofficial word, kept under by pacing.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::web::{self, Failure, Pacer};

const API: &str = "https://api.deezer.com";

/// Eight a second at the very most, against the ten the unofficial figure allows (BETWEEN_MS).
static TURN: Pacer = Pacer::new(Duration::from_millis(120));
/// Shorter than the app's usual wait: this is the witness a build can do without (TIMEOUT_MS).
const TIMEOUT: Duration = Duration::from_secs(8);
const QUOTA: i64 = 4;
const NO_DATA: i64 = 800;

/// One question, at Deezer's pace and within its own deadline (ask). A refusal comes as an
/// answer: over the quota is asked once more after a breath and is then a 429; "no data" is a
/// 404, there is no such artist; anything else is a refusal.
fn ask(path: &str, stopped: &dyn Fn() -> bool, again: bool) -> Result<Value, Failure> {
    TURN.turn(stopped)?;
    let body = web::get_json_within(&format!("{API}{path}"), TIMEOUT).map_err(|failure| if stopped() { Failure::Stopped } else { failure })?;
    let Some(refusal) = body.get("error").filter(|refusal| super::js::truthy(refusal)) else { return Ok(body) };
    let code = refusal.get("code").and_then(Value::as_i64);
    if code == Some(QUOTA) {
        if again {
            web::wait(Duration::from_millis(1_500), stopped)?;
            return ask(path, stopped, false);
        }
        return Err(Failure::Refused(429));
    }
    Err(Failure::Refused(if code == Some(NO_DATA) { 404 } else { 403 }))
}

/// An artist as Deezer files it (DeezerArtist).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeezerArtist {
    pub id: i64,
    pub name: String,
    pub fans: Option<f64>,
}

/// One line of an artist's most played, as far as this reads it (DeezerTrack). `short` and
/// `version` are the title without its bracket and the bracket; `artist_id` who the track is
/// filed under. `preview` is where thirty seconds of it can be heard, signed and good for a short
/// while only: to be used when it is read and never kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeezerTrack {
    pub id: i64,
    pub title: String,
    pub short: String,
    pub version: String,
    pub duration_sec: Option<f64>,
    pub rank: f64,
    pub artist_id: Option<i64>,
    pub artist_name: String,
    pub album: Option<String>,
    pub cover: Option<String>,
    #[serde(default)]
    pub preview: Option<String>,
}

fn rows(body: &Value) -> &[Value] {
    body.get("data").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// A number's whole part, as an id is kept.
fn id_of(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_f64().map(|n| n as i64))
}

/// A string that is there and says something (`!!row.name`, `row.title_short || …`).
fn said(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty())
}

pub fn read_artists(body: &Value) -> Vec<DeezerArtist> {
    rows(body)
        .iter()
        .filter_map(|row| {
            let id = id_of(row.get("id").filter(|id| id.is_number()))?;
            let name = said(row.get("name"))?;
            Some(DeezerArtist { id, name: name.to_string(), fans: row.get("nb_fan").and_then(Value::as_f64) })
        })
        .collect()
}

pub fn read_tracks(body: &Value) -> Vec<DeezerTrack> {
    rows(body)
        .iter()
        .filter_map(|row| {
            let id = id_of(row.get("id").filter(|id| id.is_number()))?;
            let title = said(row.get("title"))?;
            let album = row.get("album");
            // `??`, not `||`: an empty name or sleeve is kept as the answer gave it.
            let kept = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
            Some(DeezerTrack {
                id,
                title: title.to_string(),
                short: said(row.get("title_short")).unwrap_or(title).to_string(),
                version: kept(row.get("title_version")).unwrap_or_default(),
                duration_sec: row.get("duration").and_then(Value::as_f64).filter(|d| *d != 0. && !d.is_nan()),
                rank: row.get("rank").and_then(Value::as_f64).unwrap_or(0.),
                artist_id: id_of(row.pointer("/artist/id")),
                artist_name: kept(row.pointer("/artist/name")).unwrap_or_default(),
                album: kept(album.and_then(|album| album.get("title"))),
                cover: kept(album.and_then(|album| album.get("cover_medium").filter(|cover| !cover.is_null())))
                    .or_else(|| kept(album.and_then(|album| album.get("cover")))),
                preview: said(row.get("preview")).map(str::to_string),
            })
        })
        .collect()
}

/// The artists a search for a name comes back with, best match first (searchArtists). Whether
/// one is the artist is the caller's to say.
pub fn search_artists(name: &str, stopped: &dyn Fn() -> bool) -> Result<Vec<DeezerArtist>, Failure> {
    Ok(read_artists(&ask(&format!("/search/artist?q={}&limit=10", web::encode(name)), stopped, true)?))
}

/// Who the catalogue files beside an artist, nearest first (relatedArtists).
pub fn related_artists(id: i64, stopped: &dyn Fn() -> bool) -> Result<Vec<DeezerArtist>, Failure> {
    Ok(read_artists(&ask(&format!("/artist/{id}/related?limit=20"), stopped, true)?))
}

/// An artist's most played, the most played first (topTracks).
pub fn top_tracks(id: i64, limit: usize, stopped: &dyn Fn() -> bool) -> Result<Vec<DeezerTrack>, Failure> {
    Ok(read_tracks(&ask(&format!("/artist/{id}/top?limit={limit}"), stopped, true)?))
}

/// One track by Deezer's number for it, or None where there is none (trackById). What this tells
/// Deezer is one song, at the moment somebody taps it.
pub fn track_by_id(id: i64, stopped: &dyn Fn() -> bool) -> Result<Option<DeezerTrack>, Failure> {
    let row = ask(&format!("/track/{id}"), stopped, true)?;
    Ok(read_tracks(&serde_json::json!({ "data": [row] })).into_iter().next())
}

/// The tracks a search for some words comes back with, best match first (searchTracks).
pub fn search_tracks(words: &str, stopped: &dyn Fn() -> bool) -> Result<Vec<DeezerTrack>, Failure> {
    Ok(read_tracks(&ask(&format!("/search/track?q={}&limit=8", web::encode(words)), stopped, true)?))
}
