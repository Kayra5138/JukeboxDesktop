//! Which lines of a song are in which language (the phone's segments.ts, ported whole): the lines
//! dealt into piles by the writing they are in, each pile asked about as a whole, a small second
//! language left as it was sung, and Japanese in Latin letters told apart, since no model reads it.

use super::languages::{identify_language, romaji};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Script {
    Cjk,
    Hangul,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Thai,
    Indic,
    Latin,
}

/// The scripts the models cover, as the phone writes them out (SCRIPTS), Latin last.
const SCRIPTS: &[(Script, &[(char, char)])] = &[
    // Kana and the ideographs together.
    (
        Script::Cjk,
        &[('\u{3040}', '\u{30FF}'), ('\u{31F0}', '\u{31FF}'), ('\u{3400}', '\u{4DBF}'), ('\u{4E00}', '\u{9FFF}'), ('\u{F900}', '\u{FAFF}'), ('\u{FF66}', '\u{FF9F}')],
    ),
    (Script::Hangul, &[('\u{1100}', '\u{11FF}'), ('\u{3130}', '\u{318F}'), ('\u{AC00}', '\u{D7AF}')]),
    (Script::Cyrillic, &[('\u{0400}', '\u{052F}')]),
    (Script::Greek, &[('\u{0370}', '\u{03FF}'), ('\u{1F00}', '\u{1FFF}')]),
    (Script::Arabic, &[('\u{0600}', '\u{06FF}'), ('\u{0750}', '\u{077F}'), ('\u{FB50}', '\u{FDFF}'), ('\u{FE70}', '\u{FEFF}')]),
    (Script::Hebrew, &[('\u{0590}', '\u{05FF}')]),
    (Script::Thai, &[('\u{0E00}', '\u{0E7F}')]),
    (Script::Indic, &[('\u{0900}', '\u{0D7F}')]),
    (Script::Latin, &[('A', 'Z'), ('a', 'z'), ('\u{00C0}', '\u{024F}'), ('\u{1E00}', '\u{1EFF}')]),
];

/// The writing a line is in, any other outranking Latin however little of it there is, with how
/// many letters it has; none for a line with no letters (measure).
fn measure(line: &str) -> Option<(Script, usize)> {
    let mut best: Option<Script> = None;
    let mut most = 0;
    let mut letters = 0;
    for (script, ranges) in SCRIPTS {
        let count = line.chars().filter(|c| ranges.iter().any(|(from, to)| (from..=to).contains(&c))).count();
        if count == 0 {
            continue;
        }
        letters += count;
        if *script != Script::Latin && count > most {
            best = Some(*script);
            most = count;
        }
        if *script == Script::Latin && best.is_none() {
            best = Some(Script::Latin);
        }
    }
    best.map(|script| (script, letters))
}

/// Under this many letters a second language is left as it was sung (MINOR_LETTERS).
const MINOR_LETTERS: usize = 120;

/// The scripts that name their language near enough without counting (TELLING).
const TELLING: &[Script] = &[Script::Cjk, Script::Hangul, Script::Greek, Script::Hebrew, Script::Thai];

/// The small words Japanese cannot do without (ROMAJI_PARTICLES).
const ROMAJI_PARTICLES: &[&str] = &[
    "wa", "ga", "wo", "ni", "no", "de", "mo", "to", "kara", "made", "yo", "ne", "kimi", "boku", "watashi", "anata", "nai", "desu",
    "koto", "dake", "sono", "kono",
];

/// How much of the words must be built of Japanese syllables (ROMAJI_SHARE).
const ROMAJI_SHARE: f64 = 0.75;

const VOWELS: &[char] = &['a', 'e', 'i', 'o', 'u', 'ā', 'ī', 'ū', 'ē', 'ō'];

