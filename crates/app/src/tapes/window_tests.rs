//! The Tapes view, its settings and the marks in a window of Slint's own that draws nothing,
//! over the made-up library the phone's views were worked out over (data/library.json) and a
//! database of the test's own: the tray over the view shows one part at a time and keeps it; the
//! settings' jumps are kept under the phone's keys; a mark made from the player is kept with its
//! note, shown along the bar and on the tape's card, written again and taken away; the page of
//! every mark lists the tape over its marks.

use i_slint_backend_testing::{ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use crate::library::phone;
use crate::{AppWindow, Library, Prompting, Settings, Tape, TapeMarks, TapeSettings, db, sections, settings, songs};

use jukebox_logic::tapes::marks as kept;

/// The Library tab on the Tapes view, in a database kept in [folder]. The test's thread has
/// Slint's testing platform already (`init_no_event_loop`, once a thread).
fn window_in(folder: &tempfile::TempDir) -> AppWindow {
    settings::keep_in(&folder.path().join("jukebox.db"));
    settings::write("library:view", "tapes");
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    let root = phone::data()["root"].as_str().unwrap().to_string();
    let rows = songs::made_up(phone::tracks(), &root);
    sections::show(&window, rows.clone());
    crate::menu::attach(&window);
    super::pages::connect(&window);
    super::marks::attach(&window, rows);
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

fn found(window: &AppWindow, label: &str) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).find_all()
}

/// The Tapes view's rows as the window has them: a heading's words, a row's name.
fn entries(window: &AppWindow) -> Vec<String> {
    window
        .global::<Library>()
        .get_entries()
        .iter()
        .map(|entry| if entry.heading.is_empty() { entry.song.title.to_string() } else { format!("# {}", entry.heading) })
        .collect()
}

#[test]
fn the_tray_shows_one_part_and_keeps_it() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let chips: Vec<(String, String, bool)> =
        window.global::<Library>().get_tape_filters().iter().map(|chip| (chip.label.to_string(), chip.count.to_string(), chip.on)).collect();
    assert_eq!(
        chips,
        [("All".into(), "5".into(), true), ("Books".into(), "1".into(), false), ("Tapes".into(), "4".into(), false)]
    );
    assert_eq!(entries(&window).len(), 5, "all of them, together by listening");

    // Clicked, the books alone, and kept for the next time.
    let books = found(&window, "Books, 1");
    assert_eq!(books.len(), 1, "the chip, said with its count");
    books[0].mock_single_click(PointerEventButton::Left);
    assert_eq!(entries(&window), ["The Art of War"]);
    assert_eq!(settings::read("library:tapes:filter").as_deref(), Some("books"));
    let on: Vec<bool> = window.global::<Library>().get_tape_filters().iter().map(|chip| chip.on).collect();
    assert_eq!(on, [false, true, false]);
    drop(window);
    let window = window_in(&folder);
    assert_eq!(entries(&window), ["The Art of War"]);

    // All of them again.
    found(&window, "All, 5")[0].mock_single_click(PointerEventButton::Left);
    assert_eq!(entries(&window).len(), 5);
    assert_eq!(settings::read("library:tapes:filter").as_deref(), Some("all"));
}

#[test]
fn the_settings_keep_the_jumps_under_the_phones_keys() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let page = window.global::<TapeSettings>();
    assert_eq!((page.get_back(), page.get_forward()), (15, 30), "the phone's fifteen and thirty");
    assert!(page.get_smart_rewind(), "on until turned off");
    assert!(!page.get_voice_clarity(), "off until turned on");
    page.invoke_set_back(20);
    page.invoke_set_forward(500);
    assert_eq!(settings::read("tapes:back").as_deref(), Some("20"));
    assert_eq!(settings::read("tapes:forward").as_deref(), Some("120"), "no further than two minutes");
    assert_eq!((page.get_back(), page.get_forward()), (20, 120));
    page.invoke_set_smart_rewind(false);
    assert!(!page.get_smart_rewind());
    let kept = folder.path().join("tapes.json");
    assert!(!super::places::switch_at(&kept, "smartRewind", true), "kept where the player reads it");

    // The Tapes view's gear: Settings › Tapes.
    window.global::<Tape>().invoke_open_settings();
    assert_eq!(window.get_tab(), 3);
    assert_eq!(window.global::<Settings>().get_page().as_str(), "settings-tapes");
    assert!(!found(&window, "Smart rewind").is_empty(), "the page drawn");
}

#[test]
fn marks_are_kept_shown_and_taken_away() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let marks = window.global::<TapeMarks>();
    assert!(!marks.get_any(), "nothing marked: no button to the page");

    // Two marks in a tape of the library and one in a tape it no longer has, made as the player
    // makes them; the page lists the tape over its marks in the order they come in it.
    let (_, tapes) = phone::music_and_tapes();
    let tape = tapes.iter().find(|t| t.title == "Lone Chapter").unwrap().clone();
    let shared = db::open(&settings::database()).unwrap();
    kept::add(&shared, &tape.id, 125.4, Some("where it begins"), 10).unwrap();
    kept::add(&shared, &tape.id, 30., None, 20).unwrap();
    kept::add(&shared, "gone", 1., None, 30).unwrap();
    marks.invoke_show_all();
    assert!(marks.get_page() && marks.get_any());
    assert_eq!(window.get_tab(), 0);
    let shown = marks.get_tapes();
    assert_eq!(shown.row_count(), 1, "a tape not in the library left out");
    let first = shown.row_data(0).unwrap();
    assert_eq!(first.title.as_str(), "Lone Chapter");
    assert!(first.line.ends_with("2 marks"), "{}", first.line);
    let rows: Vec<(String, String, bool)> = first.marks.iter().map(|m| (m.at.to_string(), m.text.to_string(), m.empty)).collect();
    assert_eq!(rows, [("0:30".into(), "No note".into(), true), ("2:05".into(), "where it begins".into(), false)]);

    // Held, its note asked for again, kept trimmed; nothing is a note too, none.
    let first_mark = || ElementQuery::from_root(&window).match_accessible_label("0:30, No note").find_all();
    first_mark()[0].mock_single_click(PointerEventButton::Right);
    let prompt = window.global::<Prompting>();
    assert!(prompt.get_open() && prompt.get_optional());
    assert_eq!(prompt.get_heading().as_str(), "Mark at 0:30");
    assert!(prompt.invoke_submitted("  the start ".into()));
    // Taken, the card puts itself away (Floats), which the answer asked of the global does not.
    prompt.set_open(false);
    let rows: Vec<String> = marks.get_tapes().row_data(0).unwrap().marks.iter().map(|m| m.text.to_string()).collect();
    assert_eq!(rows, ["the start", "where it begins"]);

    // Its cross takes it away.
    let crosses = found(&window, "Remove the mark at 0:30");
    assert_eq!(crosses.len(), 1);
    crosses[0].mock_single_click(PointerEventButton::Left);
    assert_eq!(kept::of_track(&kept::all(&shared), &tape.id).len(), 1);
    assert_eq!(marks.get_tapes().row_data(0).unwrap().marks.row_count(), 1);

    // Escape leaves the page for the view.
    marks.set_page(false);
    assert!(!marks.get_page());
}
