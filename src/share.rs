//! A song shared, as the phone shares one (src/lib/share/song.ts, send.ts, ways.ts and
//! components/share/ShareMenu.tsx in the Android repo): as a link of the app's own, which opens
//! the song in Jukebox wherever it is installed and sends no file, the song riding after the `#`
//! where no server sees it; or as its file. A desktop has no share sheet: the link, under the
//! line that says what it is, is copied for pasting wherever it goes, and the file is shown in
//! its folder in the system's file manager, to be sent from there (the phone's "as a sound" and
//! "as a document" are its share sheet's).

pub mod foreign;

use base64::Engine;
use serde::Deserialize;
use serde_json::Value;

use crate::discover::variants::loose_song_key;
use crate::library::Track;
use crate::places;

/// Where the links live: the site's address, and the path the app takes for its own (SHARE_HOST,
/// SHARE_PATH).
const SHARE_HOST: &str = "jukeboxandroid.github.io";
const SHARE_PATH: &str = "/s";
/// How long a name may be in a link, in JavaScript's letters (UTF-16), so that a link is never
/// longer than a message wants (LONGEST).
const LONGEST: usize = 200;
/// What rides after the `#`, by the version before its dot: the second, parts one after another;
/// the first, a little table, still read (VERSION, FIRST).
const VERSION: &str = "2";
const FIRST: &str = "v1";
/// Between the parts of the second: the unit separator, in no name (APART).
const APART: char = '\u{1f}';

/// What a song is, as far as a link says (SharedSong).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedSong {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// How long it is, in whole seconds, none where not known.
    pub duration_sec: Option<f64>,
    /// The YouTube video it came from, where it came from one.
    pub video: Option<String>,
}

/// What a song of the library is, as a link says it (sharedSongOf).
pub fn shared_song_of(track: &Track) -> SharedSong {
    SharedSong {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_sec: (track.duration_sec > 0.).then_some(track.duration_sec),
        video: None,
    }
}

/// [text] trimmed as JavaScript trims, and cut at [LONGEST] of its UTF-16 letters; none where
/// nothing is left (clip).
fn clip(text: Option<&str>) -> Option<String> {
    let trimmed = text?.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    if trimmed.is_empty() {
        return None;
    }
    let mut units = 0;
    Some(
        trimmed
            .chars()
            .take_while(|c| {
                units += c.len_utf16();
                units <= LONGEST
            })
            .collect(),
    )
}

/// Whether [video] is a YouTube video's id, as the phone checks one (`^[\w-]{6,20}$`).
fn is_video(video: &str) -> bool {
    (6..=20).contains(&video.len()) && video.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The link for [song] (linkFor): its title, its artist, its length and its video, apart, what is
/// not known at the end left off, as base64 that can stand in an address. Its album does not go.
pub fn link_for(song: &SharedSong) -> String {
    let length = song.duration_sec.filter(|&seconds| seconds > 0.).map(|seconds| (crate::text::js_round(seconds) as i64).to_string());
    let video = song.video.as_deref().filter(|video| is_video(video)).unwrap_or("");
    let mut parts: Vec<String> = [clip(Some(&song.title)).unwrap_or_default(), clip(song.artist.as_deref()).unwrap_or_default(), length.unwrap_or_default(), video.to_string()]
        .into_iter()
        .map(|part| part.replace(APART, " "))
        .collect();
    while parts.len() > 1 && parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    let code = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(parts.join(&APART.to_string()));
    format!("https://{SHARE_HOST}{SHARE_PATH}#{VERSION}.{code}")
}

/// The line a link goes out under: what it is, to be read before it is tapped (lineFor).
pub fn line_for(song: &SharedSong) -> String {
    match song.artist.as_deref() {
        Some(artist) if !artist.is_empty() => format!("{} — {artist}", song.title),
        _ => song.title.clone(),
    }
}

/// What a link of the app's own goes out as: the line, and the link under it (shareSongLink).
pub fn message_for(song: &SharedSong) -> String {
    format!("{}\n{}", line_for(song), link_for(song))
}

/// The song a link is of, none for one that is not a song's link of this app or says nothing
/// that can be read (songOfLink): whatever is in it checked as it is read, a link being anyone's.
pub fn song_of_link(link: &str) -> Option<SharedSong> {
    static FORM: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?is)^https?://([^/?#]+)(/[^?#]*)?[^#]*#(.*)$").expect("the link's form"));
    let found = FORM.captures(link.trim())?;
    if found[1].to_lowercase() != SHARE_HOST {
        return None;
    }
    let path = found.get(2).map_or("", |path| path.as_str()).trim_end_matches('/');
    if path.to_lowercase() != SHARE_PATH {
        return None;
    }
    song_of_code(&found[3])
}

/// A number as JavaScript's Number() reads a part of the second kind, spaces round it let be;
/// none for what is no number.
fn js_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() { Some(0.) } else { text.parse().ok() }
}

