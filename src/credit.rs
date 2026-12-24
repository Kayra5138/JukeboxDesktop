//! Taking a credit apart into the artists in it, the phone's way (src/lib/metadata/credit.ts):
//! `Eminem, Rihanna`, `Eminem feat. Rihanna` and `Lena Raine & Minecraft` are two artists each,
//! `Earth, Wind & Fire` and `AC/DC` one. Rules that are right most of the time, the famous
//! exceptions, and what a catalogue has said about a credit (the shared database's
//! artist_credits, which the phone's lookups write); held by a test to the phone's own reading
//! of credits chosen to try it (data/library.json).

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use rusqlite::Connection;

use crate::text::{fold_for_match, is_js_space, trim_js};

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of the phone's")
}

/// What a catalogue has said about credits, by the credit folded: one artist (true) or several
/// (false). Empty where nothing has been looked up.
#[derive(Default)]
pub struct Verdicts(HashMap<String, bool>);

impl Verdicts {
    /// What the shared database holds (creditReader's verdicts).
    pub fn read(shared: &Connection) -> Verdicts {
        let read = || -> rusqlite::Result<HashMap<String, bool>> {
            let mut query = shared.prepare("SELECT credit, one_artist FROM artist_credits")?;
            let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? == 1)))?;
            rows.collect()
        };
        Verdicts(read().unwrap_or_default())
    }

    fn of(&self, credit: &str) -> Option<bool> {
        self.0.get(&fold_for_match(credit)).copied()
    }
}

/// Names that look like several artists and are one (ONE_ARTIST): those common enough to turn
/// up before a lookup has had the chance to say.
const ONE_ARTIST: &[&str] = &[
    "Earth, Wind & Fire",
    "Simon & Garfunkel",
    "Tyler, The Creator",
    "Hall & Oates",
    "Daryl Hall & John Oates",
    "Crosby, Stills & Nash",
    "Crosby, Stills, Nash & Young",
    "Emerson, Lake & Palmer",
    "Blood, Sweat & Tears",
    "Peter, Paul and Mary",
    "Peter, Paul & Mary",
    "Dave Dee, Dozy, Beaky, Mick & Tich",
    "Above & Beyond",
    "Chase & Status",
    "Brooks & Dunn",
    "Sam & Dave",
    "Sonny & Cher",
    "Jan & Dean",
    "Chad & Jeremy",
    "Peaches & Herb",
    "Womack & Womack",
    "Ike & Tina Turner",
    "Captain & Tennille",
    "Seals & Crofts",
    "Loggins & Messina",
    "Belle & Sebastian",
    "Mumford & Sons",
    "Big & Rich",
    "Aly & AJ",
    "She & Him",
    "Matt & Kim",
    "Nico & Vinz",
    "Iron & Wine",
    "Years & Years",
    "Angels & Airwaves",
    "Angus & Julia Stone",
    "Smith & Thell",
    "Dimitri Vegas & Like Mike",
    "Chage & Aska",
    "Chloe x Halle",
    "AC/DC",
];

static ONE: LazyLock<Vec<String>> = LazyLock::new(|| ONE_ARTIST.iter().map(|name| fold_for_match(name)).collect());

