//! Which thirty seconds go with a song (the phone's discover/preview.ts).
//!
//! A song that is tapped and not yet here takes some seconds to fetch, and for those seconds there
//! was nothing to hear. Deezer serves thirty seconds of nearly every track to anybody, as an MP3
//! that starts the moment it is asked for, so the tap is answered with that and the song takes
//! over when it is in. What has to be got right is that it is the same song, and that is all this
//! file is: the asking is `deezer`'s and the playing the player's. Thirty seconds of the wrong
//! recording followed by the right one from the start would be worse than the silence it
//! replaced, so where it cannot be told there is no preview.

use std::sync::LazyLock;

use regex::Regex;

use super::deezer::DeezerTrack;
use super::songs::{SHOP_ID, is_shop_song};
use crate::credit::split_credit;
use crate::text::{fold_for_match, js_length, trim_js};

static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?i-u:[0-9a-f]{1,12})$").expect("a hex number"));

/// The number Deezer knows a song by, for a song that came from Deezer; None for any other
/// (shopTrackOf).
pub fn shop_track_of(song_id: &str) -> Option<i64> {
    if !is_shop_song(song_id) {
        return None;
    }
    let hex = &song_id[SHOP_ID.len()..];
    if !HEX.is_match(hex) {
        return None;
    }
    i64::from_str_radix(hex, 16).ok().filter(|track| *track > 0)
}

static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("spaces"));

/// What is typed into Deezer's search for a song known by its name (previewQuery): the first
/// name of the credit and the title, no longer than the phone's two hundred.
pub fn preview_query(artist: &str, title: &str) -> String {
    let lead = split_credit(Some(artist), None).into_iter().next().unwrap_or_else(|| artist.to_string());
    let asked = format!("{lead} {title}");
    let words = SPACES.replace_all(&asked, " ");
    let words = trim_js(&words);
    // `slice(0, 200)` counts UTF-16 units; a letter is never cut in two here.
    let mut units = 0;
    let mut end = 0;
    for letter in words.chars() {
        units += letter.len_utf16();
        if units > 200 {
            break;
        }
        end += letter.len_utf8();
    }
    words[..end].to_string()
}

/// How far a track's length may be from the song's and still be the same recording. A live take
/// or an edit is rarely this near (SAME_LENGTH_SEC).
pub const SAME_LENGTH_SEC: f64 = 4.;

/// The track of [tracks] that is the song, or None where none certainly is (pickPreview): the
/// same title, letter for letter once folded, with or without whatever the track carries in
/// brackets; the same artist, the one the track is filed under being one of the names in the
/// song's credit or the whole of it; and the same length within a few seconds wherever the
/// song's is known, where it is not a track that says it is a version of something not taken on
/// trust. The first that passes, in Deezer's order, its best match first.
pub fn pick_preview<'a>(artist: &str, title: &str, duration_sec: Option<f64>, tracks: &'a [DeezerTrack]) -> Option<&'a DeezerTrack> {
    let title = fold_for_match(title);
    let mut names: Vec<String> = vec![fold_for_match(artist)];
    names.extend(split_credit(Some(artist), None).iter().map(|name| fold_for_match(name)));
    names.retain(|name| !name.is_empty());
    if title.is_empty() || names.is_empty() {
        return None;
    }
    let known = |seconds: Option<f64>| seconds.filter(|s| *s != 0. && !s.is_nan());
    tracks.iter().find(|track| {
        if track.preview.as_deref().is_none_or(str::is_empty) {
            return false;
        }
        let full = fold_for_match(&track.title);
        let short = fold_for_match(&track.short);
        if full != title && short != title {
            return false;
        }
        if !names.contains(&fold_for_match(&track.artist_name)) {
            return false;
        }
        match (known(duration_sec), known(track.duration_sec)) {
            (Some(song), Some(heard)) => (song - heard).abs() <= SAME_LENGTH_SEC,
            // No length to hold it to, and it is some version of the song: not sure enough.
            _ => full == title && track.version.is_empty(),
        }
    })
}

static PREVIEW_HOST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?i-u:https://cdn[a-z]?-preview(-[0-9a-f]{1,2})?\.dzcdn\.net/)").expect("a preview's host"));

/// Whether [address] is one a preview is served from: `https`, on one of Deezer's preview hosts
/// (isPreviewAddress). The player holds it to the same before it plays anything; this is so that
/// an address that would be refused there is not asked for at all.
pub fn is_preview_address(address: Option<&str>) -> bool {
    address.is_some_and(|address| !address.is_empty() && js_length(address) <= 2000 && PREVIEW_HOST.is_match(address))
}