/// The song the part after a link's `#` is of (songOfCode).
pub fn song_of_code(code: &str) -> Option<SharedSong> {
    let mut parts = code.split('.');
    let (version, body) = (parts.next()?, parts.next()?);
    if body.is_empty() || (version != VERSION && version != FIRST) {
        return None;
    }
    let standard = body.replace('-', "+").replace('_', "/");
    let forgiving = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
    );
    let text = String::from_utf8(forgiving.decode(standard).ok()?).ok()?;
    let wire: Value = if version == VERSION {
        let mut each = text.split(APART);
        let (t, a, d, y) = (each.next(), each.next(), each.next(), each.next());
        let mut wire = serde_json::Map::new();
        for (key, part) in [("t", t), ("a", a), ("y", y)] {
            if let Some(part) = part {
                wire.insert(key.into(), part.into());
            }
        }
        if let Some(d) = d.filter(|d| !d.is_empty()) {
            // Number() of what is no number is NaN, which no length is.
            wire.insert("d".into(), js_number(d).map_or(Value::Null, |d| serde_json::Number::from_f64(d).map_or(Value::Null, Value::Number)));
        }
        Value::Object(wire)
    } else {
        serde_json::from_str(&text).ok()?
    };
    let Value::Object(wire) = wire else { return None };
    let words = |key: &str| clip(wire.get(key).and_then(Value::as_str));
    let title = words("t")?;
    let duration = wire.get("d").and_then(Value::as_f64).filter(|&d| d.is_finite() && d > 0. && d < 24. * 3600.);
    Some(SharedSong {
        title,
        artist: words("a"),
        album: words("l"),
        duration_sec: duration.map(crate::text::js_round),
        video: wire.get("y").and_then(Value::as_str).filter(|video| is_video(video)).map(String::from),
    })
}

/// How near a song of the library is to the one shared (Likeness): the same, or another cut of
/// it at another length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Likeness {
    Same,
    Version,
}

/// How far apart two lengths may be for one song: a second or two either way for the silence at
/// the ends (SAME_LENGTH_SEC).
const SAME_LENGTH_SEC: f64 = 3.;

/// The songs of [library] that are [song], the likeliest first (matchesOf): the same song by the
/// same artist, of the same length where both say (`Same`), or of another (`Version`); the same
/// title as written before one that is only the same once its notes are off. Nothing for a song
/// with no artist: a title alone is a likeness of too many songs.
pub fn matches_of<'a>(song: &SharedSong, library: &'a [Track]) -> Vec<(&'a Track, Likeness)> {
    let Some(artist) = song.artist.as_deref().filter(|artist| !artist.is_empty()) else { return Vec::new() };
    let key = loose_song_key(&song.title, Some(artist));
    let exact = crate::text::fold_for_match(&song.title);
    let mut found: Vec<(&Track, Likeness, u8)> = library
        .iter()
        .filter(|track| {
            track.artist.as_deref().is_some_and(|by| !by.is_empty() && loose_song_key(&track.title, Some(by)) == key)
        })
        .map(|track| {
            let near = song.duration_sec.is_none_or(|seconds| (track.duration_sec - seconds).abs() <= SAME_LENGTH_SEC);
            let rank = if near { 0 } else { 2 } + u8::from(crate::text::fold_for_match(&track.title) != exact);
            (track, if near { Likeness::Same } else { Likeness::Version }, rank)
        })
        .collect();
    // Stable, as JavaScript's sort is: the library's order among the equally likely.
    found.sort_by_key(|(_, _, rank)| *rank);
    found.into_iter().map(|(track, likeness, _)| (track, likeness)).collect()
}

/// How songs can go from here (shareWays): a link for a single song that is not a tape (a
/// recording of somebody's own is in nobody else's library), its file shown where it is one of
/// the library's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Link,
    File,
}

pub fn ways(tracks: &[Track], tape: impl Fn(&Track) -> bool) -> Vec<Way> {
    let mut ways = Vec::new();
    if let [one] = tracks {
        if !tape(one) {
            ways.push(Way::Link);
        }
    }
    // Several, as the phone hands several files on at once: shown chosen together.
    if tracks.iter().any(|track| track.path.is_file()) {
        ways.push(Way::File);
    }
    ways
}

/// Whether [track] (a tape where [tape]) can be shared some way, for its menu to offer it.
pub fn shareable(track: &Track, tape: bool) -> bool {
    !ways(std::slice::from_ref(track), |_| tape).is_empty()
}

pub fn db_root() -> String {
    crate::db::open(&places::database()).map(|shared| places::root(&shared)).unwrap_or_default()
}

