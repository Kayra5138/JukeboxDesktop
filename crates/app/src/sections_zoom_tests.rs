//! Every view pinched between its list and its walls, in a window of Slint's own that draws
//! nothing: the songs, the records, the artists and the folders, each at its own level kept under
//! the phone's key; whatever the level comes to, the entry in the middle of the wall before it is
//! in the middle after (the phone's ZoomStack keeps the one under the fingers; the wheel turns
//! about the middle).

use std::rc::Rc;

use i_slint_backend_testing::ElementQuery;
use slint::{ComponentHandle, LogicalPosition, Model};

use super::{Sections, View};
use crate::library::Track;
use crate::{AppWindow, Library, settings, songs};

const SONGS: usize = 720;

/// A library of [SONGS] made-up songs, three to an artist and six to a record and a folder, each
/// named by its number so that its place in its view's order by name is that number.
pub(crate) fn made_up() -> (Vec<Track>, String) {
    let tracks = (0..SONGS)
        .map(|i| Track {
            id: format!("t{i}"),
            filename: format!("{i:04}.mp3"),
            folder: format!("Music/Jukebox/Folder {:03}/", i / 6),
            title: format!("Song {i:04}"),
            artist: Some(format!("Artist {:03}", i / 3)),
            album: Some(format!("Album {:03}", i / 6)),
            track: Some((i % 6 + 1) as u32),
            duration_sec: 180.,
            ..Track::default()
        })
        .collect();
    (tracks, "Music/Jukebox".into())
}

