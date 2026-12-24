//! Who performs a track and what it is called, worked out from its name where the tags leave
//! the artist out: the phone's identify.ts (src/lib/metadata), reading for reading, held by a
//! test to the phone's own answers (data/lyrics.json). The lyrics lookup asks by it (lrclib.rs).

use std::sync::LazyLock;

use regex::Regex;

use crate::credit::{featured_in, once_each, split_credit, without_packaging};
use crate::text::{bare_title, fold_for_match, trim_js};

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of the phone's")
}

/// One reading of a name: the credit as written, the artists in it with the title's guests,
/// and the song's name (Identity, without the query the catalogues are asked by).
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub artist: Option<String>,
    pub artists: Vec<String>,
    pub title: String,
}

/// A genre or a channel in brackets at the front: `[DnB] - Feint - Snake Eyes` (LABEL_IN_FRONT).
static LABEL_IN_FRONT: LazyLock<Regex> = LazyLock::new(|| regex(r"^\s*\[[^\]]*\]\s+-\s+"));
static EAST_ASIAN: LazyLock<Regex> = LazyLock::new(|| regex(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}]"));
static LATIN: LazyLock<Regex> = LazyLock::new(|| regex(r"\p{Latin}"));
static LATIN_RUN: LazyLock<Regex> = LazyLock::new(|| regex(r"[\p{Latin}][\p{Latin}\s.'’,&-]*"));
static NOT_LATIN: LazyLock<Regex> = LazyLock::new(|| regex(r"[^\p{Latin}\s.'’,&-]+"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| regex(r"\s{2,}"));
static LOOSE_ENDS: LazyLock<Regex> = LazyLock::new(|| regex(r"^[\s,&-]+|[\s,&-]+$"));
static IN_BRACKETS: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.+?)\s*[(（]([^)）]+)[)）]\s*$"));
static DASHED: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.+?)\s+[-–—]\s+(.+)$"));
static LENTICULAR: LazyLock<Regex> = LazyLock::new(|| regex(r"^【([^】]+)】\s*(.+)$"));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.*?)\s*[「『]([^」』]+)[」』]\s*(.*)$"));
static UPLOAD_WORDS: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)^(?:(?:official|music|lyric|video|audio|mv|pv)\s*)+"));
static SLASHES_IN_FRONT: LazyLock<Regex> = LazyLock::new(|| regex(r"^[\s/／|｜]+"));
static BY: LazyLock<Regex> = LazyLock::new(|| regex(r"^[-–—]\s*(.+?)(?:\s+[-–—]\s+.*)?$"));
static SLASHED: LazyLock<Regex> = LazyLock::new(|| regex(r" [/／] "));

impl Identity {
    /// What a catalogue is asked by: the first artist (or the credit) and the song's name
    /// (Identity.query).
    pub fn query(&self) -> String {
        let who = self.artists.first().or(self.artist.as_ref()).map_or("", String::as_str);
        trim_js(&format!("{who} {}", self.title)).to_string()
    }
}

/// How many readings of one name are tried at most (MOST_READINGS).
const MOST_READINGS: usize = 4;

/// The title as a catalogue would have it, and whoever it names as a guest (cleaned).
fn cleaned(title: &str) -> (String, Vec<String>) {
    featured_in(&without_packaging(title))
}

/// One list from a credit and a title's guests, each artist once (together).
fn together(credit: Option<&str>, featured: Vec<String>) -> Vec<String> {
    let mut all = split_credit(credit, None);
    all.extend(featured);
    once_each(all)
}

/// Who a credit names, where one name is written twice, in its own writing and in Latin
/// letters (namesIn).
fn names_in(credit: Option<&str>, featured: Vec<String>) -> Vec<String> {
    if let Some(credit) = credit.filter(|c| EAST_ASIAN.is_match(c) && LATIN.is_match(c)) {
        let own = trim_js(&SPACES.replace_all(&LATIN_RUN.replace_all(credit, " "), " ")).to_string();
        let latin = SPACES.replace_all(&NOT_LATIN.replace_all(credit, " "), " ").into_owned();
        let latin = trim_js(&LOOSE_ENDS.replace_all(&latin, "")).to_string();
        if !own.is_empty() && !latin.is_empty() {
            let mut names = split_credit(Some(&own), None);
            names.extend(split_credit(Some(&latin), None));
            names.extend(featured);
            return together(None, names);
        }
    }
    together(credit, featured)
}

fn reading(artist: Option<&str>, raw_title: &str) -> Identity {
    let (title, featured) = cleaned(raw_title);
    Identity { artist: artist.map(String::from), artists: names_in(artist, featured), title }
}

/// Which writing [text] is in: East Asian, Latin, or neither.
fn writing(text: &str) -> u8 {
    if EAST_ASIAN.is_match(text) {
        0
    } else if LATIN.is_match(text) {
        1
    } else {
        2
    }
}

/// The same song's name given twice in one title, in two writings (twoNames).
fn two_names(title: &str) -> Vec<String> {
    let title = trim_js(title);
    let Some(pair) = IN_BRACKETS.captures(title).or_else(|| DASHED.captures(title)) else { return Vec::new() };
    let (outside, inside) = (trim_js(&pair[1]).to_string(), trim_js(&pair[2]).to_string());
    if writing(&outside) != writing(&inside) && writing(&inside) != 2 { vec![outside, inside] } else { Vec::new() }
}

