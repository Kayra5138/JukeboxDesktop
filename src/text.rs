//! Text as search compares it: the phone's foldForMatch (src/lib/metadata/text.ts), step for
//! step, held by a test to the phone's own folding of text chosen to try it (data/fold.json).

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Diacritic}").expect("the marks"));
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("what is between words"));

/// [value] as search compares it (foldForMatch): Turkish letters as the plain ones they are
/// read as, letters that are not a letter and a mark (ø, æ, ł, ß…) as the letters they are
/// written as, every mark taken off, lowered, and anything between letters and digits of any
/// script one space.
pub fn fold_for_match(value: &str) -> String {
    let turkish: String = value
        .chars()
        .map(|c| match c {
            'ı' | 'İ' => "i",
            'ğ' | 'Ğ' => "g",
            'ş' | 'Ş' => "s",
            'ç' | 'Ç' => "c",
            'ö' | 'Ö' => "o",
            'ü' | 'Ü' => "u",
            'ø' => "o",
            'Ø' => "O",
            'æ' => "ae",
            'Æ' => "AE",
            'œ' => "oe",
            'Œ' => "OE",
            'ł' => "l",
            'Ł' => "L",
            'ß' => "ss",
            'đ' | 'ð' => "d",
            'Đ' | 'Ð' => "D",
            'þ' => "th",
            'Þ' => "TH",
            _ => "",
        })
        .zip(value.chars())
        .map(|(folded, c)| if folded.is_empty() { c.to_string() } else { folded.to_string() })
        .collect();
    let decomposed: String = turkish.nfd().collect();
    let bare = MARKS.replace_all(&decomposed, "");
    let lowered = bare.to_lowercase();
    BETWEEN.replace_all(&lowered, " ").trim().to_string()
}

/// What of [entries] is called something [query] finds (searchNamed): artists and folders are
/// looked for by their names and nothing else. A path's slashes fold to spaces on both sides,
/// so `nirvana/never` finds `Nirvana/Nevermind`.
pub fn search_named<'a, T>(entries: &'a [T], query: &str, name_of: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let needle = fold_for_match(query);
    entries.iter().filter(|entry| needle.is_empty() || fold_for_match(name_of(entry)).contains(&needle)).collect()
}

/// Whether [c] is space as JavaScript's `trim` and `\s` take it: Unicode's spaces and line
/// breaks, and the byte-order mark a file from Windows starts with.
pub fn is_js_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// [text] trimmed as JavaScript trims (`trim`): see [is_js_space].
pub fn trim_js(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// How long JavaScript says [text] is: its UTF-16 code units, which the phone's rules count in.
pub fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JavaScript's Math.round: halves up, towards the larger, where Rust's go away from nought.
pub fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1. } else { floor }
}

/// Words that mark a different recording of the same song (VARIANT_MARKERS): a candidate
/// carrying one the query does not is the wrong take.
pub const VARIANT_MARKERS: &[&str] =
    &["instrumental", "karaoke", "live", "demo", "reprise", "sped", "nightcore", "remix", "extended", "edit"];

/// Words that say nothing about which recording this is (NOISE).
const NOISE: &[&str] = &[
    "the", "a", "an", "and", "of", "feat", "ft", "featuring", "with", "from", "motion", "picture", "theme", "song",
    "songs", "music", "soundtrack", "ost", "audio", "official", "video", "lyrics", "lyric", "hd", "hq", "remastered",
    "version", "original", "mix", "full", "cover", "covered", "acoustic",
];

/// Scripts written without spaces between words (UNSPACED_SCRIPT).
static UNSPACED_SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Hangul}\p{Thai}]").expect("unspaced scripts"));

/// Below this much of the query's characters, two strings sharing a few are no evidence.
const MIN_CHARACTER_AGREEMENT: f64 = 0.5;

/// The meaningful words of a title or artist, each once (tokens).
pub fn tokens(value: &str) -> Vec<String> {
    let mut seen = Vec::<String>::new();
    for word in fold_for_match(value).split(' ') {
        if !seen.iter().any(|w| w == word) {
            seen.push(word.to_string());
        }
    }
    seen.retain(|word| js_length(word) > 1 && !NOISE.contains(&word.as_str()));
    seen
}

/// The string's characters, spaces taken out, as overlapping pairs (bigrams).
fn bigrams(value: &str) -> Vec<String> {
    let characters: Vec<char> = fold_for_match(value).chars().filter(|&c| c != ' ').collect();
    characters.windows(2).map(|pair| pair.iter().collect()).collect()
}

/// Agreement between two strings counted in pairs of characters (characterAgreement).
fn character_agreement(query: &str, candidate: &str) -> f64 {
    let wanted = bigrams(query);
    let mut have = bigrams(candidate);
    have.sort();
    have.dedup();
    if wanted.is_empty() || have.is_empty() {
        return 0.;
    }
    let shared = wanted.iter().filter(|pair| have.binary_search(pair).is_ok()).count();
    (2 * shared) as f64 / (wanted.len() + have.len()) as f64
}

/// What a catalogue entry is called, by whom and on what record, as [match_score] reads it.
pub struct Candidate<'a> {
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
}