// The phone's expressions, as JavaScript reads them: its `\b` is ASCII's.
/// `feat.`, `ft.`, `featuring`, with or without the bracket in front of it.
static FEATURING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*[(\[]?\s*(?-u:\b)(?:featuring|feat|ft)(?-u:\b)\.?\s+").expect("featuring"));
/// The marks that always part two artists: a semicolon, a comma, a slash with room around it.
static HARD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[;,]\s*|\s+/\s+").expect("hard marks"));
/// A whole name, with a space in it, on a side of a slash.
static WHOLE_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\S\s+\S").expect("a whole name"));
/// The marks that part two artists more often than not: an ampersand, a lone `x`, `vs`.
static SOFT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+&\s+|\s+x\s+|\s+vs\.?\s+").expect("soft marks"));
/// `& the Machine`, `& the Wailers`: a band and its name, never a guest.
static AND_THE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+(?:&|and|\+)\s+the\s+").expect("and the"));
/// `(feat. Rihanna)`, `[ft. Dido]`: a guest named in brackets, for counting.
static GUEST_IN_BRACKETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[(\[]\s*(?:featuring|feat\.?|ft\.?)\s+([^)\]]+)[)\]]").expect("guests in brackets"));
/// What comes before a guest named at large, `ft. Rihanna` on the end of a title (GUEST_AT_LARGE
/// up to its name: the rest of it looks ahead, which is done by hand in [guests_at_large]).
static GUEST_AT_LARGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:featuring\s+|feat\.\s*|ft\.\s*|feat\s+|ft\s+)").expect("guests at large"));
/// Where a guest named at large ends: a dash with room round it, a bracket, or the end.
static GUEST_ENDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\s+-\s+|\s*[(\[]|$)").expect("a guest's end"));

/// Whether [name] is one artist, by what a catalogue said or the list of exceptions; None
/// where nobody has said.
fn is_one(name: &str, verdicts: Option<&Verdicts>) -> Option<bool> {
    if let Some(said) = verdicts.and_then(|v| v.of(name)) {
        return Some(said);
    }
    ONE.contains(&fold_for_match(name)).then_some(true)
}

/// A slash with no room around it parts two artists only where each side is a whole name.
fn at_tight_slash(piece: &str) -> Vec<&str> {
    let sides: Vec<&str> = piece.split('/').collect();
    if sides.len() > 1 && sides.iter().all(|side| WHOLE_NAME.is_match(side)) { sides } else { vec![piece] }
}

/// A name without the half of a bracket that splitting left on it (tidy).
fn tidy(name: &str) -> String {
    let mut out = name.trim().to_string();
    let count = |text: &str, marks: &str| text.chars().filter(|c| marks.contains(*c)).count();
    if (out.ends_with(')') || out.ends_with(']')) && count(&out, ")]") > count(&out, "([") {
        out.pop();
    }
    if (out.starts_with('(') || out.starts_with('[')) && count(&out, "([") > count(&out, ")]") {
        out.remove(0);
    }
    out.trim().to_string()
}

/// One piece between commas, taken apart at the softer marks if it should be (soften).
fn soften(piece: &str, verdicts: Option<&Verdicts>) -> Vec<String> {
    let known = is_one(piece, verdicts);
    if known == Some(true) {
        return vec![piece.to_string()];
    }
    if known != Some(false) && AND_THE.is_match(piece) {
        return vec![piece.to_string()];
    }
    SOFT.split(piece).map(String::from).collect()
}

/// The first name of a credit, where two catalogues credit one song two ways (leadArtist).
pub fn lead_artist(credit: &str) -> String {
    split_credit(Some(credit), None).into_iter().next().unwrap_or_else(|| credit.trim().to_string())
}

/// The artists in a credit, in the order they are written, each once, the first spelling kept
/// (splitCredit).
pub fn split_credit(credit: Option<&str>, verdicts: Option<&Verdicts>) -> Vec<String> {
    let whole = credit.unwrap_or("").trim();
    if whole.is_empty() {
        return Vec::new();
    }
    if is_one(whole, verdicts) == Some(true) {
        return vec![whole.to_string()];
    }
    let mut names = Vec::new();
    for side in FEATURING.split(whole) {
        let billed = tidy(side);
        if billed.is_empty() {
            continue;
        }
        if is_one(&billed, verdicts) == Some(true) {
            names.push(billed);
            continue;
        }
        for between in HARD.split(&billed) {
            for piece in at_tight_slash(between) {
                for name in soften(&tidy(piece), verdicts) {
                    names.push(tidy(&name));
                }
            }
        }
    }
    once_each(names)
}

/// Each name once, by its folded key, the first spelling kept and those with no key left out.
pub fn once_each(names: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    names
        .into_iter()
        .filter(|name| {
            let key = fold_for_match(name);
            if key.is_empty() || seen.contains(&key) {
                return false;
            }
            seen.push(key);
            true
        })
        .collect()
}

/// Whether JavaScript's `.` takes [c]: anything but the ends of lines.
fn any_but_line_end(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The guests named at large in [title], `ft. Rihanna` up to a dash, a bracket or the end:
/// GUEST_AT_LARGE's lazy name and its look ahead, which Rust's regex does not have.
fn guests_at_large(title: &str) -> Vec<&str> {
    guest_spans(title).into_iter().map(|(_, name_at, end)| &title[name_at..end]).collect()
}

/// Where each guest named at large is in [title]: where the match starts, where the name
/// starts, and where both end.
fn guest_spans(title: &str) -> Vec<(usize, usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = GUEST_AT_LARGE.find_at(title, from) {
        let name_at = start.end();
        // The shortest name, of one character or more, after which the look ahead holds.
        let mut end = None;
        for (at, c) in title[name_at..].char_indices() {
            if !any_but_line_end(c) {
                break;
            }
            let after = name_at + at + c.len_utf8();
            if GUEST_ENDS.is_match(&title[after..]) {
                end = Some(after);
                break;
            }
        }
        match end {
            Some(end) => {
                found.push((start.start(), name_at, end));
                from = end;
            }
            None => from = start.end().max(start.start() + 1),
        }
        if from >= title.len() {
            break;
        }
    }
    found
}

/// Only the guests a title names outright, for counting (guestsNamedIn).
pub fn guests_named_in(title: Option<&str>) -> Vec<String> {
    let title = title.unwrap_or("");
    let mut guests = Vec::new();
    for found in GUEST_IN_BRACKETS.captures_iter(title) {
        guests.extend(split_credit(found.get(1).map(|m| m.as_str()), None));
    }
    for name in guests_at_large(title) {
        guests.extend(split_credit(Some(name), None));
    }
    guests
}

/// Who a song names (creditReader): the names in its credit, then any guest its title names.
pub fn names_on(artist: Option<&str>, title: Option<&str>, verdicts: &Verdicts) -> Vec<String> {
    let mut names = split_credit(artist, Some(verdicts));
    names.extend(guests_named_in(title));
    names
}

/// `(feat. Rihanna)`, `[ft. Dido]`, `(with Halsey)`, and the room before it: a guest taken out
/// of a title to search by it, `with` as well (featuredIn's GUEST_IN_BRACKETS).
static GUESTS_TAKEN_OUT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)\s*[(\[]\s*(?:featuring|feat\.?|ft\.?|with)\s+([^)\]]+)[)\]]"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| regex(r"\s{2,}"));

