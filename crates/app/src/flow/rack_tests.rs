//! The rack in a window of Slint's own that draws nothing, over the made-up library of the walls'
//! tests (a hundred and twenty records, named by their number): a click on a sleeve beside the one
//! in front brings it to the front, and a click on the one in front opens its record; a glide
//! comes to rest frame by frame; a drag let go throws it on; Ctrl and the wheel see it from
//! further off, more records either side.

use i_slint_backend_testing::{AccessibleRole, ElementQuery};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};

use super::{back_home, seen_from, sleeve_middle, where_now};
use crate::sections::View;
use crate::sections::zoom_tests::library;
use crate::{AppWindow, Flow, Library, Motion};

/// Where the rack's box is in the window.
fn origin(window: &AppWindow) -> LogicalPosition {
    let name = window.global::<Flow>().get_name();
    let found = ElementQuery::from_root(window).match_accessible_role(AccessibleRole::List).match_accessible_label(name.as_str()).find_all();
    found.first().expect("the rack's box").absolute_position()
}

/// A click of the pointer at [x], [y] of the rack's box.
fn click(window: &AppWindow, x: f32, y: f32) {
    let at = origin(window);
    let position = LogicalPosition::new(at.x + x, at.y + y);
    window.window().dispatch_event(WindowEvent::PointerMoved { position });
    window.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    window.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
}

#[test]
fn a_click_on_a_side_cover_brings_it_to_the_front_and_on_the_front_opens_it() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    // A step nearer than it opens: the rack on the whole page, grown to it
    // (`the_rack_and_its_record_share_the_page`).
    seen_from(9.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    window.global::<Motion>().set_still(true);
    let flow = window.global::<Flow>();
    // The page 1200 points across and the whole height but its bar, nothing along its foot since the
    // player went down the right (three columns); the rack runs on under the columns either side,
    // as far as the wider of them, and goes round: the last records to the left of
    // the first.
    assert_eq!(flow.get_sleeves().row_count(), 44, "the front and those either side, out under the columns, the empty places left of the first drawing none");
    assert_eq!(where_now(), (0, 0.));
    for (aim, front) in [(1, 1), (2, 2), (1, 1), (0, 0), (1, 1)] {
        let (x, y) = sleeve_middle(aim).unwrap();
        click(&window, x, y);
        assert_eq!(where_now(), (front, front as f32), "{aim}");
        assert_eq!(flow.get_name(), format!("Album {front:03}"));
    }
    assert!(!window.global::<Library>().get_opened().open);
    let (x, y) = sleeve_middle(1).unwrap();
    click(&window, x, y);
    let opened = window.global::<Library>().get_opened();
    assert!(opened.open, "the one in front opens");
    assert_eq!(opened.title, "Album 001");
}

/// It opens seen from as near as it goes in the top of the page, going round out to
/// the window's edges either side.
#[test]
fn the_rack_opens_as_near_as_it_goes() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    let flow = window.global::<Flow>();
    assert_eq!(flow.get_distance(), 1.);
    assert!(!flow.get_full());
    let (half, _) = sleeve_middle(0).unwrap();
    let sleeves: Vec<_> = flow.get_sleeves().iter().collect();
    let reach = |side: f32| sleeves.iter().map(|sleeve| side * sleeve.across + flow.get_card() * sleeve.scale / 2.).fold(f32::MIN, f32::max);
    assert!(reach(-1.) >= half && reach(1.) >= half, "to both edges: {} and {} of {half}", reach(-1.), reach(1.));
}

/// Going round: to the left of the first record empty places, and the last record past them,
/// brought to the front by a click; a step from it goes over the empty place to the first; Home
/// goes back to the first, End to the last, each in the lap the rack is in.
#[test]
fn the_rack_goes_round() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    window.global::<Motion>().set_still(true);
    let flow = window.global::<Flow>();
    let (x, y) = sleeve_middle(-4).unwrap();
    click(&window, x, y);
    assert_eq!(where_now(), (119, -4.), "the last record, empty places left of the first");
    assert_eq!(flow.get_name(), "Album 119");
    flow.invoke_step(1);
    assert_eq!(where_now(), (0, 0.), "over the empty places to the first");
    flow.invoke_step(-1);
    assert_eq!(where_now(), (119, -4.), "and back over it");
    flow.invoke_to_end(true);
    assert_eq!(where_now().0, 119);
    flow.invoke_to_end(false);
    assert_eq!(where_now().0, 0);
}

