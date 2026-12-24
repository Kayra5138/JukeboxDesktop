//! Rows pulled sideways and lists pulled past their edge, in a window of Slint's own that draws
//! nothing (the phone's last gestures). A row of the queue pulled to the left far
//! enough is taken out and offered back, as its cross does; short of it, or pulled the other way,
//! nothing; a drag up or down is the list's, which scrolls, and takes nothing out. A song's row of
//! Tracks pulled to the right goes next in the queue, to the left at its end. A row held by its
//! handle ≡ near the foot of the queue pulls the queue on under it, frame by frame, and lands
//! further down than the window shows; held in the middle, nothing moves.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

use crate::presses_tests::{centre, drag_paced, library, row};
use crate::{AppWindow, Library, Notice, Queue, Song};

const ROW: f32 = 56.;

/// The player open on a queue of [count] songs, `Next 0` on, what is taken out of it written
/// down and offered back as the player offers it (playing::take_out_offering_back), the undo
/// written down too.
fn queue_of(count: usize) -> (AppWindow, Rc<RefCell<Vec<String>>>) {
    let (window, _) = library(3);
    crate::notice::attach(&window);
    let queue = window.global::<Queue>();
    let songs: Vec<Song> = (0..count).map(|i| Song { title: format!("Next {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    queue.set_songs(ModelRc::new(VecModel::from(songs)));
    let told: Rc<RefCell<Vec<String>>> = Rc::default();
    queue.on_take_out({
        let told = told.clone();
        let weak = window.as_weak();
        move |at| {
            told.borrow_mut().push(format!("out {at}"));
            let told = told.clone();
            crate::notice::offer_undo(&weak.upgrade().unwrap(), &format!("Taken out of the queue: Next {at}"), move || told.borrow_mut().push(format!("back {at}")));
        }
    });
    queue.on_move({
        let told = told.clone();
        move |from, to| told.borrow_mut().push(format!("move {from} {to}"))
    });
    crate::columns::page_size(&window, 1200., 800.);
    window.set_player_open(true);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    (window, told)
}

fn next(window: &AppWindow, i: usize) -> ElementHandle {
    let label = format!("Next {i}, Nobody Real");
    let found = ElementQuery::from_root(window).match_accessible_label(&label).match_accessible_role(AccessibleRole::ListItem).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// A slow drag, a hand's: twenty steps 8 ms apart.
fn pull(window: &AppWindow, from: LogicalPosition, by: (f32, f32)) {
    drag_paced(window, from, by, Duration::ZERO, Duration::from_millis(8));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
}

/// Pulled to the left past the phone's trigger, a row of the queue is taken out and offered back;
/// Undo puts it back. Short of the trigger, or to the right, where nothing is uncovered, nothing
/// is done, and the row goes back to where it was.
#[test]
fn a_queue_row_pulled_aside_is_taken_out_and_offered_back() {
    let (window, told) = queue_of(40);
    pull(&window, centre(&next(&window, 3)), (-150., 6.));
    assert_eq!(*told.borrow(), ["out 3"]);
    let notice = window.global::<Notice>();
    assert!(notice.get_shown(), "offered back");
    let undo = ElementQuery::from_root(&window).match_accessible_label("Undo").match_accessible_role(AccessibleRole::Button).find_all();
    assert_eq!(undo.len(), 1);
    undo[0].mock_single_click(PointerEventButton::Left);
    assert_eq!(*told.borrow(), ["out 3", "back 3"]);

    told.borrow_mut().clear();
    let at = next(&window, 5).absolute_position();
    pull(&window, centre(&next(&window, 5)), (-80., 0.));
    pull(&window, centre(&next(&window, 5)), (150., 0.));
    assert!(told.borrow().is_empty(), "short, or the other way: nothing: {:?}", told.borrow());
    assert_eq!(next(&window, 5).absolute_position(), at, "and the row back where it was");
}

/// A drag up the queue scrolls it and takes nothing out, however crooked; one begun sideways
/// does not scroll it.
#[test]
fn a_drag_up_or_down_is_the_lists() {
    let (window, told) = queue_of(40);
    let other = next(&window, 9).absolute_position().y;
    pull(&window, centre(&next(&window, 6)), (40., -160.));
    let moved = other - next(&window, 9).absolute_position().y;
    assert!(moved > 100., "the queue scrolled: {moved}");
    assert!(told.borrow().is_empty(), "nothing taken out: {:?}", told.borrow());

    // At rest again after the fling.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(5));
    let other = next(&window, 9).absolute_position().y;
    pull(&window, centre(&next(&window, 8)), (-150., -40.));
    assert_eq!(next(&window, 9).absolute_position().y, other, "pulled aside, the queue stays");
    assert_eq!(*told.borrow(), ["out 8"]);
}

/// A song's row of Tracks pulled to the right goes next in the queue, to the left at its end
/// (LibraryScreen's SwipeRow), and plays nothing.
#[test]
fn a_song_pulled_aside_goes_into_the_queue() {
    let (window, played) = library(40);
    let told: Rc<RefCell<Vec<(i32, bool)>>> = Rc::default();
    window.global::<Library>().on_pull_into_queue({
        let told = told.clone();
        move |row, next| told.borrow_mut().push((row, next))
    });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
    pull(&window, centre(&row(&window, 2)), (150., 0.));
    pull(&window, centre(&row(&window, 4)), (-150., 0.));
    assert_eq!(*told.borrow(), [(2, true), (4, false)]);
    assert!(played.borrow().is_empty(), "a pull plays nothing");
}

/// The handle ≡ of a row of the queue.
fn handle_of(window: &AppWindow, i: usize) -> ElementHandle {
    let taken = next(window, i);
    let (at, size) = (taken.absolute_position(), taken.size());
    ElementQuery::from_root(window)
        .match_accessible_label(&window.global::<Queue>().get_grip_said())
        .find_all()
        .into_iter()
        .find(|h| {
            let y = h.absolute_position().y + h.size().height / 2.;
            y > at.y && y < at.y + size.height
        })
        .expect("the handle on the row")
}

/// The first row of the queue drawn and where it is.
fn first_seen_row(window: &AppWindow) -> (usize, f32) {
    ElementQuery::from_root(window)
        .match_accessible_role(AccessibleRole::ListItem)
        .find_all()
        .into_iter()
        .filter_map(|row| {
            let label = row.accessible_label()?;
            let at = label.strip_prefix("Next ")?.split(',').next()?.parse::<usize>().ok()?;
            Some((at, row.absolute_position().y))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a row in sight")
}

/// A row held by its handle at the foot of the queue pulls the queue on under it, a little each
/// frame and the deeper the faster, and lands as far down as the queue went; brought back to the
/// middle, the queue stops; with the decoration held still it goes as well (it is no decoration).
#[test]
fn a_row_held_at_the_edge_pulls_the_queue_on() {
    let (window, told) = queue_of(200);
    let grip = centre(&handle_of(&window, 2));
    // The rows the window shows: from the first's top to the window's foot.
    let rows_in_sight = ((800. - next(&window, 0).absolute_position().y) / ROW).ceil() as i32;
    let pointer = window.window();
    let button = PointerEventButton::Left;
    pointer.dispatch_event(WindowEvent::PointerMoved { position: grip });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
    pointer.dispatch_event(WindowEvent::PointerPressed { position: grip, button });
    // Down to the window's foot, where the queue ends, in steps.
    let foot = 800. - 4.;
    for step in 1..=20 {
        let at = LogicalPosition::new(grip.x, grip.y + (foot - grip.y) * step as f32 / 20.);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(8));
        pointer.dispatch_event(WindowEvent::PointerMoved { position: at });
    }
    // Held there a second, the pointer still: frame by frame the queue goes on.
    for _ in 0..60 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
    }
    let (first, _) = first_seen_row(&window);
    assert!(first >= 5, "the queue went on under the row held: Next {first} first in sight");
    // Back to the middle: it stops.
    // The middle of the queue: between its top as it was and the window's foot.
    let middle = LogicalPosition::new(grip.x, (800. + 800. - rows_in_sight as f32 * ROW) / 2.);
    pointer.dispatch_event(WindowEvent::PointerMoved { position: middle });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
    let seen = first_seen_row(&window);
    for _ in 0..30 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
    }
    assert_eq!(first_seen_row(&window), seen, "in the middle, the queue stays");
    pointer.dispatch_event(WindowEvent::PointerReleased { position: middle, button });
    let told = told.borrow();
    let landed: Vec<(i32, i32)> = told
        .iter()
        .filter_map(|said| {
            let mut parts = said.strip_prefix("move ")?.split(' ').map(|n| n.parse::<i32>().unwrap());
            Some((parts.next()?, parts.next()?))
        })
        .collect();
    assert_eq!(landed.len(), 1, "{told:?}");
    assert_eq!(landed[0].0, 2, "the row taken");
    assert!(landed[0].1 > rows_in_sight, "landed past what the window showed at first: {landed:?}, {rows_in_sight} in sight");
}

