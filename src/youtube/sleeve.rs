//! A Discover song's sleeve and a song listened to's picture, kept as files (the phone's
//! Sleeve.kt and the half of DownloadArtwork.kt that is Discover's: `ahead`, `kept`,
//! `carried`, `thumbnailAhead`, `thumbnailKept`, `archived`).
//!
//! Discover's songs come out of a catalogue that says which release each is on, and the list
//! shows that release's cover. So there is nothing to look up: the song carries the picture's
//! address, and this is one small download of it, fetched from the moment the song is asked for
//! so that it is there as a file when the song is stored. The places it may come from are its
//! own and nowhere else: the Cover Art Archive, which answers with where the picture is at the
//! Internet Archive, which answers in turn with the machine it is on (a walk of two or three
//! hops, each held to [hop]), and Deezer's picture machines.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use crate::covers::artwork;
use crate::places;
use crate::web::{self, Failure};

/// Whether a sleeve may be asked of [host] (Sleeve.allowed).
fn allowed(host: &str) -> bool {
    host == "coverartarchive.org"
        || host == "archive.org"
        || host.ends_with(".archive.org")
        || host == "cdn-images.dzcdn.net"
        || host == "e-cdns-images.dzcdn.net"
}

/// [url] as it may be asked, or none where it may not be (Sleeve.hop). A hop that names one of
/// the places over plain http is followed over https instead: the Internet Archive's machines
/// answer both, some of its redirects still say http, and the app makes no request in the
/// clear; turning such a hop away lost the sleeve of every song whose picture sat on one of
/// those machines. Any other host or scheme, a port, or a name and password is refused.
pub fn hop(url: &url::Url) -> Option<url::Url> {
    let host = url.host_str()?.to_lowercase();
    if !allowed(&host) || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    match url.scheme() {
        "https" if url.port().is_none_or(|port| port == 443) => Some(url.clone()),
        "http" if url.port().is_none_or(|port| port == 80) => {
            let mut safe = url.clone();
            safe.set_scheme("https").ok()?;
            safe.set_port(None).ok()?;
            Some(safe)
        }
        _ => None,
    }
}

/// A list thumbnail: anything larger is not one (`archived`'s two megabytes).
const LARGEST: u64 = 2 * 1024 * 1024;

/// The sleeve at [cover] kept in `album-artwork` under its address's SHA-256, as the phone keeps
/// it, fetched where it has not been (archived).
pub fn archived(cover: &str) -> Result<PathBuf, Failure> {
    artwork::keep_into(&places::artwork(), cover, &|url| hop(url).is_some(), &|address| web::get_bytes_walking(address, LARGEST, &hop))
}

/// The sleeve at [cover] if it has been fetched already (kept): looks, and asks nobody.
pub fn kept(cover: Option<&str>) -> Option<PathBuf> {
    cover.filter(|c| c.starts_with("https://")).and_then(|c| artwork::kept_in(&places::artwork(), c))
}

/// The covers being fetched ahead, so that one asked for twice is fetched once.
static WANTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
/// One at a time, by nobody's leave: the phone's single "Jukebox:Sleeves" thread.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Fetches in the background, one picture at a time, unless it is kept or already on its way.
fn in_background(key: String, work: impl FnOnce() + Send + 'static) {
    if !WANTED.lock().unwrap_or_else(|p| p.into_inner()).insert(key.clone()) {
        return;
    }
    let _ = std::thread::Builder::new().name("jukebox-sleeves".into()).spawn(move || {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        work();
        WANTED.lock().unwrap_or_else(|p| p.into_inner()).remove(&key);
    });
}

/// Fetches the sleeve at [cover] now, for a song that has only just been asked for (ahead): the
/// song itself is seconds away at best, a search and a download, and the picture is fetched in
/// that time so that it is there when the song is stored.
pub fn ahead(cover: Option<&str>) {
    let Some(cover) = cover.filter(|c| c.starts_with("https://")) else { return };
    if kept(Some(cover)).is_some() {
        return;
    }
    let address = cover.to_string();
    in_background(cover.to_string(), move || {
        let _ = archived(&address);
    });
}

/// The video's own pictures, the one it was found with first (thumbnails).
fn thumbnails(video: &Value) -> Vec<String> {
    let id = video.get("id").and_then(Value::as_str).unwrap_or("");
    let fallback = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
    let mut found: Vec<String> = video.get("thumbnail").and_then(Value::as_str).filter(|t| t.starts_with("https://")).map(str::to_string).into_iter().collect();
    if !found.contains(&fallback) {
        found.push(fallback);
    }
    found
}

/// The sleeve a Discover song was shown with, kept as a file, or else the video's own picture,
/// which for a recording put up by its label is the same sleeve anyway (carried).
pub fn carried(cover: Option<&str>, video: &Value, stopped: &dyn Fn() -> bool) -> Option<PathBuf> {
    if let Some(cover) = cover.filter(|c| c.starts_with("https://"))
        && let Ok(kept) = archived(cover)
    {
        return Some(kept);
    }
    for thumbnail in thumbnails(video) {
        if stopped() {
            return None;
        }
        if let Ok(kept) = artwork::download(&thumbnail) {
            return Some(kept);
        }
    }
    None
}

/// The video's own picture, for a song listened to from the Search tab, fetched the moment it is
/// asked for (thumbnailAhead): it has no catalogue's sleeve, and the seconds of its download are
/// time enough to have the video's as a file when the song is stored.
pub fn thumbnail_ahead(video: &Value) {
    let known = thumbnails(video);
    if known.iter().any(|t| artwork::kept_in(&places::artwork(), t).is_some()) {
        return;
    }
    let first = known[0].clone();
    in_background(first, move || {
        for thumbnail in known {
            if artwork::download(&thumbnail).is_ok() {
                break;
            }
        }
    });
}

/// The video's own picture where it has already been made a file (thumbnailKept).
pub fn thumbnail_kept(video: &Value) -> Option<PathBuf> {
    thumbnails(video).iter().find_map(|t| artwork::kept_in(&places::artwork(), t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hopped(address: &str) -> Option<String> {
        hop(&url::Url::parse(address).unwrap()).map(|u| u.to_string())
    }

    #[test]
    fn a_sleeve_comes_only_from_its_own_places_and_never_in_the_clear() {
        assert_eq!(hopped("https://coverartarchive.org/release/x/front-250").as_deref(), Some("https://coverartarchive.org/release/x/front-250"));
        // A hop over plain http to one of the archive's machines is asked over https.
        assert_eq!(hopped("http://ia800100.us.archive.org/1/items/x.jpg").as_deref(), Some("https://ia800100.us.archive.org/1/items/x.jpg"));
        assert_eq!(hopped("https://cdn-images.dzcdn.net/images/cover/x/250x250.jpg").is_some(), true);
        assert_eq!(hopped("https://example.com/x.jpg"), None);
        assert_eq!(hopped("https://coverartarchive.org:8443/x"), None);
        assert_eq!(hopped("https://me:secret@coverartarchive.org/x"), None);
        assert_eq!(hopped("ftp://archive.org/x"), None);
        assert_eq!(hopped("https://cdnt-preview.dzcdn.net/x.mp3"), None);
    }

    #[test]
    fn a_videos_pictures_are_the_one_it_was_found_with_then_youtubes() {
        let video = serde_json::json!({"id": "dQw4w9WgXcQ", "thumbnail": "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg"});
        assert_eq!(thumbnails(&video), vec!["https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg", "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"]);
        let bare = serde_json::json!({"id": "dQw4w9WgXcQ", "thumbnail": null});
        assert_eq!(thumbnails(&bare), vec!["https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"]);
    }
}
