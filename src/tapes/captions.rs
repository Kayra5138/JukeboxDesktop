//! What is said in a tape, as its captions have it, shown where a song's words are (the phone's
//! tapes/extras.ts, tapes/transcript.ts and TapeTranscripts.kt). A tape fetched from YouTube has
//! its video's captions: the video's own in the language spoken, else the ones YouTube made from
//! the sound (`address_in`), their timed text read into lines (`lines_of`). Kept as `[{s, t}]`, a
//! file for each tape by its id beside the database (`transcripts/`, as the phone keeps them in
//! its files), found or not: YouTube is asked once. Only while they are shown, as on the phone.
//! A podcast's transcript from its feed is the phone's other source; the desktop reads no feeds.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::lyrics::Lyrics;
use crate::places;
use crate::text::trim_js;

/// A line said: where it begins, in milliseconds, and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at_ms: i64,
    pub text: String,
}

/// Where a tape's captions can be read from, once it has come on (useTapeVideo): the video it
/// was fetched from, or a transcript kept already.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Video(String),
    Kept,
}

/// The file [track]'s lines are kept in: its id with anything but letters, digits, `_` and `-`
/// made `_` (TapeTranscripts.fileOf).
fn file_of(track: &str) -> PathBuf {
    let name: String = track.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    places::transcripts().join(format!("{name}.json"))
}

/// [track]'s lines, none kept for a tape found to have none, or nothing where it has not been
/// looked for (TapeTranscripts.get).
pub fn kept(track: &str) -> Option<Vec<Line>> {
    let written: Value = serde_json::from_str(&std::fs::read_to_string(file_of(track)).ok()?).ok()?;
    Some(
        written
            .as_array()?
            .iter()
            .map(|line| Line { at_ms: line["s"].as_i64().unwrap_or(0), text: line["t"].as_str().unwrap_or("").to_string() })
            .collect(),
    )
}

/// Whether [track] has lines kept, without reading them: one found to have none is `[]`
/// (TapeTranscripts.kept).
fn has_kept(track: &str) -> bool {
    std::fs::metadata(file_of(track)).is_ok_and(|meta| meta.len() > "[]".len() as u64)
}

fn put(track: &str, lines: &[Line]) {
    let written = Value::Array(lines.iter().map(|line| json!({"s": line.at_ms, "t": line.text})).collect());
    if let Err(error) = places::write_whole(&file_of(track), &written.to_string()) {
        eprintln!("the captions of {track} could not be kept: {error}");
    }
}

/// The video YouTube's [track] was fetched from: the last download of it that finished, not one
/// fetched from a file's own address (videoOf).
fn video_of(track: &str) -> Option<String> {
    crate::youtube::store::jobs()
        .iter()
        .filter(|job| job["trackId"].as_str() == Some(track) && job["status"].as_str() == Some("done"))
        .next_back()
        .filter(|job| job.pointer("/video/direct").and_then(Value::as_bool) != Some(true))
        .and_then(|job| job.pointer("/video/id")?.as_str().map(String::from))
}

/// Where [track]'s captions can be had from, if anywhere (prepareTape's `videos`).
pub fn source_of(track: &str) -> Option<Source> {
    match video_of(track) {
        Some(video) => Some(Source::Video(video)),
        None => has_kept(track).then_some(Source::Kept),
    }
}

/// [track]'s lines, kept or asked of its video once and kept, found or not; none where they could
/// not be had this time (readTranscript, lookUpTapeTranscriptAsync).
pub fn read(track: &str, source: &Source) -> Option<Vec<Line>> {
    if let Some(lines) = kept(track) {
        return Some(lines);
    }
    let Source::Video(video) = source else { return Some(Vec::new()) };
    match crate::youtube::innertube::captions_of(video) {
        Ok(lines) => {
            put(track, &lines);
            Some(lines)
        }
        Err(error) => {
            eprintln!("the captions of {track} could not be read: {error}");
            None
        }
    }
}

/// One of a video's captions as yt-dlp lists it: its form (`ext`) and address.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    pub ext: String,
    pub url: String,
}

