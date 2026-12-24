//! The Library's views pinched out into walls of covers, each as the phone's ZoomStack has it
//! (LibraryScreen.tsx): the songs, the records, the artists and the folders, each with its own
//! level kept where the phone keeps it (`library:zoom:<view>`), the tapes not at all. One wall
//! draws them all, the list included (level nought, and the list made larger under it, which the
//! phone has no step for: `LIST_GROWN`, MediaRow's `grown`): only the lines in sight and a few either
//! side, each where it is down the wall (the phone's GridLevel `offsets` and rowWindow), because
//! a list that has to bring an entry to an exact place cannot be Slint's ListView, which places
//! its rows by a height it guesses (§5). What a cover says and does is the phone's for
//! each view: a song's title and artist under it and a press that plays it, its menu held; a
//! record's name and whoever it is by, opened at a press; an artist's or a folder's name alone,
//! opened; the songs under the headings of their order (letterLabel, monthLabel), the others
//! with none. Every cover is drawn from at least as many pixels as it covers (`cover_pixels`):
//! the small covers, made smaller for the close walls, and made sharp where they have too few
//! (`Sharp`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, Rgb8Pixel, SharedPixelBuffer, SharedString, VecModel};

use super::{COVER_LOOKED, Open, Sections, View, album_line, tracks_said};
use crate::AppWindow;
use crate::albums::Album;
use crate::artists::Artist;
use crate::covers::SMALL;
use crate::covers::maker::Maker;
use crate::folders::Folder;
use crate::library::Track;
use crate::songs::{Covers, Rows};
use crate::wall::{
    under_head,
    FIRST_LEVEL, LAST_LEVEL, Laid, WallMeasure, WallRow, columns_at, cover_pixels, grown_at, stepped, wall_cell_at, wall_measure,
    wall_rows,
};
use crate::{CoverLine, Library, Song};

/// The views a wall is a wall of, in the order of [View], and the name each keeps its level
/// under (`${SETTINGS.listZoom}:<name>`).
pub(super) const WALLED: [(View, &str); 4] = [(View::Tracks, "tracks"), (View::Albums, "albums"), (View::Artists, "artists"), (View::Folders, "folders")];

thread_local! {
    /// The keyboard's place on the wall: the view it is on and its entry.
    static CURSOR: Cell<Option<(View, usize)>> = const { Cell::new(None) };
}

/// The setting [view]'s level is kept under.
pub(super) fn zoom_setting(view: View) -> Option<String> {
    WALLED.iter().find(|(walled, _)| *walled == view).map(|(_, name)| format!("library:zoom:{name}"))
}

/// What a wall is a wall of: the view's entries, in its order and as the search leaves them.
#[derive(Default)]
pub(super) enum Shown {
    #[default]
    Nothing,
    /// The songs, each row of the list the window's own (the playing one marked, its menu), and
    /// the order they are in, which says what headings they stand under on the wall.
    Tracks(Vec<Track>, crate::order::SortOrder),
    Albums(Vec<Album>),
    Artists(Vec<Rc<Artist>>),
    Folders(Vec<Rc<Folder>>),
    /// Made-up songs as they are drawn (JUKEBOX_PLACEHOLDER).
    Songs(Vec<Song>),
}

