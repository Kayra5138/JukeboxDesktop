//! Choosing songs as the window answers the pointer and the keys, in a window of Slint's own that
//! draws nothing: while choosing, a click on a song's row ticks it and plays nothing; Ctrl- and
//! Shift-clicks are picks even before choosing has begun; a press on a box dragged down the boxes
//! is a run from that row to the one under the pointer and scrolls nothing; the bar along the foot
//! is there only while choosing and hands back which of its buttons was pressed; Escape, Ctrl+A
//! and Ctrl+V reach what they are for.

use std::cell::RefCell;
use std::rc::Rc;

use i_slint_backend_testing::{AccessibleRole, ElementQuery};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::presses_tests::{centre, drag, library, row};
use crate::{AppWindow, ButtonKind, CardAction, FootBarData, Selecting};

/// What the choosing was told, in order.
type Told = Rc<RefCell<Vec<String>>>;

/// The library's Tracks while choosing is [on], every call the choosing is told written down.
fn choosing(on: bool) -> (AppWindow, Rc<RefCell<Vec<i32>>>, Told) {
    let (window, played) = library(300);
    let told: Told = Rc::default();
    let selecting = window.global::<Selecting>();
    selecting.set_on(on);
    let action = |label: &str| CardAction { label: label.into(), kind: ButtonKind::Secondary, disabled: false, busy: false };
    selecting.set_foot(FootBarData {
        text: "2 tracks selected".into(),
        note: SharedString::default(),
        actions: ModelRc::new(VecModel::from(vec![action("Select all"), action("Add to queue"), action("More…")])),
    });
    let note = |told: &Told, said: String| told.borrow_mut().push(said);
    selecting.on_pick({
        let told = told.clone();
        move |list, row, control, shift| note(&told, format!("pick {list} {row} {control} {shift}"))
    });
    selecting.on_drag_from({
        let told = told.clone();
        move |row| note(&told, format!("from {row}"))
    });
    selecting.on_drag_to({
        let told = told.clone();
        move |row| note(&told, format!("to {row}"))
    });
    selecting.on_foot_pressed({
        let told = told.clone();
        move |at, _, _| note(&told, format!("foot {at}"))
    });
    selecting.on_escape({
        let told = told.clone();
        move || {
            note(&told, "escape".into());
            true
        }
    });
    selecting.on_all({
        let told = told.clone();
        move || note(&told, "all".into())
    });
    window.on_pasted({
        let told = told.clone();
        move || note(&told, "pasted".into())
    });
    (window, played, told)
}

fn key(window: &AppWindow, text: Key) {
    window.window().dispatch_event(WindowEvent::KeyPressed { text: text.into() });
}

fn release(window: &AppWindow, text: Key) {
    window.window().dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

fn typed(window: &AppWindow, text: &str) {
    window.window().dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    window.window().dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

/// While choosing, a click ticks the row, never plays it; the other button does what a click does
/// (the phone's long press while choosing). Not choosing, a click plays.
#[test]
fn a_click_ticks_while_choosing() {
    let (window, played, told) = choosing(true);
    row(&window, 3).mock_single_click(PointerEventButton::Left);
    row(&window, 5).mock_single_click(PointerEventButton::Right);
    assert!(played.borrow().is_empty(), "nothing played: {:?}", played.borrow());
    assert_eq!(*told.borrow(), ["pick tracks 3 false false", "pick tracks 5 false false"]);

    window.global::<Selecting>().set_on(false);
    row(&window, 4).mock_single_click(PointerEventButton::Left);
    assert_eq!(*played.borrow(), vec![4]);
}

/// Ctrl and Shift make a click a pick before choosing has begun, as a desktop's list takes them.
#[test]
fn ctrl_and_shift_clicks_pick() {
    let (window, played, told) = choosing(false);
    key(&window, Key::Control);
    row(&window, 2).mock_single_click(PointerEventButton::Left);
    release(&window, Key::Control);
    key(&window, Key::Shift);
    row(&window, 6).mock_single_click(PointerEventButton::Left);
    release(&window, Key::Shift);
    assert!(played.borrow().is_empty(), "nothing played: {:?}", played.borrow());
    assert_eq!(*told.borrow(), ["pick tracks 2 true false", "pick tracks 6 false true"]);
}

/// A press on a row's box dragged down the boxes runs from that row to the one under the
/// pointer, row by row, and scrolls nothing; the list itself still scrolls for a drag on a row.
#[test]
fn a_drag_down_the_boxes_chooses_a_run() {
    let (window, played, told) = choosing(true);
    let first = row(&window, 2);
    let at = first.absolute_position();
    let height = first.size().height;
    let on_box = slint::LogicalPosition::new(at.x + 20., at.y + height / 2.);
    let list_y = window.get_list_y();
    drag(&window, on_box, (0., 3. * height));
    assert_eq!(window.get_list_y(), list_y, "the list stayed where it was");
    assert!(played.borrow().is_empty());
    let told = told.borrow();
    assert_eq!(told.first().map(String::as_str), Some("from 2"));
    assert_eq!(told.last().map(String::as_str), Some("to 5"), "{told:?}");
    let reached: Vec<i32> = told.iter().filter_map(|said| said.strip_prefix("to ")?.parse().ok()).collect();
    assert!(reached.windows(2).all(|pair| pair[0] <= pair[1]), "row by row down: {reached:?}");

    // Off the boxes, the same drag is the list's.
    drop(told);
    drag(&window, centre(&row(&window, 6)), (0., -200.));
    assert!(window.get_list_y() < list_y, "a drag on a row scrolls");
}

/// Held near the foot of the list, a drag down the boxes pulls the list on under it and runs on
/// past the rows the window showed, a frame at a time (the phone's autoScroll): the run goes on
/// while the pointer is held still, and stops where it is brought back up the list.
#[test]
fn a_drag_down_the_boxes_held_at_the_foot_pulls_the_list_on() {
    let (window, _played, told) = choosing(true);
    let first = row(&window, 2);
    let at = first.absolute_position();
    let height = first.size().height;
    let on_box = slint::LogicalPosition::new(at.x + 20., at.y + height / 2.);
    let pointer = window.window();
    let button = PointerEventButton::Left;
    pointer.dispatch_event(WindowEvent::PointerMoved { position: on_box });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    pointer.dispatch_event(WindowEvent::PointerPressed { position: on_box, button });
    let foot = slint::LogicalPosition::new(on_box.x, 800. - 2.);
    for step in 1..=20 {
        let to = slint::LogicalPosition::new(on_box.x, on_box.y + (foot.y - on_box.y) * step as f32 / 20.);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(8));
        pointer.dispatch_event(WindowEvent::PointerMoved { position: to });
    }
    let reached = |told: &Told| told.borrow().iter().filter_map(|said| said.strip_prefix("to ")?.parse::<i32>().ok()).max().unwrap_or(0);
    let at_foot = reached(&told);
    for _ in 0..60 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    }
    let held = reached(&told);
    assert!(held > at_foot + 5, "held still at the foot, the run went on: {at_foot} → {held}");
    // Brought back to the middle: it stops there.
    let middle = slint::LogicalPosition::new(on_box.x, 400.);
    pointer.dispatch_event(WindowEvent::PointerMoved { position: middle });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let list_y = window.get_list_y();
    for _ in 0..30 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    }
    assert_eq!(window.get_list_y(), list_y, "in the middle, the list stays");
    pointer.dispatch_event(WindowEvent::PointerReleased { position: middle, button });
    assert_eq!(told.borrow().first().map(String::as_str), Some("from 2"));
}

