//! What a downloaded file is tagged as (the phone's DownloadMetadata.kt), and who a video is of
//! and which song (ArtworkMatch.kt): conservative, since an unrelated name or cover is worse than
//! the video's own. Read from what yt-dlp says of the video (`track`, `artist`, `album`,
//! `title`, `channel`, `uploader`), which `innertube::info` makes as yt-dlp does.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

/// The tags a file is given: the song's name, whose it is (empty where nothing says), and the
/// record it is on (empty where nothing says).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
}

fn value<'a>(json: &'a Value, key: &str) -> &'a str {
    json.get(key).and_then(Value::as_str).map_or("", str::trim)
}

/// A field with its control characters made spaces (DownloadMetadata.text).
fn text(json: &Value, key: &str) -> String {
    let raw = json.get(key).and_then(Value::as_str).unwrap_or("");
    raw.chars().map(|c| if (c as u32) < 0x20 { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// What a video's title says about the upload rather than the song (ArtworkMatch's `packaging`).
const PACKAGING: &[&str] = &[
    "official", "music", "video", "audio", "lyric", "lyrics", "visualizer", "visualiser", "hd", "hq", "4k", "mv", "explicit", "with",
    "full", "song", "clip", "videoclip", "remastered", "remaster",
];
const STRONG: &[&str] = &["official", "video", "audio", "lyric", "lyrics", "visualizer", "visualiser", "hd", "hq", "4k", "mv", "explicit", "videoclip"];

static M_SLASH_V: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bm\s*/\s*v\b").unwrap());
static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[\[(]([^\])]*)[\])]").unwrap());
static KEPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?\S)((?:\s*\([^)]*\))+)\s*$").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static SPACE_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—]\s+").unwrap());
static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{M}+").unwrap());
static NOT_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
static GUEST_NOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*[\[(](?:feat\.?|ft\.?|featuring|with)\s[^\])]*[\])]").unwrap());
static GUEST_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+(?:feat\.?|ft\.?|featuring)\s.*$").unwrap());
static CREDIT_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*(?:&|,|\s+x\s+|\s+feat\.?\s+|\s+ft\.?\s+|\s+featuring\s+)\s*").unwrap());

/// A name as two are compared: lower case, `ı` as `i`, without its accents, words only.
fn fold(value: &str) -> String {
    let lower = value.to_lowercase().replace('ı', "i");
    let bare: String = lower.nfd().collect();
    let bare = MARKS.replace_all(&bare, "");
    NOT_WORDS.replace_all(&bare, " ").trim().to_string()
}

fn packaging_only(note: &str) -> bool {
    let joined = M_SLASH_V.replace_all(note, "mv");
    let words: Vec<String> = fold(&joined).split(' ').filter(|w| !w.trim().is_empty()).map(str::to_string).collect();
    !words.is_empty() && words.iter().all(|w| PACKAGING.contains(&w.as_str())) && words.iter().any(|w| STRONG.contains(&w.as_str()))
}

fn without_trailing_note(text: &str) -> String {
    let words: Vec<&str> = SPACE_RUN.split(text.trim()).collect();
    let mut cut = words.len();
    while cut > 1 && PACKAGING.contains(&fold(words[cut - 1]).as_str()) {
        cut -= 1;
    }
    while cut < words.len() && fold(words[cut]) == "song" {
        cut += 1;
    }
    let run: Vec<String> = words[cut..].iter().map(|w| fold(w)).collect();
    if !run.is_empty() && run.iter().any(|w| STRONG.contains(&w.as_str())) { words[..cut].join(" ") } else { text.trim().to_string() }
}

/// A video's title without what it says about the upload (clean).
fn clean(title: &str) -> String {
    let noted = NOTE.replace_all(title, |found: &regex::Captures| {
        if packaging_only(&found[1]) { String::new() } else { found[0].to_string() }
    });
    let noted = noted.trim();
    let cleaned = match KEPT.captures(noted) {
        Some(kept) => format!("{}{}", without_trailing_note(&kept[1]), &kept[2]),
        None => without_trailing_note(noted),
    };
    let cleaned = SPACES.replace_all(&cleaned, " ").trim().to_string();
    if cleaned.is_empty() { title.trim().to_string() } else { cleaned }
}

