//! Asking YouTube itself, as yt-dlp does on the phone (2026.10.26, run by the phone's Python
//! with QuickJS beside it): YouTube's own API, "InnerTube", that its web page and its apps ask.
//!
//! The phone hands yt-dlp `ytsearch20:` and a playlist's address and reads back its "flat"
//! entries; yt-dlp gets those from InnerTube's `search` and `browse`, as the web page does, and
//! this asks the same and makes the same entries (`entries_of`), which `data` then reads as the
//! phone does. A video's sound comes from InnerTube's `player`: yt-dlp asks several of YouTube's
//! clients and has QuickJS run YouTube's player script to work out the addresses of the web
//! client's streams (their signature and their `n`). The client asked here is one of those
//! yt-dlp asks, the Android VR app's (`android_vr`), whose streams come with whole addresses and
//! need no script run: so no JavaScript is run on the desktop at all. Should YouTube stop handing
//! that client whole addresses, the failure says the downloader cannot read YouTube (`Outdated`),
//! as the phone's does when its yt-dlp is out of date.
//!
//! What a video is called and whose it is, for its tags, is read as yt-dlp reads it (`info`):
//! the player's details, and the watch page's (`next`) music credits.

use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

use super::failure::{Failure, Trouble};

// The clients as yt-dlp 2026.10.26 has them (its _base.py INNERTUBE_CLIENTS): the web page's for
// searching, and for a video's sound its first two by default, a Samsung TV's (whose streams
// need the player script) and the Vision Pro's (which need none).
const WEB_VERSION: &str = "2.20260708.00.00";
const WEB_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36,gzip(gfe)";
const TV_VERSION: &str = "5.20260707";
const TV_AGENT: &str = "Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) Version/2.4.0 TV Safari/538.1";
const VISION_VERSION: &str = "1.02";
const VISION_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// The filter YouTube's search page sets for videos alone (yt-dlp's YoutubeSearchIE), and for
/// playlists alone (the `sp` of the phone's playlistQuery).
pub const VIDEOS_ONLY: &str = "EgIQAfABAQ==";
pub const PLAYLISTS_ONLY: &str = "EgIQAw==";

/// What YouTube calls this visitor, from its first answer: handed back with each request after,
/// as the web page and yt-dlp hand it back.
static VISITOR: Mutex<Option<String>> = Mutex::new(None);

fn visitor() -> Option<String> {
    VISITOR.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn remember_visitor(answer: &Value) {
    if let Some(data) = answer.pointer("/responseContext/visitorData").and_then(Value::as_str) {
        *VISITOR.lock().unwrap_or_else(|p| p.into_inner()) = Some(data.to_string());
    }
}

#[derive(Clone, Copy)]
enum Client {
    Web,
    TvSamsung,
    VisionOs,
}

impl Client {
    fn context(self) -> Value {
        let mut client = match self {
            Client::Web => json!({"clientName": "WEB", "clientVersion": WEB_VERSION, "hl": "en", "gl": "US"}),
            Client::TvSamsung => json!({
                "clientName": "TVHTML5", "clientVersion": TV_VERSION, "deviceMake": "Samsung", "deviceModel": "UKS9800",
                "userAgent": TV_AGENT, "osName": "Tizen", "osVersion": "2.4.0", "hl": "en", "gl": "US",
            }),
            Client::VisionOs => json!({
                "clientName": "VISIONOS", "clientVersion": VISION_VERSION, "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
                "userAgent": VISION_AGENT, "osName": "visionOS", "osVersion": "26.5.23O471", "hl": "en", "gl": "US",
            }),
        };
        if let Some(data) = visitor() {
            client["visitorData"] = Value::String(data);
        }
        json!({ "client": client })
    }

    fn headers(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Client::Web => ("1", WEB_VERSION, WEB_AGENT),
            Client::TvSamsung => ("7", TV_VERSION, TV_AGENT),
            Client::VisionOs => ("101", VISION_VERSION, VISION_AGENT),
        }
    }
}

/// One request at a time to YouTube, whoever asks (the phone's YouTubeGate holds every request
/// made of YouTube to one at a time, a search by hand first).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// How long one of InnerTube's answers may take (the phone's `--socket-timeout 15`).
const TIMEOUT: Duration = Duration::from_secs(15);

