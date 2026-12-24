//! The tabs as a tree down the left, in a window of Slint's own that draws nothing
//! (three columns): every tab's views stand under it, a view clicked opens its tab and is
//! chosen as the tab's own tray chose it; Search and Discover are Search's two ways; Settings is
//! at the foot. Too narrow, the tree is its icons; a window too narrow for all three columns
//! takes the tree down first, then the player; the line between two columns dragged makes a side
//! wider and is kept. A tab pressed again goes back to the start of it a step at a time.

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

use crate::presses_tests::library;
use crate::{AppWindow, Columns, Library, Search, Settings, Words, settings};

/// The library's window with the tree's tabs and widths connected, its settings in a database of
/// the test's own.
fn window() -> (AppWindow, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    settings::keep_in(&folder.path().join("jukebox.db"));
    let (window, _) = library(30);
    crate::tabs::attach(&window);
    crate::columns::attach(&window);
    // Search's words and ways as the app gives them (search::page): Download on the way last used.
    let mut words = window.global::<Search>().get_words();
    words.discover = "Discover".into();
    window.global::<Search>().set_words(words);
    // Search's ways as the app takes them (search::page): Download on the way last used, here videos.
    let weak = window.as_weak();
    window.global::<Search>().on_choose_mode(move |mode| {
        if let Some(window) = weak.upgrade() {
            window.global::<Search>().set_mode(if mode < 0 { 1 } else { mode });
        }
    });
    settle();
    (window, folder)
}

/// The tabs and views shown by that name, those in sight.
fn tabs(window: &AppWindow, label: &str) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(AccessibleRole::Tab).find_all()
}

fn tab(window: &AppWindow, label: &str) -> ElementHandle {
    let found = tabs(window, label);
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

fn part(window: &AppWindow, name: &str) -> ElementHandle {
    ElementQuery::from_root(window).match_type_name(name).find_first().unwrap_or_else(|| panic!("the {name}"))
}

/// A click as a hand makes one, the button held a moment.
fn click(window: &AppWindow, element: &ElementHandle) {
    let (at, size) = (element.absolute_position(), element.size());
    let position = LogicalPosition::new(at.x + size.width / 2., at.y + size.height / 2.);
    let pointer = window.window();
    pointer.dispatch_event(WindowEvent::PointerMoved { position });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    pointer.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(120));
    pointer.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    settle();
}

fn settle() {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
}

/// Every tab's views under it whichever is open; a view clicked opens its tab and is chosen as
/// its own tray chose it; Search and Discover each open Search its own way; Stats has none;
/// Settings is at the foot.
#[test]
fn a_view_in_the_tree_opens_its_tab_and_is_chosen() {
    let (window, _folder) = window();
    let say = window.global::<Words>().get_say();
    let views: Vec<String> = window.global::<Library>().get_views().iter().map(|view| view.to_string()).collect();
    assert_eq!(tab(&window, &views[0]).accessible_checked(), Some(true), "Tracks chosen");
    click(&window, &tab(&window, &views[1]));
    assert_eq!((window.get_tab(), window.global::<Library>().get_view()), (0, 1), "Albums chosen as the library's own tray chose it");
    assert_eq!(tab(&window, &views[1]).accessible_checked(), Some(true));

    click(&window, &tab(&window, &say.from_listening));
    assert_eq!(window.get_tab(), 1, "a list's view opens the Lists");
    assert_eq!(tab(&window, &say.from_listening).accessible_checked(), Some(true));
    assert_eq!(tab(&window, &views[1]).accessible_checked(), Some(false), "the library's still there, not marked");

    click(&window, &tab(&window, &say.search));
    assert_eq!(window.get_tab(), 4);
    assert_ne!(window.global::<Search>().get_mode(), 0, "Search is the downloading way");
    let discover = "Discover".to_string();
    click(&window, &tab(&window, &discover));
    assert_eq!((window.get_tab(), window.global::<Search>().get_mode()), (4, 0), "Discover is Search's other way");
    assert_eq!(tab(&window, &say.search).accessible_checked(), Some(false));

    // Stats and Settings icons at the foot, each a tab marked while open.
    click(&window, &tab(&window, &say.stats));
    assert_eq!(window.get_tab(), 2);
    assert_eq!(tab(&window, &say.stats).accessible_checked(), Some(true));
    click(&window, &tab(&window, &say.settings));
    assert_eq!(window.get_tab(), 3);
    assert_eq!(tab(&window, &say.settings).accessible_checked(), Some(true));
}

