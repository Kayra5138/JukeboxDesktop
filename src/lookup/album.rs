//! A whole record looked up at once, because somebody asked for that record (the phone's
//! metadata/albumLookup.ts lookUpAlbum): MusicBrainz asked for the record once (`rest`) and the
//! library's songs found on the pressing's list, each given the list's word for its title,
//! artist, place and disc, the record's album artist, year and genres; Apple asked once for the
//! record's cover, which every song of it wears; only the songs not on the list looked up one by
//! one, the ordinary way (`pipeline`). Somebody asked, so nothing earlier stands in the way, but a
//! song edited by hand keeps its names, and a cover given or taken off by hand stays as it is.

use std::collections::{HashMap, HashSet};

use super::pipeline::{Outcome, Progress};
use super::records::held_cover;
use super::rest::{AlbumRest, Owned, RestFailure, RestTrack};
use crate::details::store::{Row, TagSource};
use crate::library::Track;
use crate::text::trim_js;
use crate::web::Failure;

/// The record, as the library has it (AlbumToLookUp): whoever it is by as the library shows it,
/// None where its songs disagree; its songs as they are shown, each with its disc.
pub struct AlbumToLookUp {
    pub name: String,
    pub artist: Option<String>,
    pub tracks: Vec<(Track, Option<i64>)>,
}

/// What a record's lookup reaches out to and writes (AlbumLookupDeps).
pub trait AlbumDeps {
    fn release(&mut self, name: &str, artist: Option<&str>, tracks: &[Owned]) -> Result<AlbumRest, RestFailure>;
    fn genres(&mut self, group_id: &str) -> Result<Vec<String>, Failure>;
    fn cover(&mut self, album: &str, artist: Option<&str>, tracks: usize) -> Result<Option<String>, Failure>;
    fn download(&mut self, url: &str) -> Result<String, Failure>;
    /// Which of these songs' files carry a picture of their own.
    fn pictures(&mut self, ids: &[String]) -> HashMap<String, bool>;
    fn read_all_metadata(&mut self) -> rusqlite::Result<HashMap<String, Row>>;
    fn save_metadata(&mut self, entry: &Row) -> rusqlite::Result<bool>;
    fn save_lookup_tags(&mut self, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()>;
    /// Puts one cover on all of [ids] but [keep], over what they had (chooseCovers).
    fn choose_covers(&mut self, ids: &[String], uri: &str, keep: &HashSet<String>) -> rusqlite::Result<Vec<String>>;
    /// Forgets what was found for these songs, but for edits (forgetMetadata).
    fn forget_metadata(&mut self, ids: &[String]) -> rusqlite::Result<()>;
    /// The ordinary lookup, a song at a time, for what the record's list did not have.
    fn look_up_each(&mut self, tracks: &[Track], on_progress: &(dyn Fn(&Progress) + Sync)) -> rusqlite::Result<Outcome>;
    fn stopped(&self) -> bool;
}

/// How far apart two lengths of one song may be, in seconds, for place and length to vouch for
/// it (SAME_LENGTH_SEC).
const SAME_LENGTH_SEC: f64 = 3.;

/// Where on the record each of the library's songs sits (placedOnRelease): the titles' pairing
/// first, then a song whose place is the list's and whose length is within a few seconds of it.
pub fn placed_on_release<'r>(rest: &'r AlbumRest, tracks: &[(Track, Option<i64>)]) -> HashMap<String, &'r RestTrack> {
    let mut placed = HashMap::new();
    let mut free: Vec<&RestTrack> = Vec::new();
    for entry in &rest.tracks {
        match &entry.have {
            Some(have) => {
                placed.insert(have.clone(), entry);
            }
            None => free.push(entry),
        }
    }
    for (track, disc) in tracks {
        let Some(number) = track.track.filter(|_| !placed.contains_key(&track.id)) else { continue };
        let at = free.iter().position(|entry| {
            entry.position == i64::from(number)
                && entry.disc == disc.unwrap_or(1)
                && entry.length_sec.is_some_and(|length| track.duration_sec > 0. && (length - track.duration_sec).abs() <= SAME_LENGTH_SEC)
        });
        let Some(at) = at else { continue };
        placed.insert(track.id.clone(), free.remove(at));
    }
    placed
}