fn post(client: Client, endpoint: &str, mut body: Value) -> Result<Value, Trouble> {
    body["context"] = client.context();
    let (name, version, agent) = client.headers();
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let agent_built = ureq::AgentBuilder::new().timeout(TIMEOUT).user_agent(agent).build();
    let mut request = agent_built
        .post(&format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"))
        .set("Content-Type", "application/json")
        .set("Origin", "https://www.youtube.com")
        .set("X-YouTube-Client-Name", name)
        .set("X-YouTube-Client-Version", version);
    if let Some(data) = visitor() {
        request = request.set("X-Goog-Visitor-Id", &data);
    }
    let answer = match request.send_string(&body.to_string()) {
        Ok(answer) => answer,
        Err(ureq::Error::Status(status, _)) => {
            eprintln!("youtube: {endpoint} answered {status}");
            return Err(super::failure::of_web(crate::web::Failure::Refused(status)));
        }
        Err(ureq::Error::Transport(_)) => return Err(Failure::Network.into()),
    };
    let text = answer.into_string().map_err(|_| Trouble::from(Failure::Network))?;
    let json: Value = serde_json::from_str(&text).map_err(|_| Trouble::from(Failure::Outdated))?;
    remember_visitor(&json);
    Ok(json)
}

// ---- reading YouTube's answers as yt-dlp's flat entries ----

/// A text YouTube writes as `simpleText`, as `runs` of pieces, or as `content`.
fn said(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    if let Some(text) = value.get("simpleText").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    if let Some(text) = value.get("content").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    let runs = value.get("runs")?.as_array()?;
    Some(runs.iter().filter_map(|run| run.get("text").and_then(Value::as_str)).collect())
}

/// A length as YouTube writes it, `4:25` or `1:02:03` (yt-dlp's parse_duration, for these).
pub fn seconds_of(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    Some(parts.iter().fold(0., |total, part| total * 60. + part.parse::<f64>().unwrap_or(0.)))
}

fn pictures(sources: Option<&Value>) -> Value {
    let list = sources.and_then(Value::as_array).cloned().unwrap_or_default();
    Value::Array(
        list.into_iter()
            .filter_map(|picture| {
                let url = picture.get("url")?.as_str()?;
                let url = if url.starts_with("//") { format!("https:{url}") } else { url.to_string() };
                Some(json!({"url": url, "width": picture.get("width"), "height": picture.get("height")}))
            })
            .collect(),
    )
}

/// A video in a search's results (yt-dlp's _extract_video from a videoRenderer).
fn from_video_renderer(renderer: &Value) -> Option<Value> {
    let id = renderer.get("videoId")?.as_str()?;
    let title = said(renderer.get("title")).unwrap_or_default();
    let channel = said(renderer.get("ownerText"))
        .or_else(|| said(renderer.get("shortBylineText")))
        .or_else(|| said(renderer.get("longBylineText")))
        .unwrap_or_default();
    let duration = said(renderer.get("lengthText")).as_deref().and_then(seconds_of);
    let live = renderer.get("badges").and_then(Value::as_array).is_some_and(|badges| {
        badges.iter().any(|b| b.pointer("/metadataBadgeRenderer/style").and_then(Value::as_str) == Some("BADGE_STYLE_TYPE_LIVE_NOW"))
    });
    let status = if renderer.get("upcomingEventData").is_some() {
        Some("is_upcoming")
    } else if live {
        Some("is_live")
    } else {
        None
    };
    Some(json!({
        "id": id, "title": title, "channel": channel, "duration": duration, "live_status": status,
        "thumbnails": pictures(renderer.pointer("/thumbnail/thumbnails")),
    }))
}

/// A video or a playlist drawn as a "lockup", which YouTube's pages draw more and more of
/// (yt-dlp's _extract_lockup_view_model): a playlist by its address, a video by its id.
fn from_lockup(lockup: &Value) -> Option<Value> {
    let id = lockup.get("contentId")?.as_str()?;
    let kind = lockup.get("contentType").and_then(Value::as_str).unwrap_or("");
    let title = said(lockup.pointer("/metadata/lockupMetadataViewModel/title")).unwrap_or_default();
    match kind {
        "LOCKUP_CONTENT_TYPE_PLAYLIST" | "LOCKUP_CONTENT_TYPE_PODCAST" => Some(json!({
            "url": format!("https://www.youtube.com/playlist?list={id}"), "title": title,
            "thumbnails": pictures(lockup.pointer("/contentImage/collectionThumbnailViewModel/primaryThumbnail/thumbnailViewModel/image/sources")),
        })),
        "LOCKUP_CONTENT_TYPE_VIDEO" => {
            let rows = lockup.pointer("/metadata/lockupMetadataViewModel/metadata/contentMetadataViewModel/metadataRows");
            let channel = rows.and_then(|rows| said(rows.pointer("/0/metadataParts/0/text"))).unwrap_or_default();
            let badges = lockup.pointer("/contentImage/thumbnailViewModel/overlays").and_then(Value::as_array).cloned().unwrap_or_default();
            let badge_texts: Vec<String> = badges
                .iter()
                .flat_map(|overlay| {
                    let list = overlay
                        .pointer("/thumbnailBottomOverlayViewModel/badges")
                        .or_else(|| overlay.pointer("/thumbnailOverlayBadgeViewModel/thumbnailBadges"))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    list.into_iter().filter_map(|badge| badge.pointer("/thumbnailBadgeViewModel/text").and_then(Value::as_str).map(str::to_string))
                })
                .collect();
            let duration = badge_texts.iter().find_map(|text| seconds_of(text));
            let live = badge_texts.iter().any(|text| text.eq_ignore_ascii_case("live"));
            Some(json!({
                "id": id, "title": title, "channel": channel, "duration": duration,
                "live_status": if live { Some("is_live") } else { None },
                "thumbnails": pictures(lockup.pointer("/contentImage/thumbnailViewModel/image/sources")),
            }))
        }
        _ => None,
    }
}

/// A playlist in a search's results, drawn the older way.
fn from_playlist_renderer(renderer: &Value) -> Option<Value> {
    let id = renderer.get("playlistId")?.as_str()?;
    Some(json!({
        "url": format!("https://www.youtube.com/playlist?list={id}"),
        "title": said(renderer.get("title")).unwrap_or_default(),
        "channel": said(renderer.get("shortBylineText")),
        "thumbnails": pictures(renderer.pointer("/thumbnails/0/thumbnails")),
    }))
}

/// A video of a playlist, drawn the older way.
fn from_playlist_video(renderer: &Value) -> Option<Value> {
    let id = renderer.get("videoId")?.as_str()?;
    let duration = renderer.get("lengthSeconds").and_then(|l| l.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| l.as_f64()));
    let playable = renderer.get("isPlayable").and_then(Value::as_bool).unwrap_or(true);
    Some(json!({
        "id": id, "title": said(renderer.get("title")).unwrap_or_default(),
        "channel": said(renderer.get("shortBylineText")).unwrap_or_default(), "duration": duration,
        "availability": if playable { None } else { Some("private") },
        "thumbnails": pictures(renderer.pointer("/thumbnail/thumbnails")),
    }))
}

