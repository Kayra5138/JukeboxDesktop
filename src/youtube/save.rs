//! A fetched song tagged and put in the music folder, as the phone does it: the tags yt-dlp's
//! `--embed-metadata` has FFmpeg write (the song's name, whose it is and its record as the
//! catalogue or the video said, the day it was put up, the video's description and its address),
//! and the file named by the song's name in the folder the library is read from (the phone's
//! LibraryImport: its safeName, and a name taken already given ` (1)` as Android's media store
//! gives it).

use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::file::TaggedFileExt;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};
use serde_json::Value;

use super::failure::{Failure, Trouble};
use super::metadata::Meta;

/// The longest stem a name is cut to; its ending is kept on top of this (MAX_STEM).
const MAX_STEM: usize = 120;

/// What may be saved, by its ending (AUDIO_EXTENSIONS).
const AUDIO: &[&str] = &["mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "wma", "mp4", "m4b"];

/// [name] as a file may be called (safeName): what a folder refuses made spaces, cut to its
/// length counted as Java counts (UTF-16), its ending held aside and kept; `track` where nothing
/// is left, and an mp3 where its ending is none of a song's.
pub fn safe_name(name: &str) -> String {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if AUDIO.contains(&ext.to_lowercase().as_str()) => (stem, Some(ext.to_lowercase())),
        _ => (name, None),
    };
    let replaced: String = stem.chars().map(|c| if "\\/:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cut = String::new();
    let mut units = 0;
    for c in collapsed.trim().chars() {
        // A character that would be cut between its two halves is left out, as `take` and
        // dropDanglingSurrogate leave it.
        if units + c.len_utf16() > MAX_STEM {
            break;
        }
        units += c.len_utf16();
        cut.push(c);
    }
    let cut = cut.trim();
    let stem = if cut.is_empty() { "track" } else { cut };
    format!("{stem}.{}", extension.as_deref().unwrap_or("mp3"))
}

/// Where [name] goes in [folder]: itself, or with ` (1)`, ` (2)`… where it is taken.
pub fn free_place(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (1..)
        .map(|n| folder.join(if ext.is_empty() { format!("{stem} ({n})") } else { format!("{stem} ({n}).{ext}") }))
        .find(|path| !path.exists())
        .expect("a free name")
}

/// Writes the tags yt-dlp has written into [path]: [meta] for the names, and from [info] the
/// day it was put up (`upload_date`), its description and its address (`webpage_url`, which
/// FFmpeg writes as the comment). An empty artist or record is no tag, as FFmpeg writes none.
pub fn tag(path: &Path, meta: &Meta, info: &Value) -> Result<(), Trouble> {
    fn refused(e: impl std::fmt::Display) -> Trouble {
        Trouble { failure: Failure::Failed, detail: Some(format!("tags not written: {e}")), lasting: true }
    }
    let file = lofty::read_from_path(path).map_err(refused)?;
    let mut tag = Tag::new(file.primary_tag_type());
    tag.set_title(meta.title.clone());
    if !meta.artist.is_empty() {
        tag.set_artist(meta.artist.clone());
    }
    if !meta.album.is_empty() {
        tag.set_album(meta.album.clone());
    }
    let text = |key: &str| info.get(key).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(str::to_string);
    if let Some(date) = text("upload_date") {
        tag.insert_text(ItemKey::RecordingDate, date);
    }
    if let Some(description) = text("description") {
        tag.insert_text(ItemKey::Description, description);
    }
    if let Some(address) = text("webpage_url") {
        tag.set_comment(address);
    }
    tag.save_to_path(path, WriteOptions::default()).map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_phones() {
        assert_eq!(safe_name("AC/DC: Back in Black.mp3"), "AC DC Back in Black.mp3");
        assert_eq!(safe_name("Artist - Song.OPUS"), "Artist - Song.opus");
        assert_eq!(safe_name("???.m4a"), "track.m4a");
        assert_eq!(safe_name("No ending"), "No ending.mp3");
        let long = format!("{}.flac", "a".repeat(200));
        assert_eq!(safe_name(&long), format!("{}.flac", "a".repeat(120)));
        // Cut between the halves of an emoji, the half is not kept.
        let emoji = format!("{}😀tail.mp3", "a".repeat(119));
        assert_eq!(safe_name(&emoji), format!("{}.mp3", "a".repeat(119)));
    }

    #[test]
    fn a_name_taken_is_numbered() {
        let folder = std::env::temp_dir().join(format!("jukebox-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Song.mp3"), b"x").unwrap();
        assert_eq!(free_place(&folder, "Song.mp3"), folder.join("Song (1).mp3"));
        assert_eq!(free_place(&folder, "Other.mp3"), folder.join("Other.mp3"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