/// Looks [album] up as one record (lookUpAlbum); a stop comes back as a cancelled outcome, with
/// everything done before it written.
pub fn look_up_album(album: &AlbumToLookUp, on_progress: &(dyn Fn(&Progress) + Sync), deps: &mut dyn AlbumDeps) -> rusqlite::Result<Outcome> {
    let total = album.tracks.len();
    let (mut done, mut matched, mut covers) = (0, 0, 0);
    let emit = |done: usize, matched: usize, covers: usize| on_progress(&Progress { done, total, matched, covers, ..Progress::default() });
    let cancelled = |matched: usize, covers: usize| Ok(Outcome { matched, covers_saved: covers, cancelled: true, ..Outcome::default() });
    emit(done, matched, covers);

    let rows = deps.read_all_metadata()?;
    let edited: HashSet<String> =
        album.tracks.iter().filter(|(track, _)| rows.get(&track.id).is_some_and(Row::manual)).map(|(track, _)| track.id.clone()).collect();
    let mut reached = false;

    // ---- the record, from MusicBrainz ----
    let owned: Vec<Owned> = album
        .tracks
        .iter()
        .map(|(track, disc)| Owned {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            track_number: track.track.map(i64::from),
            disc_number: *disc,
        })
        .collect();
    let rest = match deps.release(&album.name, album.artist.as_deref(), &owned) {
        Ok(rest) => {
            reached = true;
            Some(rest)
        }
        Err(RestFailure::NotFound) => {
            reached = true;
            None
        }
        Err(RestFailure::Stopped) => return cancelled(matched, covers),
        Err(_) => None,
    };
    if deps.stopped() {
        return cancelled(matched, covers);
    }
    let placed = rest.as_ref().map(|rest| placed_on_release(rest, &album.tracks)).unwrap_or_default();

    if let Some(rest) = &rest {
        let genres = match deps.genres(&rest.group_id) {
            Ok(genres) => genres,
            Err(_) if deps.stopped() => return cancelled(matched, covers),
            Err(Failure::Stopped) => return cancelled(matched, covers),
            // A record without its genres is still worth its names.
            Err(_) => Vec::new(),
        };
        if deps.stopped() {
            return cancelled(matched, covers);
        }
        let album_artist = Some(trim_js(&rest.release.artist).to_string()).filter(|a| !a.is_empty());
        for (track, _) in &album.tracks {
            let Some(entry) = placed.get(&track.id) else { continue };
            if edited.contains(&track.id) {
                continue;
            }
            let before = rows.get(&track.id);
            let known = before.filter(|row| !row.not_found());
            let year = match (known.and_then(|k| k.year), rest.release.year) {
                (Some(known), Some(release)) => Some(known.min(release)),
                (known, release) => release.or(known),
            };
            let wrote = deps.save_metadata(&Row {
                track_id: track.id.clone(),
                status: "matched".into(),
                source: Some("musicbrainz".into()),
                title: Some(entry.title.clone()),
                artist: entry.artist.clone().or_else(|| album_artist.clone()),
                // The library's own name for the record, not the catalogue's spelling of it.
                album: Some(album.name.clone()),
                album_artist: album_artist.clone(),
                genre: genres.first().cloned().or_else(|| known.and_then(|k| k.genre.clone())),
                year,
                // A cover the song already had stays until the record's arrives.
                artwork_url: held_cover(before, None),
                track_number: Some(entry.position),
                disc_number: (rest.discs > 1).then_some(entry.disc),
                ..Row::default()
            })?;
            if wrote && !genres.is_empty() {
                deps.save_lookup_tags(&track.id, &genres, TagSource::MusicBrainz)?;
            }
            matched += 1;
            done += 1;
        }
        emit(done, matched, covers);
    }

    // ---- the cover, from Apple ----
    // Not for a record nobody can say whose it is.
    let by = rest.as_ref().map(|rest| rest.release.artist.clone()).filter(|a| !a.is_empty()).or_else(|| album.artist.clone()).filter(|a| !a.is_empty());
    let ids: Vec<String> = album.tracks.iter().map(|(track, _)| track.id.clone()).collect();
    let cover = match &by {
        Some(by) => deps.cover(&album.name, Some(by), total),
        None => Ok(None),
    };
    if cover.is_ok() && deps.stopped() {
        return cancelled(matched, covers);
    }
    match cover {
        Err(_) if deps.stopped() => return cancelled(matched, covers),
        Err(Failure::Stopped) => return cancelled(matched, covers),
        // No cover this time. The songs keep whatever they had.
        Err(_) | Ok(None) => {}
        Ok(Some(url)) => {
            reached = true;
            match deps.download(&url) {
                Err(_) if deps.stopped() => return cancelled(matched, covers),
                Err(Failure::Stopped) => return cancelled(matched, covers),
                Err(_) => {}
                Ok(uri) => {
                    if deps.stopped() {
                        return cancelled(matched, covers);
                    }
                    let fresh = deps.read_all_metadata()?;
                    let own = deps.pictures(&ids);
                    // A picture of somebody's own choosing stays, and so does a gap they made;
                    // and a file with a picture of its own is wearing it.
                    let keep: HashSet<String> = ids
                        .iter()
                        .filter(|id| {
                            let row = fresh.get(*id);
                            own.get(*id) == Some(&true)
                                || row.is_some_and(|row| row.manual() && (held_cover(Some(row), None).is_some() || row.cover_removed_at.is_some()))
                        })
                        .cloned()
                        .collect();
                    covers += deps.choose_covers(&ids, &uri, &keep)?.len();
                    emit(done, matched, covers);
                }
            }
        }
    }

    // ---- the rest, one at a time ----
    let left: Vec<Track> = album
        .tracks
        .iter()
        .filter(|(track, _)| !placed.contains_key(&track.id) && !edited.contains(&track.id))
        .map(|(track, _)| track.clone())
        .collect();
    done += edited.len();
    emit(done, matched, covers);
    if left.is_empty() {
        return Ok(Outcome { matched, covers_saved: covers, offline: !reached, ..Outcome::default() });
    }
    // Asked again whatever was said of them before.
    deps.forget_metadata(&left.iter().map(|track| track.id.clone()).collect::<Vec<_>>())?;
    let base = (done, matched, covers);
    let each = deps.look_up_each(&left, &|progress: &Progress| {
        on_progress(&Progress {
            done: base.0 + progress.done,
            total,
            matched: base.1 + progress.matched,
            covers: base.2 + progress.covers,
            throttled: progress.throttled,
            offline: progress.offline,
        })
    })?;
    Ok(Outcome { matched: matched + each.matched, covers_saved: covers + each.covers_saved, ..each })
}
