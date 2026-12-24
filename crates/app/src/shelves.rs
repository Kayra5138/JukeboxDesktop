//! The Tracks view's shelves, the window's side (the phone's Shelves.tsx): what the logic puts on
//! each shelf (jukebox_logic's shelves) drawn over the list as `Shelves` (ui/shelves.slint), each
//! cover drawn from as many pixels as it covers, and what the shelves' covers and buttons do. Made
//! again only for other songs, another listen, hour, day or language: the never-heard shelf and the
//! genres' are picked at random, and were shuffled again by every look at the library.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rusqlite::Connection;
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, SharedString, VecModel, Weak};

pub use jukebox_logic::shelves::*;

use crate::covers::SMALL;
use crate::covers::maker::Maker;
use crate::library::{Track, now_ms};
use crate::lists::smart;
use crate::next::shuffle::{artist_key, spread_shuffle};
use crate::playing::{self, Place};
use crate::songs::Covers;
use crate::stats::clock::Calendar;
use crate::wall::cover_pixels;
use crate::{AppWindow, ShelfData, Shelves, Song};

/// How many covers past those seen across the window a shelf has up before it is scrolled: the
/// phone's FIRST (6) was the four its screen shows and two more.
const PAST_SEEN: usize = FIRST - 4;

/// The shelves as they are: each with its songs, and what they were made from.
struct Shown {
    window: Weak<AppWindow>,
    covers: Rc<Covers>,
    shelves: Vec<(Shelf, Vec<Track>)>,
    /// The covers each shelf has up, the window's models.
    models: Vec<Rc<VecModel<Song>>>,
    /// The shelves scrolled, by their keys: all their covers up, and left up.
    opened: HashSet<String>,
    /// How many covers stand across the window.
    seen: usize,
    /// What the shelves were made for: the songs in their order, the listens, the hour, the day
    /// and the language; none until they are made, or once the covers are made again.
    made_for: Option<u64>,
    listens: KeptListens,
    /// The covers made at [side] where that is more pixels than the small cover has.
    sharp: HashMap<String, Image>,
    side: u32,
    /// The shelves in sight down the page: only theirs are made sharp and kept so.
    in_sight: HashSet<usize>,
}

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    /// The thread that makes the shelves' covers sharp where they are drawn from more pixels than
    /// the small cover has (a screen at twice the window's measures): those up, the first shelf first.
    static SHARPENER: Maker<(Track, u32)> = {
        let cache = crate::places::cache_folder();
        let root = crate::db::open(&crate::places::database()).map(|shared| crate::places::music(&shared)).unwrap_or_default();
        Maker::new("shelf-covers", move |(track, side): (Track, u32)| {
            let Some(picture) = crate::covers::square_at(&cache, &root, &track, side) else { return };
            let pixels = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
            let id = track.id;
            let _ = slint::invoke_from_event_loop(move || sharp_made(id, side, pixels));
        })
    };
}

/// The shelves' callbacks bound, with the covers the rows read ([covers]).
pub fn attach(window: &AppWindow, covers: Rc<Covers>) {
    SHOWN.with(|shown| {
        *shown.borrow_mut() = Some(Shown {
            window: window.as_weak(),
            covers,
            shelves: Vec::new(),
            models: Vec::new(),
            opened: HashSet::new(),
            seen: FIRST,
            made_for: None,
            listens: KeptListens::default(),
            sharp: HashMap::new(),
            side: SMALL,
            in_sight: HashSet::new(),
        })
    });
    let shelves = window.global::<Shelves>();
    shelves.set_all(crate::words::library().shelf.all.as_str().into());
    let weak = window.as_weak();
    shelves.on_play(move |shelf, at| {
        let (Some(window), Some(tracks)) = (weak.upgrade(), songs_of(shelf)) else { return };
        play(&window, tracks, at.max(0) as usize);
    });
    // Shuffled here rather than by the player's shuffle, so that the queue itself is in the new
    // order; and spread, as every shuffle of many artists is.
    let weak = window.as_weak();
    shelves.on_shuffle(move |shelf| {
        let (Some(window), Some(tracks)) = (weak.upgrade(), songs_of(shelf)) else { return };
        let dealt = spread_shuffle(&tracks, |track: &Track| artist_key(track.artist.as_deref()), None, &mut smart::coin());
        play(&window, dealt, 0);
    });
    let weak = window.as_weak();
    shelves.on_queue(move |shelf| {
        let (Some(window), Some(tracks)) = (weak.upgrade(), songs_of(shelf)) else { return };
        #[cfg(test)]
        DONE.with(|done| done.borrow_mut().push(("queue", tracks.iter().map(|track| track.id.clone()).collect(), 0)));
        for track in tracks {
            playing::insert(&window, track, Place::End);
        }
    });
    shelves.on_opened(|shelf| {
        with_shown(|shown| {
            let Some((one, _)) = shown.shelves.get(shelf.max(0) as usize) else { return };
            if shown.opened.insert(one.key.clone()) {
                shown.fill(shelf as usize);
            }
        });
    });
    shelves.on_sighted(|shelf, seen| {
        with_shown(|shown| {
            let at = shelf.max(0) as usize;
            let changed = if seen { shown.in_sight.insert(at) } else { shown.in_sight.remove(&at) };
            if changed {
                shown.fill(at);
                if !seen {
                    shown.let_go();
                }
            }
        });
    });
    let weak = window.as_weak();
    shelves.on_sized(move |across| {
        let Some(window) = weak.upgrade() else { return };
        // The covers grow with the window (Shelves.cover): made again at their new pixels.
        let side = cover_pixels(window.global::<Shelves>().get_cover(), window.window().scale_factor()).max(SMALL);
        with_shown(|shown| {
            let seen = across.max(1) as usize;
            if shown.seen != seen || (shown.side != side && !shown.models.is_empty()) {
                shown.seen = seen;
                shown.side = side;
                shown.sharp.clear();
                shown.fill_all();
            }
        });
    });
}

