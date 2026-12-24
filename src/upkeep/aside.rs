//! What is set aside (the phone's library/setAsideRule.ts and setAside.ts): one song, a record,
//! an artist, a list, a folder, a tag.
//!
//! Set aside is not left out. A song set aside is in the library as before: on its record,
//! under its artist and its folder, found by a search, in its lists, and played when any of
//! those is played. It is kept out of two things only, the Tracks view and the songs picked to
//! keep the music going, which is where a record of a hundred and seventy pieces from a game
//! drowns the rest. Nothing is deleted or moved, and bringing it back is undoing a row of the
//! shared `set_aside` table, which the phone reads and writes the same.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{Connection, params};

use crate::library::Track;

/// What can be set aside, in the order the page lists them (SET_ASIDE_KINDS).
pub const KINDS: [&str; 6] = ["album", "artist", "list", "folder", "tag", "track"];

/// Everything set aside, by kind: a song by its id, a record and an artist by their keys, a list
/// by its id, a folder by its path, a tag by its name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SetAside {
    kinds: HashMap<&'static str, BTreeSet<String>>,
}

impl SetAside {
    /// The rows of the table as they are read back (setAsideOf); a kind the phone does not
    /// know is passed over.
    pub fn of<'a>(rows: impl IntoIterator<Item = (&'a str, &'a str)>) -> SetAside {
        let mut out = SetAside::default();
        for (kind, key) in rows {
            if let Some(kind) = KINDS.iter().find(|k| **k == kind) {
                out.kinds.entry(kind).or_default().insert(key.to_string());
            }
        }
        out
    }

    /// The keys set aside of [kind].
    pub fn keys(&self, kind: &str) -> impl Iterator<Item = &String> {
        self.kinds.get(kind).into_iter().flatten()
    }

    pub fn has(&self, kind: &str, key: &str) -> bool {
        self.kinds.get(kind).is_some_and(|keys| keys.contains(key))
    }

    fn any_of(&self, kind: &str) -> bool {
        self.kinds.get(kind).is_some_and(|keys| !keys.is_empty())
    }

    /// Whether anything at all is set aside, so that a library with nothing set aside costs
    /// nothing (anySetAside).
    pub fn any(&self) -> bool {
        KINDS.iter().any(|kind| self.any_of(kind))
    }
}

/// A folder as a path (folderPath, hiding.ts): forward slashes, none doubled, none at either end.
pub fn folder_path(path: &str) -> String {
    let forward = path.replace('\\', "/");
    let mut out = String::with_capacity(forward.len());
    for c in forward.chars() {
        if c == '/' && out.ends_with('/') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('/').to_string()
}

/// Whether [path] is [folder] or somewhere inside it (isUnder, hiding.ts): by whole steps of the
/// path, whatever the case, so that `Music/Rec` does not take `Music/Records` with it; an empty
/// folder holds nothing.
pub fn is_under(path: Option<&str>, folder: &str) -> bool {
    let theirs = folder_path(folder).to_lowercase();
    let Some(path) = path.filter(|_| !theirs.is_empty()) else { return false };
    let ours = folder_path(path).to_lowercase();
    ours == theirs || ours.starts_with(&format!("{theirs}/"))
}

/// A tag as compared: case is never a difference between two.
fn tag_of(tag: &str) -> String {
    crate::text::trim_js(tag).to_lowercase()
}

/// What a song is set aside by of its own: its id, its folder and its tags.
pub struct Held<'a> {
    pub id: &'a str,
    pub folder: Option<&'a str>,
    pub tags: &'a [String],
}

/// The groups of songs the screens key records and artists by, and what a list holds today;
/// each asked for only where one of its kind is set aside.
pub struct Groups<'a> {
    pub albums: Box<dyn FnOnce() -> Vec<(String, Vec<String>)> + 'a>,
    pub artists: Box<dyn FnOnce() -> Vec<(String, Vec<String>)> + 'a>,
    pub list: Box<dyn Fn(&str) -> Vec<String> + 'a>,
}

