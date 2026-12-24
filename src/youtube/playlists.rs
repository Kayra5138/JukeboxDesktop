//! A playlist downloaded from YouTube made into a list of the app's (the phone's
//! db/youtubePlaylists.ts and youtube/playlistSync.ts): its name, its order, and its songs put in
//! as they arrive. What was asked for is written down before anything is fetched
//! (`youtube:playlist-imports:v1`, the phone's setting), so that a song that comes after the app
//! was closed still finds its list; each reading of the queue then puts in what has come, in the
//! playlist's order, without putting a song in twice or back after somebody took it out.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::data::Video;

/// The setting the imports are written in, the phone's.
const KEY: &str = "youtube:playlist-imports:v1";

/// One video of a playlist brought in, and the song it became once it did (ImportedItem).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub video_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Import {
    source_id: String,
    playlist_id: i64,
    items: Vec<Item>,
}

/// What reconciling came to: the list's order, the items with what became of them, and whether
/// anything changed.
#[derive(Debug, PartialEq)]
pub struct Reconciled {
    pub order: Vec<String>,
    pub receipts: Vec<Item>,
    pub changed: bool,
}

/// [items] put into a list whose songs are [current], as [jobs] have brought them in
/// (reconcilePlaylist): a song that came late goes before the songs after it that are in
/// already, nothing is put in twice, and a song somebody took out is not put back.
pub fn reconcile_playlist(items: &[Item], current: &[String], jobs: &[Value]) -> Reconciled {
    let mut order = current.to_vec();
    let mut receipts = items.to_vec();
    let mut changed = false;
    for index in 0..receipts.len() {
        let Some(job) = super::view::job_for_video(jobs, &receipts[index].video_id) else { continue };
        let Some(track) = job.get("trackId").and_then(Value::as_str).map(str::to_string) else { continue };
        if job.get("status").and_then(Value::as_str) != Some("done") || receipts[index].track_id.as_deref() == Some(track.as_str()) {
            continue;
        }
        if !order.contains(&track) {
            let following = receipts[index + 1..].iter().find_map(|next| next.track_id.as_ref().filter(|t| order.contains(t)).cloned());
            let at = following.and_then(|t| order.iter().position(|o| *o == t)).unwrap_or(order.len());
            order.insert(at, track.clone());
        }
        receipts[index].track_id = Some(track);
        changed = true;
    }
    Reconciled { order, receipts, changed }
}

fn read(database: &Connection) -> Vec<Import> {
    database
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |row| row.get::<_, String>(0))
        .ok()
        // A record that will not parse is none: kept, it broke every sync after it for good.
        .and_then(|said| serde_json::from_str(&said).ok())
        .unwrap_or_default()
}

fn write(database: &Connection, imports: &[Import]) -> rusqlite::Result<()> {
    let said = serde_json::to_string(imports).unwrap_or_else(|_| "[]".into());
    database.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, said],
    )?;
    Ok(())
}

fn list_is_there(database: &Connection, id: i64) -> bool {
    database.query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |_| Ok(())).is_ok()
}

fn members(database: &Connection, id: i64) -> Vec<String> {
    let Ok(mut asked) = database.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position") else { return Vec::new() };
    asked.query_map([id], |row| row.get::<_, String>(0)).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
}

/// The playlist [videos] were read from, written down as a list to be filled before any of them
/// is fetched (registerYouTubePlaylist): made now under the playlist's name, or the one made
/// before if it is still there; [owned] are the videos the library has a file of already, by
/// song, which go into it now, in their places, as the others will when they arrive.
pub fn register(database: &Connection, videos: &[Video], owned: &std::collections::HashMap<String, String>, at: i64) -> rusqlite::Result<()> {
    let Some(source) = videos.first().and_then(|video| video.source_playlist.clone()) else { return Ok(()) };
    database.execute_batch("SAVEPOINT importing")?;
    let done = (|| {
        let mut imports = read(database);
        let found = imports.iter().position(|entry| entry.source_id == source.id);
        let at_entry = match found {
            Some(index) if list_is_there(database, imports[index].playlist_id) => index,
            _ => {
                let fresh = Import { source_id: source.id.clone(), playlist_id: crate::lists::write::create_list(database, &source.name, at)?, items: Vec::new() };
                // Downloaded from YouTube: brought in, as far as the Lists tab's chips are concerned.
                database.execute("UPDATE playlists SET origin = 'youtube' WHERE id = ?1", [fresh.playlist_id])?;
                match found {
                    Some(index) => {
                        imports[index] = fresh;
                        index
                    }
                    None => {
                        imports.push(fresh);
                        imports.len() - 1
                    }
                }
            }
        };
        let entry = &mut imports[at_entry];
        for video in videos {
            if !entry.items.iter().any(|item| item.video_id == video.id) {
                entry.items.push(Item { video_id: video.id.clone(), track_id: None });
            }
        }
        write(database, &imports)
    })();
    match done {
        Ok(()) => database.execute_batch("RELEASE importing")?,
        Err(error) => {
            database.execute_batch("ROLLBACK TO importing; RELEASE importing")?;
            return Err(error);
        }
    }
    if !owned.is_empty() {
        // Put in as if fetched: a finished job of each is all the list needs to place it.
        let jobs: Vec<Value> = owned.iter().map(|(video, track)| serde_json::json!({"status": "done", "trackId": track, "video": {"id": video}})).collect();
        sync(database, &jobs, at)?;
    }
    Ok(())
}

