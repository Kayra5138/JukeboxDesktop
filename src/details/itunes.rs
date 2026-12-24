//! Apple's Search API, asked as the phone asks it (metadata/itunes.ts): no key, about twenty
//! requests a minute, three storefronts in turn (Turkey's first, the only one with Turkish
//! genres), a result believed only by the artist asked for and a score of the words; the record
//! the file names before a better score off it; a Japanese song's name in its other writing
//! asked for by Apple's id. A 403 is the limit, not "no such song".

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::Value;

use super::{Asked, Asking};
use crate::copies::version_words_of;
use crate::credit::split_credit;
use crate::identify::{Identity, readings};
use crate::text::{Candidate, fold_for_match, match_score, tokens};
use crate::web::{Failure, encode};

pub const ENDPOINT: &str = "https://itunes.apple.com/search";

/// Just under Apple's stated ceiling of about twenty requests a minute (REQUEST_INTERVAL_MS).
pub const REQUEST_INTERVAL: Duration = Duration::from_millis(3_500);

/// Half the query's words agreeing, as matchScore reckons it (MIN_SCORE).
const MIN_SCORE: f64 = 0.5;

const STOREFRONTS: &[&str] = &["TR", "US", "JP"];

/// Writing that is not the Latin alphabet's (EAST_ASIAN).
static EAST_ASIAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}]").expect("the phone's pattern"));

/// Apple's genres for music whose names are written two ways (TWO_WRITINGS).
static TWO_WRITINGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)j-?pop|j-?rock|anime|k-?pop|enka|kayokyoku|vocaloid|visual kei|c-?pop|mandopop|cantopop|japan|korea|anim")
        .expect("the phone's pattern")
});

static SIZED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/[0-9]+x[0-9]+bb\.").expect("an artwork size"));

/// What Apple knows of a song (ItunesMatch).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Match {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Whoever the record is by: the collection's artist where Apple names one.
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i64>,
    pub artwork_url: Option<String>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub score: f64,
    pub storefront: String,
    /// The song's name in Latin letters and in its own writing, where Apple has both.
    pub latin_title: Option<String>,
    pub latin_artist: Option<String>,
    pub native_title: Option<String>,
    pub native_artist: Option<String>,
    pub track_id: Option<i64>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(String::from)
}

/// A string JavaScript would take as true: there and not empty.
fn filled(value: &Value, key: &str) -> Option<String> {
    text(value, key).filter(|s| !s.is_empty())
}

fn unspaced(name: &str) -> String {
    fold_for_match(name).replace(' ', "")
}

/// Whether a result is by one of the names asked for (sameArtist).
fn same_artist(wanted: &[String], candidate: Option<&str>) -> bool {
    wanted.iter().any(|name| same_one(name, candidate))
}

fn same_one(wanted: &str, candidate: Option<&str>) -> bool {
    let Some(candidate) = candidate.filter(|c| !c.is_empty()) else { return false };
    if fold_for_match(wanted) == fold_for_match(candidate) {
        return true;
    }
    if !unspaced(wanted).is_empty() && unspaced(wanted) == unspaced(candidate) {
        return true;
    }
    let asked = tokens(wanted);
    if asked.is_empty() {
        return false;
    }
    // A name of one word has to be one of the names credited, whole.
    if asked.len() == 1 {
        return split_credit(Some(candidate), None).iter().any(|name| unspaced(name) == unspaced(wanted));
    }
    let credited = tokens(candidate);
    asked.iter().filter(|word| credited.contains(word)).count() as f64 / asked.len() as f64 >= 0.5
}

fn parse_year(date: Option<&str>) -> Option<i64> {
    super::musicbrainz::year_of(date)
}

/// Apple serves a picture at the size its address asks for (upscaleArtwork).
fn upscale(url: Option<String>) -> Option<String> {
    url.filter(|u| !u.is_empty()).map(|u| SIZED.replace(&u, "/600x600bb.").into_owned())
}

/// A place on a record, none for nought or no number (position).
fn position(value: &Value) -> Option<i64> {
    value.as_f64().filter(|n| n.fract() == 0. && *n > 0.).map(|n| n as i64)
}

fn match_of(result: &Value, fallback: &str, score: f64, storefront: &str) -> Match {
    let album = text(result, "collectionName");
    Match {
        title: text(result, "trackName").unwrap_or_else(|| fallback.to_string()),
        artist: text(result, "artistName").unwrap_or_default(),
        album_artist: album
            .as_ref()
            .filter(|a| !a.is_empty())
            .and_then(|_| text(result, "collectionArtistName").or_else(|| text(result, "artistName"))),
        album,
        genre: text(result, "primaryGenreName"),
        track_id: result["trackId"].as_i64(),
        year: parse_year(result["releaseDate"].as_str()),
        artwork_url: upscale(text(result, "artworkUrl100")),
        track_number: position(&result["trackNumber"]),
        disc_number: position(&result["discNumber"]),
        score,
        storefront: storefront.to_string(),
        ..Match::default()
    }
}