/// Each reading once, by what it would be searched for (distinct).
fn distinct(all: Vec<Identity>) -> Vec<Identity> {
    let mut seen = Vec::<String>::new();
    all.into_iter()
        .filter(|one| {
            let who = one.artists.first().map(String::as_str).or(one.artist.as_deref()).unwrap_or_default();
            let key = fold_for_match(&format!("{who} {}", one.title));
            if key.is_empty() || seen.contains(&key) {
                return false;
            }
            seen.push(key);
            true
        })
        .collect()
}

/// Every way a track's name can be read as who and what, the likeliest first (readings).
pub fn readings(title: &str, artist: Option<&str>) -> Vec<Identity> {
    if let Some(artist) = artist.filter(|a| !a.is_empty()) {
        let bare = bare_title(title, Some(artist));
        let first = reading(Some(artist), &bare);
        let mut all: Vec<Identity> = two_names(&first.title).iter().map(|t| reading(Some(artist), t)).collect();
        all.insert(0, first);
        return distinct(all);
    }

    let named = without_packaging(&LABEL_IN_FRONT.replace(title, ""));
    let mut found = Vec::new();

    let lenticular = LENTICULAR.captures(&named);
    if let Some(parts) = &lenticular {
        let artist = trim_js(&parts[1]);
        let title = trim_js(&parts[2]);
        found.push(reading(Some(artist), title));
        found.extend(two_names(&cleaned(title).0).iter().map(|name| reading(Some(artist), name)));
    }

    let quoted = QUOTED.captures(&named);
    if let (Some(parts), None) = (&quoted, &lenticular) {
        let before = trim_js(&parts[1]);
        let song = trim_js(&parts[2]);
        let after = trim_js(&parts[3]);
        if !before.is_empty() {
            found.push(reading(Some(before), song));
            let rest = UPLOAD_WORDS.replace(after, "");
            let rest = SLASHES_IN_FRONT.replace(&rest, "");
            if let Some(again) = DASHED.captures(&rest) {
                found.push(reading(Some(trim_js(&again[1])), trim_js(&again[2])));
            }
        } else {
            let by = BY.captures(after).map(|by| trim_js(&by[1]).to_string());
            found.push(reading(by.as_deref(), song));
        }
    }

    let cut = if quoted.is_some() {
        None
    } else {
        [" - ", " – ", " — ", " / ", " ／ "].iter().find_map(|mark| named.find(mark).map(|at| (*mark, at)))
    };
    if let Some((mark, at)) = cut {
        let left = trim_js(&named[..at]);
        let right = trim_js(&named[at + mark.len()..]);
        let slashed = mark.contains('/') || mark.contains('／');
        let pairs = !slashed && SLASHED.is_match(left) && SLASHED.is_match(right);
        if pairs {
            let halves = |text: &str| SLASHED.split(text).map(|p| trim_js(p).to_string()).collect::<Vec<_>>();
            let (own, latin) = (halves(left), halves(right));
            found.push(reading(Some(&own[1]), &own[0]));
            found.push(reading(Some(&latin[1]), &latin[0]));
        } else {
            found.push(reading(Some(left), right));
            found.extend(two_names(&cleaned(right).0).iter().map(|title| reading(Some(left), title)));
            if slashed {
                found.push(reading(Some(right), left));
            }
            if EAST_ASIAN.is_match(left) && !LATIN.is_match(left) && !EAST_ASIAN.is_match(right) && left.contains(' ') {
                let space = left.find(' ').unwrap_or_default();
                found.push(reading(Some(&left[..space]), &left[space + 1..]));
                found.push(reading(Some(&left[..space]), right));
            }
        }
    }

    if found.is_empty() {
        found.push(reading(None, &named));
    }
    let mut found = distinct(found);
    found.truncate(MOST_READINGS);
    found
}

/// The likeliest reading of a track's name, the name as it stands where it has none (identify).
pub fn identify(title: &str, artist: Option<&str>) -> Identity {
    readings(title, artist).into_iter().next().unwrap_or_else(|| reading(artist, title))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics_json() -> serde_json::Value {
        serde_json::from_str(include_str!("../data/lyrics.json")).unwrap()
    }

    /// The phone's own readings of titles with no artist, over every form identify.ts knows.
    #[test]
    fn reads_names_as_the_phone_does() {
        for name in lyrics_json()["names"].as_array().unwrap() {
            let title = name["title"].as_str().unwrap();
            let identity = identify(title, None);
            assert_eq!(identity.artist.as_deref(), name["identity"]["artist"].as_str(), "{title:?}");
            assert_eq!(identity.title, name["identity"]["title"].as_str().unwrap(), "{title:?}");
        }
    }

    #[test]
    fn bares_titles_as_the_phone_does() {
        const ARTISTS: [Option<&str>; 6] =
            [None, Some("Eminem"), Some("Ai Higuchi"), Some("AC - DC"), Some("Nobody Real"), Some("Hikaru Nara")];
        for name in lyrics_json()["names"].as_array().unwrap() {
            let title = name["title"].as_str().unwrap();
            for (artist, phone) in ARTISTS.iter().zip(name["bare"].as_array().unwrap()) {
                assert_eq!(bare_title(title, *artist), phone.as_str().unwrap(), "{title:?} by {artist:?}");
            }
        }
    }
}
