//! ListenBrainz, asked what goes with what (the phone's discover/listenbrainz.ts): chosen because
//! it answers without an account, a key or a registered application, and because what it knows
//! is built from what its users actually played, artists that keep turning up in the same
//! sittings, so its suggestions are listening habits rather than a catalogue's idea of a genre.
//!
//! Nothing about the listener is said in any of it: every request names an artist, a recording
//! or a tag and nothing else, and none carries a token. Its labs host carries the similarity
//! indexes and the main host everything else; they are two services, each with its own limit and
//! so its own line of turns, and a build asks both at once.
//!
//! What a build asks of it: who is near each artist somebody plays (one request an artist, on
//! the labs host), how many people play each of those neighbours (one request), and what else it
//! knows of them, their genres and where Deezer keeps them (one or two). The radio is asked only
//! for an artist Deezer has nothing for; its maintainers have said it is to need a login, and
//! when it starts answering 401 that path is simply closed (pool.rs's `closing`).
//!
//! The shapes read here are those the phone's file records, asked by hand on 9 and 13 October
//! 2026; its comments there say what each answered and why each question is put as it is. The
//! readers are held to the phone's own readings of its recorded answers (data/discover).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::rank::Candidate;
use crate::text::trim_js;
use crate::web::{self, Failed, Failure, Pacer, encode};

/// The main host, and the labs host with the similarity indexes (API, LABS).
pub const API: &str = "https://api.listenbrainz.org/1";
pub const LABS: &str = "https://labs.api.listenbrainz.org";

/// Which of the two hosts a question goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Api,
    Labs,
}

impl Host {
    pub fn address(self) -> &'static str {
        match self {
            Host::Api => API,
            Host::Labs => LABS,
        }
    }
}

/// Which index to read (ARTIST_INDEX): the widest the service offers, twenty years of listens
/// rather than six months, which is what a personal library wants; a quiet artist with few
/// listeners has nothing at all in the short windows. Copied from the list of names the service
/// answers a 400 with, since a name it does not know fails the whole request.
pub const ARTIST_INDEX: &str =
    "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";

/// A gap between calls to one host (BETWEEN_MS): the main host says thirty to a window of about
/// ten seconds, and this keeps to twenty-five of them with nobody counting.
pub const BETWEEN: Duration = Duration::from_millis(400);

/// The longest a refusal's "come back in" is believed for; past it the build goes on without
/// (LONGEST_WAIT_MS).
pub const LONGEST_WAIT: Duration = Duration::from_millis(15_000);

/// What a refusal that does not say how long is waited out for.
const UNSAID_WAIT_MS: f64 = 2_000.;

/// Each host's own line of turns, whoever asks, for as long as the app runs (turns).
static API_TURNS: Pacer = Pacer::new(BETWEEN);
static LABS_TURNS: Pacer = Pacer::new(BETWEEN);

/// How many tags a song is given (TAGS_KEPT). Past this they describe the artist's whole career.
const TAGS_KEPT: usize = 5;

/// How many recordings are asked about at once (DETAILS_AT_ONCE): a hundred and thirty were
/// answered in one go when tried; a hundred leaves room.
pub const DETAILS_AT_ONCE: usize = 100;

/// How many ids go in one question of popularity (POPULARITY_AT_ONCE). Six hundred were answered
/// at once when tried.
pub const POPULARITY_AT_ONCE: usize = 500;

/// As many artists as make an address of a sensible length (FACTS_AT_ONCE).
pub const FACTS_AT_ONCE: usize = 25;

/// Sends one question to a host and reads its answer, or says why there is none.
type Sender<'a> = dyn Fn(Host, &str, Option<&Value>) -> Result<Value, Failed> + Send + Sync + 'a;
/// Waits out a refusal, unless the asking is called off first.
type Waiter<'a> = dyn Fn(Duration) -> Result<(), Failure> + Send + Sync + 'a;

/// ListenBrainz as one build asks it: the network behind each host's turns, or, in a test, the
/// answers the phone was given (the phone's ask(), whose fetch a test stands in for).
pub struct ListenBrainz<'a> {
    send: Box<Sender<'a>>,
    wait: Box<Waiter<'a>>,
}

