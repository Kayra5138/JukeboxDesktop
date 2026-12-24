//! A song's cover as its details put it right (the phone's GeneralTab: its `Cover`, `removable`,
//! `hasCover`, what Save writes of it, and siblingCover.ts's recordCover): kept as it is, chosen
//! (a picture of somebody's own, or the one a lookup found), or taken off; nothing of it written
//! until Save, so that a picture chosen and thought better of leaves the old one where it was.

use std::collections::HashMap;

use super::store::Row;
use crate::albums::album_key;
use crate::covers::held::is_stored;
use crate::library::Track;
use crate::lookup::records::CoverIndex;
use crate::text::trim_js;

/// What the cover is going to be once the details are saved (Cover).
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Cover {
    /// The one it had.
    #[default]
    Kept,
    /// A picture of the app's own (`file://`): one chosen, the record's, or one a lookup found.
    Chosen(String),
    /// Taken off: the file's own picture shows again, and nothing hands it the record's.
    Removed,
}

impl Cover {
    pub fn changed(&self) -> bool {
        *self != Cover::Kept
    }

    /// Whether there is a cover of the app's own to take off (removable): one chosen, or kept
    /// where its row has one or its record gave it one. The picture in the file is the file's,
    /// and taking one out of a file is not something the app does.
    pub fn removable(&self, stored: Option<&Row>, held: Option<&str>) -> bool {
        match self {
            Cover::Chosen(_) => true,
            Cover::Removed => false,
            Cover::Kept => stored.is_some_and(|row| row.artwork_url.as_deref().is_some_and(|a| !a.is_empty())) || is_stored(held),
        }
    }

    /// Whether the song has a cover of the app's own, saved or about to be (hasCover): a lookup
    /// does not offer its record's cover in place of one somebody put there.
    pub fn has_cover(&self, stored: Option<&Row>, held: Option<&str>) -> bool {
        match self {
            Cover::Chosen(_) => true,
            Cover::Removed => false,
            Cover::Kept => is_stored(stored.and_then(|row| row.artwork_url.as_deref())) || is_stored(held),
        }
    }

    /// The row's cover and when it was taken off, as Save writes them over [kept] (save): taken
    /// off on purpose, so that nothing hands it back from the rest of the record; chosen again,
    /// and that is over.
    pub fn saved(&self, kept: Option<&Row>, now: i64) -> (Option<String>, Option<i64>) {
        match self {
            Cover::Chosen(uri) => (Some(uri.clone()), None),
            Cover::Removed => (None, Some(now)),
            Cover::Kept => (kept.and_then(|row| row.artwork_url.clone()), kept.and_then(|row| row.cover_removed_at)),
        }
    }
}

/// The cover the other songs of a record already have (recordCover): for the details, which ask
/// about a record by the names in its boxes, typed or just found, before anything is saved. The
/// record is [album] by [album_artist] as they stand, [artist] the song's own; the song [except]
/// is left out, so that its own cover is never what it is offered. None for a record nobody named
/// and for one none of whose songs has a cover.
pub fn record_cover(
    album: Option<&str>,
    album_artist: Option<&str>,
    artist: Option<&str>,
    except: &str,
    library: &[Track],
    rows: &HashMap<String, Row>,
    shared: &HashMap<String, String>,
) -> Option<String> {
    let album = album.filter(|album| !trim_js(album).is_empty())?;
    let key = album_key(album, album_artist);
    let others: Vec<Track> = library.iter().filter(|track| track.id != except).cloned().collect();
    CoverIndex::of(&others, rows, shared).pick(&key, Some(artist))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(artwork: Option<&str>, removed: Option<i64>) -> Row {
        Row { track_id: "desktop:1".into(), status: "matched".into(), artwork_url: artwork.map(String::from), cover_removed_at: removed, ..Row::default() }
    }

    /// The phone's GeneralTab: what can be taken off, what counts as a cover of the app's own,
    /// and what Save writes, for each of the three.
    #[test]
    fn decides_the_cover_as_the_phone_does() {
        let own = row(Some("file:///a.jpg"), None);
        let web = row(Some("https://example.com/a.jpg"), None);
        let held = Some("file:///record.jpg");
        let chosen = Cover::Chosen("file:///chosen.jpg".into());
        assert!(chosen.removable(None, None) && chosen.has_cover(None, None));
        assert!(!Cover::Removed.removable(Some(&own), held) && !Cover::Removed.has_cover(Some(&own), held));
        assert!(Cover::Kept.removable(Some(&own), None) && Cover::Kept.has_cover(Some(&own), None));
        // An address only: there is something to take off, but no picture of the app's own.
        assert!(Cover::Kept.removable(Some(&web), None) && !Cover::Kept.has_cover(Some(&web), None));
        assert!(Cover::Kept.removable(None, held) && Cover::Kept.has_cover(None, held));
        assert!(!Cover::Kept.removable(None, None) && !Cover::Kept.has_cover(None, Some("https://example.com/b.jpg")));

        let kept = row(Some("file:///a.jpg"), Some(5));
        assert_eq!(Cover::Kept.saved(Some(&kept), 9), (Some("file:///a.jpg".into()), Some(5)));
        assert_eq!(chosen.saved(Some(&kept), 9), (Some("file:///chosen.jpg".into()), None));
        assert_eq!(Cover::Removed.saved(Some(&kept), 9), (None, Some(9)));
        assert_eq!(Cover::Kept.saved(None, 9), (None, None));
    }

    fn track(id: &str, artist: &str, album: Option<&str>) -> Track {
        Track {
            genre: None,
            id: id.into(),
            path: std::path::PathBuf::from(format!("/music/{id}.mp3")),
            filename: format!("{id}.mp3"),
            folder: "Music/Jukebox/".into(),
            title: id.into(),
            artist: Some(artist.into()),
            album: album.map(String::from),
            album_artist: None,
            track: None,
            duration_sec: 0.,
            size: 0,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        }
    }

    /// The record's cover is what most of its other songs wear, never the song's own, and none
    /// for a record nobody named or a song by somebody else on a record that is one artist's.
    #[test]
    fn offers_the_cover_the_rest_of_the_record_has() {
        let library = vec![
            track("a", "Band", Some("Night")),
            track("b", "Band", Some("Night")),
            track("c", "Band", Some("Night")),
            track("d", "Band", Some("Night")),
        ];
        let mut rows = HashMap::new();
        rows.insert("a".to_string(), Row { track_id: "a".into(), status: "manual".into(), artwork_url: Some("file:///own.jpg".into()), ..Row::default() });
        let shared: HashMap<String, String> =
            [("b", "file:///night.jpg"), ("c", "file:///night.jpg")].into_iter().map(|(id, uri)| (id.to_string(), uri.to_string())).collect();
        let cover = |album, artist, except| record_cover(album, None, Some(artist), except, &library, &rows, &shared);
        assert_eq!(cover(Some("night "), "Band", "d").as_deref(), Some("file:///night.jpg"));
        // Its own left out: with b's taken away, c's and a's are one each, and the first met wins.
        assert_eq!(cover(Some("Night"), "Band", "b").as_deref(), Some("file:///own.jpg"));
        assert_eq!(cover(Some("  "), "Band", "d"), None);
        assert_eq!(cover(None, "Band", "d"), None);
        assert_eq!(cover(Some("Night"), "Somebody Else", "d"), None);
        assert_eq!(cover(Some("Elsewhere"), "Band", "d"), None);
    }
}
