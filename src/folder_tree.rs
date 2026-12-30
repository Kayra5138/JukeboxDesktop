//! The library's folders as a tree, the phone's second look of the Folders view
//! (src/lib/media/folderTree.ts, and what components/library/FolderTree.tsx works out around it):
//! every folder on one page, each laid open where it is, the folders inside it and then its
//! songs under it, how much is under it all told, a few of its covers on its row; searched, the
//! songs found in the folders they are in, all laid open. Which folders are open is kept where
//! the phone keeps it (`library:folders:open`), and whether the view is a tree at all
//! (`library:look:folders`).

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};

use crate::folders::Folder;
use crate::library::Track;
use crate::order::compare_names;
use crate::text::fold_for_match;

/// The phone's settings these are kept under (SETTINGS in src/lib/db/index.ts).
pub const LOOK_SETTING: &str = "library:look:folders";
pub const OPEN_SETTING: &str = "library:folders:open";

/// How many covers a folder's row shows of what is in it (COVERS_SHOWN).
pub const COVERS_SHOWN: usize = 4;

/// A folder of the tree (FolderNode): what is directly in it, the folders inside it, and how
/// much there is under it all told. A folder holding nothing but folders, an artist's of
/// albums, is a node too.
#[derive(Debug, Clone)]
pub struct FolderNode {
    /// The path without its slashes at either end, as a folder's page is opened by.
    pub key: String,
    /// As seen from the library folder: empty for that folder itself.
    pub path: String,
    pub name: String,
    /// The files directly in it.
    pub tracks: Vec<Track>,
    pub children: Vec<FolderNode>,
    /// Files under it all told, and how long they last.
    pub total: usize,
    pub seconds: f64,
}

/// A node while the tree is put together: its folders inside by their place in the arena.
struct Making {
    key: String,
    path: String,
    name: String,
    tracks: Vec<Track>,
    children: Vec<usize>,
}

/// [folders] (`folders_of`) as the tree they stand in, from the library folder down
/// (folderTree): its own files, where it has any, as a node of its own first, and the folders in
/// it after, each with theirs, by name. [leave_out] takes a folder and all under it off by its
/// first step (the Tapes folder, which has a view of its own).
pub fn folder_tree<F: Borrow<Folder>>(folders: &[F], root_name: &str, leave_out: impl Fn(&str) -> bool) -> Vec<FolderNode> {
    let mut arena = vec![Making { key: String::new(), path: String::new(), name: root_name.to_string(), tracks: Vec::new(), children: Vec::new() }];
    let mut nodes: HashMap<String, usize> = HashMap::from([(String::new(), 0)]);

    // The node at [path], made with those over it where there are none yet. The key and the path
    // end alike (the path is the key seen from the library folder), so the parent's key is the
    // key less as much as the path loses.
    fn at(arena: &mut Vec<Making>, nodes: &mut HashMap<String, usize>, path: &str, key: &str) -> usize {
        if let Some(&found) = nodes.get(&path.to_lowercase()) {
            return found;
        }
        let cut = path.rfind('/');
        let parent_path = cut.map_or("", |cut| &path[..cut]);
        let parent_key = key.get(..key.len().saturating_sub(path.len() - parent_path.len())).unwrap_or_default();
        let parent_key = if parent_path.is_empty() { parent_key.strip_suffix('/').unwrap_or(parent_key) } else { parent_key };
        let parent = at(arena, nodes, parent_path, parent_key);
        let name = cut.map_or(path, |cut| &path[cut + 1..]);
        arena.push(Making { key: key.to_string(), path: path.to_string(), name: name.to_string(), tracks: Vec::new(), children: Vec::new() });
        let made = arena.len() - 1;
        arena[parent].children.push(made);
        nodes.insert(path.to_lowercase(), made);
        made
    }

    for folder in folders {
        let folder = folder.borrow();
        if folder.path.is_empty() {
            arena[0].key = folder.key.clone();
            arena[0].tracks = folder.tracks.clone();
            continue;
        }
        if leave_out(folder.path.split('/').next().unwrap_or_default()) {
            continue;
        }
        let made = at(&mut arena, &mut nodes, &folder.path, &folder.key);
        arena[made].tracks = folder.tracks.clone();
    }

    // Each node with its folders by name and its totals (settle), taken out of the arena.
    fn settle(arena: &mut [Making], at: usize) -> FolderNode {
        let children: Vec<usize> = std::mem::take(&mut arena[at].children);
        let mut children: Vec<FolderNode> = children.into_iter().map(|child| settle(arena, child)).collect();
        children.sort_by(|left, right| compare_names(&left.name, &right.name));
        let making = &mut arena[at];
        let tracks = std::mem::take(&mut making.tracks);
        let mut total = tracks.len();
        let mut seconds = tracks.iter().fold(0., |sum, track| sum + crate::trim::length_of(track));
        for child in &children {
            total += child.total;
            seconds += child.seconds;
        }
        FolderNode { key: making.key.clone(), path: making.path.clone(), name: making.name.clone(), tracks, children, total, seconds }
    }
    let root = settle(&mut arena, 0);

    // The library folder's own files as a node where it has any, beside the folders in it.
    if root.tracks.is_empty() {
        return root.children;
    }
    let FolderNode { key, path, name, tracks, children, .. } = root;
    let seconds = tracks.iter().fold(0., |sum, track| sum + crate::trim::length_of(track));
    let own = FolderNode { key, path, name, total: tracks.len(), seconds, tracks, children: Vec::new() };
    std::iter::once(own).chain(children).collect()
}