/// One item of a list of results, as a flat entry, or the way on to more of them.
fn item(entry: &Value, entries: &mut Vec<Value>, next: &mut Option<String>) {
    if let Some(found) = entry.get("videoRenderer").and_then(from_video_renderer) {
        entries.push(found);
    } else if let Some(found) = entry.get("lockupViewModel").and_then(from_lockup) {
        entries.push(found);
    } else if let Some(found) = entry.get("playlistRenderer").and_then(from_playlist_renderer) {
        entries.push(found);
    } else if let Some(found) = entry.get("playlistVideoRenderer").and_then(from_playlist_video) {
        entries.push(found);
    } else if let Some(token) = entry
        .pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
        .or_else(|| entry.pointer("/continuationItemViewModel/continuationCommand/innertubeCommand/continuationCommand/token"))
        .and_then(Value::as_str)
    {
        next.get_or_insert_with(|| token.to_string());
    }
}

/// Every list of results in an answer, in the order they stand: a search's sections, a
/// playlist's, and what a continuation appends. Shelves of other things (Shorts, "People also
/// watched") are not lists of results, and are passed over as yt-dlp passes them over.
fn walk(value: &Value, entries: &mut Vec<Value>, next: &mut Option<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                match key.as_str() {
                    "itemSectionRenderer" | "playlistVideoListRenderer" => {
                        for entry in inner.get("contents").and_then(Value::as_array).into_iter().flatten() {
                            item(entry, entries, next);
                        }
                    }
                    "appendContinuationItemsAction" => {
                        for entry in inner.get("continuationItems").and_then(Value::as_array).into_iter().flatten() {
                            if entry.get("itemSectionRenderer").is_some() {
                                walk(entry, entries, next);
                            } else {
                                item(entry, entries, next);
                            }
                        }
                    }
                    "sectionListRenderer" => {
                        for entry in inner.get("contents").and_then(Value::as_array).into_iter().flatten() {
                            if entry.get("continuationItemRenderer").is_some() {
                                item(entry, entries, next);
                            } else {
                                walk(entry, entries, next);
                            }
                        }
                    }
                    "shelfRenderer" | "reelShelfRenderer" | "engagementPanels" | "header" | "secondaryContents" => {}
                    _ => walk(inner, entries, next),
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|inner| walk(inner, entries, next)),
        _ => {}
    }
}

