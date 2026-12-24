//! The songs the library holds twice, and which copy of each is best kept (the phone's
//! library/copies.ts, whole): two files both here that are one recording saved twice, by a
//! computer with yt-dlp and by the app, or by the app twice with a ` (1)` on the second, settled
//! by deleting one, which is why the rule is narrow. A song wrongly called a copy is a song
//! somebody is invited to delete; a copy missed is only a copy still there.
//!
//! And which recording of a song its name says it is, which the lookups ask too: `(Live)`,
//! `(Acoustic)`, `(Maniac Agenda Mix)` are another recording than the one asked for;
//! `(Official Video)`, `(Album Version)` and `(2011 Remastered)` are the same. Held to the
//! phone's own answers (data/details.json, data/upkeep.json).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::credit::{without_brackets, without_packaging};
use crate::identify::identify;
use crate::text::{fold_for_match, js_length};

/// Words in a song's brackets that say it is another recording of it (VERSION).
const VERSION: &[&str] = &[
    "demo", "live", "acoustic", "remix", "mix", "edit", "instrumental", "cover", "vip", "extended", "radio", "unplugged",
    "karaoke", "slowed", "sped", "nightcore", "reprise", "rework", "bootleg", "mashup", "version", "stripped", "orchestral",
    "piano", "remake", "session", "sessions",
];

/// Notes, folded, that name the one recording rather than another: the record's, the single's,
/// the original, the same remastered (SAME_RECORDING).
static SAME_RECORDING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?:[0-9]{4} )?(?:digital(?:ly)? )?(?:remaster(?:ed)?|album|single|lp|mono|stereo|original)(?: [0-9]{4})?(?: (?:version|mix|remaster(?:ed)?))?|original mix)$",
    )
    .expect("the phone's pattern")
});

/// Brackets a title can carry a note in, ordinary and full-width (BRACKETED).
static BRACKETED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\(([^)]*)\)|\[([^\]]*)\]|【([^】]*)】|（([^）]*)）)").expect("the phone's pattern"));

/// The words in [title]'s brackets that say which recording of the song it is, folded, each
/// once in the order met: `demo` for `Let Me Heal You (demo)`, none for `(Official Video)`
/// (versionWordsOf).
pub fn version_words_of(title: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for bracket in BRACKETED.captures_iter(&without_packaging(title)) {
        let inside = fold_for_match((1..=4).find_map(|group| bracket.get(group)).map_or("", |m| m.as_str()));
        if SAME_RECORDING.is_match(&inside) {
            continue;
        }
        for word in inside.split(' ') {
            if VERSION.contains(&word) && !found.iter().any(|w| w == word) {
                found.push(word.to_string());
            }
        }
    }
    found
}

/// What the rule reads of a track (CopyCandidate): every library song has it.
#[derive(Debug, Clone)]
pub struct CopyCandidate {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub filename: Option<String>,
    pub duration_sec: f64,
    pub size: Option<f64>,
}

/// How far apart two lengths may be, in seconds, and still be one recording (LENGTH_SLACK): two
/// saves of one video differ by a frame or two of padding; a radio edit, an extended mix, a live
/// take or a cover is out by more than this almost always.
pub const LENGTH_SLACK: f64 = 2.;

/// The same for two files of exactly the same size, which are a copy of each other or nothing.
const SAME_BYTES_SLACK: f64 = 1.;

/// Within this many seconds two files are the same length to the frame: the same audio saved
/// twice (SAME_AUDIO).
pub const SAME_AUDIO: f64 = 0.2;

static EXTENSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.[^.]+$").expect("the phone's pattern"));
static VIDEO_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\[[A-Za-z0-9_-]{11}\]\s*$").expect("the phone's pattern"));
static SECOND_SAVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([0-9]{1,2}\)\s*$").expect("the phone's pattern"));
static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}").expect("a letter"));
static NOT_LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}]").expect("not a letter"));
/// Scripts that write a whole title as one word, where counting words would say nothing (UNSPACED).
static UNSPACED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}\p{Thai}]").expect("the phone's pattern"));

