//! The covers the app keeps of its own (the phone's AlbumArtwork.kt): a picture fetched from an
//! address is kept in `album-artwork` beside the database under the SHA-256 of its address, as
//! the phone names it, so that a backup carries it and a second song with the same address finds
//! it on the disk. Only from the places the phone takes pictures from, a redirect included, and
//! no larger than it takes them.
//!
//! A lookup on the phone answers with an address, which the phone draws straight from the
//! internet until a run of lookups keeps it; the desktop draws nothing from an address, so a
//! song whose cover is still only an address has it fetched once, in the background and paced,
//! and its row says the kept copy from then on, written as the phone writes a found cover
//! (fillCovers), which the phone reads back from a backup as its own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;

use super::held;
use super::spread::{Fill, fill_covers};
use crate::library::Track;
use crate::places;
use crate::web::{self, Failure, Pacer};

/// The largest picture taken (AlbumArtwork.download: "cover too large" past 5 MB).
const LARGEST: u64 = 5 * 1024 * 1024;

/// The widest and tallest picture taken (`bounds.outWidth !in 1..8192`).
const WIDEST: u32 = 8192;

/// The hosts pictures are taken from besides Apple's (`*.mzstatic.com`): YouTube's thumbnails
/// and the Wikimedia photographs the recap credits. Named, not matched by their ends: a picture
/// the app shows has to come from a place whose terms are known.
const HOSTS: &[&str] = &["i.ytimg.com", "i9.ytimg.com", "img.youtube.com", "upload.wikimedia.org", "thumb.wikimedia.org"];

/// One picture fetched at a time, a second apart: the phone fetches a run's covers one by one
/// behind Apple's pace; these are a picture server's, which asks for no pace of its own, and a
/// second apart keeps a whole library's from arriving as one burst.
static TURNS: Pacer = Pacer::new(Duration::from_secs(1));

/// Whether a pass of fetching is under way, so that a second one asked for meanwhile is not two.
static FETCHING: AtomicBool = AtomicBool::new(false);

/// Whether a picture may be taken from [url]: over https, from one of the named places, with no
/// one's name and password in it.
pub fn allowed(url: &url::Url) -> bool {
    let named = url.host_str().is_some_and(|host| host.ends_with(".mzstatic.com") || HOSTS.contains(&host));
    url.scheme() == "https" && named && url.username().is_empty() && url.password().is_none()
}

/// What a picture fetched from [address] is kept as in [folder] (fileFor): the SHA-256 of the
/// address, written in lower-case hexadecimal, `.jpg` whatever it is.
pub fn file_for(folder: &Path, address: &str) -> PathBuf {
    let digest = ring::digest::digest(&ring::digest::SHA256, address.as_bytes());
    let name: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    folder.join(format!("{name}.jpg"))
}

/// The kept picture of [address] in [folder], where it has been fetched (kept).
pub fn kept_in(folder: &Path, address: &str) -> Option<PathBuf> {
    Some(file_for(folder, address)).filter(|path| std::fs::metadata(path).is_ok_and(|m| m.len() > 0))
}

/// The picture at [address] kept in the app's `album-artwork`, fetched where it has not been
/// (download): where the kept copy is.
pub fn download(address: &str) -> Result<PathBuf, Failure> {
    download_into(&places::artwork(), address, &|url| {
        TURNS.turn(&|| false)?;
        web::get_bytes_from(url, LARGEST, &allowed)
    })
}

/// [download] into [folder], [fetch] asking for the bytes: a picture of a size the phone takes,
/// written aside and renamed so that a half-written one is never found.
pub fn download_into(folder: &Path, address: &str, fetch: &dyn Fn(&str) -> Result<Vec<u8>, Failure>) -> Result<PathBuf, Failure> {
    keep_into(folder, address, &allowed, fetch)
}

/// [download_into] for a picture from places [may] takes: a Discover song's sleeve, whose places
/// are its own (youtube/sleeve.rs).
pub fn keep_into(folder: &Path, address: &str, may: &dyn Fn(&url::Url) -> bool, fetch: &dyn Fn(&str) -> Result<Vec<u8>, Failure>) -> Result<PathBuf, Failure> {
    if let Some(kept) = kept_in(folder, address) {
        return Ok(kept);
    }
    let url = url::Url::parse(address).map_err(|_| Failure::Unreadable)?;
    if !may(&url) {
        return Err(Failure::Unreadable);
    }
    let bytes = fetch(address)?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .ok_or(Failure::Unreadable)?;
    if !(1..=WIDEST).contains(&width) || !(1..=WIDEST).contains(&height) {
        return Err(Failure::Unreadable);
    }
    let target = file_for(folder, address);
    std::fs::create_dir_all(folder).map_err(|_| Failure::Unreadable)?;
    let aside = target.with_extension("part");
    std::fs::write(&aside, &bytes).and_then(|()| std::fs::rename(&aside, &target)).map_err(|_| {
        let _ = std::fs::remove_file(&aside);
        Failure::Unreadable
    })?;
    Ok(target)
}

/// The songs of [library] whose cover the app holds only as an address, by address: those whose
/// file has no picture of its own, which the phone would show before an address
/// (useTrackArtwork: the file's picture, then what a lookup turned up).
pub fn addressed<'a>(held: &HashMap<String, String>, library: &'a [Track], has_picture: &dyn Fn(&Track) -> bool) -> Vec<(String, Vec<&'a Track>)> {
    let mut by: Vec<(String, Vec<&Track>)> = Vec::new();
    for track in library {
        let Some(address) = held.get(&track.id).filter(|address| held::is_address(address)) else { continue };
        if has_picture(track) {
            continue;
        }
        match by.iter_mut().find(|(said, _)| said == address) {
            Some((_, tracks)) => tracks.push(track),
            None => by.push((address.clone(), vec![track])),
        }
    }
    by
}

/// Fetches the covers of [library] the app holds only as addresses and writes each song's row
/// with its kept copy (fillCovers), [fetch] keeping one: answers the songs whose rows changed.
pub fn keep_addressed(
    db: &Connection,
    library: &[Track],
    has_picture: &dyn Fn(&Track) -> bool,
    fetch: &dyn Fn(&str) -> Result<PathBuf, Failure>,
    now_ms: i64,
) -> rusqlite::Result<Vec<String>> {
    let held = held::read_all(db)?;
    let mut changed = Vec::new();
    for (address, tracks) in addressed(&held, library, has_picture) {
        let kept = match fetch(&address) {
            Ok(kept) => kept,
            Err(failure) => {
                eprintln!("covers: {address} not fetched ({failure:?})");
                // No network at all: the rest would only find that out again.
                if failure == Failure::Unreachable {
                    break;
                }
                continue;
            }
        };
        let Ok(uri) = url::Url::from_file_path(&kept) else { continue };
        let fill = Fill { track_ids: tracks.iter().map(|track| track.id.clone()).collect(), uri: uri.to_string(), album: None };
        changed.extend(fill_covers(db, &[fill], now_ms)?);
    }
    Ok(changed)
}

/// [keep_addressed] with the internet and the app's own folder, one pass at a time.
pub fn fetch_addressed(db: &Connection, library: &[Track], has_picture: &dyn Fn(&Track) -> bool) -> Vec<String> {
    if FETCHING.swap(true, Ordering::SeqCst) {
        return Vec::new();
    }
    let changed = keep_addressed(db, library, has_picture, &download, crate::details::now_ms()).unwrap_or_default();
    FETCHING.store(false, Ordering::SeqCst);
    changed
}
