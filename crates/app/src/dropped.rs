//! Files dropped on the window from a file manager (drag and drop): the
//! library's songs among them, or in the folders dropped, to the end of the queue in the order of
//! their paths, played at once where nothing plays; songs from outside the library copied into
//! the music folder's `Dropped` first (never over a file there), the library read again, and then
//! queued the same way. winit tells each file on its own: those come together are taken together.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::WindowEvent;

use crate::library::Track;
use crate::AppWindow;
use crate::playing::{self, Place};

/// The folder in the music folder songs dropped from elsewhere are copied into.
pub const INTO: &str = "Dropped";

thread_local! {
    static COMING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    let weak = window.as_weak();
    crate::winit_events::listen(window, move |event| {
        if let WindowEvent::DroppedFile(path) = event {
            let first = COMING.with(|coming| {
                let mut coming = coming.borrow_mut();
                coming.push(path.clone());
                coming.len() == 1
            });
            if first {
                let weak = weak.clone();
                slint::Timer::single_shot(Duration::from_millis(150), move || {
                    let paths = COMING.with(|coming| std::mem::take(&mut *coming.borrow_mut()));
                    if let Some(window) = weak.upgrade() {
                        take(&window, &paths);
                    }
                });
            }
        }
        EventResult::Propagate
    });
}

/// The library's songs among [dropped]: each file that is one, and every one under a folder
/// dropped, in the order of their paths, none twice.
pub fn songs_of(dropped: &[PathBuf], library: &[Track]) -> Vec<Track> {
    let mut found: Vec<Track> = library.iter().filter(|track| dropped.iter().any(|path| track.path == *path || track.path.starts_with(path))).cloned().collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.id == b.id);
    found
}

fn take(window: &AppWindow, dropped: &[PathBuf]) {
    let (library, root) = crate::songs::library();
    let songs = songs_of(dropped, &library);
    let outside: Vec<PathBuf> = dropped.iter().filter(|path| !is_in(path, &library)).cloned().collect();
    let target = root.split('/').filter(|part| !part.is_empty()).fold(crate::places::home(), |path, part| path.join(part)).join(INTO);
    let copies = copy_plan(&outside, &target);
    let own = crate::words::own;
    if songs.is_empty() && copies.is_empty() {
        crate::notice::tell(window, &own("dropNothing"), true);
        return;
    }
    if !songs.is_empty() {
        let count = songs.len();
        queue(window, songs);
        let said = crate::words::put(&own(if count == 1 { "dropQueuedOne" } else { "dropQueued" }), &[("n", &crate::words::format::number(count as f64))]);
        crate::notice::tell(window, &said, false);
    }
    if !copies.is_empty() {
        let said = crate::words::put(&own("dropCopied"), &[("n", &crate::words::format::number(copies.len() as f64))]);
        crate::notice::tell(window, &said, false);
        // Copied off the window's thread, then the library read again and the copies queued.
        std::thread::spawn(move || {
            let made: Vec<PathBuf> = copies.into_iter().filter_map(|(from, to)| {
                std::fs::create_dir_all(to.parent()?).ok()?;
                std::fs::copy(&from, &to).ok().map(|_| to)
            }).collect();
            if made.is_empty() {
                return;
            }
            let _ = slint::invoke_from_event_loop(move || {
                crate::songs::read_again(move |_| {
                    let Some(window) = WINDOW.with(|kept| kept.borrow().as_ref().and_then(|weak| weak.upgrade())) else { return };
                    let (library, _) = crate::songs::library();
                    queue(&window, songs_of(&made, &library));
                });
            });
        });
    }
}

/// [songs] to the end of the queue, or played at once where nothing plays.
fn queue(window: &AppWindow, songs: Vec<Track>) {
    if songs.is_empty() {
        return;
    }
    if playing::current_track().is_none() && !playing::is_playing() {
        playing::play_list(window, songs, 0);
    } else {
        for song in songs {
            playing::insert(window, song, Place::End);
        }
    }
}

/// Where each song among [dropped] goes in [into]: a file by its own name, a folder's songs
/// under the folder's name as they are under it; never over a file there already, nor over
/// another of these (a name taken has " (2)", " (3)"… before its extension).
pub fn copy_plan(dropped: &[PathBuf], into: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut put = |from: PathBuf, to: PathBuf| {
        let free = |path: &Path, plan: &[(PathBuf, PathBuf)]| !path.exists() && !plan.iter().any(|(_, taken)| taken == path);
        let mut at = to.clone();
        let mut n = 2;
        while !free(&at, &plan) {
            let stem = to.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ext = to.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            at = to.with_file_name(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        plan.push((from, at));
    };
    for path in dropped {
        if path.is_dir() {
            let Some(name) = path.file_name() else { continue };
            let mut found = Vec::new();
            let mut stack = vec![path.clone()];
            while let Some(folder) = stack.pop() {
                for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let inner = entry.path();
                    if inner.is_dir() {
                        stack.push(inner);
                    } else if crate::scan::is_audio(&inner) {
                        found.push(inner);
                    }
                }
            }
            found.sort();
            for song in found {
                let under = song.strip_prefix(path).map(Path::to_path_buf).unwrap_or_default();
                put(song, into.join(name).join(under));
            }
        } else if crate::scan::is_audio(path)
            && let Some(name) = path.file_name()
        {
            put(path.clone(), into.join(name));
        }
    }
    plan
}

fn is_in(path: &Path, library: &[Track]) -> bool {
    library.iter().any(|track| track.path == path || track.path.starts_with(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Songs from elsewhere go into `Dropped` by their names, a folder's under its name, nothing
    /// that is not a song, never over a file there nor over each other.
    #[test]
    fn songs_from_elsewhere_are_copied_beside_nothing() {
        let outside = tempfile::tempdir().unwrap();
        let into = tempfile::tempdir().unwrap();
        let o = outside.path();
        std::fs::create_dir_all(o.join("Record/Disc 2")).unwrap();
        for file in ["a.mp3", "notes.txt", "Record/1.flac", "Record/Disc 2/2.flac", "Record/cover.jpg"] {
            std::fs::write(o.join(file), b"").unwrap();
        }
        std::fs::write(into.path().join("a.mp3"), b"there already").unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("a.mp3"), b"").unwrap();
        let plan = copy_plan(&[o.join("a.mp3"), o.join("notes.txt"), o.join("Record"), other.path().join("a.mp3")], into.path());
        let to: Vec<String> = plan.iter().map(|(_, to)| to.strip_prefix(into.path()).unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(to, ["a (2).mp3", "Record/1.flac", "Record/Disc 2/2.flac", "a (3).mp3"]);
    }

    /// A song dropped is itself, a folder every song under it, in the order of their paths, none
    /// twice; what the library has not is nothing.
    #[test]
    fn the_songs_of_what_was_dropped() {
        let song = |id: &str, path: &str| Track { id: id.into(), path: path.into(), ..Track::default() };
        let library = vec![song("c", "/m/B/2.mp3"), song("a", "/m/A/1.mp3"), song("b", "/m/B/1.mp3")];
        let ids = |dropped: &[&str]| songs_of(&dropped.iter().map(PathBuf::from).collect::<Vec<_>>(), &library).into_iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&["/m/B"]), ["b", "c"]);
        assert_eq!(ids(&["/m/A/1.mp3", "/m/B/1.mp3", "/m/B"]), ["a", "b", "c"]);
        assert!(ids(&["/elsewhere/x.mp3"]).is_empty());
        assert!(ids(&["/m/Bach"]).is_empty(), "a folder by its whole name, not a name it begins");
    }
}