impl Shown {
    /// The entries of [self] told of differently from those of [before], where it is as many and
    /// of the same kind; None otherwise.
    fn differing_from(&self, before: &Shown) -> Option<Vec<usize>> {
        let same = |at: usize| -> bool {
            match (self, before) {
                (Shown::Tracks(now, _), Shown::Tracks(was, _)) => now[at] == was[at],
                (Shown::Albums(now), Shown::Albums(was)) => {
                    now[at].name == was[at].name && now[at].artist == was[at].artist && now[at].tracks == was[at].tracks
                }
                (Shown::Artists(now), Shown::Artists(was)) => now[at].name == was[at].name && now[at].tracks == was[at].tracks,
                (Shown::Folders(now), Shown::Folders(was)) => now[at].name == was[at].name && now[at].tracks == was[at].tracks,
                (Shown::Songs(now), Shown::Songs(was)) => now[at] == was[at],
                _ => false,
            }
        };
        let kind = std::mem::discriminant(self) == std::mem::discriminant(before);
        (kind && self.len() == before.len()).then(|| (0..self.len()).filter(|&at| !same(at)).collect())
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Shown::Nothing => 0,
            Shown::Tracks(tracks, _) => tracks.len(),
            Shown::Albums(albums) => albums.len(),
            Shown::Artists(artists) => artists.len(),
            Shown::Folders(folders) => folders.len(),
            Shown::Songs(songs) => songs.len(),
        }
    }

    /// What a cover is named by on the wall of three (titleOf).
    fn title(&self, at: usize) -> String {
        match self {
            Shown::Nothing => String::new(),
            Shown::Tracks(tracks, _) => tracks[at].title.clone(),
            Shown::Albums(albums) => albums[at].name.clone(),
            Shown::Artists(artists) => artists[at].name.clone(),
            Shown::Folders(folders) => folders[at].name.clone(),
            Shown::Songs(songs) => songs[at].title.to_string(),
        }
    }

    /// What is under its name there (detailOf): a song's artist, whoever a record is by; an
    /// artist and a folder have none.
    fn under(&self, at: usize) -> String {
        match self {
            Shown::Tracks(tracks, _) => tracks[at].artist.clone().unwrap_or_default(),
            Shown::Albums(albums) => albums[at].artist.clone().unwrap_or_default(),
            Shown::Songs(songs) => songs[at].artist.to_string(),
            _ => String::new(),
        }
    }

    /// Whether the wall of three has a line under the names (wallMeasure's `detailed`).
    fn detailed(&self) -> bool {
        matches!(self, Shown::Tracks(..) | Shown::Albums(_) | Shown::Songs(_))
    }

    /// The songs an entry's cover is found among (useAlbumArtwork; an artist's, their first record
    /// with a picture: Covers::sleeve_of).
    fn covers<'a>(&'a self, at: usize, covers: &Covers) -> &'a [Track] {
        let tracks: &[Track] = match self {
            Shown::Nothing | Shown::Songs(_) => &[],
            Shown::Tracks(tracks, _) => std::slice::from_ref(&tracks[at]),
            Shown::Albums(albums) => &albums[at].tracks,
            Shown::Artists(artists) => covers.sleeve_of(&artists[at]),
            Shown::Folders(folders) => &folders[at].tracks,
        };
        &tracks[..tracks.len().min(COVER_LOOKED)]
    }

    /// The songs an entry stands for, which its box chooses together.
    pub(super) fn songs(&self, at: usize) -> Vec<Track> {
        match self {
            Shown::Nothing | Shown::Songs(_) => Vec::new(),
            Shown::Tracks(tracks, _) => tracks.get(at).cloned().into_iter().collect(),
            Shown::Albums(albums) => albums.get(at).map(|album| album.tracks.clone()).unwrap_or_default(),
            Shown::Artists(artists) => artists.get(at).map(|artist| artist.tracks.clone()).unwrap_or_default(),
            Shown::Folders(folders) => folders.get(at).map(|folder| folder.tracks.clone()).unwrap_or_default(),
        }
    }

    fn ids(&self, at: usize) -> Vec<&str> {
        let tracks: &[Track] = match self {
            Shown::Nothing | Shown::Songs(_) => &[],
            Shown::Tracks(tracks, _) => std::slice::from_ref(&tracks[at]),
            Shown::Albums(albums) => &albums[at].tracks,
            Shown::Artists(artists) => &artists[at].tracks,
            Shown::Folders(folders) => &folders[at].tracks,
        };
        tracks.iter().map(|track| track.id.as_str()).collect()
    }

    /// What the list's row says under an entry's name (BrowseRow): a record's whoever, songs and
    /// year; an artist's songs and records; a folder's songs and where it is.
    fn line(&self, at: usize) -> String {
        match self {
            Shown::Nothing | Shown::Tracks(..) | Shown::Songs(_) => String::new(),
            Shown::Albums(albums) => album_line(&albums[at]),
            Shown::Artists(artists) => {
                let artist = &artists[at];
                format!("{} · {}", tracks_said(artist.tracks.len()), crate::words::common().albums.say(artist.albums.len() as i64))
            }
            Shown::Folders(folders) => {
                let folder = &folders[at];
                if !folder.path.is_empty() && folder.path != folder.name {
                    format!("{} · {}", tracks_said(folder.tracks.len()), folder.path)
                } else {
                    tracks_said(folder.tracks.len())
                }
            }
        }
    }
}

/// A view's wall: its entries, its level, its lines as that level lays them out and those of
/// them drawn, and where it was scrolled while another view was shown.
/// How a record with its songs is measured: a song's row, the least a record takes (its cover and
/// name), and the room round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grouped {
    pub(super) row: f32,
    pub(super) least: f32,
    pub(super) room: f32,
}

impl Grouped {
    /// How tall a record of [songs] songs is.
    fn height(&self, songs: usize) -> f32 {
        (songs as f32 * self.row).max(self.least) + 2. * self.room
    }
}

pub(super) struct Wall {
    pub(super) shown: RefCell<Shown>,
    /// The heading each entry stands under, where the view has any (the songs' sectionOf):
    /// worked out when a wall of them is first laid out, the list needing none.
    sections: RefCell<Option<Vec<String>>>,
    pub(super) zoom: Cell<i32>,
    pub(super) kept_y: Cell<f32>,
    /// Its lines as the phone makes them (wallRows), of the entries' places, and where each is.
    lines: RefCell<Vec<WallRow<usize>>>,
    pub(super) laid: RefCell<Laid>,
    /// What the lines were laid out with: the covers to a line, where the first begins, a line's
    /// height and a heading's.
    laid_with: Cell<Option<(usize, f32, f32, f32, Option<Grouped>)>>,
    /// The entries told of differently since the wall was last shown, as many and of the same
    /// kind as before (a song's name come from the phone): what `lay` draws again where its lines
    /// stay where they were. None where that is not known.
    differing: RefCell<Option<Vec<usize>>>,
    /// The records with their songs beside them, as they are measured, where the list is drawn
    /// so (`Library.grouped`).
    grouped: Cell<Option<Grouped>>,
    /// The lines drawn, from the first to before the last.
    drawn: Cell<(usize, usize)>,
    /// How far down the wall is scrolled and how tall it is seen, as last drawn.
    seen: Cell<(f32, f32)>,
    /// How many pixels across its covers are made ([cover_pixels]): the small cover's where it
    /// has enough, fewer for the close walls, more for the walls of three to eight and the
    /// larger lists, which are made sharp ([Sharp]).
    pub(super) side: Cell<u32>,
    /// The covers made at [side] where that is more than the small cover's.
    sharp: RefCell<Sharp>,
    /// Whether it is out of sight: another tab shown, or a page open over it.
    out_of_sight: Cell<bool>,
    /// The songs' rows as the list draws them, for the songs' list.
    rows: Rc<Rows>,
    covers: Rc<Covers>,
    pub(super) notify: ModelNotify,
}