/// The flat entries of one answer, and the token for the next page of them.
pub fn entries_of(answer: &Value) -> (Vec<Value>, Option<String>) {
    let mut entries = Vec::new();
    let mut next = None;
    walk(answer, &mut entries, &mut next);
    (entries, next)
}

/// How many pages of a search are read at most for its twenty: yt-dlp reads on until it has
/// them, and a page is about twenty.
const SEARCH_PAGES: usize = 3;

/// `ytsearch20:` as yt-dlp reads it: the search's results, page after page, until there are
/// twenty or no more; [params] says videos or playlists alone.
pub fn search(query: &str, params: &str, wanted: usize, stopped: &dyn Fn() -> bool) -> Result<Value, Trouble> {
    let mut all = Vec::new();
    let mut answer = post(Client::Web, "search", json!({"query": query, "params": params}))?;
    for _ in 0..SEARCH_PAGES {
        if stopped() {
            return Err(Trouble::with(Failure::Failed, "Cancelled"));
        }
        let (entries, next) = entries_of(&answer);
        all.extend(entries);
        let Some(token) = next else { break };
        if all.len() >= wanted {
            break;
        }
        answer = post(Client::Web, "search", json!({"continuation": token}))?;
    }
    Ok(json!({ "entries": all }))
}

/// How many pages of a playlist are read at most: a hundred videos a page, five hundred kept.
const PLAYLIST_PAGES: usize = 6;

/// A playlist read as yt-dlp reads one with `--flat-playlist`: its name and its videos, the
/// first five hundred.
pub fn playlist(id: &str, stopped: &dyn Fn() -> bool) -> Result<Value, Trouble> {
    let mut answer = post(Client::Web, "browse", json!({"browseId": format!("VL{id}")}))?;
    if answer.get("contents").is_none() {
        return Err(Failure::Unavailable.into());
    }
    let title = said(answer.pointer("/metadata/playlistMetadataRenderer/title"))
        .or_else(|| said(answer.pointer("/header/playlistHeaderRenderer/title")))
        .unwrap_or_default();
    let mut all = Vec::new();
    for _ in 0..PLAYLIST_PAGES {
        if stopped() {
            return Err(Trouble::with(Failure::Failed, "Cancelled"));
        }
        let (entries, next) = entries_of(&answer);
        all.extend(entries);
        let Some(token) = next else { break };
        if all.len() >= 500 {
            break;
        }
        answer = post(Client::Web, "browse", json!({"continuation": token}))?;
    }
    Ok(json!({ "title": title, "entries": all }))
}

// ---- one video: what it is, and where its sound is ----

/// One of a video's streams of sound alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub itag: i64,
    pub url: String,
    pub mime: String,
    pub bitrate: i64,
    pub length: Option<u64>,
    /// `webm` (Opus) or `m4a` (AAC), as yt-dlp names them.
    pub ext: &'static str,
    /// Who asks for it: the client it was handed to, as yt-dlp asks with that client's agent.
    pub agent: &'static str,
}

/// What `player` says of a video: its details as yt-dlp's info has them, and its sound.
pub struct Player {
    pub info: Value,
    pub streams: Vec<Stream>,
}

/// Why a player answer is no video to fetch, in the phone's words for it (failed: "Sign in" and
/// "bot" are verification, "private" and "unavailable" the video's own answer).
fn refusal(status: &Value) -> Option<Trouble> {
    let state = status.get("status").and_then(Value::as_str).unwrap_or("");
    if state == "OK" {
        return None;
    }
    let reason = said(status.get("reason")).unwrap_or_default();
    let lower = reason.to_lowercase();
    let failure = if lower.contains("sign in") || Regex::new(r"(?i)\bbot\b").unwrap().is_match(&reason) {
        Failure::Verification
    } else if state == "LIVE_STREAM_OFFLINE" {
        Failure::Live
    } else if lower.contains("private") || lower.contains("unavailable") || state == "ERROR" || state == "UNPLAYABLE" {
        Failure::Unavailable
    } else {
        return Some(Trouble::with(Failure::Failed, if reason.is_empty() { state.to_string() } else { reason }));
    };
    Some(failure.into())
}

