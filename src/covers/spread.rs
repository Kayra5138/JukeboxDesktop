//! A record's cover handed to the songs of it that have none (the phone's metadata/spread.ts,
//! with db/metadataRows.ts fillCoversIn writing it and media/coverSpread.ts saying when): a
//! cover arrives a song at a time (a lookup, a picture chosen by hand, a backup), and the rest of
//! the record takes it the moment one of them has it, whichever way it came. On the phone this
//! is what made most bare songs of a record wear its cover; its `shared_covers` are not in a
//! backup, so the desktop gives them out again as the phone does, every time the library is read.
//!
//! The rules, all on the side of leaving a song alone: the record is the one the library shows,
//! as the song's row has it (`albums_of` over the songs as they are shown); only a song with no
//! cover of the app's own takes one, never one whose file carries a picture, nor one whose cover
//! somebody took off; a record known only by its name gives nothing to a song by somebody other
//! than the artist most of it is by, unless nobody is most of it; the cover given is the one most
//! of the record's songs wear, the first met between equals. Held to the phone's own plans and
//! writes for the same library and rows (data/covers.json).

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use super::held;
use crate::albums::{Album, albums_of, artist_key};
use crate::details::edit;
use crate::details::store::{self, Row};
use crate::library::Track;

/// One record with songs to give a cover to (SpreadPlan).
#[derive(Debug, Clone)]
pub struct Plan {
    pub album: Album,
    /// The cover most of its songs wear, or None where none of them has one.
    pub cover: Option<String>,
    /// The songs that may be given it, if their files turn out to carry no picture.
    pub wanting: Vec<Track>,
}

/// One cover going onto a run of songs, with the record it came from (CoverFill).
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub track_ids: Vec<String>,
    pub uri: String,
    pub album: Option<String>,
}

/// The records with a cover to give and a song to give it to (planSpread), from [tracks] as the
/// library shows them and the cover each [worn]: nothing is opened and nothing is asked.
/// [only] keeps to the records holding one of those songs; [embedded] plans for a record with no
/// cover of the app's own too, to be given the picture inside one of its files.
pub fn plan_spread(
    tracks: &[Track],
    worn: &HashMap<String, String>,
    removed: &HashSet<String>,
    only: Option<&HashSet<String>>,
    embedded: bool,
) -> Vec<Plan> {
    let mut plans = Vec::new();
    for album in albums_of(tracks) {
        if album.tracks.len() < 2 {
            continue;
        }
        if only.is_some_and(|only| !album.tracks.iter().any(|track| only.contains(&track.id))) {
            continue;
        }
        // A Map keeps the order covers were met in: the first between equals stays.
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut cover: Option<&str> = None;
        let mut bare = Vec::new();
        for track in &album.tracks {
            match worn.get(&track.id).map(String::as_str).filter(|uri| held::is_stored(Some(uri))) {
                Some(uri) => {
                    let count = counts.entry(uri).or_default();
                    *count += 1;
                    let count = *count;
                    if cover.is_none_or(|best| count > counts[best]) {
                        cover = Some(uri);
                    }
                }
                None if !removed.contains(&track.id) => bare.push(track.clone()),
                None => {}
            }
        }
        if bare.is_empty() || (cover.is_none() && !embedded) {
            continue;
        }
        let wanting: Vec<Track> = bare.into_iter().filter(|track| fits_record(&album, track)).collect();
        if !wanting.is_empty() {
            let cover = cover.map(str::to_string);
            plans.push(Plan { album, cover, wanting });
        }
    }
    plans
}

/// Whether a song may wear its record's cover as far as who it is by goes (fitsRecord).
fn fits_record(album: &Album, track: &Track) -> bool {
    if album.album_artist.is_some() || album.compilation || album.artist.is_none() {
        return true;
    }
    artist_key(track.artist.as_deref()) == artist_key(album.artist.as_deref())
}

/// How many files are opened at a time to learn whether they carry a picture (OPENED_AT_ONCE).
const OPENED_AT_ONCE: usize = 40;

/// What a pass over the plans asks of the files and the database (SpreadDeps).
pub struct Deps<'a> {
    /// Which of these songs' files carry a picture: Some(true/false), None where that is not
    /// known without opening the file and the flag says not to.
    pub pictures: &'a mut dyn FnMut(&[String], bool) -> HashMap<String, Option<bool>>,
    /// The picture inside one song's file kept as one of the app's covers: its address.
    pub keep_picture: &'a mut dyn FnMut(&str) -> Option<String>,
    /// Puts covers on songs that have none and answers which took one (fill_covers).
    pub fill: &'a mut dyn FnMut(&[Fill]) -> Vec<String>,
}

