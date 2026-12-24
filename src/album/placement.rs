//! Where on a record a download was fetched for (the phone's lib/album/placement.ts): carried on
//! the download's video as `placement`, and written down for the song it became as a correction
//! of its own (placedRow), so that it stands on its record, at its place, the moment it is in.

use serde_json::{Value, json};

use crate::details::store::{self, Row};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Placement {
    pub album: String,
    pub album_artist: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub track: u32,
    pub disc: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
}

impl Placement {
    /// As the download's video carries it.
    pub fn to_value(&self) -> Value {
        let mut place = json!({
            "album": self.album, "title": self.title, "artist": self.artist, "track": self.track,
            "disc": self.disc, "year": self.year, "genre": self.genre,
        });
        if let Some(by) = &self.album_artist {
            place["albumArtist"] = json!(by);
        }
        place
    }

    /// Where on the record, as a word (slotOf): `1:7` for disc one's seventh.
    pub fn slot(&self) -> String {
        slot_of(self.disc, self.track)
    }
}

pub fn slot_of(disc: Option<u32>, track: u32) -> String {
    format!("{}:{track}", disc.unwrap_or(1))
}

/// The placement a download's [video] carries, where it carries a whole one (placementOf): a
/// record, a name and a number at least.
pub fn placement_of(video: &Value) -> Option<Placement> {
    let place = video.get("placement").filter(|p| p.is_object())?;
    let text = |key: &str| place[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let whole = |key: &str| place[key].as_f64().filter(|n| n.fract() == 0. && *n > 0.).map(|n| n as u32);
    Some(Placement {
        album: text("album")?,
        album_artist: text("albumArtist"),
        title: text("title")?,
        artist: text("artist"),
        track: whole("track")?,
        disc: whole("disc"),
        year: whole("year").map(|y| y as i32),
        genre: text("genre"),
    })
}

/// The correction a song fetched for [place] is given (placedRow): its record, its place, its
/// names; none where somebody corrected it by hand already, which stands.
pub fn placed_row(track_id: &str, place: &Placement, existing: Option<&Row>) -> Option<Row> {
    if existing.is_some_and(Row::manual) {
        return None;
    }
    let stored = |url: &Option<String>| url.as_deref().is_some_and(|u| u.starts_with("file://"));
    Some(Row {
        track_id: track_id.into(),
        status: "manual".into(),
        source: Some("manual".into()),
        title: Some(place.title.clone()),
        artist: place.artist.clone(),
        album: Some(place.album.clone()),
        album_artist: place.album_artist.clone(),
        genre: place.genre.clone().or_else(|| existing.and_then(|row| row.genre.clone())),
        year: place.year.map(i64::from).or_else(|| existing.and_then(|row| row.year)),
        artwork_url: existing.map(|row| row.artwork_url.clone()).filter(stored).flatten(),
        track_number: Some(i64::from(place.track)),
        disc_number: place.disc.map(i64::from),
        ..Row::default()
    })
}

/// The song [track_id] that has just come in filed under the record its download was fetched
/// for, where its [video] says there is one (fileUnderAlbum): whether anything was written.
pub fn file_under_album(db: &rusqlite::Connection, track_id: &str, video: &Value) -> bool {
    let Some(place) = placement_of(video) else { return false };
    let existing = store::read(db, track_id).ok().flatten();
    let Some(row) = placed_row(track_id, &place, existing.as_ref()) else { return false };
    store::save(db, &row, crate::details::now_ms()).is_ok()
}