#[test]
fn ctrl_and_the_wheel_see_it_from_further_off() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    // A step nearer than it opens: the rack on the whole page, grown to it
    // (`the_rack_and_its_record_share_the_page`).
    seen_from(9.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    // A window 900 across, the columns as narrow as they go: the rack runs on under them as far as
    // the wider of them, short of the whole fan.
    window.global::<crate::Columns>().set_nav_width(72.);
    window.global::<crate::Columns>().set_player_width(280.);
    window.window().set_size(slint::LogicalSize::new(900., 800.));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    let flow = window.global::<Flow>();
    window.global::<Motion>().set_still(true);
    // Back to the top of the page, as near as it goes there.
    seen_from(-1.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    flow.invoke_to_end(true);
    flow.invoke_step(-60);
    let near = flow.get_sleeves().row_count();
    assert!(near > 0, "either side of the front as far as the box: {near}");
    seen_from(-3.);
    assert!(flow.get_distance() < 0.85);
    let far = flow.get_sleeves().row_count();
    assert!(far > near, "more either side from further off, out to the edges: {far}");
    seen_from(-6.);
    assert!(flow.get_sleeves().row_count() > near, "more still from furthest off, out to the edges");
    seen_from(9.);
    assert_eq!(flow.get_distance(), 1.);
    assert_eq!(flow.get_sleeves().row_count(), near, "near again");
}

/// What a frame of the rack costs on the window's thread, wide and near: the sleeves placed and
/// handed to the window, and the window's own layout of their strips worked out (rendering
/// itself is the graphics card's). Measured, not held to a number: `--ignored --nocapture`.
#[test]
#[ignore = "measures, in a release build: cargo test --release -- --ignored --nocapture"]
fn frame_cost() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    // A step nearer than it opens: the rack on the whole page, grown to it
    // (`the_rack_and_its_record_share_the_page`).
    seen_from(9.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    window.global::<Motion>().set_still(false);
    let flow = window.global::<Flow>();
    for (wide, notches) in [(false, 0.), (true, -6.)] {
        seen_from(notches);
        flow.invoke_step(40);
        let started = std::time::Instant::now();
        let mut frames = 0;
        let mut ms = 0.;
        while flow.get_going() && frames < 2000 {
            flow.invoke_ticked(ms);
            // The strips' places asked as the renderer asks them.
            let _ = ElementQuery::from_root(&window).match_accessible_role(AccessibleRole::Button).find_all().len();
            ms += 1000. / 165.;
            frames += 1;
        }
        let each = started.elapsed().as_secs_f64() * 1000. / frames.max(1) as f64;
        println!("rack frame, {}: {frames} frames, {each:.3} ms each, {} sleeves", if wide { "wide" } else { "near" }, flow.get_sleeves().row_count());
    }
}

/// A search typed brings the first record it found to the front, not the one that was there;
/// taken away again, the record in front stays.
#[test]
fn a_search_brings_the_first_found_to_the_front() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    // A step nearer than it opens: the rack on the whole page, grown to it
    // (`the_rack_and_its_record_share_the_page`).
    seen_from(9.);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    window.global::<Motion>().set_still(true);
    let flow = window.global::<Flow>();
    for aim in [1, 2, 3] {
        let (x, y) = sleeve_middle(aim).unwrap();
        click(&window, x, y);
    }
    assert_eq!(flow.get_name(), "Album 003");
    let field = ElementQuery::from_root(&window).match_accessible_role(AccessibleRole::TextInput).find_all().into_iter().next().expect("the search field");
    field.set_accessible_value("Album 00");
    assert_eq!(where_now(), (0, 0.));
    assert_eq!(flow.get_name(), "Album 000", "the first found, though Album 003 was found too");
    let (x, y) = sleeve_middle(1).unwrap();
    click(&window, x, y);
    assert_eq!(flow.get_name(), "Album 001");
    field.set_accessible_value("");
    assert_eq!(flow.get_name(), "Album 001", "the search taken away, the record in front stays");
}

/// The rack takes the top three fifths and the record in front is told under it a moment after it
/// comes to rest; a step nearer than its nearest it takes the whole page, a step further back the
/// top again as it was, not further off.
#[test]
fn the_rack_and_its_record_share_the_page() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    window.global::<Motion>().set_still(true);
    let flow = window.global::<Flow>();
    let told = window.global::<crate::RackAlbum>();
    assert!(!flow.get_full(), "the top of the page");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
    assert_eq!(told.get_name(), "Album 000", "the record in front told under it");
    assert!(told.get_songs().row_count() > 0);
    flow.invoke_step(1);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
    assert_eq!(told.get_name(), "Album 001", "the next, once at rest on it");
    seen_from(1.);
    assert!(flow.get_full(), "a step nearer: the whole page");
    seen_from(-1.);
    assert!(!flow.get_full(), "a step back: the top of the page");
    assert_eq!(flow.get_distance(), 1., "as near as it was");
    seen_from(-2.);
    assert!(flow.get_distance() < 1. && !flow.get_full(), "further off in the top of the page");
}

/// The Library's tab pressed again over the rack (back_home, the phone's nearer and toStart):
/// the whole page made the rack again; seen from further off, as near as it opens; then back to
/// the first record; and there, nothing left to do.
#[test]
fn the_tab_again_brings_the_rack_home() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, true);
    window.global::<Motion>().set_still(true);
    let flow = window.global::<Flow>();
    seen_from(9.);
    assert!(flow.get_full());
    assert!(back_home());
    assert!(!flow.get_full(), "the whole page the rack again");
    seen_from(-3.);
    assert!(back_home());
    assert_eq!(flow.get_distance(), 1., "as near as it opens");
    flow.invoke_step(5);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    assert!(back_home());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    assert_eq!(where_now().0, 0, "the first record in front");
    assert!(!back_home(), "nothing left to do");
}
