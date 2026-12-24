//! What a list holds (the phone's lists/memberIds.ts): what was put in it, what carries its tag,
//! or what a smart list's rules find today, by id, in its order. Members whose files are not
//! here are in it: they are files, and the list has them; whoever plays them keeps to the library.

use rusqlite::Connection;

use super::smart::{self, SmartTrack};
use super::store;
use crate::library::Track;

/// The ids [id] holds, a smart list's found among [music] (the library's songs, the tapes left
/// out); none for a list that is no more (listMemberIds).
pub fn member_ids(shared: &Connection, id: i64, music: &[Track]) -> Vec<String> {
    let Some(list) = store::lists(shared).unwrap_or_default().into_iter().find(|list| list.id == id) else { return Vec::new() };
    if list.smart() {
        let songs: Vec<&Track> = music.iter().collect();
        let (tracks, stats) = smart_tracks(shared, &songs);
        let rules = smart::read_smart_rules(list.rules.as_deref());
        return smart::smart_list_ids(&tracks, &rules, &stats, crate::library::now_ms(), &mut smart::coin());
    }
    if let Some(tag) = &list.tag {
        // In the library's order, as what carries a tag is listed.
        let tagged: std::collections::HashSet<String> = store::tagged(shared, tag).unwrap_or_default().into_iter().collect();
        return music.iter().filter(|track| tagged.contains(&track.id)).map(|track| track.id.clone()).collect();
    }
    store::members(shared).unwrap_or_default().remove(&id).unwrap_or_default()
}

/// The library's songs as a smart list's rules ask about them, with what is known of each
/// beyond its file (mergeMetadata's genre and year, its tags), and what has been listened to.
/// The names are the file's: the phone's lookups are not laid over them here yet.
pub fn smart_tracks(shared: &rusqlite::Connection, songs: &[&Track]) -> (Vec<SmartTrack>, smart::Stats) {
    let tags = store::tags(shared).unwrap_or_default();
    let found = store::genres_and_years(shared).unwrap_or_default();
    let tracks = songs
        .iter()
        .map(|track| {
            let (genre, year) = found.get(&track.id).cloned().unwrap_or_default();
            SmartTrack {
                id: track.id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                album_artist: track.album_artist.clone(),
                genre,
                year,
                tags: tags.get(&track.id).cloned().unwrap_or_default(),
                // A song the library will not date has nought.
                added_at: Some(track.added_at).filter(|&at| at > 0),
                duration_sec: track.duration_sec,
            }
        })
        .collect();
    (tracks, store::stats(shared).unwrap_or_default())
}