/// A file's name as a title (nameOfFile): no extension, no `[id]` where yt-dlp puts the video's,
/// no ` (1)` from a second save into the same folder.
pub fn name_of_file(filename: &str) -> String {
    let bare = EXTENSION.replace(filename, "");
    let bare = VIDEO_ID.replace(&bare, "");
    SECOND_SAVE.replace(&bare, "").into_owned()
}

/// A title from a tag, folded, without the video's id a tag copied from a file name can carry.
fn title_key(title: &str) -> String {
    fold_for_match(&VIDEO_ID.replace(title, ""))
}

/// Words that say nothing about which song a file is (PLACEHOLDER): a name made only of these and
/// numbers is the name of a thousand files.
const PLACEHOLDER: &[&str] = &[
    "track", "audio", "song", "untitled", "unknown", "new", "recording", "record", "voice", "sound", "file", "piste", "pista",
    "traccia", "faixa", "titel", "titre", "trek", "трек", "запись", "parca", "sarki", "kayit", "ses", "bilinmeyen", "isimsiz",
    "adsiz", "yeni", "official", "video", "music", "lyrics", "hd", "hq", "mp3",
];

/// Whether a folded file name says enough to tell one song from another (namesASong): two words
/// of its own and eight letters between them; four letters in a script written without spaces.
pub fn names_a_song(folded: &str) -> bool {
    let words: Vec<&str> = folded.split(' ').filter(|word| LETTER.is_match(word) && !PLACEHOLDER.contains(word)).collect();
    let letters = js_length(&NOT_LETTER.replace_all(&words.concat(), ""));
    if UNSPACED.is_match(folded) {
        return letters >= 4;
    }
    words.len() >= 2 && letters >= 8
}

/// Whether two names for the same thing could be the same, folded and without spaces (agree):
/// either unknown, the same, or one inside the other (`EminemVEVO` and `Eminem`).
fn agree(one: Option<&str>, other: Option<&str>) -> bool {
    let a = fold_for_match(one.unwrap_or("")).replace(' ', "");
    let b = fold_for_match(other.unwrap_or("")).replace(' ', "");
    if a.is_empty() || b.is_empty() || a == b {
        return true;
    }
    let (short, long) = if js_length(&a) < js_length(&b) { (a, b) } else { (b, a) };
    js_length(&short) >= 3 && long.contains(&short)
}

/// A song as its name says it (SongName): the bare name, folded; whether its brackets say it is
/// another recording; who it is by, folded and without spaces; whether that is its own tag.
#[derive(Debug, Clone, PartialEq)]
pub struct SongName {
    pub bare: String,
    pub versioned: bool,
    pub by: Vec<String>,
    pub tagged: bool,
}

/// The song [title] by [artist] names (songNameOf).
pub fn song_name_of(title: &str, artist: Option<&str>) -> SongName {
    let identity = identify(title, artist);
    let named = without_packaging(&identity.title);
    SongName {
        bare: fold_for_match(&without_brackets(&named)),
        versioned: !version_words_of(&named).is_empty(),
        // A name with no letter in it is the track's number, `01 - Intro`, not who it is by.
        by: identity.artists.iter().map(|name| fold_for_match(name).replace(' ', "")).filter(|name| LETTER.is_match(name)).collect(),
        tagged: artist.is_some_and(|artist| !crate::text::trim_js(artist).is_empty()),
    }
}

/// Whether two lists of who a song is by could be the same people (sameBy).
fn same_by(one: &[String], other: &[String]) -> bool {
    if one.is_empty() || other.is_empty() {
        return true;
    }
    one.iter().any(|a| {
        other.iter().any(|b| a == b || (js_length(a).min(js_length(b)) >= 3 && (a.contains(b.as_str()) || b.contains(a.as_str()))))
    })
}

/// Whether two files named [a] and [b], [apart] seconds different in length, are one song saved
/// twice (sameSong): the same audio and the same song's name, as long as the name says enough or
/// both say who it is by and agree; or within LENGTH_SLACK, a name that says enough, people who
/// do not contradict each other and no bracket saying another recording.
pub fn same_song(a: &SongName, b: &SongName, apart: f64, same_audio: f64) -> bool {
    if a.bare.is_empty() || a.bare != b.bare {
        return false;
    }
    let named = names_a_song(&a.bare);
    let agreed = same_by(&a.by, &b.by);
    if apart <= same_audio {
        if agreed {
            return named || (!a.by.is_empty() && !b.by.is_empty());
        }
        return named && !(a.tagged && b.tagged);
    }
    if apart > LENGTH_SLACK || a.versioned || b.versioned {
        return false;
    }
    named && agreed
}

