//! What is typed into the search, turned into what is asked of YouTube, and what YouTube
//! answers turned into the videos the tab lists: the phone's YouTubeData.kt, line for line. The
//! answers it reads are yt-dlp's "flat" entries (an id, a title, a channel, pictures, a length,
//! whether it is live), which `innertube` makes from YouTube's own answers as yt-dlp does, so
//! that what is kept and what is passed over is the phone's own choice.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::failure::{Failure, Trouble};

/// One video found, or a playlist (the phone's YouTubeVideo / YouTubePlaylist), as a job keeps
/// it: the same names in the same file, `youtube-downloads.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    /// `playlist` for a playlist found by a search; a video's is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The playlist a video was read from, for the list made of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_playlist: Option<SourcePlaylist>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourcePlaylist {
    pub id: String,
    pub name: String,
}

impl Video {
    pub fn is_playlist(&self) -> bool {
        self.kind.as_deref() == Some("playlist")
    }
}

const HOSTS: &[&str] = &["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be", "www.youtu.be"];

fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The watch address of the video [id] (url).
pub fn url(id: &str) -> Result<String, Trouble> {
    if !is_video_id(id) {
        return Err(Failure::InvalidVideo.into());
    }
    Ok(format!("https://www.youtube.com/watch?v={id}"))
}

/// The address of a file to fetch as it is, not a video: a podcast's episode (direct). A web
/// address and nothing else, of a length an address is.
pub fn direct(address: &str) -> Result<String, Trouble> {
    let value = address.trim();
    let length = value.chars().count();
    if !(10..=2000).contains(&length) || !(value.starts_with("https://") || value.starts_with("http://")) {
        return Err(Failure::InvalidVideo.into());
    }
    Ok(value.to_string())
}

/// Where a job's video is fetched from: its own address for a file, YouTube's for a video (urlOf).
pub fn url_of(video: &Value) -> Result<String, Trouble> {
    if video.get("direct").and_then(Value::as_bool) == Some(true) {
        direct(video.get("url").and_then(Value::as_str).unwrap_or(""))
    } else {
        url(video.get("id").and_then(Value::as_str).unwrap_or(""))
    }
}

/// What is asked for [text]: a search (`ytsearch20:` and the words, as the phone hands yt-dlp)
/// or, for a link, the video it is of (input).
pub fn input(text: &str) -> Result<String, Trouble> {
    let value = text.trim();
    if value.is_empty() || value.chars().count() > 500 {
        return Err(Failure::Query.into());
    }
    let link = value.contains("://")
        || ["www.", "youtu.be/", "youtube.com/", "music.youtube.com/", "m.youtube.com/"].iter().any(|start| value.starts_with(start));
    if !link {
        return Ok(format!("ytsearch20:{value}"));
    }
    let uri = parse(value).ok_or(Trouble::from(Failure::VideoLink))?;
    if !allowed(&uri, value) {
        return Err(Failure::VideoLink.into());
    }
    let segments: Vec<&str> = uri.path_segments().map(|s| s.filter(|p| !p.is_empty()).collect()).unwrap_or_default();
    let host = uri.host_str().unwrap_or("").to_lowercase();
    let id = if host.ends_with("youtu.be") {
        segments.first().map(|s| s.to_string())
    } else if matches!(segments.first(), Some(&"shorts" | &"embed" | &"live")) {
        segments.get(1).map(|s| s.to_string())
    } else if uri.path() == "/watch" {
        uri.query().unwrap_or("").split('&').find_map(|part| part.strip_prefix("v=")).map(str::to_string)
    } else {
        None
    };
    match id {
        Some(id) if is_video_id(&id) => url(&id),
        _ => Err(Failure::NotAVideo.into()),
    }
}

/// A link as java.net.URI reads it: the scheme added where it was left off.
fn parse(value: &str) -> Option<url::Url> {
    let whole = if value.contains("://") { value.to_string() } else { format!("https://{value}") };
    // java.net.URI refuses what is not an address at all (a space, a stray `%`), and so does this.
    if whole.contains(char::is_whitespace) {
        return None;
    }
    url::Url::parse(&whole).ok()
}

