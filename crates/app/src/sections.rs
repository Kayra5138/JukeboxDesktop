//! The Library tab's views, as the phone has them (LibraryScreen.tsx): the songs, the records,
//! the artists, the tapes and the folders, on a tray in the page's bar; each in its own order
//! (the records in the songs' one, the artists, the folders and the tapes each in theirs, the
//! one button stepping whichever belongs to the view shown), each found by the one search box
//! (the records narrowed by the songs found, the artists and folders by their names, the tapes
//! as songs are); a record, an artist, a folder or a book of tapes opened to its page, its
//! songs played from there as a list is. The views and the orders chosen are kept where the
//! phone keeps them, in the shared database's settings. The tapes are the phone's Tapes view:
//! the followed shows, the books and the other tapes, the ones part way through first, each
//! group's row with the one it carries on with under it (SeriesRow), a tape's with how far in it
//! is; read again as their places move (places_moved).
//!
//! The groupings are made from the library once a view is first shown and kept until the
//! library is read again (grouped.ts): going from one record to the next did not group it again.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rusqlite::{Connection, params};
use slint::{ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, SharedString, VecModel, Weak};

use crate::albums::{Album, albums_of, catalogue, catalogued, narrow_albums, sort_albums};
use crate::artists::{Artist, ArtistSort, artists_of, sort_artists};
use crate::credit::Verdicts;
use crate::folder_tree::{self, FolderNode, TreeLine, covers_of, every_key, folder_tree, tree_lines};
use crate::folders::{Folder, FolderSort, folders_of, sort_folders};
use crate::library::{self, Track};
use crate::order::SortOrder;
use crate::songs::{Covers, Looking, Rows, last_played};
use crate::tapes::places::{TapePlace, progress_of};
use crate::tapes::shows::{self, Show};
use crate::tapes::{self, Kind, Part, TapeFilter, TapeRow, TapeSort, next_to_play, order_tapes, tape_groups_of, tape_queue_of, tape_view};
use crate::text::{fold_for_match, search_named};
use crate::wall::{Pinch, Wheel, as_zoom, wall_cell_at};
use crate::{AppWindow, Entry, FolderTree, HeadLink, Library, Opened, Song, TapeChip, TreeRow, db, playing};

#[path = "sections_wall.rs"]
mod walls;
use walls::{Shown, WALLED, Wall, zoom_setting};

/// The views on the tray, in the phone's order (LIBRARY_VIEWS), as its setting writes them; the
/// tray says them as the words' library.views does, and the search box over each as
/// library.screen.searchShort.
const VIEWS: [&str; 5] = ["tracks", "albums", "artists", "tapes", "folders"];

/// How many of a group's songs are looked through for a cover of its own: enough for a record.
const COVER_LOOKED: usize = 16;

/// The phone's settings these are kept under (SETTINGS in src/lib/db/index.ts).
const VIEW_SETTING: &str = "library:view";
const SORT_SETTING: &str = "library:sort";
const ARTIST_SORT_SETTING: &str = "library:sort:artists";
const FOLDER_SORT_SETTING: &str = "library:sort:folders";
const TAPE_SORT_SETTING: &str = "library:sort:tapes";
/// The part of the Tapes view shown (SETTINGS.libraryTapeFilter).
const TAPE_FILTER_SETTING: &str = "library:tapes:filter";
/// The tapes as a list or a bookcase (the phone's libraryTapeLook: `list`, `bookcase`).
const TAPE_LOOK_SETTING: &str = "library:look:tapes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Tracks,
    Albums,
    Artists,
    Tapes,
    Folders,
}

impl View {
    const ALL: [View; 5] = [View::Tracks, View::Albums, View::Artists, View::Tapes, View::Folders];

    fn at(index: i32) -> View {
        Self::ALL.get(index.max(0) as usize).copied().unwrap_or(View::Tracks)
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }

    fn word(self) -> &'static str {
        VIEWS[self.index()]
    }
}

/// The groupings of the library, each made when first wanted and kept (grouped.ts).
#[derive(Default)]
struct Grouped {
    albums: Option<Rc<Vec<Album>>>,
    artists: Option<Rc<Vec<Rc<Artist>>>>,
    folders: Option<Rc<Vec<Rc<Folder>>>>,
}

/// What a row of the list of tapes stands for.
#[derive(Clone)]
enum Item {
    Heading(String),
    /// A followed show, with its episodes here in the order they came out.
    Show(Show, Vec<Track>),
    Tapes(crate::tapes::TapeGroup),
    Tape(Track),
}

/// What is open over the view.
#[derive(Clone)]
enum Open {
    Album(Album),
    Artist(Artist),
    Folder(Folder),
    Tapes(crate::tapes::TapeGroup),
}

pub struct Sections {
    window: Weak<AppWindow>,
    rows: Rc<Rows>,
    page: Rc<Rows>,
    covers: Rc<Covers>,
    shared: Option<Connection>,
    view: Cell<View>,
    artist_sort: Cell<ArtistSort>,
    folder_sort: Cell<FolderSort>,
    tape_sort: Cell<TapeSort>,
    tape_filter: Cell<TapeFilter>,
    /// The parts the tray offers, in its order, for a press to find its part by.
    tape_offered: RefCell<Vec<TapeFilter>>,
    grouped: RefCell<Grouped>,
    /// The records, artists and folders shown, in their order and narrowed by the search: what
    /// a row's number is a number of.
    albums: RefCell<Vec<Album>>,
    artists: RefCell<Vec<Rc<Artist>>>,
    folders: RefCell<Vec<Rc<Folder>>>,
    /// The walls of the songs, the records, the artists and the folders (sections_wall.rs), in
    /// the order of WALLED, and the view whose wall the window has; the wall's width, height and
    /// the room under its last line as last told, and a pinch or the wheel under way.
    walls: [Rc<Wall>; 4],
    wall_shown: Cell<Option<View>>,
    wall_size: Cell<(f32, f32, f32)>,
    pinch: Cell<Option<Pinch>>,
    /// The entry under the fingers as a pinch began, and their height: kept there at every
    /// step of it (ZoomStack's `line`).
    lined: Cell<Option<(usize, f32)>>,
    wheel: Cell<Wheel>,
    /// The records as a rack of sleeves (CoverFlow) rather than their list and walls, as the
    /// phone keeps it held sideways (library:coverFlow:landscape).
    rack: Cell<bool>,
    /// The rack's own order (library:sort:rack).
    rack_sort: Cell<crate::flow::RackSort>,
    /// JUKEBOX_PLACEHOLDER's made-up songs, shown as the songs' list and wall in place of the
    /// library's (for pictures and measuring frames).
    placeholder: RefCell<Option<Vec<Song>>>,
    entries: Rc<Entries>,
    opened: RefCell<Option<Open>>,
    /// The places of the tapes as last shown (places::generation): shown again only when moved.
    places_shown: Cell<u64>,
    /// The song in the player and whether it sounded, when the views were last told (playing_is).
    playing_shown: RefCell<(Option<String>, bool)>,
    /// The folders as a tree rather than a list (library:look:folders), the folders laid open in
    /// it (library:folders:open), and the tree as the search leaves it.
    tree_look: Cell<bool>,
    /// The artists as a map rather than a list (library:artistLook, ArtistMap).
    map_look: Cell<bool>,
    /// The tapes on a bookcase rather than their list (library:look:tapes, TapeShelves).
    bookcase: Cell<bool>,
    /// The places the bookcase was laid out with, and the parts' chips over it.
    shelf_places: RefCell<HashMap<String, TapePlace>>,
    shelf_chips: RefCell<Vec<TapeChip>>,
    /// The songs as their list or with shelves over it (library:tracksLook, crate::shelves).
    track_look: Cell<crate::shelves::TrackLook>,
    open_folders: RefCell<std::collections::HashSet<String>>,
    tree: RefCell<Vec<FolderNode>>,
    tree_searched: Cell<bool>,
    branches: Rc<Branches>,
}

impl Sections {
    /// Whether the records are on their rack just now: not while songs are chosen, which a sleeve
    /// seen edge-on has no box for (the phone's `racked`).
    fn racked(&self) -> bool {
        self.view.get() == View::Albums && self.rack.get() && !crate::selection::library::on()
    }

    /// The library's songs: the tapes are a view of their own.
    fn music(&self) -> Vec<Track> {
        let root = self.rows.root();
        self.rows.library().into_iter().filter(|t| !library::is_tape(&t.folder, &root)).collect()
    }

    fn albums(&self) -> Rc<Vec<Album>> {
        if let Some(albums) = &self.grouped.borrow().albums {
            return albums.clone();
        }
        // With what the phone's lookups said of each song's disc, number and year.
        let found = self.shared.as_ref().map(catalogue).unwrap_or_default();
        let albums = Rc::new(albums_of(&catalogued(self.music(), &found)));
        self.grouped.borrow_mut().albums = Some(albums.clone());
        albums
    }

    fn all_artists(&self) -> Rc<Vec<Rc<Artist>>> {
        if let Some(artists) = &self.grouped.borrow().artists {
            return artists.clone();
        }
        let verdicts = self.shared.as_ref().map(Verdicts::read).unwrap_or_default();
        let artists: Rc<Vec<Rc<Artist>>> = Rc::new(artists_of(&self.music(), &verdicts, &crate::words::common().unknown_artist).into_iter().map(Rc::new).collect());
        self.grouped.borrow_mut().artists = Some(artists.clone());
        artists
    }

    fn all_folders(&self) -> Rc<Vec<Rc<Folder>>> {
        if let Some(folders) = &self.grouped.borrow().folders {
            return folders.clone();
        }
        let folders: Rc<Vec<Rc<Folder>>> = Rc::new(folders_of(&self.music(), &self.rows.root()).into_iter().map(Rc::new).collect());
        self.grouped.borrow_mut().folders = Some(folders.clone());
        folders
    }