impl<'a> ListenBrainz<'a> {
    /// The service itself, each question waiting for its host's turn, unless [stopped] says the
    /// build is called off (the phone's AbortSignal).
    pub fn on_the_network(stopped: &'a (dyn Fn() -> bool + Sync)) -> ListenBrainz<'a> {
        ListenBrainz {
            send: Box::new(move |host, path, body| {
                let turns = match host {
                    Host::Api => &API_TURNS,
                    Host::Labs => &LABS_TURNS,
                };
                turns.turn(stopped)?;
                let answer = web::ask_json(&format!("{}{path}", host.address()), body);
                // Stopped while it was asked: a stop, whatever came of the asking (request()).
                if answer.is_err() && stopped() { Err(Failure::Stopped.into()) } else { answer }
            }),
            wait: Box::new(move |how_long| web::wait(how_long, stopped)),
        }
    }

    /// Answered by [send] and waiting by [wait], for a test.
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn answered_by(
        send: impl Fn(Host, &str, Option<&Value>) -> Result<Value, Failed> + Send + Sync + 'a,
        wait: impl Fn(Duration) -> Result<(), Failure> + Send + Sync + 'a,
    ) -> ListenBrainz<'a> {
        ListenBrainz { send: Box::new(send), wait: Box::new(wait) }
    }

    /// One question (ask). Told to slow down, and told for how long: waited out once, and asked
    /// again. A second refusal is the answer, and says "throttled" to whoever asked, which is a
    /// different thing from "nothing found".
    fn ask(&self, host: Host, path: &str, body: Option<&Value>) -> Result<Value, Failed> {
        match (self.send)(host, path, body) {
            Err(refused) if refused.is_throttle() => {
                let seconds = refused.header_of("X-RateLimit-Reset-In").map_or(f64::NAN, js_number);
                let wait = if seconds.is_finite() && seconds > 0. { seconds * 1_000. } else { UNSAID_WAIT_MS };
                (self.wait)(Duration::from_secs_f64(wait.min(LONGEST_WAIT.as_millis() as f64) / 1_000.))?;
                (self.send)(host, path, body)
            }
            answer => answer,
        }
    }

    /// Artists whose listeners also play this one, strongest first (similarArtists). An unknown
    /// artist is not an error: the index only holds names with enough listens behind them to say
    /// anything about, and most of a personal library will not be in it. That comes back as an
    /// empty list, which is an answer.
    pub fn similar_artists(&self, mbid: &str) -> Result<Vec<Candidate>, Failed> {
        let path = format!("/similar-artists/json?artist_mbids={}&algorithm={ARTIST_INDEX}", encode(mbid));
        Ok(read_similar(&self.ask(Host::Labs, &path, None)?))
    }

    /// How near each of several artists' neighbours is, asked in one request (nearnessTo).
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn nearness_to(&self, mbids: &[String]) -> Result<HashMap<String, Nearness>, Failed> {
        if mbids.is_empty() {
            return Ok(HashMap::new());
        }
        let question = json!([{ "artist_mbids": mbids, "algorithm": ARTIST_INDEX }]);
        Ok(read_nearness(&self.ask(Host::Labs, "/similar-artists/json", Some(&question))?))
    }