/// A title without the guests named in it, and who they were (featuredIn).
pub fn featured_in(title: &str) -> (String, Vec<String>) {
    let mut featured = Vec::new();
    let bracketed = GUESTS_TAKEN_OUT.replace_all(title, |found: &Captures| {
        featured.extend(split_credit(Some(&found[1]), None));
        String::new()
    });
    let mut bare = String::new();
    let mut from = 0;
    for (start, name_at, end) in guest_spans(&bracketed) {
        bare.push_str(&bracketed[from..start]);
        featured.extend(split_credit(Some(&bracketed[name_at..end]), None));
        from = end;
    }
    bare.push_str(&bracketed[from..]);
    let cleaned = trim_js(&SPACES.replace_all(&bare, " ")).to_string();
    if cleaned.is_empty() { (title.to_string(), Vec::new()) } else { (cleaned, featured) }
}

/// Words that describe the upload, not the song (PACKAGING).
const PACKAGING: &[&str] = &[
    "official", "officiel", "officielle", "oficial", "ufficiale", "offiziell", "offizielles", "resmi", "video",
    "videoclip", "clip", "klip", "musikvideo", "audio", "visualizer", "visualiser", "lyric", "lyrics", "letra",
    "paroles", "testo", "sozleri", "songtext", "explicit", "uncensored", "clean", "hd", "hq", "4k", "1080p", "720p",
    "mv", "pv", "release", "premiere", "remaster", "remastered", "musicvideo", "sub", "subs", "subbed", "subtitle",
    "subtitles", "subtitulado", "subtitulada", "legendado", "legenda", "vietsub", "engsub", "vostfr", "ceviri",
    "romaji", "monstercat", "ncs", "nocopyrightsounds", "music", "with", "full", "song", "sarki", "new", "only",
    "animated", "performance", "upgrade", "color", "colour", "coded", "eng", "english", "rom", "kan", "kanji",
    "japanese", "turkce", "espanol", "spanish", "portugues", "francais", "deutsch", "and",
];

