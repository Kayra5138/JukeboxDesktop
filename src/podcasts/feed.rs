//! A podcast's feed, read, as the phone reads it (PodcastFeed.kt): the show, and its episodes
//! with the file each one is. An RSS feed is the whole of a podcast, and needs nobody's key.
//!
//! Read as it streams, not built into a tree, as the phone's SAX reader does (quick-xml, already
//! in the build for Wayland): a show with a thousand episodes is a feed of several megabytes, and
//! only a few lines of each are wanted. The reader below is the phone's handler step for step,
//! its oddities kept (an `<atom:link/>` before the show's `<link>` leaves it none), so that a
//! feed reads here as it reads there; data/podcasts/phone.json is what the phone's own code made
//! of the feeds in data/podcasts/feeds (scripts/podcasts/outputs.sh).
//!
//! Then the phone's feed.ts round it (`fetch_show`): the feed fetched over https, at most 25 MB;
//! one episode to a guid; pictures asked for over https. And finding a show: Apple's podcast
//! directory, which anybody may ask without a key and which answers with each show's feed.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use regex::Regex;
use serde::Serialize;

use super::episodes::{Episode, Show, secure_picture};

const ITUNES: &str = "http://www.itunes.com/dtds/podcast-1.0.dtd";
const PODCAST: &str = "https://podcastindex.org/namespace/1.0";
/// The forms of a transcript that can be followed line by line, the best first.
const TRANSCRIPTS: [&str; 5] = ["application/json", "application/x-subrip", "application/srt", "text/srt", "text/vtt"];
/// A feed larger than this is not one anybody meant: a page, a file.
pub const MOST_BYTES: u64 = 25 * 1024 * 1024;
const SUMMARY_CHARS: usize = 600;
/// The phone's handler keeps no more text than this of one element (counted in UTF-16, as Java
/// counts), whatever more it is sent.
const MOST_TEXT: usize = 20_000;

/// A feed as its reader leaves it (PodcastFeed's Show and Episode): what the phone's native side
/// hands to feed.ts.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub title: String,
    pub author: Option<String>,
    pub image: Option<String>,
    pub summary: Option<String>,
    pub link: Option<String>,
    pub episodes: Vec<ReadEpisode>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadEpisode {
    pub guid: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub bytes: Option<i64>,
    /// Milliseconds, or none where the feed gives no date that can be read.
    pub published_at: Option<i64>,
    pub duration_sec: Option<f64>,
    pub episode: Option<i64>,
    pub season: Option<i64>,
    pub image: Option<String>,
    pub summary: Option<String>,
    pub chapters_url: Option<String>,
    pub transcript_url: Option<String>,
    pub transcript_type: Option<String>,
}

/// Why a feed could not be had.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// Nothing answered, or what answered refused.
    Network(crate::web::Failure),
    /// It answered with something that is no feed.
    NotAFeed,
}

/// A feed already in hand, read in the phone's own time zone for the dates that name none.
pub fn parse(bytes: &[u8]) -> Result<Read, Trouble> {
    parse_in(bytes, &chrono::Local)
}

/// [parse], dates without a zone read in [zone].
pub fn parse_in<Tz: TimeZone>(bytes: &[u8], zone: &Tz) -> Result<Read, Trouble> {
    let text = text_of(bytes).ok_or(Trouble::NotAFeed)?;
    let mut handler = Handler::default();
    handler.run(&text).map_err(|_| Trouble::NotAFeed)?;
    let title = handler.show.get("title").map(|t| t.trim().to_string()).unwrap_or_default();
    let episodes: Vec<ReadEpisode> = handler.items.iter().filter_map(|fields| episode_of(fields, zone)).collect();
    if title.is_empty() && episodes.is_empty() {
        return Err(Trouble::NotAFeed);
    }
    let field = |key: &str| handler.show.get(key).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Ok(Read {
        title,
        author: field("author"),
        image: field("image"),
        summary: handler.show.get("summary").map(|s| take_utf16(&plain(s), SUMMARY_CHARS)).filter(|s| !s.is_empty()),
        link: field("link"),
        episodes,
    })
}

