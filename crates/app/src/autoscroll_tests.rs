//! The middle button's autoscroll in a window of Slint's own that draws nothing,
//! as the browsers have it: a
//! middle click puts an anchor down and plays nothing, the pointer away from it scrolls that way,
//! faster further off and not at all within the rest round it; a press, the wheel or Escape ends
//! it and the press does nothing else; held down and moved, it scrolls only while held. The
//! library's own window of lines (the wall, drawn by Rust as it scrolls) follows it.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementQuery, mock_elapsed_time};
use i_slint_core::items::autoscroll;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, SharedString};

use crate::presses_tests::{centre, library, row};
use crate::{AppWindow, Autoscroll};

fn window_with(count: usize) -> (AppWindow, std::rc::Rc<std::cell::RefCell<Vec<i32>>>) {
    let (window, played) = library(count);
    crate::autoscroll::attach(&window);
    (window, played)
}

fn point(window: &AppWindow, at: LogicalPosition) {
    window.window().dispatch_event(WindowEvent::PointerMoved { position: at });
}

fn press(window: &AppWindow, at: LogicalPosition, button: PointerEventButton) {
    window.window().dispatch_event(WindowEvent::PointerPressed { position: at, button });
}

fn release(window: &AppWindow, at: LogicalPosition, button: PointerEventButton) {
    window.window().dispatch_event(WindowEvent::PointerReleased { position: at, button });
}

/// A middle click where the pointer is, without moving.
fn middle_click(window: &AppWindow, at: LogicalPosition) {
    point(window, at);
    mock_elapsed_time(Duration::from_millis(16));
    press(window, at, PointerEventButton::Middle);
    mock_elapsed_time(Duration::from_millis(60));
    release(window, at, PointerEventButton::Middle);
}

/// Time going on a frame at a time, the list read at each as the window draws it.
fn frames(window: &AppWindow, time: Duration) {
    let frame = Duration::from_millis(16);
    let mut gone = Duration::ZERO;
    while gone < time {
        mock_elapsed_time(frame);
        let _ = window.get_list_y();
        gone += frame;
    }
}

fn shown(window: &AppWindow) -> bool {
    window.global::<Autoscroll>().get_on()
}

/// Clicked, the anchor is down where the click was, with its up and down marks only (the list
/// does not move sideways), and nothing played; the pointer held below it scrolls the list down
/// at Firefox's speed for the distance, and back on the anchor it stops.
#[test]
fn a_middle_click_scrolls_towards_the_pointer() {
    let (window, played) = window_with(300);
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    assert!(shown(&window), "the anchor is shown");
    let anchor = window.global::<Autoscroll>();
    assert_eq!((anchor.get_x(), anchor.get_y()), (at.x, at.y), "where the click was");
    assert!(anchor.get_along() && !anchor.get_across(), "up and down only");
    assert!(played.borrow().is_empty(), "a middle click plays nothing: {:?}", played.borrow());
    assert!(autoscroll::running());

    let before = window.get_list_y();
    point(&window, LogicalPosition::new(at.x, at.y + 100.));
    frames(&window, Duration::from_millis(512));
    let gone = before - window.get_list_y();
    let expected = autoscroll::speed(100.) * 0.512;
    assert!((gone - expected).abs() < expected * 0.1, "scrolled down {gone}, about {expected}");

    // Not so far above that it reaches the top in the time.
    point(&window, LogicalPosition::new(at.x, at.y - 60.));
    frames(&window, Duration::from_millis(128));
    let up = window.get_list_y();
    frames(&window, Duration::from_millis(128));
    assert!(window.get_list_y() > up, "the pointer above scrolls it back up");
    assert!(window.get_list_y() < 0., "short of the top");

    point(&window, at);
    frames(&window, Duration::from_millis(32));
    let still = window.get_list_y();
    frames(&window, Duration::from_millis(500));
    assert_eq!(window.get_list_y(), still, "on the anchor it rests");
    assert!(shown(&window), "and still runs");
}

/// Within the rest round the anchor nothing moves; past it, the further the faster.
#[test]
fn the_rest_round_the_anchor_moves_nothing() {
    assert_eq!(autoscroll::speed(autoscroll::REST), 0.);
    assert_eq!(autoscroll::speed(-autoscroll::REST), 0.);
    assert!(autoscroll::speed(40.) > 0. && autoscroll::speed(-40.) < 0.);
    assert!(autoscroll::speed(200.) > 2. * autoscroll::speed(100.), "faster further off");

    let (window, _) = window_with(300);
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    let before = window.get_list_y();
    point(&window, LogicalPosition::new(at.x + 5., at.y + autoscroll::REST - 1.));
    frames(&window, Duration::from_millis(500));
    assert_eq!(window.get_list_y(), before, "inside the rest");
}

