//! The Tracks view's shelves in a window of Slint's own that draws nothing, over a made-up library
//! and a database of the test's own with listens in it: what stands on them and in what order; a
//! cover clicked plays its shelf from it and its other button opens its song's menu; the buttons by
//! a shelf's name play it, shuffle it and queue it; a shelf dragged or turned with Shift and the
//! wheel goes sideways, puts the rest of its covers up and plays nothing; a drag is the shelf's or
//! the page's by the way it began, never both, a fast fling reaches the shelf, and the plain wheel
//! scrolls what is under the pointer; the look is stepped by the
//! view button and kept in the phone's words, and the shelves are not there for a search or while
//! songs are chosen.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, Model};

use super::{DONE, LOOK_SETTING};
use crate::library::Track;
use crate::presses_tests::centre;
use crate::{AppWindow, Library, Selecting, Shelves, SongMenu, sections, settings, songs};

const ROOT: &str = "Music/Jukebox";
const SONGS: usize = 120;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// [SONGS] songs by a dozen artists, each come in a minute after the one before, named by their
/// number.
fn made_up() -> Vec<Track> {
    (0..SONGS)
        .map(|i| Track {
            id: format!("t{i}"),
            filename: format!("{i:04}.mp3"),
            folder: format!("{ROOT}/"),
            title: format!("Song {i:04}"),
            artist: Some(format!("Artist {:02}", i % 12)),
            added_at: 1_700_000_000_000 + i as i64 * 60_000,
            duration_sec: 200.,
            ..Track::default()
        })
        .collect()
}