/// What yt-dlp's information says of a video's captions, in its order: the language spoken,
/// the video's own captions and those YouTube made, each by language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptionsInfo {
    pub language: Option<String>,
    pub subtitles: Vec<(String, Vec<Format>)>,
    pub automatic_captions: Vec<(String, Vec<Format>)>,
}

/// The captions to read out of a video's information: the video's own in its language, YouTube's
/// made from the sound in it, YouTube's in it, then the video's own in any, then any YouTube made
/// from the sound; the address of their timed text (json3), or none (TapeTranscripts.addressIn).
pub fn address_in(info: &CaptionsInfo) -> Option<String> {
    let in_list = |list: &[(String, Vec<Format>)], key: &str| list.iter().find(|(had, _)| had == key).map(|(_, formats)| formats.clone());
    let own = &info.subtitles;
    let made = &info.automatic_captions;
    let language = info.language.as_deref().filter(|l| !l.trim().is_empty() && *l != "null");
    let mut tried: Vec<Option<Vec<Format>>> = Vec::new();
    if let Some(language) = language {
        tried.push(in_list(own, language));
        tried.push(in_list(made, &format!("{language}-orig")));
        tried.push(in_list(made, language));
    }
    tried.push(own.iter().find(|(key, _)| key != "live_chat").map(|(_, formats)| formats.clone()));
    tried.push(made.iter().find(|(key, _)| key.ends_with("-orig")).map(|(_, formats)| formats.clone()));
    tried
        .into_iter()
        .flatten()
        .flatten()
        .find(|format| format.ext == "json3" && format.url.starts_with("https://"))
        .map(|format| format.url)
}

/// YouTube's timed text as lines: each event's pieces joined, line breaks made spaces, runs of
/// space one, the empty ones and a line the same as the one before left out (TapeTranscripts.linesOf).
pub fn lines_of(json: &Value) -> Vec<Line> {
    let Some(events) = json.get("events").and_then(Value::as_array) else { return Vec::new() };
    let mut lines = Vec::new();
    let mut last = String::new();
    for event in events {
        let Some(segs) = event.get("segs").and_then(Value::as_array) else { continue };
        let joined: String = segs.iter().filter_map(|seg| seg.get("utf8").and_then(Value::as_str)).collect();
        let text = java_spaced(&joined.replace('\n', " "));
        if text.is_empty() || text == last {
            continue;
        }
        last = text.clone();
        lines.push(Line { at_ms: event.get("tStartMs").and_then(Value::as_i64).unwrap_or(0), text });
    }
    lines
}