/// The feed's bytes as text: UTF-8, or the Latin alphabets a feed of years ago declares itself in
/// (the phone's parser reads the declaration; the desktop's reads UTF-8 only, so the few others
/// are turned to it first).
fn text_of(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
    let declared = head
        .split("?>")
        .next()
        .filter(|prolog| prolog.trim_start().starts_with("<?xml"))
        .and_then(|prolog| prolog.split("encoding=").nth(1))
        .map(|rest| rest.trim_start_matches(['"', '\'']).chars().take_while(|c| !matches!(c, '"' | '\'')).collect::<String>());
    match declared.as_deref() {
        Some("iso-8859-1" | "latin1" | "iso-8859-15" | "windows-1252" | "cp1252") => {
            let text: String = bytes.iter().map(|&b| b as char).collect();
            // Said as UTF-8 now, which it is.
            let at = text.find("?>")?;
            let prolog = &text[..at];
            let fixed = Regex::new(r#"encoding=["'][^"']*["']"#).ok()?.replace(prolog, r#"encoding="UTF-8""#).into_owned();
            Some(format!("{fixed}{}", &text[at..]))
        }
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

/// The phone's `Reader`: what it keeps of the show and of each item as the elements go by.
#[derive(Default)]
struct Handler {
    show: HashMap<String, String>,
    items: Vec<HashMap<String, String>>,
    item: Option<HashMap<String, String>>,
    text: String,
    /// How long the text is in UTF-16, as Java's StringBuilder counts it.
    text_units: usize,
    in_image: bool,
    /// Inside the feed's own `<author>`, an Atom feed's: its `<name>` is who the show is by.
    in_author: bool,
}

/// Which namespace an element is in, as SAX gives it: none is the empty text.
fn uri_of(resolved: &ResolveResult) -> Result<String, ()> {
    match resolved {
        ResolveResult::Bound(ns) => Ok(String::from_utf8_lossy(ns.as_ref()).into_owned()),
        ResolveResult::Unbound => Ok(String::new()),
        ResolveResult::Unknown(_) => Err(()),
    }
}

impl Handler {
    fn run(&mut self, text: &str) -> Result<(), ()> {
        let mut reader = quick_xml::reader::NsReader::from_str(text);
        reader.config_mut().expand_empty_elements = true;
        loop {
            match reader.read_resolved_event().map_err(|_| ())? {
                (resolved, Event::Start(start)) => {
                    let uri = uri_of(&resolved)?;
                    let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                    let mut attributes = HashMap::new();
                    for attribute in start.attributes() {
                        let attribute = attribute.map_err(|_| ())?;
                        let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                        let value = attribute.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(|_| ())?.into_owned();
                        attributes.insert(key, value);
                    }
                    self.start(&uri, &name, &attributes);
                }
                (resolved, Event::End(end)) => {
                    let uri = uri_of(&resolved)?;
                    let name = String::from_utf8_lossy(end.local_name().as_ref()).into_owned();
                    self.end(&uri, &name);
                }
                (_, Event::Text(text)) => {
                    let content = text.xml10_content().map_err(|_| ())?;
                    self.characters(&content);
                }
                (_, Event::CData(data)) => {
                    let content = data.xml10_content().map_err(|_| ())?;
                    self.characters(&content);
                }
                (_, Event::GeneralRef(reference)) => {
                    let character = match reference.resolve_char_ref().map_err(|_| ())? {
                        Some(c) => c,
                        None => match reference.decode().map_err(|_| ())?.as_ref() {
                            "amp" => '&',
                            "lt" => '<',
                            "gt" => '>',
                            "quot" => '"',
                            "apos" => '\'',
                            // An entity no feed's declaration names, which the phone's parser refuses.
                            _ => return Err(()),
                        },
                    };
                    self.characters(&character.to_string());
                }
                (_, Event::Eof) => return Ok(()),
                _ => {}
            }
        }
    }

    fn characters(&mut self, chunk: &str) {
        if self.text_units < MOST_TEXT {
            self.text.push_str(chunk);
            self.text_units += chunk.encode_utf16().count();
        }
    }

    fn clear(&mut self) {
        self.text.clear();
        self.text_units = 0;
    }

    fn start(&mut self, uri: &str, name: &str, attributes: &HashMap<String, String>) {
        self.clear();
        let get = |key: &str| attributes.get(key).cloned();
        if name == "item" || name == "entry" {
            self.item = Some(HashMap::new());
        } else if name == "image" && uri == ITUNES {
            if let Some(href) = get("href") {
                self.item.as_mut().unwrap_or(&mut self.show).entry("image".into()).or_insert(href);
            }
        } else if name == "image" {
            self.in_image = true;
        } else if name == "author" && self.item.is_none() {
            self.in_author = true;
        } else if let Some(item) = self.item.as_mut() {
            if name == "link" && get("rel").as_deref().unwrap_or("alternate") == "alternate" {
                // An Atom entry's page, which for a video of YouTube's says whether it is a short.
                if let Some(href) = get("href") {
                    item.entry("link".into()).or_insert(href);
                }
            } else if name == "thumbnail" {
                if let Some(url) = get("url") {
                    item.entry("image".into()).or_insert(url);
                }
            } else if name == "chapters" && uri == PODCAST {
                if let Some(url) = get("url") {
                    item.entry("chapters".into()).or_insert(url);
                }
            } else if name == "transcript" && uri == PODCAST {
                let kind = get("type").map(|t| t.to_lowercase().split(';').next().unwrap_or("").trim().to_string());
                let rank = kind.as_deref().and_then(|k| TRANSCRIPTS.iter().position(|t| *t == k));
                let held = item.get("transcriptType").and_then(|k| TRANSCRIPTS.iter().position(|t| t == k));
                if let (Some(url), Some(rank)) = (get("url"), rank)
                    && held.is_none_or(|held| rank < held)
                {
                    item.insert("transcript".into(), url);
                    item.insert("transcriptType".into(), kind.unwrap_or_default());
                }
            } else if name == "enclosure" && !item.contains_key("url") {
                for key in ["url", "type", "length"] {
                    if let Some(value) = get(key) {
                        item.insert(key.into(), value);
                    }
                }
            }
        }
    }

    fn end(&mut self, uri: &str, name: &str) {
        let value = std::mem::take(&mut self.text);
        self.text_units = 0;
        if let Some(target) = self.item.as_mut() {
            let mut put = |key: &str| {
                target.entry(key.into()).or_insert_with(|| value.clone());
            };
            if name == "item" || name == "entry" {
                let item = self.item.take().unwrap_or_default();
                self.items.push(item);
            } else if name == "title" && uri != ITUNES {
                put("title");
            } else if name == "guid" || name == "id" {
                put("guid");
            } else if name == "videoId" {
                target.insert("videoId".into(), value.clone());
            } else if name == "pubDate" || name == "published" {
                put("date");
            } else if name == "duration" && uri == ITUNES {
                target.insert("duration".into(), value.clone());
            } else if name == "episode" && uri == ITUNES {
                target.insert("episode".into(), value.clone());
            } else if name == "season" && uri == ITUNES {
                target.insert("season".into(), value.clone());
            } else if (name == "summary" && uri == ITUNES) || name == "description" {
                put("summary");
            }
        } else {
            let mut put = |key: &str| {
                self.show.entry(key.into()).or_insert_with(|| value.clone());
            };
            if name == "image" && uri != ITUNES {
                self.in_image = false;
            } else if name == "author" && uri != ITUNES {
                self.in_author = false;
            } else if name == "name" && self.in_author {
                put("author");
            } else if name == "url" && self.in_image {
                put("image");
            } else if self.in_image {
            } else if name == "title" && uri != ITUNES {
                put("title");
            } else if name == "author" && uri == ITUNES {
                put("author");
            } else if (name == "summary" && uri == ITUNES) || name == "description" {
                put("summary");
            } else if name == "link" && uri != ITUNES {
                put("link");
            }
        }
        self.clear();
    }
}

static VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").expect("a video's id"));

/// An item as an episode (episodeOf): none for one with no file, or a short.
fn episode_of<Tz: TimeZone>(fields: &HashMap<String, String>, zone: &Tz) -> Option<ReadEpisode> {
    let field = |key: &str| fields.get(key).map(String::as_str);
    // A video of a channel's is fetched by YouTube's address, and known by its own id; a short is
    // not an episode of anything.
    let video = field("videoId").map(str::trim).filter(|v| VIDEO.is_match(v));
    if video.is_some() && field("link").is_some_and(|link| link.contains("/shorts/")) {
        return None;
    }
    let url = match video {
        Some(video) => format!("https://www.youtube.com/watch?v={video}"),
        None => field("url").map(str::trim).filter(|u| u.starts_with("http"))?.to_string(),
    };
    // An episode a feed sends without saying which it is, is known by its file.
    let guid = video
        .map(str::to_string)
        .or_else(|| field("guid").map(str::trim).filter(|g| !g.is_empty()).map(str::to_string))
        .unwrap_or_else(|| url.clone());
    let title = field("title").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| {
        let last = url.rsplit('/').next().unwrap_or(&url);
        last.split('?').next().unwrap_or(last).to_string()
    });
    let whole = |key: &str| field(key).and_then(|v| v.trim().parse::<i64>().ok());
    let address = |key: &str| field(key).map(str::trim).filter(|u| u.starts_with("http")).map(str::to_string);
    Some(ReadEpisode {
        guid,
        title,
        url,
        kind: field("type").map(str::to_string),
        bytes: whole("length").filter(|b| *b > 0),
        published_at: field("date").and_then(|d| date_in(d, zone)),
        duration_sec: field("duration").and_then(duration_of),
        episode: whole("episode").filter(|n| i32::try_from(*n).is_ok()),
        season: whole("season").filter(|n| i32::try_from(*n).is_ok()),
        image: field("image").map(str::to_string),
        summary: field("summary").map(|s| take_utf16(&plain(s), SUMMARY_CHARS)).filter(|s| !s.is_empty()),
        chapters_url: address("chapters"),
        transcript_url: address("transcript"),
        transcript_type: field("transcriptType").map(str::to_string),
    })
}

/// The first [most] of [text] as Java's `take` counts, in UTF-16; a character it would cut in
/// half left out.
fn take_utf16(text: &str, most: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in text.chars() {
        units += c.len_utf16();
        if units > most {
            break;
        }
        out.push(c);
    }
    out
}

/// `1:02:03`, `62:03`, `3723` or `3723.5`, as seconds (durationOf).
pub fn duration_of(value: &str) -> Option<f64> {
    let parts: Vec<&str> = value.trim().split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut seconds = 0.0;
    for part in parts {
        let part = part.trim();
        // Java's own reading of a number: no `inf` or `nan` in words of Rust's.
        if part.is_empty() || part.chars().any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')) {
            return None;
        }
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    (seconds > 0.0).then_some(seconds)
}

static WEEKDAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z]{3,9}\.?,? ").expect("a weekday"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("spaces"));
static FRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(T\d{2}:\d{2}:\d{2})\.(\d{1,3})\d*").expect("a fraction"));

/// A feed's date in the phone's own time zone (dateOf).
pub fn date_of(value: &str) -> Option<i64> {
    date_in(value, &chrono::Local)
}

/// A feed's date, in any of the ways feeds are known to write one, as milliseconds (dateOf):
/// the day of the week left out before it is read, as many a feed names the wrong one; a
/// fraction of a second read to the millisecond; [zone] for a date that names none. Read as
/// Java's SimpleDateFormat reads the phone's patterns, strictly, from the start of the text, what
/// is left after it let be.
pub fn date_in<Tz: TimeZone>(value: &str, zone: &Tz) -> Option<i64> {
    let text = SPACES.replace_all(value.trim(), " ");
    let text = WEEKDAY.replace(&text, "");
    let text = FRACTION.replace(&text, |found: &regex::Captures| format!("{}.{:0<3}", &found[1], &found[2]));
    let text = text.as_ref();
    PATTERNS.iter().find_map(|pattern| read_pattern(text, pattern, zone))
}

/// The phone's patterns (DATES), in its order, as the steps they are made of.
#[derive(Clone, Copy)]
enum Step {
    Day,
    Month,
    Year,
    Hour,
    Minute,
    Second,
    Millis,
    /// `Z` and `zzz`: an offset as `+0100`, or a zone's name, `GMT`, `GMT+01:00`.
    Zone,
    /// `XXX`: `Z`, or an offset as `+01:00`.
    Iso,
    Text(&'static str),
}

use Step::*;

/// d MMM yyyy HH:mm:ss Z, d MMM yyyy HH:mm Z, d MMM yyyy HH:mm:ss zzz, d MMM yy HH:mm:ss Z, and
/// the ISO forms: with milliseconds, without, with a `Z` meaning UTC, and the day alone.
static PATTERNS: [&[Step]; 8] = [
    &[Day, Text(" "), Month, Text(" "), Year, Text(" "), Hour, Text(":"), Minute, Text(":"), Second, Text(" "), Zone],
    &[Day, Text(" "), Month, Text(" "), Year, Text(" "), Hour, Text(":"), Minute, Text(" "), Zone],
    &[Day, Text(" "), Month, Text(" "), Year, Text(" "), Hour, Text(":"), Minute, Text(":"), Second, Text(" "), Zone],
    &[Day, Text(" "), Month, Text(" "), Year, Text(" "), Hour, Text(":"), Minute, Text(":"), Second, Text(" "), Zone],
    &[Year, Text("-"), Month, Text("-"), Day, Text("T"), Hour, Text(":"), Minute, Text(":"), Second, Text("."), Millis, Iso],
    &[Year, Text("-"), Month, Text("-"), Day, Text("T"), Hour, Text(":"), Minute, Text(":"), Second, Iso],
    &[Year, Text("-"), Month, Text("-"), Day, Text("T"), Hour, Text(":"), Minute, Text(":"), Second, Text("Z")],
    &[Year, Text("-"), Month, Text("-"), Day],
];

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// The zones' names Java knows that feeds write, and their offsets in minutes: a name says
/// which half of the year it is, so it is one offset all year round.
const ZONES: &[(&str, i32)] = &[
    ("GMT", 0),
    ("UTC", 0),
    ("EST", -300),
    ("EDT", -240),
    ("CST", -360),
    ("CDT", -300),
    ("MST", -420),
    ("MDT", -360),
    ("PST", -480),
    ("PDT", -420),
    ("AKST", -540),
    ("AKDT", -480),
    ("HST", -600),
    ("CET", 60),
    ("CEST", 120),
    ("EET", 120),
    ("EEST", 180),
    ("WET", 0),
    ("WEST", 60),
    ("JST", 540),
    ("AEST", 600),
    ("AEDT", 660),
];

fn digits(text: &str) -> Option<(i64, usize)> {
    let count = text.bytes().take_while(u8::is_ascii_digit).count();
    if count == 0 || count > 9 {
        return None;
    }
    Some((text[..count].parse().ok()?, count))
}

fn read_pattern<Tz: TimeZone>(text: &str, pattern: &[Step], zone: &Tz) -> Option<i64> {
    let (mut day, mut month, mut year, mut hour, mut minute, mut second, mut millis) = (1, 1, 1970, 0, 0, 0, 0);
    let mut offset: Option<i32> = None;
    let mut at = 0;
    for step in pattern {
        let rest = &text[at..];
        match step {
            Text(literal) => {
                rest.starts_with(literal).then_some(())?;
                at += literal.len();
            }
            Month if pattern.len() > 6 && matches!(pattern[1], Text(" ")) => {
                // A month by its name, whole or its first three letters, in any case.
                let lower = rest.to_lowercase();
                let (number, length) = MONTHS.iter().enumerate().find_map(|(n, name)| {
                    if lower.starts_with(name) {
                        Some((n + 1, name.len()))
                    } else if lower.starts_with(&name[..3]) {
                        Some((n + 1, 3))
                    } else {
                        None
                    }
                })?;
                month = number as i64;
                at += length;
            }
            Zone => {
                let (minutes, length) = zone_of(rest)?;
                offset = Some(minutes);
                at += length;
            }
            Iso => {
                if rest.starts_with('Z') {
                    offset = Some(0);
                    at += 1;
                } else {
                    let sign = match rest.chars().next()? {
                        '+' => 1,
                        '-' => -1,
                        _ => return None,
                    };
                    let bytes = rest.as_bytes();
                    if bytes.len() < 6 || bytes[3] != b':' || !bytes[1..3].iter().chain(&bytes[4..6]).all(u8::is_ascii_digit) {
                        return None;
                    }
                    let hours: i32 = rest[1..3].parse().ok()?;
                    let mins: i32 = rest[4..6].parse().ok()?;
                    (hours <= 23 && mins <= 59).then_some(())?;
                    offset = Some(sign * (hours * 60 + mins));
                    at += 6;
                }
            }
            field => {
                let (value, length) = digits(rest)?;
                match field {
                    Day => day = value,
                    Month => month = value,
                    Year => year = value,
                    Hour => hour = value,
                    Minute => minute = value,
                    Second => second = value,
                    Millis => millis = value,
                    _ => {}
                }
                at += length;
            }
        }
    }
    // Strictly, as the phone's formats are set: no 30 February, no hour 25.
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 || millis > 999 || day < 1 {
        return None;
    }
    // The literal `Z` of the seventh pattern means UTC.
    if matches!(pattern.last(), Some(Text("Z"))) {
        offset = Some(0);
    }
    let date = calendar_date(year, month as u32, day as u32)?;
    let time = NaiveTime::from_hms_milli_opt(hour as u32, minute as u32, second as u32, millis as u32)?;
    let when = NaiveDateTime::new(date.0, time);
    let ms = match offset {
        Some(minutes) => FixedOffset::east_opt(minutes * 60)?.from_local_datetime(&when).single()?.timestamp_millis(),
        None => zone.from_local_datetime(&when).earliest()?.timestamp_millis(),
    };
    Some(ms + date.1 * 86_400_000)
}

/// A day as Java's calendar has it: Gregorian from 15 October 1582, Julian before (a feed's
/// `24` read as a year of four figures is the year 24). Answers with the proleptic Gregorian
/// date and how many days the Julian one stands from it.
fn calendar_date(year: i64, month: u32, day: u32) -> Option<(NaiveDate, i64)> {
    let year = i32::try_from(year).ok()?;
    if (year, month, day) >= (1582, 10, 15) {
        return Some((NaiveDate::from_ymd_opt(year, month, day)?, 0));
    }
    // The Julian calendar's own rule of days in a month.
    let leap = year % 4 == 0;
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (day <= last).then_some(())?;
    // Its day number (Julian Day Number), then the Gregorian date of the same number.
    let (y, m) = if month <= 2 { (year as i64 - 1, month as i64 + 12) } else { (year as i64, month as i64) };
    let julian = (365.25 * (y + 4716) as f64).floor() as i64 + (30.6001 * (m + 1) as f64).floor() as i64 + day as i64 - 1524;
    let epoch = NaiveDate::from_ymd_opt(1970, 1, 1)?;
    let gregorian = epoch + chrono::Duration::days(julian - 2_440_588);
    Some((gregorian, 0))
}

/// A zone where the phone's `Z` reads one: `+0100`; `GMT`, alone or with `+01:00`; or a name.
/// Answers with its offset in minutes and how much of [text] it took.
fn zone_of(text: &str) -> Option<(i32, usize)> {
    let bytes = text.as_bytes();
    if let Some(&first) = bytes.first()
        && (first == b'+' || first == b'-')
    {
        let sign = if first == b'+' { 1 } else { -1 };
        if bytes.len() < 5 || !bytes[1..5].iter().all(u8::is_ascii_digit) {
            return None;
        }
        let hours: i32 = text[1..3].parse().ok()?;
        let minutes: i32 = text[3..5].parse().ok()?;
        (hours <= 23 && minutes <= 59).then_some(())?;
        return Some((sign * (hours * 60 + minutes), 5));
    }
    for gmt in ["GMT", "UTC"] {
        if let Some(rest) = text.strip_prefix(gmt) {
            let sign = match rest.chars().next() {
                Some('+') => 1,
                Some('-') => -1,
                _ => return Some((0, 3)),
            };
            // `GMT+01:00`, the hours of one or two figures; anything else after the sign is no zone.
            let hours_end = rest[1..].bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=2).contains(&hours_end) || rest.as_bytes().get(1 + hours_end) != Some(&b':') {
                return None;
            }
            let minutes = &rest[2 + hours_end..];
            if minutes.len() < 2 || !minutes.as_bytes()[..2].iter().all(u8::is_ascii_digit) {
                return None;
            }
            let h: i32 = rest[1..1 + hours_end].parse().ok()?;
            let m: i32 = minutes[..2].parse().ok()?;
            (h <= 23 && m <= 59).then_some(())?;
            return Some((sign * (h * 60 + m), 3 + 1 + hours_end + 1 + 2));
        }
    }
    let letters = bytes.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    ZONES.iter().find(|(name, _)| text[..letters].eq_ignore_ascii_case(name)).map(|(_, minutes)| (*minutes, letters))
}

static BREAKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</p>").expect("breaks"));
static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("tags"));
static RUNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").expect("runs"));
static GAPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n+").expect("gaps"));

