//! How the pointer is answered, in a window of Slint's own that draws nothing ("what
//! is done by a tap on the phone should be one click on the computer too", "lists should scroll by
//! clicking and dragging", and the menu opened round the pointer): a song's row plays at one
//! click, a press dragged along the list scrolls it and plays nothing, a press that strays where
//! nothing scrolls is no click either, and a menu opens with the line under its quick row at the
//! pointer, moved in as little as the room's edges ask (Place.along). The bar of what is playing
//! is the phone's strip: dragged sideways past the phone's claim it brings in the next song and
//! goes on to it, short of it springs back and does nothing, clicked it opens the player; set to,
//! a drag goes through the song or sets the volume, and so does the wheel over it.

use std::cell::RefCell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

use crate::{AppWindow, MenuItem, Place, Song, SongMenu};

/// The library's Tracks with [count] made-up songs, telling which row was played.
pub(crate) fn library(count: usize) -> (AppWindow, Rc<RefCell<Vec<i32>>>) {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    let songs: Vec<Song> = (0..count)
        .map(|i| Song { title: format!("Song {i}").into(), artist: "Nobody Real".into(), length: "3:21".into(), ..Song::default() })
        .collect();
    window.set_songs(ModelRc::new(VecModel::from(songs.clone())));
    // Drawn as the Library draws its songs: the list its wall is pinched out of.
    crate::sections::show_placeholder(&window, songs);
    let played = Rc::new(RefCell::new(Vec::new()));
    window.on_play({
        let played = played.clone();
        move |i| played.borrow_mut().push(i)
    });
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    (window, played)
}

pub(crate) fn row(window: &AppWindow, i: usize) -> ElementHandle {
    let label = format!("Song {i}, Nobody Real");
    let found = ElementQuery::from_root(window).match_accessible_label(&label).match_accessible_role(AccessibleRole::ListItem).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

pub(crate) fn centre(element: &ElementHandle) -> LogicalPosition {
    let (at, size) = (element.absolute_position(), element.size());
    LogicalPosition::new(at.x + size.width / 2., at.y + size.height / 2.)
}

/// The pointer pressed at [from], moved by [by] in steps a frame apart as a hand moves it, and
/// let go there.
pub(crate) fn drag(window: &AppWindow, from: LogicalPosition, by: (f32, f32)) {
    drag_after(window, from, by, std::time::Duration::ZERO);
}

/// [drag], the press first held still for [held].
fn drag_after(window: &AppWindow, from: LogicalPosition, by: (f32, f32), held: std::time::Duration) {
    drag_paced(window, from, by, held, std::time::Duration::from_millis(8));
}

/// [drag_after], the hand's steps [apart]: a slow drag, which is no flick.
pub(crate) fn drag_paced(window: &AppWindow, from: LogicalPosition, by: (f32, f32), held: std::time::Duration, apart: std::time::Duration) {
    let window = window.window();
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position: from });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    window.dispatch_event(WindowEvent::PointerPressed { position: from, button });
    i_slint_backend_testing::mock_elapsed_time(held);
    let steps = 20;
    let mut at = from;
    for step in 1..=steps {
        at = LogicalPosition::new(from.x + by.0 * step as f32 / steps as f32, from.y + by.1 * step as f32 / steps as f32);
        i_slint_backend_testing::mock_elapsed_time(apart);
        window.dispatch_event(WindowEvent::PointerMoved { position: at });
    }
    window.dispatch_event(WindowEvent::PointerReleased { position: at, button });
}

/// One click on a song's row plays it, as a tap does on the phone; nothing waits for a second.
#[test]
fn a_single_press_plays() {
    let (window, played) = library(300);
    row(&window, 3).mock_single_click(PointerEventButton::Left);
    assert_eq!(*played.borrow(), vec![3]);
}

/// A press dragged up the list scrolls it with the pointer, the row taken staying under it, and
/// plays nothing; let go moving, the list carries on and slows to a stop, as a flick on the
/// phone. The same row pressed without moving plays.
#[test]
fn a_drag_scrolls_and_does_not_play() {
    let (window, played) = library(300);
    let start = centre(&row(&window, 4));
    let other = row(&window, 8).absolute_position().y;
    drag(&window, start, (0., -300.));
    assert!(played.borrow().is_empty(), "a drag plays nothing: {:?}", played.borrow());
    let moved = other - row(&window, 8).absolute_position().y;
    assert!((moved - 300.).abs() <= 1., "the list followed the pointer up: {moved}");

    // Flicked: it carries on a while, then stops.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    let carried = window.get_list_y();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    assert!(window.get_list_y() < carried, "carried on: {carried} → {}", window.get_list_y());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(5));
    let rest = window.get_list_y();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    assert_eq!(window.get_list_y(), rest, "and came to rest");
    assert!(played.borrow().is_empty());

    row(&window, 20).mock_single_click(PointerEventButton::Left);
    assert_eq!(*played.borrow(), vec![20]);
}