/// One of YouTube's hosts, over http or https, with no name and password and no port of its own;
/// [written] as it was typed, since the parsed address forgets a port that is its scheme's own.
fn allowed(uri: &url::Url, written: &str) -> bool {
    matches!(uri.scheme(), "http" | "https")
        && uri.host_str().is_some_and(|host| HOSTS.contains(&host.to_lowercase().as_str()))
        && uri.username().is_empty()
        && uri.password().is_none()
        && uri.port().is_none()
        // url drops a port that is the scheme's own; java.net.URI keeps it, and the phone refuses it.
        && !explicit_port(written)
}

fn explicit_port(written: &str) -> bool {
    let after = written.split("://").nth(1).unwrap_or(written);
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    authority.rsplit_once(':').is_some_and(|(_, port)| port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty())
}

/// A playlist's name made a search for playlists, or its link the list's own address (playlistQuery).
pub fn playlist_query(text: &str) -> Result<String, Trouble> {
    let value = text.trim();
    if !(1..=500).contains(&value.chars().count()) {
        return Err(Failure::PlaylistQuery.into());
    }
    let link = value.contains("://")
        || ["www.", "youtube.com/", "m.youtube.com/", "music.youtube.com/", "youtu.be/"].iter().any(|start| value.starts_with(start));
    if link {
        return playlist_input(value);
    }
    Ok(format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D", form_encode(value)))
}

/// java.net.URLEncoder's way: spaces as `+`, letters, digits and `.-*_` as they are.
pub(super) fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b' ' => out.push('+'),
            b if b.is_ascii_alphanumeric() || b".-*_".contains(&b) => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A playlist's link as its one address, `https://www.youtube.com/playlist?list=…` (playlistInput).
pub fn playlist_input(text: &str) -> Result<String, Trouble> {
    let value = text.trim();
    if !(1..=500).contains(&value.chars().count()) {
        return Err(Failure::PlaylistLink.into());
    }
    let uri = parse(value).ok_or(Trouble::from(Failure::PlaylistLink))?;
    if !allowed(&uri, value) {
        return Err(Failure::PlaylistLink.into());
    }
    let id = uri.query().unwrap_or("").split('&').find_map(|part| part.strip_prefix("list="));
    match id {
        Some(id) if (2..=150).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') => {
            Ok(format!("https://www.youtube.com/playlist?list={id}"))
        }
        _ => Err(Failure::NoPlaylist.into()),
    }
}

/// A field that may be missing or null, as a string; JSON's null is none.
fn text<'a>(json: &'a Value, key: &str) -> Option<&'a str> {
    json.get(key).and_then(Value::as_str)
}

fn https(value: Option<&str>) -> Option<String> {
    value.filter(|v| v.starts_with("https://")).map(str::to_string)
}

/// The last of a list of pictures, the largest as yt-dlp lists them.
fn last_thumbnail(json: &Value) -> Option<&str> {
    json.get("thumbnails").and_then(Value::as_array).and_then(|all| all.last()).and_then(|last| text(last, "url"))
}

/// The playlists a search for them found (playlists): each by its one address, twenty at most.
pub fn playlists(json: &Value) -> Vec<Video> {
    let Some(entries) = json.get("entries").and_then(Value::as_array) else { return Vec::new() };
    let mut out: Vec<Video> = Vec::new();
    for item in entries {
        let Ok(url) = playlist_input(text(item, "url").unwrap_or("")) else { continue };
        let id = url.split_once("list=").map_or("", |(_, id)| id).to_string();
        if out.iter().any(|known| known.id == id) {
            continue;
        }
        let thumbnail = https(text(item, "thumbnail")).or_else(|| https(last_thumbnail(item)));
        out.push(Video {
            id,
            url,
            title: text(item, "title").filter(|t| !t.trim().is_empty()).unwrap_or("YouTube playlist").to_string(),
            channel: text(item, "channel").filter(|c| *c != "null").unwrap_or("").to_string(),
            thumbnail,
            duration: None,
            kind: Some("playlist".into()),
            source_playlist: None,
        });
        if out.len() == 20 {
            break;
        }
    }
    out
}

