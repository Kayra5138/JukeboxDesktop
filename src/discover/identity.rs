//! Which artist a name in somebody's library is (the phone's discover/identity.ts).
//!
//! A name is not an artist. Somebody listens to Second, a band from Turkey, and MusicBrainz has
//! seven artists called Second and Deezer three. Asked for the name alone, each catalogue
//! answered with its best known, a band from Spain, and the list filled with that band's songs
//! as "More from Second" and that band's neighbours as "Like Second".
//!
//! Nothing in a catalogue's answer says which of them is meant; the only evidence is the songs
//! somebody has under the name. So a name is settled by its songs, the artist of that name who
//! made a song of that title, and where the songs settle nothing, by the name only if exactly
//! one artist has it. Two of one name and nothing to tell them apart is nobody, and the artist
//! is left out of the build: no songs of a stranger's, no neighbours of a stranger's.
//!
//! Arithmetic and reading: the questions are put by whoever calls, apart from [identify], which
//! is handed the two it needs. Held to the phone's own answers (data/discover/identity.json).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::deezer::{DeezerArtist, DeezerTrack};
use crate::credit::split_credit;
use crate::details::musicbrainz::escape_lucene;
use crate::lookup::rest::loose_title;
use crate::text::{fold_for_match, plain_title};
use crate::web::encode;

/// Titles that are on a thousand records and say nothing about whose this one is (ANYBODYS).
const ANYBODYS: &[&str] = &[
    "intro", "outro", "interlude", "skit", "prelude", "untitled", "track", "bonus", "bonus track", "hidden track", "live",
    "demo", "remix", "instrumental", "home", "love", "stay", "time", "alone", "hello", "angel", "baby", "fire", "rain",
];

/// A letter of an alphabet, where a title needs four of them to tell anything.
static SPELLED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{Script=Latin}\p{Script=Cyrillic}\p{Script=Greek}\p{N}]$").expect("the phone's pattern")
});

/// A title as it is compared, or none where it is no evidence of anything (telling).
///
/// Compared the way the library's own tracks are matched against a record, `Song (Remastered
/// 2011)` and `Song` one title, and counted as evidence only where sharing it is unlikely to be
/// chance: `Hey` is a song by both bands called Second and by a hundred others. Four letters at
/// the least for a title in an alphabet; two characters where a character is a word.
pub fn telling(title: &str, artist: Option<&str>) -> Option<String> {
    let loose = loose_title(&plain_title(title, artist));
    if loose.is_empty() || ANYBODYS.contains(&loose.as_str()) {
        return None;
    }
    let letters: Vec<char> = loose.chars().filter(|letter| *letter != ' ').collect();
    let spelled = letters.iter().all(|letter| SPELLED.is_match(letter.encode_utf8(&mut [0; 4])));
    (letters.len() >= if spelled { 4 } else { 2 }).then_some(loose)
}

/// How many of somebody's titles go into one question (TITLES_ASKED). Three or four settle it;
/// more is a longer address.
pub const TITLES_ASKED: usize = 4;

/// One title as evidence: as it is written for a catalogue, and as it is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    pub title: String,
    pub loose: String,
}

/// Somebody's titles by a name, as evidence (evidence): only the telling ones, each once, in the
/// order given, no more than [most] ([TITLES_ASKED] where the phone leaves it out, `usize::MAX`
/// for its Infinity).
pub fn evidence<S: AsRef<str>>(titles: &[S], artist: &str, most: usize) -> Vec<Proof> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for title in titles {
        let title = title.as_ref();
        let Some(loose) = telling(title, Some(artist)) else { continue };
        if !seen.insert(loose.clone()) {
            continue;
        }
        kept.push(Proof { title: plain_title(title, Some(artist)), loose });
        if kept.len() >= most {
            break;
        }
    }
    kept
}

/// A song of somebody's, as [titles_by_artist] reads it.
#[derive(Clone, Copy, Debug)]
pub struct Titled<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub artist: Option<&'a str>,
}