/// The streams of sound alone, the best first as yt-dlp's `bestaudio` takes it: not the one made
/// quieter (`drc`), the video's own language's where it has several, Opus before AAC, then the
/// fuller.
pub fn audio_streams(answer: &Value, agent: &'static str) -> Vec<Stream> {
    let formats = answer.pointer("/streamingData/adaptiveFormats").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut streams: Vec<(bool, bool, Stream)> = formats
        .iter()
        .filter_map(|format| {
            let mime = format.get("mimeType")?.as_str()?;
            if !mime.starts_with("audio/") {
                return None;
            }
            let url = format.get("url")?.as_str()?.to_string();
            let ext = if mime.starts_with("audio/webm") { "webm" } else if mime.starts_with("audio/mp4") { "m4a" } else { return None };
            let drc = format.get("isDrc").and_then(Value::as_bool).unwrap_or(false)
                || format.get("xtags").and_then(Value::as_str).is_some_and(|tags| tags.contains("drc"));
            let default = format.pointer("/audioTrack/audioIsDefault").and_then(Value::as_bool).unwrap_or(true);
            let length = format.get("contentLength").and_then(Value::as_str).and_then(|l| l.parse().ok());
            Some((
                drc,
                default,
                Stream {
                    itag: format.get("itag").and_then(Value::as_i64).unwrap_or(0),
                    url,
                    mime: mime.to_string(),
                    bitrate: format.get("bitrate").and_then(Value::as_i64).unwrap_or(0),
                    length,
                    ext,
                    agent,
                },
            ))
        })
        .collect();
    streams.sort_by(|(drc_a, default_a, a), (drc_b, default_b, b)| {
        drc_a
            .cmp(drc_b)
            .then(default_b.cmp(default_a))
            .then((b.ext == "webm").cmp(&(a.ext == "webm")))
            .then(b.bitrate.cmp(&a.bitrate))
    });
    streams.into_iter().map(|(_, _, stream)| stream).collect()
}

/// YouTube Music's own description of a song it made a video of ("Provided to YouTube by …",
/// "Auto-generated by YouTube."), read as yt-dlp 2026.10.26 reads it, its pattern word for word:
/// the song, its artists, its record. yt-dlp reads nothing else of the watch page's for these.
fn music_of_description(description: &str) -> Option<(String, String, String)> {
    if !description.trim().ends_with("\nAuto-generated by YouTube.") {
        return None;
    }
    static SONG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?s)(?:\n|^)(?P<track>[^\n·]+) · (?P<artist>[^\n]+)\n+(?P<album>[^\n]+)\n+",
            r"(?:℗\s*(?P<year>\d{4}))?(?:.+?\nReleased on\s*:\s*(?P<date>\d{4}-\d{2}-\d{2}))?",
            r"(?:.+?\nArtist\s*:\s*(?P<clean>[^\n]+)\n)?.+\nAuto-generated by YouTube\.\s*$",
        ))
        .unwrap()
    });
    let found = SONG.captures(description)?;
    let artists: Vec<String> = match found.name("clean") {
        Some(clean) => vec![clean.as_str().to_string()],
        None => found["artist"].split(" · ").map(|a| a.trim().to_string()).collect(),
    };
    Some((found["track"].trim().to_string(), artists.join(", "), found["album"].trim().to_string()))
}

/// The day a watch page says the video came out (`Jun 1, 2016`, `Premiered Jun 1, 2016`), as
/// yt-dlp writes `upload_date`.
fn upload_date(next: &Value) -> Option<String> {
    let mut date = None;
    fn look(value: &Value, date: &mut Option<String>) {
        match value {
            Value::Object(map) => {
                if let Some(text) = map.get("videoPrimaryInfoRenderer").and_then(|r| said(r.get("dateText"))) {
                    *date = Some(text);
                    return;
                }
                map.values().for_each(|inner| look(inner, date));
            }
            Value::Array(list) => list.iter().for_each(|inner| look(inner, date)),
            _ => {}
        }
    }
    look(next, &mut date);
    let text = date?;
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Z][a-z]{2}) (\d{1,2}), (\d{4})").unwrap());
    let found = DAY.captures(&text)?;
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = months.iter().position(|m| *m == &found[1])? + 1;
    Some(format!("{}{month:02}{:02}", &found[3], found[2].parse::<u32>().ok()?))
}

