//! Where a download belongs: the record it was fetched to complete, and its place on it (the
//! phone's album/placement.ts, `placementOf`). A file downloaded on its own knows none of this,
//! so what was already known when the download was asked for travels with it, on the video the
//! job is made from, and is read back off the job when the file arrives. The desktop reads it so
//! far only to tell what a download was filed as (`discover::verify`); filing a record's missing
//! tracks by download, the rest of the phone's file, comes with that.

use serde_json::Value;

/// A place on a record (Placement): the record's name as the library shows it, its album artist
/// where one was said (absent from a job asked for before records had album artists), the song,
/// its place, its disc (none on a record of one disc), year and genre.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub album: String,
    pub album_artist: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub track: u32,
    pub disc: Option<u32>,
    pub year: Option<u32>,
    pub genre: Option<String>,
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_string)
}

fn whole(value: Option<&Value>) -> Option<u32> {
    let number = value?.as_f64()?;
    (number.fract() == 0. && number > 0. && number <= f64::from(u32::MAX)).then_some(number as u32)
}

/// The place a job's video carries, or None where it carries none (placementOf). Read with
/// suspicion: it has been through the phone's own storage and back, and what this answers is
/// written into the library.
pub fn placement_of(video: &Value) -> Option<Placement> {
    let said = video.get("placement").filter(|said| said.is_object())?;
    let album = text(said.get("album"))?;
    let title = text(said.get("title"))?;
    let track = whole(said.get("track"))?;
    Some(Placement {
        album,
        album_artist: text(said.get("albumArtist")),
        title,
        artist: text(said.get("artist")),
        track,
        disc: whole(said.get("disc")),
        year: whole(said.get("year")),
        genre: text(said.get("genre")),
    })
}
