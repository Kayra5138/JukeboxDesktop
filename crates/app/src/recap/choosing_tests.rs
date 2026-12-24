//! The recap's own choices in a window of Slint's own that draws nothing, over a database of the
//! test's own: Customize puts them in the cards' place; a switch, a tray, a later card, a heading
//! and a song or an artist kept off are written under the phone's keys as they are made, and read
//! back as the cards read them (`read::choices`); Reset asks first and puts every choice back but
//! what is hidden; put away, the cards are made again only where something was chosen.

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use super::super::choices::{self, Hidden};
use super::super::page::MADE_AGAIN;
use super::super::read;
use super::super::report::Colours;
use super::super::words::words;
use super::look_through;
use crate::{AppWindow, Asking, Prompting, Recap, RecapChoices, settings};

fn window_in(folder: &tempfile::TempDir) -> AppWindow {
    settings::keep_in(&folder.path().join("jukebox.db"));
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    crate::menu::questions(&window);
    super::attach(&window);
    window.set_tab(2);
    window.global::<Recap>().set_open(true);
    // Tall enough for the whole page: what a scroll has out of sight is not found.
    crate::columns::page_size(&window, 1200., 4000.);
    window.show().unwrap();
    window
}

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found: Vec<ElementHandle> = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

fn click(window: &AppWindow, label: &str, role: AccessibleRole) {
    only(window, label, role).mock_single_click(PointerEventButton::Left);
}

fn choice(key: &str) -> Option<String> {
    settings::read(&choices::key(key))
}

#[test]
fn the_choices_are_made_and_the_cards_follow_them() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder);
    let w = words();
    let made_again = || MADE_AGAIN.with(|again| again.get());

    // Customize: the choices in the cards' place, as the recap comes.
    click(&window, &w.customize_label, AccessibleRole::Button);
    assert!(window.global::<Recap>().get_editing());
    let photos = only(&window, &w.choice("photos"), AccessibleRole::Switch);
    assert_eq!(photos.accessible_checked(), Some(true));

    // A switch, a tray and a later card, each kept under the phone's key as it is made.
    photos.mock_single_click(PointerEventButton::Left);
    click(&window, &w.choice("backdropBlurred"), AccessibleRole::Tab);
    click(&window, &w.choice("ten"), AccessibleRole::Tab);
    click(&window, &w.choice("cardListener"), AccessibleRole::Switch);
    click(&window, &w.choice("plays"), AccessibleRole::Switch);
    click(&window, &w.choice("coloursPalette"), AccessibleRole::Tab);
    assert_eq!(choice("photos").as_deref(), Some("false"));
    assert_eq!(choice("backdrop").as_deref(), Some("blurred"));
    assert_eq!(choice("rows").as_deref(), Some("10"));
    assert_eq!(choice("listener").as_deref(), Some("false"));

    // A heading written over a card's own, by the question the page asks.
    window.global::<RecapChoices>().invoke_heading(1);
    assert!(window.global::<Prompting>().get_open());
    // Answered as the card answers it, which then puts itself away.
    window.global::<Prompting>().invoke_submitted("  My songs ".into());
    window.global::<Prompting>().set_open(false);
    assert_eq!(choices::headings_of(choice("headings").as_deref()).get("tracks").map(String::as_str), Some("My songs"));
    assert_eq!(window.global::<RecapChoices>().get_headings().row_data(1).unwrap().value, "My songs");

    // A few letters find what to keep off; kept off, it is shown under them to show again.
    let (tracks, _) = crate::folder_tree::made_up();
    let wanted = tracks.iter().find(|track| track.artist.is_some()).unwrap().title.clone();
    look_through(tracks);
    let page = window.global::<RecapChoices>();
    page.set_looking(wanted.clone().into());
    page.invoke_look_for(wanted.clone().into());
    let found = page.get_found().iter().position(|row| row.title == wanted.as_str()).expect("the song is found");
    page.invoke_hide(found as i32);
    let hidden = Hidden::read(choice("hidden").as_deref());
    assert_eq!(hidden.songs.iter().map(|song| song.title.as_str()).collect::<Vec<_>>(), [wanted.as_str()]);
    assert_eq!(page.get_looking(), "");
    assert_eq!(page.get_hidden().row_count(), 1);

    // What the cards read is what was chosen.
    let database = crate::db::open(&folder.path().join("jukebox.db")).unwrap();
    let read = read::choices(&database, "#3366cc");
    assert!(!read.photos);
    assert_eq!((read.look.backdrop, read.look.rows, read.look.plays), ("blurred", 10, true));
    assert_eq!(read.look.colours, Colours::Palette);
    assert_eq!(read.cards_on.get("listener"), Some(&false));
    assert_eq!(read.headings.get("tracks").map(String::as_str), Some("My songs"));
    assert_eq!(read.hidden.tracks.len(), 1);

    // Put away, the cards made again on the card showing; opened and put away untouched, not.
    let before = made_again();
    click(&window, &w.customize_label, AccessibleRole::Button);
    assert!(!window.global::<Recap>().get_editing());
    assert_eq!(made_again(), before + 1);
    click(&window, &w.customize_label, AccessibleRole::Button);
    click(&window, &w.customize_label, AccessibleRole::Button);
    assert_eq!(made_again(), before + 1);

    // Reset asks first, then puts every choice back but what is hidden.
    click(&window, &w.customize_label, AccessibleRole::Button);
    window.global::<RecapChoices>().invoke_reset();
    assert!(window.global::<Asking>().get_open());
    assert_eq!(choice("photos").as_deref(), Some("false"), "nothing is put back before the answer");
    window.global::<Asking>().invoke_confirmed();
    window.global::<Asking>().set_open(false);
    for (name, value) in choices::DEFAULTS {
        assert_eq!(choice(name).as_deref(), Some(*value), "{name}");
    }
    assert_eq!(choice("headings").as_deref(), Some("{}"));
    assert_eq!(Hidden::read(choice("hidden").as_deref()).songs.len(), 1, "what is hidden stays hidden");
    assert_eq!(only(&window, &w.choice("photos"), AccessibleRole::Switch).accessible_checked(), Some(true));

    // Put away as the recap is closed, what was looked through let go.
    super::put_away(&window);
    assert!(!window.global::<Recap>().get_editing());
}