/// A line of the tree as it is shown (TreeLine): a folder, open or not, or a file of an open one
/// ([index] its place among its folder's files), at its depth.
#[derive(Debug, Clone, Copy)]
pub enum TreeLine<'a> {
    Folder { node: &'a FolderNode, depth: usize, open: bool },
    Track { track: &'a Track, folder: &'a FolderNode, index: usize, depth: usize },
}

/// The lines of [tree] with the folders in [open] laid open (treeLines): in each, the folders
/// inside it first and then its files.
pub fn tree_lines<'a>(tree: &'a [FolderNode], open: &HashSet<String>) -> Vec<TreeLine<'a>> {
    fn walk<'a>(node: &'a FolderNode, depth: usize, open: &HashSet<String>, lines: &mut Vec<TreeLine<'a>>) {
        let opened = open.contains(&node.key);
        lines.push(TreeLine::Folder { node, depth, open: opened });
        if !opened {
            return;
        }
        for child in &node.children {
            walk(child, depth + 1, open, lines);
        }
        for (index, track) in node.tracks.iter().enumerate() {
            lines.push(TreeLine::Track { track, folder: node, index, depth: depth + 1 });
        }
    }
    let mut lines = Vec::new();
    for node in tree {
        walk(node, 0, open, &mut lines);
    }
    lines
}

/// The folders a search shows (FolderTree's `shown`): a folder whose path has what was [asked]
/// (folded) whole, any other with only its songs whose name or artist has it, and those left
/// with none not at all.
pub fn searched<F: Borrow<Folder>>(folders: &[F], asked: &str) -> Vec<Folder> {
    folders
        .iter()
        .map(Borrow::borrow)
        .filter_map(|folder| {
            if fold_for_match(&folder.path).contains(asked) {
                return Some(folder.clone());
            }
            let tracks: Vec<Track> = folder
                .tracks
                .iter()
                .filter(|track| fold_for_match(&format!("{} {}", track.title, track.artist.as_deref().unwrap_or(""))).contains(asked))
                .cloned()
                .collect();
            (!tracks.is_empty()).then(|| Folder { tracks, ..folder.clone() })
        })
        .collect()
}

/// Every folder of [tree] (everyKey), for a search, which shows all it found laid open.
pub fn every_key(tree: &[FolderNode]) -> HashSet<String> {
    fn walk(node: &FolderNode, keys: &mut HashSet<String>) {
        keys.insert(node.key.clone());
        for child in &node.children {
            walk(child, keys);
        }
    }
    let mut keys = HashSet::new();
    for node in tree {
        walk(node, &mut keys);
    }
    keys
}

