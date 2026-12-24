//! Finding the songs a backup talks about in the library that is here now (match.ts on the
//! phone). Everything is filed under a song's id, and the phone's ids are MediaStore's numbers,
//! which mean nothing here; so a backup carries a description of each song instead, and this
//! finds the song that fits it, by the phone's own rules.

use std::collections::{HashMap, HashSet};

use super::fold;
use super::format::BackupTrack;

/// As much of a library track as is needed to recognise one (LocalTrack).
#[derive(Debug, Clone, PartialEq)]
pub struct LocalTrack {
    pub id: String,
    pub filename: Option<String>,
    pub folder: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration_sec: f64,
}

impl From<&crate::library::Track> for LocalTrack {
    fn from(track: &crate::library::Track) -> LocalTrack {
        LocalTrack {
            id: track.id.clone(),
            filename: Some(track.filename.clone()),
            folder: Some(track.folder.clone()),
            title: Some(track.title.clone()),
            artist: track.artist.clone(),
            duration_sec: track.duration_sec,
        }
    }
}

/// How far apart two lengths may be and still be the same recording.
const SAME_LENGTH_SEC: f64 = 2.;

/// A length that says something: MediaStore gives nought for a file it could not read.
fn known(seconds: Option<f64>) -> Option<f64> {
    seconds.filter(|s| *s > 0.)
}

/// A file name without its ending, which is what an untagged file is given for a title.
fn bare(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if !name[dot + 1..].is_empty() => &name[..dot],
        _ => name,
    }
}

/// Whether a track with the right file name is the song that was backed up (borneOut): both
/// lengths decide it either way; without one, a title and artist that agree (and are not just
/// the file name again) can only say yes. Nothing is neither.
fn borne_out(wanted: &BackupTrack, there: &LocalTrack) -> Option<bool> {
    if let (Some(wanted_length), Some(there_length)) = (known(wanted.duration_sec), known(Some(there.duration_sec))) {
        return Some((there_length - wanted_length).abs() <= SAME_LENGTH_SEC);
    }
    let title = fold(wanted.title.as_deref());
    if !title.is_empty()
        && title != bare(&fold(wanted.filename.as_deref()))
        && title == fold(there.title.as_deref())
        && fold(wanted.artist.as_deref()) == fold(there.artist.as_deref())
    {
        return Some(true);
    }
    None
}

/// Which library track each backed-up song is now, by the backup's id (matchTracks). Tried
/// from the surest evidence to the weakest, each step believed only when exactly one track
/// answers to it:
///
///  1. the same id and the same file name;
///  2. the same folder and file name, borne out by the length (or title and artist);
///  3. the same file name, borne out the same way;
///  4. the same title and artist, and the same length to within two seconds;
///  5. the file name and nothing else, where there was nothing to check it against, and only
///     for a track no other backed-up song has come out as.
pub fn match_tracks(wanted: &[BackupTrack], library: &[LocalTrack]) -> HashMap<String, String> {
    let mut by_id: HashMap<&str, &LocalTrack> = HashMap::new();
    let mut by_path: HashMap<String, Vec<&LocalTrack>> = HashMap::new();
    let mut by_name: HashMap<String, Vec<&LocalTrack>> = HashMap::new();
    let mut by_song: HashMap<String, Vec<&LocalTrack>> = HashMap::new();

    for track in library {
        by_id.insert(&track.id, track);
        let name = fold(track.filename.as_deref());
        if !name.is_empty() {
            by_path.entry(format!("{}\u{0}{name}", fold(track.folder.as_deref()))).or_default().push(track);
            by_name.entry(name).or_default().push(track);
        }
        let title = fold(track.title.as_deref());
        if !title.is_empty() {
            by_song.entry(format!("{title}\u{0}{}", fold(track.artist.as_deref()))).or_default().push(track);
        }
    }

    fn only<'a>(list: Option<&Vec<&'a LocalTrack>>) -> Option<&'a LocalTrack> {
        list.filter(|list| list.len() == 1).map(|list| list[0])
    }

    let mut found: HashMap<String, String> = HashMap::new();
    // Songs with a name to go on and nothing else, and the track that has that name.
    let mut by_name_alone: Vec<(&BackupTrack, &LocalTrack)> = Vec::new();

    for track in wanted {
        let name = fold(track.filename.as_deref());

        if let Some(same) = by_id.get(track.id.as_str())
            && !name.is_empty()
            && fold(same.filename.as_deref()) == name
        {
            found.insert(track.id.clone(), same.id.clone());
            continue;
        }

        // The track with this name, where nothing could be said for or against it.
        let mut named: Option<&LocalTrack> = None;
        if !name.is_empty() {
            let there = only(by_path.get(&format!("{}\u{0}{name}", fold(track.folder.as_deref()))))
                .or_else(|| only(by_name.get(&name)));
            let verdict = match there {
                Some(there) => borne_out(track, there),
                None => Some(false),
            };
            if let (Some(there), Some(true)) = (there, verdict) {
                found.insert(track.id.clone(), there.id.clone());
                continue;
            }
            if verdict.is_none() {
                named = there;
            }
        }

        let title = fold(track.title.as_deref());
        if !title.is_empty()
            && let Some(length) = track.duration_sec
        {
            let alike: Vec<&LocalTrack> = by_song
                .get(&format!("{title}\u{0}{}", fold(track.artist.as_deref())))
                .into_iter()
                .flatten()
                .copied()
                .filter(|each| (each.duration_sec - length).abs() <= SAME_LENGTH_SEC)
                .collect();
            if let Some(there) = only(Some(&alike)) {
                found.insert(track.id.clone(), there.id.clone());
                continue;
            }
        }

        if let Some(named) = named {
            by_name_alone.push((track, named));
        }
    }

    // Last, and after everything surer has had its say, so that what is counted here is every
    // other claim on the track and not only the ones made so far.
    let taken: HashSet<String> = found.values().cloned().collect();
    let mut asked: HashMap<&str, usize> = HashMap::new();
    for (_, there) in &by_name_alone {
        *asked.entry(there.id.as_str()).or_default() += 1;
    }
    for (track, there) in by_name_alone {
        if asked.get(there.id.as_str()) == Some(&1) && !taken.contains(&there.id) {
            found.insert(track.id.clone(), there.id.clone());
        }
    }
    found
}