/// Where the list has nothing to scroll, a press dragged further than a tap may stray is still
/// not a click: a drag never plays a song.
#[test]
fn a_press_that_strays_is_no_click() {
    let (window, played) = library(3);
    let start = centre(&row(&window, 1));
    drag(&window, start, (60., 0.));
    assert!(played.borrow().is_empty(), "a drag plays nothing: {:?}", played.borrow());
    assert_eq!(window.get_list_y(), 0., "nothing to scroll");
    drag(&window, start, (3., 2.));
    assert_eq!(*played.borrow(), vec![1], "within a tap's slop it is a click");
}

/// Along one side of the room: the given point of the card at the pointer, and moved in by as
/// little as keeps it a margin inside either edge; a card too big for the room from its start.
#[test]
fn a_card_is_placed_round_the_pointer() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    let place = window.global::<Place>();
    let along = |at: f32, size: f32, line: f32| place.invoke_along(at, size, line, 1000., 24.);
    // In the middle of the room: its middle, or its line, at the pointer.
    assert_eq!(along(500., 300., 150.), 350.);
    assert_eq!(along(500., 400., 120.), 380.);
    // Near its start: no further out than the margin.
    assert_eq!(along(100., 300., 150.), 24.);
    assert_eq!(along(0., 300., 150.), 24.);
    // Near its end: as far out as leaves the margin.
    assert_eq!(along(900., 300., 150.), 676.);
    assert_eq!(along(1000., 300., 150.), 676.);
    // Just inside either way: where it would be.
    assert_eq!(along(174., 300., 150.), 24.);
    assert_eq!(along(826., 300., 150.), 676.);
    // As big as the room less its margins, or bigger: from the start.
    assert_eq!(along(700., 952., 476.), 24.);
    assert_eq!(along(700., 990., 495.), 24.);
}

fn item(key: &str, label: &str) -> MenuItem {
    MenuItem { key: key.into(), label: label.into(), short: label.into(), icon: key.into(), ..MenuItem::default() }
}

/// A song's menu asked for at a point in the middle of the window opens with the line under
/// its quick row at the pointer and its middle at the pointer's x; asked for in a corner, it
/// stays whole inside the room, a margin from the edges.
#[test]
fn a_menu_opens_round_the_pointer() {
    let (window, _) = library(30);
    let menu = window.global::<SongMenu>();
    menu.set_song(Song { title: "Song 1".into(), artist: "Nobody Real".into(), ..Song::default() });
    menu.set_quick(ModelRc::new(VecModel::from(vec![item("play-next", "Play next"), item("queue", "Queue"), item("list-add", "Add to list")])));
    let entries = (0..6).map(|i| item("disc", &format!("Entry {i}"))).collect::<Vec<_>>();
    menu.set_entries(ModelRc::new(VecModel::from(entries)));
    let found = |label: &str| {
        let all = ElementQuery::from_root(&window).match_accessible_label(label).match_accessible_role(AccessibleRole::Button).find_all();
        assert_eq!(all.len(), 1, "one {label}");
        all.into_iter().next().unwrap()
    };

    let (x, y) = (700., 300.);
    menu.set_x(x);
    menu.set_y(y);
    menu.set_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let (first, last, below) = (found("Play next"), found("Add to list"), found("Entry 0"));
    let quick_foot = first.absolute_position().y + first.size().height;
    assert!(quick_foot < y && y < below.absolute_position().y, "the line under the quick row at the pointer: {quick_foot} < {y} < {}", below.absolute_position().y);
    let middle = (first.absolute_position().x + last.absolute_position().x + last.size().width) / 2.;
    assert!((middle - x).abs() < 1., "its middle at the pointer: {middle}");
    menu.set_open(false);

    // Asked for at the window's top left corner: inside the room, a page's side in from the edge.
    menu.set_x(0.);
    menu.set_y(0.);
    menu.set_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let close = found("Close");
    let first = found("Play next");
    assert!(first.absolute_position().x >= 16., "in from the window's edge");
    // Its cross a margin from the top.
    assert!(close.absolute_position().y >= 16.);
    menu.set_open(false);

    // At the bottom right corner: whole inside the window, a margin in from its edges (a menu
    // opened low once reached over the bar along the foot: the room stood in the window's middle;
    // the player is down the right now, nothing along the foot).
    let size = window.window().size().to_logical(window.window().scale_factor());
    menu.set_x(size.width);
    menu.set_y(size.height);
    menu.set_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let (last, foot) = (found("Add to list"), found("Entry 5"));
    assert!(last.absolute_position().x + last.size().width <= size.width - 16.);
    let bottom = foot.absolute_position().y + foot.size().height;
    assert!(bottom + 16. <= size.height, "the menu's foot {bottom} a margin over the window's");
}

