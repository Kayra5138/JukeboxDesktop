//! The library as the window shows it: the songs in the phone's order, shown at once from the
//! cache and again when the music folder has been read (in the background, so that the window
//! opens without waiting for it). A row's cover is read when the row is shown, from the small
//! covers the cache keeps (covers.rs), and kept while it is likely to be shown again: a list
//! holding every cover of a library held them all in memory, whether seen or not. The same
//! rows show a page's songs (a record's, an artist's: `Rows::plain`), as they are given.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{Model, ModelNotify, ModelRc, ModelTracker, SharedString};

use crate::library::{self, Cache, Track};
use crate::order::{SortOrder, sort_tracks};
use crate::{AppWindow, Song, covers, db, places, scan, text};

pub use jukebox_logic::songs::*;

/// The rows of the library, each read when it is asked for.
pub struct Rows {
    /// The songs shown: the library in its order, those the search finds.
    tracks: RefCell<Vec<Track>>,
    /// The library as it is shown, the tapes among it, in the order it was kept: as its
    /// corrections and lookups say, for the window's own (details::library_shown).
    library: RefCell<Vec<Track>>,
    /// The library as its files say, to be shown again as the corrections change.
    files: RefCell<Vec<Track>>,
    /// The library's songs in their order, each with what search compares (title, artist,
    /// album, folded), and what is searched for.
    all: RefCell<Vec<(Track, [String; 3])>>,
    query: RefCell<String>,
    /// The library's root as the phone's setting names it, which tells its tapes.
    root: RefCell<String>,
    order: RefCell<SortOrder>,
    /// Sorted by a column of the song table (its key, downwards) in the place of the order, from
    /// a press on its head; None for the order (table.rs).
    table_sort: RefCell<Option<(String, bool)>>,
    /// How often each song was listened to, by its id, for the table's Plays: read with the
    /// library and when the plays change.
    plays: RefCell<HashMap<String, i64>>,
    covers: Rc<Covers>,
    notify: ModelNotify,
    /// Told when the list changes (sorted, searched, read again), for what keeps a row to find
    /// it again.
    changed: RefCell<Vec<Box<dyn Fn()>>>,
    /// Told when the library has been read again or its covers made, for what is made of it.
    read: RefCell<Vec<Box<dyn Fn()>>>,
    /// Whether these are the window's Tracks, which leave what is set aside out (the shared
    /// database says what that is; rows made in a test never ask it).
    leaves_aside: bool,
}

impl Rows {
    fn new(covers: Rc<Covers>) -> Rows {
        Rows {
            tracks: RefCell::new(Vec::new()),
            library: RefCell::new(Vec::new()),
            files: RefCell::new(Vec::new()),
            all: RefCell::new(Vec::new()),
            query: RefCell::new(String::new()),
            root: RefCell::new(String::new()),
            order: RefCell::new(SortOrder::Name),
            table_sort: RefCell::new(None),
            plays: RefCell::new(HashMap::new()),
            covers,
            notify: ModelNotify::default(),
            changed: RefCell::new(Vec::new()),
            read: RefCell::new(Vec::new()),
            leaves_aside: false,
        }
    }

    /// Rows that show what they are given, in its order: a page's songs.
    pub fn plain(covers: Rc<Covers>) -> Rows {
        Rows::new(covers)
    }

    /// Every row drawn again as it stands: its cover read again, after the covers they share
    /// with the library were made or held anew (the queue's, a page's: the songs
    /// in paper sleeves there wore their covers in the mini player).
    pub fn redraw(&self) {
        self.notify.reset();
    }

    /// Shows [tracks] as they are.
    pub fn set(&self, tracks: Vec<Track>) {
        *self.tracks.borrow_mut() = tracks;
        self.notify.reset();
        self.tell_changed();
    }

    /// The library as it is read, made ready here (tests, the cache at the start).
    fn put(&self, tracks: Vec<Track>) {
        self.put_prepared(prepare(tracks, self.leaves_aside));
    }

    /// The library as [prepare] made it ready, off the window's thread where it could be: nothing
    /// done where it is what is shown already (the window caught for a moment each
    /// time a song came or the phone was heard from, the whole library sorted and grouped again
    /// for nothing new).
    fn put_prepared(&self, prepared: Prepared) {
        crate::stalls::timed("library put", || self.put_prepared_now(prepared));
    }