/// What a lookup asks Apple with.
pub struct Itunes<'a> {
    pub asking: Asking<'a>,
}

impl Itunes<'_> {
    /// One search, a 403 raised rather than believed (it is the limit).
    fn get(&self, url: &str) -> Result<Value, Failure> {
        (self.asking.ask)(url)
    }

    fn search_storefront(
        &self,
        query: &str,
        wanted: &[String],
        storefront: &str,
        fallback: &str,
        album: Option<&str>,
    ) -> Result<Option<Match>, Failure> {
        let url = format!("{ENDPOINT}?term={}&entity=song&limit=5&country={storefront}", encode(query));
        let body = self.get(&url)?;
        let asked = version_words_of(fallback);
        let mut best: Option<Match> = None;
        let mut best_on_album = false;
        for result in body["results"].as_array().into_iter().flatten() {
            let Some(name) = filled(result, "trackName") else { continue };
            let artist = text(result, "artistName");
            if !wanted.is_empty() && !same_artist(wanted, artist.as_deref()) {
                continue;
            }
            if version_words_of(&name).iter().any(|word| !asked.contains(word)) {
                continue;
            }
            let collection = text(result, "collectionName");
            let score = match_score(query, &Candidate { title: &name, artist: artist.as_deref(), album: collection.as_deref() });
            if score < MIN_SCORE {
                continue;
            }
            // The record the file names outranks a better score off it.
            let on_album = album.is_some() && collection.as_deref().map(fold_for_match).as_deref() == album;
            if let Some(best) = &best {
                let worse = if on_album == best_on_album { score <= best.score } else { !on_album };
                if worse {
                    continue;
                }
            }
            best_on_album = on_album;
            best = Some(match_of(result, fallback, score, storefront));
        }
        Ok(best)
    }

    /// A Japanese song credited in Latin letters: Japan's storefront by the title alone, then
    /// the United States' asked by Apple's ids what it calls their artists (acrossWritings).
    fn across_writings(&self, wanted: &[String], title: &str) -> Result<Option<Match>, Failure> {
        if wanted.is_empty() || !EAST_ASIAN.is_match(title) || wanted.iter().any(|name| EAST_ASIAN.is_match(name)) {
            return Ok(None);
        }
        let body = self.get(&format!("{ENDPOINT}?term={}&entity=song&limit=10&country=JP", encode(title)))?;
        let asked = version_words_of(title);
        let named: Vec<&Value> = body["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|result| {
                let name = filled(result, "trackName").unwrap_or_default();
                result["trackId"].as_i64().is_some_and(|id| id != 0)
                    && !name.is_empty()
                    && fold_for_match(&name) == fold_for_match(title)
                    && version_words_of(&name).iter().all(|word| asked.contains(word))
            })
            .collect();
        if named.is_empty() {
            return Ok(None);
        }
        let mut ids: Vec<i64> = Vec::new();
        for id in named.iter().filter_map(|r| r["trackId"].as_i64()) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let elsewhere = self.get(&format!("https://itunes.apple.com/lookup?id={ids}&country=US"))?;
        for result in named {
            let latin = elsewhere["results"].as_array().into_iter().flatten().find(|one| one["trackId"] == result["trackId"]);
            let Some(latin) = latin.filter(|latin| same_artist(wanted, latin["artistName"].as_str())) else { continue };
            let artist = text(result, "artistName");
            let latin_title = filled(latin, "trackName").filter(|t| !EAST_ASIAN.is_match(t));
            return Ok(Some(Match {
                native_title: text(result, "trackName"),
                native_artist: artist.filter(|a| !a.is_empty() && EAST_ASIAN.is_match(a)),
                latin_title,
                latin_artist: text(latin, "artistName"),
                ..match_of(result, title, 1., "JP")
            }));
        }
        Ok(None)
    }

    /// The cover of a whole record, from one search for the record itself (searchAlbumCover):
    /// only a record of the same name, by the same artist where one is known (a compilation's is
    /// nobody); the entry naming it exactly first, then the one nearest [tracks] in length. None
    /// where no storefront sells it.
    pub fn search_album_cover(&self, album: &str, artist: Option<&str>, tracks: usize) -> Result<Option<String>, Failure> {
        use crate::lookup::records::{same_record_name, without_edition};
        let plain = without_edition(album);
        let name = if plain.is_empty() { album } else { plain.as_str() };
        let someone = artist.filter(|a| !a.is_empty() && !crate::albums::is_compilation_artist(Some(a)));
        let query = match someone {
            Some(someone) => format!("{name} {someone}"),
            None => name.to_string(),
        };
        for storefront in STOREFRONTS {
            let body = self.get(&format!("{ENDPOINT}?term={}&entity=album&limit=10&country={storefront}", encode(&query)))?;
            // (result, exact, off), the best so far.
            let mut best: Option<(&Value, bool, f64)> = None;
            for result in body["results"].as_array().into_iter().flatten() {
                let collection = result["collectionName"].as_str();
                if filled(result, "artworkUrl100").is_none() || !same_record_name(collection, Some(album)) {
                    continue;
                }
                if someone.is_some_and(|someone| !same_one(someone, result["artistName"].as_str())) {
                    continue;
                }
                let exact = fold_for_match(collection.unwrap_or("")) == fold_for_match(album);
                let count = result["trackCount"].as_f64().unwrap_or(tracks as f64);
                let off = (count - tracks as f64).abs();
                let better = match best {
                    None => true,
                    Some((_, best_exact, best_off)) => if exact != best_exact { exact } else { off < best_off },
                };
                if better {
                    best = Some((result, exact, off));
                }
            }
            if let Some((result, _, _)) = best {
                return Ok(upscale(text(result, "artworkUrl100")));
            }
        }
        Ok(None)
    }

    /// Who and what a song is, its record, its place on it and its cover (lookupTrack).
    pub fn lookup_track(&self, track: &Asked) -> Result<Option<Match>, Failure> {
        let album = track.album.as_deref().filter(|a| !crate::text::trim_js(a).is_empty()).map(fold_for_match);
        for identity in readings(&track.title, track.artist.as_deref()) {
            if let Some(found) = self.look_up_reading(&identity, track, album.as_deref())? {
                return self.with_other_writing(found).map(Some);
            }
        }
        Ok(None)
    }

    fn look_up_reading(&self, identity: &Identity, track: &Asked, album: Option<&str>) -> Result<Option<Match>, Failure> {
        let query = identity.query();
        if query.is_empty() {
            return Ok(None);
        }
        let wanted: Vec<String> = match identity.artist.as_deref().filter(|a| !a.is_empty()) {
            Some(artist) => std::iter::once(artist.to_string()).chain(identity.artists.iter().cloned()).collect(),
            None => Vec::new(),
        };
        let fallback = if identity.title.is_empty() { track.title.as_str() } else { identity.title.as_str() };
        for storefront in STOREFRONTS {
            if let Some(found) = self.search_storefront(&query, &wanted, storefront, fallback, album)? {
                return Ok(Some(found));
            }
        }
        if identity.title.is_empty() { Ok(None) } else { self.across_writings(&wanted, &identity.title) }
    }

    /// [found] with its name in the other writing as well, where it is a song that has one,
    /// asked by Apple's id in the other storefront (withOtherWriting). Its second name missing
    /// is no failure: the song is found either way.
    fn with_other_writing(&self, found: Match) -> Result<Match, Failure> {
        let Some(id) = found.track_id.filter(|id| *id != 0) else { return Ok(found) };
        if found.latin_title.as_deref().is_some_and(|t| !t.is_empty()) || found.latin_artist.as_deref().is_some_and(|a| !a.is_empty()) {
            return Ok(found);
        }
        let eastern = EAST_ASIAN.is_match(&format!("{} {}", found.title, found.artist));
        if !eastern && !TWO_WRITINGS.is_match(found.genre.as_deref().unwrap_or("")) {
            return Ok(found);
        }
        let storefronts: Vec<&str> = if found.storefront == "JP" || eastern { vec!["TR", "US"] } else { vec!["JP"] };
        let mut other: Option<Value> = None;
        for storefront in storefronts.into_iter().filter(|s| *s != found.storefront) {
            match self.get(&format!("https://itunes.apple.com/lookup?id={id}&country={storefront}")) {
                Ok(body) => other = body["results"].as_array().into_iter().flatten().find(|r| filled(r, "trackName").is_some()).cloned(),
                Err(Failure::Stopped) => return Err(Failure::Stopped),
                Err(_) => return Ok(found),
            }
            if other.is_some() {
                break;
            }
        }
        let Some(other) = other else { return Ok(found) };
        let Some(other_title) = filled(&other, "trackName") else { return Ok(found) };
        let names = [
            (found.title.clone(), found.artist.clone()),
            (other_title, text(&other, "artistName").unwrap_or_else(|| found.artist.clone())),
        ];
        let native = names.iter().find(|(title, artist)| EAST_ASIAN.is_match(&format!("{title} {artist}")));
        let latin = names.iter().find(|(title, _)| !EAST_ASIAN.is_match(title));
        Ok(Match {
            native_title: native.map(|(title, _)| title.clone()),
            native_artist: match native {
                Some((_, artist)) if EAST_ASIAN.is_match(artist) => Some(artist.clone()),
                _ => names.iter().find(|(_, artist)| EAST_ASIAN.is_match(artist)).map(|(_, a)| a.clone()),
            },
            latin_title: latin.map(|(title, _)| title.clone()),
            latin_artist: names.iter().find(|(_, artist)| !EAST_ASIAN.is_match(artist)).map(|(_, a)| a.clone()),
            ..found
        })
    }
}