/// A list's songs put in order by hand: a row dragged by its handle (≡) goes where it is let go,
/// and the list under it stays still, though the same drag a little to its left scrolls it: what
/// is dragged itself keeps its drag (Panning).
#[test]
fn a_handle_keeps_its_drag() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    let lists = window.global::<crate::Lists>();
    lists.set_opened(crate::Opened { open: true, kind: "Playlist".into(), title: "Made up".into(), ..crate::Opened::default() });
    let songs: Vec<Song> = (0..100).map(|i| Song { title: format!("Song {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    lists.set_songs(ModelRc::new(VecModel::from(songs)));
    lists.set_arranged(true);
    let moved = Rc::new(RefCell::new(Vec::new()));
    lists.on_move({
        let moved = moved.clone();
        move |from, to| moved.borrow_mut().push((from, to))
    });
    window.set_tab(1);
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();

    let taken = row(&window, 3);
    let handles = ElementQuery::from_root(&window).match_accessible_label(&lists.get_grip_said()).find_all();
    let (at, size) = (taken.absolute_position(), taken.size());
    let handle = handles
        .into_iter()
        .find(|h| {
            let y = h.absolute_position().y + h.size().height / 2.;
            y > at.y && y < at.y + size.height
        })
        .expect("the handle on the row");
    let still = row(&window, 5).absolute_position().y;
    drag(&window, centre(&handle), (0., 200.));
    assert_eq!(row(&window, 5).absolute_position().y, still, "the list stays where it was");
    assert_eq!(moved.borrow().len(), 1, "the row was moved: {:?}", moved.borrow());
    assert_eq!(moved.borrow()[0].0, 3);
    assert!(moved.borrow()[0].1 > 3);

    // The same drag on the row's words: the list scrolls (down, where it is at its top, not at
    // all; so up), and nothing is moved.
    let words = centre(&row(&window, 4));
    let before = row(&window, 5).absolute_position().y;
    drag(&window, words, (0., -200.));
    assert!(row(&window, 5).absolute_position().y < before - 150., "scrolled");
    assert_eq!(moved.borrow().len(), 1);
}


/// The player's songs to come scroll by a drag as every other list does ("I tried
/// scrolling Up next on the player; it didn't move").
#[test]
fn the_players_songs_to_come_scroll_by_a_drag() {
    let (window, played) = library(3);
    let next: Vec<Song> = (0..200)
        .map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), length: "3:21".into(), ..Song::default() })
        .collect();
    window.global::<crate::Queue>().set_songs(ModelRc::new(VecModel::from(next)));
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    let find = |i: usize| {
        let label = format!("Next {i}, Nobody Real");
        ElementQuery::from_root(&window).match_accessible_label(&label).match_accessible_role(AccessibleRole::ListItem).find_first().unwrap()
    };
    let start = centre(&find(3));
    let other = find(6).absolute_position().y;
    drag(&window, start, (0., -200.));
    assert!(played.borrow().is_empty());
    let moved = other - find(6).absolute_position().y;
    assert!((moved - 200.).abs() <= 1., "the songs to come followed the pointer up: {moved}");

    // A press held still a moment and then dragged scrolls as well, as a finger resting on the
    // phone's list and then moving does: Slint gave such a drag up after half a second
    // (patches/slint-hold-drag.patch).
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(10));
    let start = centre(&find(12));
    let other = find(14).absolute_position().y;
    drag_after(&window, start, (0., -150.), std::time::Duration::from_millis(900));
    assert!(played.borrow().is_empty(), "a held drag plays nothing: {:?}", played.borrow());
    let moved = other - find(14).absolute_position().y;
    assert!((moved - 150.).abs() <= 1., "a held press dragged scrolls too: {moved}");
}