    fn put_prepared_now(&self, prepared: Prepared) {
        let Prepared { files, shown: tracks, plays, arranged: ready, groups } = prepared;
        let plays = plays.unwrap_or_default();
        if *self.library.borrow() == tracks && *self.plays.borrow() == plays && !tracks.is_empty() {
            *self.files.borrow_mut() = files;
            return;
        }
        *self.files.borrow_mut() = files;
        // The window's own library, for the threads that cannot see it (library()).
        if SHOWN.with(|kept| kept.borrow().as_ref().is_some_and(|rows| std::ptr::eq(rows.as_ref(), self))) {
            *READ.write().unwrap() = Some(std::sync::Arc::new((tracks.clone(), self.root.borrow().clone())));
        }
        *self.library.borrow_mut() = tracks;
        GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *self.plays.borrow_mut() = plays;
        // Put in order on the reading thread as these are put in order now, else here.
        match ready.filter(|(by, _)| *by == self.arranged_by()) {
            Some((_, all)) => {
                *self.all.borrow_mut() = all;
                self.found();
            }
            None => self.arrange(),
        }
        GROUPS.with(|kept| *kept.borrow_mut() = groups);
        for told in self.read.borrow().iter() {
            told();
        }
    }

    /// The library's songs in the order asked for; by when each was last played, from the
    /// plays the shared database holds.
    fn arrange(&self) {
        let by = self.arranged_by();
        *self.all.borrow_mut() = arranged(self.library.borrow().clone(), &by, &self.plays.borrow());
        self.found();
    }

    /// How these rows are put in order now, told to the reading thread where they are the
    /// window's Tracks, for it to order the library read as they would.
    fn arranged_by(&self) -> ArrangedBy {
        let by = ArrangedBy {
            order: *self.order.borrow(),
            table_sort: self.table_sort.borrow().clone(),
            root: self.root.borrow().clone(),
            leaves_aside: self.leaves_aside,
        };
        if self.leaves_aside {
            *ARRANGED_BY.lock().unwrap_or_else(|p| p.into_inner()) = Some(by.clone());
        }
        by
    }

    /// Searches the library for [query], as it is typed.
    pub fn search(&self, query: &str) {
        *self.query.borrow_mut() = query.to_string();
        self.found();
    }