/// A summary's HTML as plain words (plain).
pub fn plain(value: &str) -> String {
    let text = BREAKS.replace_all(value, "\n");
    let text = TAGS.replace_all(&text, "");
    let text = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let text = RUNS.replace_all(&text, " ");
    GAPS.replace_all(&text, "\n").trim().to_string()
}

/// A show as feed.ts makes it of what the feed said (fetchShow): its name the feed's address
/// where it has none, its pictures over https, one episode to a guid, the first the feed gives
/// (a feed that names one twice, an episode put out again, would otherwise have two rows that
/// are one download).
pub fn show_of(read: Read, feed_url: &str) -> (Show, Vec<Episode>) {
    let show = Show {
        title: if read.title.is_empty() { feed_url.to_string() } else { read.title },
        author: read.author,
        image: secure_picture(read.image.as_deref()),
        summary: read.summary,
        link: read.link,
    };
    let mut seen = std::collections::HashSet::new();
    let episodes = read
        .episodes
        .into_iter()
        .filter(|episode| seen.insert(episode.guid.clone()))
        .map(|episode| Episode {
            guid: episode.guid,
            title: episode.title,
            url: episode.url,
            published_at: episode.published_at,
            duration_sec: episode.duration_sec,
            image: secure_picture(episode.image.as_deref()),
            summary: episode.summary,
            chapters_url: episode.chapters_url,
            transcript_url: episode.transcript_url,
            transcript_type: episode.transcript_type,
        })
        .collect();
    (show, episodes)
}