/// How many lines either side of those in sight are drawn as well, for a turn of the wheel to
/// find them there.
const LINES_SPARE: usize = 2;

/// How many bytes of sharp covers a wall holds at most: those of the lines in sight, the middle
/// first, then of the line either side of them as far as this goes, the rest drawn from the small
/// covers until they come into sight. A wall of three as wide as a big screen at twice its pixels
/// is about nine covers of a thousand pixels in sight (three megabytes each); Skia keeps a copy of
/// each as it draws it (§5, held to every drawn line, 306 MB in glass at twice the pixels).
const SHARP_BUDGET: usize = 28 << 20;

/// The covers of a wall made sharp, at more pixels than the small cover has (the
/// wall of three soft): by the song whose cover each is, the pixels it was made at and the
/// picture; and the lines of the wall each was wanted for, which are drawn again when it comes.
/// Only those of the lines in sight and about them are kept, let go of as the wall leaves them.
#[derive(Default)]
pub(super) struct Sharp {
    made: HashMap<String, (u32, Image)>,
    wanted: HashMap<String, Vec<usize>>,
    /// Whether what is wanted was asked for the lines as they are laid out and the side as it is.
    asked: bool,
}

/// A cover to be made sharp: the song whose cover it is and its pixels across.
struct Sharpen {
    track: Track,
    side: u32,
}

thread_local! {
    /// The thread that makes the walls' sharp covers, the nearest to the middle of the sight
    /// first (`covers::maker`); one for every wall, the one shown asking.
    static SHARPENER: Maker<Sharpen> = {
        let cache = crate::playing::cache_folder();
        let root = crate::db::open(&crate::places::database()).map(|shared| crate::places::music(&shared)).unwrap_or_default();
        Maker::new("wall-covers", move |wanted: Sharpen| {
            let Some(picture) = crate::covers::square_at(&cache, &root, &wanted.track, wanted.side) else { return };
            let pixels = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
            let (id, side) = (wanted.track.id, wanted.side);
            let _ = slint::invoke_from_event_loop(move || sharp_made(id, side, pixels));
        })
    };
}

/// A sharp cover made, come back to the window's thread: given to the wall shown, which drew the
/// small cover in its place until now.
fn sharp_made(id: String, side: u32, pixels: SharedPixelBuffer<Rgb8Pixel>) {
    let Some(sections) = super::SECTIONS.with(|kept| kept.borrow().clone()) else { return };
    if let Some(wall) = sections.wall() {
        wall.sharp_came(id, side, Image::from_rgb8(pixels));
    }
}

impl Wall {
    pub(super) fn new(rows: Rc<Rows>, covers: Rc<Covers>) -> Wall {
        Wall {
            shown: RefCell::new(Shown::Nothing),
            sections: RefCell::new(None),
            zoom: Cell::new(0),
            kept_y: Cell::new(0.),
            lines: RefCell::new(Vec::new()),
            laid: RefCell::new(Laid::default()),
            laid_with: Cell::new(None),
            differing: RefCell::new(None),
            grouped: Cell::new(None),
            drawn: Cell::new((0, 0)),
            seen: Cell::new((0., 0.)),
            side: Cell::new(SMALL),
            sharp: RefCell::new(Sharp::default()),
            out_of_sight: Cell::new(false),
            rows,
            covers,
            notify: ModelNotify::default(),
        }
    }

    /// [shown] on the wall, drawn again.
    pub(super) fn show(&self, shown: Shown) {
        let differing = shown.differing_from(&self.shown.borrow());
        *self.differing.borrow_mut() = differing;
        *self.shown.borrow_mut() = shown;
        *self.sections.borrow_mut() = None;
        self.laid_with.set(None);
    }