/// Where a syllable starting at [at] may end (SYLLABLE): an onset and a vowel, an `n` before no
/// vowel, or a doubled consonant before what may follow one. The phone's is a regular expression
/// with lookaheads; asked here as every way the word can be cut, which is what matching it does.
fn syllable_ends(word: &[char], at: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    let rest = &word[at..];
    let starts = |prefix: &str| {
        let prefix: Vec<char> = prefix.chars().collect();
        rest.len() >= prefix.len() && rest[..prefix.len()] == prefix[..]
    };
    // (onset)? vowel
    let mut onsets = vec![0];
    for two in ["ky", "gy", "sh", "ch", "ny", "hy", "by", "py", "my", "ry", "ts"] {
        if starts(two) {
            onsets.push(2);
        }
    }
    if rest.first().is_some_and(|c| "kgsztdnhbpmyrwfj".contains(*c)) {
        onsets.push(1);
    }
    for onset in onsets {
        if rest.get(onset).is_some_and(|c| VOWELS.contains(c)) {
            ends.push(at + onset + 1);
        }
    }
    // n(?![aeiouy])
    if rest.first() == Some(&'n') && !rest.get(1).is_some_and(|c| "aeiouy".contains(*c)) {
        ends.push(at + 1);
    }
    // (?:kk|ss|tt|pp|tch|ssh|tts)(?=[aeiouyhs])
    for double in ["kk", "ss", "tt", "pp", "tch", "ssh", "tts"] {
        let length = double.chars().count();
        if starts(double) && rest.get(length).is_some_and(|c| "aeiouyhs".contains(*c)) {
            ends.push(at + length);
        }
    }
    ends
}

/// Whether [word] is nothing but Japanese syllables (ROMAJI_WORD, `^(?:SYLLABLE)+$`).
fn romaji_word(word: &str) -> bool {
    let chars: Vec<char> = word.chars().collect();
    if chars.is_empty() {
        return false;
    }
    let mut reached = vec![false; chars.len() + 1];
    reached[0] = true;
    for at in 0..chars.len() {
        if reached[at] {
            for end in syllable_ends(&chars, at) {
                reached[end] = true;
            }
        }
    }
    reached[chars.len()]
}

/// Whether [text] reads as Japanese in Latin letters (looksLikeRomaji).
pub fn looks_like_romaji(text: &str) -> bool {
    let lower = text.to_lowercase();
    // `/[a-zāīūēō']+/gu`
    let fits = |c: char| c.is_ascii_lowercase() || "āīūēō'".contains(c);
    let words: Vec<&str> = lower.split(|c: char| !fits(c)).filter(|word| !word.is_empty()).collect();
    if words.len() < 8 {
        return false;
    }
    let mut fitting = 0;
    let mut particles = std::collections::HashSet::new();
    for word in &words {
        let bare = word.replace('\'', "");
        if romaji_word(&bare) {
            fitting += 1;
        }
        if ROMAJI_PARTICLES.contains(&bare.as_str()) {
            particles.insert(bare);
        }
    }
    fitting as f64 / words.len() as f64 >= ROMAJI_SHARE && particles.len() >= 3
}

/// Whether [text] is Japanese as it is written: some kana (isWrittenJapanese).
pub fn is_written_japanese(text: &str) -> bool {
    text.chars().filter(|c| ('\u{3040}'..='\u{30FF}').contains(c)).count() >= 8
}

/// Lines of one writing, and the language they were found to be in, if any (Segment).
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub language: Option<String>,
    pub indexes: Vec<usize>,
}

/// The lines sorted by what they are written in, the largest pile first; lines with no letters
/// are in none (segmentsOf).
pub fn segments_of(lines: &[String]) -> Vec<Segment> {
    // In the order each writing was first met, as a JavaScript Map keeps it, then by letters.
    let mut piles: Vec<(Script, Vec<usize>, usize)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some((script, letters)) = measure(line) else { continue };
        match piles.iter_mut().find(|(had, _, _)| *had == script) {
            Some((_, indexes, total)) => {
                indexes.push(index);
                *total += letters;
            }
            None => piles.push((script, vec![index], letters)),
        }
    }
    piles.sort_by(|a, b| b.2.cmp(&a.2));
    piles
        .into_iter()
        .enumerate()
        .map(|(place, (script, indexes, letters))| {
            if place > 0 && letters < MINOR_LETTERS && !TELLING.contains(&script) {
                return Segment { language: None, indexes };
            }
            let text = indexes.iter().map(|index| lines[*index].as_str()).collect::<Vec<_>>().join("\n");
            if script == Script::Latin && looks_like_romaji(&text) {
                return Segment { language: Some(romaji().to_string()), indexes };
            }
            Segment { language: identify_language(&text), indexes }
        })
        .collect()
}