/// A few of what is under [node] (coversOf), one to a record, its own songs first: the covers on
/// its row.
pub fn covers_of(node: &FolderNode) -> Vec<&Track> {
    fn walk<'a>(at: &'a FolderNode, found: &mut Vec<&'a Track>, records: &mut HashSet<&'a str>) {
        for track in &at.tracks {
            if found.len() >= COVERS_SHOWN {
                return;
            }
            // A song on no record is a record of its own (`track.album ?? track.id`).
            let record = track.album.as_deref().unwrap_or(&track.id);
            if !records.insert(record) {
                continue;
            }
            found.push(track);
        }
        for child in &at.children {
            if found.len() >= COVERS_SHOWN {
                return;
            }
            walk(child, found, records);
        }
    }
    let mut found = Vec::new();
    walk(node, &mut found, &mut HashSet::new());
    found
}

/// The folders laid open when the tree was last left, as they were kept (readOpen): a JSON list
/// of their keys, whatever else is in it or about it read as nothing.
pub fn read_open(kept: Option<&str>) -> HashSet<String> {
    let Some(Ok(serde_json::Value::Array(keys))) = kept.map(serde_json::from_str::<serde_json::Value>) else { return HashSet::new() };
    keys.into_iter().filter_map(|key| key.as_str().map(String::from)).collect()
}

/// [open] as it is kept: the JSON list the phone writes. The phone writes its set in the order
/// the folders were opened; that order means nothing, and the keys are written sorted.
pub fn write_open(open: &HashSet<String>) -> String {
    let mut keys: Vec<&String> = open.iter().collect();
    keys.sort();
    serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into())
}