/// A tab pressed again while it is open, as the phone's (tabReselect.ts): the
/// page over the tab's own closed, all of it; then its list
/// back to the top; then the Library's search emptied, and then on to its next view, to the
/// first where the view open was chosen in the tree. A view's own row pressed again goes no
/// further than the top. Settings goes back to its first page.
#[test]
fn a_tab_pressed_again_goes_back_to_its_start() {
    let (window, _folder) = window();
    let say = window.global::<Words>().get_say();
    let views: Vec<String> = window.global::<Library>().get_views().iter().map(|view| view.to_string()).collect();
    window.set_list_y(-600.);
    settle();
    click(&window, &tab(&window, &say.library));
    assert_eq!(window.get_list_y(), 0., "the list back to its top");
    window.set_library_query("Song 1".into());
    click(&window, &tab(&window, &say.library));
    assert_eq!(window.get_library_query().as_str(), "", "then the search emptied");
    assert_eq!(window.global::<Library>().get_view(), 0);
    click(&window, &tab(&window, &say.library));
    assert_eq!(window.global::<Library>().get_view(), 1, "then on to the next view");
    click(&window, &tab(&window, &say.library));
    assert_eq!(window.global::<Library>().get_view(), 2, "and the next");

    // A view chosen in the tree: its own row again goes nowhere, the tab's goes to the first.
    click(&window, &tab(&window, &views[3]));
    click(&window, &tab(&window, &views[3]));
    assert_eq!(window.global::<Library>().get_view(), 3, "a view's own row stays on it");
    click(&window, &tab(&window, &say.library));
    assert_eq!(window.global::<Library>().get_view(), 0, "the tab's goes to the first");

    // Settings, two pages in: back to its first, all at once.
    click(&window, &tab(&window, &say.settings));
    window.global::<Settings>().set_page("settings-layout".into());
    click(&window, &tab(&window, &say.settings));
    assert_eq!(window.global::<Settings>().get_page().as_str(), "settings");
    window.global::<Settings>().set_query("corner".into());
    click(&window, &tab(&window, &say.settings));
    assert_eq!(window.global::<Settings>().get_query().as_str(), "", "then its search emptied");
}

/// Ctrl+F goes into the box of the tab open, every page over its own closed first (Settings,
/// two pages in, back to its first, where its box is), and from Discover into Search's; the
/// Stats have no box.
#[test]
fn ctrl_f_goes_into_the_tabs_box() {
    let (window, _folder) = window();
    let say = window.global::<Words>().get_say();
    let tabs = window.global::<crate::Tabs>();
    click(&window, &tab(&window, &say.settings));
    window.global::<Settings>().set_page("settings-layout".into());
    let asked = tabs.get_box_asked();
    crate::tabs::find(&window);
    settle();
    assert_eq!(window.global::<Settings>().get_page().as_str(), "settings");
    assert_eq!((tabs.get_box_tab(), tabs.get_box_asked()), (3, asked + 1));

    click(&window, &tab(&window, &"Discover".to_string()));
    crate::tabs::find(&window);
    settle();
    assert_ne!(window.global::<Search>().get_mode(), 0, "from Discover into Search's box");
    assert_eq!((tabs.get_box_tab(), tabs.get_box_asked()), (4, asked + 2));

    click(&window, &tab(&window, &say.stats));
    crate::tabs::find(&window);
    settle();
    assert_eq!(tabs.get_box_asked(), asked + 2, "the Stats have no box");
}

/// A letter typed with no box to take it goes into the search of the tab open, at the end of
/// what is there, and is searched; the Stats have no box and take none.
#[test]
fn a_letter_typed_searches_the_tab() {
    let (window, _folder) = window();
    let say = window.global::<Words>().get_say();
    assert!(crate::tabs::type_in(&window, "S"));
    assert!(crate::tabs::type_in(&window, "o"));
    settle();
    assert_eq!(window.get_library_query().as_str(), "So");
    assert!(window.global::<crate::Tabs>().get_box_typed(), "the cursor at its end, not the text chosen");
    click(&window, &tab(&window, &say.settings));
    assert!(crate::tabs::type_in(&window, "c"));
    assert_eq!(window.global::<Settings>().get_query().as_str(), "c");
    click(&window, &tab(&window, &say.stats));
    assert!(!crate::tabs::type_in(&window, "x"));
}