/// The feed at [feed_url], fetched and read (fetchShow, PodcastFeed.fetch): over https, every
/// address it is sent on to as well (Secure), no more than [MOST_BYTES].
pub fn fetch_show(feed_url: &str) -> Result<(Show, Vec<Episode>), Trouble> {
    let feed_url = feed_url.trim();
    let bytes = crate::web::get_secure(feed_url, MOST_BYTES, "application/rss+xml, application/xml, text/xml, */*").map_err(Trouble::Network)?;
    Ok(show_of(parse(&bytes)?, feed_url))
}

/// A show found in Apple's directory (FoundShow).
#[derive(Debug, Clone, PartialEq)]
pub struct FoundShow {
    pub feed_url: String,
    pub title: String,
    pub author: Option<String>,
    pub image: Option<String>,
}

/// The country of the computer's language, for the directory's own store of shows: Turkish shows
/// are in Turkey's (country).
pub fn country() -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    country_of(&locale)
}

/// The region of a locale as `tr_TR.UTF-8` writes it; `US` where it names none.
pub fn country_of(locale: &str) -> String {
    let region = locale.split(['.', '@']).next().unwrap_or("").split(['_', '-']).nth(1).unwrap_or("");
    if region.len() == 2 && region.bytes().all(|b| b.is_ascii_uppercase()) { region.to_string() } else { "US".into() }
}

