//! The Lists tab in the window, as the phone's PlaylistsScreen works it out: the lists read on
//! each visit, each counted and timed against the library as it is now (a member whose file is
//! not here is kept in the list and left out of what is shown), Favorites and the pinned ones
//! first, the rest in the order chosen; a list opened on its page, played from there or from
//! its row, which brings it to the top of the tab as on the phone.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use slint::{ComponentHandle, Image, ModelRc, VecModel};

use super::auto::{AUTO_LISTS, AutoList, auto_list_track_ids};
use super::order::{ListOrder, order_lists};
use super::members::smart_tracks;
use super::smart;
use super::store::{self, List};
use crate::library::{self, Cache, Track};
use crate::songs::{Covers, Rows};
use crate::{AppWindow, ButtonKind, CardAction, FootBarData, ListArtData, ListEntry, Lists, Opened, covers, db, places, text};

/// The order the tab puts the lists in, kept between visits (listsOrder).
const ORDER_SETTING: &str = "lists:order";
/// Whether Favorites is among the lists; Settings can take it out (favoritesShown).
const FAVORITES_SHOWN: &str = "lists:favoritesShown";
/// How many covers a square holds.
const COVER_TRACKS: usize = 4;
/// Favorites' sign among ListSigns; the lists made from listening follow it in their order.
const HEART: i32 = 0;
/// How many pixels across a list's chosen picture is kept at: its head's cover (HEAD_COVER) on
/// a screen drawn at twice the app's measures.
const CHOSEN_PICTURE: u32 = 256;

/// One of what the tab shows: a list people made, or one made from listening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Entry {
    List(i64),
    Auto(AutoList),
}

pub(super) struct Tab {
    window: slint::Weak<AppWindow>,
    /// The small covers of songs, the library's own.
    covers: Rc<Covers>,
    library: Vec<Track>,
    lists: Vec<List>,
    /// Each list's songs as the library has them, in its order, by their place in the library;
    /// and how many of its members are not here. A list with no members kept has none.
    songs: HashMap<i64, Vec<usize>>,
    away: HashMap<i64, usize>,
    auto_songs: HashMap<usize, Vec<usize>>,
    query: String,
    view: i32,
    order: ListOrder,
    /// What the rows show now, in their order.
    shown: Vec<Entry>,
    /// The list open, and its songs.
    open: Option<(Entry, Rc<Rows>)>,
    /// Whether the tab has been shown since the app started.
    visited: bool,
    /// The chosen pictures read, by where they are.
    chosen: HashMap<String, Option<Image>>,
    /// Where the music is, which tells its tapes.
    root: String,
    /// The lists not pinned, in the order shown, for an order of somebody's own to be moved in.
    unpinned: Vec<i64>,
    /// Whether lists are being chosen, and which are (by id, in the order they were ticked).
    ticking: bool,
    picked: Vec<i64>,
    /// What the links under the head of the list open do, in their order.
    links: Vec<&'static str>,
}

/// The lists and what each holds, as a visit of the tab reads them (read_all): on any thread.
pub(super) struct Read {
    library: Vec<Track>,
    root: String,
    order: ListOrder,
    lists: Vec<List>,
    songs: HashMap<i64, Vec<usize>>,
    away: HashMap<i64, usize>,
    auto_songs: HashMap<usize, Vec<usize>>,
}

/// How many readings of the lists have been asked for in the background: only the latest asked
/// is shown (visit_soon).
static READING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The library, the lists and each one's songs read from the database: the songs of a list by
/// their place in the library, how many of a list's members are not here, the lists made from
/// listening; on any thread.
fn read_all() -> Option<Read> {
    let shared = db::open(&places::database()).ok()?;
    let library = Cache::open(&places::library_cache()).and_then(|cache| cache.tracks()).unwrap_or_default();
    let root = places::root(&shared);
    let order = store::setting(&shared, ORDER_SETTING).and_then(|key| ListOrder::of_key(&key)).unwrap_or(ListOrder::Played);
    let lists = store::lists(&shared).unwrap_or_default();
    let by_id: HashMap<&str, usize> = library.iter().enumerate().map(|(at, track)| (track.id.as_str(), at)).collect();
    let here = |ids: &[String]| -> Vec<usize> { ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect() };
    let members = store::members(&shared).unwrap_or_default();
    let now = library::now_ms();
    // The songs, the tapes left out, as a smart list's rules ask about them: read once for all of them.
    let music_tracks: Vec<&Track> = library.iter().filter(|track| !library::is_tape(&track.folder, &root)).collect();
    let asked = lists.iter().any(List::smart).then(|| smart_tracks(&shared, &music_tracks));
    let mut songs = HashMap::new();
    let mut away = HashMap::new();
    for list in &lists {
        let ids = if list.smart() {
            let Some((tracks, stats)) = &asked else { continue };
            let rules = smart::read_smart_rules(list.rules.as_deref());
            smart::smart_list_ids(tracks, &rules, stats, now, &mut smart::coin())
        } else if let Some(tag) = &list.tag {
            store::tagged(&shared, tag).unwrap_or_default()
        } else {
            // A list with no members kept has none to count: its stored count stands.
            let Some(ids) = members.get(&list.id) else { continue };
            ids.clone()
        };
        let present = here(&ids);
        if !list.smart() && list.tag.is_none() {
            away.insert(list.id, ids.len() - present.len());
        }
        songs.insert(list.id, present);
    }
    let music: Vec<String> = music_tracks.iter().map(|track| track.id.clone()).collect();
    let auto_songs = AUTO_LISTS
        .iter()
        .enumerate()
        .map(|(at, &auto)| (at, here(&auto_list_track_ids(&shared, auto, now, &music).unwrap_or_default())))
        .collect();
    drop(music_tracks);
    Some(Read { library, root, order, lists, songs, away, auto_songs })
}

