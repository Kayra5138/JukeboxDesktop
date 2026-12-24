//! Podcasts as the app keeps them (the phone's podcasts/episodes.ts): what a feed says, and an
//! episode turned into a download of a tape. Nothing here reads anything, so it is tested
//! against the phone's own outputs (data/podcasts/episodes.json); store.rs keeps, refresh.rs looks.

use std::sync::LazyLock;

use chrono::{Datelike, TimeZone};
use regex::Regex;
use serde_json::{Value, json};

/// A show, as its feed describes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Show {
    pub title: String,
    pub author: Option<String>,
    pub image: Option<String>,
    pub summary: Option<String>,
    pub link: Option<String>,
}

/// An episode, as its feed describes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Episode {
    pub guid: String,
    pub title: String,
    pub url: String,
    pub published_at: Option<i64>,
    pub duration_sec: Option<f64>,
    pub image: Option<String>,
    pub summary: Option<String>,
    /// Where its chapters are, as the feed's `podcast:chapters` has them.
    pub chapters_url: Option<String>,
    /// Where what is said in it is written out, and in what form (`podcast:transcript`).
    pub transcript_url: Option<String>,
    pub transcript_type: Option<String>,
}

/// A picture's address as https (securePicture): a podcast's are often still given as http,
/// which the app does not fetch, and nearly every host gives the same over https.
pub fn secure_picture(address: Option<&str>) -> Option<String> {
    let address = address.filter(|a| !a.is_empty())?;
    Some(if address.len() >= 7 && address[..7].eq_ignore_ascii_case("http://") { format!("https://{}", &address[7..]) } else { address.to_string() })
}

static YOUTUBE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://(www\.|m\.|music\.)?youtube\.com/").expect("YouTube"));
static CHANNEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://[^/]+/(@|channel/|c/|user/)").expect("a channel"));
static VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").expect("a video"));
static FEED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^https?://\S+$").expect("a feed"));

/// Whether [address] is YouTube's: a channel followed as a show (isYouTubeAddress).
pub fn is_youtube_address(address: &str) -> bool {
    YOUTUBE.is_match(address.trim())
}

/// Whether [address] is a YouTube channel's page rather than a video's or a list's (isChannelAddress).
pub fn is_channel_address(address: &str) -> bool {
    is_youtube_address(address) && CHANNEL.is_match(address.trim())
}

/// Whether [text] is a feed's address rather than words to search for (isFeedAddress).
pub fn is_feed_address(text: &str) -> bool {
    FEED.is_match(text.trim())
}

/// The video an episode of a YouTube channel is, by its id; none for a podcast's (videoOf).
fn video_of<'a>(feed_url: &str, guid: &'a str) -> Option<&'a str> {
    (is_youtube_address(feed_url) && VIDEO.is_match(guid)).then_some(guid)
}

/// A number as JavaScript's `toString(36)` writes it.
fn base36(mut value: u32) -> String {
    if value == 0 {
        return "0".into();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(char::from_digit(value % 36, 36).expect("a digit"));
        value /= 36;
    }
    digits.iter().rev().collect()
}

/// An episode's name in the download queue (episodeId), which is how whether it has been fetched
/// is known: the same for the same episode of the same feed every time, nothing like a video's.
/// FNV-1a twice over, by UTF-16 units as JavaScript's `charCodeAt` reads them. A channel's video
/// is known by its own id, as YouTube's downloads are.
pub fn episode_id(feed_url: &str, guid: &str) -> String {
    if let Some(video) = video_of(feed_url, guid) {
        return video.to_string();
    }
    let mut a: u32 = 0x811c_9dc5;
    let mut b: u32 = 0x0100_0193;
    for code in format!("{feed_url}\n{guid}").encode_utf16() {
        a = (a ^ code as u32).wrapping_mul(0x0100_0193);
        b = (b ^ code as u32).wrapping_mul(0x5bd1_e995);
    }
    format!("pod-{}{}", base36(a), base36(b))
}

/// A day as `2026-10-27` in the computer's own time: what an episode's file is named by, ahead
/// of its title (dayOf).
pub fn day_of(ms: i64) -> String {
    day_in(ms, &chrono::Local)
}

