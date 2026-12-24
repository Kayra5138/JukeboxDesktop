//! Settings › Player's row for `.lrc` files beside the songs (the phone's LyricsFolderSetting):
//! the switch is the folders, turned on by choosing one with the system's own dialog (`rfd`, on a
//! thread of its own, opening on the music folder so that it is one press away) and off by letting
//! every one go; another folder for a library kept in more than one place. Kept under the phone's
//! key as the phone keeps it (writeFolders), each folder a `file://` address and its name as
//! Settings shows a folder (`~/Music`); the phone's own `content://` folders, from a backup, are
//! shown and can be let go, and read nothing here (`folder_path`).

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::local::{Folder, read_folders, write_folders};
use crate::{AppWindow, LyricsFolder, LyricsFolders, LyricsFoldersWords, db, places, settings};

use super::FOLDERS;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    title: String,
    note: String,
    add: String,
    remove: String,
    /// With `{folder}` where the folder's name goes.
    remove_label: String,
}

#[derive(Deserialize)]
struct Part {
    folders: Said,
}

fn said() -> Arc<Part> {
    crate::words::part("lyrics")
}

/// The folders kept now.
pub fn kept() -> Vec<Folder> {
    read_folders(settings::read(FOLDERS).as_deref())
}

fn keep(folders: &[Folder]) {
    settings::write(FOLDERS, &write_folders(folders));
}

/// The row's words, and its folders, put in the window.
fn show(window: &AppWindow) {
    let part = said();
    let w = &part.folders;
    let global = window.global::<LyricsFolders>();
    global.set_words(LyricsFoldersWords {
        title: w.title.as_str().into(),
        note: w.note.as_str().into(),
        add: w.add.as_str().into(),
        remove: w.remove.as_str().into(),
    });
    let folders = kept();
    global.set_on(!folders.is_empty());
    let rows: Vec<LyricsFolder> = folders
        .iter()
        .map(|f| LyricsFolder {
            label: f.label.as_str().into(),
            remove_said: crate::words::put(&w.remove_label, &[("folder", &f.label)]).into(),
        })
        .collect();
    global.set_folders(ModelRc::new(VecModel::from(rows)));
}

/// A folder as it is kept: its address, and its name as Settings shows a folder.
pub fn folder_of(path: &Path, home: &Path) -> Option<Folder> {
    let uri = url::Url::from_directory_path(path).ok()?.to_string();
    Some(Folder { uri, label: settings::folder_shown(path, home) })
}

/// [folder] added to [folders], unless it is there already (add).
pub fn with_added(folders: &[Folder], folder: Folder) -> Vec<Folder> {
    let mut all = folders.to_vec();
    if !all.iter().any(|f| f.uri == folder.uri) {
        all.push(folder);
    }
    all
}

/// The row answered: the switch, Add another folder, Remove.
pub fn attach(window: &AppWindow) {
    show(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    let global = window.global::<LyricsFolders>();
    let weak = window.as_weak();
    global.on_toggled(move |on| {
        let Some(window) = weak.upgrade() else { return };
        if on {
            choose(&window);
        } else {
            keep(&[]);
            show(&window);
        }
    });
    let weak = window.as_weak();
    global.on_add(move || {
        if let Some(window) = weak.upgrade() {
            choose(&window);
        }
    });
    let weak = window.as_weak();
    global.on_remove(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let mut folders = kept();
        if (at.max(0) as usize) < folders.len() {
            folders.remove(at as usize);
            keep(&folders);
        }
        show(&window);
    });
}

/// A folder chosen with the system's own dialog, on a thread of its own: it waits for an answer,
/// the window must not. Backed out of, nothing changes, and the switch shows that.
fn choose(window: &AppWindow) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let home = places::home();
        let start = db::open(&places::database()).map_or_else(|_| home.clone(), |shared| places::music(&shared));
        let chosen = rfd::FileDialog::new().set_directory(&start).pick_folder();
        let _ = weak.upgrade_in_event_loop(move |window| {
            if let Some(folder) = chosen.and_then(|path| folder_of(&path, &home)) {
                keep(&with_added(&kept(), folder));
            }
            show(&window);
        });
    });
}

/// The folders' words for Settings' search.
pub fn words_of() -> Vec<String> {
    let part = said();
    vec![part.folders.title.clone(), part.folders.note.clone()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_kept_as_an_address_and_a_name() {
        // Windows has no folder without a drive before it.
        let drive = if cfg!(windows) { "C:" } else { "" };
        let address = if cfg!(windows) { "file:///C:" } else { "file://" };
        let path = |rest: &str| std::path::PathBuf::from(format!("{drive}{rest}"));
        let home = path("/home/someone");
        let folder = folder_of(&path("/home/someone/Müzik/J-Pop"), &home).unwrap();
        assert_eq!(folder.uri, format!("{address}/home/someone/M%C3%BCzik/J-Pop/"));
        assert_eq!(folder.label, "~/Müzik/J-Pop");
        let elsewhere = folder_of(&path("/mnt/music"), &home).unwrap();
        assert_eq!(elsewhere.label, format!("{drive}/mnt/music"));
        let both = with_added(&[folder.clone()], elsewhere.clone());
        assert_eq!(with_added(&both, folder.clone()), vec![folder.clone(), elsewhere], "not added twice");
        // Read back as the folder it names, for the words beside a song there.
        let read = read_folders(Some(&write_folders(&[folder.clone()])));
        assert_eq!(read, vec![folder]);
        assert_eq!(super::super::folder_path(&read[0].uri), Some(path("/home/someone/Müzik/J-Pop/")));
    }
}
