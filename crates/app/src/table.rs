//! The song table on the window (one list of songs on every screen, each screen's
//! columns and sort kept on its own; Tracks first): what jukebox_logic::table keeps, given to the
//! window as the columns to draw (TableLayout), a press on a head sorting the songs by its
//! column, and the other button on the heads asking which columns.

use std::cell::RefCell;

use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};

pub use jukebox_logic::table::*;

use crate::library::Track;
use crate::{AppWindow, Library, MenuItem, TableColumn, TableLayout, settings};

thread_local! {
    static WINDOW: RefCell<Option<Weak<AppWindow>>> = const { RefCell::new(None) };
    /// Which screen the page open over the Library is, for its heads (none for a book of tapes).
    static PAGE: std::cell::Cell<Option<&'static Screen>> = const { std::cell::Cell::new(None) };
}

fn key_of(screen: &Screen) -> String {
    format!("desktop:table:{}", screen.name)
}

/// How [screen]'s table was left on this computer.
pub fn kept(screen: &Screen) -> Kept {
    Kept::of(screen, settings::read(&key_of(screen)).as_deref())
}

fn keep(screen: &Screen, kept: &Kept) {
    settings::write(&key_of(screen), &kept.to_json());
}

/// [kept]'s columns as the window lays them, their heads in the language in use.
pub fn layout(kept: &Kept) -> TableLayout {
    let words = &crate::words::library().columns;
    let (mut before_fixed, mut before_stretch) = (0f32, 0f32);
    let columns: Vec<TableColumn> = COLUMNS
        .iter()
        .filter(|column| kept.columns.iter().any(|key| key == column.key))
        .map(|column| {
            let laid = TableColumn {
                key: column.key.into(),
                // The cover's column has no head: its pictures say what it is.
                label: if column.key == "cover" { "".into() } else { words.get(column.key).cloned().unwrap_or_default().into() },
                fixed: column.fixed,
                stretch: column.stretch,
                before_fixed: before_fixed,
                before_stretch: before_stretch,
                end: column.end,
                sorts: column.sorts,
            };
            before_fixed += column.fixed;
            before_stretch += column.stretch;
            laid
        })
        .collect();
    TableLayout {
        columns: ModelRc::new(VecModel::from(columns)),
        fixed: before_fixed,
        stretch: before_stretch,
        sort: kept.sort.clone().unwrap_or_default().into(),
        down: kept.down,
    }
}

/// A record's songs beside its cover in Albums: their number, their name, their length.
fn record_layout() -> TableLayout {
    layout(&Kept { columns: vec!["number".into(), "title".into(), "length".into()], sort: None, down: false })
}

/// Tracks' table on the window, and its songs sorted as it was left.
fn show_tracks(window: &AppWindow) {
    let kept = kept(&TRACKS);
    window.global::<Library>().set_group_table(record_layout());
    window.global::<Library>().set_table(layout(&kept));
    crate::songs::table_sorted(kept.sort.clone().map(|key| (key, kept.down)));
}

/// A list's page's table: its heads say what each column is and sort nothing, the list having an
/// order of its own (somebody's, or the Lists tab's sort).
fn list_layout() -> TableLayout {
    let laid = layout(&kept(&LIST_PAGE));
    let columns: Vec<TableColumn> = laid.columns.iter().map(|column| TableColumn { sorts: false, ..column }).collect();
    TableLayout { columns: ModelRc::new(VecModel::from(columns)), sort: "".into(), down: false, ..laid }
}

/// The screen of a page of the Library by what it is a page of: `album`, `artist`, `folder`.
pub fn page_screen(kind: &str) -> Option<&'static Screen> {
    match kind {
        "album" => Some(&ALBUM_PAGE),
        "artist" => Some(&ARTIST_PAGE),
        "folder" => Some(&FOLDER_PAGE),
        _ => None,
    }
}

/// [tracks] of a page of [screen] in the order its table was left sorted in, or as they came.
pub fn page_sorted(screen: Option<&'static Screen>, mut tracks: Vec<Track>, plays: &std::collections::HashMap<String, i64>) -> Vec<Track> {
    if let Some(screen) = screen {
        let kept = kept(screen);
        if let Some(key) = &kept.sort {
            sort_by(&mut tracks, key, kept.down, plays);
        }
    }
    tracks
}