    /// The songs search finds (search, src/lib/media/search.ts): the whole query, folded, in
    /// the title, the artist (a song with none is found by "Unknown artist") or the record, in
    /// the library's own order.
    fn found(&self) {
        let looking = Looking::for_(&self.query.borrow());
        let found: Vec<Track> =
            self.all.borrow().iter().filter(|(track, folded)| looking.finds(track, folded)).map(|(track, _)| track.clone()).collect();
        // The same songs in the same order: nothing drawn again (the whole list
        // blinked at every sync with nothing new).
        if *self.tracks.borrow() == found {
            return;
        }
        // The same songs, some of them told of differently (a name come from the phone) and so
        // perhaps in other places: the rows whose song or what is said of it changed drawn again,
        // the rest kept as they are; only another set of songs makes the list anew.
        let same_songs = {
            let now = self.tracks.borrow();
            now.len() == found.len() && {
                let mut was: Vec<&str> = now.iter().map(|t| t.id.as_str()).collect();
                let mut is: Vec<&str> = found.iter().map(|t| t.id.as_str()).collect();
                was.sort_unstable();
                is.sort_unstable();
                was == is
            }
        };
        let changed: Vec<usize> =
            if same_songs { self.tracks.borrow().iter().zip(&found).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at).collect() } else { Vec::new() };
        *self.tracks.borrow_mut() = found;
        if same_songs {
            for row in changed {
                self.notify.row_changed(row);
            }
        } else {
            self.notify.reset();
        }
        self.tell_changed();
    }

    fn tell_changed(&self) {
        for told in self.changed.borrow().iter() {
            told();
        }
    }

    /// [told] each time the list changes.
    pub fn on_changed(&self, told: impl Fn() + 'static) {
        self.changed.borrow_mut().push(Box::new(told));
    }

    /// [told] each time the library is read again or its covers made.
    pub fn on_read(&self, told: impl Fn() + 'static) {
        self.read.borrow_mut().push(Box::new(told));
    }

    /// The library in the next order (name, added, played).
    pub fn next_order(&self) {
        let next = self.order.borrow().next();
        *self.order.borrow_mut() = next;
        // The order chosen, the table is sorted by it and by no column.
        *self.table_sort.borrow_mut() = None;
        crate::table::order_chosen();
        self.arrange();
    }

    /// How often each song was listened to, for the table's Plays on rows that are not the
    /// window's Tracks (a page's).
    pub fn set_plays(&self, plays: HashMap<String, i64>) {
        *self.plays.borrow_mut() = plays;
    }

    /// Sorted by the table's column [sort] (its key, downwards) in the place of the order; None
    /// for the order again.
    pub fn set_table_sort(&self, sort: Option<(String, bool)>) {
        if *self.table_sort.borrow() == sort {
            return;
        }
        *self.table_sort.borrow_mut() = sort;
        self.arrange();
    }

    /// Sorted again where the order goes by the plays, which have changed (a backup brought in);
    /// the table's Plays read again.
    fn plays_changed(&self) {
        let plays = play_counts();
        if *self.plays.borrow() == plays {
            return;
        }
        let before = std::mem::replace(&mut *self.plays.borrow_mut(), plays);
        let by_plays = matches!(self.table_sort.borrow().as_ref(), Some((key, _)) if key == "plays");
        if *self.order.borrow() == SortOrder::Played || by_plays {
            self.arrange();
        }
        // Only the rows whose count changed drawn again, not the whole list.
        let plays = self.plays.borrow();
        for (row, track) in self.tracks.borrow().iter().enumerate() {
            if before.get(&track.id) != plays.get(&track.id) {
                self.notify.row_changed(row);
            }
        }
    }

    /// The library in [order]: the one chosen before, as the setting keeps it.
    pub fn set_order(&self, order: SortOrder) {
        *self.order.borrow_mut() = order;
        self.arrange();
    }

    /// The order the songs are in, which the records share (the phone's one `sort`).
    pub fn order(&self) -> SortOrder {
        *self.order.borrow()
    }

    /// The library as it was read, the tapes among it.
    pub fn library(&self) -> Vec<Track> {
        self.library.borrow().clone()
    }

    /// The library folder as the phone's setting names it.
    pub fn root(&self) -> String {
        self.root.borrow().clone()
    }

    /// What is searched for.
    pub fn query(&self) -> String {
        self.query.borrow().clone()
    }

    /// The covers the rows draw.
    pub fn covers(&self) -> Rc<Covers> {
        self.covers.clone()
    }

    /// The songs shown now, in their order: what a song played from them goes on to.
    pub fn shown_tracks(&self) -> Vec<Track> {
        self.tracks.borrow().clone()
    }

    /// A song as a row draws it.
    pub fn song_of(&self, track: &Track) -> Song {
        // As long as it plays for, trimmed.
        let seconds = crate::trim::length_of(track).round() as u64;
        // A tape says how far in it is, under its cover, and how much of it was heard.
        let (length, progress) = crate::tapes::row_said(&track.id, track.duration_sec)
            .unwrap_or_else(|| (format!("{}:{:02}", seconds / 60, seconds % 60), 0.));
        Song {
            key: track.id.as_str().into(),
            title: SharedString::from(track.title.as_str()),
            artist: SharedString::from(track.artist.as_deref().unwrap_or("")),
            length: length.into(),
            cover: self.covers.of(track),
            progress,
            checked: crate::selection::library::is_ticked(&track.id),
            mixed: false,
            album: track.album.as_deref().unwrap_or("").into(),
            year: track.year.map(|year| year.to_string()).unwrap_or_default().into(),
            plays: self.plays.borrow().get(&track.id).map(|n| jukebox_logic::words::format::number(*n as f64)).unwrap_or_default().into(),
            added: jukebox_logic::order::added_of(track).map(jukebox_logic::words::format::date_at).unwrap_or_default().into(),
            // Its place on its record, for the table's `#` (a record's page).
            number: track.track.map(|n| n.to_string()).unwrap_or_default().into(),
        }
    }

    /// The songs whose tick or length has changed ([changed]) drawn again, where they are shown; the whole
    /// list where it is most of it.
    pub fn ticks_changed(&self, changed: &std::collections::HashSet<String>) {
        if changed.len() > COVERS_KEPT {
            self.notify.reset();
            return;
        }
        let rows: Vec<usize> = self.tracks.borrow().iter().enumerate().filter(|(_, track)| changed.contains(&track.id)).map(|(at, _)| at).collect();
        for row in rows {
            self.notify.row_changed(row);
        }
    }

    /// The row a song is at now: the list may have been sorted again, or read again.
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.tracks.borrow().iter().position(|track| track.id == id)
    }

    /// The covers made since the rows were shown: read again as they are shown.
    fn covers_made(&self) {
        crate::stalls::timed("covers made", || self.covers_made_now());
    }

    fn covers_made_now(&self) {
        self.covers.forget();
        self.notify.reset();
        COVERS_ONLY.with(|only| only.set(true));
        for told in self.read.borrow().iter() {
            told();
        }
        COVERS_ONLY.with(|only| only.set(false));
    }
}

/// A search as the phone's (search, src/lib/media/search.ts): the whole query, folded, in the
/// title, the artist (a song with none is found by "Unknown artist") or the record.
pub struct Looking {
    needle: String,
    nameless: bool,
}

impl Looking {
    pub fn for_(query: &str) -> Looking {
        let needle = text::fold_for_match(query);
        let nameless = !needle.is_empty() && text::fold_for_match(&crate::words::common().unknown_artist).contains(&needle);
        Looking { needle, nameless }
    }