/// A row of the player's queue moved by its handle ≡ (the phone's QueueList drag): let go two
/// rows down, it is moved two rows down, the list under it still; let go on the heading over the
/// picks, it stays on the side it came from, above it from above and below it from below, which
/// src/queue.rs's queueMove makes the queue's own move of. A drag on a row's words scrolls the
/// queue and moves nothing.
#[test]
fn a_queue_row_moves_by_its_handle() {
    let (window, played) = library(3);
    let queue = window.global::<crate::Queue>();
    let songs: Vec<Song> = (0..40).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    queue.set_picks(10);
    // Tall enough for the rows dragged to be in sight, the heading and the picks after it too.
    crate::columns::page_size(&window, 1200., 1200.);
    let moved = Rc::new(RefCell::new(Vec::new()));
    queue.on_move({
        let moved = moved.clone();
        move |from, to| moved.borrow_mut().push((from, to))
    });
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    let find = |i: usize| {
        let label = format!("Next {i}, Nobody Real");
        ElementQuery::from_root(&window).match_accessible_label(&label).match_accessible_role(AccessibleRole::ListItem).find_first().unwrap()
    };
    let handle_of = |i: usize| {
        let taken = find(i);
        let (at, size) = (taken.absolute_position(), taken.size());
        ElementQuery::from_root(&window)
            .match_accessible_label(&queue.get_grip_said())
            .find_all()
            .into_iter()
            .find(|h| {
                let y = h.absolute_position().y + h.size().height / 2.;
                y > at.y && y < at.y + size.height
            })
            .expect("the handle on the row")
    };
    let row = 56.;
    let still = find(6).absolute_position().y;
    drag(&window, centre(&handle_of(3)), (0., 2. * row));
    assert_eq!(*moved.borrow(), vec![(3, 5)], "two rows down");
    assert_eq!(find(6).absolute_position().y, still, "the list stays where it was");

    // Onto the heading (row 10 on screen) from above: the last of the songs chosen.
    drag(&window, centre(&handle_of(8)), (0., 2. * row));
    assert_eq!(moved.borrow()[1], (8, 9));
    assert_eq!(crate::queue::queue_move(8, 9, 10), Some((8, 9)));
    // From below (the queue's 12th, the 13th row on screen): the first of the picks.
    drag(&window, centre(&handle_of(12)), (0., -3. * row));
    assert_eq!(moved.borrow()[2], (13, 11));
    assert_eq!(crate::queue::queue_move(13, 11, 10), Some((12, 10)));

    // The words dragged: the queue scrolls, nothing moves or plays.
    let before = find(16).absolute_position().y;
    drag(&window, centre(&find(14)), (0., -200.));
    assert!(find(16).absolute_position().y < before - 150., "scrolled");
    assert_eq!(moved.borrow().len(), 3);
    assert!(played.borrow().is_empty());
}

/// Ctrl and the middle button on a song's row ask for it at the end of the queue,
/// the autoscroll held back while Ctrl is down (winit_events::control_holds_autoscroll,
/// told here by hand: a test's window has no winit); the middle button alone is the list's
/// autoscroll, and asks nothing of the row.
#[test]
fn ctrl_and_the_middle_button_queue_a_song() {
    use i_slint_core::items::autoscroll;
    use slint::platform::Key;
    let (window, _) = library(30);
    let asked = Rc::new(RefCell::new(Vec::new()));
    window.global::<SongMenu>().on_queue({
        let asked = asked.clone();
        move |list, row| asked.borrow_mut().push((list.to_string(), row))
    });
    let middle = |position| {
        let pointer = window.window();
        pointer.dispatch_event(WindowEvent::PointerMoved { position });
        pointer.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Middle });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(60));
        pointer.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Middle });
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(60));
    };
    let control: slint::SharedString = Key::Control.into();
    autoscroll::hold_back(true);
    window.window().dispatch_event(WindowEvent::KeyPressed { text: control.clone() });
    middle(centre(&row(&window, 3)));
    window.window().dispatch_event(WindowEvent::KeyReleased { text: control });
    autoscroll::hold_back(false);
    assert_eq!(*asked.borrow(), [("tracks".to_string(), 3)]);

    middle(centre(&row(&window, 5)));
    autoscroll::stop();
    assert_eq!(asked.borrow().len(), 1, "the middle button alone asks nothing of the row");
}