/// Who a video is of and which song (identity): its music credits where YouTube has them, a
/// Topic channel's artist, or `Artist - Song` in its title; none where nothing says.
pub fn identity(info: &Value) -> Option<(String, String)> {
    let title = if value(info, "track").is_empty() { value(info, "title") } else { value(info, "track") };
    let artist = value(info, "artist");
    if !artist.is_empty() && !title.is_empty() {
        let parts: Vec<&str> = DASH.splitn(title, 2).collect();
        let song = if parts.len() == 2 && fold(parts[0]) == fold(artist) { parts[1] } else { title };
        return Some((artist.to_string(), clean(song)));
    }
    let channel = if value(info, "channel").is_empty() { value(info, "uploader") } else { value(info, "channel") };
    if let Some(name) = channel.strip_suffix(" - Topic")
        && !title.is_empty()
    {
        return Some((name.to_string(), clean(title)));
    }
    let split: Vec<&str> = DASH.splitn(title, 2).collect();
    if split.len() == 2 && split.iter().all(|part| !part.trim().is_empty()) {
        return Some((split[0].trim().to_string(), clean(split[1])));
    }
    None
}

fn without_guests(title: &str) -> String {
    let once = GUEST_NOTE.replace_all(title, "");
    GUEST_TAIL.replace_all(&once, "").to_string()
}

fn first_credited(artist: &str) -> String {
    CREDIT_SPLIT.split(artist).next().unwrap_or("").to_string()
}

/// Whether a catalogue's [entry] (Apple's `artistName`, `trackName`) is the song [identity]
/// names: the same artist, or the first credited, and the same song, guests aside (matches).
pub fn matches(identity: &(String, String), entry: &Value) -> bool {
    let artist = fold(&identity.0);
    let song = fold(&identity.1);
    if artist.is_empty() || song.is_empty() {
        return false;
    }
    let credited = value(entry, "artistName");
    (fold(credited) == artist || fold(&first_credited(credited)) == artist) && fold(&without_guests(value(entry, "trackName"))) == song
}

/// What the file is tagged as before any catalogue is asked (prepare): the music credits where
/// the video has them, a Topic channel's, the title otherwise, and no artist where nothing says.
pub fn prepare(info: &Value) -> Meta {
    let channel = if text(info, "channel").is_empty() { text(info, "uploader") } else { text(info, "channel") };
    let music_credits = !text(info, "artist").is_empty() || channel.ends_with(" - Topic");
    let identity = if music_credits { identity(info) } else { None };
    let title = match &identity {
        Some((_, song)) => song.clone(),
        None if !text(info, "track").is_empty() => text(info, "track"),
        None => text(info, "title"),
    };
    Meta {
        title: if title.is_empty() { "YouTube audio".into() } else { title },
        artist: identity.map(|(artist, _)| artist).unwrap_or_default(),
        album: text(info, "album"),
    }
}

/// [entry] from a catalogue taken for the file where it is the song (applyCatalogue): its names,
/// and its record where it names one.
pub fn apply_catalogue(info: &Value, meta: &mut Meta, entry: &Value) -> bool {
    let Some(identity) = identity(info) else { return false };
    if !matches(&identity, entry) {
        return false;
    }
    meta.title = text(entry, "trackName");
    meta.artist = text(entry, "artistName");
    let album = text(entry, "collectionName");
    if !album.is_empty() {
        meta.album = album;
    }
    true
}

#[cfg(test)]
mod tests {
    //! The phone's ArtworkMatchTest.kt and DownloadMetadataTest.kt, case for case.
    use super::*;
    use serde_json::json;

    fn pair(a: &str, b: &str) -> Option<(String, String)> {
        Some((a.into(), b.into()))
    }

    #[test]
    fn prefers_music_credits_over_uploader() {
        assert_eq!(identity(&json!({"artist": "Artist", "track": "Song", "title": "Upload title", "channel": "Fan"})), pair("Artist", "Song"));
    }