/// Any press ends it and does nothing else: a click on a row does not play it, the next one does.
#[test]
fn a_press_ends_it_and_does_nothing_else() {
    let (window, played) = window_with(300);
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    point(&window, LogicalPosition::new(at.x, at.y + 80.));
    frames(&window, Duration::from_millis(300));

    let target = centre(&row(&window, 6));
    point(&window, target);
    frames(&window, Duration::from_millis(16));
    press(&window, target, PointerEventButton::Left);
    release(&window, target, PointerEventButton::Left);
    assert!(!shown(&window) && !autoscroll::running(), "ended");
    assert!(played.borrow().is_empty(), "the press that ended it played nothing: {:?}", played.borrow());
    let rest = window.get_list_y();
    frames(&window, Duration::from_millis(300));
    assert_eq!(window.get_list_y(), rest, "and the list stays");

    let again = row(&window, 9);
    again.mock_single_click(PointerEventButton::Left);
    assert_eq!(played.borrow().len(), 1, "the next click plays");
}

/// The wheel ends it.
#[test]
fn the_wheel_ends_it() {
    let (window, _) = window_with(300);
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    window.window().dispatch_event(WindowEvent::PointerScrolled { position: at, delta_x: 0., delta_y: -40. });
    assert!(!shown(&window) && !autoscroll::running());
}

/// Escape ends it, and gives the pointer back: the next click plays a row.
#[test]
fn escape_ends_it() {
    let (window, played) = window_with(300);
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    point(&window, LogicalPosition::new(at.x, at.y + 80.));
    frames(&window, Duration::from_millis(200));
    window.window().dispatch_event(WindowEvent::KeyPressed { text: SharedString::from(Key::Escape) });
    window.window().dispatch_event(WindowEvent::KeyReleased { text: SharedString::from(Key::Escape) });
    assert!(!shown(&window) && !autoscroll::running(), "ended");
    let rest = window.get_list_y();
    frames(&window, Duration::from_millis(300));
    assert_eq!(window.get_list_y(), rest, "the list stays");

    row(&window, 9).mock_single_click(PointerEventButton::Left);
    assert_eq!(*played.borrow(), vec![9], "the next click plays");
}

/// Held down and moved, it scrolls while held, and let go it stops: no anchor stays behind.
#[test]
fn held_and_moved_it_scrolls_while_held() {
    let (window, played) = window_with(300);
    let at = centre(&row(&window, 4));
    point(&window, at);
    mock_elapsed_time(Duration::from_millis(16));
    press(&window, at, PointerEventButton::Middle);
    for step in 1..=10 {
        mock_elapsed_time(Duration::from_millis(16));
        point(&window, LogicalPosition::new(at.x, at.y + 12. * step as f32));
    }
    let before = window.get_list_y();
    frames(&window, Duration::from_millis(300));
    assert!(window.get_list_y() < before, "scrolls while held");
    let end = LogicalPosition::new(at.x, at.y + 120.);
    release(&window, end, PointerEventButton::Middle);
    assert!(!shown(&window) && !autoscroll::running(), "let go, it ends");
    let rest = window.get_list_y();
    frames(&window, Duration::from_millis(300));
    assert_eq!(window.get_list_y(), rest);
    assert!(played.borrow().is_empty());
}

/// The library's lines are drawn by Rust as its list scrolls (Wall::show_lines on `moved`): far
/// down by autoscroll, the rows there are drawn and in sight.
#[test]
fn the_librarys_lines_follow_it() {
    let (window, _) = window_with(2000);
    let row_height = row(&window, 4).size().height;
    let at = centre(&row(&window, 4));
    middle_click(&window, at);
    point(&window, LogicalPosition::new(at.x, at.y + 300.));
    frames(&window, Duration::from_millis(2000));
    middle_click(&window, LogicalPosition::new(at.x, at.y + 300.));
    assert!(!autoscroll::running());
    let scrolled = -window.get_list_y();
    assert!(scrolled > 5000., "far down: {scrolled}");
    // The rows in sight now are drawn: the songs there, far past the first ones.
    let height = row_height;
    let in_sight: Vec<usize> = ElementQuery::from_root(&window)
        .match_accessible_role(AccessibleRole::ListItem)
        .find_all()
        .into_iter()
        .filter(|found| {
            let y = found.absolute_position().y;
            y >= 0. && y + found.size().height <= 800.
        })
        .filter_map(|found| {
            let label = found.accessible_label()?;
            label.strip_prefix("Song ")?.split(',').next()?.parse().ok()
        })
        .collect();
    let least = (scrolled / height) as usize;
    assert!(
        !in_sight.is_empty() && in_sight.iter().all(|&i| i + 2 >= least),
        "rows in sight after {scrolled}: {in_sight:?}"
    );
}