    /// The lines [columns] long (one, the list's rows, at level nought), each where [top],
    /// [row] and [head] put it, drawn again where anything changed.
    fn lay(&self, columns: usize, top: f32, row: f32, head: f32, grouped: Option<Grouped>) {
        let with = (columns.max(1), top, row, head, grouped);
        if self.laid_with.get() == Some(with) {
            return;
        }
        self.laid_with.set(Some(with));
        self.grouped.set(grouped);
        let laid_before = self.laid.borrow().clone();
        let lines_before = self.lines.borrow().clone();
        let count = self.shown.borrow().len();
        let blocks = match (&*self.shown.borrow(), grouped) {
            (Shown::Albums(albums), Some(measure)) if self.zoom.get() <= 0 => Some(albums.iter().map(|album| measure.height(album.tracks.len())).collect::<Vec<_>>()),
            _ => None,
        };
        if let Some(heights) = blocks {
            self.lines.borrow_mut().clear();
            *self.laid.borrow_mut() = Laid::blocks(&heights, top);
        } else if self.zoom.get() <= 0 {
            self.lines.borrow_mut().clear();
            *self.laid.borrow_mut() = Laid::list(count, top, row);
        } else {
            let places: Vec<usize> = (0..count).collect();
            if self.sections.borrow().is_none() {
                let made = match &*self.shown.borrow() {
                    Shown::Tracks(tracks, order) => song_sections(tracks, *order),
                    _ => Vec::new(),
                };
                *self.sections.borrow_mut() = Some(made);
            }
            let sections = self.sections.borrow();
            let sections = sections.as_deref().unwrap_or_default();
            let section = |at: &usize| sections.get(*at).cloned().unwrap_or_default();
            let headed = sections.len() == count && count > 0;
            let (lines, row_of) = wall_rows(&places, with.0, if headed { Some(&section) } else { None }, None);
            *self.laid.borrow_mut() = Laid::of(&lines, &row_of, top, row, head);
            *self.lines.borrow_mut() = lines;
        }
        let rows = self.laid.borrow().rows();
        let (first, end) = self.drawn.get();
        self.drawn.set((first.min(rows), end.min(rows)));
        // Its lines where they were, only what is on them changed (a song's name come from the
        // phone): the lines drawn told so, each kept as it is drawn, rather than all made anew,
        // the whole view blinking for one song.
        if *self.laid.borrow() == laid_before && *self.lines.borrow() == lines_before && rows > 0 {
            // Only the lines that hold an entry told of differently: a line told of at all is
            // made anew whole, its covers with it (its cells are a list of their own).
            let differing = self.differing.borrow_mut().take();
            let (first, end) = self.drawn.get();
            let laid = self.laid.borrow();
            for line in first..end {
                let (from, count) = laid.span(line);
                let told = differing.as_ref().is_none_or(|differing| differing.iter().any(|&at| at >= from && at < from + count));
                if told {
                    self.notify.row_changed(line - first);
                }
            }
            return;
        }
        // Its lines are others: what is made sharp asked again.
        self.sharp.borrow_mut().asked = false;
        self.notify.reset();
    }

    /// The lines drawn for the wall scrolled [offset] down and [height] tall: those lost at
    /// either end let go, those come made, the rest kept as they are; and the covers of those
    /// lines made sharp, where the wall's are.
    fn show_lines(&self, offset: f32, height: f32) {
        self.seen.set((offset, height));
        let changed = self.lines_between(offset, height);
        if changed || !self.sharp.borrow().asked {
            self.sharpen();
        }
    }

    /// The lines drawn changed to those about [offset] and [height]; whether they did.
    fn lines_between(&self, offset: f32, height: f32) -> bool {
        let (first, end) = {
            let laid = self.laid.borrow();
            let (first, end) = laid.rows_between(offset, offset + height);
            (first.saturating_sub(LINES_SPARE), (end + LINES_SPARE).min(laid.rows()))
        };
        let (was_first, was_end) = self.drawn.get();
        if (first, end) == (was_first, was_end) {
            return false;
        }
        if first >= was_end || end <= was_first {
            self.drawn.set((first, end));
            self.notify.reset();
            return true;
        }
        // The top end first, then the bottom one, the model as each change leaves it.
        if first > was_first {
            self.drawn.set((first, was_end));
            self.notify.row_removed(0, first - was_first);
        } else if first < was_first {
            self.drawn.set((first, was_end));
            self.notify.row_added(0, was_first - first);
        }
        if end < was_end {
            self.drawn.set((first, end));
            self.notify.row_removed(end - first, was_end - end);
        } else if end > was_end {
            self.drawn.set((first, end));
            self.notify.row_added(was_end - first, end - was_end);
        }
        true
    }