/// Of those, the ones that say "upload" on their own (STRONG).
const STRONG: &[&str] = &[
    "official", "officiel", "officielle", "oficial", "ufficiale", "offiziell", "offizielles", "resmi", "video",
    "videoclip", "clip", "klip", "musikvideo", "audio", "visualizer", "visualiser", "lyric", "lyrics", "letra",
    "paroles", "testo", "sozleri", "songtext", "explicit", "uncensored", "hd", "hq", "4k", "1080p", "720p", "mv",
    "pv", "release", "premiere", "remaster", "remastered", "musicvideo", "sub", "subs", "subbed", "subtitle",
    "subtitles", "subtitulado", "subtitulada", "legendado", "legenda", "vietsub", "engsub", "vostfr", "ceviri",
    "romaji",
];

/// The word for a song (SONG).
const SONG: &[&str] = &["song", "sarki"];

/// Words that say the video has subtitles (SUBTITLED).
const SUBTITLED: &[&str] =
    &["sub", "subs", "subbed", "subtitle", "subtitles", "legendado", "vietsub", "engsub", "ceviri", "vostfr"];

/// The languages a note lists its lyrics in (LANGUAGES).
const LANGUAGES: &[&str] = &[
    "eng", "english", "rom", "romaji", "kan", "kanji", "jp", "jpn", "japanese", "kor", "hangul", "esp", "espanol",
    "tr", "turkce",
];

/// A note in Japanese about the upload (JAPANESE_NOTE).
static JAPANESE_NOTE: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"(?i)^(?:公式|歌詞付き?|フル(?:バージョン|ver\.?)?|full ?ver(?:sion|\.)?|mv|pv|music ?video|ミュージック ?ビデオ|ミュージックビデオ|lyric ?video|オフィシャル.*)$",
        r"|(?:アニメ|劇場版|映画|ドラマ|ゲーム|tv).*(?:主題歌|オープニング|エンディング|テーマ|挿入歌|(?-u:\b)op(?-u:\b)|(?-u:\b)ed(?-u:\b))",
        r"|(?:主題歌|オープニング ?テーマ|エンディング ?テーマ|挿入歌|op ?テーマ|ed ?テーマ)",
    ))
});

/// Words that say the recording is another one (RECORDING).
const RECORDING: &[&str] = &["live", "acoustic", "remix", "instrumental", "karaoke", "demo", "extended", "unplugged", "cover"];

/// `M/V`, which is `MV`.
static M_V: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)(?-u:\b)m\s*/\s*v(?-u:\b)"));
static YEAR: LazyLock<Regex> = LazyLock::new(|| regex(r"^[0-9]{4}$"));

fn folded_words(text: &str) -> Vec<String> {
    fold_for_match(text).split(' ').filter(|word| !word.is_empty()).map(String::from).collect()
}