/// How a pair came to be put side by side, and so what else has to hold for them to be one.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Name,
    Tags,
    Bytes,
    Song,
}

struct Seen<'a> {
    track: &'a CopyCandidate,
    stem: String,
    title: String,
    song: SongName,
}

/// Whether two tracks put side by side by one of the keys are one recording (same).
fn same(kind: Kind, a: &Seen, b: &Seen) -> bool {
    match kind {
        Kind::Name => agree(a.track.artist.as_deref(), b.track.artist.as_deref()),
        Kind::Tags => agree(a.track.album.as_deref(), b.track.album.as_deref()),
        Kind::Bytes => {
            (a.track.duration_sec - b.track.duration_sec).abs() <= SAME_BYTES_SLACK
                && ((!a.stem.is_empty() && a.stem == b.stem) || (!a.title.is_empty() && a.title == b.title))
        }
        Kind::Song => same_song(&a.song, &b.song, (a.track.duration_sec - b.track.duration_sec).abs(), SAME_AUDIO),
    }
}

/// A pair of tracks as one string, either way round (pairKey).
pub fn pair_key(one: &str, other: &str) -> String {
    if one < other { format!("{one}:{other}") } else { format!("{other}:{one}") }
}

/// Each pair in a group of tracks (pairsOf).
pub fn pairs_of(ids: &[String]) -> Vec<String> {
    let mut pairs = Vec::new();
    for (i, one) in ids.iter().enumerate() {
        for other in &ids[i + 1..] {
            pairs.push(pair_key(one, other));
        }
    }
    pairs
}

/// The pairs somebody said are different songs, as the setting keeps them (parseApart):
/// unreadable is none.
pub fn parse_apart(words: Option<&str>) -> HashSet<String> {
    let Some(words) = words.filter(|w| !w.is_empty()) else { return HashSet::new() };
    match serde_json::from_str::<serde_json::Value>(words) {
        Ok(serde_json::Value::Array(said)) => said.into_iter().filter_map(|pair| pair.as_str().map(String::from)).collect(),
        _ => HashSet::new(),
    }
}

/// Tracks joined into groups by their index (unions), each pointing at the lowest of its group.
struct Unions {
    parent: Vec<usize>,
}

impl Unions {
    fn new(size: usize) -> Unions {
        Unions { parent: (0..size).collect() }
    }

    fn find(&mut self, index: usize) -> usize {
        let mut root = index;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut at = index;
        while self.parent[at] != root {
            let next = self.parent[at];
            self.parent[at] = root;
            at = next;
        }
        root
    }

    fn join(&mut self, one: usize, other: usize) {
        let (a, b) = (self.find(one), self.find(other));
        if a != b {
            self.parent[a.max(b)] = a.min(b);
        }
    }
}