    #[test]
    fn parses_video_title_and_topic_but_does_not_assume_uploader_is_performer() {
        assert_eq!(identity(&json!({"title": "Artist - Song (Official Video)"})), pair("Artist", "Song"));
        assert_eq!(identity(&json!({"title": "Song", "channel": "Artist - Topic"})), pair("Artist", "Song"));
        assert_eq!(identity(&json!({"title": "Song", "channel": "Uploader"})), None);
        assert_eq!(identity(&json!({"title": null})), None);
    }

    #[test]
    fn rejects_other_artists_and_different_versions() {
        let wanted = ("Şarkıcı".to_string(), "Şarkı".to_string());
        assert!(matches(&wanted, &json!({"artistName": "Şarkıcı", "trackName": "Şarkı"})));
        assert!(!matches(&wanted, &json!({"artistName": "Someone else", "trackName": "Şarkı"})));
        assert!(!matches(&wanted, &json!({"artistName": "Şarkıcı", "trackName": "Şarkı (Live)"})));
    }

    #[test]
    fn cleans_what_is_about_the_upload_wherever_it_is() {
        assert_eq!(identity(&json!({"title": "Artist - Song with lyrics"})), pair("Artist", "Song"));
        assert_eq!(identity(&json!({"title": "Artist - Song Official Video (Live)"})), pair("Artist", "Song (Live)"));
        assert_eq!(identity(&json!({"title": "Artist - Song [Official Music Video] (HD)"})), pair("Artist", "Song"));
        assert_eq!(identity(&json!({"title": "Artist - Video Games"})), pair("Artist", "Video Games"));
        assert_eq!(identity(&json!({"title": "Artist - Sad Song (Lyrics)"})), pair("Artist", "Sad Song"));
    }

    #[test]
    fn takes_guests_and_shared_credits_as_the_same_song() {
        let wanted = ("Artist".to_string(), "Song".to_string());
        assert!(matches(&wanted, &json!({"artistName": "Artist", "trackName": "Song (feat. Guest)"})));
        assert!(matches(&wanted, &json!({"artistName": "Artist & Guest", "trackName": "Song"})));
        assert!(matches(&wanted, &json!({"artistName": "Artist, Guest", "trackName": "Song"})));
        assert!(!matches(&wanted, &json!({"artistName": "Artist", "trackName": "Song (Remix)"})));
        assert!(!matches(&wanted, &json!({"artistName": "Guest & Artist", "trackName": "Song"})));
    }

    #[test]
    fn music_credits_remove_artist_prefix_and_presentation_labels() {
        let meta = prepare(&json!({"title": "Artist - Song (Official Music Video)", "artist": "Artist", "uploader": "Label"}));
        assert_eq!(meta.title, "Song");
        assert_eq!(meta.artist, "Artist");
    }

    #[test]
    fn structured_track_credits_win_and_versions_survive() {
        let meta = prepare(&json!({"title": "Promo", "track": "Song (Live)", "artist": "Artist", "album": "Live Album"}));
        assert_eq!(meta.title, "Song (Live)");
        assert_eq!(meta.album, "Live Album");
    }

    #[test]
    fn topic_artist_is_not_taken_from_a_dash_inside_the_song() {
        let meta = prepare(&json!({"title": "Song - Part Two", "channel": "Artist - Topic"}));
        assert_eq!(meta.title, "Song - Part Two");
        assert_eq!(meta.artist, "Artist");
    }

    #[test]
    fn uploader_and_unverified_title_are_not_artist_credits() {
        let meta = prepare(&json!({"title": "Something - A random upload", "uploader": "Fan Channel"}));
        assert_eq!(meta.artist, "");
        assert_eq!(meta.title, "Something - A random upload");
    }

    #[test]
    fn catalogue_confirmation_separates_title_artist_and_album() {
        let info = json!({"title": "Artist - Song (Official Video)"});
        let mut meta = prepare(&info);
        assert!(apply_catalogue(&info, &mut meta, &json!({"trackName": "Song", "artistName": "Artist", "collectionName": "Album"})));
        assert_eq!(meta, Meta { title: "Song".into(), artist: "Artist".into(), album: "Album".into() });
        assert!(!apply_catalogue(&info, &mut meta, &json!({"trackName": "Song", "artistName": "Wrong Artist"})));
        assert_eq!(meta.artist, "Artist");
    }
}