thread_local! {
    /// The clipboard, held for as long as the app runs: on X11 what was copied is handed out by
    /// whoever holds it, and would go with it.
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

/// What the system's clipboard holds as text, where it holds any (a link pasted onto the window).
pub fn paste() -> Option<String> {
    CLIPBOARD.with(|held| {
        let mut held = held.borrow_mut();
        if held.is_none() {
            *held = arboard::Clipboard::new().ok();
        }
        held.as_mut().and_then(|clipboard| clipboard.get_text().ok())
    })
}

/// [text] put on the system's clipboard; whether it went.
pub fn copy(text: &str) -> bool {
    CLIPBOARD.with(|held| {
        let mut held = held.borrow_mut();
        if held.is_none() {
            *held = arboard::Clipboard::new().ok();
        }
        held.as_mut().is_some_and(|clipboard| clipboard.set_text(text.to_string()).is_ok())
    })
}

/// [paths] shown in their folder by the system's file manager, chosen there where it can be
/// (freedesktop's FileManager1, which takes several; Explorer's /select and the Finder's reveal,
/// the first of them), else the first one's folder opened.
pub fn show_files(paths: Vec<std::path::PathBuf>) {
    std::thread::spawn(move || {
        if !reveal(&paths) {
            if let Some(folder) = paths.first().and_then(|path| path.parent()) {
                let _ = open::that_detached(folder);
            }
        }
    });
}

#[cfg(target_os = "linux")]
fn reveal(paths: &[std::path::PathBuf]) -> bool {
    let uris: Vec<String> = paths.iter().filter_map(|path| url::Url::from_file_path(path).ok()).map(|uri| uri.to_string()).collect();
    if uris.is_empty() {
        return false;
    }
    let Ok(bus) = dbus::blocking::Connection::new_session() else { return false };
    let manager = bus.with_proxy("org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", std::time::Duration::from_secs(5));
    manager.method_call::<(), _, _, _>("org.freedesktop.FileManager1", "ShowItems", (uris, "")).is_ok()
}

#[cfg(target_os = "windows")]
fn reveal(paths: &[std::path::PathBuf]) -> bool {
    let Some(path) = paths.first() else { return false };
    let mut select = std::ffi::OsString::from("/select,");
    select.push(path);
    std::process::Command::new("explorer").arg(select).spawn().is_ok()
}

#[cfg(target_os = "macos")]
fn reveal(paths: &[std::path::PathBuf]) -> bool {
    let Some(path) = paths.first() else { return false };
    std::process::Command::new("open").arg("-R").arg(path).spawn().is_ok()
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn reveal(_paths: &[std::path::PathBuf]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(value: &Value) -> SharedSong {
        serde_json::from_value(value.clone()).unwrap()
    }

    /// Links made and read as the phone makes and reads them (data/share.json): any writing, what
    /// is not known left off, names cut short, a length and a video only where they are what they
    /// say; the address as a chat may hand it, the first kind of link, and what is no song's link.
    #[test]
    fn links_as_the_phone_does() {
        let data: Value = serde_json::from_str(include_str!("../data/share.json")).unwrap();
        for case in data["links"].as_array().unwrap() {
            let made = song(&case[0]);
            assert_eq!(link_for(&made), case[1].as_str().unwrap(), "{}", case[0]);
            assert_eq!(line_for(&made), case[2].as_str().unwrap());
        }
        for case in data["read"].as_array().unwrap() {
            let read = song_of_link(case[0].as_str().unwrap());
            let phone = (!case[1].is_null()).then(|| song(&case[1]));
            assert_eq!(read, phone, "{}", case[0]);
        }
    }

    fn track(id: &str, title: &str, artist: Option<&str>, seconds: f64) -> Track {
        Track {
            genre: None,
            id: id.into(),
            path: Default::default(),
            filename: String::new(),
            folder: String::new(),
            title: title.into(),
            artist: artist.map(String::from),
            album: None,
            album_artist: None,
            track: None,
            duration_sec: seconds,
            size: 0,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        }
    }

    /// The songs of a library a song shared is, as the phone's matchesOf finds them
    /// (data/shared.json): the same, another cut, a remaster and a guest as the same song, a
    /// concert as another, nobody's never; and each song's key (looseSongKey).
    #[test]
    fn finds_shared_songs_as_the_phone_does() {
        let data: Value = serde_json::from_str(include_str!("../data/shared.json")).unwrap();
        let library: Vec<Track> = data["library"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| track(t["id"].as_str().unwrap(), t["title"].as_str().unwrap(), t["artist"].as_str(), t["durationSec"].as_f64().unwrap()))
            .collect();
        for case in data["keys"].as_array().unwrap() {
            assert_eq!(loose_song_key(case[0].as_str().unwrap(), case[1].as_str()), case[2].as_str().unwrap(), "{case}");
        }
        for case in data["matches"].as_array().unwrap() {
            let shared = song(&case[0]);
            let found: Vec<(String, &str)> = matches_of(&shared, &library)
                .into_iter()
                .map(|(track, likeness)| (track.id.clone(), if likeness == Likeness::Same { "same" } else { "version" }))
                .collect();
            let phone: Vec<(String, &str)> =
                case[1].as_array().unwrap().iter().map(|m| (m[0].as_str().unwrap().to_string(), m[1].as_str().unwrap())).collect();
            assert_eq!(found, phone, "{}", case[0]);
        }
    }

    /// The words of the ways a song is shared that are the desktop's own, in every language.
    #[test]
    fn says_its_own_ways() {
        for key in ["showFile", "showFileDetail", "linkCopied", "notCopied"] {
            assert_ne!(crate::words::own(key), key);
        }
    }
}