    /// An artist and its neighbours, each with a handful of recordings from one stretch of its
    /// range (artistRadio): both in one answer, with the songs already drawn from the part of the
    /// range asked for. `easy` is the service's word for the nearest of the neighbours.
    pub fn artist_radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
        let path = format!(
            "/lb-radio/artist/{}?mode=easy&max_similar_artists={}&max_recordings_per_artist={}&pop_begin={}&pop_end={}",
            encode(mbid),
            size.artists,
            size.recordings,
            band.begin,
            band.end
        );
        Ok(read_radio(&self.ask(Host::Api, &path, None)?))
    }

    /// Recordings tagged with all of these, or with any of them (tagRadio): songs that are
    /// themselves the things asked for, from the stretch of the range asked for.
    pub fn tag_radio(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let asked: Vec<String> = tags.iter().map(|tag| format!("tag={}", encode(tag))).collect();
        let path = format!(
            "/lb-radio/tags?{}&operator={}&pop_begin={}&pop_end={}&count={count}",
            asked.join("&"),
            operator.word(),
            band.begin,
            band.end
        );
        Ok(read_tag_radio(&self.ask(Host::Api, &path, None)?))
    }

    /// What the radio answers leave out (recordingDetails): what each recording is called, who it
    /// is by, what it is on and what it is tagged. A recording the service has no details for is
    /// absent from the answer, and is then not a song anybody can be shown.
    pub fn recording_details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed> {
        if mbids.is_empty() {
            return Ok(HashMap::new());
        }
        let question = json!({ "recording_mbids": mbids, "inc": "artist tag release" });
        Ok(read_details(&self.ask(Host::Api, "/metadata/recording/", Some(&question))?))
    }

    /// What an artist is most played for (topRecordings). Not asked while building the list any
    /// more: it is the most played and nothing else, a megabyte for a long career, and it refuses
    /// anybody without a token for most artists. Kept because it is a true answer when given.
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn top_recordings(&self, mbid: &str, limit: usize) -> Result<Vec<Recording>, Failed> {
        let rows = self.ask(Host::Api, &format!("/popularity/top-recordings-for-artist/{}", encode(mbid)), None)?;
        Ok(read_top_recordings(&rows, limit))
    }

    /// How many people play each of these artists, by id (artistPopularity), so many at a time.
    pub fn artist_popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
        let mut users = HashMap::new();
        for some in mbids.chunks(POPULARITY_AT_ONCE) {
            let body = self.ask(Host::Api, "/popularity/artist", Some(&json!({ "artist_mbids": some })))?;
            users.extend(read_popularity(&body));
        }
        Ok(users)
    }

    /// Where Deezer keeps each of these artists and their genres (artistFacts), so many at a time.
    pub fn artist_facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
        let mut facts = HashMap::new();
        for some in mbids.chunks(FACTS_AT_ONCE) {
            let path = format!("/metadata/artist/?artist_mbids={}&inc=tag", some.join(","));
            facts.extend(read_facts(&self.ask(Host::Api, &path, None)?));
        }
        Ok(facts)
    }
}

/// A number as JavaScript's Number() reads a header: blank is nought, anything else not a
/// number is not one.
fn js_number(text: &str) -> f64 {
    let text = trim_js(text);
    if text.is_empty() { 0. } else { text.parse().unwrap_or(f64::NAN) }
}

/// A string that is there and says something, as `if (value)` takes one.
fn said(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

/// The neighbours of one artist as the service lists them (similarArtists' reading), each with
/// the service's own number.
pub fn read_similar(rows: &Value) -> Vec<Candidate> {
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(Candidate {
                mbid: said(&row["artist_mbid"])?.to_string(),
                name: said(&row["name"])?.to_string(),
                score: row["score"].as_f64().unwrap_or(0.),
            })
        })
        .collect()
}

/// How near an artist is to something that was asked about: one for the nearest of all.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub struct Nearness {
    pub name: String,
    pub similarity: f64,
}

/// The same question for several artists in one request, as nearness (readNearness). The
/// service's score is a count of sittings two artists shared, thousands for a famous pair and
/// tens for an obscure one; so each is divided by the largest given against the same artist:
/// one is "as near as anything is to that one". An artist near two of those asked about is kept
/// at its nearer.
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn read_nearness(rows: &Value) -> HashMap<String, Nearness> {
    let list = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let reference = |row: &Value| row["reference_mbid"].as_str().unwrap_or("").to_string();
    let score = |row: &Value| row["score"].as_f64().unwrap_or(0.);
    let mut top: HashMap<String, f64> = HashMap::new();
    for row in list {
        let most = top.entry(reference(row)).or_insert(0.);
        *most = most.max(score(row));
    }
    let mut near: HashMap<String, Nearness> = HashMap::new();
    for row in list {
        let (Some(mbid), Some(name)) = (said(&row["artist_mbid"]), said(&row["name"])) else { continue };
        let most = top.get(&reference(row)).copied().unwrap_or(0.);
        let similarity = if most > 0. { (score(row) / most).clamp(0., 1.) } else { 0. };
        if near.get(mbid).is_none_or(|already| similarity > already.similarity) {
            near.insert(mbid.to_string(), Nearness { name: name.to_string(), similarity });
        }
    }
    near
}

/// A stretch of every artist's own range, from its least played to its most (Band): not a
/// number of listens, as forty to sixty is the middle of a small band's catalogue and of a
/// stadium act's alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Band {
    pub begin: u32,
    pub end: u32,
}

/// How many neighbours and how many recordings of each a radio is asked for (artistRadio's size).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadioSize {
    pub artists: u32,
    pub recordings: u32,
}

/// Recordings tagged with all of the tags, or with any of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operator {
    And,
    Or,
}

impl Operator {
    pub fn word(self) -> &'static str {
        match self {
            Operator::And => "and",
            Operator::Or => "or",
        }
    }
}