/// A song kept from Discover, by its title and credit.
#[derive(Clone, Copy, Debug)]
pub struct KeptSong<'a> {
    pub title: &'a str,
    pub artist: &'a str,
}

/// The titles somebody has under each artist's name, by the name folded, the most played first
/// (titlesByArtist).
///
/// A song the artist is first in the credit of comes before one they are a guest on: a guest
/// spot is on the other artist's record, and is the weaker evidence of who the guest is. Songs
/// kept from Discover count as well: an artist somebody was started from because they kept a
/// song has, at first, that one song to be known by.
pub fn titles_by_artist(tracks: &[Titled], played: &HashMap<String, f64>, kept: &[KeptSong]) -> HashMap<String, Vec<String>> {
    struct Row<'a> {
        title: &'a str,
        lead: bool,
        amount: f64,
        at: usize,
    }
    let songs = tracks
        .iter()
        .enumerate()
        .map(|(at, track)| (track.title, track.artist, played.get(track.id).copied().unwrap_or(0.), at))
        .chain(kept.iter().enumerate().map(|(at, song)| (song.title, Some(song.artist), 0., tracks.len() + at)));
    let mut rows: HashMap<String, Vec<Row>> = HashMap::new();
    for (title, credit, amount, at) in songs {
        for (index, name) in split_credit(credit, None).into_iter().enumerate() {
            let key = fold_for_match(&name);
            if key.is_empty() || title.is_empty() {
                continue;
            }
            rows.entry(key).or_default().push(Row { title, lead: index == 0, amount, at });
        }
    }
    rows.into_iter()
        .map(|(key, mut list)| {
            list.sort_by(|left, right| {
                right.lead.cmp(&left.lead).then(right.amount.total_cmp(&left.amount)).then(left.at.cmp(&right.at))
            });
            (key, list.into_iter().map(|row| row.title.to_string()).collect())
        })
        .collect()
}

/* ------------------------------------------------------------------------ */
/* MusicBrainz.                                                             */
/* ------------------------------------------------------------------------ */

/// The one question that names an artist and their songs together (recordingsPath), its path
/// under MusicBrainz's endpoint; none where there is nothing to ask with.
pub fn recordings_path(name: &str, proof: &[Proof]) -> Option<String> {
    let artist = escape_lucene(name);
    let titles: Vec<String> = proof.iter().map(|entry| escape_lucene(&entry.title)).filter(|title| !title.is_empty()).collect();
    if artist.is_empty() || titles.is_empty() {
        return None;
    }
    let asked: Vec<String> = titles.iter().map(|title| format!("\"{title}\"")).collect();
    let query = format!("recording:({}) AND artist:\"{artist}\"", asked.join(" OR "));
    Some(format!("/recording/?query={}&fmt=json&limit=25", encode(&query)))
}

/// Every artist of a name, asked for by the name (namesakesPath). Fifty, because the search puts
/// longer names that contain the word above some of the artists called exactly it: for `Second`,
/// the seven of that name stood between the third place and the twenty-third.
pub fn namesakes_path(name: &str) -> Option<String> {
    let artist = escape_lucene(name);
    (!artist.is_empty()).then(|| format!("/artist/?query={}&fmt=json&limit=50", encode(&format!("artist:\"{artist}\""))))
}