    /// The library read again, or its covers made: grouped again when next wanted.
    fn read_again(&self) {
        crate::stalls::timed("sections read", || self.read_again_now());
    }

    fn read_again_now(&self) {
        // Covers made change no grouping: kept as they are, not made again on the window's thread.
        if !crate::songs::covers_only() {
            *self.grouped.borrow_mut() = Grouped::default();
        }
        // Grouped already, off the window's thread, with the library just read.
        if let Some(groups) = crate::songs::take_groups() {
            *self.grouped.borrow_mut() = Grouped {
                albums: Some(Rc::new(groups.albums)),
                artists: Some(Rc::new(groups.artists.into_iter().map(Rc::new).collect())),
                folders: Some(Rc::new(groups.folders.into_iter().map(Rc::new).collect())),
            };
        }
        self.covers.forget();
        // The covers made again: the lines drawn with them, and the sharp ones let go. The songs
        // read again alone (a name come from the phone) change no cover: kept, nothing blinking.
        if crate::songs::covers_only() {
            self.page.redraw();
            for wall in &self.walls {
                wall.let_go_of_sharp();
            }
        }
        crate::flow::rack::covers_changed();
        // The shelves not made again: made for the songs they are over (their ids), they are made
        // anew when those change; else what is on them put right where it changed (shelves::show),
        // the covers read again where those were made (the shelves blinked at every sync,
        // some of them picked at random each time they were made).
        crate::tapes::bookcase::forget_covers();
        self.refresh();
    }

    /// The view shown as it stands: its rows, its order, what the search box says.
    fn refresh(&self) {
        crate::stalls::timed("view shown", || self.refresh_now());
    }

    fn refresh_now(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let view = self.view.get();
        let library = window.global::<Library>();
        library.set_view(view.index() as i32);
        let words = crate::words::library();
        library.set_search_hint(words.search_short.get(view.word()).cloned().unwrap_or_default().into());
        let (sign, said) = self.order_shown();
        library.set_order(sign.into());
        library.set_order_said(said.into());
        // The look button: the folders have a second look, the tree; the records theirs, the
        // rack; the songs theirs, shelves over the list (step_look).
        let look = match view {
            View::Folders if self.tree_look.get() => "tree",
            View::Tapes if self.bookcase.get() => "bookcase",
            View::Albums if self.rack.get() => "rack",
            View::Artists if self.map_look.get() => "map",
            View::Tracks => self.track_look.get().word(),
            _ => "list",
        };
        library.set_look(look.into());
        library.set_look_said(format!("{}: {}", words.view, words.looks.get(look).cloned().unwrap_or_default()).into());
        library.set_look_enabled(true);
        library.set_look_hint(words.look_switch.as_str().into());
        library.set_tree(self.tree_look.get());
        library.set_bookcase(self.bookcase.get());
        library.set_rack(self.rack.get());
        library.set_map(self.map_look.get());
        let query = self.rows.query();
        // The songs' shelves only over the songs: their covers let go of on another view.
        if view != View::Tracks {
            crate::shelves::show(None, None);
        }
        match view {
            View::Tracks => {
                let placeholder = self.placeholder.borrow().clone();
                match placeholder {
                    Some(songs) => {
                        crate::shelves::show(None, None);
                        self.show_wall(Shown::Songs(songs));
                    }
                    None => {
                        let tracks = self.rows.shown_tracks();
                        // The shelves over the songs where that is their look and nothing is
                        // searched for (the phone's `!asked`); set before the wall, which is
                        // laid out under them.
                        let shelved = self.track_look.get() == crate::shelves::TrackLook::Shelves && query.trim().is_empty();
                        crate::shelves::show(shelved.then_some(tracks.as_slice()), self.shared.as_ref());
                        self.show_wall(Shown::Tracks(tracks, self.rows.order()));
                    }
                }
            }
            View::Albums => {
                let mut albums = narrow_albums(&self.albums(), &self.rows.shown_tracks());
                let order = self.rows.order();
                let played = if order == SortOrder::Played { last_played() } else { HashMap::new() };
                sort_albums(&mut albums, order, &played);
                *self.albums.borrow_mut() = albums.clone();
                if self.rack.get() {
                    crate::flow::rack::set_albums(self.rack_order(&albums));
                }
                self.show_wall(Shown::Albums(albums));
            }
            View::Artists => {
                let mut artists = (*self.all_artists()).clone();
                let plays = if self.artist_sort.get() == ArtistSort::Played { play_counts() } else { HashMap::new() };
                sort_artists(&mut artists, self.artist_sort.get(), &plays);
                // On the map, all of them, the search dimming the rest (ArtistMap's `matches`).
                if self.map_look.get() {
                    crate::artist_map::show(&window, &self.all_artists(), &self.covers, &query);
                } else {
                    crate::artist_map::hidden();
                }
                let artists: Vec<Rc<Artist>> = search_named(&artists, &query, |a| &a.name).into_iter().cloned().collect();
                *self.artists.borrow_mut() = artists.clone();
                self.show_wall(Shown::Artists(artists));
            }
            View::Folders => {
                let mut folders = (*self.all_folders()).clone();
                sort_folders(&mut folders, self.folder_sort.get());
                // The library folder itself has no path from itself: it is found by its name.
                let folders: Vec<Rc<Folder>> = search_named(&folders, &query, |f| if f.path.is_empty() { &f.name } else { &f.path })
                    .into_iter()
                    .cloned()
                    .collect();
                *self.folders.borrow_mut() = folders.clone();
                self.show_wall(Shown::Folders(folders));
                if self.tree_look.get() {
                    self.grow_tree(&query);
                }
            }
            View::Tapes => {
                self.places_shown.set(tapes::places::generation());
                let places = tapes::places::with(|kept| kept.all().clone());
                let followed = crate::stalls::timed("tapes: shows read", || self.shared.as_ref().map(shows::subscriptions).unwrap_or_default());
                let series = crate::stalls::timed("tapes: series", || shows::series_by_folder(&followed, &self.rows.root()));
                let found = crate::stalls::timed("tapes: found", || order_tapes(&self.tapes_found(), &places));
                let groups = crate::stalls::timed("tapes: grouped", || tape_groups_of(&found, |tape| shows::series_of(&tape.folder, &series).cloned()));
                // A show is found by its name, or by its episodes found.
                let asked = fold_for_match(query.trim());
                let shows: Vec<Show> = followed
                    .into_iter()
                    .filter(|show| {
                        asked.is_empty()
                            || groups.iter().any(|group| group.feed.as_deref() == Some(show.feed_url.as_str()))
                            || fold_for_match(&show.title).contains(&asked)
                    })
                    .collect();
                let view = crate::stalls::timed("tapes: view", || tape_view(&groups, &shows, &places, self.tape_sort.get(), self.tape_filter.get()));
                self.tape_filters_shown(&view);
                if self.bookcase.get() {
                    crate::stalls::timed("tapes: bookcase", || crate::tapes::bookcase::show(&window, Some(&view), &places, &self.shelf_chips.borrow()));
                    *self.shelf_places.borrow_mut() = places.clone();
                }
                let items = view
                    .rows
                    .into_iter()
                    .map(|row| match row {
                        TapeRow::Heading(part) => {
                            let said = tapes::said();
                            Item::Heading(match part {
                                Part::Following => said.following.clone(),
                                Part::Books => said.books.clone(),
                                Part::Tapes => said.tapes.clone(),
                            })
                        }
                        TapeRow::Show(show, parts) => Item::Show(show, parts),
                        TapeRow::Group(group) => Item::Tapes(group),
                        TapeRow::Tape(track) => Item::Tape(track),
                    })
                    .collect();
                crate::stalls::timed("tapes: rows", || self.entries.show(items, &places));
            }
        }
    }

    /// The tray over the Tapes view: its parts to choose between, each with how many it holds,
    /// the one shown marked (none where it has one part).
    fn tape_filters_shown(&self, view: &tapes::TapeView) {
        let Some(window) = self.window.upgrade() else { return };
        let said = tapes::said();
        let offered = view.filters();
        *self.tape_offered.borrow_mut() = offered.iter().map(|(filter, _)| *filter).collect();
        let chips: Vec<TapeChip> = offered
            .into_iter()
            .map(|(filter, count)| TapeChip {
                label: said.filter.get(filter.word()).cloned().unwrap_or_default().into(),
                count: crate::words::format::number(count as f64).into(),
                on: filter == view.shown,
            })
            .collect();
        *self.shelf_chips.borrow_mut() = chips.clone();
        window.global::<Library>().set_tape_filters(ModelRc::new(VecModel::from(chips)));
    }

    /// One of the tray's parts chosen, by its place on it, and kept.
    fn choose_tape_filter(&self, at: usize) {
        let Some(filter) = self.tape_offered.borrow().get(at).copied() else { return };
        self.tape_filter.set(filter);
        self.write(TAPE_FILTER_SETTING, filter.word());
        self.refresh();
    }

    /// The records in the rack's own order (the phone's `rackAlbums`): by the colours of their
    /// covers, as far as they are known (the rest read meanwhile, the rack put in order again once
    /// they are), each colour by name; or by the library's order it names.
    fn rack_order(&self, albums: &[Album]) -> Vec<Album> {
        let sort = self.rack_sort.get();
        let mut ordered = albums.to_vec();
        let played = if sort == crate::flow::RackSort::Played { last_played() } else { HashMap::new() };
        sort_albums(&mut ordered, sort.order(), &played);
        if sort != crate::flow::RackSort::Colour {
            return ordered;
        }
        crate::flow::colours::read_all(&ordered, &self.covers, colours_read);
        crate::flow::colours::by_colour(ordered, |album| crate::flow::colours::colour_of(&album.key))
    }

    /// Every tape in the library.
    fn tapes(&self) -> Vec<Track> {
        let root = self.rows.root();
        self.rows.library().into_iter().filter(|t| library::is_tape(&t.folder, &root)).collect()
    }

