//! The details page in a window of Slint's own that draws nothing: opened over the tab it was
//! asked from, a box typed into, and leaving with that not saved asked about, as the phone's
//! useUnsavedGuard asks; Keep editing stays, Discard goes. No music, and a database of its own.

use std::path::PathBuf;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle};

use super::*;

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

fn made_up_song() -> Track {
    Track {
        genre: None,
        id: "desktop:1".into(),
        path: PathBuf::from("/nowhere/Paper Lanterns.mp3"),
        filename: "Paper Lanterns.mp3".into(),
        folder: "Music/Jukebox/".into(),
        title: "Paper Lanterns".into(),
        artist: Some("Nobody Real".into()),
        album: None,
        album_artist: None,
        track: Some(3),
        duration_sec: 201.,
        size: 1,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    }
}

#[test]
fn leaving_with_something_typed_asks_first() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    connect(&window);
    crate::menu::questions(&window);
    window.set_tab(1);
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    let database = Connection::open_in_memory().unwrap();
    db::migrate(&database).unwrap();
    show(&window, made_up_song(), Some(&database));
    let details = window.global::<Details>();
    assert!(details.get_shown());
    assert_eq!(details.get_tab(), 1, "opened over the tab it was asked from");
    assert_eq!(details.get_title(), "Paper Lanterns");
    assert!(!details.get_can_save(), "nothing typed, nothing to save");

    // Left as it was, it is simply left.
    only(&window, "Back", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(!details.get_shown());

    show(&window, made_up_song(), Some(&database));
    only(&window, "Release year", AccessibleRole::TextInput).set_accessible_value("soon");
    assert!(details.get_unsaved());
    assert!(!details.get_can_save(), "not a year: nothing saved");
    let year = slint::Model::row_data(&details.get_fields(), edit::YEAR).unwrap();
    assert_eq!(year.complaint, words().not_a_year);
    only(&window, "Release year", AccessibleRole::TextInput).set_accessible_value("2019");
    assert!(details.get_can_save());

    only(&window, "Back", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let asking = window.global::<crate::Asking>();
    assert!(asking.get_open(), "asked before leaving");
    only(&window, &words().unsaved.keep, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(details.get_shown() && !asking.get_open(), "Keep editing stays");
    assert_eq!(with_open(|open| open.fields[edit::YEAR].clone()).as_deref(), Some("2019"), "with what was typed");

    only(&window, "Back", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    only(&window, &words().unsaved.discard, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(!details.get_shown(), "Discard goes");
    assert!(store::read(&database, "desktop:1").unwrap().is_none(), "and nothing was kept");
}

/// A window with a song's details open on its Lyrics tab, on a database of the test's own (kept
/// in a folder that goes with the test), its words as given.
fn on_lyrics(stored: Option<(&str, &str)>) -> (AppWindow, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jukebox.db");
    let database = db::open(&path).unwrap();
    db::migrate(&database).unwrap();
    if let Some((plain, synced)) = stored {
        crate::lyrics::store::write_lookup(
            &database,
            "desktop:1",
            Some(&crate::lyrics::local::Lyrics { plain: Some(plain.into()), synced: Some(synced.into()) }),
            1,
        )
        .unwrap();
    }
    settings::keep_in(&path);
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    connect(&window);
    crate::menu::questions(&window);
    crate::columns::page_size(&window, 1200., 1400.);
    window.show().unwrap();
    show(&window, made_up_song(), Some(&database));
    window.global::<Details>().set_pane(2);
    (window, folder)
}

fn kept_lyrics() -> Option<crate::lyrics::store::Stored> {
    crate::lyrics::store::read(&shared().unwrap(), "desktop:1").unwrap()
}

/// Timed words that come early or late are moved a quarter of a second at a press, or by what is
/// typed, kept with them as the phone keeps a shift, and Reset puts them back (LyricsTab's nudge
/// and setOffset).
#[test]
fn timed_words_are_shifted() {
    let (window, _folder) = on_lyrics(Some(("One\nTwo", "[00:01.00]One\n[00:03.00]Two")));
    let details = window.global::<Details>();
    let said = &words().lyrics_edit;
    assert!(details.get_lyrics_timed(), "timed words can be shifted");
    assert_eq!(details.get_lyrics_shift(), said.no_shift);
    assert!(!details.get_lyrics_shifted(), "no Reset while there is nothing to put back");

    only(&window, &said.later, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(kept_lyrics().unwrap().offset_ms, 250);
    assert_eq!(details.get_lyrics_shift(), "+0.25s");
    only(&window, &said.earlier, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    only(&window, &said.earlier, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(kept_lyrics().unwrap().offset_ms, -250);
    assert_eq!(details.get_lyrics_shift(), "−0.25s");
    assert!(!details.get_lyrics_changed(), "a shift is kept at once, nothing left to save");

    // Reset puts them back; the figure pressed asks for seconds. (A step's button and the figure
    // read alike at a quarter of a second, so the figure is pressed at other shifts.)
    only(&window, &said.reset, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(kept_lyrics().unwrap().offset_ms, 0);
    only(&window, &said.no_shift, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let prompting = window.global::<crate::Prompting>();
    assert!(prompting.get_open());
    assert_eq!(prompting.get_initial(), "");
    // Taken, the card goes, as its Save closes it when the answer is true.
    assert!(prompting.invoke_submitted("1,5".into()));
    prompting.set_open(false);
    assert_eq!(kept_lyrics().unwrap().offset_ms, 1500, "a comma is a decimal point");
    assert_eq!(details.get_lyrics_shift(), "+1.5s");

    // Starting from the shift there is; what is not a number of seconds changes nothing, and
    // says so.
    only(&window, "+1.5s", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(prompting.get_initial(), "1.5");
    assert!(prompting.invoke_submitted("soon".into()));
    prompting.set_open(false);
    assert_eq!(kept_lyrics().unwrap().offset_ms, 1500);
    assert_eq!(details.get_lyrics_note(), said.not_seconds);

    only(&window, &said.reset, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(kept_lyrics().unwrap().offset_ms, 0);
    assert!(!details.get_lyrics_shifted());
    // The words stay LRCLIB's: a shift is no choice of words.
    assert_eq!(kept_lyrics().unwrap().source, crate::lyrics::local::Source::Lookup);
}

/// A search by hand offers what it found, the words on the computer first and LRCLIB's as long as
/// the song before the rest; one pressed is kept as somebody's own, which no lookup replaces, and
/// Forget gives the song back to the lookups (LyricsTab's find, choose, revert).
#[test]
fn words_found_by_hand_are_chosen_and_given_back() {
    use crate::lyrics::local::{Found, Lyrics, Source};
    use crate::lyrics::lrclib::Candidate;
    let (window, _folder) = on_lyrics(None);
    let details = window.global::<Details>();
    let said = &words().lyrics_edit;
    assert_eq!(details.get_lyrics_query(), "Nobody Real Paper Lanterns", "searched for by what the song calls itself");
    assert_eq!(details.get_lyrics_kept(), words().lyrics_none);

    let candidate = |id: i64, title: &str, duration: f64, synced: Option<&str>| Candidate {
        id,
        title: title.into(),
        artist: "Nobody Real".into(),
        album: None,
        duration_sec: Some(duration),
        synced: synced.is_some(),
        lyrics: Lyrics { plain: Some(format!("{title} words")), synced: synced.map(String::from) },
    };
    let here = Found { lyrics: Lyrics { plain: Some("from the file".into()), synced: None }, source: Source::File };
    let found = vec![candidate(1, "Paper Lanterns (Live)", 260., None), candidate(2, "Paper Lanterns", 200., Some("[00:01.00]Lit"))];
    lyrics::heard(&window, "desktop:1", Some(here), Ok(found));
    let rows = details.get_lyrics_results();
    let titles: Vec<String> = (0..slint::Model::row_count(&rows)).map(|at| slint::Model::row_data(&rows, at).unwrap().title.to_string()).collect();
    assert_eq!(titles, [said.on_computer.file.as_str(), "Paper Lanterns", "Paper Lanterns (Live)"], "the computer's first, then the same length");
    let second = slint::Model::row_data(&rows, 1).unwrap();
    assert!(second.subtitle.ends_with(&said.same_length), "{}", second.subtitle);

    // Chosen with a press: kept as the person's own, the results put away.
    let row = ElementQuery::from_root(&window).match_accessible_label("Paper Lanterns").match_accessible_role(AccessibleRole::Button).find_first().unwrap();
    row.mock_single_click(PointerEventButton::Left);
    let kept = kept_lyrics().unwrap();
    assert_eq!((kept.source, kept.lyrics.synced.as_deref()), (Source::Manual, Some("[00:01.00]Lit")));
    assert_eq!(slint::Model::row_count(&details.get_lyrics_results()), 0);
    assert_eq!(details.get_lyrics_text(), "[00:01.00]Lit", "the box shows what is kept");
    assert_eq!(details.get_lyrics_note(), words().saved);
    // No lookup writes over it.
    crate::lyrics::store::write_lookup(&shared().unwrap(), "desktop:1", Some(&Lyrics { plain: Some("theirs".into()), synced: None }), 9).unwrap();
    assert_eq!(kept_lyrics().unwrap().lyrics.synced.as_deref(), Some("[00:01.00]Lit"));

    // Typed over and left: asked about first, as the other tabs are.
    only(&window, &said.words_field, AccessibleRole::TextInput).set_accessible_value("[00:01.00]Lit\n[00:02.00]Again");
    assert!(details.get_lyrics_changed());
    only(&window, "Back", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let asking = window.global::<crate::Asking>();
    assert!(asking.get_open(), "asked before leaving words not saved");
    only(&window, &words().unsaved.keep, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    only(&window, &words().save, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(kept_lyrics().unwrap().lyrics.synced.as_deref(), Some("[00:01.00]Lit\n[00:02.00]Again"));

    // Emptied and saved: the words taken away, and kept away.
    only(&window, &said.clear_box, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(details.get_lyrics_save(), said.remove_words);
    only(&window, &said.remove_words, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(kept_lyrics().is_none());
    assert_eq!(details.get_lyrics_kept(), said.removed_by_hand);
    assert!(crate::lyrics::store::is_manual(&shared().unwrap(), "desktop:1").unwrap());

    // Forget: the lookups may look again.
    only(&window, &said.forget, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(!crate::lyrics::store::is_manual(&shared().unwrap(), "desktop:1").unwrap());
    assert_eq!(details.get_lyrics_note(), said.cleared);
    assert!(!details.get_lyrics_chosen());
}

/// A window with nothing open, on a database of the test's own in a folder that goes with the
/// test (where its settings are kept too).
fn bare_window() -> (AppWindow, tempfile::TempDir) {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jukebox.db");
    let database = db::open(&path).unwrap();
    db::migrate(&database).unwrap();
    settings::keep_in(&path);
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    connect(&window);
    crate::menu::questions(&window);
    crate::columns::page_size(&window, 1200., 1400.);
    window.show().unwrap();
    (window, folder)
}

/// The cover on a song's details: a cover of the app's own can be taken off, which shows what
/// the song has of its own and is kept only on Save, as taken off on purpose (cover_removed_at,
/// so that nothing hands it the record's again); Keep the one it had puts it back; a picture
/// chosen is saved as the row's cover, the taking off over (GeneralTab's Cover).
#[test]
fn a_cover_is_taken_off_kept_and_chosen() {
    let (window, _folder) = bare_window();
    let database = shared().unwrap();
    let own = Row { track_id: "desktop:1".into(), status: "manual".into(), source: Some("manual".into()), title: Some("Paper Lanterns".into()), artwork_url: Some("file:///nowhere/own.jpg".into()), ..Row::default() };
    store::save(&database, &own, 1).unwrap();
    show(&window, made_up_song(), Some(&database));
    let details = window.global::<Details>();
    let w = words();
    assert!(details.get_cover_removable() && !details.get_cover_chosen());

    only(&window, &w.remove_cover, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(details.get_cover_chosen() && details.get_unsaved() && details.get_can_save());
    assert!(!details.get_cover_removable(), "nothing of the app's own left to take off");
    only(&window, &w.keep_cover, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(!details.get_cover_chosen() && !details.get_unsaved(), "kept as it was");

    only(&window, &w.remove_cover, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    only(&window, &w.save, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let kept = store::read(&database, "desktop:1").unwrap().unwrap();
    assert_eq!(kept.artwork_url, None);
    assert!(kept.cover_removed_at.is_some(), "taken off on purpose");
    assert!(!details.get_cover_removable() && !details.get_unsaved());

    // A picture chosen (the dialog's answer, as `pick::picture` hands it) is the row's cover once
    // saved, and the taking off is over.
    with_open(|open| open.cover = Cover::Chosen("file:///nowhere/chosen.jpg".into()));
    refresh(&window);
    assert!(details.get_cover_chosen() && details.get_can_save());
    only(&window, &w.save, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let kept = store::read(&database, "desktop:1").unwrap().unwrap();
    assert_eq!((kept.artwork_url.as_deref(), kept.cover_removed_at), (Some("file:///nowhere/chosen.jpg"), None));
}

fn song_at(id: &str, path: PathBuf, title: &str, artist: &str, album: Option<&str>) -> Track {
    Track {
        id: id.into(),
        filename: path.file_name().unwrap().to_string_lossy().into_owned(),
        path,
        title: title.into(),
        artist: Some(artist.into()),
        album: album.map(String::from),
        ..made_up_song()
    }
}

/// Several songs edited at once (SelectionActions' EditForm): each box says faintly what every
/// song says, or that they differ; what is typed goes onto all of them and what is left empty
/// stays each song's own; a tick clears a field on all of them; a year that is none cannot be
/// saved; leaving with something typed asks first; Save writes each song's row as somebody's own
/// and closes the page, and the files take it as Save's writing writes them (on copies made here).
#[test]
fn several_songs_are_edited_at_once() {
    let (window, folder) = bare_window();
    let database = shared().unwrap();
    let w = words();
    let said = many::tests_words();
    let first = folder.path().join("one.mp3");
    let second = folder.path().join("two.mp3");
    filetags::made_up_mp3(&first);
    filetags::made_up_mp3(&second);
    let songs = vec![
        song_at("desktop:1", first.clone(), "Paper Lanterns", "Nobody Real", Some("Night Shapes")),
        song_at("desktop:2", second.clone(), "Glass River", "Somebody Else", Some("Night Shapes")),
    ];
    many::open(&window, songs.clone());
    let details = window.global::<Details>();
    assert!(details.get_shown() && details.get_many());
    let boxes = details.get_many_fields();
    let hint = |at: usize| slint::Model::row_data(&details.get_many_fields(), at).unwrap().hint.to_string();
    assert_eq!(slint::Model::row_count(&boxes), 4);
    assert_eq!(hint(0), said.keep_each, "the artists differ");
    assert_eq!(hint(1), said.empty, "no album artist on either");
    assert_eq!(hint(2), "Night Shapes", "the record they share");
    assert!(!details.get_many_can_save(), "nothing typed");

    let artist = &w.fields[edit::SharedField::Artist.at()];
    let year = &w.fields[edit::YEAR];
    only(&window, artist, AccessibleRole::TextInput).set_accessible_value("Both of Us");
    assert!(details.get_many_can_save());
    only(&window, year, AccessibleRole::TextInput).set_accessible_value("soon");
    assert!(!details.get_many_can_save(), "not a year");
    assert_eq!(slint::Model::row_data(&details.get_many_fields(), 3).unwrap().complaint, w.not_a_year);
    // Cleared, the year is not read, and what was typed in it does not matter.
    let clear_year = format!("{year}: {}", said.clear_on_remove);
    only(&window, &clear_year, AccessibleRole::Checkbox).mock_single_click(PointerEventButton::Left);
    assert!(details.get_many_can_save());
    assert_eq!(hint(3), said.cleared_remove);

    // Leaving asks first; Keep editing stays.
    only(&window, "Back", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let asking = window.global::<crate::Asking>();
    assert!(asking.get_open());
    only(&window, &w.unsaved.keep, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(details.get_many());

    // Writing the files is left off here: with it on, Save writes them on a thread of its own, and
    // the test writing them below raced it on the same two files (one run in three). The
    // writing itself is what Save runs, `write_all`, called below on the test's thread.
    settings::write("files:writeEdits", "false");
    only(&window, &w.save, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert!(!details.get_shown() && !details.get_many(), "saved, the page goes");
    for (id, title) in [("desktop:1", "Paper Lanterns"), ("desktop:2", "Glass River")] {
        let row = store::read(&database, id).unwrap().unwrap();
        assert_eq!(row.status, "manual");
        assert_eq!(row.title.as_deref(), Some(title), "each keeps its own title");
        assert_eq!(row.artist.as_deref(), Some("Both of Us"));
        assert_eq!(row.album.as_deref(), Some("Night Shapes"), "left empty, each its own");
        assert_eq!(row.year, None);
    }

    // Into the files, as Save does where it is asked to (the same writing, here on the test's
    // thread): read back from the copies.
    let results = write_all(&database, &songs, None);
    assert!(results.iter().all(|r| matches!(r, FileWrite::Written(_))), "{results:?}");
    for (path, title) in [(&first, "Paper Lanterns"), (&second, "Glass River")] {
        let [read_title, artist, album] = filetags::read_back(path);
        assert_eq!(read_title.as_deref(), Some(title));
        assert_eq!(artist.as_deref(), Some("Both of Us"));
        assert_eq!(album.as_deref(), Some("Night Shapes"));
    }
    assert_eq!(filetags::summarise(&results), "Wrote 2 files.");
}
