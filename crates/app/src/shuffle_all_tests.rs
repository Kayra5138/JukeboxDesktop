//! The library's Shuffle all in a window of Slint's own that draws nothing, over a made-up library
//! of songs and a tape and a database of the test's own: clicked, it begins a queue of every song
//! but the tape and what is set aside, spread so that no artist comes up twice running; held or
//! asked with the other button, its menu offers what it can play and plays a list for once, and
//! changes what it plays for good; a list it was set to that is gone is everything again; what it
//! says is chosen under Settings; it stands over the bar of what is playing only where it means
//! what it says.

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use super::STARTED;
use crate::library::Track;
use crate::lists::shuffle_source::{LABEL_SETTING, SOURCE_SETTING};
use crate::next::shuffle::artist_key;
use crate::{AppWindow, Choosing, Library, PlainMenu, Prompting, Selecting, ShuffleAll, sections, settings, songs};

const ROOT: &str = "Music/Jukebox";

fn track(id: &str, folder: &str, artist: &str) -> Track {
    Track {
        genre: None,
        id: id.into(),
        path: Default::default(),
        filename: format!("{id}.mp3"),
        folder: format!("{ROOT}/{folder}"),
        title: format!("Song {id}"),
        artist: Some(artist.into()),
        album: None,
        album_artist: None,
        track: None,
        duration_sec: 180.,
        size: 0,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    }
}

/// Eight songs by four artists, three of them by one, and a tape; s8 set aside.
fn library() -> Vec<Track> {
    vec![
        track("s1", "", "Nirvana"),
        track("s2", "", "Nirvana"),
        track("s3", "Pop/", "Tarkan"),
        track("s4", "Pop/", "Tarkan"),
        track("s5", "", "Nirvana"),
        track("t1", "Tapes/Book/", "Reader"),
        track("s6", "", "AURORA"),
        track("s7", "", "Sezen Aksu"),
        track("s8", "Old/", "Nobody"),
    ]
}

/// The Library tab over [library], in a database kept in [folder]. The test's thread has Slint's
/// testing platform already (`init_no_event_loop`, once a thread).
fn window_in(folder: &tempfile::TempDir) -> AppWindow {
    let database = folder.path().join("jukebox.db");
    settings::keep_in(&database);
    let shared = crate::db::open(&database).unwrap();
    crate::upkeep::aside::set_aside(&shared, "track", &["s8".to_string()], true, 1).unwrap();
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    sections::show(&window, songs::made_up(library(), ROOT));
    crate::menu::questions(&window);
    super::attach(&window);
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

fn buttons(window: &AppWindow, label: &str) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(AccessibleRole::Button).find_all()
}

fn button(window: &AppWindow, label: &str) -> ElementHandle {
    let found = buttons(window, label);
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// The last queue the button began.
fn started() -> Vec<String> {
    STARTED.with(|started| started.borrow().last().cloned().unwrap_or_default())
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| id.to_string()).collect()
}

#[test]
fn a_click_shuffles_every_song_but_the_tapes_and_what_is_set_aside() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    assert!(window.global::<ShuffleAll>().get_ready());
    assert_eq!(window.global::<ShuffleAll>().get_said(), "Shuffle all");
    // Spread as the player spreads a queue (spreadShuffle, held to the phone's own answers in
    // src/next): an artist comes up twice running about a third as often as in a plain draw of
    // these seven, which puts two side by side 8/7 times a queue on the average (a spread one
    // a third of a time, measured: 17 in 50 queues).
    let by: std::collections::HashMap<String, String> = library().into_iter().map(|t| (t.id.clone(), artist_key(t.artist.as_deref()))).collect();
    let mut side_by_side = 0;
    for _ in 0..200 {
        button(&window, "Shuffle all").mock_single_click(PointerEventButton::Left);
        let queue = started();
        assert_eq!(sorted(queue.clone()), ids(&["s1", "s2", "s3", "s4", "s5", "s6", "s7"]));
        side_by_side += queue.windows(2).filter(|pair| by[&pair[0]] == by[&pair[1]]).count();
    }
    assert!(side_by_side < 130, "{side_by_side} artists twice running in 200 queues, a plain draw's 229");
    assert_eq!(STARTED.with(|started| started.borrow().iter().collect::<std::collections::HashSet<_>>().len()) > 1, true, "a new order each time");

    // Not while songs are chosen, nor on the tapes, nor on another tab.
    window.global::<Selecting>().set_on(true);
    assert!(buttons(&window, "Shuffle all").is_empty());
    window.global::<Selecting>().set_on(false);
    window.global::<Library>().set_view(3);
    assert!(buttons(&window, "Shuffle all").is_empty());
    window.global::<Library>().set_view(1);
    assert_eq!(buttons(&window, "Shuffle all").len(), 1, "on the records too");
    window.set_tab(1);
    assert!(buttons(&window, "Shuffle all").is_empty());
}