/// What yt-dlp's info says of a video, from the player's answer and the watch page's: the names
/// `metadata::prepare` reads, whether it is live, how long it is.
pub fn info_of(id: &str, answer: &Value, next: Option<&Value>) -> Value {
    let details = answer.get("videoDetails").cloned().unwrap_or(Value::Null);
    let description = details.get("shortDescription").and_then(Value::as_str).unwrap_or("").to_string();
    let live = details.get("isLive").and_then(Value::as_bool).unwrap_or(false);
    let upcoming = details.get("isUpcoming").and_then(Value::as_bool).unwrap_or(false);
    let mut info = json!({
        "id": id,
        "title": details.get("title"),
        "channel": details.get("author"),
        "uploader": details.get("author"),
        "duration": details.get("lengthSeconds").and_then(Value::as_str).and_then(|l| l.parse::<f64>().ok()),
        "is_live": live,
        "live_status": if live { Some("is_live") } else if upcoming { Some("is_upcoming") } else { None },
        "description": description,
        "webpage_url": format!("https://www.youtube.com/watch?v={id}"),
        "thumbnail": format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
    });
    let music = music_of_description(&description);
    if let Some((track, artist, album)) = music {
        info["track"] = Value::String(track);
        if !artist.is_empty() {
            info["artist"] = Value::String(artist);
        }
        if !album.is_empty() {
            info["album"] = Value::String(album);
        }
    }
    if let Some(date) = next.and_then(upload_date) {
        info["upload_date"] = Value::String(date);
    }
    info
}

/// What a video is (its name, whose, how long, and its day) and where its sound is: the Vision
/// Pro's player first, whose streams need no script and are fetched; the Samsung TV's, its
/// addresses made whole by the player script (`solver`), only where the Vision Pro's is refused.
/// yt-dlp asks the TV first, but from here every one of the TV's streams answered 403 while its
/// player said OK (no download began), and the Vision Pro's answered 200.
pub fn player(id: &str) -> Result<Player, Trouble> {
    // A visitor's name first, from the watch page, where nothing has been asked yet: the player
    // asked without one is the likelier to be answered with "confirm you're not a bot".
    let next = post(Client::Web, "next", json!({"videoId": id})).ok();
    let vision = post(Client::VisionOs, "player", body_for(id, None));
    let (answer, streams) = match vision {
        Ok(answer) if answer.get("playabilityStatus").and_then(refusal).is_none() && !audio_streams(&answer, VISION_AGENT).is_empty() => {
            let streams = audio_streams(&answer, VISION_AGENT);
            (answer, streams)
        }
        refused => {
            if let Ok(answer) = &refused {
                eprintln!("youtube: the Vision Pro's player refused ({:?}); the TV's asked", answer["playabilityStatus"]["reason"]);
            }
            match tv_player(id) {
                Ok((answer, streams)) if !streams.is_empty() => (answer, streams),
                Ok((answer, _)) => {
                    return Err(answer.get("playabilityStatus").and_then(refusal).unwrap_or_else(|| Failure::NoAudio.into()));
                }
                Err(trouble) => {
                    // The Vision Pro's own answer says best why, where it gave one.
                    return Err(refused.ok().and_then(|answer| answer.get("playabilityStatus").and_then(refusal)).unwrap_or(trouble));
                }
            }
        }
    };
    Ok(Player { info: info_of(id, &answer, next.as_ref()), streams })
}

/// The TV's streams of [id], for a download whose own streams were refused (store::fetch_sound).
pub fn other_streams(id: &str) -> Result<Vec<Stream>, Trouble> {
    tv_player(id).map(|(_, streams)| streams)
}

// ---- a video's captions, for a tape's words (src/tapes/captions.rs) ----

/// What yt-dlp's information says of a video's captions, from a player's answer: each of its
/// caption tracks, the video's own (`subtitles`) by language, the one YouTube made from the sound
/// (`asr`) as `<language>-orig` (`automatic_captions`), each in the forms yt-dlp lists, its address
/// with `fmt` set; the language spoken taken as the one YouTube heard. The translations YouTube
/// offers of the made one are left out: the phone's choice never takes them (addressIn).
pub fn captions_info(answer: &Value) -> crate::tapes::captions::CaptionsInfo {
    use crate::tapes::captions::{CaptionsInfo, Format};
    let mut info = CaptionsInfo::default();
    let tracks = answer.pointer("/captions/playerCaptionsTracklistRenderer/captionTracks").and_then(Value::as_array);
    for track in tracks.into_iter().flatten() {
        let (Some(base), Some(language)) = (track["baseUrl"].as_str(), track["languageCode"].as_str()) else { continue };
        let formats: Vec<Format> =
            ["json3", "srv1", "srv2", "srv3", "ttml", "vtt"].iter().map(|ext| Format { ext: ext.to_string(), url: format!("{base}&fmt={ext}") }).collect();
        if track["kind"].as_str() == Some("asr") {
            info.language.get_or_insert_with(|| language.to_string());
            info.automatic_captions.push((format!("{language}-orig"), formats));
        } else if !info.subtitles.iter().any(|(had, _)| had == language) {
            info.subtitles.push((language.to_string(), formats));
        }
    }
    info
}

/// The largest timed text read as a video's captions (the phone's MOST_TEXT_BYTES).
const MOST_CAPTIONS: u64 = 8 * 1024 * 1024;