thread_local! {
    static TAB: RefCell<Option<Tab>> = const { RefCell::new(None) };
}

pub(super) fn with_tab<T>(work: impl FnOnce(&mut Tab) -> T) -> Option<T> {
    TAB.with(|tab| tab.borrow_mut().as_mut().map(work))
}

/// The tab's side in [window]: what it shows, read each time the tab is shown, and what its
/// rows, its bar and a list's page are pressed for; its covers drawn from [covers].
pub fn attach(window: &AppWindow, covers: Rc<Covers>) {
    TAB.with(|tab| {
        *tab.borrow_mut() = Some(Tab {
            window: window.as_weak(),
            covers,
            library: Vec::new(),
            lists: Vec::new(),
            songs: HashMap::new(),
            away: HashMap::new(),
            auto_songs: HashMap::new(),
            query: String::new(),
            view: 0,
            order: ListOrder::Played,
            shown: Vec::new(),
            open: None,
            visited: false,
            chosen: HashMap::new(),
            root: String::new(),
            unpinned: Vec::new(),
            ticking: false,
            picked: Vec::new(),
            links: Vec::new(),
        })
    });
    let lists = window.global::<Lists>();
    lists.on_shown(|| {
        with_tab(Tab::visit_soon);
    });
    // In a language chosen, the lists said again: the ones made from listening are named in it.
    crate::words::when_changed(changed);
    lists.on_search(|query| {
        with_tab(|tab| {
            tab.query = query.to_string();
            tab.show();
        });
    });
    lists.on_choose_view(|view| {
        with_tab(|tab| {
            tab.view = view;
            tab.show();
        });
    });
    lists.on_next_order(|| {
        with_tab(|tab| {
            tab.order = tab.order.next();
            if let Ok(shared) = db::open(&places::database()) {
                let _ = store::write_setting(&shared, ORDER_SETTING, tab.order.key());
            }
            tab.show();
        });
    });
    lists.on_open_row(|row| {
        with_tab(|tab| {
            if let Some(&entry) = tab.shown.get(row.max(0) as usize) {
                tab.open(entry);
            }
        });
    });
    let weak = window.as_weak();
    lists.on_shuffle_row(move |row| {
        let Some(window) = weak.upgrade() else { return };
        let tracks = with_tab(|tab| {
            let entry = *tab.shown.get(row.max(0) as usize)?;
            Some((entry, tab.tracks_of(entry)))
        });
        if let Some(Some((entry, tracks))) = tracks {
            shuffle_play(&window, entry, tracks);
        }
    });
    lists.on_back(|| {
        with_tab(Tab::close);
    });
    lists.on_select(|| {
        with_tab(|tab| {
            tab.ticking = !tab.ticking;
            tab.picked.clear();
            tab.show();
        });
    });
    lists.on_tick(|row| {
        with_tab(|tab| {
            if let Some(&Entry::List(id)) = tab.shown.get(row.max(0) as usize) {
                tab.tick(id);
            }
        });
    });
    lists.on_order_moved(|row, by| {
        with_tab(|tab| tab.move_list(row.max(0) as usize, by));
    });
    let weak = window.as_weak();
    lists.on_escape(move || {
        let Some(window) = weak.upgrade() else { return false };
        if window.global::<crate::ListPages>().get_page() != 0 {
            super::pages::back(&window);
            return true;
        }
        with_tab(|tab| {
            if tab.open.is_some() {
                tab.close();
                true
            } else if tab.ticking {
                // The ticks let go first, and then the choosing (the library's upkeep's Back).
                if tab.picked.is_empty() {
                    tab.ticking = false;
                } else {
                    tab.picked.clear();
                }
                tab.show();
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
    });
    let weak = window.as_weak();
    // A row clicked plays as Settings › What plays next says a click on a list's page plays; the
    // page's Play, the list from its first.
    let play_from = move |row: usize, clicked: bool| {
        let Some(window) = weak.upgrade() else { return };
        if let Some((entry, tracks)) = with_tab(|tab| tab.open_songs()).flatten() {
            played(entry);
            if clicked {
                crate::playing::play_tapped(&window, tracks, row, true);
            } else {
                crate::playing::play_list(&window, tracks, row);
            }
        }
    };
    let from_row = play_from.clone();
    lists.on_play(move |row| from_row(row.max(0) as usize, true));
    lists.on_play_all(move || play_from(0, false));
    let weak = window.as_weak();
    lists.on_shuffle_all(move || {
        let Some(window) = weak.upgrade() else { return };
        if let Some((entry, tracks)) = with_tab(|tab| tab.open_songs()).flatten() {
            shuffle_play(&window, entry, tracks);
        }
    });
    super::edit::attach(window);
}

/// The library read again or its covers made: the lists counted and drawn again, where the tab
/// has been shown (it is read on each visit besides).
pub fn library_read() {
    with_tab(|tab| {
        if !tab.visited {
            return;
        }
        // Covers made alone change no list: the open one's songs drawn again with theirs, not
        // every list read again on the window's thread (56 ms of the first second).
        if crate::songs::covers_only() {
            if let Some((_, songs)) = &tab.open {
                songs.redraw();
            }
            return;
        }
        tab.visit_soon();
    });
}

/// The song playing now ([id], none for nothing), marked among the songs of the list open.
pub fn now_playing(window: &AppWindow, id: Option<&str>) {
    let at = with_tab(|tab| {
        let (_, songs) = tab.open.as_ref()?;
        songs.row_of(id?)
    })
    .flatten();
    window.global::<Lists>().set_playing(at.map_or(-1, |at| at as i32));
}

/// Lists ticked as chosen, beginning with [id] (a list's menu's Select).
pub(super) fn start_choosing(id: i64) {
    with_tab(|tab| {
        tab.ticking = true;
        tab.picked.clear();
        tab.tick(id);
    });
}

/// The lists ticked, in the tab's order, and each one's songs as the library has them.
pub(super) fn picked() -> Vec<(List, Vec<Track>)> {
    with_tab(|tab| {
        tab.shown
            .iter()
            .filter_map(|entry| match entry {
                Entry::List(id) if tab.picked.contains(id) => tab.lists.iter().find(|list| list.id == *id).cloned(),
                _ => None,
            })
            .map(|list| {
                let songs = tab.tracks_of(Entry::List(list.id));
                (list, songs)
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Choosing over, nothing ticked (after the lists chosen were merged or deleted).
pub(super) fn stop_choosing() {
    with_tab(|tab| {
        tab.ticking = false;
        tab.picked.clear();
        tab.show();
    });
}

/// The library's songs, the tapes left out, as the tab last read them, and their covers: what a
/// list can be given (TrackPicker), what a smart list's rules ask about.
pub(super) fn music() -> (Vec<Track>, Rc<Covers>) {
    with_tab(|tab| {
        let songs = tab.library.iter().filter(|track| !library::is_tape(&track.folder, &tab.root)).cloned().collect();
        (songs, tab.covers.clone())
    })
    .unwrap_or_else(|| (Vec::new(), Rc::new(Covers::new(std::path::PathBuf::new()))))
}

/// What the link at [at] under the head of the list open does.
pub(super) fn link_at(at: usize) -> Option<&'static str> {
    with_tab(|tab| tab.links.get(at).copied()).flatten()
}

/// The song on row [row] of the list open, for its menu (menu.rs).
/// The songs of the list open, in its order, for choosing among them.
pub fn open_songs() -> Vec<Track> {
    with_tab(|tab| tab.open.as_ref().map(|(_, songs)| songs.shown_tracks())).flatten().unwrap_or_default()
}

/// What is chosen has changed: the open list's rows whose tick changed drawn again.
pub fn ticks_changed(changed: &std::collections::HashSet<String>) {
    with_tab(|tab| {
        if let Some((_, songs)) = tab.open.as_ref() {
            songs.ticks_changed(changed);
        }
    });
}

pub fn track_at(row: usize) -> Option<Track> {
    with_tab(|tab| tab.open.as_ref().and_then(|(_, songs)| songs.shown_tracks().into_iter().nth(row))).flatten()
}

thread_local! {
    /// The keyboard's row on the list open, and which list that was (by its name), for a list
    /// opened since to start afresh (the keyboard on a list's page).
    static CURSOR: std::cell::RefCell<Option<(String, usize)>> = const { std::cell::RefCell::new(None) };
}

/// The keyboard's row on the list open moved [by] rows, or to the first or last ([end]): None
/// where the Lists tab has no list open in front, for the keys to go on elsewhere.
pub fn cursor_step(window: &AppWindow, by: i32, end: Option<bool>) -> Option<bool> {
    let lists = window.global::<crate::Lists>();
    if window.get_tab() != 1 || window.get_player_open() || !lists.get_opened().open {
        return None;
    }
    let count = open_songs().len();
    if count == 0 {
        return Some(false);
    }
    let name = lists.get_opened().title.to_string();
    let was = CURSOR.with(|cursor| cursor.borrow().clone()).filter(|(list, _)| *list == name).map(|(_, at)| at);
    let at = match (was, end) {
        (_, Some(last)) => if last { count - 1 } else { 0 },
        (Some(at), None) => (at as i64 + by as i64).clamp(0, count as i64 - 1) as usize,
        (None, None) => 0,
    };
    CURSOR.with(|cursor| *cursor.borrow_mut() = Some((name, at)));
    lists.set_cursor(at as i32);
    Some(true)
}

/// Enter on the list's keyboard row: its song played as a click plays it.
pub fn cursor_enter(window: &AppWindow) -> Option<bool> {
    let lists = window.global::<crate::Lists>();
    if window.get_tab() != 1 || window.get_player_open() || !lists.get_opened().open || lists.get_cursor() < 0 {
        return None;
    }
    lists.invoke_play(lists.get_cursor());
    Some(true)
}

/// The lists read again after one was changed, and the list open with them; nothing where the
/// tab has not been shown, which reads them as it is. Whoever asked to be told is told
/// (subscribeLists: a song listened to put in a list is kept, `listen.rs`).
pub(super) fn changed() {
    with_tab(|tab| {
        if tab.visited {
            tab.visit_soon();
        }
    });
    LISTENERS.with(|listeners| listeners.borrow().iter().for_each(|told| told()));
}

thread_local! {
    static LISTENERS: std::cell::RefCell<Vec<Box<dyn Fn()>>> = std::cell::RefCell::new(Vec::new());
}

/// [told], on the window's thread, whenever a list has been changed from the app.
pub fn when_changed(told: impl Fn() + 'static) {
    LISTENERS.with(|listeners| listeners.borrow_mut().push(Box::new(told)));
}

/// The list people made on row [row] of the tab, none for one made from listening.
pub(super) fn list_on_row(row: usize) -> Option<List> {
    with_tab(|tab| match tab.shown.get(row) {
        Some(Entry::List(id)) => tab.lists.iter().find(|list| list.id == *id).cloned(),
        _ => None,
    })
    .flatten()
}

/// The list people made that is open on its page, none for one made from listening or none.
pub(super) fn open_list() -> Option<List> {
    with_tab(|tab| match tab.open.as_ref() {
        Some((Entry::List(id), _)) => tab.lists.iter().find(|list| list.id == *id).cloned(),
        _ => None,
    })
    .flatten()
}

/// Whether [list] is an order somebody chose: not a tag's answer or a smart list's, whose songs
/// cannot be put in, taken out or moved (`editable`).
pub(super) fn arranged(list: &List) -> bool {
    list.tag.is_none() && !list.smart()
}

/// The songs of the list open, as shown, by id: a row's place is not a member's.
pub(super) fn open_track_ids() -> Vec<String> {
    with_tab(|tab| tab.open.as_ref().map(|(_, songs)| songs.shown_tracks().into_iter().map(|track| track.id).collect()))
        .flatten()
        .unwrap_or_default()
}

/// List [id]'s songs as the library has them, what its row says it holds, and its art there.
pub(super) fn about(id: i64) -> Option<(Vec<Track>, String, ListArtData)> {
    with_tab(|tab| {
        let list = tab.lists.iter().find(|list| list.id == id)?.clone();
        Some((tab.tracks_of(Entry::List(id)), tab.detail_of(&list), tab.row_art(&list)))
    })
    .flatten()
}

/// The tree's lists (quick.rs): the pinned, in the order pinned, their art wearing
/// its pin; then those made from listening that hold anything, as the tab's From your listening
/// shows them. Read where the tab has not been opened yet.
pub fn tree_lists() -> Vec<(Entry, String, ListArtData)> {
    with_tab(|tab| {
        if !tab.visited {
            tab.visit();
        }
        let mut pinned: Vec<List> = tab.lists.iter().filter(|list| list.pinned_at.is_some()).cloned().collect();
        pinned.sort_by_key(|list| list.pinned_at);
        let mut out: Vec<(Entry, String, ListArtData)> = pinned.iter().map(|list| (Entry::List(list.id), list.name.clone(), tab.row_art(list))).collect();
        for (at, &auto) in AUTO_LISTS.iter().enumerate() {
            let Some(songs) = tab.auto_songs.get(&at).filter(|songs| !songs.is_empty()) else { continue };
            let first: Vec<usize> = songs.iter().take(COVER_TRACKS).copied().collect();
            let art = ListArtData { pictures: images(tab.square_of(&first)), sign: HEART + 1 + at as i32, pinned: false };
            out.push((Entry::Auto(auto), auto.words().0, art));
        }
        out
    })
    .unwrap_or_default()
}

/// [entry] opened on its page from elsewhere (the tree): the Lists tab first.
pub fn open_entry_from_elsewhere(window: &AppWindow, entry: Entry) {
    window.set_tab(1);
    with_tab(|tab| {
        // Opened at once from what the tab read last, and read again in the background (its
        // songs may have changed with a listen): read first, the click waited a twentieth of a
        // second for every list.
        if !tab.visited {
            tab.visit();
        }
        tab.open(entry);
        tab.visit_soon();
    });
}

/// [entry] played whole, or shuffled, from elsewhere (the tree's buttons), as from its page.
pub fn play_entry(window: &AppWindow, entry: Entry, shuffled: bool) {
    let tracks = with_tab(|tab| {
        if !tab.visited {
            tab.visit();
        }
        tab.tracks_of(entry)
    })
    .unwrap_or_default();
    if shuffled {
        shuffle_play(window, entry, tracks);
    } else if !tracks.is_empty() {
        played(entry);
        crate::playing::play_list(window, tracks, 0);
    }
}

/// List [id] opened on its page, the lists read again first (it may be new).
pub(super) fn open_list_page(id: i64) {
    with_tab(|tab| {
        tab.visit();
        tab.open(Entry::List(id));
    });
}

/// Back from the page of list [id] to the tab, where it is open (it has gone).
pub(super) fn close_list_page(id: i64) {
    with_tab(|tab| {
        if matches!(tab.open, Some((Entry::List(open), _)) if open == id) {
            tab.open = None;
            if let Some(window) = tab.window.upgrade() {
                window.global::<Lists>().set_opened(Opened::default());
            }
        }
    });
}

/// List [id] played whole (the menu's Play): brought to the top of the tab as a press of Play on
/// its page brings it.
pub(super) fn play_list(window: &AppWindow, id: i64, tracks: Vec<Track>) {
    if tracks.is_empty() {
        return;
    }
    played(Entry::List(id));
    crate::playing::play_list(window, tracks, 0);
}

/// List [id] shuffled (the menu's Shuffle).
pub(super) fn shuffle_list(window: &AppWindow, id: i64, tracks: Vec<Track>) {
    shuffle_play(window, Entry::List(id), tracks);
}

/// A list played, which brings it to the top of the tab (markListPlayed); one made from
/// listening is no row of the database's.
fn played(entry: Entry) {
    if let Entry::List(id) = entry {
        if let Ok(shared) = db::open(&places::database()) {
            let _ = store::mark_played(&shared, id, library::now_ms());
        }
    }
}

/// [tracks] played at once in a new order of their own (shufflePlay).
fn shuffle_play(window: &AppWindow, entry: Entry, mut tracks: Vec<Track>) {
    if tracks.is_empty() {
        return;
    }
    played(entry);
    smart::shuffle(&mut tracks, &mut smart::coin());
    crate::playing::play_list(window, tracks, 0);
}

impl Tab {
    /// The lists read again, and the library, and what each holds worked out: on each visit of
    /// the tab, as the phone reads them on coming back to it.
    fn visit(&mut self) {
        crate::stalls::timed("lists visit", || self.visit_now());
    }

    fn visit_now(&mut self) {
        // JUKEBOX_TAB=1 with JUKEBOX_VIEW=<0–1> and JUKEBOX_OPEN=<n>, as for the library: the
        // other view, the n-th row opened, for pictures of them.
        let first = !self.visited && std::env::var("JUKEBOX_TAB").is_ok_and(|tab| tab == "1");
        if first {
            self.view = std::env::var("JUKEBOX_VIEW").ok().and_then(|s| s.parse().ok()).unwrap_or(0).clamp(0, 1);
        }
        self.visited = true;
        // Read here and now: a reading still under way in the background is older than this one.
        READING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let Some(read) = read_all() else { return };
        self.apply(read);
        let opened = std::env::var("JUKEBOX_OPEN").ok().and_then(|s| s.parse::<usize>().ok());
        if let Some(&entry) = opened.filter(|_| first).and_then(|at| self.shown.get(at)) {
            self.open(entry);
        }
    }

    /// [visit], the lists read on a thread of their own and shown once they are read: where
    /// nothing waits for them (the tab shown, a list changed elsewhere, the library read again).
    /// Read on the window's thread, they held it a twentieth of a second each time the tab was
    /// opened (no stutter anywhere). A reading asked for again before the last
    /// came is the one shown.
    fn visit_soon(&mut self) {
        self.visited = true;
        let asked = READING.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            let Some(read) = read_all() else { return };
            let _ = slint::invoke_from_event_loop(move || {
                if READING.load(std::sync::atomic::Ordering::SeqCst) == asked {
                    with_tab(|tab| tab.apply(read));
                }
            });
        });
    }

    /// What was [read] made what the tab shows, and the list open read again with it (what it
    /// holds may have changed).
    fn apply(&mut self, read: Read) {
        let Read { library, root, order, lists, songs, away, auto_songs } = read;
        self.library = library;
        self.root = root;
        self.order = order;
        self.lists = lists;
        self.songs = songs;
        self.away = away;
        self.auto_songs = auto_songs;
        self.show();
        if let Some((entry, _)) = self.open {
            self.open(entry);
        }
    }

    /// How many songs a row says a list holds: those the library has, or the stored count of
    /// a list with none kept.
    fn held(&self, list: &List) -> i64 {
        self.songs.get(&list.id).map_or(list.track_count, |songs| songs.len() as i64)
    }

    /// How long a list plays, in seconds, where it has songs worked out.
    fn seconds(&self, list: &List) -> Option<f64> {
        let songs = self.songs.get(&list.id)?;
        Some(songs.iter().map(|&at| self.library[at].duration_sec.max(0.)).sum())
    }

    /// The rows as they stand: the lists people made, those pinned first in the order they were
    /// pinned and the rest in the order chosen, or the lists made from listening that have
    /// something in them; those whose names hold what is looked for.
    fn show(&mut self) {
        crate::stalls::timed("lists shown", || self.show_now());
    }

    fn show_now(&mut self) {
        let Some(window) = self.window.upgrade() else { return };
        let favorites_on = db::open(&places::database())
            .ok()
            .and_then(|shared| store::setting(&shared, FAVORITES_SHOWN))
            .is_none_or(|on| on != "false");
        let looked = text::fold_for_match(self.query.trim());
        let matches = |name: &str| looked.is_empty() || text::fold_for_match(name).contains(&looked);
        // Favorites first, whenever it was last touched; and not at all where Settings has taken it out.
        let all: Vec<List> = self
            .lists
            .iter()
            .filter(|list| list.favorites() && favorites_on)
            .chain(self.lists.iter().filter(|list| !list.favorites()))
            .cloned()
            .collect();
        let mut pinned: Vec<List> = all.iter().filter(|list| list.pinned_at.is_some()).cloned().collect();
        pinned.sort_by_key(|list| (list.pinned_at, list.id));
        let unpinned: Vec<List> = all.iter().filter(|list| list.pinned_at.is_none()).cloned().collect();
        let unpinned = order_lists(&unpinned, self.order, |list| self.held(list), |list| self.seconds(list));
        self.unpinned = unpinned.iter().map(|list| list.id).collect();
        // An order of somebody's own is moved here, a place at a time, while every list is in
        // sight to be moved among.
        let moving = self.order == ListOrder::Manual && looked.is_empty();
        let rows: Vec<List> = pinned.into_iter().chain(unpinned).filter(|list| matches(&list.name)).collect();
        // Those ticked that are no longer shown are no longer ticked.
        let ids: HashSet<i64> = rows.iter().map(|list| list.id).collect();
        self.picked.retain(|id| ids.contains(id));

        let (entries, shown): (Vec<ListEntry>, Vec<Entry>) = if self.view == 0 {
            rows.iter()
                .map(|list| {
                    let kind = if list.tag.is_some() { 1 } else if list.smart() { 2 } else { 0 };
                    let place = if moving { self.unpinned.iter().position(|&id| id == list.id) } else { None };
                    let entry = ListEntry {
                        name: list.name.as_str().into(),
                        detail: self.detail_of(list).into(),
                        kind,
                        art: self.row_art(list),
                        on: self.picked.contains(&list.id),
                        place: place.map_or(-1, |place| place as i32),
                        first: place == Some(0),
                        last: place.is_some_and(|place| place + 1 == self.unpinned.len()),
                    };
                    (entry, Entry::List(list.id))
                })
                .unzip()
        } else {
            let heard: Vec<(usize, AutoList)> = AUTO_LISTS
                .iter()
                .enumerate()
                .filter(|(at, auto)| !self.auto_songs[at].is_empty() && matches(&auto.words().0))
                .map(|(at, &auto)| (at, auto))
                .collect();
            heard
                .into_iter()
                .map(|(at, auto)| {
                    let (name, hint) = auto.words();
                    let first: Vec<usize> = self.auto_songs[&at].iter().take(COVER_TRACKS).copied().collect();
                    let pictures = self.square_of(&first);
                    let art = ListArtData { pictures: images(pictures), sign: HEART + 1 + at as i32, pinned: false };
                    let entry = ListEntry { name: name.into(), detail: hint.into(), art, place: -1, ..Default::default() };
                    (entry, Entry::Auto(auto))
                })
                .unzip()
        };
        let said = crate::words::tab();
        let empty = if !entries.is_empty() {
            ""
        } else if !looked.is_empty() {
            &said.no_match
        } else if self.view == 1 {
            &said.heard_empty
        } else if all.iter().any(|list| !list.favorites()) {
            ""
        } else {
            &said.nothing_yet
        };
        self.shown = shown;
        let lists = window.global::<Lists>();
        // Only the rows that changed drawn again (the lists blinked at every sync).
        crate::models::put(lists.get_rows(), entries, |entries| lists.set_rows(entries));
        lists.set_empty(empty.into());
        lists.set_view(self.view);
        lists.set_order(self.order.sign().into());
        lists.set_order_said(self.order.spoken().into());
        // Choosing is of the lists people made, and ends where they are not shown.
        if self.view != 0 {
            self.ticking = false;
            self.picked.clear();
        }
        lists.set_ticking(self.ticking);
        let count = self.picked.len();
        let words = super::edit::choosing_words(self.ticking, count);
        lists.set_select_said(words.0.into());
        let action = |label: &str, kind: ButtonKind, disabled: bool| CardAction { label: label.into(), kind, disabled, busy: false };
        lists.set_foot(FootBarData {
            text: words.1.into(),
            note: Default::default(),
            actions: ModelRc::new(VecModel::from(vec![
                // Put together needs two at least (the phone's Merge, off below that).
                action(&words.2, ButtonKind::Secondary, count < 2),
                action(&words.3, ButtonKind::Danger, false),
            ])),
        });
    }

    /// [id] ticked, or no longer.
    fn tick(&mut self, id: i64) {
        if let Some(at) = self.picked.iter().position(|&one| one == id) {
            self.picked.remove(at);
        } else {
            self.picked.push(id);
        }
        self.show();
    }

    /// The list on row [row] moved [by] a place among those not pinned, in an order of somebody's
    /// own (setListPositions: every one given its place, the moved one changed with its neighbour).
    fn move_list(&mut self, row: usize, by: i32) {
        let Some(&Entry::List(id)) = self.shown.get(row) else { return };
        let mut ids = self.unpinned.clone();
        let Some(at) = ids.iter().position(|&one| one == id) else { return };
        let to = at as i64 + by as i64;
        if to < 0 || to >= ids.len() as i64 {
            return;
        }
        ids.swap(at, to as usize);
        if let Ok(shared) = db::open(&places::database()) {
            let _ = super::write::set_list_positions(&shared, &ids);
        }
        // The places written, made here too and shown, rather than every list read again on the
        // window's thread at each step of a move (no stutter anywhere).
        for list in &mut self.lists {
            if let Some(place) = ids.iter().position(|&one| one == list.id) {
                list.position = Some(place as i64);
            }
        }
        self.show();
    }

    /// Back from the list open to the tab.
    fn close(&mut self) {
        self.open = None;
        if let Some(window) = self.window.upgrade() {
            window.global::<Lists>().set_opened(Opened::default());
        }
        self.visit_soon();
    }

    /// What a row says a list holds (detailOf): a smart list's songs, a tag's tracks and the tag
    /// it follows, any other's tracks; and how long it plays.
    fn detail_of(&self, list: &List) -> String {
        let held = self.held(list);
        let length = self.seconds(list).and_then(length_of);
        let words = crate::words::tab();
        let said = if list.smart() {
            words.smart_detail.say(held)
        } else if let Some(tag) = &list.tag {
            return crate::words::put(&words.following_tag.say(held), &[("tag", tag)]);
        } else {
            tracks(held)
        };
        match length {
            Some(length) => format!("{said} · {length}"),
            None => said,
        }
    }

    /// A list's art on its row (ListArt): Favorites its first four under its heart; any other
    /// the picture chosen for it, the song chosen among its first four, or its first four.
    fn row_art(&mut self, list: &List) -> ListArtData {
        let first: Vec<usize> = self.songs.get(&list.id).map(|songs| songs.iter().take(COVER_TRACKS).copied().collect()).unwrap_or_default();
        let pictures = if list.favorites() { self.square_of(&first) } else { self.cover_of(list, &first) };
        ListArtData {
            pictures: images(pictures),
            sign: if list.favorites() { HEART } else { -1 },
            pinned: list.pinned_at.is_some(),
        }
    }

    /// A list's cover from [songs] (PlaylistCover): the picture chosen for it; else the song
    /// chosen, where it is among them; else their square.
    fn cover_of(&mut self, list: &List, songs: &[usize]) -> Vec<Image> {
        if let Some(chosen) = list.cover_uri.as_deref().and_then(|uri| self.chosen_picture(uri)) {
            return vec![chosen];
        }
        let picked = list.cover_track_id.as_deref().and_then(|id| songs.iter().find(|&&at| self.library[at].id == id));
        if let Some(&at) = picked {
            return self.picture_of(at).into_iter().collect();
        }
        self.square_of(songs)
    }

    /// Up to four songs' covers as a square (PlaylistCover): four where all four have one, else
    /// the first that has one, as a square with a blank in it reads as a broken one.
    fn square_of(&mut self, songs: &[usize]) -> Vec<Image> {
        let corners: Vec<Option<Image>> = (0..COVER_TRACKS).map(|i| songs.get(i).and_then(|&at| self.picture_of(at))).collect();
        if corners.iter().all(Option::is_some) {
            return corners.into_iter().flatten().collect();
        }
        corners.into_iter().flatten().take(1).collect()
    }

    /// The small cover of the library's song at [at], none until it is made.
    fn picture_of(&self, at: usize) -> Option<Image> {
        Some(self.covers.of(&self.library[at])).filter(|cover| cover.size().width > 0)
    }

    /// A picture chosen for a list (`cover_uri`): a file the app keeps, as a backup brings the
    /// phone's in; an address on the internet is not fetched, and the list wears its songs'.
    fn chosen_picture(&mut self, uri: &str) -> Option<Image> {
        if let Some(read) = self.chosen.get(uri) {
            return read.clone();
        }
        let path = url::Url::parse(uri).ok().filter(|url| url.scheme() == "file").and_then(|url| url.to_file_path().ok());
        let read = path.and_then(|path| covers::picture(&path, Some(CHOSEN_PICTURE)));
        self.chosen.insert(uri.to_string(), read.clone());
        read
    }

    /// The songs of what [entry] is, as the library has them, in its order.
    fn tracks_of(&self, entry: Entry) -> Vec<Track> {
        let songs = match entry {
            Entry::List(id) => self.songs.get(&id),
            Entry::Auto(auto) => AUTO_LISTS.iter().position(|&a| a == auto).and_then(|at| self.auto_songs.get(&at)),
        };
        songs.map(|songs| songs.iter().map(|&at| self.library[at].clone()).collect()).unwrap_or_default()
    }

    /// [entry] opened on its page: its head (its cover, its name, how many songs and how long,
    /// a line saying what else is so of it) and its songs.
    fn open(&mut self, entry: Entry) {
        crate::stalls::timed("list opened", || self.open_now(entry));
    }

    fn open_now(&mut self, entry: Entry) {
        let Some(window) = self.window.upgrade() else { return };
        let tracks = self.tracks_of(entry);
        let any = !tracks.is_empty();
        let songs: Vec<usize> = match entry {
            Entry::List(id) => self.songs.get(&id).cloned().unwrap_or_default(),
            Entry::Auto(auto) => AUTO_LISTS.iter().position(|&a| a == auto).and_then(|at| self.auto_songs.get(&at).cloned()).unwrap_or_default(),
        };
        let (name, hint, nothing, pictures) = match entry {
            Entry::List(id) => {
                let Some(list) = self.lists.iter().find(|list| list.id == id).cloned() else { return };
                let away = self.away.get(&id).copied().unwrap_or(0);
                let words = crate::words::tab();
                let empty = |kind: &str| words.empty.get(kind).cloned().unwrap_or_default();
                let hint = if let Some(tag) = &list.tag {
                    crate::words::put(&words.everything_tagged, &[("tag", tag)])
                } else if list.smart() {
                    words.smart_hint.clone()
                } else if away > 0 {
                    words.away.say(away as i64)
                } else if list.favorites() {
                    words.favorites_kept.clone()
                } else {
                    String::new()
                };
                let nothing = if list.smart() {
                    words.smart_empty.clone()
                } else if list.tag.is_some() {
                    empty("tag")
                } else {
                    empty("editable")
                };
                let pictures = self.cover_of(&list, &songs);
                (list.name.clone(), hint, nothing, pictures)
            }
            Entry::Auto(auto) => {
                let (name, hint) = auto.words();
                let first: Vec<usize> = songs.iter().take(COVER_TRACKS).copied().collect();
                let nothing = crate::words::tab().empty.get("auto").cloned().unwrap_or_default();
                (name, hint, nothing, self.square_of(&first))
            }
        };
        let total: f64 = tracks.iter().map(|track| track.duration_sec.max(0.)).sum();
        let count = if total > 0. { format!("{} · {}", self::tracks(tracks.len() as i64), duration(total)) } else { self::tracks(tracks.len() as i64) };
        // The same list read again holding the same songs keeps its rows: rows made anew at each
        // reading (a song played from it marks the list played and reads it again) lost what was
        // drawn on them, a press's ripple among it.
        let same = |(open, rows): &(Entry, Rc<Rows>)| {
            *open == entry && rows.shown_tracks() == tracks
        };
        let kept = self.open.as_ref().filter(|open| same(open)).map(|(_, rows)| rows.clone());
        let songs = kept.clone().unwrap_or_else(|| {
            let songs = Rc::new(Rows::plain(self.covers.clone()));
            songs.set(tracks);
            songs
        });
        let lists = window.global::<Lists>();
        lists.set_opened(Opened {
            open: true,
            kind: crate::words::tab().list.as_str().into(),
            title: name.into(),
            line: count.into(),
            hint: hint.into(),
            cover: Image::default(),
            shuffles: true,
        });
        lists.set_art(ListArtData { pictures: images(pictures), sign: -1, pinned: false });
        lists.set_nothing(nothing.into());
        let stored = match entry {
            Entry::List(id) => self.lists.iter().find(|list| list.id == id),
            Entry::Auto(_) => None,
        };
        lists.set_page_menu_shown(stored.is_some());
        lists.set_arranged(stored.is_some_and(arranged));
        // Under its head, what else is done to a list somebody made (playlist.tsx's links): songs
        // fetched into one whose order is chosen, a smart one's rules, pinned, renamed, its cover,
        // deleted; Favorites is never deleted.
        let (links, keys) = match stored {
            Some(list) => super::edit::links_of(list, any),
            None => (Vec::new(), Vec::new()),
        };
        lists.set_links(ModelRc::new(VecModel::from(links)));
        self.links = keys;
        if kept.is_none() {
            lists.set_songs(ModelRc::from(songs.clone()));
            lists.set_playing(-1);
        }
        self.open = Some((entry, songs));
    }

    /// The list open and its songs, to be played.
    fn open_songs(&self) -> Option<(Entry, Vec<Track>)> {
        let (entry, songs) = self.open.as_ref()?;
        Some((*entry, songs.shown_tracks()))
    }
}

fn images(pictures: Vec<Image>) -> ModelRc<Image> {
    ModelRc::new(VecModel::from(pictures))
}

/// So many tracks (common.tracks).
fn tracks(count: i64) -> String {
    crate::words::common().tracks.say(count)
}

/// How long a list plays on its row, as hours and minutes (the phone's lengthOf in
/// PlaylistsScreen.tsx), nothing for nought.
fn length_of(seconds: f64) -> Option<String> {
    if seconds <= 0. {
        return None;
    }
    let common = crate::words::common();
    let minutes = crate::text::js_round(seconds / 60.) as i64;
    if minutes < 60 {
        return Some(common.minutes.say(minutes.max(1)));
    }
    let hours = common.hours.say(minutes / 60);
    Some(if minutes % 60 == 0 { hours } else { format!("{hours} {}", common.minutes.say(minutes % 60)) })
}

/// How long the songs of a page play (formatDuration): 45s, 12m, 3h, 3h 5m.
fn duration(seconds: f64) -> String {
    crate::words::duration(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words the phone's English puts round a list's numbers (the tests' thread speaks English).
    #[test]
    fn says_how_much_as_the_phone_does() {
        assert_eq!(tracks(1), "1 track");
        assert_eq!(tracks(1200), "1,200 tracks");
        assert_eq!(length_of(0.), None);
        assert_eq!(length_of(20.), Some("1 min".into()));
        assert_eq!(length_of(59. * 60.), Some("59 min".into()));
        assert_eq!(length_of(120. * 60.), Some("2 h".into()));
        assert_eq!(length_of(125. * 60.), Some("2 h 5 min".into()));
        assert_eq!(duration(45.), "45s");
        assert_eq!(duration(12. * 60. + 20.), "12m");
        assert_eq!(duration(3. * 3600. + 5. * 60.), "3h 5m");
        assert_eq!(duration(3. * 3600.), "3h");
    }
}