/// The artist of that name who made those songs, by a recording search's answer
/// (artistByRecordings).
///
/// An artist counts for each of somebody's titles they are credited on, under the name asked
/// about. Whoever counts for most is the artist; two that count the same, two bands of one name
/// with a song of one title each, is no answer, and is said as none.
pub fn artist_by_recordings(body: &Value, name: &str, proof: &[Proof]) -> Option<String> {
    let wanted = fold_for_match(name);
    let titles: HashSet<&str> = proof.iter().map(|entry| entry.loose.as_str()).collect();
    // In the order first met, which is the order a tie is not broken in.
    let mut made: Vec<(String, HashSet<String>)> = Vec::new();
    for row in body["recordings"].as_array().into_iter().flatten() {
        let loose = row["title"].as_str().filter(|title| !title.is_empty()).map(|title| loose_title(&plain_title(title, Some(name))));
        let loose = loose.unwrap_or_default();
        if !titles.contains(loose.as_str()) {
            continue;
        }
        for credit in row["artist-credit"].as_array().into_iter().flatten() {
            let Some(id) = credit["artist"]["id"].as_str().filter(|id| !id.is_empty()) else { continue };
            let credited = fold_for_match(credit["name"].as_str().unwrap_or(""));
            if credited != wanted && fold_for_match(credit["artist"]["name"].as_str().unwrap_or("")) != wanted {
                continue;
            }
            match made.iter_mut().find(|(had, _)| had == id) {
                Some((_, songs)) => {
                    songs.insert(loose.clone());
                }
                None => made.push((id.to_string(), HashSet::from([loose.clone()]))),
            }
        }
    }
    made.sort_by(|left, right| right.1.len().cmp(&left.1.len()));
    match made.as_slice() {
        [] => None,
        [first, second, ..] if first.1.len() == second.1.len() => None,
        [first, ..] => Some(first.0.clone()),
    }
}

/// The one artist of exactly that name in an artist search's answer, or none where there is none
/// or more than one (loneNamesake).
pub fn lone_namesake(body: &Value, name: &str) -> Option<String> {
    let wanted = fold_for_match(name);
    let same: Vec<&str> = body["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| !wanted.is_empty() && fold_for_match(row["name"].as_str().unwrap_or("")) == wanted)
        .filter_map(|row| row["id"].as_str().filter(|id| !id.is_empty()))
        .collect();
    match same.as_slice() {
        [one] => Some(one.to_string()),
        _ => None,
    }
}

/// How a name was settled: by somebody's songs, or by being the only artist of the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Songs,
    Name,
}

impl By {
    pub fn word(self) -> &'static str {
        match self {
            By::Songs => "songs",
            By::Name => "name",
        }
    }
}

/// What was settled about a name, and by what (Identity); both none for nobody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: Option<String>,
    pub by: Option<By>,
}

/// Somewhere a settled name is kept (IdentityStore): `None` is "never asked", `Some(None)` is
/// "asked, and nobody".
pub trait IdentityStore {
    fn get(&self, how: By, name: &str) -> Option<Option<String>>;
    fn put(&mut self, how: By, name: &str, id: Option<&str>);
}

/// What a settled name is filed under (identityKey).
///
/// Every id remembered before this was the first hit of a search for the name and nothing more,
/// and some of them are wrong. They are not deleted and not read: they sit under the bare name,
/// and nothing is filed under a bare name any more. What is filed now says how it was settled,
/// so that a name settled the weaker way is still asked about by its songs when there are songs
/// to ask with.
pub fn identity_key(how: By, name: &str) -> String {
    format!("\u{1f}2\u{1f}{}\u{1f}{name}", how.word())
}

