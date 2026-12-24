//! Looking one song up because somebody asked, a part at a time (the phone's metadata/single.ts):
//! who and what it is, from both catalogues at once, Apple's answer told as soon as it is in
//! while MusicBrainz is still asked; and what it is like, its tags, from MusicBrainz first and
//! Apple only where MusicBrainz had none. Nothing here is written: the page shows it, to keep
//! or to correct.

use std::sync::atomic::{AtomicBool, Ordering};

use super::genres::from_itunes_genre;
use super::itunes::Match as AppleMatch;
use super::musicbrainz::Match as BrainzMatch;
use super::store::{TagEdit, TagSource};
use crate::order::canonical_label;
use crate::text::trim_js;
use crate::web::Failure;

/// What a catalogue is called on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    MusicBrainz,
    Apple,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::MusicBrainz => "MusicBrainz",
            Source::Apple => "Apple",
        }
    }
}

/// Who and what a song is, as the two catalogues said it together (FoundGeneral).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FoundGeneral {
    /// Every catalogue that had something, MusicBrainz before Apple.
    pub sources: Vec<Source>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<i64>,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub artwork_url: Option<String>,
    /// What MusicBrainz learned about the credit: one artist or several.
    pub credit: Option<(String, bool)>,
    /// The record MusicBrainz heard the recording on, by its release group: where its cover is
    /// asked of the Cover Art Archive when Apple has none.
    pub release_group: Option<String>,
}

/// One catalogue asked, its failure kept aside so the other is still heard; a stop goes
/// straight up (asked).
fn asked<T>(answer: Result<Option<T>, Failure>, failures: &mut Vec<Failure>) -> Result<Option<T>, Failure> {
    match answer {
        Ok(found) => Ok(found),
        Err(Failure::Stopped) => Err(Failure::Stopped),
        Err(failure) => {
            failures.push(failure);
            Ok(None)
        }
    }
}

/// Who and what a song is: both catalogues, always, at once (lookUpGeneral). [first] is told
/// Apple's answer as soon as it is in where MusicBrainz is still being asked; what is answered
/// is both together. None where neither had anything; the first failure where neither could be
/// asked.
pub fn look_up_general(
    brainz: impl FnOnce() -> Result<Option<BrainzMatch>, Failure> + Send,
    apple: impl FnOnce() -> Result<Option<AppleMatch>, Failure>,
    first: &dyn Fn(FoundGeneral),
) -> Result<Option<FoundGeneral>, Failure> {
    let brainz_done = AtomicBool::new(false);
    let (from_brainz, from_apple) = std::thread::scope(|scope| {
        let asking = scope.spawn(|| {
            let answer = brainz();
            brainz_done.store(true, Ordering::SeqCst);
            answer
        });
        let from_apple = apple();
        if let Ok(Some(found)) = &from_apple {
            if !brainz_done.load(Ordering::SeqCst) {
                first(together(None, Some(found)));
            }
        }
        (asking.join().unwrap_or(Err(Failure::Unreadable)), from_apple)
    });
    let mut failures = Vec::new();
    let itunes = asked(from_apple, &mut failures)?;
    let musicbrainz = asked(from_brainz, &mut failures)?;
    if musicbrainz.is_none() && itunes.is_none() {
        return match failures.first() {
            Some(failure) => Err(*failure),
            None => Ok(None),
        };
    }
    Ok(Some(together(musicbrainz.as_ref(), itunes.as_ref())))
}