/// The Library tab on [view], in a window 1200 by 800 with a database of its own in [folder],
/// the records as their list and walls ([racked] false) or their rack.
pub(crate) fn library(folder: &tempfile::TempDir, view: View, racked: bool) -> (AppWindow, Rc<Sections>) {
    // Slint's testing platform once a thread: a test may show several libraries.
    thread_local!(static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if !READY.with(|ready| ready.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
    settings::keep_in(&folder.path().join("jukebox.db"));
    settings::write("library:view", view.word());
    settings::write(crate::flow::RACK_SETTING, if racked { "true" } else { "false" });
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    let (tracks, root) = made_up();
    super::show(&window, songs::made_up(tracks, &root));
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    let sections = super::SECTIONS.with(|kept| kept.borrow().clone()).expect("the sections shown");
    (window, sections)
}

/// What each view's entries are named by, which their labels begin with.
fn named(view: View) -> &'static str {
    match view {
        View::Tracks => "Song ",
        View::Albums => "Album ",
        View::Artists => "Artist ",
        _ => "Folder ",
    }
}

/// The entries of the view drawn, by their number, and where each is.
fn drawn(window: &AppWindow, view: View) -> Vec<(usize, LogicalPosition)> {
    ElementQuery::from_root(window)
        .find_all()
        .into_iter()
        .filter_map(|element| {
            let label = element.accessible_label()?;
            let number = label.strip_prefix(named(view))?.split(',').next()?.trim().parse().ok()?;
            Some((number, element.absolute_position()))
        })
        .collect()
}

/// How many entries the view has.
fn count(view: View) -> usize {
    match view {
        View::Tracks => SONGS,
        View::Artists => SONGS / 3,
        _ => SONGS / 6,
    }
}

/// The line drawn across the middle of the wall, found from what is drawn as a press finds it
/// (the line whose top is the last at or above the middle): its first entry and its last.
fn line_in_the_middle(window: &AppWindow, sections: &Sections, view: View) -> (usize, usize) {
    let (_, height, _) = sections.wall_size.get();
    let middle = origin(window, sections, view).y + height / 2.;
    let drawn = drawn(window, view);
    let line = drawn.iter().map(|(_, at)| at.y).filter(|&y| y <= middle).fold(f32::MIN, f32::max);
    assert!(line > f32::MIN, "a line at or above the middle at level {}", sections.zoom());
    let first = drawn.iter().filter(|(_, at)| at.y == line).map(|(number, _)| *number).min().unwrap();
    let across = if sections.zoom() <= 0 { 1 } else { sections.measure().columns };
    (first, (first + across - 1).min(count(view) - 1))
}

/// The entry across the middle: in the middle line, the cover the middle is across (wallCellAt;
/// the list has one to a line).
fn in_the_middle(window: &AppWindow, sections: &Sections, view: View) -> usize {
    let (width, _, _) = sections.wall_size.get();
    let column = if sections.zoom() <= 0 { 0 } else { crate::wall::wall_cell_at(&sections.measure(), width / 2.) };
    line_in_the_middle(window, sections, view).0 + column
}

/// Whether [entry] is on the line across the middle; or, where the wall could be scrolled no
/// further up (bring stops at the top, as the phone's list does), above it.
fn on_the_middle_line(window: &AppWindow, sections: &Sections, view: View, entry: usize) -> bool {
    let (first, last) = line_in_the_middle(window, sections, view);
    let at_top = window.global::<Library>().get_wall_y() >= 0.;
    (first..=last).contains(&entry) || (at_top && entry <= last)
}

/// Where the wall's own top left corner is in the window: found from its first entry, with the
/// wall at its top (the first song under its heading).
fn origin(window: &AppWindow, sections: &Sections, view: View) -> LogicalPosition {
    let library = window.global::<Library>();
    let kept = library.get_wall_y();
    library.set_wall_y(0.);
    sections.wall_moved();
    // Not a cover of that name on a shelf over the songs, above where they begin.
    let top = library.get_wall_top();
    let first = drawn(window, view).into_iter().find(|(number, at)| *number == 0 && at.y >= top - 1.).expect("the first entry drawn");
    library.set_wall_y(kept);
    sections.wall_moved();
    let pad = if sections.zoom() <= 0 { 0. } else { crate::wall::WALL_PAD };
    let head = if view == View::Tracks && sections.zoom() > 0 { sections.measure().head_height } else { 0. };
    LogicalPosition::new(first.1.x - pad, first.1.y - head - library.get_wall_top())
}

/// Ctrl and the wheel in every view, a notch at a time both ways: the level steps, is kept under
/// the view's own key, and the entry across the middle before is on the line across it after;
/// each view keeps its own level when another is shown.
#[test]
fn the_wheel_steps_every_view_and_keeps_the_middle() {
    for view in [View::Tracks, View::Albums, View::Artists, View::Folders] {
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = library(&folder, view, false);
        assert_eq!(sections.view.get(), view);
        let library = window.global::<Library>();
        library.set_wall_y(-1500.);
        sections.wall_moved();
        let mut stepped = 0;
        for notches in [-1., -1., -1., 2., -0.5, -0.5, 1., -3., 4.] {
            let level = sections.zoom();
            let was = in_the_middle(&window, &sections, view);
            sections.wheel_turned(notches);
            if sections.zoom() == level {
                continue;
            }
            stepped += 1;
            assert!(
                on_the_middle_line(&window, &sections, view, was),
                "{view:?}: {was} from level {level} to {}: {:?}",
                sections.zoom(),
                line_in_the_middle(&window, &sections, view)
            );
            let key = super::zoom_setting(view).unwrap();
            assert_eq!(settings::read(&key).as_deref(), Some(sections.zoom().to_string().as_str()), "{view:?} keeps its level under {key}");
        }
        assert!(stepped >= 6, "{view:?} stepped {stepped} times");
        assert_eq!(sections.zoom(), 0, "{view:?}: back at the list");
        sections.wheel_turned(-2.);
        assert_eq!(sections.zoom(), 2);
        let other = if view == View::Tracks { View::Artists } else { View::Tracks };
        library.invoke_choose_view(other.index() as i32);
        assert_eq!(sections.zoom(), 0, "{view:?}: {other:?} at its own level");
        library.invoke_choose_view(view.index() as i32);
        assert_eq!(sections.zoom(), 2, "{view:?} kept its level");
    }
}

/// A pinch steps a level as the fingers go and keeps the entry under them when it began at their
/// height, however many steps it takes.
#[test]
fn a_pinch_steps_and_keeps_what_is_under_the_fingers() {
    let folder = tempfile::tempdir().unwrap();
    let (window, sections) = library(&folder, View::Albums, false);
    let library = window.global::<Library>();
    sections.wheel_turned(-1.);
    library.set_wall_y(-1200.);
    sections.wall_moved();
    let before = in_the_middle(&window, &sections, View::Albums);
    let (width, height, _) = sections.wall_size.get();
    library.invoke_pinch_started(width / 2., height / 2.);
    library.invoke_pinched(0.95, width / 2., height / 2.);
    assert_eq!(sections.zoom(), 1, "short of a step");
    for (scale, level) in [(0.85, 2), (0.85 / 1.3, 3), (0.85 / 1.3 / 1.3, 4), (0.85 / 1.3, 3), (0.85, 2), (0.85 * 1.3, 1), (0.85 * 1.3 * 1.3, 0)] {
        library.invoke_pinched(scale, width / 2., height / 2.);
        assert_eq!(sections.zoom(), level, "at {scale}");
        assert!(
            on_the_middle_line(&window, &sections, View::Albums, before),
            "{before} at level {level}: {:?}",
            line_in_the_middle(&window, &sections, View::Albums)
        );
    }
}

/// The songs' wall stands under the headings of their order (sectionOf): by name, the letter
/// each title is filed under; the other views' walls have none.
#[test]
fn the_songs_wall_stands_under_the_headings_of_their_order() {
    let folder = tempfile::tempdir().unwrap();
    let (window, sections) = library(&folder, View::Tracks, false);
    sections.wheel_turned(-1.);
    let lines = window.global::<Library>().get_wall();
    assert_eq!(lines.row_data(0).unwrap().head, "S", "every song's title begins with S");
    assert_eq!(lines.row_data(1).unwrap().first, 0);
    window.global::<Library>().invoke_choose_view(2);
    sections.wheel_turned(-1.);
    let lines = window.global::<Library>().get_wall();
    assert_eq!(lines.row_data(0).unwrap().head, "", "the artists stand under none");
}

/// Ctrl and the wheel the other way from the list, in every view: the list made larger a step at
/// a time as far as its largest, its rows as tall as the step makes them, the entry across the
/// middle kept on the line across it, each step kept under the view's own key as a level under
/// nought (which the phone reads as its list); and back down through the list to the walls.
#[test]
fn the_wheel_makes_the_list_larger_and_keeps_the_middle() {
    for view in [View::Tracks, View::Albums, View::Artists, View::Folders] {
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = library(&folder, view, false);
        let library = window.global::<Library>();
        library.set_wall_y(-1500.);
        sections.wall_moved();
        let key = super::zoom_setting(view).unwrap();
        for (notches, level) in [(1., -1), (1., -2), (1., -3), (1., -3), (-1., -2), (-2., 0), (-1., 1), (3., -2)] {
            let was = in_the_middle(&window, &sections, view);
            let from = sections.zoom();
            sections.wheel_turned(notches);
            assert_eq!(sections.zoom(), level, "{view:?} from {from} by {notches}");
            assert!(
                on_the_middle_line(&window, &sections, view, was),
                "{view:?}: {was} from level {from} to {level}: {:?}",
                line_in_the_middle(&window, &sections, view)
            );
            if level != from {
                assert_eq!(settings::read(&key).as_deref(), Some(level.to_string().as_str()), "{view:?} keeps {level} under {key}");
            }
            // The records' list is each record with its songs beside it, a block as tall as its
            // songs: its rows are not one height.
            assert_eq!(library.get_grouped(), view == View::Albums && level <= 0, "{view:?} at {level}");
            if level <= 0 && !library.get_grouped() {
                let row = 68. * crate::wall::grown_at(level);
                assert_eq!(library.get_list_row(), row, "{view:?} at {level}");
                // Each row by its press, the leftmost thing named by its entry (its title is
                // named by it too).
                let mut drawn = drawn(&window, view);
                let left = drawn.iter().map(|(_, at)| at.x).fold(f32::MAX, f32::min);
                drawn.retain(|(_, at)| at.x == left);
                drawn.sort_by_key(|(number, _)| *number);
                assert!(drawn.len() > 3, "{view:?} at {level}: rows drawn");
                for pair in drawn.windows(2).filter(|pair| pair[1].0 == pair[0].0 + 1) {
                    assert!((pair[1].1.y - pair[0].1.y - row).abs() < 0.01, "{view:?} at {level}: {pair:?}");
                }
            }
        }
        assert_eq!(crate::wall::as_zoom(settings::read(&key).as_deref()), -2, "read back as it was kept");
    }
}

/// A pinch spread past the list makes the list larger, as the wheel does, and keeps the entry
/// under the fingers.
#[test]
fn a_pinch_spread_past_the_list_makes_it_larger() {
    let folder = tempfile::tempdir().unwrap();
    let (window, sections) = library(&folder, View::Albums, false);
    let library = window.global::<Library>();
    library.set_wall_y(-900.);
    sections.wall_moved();
    let before = in_the_middle(&window, &sections, View::Albums);
    let (width, height, _) = sections.wall_size.get();
    library.invoke_pinch_started(width / 2., height / 2.);
    for (scale, level) in [(1.05, 0), (1.15, -1), (1.15 * 1.3, -2), (1.15 * 1.3 * 1.3, -3), (1.15 * 1.3 * 1.3 * 1.3, -3), (1.15 * 1.3, -2)] {
        library.invoke_pinched(scale, width / 2., height / 2.);
        assert_eq!(sections.zoom(), level, "at {scale}");
        assert!(on_the_middle_line(&window, &sections, View::Albums, before), "{before} at level {level}");
    }
}

/// At every level, the list's larger steps among them, on a screen of one pixel to the unit and
/// of two, the covers are made from at least as many pixels as they are drawn at (the wall
/// of three drew the 128-pixel small cover, soft): the walls of three to eight and the larger
/// lists sharp, the covers of the lines in sight asked for; those of lines left let go of.
#[test]
fn every_level_draws_its_covers_from_enough_pixels() {
    use crate::wall::{FIRST_LEVEL, LAST_LEVEL};
    let folder = tempfile::tempdir().unwrap();
    let (window, sections) = library(&folder, View::Albums, false);
    let library = window.global::<Library>();
    for scale in [1., 2.] {
        window.window().dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: scale });
        let (width, height, below) = sections.wall_size.get();
        library.invoke_wall_sized(width, height, below);
        for level in FIRST_LEVEL..=LAST_LEVEL {
            sections.zoom_keeping(level, 30, height / 2.);
            let wall = sections.wall().unwrap();
            let drawn = if level <= 0 { library.get_list_cover() } else { sections.measure().cell };
            let side = wall.side.get();
            assert!(side as f32 >= drawn * scale, "level {level} at {scale}: {side} pixels for a cover {drawn} across");
            let (wanted, _) = wall.sharp_now();
            if side > crate::covers::SMALL {
                // The covers in sight, each the first song of its record (the made-up songs have
                // no covers of their own).
                let offset = -library.get_wall_y();
                let laid = wall.laid.borrow().clone();
                let (first, end) = laid.rows_between(offset, offset + height);
                for line in first..end {
                    let (from, count) = laid.span(line);
                    for at in from..from + count {
                        let id = format!("t{}", at * 6);
                        assert!(wanted.contains(&id), "level {level} at {scale}: {id} in sight, not wanted sharp");
                    }
                }
                assert!(wanted.len() * (side as usize).pow(2) * 3 <= 28 << 20, "level {level}: within the budget");
            } else {
                assert!(wanted.is_empty(), "level {level} at {scale}: nothing sharp at {side}");
            }
        }
    }
    // The covers come are drawn, and let go of as the wall leaves them.
    let height = sections.wall_size.get().1;
    sections.zoom_keeping(1, 30, height / 2.);
    let wall = sections.wall().unwrap();
    let side = wall.side.get();
    let (wanted, _) = wall.sharp_now();
    for id in &wanted {
        let pixels = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(side, side);
        wall.sharp_came(id.clone(), side, slint::Image::from_rgb8(pixels));
    }
    // Every line in sight drawn from them.
    let (offset, lines) = (-library.get_wall_y(), library.get_wall());
    let seen: Vec<_> = (0..lines.row_count()).filter_map(|row| lines.row_data(row)).filter(|line| line.top + 1. >= offset && line.top < offset + height).collect();
    assert!(!seen.is_empty(), "lines in sight");
    for line in seen {
        let covers: Vec<u32> = (0..line.cells.row_count()).map(|at| line.cells.row_data(at).unwrap().cover.size().width).collect();
        assert!(covers.iter().all(|&width| width == side), "the sharp covers drawn: {covers:?}");
    }
    library.set_wall_y(-library.get_wall_height() + height);
    sections.wall_moved();
    let (wanted_now, made) = wall.sharp_now();
    assert!(made.iter().all(|id| wanted_now.contains(id)), "only the wanted kept");
    assert!(made.len() < wanted.len(), "those of the lines left let go of: {} of {}", made.len(), wanted.len());
    // Another tab shown: all let go of, none asked for; back, asked for again.
    window.set_tab(2);
    sections.wall_moved();
    assert_eq!(wall.sharp_now(), (Vec::new(), Vec::new()), "nothing sharp out of sight");
    window.set_tab(0);
    sections.wall_moved();
    assert!(!wall.sharp_now().0.is_empty(), "asked again in sight");
}