/// The songs [tracks] hold more than once, each as its copies (findCopies): tracks filed by four
/// keys (the file's name, the artist and title of its tags, its size in bytes, the song its name
/// says) and compared only under one key, within LENGTH_SLACK; a pair that passes is joined unless
/// somebody said the two are different songs ([apart]). A chain is cut where its lengths run
/// further than LENGTH_SLACK from its shortest, and joined again by the pairs inside it. A track
/// with no length is never a copy. Groups in the order of their first track, each in the order
/// given.
pub fn find_copies<'a>(tracks: &'a [CopyCandidate], apart: &HashSet<String>) -> Vec<Vec<&'a CopyCandidate>> {
    let seen: Vec<Seen> = tracks
        .iter()
        .map(|track| Seen {
            track,
            stem: track.filename.as_deref().map_or(String::new(), |name| fold_for_match(&name_of_file(name))),
            title: title_key(&track.title),
            song: song_name_of(&track.title, track.artist.as_deref()),
        })
        .collect();

    // In the order first filed, as the phone's Map keeps them.
    let mut filed: Vec<(Kind, String, Vec<usize>)> = Vec::new();
    let mut place: HashMap<(u8, String), usize> = HashMap::new();
    let mut file = |kind: Kind, key: String, index: usize| {
        let at = *place.entry((kind as u8, key.clone())).or_insert_with(|| {
            filed.push((kind, key, Vec::new()));
            filed.len() - 1
        });
        filed[at].2.push(index);
    };
    for (index, one) in seen.iter().enumerate() {
        if !(one.track.duration_sec > 0.) {
            continue;
        }
        if !one.stem.is_empty() && names_a_song(&one.stem) {
            file(Kind::Name, one.stem.clone(), index);
        }
        let artist = fold_for_match(one.track.artist.as_deref().unwrap_or(""));
        if !artist.is_empty() && !one.title.is_empty() {
            file(Kind::Tags, format!("{artist}\u{0}{}", one.title), index);
        }
        if let Some(size) = one.track.size.filter(|&size| size > 0.) {
            file(Kind::Bytes, size.to_string(), index);
        }
        if !one.song.bare.is_empty() {
            file(Kind::Song, one.song.bare.clone(), index);
        }
    }

    let length = |index: usize| tracks[index].duration_sec;
    let mut links: Vec<(usize, usize)> = Vec::new();
    let mut linked: HashSet<(usize, usize)> = HashSet::new();
    for (kind, _, members) in &mut filed {
        if members.len() < 2 {
            continue;
        }
        members.sort_by(|&a, &b| length(a).total_cmp(&length(b)));
        for i in 0..members.len() {
            let a = &seen[members[i]];
            for &other in &members[i + 1..] {
                let b = &seen[other];
                if b.track.duration_sec - a.track.duration_sec > LENGTH_SLACK {
                    break;
                }
                if a.track.id == b.track.id || apart.contains(&pair_key(&a.track.id, &b.track.id)) || !same(*kind, a, b) {
                    continue;
                }
                let pair = (members[i].min(other), members[i].max(other));
                if linked.insert(pair) {
                    links.push(pair);
                }
            }
        }
    }
    if links.is_empty() {
        return Vec::new();
    }

    let mut whole = Unions::new(tracks.len());
    for &(a, b) in &links {
        whole.join(a, b);
    }
    let mut roots: Vec<usize> = Vec::new();
    let mut links_of: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for &link in &links {
        let root = whole.find(link.0);
        if !links_of.contains_key(&root) {
            roots.push(root);
        }
        links_of.entry(root).or_default().push(link);
    }

    let mut groups: Vec<Vec<usize>> = Vec::new();
    for root in roots {
        let own = &links_of[&root];
        let mut members: Vec<usize> = own.iter().flat_map(|&(a, b)| [a, b]).collect::<HashSet<_>>().into_iter().collect();
        members.sort_by(|&a, &b| length(a).total_cmp(&length(b)).then(a.cmp(&b)));
        // Cut where the lengths have run too far from the shortest of the stretch.
        let mut start = 0;
        for at in 1..=members.len() {
            let ends = at == members.len() || length(members[at]) - length(members[start]) > LENGTH_SLACK;
            if !ends {
                continue;
            }
            let stretch = &members[start..at];
            start = at;
            if stretch.len() < 2 {
                continue;
            }
            let inside: HashSet<usize> = stretch.iter().copied().collect();
            let mut part = Unions::new(tracks.len());
            for &(a, b) in own {
                if inside.contains(&a) && inside.contains(&b) {
                    part.join(a, b);
                }
            }
            let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
            for &index in stretch {
                let root = part.find(index);
                match parts.iter_mut().find(|(r, _)| *r == root) {
                    Some((_, held)) => held.push(index),
                    None => parts.push((root, vec![index])),
                }
            }
            for (_, mut group) in parts {
                if group.len() > 1 {
                    group.sort_unstable();
                    groups.push(group);
                }
            }
        }
    }
    groups.sort_by_key(|group| group[0]);
    groups.into_iter().map(|group| group.into_iter().map(|index| &tracks[index]).collect()).collect()
}