/// Dragged narrow, the tree is its icons: its tabs still there by their names, their views gone.
#[test]
fn narrow_the_tree_is_its_icons() {
    let (window, _folder) = window();
    let say = window.global::<Words>().get_say();
    let views: Vec<String> = window.global::<Library>().get_views().iter().map(|view| view.to_string()).collect();
    window.global::<Columns>().set_nav_width(72.);
    settle();
    assert_eq!(part(&window, "NavColumn").size().width, 72.);
    assert!(tabs(&window, &views[1]).is_empty(), "no views");
    click(&window, &tab(&window, &say.lists));
    assert_eq!(window.get_tab(), 1);
}

/// A window too narrow for all three takes the tree down to its icons first, then the player to
/// its least, the page keeping its own least.
#[test]
fn a_narrow_window_takes_the_tree_down_first() {
    let (window, _folder) = window();
    let width = |name: &str| part(&window, name).size().width;
    window.window().set_size(LogicalSize::new(1300., 800.));
    settle();
    assert_eq!((width("NavColumn"), width("PlayerColumn")), (300., 440.), "room for all three as they are");
    window.window().set_size(LogicalSize::new(1100., 800.));
    settle();
    assert_eq!((width("NavColumn"), width("PlayerColumn")), (72., 440.), "the tree first");
    window.window().set_size(LogicalSize::new(840., 800.));
    settle();
    assert_eq!((width("NavColumn"), width("PlayerColumn")), (72., 288.), "then the player, the page at 480");
}

/// The line between the tree and the page dragged: the tree as wide as it is dragged, within its
/// least and most, and the two widths kept once let go; the player's line the other way round.
#[test]
fn a_line_dragged_makes_a_side_wider_and_is_kept() {
    let (window, _folder) = window();
    let pointer = window.window();
    let drag = |from: f32, to: f32| {
        let start = LogicalPosition::new(from, 400.);
        pointer.dispatch_event(WindowEvent::PointerMoved { position: start });
        pointer.dispatch_event(WindowEvent::PointerPressed { position: start, button: PointerEventButton::Left });
        let mut at = start;
        for step in 1..=5 {
            at = LogicalPosition::new(from + (to - from) * step as f32 / 5., 400.);
            pointer.dispatch_event(WindowEvent::PointerMoved { position: at });
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
        }
        pointer.dispatch_event(WindowEvent::PointerReleased { position: at, button: PointerEventButton::Left });
        settle();
    };
    let nav = part(&window, "NavColumn").size().width;
    drag(nav, nav + 60.);
    assert_eq!(part(&window, "NavColumn").size().width, nav + 60.);
    let player = part(&window, "PlayerColumn");
    let (edge, was) = (player.absolute_position().x, player.size().width);
    drag(edge, edge - 40.);
    assert_eq!(part(&window, "PlayerColumn").size().width, was + 40.);
    assert_eq!(settings::read(crate::columns::KEY), Some(crate::columns::written(nav + 60., was + 40.)));
    drag(nav + 60., 5000.);
    assert_eq!(window.global::<Columns>().get_nav_width(), 480., "no wider than its most");
}

/// The frame's parts meet on a whole pixel, however wide a column is dragged: met within one, each
/// part's softened edge let what was under them show through, a line down the bar over the page.
///
#[test]
fn the_frames_parts_meet_on_a_whole_pixel() {
    let (window, _folder) = window();
    window.global::<Columns>().set_nav_width(250.4);
    window.global::<Columns>().set_player_width(420.6);
    settle();
    let tree = ElementQuery::from_root(&window).match_accessible_role(AccessibleRole::TabList).find_first().expect("the tree");
    let edge = tree.absolute_position().x + tree.size().width;
    assert_eq!(edge, edge.round(), "the tree ends on a pixel: {edge}");
    assert_eq!(tree.size().width, 250.);
}