    /// The tapes the search finds, as it finds songs.
    fn tapes_found(&self) -> Vec<Track> {
        let looking = Looking::for_(&self.rows.query());
        self.tapes().into_iter().filter(|t| looking.finds(t, &Looking::folded(t))).collect()
    }

    /// The order the view is in, as its sign (OrderIcon) and in words (sortedBy, groupSortedBy).
    fn order_shown(&self) -> (&'static str, String) {
        let words = crate::words::library();
        let said = |word: &str| words.sorted_by.get(word).cloned().unwrap_or_default();
        let grouped = |word: &str| words.group_sorted_by.get(word).cloned().unwrap_or_default();
        match self.view.get() {
            View::Albums if self.racked() => {
                let word = self.rack_sort.get().word();
                (word, said(word))
            }
            View::Tracks | View::Albums => {
                let word = self.rows.order().word();
                (word, said(word))
            }
            View::Tapes => {
                let word = self.tape_sort.get().word();
                (word, said(word))
            }
            view => {
                let word = if view == View::Artists { self.artist_sort.get().word() } else { self.folder_sort.get().word() };
                // Artists and folders are asked other things, with signs of their own (GROUP_SIGNS).
                let sign = match word {
                    "tracks" => "count",
                    "played" => "plays",
                    "added" => "new",
                    _ => "name",
                };
                (sign, grouped(if sign == "name" { "name" } else { word }))
            }
        }
    }

    fn choose_view(&self, index: i32) {
        let view = View::at(index);
        self.cursor_gone();
        // Choosing is of songs, which the tapes are not: going to them ends it (chooseView).
        if view == View::Tapes {
            if let Some(window) = self.window.upgrade() {
                crate::selection::library::stop(&window);
            }
        }
        self.view.set(view);
        self.write(VIEW_SETTING, view.word());
        self.refresh();
    }

    /// The one button, stepping whichever order belongs to the view shown: the songs and the
    /// records share theirs, the artists, the folders and the tapes each keep their own.
    fn next_order(&self) {
        match self.view.get() {
            View::Albums if self.racked() => {
                self.rack_sort.set(self.rack_sort.get().next());
                self.write(crate::flow::RACK_SORT_SETTING, self.rack_sort.get().word());
            }
            View::Tracks | View::Albums => {
                self.rows.next_order();
                self.write(SORT_SETTING, self.rows.order().word());
            }
            View::Artists => {
                self.artist_sort.set(self.artist_sort.get().next());
                self.write(ARTIST_SORT_SETTING, self.artist_sort.get().word());
            }
            View::Folders => {
                self.folder_sort.set(self.folder_sort.get().next());
                self.write(FOLDER_SORT_SETTING, self.folder_sort.get().word());
            }
            View::Tapes => {
                self.tape_sort.set(self.tape_sort.get().next());
                self.write(TAPE_SORT_SETTING, self.tape_sort.get().word());
            }
        }
        self.refresh();
    }

    fn search(&self, query: &str) {
        self.rows.search(query);
        // What is found comes from its start, on the rack as on the list (the list's own place is
        // put back to its top by the page); the search taken away, the record in front stays.
        if !query.trim().is_empty() && self.view.get() == View::Albums && self.rack.get() {
            crate::flow::rack::from_start();
        }
        self.refresh();
    }

    /// The button beside the order: the folders between their list and their tree, the records
    /// between their list and their rack, each kept as the phone keeps it (stepLook). The walls
    /// are Ctrl and the wheel's, and a pinch's, as on the phone they are the fingers'.
    fn step_look(&self) {
        if self.view.get() == View::Tracks {
            let next = crate::shelves::next_track_look(self.track_look.get());
            self.track_look.set(next);
            self.write(crate::shelves::LOOK_SETTING, next.word());
            self.refresh();
            return;
        }
        if self.view.get() == View::Tapes {
            self.bookcase.set(!self.bookcase.get());
            self.write(TAPE_LOOK_SETTING, if self.bookcase.get() { "bookcase" } else { "list" });
            if !self.bookcase.get() {
                crate::tapes::bookcase::forget_covers();
            }
            self.refresh();
            return;
        }
        if self.view.get() == View::Artists {
            self.map_look.set(!self.map_look.get());
            self.write(crate::artist_map::LOOK_SETTING, if self.map_look.get() { "map" } else { "list" });
            self.refresh();
            return;
        }
        if self.view.get() == View::Albums {
            self.rack.set(!self.rack.get());
            self.write(crate::flow::RACK_SETTING, if self.rack.get() { "true" } else { "false" });
            self.refresh();
            return;
        }
        if self.view.get() != View::Folders {
            return;
        }
        self.tree_look.set(!self.tree_look.get());
        self.write(folder_tree::LOOK_SETTING, if self.tree_look.get() { "tree" } else { "list" });
        self.refresh();
    }

    /// The folders as a tree (FolderTree): searched, the songs found in the folders they are in,
    /// every one of them laid open; else the whole library with the folders laid open by hand.
    fn grow_tree(&self, query: &str) {
        let asked = fold_for_match(query.trim());
        let all = self.all_folders();
        let shown: Vec<Folder> = if asked.is_empty() { all.iter().map(|f| (**f).clone()).collect() } else { folder_tree::searched(&all, &asked) };
        // The library folder's own files are under its name (libraryRoot's last step).
        let root = self.rows.root();
        let name = root.split('/').filter(|step| !step.is_empty()).next_back().unwrap_or(&root).to_string();
        *self.tree.borrow_mut() = folder_tree(&shown, &name, |_| false);
        self.tree_searched.set(!asked.is_empty());
        self.lay_tree();
    }

    /// The tree's lines as its folders are laid open.
    fn lay_tree(&self) {
        let tree = self.tree.borrow();
        let open = if self.tree_searched.get() { every_key(&tree) } else { self.open_folders.borrow().clone() };
        self.branches.show(tree_lines(&tree, &open));
    }

    /// A line of the tree pressed: a folder laid open or shut, and the folders open kept; a song
    /// played, the rest of its folder after it (onPlay: playQueue).
    fn press_tree(&self, at: usize) {
        let Some(branch) = self.branches.lines.borrow().get(at).map(|(branch, _)| branch.clone()) else { return };
        match branch {
            Branch::Folder(key) => {
                {
                    let mut open = self.open_folders.borrow_mut();
                    if !open.remove(&key) {
                        open.insert(key);
                    }
                    self.write(folder_tree::OPEN_SETTING, &folder_tree::write_open(&open));
                }
                self.lay_tree();
            }
            Branch::Song { folder, index, .. } => {
                if let Some(window) = self.window.upgrade() {
                    playing::play_list(&window, folder.to_vec(), index);
                }
            }
        }
    }

    /// A folder of the tree held: its own page, by its key, as the phone's folder page finds it
    /// among the folders (a folder of nothing but folders has no files of its own there).
    fn hold_tree(&self, at: usize) {
        let Some((Branch::Folder(key), _)) = self.branches.lines.borrow().get(at).cloned() else { return };
        // The library folder's own files before it has a key are no folder to open (onFolderHold).
        if key.is_empty() {
            return;
        }
        let found = self.all_folders().iter().find(|folder| folder.key == key).map(|folder| (**folder).clone());
        let kinds = crate::words::library();
        let folder = found.unwrap_or_else(|| Folder {
            key,
            path: String::new(),
            name: kinds.kinds.get("folder").cloned().unwrap_or_default(),
            tracks: Vec::new(),
        });
        self.open(Open::Folder(folder));
    }

    fn open_entry(&self, at: usize) {
        let Some(item) = self.entries.items.borrow().get(at).cloned() else { return };
        match item {
            Item::Tapes(group) => self.open(Open::Tapes(group)),
            // A show followed opens its own page, its feed's episodes (openSeries, podcast.tsx).
            Item::Show(show, _) => {
                if let Some(window) = self.window.upgrade() {
                    crate::tapes::feeds::open_show(&window, &show.feed_url);
                }
            }
            Item::Tape(_) | Item::Heading(_) => {}
        }
    }

    /// A tape on its own plays with the rest of its record after it (tapeQueueOf).
    fn play_entry(&self, at: usize) {
        let Some(Item::Tape(track)) = self.entries.items.borrow().get(at).cloned() else { return };
        self.play_tape(&track, false);
    }

    /// The one a show or a group of tapes carries on with, under its row: played from where it
    /// was left, the rest of its show or record after it.
    fn play_entry_next(&self, at: usize) {
        let next = self.entries.drawn.borrow().get(at).and_then(|drawn| drawn.next.clone());
        let show = matches!(self.entries.items.borrow().get(at), Some(Item::Show(..)));
        if let Some(next) = next {
            self.play_tape(&next, show);
        }
    }

    /// [tape] played with what it is played with (tapeQueueOf): an [episode] with the rest of
    /// its show in the order they came out, any other with its record's other parts.
    fn play_tape(&self, tape: &Track, episode: bool) {
        let (tracks, at) = tape_queue_of(tape, &self.tapes(), episode);
        if let Some(window) = self.window.upgrade() {
            playing::play_list(&window, tracks, at);
        }
    }

    /// The places of the tapes have moved (playing.rs, as a tape plays and is left): the Tapes
    /// view, or a page of tapes, shown again with them, where one is shown.
    fn places_moved(&self) {
        if self.places_shown.get() == tapes::places::generation() {
            return;
        }
        self.places_shown.set(tapes::places::generation());
        match &*self.opened.borrow() {
            Some(Open::Tapes(_)) => self.page.set(self.page.shown_tracks()),
            Some(_) => {}
            None if self.view.get() == View::Tapes => self.refresh(),
            None => {}
        }
    }