/// One flat entry as a video, or none for one that cannot be fetched: private, for members,
/// deleted, live or still to come (video).
pub fn video(json: &Value) -> Option<Video> {
    let id = text(json, "id").unwrap_or("");
    let availability = text(json, "availability").unwrap_or("");
    let title = text(json, "title").unwrap_or("");
    let live = json.get("is_live").and_then(Value::as_bool).unwrap_or(false);
    let status = text(json, "live_status").unwrap_or("");
    if ["private", "premium_only", "subscriber_only"].contains(&availability)
        || ["[Deleted video]", "[Private video]"].contains(&title)
        || !is_video_id(id)
        || live
        || ["is_live", "is_upcoming"].contains(&status)
    {
        return None;
    }
    let thumbnail = https(text(json, "thumbnail")).or_else(|| https(last_thumbnail(json)));
    let channel = text(json, "channel").filter(|c| !c.trim().is_empty()).or_else(|| text(json, "uploader")).unwrap_or("");
    let duration = json.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.);
    Some(Video {
        id: id.to_string(),
        url: url(id).ok()?,
        title: if title.trim().is_empty() { "YouTube audio".into() } else { title.to_string() },
        channel: channel.to_string(),
        thumbnail,
        duration,
        kind: None,
        source_playlist: None,
    })
}

/// The videos of a search or a playlist, each once, [limit] at most (results).
pub fn results(json: &Value, limit: usize) -> Vec<Video> {
    let Some(entries) = json.get("entries").and_then(Value::as_array) else { return video(json).into_iter().collect() };
    let mut out: Vec<Video> = Vec::new();
    for entry in entries {
        let Some(found) = video(entry) else { continue };
        if out.iter().any(|known| known.id == found.id) {
            continue;
        }
        out.push(found);
        if out.len() == limit {
            break;
        }
    }
    out
}

