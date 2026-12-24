//! A song another app's link is to, opened as one of the app's own links is (the phone's
//! share/foreign.ts): a song on YouTube Music or Spotify, its link pasted or given
//! to the app, is found in the library on the same page (SharedSongPage). Songs alone for now; a
//! record, a list or an artist is said to be nothing the app can open yet. Which song it is is
//! asked of them as they say it to anyone: YouTube by its video's title and channel (its oEmbed),
//! Spotify by the tags its track's page carries for whoever links it.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::SharedSong;
use crate::web::{self, Failure, Pacer};

/// What a link of theirs is to (ForeignLink).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForeignLink {
    YouTube { video: String },
    Spotify { track: String },
    /// A link of theirs, but to a record, a list, an artist or a show rather than a song.
    Unsupported { service: &'static str },
}

impl ForeignLink {
    /// The service the link is of, by the name it goes by.
    pub fn service(&self) -> &'static str {
        match self {
            ForeignLink::YouTube { .. } => "YouTube",
            ForeignLink::Spotify { .. } => "Spotify",
            ForeignLink::Unsupported { service } => service,
        }
    }
}

const YOUTUBE_HOSTS: [&str; 4] = ["music.youtube.com", "www.youtube.com", "youtube.com", "m.youtube.com"];

/// A video's id: eleven letters, figures, dashes or underscores (VIDEO_ID).
fn is_video(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A Spotify id: twenty-two letters and figures (SPOTIFY_ID).
fn is_spotify(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What [link] is a link to, where it is YouTube's or Spotify's; none for any other (foreignLink).
/// Read as a browser reads an address (WHATWG's, as the phone's `URL` and the `url` crate both do).
pub fn foreign_link(link: &str) -> Option<ForeignLink> {
    let url = url::Url::parse(link.trim()).ok()?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let parts: Vec<&str> = url.path_segments().map(|parts| parts.filter(|part| !part.is_empty()).collect()).unwrap_or_default();
    let video_or = |video: String| {
        if is_video(&video) { ForeignLink::YouTube { video } } else { ForeignLink::Unsupported { service: "YouTube" } }
    };
    if host == "youtu.be" {
        return Some(video_or(parts.first().map_or(String::new(), |part| part.to_string())));
    }
    if YOUTUBE_HOSTS.contains(&host.as_str()) {
        let video = if parts.first() == Some(&"watch") {
            url.query_pairs().find(|(key, _)| key == "v").map(|(_, value)| value.into_owned()).unwrap_or_default()
        } else {
            String::new()
        };
        return Some(video_or(video));
    }
    if host == "open.spotify.com" {
        // `/track/…`, or `/intl-tr/track/…` where Spotify names the country it was shared from.
        let track = parts.iter().position(|&part| part == "track").and_then(|at| parts.get(at + 1)).copied().unwrap_or("");
        return Some(if is_spotify(track) {
            ForeignLink::Spotify { track: track.to_string() }
        } else {
            ForeignLink::Unsupported { service: "Spotify" }
        });
    }
    None
}

/// The first address of YouTube's or Spotify's in [text], among whatever words a share carries
/// with it (foreignLinkIn).
pub fn foreign_link_in(text: &str) -> Option<&str> {
    text.split_whitespace().find(|word| {
        let lower = word.get(..8).unwrap_or(word).to_ascii_lowercase();
        (lower.starts_with("http://") || lower.starts_with("https://")) && foreign_link(word).is_some()
    })
}

/// The name a video would be the song of (the phone's nameOfVideo): its title read as a file's
/// is when it has no artist (`Artist - Title`, what is said about the upload and the guests taken
/// off), else the channel, without the ` - Topic` YouTube puts on the channels it makes and a
/// trailing VEVO.
pub fn name_of_video(title: &str, channel: &str) -> (String, String) {
    static TOPIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*-\s*Topic\s*$").expect("the phone's pattern"));
    let read = crate::identify::identify(title, None);
    let mut channel = TOPIC.replace(channel, "").into_owned();
    // `(?<=\S)VEVO$`: the regex crate has no look-behind, so the letter before is looked at here.
    if let Some(before) = channel.strip_suffix("VEVO") {
        if before.chars().last().is_some_and(|c| !c.is_whitespace()) {
            channel = before.to_string();
        }
    }
    let channel = channel.trim();
    let named = read.title.trim();
    let title = if named.is_empty() { title.trim() } else { named };
    let artist = read.artist.as_deref().map(str::trim).filter(|a| !a.is_empty()).unwrap_or(channel);
    (title.to_string(), artist.to_string())
}

/// The content of a page's `<meta>` of the property or name [key], its entities read; none where
/// it has none (metaOf).
fn meta_of(page: &str, key: &str) -> Option<String> {
    let tag = Regex::new(&format!(r#"(?i)<meta[^>]*(?:property|name)="{}"[^>]*>"#, regex::escape(key))).ok()?;
    static CONTENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)content="([^"]*)""#).expect("the phone's pattern"));
    let found = tag.find(page)?;
    let content = CONTENT.captures(found.as_str())?.get(1)?.as_str();
    let read = content
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let read = crate::text::trim_js(&read);
    (!read.is_empty()).then(|| read.to_string())
}

/// The song a Spotify track's page is of, from the tags it carries for anyone who links it
/// (spotifySong): its name, the artist, the record (the second of what its description says,
/// `Artist · Record · Song · 1975`) and its length.
pub fn spotify_song(page: &str) -> Option<SharedSong> {
    let name = meta_of(page, "og:title")?;
    let artist = meta_of(page, "music:musician_description");
    let album = meta_of(page, "og:description")
        .and_then(|said| said.split(" · ").nth(1).map(|part| crate::text::trim_js(part).to_string()))
        .filter(|album| !album.is_empty());
    // Number() of a page's figure: none where it says none, or nothing that is one.
    let seconds = meta_of(page, "music:duration").and_then(|said| said.parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 0.);
    Some(SharedSong {
        title: crate::text::plain_title(&name, artist.as_deref()),
        artist,
        album,
        duration_sec: seconds.map(crate::text::js_round),
        video: None,
    })
}

/// Each service asked no more than once a second, whoever asks.
static YOUTUBE: Pacer = Pacer::new(Duration::from_secs(1));
static SPOTIFY: Pacer = Pacer::new(Duration::from_secs(1));

/// The most of a page read: a track's page is some hundreds of kilobytes.
const PAGE_MOST: u64 = 4 << 20;

/// The song [link] is to, as YouTube or Spotify name it to anyone who asks (songOfForeign): none
/// where neither says; why not where they could not be asked. Blocking, on the asker's thread.
pub fn song_of_foreign(link: &ForeignLink) -> Result<Option<SharedSong>, Failure> {
    let never = || false;
    match link {
        ForeignLink::YouTube { video } => {
            YOUTUBE.turn(&never)?;
            let watch = format!("https://www.youtube.com/watch?v={video}");
            let said = web::get_json(&format!("https://www.youtube.com/oembed?url={}&format=json", web::encode(&watch)))?;
            let title = said["title"].as_str().unwrap_or("");
            if title.is_empty() {
                return Ok(None);
            }
            let (title, artist) = name_of_video(title, said["author_name"].as_str().unwrap_or(""));
            Ok(Some(SharedSong { title, artist: (!artist.is_empty()).then_some(artist), album: None, duration_sec: None, video: Some(video.clone()) }))
        }
        ForeignLink::Spotify { track } => {
            SPOTIFY.turn(&never)?;
            let page = web::get_page(&format!("https://open.spotify.com/track/{track}"), PAGE_MOST)?;
            Ok(spotify_song(&page))
        }
        ForeignLink::Unsupported { .. } => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/shared.json")).unwrap()
    }

    fn as_json(link: &Option<ForeignLink>) -> Value {
        match link {
            None => Value::Null,
            Some(ForeignLink::YouTube { video }) => serde_json::json!({ "kind": "youtube", "video": video }),
            Some(ForeignLink::Spotify { track }) => serde_json::json!({ "kind": "spotify", "track": track }),
            Some(ForeignLink::Unsupported { service }) => serde_json::json!({ "kind": "unsupported", "service": service }),
        }
    }

    /// Links read as the phone's foreignLink reads them (data/shared.json): YouTube's hosts, its
    /// short links, a video's id only where it is one, Spotify's tracks with or without a country,
    /// what is theirs but no song, and what is nobody's.
    #[test]
    fn reads_links_as_the_phone_does() {
        for case in data()["links"].as_array().unwrap() {
            let link = case[0].as_str().unwrap();
            assert_eq!(as_json(&foreign_link(link)), case[1], "{link:?}");
        }
        for case in data()["within"].as_array().unwrap() {
            let text = case[0].as_str().unwrap();
            assert_eq!(foreign_link_in(text), case[1].as_str(), "{text:?}");
        }
    }

    /// A Spotify page's tags, and a video's name and channel, read as the phone reads them.
    #[test]
    fn names_songs_as_the_phone_does() {
        for case in data()["spotify"].as_array().unwrap() {
            let phone: Option<SharedSong> = serde_json::from_value(case[1].clone()).unwrap();
            assert_eq!(spotify_song(case[0].as_str().unwrap()), phone, "{}", case[0]);
        }
        for case in data()["videos"].as_array().unwrap() {
            let (title, channel) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
            let named = name_of_video(title, channel);
            assert_eq!((named.0.as_str(), named.1.as_str()), (case[2]["title"].as_str().unwrap(), case[2]["artist"].as_str().unwrap()), "{title:?}");
        }
    }
}