    /// [open]'s page over the view: its head, and its songs as its page lists them.
    fn open(&self, open: Open) {
        let Some(window) = self.window.upgrade() else { return };
        let kinds = crate::words::library();
        let kind_of = |kind: &str| kinds.kinds.get(kind).cloned().unwrap_or_default();
        let (kind, title, hint, tracks, cover_of, shuffles) = match &open {
            // Whoever it is by and its year (AlbumBy).
            Open::Album(album) => {
                let hint = [album.artist.clone(), album.year.map(|year| year.to_string())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                (kind_of("album"), album.name.clone(), hint, album.tracks.clone(), album.tracks.clone(), true)
            }
            Open::Artist(artist) => {
                let cover = self.covers.sleeve_of(&artist).to_vec();
                (kind_of("artist"), artist.name.clone(), String::new(), artist.tracks.clone(), cover, true)
            }
            Open::Folder(folder) => {
                // Where it is, unless that is only its name again (the folder's page).
                let hint = if !folder.path.is_empty() && folder.path != folder.name { folder.path.clone() } else { String::new() };
                (kind_of("folder"), folder.name.clone(), hint, folder.tracks.clone(), folder.tracks.clone(), true)
            }
            Open::Tapes(group) => {
                // A folder of tapes opens as the folder's page, played in its order and not
                // shuffled: a book is not listened to shuffled.
                let folder = folders_of(&group.parts, &self.rows.root()).into_iter().next();
                let tracks = folder.map_or_else(|| group.parts.clone(), |f| f.tracks);
                let kind = if group.kind == Kind::Book { tapes::said().book.clone() } else { kind_of("folder") };
                (kind, group.name.clone(), group.by.clone().unwrap_or_default(), tracks.clone(), tracks, false)
            }
        };
        let line = songs_line(&tracks);
        let cover_of: Vec<Track> = cover_of.into_iter().take(COVER_LOOKED).collect();
        let library = window.global::<Library>();
        library.set_opened(Opened {
            open: true,
            kind: kind.into(),
            title: title.into(),
            line: line.into(),
            hint: hint.into(),
            cover: self.covers.of_any(&cover_of),
            shuffles,
        });
        // In the order its table was left sorted in, its kind of page's own columns
        // (one list of songs everywhere).
        let screen = crate::table::page_screen(match &open {
            Open::Album(_) => "album",
            Open::Artist(_) => "artist",
            Open::Folder(_) => "folder",
            Open::Tapes(_) => "",
        });
        let plays = play_counts();
        let tracks = crate::table::page_sorted(screen, tracks, &plays);
        self.page.set_plays(plays);
        self.page.set(tracks);
        self.page_cursor_gone();
        crate::table::show_page(&window, screen);
        crate::lookup::album_opened(&window, if let Open::Album(album) = &open { Some(album) } else { None });
        *self.opened.borrow_mut() = Some(open);
        self.show_page_links();
    }

    /// What can be set aside as a whole from the page open, by its kind and key (useSetAsideLink):
    /// a record, an artist, a folder; not a book of tapes.
    fn aside_of(&self) -> Option<(&'static str, String)> {
        match &*self.opened.borrow() {
            Some(Open::Album(album)) => Some(("album", album.key.clone())),
            Some(Open::Artist(artist)) => Some(("artist", artist.key.clone())),
            Some(Open::Folder(folder)) => Some(("folder", folder.key.clone())),
            _ => None,
        }
    }

    /// The links under the page's head besides looking a record up, in the phone's order: a
    /// record's Find the rest (Look up goes after it), then Set aside or Bring back.
    fn page_links(&self) -> Vec<&'static str> {
        let mut links = Vec::new();
        if matches!(&*self.opened.borrow(), Some(Open::Album(_))) {
            links.push("rest");
        }
        if self.aside_of().is_some() {
            links.push("aside");
        }
        links
    }

    fn show_page_links(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let rest = crate::words::library().album_actions.rest.label.clone();
        let links: Vec<HeadLink> = self
            .page_links()
            .into_iter()
            .map(|link| {
                let label = match (link, self.aside_of()) {
                    ("aside", Some((kind, key))) => crate::upkeep::pages::aside_link(kind, crate::upkeep::pages::is_aside(kind, &key)),
                    _ => rest.clone(),
                };
                HeadLink { label: label.into(), ..HeadLink::default() }
            })
            .collect();
        let library = window.global::<Library>();
        library.set_page_links(ModelRc::new(VecModel::from(links)));
        let menus: std::sync::Arc<serde_json::Value> = crate::words::part("menus");
        library.set_queue_said(menus["quick"]["addToQueue"].as_str().unwrap_or("").into());
    }

    /// A link under the page's head pressed.
    fn page_link(&self, at: usize) {
        let Some(window) = self.window.upgrade() else { return };
        match self.page_links().get(at).copied() {
            Some("rest") => {
                let album = match &*self.opened.borrow() {
                    Some(Open::Album(album)) => Some(album.clone()),
                    _ => None,
                };
                if let Some(album) = album {
                    crate::album_rest::open(&window, &album);
                }
            }
            Some("aside") => {
                if let Some((kind, key)) = self.aside_of() {
                    let aside = crate::upkeep::pages::is_aside(kind, &key);
                    crate::upkeep::pages::set_kind_aside(&window, kind, &key, !aside);
                    self.show_page_links();
                }
            }
            _ => {}
        }
    }

    /// The page's songs at the end of the queue, in its order (PlayButtons' queue).
    fn queue_page(&self) {
        let Some(window) = self.window.upgrade() else { return };
        for track in self.page.shown_tracks() {
            playing::insert(&window, track, playing::Place::End);
        }
    }

    /// The page open drawn again as it is, its head said in the language in use.
    fn reopen(&self) {
        let open = self.opened.borrow().clone();
        if let Some(open) = open {
            self.open(open);
        }
    }

    fn back(&self) {
        let Some(window) = self.window.upgrade() else { return };
        *self.opened.borrow_mut() = None;
        window.global::<Library>().set_opened(Opened::default());
        self.page_cursor_gone();
        crate::lookup::album_opened(&window, None);
        self.page.set(Vec::new());
    }

    /// A song clicked on the page: on a record's, an artist's or a folder's, played as Settings ›
    /// What plays next says a click plays there (usePlayTapped's `page`); a book's and a show's
    /// parts go on as they do.
    fn tap_page(&self, at: usize) {
        let mine = matches!(&*self.opened.borrow(), Some(Open::Album(_) | Open::Artist(_) | Open::Folder(_)));
        match self.window.upgrade() {
            Some(window) if mine => playing::play_tapped(&window, self.page.shown_tracks(), at, true),
            _ => self.play_page(at),
        }
    }

    fn play_page(&self, at: usize) {
        if let Some(window) = self.window.upgrade() {
            playing::play_list(&window, self.page.shown_tracks(), at);
        }
    }

    /// The page's Play: a book carried on with where it was left, or at its first part not
    /// heard, the book's parts after it (book.tsx); anything else from its first song.
    fn play_all(&self) {
        // A show's page is its own (tapes::feeds); a book's is this one.
        if !matches!(&*self.opened.borrow(), Some(Open::Tapes(_))) {
            return self.play_page(0);
        }
        let places = tapes::places::with(|kept| kept.all().clone());
        let parts = self.page.shown_tracks();
        let next = next_to_play(&parts, &places, true).map(|next| next.id.clone());
        let at = next.and_then(|id| parts.iter().position(|part| part.id == id)).unwrap_or(0);
        if let Some(window) = self.window.upgrade() {
            playing::play_list(&window, parts, at);
        }
    }

    /// The page's songs shuffled, the queue itself in the new order (the page's shuffle).
    fn shuffle_page(&self) {
        let mut tracks = self.page.shown_tracks();
        fastrand::shuffle(&mut tracks);
        if let Some(window) = self.window.upgrade() {
            playing::play_list(&window, tracks, 0);
        }
    }

    fn read(&self, key: &str) -> Option<String> {
        let shared = self.shared.as_ref()?;
        shared.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| row.get(0)).ok()
    }

    /// Writes a setting where the phone keeps it (writeSetting).
    fn write(&self, key: &str, value: &str) {
        if let Some(shared) = &self.shared {
            let _ = shared.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            );
        }
    }
}

/// How often each song was listened to (songs::play_counts): the artists' order by listening.
fn play_counts() -> HashMap<String, i64> {
    crate::songs::play_counts()
}

/// `12 tracks` (common.tracks).
fn tracks_said(n: usize) -> String {
    crate::words::common().tracks.say(n as i64)
}

/// What a record's row in the list says under its name (BrowseRow with LibraryScreen's
/// albumHeadings): whoever it is by, how many songs, its year.
fn album_line(album: &Album) -> String {
    let detail = [Some(tracks_said(album.tracks.len())), album.year.map(|year| year.to_string())].into_iter().flatten();
    album.artist.clone().into_iter().chain(detail).collect::<Vec<_>>().join(" · ")
}

/// A row of the list of tapes as it is drawn, its cover read when shown;
/// a show's or a group of tapes' with the one it carries on with under it.
struct Drawn {
    item: Item,
    song: Song,
    cover_of: Vec<Track>,
    next: Option<Track>,
    next_song: Song,
    next_label: String,
}

/// The list of tapes.
struct Entries {
    items: RefCell<Vec<Item>>,
    drawn: RefCell<Vec<Drawn>>,
    covers: Rc<Covers>,
    notify: ModelNotify,
}

/// The tape a show or a group carries on with as its row shows it under its own (SeriesRow): how
/// long is left of it where it is begun, its length where not; and what its button says.
fn next_said(next: &Track, places: &HashMap<String, TapePlace>) -> (Song, String) {
    let place = places.get(&next.id);
    let progress = progress_of(place);
    let length = match (progress, place) {
        (Some(_), Some(place)) => tapes::left_said(place),
        _ => {
            let seconds = next.duration_sec.round() as u64;
            format!("{}:{:02}", seconds / 60, seconds % 60)
        }
    };
    let said = tapes::said();
    let label = if progress.is_some() { said.carry_on.clone() } else { said.start.clone() };
    let song = Song {
        title: next.title.as_str().into(),
        artist: SharedString::default(),
        length: length.into(),
        cover: Default::default(),
        progress: progress.unwrap_or(0.) as f32,
        ..Song::default()
    };
    (song, label)
}