/// The Library tab on Tracks in the look [look] (none: never chosen), in a window 1200 by 800
/// with a database of its own in [folder]: t0–t9 heard yesterday at this hour, t10–t29 last heard
/// a quarter of a year ago at another hour, t0–t39 tagged Folk.
fn window_in(folder: &tempfile::TempDir, look: Option<&str>) -> AppWindow {
    thread_local!(static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !READY.with(|ready| ready.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
    let database = folder.path().join("jukebox.db");
    settings::keep_in(&database);
    settings::write("library:view", "tracks");
    if let Some(look) = look {
        settings::write(LOOK_SETTING, look);
    }
    let shared = crate::db::open(&database).unwrap();
    let now = crate::library::now_ms();
    let heard = |id: usize, at: i64| {
        shared
            .execute(
                "INSERT INTO plays (track_id, title, artist, filename, started_at, seconds_played, completed) VALUES (?1, 'x', NULL, NULL, ?2, 200, 1)",
                rusqlite::params![format!("t{id}"), at],
            )
            .unwrap();
    };
    for id in 0..10 {
        heard(id, now - DAY);
    }
    for id in 10..30 {
        // At another hour of the day: not this hour's.
        heard(id, now - 90 * DAY - 6 * 60 * 60 * 1000);
    }
    for id in 0..40 {
        shared
            .execute("INSERT OR IGNORE INTO track_tags (track_id, tag, position, source) VALUES (?1, 'Folk', 0, 'user')", [format!("t{id}")])
            .unwrap();
    }
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    sections::show(&window, songs::made_up(made_up(), ROOT));
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    settle();
    window
}

/// A frame's time: what changed in the window laid out and told.
fn settle() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
}

/// The shelves shown: each one's key, name and the ids of its covers up.
fn shelves(window: &AppWindow) -> Vec<(String, String, Vec<String>)> {
    window
        .global::<Shelves>()
        .get_shelves()
        .iter()
        .map(|shelf| (shelf.key.to_string(), shelf.name.to_string(), shelf.covers.iter().map(|song| song.title.to_string()).collect()))
        .collect()
}

fn one(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// Whether [element] is a cover on a shelf: as wide as a shelf's cover is drawn now (Shelves.cover,
/// grown with the window; the songs' list has rows of the same names, as wide as the window).
fn is_cover(element: &ElementHandle) -> bool {
    let side = COVER.with(|cover| cover.get());
    // Its name and who it is by: the name written under it alone is a word of it.
    element.accessible_label().is_some_and(|label| label.starts_with("Song ") && label.contains(", ")) && (element.size().width - side).abs() < 0.5
}

thread_local! {
    /// The side of a shelf's cover in the window of the test now (`cover` reads it).
    static COVER: std::cell::Cell<f32> = const { std::cell::Cell::new(116.) };
}

/// The cover of [title] on shelf [shelf] (the same song can stand on several): the shelves' covers
/// each stand at their shelf's height.
fn cover(window: &AppWindow, shelf: usize, title: &str) -> ElementHandle {
    COVER.with(|cover| cover.set(window.global::<crate::Shelves>().get_cover()));
    let covers: Vec<ElementHandle> = ElementQuery::from_root(window).find_all().into_iter().filter(is_cover).collect();
    let mut heights: Vec<f32> = covers.iter().map(|cover| cover.absolute_position().y).collect();
    heights.sort_by(f32::total_cmp);
    heights.dedup();
    let label = format!("{title}, Artist {:02}", title["Song ".len()..].parse::<usize>().unwrap() % 12);
    let found: Vec<ElementHandle> =
        covers.into_iter().filter(|cover| cover.accessible_label().as_deref() == Some(label.as_str()) && cover.absolute_position().y == heights[shelf]).collect();
    assert_eq!(found.len(), 1, "one cover {label} on shelf {shelf}");
    found.into_iter().next().unwrap()
}

fn last_done() -> (&'static str, Vec<String>, usize) {
    DONE.with(|done| done.borrow().last().cloned().expect("something done"))
}

fn ids_of(titles: &[String]) -> Vec<String> {
    titles.iter().map(|title| format!("t{}", title["Song ".len()..].parse::<usize>().unwrap())).collect()
}

#[test]
fn the_shelves_stand_over_the_songs() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    assert!(window.global::<Shelves>().get_shown());
    let hour = crate::stats::clock::Calendar::here().fields(crate::library::now_ms()).hour;
    let shelves = shelves(&window);
    let named: Vec<(&str, &str)> = shelves.iter().map(|(key, name, _)| (key.as_str(), name.as_str())).collect();
    let around = format!("Around {hour:02}:00");
    assert_eq!(
        named,
        [
            ("new", "Recently added"),
            ("hour", around.as_str()),
            ("repeat", "On repeat this month"),
            ("while", "Not heard in a while"),
            ("never", "Never played"),
            ("genre:Folk", "Folk")
        ]
    );
    // What came in last first; the window's dozen seen across it and two more up.
    let (_, _, new) = &shelves[0];
    // The whole shelf, going round: its end stands to the left of its beginning.
    assert_eq!(new.len(), 20, "the whole shelf: {}", new.len());
    assert_eq!(new[..3], ["Song 0119", "Song 0118", "Song 0117"]);
    assert_eq!(window.global::<Shelves>().get_shelves().row_data(0).unwrap().held, "20 tracks · 1h 7m");
    // Heard at this hour and this month: t0–t9; a quarter of a year ago: t10–t29.
    let mut hour_ids = ids_of(&shelves[1].2);
    hour_ids.sort();
    let mut heard: Vec<String> = (0..10).map(|i| format!("t{i}")).collect();
    heard.sort();
    assert_eq!(hour_ids, heard);
    assert!(ids_of(&shelves[3].2).iter().all(|id| (10..30).contains(&id[1..].parse::<usize>().unwrap())));
    assert!(ids_of(&shelves[4].2).iter().all(|id| id[1..].parse::<usize>().unwrap() >= 30), "never played: none of those heard");
    assert_eq!(window.global::<Shelves>().get_all(), "All songs");

    // The songs' list begins under them.
    let library = window.global::<Library>();
    let head = library.get_wall_head();
    assert!(head > 1000., "six shelves: {head}");
    assert!(library.get_wall_top() > head, "the first line at {} under {head}", library.get_wall_top());
    // The look button says so, in the phone's words.
    assert_eq!(library.get_look(), "shelves");
    assert_eq!(library.get_look_said(), "View: Shelves");
}

#[test]
fn a_cover_plays_its_shelf_and_the_buttons_play_shuffle_and_queue_it() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    let shelf = window.global::<Shelves>().get_shelves().row_data(0).unwrap();
    let all: Vec<String> = (100..SONGS).rev().map(|i| format!("t{i}")).collect();
    assert_eq!(shelf.name, "Recently added");

    cover(&window, 0, "Song 0116").mock_single_click(PointerEventButton::Left);
    assert_eq!(last_done(), ("play", all.clone(), 3), "the shelf from the cover clicked");

    one(&window, "Play Recently added", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(last_done(), ("play", all.clone(), 0));
    one(&window, "Shuffle Recently added", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let (what, mut dealt, from) = last_done();
    assert_eq!((what, from), ("play", 0));
    assert_ne!(dealt, all, "shuffled");
    dealt.sort();
    let mut sorted = all.clone();
    sorted.sort();
    assert_eq!(dealt, sorted, "the shelf's songs, all of them");
    one(&window, "Add Recently added to the queue", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(last_done(), ("queue", all.clone(), 0));

    // The other button on a cover: its song's menu, from the shelf's own list.
    let asked: Rc<RefCell<Vec<(String, i32)>>> = Rc::default();
    window.global::<SongMenu>().on_ask({
        let asked = asked.clone();
        move |list, row, _, _| asked.borrow_mut().push((list.to_string(), row))
    });
    cover(&window, 0, "Song 0117").mock_single_click(PointerEventButton::Right);
    assert_eq!(*asked.borrow(), [("shelf:0".to_string(), 2)]);
    assert_eq!(sections::track_at("shelf:0", 2).map(|track| track.id), Some("t117".to_string()));
    assert_eq!(DONE.with(|done| done.borrow().len()), 4, "nothing played by it");
}

#[test]
fn a_shelf_goes_sideways_and_puts_up_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    let up = |window: &AppWindow| window.global::<Shelves>().get_shelves().row_data(0).unwrap().covers.row_count();
    // Up whole from the first, going round: what stands to the left of its first cover is its end.
    assert_eq!(up(&window), 20);
    // The sixth cover, which stays in sight dragged a few covers along.
    let sixth = shelves(&window)[0].2[5].clone();
    let first = cover(&window, 0, "Song 0119");
    let was = cover(&window, 0, &sixth).absolute_position();
    // Dragged with the mouse, at the pace of a hand moving it: it goes, nothing plays (flung
    // fast: `a_shelf_flung_fast_goes_and_carries_on`).
    crate::presses_tests::drag_paced(&window, centre(&first), (-400., 0.), Duration::ZERO, Duration::from_millis(30));
    settle();
    assert_eq!(up(&window), 20, "the rest of the shelf up");
    let now = cover(&window, 0, &sixth).absolute_position();
    assert!(now.x < was.x - 300., "dragged sideways: {} from {}", now.x, was.x);
    assert_eq!(now.y, was.y, "and not up or down");
    assert!(DONE.with(|done| done.borrow().is_empty()), "a drag plays nothing");

    // The next shelf with Shift and the wheel.
    let title = shelves(&window)[1].2[1].clone();
    let second = cover(&window, 1, &title);
    let was = second.absolute_position();
    window.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
    window.window().dispatch_event(WindowEvent::PointerMoved { position: centre(&second) });
    // macOS turns the wheel sideways itself, before the app hears of it.
    let (delta_x, delta_y) = if cfg!(target_os = "macos") { (-120., 0.) } else { (0., -120.) };
    window.window().dispatch_event(WindowEvent::PointerScrolled { position: centre(&second), delta_x, delta_y });
    window.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    settle();
    let now = cover(&window, 1, &title).absolute_position();
    assert!(now.x < was.x, "turned sideways: {} from {}", now.x, was.x);
    assert_eq!(now.y, was.y);
    assert_eq!(window.global::<Shelves>().get_shelves().row_data(1).unwrap().covers.row_count(), 10, "all ten of its songs");
}

#[test]
fn the_look_is_stepped_by_the_view_button_and_kept_in_the_phones_words() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, None);
    let library = window.global::<Library>();
    let shelves_shown = |window: &AppWindow| window.global::<Shelves>().get_shown();
    assert!(!shelves_shown(&window), "the list until shelves are chosen");
    assert_eq!(library.get_look(), "list");
    assert!(library.get_look_enabled(), "Tracks has another look");
    assert_eq!(library.get_wall_head(), 0.);

    library.invoke_step_look();
    settle();
    assert!(shelves_shown(&window));
    assert_eq!(settings::read(LOOK_SETTING).as_deref(), Some("shelves"));
    assert!(library.get_wall_head() > 0.);
    library.invoke_step_look();
    settle();
    assert!(!shelves_shown(&window));
    assert_eq!(settings::read(LOOK_SETTING).as_deref(), Some("list"));
    assert_eq!(library.get_wall_head(), 0.);
    // A word the phone does not write is the list, as the phone reads it.
    settings::write(LOOK_SETTING, "Shelves");
    drop(window);
    let window = window_in(&folder, None);
    assert!(!shelves_shown(&window));

    // Not over what a search found, nor while songs are chosen.
    let window = window_in(&folder, Some("shelves"));
    let library = window.global::<Library>();
    let head = library.get_wall_head();
    assert!(head > 0.);
    window.invoke_search("Song 01".into());
    settle();
    assert!(!shelves_shown(&window));
    assert_eq!(library.get_wall_head(), 0.);
    window.invoke_search("".into());
    settle();
    assert_eq!(library.get_wall_head(), head);
    window.global::<Selecting>().set_on(true);
    settle();
    assert_eq!(library.get_wall_head(), 0.);
    window.global::<Selecting>().set_on(false);
    settle();
    assert_eq!(library.get_wall_head(), head);
}