/// What a copy has to its name, for choosing which to keep (Weighed).
#[derive(Debug, Clone)]
pub struct Weighed {
    pub id: String,
    /// How many times it has been listened to.
    pub listens: i64,
    /// Whether a lookup or somebody has given it details the file does not have.
    pub described: bool,
    /// Whether the app holds a cover for it.
    pub cover: bool,
    /// Whether it sits inside the library folder rather than somewhere else.
    pub in_library: bool,
    pub duration_sec: f64,
    pub size: Option<f64>,
    /// When it was first seen, in milliseconds.
    pub added_at: Option<f64>,
}

/// Why a copy is the one suggested (KeepReason): the first thing it was found to have that the
/// next best did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepReason {
    Listens,
    Described,
    Folder,
    Larger,
    Older,
    Alike,
}

impl KeepReason {
    /// Its name in the phone's words (copies.why).
    pub fn key(self) -> &'static str {
        match self {
            KeepReason::Listens => "listens",
            KeepReason::Described => "described",
            KeepReason::Folder => "folder",
            KeepReason::Larger => "larger",
            KeepReason::Older => "older",
            KeepReason::Alike => "alike",
        }
    }
}

/// How much more one file has to hold per second to be called the better one (LARGER_BY).
const LARGER_BY: f64 = 0.02;

fn bytes_per_second(copy: &Weighed) -> Option<f64> {
    copy.size.filter(|&size| size > 0. && copy.duration_sec > 0.).map(|size| size / copy.duration_sec)
}

/// Which copy is best kept, rule by rule (RULES): negative where [a] is.
fn rules() -> [(KeepReason, fn(&Weighed, &Weighed) -> f64); 5] {
    [
        (KeepReason::Listens, |a, b| (b.listens - a.listens) as f64),
        (KeepReason::Described, |a, b| {
            (f64::from(u8::from(b.described)) + f64::from(u8::from(b.cover))) - (f64::from(u8::from(a.described)) + f64::from(u8::from(a.cover)))
        }),
        (KeepReason::Folder, |a, b| f64::from(u8::from(b.in_library)) - f64::from(u8::from(a.in_library))),
        (KeepReason::Larger, |a, b| {
            let (Some(one), Some(other)) = (bytes_per_second(a), bytes_per_second(b)) else { return 0. };
            if (one - other).abs() <= one.max(other) * LARGER_BY {
                return 0.;
            }
            other - one
        }),
        (KeepReason::Older, |a, b| match (a.added_at, b.added_at) {
            (Some(a), Some(b)) => a - b,
            _ => 0.,
        }),
    ]
}

/// `Number(id)` as JavaScript reads one: a number written plainly, nothing for nothing, NaN
/// for anything else (a desktop id).
fn js_number(id: &str) -> f64 {
    let trimmed = crate::text::trim_js(id);
    if trimmed.is_empty() {
        return 0.;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return trimmed.parse().unwrap_or(f64::NAN);
    }
    f64::NAN
}

/// The order of two copies: by the rules, then the lower number, then the lower id as text.
fn order(a: &Weighed, b: &Weighed) -> f64 {
    for (_, rule) in rules() {
        let said = rule(a, b);
        if said != 0. && !said.is_nan() {
            return said;
        }
    }
    let by_number = js_number(&a.id) - js_number(&b.id);
    if by_number != 0. && !by_number.is_nan() {
        return by_number;
    }
    match a.id.cmp(&b.id) {
        std::cmp::Ordering::Less => -1.,
        std::cmp::Ordering::Greater => 1.,
        std::cmp::Ordering::Equal => 0.,
    }
}