/// What is said in the video [id], as its captions have it (YouTubeEngine.transcript): its
/// lines, none for a video without. The player is asked as the Vision Pro, which needs no script.
pub fn captions_of(id: &str) -> Result<Vec<crate::tapes::captions::Line>, Trouble> {
    let answer = post(Client::VisionOs, "player", body_for(id, None))?;
    if let Some(trouble) = answer.get("playabilityStatus").and_then(refusal) {
        return Err(trouble);
    }
    let Some(address) = crate::tapes::captions::address_in(&captions_info(&answer)) else { return Ok(Vec::new()) };
    let bytes = crate::web::get_bytes(&address, MOST_CAPTIONS).map_err(super::failure::of_web)?;
    let timed: Value = serde_json::from_slice(&bytes).map_err(|_| Trouble::from(Failure::Outdated))?;
    Ok(crate::tapes::captions::lines_of(&timed))
}

fn body_for(id: &str, sts: Option<u32>) -> Value {
    let mut playback = json!({"html5Preference": "HTML5_PREF_WANTS"});
    if let Some(sts) = sts {
        playback["signatureTimestamp"] = json!(sts);
    }
    json!({"videoId": id, "playbackContext": {"contentPlaybackContext": playback}, "contentCheckOk": true, "racyCheckOk": true})
}