/// Where the first shelf is in the window: where its first cover is, or would be were it in sight
/// (counted back from two that are: those scrolled out of the shelf are not found), and how far
/// down. Found again each time: the shelf's covers are made again as the rest of it is put up.
fn shelf_at(window: &AppWindow) -> (f32, f32) {
    COVER.with(|cover| cover.set(window.global::<crate::Shelves>().get_cover()));
    let covers: Vec<ElementHandle> = ElementQuery::from_root(window).find_all().into_iter().filter(is_cover).collect();
    let top = covers.iter().map(|cover| cover.absolute_position().y).fold(f32::INFINITY, f32::min);
    let titles = shelves(window)[0].2.clone();
    let seen: Vec<(usize, f32)> = titles
        .iter()
        .enumerate()
        .filter_map(|(i, title)| {
            let label = format!("{title}, Artist {:02}", title["Song ".len()..].parse::<usize>().unwrap() % 12);
            covers
                .iter()
                .find(|cover| cover.accessible_label().as_deref() == Some(label.as_str()) && cover.absolute_position().y == top)
                .map(|cover| (i, cover.absolute_position().x))
        })
        .collect();
    assert!(seen.len() >= 2, "two of the first shelf's covers in sight: {seen:?}");
    let ((i, x), (j, y)) = (seen[0], seen[seen.len() - 1]);
    let pitch = (y - x) / (j - i) as f32;
    (x - i as f32 * pitch, top)
}