#[test]
fn held_it_offers_what_it_can_play() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let shared = crate::db::open(&folder.path().join("jukebox.db")).unwrap();
    let road = crate::lists::write::list_of(&shared, "Road", &ids(&["s2", "t1", "s8", "s6"]), 5).unwrap();
    let road_key = format!("list:{road}");

    // Asked with the other button: a menu of everything, the one it plays ticked, Road with the
    // songs of the library in it (what is set aside too, the tape not), and at its foot the way
    // to change what it plays.
    button(&window, "Shuffle all").mock_single_click(PointerEventButton::Right);
    let menu = window.global::<PlainMenu>();
    assert!(menu.get_open());
    assert_eq!(menu.get_title(), "Shuffle");
    let entries: Vec<_> = menu.get_entries().iter().collect();
    assert_eq!((entries[0].key.as_str(), entries[0].label.as_str(), entries[0].detail.as_str(), entries[0].icon.as_str()), ("all", "All songs", "7 tracks", "tick"));
    assert_eq!((entries[1].key.as_str(), entries[1].label.as_str(), entries[1].detail.as_str()), (road_key.as_str(), "Road", "3 tracks"));
    assert_eq!(entries.last().unwrap().key, "change");

    // Road for once: its songs, and the button goes on playing everything.
    // What the card does as it is pressed: chosen, put away.
    menu.invoke_chose(road_key.as_str().into());
    menu.set_open(false);
    assert_eq!(sorted(started()), ids(&["s2", "s6", "s8"]));
    assert_eq!(settings::read(SOURCE_SETTING), None);

    // Road for good, from the foot of the menu: it says so.
    button(&window, "Shuffle all").mock_single_click(PointerEventButton::Right);
    window.global::<PlainMenu>().set_open(false);
    window.global::<PlainMenu>().invoke_chose("change".into());
    let choosing = window.global::<Choosing>();
    assert!(choosing.get_open());
    assert_eq!(choosing.get_chosen(), 0);
    choosing.set_open(false);
    choosing.invoke_chose(1);
    assert_eq!(settings::read(SOURCE_SETTING), Some(road_key.clone()));
    assert_eq!(window.global::<ShuffleAll>().get_said(), "Road");
    button(&window, "Shuffle Road").mock_single_click(PointerEventButton::Left);
    assert_eq!(sorted(started()), ids(&["s2", "s6", "s8"]));

    // Road deleted: everything again, and it says so as it plays it.
    crate::lists::write::delete_list(&shared, road).unwrap();
    button(&window, "Shuffle Road").mock_single_click(PointerEventButton::Left);
    assert_eq!(sorted(started()), ids(&["s1", "s2", "s3", "s4", "s5", "s6", "s7"]));
    assert_eq!(settings::read(SOURCE_SETTING).as_deref(), Some("all"));
    assert_eq!(window.global::<ShuffleAll>().get_said(), "Shuffle all");
}

#[test]
fn what_it_says_is_chosen_in_settings() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let shuffle = window.global::<ShuffleAll>();
    assert_eq!(shuffle.get_plays(), "All songs");
    assert_eq!(shuffle.get_says(), "The name of what it plays");

    // Nothing beside its icon: it still says what it does, to a screen reader.
    shuffle.invoke_choose_label();
    window.global::<Choosing>().set_open(false);
    window.global::<Choosing>().invoke_chose(2);
    assert_eq!(settings::read(LABEL_SETTING).as_deref(), Some(r#"{"mode":"icon"}"#));
    assert_eq!(shuffle.get_said(), "");
    assert_eq!(shuffle.get_says(), "Nothing, only its icon");
    assert_eq!(buttons(&window, "Shuffle all").len(), 1);

    // Words of one's own, asked for, trimmed.
    shuffle.invoke_choose_label();
    window.global::<Choosing>().set_open(false);
    window.global::<Choosing>().invoke_chose(1);
    let prompting = window.global::<Prompting>();
    assert!(prompting.get_open());
    assert!(prompting.invoke_submitted("  Mix it ".into()));
    prompting.set_open(false);
    assert_eq!(settings::read(LABEL_SETTING).as_deref(), Some(r#"{"mode":"words","words":"Mix it"}"#));
    assert_eq!(shuffle.get_said(), "Mix it");
    assert_eq!(shuffle.get_says(), "Mix it");
    button(&window, "Mix it").mock_single_click(PointerEventButton::Left);
    assert_eq!(started().len(), 7);
}