/// What a note about the upload leaves behind: nothing, or its words about the recording; none
/// where it is not such a note (afterNote).
fn after_note(text: &str) -> Option<String> {
    if JAPANESE_NOTE.is_match(trim_js(text)) {
        return Some(String::new());
    }
    let words = folded_words(&M_V.replace_all(text, "mv"));
    if words.len() >= 2 && words.iter().all(|word| LANGUAGES.contains(&word.as_str())) {
        return Some(String::new());
    }
    if !words.iter().any(|word| STRONG.contains(&word.as_str())) {
        return None;
    }
    let mut kept = Vec::new();
    for word in &words {
        if PACKAGING.contains(&word.as_str()) || YEAR.is_match(word) {
            continue;
        }
        if RECORDING.contains(&word.as_str()) {
            kept.push(word.as_str());
        } else {
            return None;
        }
    }
    Some(kept.join(" "))
}

/// Brackets a video's title puts notes in, ordinary and full-width (BRACKETED).
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"\s*(?:\(([^)]*)\)|\[([^\]]*)\]|【([^】]*)】|（([^）]*)）|［([^］]*)］|「([^」]*)」|『([^』]*)』|＜([^＞]*)＞|〈([^〉]*)〉|《([^》]*)》)")
});
/// What a video is the theme of, in front.
static THEME_IN_FRONT: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)^\s*[＜〈《【\[(（][^＞〉》】\])）]*[＞〉》】\])）]\s*(?:op|ed|オープニング|エンディング)?\s*(?:テーマ|主題歌|挿入歌)\s*")
});
static TAIL: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.*\S)(?:\s+[-|–—/]+\s+|\s*[／｜]\s*)([^-|–—/／｜]+)$"));
static KEPT_BRACKETS: LazyLock<Regex> = LazyLock::new(|| regex(r"^(.*?\S)((?:\s*\([^)]*\))+)\s*$"));
static TRAILING_DASH: LazyLock<Regex> = LazyLock::new(|| regex(r"\s+[-|–—/]+\s*$"));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| regex(r"\s+"));

const CLOSING: &[char] = &['」', '』', '】', '）', '］', '＞', '〉', '》'];
const OPENING: &[char] = &['「', '『', '【', '（', '［', '＜', '〈', '《'];

/// Each ASCII word's first letter in capitals, as `\b\w` upper-cased in JavaScript.
fn capitalised(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after_word = false;
    for c in text.chars() {
        let word = c.is_ascii_alphanumeric() || c == '_';
        out.push(if word && !after_word { c.to_ascii_uppercase() } else { c });
        after_word = word;
    }
    out
}

/// A title without what is about where the file came from (withoutPackaging): `(Official
/// Video)`, `【MV】`, `- Official Audio` and the like go; what says another recording stays.
pub fn without_packaging(title: &str) -> String {
    let mut cleaned = M_V.replace_all(title, "MV").into_owned();
    // Japanese brackets set apart from what is written against them, both ways (the phone's
    // look ahead and look behind).
    let mut spaced = String::with_capacity(cleaned.len());
    let mut chars = cleaned.chars().peekable();
    while let Some(c) = chars.next() {
        spaced.push(c);
        if CLOSING.contains(&c) && chars.peek().is_some_and(|&next| !is_js_space(next)) {
            spaced.push(' ');
        }
    }
    cleaned = String::with_capacity(spaced.len());
    let mut before: Option<char> = None;
    for c in spaced.chars() {
        if OPENING.contains(&c) && before.is_some_and(|b| !is_js_space(b)) {
            cleaned.push(' ');
        }
        cleaned.push(c);
        before = Some(c);
    }
    cleaned = THEME_IN_FRONT.replace(&cleaned, "").into_owned();
    cleaned = BRACKETED
        .replace_all(&cleaned, |found: &Captures| {
            let inside = (1..=10).find_map(|group| found.get(group)).map_or("", |m| m.as_str());
            match after_note(inside) {
                None => found[0].to_string(),
                Some(left) if left.is_empty() => String::new(),
                Some(left) => format!(" ({})", capitalised(&left)),
            }
        })
        .into_owned();
    while let Some(tail) = TAIL.captures(&cleaned) {
        if after_note(&tail[2]).as_deref() != Some("") {
            break;
        }
        cleaned = tail[1].to_string();
    }
    cleaned = match KEPT_BRACKETS.captures(&cleaned) {
        Some(kept) => format!("{}{}", without_trailing_note(&kept[1]), &kept[2]),
        None => without_trailing_note(&cleaned),
    };
    let cleaned = SPACES.replace_all(&cleaned, " ");
    let cleaned = trim_js(&TRAILING_DASH.replace(&cleaned, "")).to_string();
    if cleaned.is_empty() { title.to_string() } else { cleaned }
}

