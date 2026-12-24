//! Lyrics from the computer itself: the words a song's file carries and a `.lrc` kept beside it.
//! The phone's local.ts, rule for rule: everything here is deciding, nothing read or written.
//!
//! The order a song's words are taken in, the first that answers:
//!   1. words somebody chose or typed, which nothing replaces;
//!   2. words in the file itself, the one thing certain to be about this recording;
//!   3. a `.lrc` beside it, which only shares its name;
//!   4. LRCLIB.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use super::lrc::parse_lrc;
use crate::text::trim_js;

/// Words for a song, timed (LRC) or plain or both, as LRCLIB answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub plain: Option<String>,
    pub synced: Option<String>,
}

/// Where stored words came from (LyricsSource): LRCLIB, somebody's choice, the song's file,
/// or a `.lrc` beside it, as the shared database's `source` column says them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Lookup,
    Manual,
    File,
    Lrc,
}

impl Source {
    /// The source a stored row names, anything unknown being a lookup's (sourceOf).
    pub fn of(stored: Option<&str>) -> Source {
        match stored {
            Some("manual") => Source::Manual,
            Some("file") => Source::File,
            Some("lrc") => Source::Lrc,
            _ => Source::Lookup,
        }
    }

    /// As the column keeps it; a lookup's is no source at all, as the phone writes it.
    pub fn column(self) -> Option<&'static str> {
        match self {
            Source::Lookup => None,
            Source::Manual => Some("manual"),
            Source::File => Some("file"),
            Source::Lrc => Some("lrc"),
        }
    }
}

/// Words found on the computer, and where (LocalLyrics: only the file or a `.lrc`).
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub lyrics: Lyrics,
    pub source: Source,
}

/// Each line on a line of its own, every system's line breaks made one (cleanText).
pub fn clean_text(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches([' ', '\t'])).collect();
    let joined = lines.join("\n");
    let joined = joined.trim_start_matches('\n');
    joined.trim_end_matches(crate::text::is_js_space).to_string()
}

/// `[ar:Somebody]`, `[offset:+250]`, `[#comment]`: about the file, not the song (HEADER).
static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[[A-Za-z#][^\]]*\]$").expect("a header"));
/// A run of times at the start of a line (STAMPED).
static STAMPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\[[0-9]{1,3}:[0-9]{1,2}(?:[.:][0-9]{1,3})?\])+").expect("a timed line"));
/// Word-by-word timings inside a line, `<00:12.34>`, which the player does not follow (WORD_STAMP).
static WORD_STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[0-9]{1,3}:[0-9]{1,2}(?:[.:][0-9]{1,3})?>").expect("a word's time"));
/// LRC's own shift (`[offset:+500]`), on any line, in any case.
static OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\[offset:\s*([+-]?[0-9]+)\s*\]$").expect("an offset"));

/// Whether a file's words are timed LRC rather than a plain text with a bracket in it
/// (isTimedText): at least half the lines with words in them start with a time, the headers
/// counting neither way.
pub fn is_timed_text(text: &str) -> bool {
    if parse_lrc(text).is_empty() {
        return false;
    }
    let (mut timed, mut other) = (0, 0);
    for raw in text.split('\n') {
        let line = trim_js(raw);
        if line.is_empty() || HEADER.is_match(line) {
            continue;
        }
        if STAMPED.is_match(line) {
            timed += 1;
        } else {
            other += 1;
        }
    }
    timed > 0 && timed >= other
}

/// How far an LRC file asks its times to be moved, in the app's terms (lrcOffsetMs):
/// milliseconds, later being positive, where LRC's own count the other way.
pub fn lrc_offset_ms(text: &str) -> i64 {
    OFFSET
        .captures(text)
        .and_then(|found| found[1].trim_start_matches('+').parse::<i64>().ok())
        .map_or(0, |shift| -shift)
}

/// Lyrics from one text, timed or plain as it says itself; none for nothing but space (asLyrics).
pub fn as_lyrics(raw: &str) -> Option<Lyrics> {
    let text = clean_text(raw);
    if text.is_empty() {
        return None;
    }
    if is_timed_text(&text) {
        return Some(Lyrics { synced: Some(WORD_STAMP.replace_all(&text, "").into_owned()), plain: None });
    }
    Some(Lyrics { synced: None, plain: Some(text) })
}

/// A time as LRC writes it, to the hundredth (stamp).
fn stamp(ms: f64) -> String {
    let centis = js_round(ms / 10.) as i64;
    format!("[{:02}:{:02}.{:02}]", centis / 6000, (centis % 6000) / 100, centis % 100)
}

/// JavaScript's Math.round: halves up, towards the larger.
pub fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1. } else { floor }
}