impl Entries {
    /// [items] as their rows say them (BrowseRow on the phone): a show's episodes or a book's parts and how many are not
    /// begun, and the one it carries on with ([places]); a tape's artist and how far in it is.
    fn show(&self, items: Vec<Item>, places: &HashMap<String, TapePlace>) {
        let drawn = items
            .iter()
            .map(|item| {
                let mut next = None;
                let (title, detail, length, progress, cover_of): (String, String, String, f32, Vec<Track>) = match item {
                    Item::Heading(title) => (crate::words::format::upper(title), String::new(), String::new(), 0., Vec::new()),
                    // A show's newest episode not heard is what it is carried on with; a book's first part.
                    Item::Show(show, parts) => {
                        next = next_to_play(parts, places, false).cloned();
                        let line = tapes::group_line(parts, places, true);
                        (show.title.clone(), line, String::new(), 0., parts.clone())
                    }
                    Item::Tapes(group) => {
                        next = next_to_play(&group.parts, places, true).cloned();
                        let line = tapes::group_line(&group.parts, places, false);
                        (group.name.clone(), line, String::new(), 0., group.parts.clone())
                    }
                    Item::Tape(track) => {
                        let seconds = track.duration_sec.round() as u64;
                        let (length, progress) =
                            tapes::row_said(&track.id, track.duration_sec).unwrap_or_else(|| (format!("{}:{:02}", seconds / 60, seconds % 60), 0.));
                        (track.title.clone(), track.artist.clone().unwrap_or_default(), length, progress, vec![track.clone()])
                    }
                };
                let (next_song, next_label) = next.as_ref().map(|next| next_said(next, places)).unwrap_or_default();
                Drawn {
                    item: item.clone(),
                    song: Song { title: title.into(), artist: detail.into(), length: length.into(), progress, ..Song::default() },
                    cover_of: cover_of.into_iter().take(COVER_LOOKED).collect(),
                    next,
                    next_song,
                    next_label,
                }
            })
            .collect();
        *self.items.borrow_mut() = items;
        *self.drawn.borrow_mut() = drawn;
        self.notify.reset();
    }
}

impl Model for Entries {
    type Data = Entry;