/// [tracks] become what plays, from the one [at] (the phone's `start`, not a tap's mode).
fn play(window: &AppWindow, tracks: Vec<Track>, at: usize) {
    #[cfg(test)]
    DONE.with(|done| done.borrow_mut().push(("play", tracks.iter().map(|track| track.id.clone()).collect(), at)));
    playing::play_list(window, tracks, at);
}

#[cfg(test)]
thread_local! {
    /// What the shelves were asked to play or queue, in a test: the songs and where from.
    pub static DONE: RefCell<Vec<(&'static str, Vec<String>, usize)>> = const { RefCell::new(Vec::new()) };
}

fn with_shown<T>(work: impl FnOnce(&mut Shown) -> T) -> Option<T> {
    SHOWN.with(|shown| shown.borrow_mut().as_mut().map(work))
}

/// The songs of shelf [shelf], in its order.
fn songs_of(shelf: i32) -> Option<Vec<Track>> {
    with_shown(|shown| shown.shelves.get(shelf.max(0) as usize).map(|(_, tracks)| tracks.clone())).flatten()
}

/// The song at [at] on shelf [shelf], for its menu.
pub fn track_at(shelf: usize, at: usize) -> Option<Track> {
    with_shown(|shown| shown.shelves.get(shelf).and_then(|(_, tracks)| tracks.get(at).cloned())).flatten()
}

/// The shelves over [tracks] (the Tracks view's songs, in its order), with what [shared] says of
/// their genres and listens; or, with none, no shelves over the list (another view or look, a
/// search, a placeholder library): their covers let go of, what was on them kept for their return.
pub fn show(tracks: Option<&[Track]>, shared: Option<&Connection>) {
    with_shown(|shown| {
        let Some(window) = shown.window.upgrade() else { return };
        let shelves = window.global::<Shelves>();
        let (Some(tracks), Some(shared)) = (tracks, shared) else {
            shelves.set_shown(false);
            if !shown.models.is_empty() {
                shown.models.clear();
                shown.sharp.clear();
                shelves.set_shelves(ModelRc::default());
            }
            return;
        };
        shelves.set_shown(true);
        let now = now_ms();
        let calendar = Calendar::here();
        let hour = calendar.fields(now).hour.max(0) as u32;
        let listens = shown.listens.now(shared, now, hour, &calendar).cloned();
        let made_for = {
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            // The songs as a set, not in the view's order: a song renamed at a sync moves in an
            // A–Z order, and the shelves, partly picked at random, were picked again over the
            // same songs, every cover on them drawn anew (the whole screen blinked).
            let mut ids: Vec<&str> = tracks.iter().map(|track| track.id.as_str()).collect();
            ids.sort_unstable();
            ids.hash(&mut hash);
            (plays_mark(shared), hour, now.div_euclid(24 * 60 * 60 * 1000), crate::words::now()).hash(&mut hash);
            hash.finish()
        };
        if shown.made_for != Some(made_for) {
            shown.made_for = Some(made_for);
            shown.opened.clear();
            let before: Vec<(String, String, Vec<String>)> = shown
                .shelves
                .iter()
                .map(|(shelf, tracks)| (shelf.key.clone(), shelf.name.clone(), tracks.iter().map(|t| t.id.clone()).collect()))
                .collect();
            shown.make(tracks, shared, listens.as_ref(), now, hour);
            // The same shelves with the same songs in the same places: those drawn kept, only what
            // changed on them (a song's name) put right, not every cover made anew at a sync with
            // nothing new.
            let same = shown.shelves.len() == before.len()
                && shown.shelves.iter().zip(&before).all(|((shelf, tracks), (key, name, ids))| {
                    let mut is: Vec<&String> = tracks.iter().map(|t| &t.id).collect();
                    let mut was: Vec<&String> = ids.iter().collect();
                    is.sort_unstable();
                    was.sort_unstable();
                    &shelf.key == key && &shelf.name == name && is == was
                });
            if same && shown.models.len() == shown.shelves.len() {
                shown.fill_all();
                return;
            }
        } else if !shown.models.is_empty() {
            // The same shelves: their songs as the library now tells of them, by id, and only the
            // covers that changed (a name, a cover made) put right.
            let now: std::collections::HashMap<&str, &Track> = tracks.iter().map(|t| (t.id.as_str(), t)).collect();
            for (_, on) in &mut shown.shelves {
                for track in on.iter_mut() {
                    if let Some(told) = now.get(track.id.as_str()).filter(|told| ***told != *track) {
                        *track = (*told).clone();
                    }
                }
            }
            shown.fill_all();
            return;
        }
        shown.side = cover_pixels(shelves.get_cover(), window.window().scale_factor()).max(SMALL);
        shown.sharp.clear();
        shown.models = (0..shown.shelves.len()).map(|_| Rc::new(VecModel::default())).collect();
        let data: Vec<ShelfData> = shown.shelves.iter().zip(&shown.models).map(|((shelf, tracks), covers)| data_of(shelf, tracks, covers)).collect();
        shelves.set_shelves(ModelRc::new(VecModel::from(data)));
        shelves.set_all(crate::words::library().shelf.all.as_str().into());
        shown.fill_all();
    });
}

/// JUKEBOX_PLACEHOLDER=1's made-up [songs] on shelves of every kind, for pictures of the look
/// (JUKEBOX_SHELVES=1): twenty on each, nothing read, nothing played.
pub fn show_placeholder(window: &AppWindow, songs: &[Song]) {
    let words = &crate::words::library().shelf;
    let kinds = [
        ("new", words.added.clone()),
        ("hour", words.around.replace("{hour}", "21:00")),
        ("repeat", words.repeat.clone()),
        ("while", words.a_while.clone()),
        ("never", words.never.clone()),
        ("genre:Indie", "Indie".to_string()),
    ];
    let data: Vec<ShelfData> = kinds
        .into_iter()
        .enumerate()
        .map(|(at, (key, name))| {
            let covers: Vec<Song> = songs.iter().skip(at * 37).step_by(3).take(MANY).cloned().collect();
            ShelfData {
                key: key.into(),
                held: held_in(covers.len(), covers.len() as f64 * 215.).into(),
                covers: ModelRc::new(VecModel::from(covers)),
                play_said: words.play.replace("{name}", &name).into(),
                shuffle_said: words.shuffle.replace("{name}", &name).into(),
                queue_said: words.queue.replace("{name}", &name).into(),
                name: name.into(),
            }
        })
        .collect();
    let shelves = window.global::<Shelves>();
    shelves.set_all(words.all.as_str().into());
    shelves.set_shelves(ModelRc::new(VecModel::from(data)));
    shelves.set_shown(true);
}


/// A shelf as the window draws it, its covers [covers].
fn data_of(shelf: &Shelf, tracks: &[Track], covers: &Rc<VecModel<Song>>) -> ShelfData {
    let words = &crate::words::library().shelf;
    let seconds: f64 = tracks.iter().map(|track| track.duration_sec.max(0.)).sum();
    ShelfData {
        key: shelf.key.as_str().into(),
        name: shelf.name.as_str().into(),
        held: held_in(tracks.len(), seconds).into(),
        covers: ModelRc::from(covers.clone()),
        play_said: words.play.replace("{name}", &shelf.name).into(),
        shuffle_said: words.shuffle.replace("{name}", &shelf.name).into(),
        queue_said: words.queue.replace("{name}", &shelf.name).into(),
    }
}

impl Shown {
    /// The shelves made over [tracks].
    fn make(&mut self, tracks: &[Track], shared: &Connection, listens: Option<&Listens>, now: i64, hour: u32) {
        let tags = crate::lists::store::tags(shared).unwrap_or_default();
        let found = crate::lists::store::genres_and_years(shared).unwrap_or_default();
        let heard = crate::lists::store::stats(shared).unwrap_or_default();
        let songs: Vec<ShelfSong> = tracks
            .iter()
            .map(|track| ShelfSong {
                id: track.id.clone(),
                artist: track.artist.clone(),
                // A song the library will not date has nought, as the phone's has none.
                added_at: Some(track.added_at).filter(|&at| at > 0),
                genre: found.get(&track.id).and_then(|(genre, _)| genre.clone()),
                tags: tags.get(&track.id).cloned().unwrap_or_default(),
            })
            .collect();
        let words = &crate::words::library().shelf;
        let made = shelves_of(&songs, &heard.plays, &heard.last_played, listens, now, hour, words, &mut smart::coin());
        self.shelves = made
            .into_iter()
            .map(|shelf| {
                let held = shelf.songs.iter().map(|at| tracks[*at].clone()).collect();
                (shelf, held)
            })
            .collect();
    }

    fn fill_all(&mut self) {
        for at in 0..self.models.len() {
            self.fill(at);
        }
    }

    /// Shelf [at]'s covers up: those seen across the window and a few more, or all of them once it
    /// has been scrolled; each sharp where the small cover has too few pixels for it, the small one
    /// until that is made.
    fn fill(&mut self, at: usize) {
        let (Some((shelf, tracks)), Some(model)) = (self.shelves.get(at), self.models.get(at)) else { return };
        let up = if self.opened.contains(&shelf.key) { tracks.len() } else { (self.seen + PAST_SEEN).min(tracks.len()) };
        let mut blurred = false;
        let sighted = self.in_sight.contains(&at);
        let songs: Vec<Song> = tracks[..up]
            .iter()
            .map(|track| {
                let cover = match self.sharp.get(&track.id).filter(|_| sighted) {
                    Some(sharp) => sharp.clone(),
                    None => {
                        blurred |= sighted && self.side > SMALL;
                        self.covers.of(track)
                    }
                };
                Song {
                    title: SharedString::from(track.title.as_str()),
                    artist: SharedString::from(track.artist.as_deref().unwrap_or("")),
                    cover,
                    ..Song::default()
                }
            })
            .collect();
        // Only the covers that changed drawn again, the rest kept as they are.
        crate::models::put_vec(model, songs);
        if blurred {
            self.ask_sharp();
        }
    }

    /// The sharp covers no shelf in sight shows let go of: the small ones stand for them out of sight.
    fn let_go(&mut self) {
        let shown: HashSet<&str> = self
            .shelves
            .iter()
            .enumerate()
            .filter(|(at, _)| self.in_sight.contains(at))
            .flat_map(|(_, (_, tracks))| tracks.iter().map(|track| track.id.as_str()))
            .collect();
        self.sharp.retain(|id, _| shown.contains(id.as_str()));
    }

    /// Every cover up and not yet sharp asked for, the first shelf's first.
    fn ask_sharp(&self) {
        if self.side <= SMALL {
            return;
        }
        let mut asked = HashSet::new();
        let mut wanted = Vec::new();
        for (at, ((_, tracks), model)) in self.shelves.iter().zip(&self.models).enumerate() {
            if !self.in_sight.contains(&at) {
                continue;
            }
            let up = slint::Model::row_count(&**model).min(tracks.len());
            for track in &tracks[..up] {
                if !self.sharp.contains_key(&track.id) && asked.insert(track.id.clone()) {
                    wanted.push((track.clone(), self.side));
                }
            }
        }
        SHARPENER.with(|maker| maker.want(wanted));
    }
}

/// A sharp cover made, come back to the window's thread: put in the place of the small one on every
/// shelf that has it up.
fn sharp_made(id: String, side: u32, pixels: SharedPixelBuffer<Rgb8Pixel>) {
    with_shown(|shown| {
        if shown.side != side || shown.models.is_empty() {
            return;
        }
        let picture = Image::from_rgb8(pixels);
        shown.sharp.insert(id.clone(), picture.clone());
        for (shelf, ((_, tracks), model)) in shown.shelves.iter().zip(&shown.models).enumerate() {
            if !shown.in_sight.contains(&shelf) {
                continue;
            }
            for (at, track) in tracks.iter().enumerate().take(slint::Model::row_count(&**model)) {
                if track.id == id
                    && let Some(song) = slint::Model::row_data(&**model, at)
                {
                    slint::Model::set_row_data(&**model, at, Song { cover: picture.clone(), ..song });
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "shelves_tests.rs"]
mod tests;