/// One artist of a radio answer, with the recordings drawn for it (RadioArtist).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadioArtist {
    pub mbid: String,
    pub name: String,
    pub recordings: Vec<Played>,
}

/// A recording a radio drew, and how often it has been played, which is all it says about one
/// (Played: songs.rs keeps it, as what its offers are made from).
pub use super::songs::Played;

/// One entry an artist, the artist asked about among them; a recording listed twice counted
/// once (readRadio). The order of the artists is the answer's keys' as serde_json keeps them,
/// sorted, where the phone's is as they came; nothing reads it but to find one by its id.
pub fn read_radio(body: &Value) -> Vec<RadioArtist> {
    let Some(entries) = body.as_object() else { return Vec::new() };
    let mut artists = Vec::new();
    for (mbid, rows) in entries {
        let Some(rows) = rows.as_array() else { continue };
        let mut seen = HashSet::new();
        let mut recordings = Vec::new();
        let mut name = String::new();
        for row in rows {
            if name.is_empty() {
                name = row["similar_artist_name"].as_str().unwrap_or("").to_string();
            }
            let Some(recording) = said(&row["recording_mbid"]) else { continue };
            if !seen.insert(recording) {
                continue;
            }
            recordings.push(Played {
                mbid: recording.to_string(),
                listens: row["total_listen_count"].as_f64().unwrap_or(0.),
            });
        }
        if !name.is_empty() && !recordings.is_empty() {
            artists.push(RadioArtist { mbid: mbid.clone(), name, recordings });
        }
    }
    artists
}

/// A recording that carries the tags asked about, and where it sits in the band.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaggedRecording {
    pub mbid: String,
    pub percent: f64,
}

/// Each recording once, in the order given (readTagRadio); a refusal is none.
pub fn read_tag_radio(body: &Value) -> Vec<TaggedRecording> {
    let mut seen = HashSet::new();
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let mbid = said(&row["recording_mbid"])?;
            seen.insert(mbid).then(|| TaggedRecording { mbid: mbid.to_string(), percent: row["percent"].as_f64().unwrap_or(0.) })
        })
        .collect()
}

/// One song, with enough to find it again and a picture to show it by (Recording), and one
/// artist of its credit: songs.rs, which first needed them, keeps them.
pub use super::songs::{Credited, Recording};

/// A number that is there, as `value ?? null` keeps one: a whole one, as ids are.
fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_f64().filter(|number| number.fract() == 0.).map(|number| number as i64))
}

/// The genre tags of one level of an answer, the one more people agreed on first; only
/// MusicBrainz's own genres, which have an id (the rest is `seen live` and `female vocals`).
fn genres_at(level: &Value) -> Vec<&str> {
    let mut genres: Vec<(&str, f64)> = level
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| said(&entry["tag"]).is_some() && said(&entry["genre_mbid"]).is_some())
        .map(|entry| (entry["tag"].as_str().unwrap_or(""), entry["count"].as_f64().unwrap_or(0.)))
        .collect();
    genres.sort_by(|left, right| right.1.total_cmp(&left.1));
    genres.into_iter().map(|(tag, _)| tag).collect()
}

/// A recording's genres, the nearest to the song first (genresOf): what somebody tagged the
/// recording itself says most about it, the record it is on a little less, and the artist's
/// tags are true of everything they ever made.
fn genres_of(tag: &Value) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for level in ["recording", "release_group", "artist"] {
        for genre in genres_at(&tag[level]) {
            if !ordered.iter().any(|had| had == genre) {
                ordered.push(genre.to_string());
            }
        }
    }
    ordered.truncate(TAGS_KEPT);
    ordered
}

/// What recordings are, by id (readDetails); one it was told nothing about is left out.
pub fn read_details(body: &Value) -> HashMap<String, Recording> {
    let mut found = HashMap::new();
    let Some(entries) = body.as_object() else { return found };
    for (mbid, value) in entries {
        let (Some(title), Some(artist)) = (said(&value["recording"]["name"]), said(&value["artist"]["name"])) else { continue };
        let release = &value["release"];
        let length = value["recording"]["length"].as_f64().filter(|length| *length != 0.);
        let artists = value["artist"]["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some(Credited { mbid: said(&entry["artist_mbid"])?.to_string(), name: said(&entry["name"])?.to_string() })
            })
            .collect();
        found.insert(
            mbid.clone(),
            Recording {
                mbid: mbid.clone(),
                title: title.to_string(),
                artist: artist.to_string(),
                release: release["name"].as_str().map(String::from),
                caa_id: whole(&release["caa_id"]),
                caa_release_mbid: release["caa_release_mbid"].as_str().map(String::from),
                duration_sec: length.map(|length| length / 1_000.),
                tags: genres_of(&value["tag"]),
                artists: Some(artists),
            },
        );
    }
    found
}

