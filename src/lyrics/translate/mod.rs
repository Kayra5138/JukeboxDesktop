//! The words of a song put into the language chosen, under each line, as the phone's player has
//! them (translate.ts, useTranslation.ts, useTarget.ts, PlayerSheet's button in the corner of the
//! words). Off until the button is pressed, each run, since the first translation into a language
//! fetches a model. Each part of a song is asked about in the language it is in (segments.rs);
//! romanised Japanese, which no model reads, is translated from the same song as it was written,
//! found on LRCLIB and laid line against line (partners.rs). A translation made is kept in the
//! shared database (store.rs) and never asked for twice. The language is the phone's setting,
//! `lyrics:target`, chosen on the Language page.
//!
//! The pure parts are the phone's files, held to its answers (data/translate-tests.json); the
//! translating is engine.rs.

pub mod engine;
pub mod franc;
pub mod languages;
pub mod partners;
pub mod segments;
pub mod store;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Mutex;

use rusqlite::Connection;

use engine::Translator;
use languages::{romaji, same_language};
use segments::{is_written_japanese, segments_of};

/// The setting that names the language lyrics are put into (SETTINGS.lyricsTarget).
pub const TARGET_KEY: &str = "lyrics:target";

/// What came of translating (TranslationOutcome). The phone's `unavailable`, for a build with no
/// translator in it, has no counterpart: the engine is part of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Translated { lines: Vec<String>, source: Option<String> },
    /// Already in the language asked for: nothing to do.
    SameLanguage,
    /// No model reads what this is written in.
    Unsupported { language: Option<String> },
    /// A translation the wrong length is [misaligned]; anything else went wrong in the fetching
    /// or the translating.
    Failed { misaligned: bool },
}

/// Puts [lines] through the models part by part, one line back for every line given, nothing
/// against the lines that needed nothing (throughModels). Nothing is kept or looked up here.
fn through_models(lines: &[String], target: &str, translator: &dyn Translator) -> Result<Outcome, String> {
    let known: Vec<segments::Segment> = segments_of(lines).into_iter().filter(|segment| segment.language.is_some()).collect();
    if known.is_empty() {
        return Ok(Outcome::Unsupported { language: None });
    }
    let foreign: Vec<&segments::Segment> =
        known.iter().filter(|segment| !same_language(segment.language.as_deref().unwrap_or(""), target)).collect();
    if foreign.is_empty() {
        return Ok(Outcome::SameLanguage);
    }
    let readable: Vec<&&segments::Segment> = foreign
        .iter()
        .filter(|segment| {
            let language = segment.language.as_deref().unwrap_or("");
            // Romanised Japanese is recognised so as not to be mistaken for a language with a
            // model; it has none of its own.
            language != romaji() && translator.pair_supported(language, target)
        })
        .collect();
    if readable.is_empty() {
        return Ok(Outcome::Unsupported { language: foreign[0].language.clone() });
    }
    let mut translated = vec![String::new(); lines.len()];
    for segment in &readable {
        let asked: Vec<String> = segment.indexes.iter().map(|index| lines[*index].clone()).collect();
        let answered = translator.translate_lines(&asked, segment.language.as_deref().unwrap_or(""), target)?;
        // Usable only line against line: a shorter list would pair the wrong words with the
        // wrong moments rather than fail.
        if answered.len() != segment.indexes.len() {
            return Ok(Outcome::Failed { misaligned: true });
        }
        for (index, line) in segment.indexes.iter().zip(answered) {
            translated[*index] = line;
        }
    }
    let source = readable.iter().map(|segment| segment.language.clone().unwrap_or_default()).collect::<Vec<_>>().join("+");
    Ok(Outcome::Translated { lines: translated, source: Some(source) })
}

/// Songs whose romanised words had no counterpart to be found, this run (noOriginal): a song on
/// repeat with translation on asks once.
pub static NO_ORIGINAL: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The same song as it was written, laid against the romanised lines on screen, or none
/// (originalFor): its entries on LRCLIB at its length, the first in kana that pairs.
pub fn original_for(track: &crate::library::Track, lines: &[String], times: Option<&[f64]>) -> Option<Vec<String>> {
    let mut none = NO_ORIGINAL.lock().unwrap_or_else(|p| p.into_inner());
    if none.get_or_insert_with(HashSet::new).contains(&track.id) {
        return None;
    }
    drop(none);
    let query = super::lrclib::Query {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_sec: Some(track.duration_sec).filter(|d| *d > 0.),
    };
    let versions = super::lrclib::fetch_lyrics_versions(&query, &mut |path| super::lrclib::ask_lrclib(path, &|| false)).ok()?;
    let found = versions.iter().find_map(|version| paired(version, lines, times));
    if found.is_none() {
        NO_ORIGINAL.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(track.id.clone());
    }
    found
}

/// One entry's words against the lines on screen: by time where both are timed, by order else.
pub fn paired(version: &super::Lyrics, lines: &[String], times: Option<&[f64]>) -> Option<Vec<String>> {
    let written = version.synced.as_deref().or(version.plain.as_deref()).unwrap_or("");
    if !is_written_japanese(written) {
        return None;
    }
    if let (Some(times), Some(synced)) = (times, version.synced.as_deref()) {
        return partners::partners_by_time(lines, times, &super::lrc::parse_lrc(synced));
    }
    let theirs: Vec<String> = match version.synced.as_deref() {
        Some(synced) => super::lrc::parse_lrc(synced).into_iter().map(|line| line.text).collect(),
        None => version.plain.as_deref().unwrap_or("").split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line).to_string()).collect(),
    };
    partners::partners_by_order(lines, &theirs)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Translates [lines] into [target], one line for every line given (translateLines): a kept
/// translation as it is; else through the models, romanised Japanese through the song as it was
/// written ([original]); what comes out kept.
pub fn translate_lines(
    shared: &Connection,
    track: &str,
    lines: &[String],
    target: &str,
    translator: &dyn Translator,
    original: &dyn Fn() -> Option<Vec<String>>,
) -> Outcome {
    if let Some(kept) = store::read(shared, track, target, lines.len()) {
        return Outcome::Translated { lines: kept.lines, source: kept.source };
    }
    let outcome = (|| {
        let mut outcome = through_models(lines, target, translator)?;
        // Failing to find the original, or to reach LRCLIB at all, leaves the answer as it was:
        // these words cannot be translated.
        if outcome == (Outcome::Unsupported { language: Some(romaji().to_string()) })
            && let Some(original) = original()
            && let Ok(via) = through_models(&original, target, translator)
            && matches!(via, Outcome::Translated { .. })
        {
            outcome = via;
        }
        Ok::<_, String>(outcome)
    })();
    match outcome {
        Ok(outcome) => {
            if let Outcome::Translated { lines, source } = &outcome {
                let kept = store::Stored { lines: lines.clone(), source: source.clone() };
                if let Err(error) = store::write(shared, track, target, &kept, now_ms()) {
                    eprintln!("the translation of {track} could not be kept: {error}");
                }
            }
            outcome
        }
        // Most often the model's download: no connection, or no room for it. Said in the
        // phone's words for a failure; what went wrong is for whoever reads the log.
        Err(error) => {
            eprintln!("the words of {track} could not be translated: {error}");
            Outcome::Failed { misaligned: false }
        }
    }
}