/// Runs of Java's white space (`\\s`: space, tab, line ends, form feed) as one space, the ends
/// trimmed as Kotlin trims (any white space, a no-break space too).
fn java_spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars() {
        let space = matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r');
        if space {
            if !in_run {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        in_run = space;
    }
    out.trim_matches(|c: char| c.is_whitespace() || c == '\u{A0}' || c == '\u{2007}' || c == '\u{202F}').to_string()
}

/// [seconds] as an LRC stamp, minutes running past sixty for a long talk (stampOf).
pub fn stamp_of(seconds: f64) -> String {
    let hundredths = (seconds * 100.).round().max(0.) as i64;
    let minutes = hundredths / 6000;
    let rest = hundredths % 6000;
    format!("[{minutes:02}:{:02}.{:02}]", rest / 100, rest % 100)
}

/// [lines] as timed words and plain, without the empty ones; none for none (asLyrics).
pub fn as_lyrics(lines: &[(f64, String)]) -> Option<Lyrics> {
    let kept: Vec<&(f64, String)> = lines.iter().filter(|(_, text)| !trim_js(text).is_empty()).collect();
    if kept.is_empty() {
        return None;
    }
    Some(Lyrics {
        synced: Some(kept.iter().map(|(at, text)| format!("{}{}", stamp_of(*at), trim_js(text))).collect::<Vec<_>>().join("\n")),
        plain: Some(kept.iter().map(|(_, text)| trim_js(text)).collect::<Vec<_>>().join("\n")),
    })
}

/// A tape's lines as the words the player follows (the player's transcriptState).
pub fn words_of(lines: &[Line]) -> Option<Lyrics> {
    as_lyrics(&lines.iter().map(|line| (line.at_ms as f64 / 1000., line.text.clone())).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Phone {
        stamps: Vec<(f64, String)>,
        captions: Vec<Captions>,
    }

    #[derive(serde::Deserialize)]
    struct Captions {
        lines: Vec<CaptionLine>,
        lyrics: Option<Value>,
    }

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CaptionLine {
        start_sec: f64,
        text: String,
    }

    fn phone() -> Phone {
        serde_json::from_str(include_str!("../../data/translate-tests.json")).unwrap()
    }

    #[test]
    fn stamps_are_the_phones() {
        for (seconds, stamp) in phone().stamps {
            assert_eq!(stamp_of(seconds), stamp, "{seconds}");
        }
    }

    #[test]
    fn captions_are_the_phones_words() {
        for case in phone().captions {
            let lines: Vec<(f64, String)> = case.lines.into_iter().map(|line| (line.start_sec, line.text)).collect();
            let made = as_lyrics(&lines).map(|lyrics| json!({"synced": lyrics.synced, "plain": lyrics.plain}));
            assert_eq!(made, case.lyrics.filter(|v| !v.is_null()));
        }
    }

    // The phone's choice of captions (TapeTranscripts.addressIn), over a made-up video's
    // information as yt-dlp gives it.
    fn formats(name: &str) -> Vec<Format> {
        vec![
            Format { ext: "vtt".into(), url: format!("https://x/{name}.vtt") },
            Format { ext: "json3".into(), url: format!("https://x/{name}.json3") },
        ]
    }

    fn info(language: Option<&str>, own: &[&str], made: &[&str]) -> CaptionsInfo {
        let list = |names: &[&str], prefix: &str| {
            names.iter().map(|name| (name.to_string(), formats(&format!("{prefix}-{name}")))).collect()
        };
        CaptionsInfo { language: language.map(String::from), subtitles: list(own, "own"), automatic_captions: list(made, "made") }
    }

    #[test]
    fn the_videos_own_captions_in_its_language_come_first() {
        let info = info(Some("tr"), &["en", "tr"], &["tr-orig", "de"]);
        assert_eq!(address_in(&info).as_deref(), Some("https://x/own-tr.json3"));
    }

    #[test]
    fn then_those_made_from_the_sound_in_it() {
        let info = info(Some("tr"), &["en"], &["de", "tr-orig"]);
        assert_eq!(address_in(&info).as_deref(), Some("https://x/made-tr-orig.json3"));
    }

    #[test]
    fn without_a_language_the_videos_own_in_any_then_the_original_made() {
        assert_eq!(address_in(&info(None, &["live_chat", "en"], &[])).as_deref(), Some("https://x/own-en.json3"));
        assert_eq!(address_in(&info(Some("null"), &[], &["de", "en-orig"])).as_deref(), Some("https://x/made-en-orig.json3"));
        assert_eq!(address_in(&info(None, &[], &["de"])), None);
        let plain = CaptionsInfo {
            subtitles: vec![("en".into(), vec![Format { ext: "json3".into(), url: "http://x/plain".into() }])],
            ..CaptionsInfo::default()
        };
        assert_eq!(address_in(&plain), None, "only over https");
    }

    #[test]
    fn timed_text_reads_as_lines() {
        let timed = json!({"events": [
            {"tStartMs": 0, "dDurationMs": 10},
            {"tStartMs": 1200, "segs": [{"utf8": "Merhaba"}, {"utf8": " dünya\n"}, {"utf8": "nasılsın"}]},
            {"tStartMs": 1500, "segs": [{"utf8": "\n"}]},
            {"tStartMs": 2000, "segs": [{"utf8": "Merhaba dünya nasılsın"}]},
            {"tStartMs": 3500, "segs": [{"utf8": "  İyiyim,   sağ\u{a0}ol "}]},
        ]});
        assert_eq!(
            lines_of(&timed),
            vec![
                Line { at_ms: 1200, text: "Merhaba dünya nasılsın".into() },
                Line { at_ms: 3500, text: "İyiyim, sağ\u{a0}ol".into() },
            ]
        );
    }
}
