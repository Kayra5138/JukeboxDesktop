//! Discover's own files, and the songs listened to and not kept (the phone's DiscoverFiles.kt):
//! each fetched song in a folder named by its job beside the database, with a `track.json` that
//! says what it is, out of the library until somebody keeps it. Folders are addressed by job
//! ids, never by paths handed in, and a job id is held to the shape of one.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::failure::{Failure, Trouble};
use crate::library::{self, Track};
use crate::places;

/// Storing, reading, keeping and letting go are done one at a time: a tidy that came while a song
/// was being copied into the library could otherwise take the song's folder from under the copy.
static LOCK: Mutex<()> = Mutex::new(());

fn root() -> PathBuf {
    if cfg!(any(test, feature = "testing")) {
        return std::env::temp_dir().join(format!("jukebox-test-discover-{}", std::process::id()));
    }
    places::discover_files()
}

/// The folder of job [id], or none for an id that is not one (directory).
fn directory(id: &str) -> Option<PathBuf> {
    super::queue::is_key(id).then(|| root().join(id))
}

fn read(id: &str) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(directory(id)?.join("track.json")).ok()?).ok()
}

fn write(id: &str, row: &Value) -> Result<(), Trouble> {
    let folder = directory(id).ok_or(Failure::NotHere)?;
    places::write_whole(&folder.join("track.json"), &row.to_string()).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))
}

fn file_url(path: &Path) -> Value {
    url::Url::from_file_path(path).map_or(Value::Null, |u| json!(u.to_string()))
}

/// What a song listened to is known by in the player and the history, and one of Discover's
/// (the phone's `listen:` and `discover:` ids, from its job).
pub fn track_id_of(id: &str, listen: bool) -> String {
    format!("{}:{id}", if listen { "listen" } else { "discover" })
}

/// Puts a fetched song where Discover keeps its own, and answers the track it now is (store).
///
/// As little as can be done, because somebody may be waiting to hear it: the file is moved and
/// not copied, its length is the one the video was chosen for where that is known and read out
/// of the file only where it is not, and the sleeve is whatever has arrived by now (the one the
/// list showed, and for a song listened to the video's own); one that has not is added when it
/// does, by [picture].
pub fn store(id: &str, audio: &Path, video: &Value, info_title: &str, info_artist: &str, album: Option<&str>) -> Result<Value, Trouble> {
    let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let folder = directory(id).ok_or(Failure::NotHere)?;
    std::fs::create_dir_all(&folder).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    let ext = audio.extension().and_then(|e| e.to_str()).unwrap_or("m4a");
    let file = folder.join(format!("{id}.{ext}"));
    let _ = std::fs::remove_file(&file);
    if std::fs::rename(audio, &file).is_err() {
        std::fs::copy(audio, &file).map_err(|e| Trouble::with(Failure::Failed, e.to_string()))?;
    }
    let known = video.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.);
    let duration = known.unwrap_or_else(|| length_of(&file));
    let listen = video.get("listen").and_then(Value::as_bool).unwrap_or(false);
    let cover = video.get("discoverCover").and_then(Value::as_str);
    let sleeve = super::sleeve::kept(cover).or_else(|| if listen { super::sleeve::thumbnail_kept(video) } else { None });
    let said = |key: &str, otherwise: &str| video.get(key).and_then(Value::as_str).map_or_else(|| otherwise.to_string(), str::to_string);
    let row = json!({
        "id": track_id_of(id, listen),
        "uri": file_url(&file),
        "title": said("discoveryTitle", info_title),
        "artist": said("discoveryArtist", info_artist),
        "album": album.filter(|a| !a.trim().is_empty()),
        "artworkUri": sleeve.as_deref().map_or(Value::Null, file_url),
        "durationSec": duration,
        "filename": file.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        "folder": null,
        "trackNumber": null,
        "addedAt": library::now_ms(),
    });
    write(id, &row)?;
    Ok(row)
}

/// How long a file is, read out of it: what is done only where the video did not say.
fn length_of(file: &Path) -> f64 {
    use lofty::prelude::AudioFile;
    lofty::read_from_path(file).map_or(0., |tagged| tagged.properties().duration().as_secs_f64())
}

/// Gives a stored song the sleeve that came after it; answers whether there was still a song to
/// give it to (picture).
pub fn picture(id: &str, sleeve: &Path) -> bool {
    let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let Some(mut row) = track_row(id) else { return false };
    row["artworkUri"] = file_url(sleeve);
    write(id, &row).is_ok()
}

fn track_row(id: &str) -> Option<Value> {
    let row = read(id)?;
    let file = directory(id)?.join(row.get("filename").and_then(Value::as_str)?);
    std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() > 0).then_some(row)
}

/// What job [id] stored, while its file is there (track).
pub fn track(id: &str) -> Option<Value> {
    let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    track_row(id)
}

