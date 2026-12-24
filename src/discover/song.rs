//! A song as the catalogue recommends it (the phone's core.ts `Song`: db/discover.ts's
//! `Discovery` with whether its artist is somebody's own, its score, its tags and length, and
//! whatever else the pool puts on it). Discover's state is kept as JSON in the shared database's
//! `discover_state`, written by whichever of the phone and the desktop made the list last, so a
//! song is read and written to the phone's letter: its fields under the phone's names, a field
//! that may be absent written only where it was there, a whole number written without a point,
//! and anything this side does not know of carried through as it was found.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::js;
use super::why::Why;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    /// The recording's id in the catalogue, or a shop's number in that shape (`songs::shop_song_id`).
    pub recording_mbid: String,
    pub title: String,
    pub artist: String,
    pub artist_mbid: String,
    #[serde(default)]
    pub release: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The artists already listened to that led here, as one readable line, the strongest first,
    /// joined by ` · `.
    #[serde(default)]
    pub because: String,
    /// By an artist somebody already plays.
    pub familiar: bool,
    #[serde(serialize_with = "js::write_number")]
    pub score: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "js::present", serialize_with = "js::write_present_number", skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<Option<f64>>,
    /// The build it came from (a string or a number): what the list's chance is drawn from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<Value>,
    /// How hard the artist it is on the list for pulls, from nought to one (`policy::select_songs`).
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "js::write_maybe_number")]
    pub share: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    #[serde(default, deserialize_with = "js::present", serialize_with = "js::write_present_number", skip_serializing_if = "Option::is_none")]
    pub listens: Option<Option<f64>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Song {
    /// Its length in seconds, where it is known.
    pub fn duration(&self) -> Option<f64> {
        self.duration_sec.flatten()
    }
}