    /// What a song is compared by: its title, artist and record, folded.
    pub fn folded(track: &Track) -> [String; 3] {
        [
            text::fold_for_match(&track.title),
            text::fold_for_match(track.artist.as_deref().unwrap_or("")),
            text::fold_for_match(track.album.as_deref().unwrap_or("")),
        ]
    }

    /// Whether [track], compared by [folded], is found.
    pub fn finds(&self, track: &Track, [title, artist, album]: &[String; 3]) -> bool {
        self.needle.is_empty()
            || title.contains(&self.needle)
            || if track.artist.as_deref().is_some_and(|a| !a.trim().is_empty()) { artist.contains(&self.needle) } else { self.nameless }
            || album.contains(&self.needle)
    }
}

impl Model for Rows {
    type Data = Song;

    fn row_count(&self) -> usize {
        self.tracks.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Song> {
        crate::stalls::timed("song rows drawn", || {
            let track = self.tracks.borrow().get(row)?.clone();
            Some(self.song_of(&track))
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

thread_local! {
    // On the window's thread, for what is read in the background to be put into.
    static SHOWN: RefCell<Option<Rc<Rows>>> = const { RefCell::new(None) };
}

/// The window's library as last read, and its folder, for every thread: SHOWN is the window
/// thread's alone, and read from another it was nothing (Discover, built on a thread of
/// its own, found no music and said so).
static READ: std::sync::RwLock<Option<std::sync::Arc<(Vec<Track>, String)>>> = std::sync::RwLock::new(None);

fn shown(work: impl FnOnce(&Rows)) {
    SHOWN.with(|kept| {
        if let Some(rows) = kept.borrow().as_ref() {
            work(rows);
        }
    });
}

/// The library as read from its files, made ready to be shown: as its corrections and lookups say
/// (the phone's mergeMetadata; songs corrected on the phone stood outside their record),
/// with how often each was listened to; for the window's Tracks only ([leaves_aside]), the rows a
/// test makes being the files as they are. From any thread: it is the reading's, so that the
/// window's thread is not held by it.
struct Prepared {
    files: Vec<Track>,
    shown: Vec<Track>,
    plays: Option<HashMap<String, i64>>,
    /// Tracks put in order as the window's were when this was asked for, and the records, the
    /// artists and the folders grouped (20–40 ms on the window's thread for each
    /// song come, sorting and grouping).
    arranged: Option<(ArrangedBy, Vec<(Track, [String; 3])>)>,
    groups: Option<Groups>,
}

/// How the window's Tracks are put in order: the order or the table's column, under which root
/// (its tapes left out), less what is set aside where they are the window's own.
#[derive(Clone, Debug, PartialEq)]
struct ArrangedBy {
    order: SortOrder,
    table_sort: Option<(String, bool)>,
    root: String,
    leaves_aside: bool,
}

/// How the window's Tracks were last put in order, for the reading thread.
static ARRANGED_BY: std::sync::Mutex<Option<ArrangedBy>> = std::sync::Mutex::new(None);

/// The library's songs as [by] puts them in order, each with what a search compares.
fn arranged(mut tracks: Vec<Track>, by: &ArrangedBy, plays: &HashMap<String, i64>) -> Vec<(Track, [String; 3])> {
    // The songs: the tapes are a view of their own, as on the phone.
    tracks.retain(|track| !library::is_tape(&track.folder, &by.root));
    // Less what is set aside: kept out of Tracks, and of nothing else (upkeep::aside).
    if by.leaves_aside {
        tracks = crate::upkeep::aside::without(tracks);
    }
    if let Some((key, down)) = &by.table_sort {
        jukebox_logic::table::sort_by(&mut tracks, key, *down, plays);
    } else {
        let last_played = if by.order == SortOrder::Played { last_played() } else { HashMap::new() };
        sort_tracks(&mut tracks, by.order, &last_played);
    }
    tracks
        .into_iter()
        .map(|track| {
            let folded = Looking::folded(&track);
            (track, folded)
        })
        .collect()
}

/// The library's records, artists and folders, grouped off the window's thread, for the
/// Library's views (sections.rs takes them as the library is read).
pub struct Groups {
    pub albums: Vec<crate::albums::Album>,
    pub artists: Vec<crate::artists::Artist>,
    pub folders: Vec<crate::folders::Folder>,
}

thread_local! {
    /// The groups made with the library last shown, until the Library's views take them.
    static GROUPS: RefCell<Option<Groups>> = const { RefCell::new(None) };
}

thread_local! {
    /// Whether those told of a reading are told of covers made alone, the songs as they were.
    static COVERS_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether what the rows tell of now is their covers made alone: the songs, their records,
/// artists and folders as they were (grouped again on the window's thread for covers).
pub fn covers_only() -> bool {
    COVERS_ONLY.with(std::cell::Cell::get)
}

/// The groups made with the library just shown, once: none where they were not made with it.
pub fn take_groups() -> Option<Groups> {
    GROUPS.with(|kept| kept.borrow_mut().take())
}

fn prepare(files: Vec<Track>, leaves_aside: bool) -> Prepared {
    let shared = if leaves_aside { db::open(&places::database()).ok() } else { None };
    let Some(shared) = shared else { return Prepared { shown: files.clone(), files, plays: None, arranged: None, groups: None } };
    let shown = jukebox_logic::details::library_shown(files.clone(), &shared);
    let plays = play_counts();
    let by = ARRANGED_BY.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let arranged = by.map(|by| {
        let all = arranged(shown.clone(), &by, &plays);
        (by, all)
    });
    // The music, the tapes left out, grouped as the Library's views group it.
    let root = places::root(&shared);
    let music: Vec<Track> = shown.iter().filter(|t| !library::is_tape(&t.folder, &root)).cloned().collect();
    let found = crate::albums::catalogue(&shared);
    let groups = Groups {
        albums: crate::albums::albums_of(&crate::albums::catalogued(music.clone(), &found)),
        artists: crate::artists::artists_of(&music, &crate::credit::Verdicts::read(&shared), &crate::words::common().unknown_artist),
        folders: crate::folders::folders_of(&music, &root),
    };
    Prepared { files, shown, plays: Some(plays), arranged, groups: Some(groups) }
}

/// Shows the library in [window]: what the cache has now, and what the music folder has once
/// it has been read, its covers once they are made. Its order and its search are the Library
/// tab's, which has other views of it (sections.rs).
pub fn show(window: &AppWindow) -> Rc<Rows> {
    let cache_folder = places::library_cache().parent().map_or_else(PathBuf::new, |p| p.to_path_buf());
    let rows = Rc::new(Rows { leaves_aside: true, ..Rows::new(Rc::new(Covers::new(cache_folder.clone()))) });
    if let Ok(shared) = db::open(&places::database()) {
        *rows.root.borrow_mut() = places::root(&shared);
        // The covers the app holds, before the first row is drawn with the one its file has.
        covers::hold(&shared);
    }
    SHOWN.with(|kept| *kept.borrow_mut() = Some(rows.clone()));
    if let Ok(tracks) = Cache::open(&places::library_cache()).and_then(|cache| cache.tracks()) {
        rows.put(tracks);
    }
    window.set_songs(ModelRc::from(rows.clone()));
    read(cache_folder, |_| ());
    rows
}

/// Rows of [tracks] under the library folder [root], as though the library had been read: a
/// test's window, which reads no folder and no cache.
#[cfg(test)]
pub fn made_up(tracks: Vec<Track>, root: &str) -> Rc<Rows> {
    let rows = Rc::new(Rows::new(Rc::new(Covers::new(PathBuf::new()))));
    *rows.root.borrow_mut() = root.to_string();
    // The test's window's own, as show() makes the real window's.
    SHOWN.with(|kept| *kept.borrow_mut() = Some(rows.clone()));
    rows.put(tracks);
    rows
}

/// Reads the music folder again as its setting now names it (a folder chosen in Settings),
/// and shows what is there; [done] is told on the window's thread how many songs were found,
/// or why none could be.
pub fn read_again(done: impl FnOnce(Result<usize, String>) + Send + 'static) {
    let cache_folder = places::library_cache().parent().map_or_else(PathBuf::new, |p| p.to_path_buf());
    if let Ok(shared) = db::open(&places::database()) {
        let root = places::root(&shared);
        shown(|rows| *rows.root.borrow_mut() = root);
    }
    read(cache_folder, done);
}

/// What is told once a reading is in.
type Done = Box<dyn FnOnce(Result<usize, String>) + Send>;

/// Whether a reading of the music folder is under way, and who asked for another meanwhile: one
/// more reading after it for all of them, not one each (the window caught again
/// and again while the phone sent its songs, a reading asked for each).
static READING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WAITING: std::sync::Mutex<Vec<Done>> = std::sync::Mutex::new(Vec::new());

/// Reads the music folder in the background into the cache and the rows, then makes the
/// covers of what is new; [done] is told on the window's thread once the rows are in.
fn read(cache_folder: PathBuf, done: impl FnOnce(Result<usize, String>) + Send + 'static) {
    use std::sync::atomic::Ordering;
    if READING.swap(true, Ordering::SeqCst) {
        WAITING.lock().unwrap_or_else(|p| p.into_inner()).push(Box::new(done));
        return;
    }
    std::thread::spawn(move || {
        let mut told: Vec<Done> = vec![Box::new(done)];
        loop {
            read_once(&cache_folder, told);
            // Asked for again while it read: once more, for everyone who asked.
            told = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|p| p.into_inner()));
            if !told.is_empty() {
                continue;
            }
            READING.store(false, Ordering::SeqCst);
            // One asked between the look and the letting go, and found it under way.
            told = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|p| p.into_inner()));
            if told.is_empty() || READING.swap(true, Ordering::SeqCst) {
                WAITING.lock().unwrap_or_else(|p| p.into_inner()).extend(told);
                return;
            }
        }
    });
}

/// One reading of the music folder, those waiting on it told.
fn read_once(cache_folder: &std::path::Path, told: Vec<Done>) {
    let began = std::time::Instant::now();
    let read = (|| -> rusqlite::Result<(Vec<Track>, PathBuf)> {
        let shared = db::open(&places::database())?;
        let mut cache = Cache::open(&places::library_cache())?;
        let root = places::music(&shared);
        let report = scan::scan(&root, &places::home(), &shared, &mut cache)?;
        eprintln!(
            "library {} in {:.1} s: {} read, {} as they were, {} gone{}",
            root.display(),
            began.elapsed().as_secs_f64(),
            report.read,
            report.kept,
            report.gone,
            if report.unread.is_empty() { String::new() } else { format!(", {} with tags not read", report.unread.len()) }
        );
        Ok((cache.tracks()?, root))
    })();
    let (tracks, root) = match read {
        Ok(read) => read,
        Err(error) => {
            eprintln!("the library could not be read: {error}");
            let why = error.to_string();
            let _ = slint::invoke_from_event_loop(move || told.into_iter().for_each(|done| done(Err(why.clone()))));
            return;
        }
    };
    let count = tracks.len();
    let prepared = prepare(tracks.clone(), true);
    let _ = slint::invoke_from_event_loop(move || {
        shown(|rows| rows.put_prepared(prepared));
        // Songs new here may be ones the phone's entries waited for (sync).
        crate::sync::library_read();
        told.into_iter().for_each(|done| done(Ok(count)));
    });
    make_covers(cache_folder, &root, &tracks);
}

/// The covers of [tracks] made as the phone shows them (media/artwork.ts): records' covers given
/// to their bare songs first, as the phone gives them whenever its library changes
/// (keepSpreadingCovers), then every song's cover made from what the app holds for it, its
/// file's picture, its folder's or its sleeve; then the covers held only as addresses fetched
/// and kept, and what that changes made again. On the thread that asks; the rows are told.
fn make_covers(cache_folder: &std::path::Path, root: &std::path::Path, tracks: &[Track]) {
    // One making at a time, from what the app holds to the covers made: two at once (the sync's
    // reading and its covers changed, at each round) each read what the app holds while the other
    // was changing it.
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(|p| p.into_inner());
    let began = std::time::Instant::now();
    let shared = db::open(&places::database());
    let given = |shared: &rusqlite::Connection| {
        covers::spread::spread_library(shared, tracks, &covers::has_picture).unwrap_or_else(|error| {
            eprintln!("covers: records' covers not given: {error}");
            Vec::new()
        })
    };
    let given_now = shared.as_ref().map(given).unwrap_or_default();
    let held_before = covers::held_now();
    // The sleeves of the songs downloaded on the phone, found again from their files, with what
    // the app holds: what holds a cover of its own is not read for one.
    let mut wanted = Vec::new();
    if let Ok(shared) = &shared {
        covers::hold(shared);
        wanted = covers::downloaded::settle(tracks, &covers::held_now(), &places::root(shared));
        covers::hold(shared);
    }
    let made = covers::make(cache_folder, root, tracks);
    // What the app holds known only now (the phone's downloads' sleeves, found again from their
    // files after the window was first drawn) changes the cover a row looks for though nothing
    // was made: the rows told too, or they kept the sleeve they were first drawn with
    // (Magnetica and Sweden in paper sleeves on each opening, their covers made).
    let held_changed = *covers::held_now() != *held_before;
    // Every small cover read ahead here, for the rows to draw without reading one (songs::AHEAD).
    jukebox_logic::songs::read_ahead(cache_folder, tracks);
    if made > 0 || !given_now.is_empty() || held_changed {
        eprintln!("covers: {made} made in {:.1} s, {} given by their records", began.elapsed().as_secs_f64(), given_now.len());
        let _ = slint::invoke_from_event_loop(|| shown(Rows::covers_made));
    }
    let Ok(shared) = shared else { return };
    if covers::downloaded::fetch(&wanted, &|| false) > 0 {
        covers::downloaded::settle(tracks, &covers::held_now(), &places::root(&shared));
        covers::hold(&shared);
        let made = covers::make(cache_folder, root, tracks);
        jukebox_logic::songs::read_ahead(cache_folder, tracks);
        eprintln!("covers: the phone's downloads' sleeves fetched, {made} made");
        let _ = slint::invoke_from_event_loop(|| shown(Rows::covers_made));
    }
    let kept = covers::artwork::fetch_addressed(&shared, tracks, &covers::has_picture);
    if !kept.is_empty() {
        let given_then = given(&shared);
        covers::hold(&shared);
        let made = covers::make(cache_folder, root, tracks);
        jukebox_logic::songs::read_ahead(cache_folder, tracks);
        eprintln!("covers: {} fetched and kept, {} given by their records, {made} made", kept.len(), given_then.len());
        let _ = slint::invoke_from_event_loop(|| shown(Rows::covers_made));
    }
}

/// A song's details changed (corrected here, a lookup's found, come from the phone): the library
/// shown again over what its files said, nothing read from them again.
pub fn metadata_changed() {
    let Some(files) = SHOWN.with(|kept| kept.borrow().as_ref().filter(|rows| rows.leaves_aside).map(|rows| rows.files.borrow().clone())) else {
        // A test's rows, the files as they are: at once.
        return shown(|rows| {
            let files = rows.files.borrow().clone();
            rows.put(files);
        });
    };
    // Made ready off the window's thread, as a reading of the files is.
    std::thread::spawn(move || {
        let prepared = prepare(files, true);
        let _ = slint::invoke_from_event_loop(move || shown(|rows| rows.put_prepared(prepared)));
    });
}

/// What the app holds for songs' covers has changed (a cover saved or taken off in the details,
/// a backup brought in): their covers made again from it, in the background, the rows told.
pub fn covers_changed() {
    let Some((tracks, cache_folder)) =
        SHOWN.with(|kept| kept.borrow().as_ref().map(|rows| (rows.library(), rows.covers.cache.clone())))
    else {
        return;
    };
    std::thread::spawn(move || {
        // With no database, no music folder to make them under: left to the next asking.
        let Ok(shared) = db::open(&places::database()) else { return };
        make_covers(&cache_folder, &places::music(&shared), &tracks);
    });
}

/// [told] each time the window's library is read again or shown anew (a page that reads all of
/// it, as the rest of a record's does).
pub fn when_read(told: impl Fn() + 'static) {
    SHOWN.with(|kept| {
        if let Some(rows) = kept.borrow().as_ref() {
            rows.on_read(told);
        }
    });
}

/// What is set aside has changed: Tracks lists the library again without it.
pub fn aside_changed() {
    shown(Rows::arrange);
}

/// The library as it was last read, the tapes among it, and its folder as the phone's setting
/// names it: for the pages that go through all of it (src/upkeep).
///
/// From any thread: off the window's, the copy kept as it was last read (READ).
/// How many times a library was put in the rows: what is worked out from the library whole (the
/// videos a search found that are in it) is worked out again only when this has moved.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The library's generation now (GENERATION).
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn library() -> (Vec<Track>, String) {
    SHOWN.with(|kept| kept.borrow().as_ref().map(|rows| (rows.library(), rows.root())))
        .or_else(|| READ.read().unwrap().as_ref().map(|read| read.as_ref().clone()))
        .unwrap_or_default()
}

/// Songs trimmed, or whole again ([changed]): their rows say how long they play for.
pub fn trims_changed(changed: &std::collections::HashSet<String>) {
    shown(|rows| rows.ticks_changed(changed));
}

/// The plays in the shared database have changed: the library sorted by them is sorted again.
pub fn plays_changed() {
    shown(Rows::plays_changed);
}

/// When each song was last played, by its id.
/// How often each song was listened to, by its id (listenedTo's plays).
pub fn play_counts() -> HashMap<String, i64> {
    let read = || -> rusqlite::Result<HashMap<String, i64>> {
        let shared = db::open(&places::database())?;
        let mut query = shared.prepare("SELECT track_id, COUNT(*) FROM plays GROUP BY track_id")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// [work] done with the window's Tracks, where there are any.
#[cfg(test)]
pub fn with_shown<T>(work: impl FnOnce(&Rows) -> T) -> Option<T> {
    SHOWN.with(|kept| kept.borrow().as_ref().map(|rows| work(rows)))
}

/// The window's Tracks sorted by the song table's column [sort], or by the order again (None).
pub fn table_sorted(sort: Option<(String, bool)>) {
    shown(|rows| rows.set_table_sort(sort));
}

pub fn last_played() -> HashMap<String, i64> {
    let read = || -> rusqlite::Result<HashMap<String, i64>> {
        let shared = db::open(&places::database())?;
        let mut query = shared.prepare("SELECT track_id, max(started_at) FROM plays GROUP BY track_id")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, artist: Option<&str>, album: Option<&str>) -> Track {
        Track {
            genre: None,
            id: id.into(),
            path: PathBuf::new(),
            filename: String::new(),
            folder: "Music/Jukebox/".into(),
            title: title.into(),
            artist: artist.map(String::from),
            album: album.map(String::from),
            album_artist: None,
            track: None,
            duration_sec: 1.,
            size: 1,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        }
    }

    /// The same songs put in order again tell nobody and draw nothing again: a sync with nothing
    /// new blinked the whole list. A new order does.
    #[test]
    fn the_same_order_again_draws_nothing() {
        let rows = Rc::new(Rows::new(Rc::new(Covers::new(PathBuf::new()))));
        *rows.root.borrow_mut() = "Music/Jukebox".into();
        rows.put(vec![song("1", "Şımarık", Some("Tarkan"), None), song("2", "Kuzu Kuzu", Some("Tarkan"), None)]);
        let told = Rc::new(std::cell::Cell::new(0));
        rows.on_changed({
            let told = told.clone();
            move || told.set(told.get() + 1)
        });
        rows.arrange();
        rows.arrange();
        assert_eq!(told.get(), 0, "nothing changed");
        rows.search("kuzu");
        assert_eq!(told.get(), 1, "the songs found are others");
    }

    /// The window's library read from another thread is the library, not nothing: Discover is
    /// built on a thread of its own and found no music.
    #[test]
    fn the_library_is_seen_from_another_thread() {
        let rows = Rc::new(Rows::new(Rc::new(Covers::new(PathBuf::new()))));
        *rows.root.borrow_mut() = "Music/Jukebox".into();
        SHOWN.with(|kept| *kept.borrow_mut() = Some(rows.clone()));
        rows.put(vec![song("1", "Şımarık", Some("Tarkan"), None), song("2", "Kuzu Kuzu", Some("Tarkan"), None)]);
        let (seen, root) = std::thread::spawn(library).join().unwrap();
        assert_eq!((seen.len(), root.as_str()), (2, "Music/Jukebox"));
        SHOWN.with(|kept| *kept.borrow_mut() = None);
    }

    fn titles(rows: &Rows) -> Vec<String> {
        rows.shown_tracks().into_iter().map(|t| t.title).collect()
    }

    /// The phone's search: the whole query folded, in the title, the artist or the record;
    /// a song with no artist found by "Unknown artist"; the list's order kept; tapes not shown.
    #[test]
    fn finds_as_the_phone_does() {
        let rows = Rows::new(Rc::new(Covers::new(PathBuf::new())));
        *rows.root.borrow_mut() = "Music/Jukebox".into();
        let mut tape = song("t", "A Tape", Some("Someone"), None);
        tape.folder = "Music/Jukebox/Tapes/".into();
        rows.put(vec![
            song("1", "Şımarık", Some("Tarkan"), Some("Ölürüm Sana")),
            song("2", "Bury the Light", Some("Casey Edwards"), None),
            song("3", "Untitled", None, None),
            song("4", "Abbey Road Medley", Some("The Beatles"), Some("Abbey Road")),
            tape,
        ]);
        assert_eq!(titles(&rows), ["Abbey Road Medley", "Bury the Light", "Şımarık", "Untitled"]);
        rows.search("simarik");
        assert_eq!(titles(&rows), ["Şımarık"]);
        rows.search("OLURUM");
        assert_eq!(titles(&rows), ["Şımarık"]);
        rows.search("unknown art");
        assert_eq!(titles(&rows), ["Untitled"]);
        // The whole query as one, not its words: these two words are in no one field together.
        rows.search("beatles abbey");
        assert!(titles(&rows).is_empty());
        rows.search("abbey road");
        assert_eq!(titles(&rows), ["Abbey Road Medley"]);
        rows.search("  ");
        assert_eq!(titles(&rows).len(), 4);
        rows.search("tape");
        assert!(titles(&rows).is_empty());
    }

    /// How many songs of the data folder's library wear a paper sleeve once their covers are
    /// made as the window makes them, the phone's downloads' sleeves fetched from the network:
    /// none does on the phone. On a copy of the data folder (the records'
    /// covers are written into its database, the downloads' sleeves into its artwork):
    /// `JUKEBOX_DATA_DIR=<copy> cargo test --release -- --ignored counts_the_sleeves --nocapture`.
    #[test]
    #[ignore]
    fn counts_the_sleeves() {
        let shared = db::open(&places::database()).unwrap();
        let root = places::music(&shared);
        let tracks = Cache::open(&places::library_cache()).unwrap().tracks().unwrap();
        let cache_folder = places::library_cache().parent().unwrap().to_path_buf();
        make_covers(&cache_folder, &root, &tracks);
        let sleeved: Vec<&Track> = tracks
            .iter()
            .filter(|track| covers::small_for(&cache_folder, track).is_some_and(|cover| covers::is_sleeve(&cover)))
            .collect();
        for track in &sleeved {
            eprintln!("  sleeve: {} ({})", track.title, track.path.display());
        }
        eprintln!("{} of {} songs wear a paper sleeve", sleeved.len(), tracks.len());
    }
}