/// One entry of an ID3 SYLT frame: when, in milliseconds, and its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    pub ms: f64,
    pub text: String,
}

fn starts_with_break(text: &str) -> bool {
    text.starts_with(['\r', '\n'])
}

/// An ID3 SYLT frame as LRC (fromSylt): a line to an entry, or, where a karaoke tagger wrote a
/// syllable to an entry and began each line with a line break, the syllables joined into lines.
pub fn from_sylt(entries: &[Timed]) -> Option<String> {
    static BREAKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\r\n]+").expect("line breaks"));
    let syllables = entries.iter().any(|entry| starts_with_break(&entry.text));
    let mut lines: Vec<Timed> = Vec::new();
    for entry in entries {
        if !entry.ms.is_finite() || entry.ms < 0. {
            continue;
        }
        if !syllables {
            lines.push(Timed { ms: entry.ms, text: trim_js(&BREAKS.replace_all(&entry.text, " ")).to_string() });
        } else if starts_with_break(&entry.text) || lines.is_empty() {
            lines.push(Timed { ms: entry.ms, text: entry.text.trim_start_matches(['\r', '\n']).to_string() });
        } else if let Some(last) = lines.last_mut() {
            last.text.push_str(&entry.text);
        }
    }
    if !lines.iter().any(|line| !trim_js(&line.text).is_empty()) {
        return None;
    }
    lines.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    let written: Vec<String> = lines
        .iter()
        .map(|line| format!("{}{}", stamp(line.ms), trim_js(&BREAKS.replace_all(&line.text, " "))))
        .collect();
    Some(written.join("\n"))
}

/// What the file's tags said, as the phone's native reader reports it: `text` for a field of
/// words, `sylt` for each entry of a timed ID3 frame as its milliseconds, a tab and its text.
pub type Report = Vec<(String, String)>;

/// The words in a file from what its tags said (embeddedLyrics): timed words before plain ones
/// wherever they are, the SYLT frame before a field of LRC, plain words kept beside timed ones.
pub fn embedded_lyrics(said: Option<&Report>) -> Option<Lyrics> {
    let said = said?;
    let mut entries = Vec::new();
    let mut synced = None;
    let mut plain = None;
    for (name, value) in said {
        if name == "sylt" {
            if let Some(tab) = value.find('\t').filter(|&tab| tab > 0) {
                entries.push(Timed { ms: js_number(&value[..tab]), text: value[tab + 1..].to_string() });
            }
        } else if name == "text"
            && let Some(found) = as_lyrics(value)
        {
            if found.synced.is_some() && synced.is_none() {
                synced = found.synced;
            }
            if found.plain.is_some() && plain.is_none() {
                plain = found.plain;
            }
        }
    }
    let synced = if entries.is_empty() { None } else { from_sylt(&entries) }.or(synced);
    if synced.is_none() && plain.is_none() {
        return None;
    }
    Some(Lyrics { synced, plain })
}