/// The copy to keep of one song, and why (chooseKeep): the first by the rules, and the reason
/// the first rule that tells it from the next best.
pub fn choose_keep(copies: &[Weighed]) -> (String, KeepReason) {
    // The first two of the copies in that order, found without a sort, the first of equals the
    // one given first, as a stable sort leaves them.
    let lowest = |skip: Option<usize>| -> Option<usize> {
        let mut best: Option<usize> = None;
        for (at, copy) in copies.iter().enumerate() {
            if Some(at) == skip {
                continue;
            }
            if best.is_none_or(|b| order(copy, &copies[b]) < 0.) {
                best = Some(at);
            }
        }
        best
    };
    let Some(first) = lowest(None) else { return (String::new(), KeepReason::Alike) };
    let best = &copies[first];
    let reason = lowest(Some(first))
        .and_then(|second| rules().into_iter().find(|(_, rule)| rule(best, &copies[second]) < 0.).map(|(reason, _)| reason))
        .unwrap_or(KeepReason::Alike);
    (best.id.clone(), reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../data/upkeep.json")).expect("data/upkeep.json reads")
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(String::from)
    }

    fn candidate(value: &Value) -> CopyCandidate {
        CopyCandidate {
            id: value["id"].as_str().unwrap().into(),
            title: value["title"].as_str().unwrap().into(),
            artist: text(&value["artist"]),
            album: text(&value["album"]),
            filename: text(&value["filename"]),
            duration_sec: value["durationSec"].as_f64().unwrap(),
            size: value["size"].as_f64(),
        }
    }

    /// The copies the phone finds in a made-up library, with nothing said apart and with pairs
    /// said to be different songs; the names it reads off files and whether they say enough.
    #[test]
    fn finds_copies_as_the_phone_does() {
        let data = data();
        let library: Vec<CopyCandidate> = data["copies"]["library"].as_array().unwrap().iter().map(candidate).collect();
        for case in data["copies"]["found"].as_array().unwrap() {
            let apart: HashSet<String> = case["apart"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().into()).collect();
            let found: Vec<Vec<String>> =
                find_copies(&library, &apart).into_iter().map(|group| group.into_iter().map(|t| t.id.clone()).collect()).collect();
            let expected: Vec<Vec<String>> = serde_json::from_value(case["groups"].clone()).unwrap();
            assert_eq!(found, expected, "apart {apart:?}");
        }
        for case in data["copies"]["names"].as_array().unwrap() {
            assert_eq!(name_of_file(case[0].as_str().unwrap()), case[1].as_str().unwrap());
        }
        for case in data["copies"]["says"].as_array().unwrap() {
            assert_eq!(names_a_song(case[0].as_str().unwrap()), case[1].as_bool().unwrap(), "{case}");
        }
        for case in data["copies"]["songNames"].as_array().unwrap() {
            let name = song_name_of(case[0].as_str().unwrap(), case[1].as_str());
            let said = &case[2];
            assert_eq!(name.bare, said["bare"].as_str().unwrap(), "{case}");
            assert_eq!(name.versioned, said["versioned"].as_bool().unwrap(), "{case}");
            assert_eq!(name.by, serde_json::from_value::<Vec<String>>(said["by"].clone()).unwrap(), "{case}");
            assert_eq!(name.tagged, said["tagged"].as_bool().unwrap(), "{case}");
        }
        for case in data["copies"]["pairs"].as_array().unwrap() {
            let ids: Vec<String> = serde_json::from_value(case[0].clone()).unwrap();
            assert_eq!(pairs_of(&ids), serde_json::from_value::<Vec<String>>(case[1].clone()).unwrap());
        }
        for case in data["copies"]["apart"].as_array().unwrap() {
            let mut read: Vec<String> = parse_apart(case[0].as_str()).into_iter().collect();
            read.sort();
            let mut said: Vec<String> = serde_json::from_value(case[1].clone()).unwrap();
            said.sort();
            assert_eq!(read, said, "{case}");
        }
    }

    /// The copy the phone suggests keeping, and why, of copies that differ in each way it weighs.
    #[test]
    fn chooses_the_copy_to_keep_as_the_phone_does() {
        for case in data()["copies"]["keep"].as_array().unwrap() {
            let copies: Vec<Weighed> = case["copies"]
                .as_array()
                .unwrap()
                .iter()
                .map(|copy| Weighed {
                    id: copy["id"].as_str().unwrap().into(),
                    listens: copy["listens"].as_i64().unwrap(),
                    described: copy["described"].as_bool().unwrap(),
                    cover: copy["cover"].as_bool().unwrap(),
                    in_library: copy["inLibrary"].as_bool().unwrap(),
                    duration_sec: copy["durationSec"].as_f64().unwrap(),
                    size: copy["size"].as_f64(),
                    added_at: copy["addedAt"].as_f64(),
                })
                .collect();
            let (keep, reason) = choose_keep(&copies);
            assert_eq!(keep, case["keep"].as_str().unwrap(), "{case}");
            assert_eq!(reason.key(), case["reason"].as_str().unwrap(), "{case}");
        }
    }
}