    /// The covers of the lines drawn asked to be made sharp where the wall's are drawn from more
    /// pixels than the small cover has: those of the lines in sight first, the middle of the sight
    /// first among them, then the lines either side, as far as [SHARP_BUDGET] goes; those made
    /// for lines no longer drawn let go of.
    fn sharpen(&self) {
        let side = self.side.get();
        let mut wanted: Vec<Sharpen> = Vec::new();
        let mut lines_of: HashMap<String, Vec<usize>> = HashMap::new();
        if side > SMALL && !self.out_of_sight.get() {
            let laid = self.laid.borrow();
            let shown = self.shown.borrow();
            let (offset, height) = self.seen.get();
            let middle = offset + height / 2.;
            // The lines in sight and one either side, for a turn of the wheel to find sharp.
            let (first, end) = laid.rows_between(offset, offset + height);
            let (first, end) = (first.saturating_sub(1), (end + 1).min(laid.rows()));
            let mut lines: Vec<usize> = (first..end).filter(|&line| !laid.is_head(line)).collect();
            let away = |line: usize| {
                let top = laid.top_of(line);
                let bottom = top + laid.row_height;
                if bottom < offset || top > offset + height { (1, (top - middle).abs() as i64) } else { (0, (top - middle).abs() as i64) }
            };
            lines.sort_by_key(|&line| away(line));
            let each = side as usize * side as usize * 3;
            let mut bytes = 0;
            let made = &self.sharp.borrow().made;
            'lines: for line in lines {
                let (from, count) = laid.span(line);
                for at in from..(from + count).min(shown.len()) {
                    let Some(track) = self.covers.standing_for(shown.covers(at, &self.covers)) else { continue };
                    if let Some(lines) = lines_of.get_mut(&track.id) {
                        lines.push(line);
                        continue;
                    }
                    if bytes + each > SHARP_BUDGET {
                        break 'lines;
                    }
                    bytes += each;
                    lines_of.insert(track.id.clone(), vec![line]);
                    if !made.get(&track.id).is_some_and(|(made, _)| *made == side) {
                        wanted.push(Sharpen { track: track.clone(), side });
                    }
                }
            }
        }
        let mut sharp = self.sharp.borrow_mut();
        sharp.made.retain(|id, _| lines_of.contains_key(id));
        sharp.wanted = lines_of;
        sharp.asked = true;
        drop(sharp);
        SHARPENER.with(|maker| maker.want(wanted));
    }

    /// A sharp cover come: kept where its lines are still drawn at its size, and they drawn again.
    pub(super) fn sharp_came(&self, id: String, side: u32, picture: Image) {
        let mut sharp = self.sharp.borrow_mut();
        let Some(lines) = sharp.wanted.get(&id).cloned() else { return };
        if side != self.side.get() {
            return;
        }
        sharp.made.insert(id, (side, picture));
        drop(sharp);
        let (first, end) = self.drawn.get();
        for line in lines {
            if (first..end).contains(&line) {
                self.notify.row_changed(line - first);
            }
        }
    }

    /// The sharp covers let go of, nothing more made: the wall is no longer shown.
    pub(super) fn let_go_of_sharp(&self) {
        let held = std::mem::take(&mut *self.sharp.borrow_mut());
        // The lines drawn hold them too.
        if !held.made.is_empty() {
            self.notify.reset();
        }
    }

    /// The songs whose covers are wanted sharp now, and those made and kept.
    #[cfg(test)]
    pub(super) fn sharp_now(&self) -> (Vec<String>, Vec<String>) {
        let sharp = self.sharp.borrow();
        (sharp.wanted.keys().cloned().collect(), sharp.made.keys().cloned().collect())
    }

    /// The cover that stands for [tracks] as the wall draws it now: made sharp where it is drawn
    /// from more pixels than the small cover has (the small cover until it comes), else the small
    /// cover, or made smaller for the close walls.
    fn cover_of(&self, tracks: &[Track]) -> Image {
        let side = self.side.get();
        if side <= SMALL {
            return self.covers.of_any_at(tracks, side);
        }
        let Some(track) = self.covers.standing_for(tracks) else { return Image::default() };
        if let Some((_, picture)) = self.sharp.borrow().made.get(&track.id) {
            return picture.clone();
        }
        self.covers.of(track)
    }

    /// An entry as the list's row draws it.
    fn listed(&self, shown: &Shown, at: usize) -> Song {
        match shown {
            Shown::Tracks(tracks, _) => {
                let row = self.rows.row_data(at).unwrap_or_default();
                return if self.side.get() > SMALL { Song { cover: self.cover_of(std::slice::from_ref(&tracks[at])), ..row } } else { row };
            }
            Shown::Songs(songs) => return songs[at].clone(),
            _ => {}
        }
        let ticks = crate::selection::library::song_ticks(shown.ids(at).into_iter());
        Song {
            title: shown.title(at).into(),
            artist: shown.line(at).into(),
            cover: self.cover_of(shown.covers(at, &self.covers)),
            ..ticks
        }
    }

    /// An entry as a cover of the wall draws it.
    fn covered(&self, shown: &Shown, at: usize) -> Song {
        if let Shown::Songs(songs) = shown {
            return Song { length: SharedString::default(), ..songs[at].clone() };
        }
        let ticks = crate::selection::library::song_ticks(shown.ids(at).into_iter());
        Song {
            title: shown.title(at).into(),
            artist: SharedString::from(shown.under(at)),
            length: SharedString::default(),
            cover: self.cover_of(shown.covers(at, &self.covers)),
            progress: 0.,
            ..ticks
        }
    }
}

impl Model for Wall {
    type Data = CoverLine;

    fn row_count(&self) -> usize {
        let (first, end) = self.drawn.get();
        end - first
    }