/// A number as JavaScript's Number reads the digits the native side writes; not a number for
/// anything else.
fn js_number(text: &str) -> f64 {
    let text = trim_js(text);
    if text.is_empty() {
        return 0.;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// A file beside a song: its name and how big it is.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderFile {
    pub name: String,
    pub size: Option<u64>,
}

/// Which file beside a song holds its words (siblingFor): `Song.lrc`, or `Song.mp3.lrc` as some
/// tools write it, case forgiven but an exact match preferred; a `.txt` of the same name only
/// where there is no `.lrc`.
pub fn sibling_for<'a>(song: &str, files: &'a [FolderFile]) -> Option<&'a FolderFile> {
    let stem = match song.rfind('.') {
        Some(dot) if dot > 0 => &song[..dot],
        _ => song,
    };
    let fold = |text: &str| text.nfc().collect::<String>().to_lowercase();
    let stems: [String; 2] = [stem.nfc().collect(), song.nfc().collect()];
    let mut best: Option<(&FolderFile, usize)> = None;
    for file in files {
        let Some(at) = file.name.rfind('.').filter(|&at| at > 0) else { continue };
        let extension = file.name[at + 1..].to_lowercase();
        if extension != "lrc" && extension != "txt" {
            continue;
        }
        let base: String = file.name[..at].nfc().collect();
        let Some(mut rank) = stems.iter().enumerate().find_map(|(which, wanted)| {
            if base == *wanted {
                Some(which * 2)
            } else if fold(&base) == fold(wanted) {
                Some(which * 2 + 1)
            } else {
                None
            }
        }) else {
            continue;
        };
        // Every .lrc ranks ahead of every .txt.
        if extension == "txt" {
            rank += 10;
        }
        if best.is_none_or(|(_, held)| rank < held) {
            best = Some((file, rank));
        }
    }
    best.map(|(file, _)| file)
}

/// Whether two sets of words are the same words (sameWords).
pub fn same_words(a: &Lyrics, b: &Lyrics) -> bool {
    a.synced == b.synced && a.plain == b.plain
}

/// What is stored for a song, as far as choosing between sources needs to know (Kept).
pub struct Kept<'a> {
    pub lyrics: &'a Lyrics,
    pub source: Source,
}

/// What to do with what is stored, now that the computer has been looked at (Settled).
#[derive(Clone, Debug, PartialEq)]
pub enum Settled {
    /// What is stored stands.
    Keep,
    /// Words were found here and are not what is stored: they take its place.
    Write(Found),
    /// What is stored came from here and is here no more: it goes, and LRCLIB may be asked.
    Forget,
    /// Nothing stored and nothing here: over to LRCLIB.
    Ask,
}

/// The phone's settle: words somebody chose are never replaced.
pub fn settle(kept: Option<Kept>, found: Option<Found>) -> Settled {
    if kept.as_ref().is_some_and(|k| k.source == Source::Manual) {
        return Settled::Keep;
    }
    if let Some(found) = found {
        if let Some(kept) = &kept
            && kept.source == found.source
            && same_words(kept.lyrics, &found.lyrics)
        {
            return Settled::Keep;
        }
        return Settled::Write(found);
    }
    match kept {
        None => Settled::Ask,
        Some(kept) if matches!(kept.source, Source::File | Source::Lrc) => Settled::Forget,
        Some(_) => Settled::Keep,
    }
}

/// A folder named for `.lrc` files (LyricsFolder): the system's address for it, and its name.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Folder {
    pub uri: String,
    pub label: String,
}