/// The address the directory is asked at for [words].
pub fn search_address(words: &str, country: &str) -> String {
    format!(
        "https://itunes.apple.com/search?media=podcast&entity=podcast&limit=25&country={country}&term={}",
        crate::web::encode(words.trim())
    )
}

/// What the directory answered, as shows (searchShows): those with a feed.
pub fn shows_of(body: &serde_json::Value) -> Vec<FoundShow> {
    let text = |result: &serde_json::Value, key: &str| result.get(key).and_then(|v| v.as_str()).map(str::to_string);
    body.get("results")
        .and_then(|r| r.as_array())
        .into_iter()
        .flatten()
        .filter_map(|result| {
            let feed_url = text(result, "feedUrl").filter(|f| f.starts_with("http"))?;
            Some(FoundShow {
                title: text(result, "collectionName").unwrap_or_else(|| feed_url.clone()),
                author: text(result, "artistName"),
                image: text(result, "artworkUrl600").or_else(|| text(result, "artworkUrl100")),
                feed_url,
            })
        })
        .collect()
}

/// Shows by [words], from Apple's directory: the twenty-five it thinks nearest (searchShows).
pub fn search_shows(words: &str) -> Result<Vec<FoundShow>, crate::web::Failure> {
    Ok(shows_of(&crate::web::get_json(&search_address(words, &country()))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn phone() -> Value {
        serde_json::from_str(include_str!("../../data/podcasts/phone.json")).unwrap()
    }

    /// Istanbul's time, the one the phone's outputs were made in: a date with no zone is read in it.
    fn istanbul() -> FixedOffset {
        FixedOffset::east_opt(3 * 3600).unwrap()
    }

    /// Every made-up feed read as the phone's own reader read it: the show, every episode and
    /// every field of it, and the feeds it would not read.
    #[test]
    fn reads_feeds_as_the_phone_does() {
        let phone = phone();
        let feeds = phone["feeds"].as_object().unwrap();
        assert!(feeds.len() >= 7);
        for (name, theirs) in feeds {
            let bytes = std::fs::read(format!("{}/data/podcasts/feeds/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let ours = parse_in(&bytes, &istanbul()).ok().map(|read| serde_json::to_value(read).unwrap());
            let ours = ours.unwrap_or(Value::Null);
            // Whole seconds are written by the phone as whole numbers.
            let ours: Value = serde_json::from_str(&ours.to_string().replace(".0,", ",").replace(".0}", "}")).unwrap();
            assert_eq!(ours, *theirs, "{name}");
        }
    }

    #[test]
    fn reads_dates_as_the_phone_does() {
        for case in phone()["dates"].as_array().unwrap() {
            let (text, theirs) = (case[0].as_str().unwrap(), case[1].as_i64());
            assert_eq!(date_in(text, &istanbul()), theirs, "{text:?}");
        }
    }

    #[test]
    fn reads_lengths_as_the_phone_does() {
        for case in phone()["durations"].as_array().unwrap() {
            let (text, theirs) = (case[0].as_str().unwrap(), case[1].as_f64());
            assert_eq!(duration_of(text), theirs, "{text:?}");
        }
    }

    /// The show as feed.ts makes it: its pictures over https, one episode to a guid, the feed's
    /// address for a name where it has none.
    #[test]
    fn a_show_has_one_episode_to_a_guid() {
        let bytes = std::fs::read(format!("{}/data/podcasts/feeds/rss-itunes.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (show, episodes) = show_of(parse_in(&bytes, &istanbul()).unwrap(), "https://feeds.example.com/talk");
        assert_eq!(show.image.as_deref(), Some("https://talk.example.com/cover.jpg"));
        assert_eq!(episodes.iter().filter(|e| e.guid == "talk-3").count(), 1);
        assert_eq!(episodes[0].title, "Episode 3: The Third");
        let bytes = std::fs::read(format!("{}/data/podcasts/feeds/untitled.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let (show, _) = show_of(parse_in(&bytes, &istanbul()).unwrap(), "https://feeds.example.com/untitled");
        assert_eq!(show.title, "https://feeds.example.com/untitled");
    }

    /// What Apple's directory answers, from a recorded answer: only those with a feed, their
    /// largest picture.
    #[test]
    fn reads_the_directorys_answer() {
        let body: Value = serde_json::from_str(include_str!("../../data/podcasts/apple-search.json")).unwrap();
        let found = shows_of(&body);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].feed_url, "https://feeds.example.com/talk");
        assert_eq!(found[0].image.as_deref(), Some("https://is1.example.com/600x600bb.jpg"));
        assert_eq!(found[1].title, "https://feeds.example.com/other");
        assert_eq!(found[1].image.as_deref(), Some("https://is1.example.com/100x100bb.jpg"));
        assert_eq!(
            search_address(" çay & söz ", "TR"),
            "https://itunes.apple.com/search?media=podcast&entity=podcast&limit=25&country=TR&term=%C3%A7ay%20%26%20s%C3%B6z"
        );
        assert_eq!(country_of("tr_TR.UTF-8"), "TR");
        assert_eq!(country_of("C.UTF-8"), "US");
        assert_eq!(country_of("en"), "US");
    }
}