pub fn day_in<Tz: TimeZone>(ms: i64, zone: &Tz) -> String {
    let date = zone.timestamp_millis_opt(ms).earliest().map(|d| d.date_naive()).unwrap_or_default();
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// An episode as a download (episodeVideo): a file fetched as it is, from its own address, into
/// the folder of the Tapes folder named after the show; its file named by the day it came out,
/// so that the show's episodes stand in the order they were made and play on in that order. A
/// channel's video is fetched as YouTube's are.
pub fn episode_video(feed_url: &str, show: &Show, episode: &Episode) -> Value {
    episode_video_in(feed_url, show, episode, &chrono::Local)
}

pub fn episode_video_in<Tz: TimeZone>(feed_url: &str, show: &Show, episode: &Episode, zone: &Tz) -> Value {
    let video = video_of(feed_url, &episode.guid);
    let mut made = json!({
        "id": episode_id(feed_url, &episode.guid),
        "title": episode.title,
        "channel": show.author.clone().filter(|a| !a.is_empty()).unwrap_or_else(|| show.title.clone()),
        "thumbnail": episode.image.clone().filter(|i| !i.is_empty()).or_else(|| show.image.clone()),
        "duration": episode.duration_sec,
    });
    match video {
        Some(video) => made["url"] = json!(format!("https://www.youtube.com/watch?v={video}")),
        None => {
            made["url"] = json!(episode.url);
            made["direct"] = json!(true);
        }
    }
    if let Some(chapters) = &episode.chapters_url {
        made["chaptersUrl"] = json!(chapters);
    }
    if let Some(transcript) = &episode.transcript_url {
        made["transcriptUrl"] = json!(transcript);
        made["transcriptType"] = json!(episode.transcript_type);
    }
    let mut tape = json!({ "name": show.title, "album": show.title, "title": episode.title });
    if let Some(at) = episode.published_at {
        tape["date"] = json!(day_in(at, zone));
    }
    made["tape"] = tape;
    made
}

/// Newest first, those with no date last, in the order the feed gave them (newestFirst).
pub fn newest_first(episodes: &[Episode]) -> Vec<Episode> {
    let mut sorted = episodes.to_vec();
    // Stable, as JavaScript's sort is: one day's episodes keep the feed's order.
    sorted.sort_by(|x, y| y.published_at.unwrap_or(i64::MIN).cmp(&x.published_at.unwrap_or(i64::MIN)));
    sorted
}

/// Of [fresh], the episodes not among [known], newest first (newEpisodes).
pub fn new_episodes(fresh: &[Episode], known: &std::collections::HashSet<String>) -> Vec<Episode> {
    newest_first(&fresh.iter().filter(|e| !known.contains(&e.guid)).cloned().collect::<Vec<_>>())
}

/// The [count] episodes that came out next after [guid], in the order they came out; none after
/// the newest, an undated one or one not known (episodesAfter).
pub fn episodes_after(episodes: &[Episode], guid: &str, count: usize) -> Vec<Episode> {
    let Some(at) = episodes.iter().find(|e| e.guid == guid).and_then(|e| e.published_at) else { return Vec::new() };
    let mut after: Vec<Episode> = episodes.iter().filter(|e| e.published_at.is_some_and(|p| p > at)).cloned().collect();
    after.sort_by_key(|e| e.published_at);
    after.truncate(count);
    after
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn phone() -> Value {
        serde_json::from_str(include_str!("../../data/podcasts/episodes.json")).unwrap()
    }

    fn episodes_of(value: &Value) -> Vec<Episode> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|e| Episode {
                guid: e["guid"].as_str().unwrap().into(),
                title: e["title"].as_str().unwrap_or("").into(),
                url: e["url"].as_str().unwrap_or("").into(),
                published_at: e["publishedAt"].as_i64(),
                duration_sec: e["durationSec"].as_f64(),
                image: e["image"].as_str().map(str::to_string),
                summary: e["summary"].as_str().map(str::to_string),
                chapters_url: e["chaptersUrl"].as_str().map(str::to_string),
                transcript_url: e["transcriptUrl"].as_str().map(str::to_string),
                transcript_type: e["transcriptType"].as_str().map(str::to_string),
            })
            .collect()
    }

    /// A number as a number, written with a point or without (JavaScript writes 1800, serde 1800.0).
    fn numbers_as_floats(value: Value) -> Value {
        match value {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(items) => Value::Array(items.into_iter().map(numbers_as_floats).collect()),
            Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, numbers_as_floats(v))).collect()),
            other => other,
        }
    }

    fn guids(episodes: &[Episode]) -> Vec<String> {
        episodes.iter().map(|e| e.guid.clone()).collect()
    }

    /// The queue's names for episodes, the same letter for letter as the phone's: two feeds, a
    /// channel's videos, guids in other alphabets and beyond the first plane.
    #[test]
    fn names_episodes_as_the_phone_does() {
        for case in phone()["ids"].as_array().unwrap() {
            assert_eq!(episode_id(case[0].as_str().unwrap(), case[1].as_str().unwrap()), case[2].as_str().unwrap(), "{case}");
        }
    }

    /// An episode as a download, the phone's own made of the same, in Istanbul's time.
    #[test]
    fn makes_downloads_as_the_phone_does() {
        let phone = phone();
        let zone = FixedOffset::east_opt(3 * 3600).unwrap();
        for case in phone["videos"].as_array().unwrap() {
            let show = Show {
                title: case["show"]["title"].as_str().unwrap().into(),
                author: case["show"]["author"].as_str().map(str::to_string),
                image: case["show"]["image"].as_str().map(str::to_string),
                ..Show::default()
            };
            let episode = &episodes_of(&json!([case["episode"]]))[0];
            assert_eq!(numbers_as_floats(episode_video_in(case["feed"].as_str().unwrap(), &show, episode, &zone)), numbers_as_floats(case["video"].clone()), "{case}");
        }
    }

    #[test]
    fn orders_episodes_as_the_phone_does() {
        let phone = phone();
        let all = episodes_of(&phone["episodes"]);
        assert_eq!(guids(&newest_first(&all)), phone["newestFirst"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()).collect::<Vec<_>>());
        for case in phone["after"].as_array().unwrap() {
            let after = episodes_after(&all, case[0].as_str().unwrap(), case[1].as_u64().unwrap() as usize);
            assert_eq!(serde_json::to_value(guids(&after)).unwrap(), case[2], "{case}");
        }
        let known: std::collections::HashSet<String> = ["a".to_string()].into();
        assert_eq!(serde_json::to_value(guids(&new_episodes(&all, &known))).unwrap(), phone["newAfterA"]);
    }

    #[test]
    fn tells_addresses_apart() {
        assert!(is_channel_address("https://www.youtube.com/@yusufipk"));
        assert!(is_channel_address("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv"));
        assert!(!is_channel_address("https://www.youtube.com/watch?v=AAAAAAAAAAA"));
        assert!(!is_channel_address("https://example.org/@someone"));
        assert!(is_feed_address(" https://example.org/feed.xml "));
        assert!(!is_feed_address("history podcast"));
        assert_eq!(secure_picture(Some("HTTP://a.example/x.jpg")).as_deref(), Some("https://a.example/x.jpg"));
        assert_eq!(secure_picture(Some("")), None);
    }
}