/// Brackets a title keeps a note in, ordinary and full-width (withoutBrackets' pattern).
static ANY_BRACKETS: LazyLock<Regex> = LazyLock::new(|| regex(r"\s*(?:\([^)]*\)|\[[^\]]*\]|【[^】]*】|（[^）]*）)"));
static TWO_SPACES: LazyLock<Regex> = LazyLock::new(|| regex(r"\s{2,}"));

/// A title with everything in brackets taken out (withoutBrackets): `The Line (from the series
/// Arcane)` is `The Line`, for telling whether two names are one song. A title that was nothing
/// but brackets is left as it was.
pub fn without_brackets(title: &str) -> String {
    let bare = ANY_BRACKETS.replace_all(title, " ");
    let bare = TWO_SPACES.replace_all(&bare, " ");
    let bare = trim_js(&bare);
    if bare.is_empty() { title.to_string() } else { bare.to_string() }
}

/// [text] without a note about the upload at its end, set off by nothing (withoutTrailingNote).
fn without_trailing_note(text: &str) -> String {
    let words: Vec<&str> = WHITESPACE.split(text).collect();
    let mut cut = words.len();
    while cut > 1 && PACKAGING.contains(&fold_for_match(words[cut - 1]).as_str()) {
        cut -= 1;
    }
    while cut < words.len() && SONG.contains(&fold_for_match(words[cut]).as_str()) {
        cut += 1;
    }
    let run: Vec<String> = words[cut..].iter().map(|word| fold_for_match(word)).collect();
    let says_upload = |word: &str| {
        word == "official" || word == "resmi" || word == "lyrics" || word == "video" || SUBTITLED.contains(&word)
    };
    if (run.len() >= 2 && run.iter().any(|w| STRONG.contains(&w.as_str())) && run.iter().any(|w| says_upload(w)))
        || (run.len() == 1 && (run[0] == "musicvideo" || run[0] == "mv"))
    {
        return words[..cut].join(" ");
    }
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::phone::{data, strings};

    /// The phone's own reading of credits chosen to try it (data/library.json): commas,
    /// featuring, slashes tight and spaced, ampersands, a band and its name, the famous
    /// exceptions, a name written twice.
    #[test]
    fn splits_credits_as_the_phone_does() {
        for pair in data()["credits"].as_array().unwrap() {
            let credit = pair[0].as_str().unwrap();
            assert_eq!(split_credit(Some(credit), None), strings(&pair[1]), "{credit:?}");
        }
    }

    /// And the guests a title names, in brackets and at large.
    #[test]
    fn finds_guests_as_the_phone_does() {
        for pair in data()["guests"].as_array().unwrap() {
            let title = pair[0].as_str().unwrap();
            assert_eq!(guests_named_in(Some(title)), strings(&pair[1]), "{title:?}");
        }
    }

    /// The phone's own packaging taken off and guests taken out of titles that try every rule
    /// (data/lyrics.json).
    #[test]
    fn takes_titles_apart_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../data/lyrics.json")).unwrap();
        for name in data["names"].as_array().unwrap() {
            let title = name["title"].as_str().unwrap();
            assert_eq!(without_packaging(title), name["packaged"].as_str().unwrap(), "{title:?}");
            let (bare, featured) = featured_in(title);
            assert_eq!(bare, name["featured"]["title"].as_str().unwrap(), "{title:?}");
            assert_eq!(featured, strings(&name["featured"]["featured"]), "{title:?}");
        }
    }
}