/// A search typed far down a list shows what it found from its start: the place was kept, past
/// the end of what was found, and nothing showed.
#[test]
fn a_search_shows_what_it_found_from_its_start() {
    for view in [View::Tracks, View::Albums, View::Artists, View::Folders] {
        let folder = tempfile::tempdir().unwrap();
        let (window, sections) = library(&folder, view, false);
        let library = window.global::<Library>();
        library.set_wall_y(-3000.);
        sections.wall_moved();
        let field = ElementQuery::from_root(&window)
            .match_accessible_role(i_slint_backend_testing::AccessibleRole::TextInput)
            .find_all()
            .into_iter()
            .next()
            .expect("the library's search field");
        field.set_accessible_value("7");
        assert_eq!(library.get_wall_y(), 0., "{view:?}: what was found, from its start");
    }
}

/// With shelves over the songs (their look, the phone's ZoomPage): the songs' rows and walls begin
/// under them, and a step of level keeps the page where it is while any of them is in sight; once
/// they are out of sight the entry in the middle is kept in the middle, but the page is never
/// brought back up to them.
#[test]
fn under_the_shelves_a_step_keeps_the_page_as_the_phones() {
    let folder = tempfile::tempdir().unwrap();
    let (window, sections) = library(&folder, View::Tracks, false);
    let library = window.global::<Library>();
    let bare = library.get_wall_top();
    sections.step_look();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert_eq!(settings::read(crate::shelves::LOOK_SETTING).as_deref(), Some("shelves"), "kept under the phone's key, in its word");
    let head = library.get_wall_head();
    assert!(head > 300., "the shelves stand over the songs: {head}");
    assert_eq!(library.get_wall_top(), bare + head);
    library.set_wall_y(0.);
    sections.wall_moved();
    // Its row, as wide as the window (a cover on a shelf of the same name is a shelf's cover wide).
    let first = ElementQuery::from_root(&window)
        .find_all()
        .into_iter()
        .find(|element| element.accessible_label().is_some_and(|label| label.starts_with("Song 0000,")) && element.size().width > 400.)
        .expect("the first song drawn");
    assert!(first.absolute_position().y >= head, "the first song under the shelves: {} under {head}", first.absolute_position().y);

    for offset in [0., 200., head - 1.] {
        library.set_wall_y(-offset);
        sections.wall_moved();
        sections.wheel_turned(-1.);
        assert_eq!(sections.zoom(), 1);
        assert_eq!(-library.get_wall_y(), offset, "the shelves in sight: the page stays");
        sections.wheel_turned(1.);
        assert_eq!(sections.zoom(), 0);
        assert_eq!(-library.get_wall_y(), offset);
    }

    library.set_wall_y(-(head + 3000.));
    sections.wall_moved();
    for notches in [-1., -1., 1., -3.] {
        let level = sections.zoom();
        let was = in_the_middle(&window, &sections, View::Tracks);
        sections.wheel_turned(notches);
        assert!(on_the_middle_line(&window, &sections, View::Tracks, was), "{was} from level {level} to {}", sections.zoom());
        assert!(-library.get_wall_y() >= head, "never back up to the shelves");
    }
    // Just past them, a step to a wall that would bring the middle's song above them stops where
    // they end.
    library.set_wall_y(-(head + 5.));
    sections.wall_moved();
    sections.wheel_turned(-1.);
    assert!(-library.get_wall_y() >= head, "{} under {head}", -library.get_wall_y());

    // Another view has no shelves over it, and the songs theirs again.
    library.invoke_choose_view(View::Albums.index() as i32);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert_eq!(library.get_wall_head(), 0.);
    library.invoke_choose_view(View::Tracks.index() as i32);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(16));
    assert_eq!(library.get_wall_head(), head);
}

/// Albums opened first: each record laid out with its songs from the start, not its list first
/// (right only after going to another look and back); and as the page grows too
/// narrow for it and wide again.
#[test]
fn the_records_are_laid_with_their_songs_from_the_start() {
    let folder = tempfile::tempdir().unwrap();
    let (window, _sections) = library(&folder, View::Albums, false);
    let library = window.global::<Library>();
    let tall = || library.get_wall().row_data(0).map(|line| line.tall).unwrap_or_default();
    assert!(library.get_grouped());
    assert!(tall() > 68., "a record with its songs: {}", tall());
    library.set_table_fits(false);
    assert!(!library.get_grouped());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    assert_eq!(tall(), 0., "its list where it is narrow");
    library.set_table_fits(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    assert!(tall() > 68., "with its songs again");
}
