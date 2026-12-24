//! The Folders view's tree in a window of Slint's own that draws nothing, over the made-up library
//! the phone's tree was worked out over and a database of the test's own: a folder's row clicked
//! lays it open where it is and shuts it again, the folders left open kept for the next time; a
//! song in it has its menu; a folder held, or asked with the other button, opens its page; the
//! button beside the order switches the folders between their list and their tree and is kept;
//! while songs are chosen the list stands in for the tree.

use std::cell::RefCell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use crate::folder_tree::{LOOK_SETTING, OPEN_SETTING, made_up, read_open};
use crate::{AppWindow, FolderTree, Library, Selecting, SongMenu, sections, settings, songs};

/// The Library tab on the Folders view, in a database kept in [folder] where the folders' look
/// and those laid open were kept as [look] and [open] (nothing kept where None). The test's
/// thread has Slint's testing platform already (`init_no_event_loop`, once a thread).
fn window_in(folder: &tempfile::TempDir, look: Option<&str>, open: Option<&str>) -> AppWindow {
    settings::keep_in(&folder.path().join("jukebox.db"));
    settings::write("library:view", "folders");
    if let Some(look) = look {
        settings::write(LOOK_SETTING, look);
    }
    if let Some(open) = open {
        settings::write(OPEN_SETTING, open);
    }
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    let (tracks, root) = made_up();
    sections::show(&window, songs::made_up(tracks, &root));
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

fn all(window: &AppWindow, label: &str, role: AccessibleRole) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all()
}

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = all(window, label, role);
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// The tree's lines as the window has them: a folder's name, a song's id.
fn lines(window: &AppWindow) -> Vec<String> {
    window.global::<FolderTree>().get_lines().iter().map(|line| if line.folder { line.song.title.to_string() } else { line.id.to_string() }).collect()
}

const QUEEN: &str = "Queen, 4 tracks · 2 folders";

#[test]
fn a_folder_opens_and_shuts_where_it_is() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("tree"), None);
    assert!(window.global::<Library>().get_tree());
    assert_eq!(lines(&window), ["Jukebox", "deep", "Download", "Ölü", "Queen", "x d", "Zebra"]);

    // Clicked, laid open where it is: its folders, then its own song, a step further in.
    only(&window, QUEEN, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(lines(&window), ["Jukebox", "deep", "Download", "Ölü", "Queen", "A Night at the Opera", "Jazz", "q4", "x d", "Zebra"]);
    let line = window.global::<FolderTree>().get_lines().row_data(7).unwrap();
    assert_eq!((line.folder, line.depth), (false, 1));
    assert_eq!(read_open(settings::read(OPEN_SETTING).as_deref()), ["Music/Jukebox/Queen".to_string()].into());

    // A song in it has the song's menu, from the tree's own list.
    let asked: Rc<RefCell<Vec<(String, i32)>>> = Rc::default();
    window.global::<SongMenu>().on_ask({
        let asked = asked.clone();
        move |list, row, _, _| asked.borrow_mut().push((list.to_string(), row))
    });
    only(&window, "q4", AccessibleRole::ListItem).mock_single_click(PointerEventButton::Right);
    assert_eq!(*asked.borrow(), [("tree".to_string(), 7)]);
    assert_eq!(sections::track_at("tree", 7).map(|track| track.id), Some("q4".to_string()));

    // Kept open for the next time (the window made again holds the Library's views from now).
    drop(window);
    let window = window_in(&folder, None, None);
    assert_eq!(lines(&window).len(), 10);

    // Clicked again, shut, and kept shut.
    only(&window, QUEEN, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(lines(&window).len(), 7);
    assert!(read_open(settings::read(OPEN_SETTING).as_deref()).is_empty());

    // While songs are chosen the list of folders stands in for the tree, which has no boxes.
    window.global::<Selecting>().set_on(true);
    assert!(all(&window, QUEEN, AccessibleRole::Button).is_empty());
    assert!(!all(&window, "Queen, 1 track", AccessibleRole::ListItem).is_empty());
}

/// Held, or asked with the other button (the phone's long press), a folder opens its own page;
/// one of nothing but folders, the page the phone opens for it, with nothing in it.
#[test]
fn a_folder_held_opens_its_page() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("tree"), None);
    only(&window, QUEEN, AccessibleRole::Button).mock_single_click(PointerEventButton::Right);
    let opened = window.global::<Library>().get_opened();
    assert!(opened.open);
    assert_eq!(opened.title, "Queen");
    assert_eq!(window.global::<Library>().get_page_songs().row_count(), 1);
    window.global::<Library>().invoke_back();
    assert!(lines(&window).len() == 7, "the tree as it was under the page");

    only(&window, "deep, 1 track · 1 folder", AccessibleRole::Button).mock_single_click(PointerEventButton::Right);
    let opened = window.global::<Library>().get_opened();
    assert!(opened.open);
    assert_eq!(opened.title, "Folder");
    assert_eq!(window.global::<Library>().get_page_songs().row_count(), 0);
}

/// The button beside the order switches the folders between their list and their tree, says
/// which, and is kept where the phone keeps it.
#[test]
fn the_view_button_switches_the_folders_look_and_keeps_it() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, None, None);
    assert!(!window.global::<Library>().get_tree());
    assert!(all(&window, QUEEN, AccessibleRole::Button).is_empty());
    assert!(!all(&window, "Queen, 1 track", AccessibleRole::ListItem).is_empty());

    only(&window, "View: List", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(window.global::<Library>().get_tree());
    assert_eq!(settings::read(LOOK_SETTING).as_deref(), Some("tree"));
    assert!(!all(&window, QUEEN, AccessibleRole::Button).is_empty());
    assert!(!all(&window, "View: Tree", AccessibleRole::Button).is_empty());

    drop(window);
    let window = window_in(&folder, None, None);
    assert!(window.global::<Library>().get_tree(), "kept");
    only(&window, "View: Tree", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(settings::read(LOOK_SETTING).as_deref(), Some("list"));
    assert!(all(&window, QUEEN, AccessibleRole::Button).is_empty());

    // The artists have theirs, the map: every view has another look now.
    window.global::<Library>().invoke_choose_view(2);
    only(&window, "View: List", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(window.global::<Library>().get_map());
    assert!(!all(&window, "View: Map", AccessibleRole::Button).is_empty());
}