/// The ids of the songs among [tracks] that are set aside (setAsideIds): each by itself, on a
/// record set aside, by an artist set aside, in a list set aside (whatever it holds today),
/// under a folder set aside or wearing a tag set aside.
pub fn set_aside_ids(tracks: &[Held], rules: &SetAside, groups: Groups) -> HashSet<String> {
    let mut out = HashSet::new();
    if !rules.any() {
        return out;
    }
    out.extend(rules.keys("track").cloned());
    let mut within = |list: Vec<(String, Vec<String>)>, kind: &str| {
        for (key, ids) in list {
            if rules.has(kind, &key) {
                out.extend(ids);
            }
        }
    };
    if rules.any_of("album") {
        within((groups.albums)(), "album");
    }
    if rules.any_of("artist") {
        within((groups.artists)(), "artist");
    }
    for key in rules.keys("list") {
        out.extend((groups.list)(key));
    }
    let folders: Vec<&String> = rules.keys("folder").collect();
    let tags: HashSet<String> = rules.keys("tag").map(|tag| tag_of(tag)).collect();
    if !folders.is_empty() || !tags.is_empty() {
        for track in tracks {
            if out.contains(track.id) {
                continue;
            }
            if folders.iter().any(|folder| is_under(track.folder, folder)) || track.tags.iter().any(|tag| tags.contains(&tag_of(tag))) {
                out.insert(track.id.to_string());
            }
        }
    }
    out
}

/// What is set aside now, as the shared database keeps it; nothing where it cannot be read.
pub fn rules(shared: &Connection) -> SetAside {
    let read = || -> rusqlite::Result<Vec<(String, String)>> {
        let mut query = shared.prepare("SELECT kind, key FROM set_aside")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    let rows = read().unwrap_or_default();
    SetAside::of(rows.iter().map(|(kind, key)| (kind.as_str(), key.as_str())))
}

/// Sets [keys] of [kind] aside, or brings them back (setAsideMany), all at once.
pub fn set_aside(shared: &Connection, kind: &str, keys: &[String], aside: bool, now: i64) -> rusqlite::Result<()> {
    let work = crate::db::work(shared)?;
    for key in keys {
        if aside {
            work.execute("INSERT OR IGNORE INTO set_aside (kind, key, added_at) VALUES (?1, ?2, ?3)", params![kind, key, now])?;
        } else {
            work.execute("DELETE FROM set_aside WHERE kind = ?1 AND key = ?2", params![kind, key])?;
        }
        // The paired phone sets it aside too (docs/sync-protocol.md §5.2, `aside`).
        crate::sync::aside_changed(&work, kind, key, aside);
    }
    work.commit()
}

/// The ids of the library's songs ([music], the tapes left out) that are set aside, the records
/// and artists they are on worked out as the Library's views work them out (setAsideIdsIn).
pub fn ids_in(shared: &Connection, music: &[Track], rules: &SetAside) -> HashSet<String> {
    if !rules.any() {
        return HashSet::new();
    }
    let tags = crate::lists::store::tags(shared).unwrap_or_default();
    let held: Vec<Held> = music
        .iter()
        .map(|track| Held { id: &track.id, folder: Some(&track.folder), tags: tags.get(&track.id).map_or(&[], Vec::as_slice) })
        .collect();
    let ids = |tracks: &[Track]| tracks.iter().map(|track| track.id.clone()).collect::<Vec<_>>();
    set_aside_ids(
        &held,
        rules,
        Groups {
            albums: Box::new(|| crate::albums::albums_of(music).into_iter().map(|album| (album.key.clone(), ids(&album.tracks))).collect()),
            artists: Box::new(|| {
                let verdicts = crate::credit::Verdicts::read(shared);
                let unknown = crate::words::common().unknown_artist.clone();
                crate::artists::artists_of(music, &verdicts, &unknown).into_iter().map(|artist| (artist.key.clone(), ids(&artist.tracks))).collect()
            }),
            list: Box::new(|key| key.parse().map_or_else(|_| Vec::new(), |id| crate::lists::member_ids(shared, id, music))),
        },
    )
}

/// The ids of [music] set aside now, read from the shared database.
pub fn library_ids(music: &[Track]) -> HashSet<String> {
    let Ok(shared) = crate::db::open(&crate::places::database()) else { return HashSet::new() };
    ids_in(&shared, music, &rules(&shared))
}

/// [tracks] less what is set aside: what the Tracks view lists and what keeps the music going
/// picks from (withoutSetAside).
pub fn without(tracks: Vec<Track>) -> Vec<Track> {
    let aside = library_ids(&tracks);
    if aside.is_empty() { tracks } else { tracks.into_iter().filter(|track| !aside.contains(&track.id)).collect() }
}

/// How a song is set aside (asideOf): by itself, which its own menu can undo; with something
/// else, which only bringing that back undoes; or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aside {
    Itself,
    Others,
    Not,
}