/// The sleeve of a song of Discover's or one listened to, by its id as the player has it
/// (`discover:` or `listen:` and its job; sleeve_of's): those songs are out of the library, and no
/// small cover is made for them (they were bare in the queue).
pub fn sleeve_of_played(track_id: &str) -> Option<PathBuf> {
    sleeve_of(track_id.strip_prefix("discover:").or_else(|| track_id.strip_prefix("listen:"))?)
}

/// The song job [id] stored as the player takes one: its own id (`listen:` or `discover:`), its
/// file out of the library, and its names as the list or the video gave them.
pub fn track_of(id: &str) -> Option<Track> {
    let row = track(id)?;
    track_from(&row)
}

/// A stored song's row as a track of the player's.
pub fn track_from(row: &Value) -> Option<Track> {
    let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_string);
    let path = url::Url::parse(&text("uri")?).ok()?.to_file_path().ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    Some(Track {
        genre: None,
        id: text("id")?,
        filename: text("filename").unwrap_or_default(),
        folder: String::new(),
        title: text("title").unwrap_or_default(),
        artist: text("artist").filter(|a| !a.is_empty()),
        album: text("album"),
        album_artist: None,
        track: None,
        duration_sec: row.get("durationSec").and_then(Value::as_f64).unwrap_or(0.),
        size: meta.len(),
        modified: meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64),
        added_at: row.get("addedAt").and_then(Value::as_i64).unwrap_or(0),
        disc: None,
        year: None,
        path,
    })
}

/// The stored sleeve of job [id]'s song, where it has one.
pub fn sleeve_of(id: &str) -> Option<PathBuf> {
    let uri = track(id)?.get("artworkUri")?.as_str()?.to_string();
    url::Url::parse(&uri).ok()?.to_file_path().ok().filter(|p| p.is_file())
}

/// Copies job [id]'s song into the music folder, under its name, and answers the library song it
/// became (promote; the phone's LibraryImport.fromDownload). The private copy stays until it is
/// let go: the player may be playing from it this moment.
pub fn promote(id: &str) -> Result<String, Trouble> {
    let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let row = track_row(id).ok_or(Failure::NotHere)?;
    let file = directory(id).ok_or(Failure::NotHere)?.join(row.get("filename").and_then(Value::as_str).unwrap_or(""));
    let title = row.get("title").and_then(Value::as_str).unwrap_or("track").to_string();
    super::store::publish(&file, &title, true)
}

/// Lets go of the folders of jobs [ids], all but those the player's queue has ([protected], by
/// their tracks' ids) or that a download is still busy with; answers which went (clean).
pub fn clean(ids: &[String], protected: &[String], active: &[String]) -> Vec<String> {
    let _held = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    ids.iter()
        .filter(|id| {
            if protected.contains(&track_id_of(id, false)) || protected.contains(&track_id_of(id, true)) || active.contains(id) {
                return false;
            }
            match directory(id) {
                Some(folder) => !folder.exists() || std::fs::remove_dir_all(&folder).is_ok(),
                None => false,
            }
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOB: &str = "00000000-0000-4000-8000-000000000001";

    #[test]
    fn a_song_is_stored_read_and_let_go_by_its_job() {
        let made = std::env::temp_dir().join(format!("jukebox-discover-made-{}", std::process::id()));
        std::fs::create_dir_all(&made).unwrap();
        let audio = made.join("audio.ogg");
        std::fs::write(&audio, b"not really sound").unwrap();
        let video = json!({"id": "dQw4w9WgXcQ", "duration": 212.0, "listen": true, "discoveryTitle": "Never", "discoveryArtist": "Rick"});
        let row = store(JOB, &audio, &video, "Video title", "Channel", Some("Record")).unwrap();
        assert_eq!(row["id"], json!(format!("listen:{JOB}")));
        assert_eq!(row["title"], json!("Never"));
        assert_eq!(row["durationSec"], json!(212.0));
        assert_eq!(row["filename"], json!(format!("{JOB}.ogg")));
        let song = track_of(JOB).unwrap();
        assert_eq!(song.id, format!("listen:{JOB}"));
        assert_eq!(song.artist.as_deref(), Some("Rick"));
        assert!(song.path.is_file());
        // Its sleeve, by the id the player plays it under; none for a song of the library.
        let sleeve = made.join("sleeve.jpg");
        std::fs::write(&sleeve, b"a picture").unwrap();
        assert!(picture(JOB, &sleeve));
        assert_eq!(sleeve_of_played(&format!("listen:{JOB}")), Some(sleeve.clone()));
        assert_eq!(sleeve_of_played(JOB), None);
        // Not a job's id: no folder is named after it.
        assert!(track("../../etc").is_none());
        // Kept for the queue while it is there.
        assert!(clean(&[JOB.to_string()], &[format!("listen:{JOB}")], &[]).is_empty());
        assert_eq!(clean(&[JOB.to_string()], &[], &[]), vec![JOB.to_string()]);
        assert!(track(JOB).is_none());
        let _ = std::fs::remove_dir_all(&made);
        let _ = std::fs::remove_dir_all(root());
    }
}