/// JavaScript's sort of strings, by their UTF-16 code units.
fn js_order(left: &String, right: &String) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// Settles a name, asking at most two things (identify).
///
///  1. Settled by songs before: that, with nothing asked.
///  2. Songs to ask with, and not asked with these songs since the app was opened: the
///     recording search. An artist found is kept as settled by songs.
///  3. Settled by the name alone before: that.
///  4. Otherwise the artists of the name are asked for, and a lone one is the artist. More than
///     one, or none, is nobody.
///
/// "Nobody" is remembered for as long as [session] lasts, the app's run, and no longer: the
/// catalogue gains recordings and artists, and a band that was not in it last month must not be
/// shut out for good. [ask] takes a path under MusicBrainz's endpoint; its failure is this one's.
pub fn identify<E>(
    name: &str,
    titles: &[String],
    ask: &mut dyn FnMut(&str) -> Result<Value, E>,
    store: &mut dyn IdentityStore,
    session: &mut HashMap<String, Option<String>>,
) -> Result<Identity, E> {
    let known = |id: Option<Option<String>>| id.flatten().filter(|id| !id.is_empty());
    if let Some(settled) = known(store.get(By::Songs, name)) {
        return Ok(Identity { id: Some(settled), by: Some(By::Songs) });
    }

    let proof = evidence(titles, name, TITLES_ASKED);
    let path = recordings_path(name, &proof);
    let mut looses: Vec<String> = proof.iter().map(|entry| entry.loose.clone()).collect();
    looses.sort_by(js_order);
    let asked = format!("songs\u{1f}{}\u{1f}{}", fold_for_match(name), looses.join("\u{1f}"));
    if let Some(path) = path.filter(|_| !session.contains_key(&asked)) {
        let id = artist_by_recordings(&ask(&path)?, name, &proof);
        session.insert(asked, id.clone());
        if let Some(id) = id {
            store.put(By::Songs, name, Some(&id));
            return Ok(Identity { id: Some(id), by: Some(By::Songs) });
        }
    }

    if let Some(named) = known(store.get(By::Name, name)) {
        return Ok(Identity { id: Some(named), by: Some(By::Name) });
    }
    let bare = format!("name\u{1f}{}", fold_for_match(name));
    if let Some(id) = session.get(&bare) {
        let by = id.as_deref().is_some_and(|id| !id.is_empty()).then_some(By::Name);
        return Ok(Identity { id: id.clone(), by });
    }

    let id = match namesakes_path(name) {
        Some(path) => lone_namesake(&ask(&path)?, name),
        None => None,
    };
    session.insert(bare, id.clone());
    store.put(By::Name, name, id.as_deref());
    let by = id.is_some().then_some(By::Name);
    Ok(Identity { id, by })
}

/* ------------------------------------------------------------------------ */
/* Deezer.                                                                  */
/* ------------------------------------------------------------------------ */

/// The artists of exactly that name among a search's answer, the most followed first
/// (namesakes).
pub fn namesakes(found: &[DeezerArtist], name: &str) -> Vec<DeezerArtist> {
    let wanted = fold_for_match(name);
    let mut same: Vec<DeezerArtist> =
        found.iter().filter(|artist| !wanted.is_empty() && fold_for_match(&artist.name) == wanted).cloned().collect();
    same.sort_by(|left, right| right.fans.unwrap_or(0.).total_cmp(&left.fans.unwrap_or(0.)).then(left.id.cmp(&right.id)));
    same
}

/// How many artists of one name have their songs looked at (NAMESAKES_LOOKED_AT). Past three,
/// it is a word and not a name.
pub const NAMESAKES_LOOKED_AT: usize = 3;

/// Of several artists of one name, the one whose most played include somebody's songs
/// (artistBySongs).
///
/// Counted the same way as on MusicBrainz: a title each, the most wins, and a tie is nobody. A
/// track filed under somebody else, a guest spot, is not the artist's own and is not counted.
pub fn artist_by_songs(candidates: &[(DeezerArtist, Vec<DeezerTrack>)], proof: &[Proof]) -> Option<DeezerArtist> {
    let titles: HashSet<&str> = proof.iter().map(|entry| entry.loose.as_str()).collect();
    let mut counted: Vec<(&DeezerArtist, usize)> = candidates
        .iter()
        .map(|(artist, tracks)| {
            let made: HashSet<String> = tracks
                .iter()
                .filter(|track| track.artist_id == Some(artist.id))
                .map(|track| {
                    let title = if track.short.is_empty() { &track.title } else { &track.short };
                    loose_title(&plain_title(title, Some(&artist.name)))
                })
                .filter(|loose| titles.contains(loose.as_str()))
                .collect();
            (artist, made.len())
        })
        .filter(|(_, made)| *made > 0)
        .collect();
    counted.sort_by(|left, right| right.1.cmp(&left.1));
    match counted.as_slice() {
        [] => None,
        [first, second, ..] if first.1 == second.1 => None,
        [first, ..] => Some(first.0.clone()),
    }
}