/// Gives each planned record's cover to those of its songs whose files carry no picture, and
/// answers the songs that took one (runSpread).
pub fn run_spread(plans: &[Plan], deps: Deps) -> Vec<String> {
    if plans.is_empty() {
        return Vec::new();
    }
    let mut ids: Vec<String> = Vec::new();
    let mut met = HashSet::new();
    for plan in plans {
        let mut asked: Vec<&Track> = plan.wanting.iter().collect();
        // A record with nothing to give yet may give a picture from a file of its own.
        if plan.cover.is_none() {
            asked.extend(plan.album.tracks.iter());
        }
        for track in asked {
            if met.insert(track.id.clone()) {
                ids.push(track.id.clone());
            }
        }
    }
    let mut known = (deps.pictures)(&ids, false);
    let unknown: Vec<String> = ids.iter().filter(|id| known.get(*id).copied().flatten().is_none()).cloned().collect();
    for handful in unknown.chunks(OPENED_AT_ONCE) {
        known.extend((deps.pictures)(handful, true));
    }

    let mut filled = Vec::new();
    for plan in plans {
        let takers: Vec<String> =
            plan.wanting.iter().filter(|track| known.get(&track.id).copied().flatten() == Some(false)).map(|t| t.id.clone()).collect();
        if takers.is_empty() {
            continue;
        }
        let uri = match &plan.cover {
            Some(uri) => uri.clone(),
            None => {
                let Some(source) = plan.album.tracks.iter().find(|track| known.get(&track.id).copied().flatten() == Some(true)) else {
                    continue;
                };
                let Some(uri) = (deps.keep_picture)(&source.id) else { continue };
                uri
            }
        };
        filled.extend((deps.fill)(&[Fill { track_ids: takers, uri, album: None }]));
    }
    filled
}

/// Puts covers on songs that have none, and answers which took one (fillCoversIn): onto the
/// song's row where a lookup or an edit made one (its record named where it names none and was
/// not typed), else into `shared_covers`, which says nothing else of it; never over a cover of
/// the app's own, nor onto a song somebody took the cover off. One transaction.
pub fn fill_covers(db: &Connection, fills: &[Fill], now_ms: i64) -> rusqlite::Result<Vec<String>> {
    let mut filled = Vec::new();
    if fills.is_empty() {
        return Ok(filled);
    }
    let transaction = db.unchecked_transaction()?;
    for fill in fills {
        for id in &fill.track_ids {
            let changed = transaction.execute(
                "UPDATE track_metadata SET artwork_url = ?,
                   album = CASE WHEN status = 'manual' THEN album ELSE COALESCE(album, ?) END
                 WHERE track_id = ?
                   AND status != 'not_found'
                   AND cover_removed_at IS NULL
                   AND (artwork_url IS NULL OR artwork_url NOT LIKE 'file://%')
                   AND NOT EXISTS (SELECT 1 FROM shared_covers WHERE shared_covers.track_id = track_metadata.track_id)",
                rusqlite::params![fill.uri, fill.album, id],
            )?;
            if changed > 0 {
                filled.push(id.clone());
                continue;
            }
            let shared = transaction.execute(
                "INSERT INTO shared_covers (track_id, artwork_url, shared_at)
                 SELECT ?, ?, ?
                 WHERE NOT EXISTS (
                   SELECT 1 FROM track_metadata WHERE track_id = ? AND status != 'not_found'
                 )
                 ON CONFLICT(track_id) DO NOTHING",
                rusqlite::params![id, fill.uri, now_ms, id],
            )?;
            if shared > 0 {
                filled.push(id.clone());
            }
        }
    }
    transaction.commit()?;
    Ok(filled)
}

/// [track] as the library shows it, from its file and its row (mergeMetadata): what a record is
/// grouped by and who it is by.
pub fn shown(track: &Track, row: Option<&Row>, names: edit::Names) -> Track {
    shown_from(track, &crate::details::file_says(track), row, names)
}

/// [shown], from what the file says ([file]) as already read.
pub fn shown_from(track: &Track, file: &edit::FileSays, row: Option<&Row>, names: edit::Names) -> Track {
    let file = file.clone();
    let said = row.filter(|row| !row.not_found());
    Track {
        title: edit::title_shown(&file, row, names),
        artist: edit::artist_shown(&file, row, names),
        album: edit::album_shown(&file, row),
        album_artist: edit::album_artist_shown(&file, row),
        track: said.and_then(|row| row.track_number).and_then(|n| u32::try_from(n).ok()).or(track.track),
        ..track.clone()
    }
}

/// The library's records' covers given to their bare songs, as the phone does whenever its
/// library changes (keepSpreadingCovers → spreadCovers, every record, files' own pictures left
/// to whoever looks at a record): answers the songs that took one. [has_picture] says whether a
/// song's file carries a picture.
pub fn spread_library(db: &Connection, library: &[Track], has_picture: &dyn Fn(&Track) -> bool) -> rusqlite::Result<Vec<String>> {
    let rows = store::read_all(db)?;
    let given = held::shared_covers(db)?;
    let removed = held::removed(db)?;
    let names = crate::details::names();
    let tracks: Vec<Track> = library.iter().map(|track| shown(track, rows.get(&track.id), names)).collect();
    let worn: HashMap<String, String> = library
        .iter()
        .filter_map(|track| held::worn(rows.get(&track.id), given.get(&track.id).map(String::as_str)).map(|w| (track.id.clone(), w)))
        .collect();
    let plans = plan_spread(&tracks, &worn, &removed, None, false);
    if plans.is_empty() {
        return Ok(Vec::new());
    }
    let by_id: HashMap<&str, &Track> = library.iter().map(|track| (track.id.as_str(), track)).collect();
    let mut failed = None;
    let filled = run_spread(
        &plans,
        Deps {
            pictures: &mut |ids, open| {
                ids.iter()
                    .map(|id| (id.clone(), if open { by_id.get(id.as_str()).map(|track| has_picture(track)) } else { None }))
                    .collect()
            },
            keep_picture: &mut |_| None,
            fill: &mut |fills| {
                fill_covers(db, fills, crate::details::now_ms()).unwrap_or_else(|error| {
                    failed = Some(error);
                    Vec::new()
                })
            },
        },
    );
    match failed {
        Some(error) => Err(error),
        None => Ok(filled),
    }
}