/// Every list brought in from YouTube brought up to date by what [jobs] have brought
/// (syncYouTubePlaylists); answers whether any changed. A list somebody deleted stays deleted
/// until the playlist is downloaded again.
pub fn sync(database: &Connection, jobs: &[Value], at: i64) -> rusqlite::Result<bool> {
    let mut imports = read(database);
    let mut changed = false;
    database.execute_batch("SAVEPOINT filling")?;
    let done = (|| {
        for entry in imports.iter_mut() {
            if !list_is_there(database, entry.playlist_id) {
                continue;
            }
            let update = reconcile_playlist(&entry.items, &members(database, entry.playlist_id), jobs);
            if !update.changed {
                continue;
            }
            for (position, track) in update.order.iter().enumerate() {
                database.execute(
                    "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(playlist_id, track_id) DO UPDATE SET position = excluded.position",
                    params![entry.playlist_id, track, position as i64, at],
                )?;
            }
            database.execute("UPDATE playlists SET updated_at = ?1 WHERE id = ?2", params![at, entry.playlist_id])?;
            entry.items = update.receipts;
            changed = true;
        }
        if changed {
            write(database, &imports)?;
        }
        Ok(())
    })();
    match done {
        Ok(()) => database.execute_batch("RELEASE filling")?,
        Err(error) => {
            database.execute_batch("ROLLBACK TO filling; RELEASE filling")?;
            return Err(error);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    //! Held to the phone's own answers (data/discover/playlists.json, written by
    //! scripts/discover/playlists.mjs from playlistSync.ts on the cases of its tests), and the
    //! list itself made and filled in a database of the phone's schema.
    use super::*;

    #[test]
    fn a_playlist_is_reconciled_as_the_phone_does() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/discover/playlists.json");
        let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for case in cases["reconcile"].as_array().unwrap() {
            let items: Vec<Item> = serde_json::from_value(case["items"].clone()).unwrap();
            let current: Vec<String> = serde_json::from_value(case["current"].clone()).unwrap();
            let jobs = case["jobs"].as_array().unwrap();
            let made = reconcile_playlist(&items, &current, jobs);
            let said = &case["result"];
            assert_eq!(made.order, serde_json::from_value::<Vec<String>>(said["order"].clone()).unwrap(), "{}", case["name"]);
            assert_eq!(made.receipts, serde_json::from_value::<Vec<Item>>(said["receipts"].clone()).unwrap(), "{}", case["name"]);
            assert_eq!(made.changed, said["changed"].as_bool().unwrap(), "{}", case["name"]);
        }
    }

    #[test]
    fn a_downloaded_playlist_becomes_a_list_filled_as_its_songs_arrive() {
        let database = Connection::open_in_memory().unwrap();
        crate::db::migrate(&database).unwrap();
        let video = |id: &str| Video {
            id: id.into(),
            source_playlist: Some(super::super::data::SourcePlaylist { id: "PL1".into(), name: "Road trip".into() }),
            ..Default::default()
        };
        let videos = vec![video("aaaaaaaaaaa"), video("bbbbbbbbbbb"), video("ccccccccccc")];
        let owned = std::collections::HashMap::from([("ccccccccccc".to_string(), "desktop:3".to_string())]);
        register(&database, &videos, &owned, 1_000).unwrap();
        let (id, name, origin): (i64, String, String) = database.query_row("SELECT id, name, origin FROM playlists", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((name.as_str(), origin.as_str()), ("Road trip", "youtube"));
        assert_eq!(members(&database, id), vec!["desktop:3"]);
        let done = |video: &str, track: &str| serde_json::json!({"id": video, "status": "done", "trackId": track, "video": {"id": video}});
        assert!(sync(&database, &[done("bbbbbbbbbbb", "desktop:2")], 2_000).unwrap());
        assert_eq!(members(&database, id), vec!["desktop:2", "desktop:3"]);
        // The first came last, and stands first.
        assert!(sync(&database, &[done("aaaaaaaaaaa", "desktop:1"), done("bbbbbbbbbbb", "desktop:2")], 3_000).unwrap());
        assert_eq!(members(&database, id), vec!["desktop:1", "desktop:2", "desktop:3"]);
        // Read again, nothing changes.
        assert!(!sync(&database, &[done("aaaaaaaaaaa", "desktop:1"), done("bbbbbbbbbbb", "desktop:2")], 4_000).unwrap());
        // The same playlist downloaded again is the same list.
        register(&database, &videos, &Default::default(), 5_000).unwrap();
        assert_eq!(database.query_row("SELECT COUNT(*) FROM playlists", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
}