/// The page open over the Library drawn as [screen]'s table (none: the rows of two lines).
pub fn show_page(window: &AppWindow, screen: Option<&'static Screen>) {
    PAGE.with(|page| page.set(screen));
    window.global::<Library>().set_page_table(screen.map(|screen| layout(&kept(screen))).unwrap_or_default());
}

/// The order chosen on the button beside the search (name, added, played): Tracks' table sorted
/// by it and by no column.
pub fn order_chosen() {
    let kept = Kept { sort: None, down: false, ..kept(&TRACKS) };
    keep(&TRACKS, &kept);
    WINDOW.with(|window| {
        if let Some(window) = window.borrow().as_ref().and_then(Weak::upgrade) {
            window.global::<Library>().set_table(layout(&kept));
        }
    });
}

/// The heads answered; Tracks' table shown as it was left, and again in another language.
pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    show_tracks(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Library>().set_table(layout(&kept(&TRACKS)));
            window.global::<Library>().set_group_table(record_layout());
            window.global::<crate::Lists>().set_table(list_layout());
            let page = PAGE.with(std::cell::Cell::get);
            window.global::<Library>().set_page_table(page.map(|screen| layout(&kept(screen))).unwrap_or_default());
        }
    });
    window.global::<crate::Lists>().set_table(list_layout());
    let weak = window.as_weak();
    window.global::<crate::Lists>().on_table_columns(move |x, y| {
        if let Some(window) = weak.upgrade() {
            choose_columns(&window, &LIST_PAGE, (x, y));
        }
    });
    let library = window.global::<Library>();
    let weak = window.as_weak();
    library.on_table_sort(move |key| {
        let Some(window) = weak.upgrade() else { return };
        let next = kept(&TRACKS).pressed(&key);
        keep(&TRACKS, &next);
        show_tracks(&window);
    });
    let weak = window.as_weak();
    library.on_table_columns(move |x, y| {
        if let Some(window) = weak.upgrade() {
            choose_columns(&window, &TRACKS, (x, y));
        }
    });
    // A page's heads: sorted again, its columns chosen, each kept for its kind of page.
    library.on_page_table_sort(move |key| {
        let Some(screen) = PAGE.with(std::cell::Cell::get) else { return };
        keep(screen, &kept(screen).pressed(&key));
        crate::sections::page_sorted_again();
    });
    let weak = window.as_weak();
    library.on_page_table_columns(move |x, y| {
        let (Some(window), Some(screen)) = (weak.upgrade(), PAGE.with(std::cell::Cell::get)) else { return };
        choose_columns(&window, screen, (x, y));
    });
}

/// Which of [screen]'s columns are shown, at [at] in the window: each it offers, ticked where
/// shown, a press showing or taking it away (the name stays).
fn choose_columns(window: &AppWindow, screen: &'static Screen, at: (f32, f32)) {
    let words = &crate::words::library().columns;
    let shown = kept(screen);
    let entries: Vec<MenuItem> = screen
        .offered
        .iter()
        .filter(|key| **key != jukebox_logic::table::ALWAYS && column(key).is_some())
        .map(|key| {
            let label = words.get(*key).cloned().unwrap_or_default();
            MenuItem {
                key: (*key).into(),
                label: label.as_str().into(),
                short: label.as_str().into(),
                icon: if shown.columns.iter().any(|shown| shown == key) { "tick".into() } else { "".into() },
                ..MenuItem::default()
            }
        })
        .collect();
    let weak = window.as_weak();
    crate::menu::plain(window, "", "", Vec::new(), entries, at, move |key| {
        let Some(window) = weak.upgrade() else { return };
        keep(screen, &kept(screen).toggled(&key));
        if screen.name == TRACKS.name {
            show_tracks(&window);
        } else if screen.name == LIST_PAGE.name {
            window.global::<crate::Lists>().set_table(list_layout());
        } else {
            show_page(&window, Some(screen));
        }
    });
}