    fn row_data(&self, row: usize) -> Option<CoverLine> {
        crate::stalls::timed("wall lines drawn", || {
            let line = self.drawn.get().0 + row;
            let laid = self.laid.borrow();
            let top = laid.top_of(line);
            if laid.is_head(line) {
                let label = match self.lines.borrow().get(line) {
                    Some(WallRow::Head { label, .. }) => label.clone(),
                    _ => String::new(),
                };
                return Some(CoverLine { first: -1, top, head: label.into(), cells: ModelRc::default(), tall: 0. });
            }
            let (first, count) = laid.span(line);
            let shown = self.shown.borrow();
            if count == 0 || first + count > shown.len() {
                return None;
            }
            let listed = self.zoom.get() <= 0;
            // A record with its songs: its own row first, then each of its songs as a row of the
            // table draws it, numbered as the record has it.
            if let (Shown::Albums(albums), Some(_), true) = (&*shown, self.grouped.get(), listed) {
                let mut cells = vec![self.listed(&shown, first)];
                cells.extend(albums[first].tracks.iter().enumerate().map(|(at, track)| {
                    let number = track.track.map_or_else(|| (at + 1).to_string(), |n| n.to_string());
                    Song { number: number.into(), cover: Image::default(), ..self.rows.song_of(track) }
                }));
                return Some(CoverLine { first: first as i32, top, head: SharedString::default(), cells: ModelRc::new(VecModel::from(cells)), tall: laid.height_of(line) });
            }
            let cells: Vec<Song> = (first..first + count).map(|at| if listed { self.listed(&shown, at) } else { self.covered(&shown, at) }).collect();
            Some(CoverLine { first: first as i32, top, head: SharedString::default(), cells: ModelRc::new(VecModel::from(cells)), tall: 0. })
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

impl Sections {
    /// The wall of the view shown; none for the tapes.
    pub(super) fn wall(&self) -> Option<Rc<Wall>> {
        self.wall_of(self.view.get())
    }

    pub(super) fn wall_of(&self, view: View) -> Option<Rc<Wall>> {
        WALLED.iter().position(|(walled, _)| *walled == view).map(|at| self.walls[at].clone())
    }

    /// The view's wall given [shown]: made the window's wall where another view's was, at the
    /// place it was left; drawn again where it is.
    pub(super) fn show_wall(&self, shown: Shown) {
        let (Some(wall), Some(window)) = (self.wall(), self.window.upgrade()) else { return };
        wall.show(shown);
        let library = window.global::<Library>();
        let view = self.view.get();
        let before = self.wall_shown.replace(Some(view));
        let swapped = before != Some(view);
        if swapped {
            if let Some(left) = before.and_then(|before| self.wall_of(before)) {
                left.kept_y.set(library.get_wall_y());
                left.let_go_of_sharp();
            }
            library.set_wall(ModelRc::from(wall.clone()));
        }
        self.measured();
        if swapped {
            let (_, height, below) = self.wall_size.get();
            let most = (wall.laid.borrow().height(below) - height).max(0.);
            library.set_wall_y(wall.kept_y.get().max(-most).min(0.));
            self.wall_moved();
        }
    }

    /// The wall measured for its level and width (wallMeasure: names under the covers, with a
    /// line under them where the view has one), as the window draws it.
    pub(super) fn measure(&self) -> WallMeasure {
        let (width, _, _) = self.wall_size.get();
        let (zoom, detailed) = self.wall().map_or((0, false), |wall| (wall.zoom.get(), wall.shown.borrow().detailed()));
        wall_measure(columns_at(zoom).max(1), width, 1., detailed, false)
    }

    /// How many pixels across the covers of the view shown are made at, at its level as the
    /// window draws it: never fewer than they cover on the screen ([cover_pixels]); the small
    /// cover where it has enough, made smaller only for the close walls (hundreds of covers in
    /// sight, each kept at the size it is drawn: the phone's CoverRow), sharp where it has too few.
    pub(super) fn cover_side(&self) -> u32 {
        let (Some(wall), Some(window)) = (self.wall(), self.window.upgrade()) else { return SMALL };
        let level = wall.zoom.get();
        let library = window.global::<Library>();
        library.set_list_grown(grown_at(level));
        let measure = self.measure();
        let drawn = if level <= 0 { library.get_list_cover() } else { measure.cell };
        let pixels = cover_pixels(drawn, window.window().scale_factor());
        if pixels > SMALL || (level > 0 && measure.dense) { pixels } else { SMALL }
    }

    /// The level and its measure told to the window, the lines laid out for it.
    pub(super) fn measured(&self) {
        let Some(wall) = self.wall() else { return };
        let level = wall.zoom.get();
        let measure = self.measure();
        let Some(window) = self.window.upgrade() else { return };
        let side = self.cover_side();
        if wall.side.replace(side) != side {
            wall.sharp.borrow_mut().asked = false;
            wall.notify.reset();
        }
        let library = window.global::<Library>();
        library.set_zoom(level);
        library.set_columns(columns_at(level) as i32);
        library.set_wall_measure(crate::WallMeasure {
            pad: crate::wall::WALL_PAD,
            gap: measure.gap,
            cell: measure.cell.max(0.),
            row: measure.row_height.max(0.),
            head: measure.head_height,
            named: measure.named,
            dense: measure.dense,
        });
        let top = library.get_wall_top();
        if level <= 0 {
            // The records with their songs beside them, where the page is wide enough
            // (Albums as each record and its songs).
            let grouped = library.get_grouped().then(|| Grouped {
                row: library.get_group_row(),
                least: library.get_group_least(),
                room: library.get_group_room(),
            });
            wall.lay(1, top, library.get_list_row(), 0., grouped);
        } else {
            wall.lay(measure.columns, top, measure.row_height, measure.head_height, None);
        }
        self.wall_moved();
    }

    /// The wall's height for its entries and the lines in sight drawn, as it is scrolled now.
    pub(super) fn wall_moved(&self) {
        let (Some(wall), Some(window)) = (self.wall(), self.window.upgrade()) else { return };
        let library = window.global::<Library>();
        let (_, height, below) = self.wall_size.get();
        library.set_wall_height(wall.laid.borrow().height(below));
        // Out of sight (another tab, a page open over it), its sharp covers let go of and none
        // made; asked for again when it is seen (held on every tab, 306 MB in glass at
        // twice the pixels).
        let seen = window.get_tab() == 0 && self.opened.borrow().is_none();
        if wall.out_of_sight.replace(!seen) != !seen {
            wall.let_go_of_sharp();
        }
        wall.show_lines(-library.get_wall_y(), height);
    }

    /// The entry at [x], [y] of the wall as it is scrolled now (entryAt).
    pub(super) fn entry_at(&self, x: f32, y: f32) -> usize {
        let (Some(wall), Some(window)) = (self.wall(), self.window.upgrade()) else { return 0 };
        let column = if wall.zoom.get() <= 0 { 0 } else { wall_cell_at(&self.measure(), x) };
        let entry = wall.laid.borrow().entry_at(-window.global::<Library>().get_wall_y(), y, column);
        entry
    }

    /// The view's entries at [level], the one at [x], [y] of the wall kept at that height
    /// (ZoomStack: entryAt in the level left, bring in the one come to), and the level kept as
    /// the phone keeps it.
    pub(super) fn zoom_to(&self, level: i32, x: f32, y: f32) {
        let entry = self.entry_at(x, y);
        self.zoom_keeping(level, entry, y);
    }

    /// The view's entries at [level], [entry]'s line brought to [y]; under the songs' shelves, the
    /// page left where it is while any of them is in sight, and never brought back up to them
    /// (ZoomPage's `aim`, wall::under_head).
    pub(super) fn zoom_keeping(&self, level: i32, entry: usize, y: f32) {
        let (Some(wall), Some(window)) = (self.wall(), self.window.upgrade()) else { return };
        let level = level.clamp(FIRST_LEVEL, LAST_LEVEL);
        if level == wall.zoom.get() {
            return;
        }
        let library = window.global::<Library>();
        let before = -library.get_wall_y();
        wall.zoom.set(level);
        if let Some(key) = zoom_setting(self.view.get()) {
            self.write(&key, &level.to_string());
        }
        self.measured();
        let (_, height, below) = self.wall_size.get();
        let laid = wall.laid.borrow().clone();
        let most = (laid.height(below) - height).max(0.);
        library.set_wall_y(-under_head(before, library.get_wall_head(), laid.bring(entry, y), most));
        self.wall_moved();
    }

    /// [steps] levels on, about the middle of the wall (the wheel).
    pub(super) fn zoom_by(&self, steps: i32) {
        let Some(wall) = self.wall() else { return };
        let (width, height, _) = self.wall_size.get();
        self.zoom_to(stepped(wall.zoom.get(), steps), width / 2., height / 2.);
    }

    /// Ctrl and the wheel turned [notches] (up positive, a touchpad's turns as parts of one): a
    /// level a notch, about the middle.
    pub(super) fn wheel_turned(&self, notches: f32) {
        let mut wheel = self.wheel.get();
        let steps = wheel.turn(notches);
        self.wheel.set(wheel);
        if steps != 0 {
            self.zoom_by(steps);
        }
    }

    /// The level of the view shown.
    pub(super) fn zoom(&self) -> i32 {
        self.wall().map_or(0, |wall| wall.zoom.get())
    }

    /// An entry of the wall pressed: a record, an artist or a folder opened to its page, whole
    /// as the library has it (a search narrows the wall, not the page opened from it: findAlbum).
    /// Whether the keyboard has the wall to go about (`cursor_step`): the Library open with
    /// nothing over its view, a wall or list to go along (not the rack, the folders' tree, the
    /// tapes' bookcase).
    fn keyed(&self, window: &AppWindow) -> bool {
        let library = window.global::<Library>();
        window.get_tab() == 0
            && !window.get_player_open()
            && self.opened.borrow().is_none()
            && self.wall().is_some()
            && !self.racked()
            && !(self.view.get() == View::Folders && library.get_tree())
            && !(self.view.get() == View::Tapes && library.get_bookcase())
    }

    /// The keyboard's place moved [across] entries and [down] rows on the wall or the list (the
    /// arrows; from the entry at the top of what is in sight where it had none, or was on
    /// another view), or to its first or last ([end]: Home, End), and the page moved the least
    /// for it to be in sight. Whether the keyboard had the wall for it.
    pub(super) fn cursor_moved(&self, across: i32, down: i32, end: Option<bool>) -> bool {
        let Some(window) = self.window.upgrade() else { return false };
        if !self.keyed(&window) {
            return false;
        }
        let Some(wall) = self.wall() else { return false };
        let count = wall.shown.borrow().len();
        if count == 0 {
            return false;
        }
        let library = window.global::<Library>();
        let laid = wall.laid.borrow().clone();
        let under = window.global::<crate::Bars>().get_room();
        let offset = -library.get_wall_y();
        let at = match (CURSOR.with(Cell::get), end) {
            (_, Some(last)) => if last { count - 1 } else { 0 },
            (Some((view, at)), None) if view == self.view.get() && at < count => {
                (at as i64 + across as i64 + down as i64 * laid.across() as i64).clamp(0, count as i64 - 1) as usize
            }
            _ => laid.entry_at(offset, under, 0).min(count - 1),
        };
        CURSOR.with(|cursor| cursor.set(Some((self.view.get(), at))));
        library.set_cursor(at as i32);
        let (_, seen, below) = self.wall_size.get();
        let top = laid.top_of_entry(at);
        let most = (laid.height(below) - seen).max(0.);
        // The first all the way up, with whatever stands over it (a heading, the shelves).
        let to = if at == 0 { 0. } else { crate::wall::in_sight(offset, seen, under, below, top, top + laid.row_height).min(most) };
        if (to - offset).abs() > 0.5 {
            library.set_wall_y(-to);
            self.wall_moved();
        }
        true
    }

    /// Enter on the keyboard's place: what a click there does, the song played, the record, the
    /// artist or the folder opened. Whether there was a place.
    pub(super) fn cursor_entered(&self) -> bool {
        let Some(window) = self.window.upgrade() else { return false };
        let Some((view, at)) = CURSOR.with(Cell::get) else { return false };
        if !self.keyed(&window) || view != self.view.get() || window.global::<Library>().get_cursor() < 0 {
            return false;
        }
        if view == View::Tracks {
            window.invoke_play(at as i32);
        } else {
            self.open_wall(at);
        }
        true
    }

    /// The keyboard's place let go of: another view, the library searched or sorted again.
    pub(super) fn cursor_gone(&self) {
        CURSOR.with(|cursor| cursor.set(None));
        if let Some(window) = self.window.upgrade() {
            window.global::<Library>().set_cursor(-1);
        }
    }

    /// The songs of the record at [at] of Albums, as its block lists them.
    pub(super) fn record_songs(&self, at: usize) -> Vec<Track> {
        let Some(wall) = self.wall_of(View::Albums) else { return Vec::new() };
        let shown = wall.shown.borrow();
        match &*shown {
            Shown::Albums(albums) => albums.get(at).map(|album| album.tracks.clone()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The record at [at] of the wall, where the wall is of records.
    pub(crate) fn album_at(&self, at: usize) -> Option<Album> {
        let wall = self.wall()?;
        let Shown::Albums(albums) = &*wall.shown.borrow() else { return None };
        let shown = albums.get(at)?.clone();
        Some(self.albums().iter().find(|a| a.key == shown.key).cloned().unwrap_or(shown))
    }

    pub(super) fn open_wall(&self, at: usize) {
        let Some(wall) = self.wall() else { return };
        let open = match &*wall.shown.borrow() {
            Shown::Albums(albums) => {
                let Some(shown) = albums.get(at).cloned() else { return };
                Open::Album(self.albums().iter().find(|a| a.key == shown.key).cloned().unwrap_or(shown))
            }
            Shown::Artists(artists) => match artists.get(at) {
                Some(artist) => Open::Artist((**artist).clone()),
                None => return,
            },
            Shown::Folders(folders) => match folders.get(at) {
                Some(folder) => Open::Folder((**folder).clone()),
                None => return,
            },
            Shown::Tracks(..) | Shown::Songs(_) | Shown::Nothing => return,
        };
        self.open(open);
    }
}

/// The headings the songs stand under on their wall, by the order they are in (LibraryScreen's
/// sectionOf): the month each came, or was last played, else the letter its title is filed under.
fn song_sections(tracks: &[Track], order: crate::order::SortOrder) -> Vec<String> {
    use crate::order::{SortOrder, letter_label, month_label};
    let months = || {
        let format = crate::words::format::now_format();
        (0..12).map(|month| format.month_short(month).to_string()).collect::<Vec<_>>()
    };
    match order {
        SortOrder::Name => tracks.iter().map(|track| letter_label(&track.title)).collect(),
        SortOrder::Added => {
            let months = months();
            tracks.iter().map(|track| month_label(Some(track.added_at), &months)).collect()
        }
        SortOrder::Played => {
            let months = months();
            let played = crate::songs::last_played();
            tracks.iter().map(|track| month_label(played.get(&track.id).copied(), &months)).collect()
        }
    }
}