    fn row_count(&self) -> usize {
        self.drawn.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Entry> {
        crate::stalls::timed("library rows drawn", || {
            let drawn = self.drawn.borrow();
            let one = drawn.get(row)?;
            if let Item::Heading(_) = one.item {
                return Some(Entry { heading: one.song.title.clone(), song: one.song.clone(), ..Entry::default() });
            }
            let mut song = one.song.clone();
            song.cover = self.covers.of_any(&one.cover_of);
            let mut next = one.next_song.clone();
            if let Some(track) = &one.next {
                next.cover = self.covers.of(track);
            }
            Some(Entry {
                heading: SharedString::default(),
                song,
                opens: !matches!(one.item, Item::Tape(_)),
                next,
                next_label: one.next_label.as_str().into(),
            })
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// What a line of the folders' tree is, for what a press on it does: a folder by its key, or a
/// song with the rest of its folder.
#[derive(Clone)]
enum Branch {
    Folder(String),
    Song { track: Track, folder: Rc<[Track]>, index: usize },
}

/// A line of the tree as it is drawn but for its covers, read when it is shown: a folder's the
/// few under it (covers_of), a song's its own.
#[derive(Clone)]
struct Twig {
    depth: usize,
    open: bool,
    title: String,
    said: String,
    covers: Vec<Track>,
}

/// The lines of the folders' tree (FolderTree's FlatList).
struct Branches {
    lines: RefCell<Vec<(Branch, Twig)>>,
    rows: Rc<Rows>,
    notify: ModelNotify,
}

impl Branches {
    /// [lines] as their rows say them: a folder its name and how many songs are under it and how
    /// many folders are in it (common.tracks · library.screen.folders).
    fn show(&self, lines: Vec<TreeLine>) {
        let words = crate::words::library();
        let mut folders: HashMap<String, Rc<[Track]>> = HashMap::new();
        let made = lines
            .into_iter()
            .map(|line| match line {
                TreeLine::Folder { node, depth, open } => {
                    let mut said = tracks_said(node.total);
                    if !node.children.is_empty() {
                        said = format!("{said} · {}", words.folders.say(node.children.len() as i64));
                    }
                    let covers = covers_of(node).into_iter().cloned().collect();
                    (Branch::Folder(node.key.clone()), Twig { depth, open, title: node.name.clone(), said, covers })
                }
                TreeLine::Track { track, folder, index, depth } => {
                    let folder = folders.entry(folder.key.clone()).or_insert_with(|| folder.tracks.clone().into()).clone();
                    let twig = Twig { depth, open: false, title: String::new(), said: String::new(), covers: Vec::new() };
                    (Branch::Song { track: track.clone(), folder, index }, twig)
                }
            })
            .collect();
        *self.lines.borrow_mut() = made;
        self.notify.reset();
    }
}

impl Model for Branches {
    type Data = TreeRow;

    fn row_count(&self) -> usize {
        self.lines.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<TreeRow> {
        let lines = self.lines.borrow();
        let (branch, twig) = lines.get(row)?;
        let covers = self.rows.covers();
        Some(match branch {
            Branch::Folder(_) => TreeRow {
                folder: true,
                depth: twig.depth as i32,
                open: twig.open,
                id: SharedString::default(),
                song: Song { title: twig.title.as_str().into(), artist: twig.said.as_str().into(), ..Song::default() },
                covers: ModelRc::new(VecModel::from(twig.covers.iter().map(|track| covers.of(track)).collect::<Vec<_>>())),
            },
            Branch::Song { track, .. } => TreeRow {
                folder: false,
                depth: twig.depth as i32,
                open: false,
                id: track.id.as_str().into(),
                song: self.rows.song_of(track),
                covers: ModelRc::default(),
            },
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// The tray alone, for a window of made-up songs (JUKEBOX_PLACEHOLDER), which has no library to
/// group.
pub fn tray(window: &AppWindow) {
    let library = window.global::<Library>();
    let words = crate::words::library();
    let said = |of: &HashMap<String, String>, key: &str| SharedString::from(of.get(key).cloned().unwrap_or_default());
    let names: Vec<SharedString> = VIEWS.iter().map(|view| said(&words.views, view)).collect();
    library.set_views(ModelRc::new(VecModel::from(names)));
    library.set_search_hint(said(&words.search_short, VIEWS[0]));
    library.set_order(SortOrder::Name.word().into());
    library.set_order_said(said(&words.sorted_by, "name"));
}

/// The Library tab's views of [rows]' library in [window]; gives back the rows of the page
/// opened over them, for what plays to mark its song there.
impl Sections {
    /// The views of [rows]' library in [window], [page] the rows of a page opened over them, the
    /// settings kept in [shared] (a test's own database where it keeps its apart).
    fn new(window: &AppWindow, rows: Rc<Rows>, page: Rc<Rows>, shared: Option<Connection>) -> Sections {
        let covers = rows.covers();
        Sections {
            window: window.as_weak(),
            rows: rows.clone(),
            page,
            covers: covers.clone(),
            shared,
            view: Cell::new(View::Tracks),
            artist_sort: Cell::new(ArtistSort::Name),
            folder_sort: Cell::new(FolderSort::Name),
            tape_sort: Cell::new(TapeSort::Played),
            tape_filter: Cell::new(TapeFilter::All),
            tape_offered: RefCell::default(),
            grouped: RefCell::new(Grouped::default()),
            albums: RefCell::new(Vec::new()),
            artists: RefCell::new(Vec::new()),
            folders: RefCell::new(Vec::new()),
            walls: std::array::from_fn(|_| Rc::new(Wall::new(rows.clone(), covers.clone()))),
            wall_shown: Cell::new(None),
            wall_size: Cell::new((0., 0., 0.)),
            pinch: Cell::new(None),
            lined: Cell::new(None),
            wheel: Cell::new(Wheel::default()),
            rack: Cell::new(true),
            rack_sort: Cell::new(crate::flow::RackSort::Colour),
            placeholder: RefCell::new(None),
            entries: Rc::new(Entries { items: RefCell::new(Vec::new()), drawn: RefCell::new(Vec::new()), covers, notify: ModelNotify::default() }),
            opened: RefCell::new(None),
            places_shown: Cell::new(0),
            playing_shown: RefCell::new((None, false)),
            tree_look: Cell::new(false),
            map_look: Cell::new(false),
            bookcase: Cell::new(false),
            shelf_places: RefCell::new(HashMap::new()),
            shelf_chips: RefCell::new(Vec::new()),
            track_look: Cell::new(crate::shelves::TrackLook::List),
            open_folders: RefCell::new(Default::default()),
            tree: RefCell::new(Vec::new()),
            tree_searched: Cell::new(false),
            branches: Rc::new(Branches { lines: RefCell::new(Vec::new()), rows, notify: ModelNotify::default() }),
        }
    }
}

/// JUKEBOX_PLACEHOLDER=1's made-up [songs] as the Library's songs, their list and their walls
/// (JUKEBOX_ZOOM), nothing read from the settings nor written to them.
pub fn show_placeholder(window: &AppWindow, songs: Vec<Song>) {
    tray(window);
    let rows = Rc::new(Rows::plain(Rc::new(crate::songs::Covers::new(crate::playing::cache_folder()))));
    let page = Rc::new(Rows::plain(rows.covers()));
    let sections = Rc::new(Sections::new(window, rows, page, None));
    // JUKEBOX_SHELVES=1: the songs with shelves of them over the list, for pictures of the look.
    if std::env::var("JUKEBOX_SHELVES").as_deref() == Ok("1") {
        crate::shelves::show_placeholder(window, &songs);
    }
    *sections.placeholder.borrow_mut() = Some(songs);
    sections.view.set(View::at(std::env::var("JUKEBOX_VIEW").ok().and_then(|s| s.parse().ok()).unwrap_or(0)));
    for (walled, _) in WALLED {
        if let Some(wall) = sections.wall_of(walled) {
            wall.zoom.set(as_zoom(std::env::var("JUKEBOX_ZOOM").ok().as_deref()));
        }
    }
    wire_wall(&window.global::<Library>(), &sections);
    sections.refresh();
    SECTIONS.with(|kept| *kept.borrow_mut() = Some(sections));
}

pub fn show(window: &AppWindow, rows: Rc<Rows>) -> Rc<Rows> {
    tray(window);
    let page = Rc::new(Rows::plain(rows.covers()));
    crate::flow::rack::show(window, rows.covers());
    let sections = Rc::new(Sections::new(window, rows.clone(), page.clone(), db::open(&crate::settings::database()).ok()));
    // The view and the orders last chosen, as the phone keeps them.
    let remembered = sections.read(VIEW_SETTING).unwrap_or_default();
    let mut view = View::ALL.into_iter().find(|v| v.word() == remembered).unwrap_or(View::Tracks);
    // JUKEBOX_VIEW=<0–4> opens another view, for pictures of it.
    if let Some(at) = std::env::var("JUKEBOX_VIEW").ok().and_then(|s| s.parse().ok()) {
        view = View::at(at);
    }
    sections.view.set(view);
    if let Some(order) = sections.read(SORT_SETTING) {
        rows.set_order(SortOrder::from_word(&order));
    }
    sections.artist_sort.set(ArtistSort::from_word(&sections.read(ARTIST_SORT_SETTING).unwrap_or_default()));
    sections.folder_sort.set(FolderSort::from_word(&sections.read(FOLDER_SORT_SETTING).unwrap_or_default()));
    sections.tape_sort.set(TapeSort::from_word(&sections.read(TAPE_SORT_SETTING).unwrap_or_default()));
    sections.tape_filter.set(TapeFilter::from_word(sections.read(TAPE_FILTER_SETTING).as_deref()));
    // Each view's level as the phone keeps it; JUKEBOX_ZOOM=<-3–5> pinches every view out to
    // another, for pictures of it.
    for (walled, _) in WALLED {
        let kept = std::env::var("JUKEBOX_ZOOM").ok().or_else(|| zoom_setting(walled).and_then(|key| sections.read(&key)));
        if let Some(wall) = sections.wall_of(walled) {
            wall.zoom.set(as_zoom(kept.as_deref()));
        }
    }
    // The records as a rack or not, as the phone keeps it sideways (rackWanted: on unless turned
    // off); JUKEBOX_RACK=0|1 the other way, for pictures.
    let racked = std::env::var("JUKEBOX_RACK").ok().map(|on| on != "0").unwrap_or(sections.read(crate::flow::RACK_SETTING).as_deref() != Some("false"));
    sections.rack.set(racked);
    sections.rack_sort.set(crate::flow::RackSort::from_word(sections.read(crate::flow::RACK_SORT_SETTING).as_deref()));
    // The folders' look and the folders laid open in their tree, as the phone keeps them.
    sections.tree_look.set(sections.read(folder_tree::LOOK_SETTING).as_deref() == Some("tree"));
    sections.map_look.set(sections.read(crate::artist_map::LOOK_SETTING).as_deref() == Some("map"));
    // JUKEBOX_BOOKCASE=1 for a picture of it.
    let shelved_tapes = std::env::var("JUKEBOX_BOOKCASE").ok().map(|on| if on == "0" { "list".into() } else { "bookcase".into() });
    sections.bookcase.set(shelved_tapes.or_else(|| sections.read(TAPE_LOOK_SETTING)).as_deref() == Some("bookcase"));
    // The songs' look, as the phone keeps it; JUKEBOX_SHELVES=0|1 the other way, for pictures.
    let shelved = std::env::var("JUKEBOX_SHELVES").ok().map(|on| if on == "0" { "list".to_string() } else { "shelves".to_string() });
    sections.track_look.set(crate::shelves::as_track_look(shelved.or_else(|| sections.read(crate::shelves::LOOK_SETTING)).as_deref()));
    crate::shelves::attach(window, rows.covers());
    *sections.open_folders.borrow_mut() = folder_tree::read_open(sections.read(folder_tree::OPEN_SETTING).as_deref());

    let library = window.global::<Library>();
    library.set_entries(ModelRc::from(sections.entries.clone()));
    library.set_page_songs(ModelRc::from(page.clone()));
    let tree = window.global::<FolderTree>();
    tree.set_lines(ModelRc::from(sections.branches.clone()));

    // The songs sorted, searched or read again: their wall with them.
    let changed = Rc::downgrade(&sections);
    rows.on_changed(move || {
        if let Some(sections) = changed.upgrade() {
            if sections.view.get() == View::Tracks {
                sections.refresh();
            }
        }
    });
    let read = Rc::downgrade(&sections);
    rows.on_read(move || {
        if let Some(sections) = read.upgrade() {
            sections.read_again();
        }
    });
    // In a language chosen: the tray, and the view grouped again (its unknown artist is said
    // in it), with the page open over it.
    let spoken = Rc::downgrade(&sections);
    crate::words::when_changed(move || {
        let Some(sections) = spoken.upgrade() else { return };
        if let Some(window) = sections.window.upgrade() {
            tray(&window);
        }
        sections.read_again();
        sections.reopen();
    });
    let on = |work: fn(&Sections)| {
        let weak = Rc::downgrade(&sections);
        move || {
            if let Some(sections) = weak.upgrade() {
                work(&sections);
            }
        }
    };
    let on_at = |work: fn(&Sections, usize)| {
        let weak = Rc::downgrade(&sections);
        move |at: i32| {
            if let Some(sections) = weak.upgrade() {
                work(&sections, at.max(0) as usize);
            }
        }
    };
    let chosen = Rc::downgrade(&sections);
    library.on_choose_view(move |at| {
        if let Some(sections) = chosen.upgrade() {
            sections.choose_view(at);
        }
    });
    let searched = Rc::downgrade(&sections);
    window.on_search(move |query| {
        if let Some(sections) = searched.upgrade() {
            sections.search(&query);
        }
    });
    window.on_next_order(on(Sections::next_order));
    library.on_open_wall(on_at(Sections::open_wall));
    let asked = Rc::downgrade(&sections);
    library.on_album_menu(move |at, x, y| {
        let Some(sections) = asked.upgrade() else { return };
        let Some(window) = sections.window.upgrade() else { return };
        let at = at.max(0) as usize;
        if let Some(album) = sections.album_at(at) {
            crate::album_menu::open(&window, album, Some(at), "wall", (x, y));
        }
    });
    let asked = Rc::downgrade(&sections);
    library.on_play_group(move |at, song| {
        let Some(sections) = asked.upgrade() else { return };
        let Some(window) = sections.window.upgrade() else { return };
        let songs = sections.record_songs(at.max(0) as usize);
        if !songs.is_empty() {
            playing::play_tapped(&window, songs, song.max(0) as usize, true);
        }
    });
    library.on_page_link(on_at(Sections::page_link));
    library.on_queue_all(on(Sections::queue_page));
    library.on_open_entry(on_at(Sections::open_entry));
    library.on_play_entry(on_at(Sections::play_entry));
    library.on_play_page(on_at(Sections::tap_page));
    library.on_back(on(Sections::back));
    library.on_play_all(on(Sections::play_all));
    library.on_play_entry_next(on_at(Sections::play_entry_next));
    library.on_choose_tape_filter(on_at(Sections::choose_tape_filter));
    library.on_shuffle_all(on(Sections::shuffle_page));
    wire_wall(&library, &sections);
    zoom_by_wheel(window, Rc::downgrade(&sections));
    library.on_step_look(on(Sections::step_look));
    // The bookcase (TapeShelves): its things pressed, held, carried on with; its parts chosen;
    // laid out again at the width it has.
    let book = window.global::<crate::Bookcase>();
    book.on_pressed(|line, at| shelf_pressed(line as usize, at as usize));
    book.on_carry(|line, at| shelf_carried(line as usize, at as usize));
    book.on_chip(on_at(Sections::choose_tape_filter));
    let weak = window.as_weak();
    book.on_held(move |line, at, x, y| {
        if let Some(window) = weak.upgrade() {
            window.global::<crate::SongMenu>().invoke_ask(format!("bookcase:{line}").into(), at, x, y);
        }
    });
    let weak = window.as_weak();
    book.on_sized(move |width| {
        let Some(window) = weak.upgrade() else { return };
        with_sections(|sections| {
            crate::tapes::bookcase::sized(&window, width, &sections.shelf_places.borrow(), &sections.shelf_chips.borrow());
        });
    });
    tree.on_pressed(on_at(Sections::press_tree));
    tree.on_held(on_at(Sections::hold_tree));
    sections.refresh();
    // JUKEBOX_OPEN=<n> opens the n-th of the view shown (a record, an artist, a folder, a book),
    // for pictures of a page.
    if let Some(at) = std::env::var("JUKEBOX_OPEN").ok().and_then(|s| s.parse().ok()) {
        if sections.view.get() == View::Tapes { sections.open_entry(at) } else { sections.open_wall(at) }
    }
    // Kept for as long as the window: its callbacks hold it only weakly.
    SECTIONS.with(|kept| *kept.borrow_mut() = Some(sections));
    page
}

/// The wall's measure kept to its width, its covers found by where a press lands across a dense
/// line, and a pinch stepping its level.
fn wire_wall(library: &Library, sections: &Rc<Sections>) {
    let sized = Rc::downgrade(sections);
    library.on_wall_sized(move |width, height, below| {
        if let Some(sections) = sized.upgrade() {
            // Its size, or the screen's pixels to the window's unit (another screen), which the
            // covers are made at.
            let resized = sections.wall_size.replace((width, height, below)) != (width, height, below);
            if resized || sections.wall().is_some_and(|wall| wall.side.get() != sections.cover_side()) {
                sections.measured();
            }
        }
    });
    // The shelves over the songs grown, shrunk, come or gone: the lines laid out under them again.
    let headed = Rc::downgrade(sections);
    library.on_wall_headed(move || {
        if let Some(sections) = headed.upgrade() {
            sections.measured();
        }
    });
    let scrolled = Rc::downgrade(sections);
    library.on_wall_scrolled(move || {
        if let Some(sections) = scrolled.upgrade() {
            sections.wall_moved();
        }
    });
    let across = Rc::downgrade(sections);
    library.on_wall_cell_at(move |x| across.upgrade().map_or(0, |sections| wall_cell_at(&sections.measure(), x) as i32));
    let pinched = Rc::downgrade(sections);
    library.on_pinch_started(move |x, y| {
        if let Some(sections) = pinched.upgrade() {
            sections.pinch.set(Some(Pinch::start(1.)));
            sections.lined.set(Some((sections.entry_at(x, y), y)));
        }
    });
    let pinching = Rc::downgrade(sections);
    library.on_pinched(move |scale, x, y| {
        let Some(sections) = pinching.upgrade() else { return };
        let Some(mut pinch) = sections.pinch.get() else { return };
        if let Some(level) = pinch.update(scale, sections.zoom()) {
            let (entry, at) = sections.lined.get().unwrap_or_else(|| (sections.entry_at(x, y), y));
            sections.zoom_keeping(level, entry, at);
        }
        sections.pinch.set(Some(pinch));
    });
}

/// Ctrl and the wheel over the window while the songs, the records, the artists or the folders
/// are shown (no page open over them): a level for each notch, about the middle of the wall (the
/// phone's pinch; a page is made larger in a browser the same way); over the rack, the rack seen
/// from further off or nearer (its own pinch). Read from winit before Slint has the wheel, which a list under the
/// pointer would otherwise take to scroll by.
fn zoom_by_wheel(window: &AppWindow, sections: std::rc::Weak<Sections>) {
    use slint::winit_030::{EventResult, winit::event::MouseScrollDelta, winit::event::WindowEvent};
    let control = Cell::new(false);
    let weak = window.as_weak();
    crate::winit_events::listen(window, move |event| {
        match event {
            WindowEvent::ModifiersChanged(modifiers) => control.set(modifiers.state().control_key()),
            WindowEvent::MouseWheel { delta, .. } if control.get() => {
                let (Some(sections), Some(window)) = (sections.upgrade(), weak.upgrade()) else { return EventResult::Propagate };
                if window.get_tab() != 0 || sections.wall().is_none() || sections.opened.borrow().is_some() {
                    return EventResult::Propagate;
                }
                // A notch is a line; a touchpad's pixels a line for every sixty, as Slint's own
                // wheel counts them.
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => *lines,
                    MouseScrollDelta::PixelDelta(pixels) => (pixels.y / window.window().scale_factor() as f64 / 60.) as f32,
                };
                if sections.racked() {
                    crate::flow::rack::seen_from(notches);
                } else {
                    sections.wheel_turned(notches);
                }
                return EventResult::PreventDefault;
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

/// The shows followed or their pictures changed: the Tapes view shown again where it is shown.
pub fn places_moved_now() {
    with_sections(|sections| {
        if sections.view.get() == View::Tapes && sections.opened.borrow().is_none() {
            sections.refresh();
        }
    });
}

/// A thing on the bookcase pressed (TapeShelves' press): a show opens its page, a book or a
/// folder its own, a tape on its own plays with its record after it.
fn shelf_pressed(line: usize, at: usize) {
    let Some((row, _)) = crate::tapes::bookcase::thing_at(line, at) else { return };
    with_sections(|sections| match row {
        TapeRow::Show(show, _) => {
            if let Some(window) = sections.window.upgrade() {
                crate::tapes::feeds::open_show(&window, &show.feed_url);
            }
        }
        TapeRow::Group(group) if group.folder.is_some() && group.kind != tapes::Kind::Single => sections.open(Open::Tapes(group)),
        TapeRow::Group(group) => {
            if let Some(first) = group.parts.first() {
                sections.play_tape(first, false);
            }
        }
        TapeRow::Tape(track) => sections.play_tape(&track, false),
        TapeRow::Heading(_) => {}
    });
}

/// A book's or a show's button: the part it was left at played, or paused where one of its parts
/// is playing (carryOnShelf).
fn shelf_carried(line: usize, at: usize) {
    with_sections(|sections| {
        let Some(window) = sections.window.upgrade() else { return };
        if let Some((_, tracks)) = crate::tapes::bookcase::thing_at(line, at)
            && playing::playing_one_of(&tracks)
        {
            playing::set_playing(&window, !playing::is_playing());
            return;
        }
        let places = sections.shelf_places.borrow().clone();
        if let Some((track, show)) = crate::tapes::bookcase::carried_on(line, at, &places) {
            sections.play_tape(&track, show);
        }
    });
}

/// The tape on its own on the bookcase at [line], [at], for its menu.
pub fn shelf_track(line: usize, at: usize) -> Option<Track> {
    match crate::tapes::bookcase::thing_at(line, at)? {
        (TapeRow::Tape(track), _) => Some(track),
        _ => None,
    }
}

/// The places of the tapes have moved: what shows them shown again (Sections::places_moved).
/// The song in the player and whether it sounds, as the player last showed them: the Tapes view
/// drawn again where they changed, for its buttons to say Pause or Continue as it is.
pub fn playing_is(id: Option<String>, playing: bool) {
    SECTIONS.with(|kept| {
        if let Some(sections) = kept.borrow().as_ref() {
            let now = (id, playing);
            if *sections.playing_shown.borrow() != now {
                *sections.playing_shown.borrow_mut() = now;
                if sections.view.get() == View::Tapes && sections.opened.borrow().is_none() {
                    sections.refresh();
                }
            }
        }
    });
}

pub fn places_moved() {
    SECTIONS.with(|kept| {
        if let Some(sections) = kept.borrow().as_ref() {
            sections.places_moved();
        }
    });
}

thread_local! {
    static SECTIONS: RefCell<Option<Rc<Sections>>> = const { RefCell::new(None) };
}

/// The arrows on the Library's wall or list (src/keys.rs): [across] entries, [down] rows, or to
/// its first or last ([end]); whether the Library took them.
pub fn cursor_step(across: i32, down: i32, end: Option<bool>) -> bool {
    with_sections(|sections| sections.page_cursor_moved(across + down, end).unwrap_or_else(|| sections.cursor_moved(across, down, end))).unwrap_or(false)
}

/// Enter on the Library's wall or list: whether there was a place to press.
pub fn cursor_enter() -> bool {
    with_sections(|sections| sections.page_cursor_entered().unwrap_or_else(|| sections.cursor_entered())).unwrap_or(false)
}

thread_local! {
    /// The keyboard's row on the page open over the Library's view (the
    /// keyboard on a record's page as in the list).
    static PAGE_CURSOR: Cell<Option<usize>> = const { Cell::new(None) };
}

impl Sections {
    /// Whether the keyboard has the page open to go along: the Library in front with a page
    /// open, nothing over it.
    fn page_keyed(&self, window: &AppWindow) -> bool {
        window.get_tab() == 0 && !window.get_player_open() && self.opened.borrow().is_some() && !window.global::<crate::AlbumRest>().get_page()
    }

    /// The keyboard's row on the page moved [by] rows, or to the first or last ([end]): None
    /// where the keyboard has no page to go along, for the view's own.
    fn page_cursor_moved(&self, by: i32, end: Option<bool>) -> Option<bool> {
        let window = self.window.upgrade()?;
        if !self.page_keyed(&window) {
            return None;
        }
        let count = self.page.shown_tracks().len();
        if count == 0 {
            return Some(false);
        }
        let at = match (PAGE_CURSOR.with(Cell::get), end) {
            (_, Some(last)) => if last { count - 1 } else { 0 },
            (Some(at), None) => (at as i64 + by as i64).clamp(0, count as i64 - 1) as usize,
            (None, None) => 0,
        };
        PAGE_CURSOR.with(|cursor| cursor.set(Some(at)));
        window.global::<Library>().set_page_cursor(at as i32);
        Some(true)
    }

    /// Enter on the page's keyboard row: its song played as a click plays it.
    fn page_cursor_entered(&self) -> Option<bool> {
        let window = self.window.upgrade()?;
        if !self.page_keyed(&window) {
            return None;
        }
        let at = PAGE_CURSOR.with(Cell::get)?;
        self.tap_page(at);
        Some(true)
    }

    /// The page's keyboard row let go of: another page, or none.
    fn page_cursor_gone(&self) {
        PAGE_CURSOR.with(|cursor| cursor.set(None));
        if let Some(window) = self.window.upgrade() {
            window.global::<Library>().set_page_cursor(-1);
        }
    }
}

fn with_sections<T>(work: impl FnOnce(&Sections) -> T) -> Option<T> {
    SECTIONS.with(|kept| kept.borrow().as_ref().map(|sections| work(sections)))
}

/// The song on row [row] of a list of the Library tab, for its menu (menu.rs): `tracks` the
/// songs, `entries` the tapes on their own among the tapes, `page` the page opened.
pub fn track_at(list: &str, row: usize) -> Option<Track> {
    with_sections(|sections| match list {
        "tracks" => sections.rows.shown_tracks().into_iter().nth(row),
        // A cover on a shelf over the songs: `shelf:<n>`, its place on it.
        // A tape on its own on the bookcase: `bookcase:<line>`, its place on the plank.
        _ if list.starts_with("bookcase:") => list["bookcase:".len()..].parse().ok().and_then(|line| shelf_track(line, row)),
        _ if list.starts_with("shelf:") => list["shelf:".len()..].parse().ok().and_then(|shelf| crate::shelves::track_at(shelf, row)),
        // A song of a record beside its cover in Albums: `group:<n>`, the record's place.
        _ if list.starts_with("group:") => list["group:".len()..].parse().ok().and_then(|at| sections.record_songs(at).into_iter().nth(row)),
        "page" => sections.page.shown_tracks().into_iter().nth(row),
        // The songs of the record in front of the rack, under it.
        "front" => crate::flow::front::track_at(row),
        "entries" => match sections.entries.items.borrow().get(row) {
            Some(Item::Tape(track)) => Some(track.clone()),
            _ => None,
        },
        "tree" => match sections.branches.lines.borrow().get(row) {
            Some((Branch::Song { track, .. }, _)) => Some(track.clone()),
            _ => None,
        },
        _ => None,
    })
    .flatten()
}

/// Whether [track] is a tape, whose menu is a tape's (TAPE_MENU).
pub fn is_tape(track: &Track) -> bool {
    with_sections(|sections| library::is_tape(&track.folder, &sections.rows.root())).unwrap_or(false)
}

/// Who [track] names, as its menu leads to them (ArtistLinks' namesIn): the names its credit is
/// read as, the whole credit where it reads as nobody, none where it says nobody.
pub fn names_of(track: &Track) -> Vec<String> {
    let Some(credit) = track.artist.as_deref().map(str::trim).filter(|c| !c.is_empty()) else { return Vec::new() };
    let verdicts = with_sections(|sections| sections.shared.as_ref().map(Verdicts::read)).flatten().unwrap_or_default();
    let names: Vec<String> =
        crate::credit::names_on(Some(credit), None, &verdicts).into_iter().filter(|n| !fold_for_match(n).is_empty()).collect();
    if names.is_empty() { vec![credit.to_string()] } else { names }
}

/// The page that would be gone to from [track]'s menu is the one open, where the way to it would
/// lead to itself (WITHOUT_ALBUM): its record's, or the folder of tapes it is in.
pub fn on_its_page(track: &Track) -> (bool, bool) {
    with_sections(|sections| match &*sections.opened.borrow() {
        Some(Open::Album(album)) => (album.tracks.iter().any(|t| t.id == track.id), false),
        Some(Open::Folder(folder)) => (false, folder.tracks.iter().any(|t| t.id == track.id)),
        Some(Open::Tapes(group)) => (false, group.parts.iter().any(|t| t.id == track.id)),
        _ => (false, false),
    })
    .unwrap_or((false, false))
}

/// The colours of the records' covers read: the rack put in order again where it is shown.
fn colours_read() {
    with_sections(|sections| {
        if sections.view.get() == View::Albums && sections.rack.get() {
            sections.refresh();
        }
    });
}

/// The colours of [albums]' covers asked for again, the records having changed while they were
/// read.
pub fn colours_wanted(albums: Vec<Album>) {
    with_sections(|sections| crate::flow::colours::read_all(&albums, &sections.covers, colours_read));
}

/// Opens the page of [album], whole as the library has it (the rack's record in front: a search
/// narrows the rack, not the record opened from it).
pub fn open_record(album: Album) {
    with_sections(|sections| {
        let whole = sections.albums().iter().find(|a| a.key == album.key).cloned().unwrap_or(album);
        sections.open(Open::Album(whole));
    });
}

/// Opens the page of the record [track] is on, whole (its menu's Go to album).
pub fn go_to_album(track: &Track) {
    with_sections(|sections| {
        let album = sections.albums().iter().find(|a| a.tracks.iter().any(|t| t.id == track.id)).cloned();
        if let Some(album) = album {
            sections.open(Open::Album(album));
        }
    });
}

/// The artist named [name] in the library, by the name folded (the player column's Artist tab).
pub fn artist_named(name: &str) -> Option<Artist> {
    let folded = fold_for_match(name);
    with_sections(|sections| sections.all_artists().iter().find(|a| fold_for_match(&a.name) == folded).map(|artist| (**artist).clone())).flatten()
}

/// Opens the page of the artist named [name] (ArtistLinks: by the name folded).
/// The page open sorted again as its table's heads now say.
pub fn page_sorted_again() {
    with_sections(Sections::reopen);
}

/// The page of the artist keyed [key] opened (the artists' map's Open).
pub fn open_artist(key: &str) {
    with_sections(|sections| {
        let artist = sections.all_artists().iter().find(|a| a.key == key).cloned();
        if let Some(artist) = artist {
            sections.open(Open::Artist((*artist).clone()));
        }
    });
}

pub fn go_to_artist(name: &str) {
    let folded = fold_for_match(name);
    with_sections(|sections| {
        // From the artist's own page, nowhere: it is there.
        if let Some(Open::Artist(open)) = &*sections.opened.borrow() {
            if fold_for_match(&open.name) == folded {
                return;
            }
        }
        let artist = sections.all_artists().iter().find(|a| fold_for_match(&a.name) == folded).cloned();
        if let Some(artist) = artist {
            sections.open(Open::Artist((*artist).clone()));
        }
    });
}

/// Opens the folder the tape [track] is in, everything in it (a tape's Open its folder).
pub fn go_to_folder(track: &Track) {
    with_sections(|sections| {
        let here: Vec<Track> = sections.tapes().into_iter().filter(|t| t.folder == track.folder).collect();
        if let Some(folder) = folders_of(&here, &sections.rows.root()).into_iter().next() {
            sections.open(Open::Folder(folder));
        }
    });
}

/// [track] as a row draws it, its cover read: the top of its menu.
pub fn song_of(track: &Track) -> Song {
    with_sections(|sections| sections.rows.song_of(track)).unwrap_or_default()
}

/// The songs a row of a list of the Library tab stands for, to be chosen (src/selection): a song's
/// row its song (`tracks`), a record's, an artist's or a folder's on its wall (`wall`) all of
/// theirs as the row shows them.
/// The songs of the record at [at] of the Albums list, beside its cover, in its order.
pub fn group_songs(at: usize) -> Vec<Track> {
    with_sections(|sections| sections.record_songs(at)).unwrap_or_default()
}

pub fn songs_at(list: &str, row: usize) -> Vec<Track> {
    with_sections(|sections| match list {
        "tracks" => sections.rows.shown_tracks().into_iter().nth(row).into_iter().collect(),
        "wall" => sections.wall().map(|wall| wall.shown.borrow().songs(row)).unwrap_or_default(),
        "rack" => crate::flow::rack::songs_at(row),
        _ => Vec::new(),
    })
    .unwrap_or_default()
}

/// The songs the view shows, in its order, each once (a song under two artists among them): what
/// Select all chooses and the order what is chosen is queued in (the phone's `shown`, `chosen`);
/// nothing among the tapes.
pub fn songs_shown() -> Vec<Track> {
    with_sections(|sections| {
        let groups: Vec<Track> = match sections.view.get() {
            View::Tracks => return sections.rows.shown_tracks(),
            View::Tapes => Vec::new(),
            View::Albums => sections.albums.borrow().iter().flat_map(|album| album.tracks.clone()).collect(),
            View::Artists => sections.artists.borrow().iter().flat_map(|artist| artist.tracks.clone()).collect(),
            View::Folders => sections.folders.borrow().iter().flat_map(|folder| folder.tracks.clone()).collect(),
        };
        let mut seen = std::collections::HashSet::new();
        groups.into_iter().filter(|track| seen.insert(track.id.clone())).collect()
    })
    .unwrap_or_default()
}

/// The library's songs, the tapes left out.
pub fn music() -> Vec<Track> {
    with_sections(Sections::music).unwrap_or_default()
}

/// Whether the view shown is one songs are chosen in (all but the tapes).
/// The songs of the page open over the Library's view (a record's, an artist's, a folder's), in
/// its order, for choosing among them (choosing everywhere).
pub fn page_songs() -> Vec<Track> {
    with_sections(|sections| sections.page.shown_tracks()).unwrap_or_default()
}

pub fn view_chooses() -> bool {
    with_sections(|sections| sections.view.get() != View::Tapes).unwrap_or(false)
}

/// Songs trimmed, or whole again: what says how long many of them play for together said again,
/// the open page's line and the folders' tree.
pub fn trims_changed() {
    let songs = page_songs();
    with_sections(|sections| {
        if let Some(window) = sections.window.upgrade() {
            let library = window.global::<Library>();
            let opened = library.get_opened();
            if opened.open {
                library.set_opened(Opened { line: songs_line(&songs).into(), ..opened });
            }
        }
        if sections.view.get() == View::Folders {
            sections.refresh();
        }
    });
}

/// How many songs there are and how long they play for together, as a page's head says it.
fn songs_line(tracks: &[Track]) -> String {
    let total: f64 = tracks.iter().map(crate::trim::length_of).sum();
    if total > 0. { format!("{} · {}", tracks_said(tracks.len()), crate::words::duration(total)) } else { tracks_said(tracks.len()) }
}

/// What is chosen has changed ([changed] the songs ticked or let go): the rows that show it drawn
/// again.
pub fn ticks_changed(changed: &std::collections::HashSet<String>) {
    with_sections(|sections| {
        sections.rows.ticks_changed(changed);
        sections.page.ticks_changed(changed);
        if let Some(wall) = sections.wall() {
            wall.notify.reset();
        }
    });
}

#[cfg(test)]
#[path = "sections_zoom_tests.rs"]
pub(crate) mod zoom_tests;