/// A folder a download may go to, written as the phone writes it: under Music and nowhere else
/// (folder).
pub fn folder(value: &str) -> Result<String, Trouble> {
    let parts: Vec<&str> = value.trim_matches('/').split('/').collect();
    if parts.first() != Some(&"Music") || parts.iter().any(|p| p.trim().is_empty() || *p == "." || *p == ".." || p.contains('\\')) {
        return Err(Failure::Folder.into());
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    //! The phone's own YouTubeDataTest.kt, case for case.
    use super::*;
    use serde_json::json;

    const ID: &str = "BaW_jenozKc";

    #[test]
    fn search_does_not_become_shell_or_downloader_options() {
        assert_eq!(input(" artist - song ").unwrap(), "ytsearch20:artist - song");
        assert_eq!(input("--exec touch /tmp/example").unwrap(), "ytsearch20:--exec touch /tmp/example");
    }

    #[test]
    fn accepts_canonical_short_mobile_music_and_shorts_links() {
        for link in [
            format!("https://www.youtube.com/watch?v={ID}&list=PL123"),
            format!("https://youtu.be/{ID}?t=3"),
            format!("https://music.youtube.com/watch?v={ID}"),
            format!("https://m.youtube.com/watch?v={ID}"),
            format!("youtube.com/shorts/{ID}"),
            format!("youtu.be/{ID}"),
            format!("https://www.youtube.com/live/{ID}"),
        ] {
            assert_eq!(input(&link).unwrap(), url(ID).unwrap(), "{link}");
        }
    }

    #[test]
    fn refuses_other_hosts_and_non_video_links() {
        for link in [
            format!("https://youtube.com.evil.test/watch?v={ID}"),
            "https://evil.test/".into(),
            "file:///etc/passwd".into(),
            format!("https://user@youtube.com/watch?v={ID}"),
            format!("https://youtube.com:443/watch?v={ID}"),
            "https://youtube.com/playlist?list=PL123".into(),
            "https://youtube.com/watch?v=bad".into(),
        ] {
            assert!(input(&link).is_err(), "{link}");
        }
    }

    #[test]
    fn missing_flat_metadata_is_nullable_and_live_results_are_excluded() {
        let entry = json!({"id": ID, "title": "Track", "uploader": "Channel"});
        let result = video(&entry).unwrap();
        assert_eq!(result.duration, None);
        assert_eq!(result.thumbnail, None);
        assert_eq!(result.channel, "Channel");
        let mut live = entry.clone();
        live["is_live"] = json!(true);
        assert!(video(&live).is_none());
        let mut upcoming = entry.clone();
        upcoming["live_status"] = json!("is_upcoming");
        assert!(video(&upcoming).is_none());
    }

    #[test]
    fn deduplicates_and_ignores_non_video_results() {
        let entry = json!({"id": ID, "title": "Track"});
        let response = json!({"entries": [entry, entry, {"id": "PL123"}]});
        assert_eq!(results(&response, 20).len(), 1);
    }

    #[test]
    fn playlist_links_are_canonical_and_reject_other_hosts() {
        assert_eq!(
            playlist_input(&format!("https://music.youtube.com/watch?v={ID}&list=PL123&index=2")).unwrap(),
            "https://www.youtube.com/playlist?list=PL123"
        );
        assert_eq!(playlist_input("youtube.com/playlist?list=PL123").unwrap(), "https://www.youtube.com/playlist?list=PL123");
        for link in [
            "https://youtube.com.evil.test/playlist?list=PL123".to_string(),
            "https://user@youtube.com/playlist?list=PL123".into(),
            "file:///playlist?list=PL123".into(),
            format!("https://youtube.com/watch?v={ID}"),
            "https://youtube.com/playlist?list=PL%26bad".into(),
        ] {
            assert!(playlist_input(&link).is_err(), "{link}");
        }
    }

    #[test]
    fn playlists_keep_more_than_twenty_and_exclude_private_and_deleted_videos() {
        let mut entries: Vec<Value> = (0..60).map(|n| json!({"id": format!("{n:0>11}"), "title": format!("Track {n}")})).collect();
        entries.push(json!({"id": ID, "title": "[Deleted video]"}));
        entries.push(json!({"id": ID, "availability": "private"}));
        let response = json!({"entries": entries});
        assert_eq!(results(&response, 20).len(), 20);
        assert_eq!(results(&response, 500).len(), 60);
    }

    #[test]
    fn playlist_names_become_filtered_searches_and_links_stay_links() {
        assert_eq!(
            playlist_query(" rock & jazz ").unwrap(),
            "https://www.youtube.com/results?search_query=rock+%26+jazz&sp=EgIQAw%3D%3D"
        );
        assert_eq!(playlist_query("youtube.com/playlist?list=PL123").unwrap(), "https://www.youtube.com/playlist?list=PL123");
        assert!(playlist_query("https://evil.test/playlist?list=PL123").is_err());
    }

    #[test]
    fn playlist_search_only_returns_canonical_playlist_cards() {
        let list = json!({"url": "https://www.youtube.com/playlist?list=PL123", "title": "Rock"});
        let entries = json!({"entries": [list, list, {"url": format!("https://youtube.com/watch?v={ID}")},
            {"url": "https://evil.test/playlist?list=PL999"}]});
        let found = playlists(&entries);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind.as_deref(), Some("playlist"));
        assert_eq!(found[0].id, "PL123");
    }

    #[test]
    fn destination_cannot_escape_music() {
        assert_eq!(folder("/Music/Albums/").unwrap(), "Music/Albums");
        for bad in ["Downloads", "Music/../Documents", "Music//Album", "Music/./Album", "Music/Album\\bad"] {
            assert!(folder(bad).is_err(), "{bad}");
        }
    }
}