/// The folders as the setting `lyrics:folders` keeps them, a JSON list (readFolders); anything
/// else is no folders.
pub fn read_folders(raw: Option<&str>) -> Vec<Folder> {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else { return Vec::new() };
    let Ok(serde_json::Value::Array(entries)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let mut folders: Vec<Folder> = Vec::new();
    for entry in entries {
        let Some(uri) = entry.get("uri").and_then(|u| u.as_str()).filter(|u| !u.is_empty()) else { continue };
        if folders.iter().any(|f| f.uri == uri) {
            continue;
        }
        let label = entry.get("label").and_then(|l| l.as_str()).filter(|l| !l.is_empty()).unwrap_or(uri);
        folders.push(Folder { uri: uri.to_string(), label: label.to_string() });
    }
    folders
}

/// The folders as the setting keeps them (writeFolders): a JSON list of each one's address and
/// name, in that order.
pub fn write_folders(folders: &[Folder]) -> String {
    serde_json::to_string(folders).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/lyrics.json")).unwrap()
    }

    fn lyrics_of(value: &Value) -> Option<Lyrics> {
        value.as_object().map(|_| Lyrics {
            plain: value["plain"].as_str().map(String::from),
            synced: value["synced"].as_str().map(String::from),
        })
    }

    fn source_of(value: &Value) -> Source {
        Source::of(Some(value.as_str().unwrap()))
    }

    #[test]
    fn reads_texts_as_the_phone_does() {
        for case in data()["texts"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let clean = clean_text(text);
            assert_eq!(clean, case["clean"].as_str().unwrap(), "{text:?}");
            assert_eq!(is_timed_text(&clean), case["timed"].as_bool().unwrap(), "{text:?}");
            assert_eq!(lrc_offset_ms(text), case["offset"].as_i64().unwrap(), "{text:?}");
            assert_eq!(as_lyrics(text), lyrics_of(&case["lyrics"]), "{text:?}");
        }
    }

    #[test]
    fn joins_timed_frames_as_the_phone_does() {
        for case in data()["sylt"].as_array().unwrap() {
            let entries: Vec<Timed> = case["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| Timed { ms: e["ms"].as_f64().unwrap(), text: e["text"].as_str().unwrap().into() })
                .collect();
            assert_eq!(from_sylt(&entries).as_deref(), case["lrc"].as_str(), "{entries:?}");
        }
    }

    #[test]
    fn reads_what_the_tags_said_as_the_phone_does() {
        for case in data()["embedded"].as_array().unwrap() {
            let said: Option<Report> = case["said"].as_array().map(|said| {
                said.chunks_exact(2)
                    .map(|pair| (pair[0].as_str().unwrap().to_string(), pair[1].as_str().unwrap().to_string()))
                    .collect()
            });
            assert_eq!(embedded_lyrics(said.as_ref()), lyrics_of(&case["lyrics"]), "{said:?}");
        }
    }

    #[test]
    fn finds_the_file_beside_as_the_phone_does() {
        for case in data()["siblings"].as_array().unwrap() {
            let song = case["song"].as_str().unwrap();
            let files: Vec<FolderFile> = case["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|name| FolderFile { name: name.as_str().unwrap().into(), size: Some(10) })
                .collect();
            let chosen = sibling_for(song, &files).map(|file| file.name.as_str());
            assert_eq!(chosen, case["chosen"].as_str(), "{song:?} among {files:?}");
        }
    }

    #[test]
    fn settles_as_the_phone_does() {
        for case in data()["settled"].as_array().unwrap() {
            let kept_lyrics = lyrics_of(&case["kept"]["lyrics"]);
            let kept = kept_lyrics.as_ref().map(|lyrics| Kept { lyrics, source: source_of(&case["kept"]["source"]) });
            let found = lyrics_of(&case["found"]["lyrics"])
                .map(|lyrics| Found { lyrics, source: source_of(&case["found"]["source"]) });
            let phone = match case["settled"]["kind"].as_str().unwrap() {
                "keep" => Settled::Keep,
                "forget" => Settled::Forget,
                "ask" => Settled::Ask,
                _ => Settled::Write(found.clone().unwrap()),
            };
            assert_eq!(settle(kept, found), phone, "{case}");
        }
    }

    #[test]
    fn reads_the_folders_setting_as_the_phone_does() {
        for case in data()["folders"].as_array().unwrap() {
            let raw = case["raw"].as_str();
            let phone: Vec<Folder> = case["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| Folder { uri: f["uri"].as_str().unwrap().into(), label: f["label"].as_str().unwrap().into() })
                .collect();
            assert_eq!(read_folders(raw), phone, "{raw:?}");
            assert_eq!(write_folders(&phone), case["written"].as_str().unwrap(), "{raw:?}");
        }
    }
}