/// The middle of the first shelf's sixth cover, to take hold of: in sight as it and the page move
/// a little.
fn hold(window: &AppWindow) -> slint::LogicalPosition {
    let title = shelves(window)[0].2[5].clone();
    centre(&cover(window, 0, &title))
}

/// A drag begun along a shelf moves the shelf and not the page, however far up it wanders after;
/// one begun up or down moves the page and not the shelf, however far sideways
/// (both moved at once). Slint gave the drag to the page as soon as it had gone eight points up or
/// down.
#[test]
fn a_drag_is_the_shelfs_or_the_pages_by_the_way_it_began() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    let was = shelf_at(&window);
    // Along the shelf, wandering up a fifth as far.
    crate::presses_tests::drag_paced(&window, hold(&window), (-200., -40.), Duration::ZERO, Duration::from_millis(30));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(2));
    let now = shelf_at(&window);
    assert!(now.0 < was.0 - 150., "the shelf went along: {} from {}", now.0, was.0);
    assert_eq!(now.1, was.1, "the page stayed");

    // Held a while first, so that the shelf has the press as well: up, wandering sideways a third
    // as far.
    let was = shelf_at(&window);
    crate::presses_tests::drag_paced(&window, hold(&window), (60., -180.), Duration::from_millis(300), Duration::from_millis(30));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(2));
    let now = shelf_at(&window);
    assert!(now.1 < was.1 - 150., "the page went up: {} from {}", now.1, was.1);
    assert_eq!(now.0, was.0, "the shelf stayed");
    assert!(DONE.with(|done| done.borrow().is_empty()), "neither played anything");
}