/// The TV's player answer and its streams, their addresses made whole.
fn tv_player(id: &str) -> Result<(Value, Vec<Stream>), Trouble> {
    let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).user_agent(WEB_AGENT).build();
    let mut script = {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        super::solver::current(&agent)?
    };
    let mut answer = post(Client::TvSamsung, "player", body_for(id, Some(script.sts)))?;
    if answer.get("playabilityStatus").and_then(refusal).is_some() {
        return Ok((answer, Vec::new()));
    }
    if let Some(Value::Array(formats)) = answer.pointer_mut("/streamingData/adaptiveFormats") {
        super::solver::unlock(&mut script, formats)?;
    }
    let streams = audio_streams(&answer, TV_AGENT);
    Ok((answer, streams))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/youtube").join(name);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn a_recorded_search_reads_as_the_phones_twenty() {
        let (entries, next) = entries_of(&recorded("search.json"));
        assert!(next.is_some(), "the way on to more is kept");
        let videos = super::super::data::results(&json!({ "entries": entries }), 20);
        assert_eq!(videos.len(), 20);
        let first = &videos[0];
        assert_eq!(first.id, "BI6Nk1cXBvk");
        assert_eq!(first.title, "Barış Manço - Dağlar Dağlar");
        assert_eq!(first.channel, "netd müzik");
        assert_eq!(first.duration, Some(265.));
        assert!(first.thumbnail.as_deref().is_some_and(|t| t.starts_with("https://i.ytimg.com/vi/BI6Nk1cXBvk/")));
    }

    #[test]
    fn a_recorded_playlist_search_reads_as_playlists() {
        let (entries, _) = entries_of(&recorded("playlist-search.json"));
        let lists = super::super::data::playlists(&json!({ "entries": entries }));
        assert!(!lists.is_empty());
        assert_eq!(lists[0].id, "PL51kOUr0Vi5y4DZEl-jk-S68uN1PyWv96");
        assert_eq!(lists[0].title, "Barış Manço - Tüm Şarkılar");
        assert!(lists.iter().all(|list| list.is_playlist() && list.url.starts_with("https://www.youtube.com/playlist?list=")));
    }

    #[test]
    fn a_recorded_playlist_reads_its_videos_and_the_way_on() {
        let (entries, next) = entries_of(&recorded("playlist.json"));
        assert!(next.is_some());
        let videos = super::super::data::results(&json!({ "entries": entries }), 500);
        assert_eq!(videos.len(), 12);
        assert_eq!(videos[0].id, "Cicd1Ju0asM");
        assert_eq!(videos[0].title, "Dağlar Dağlar");
        assert_eq!(videos[0].channel, "barismancotv");
        assert_eq!(videos[0].duration, Some(204.));
    }

    #[test]
    fn a_recorded_player_answer_gives_opus_first() {
        let answer = recorded("player.json");
        assert!(answer.get("playabilityStatus").and_then(refusal).is_none());
        let streams = audio_streams(&answer, TV_AGENT);
        assert_eq!(streams.iter().map(|s| s.itag).collect::<Vec<_>>(), vec![251, 249, 140, 139]);
        let info = info_of("5fc1hPIEKY0", &answer, None);
        assert_eq!(info["title"], "Barış Manço - Dağlar Dağlar");
        assert_eq!(info["channel"], "Emre Müzik Official");
        assert_eq!(info["duration"], 202.);
    }

    #[test]
    fn youtube_musics_own_description_names_the_song() {
        let description = "Provided to YouTube by Universal Music Group\n\nSong Name · First Artist · Second Artist\n\nThe Record\n\n℗ 2001 Label\n\nReleased on: 2001-05-01\n\nAuto-generated by YouTube.";
        assert_eq!(
            music_of_description(description),
            Some(("Song Name".into(), "First Artist, Second Artist".into(), "The Record".into()))
        );
        assert_eq!(music_of_description("Just a video\n"), None);
    }

    #[test]
    fn a_videos_captions_read_as_yt_dlp_lists_them() {
        let answer = json!({"captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=x&lang=en", "languageCode": "en", "vssId": ".en"},
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=x&lang=tr&kind=asr", "languageCode": "tr", "vssId": "a.tr", "kind": "asr"},
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=x&lang=tr", "languageCode": "tr", "vssId": ".tr"},
        ]}}});
        let info = captions_info(&answer);
        assert_eq!(info.language.as_deref(), Some("tr"));
        assert_eq!(info.subtitles.iter().map(|(l, _)| l.as_str()).collect::<Vec<_>>(), vec!["en", "tr"]);
        assert_eq!(info.automatic_captions[0].0, "tr-orig");
        // The video's own, in the language spoken, as timed text.
        assert_eq!(
            crate::tapes::captions::address_in(&info).as_deref(),
            Some("https://www.youtube.com/api/timedtext?v=x&lang=tr&fmt=json3")
        );
        assert_eq!(captions_info(&json!({})), crate::tapes::captions::CaptionsInfo::default());
    }

    /// Asks YouTube for a video's captions: `cargo test --release -- --ignored youtube_gives_captions`.
    #[test]
    #[ignore]
    fn youtube_gives_captions() {
        let lines = captions_of("dQw4w9WgXcQ").unwrap();
        assert!(!lines.is_empty());
    }

    #[test]
    fn refusals_are_the_phones_failures() {
        let bot = json!({"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you’re not a bot"});
        assert_eq!(refusal(&bot).unwrap().failure, Failure::Verification);
        let gone = json!({"status": "ERROR", "reason": "Video unavailable"});
        assert_eq!(refusal(&gone).unwrap().failure, Failure::Unavailable);
    }

    #[test]
    fn lengths_read_as_seconds() {
        assert_eq!(seconds_of("4:25"), Some(265.));
        assert_eq!(seconds_of("1:02:03"), Some(3723.));
        assert_eq!(seconds_of("LIVE"), None);
    }

    /// What each client YouTube is asked as answers for a video's player, said and not judged:
    /// `cargo test --release -- --ignored --nocapture each_client_answers`.
    #[test]
    #[ignore]
    fn each_client_answers() {
        let first = |stream: &Stream| {
            let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).user_agent(stream.agent).build();
            match agent.get(&format!("{}&range=0-65535", stream.url)).call() {
                Ok(answer) => format!("{}", answer.status()),
                Err(ureq::Error::Status(status, _)) => format!("{status}"),
                Err(error) => format!("{error}"),
            }
        };
        for id in ["dQw4w9WgXcQ", "Q0NIM4uSNXw", "cSZf8ZYHV7o", "PPIzV262Qco", "RpVkaTXxEzs"] {
            let _ = post(Client::Web, "next", json!({"videoId": id}));
            match tv_player(id) {
                Ok((answer, streams)) => eprintln!("{id} TV: {} {} streams, first {:?}", answer["playabilityStatus"]["status"], streams.len(), streams.first().map(first)),
                Err(trouble) => eprintln!("{id} TV: {trouble}"),
            }
            match post(Client::VisionOs, "player", body_for(id, None)) {
                Ok(answer) => {
                    let streams = audio_streams(&answer, VISION_AGENT);
                    eprintln!("{id} VisionOS: {} {:?} {} streams, first {:?}", answer["playabilityStatus"]["status"], answer["playabilityStatus"]["reason"], streams.len(), streams.first().map(first))
                }
                Err(trouble) => eprintln!("{id} VisionOS: {trouble}"),
            }
        }
    }

    /// Asks YouTube itself: one search. `cargo test --release -- --ignored youtube_answers`.
    #[test]
    #[ignore]
    fn youtube_answers_a_search() {
        let answer = search("barış manço dağlar dağlar", VIDEOS_ONLY, 20, &|| false).unwrap();
        assert!(!super::super::data::results(&answer, 20).is_empty());
    }
}