#[cfg(test)]
mod tests {
    use slint::{ComponentHandle, Model};

    use crate::sections::View;
    use crate::{Library, PlainMenu};

    /// Tracks drawn as the table: its five columns to begin with, a head pressed sorting the
    /// songs by it and again the other way, the other button on the heads showing a column more,
    /// all of it kept for the next time; the order's button sorting by no column again.
    #[test]
    fn tracks_are_a_table_whose_columns_and_sort_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let (window, _sections) = crate::sections::zoom_tests::library(&folder, View::Tracks, false);
        super::attach(&window);
        crate::menu::questions(&window);
        let library = window.global::<Library>();
        let keys = || library.get_table().columns.iter().map(|c| c.key.to_string()).collect::<Vec<_>>();
        assert_eq!(keys(), ["cover", "title", "artist", "album", "length"]);
        assert!(library.get_tabled(), "the window wide enough for the table");
        assert!(library.get_list_row() < 68., "a row of one line");
        let first = || crate::songs::with_shown(|rows| rows.shown_tracks()[0].title.clone()).unwrap_or_default();
        library.invoke_table_sort("title".into());
        assert_eq!((library.get_table().sort.as_str(), library.get_table().down), ("title", false));
        assert_eq!(first(), "Song 0000");
        library.invoke_table_sort("title".into());
        assert!(library.get_table().down);
        assert_eq!(first(), "Song 0719", "the other way");
        library.invoke_table_columns(10., 10.);
        let menu = window.global::<PlainMenu>();
        assert!(menu.get_open());
        menu.set_open(false);
        menu.invoke_chose("plays".into());
        assert!(keys().contains(&"plays".to_string()));
        let kept = super::kept(&jukebox_logic::table::TRACKS);
        assert_eq!((kept.sort.as_deref(), kept.down, kept.columns.len()), (Some("title"), true, 6), "kept");
        crate::songs::with_shown(|rows| rows.next_order());
        assert_eq!(library.get_table().sort.as_str(), "", "the order's button sorts by no column");
    }

    /// A record's page as its own table: the number, the name, the length; a head pressed sorts
    /// the page and is kept for every record's page; Tracks' columns its own.
    #[test]
    fn a_records_page_is_a_table_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let (window, _sections) = crate::sections::zoom_tests::library(&folder, View::Albums, false);
        super::attach(&window);
        let library = window.global::<Library>();
        library.invoke_open_wall(0);
        let keys = || library.get_page_table().columns.iter().map(|c| c.key.to_string()).collect::<Vec<_>>();
        assert_eq!(keys(), ["number", "title", "length"]);
        assert!(library.get_page_tabled());
        let titles = || library.get_page_songs().iter().map(|s| s.title.to_string()).collect::<Vec<_>>();
        let natural = titles();
        assert_eq!(library.get_page_songs().row_data(0).unwrap().number, "1");
        library.invoke_page_table_sort("title".into());
        library.invoke_page_table_sort("title".into());
        let mut down = natural.clone();
        down.sort();
        down.reverse();
        assert_eq!(titles(), down, "sorted by name, the other way");
        assert_eq!(super::kept(&jukebox_logic::table::ALBUM_PAGE).sort.as_deref(), Some("title"));
        assert_eq!(super::kept(&jukebox_logic::table::TRACKS).sort, None, "Tracks' own");
        // The keyboard along the page: the first row, the next, the last, the first again.
        assert!(crate::sections::cursor_step(0, 1, None));
        assert_eq!(library.get_page_cursor(), 0);
        assert!(crate::sections::cursor_step(0, 1, None));
        assert_eq!(library.get_page_cursor(), 1);
        assert!(crate::sections::cursor_step(0, 0, Some(true)));
        assert_eq!(library.get_page_cursor(), library.get_page_songs().row_count() as i32 - 1);
        assert!(crate::sections::cursor_step(0, 0, Some(false)));
        assert_eq!(library.get_page_cursor(), 0);
        library.invoke_back();
        assert_eq!(library.get_page_cursor(), -1, "let go of with the page");
        library.invoke_open_wall(1);
        assert!(library.get_page_table().down, "every record's page as it was left");
    }
}