/// How well a catalogue entry answers [query], from 0 to 1 (matchScore): two words of the
/// query found in it, one of them long, the title mostly the query's, no other take of the
/// song than asked for, and the title saying something the artist did not; for writing with
/// no spaces between its words, its pairs of characters instead.
pub fn match_score(query: &str, candidate: &Candidate) -> f64 {
    let wanted = tokens(query);
    if wanted.len() < 2 {
        if !UNSPACED_SCRIPT.is_match(query) {
            return 0.;
        }
        let agreement = character_agreement(query, candidate.title);
        return if agreement >= MIN_CHARACTER_AGREEMENT { agreement } else { 0. };
    }
    let all = [Some(candidate.title), candidate.artist, candidate.album]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let haystack = tokens(&all);
    let hits: Vec<&String> = wanted.iter().filter(|word| haystack.contains(word)).collect();
    if hits.len() < 2 || !hits.iter().any(|word| js_length(word) >= 4) {
        return 0.;
    }
    let title_tokens = tokens(candidate.title);
    if title_tokens.is_empty() {
        return 0.;
    }
    let wants_variant = wanted.iter().any(|word| VARIANT_MARKERS.contains(&word.as_str()));
    let is_variant = title_tokens.iter().any(|word| VARIANT_MARKERS.contains(&word.as_str()));
    if is_variant && !wants_variant {
        return 0.;
    }
    let title_hits: Vec<&String> = title_tokens.iter().filter(|word| wanted.contains(word)).collect();
    if (title_hits.len() as f64) / (title_tokens.len() as f64) < 0.5 {
        return 0.;
    }
    let credited = tokens(candidate.artist.unwrap_or_default());
    if title_hits.is_empty() || (title_hits.len() == 1 && credited.contains(title_hits[0])) {
        return 0.;
    }
    hits.len() as f64 / wanted.len() as f64
}

/// The title as the song is called, without its artist in front where a tagger left
/// `Artist - Title` in it (bareTitle): every ` - ` tried, as the artist's own name may hold one.
pub fn bare_title(title: &str, artist: Option<&str>) -> String {
    let Some(artist) = artist.filter(|a| !a.is_empty()) else { return title.to_string() };
    let artist = fold_for_match(artist);
    for (at, _) in title.match_indices(" - ") {
        if fold_for_match(&title[..at]) != artist {
            continue;
        }
        let rest = trim_js(&title[at + 3..]);
        return if rest.is_empty() { title.to_string() } else { rest.to_string() };
    }
    title.to_string()
}

/// What an uploader writes after a song's name to say what kind of upload it is (UPLOAD_WORDS):
/// none of it the song's name, none of it saying the recording is another (`live`, `remix`).
const UPLOAD_WORDS: &[&str] = &[
    "official", "audio", "video", "music", "lyric", "lyrics", "with", "visualizer", "visualiser", "hd", "hq", "4k", "mv",
    "remaster", "remastered", "version", "album", "full", "explicit", "clean",
];

/// Whether [text] is nothing but such words, and years: `Official Audio`, `2011 Remaster`.
fn is_upload_note(text: &str) -> bool {
    let folded = fold_for_match(text);
    let words: Vec<&str> = folded.split(' ').filter(|word| !word.is_empty()).collect();
    words.iter().any(|word| UPLOAD_WORDS.contains(word))
        && words.iter().all(|word| UPLOAD_WORDS.contains(word) || word.chars().all(|c| c.is_ascii_digit()))
}

static IN_BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[(\[]([^)\]]*)[)\]]").expect("a bracket"));
static AFTER_A_DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*\S)\s+[-|–—]\s+([^-|–—]+)$").expect("a dash"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").expect("spaces"));

/// A title without the notes about the upload (withoutUploadNotes): `Numb (Official Video)`,
/// `Numb [HD]` and `Numb - Official Audio` are all `Numb`; a bracket goes only when every word
/// in it is such a note.
pub fn without_upload_notes(title: &str) -> String {
    let mut bare = IN_BRACKETS
        .replace_all(title, |caught: &regex::Captures| if is_upload_note(&caught[1]) { String::new() } else { caught[0].to_string() })
        .into_owned();
    // The same said after a dash or a bar, as often as it is said.
    while let Some(tail) = AFTER_A_DASH.captures(&bare) {
        if !is_upload_note(&tail[2]) {
            break;
        }
        bare = tail[1].to_string();
    }
    let bare = trim_js(&SPACES.replace_all(&bare, " ")).to_string();
    // A title that was nothing but a note is still a title.
    if bare.is_empty() { title.to_string() } else { bare }
}

/// The song's name as it would be said (plainTitle): without the artist in front of it and
/// without the notes about how this copy was issued.
pub fn plain_title(title: &str, artist: Option<&str>) -> String {
    let plain = without_upload_notes(&bare_title(title, artist));
    let plain = trim_js(&plain);
    if plain.is_empty() { title.to_string() } else { plain.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own folds of text that tries the rule (data/fold.json, from
    /// scripts/export-phone.mjs): Turkish, whole letters, marks, other scripts, ligatures,
    /// punctuation and spaces.
    /// The phone's own scores of catalogue entries against queries (data/lyrics.json).
    #[test]
    fn scores_matches_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../data/lyrics.json")).unwrap();
        for case in data["matches"].as_array().unwrap() {
            let query = case["query"].as_str().unwrap();
            let entry = &case["candidate"];
            let candidate = Candidate {
                title: entry["title"].as_str().unwrap(),
                artist: entry["artist"].as_str(),
                album: entry["album"].as_str(),
            };
            let phone = case["score"].as_f64().unwrap();
            assert_eq!(match_score(query, &candidate), phone, "{query:?} against {entry}");
        }
    }

    #[test]
    fn folds_as_the_phone_does() {
        let pairs: Vec<(String, String)> = serde_json::from_str(include_str!("../data/fold.json")).unwrap();
        for (text, phone) in pairs {
            assert_eq!(fold_for_match(&text), phone, "{text:?}");
        }
    }
}