/// The bar along the foot is there only while choosing, and says which of its buttons is pressed.
#[test]
fn the_foot_bar_is_there_while_choosing() {
    let (window, _, told) = choosing(false);
    let button =
        || ElementQuery::from_root(&window).match_accessible_label("Add to queue").match_accessible_role(AccessibleRole::Button).find_first();
    if let Some(hidden) = button() {
        hidden.mock_single_click(PointerEventButton::Left);
    }
    assert!(told.borrow().is_empty(), "no bar while not choosing: {:?}", told.borrow());
    window.global::<Selecting>().set_on(true);
    button().expect("the bar's button").mock_single_click(PointerEventButton::Left);
    assert_eq!(*told.borrow(), ["foot 1"]);
}

/// Escape ends choosing (the phone's Back), Ctrl+A chooses everything shown while choosing, and
/// Ctrl+V on the window is a link pasted.
#[test]
fn the_keys_reach_the_choosing() {
    let (window, _, told) = choosing(true);
    key(&window, Key::Control);
    typed(&window, "a");
    typed(&window, "v");
    release(&window, Key::Control);
    typed(&window, &SharedString::from(Key::Escape));
    assert_eq!(*told.borrow(), ["all", "pasted", "escape"]);
}

/// On a page of songs over the Library's view (a record's), Ctrl-click picks a song of the page
/// (choosing everywhere), the bar along the foot is there while choosing,
/// and Escape ends the choosing before it leaves the page (the phone's Back).
#[test]
fn a_pages_songs_are_chosen_too() {
    use crate::{Library, Opened, Song};
    let (window, _, told) = choosing(false);
    let library = window.global::<Library>();
    let songs: Vec<Song> = (0..5).map(|i| Song { title: format!("Page {i}").into(), artist: "Nobody Real".into(), ..Song::default() }).collect();
    library.set_page_songs(ModelRc::new(VecModel::from(songs)));
    library.set_opened(Opened { open: true, kind: "Album".into(), title: "A record".into(), ..Opened::default() });
    let backs = Rc::new(RefCell::new(0));
    library.on_back({
        let backs = backs.clone();
        move || *backs.borrow_mut() += 1
    });
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    let page_row = ElementQuery::from_root(&window).match_accessible_label("Page 2, Nobody Real").match_accessible_role(AccessibleRole::ListItem).find_first().expect("the page's row");
    key(&window, Key::Control);
    page_row.mock_single_click(PointerEventButton::Left);
    release(&window, Key::Control);
    assert_eq!(told.borrow().last().map(String::as_str), Some("pick page 2 true false"));
    window.global::<Selecting>().set_on(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    ElementQuery::from_root(&window)
        .match_accessible_label("Add to queue")
        .match_accessible_role(AccessibleRole::Button)
        .find_first()
        .expect("the bar's button")
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(told.borrow().last().map(String::as_str), Some("foot 1"), "the bar along the foot on the page");
    typed(&window, &char::from(Key::Escape).to_string());
    assert_eq!(told.borrow().last().map(String::as_str), Some("escape"));
    assert_eq!(*backs.borrow(), 0, "the page left open");
}