/// The arrows go about the Library's list a row at a time, from the row at the top of what is in
/// sight, a ring round the one they are on; gone past the foot of what is in sight, the list
/// follows; Enter plays it as a click does; End goes to the last, Home to the first.
#[test]
fn the_arrows_go_along_the_songs() {
    use crate::Library;
    let (window, played) = library(30);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert!(crate::sections::cursor_step(0, 1, None));
    let first = window.global::<Library>().get_cursor();
    assert!(first >= 0, "on a row");
    assert!(crate::sections::cursor_step(0, 1, None));
    assert_eq!(window.global::<Library>().get_cursor(), first + 1);
    assert!(crate::sections::cursor_enter());
    assert_eq!(*played.borrow(), [first + 1]);
    assert!(crate::sections::cursor_step(0, 0, Some(true)));
    assert_eq!(window.global::<Library>().get_cursor(), 29);
    assert!(window.global::<Library>().get_wall_y() < 0., "the list gone down to it");
    assert!(crate::sections::cursor_step(0, 0, Some(false)));
    assert_eq!((window.global::<Library>().get_cursor(), window.global::<Library>().get_wall_y()), (0, 0.));
}

/// Ctrl and a drag on a song's row carry it (ui/carry.slint), the list not scrolled; let go over
/// the player down the right, it is said dropped on the queue; the press is no click, the song
/// neither played nor chosen.
#[test]
fn ctrl_and_a_drag_carry_a_song_to_the_player() {
    use crate::Carry;
    let (window, played) = library(30);
    let carried = Rc::new(RefCell::new(Vec::new()));
    let dropped = Rc::new(RefCell::new(Vec::new()));
    let weak = window.as_weak();
    window.global::<SongMenu>().on_carry({
        let carried = carried.clone();
        move |list, row| {
            carried.borrow_mut().push((list.to_string(), row));
            if let Some(window) = weak.upgrade() {
                window.global::<Carry>().set_on(true);
            }
        }
    });
    window.global::<Carry>().on_dropped({
        let dropped = dropped.clone();
        move |place| dropped.borrow_mut().push(place.to_string())
    });
    let weak = window.as_weak();
    window.global::<Carry>().on_let_go(move || {
        if let Some(window) = weak.upgrade() {
            let carry = window.global::<Carry>();
            carry.set_released(carry.get_released() + 1);
        }
    });
    window.global::<Carry>().set_control(true);
    window.global::<crate::Panning>().set_allowed(false);
    let from = centre(&row(&window, 2));
    let size = window.window().size().to_logical(window.window().scale_factor());
    let to = LogicalPosition::new(size.width - 30., from.y);
    let pointer = window.window();
    pointer.dispatch_event(WindowEvent::PointerMoved { position: from });
    pointer.dispatch_event(WindowEvent::PointerPressed { position: from, button: PointerEventButton::Left });
    for step in 1..=10 {
        let at = LogicalPosition::new(from.x + (to.x - from.x) * step as f32 / 10., from.y);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
        pointer.dispatch_event(WindowEvent::PointerMoved { position: at });
    }
    pointer.dispatch_event(WindowEvent::PointerReleased { position: to, button: PointerEventButton::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    assert_eq!(*carried.borrow(), [("tracks".to_string(), 2)]);
    assert_eq!(*dropped.borrow(), ["queue".to_string()]);
    assert!(played.borrow().is_empty(), "no click");
}

/// Ctrl and a drag on a row of the queue move the row itself, as its handle does; the queue is
/// not scrolled and the song not played.
#[test]
fn ctrl_and_a_drag_move_a_queue_row() {
    let (window, played) = library(3);
    let queue = window.global::<crate::Queue>();
    let songs: Vec<Song> = (0..40).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    crate::columns::page_size(&window, 1200., 1200.);
    let moved = Rc::new(RefCell::new(Vec::new()));
    queue.on_move({
        let moved = moved.clone();
        move |from, to| moved.borrow_mut().push((from, to))
    });
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    window.global::<crate::Carry>().set_control(true);
    window.global::<crate::Panning>().set_allowed(false);
    let row = ElementQuery::from_root(&window).match_accessible_label("Next 3, Nobody Real").match_accessible_role(AccessibleRole::ListItem).find_first().unwrap();
    drag(&window, centre(&row), (0., 2. * 56.));
    assert_eq!(*moved.borrow(), vec![(3, 5)], "two rows down");
    assert!(played.borrow().is_empty());
}

/// Ctrl-click on a row of the queue picks it (QueueChoice), never plays it; while choosing, the
/// bar along the queue's foot is there and a plain click picks too.
#[test]
fn the_queues_songs_are_chosen() {
    let (window, _) = library(3);
    let queue = window.global::<crate::Queue>();
    let songs: Vec<Song> = (0..8).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    let played = Rc::new(RefCell::new(Vec::new()));
    queue.on_play({
        let played = played.clone();
        move |at| played.borrow_mut().push(at)
    });
    let picked = Rc::new(RefCell::new(Vec::new()));
    let choice = window.global::<crate::QueueChoice>();
    choice.on_pick({
        let picked = picked.clone();
        move |row, control, shift| picked.borrow_mut().push((row, control, shift))
    });
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    let find = |label: &str| ElementQuery::from_root(&window).match_accessible_label(label).match_accessible_role(AccessibleRole::ListItem).find_first().unwrap();
    let control: slint::SharedString = slint::platform::Key::Control.into();
    window.window().dispatch_event(WindowEvent::KeyPressed { text: control.clone() });
    find("Next 3, Nobody Real").mock_single_click(PointerEventButton::Left);
    window.window().dispatch_event(WindowEvent::KeyReleased { text: control });
    assert_eq!(*picked.borrow(), [(3, true, false)]);
    choice.set_on(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    find("Next 5, Nobody Real").mock_single_click(PointerEventButton::Left);
    assert_eq!(picked.borrow().last(), Some(&(5, false, false)));
    assert!(played.borrow().is_empty(), "nothing played");
}

/// The queue's row the keyboard is on is kept in sight (Queue.cursor, ui/queue.slint): sent far
/// down the queue, the list goes there; back to the first, back up.
#[test]
fn the_keyboards_row_in_the_queue_is_kept_in_sight() {
    let (window, _) = library(3);
    let queue = window.global::<crate::Queue>();
    let songs: Vec<Song> = (0..60).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    let in_sight = |i: usize| {
        let label = format!("Next {i}, Nobody Real");
        ElementQuery::from_root(&window).match_accessible_label(&label).match_accessible_role(AccessibleRole::ListItem).find_first().is_some_and(|row| {
            let size = window.window().size().to_logical(window.window().scale_factor());
            let y = row.absolute_position().y;
            y >= 0. && y + row.size().height <= size.height
        })
    };
    assert!(!in_sight(45));
    queue.set_cursor(45);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert!(in_sight(45), "the list gone down to it");
    queue.set_cursor(0);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert!(in_sight(0), "and back up");
}

/// A song carried over a row of the queue down the right goes before it from its upper half and
/// after it from its lower: the row says so (`queue:<place>`), and the player round it too.
#[test]
fn a_carried_song_goes_where_it_is_let_go_in_the_queue() {
    use crate::Carry;
    let (window, _) = library(30);
    let queue = window.global::<crate::Queue>();
    let songs: Vec<Song> = (0..10).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    // Tall enough for the column's queue to show under its cover.
    crate::columns::page_size(&window, 1200., 1400.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
    let dropped = Rc::new(RefCell::new(Vec::new()));
    let weak = window.as_weak();
    window.global::<SongMenu>().on_carry(move |_, _| {
        if let Some(window) = weak.upgrade() {
            window.global::<Carry>().set_on(true);
        }
    });
    window.global::<Carry>().on_dropped({
        let dropped = dropped.clone();
        move |place| dropped.borrow_mut().push(place.to_string())
    });
    let weak = window.as_weak();
    window.global::<Carry>().on_let_go(move || {
        if let Some(window) = weak.upgrade() {
            let carry = window.global::<Carry>();
            carry.set_released(carry.get_released() + 1);
        }
    });
    window.global::<Carry>().set_control(true);
    window.global::<crate::Panning>().set_allowed(false);
    let target = ElementQuery::from_root(&window).match_accessible_label("Next 3, Nobody Real").match_accessible_role(AccessibleRole::ListItem).find_first().expect("the queue's row in the column");
    let (at, size) = (target.absolute_position(), target.size());
    let to = LogicalPosition::new(at.x + size.width / 2., at.y + size.height * 0.75);
    let from = centre(&row(&window, 2));
    let pointer = window.window();
    pointer.dispatch_event(WindowEvent::PointerMoved { position: from });
    pointer.dispatch_event(WindowEvent::PointerPressed { position: from, button: PointerEventButton::Left });
    for step in 1..=10 {
        let x = from.x + (to.x - from.x) * step as f32 / 10.;
        let y = from.y + (to.y - from.y) * step as f32 / 10.;
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
        pointer.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
    }
    pointer.dispatch_event(WindowEvent::PointerReleased { position: to, button: PointerEventButton::Left });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    let said = dropped.borrow().clone();
    assert!(said.contains(&"queue:4".to_string()), "after the row from its lower half: {said:?}");
    assert_eq!(crate::carry::nearest(&said), Some("queue:4"));
}

/// Pressed again while a song is carried (a second click before letting go), it is let go of
/// there, never its pill left standing.
#[test]
fn a_second_press_while_carrying_lets_go() {
    use crate::Carry;
    let (window, _) = library(30);
    let weak = window.as_weak();
    window.global::<SongMenu>().on_carry(move |_, _| {
        if let Some(window) = weak.upgrade() {
            window.global::<Carry>().set_on(true);
        }
    });
    let let_go = Rc::new(RefCell::new(0));
    let weak = window.as_weak();
    window.global::<Carry>().on_let_go({
        let let_go = let_go.clone();
        move || {
            *let_go.borrow_mut() += 1;
            if let Some(window) = weak.upgrade() {
                window.global::<Carry>().set_on(false);
            }
        }
    });
    window.global::<Carry>().set_control(true);
    window.global::<crate::Panning>().set_allowed(false);
    let from = centre(&row(&window, 2));
    let pointer = window.window();
    pointer.dispatch_event(WindowEvent::PointerMoved { position: from });
    pointer.dispatch_event(WindowEvent::PointerPressed { position: from, button: PointerEventButton::Left });
    for step in 1..=5 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
        pointer.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(from.x + step as f32 * 20., from.y) });
    }
    assert!(window.global::<Carry>().get_on());
    let at = LogicalPosition::new(from.x + 100., from.y);
    pointer.dispatch_event(WindowEvent::PointerPressed { position: at, button: PointerEventButton::Left });
    pointer.dispatch_event(WindowEvent::PointerReleased { position: at, button: PointerEventButton::Left });
    assert!(*let_go.borrow() >= 1, "let go of");
    assert!(!window.global::<Carry>().get_on(), "no pill left");
}

/// Made too short for what comes next under its buttons, the player down the right has a button
/// for it, which shows it in the player's place, and the way back from there.
#[test]
fn what_comes_next_takes_the_players_place_where_there_is_no_room() {
    let (window, _) = library(3);
    let say = window.global::<crate::Words>().get_say();
    window.set_mini_mode(true);
    window.window().set_size(slint::LogicalSize::new(360., 520.));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    let buttons = |label: &str| ElementQuery::from_root(&window).match_accessible_label(label).match_accessible_role(AccessibleRole::Button).find_all();
    let lyrics_tab = || ElementQuery::from_root(&window).match_accessible_label(say.lyrics.as_str()).find_all().len();
    assert_eq!(lyrics_tab(), 0, "no room for the tabs");
    buttons(&say.up_next).into_iter().next().expect("the button for what comes next").mock_single_click(PointerEventButton::Left);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert!(lyrics_tab() > 0, "the tabs in the player's place");
    buttons(&say.back).into_iter().next().expect("the way back").mock_single_click(PointerEventButton::Left);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    assert_eq!(lyrics_tab(), 0, "the player again");
}

/// Beside the name of what plays, a plus and a minus only for a song that has them (Discover's,
/// listened to): pressed, they ask to keep it and to let it go; kept, a tick in the plus's place.
#[test]
fn keep_and_let_go_stand_beside_the_name() {
    let (window, _) = library(3);
    let side = window.global::<crate::PlayerSide>();
    side.set_keep_said("Keep in the library".into());
    side.set_drop_said("Let it go".into());
    side.set_kept_said("In the library".into());
    let asked = Rc::new(RefCell::new(Vec::new()));
    side.on_keep({
        let asked = asked.clone();
        move || asked.borrow_mut().push("keep")
    });
    side.on_drop({
        let asked = asked.clone();
        move || asked.borrow_mut().push("drop")
    });
    let found = |label: &str| ElementQuery::from_root(&window).match_accessible_label(label).find_all();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    assert!(found("Keep in the library").is_empty(), "nothing for a song of the library");
    side.set_shows(1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    found("Keep in the library").into_iter().next().expect("the plus").mock_single_click(PointerEventButton::Left);
    found("Let it go").into_iter().next().expect("the minus").mock_single_click(PointerEventButton::Left);
    assert_eq!(*asked.borrow(), ["keep", "drop"]);
    side.set_shows(2);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    assert!(found("Keep in the library").is_empty() && !found("In the library").is_empty(), "the tick");
}

/// A song's row ripples where it is pressed (tried on a few things first).
#[test]
fn a_songs_row_ripples() {
    let (window, _) = library(5);
    let waves = || ElementQuery::from_root(&window).match_id("Pressable::wave").find_all().len();
    assert_eq!(waves(), 0);
    row(&window, 1).mock_single_click(PointerEventButton::Left);
    assert_eq!(waves(), 1, "it ripples");
}

/// In the player a long artist's name goes on to the next line, whole, rather than being cut, and
/// a song with no record has no line for one (names cut short beside room).
#[test]
fn the_players_names_are_whole() {
    let (window, _) = library(1);
    window.window().set_size(slint::LogicalSize::new(900., 800.));
    let artist = "Somebody With A Very Long Name, Another Person Altogether, And A Third Who Sang On It Too";
    window.set_now(Song { title: "A Song".into(), artist: artist.into(), album: "".into(), ..Song::default() });
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    let found: Vec<ElementHandle> =
        ElementQuery::from_root(&window).match_accessible_label(artist).match_accessible_role(AccessibleRole::Button).find_all();
    let shown = found.iter().find(|e| e.size().width > 0.).expect("the artist in the player");
    let line = shown.size().height;
    let title = ElementQuery::from_root(&window).match_accessible_label("A Song").find_all();
    let one_line = title.iter().map(|e| e.size().height).filter(|h| *h > 0.).fold(f32::MAX, f32::min);
    assert!(line > one_line * 1.5, "the name on more than one line: {line} against {one_line}");
    assert!(shown.size().width < 900., "within the player");
    // A short one on one line, whole.
    window.set_now(Song { title: "Hit the Floor".into(), artist: "Linkin Park".into(), album: "Meteora".into(), ..Song::default() });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    let short = ElementQuery::from_root(&window).match_accessible_label("Linkin Park").match_accessible_role(AccessibleRole::Button).find_all();
    let short = short.iter().find(|e| e.size().width > 0.).expect("the short artist in the player");
    let record = ElementQuery::from_root(&window).match_accessible_label("Meteora").match_accessible_role(AccessibleRole::Button).find_all();
    let record = record.iter().find(|e| e.size().width > 0.).expect("the record in the player");
    assert!((short.size().height - record.size().height).abs() < 1., "one line, as the record's: {} against {}", short.size().height, record.size().height);
}

/// The play button along a row of the side's ways in plays it, and does not open it: a button
/// drawn inside a press lay under the press, and its clicks were the row's (the
/// bookcase's Continue opened the book).
#[test]
fn a_quick_rows_play_button_plays() {
    let (window, _) = library(1);
    let told = Rc::new(RefCell::new(Vec::new()));
    let quick = window.global::<crate::Quick>();
    quick.set_lists(ModelRc::new(VecModel::from(vec![crate::QuickItem { title: "Favorites".into(), progress: -1., ..Default::default() }])));
    quick.set_buttons_shown(true);
    quick.on_open({
        let told = told.clone();
        move |_| told.borrow_mut().push("open")
    });
    quick.on_play({
        let told = told.clone();
        move |_| told.borrow_mut().push("play")
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    let play = ElementQuery::from_root(&window).match_accessible_label(quick.get_play_said().as_str()).match_accessible_role(AccessibleRole::Button).find_all();
    let play = play.iter().find(|e| e.size().width > 0. && e.absolute_position().x < 400.).expect("the row's play button");
    play.mock_single_click(PointerEventButton::Left);
    assert_eq!(*told.borrow(), vec!["play"]);
}

/// The row's buttons stay while the pointer goes from the row onto them, and the one under it
/// takes its click (the row's press now under what is drawn in it).
#[test]
fn a_quick_rows_buttons_stay_under_the_pointer() {
    let (window, _) = library(1);
    let told = Rc::new(RefCell::new(Vec::new()));
    let quick = window.global::<crate::Quick>();
    quick.set_lists(ModelRc::new(VecModel::from(vec![crate::QuickItem { title: "Favorites".into(), progress: -1., ..Default::default() }])));
    quick.on_open({
        let told = told.clone();
        move |_| told.borrow_mut().push("open")
    });
    quick.on_shuffle({
        let told = told.clone();
        move |_| told.borrow_mut().push("shuffle")
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    let row = ElementQuery::from_root(&window).match_accessible_label("Favorites").find_all();
    let row = row.iter().find(|e| e.size().width > 0.).expect("the row");
    let (at, size) = (row.absolute_position(), row.size());
    // Over the row, then over its last button, at the row's right end.
    let over = |x: f32| window.window().dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, at.y + size.height / 2.) });
    over(at.x + 10.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    let shuffle = ElementQuery::from_root(&window).match_accessible_label(quick.get_shuffle_said().as_str()).find_all();
    let shuffle = shuffle.iter().find(|e| e.size().width > 0. && e.absolute_position().x < 400.).expect("the buttons shown with the pointer over the row");
    let middle = centre(shuffle);
    over(middle.x);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
    let button = PointerEventButton::Left;
    window.window().dispatch_event(WindowEvent::PointerPressed { position: middle, button });
    window.window().dispatch_event(WindowEvent::PointerReleased { position: middle, button });
    assert_eq!(*told.borrow(), vec!["shuffle"]);
}
