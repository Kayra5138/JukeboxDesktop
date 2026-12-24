//! The library by where its files are kept, the phone's way (src/lib/media/folders.ts): each
//! folder with the songs directly in it, by file name; folders as a file manager lists them, a
//! step of the path at a time.

use std::borrow::Borrow;
use std::cmp::Ordering;

use crate::library::Track;
use crate::order::{added_of, compare_names, latest_of, name_key};

#[derive(Debug, Clone)]
pub struct Folder {
    /// The path without its slashes at either end: what its page is opened with.
    pub key: String,
    /// The same place as seen from the library folder; empty for that folder itself.
    pub path: String,
    /// The last step of the path.
    pub name: String,
    /// The songs directly in it, by file name.
    pub tracks: Vec<Track>,
}

/// The orders of folders (FolderSort): by path, by how many songs, by their newest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderSort {
    Name,
    Tracks,
    Added,
}

impl FolderSort {
    pub const ALL: [FolderSort; 3] = [FolderSort::Name, FolderSort::Tracks, FolderSort::Added];

    pub fn next(self) -> FolderSort {
        let at = Self::ALL.iter().position(|&o| o == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// As the phone's setting writes it (library:sort:folders).
    pub fn word(self) -> &'static str {
        match self {
            FolderSort::Name => "name",
            FolderSort::Tracks => "tracks",
            FolderSort::Added => "added",
        }
    }

    pub fn from_word(word: &str) -> FolderSort {
        Self::ALL.into_iter().find(|o| o.word() == word).unwrap_or(FolderSort::Name)
    }
}

/// A folder as one spelling, whichever end the slashes were left on (folderKey).
pub fn folder_key(folder: &str) -> &str {
    folder.trim_matches('/')
}

/// [key] as seen from [root], case aside; whole where it is not under it (relativeTo).
fn relative_to(root: &str, key: &str) -> String {
    if root.is_empty() {
        return key.to_string();
    }
    let ours = key.to_lowercase();
    let theirs = root.to_lowercase();
    if ours == theirs {
        return String::new();
    }
    if ours.starts_with(&format!("{theirs}/")) {
        key.chars().skip(root.chars().count() + 1).collect()
    } else {
        key.to_string()
    }
}

/// Two paths a step at a time, so that a folder stays beside what is in it (comparePaths).
fn compare_paths(left: &str, right: &str) -> Ordering {
    let ours: Vec<&str> = if left.is_empty() { Vec::new() } else { left.split('/').collect() };
    let theirs: Vec<&str> = if right.is_empty() { Vec::new() } else { right.split('/').collect() };
    for (o, t) in ours.iter().zip(&theirs) {
        let order = compare_names(o, t);
        if order != Ordering::Equal {
            return order;
        }
    }
    ours.len().cmp(&theirs.len())
}

fn by_path(left: &Folder, right: &Folder) -> Ordering {
    compare_paths(&left.path, &right.path).then_with(|| left.key.cmp(&right.key))
}

/// The songs grouped into the folders that directly hold them (foldersOf), the paths seen from
/// the library folder [root].
pub fn folders_of(tracks: &[Track], root: &str) -> Vec<Folder> {
    let base = folder_key(root);
    let mut groups: Vec<(String, Vec<&Track>)> = Vec::new();
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for track in tracks {
        let key = folder_key(&track.folder);
        if key.is_empty() {
            continue;
        }
        match at.get(key) {
            Some(&i) => groups[i].1.push(track),
            None => {
                at.insert(key.to_string(), groups.len());
                groups.push((key.to_string(), vec![track]));
            }
        }
    }
    let mut folders: Vec<Folder> = groups
        .into_iter()
        .map(|(key, members)| {
            let mut named: Vec<(Vec<u32>, &Track)> = members.into_iter().map(|t| (name_key(&t.filename), t)).collect();
            named.sort_by(|l, r| l.0.cmp(&r.0).then_with(|| l.1.id.cmp(&r.1.id)));
            Folder {
                path: relative_to(base, &key),
                name: key.rsplit('/').next().unwrap_or(&key).to_string(),
                tracks: named.into_iter().map(|(_, t)| t.clone()).collect(),
                key,
            }
        })
        .collect();
    folders.sort_by(by_path);
    folders
}

/// The folders in [order] (sortFolders): by path, or most songs or newest first, a draw by path.
pub fn sort_folders<F: Borrow<Folder>>(folders: &mut [F], order: FolderSort) {
    if order == FolderSort::Name {
        folders.sort_by(|l, r| by_path(l.borrow(), r.borrow()));
        return;
    }
    let weigh = |folder: &Folder| match order {
        FolderSort::Tracks => Some(folder.tracks.len() as i64),
        _ => latest_of(folder.tracks.iter().map(added_of)),
    };
    folders.sort_by(|l, r| {
        let (l, r) = (l.borrow(), r.borrow());
        let (lw, rw) = (weigh(l), weigh(r));
        lw.is_none().cmp(&rw.is_none()).then(rw.unwrap_or(0).cmp(&lw.unwrap_or(0))).then_with(|| by_path(l, r))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::phone::{data, ids, music_and_tapes, strings};
    use crate::text::search_named;

    /// The phone's own folders of a library made to try them (data/library.json): a folder
    /// beside what is in it, paths from the library folder, its songs by file name; the orders
    /// by songs and by what is newest; found by their paths.
    #[test]
    fn gathers_folders_as_the_phone_does() {
        let (music, _) = music_and_tapes();
        let phone = data();
        let folders = folders_of(&music, phone["root"].as_str().unwrap());
        let theirs = phone["folders"].as_array().unwrap();
        assert_eq!(folders.len(), theirs.len());
        for (ours, theirs) in folders.iter().zip(theirs) {
            assert_eq!(ours.key, theirs["key"].as_str().unwrap());
            assert_eq!(ours.path, theirs["path"].as_str().unwrap());
            assert_eq!(ours.name, theirs["name"].as_str().unwrap());
            assert_eq!(ids(&ours.tracks), strings(&theirs["tracks"]), "{}", ours.key);
        }
        for (order, key) in [(FolderSort::Tracks, "foldersByTracks"), (FolderSort::Added, "foldersByAdded")] {
            let mut sorted = folders.clone();
            sort_folders(&mut sorted, order);
            let keys: Vec<String> = sorted.iter().map(|f| f.key.clone()).collect();
            assert_eq!(keys, strings(&phone[key]), "{key}");
        }
        for found in phone["foldersFound"].as_array().unwrap() {
            let query = found[0].as_str().unwrap();
            let keys: Vec<String> = search_named(&folders, query, |f| if f.path.is_empty() { &f.name } else { &f.path })
                .into_iter()
                .map(|f| f.key.clone())
                .collect();
            assert_eq!(keys, strings(&found[1]), "{query:?}");
        }
    }
}