/// An artist's most played as the service lists them (topRecordings' reading).
#[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
pub fn read_top_recordings(rows: &Value, limit: usize) -> Vec<Recording> {
    let Some(rows) = rows.as_array() else { return Vec::new() };
    rows.iter()
        .filter(|row| said(&row["recording_mbid"]).is_some() && said(&row["recording_name"]).is_some())
        .take(limit)
        .map(|row| Recording {
            mbid: row["recording_mbid"].as_str().unwrap_or("").to_string(),
            title: row["recording_name"].as_str().unwrap_or("").to_string(),
            artist: row["artist_credit_name"].as_str().or(row["artist_name"].as_str()).unwrap_or("").to_string(),
            release: row["release_name"].as_str().map(String::from),
            caa_id: whole(&row["caa_id"]),
            caa_release_mbid: row["caa_release_mbid"].as_str().map(String::from),
            duration_sec: row["length"].as_f64().filter(|length| *length != 0.).map(|length| length / 1_000.),
            tags: row["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|tag| said(&tag["genre_mbid"]).is_some() && said(&tag["tag"]).is_some())
                .map(|tag| tag["tag"].as_str().unwrap_or("").to_string())
                .collect(),
            artists: None,
        })
        .collect()
}

/// Where the sleeve for a recommendation lives (coverUrl): by release on the Cover Art
/// Archive's own host, which answers a redirect to wherever the file sits now, at 250 pixels,
/// as these are list thumbnails and the originals are scans of several megabytes.
pub fn cover_url(recording: &Recording) -> Option<String> {
    let (Some(id), Some(release)) = (recording.caa_id, recording.caa_release_mbid.as_deref().filter(|id| !id.is_empty())) else {
        return None;
    };
    Some(format!("https://coverartarchive.org/release/{release}/{id}-250.jpg"))
}

/// How many people play each of these artists, by id (readPopularity). An artist the service
/// has never counted is absent, and is then somebody whose nearness cannot be weighed against
/// how well known they are.
pub fn read_popularity(body: &Value) -> HashMap<String, f64> {
    let mut users = HashMap::new();
    for row in body.as_array().into_iter().flatten() {
        let (Some(mbid), Some(count)) = (said(&row["artist_mbid"]), row["total_user_count"].as_f64()) else { continue };
        if count > 0. {
            users.insert(mbid.to_string(), count);
        }
    }
    users
}

/// What else is known of an artist: where Deezer keeps them, and their genres, the most agreed
/// first (ArtistFacts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistFacts {
    pub deezer_id: Option<i64>,
    pub tags: Vec<String>,
}

/// MusicBrainz's own link for an artist on Deezer, in whatever language the address is written
/// for (DEEZER_ARTIST): the one way from an id here to an id there that is not a search by name.
static DEEZER_ARTIST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"deezer\.com/(?:[a-z]{2}/)?artist/(\d+)").expect("the phone's pattern"));

/// Each artist's Deezer id and genres (readFacts). Where two of its links are Deezer's the last
/// is taken, as the phone takes it; serde_json keeps the links in their names' order and not
/// the answer's, which only matters for an artist with two different ids there.
pub fn read_facts(body: &Value) -> HashMap<String, ArtistFacts> {
    let mut facts = HashMap::new();
    for row in body.as_array().into_iter().flatten() {
        let Some(mbid) = said(&row["artist_mbid"]) else { continue };
        let mut deezer_id = None;
        for link in row["rels"].as_object().into_iter().flat_map(|links| links.values()) {
            if let Some(found) = link.as_str().and_then(|link| DEEZER_ARTIST.captures(link)) {
                deezer_id = found[1].parse().ok();
            }
        }
        let mut tags: Vec<String> = Vec::new();
        for tag in genres_at(&row["tag"]["artist"]) {
            if !tags.iter().any(|had| had == tag) {
                tags.push(tag.to_string());
            }
        }
        tags.truncate(TAGS_KEPT);
        facts.insert(mbid.to_string(), ArtistFacts { deezer_id, tags });
    }
    facts
}