/// How [id], one of [music], is set aside.
pub fn aside_of(id: &str, music: &[Track]) -> Aside {
    let Ok(shared) = crate::db::open(&crate::places::database()) else { return Aside::Not };
    let rules = rules(&shared);
    if rules.has("track", id) {
        return Aside::Itself;
    }
    if ids_in(&shared, music, &rules).contains(id) { Aside::Others } else { Aside::Not }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/upkeep.json")).expect("data/upkeep.json reads")
    }

    fn strings(value: &Value) -> Vec<String> {
        value.as_array().map(|list| list.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
    }

    /// The songs the phone finds set aside among made-up songs, by every kind of rule, and the
    /// folders it finds inside others.
    #[test]
    fn sets_aside_as_the_phone_does() {
        let data = data();
        let aside = &data["aside"];
        assert_eq!(strings(&aside["kinds"]), KINDS);
        let tracks = aside["tracks"].as_array().unwrap();
        let tags: Vec<Vec<String>> = tracks.iter().map(|t| strings(&t["tags"])).collect();
        let held: Vec<Held> = tracks
            .iter()
            .zip(&tags)
            .map(|(t, tags)| Held { id: t["id"].as_str().unwrap(), folder: t["folder"].as_str(), tags })
            .collect();
        let group = |name: &str| -> Vec<(String, Vec<String>)> {
            aside["groups"][name]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| (g["key"].as_str().unwrap().to_string(), g["tracks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect()))
                .collect()
        };
        for set in aside["sets"].as_array().unwrap() {
            let rows: Vec<(String, String)> =
                set["rows"].as_array().unwrap().iter().map(|r| (r["kind"].as_str().unwrap().into(), r["key"].as_str().unwrap().into())).collect();
            let rules = SetAside::of(rows.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            let lists = &aside["groups"]["lists"];
            let mut found: Vec<String> = set_aside_ids(
                &held,
                &rules,
                Groups { albums: Box::new(|| group("albums")), artists: Box::new(|| group("artists")), list: Box::new(|key| strings(&lists[key])) },
            )
            .into_iter()
            .collect();
            found.sort();
            assert_eq!(found, strings(&set["ids"]), "{}", set["rows"]);
        }
        for case in aside["under"].as_array().unwrap() {
            assert_eq!(is_under(case[0].as_str(), case[1].as_str().unwrap()), case[2].as_bool().unwrap(), "{case}");
        }
    }

    /// Set aside and brought back in the phone's table, one row each, a second time nothing.
    #[test]
    fn keeps_what_is_set_aside_in_the_phones_table() {
        let shared = Connection::open_in_memory().unwrap();
        crate::db::migrate(&shared).unwrap();
        let keys = vec!["desktop:1".to_string(), "desktop:2".to_string()];
        set_aside(&shared, "track", &keys, true, 10).unwrap();
        set_aside(&shared, "track", &keys[..1], true, 20).unwrap();
        set_aside(&shared, "album", &["game|ost".to_string()], true, 30).unwrap();
        let read = rules(&shared);
        assert!(read.has("track", "desktop:1") && read.has("track", "desktop:2") && read.has("album", "game|ost"));
        let first: i64 = shared.query_row("SELECT added_at FROM set_aside WHERE key = 'desktop:1'", [], |r| r.get(0)).unwrap();
        assert_eq!(first, 10, "set aside again, it keeps when it first was");
        set_aside(&shared, "track", &keys[..1], false, 40).unwrap();
        assert!(!rules(&shared).has("track", "desktop:1"));
    }
}