/// The made-up library the phone's tree was worked out over (data/folder-tree.json), its songs
/// as the desktop reads them, and its library folder: for the tests here and the window's.
#[cfg(any(test, feature = "testing"))]
pub fn made_up() -> (Vec<Track>, String) {
    let phone: serde_json::Value = serde_json::from_str(include_str!("../data/folder-tree.json")).expect("data/folder-tree.json reads");
    let tracks = phone["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| Track {
            genre: None,
            id: t["id"].as_str().unwrap().into(),
            path: Default::default(),
            filename: t["filename"].as_str().unwrap().into(),
            folder: t["folder"].as_str().unwrap().into(),
            title: t["title"].as_str().unwrap().into(),
            artist: t["artist"].as_str().map(String::from),
            album: t["album"].as_str().map(String::from),
            album_artist: None,
            track: None,
            disc: None,
            year: None,
            duration_sec: t["durationSec"].as_f64().unwrap(),
            size: 0,
            modified: 0,
            added_at: 0,
        })
        .collect();
    (tracks, phone["root"].as_str().unwrap().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::folders_of;
    use crate::library::phone::{ids, music_and_tapes, strings};
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../data/folder-tree.json")).expect("data/folder-tree.json reads")
    }

    fn tapes(name: &str) -> bool {
        name.to_lowercase() == "tapes"
    }

    /// A node as the phone's answer has it, every node under it too.
    fn same_node(ours: &FolderNode, theirs: &Value) {
        assert_eq!(ours.key, theirs["key"].as_str().unwrap());
        assert_eq!(ours.path, theirs["path"].as_str().unwrap(), "{}", ours.key);
        assert_eq!(ours.name, theirs["name"].as_str().unwrap(), "{}", ours.key);
        assert_eq!(ids(&ours.tracks), strings(&theirs["tracks"]), "{}", ours.key);
        assert_eq!(ours.total as u64, theirs["total"].as_u64().unwrap(), "{}", ours.key);
        assert_eq!(ours.seconds, theirs["seconds"].as_f64().unwrap(), "{}", ours.key);
        let children = theirs["children"].as_array().unwrap();
        assert_eq!(ours.children.len(), children.len(), "{}", ours.key);
        for (ours, theirs) in ours.children.iter().zip(children) {
            same_node(ours, theirs);
        }
    }

    fn same_tree(ours: &[FolderNode], theirs: &Value) {
        let theirs = theirs.as_array().unwrap();
        assert_eq!(ours.len(), theirs.len());
        for (ours, theirs) in ours.iter().zip(theirs) {
            same_node(ours, theirs);
        }
    }

    /// A line as the phone's answer writes it.
    fn said(line: &TreeLine) -> String {
        match line {
            TreeLine::Folder { node, depth, open } => format!("{depth}:folder:{}:{}", node.key, if *open { "open" } else { "shut" }),
            TreeLine::Track { track, folder, index, depth } => format!("{depth}:track:{}:{}:{index}", track.id, folder.key),
        }
    }

    fn keys(value: &Value) -> HashSet<String> {
        strings(value).into_iter().collect()
    }

    /// The phone's own tree of a made-up library (data/folder-tree.json): the library folder's
    /// files first, a folder of folders, the same folder spelt twice as one, one deep down with
    /// nothing between, one outside the library folder, the tapes left out; its lines with
    /// folders laid open; and the tree of the Library views' library as the Library tab makes it.
    #[test]
    fn makes_the_tree_as_the_phone_does() {
        let phone = data();
        let root = phone["root"].as_str().unwrap();
        let name = phone["rootName"].as_str().unwrap();
        let folders = folders_of(&made_up().0, root);
        let tree = folder_tree(&folders, name, tapes);
        same_tree(&tree, &phone["tree"]);
        for case in phone["lines"].as_array().unwrap() {
            let open = keys(&case[0]);
            let lines: Vec<String> = tree_lines(&tree, &open).iter().map(said).collect();
            assert_eq!(lines, strings(&case[1]), "{open:?}");
        }

        let library = crate::library::phone::data();
        let (music, _) = music_and_tapes();
        let tree = folder_tree(&folders_of(&music, library["root"].as_str().unwrap()), name, |_| false);
        same_tree(&tree, &phone["libraryTree"]);
        let open = HashSet::from(["Music/Jukebox".to_string(), "Music/Jukebox/Rock".to_string()]);
        let lines: Vec<String> = tree_lines(&tree, &open).iter().map(said).collect();
        assert_eq!(lines, strings(&phone["libraryLines"]));
    }

    /// What FolderTree.tsx works out around the tree, as the phone's own functions lifted out of
    /// it answer: every folder, the covers on each row, the search laid open, and the folders
    /// kept open read back whatever was kept.
    #[test]
    fn searches_and_reads_as_the_phone_does() {
        let phone = data();
        let folders = folders_of(&made_up().0, phone["root"].as_str().unwrap());
        let name = phone["rootName"].as_str().unwrap();
        let tree = folder_tree(&folders, name, tapes);
        assert_eq!(every_key(&tree), keys(&phone["everyKey"]));
        fn nodes(tree: &[FolderNode]) -> Vec<&FolderNode> {
            tree.iter().flat_map(|node| std::iter::once(node).chain(nodes(&node.children))).collect()
        }
        let all = nodes(&tree);
        let covers = phone["covers"].as_array().unwrap();
        assert_eq!(all.len(), covers.len());
        for (node, theirs) in all.iter().zip(covers) {
            assert_eq!(node.key, theirs[0].as_str().unwrap());
            let ours: Vec<String> = covers_of(node).into_iter().map(|t| t.id.clone()).collect();
            assert_eq!(ours, strings(&theirs[2]), "{}", node.key);
        }
        for case in phone["searched"].as_array().unwrap() {
            let query = case[0].as_str().unwrap();
            let asked = fold_for_match(query.trim());
            let shown = if asked.is_empty() { folders.clone() } else { searched(&folders, &asked) };
            let tree = folder_tree(&shown, name, tapes);
            let open = if asked.is_empty() { HashSet::new() } else { every_key(&tree) };
            let lines: Vec<String> = tree_lines(&tree, &open).iter().map(said).collect();
            assert_eq!(lines, strings(&case[1]), "{query:?}");
        }
        for case in phone["readOpen"].as_array().unwrap() {
            assert_eq!(read_open(case[0].as_str()), keys(&case[1]), "{:?}", case[0]);
        }
        assert_eq!(phone["openKey"].as_str(), Some(OPEN_SETTING));
        assert_eq!(phone["lookKey"].as_str(), Some(LOOK_SETTING));
    }

    /// What is written is read back as it was.
    #[test]
    fn keeps_the_folders_open() {
        let open = HashSet::from(["Music/Jukebox/Queen".to_string(), "Music/Jukebox".to_string(), "Ölü \"x\"".to_string()]);
        assert_eq!(read_open(Some(&write_open(&open))), open);
        assert_eq!(write_open(&HashSet::new()), "[]");
    }
}