/// A shelf flung faster than the page's tenth of a second lets a press through (here ten thousand
/// points a second, let go within 40 ms) follows the pointer and carries on when let go: the page
/// gives the press up to it as soon as the drag is seen to go sideways. Slint held the press back
/// the whole tenth, and the fling was over before the shelf heard of it.
#[test]
fn a_shelf_flung_fast_goes_and_carries_on() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    let was = shelf_at(&window);
    crate::presses_tests::drag_paced(&window, hold(&window), (-400., 0.), Duration::ZERO, Duration::from_millis(2));
    let let_go = shelf_at(&window);
    assert!((was.0 - let_go.0 - 400.).abs() <= 1., "it followed the pointer: {} from {}", let_go.0, was.0);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(300));
    let carried = shelf_at(&window);
    assert!(carried.0 < let_go.0 - 50., "and carried on: {} from {}", carried.0, let_go.0);
    assert_eq!(carried.1, was.1, "the page stayed");
    assert!(DONE.with(|done| done.borrow().is_empty()), "a fling plays nothing");
}

/// The plain wheel scrolls what is under the pointer: over a shelf the shelf, sideways; over
/// anything else the page; at the shelf's end the page as well. Shift and the wheel go sideways
/// wherever the pointer is, and the page, which does not, stays.
#[test]
fn the_wheel_scrolls_what_is_under_the_pointer() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, Some("shelves"));
    let wheel = |position, delta_y: f32| {
        window.window().dispatch_event(WindowEvent::PointerMoved { position });
        window.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0., delta_y });
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
    };
    // Over a shelf: the shelf, and not the page.
    let was = shelf_at(&window);
    wheel(hold(&window), -120.);
    let now = shelf_at(&window);
    assert!(now.0 < was.0 - 60., "the shelf went along: {} from {}", now.0, was.0);
    assert_eq!(now.1, was.1, "the page stayed");

    // Over a shelf's name: the page.
    let heading = one(&window, "Recently added", AccessibleRole::Text);
    let was = now;
    // A little, so that the shelf stays clear of the bar along the top.
    wheel(centre(&heading), -40.);
    let now = shelf_at(&window);
    assert!(now.1 < was.1 - 20., "the page went up: {} from {}", now.1, was.1);
    assert_eq!(now.0, was.0, "the shelf stayed");

    // Shift and the wheel over the name: sideways, which the page does not go.
    let heading = one(&window, "Recently added", AccessibleRole::Text);
    let was = now;
    window.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Shift.into() });
    wheel(centre(&heading), -120.);
    window.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Shift.into() });
    assert_eq!(shelf_at(&window), was, "nothing moved");

    // Going round, the shelf has no end: turned on and on over the same place, the shelf goes on
    // and the page stays.
    let over = hold(&window);
    for _ in 0..30 {
        let was = shelf_at(&window);
        wheel(over, -120.);
        assert_eq!(shelf_at(&window).1, was.1, "the page stayed while the shelf went");
    }
    assert!(DONE.with(|done| done.borrow().is_empty()), "the wheel plays nothing");
}