/// What the two said, as one answer (together): MusicBrainz for who made the recording and
/// when, Apple for the record it is on, its place there and its cover.
pub fn together(musicbrainz: Option<&BrainzMatch>, itunes: Option<&AppleMatch>) -> FoundGeneral {
    let mut sources = Vec::new();
    if musicbrainz.is_some() {
        sources.push(Source::MusicBrainz);
    }
    if itunes.is_some() {
        sources.push(Source::Apple);
    }
    FoundGeneral {
        sources,
        title: musicbrainz.map(|m| m.title.clone()).or_else(|| itunes.map(|i| i.title.clone())),
        artist: musicbrainz.map(|m| m.artist.clone()).or_else(|| itunes.map(|i| i.artist.clone())),
        album: itunes.and_then(|i| i.album.clone()),
        album_artist: itunes.and_then(|i| i.album_artist.clone()),
        // MusicBrainz dates the recording; Apple the release it sells, decades late for a reissue.
        year: musicbrainz.and_then(|m| m.year).or_else(|| itunes.and_then(|i| i.year)),
        track_number: itunes.and_then(|i| i.track_number),
        disc_number: itunes.and_then(|i| i.disc_number),
        artwork_url: itunes.and_then(|i| i.artwork_url.clone()),
        credit: musicbrainz.and_then(|m| m.one_artist.map(|one| (m.artist.clone(), one))),
        release_group: musicbrainz.and_then(|m| m.release.as_ref()).map(|release| release.group_id.clone()),
    }
}

/// A song's tags as a catalogue said them (FoundTags).
#[derive(Clone, Debug, PartialEq)]
pub struct FoundTags {
    pub tags: Vec<String>,
    pub source: TagSource,
}

/// What a song is like, its tags best first (lookUpTags): MusicBrainz ranks several, Apple
/// names one, and the two do not spell alike, so Apple only where MusicBrainz had none.
pub fn look_up_tags(
    brainz: impl FnOnce() -> Result<Option<BrainzMatch>, Failure>,
    apple: impl FnOnce() -> Result<Option<AppleMatch>, Failure>,
) -> Result<Option<FoundTags>, Failure> {
    let mut failures = Vec::new();
    let musicbrainz = asked(brainz(), &mut failures)?;
    if let Some(found) = musicbrainz.as_ref().filter(|m| !m.genres.is_empty()) {
        return Ok(Some(FoundTags { tags: found.genres.clone(), source: TagSource::MusicBrainz }));
    }
    let itunes = asked(apple(), &mut failures)?;
    let tags = itunes.as_ref().and_then(|i| i.genre.as_deref()).filter(|g| !g.is_empty()).map(from_itunes_genre).unwrap_or_default();
    if !tags.is_empty() {
        return Ok(Some(FoundTags { tags, source: TagSource::Itunes }));
    }
    match failures.first() {
        Some(failure) if musicbrainz.is_none() && itunes.is_none() => Err(*failure),
        _ => Ok(None),
    }
}

/// A list being edited with what a lookup found put in it (withLookupTags): what somebody
/// typed stays, in their order; what a catalogue said before is replaced by what it says now.
pub fn with_lookup_tags(current: &[TagEdit], found: &FoundTags) -> Vec<TagEdit> {
    let mut out: Vec<TagEdit> = current.iter().filter(|entry| entry.source == TagSource::Manual).cloned().collect();
    for raw in &found.tags {
        let tag = canonical_label(raw);
        if tag.is_empty() || out.iter().any(|entry| entry.tag == tag) {
            continue;
        }
        out.push(TagEdit { tag, source: found.source });
    }
    out
}

/// The earliest anything could have been recorded (FIRST_YEAR): the phonograph.
const FIRST_YEAR: i64 = 1877;

/// The year typed into a box, or none where it is not one: four digits, from the phonograph to
/// next year ([this_year] the year now) (typedYear).
pub fn typed_year(text: &str, this_year: i64) -> Option<i64> {
    let trimmed = trim_js(text);
    if trimmed.len() != 4 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = trimmed.parse().ok()?;
    (FIRST_YEAR..=this_year + 1).contains(&year).then_some(year)
}

/// A place on a record typed into a box: a whole number from one up, or none (typedPlace).
pub fn typed_place(text: &str) -> Option<i64> {
    let trimmed = trim_js(text);
    if trimmed.is_empty() || trimmed.len() > 3 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse().ok().filter(|place| *place >= 1)
}
