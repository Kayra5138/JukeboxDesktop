//! The small covers of songs as the window's rows draw them (`Covers`), and what the logic asks
//! of the library the window shows: read again, its covers made again. The rows themselves are
//! the window's (crates/app, songs.rs).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use crate::covers;
use crate::hook::Hook;
use crate::library::Track;

/// How many covers are kept read at once: a few screens of rows, up and down.
pub const COVERS_KEPT: usize = 400;

/// The library's small covers read ahead, off the window's thread, by their file (`read_ahead`):
/// a row shown takes its picture from here rather than reading the file then, which held the
/// window a millisecond a cover, a hundred of them as a view was first opened (no
/// stutter anywhere). About fifty kilobytes a cover.
static AHEAD: std::sync::LazyLock<std::sync::RwLock<HashMap<PathBuf, SharedPixelBuffer<Rgb8Pixel>>>> =
    std::sync::LazyLock::new(Default::default);

/// Reads the small covers of [tracks] ahead, on the calling thread (one that is not the
/// window's), keeping those read before; those no longer any song's are let go.
pub fn read_ahead(cache: &std::path::Path, tracks: &[Track]) {
    let paths: std::collections::HashSet<PathBuf> = tracks.iter().filter_map(|track| covers::small_for(cache, track)).collect();
    let wanted: Vec<PathBuf> = {
        let ahead = AHEAD.read().unwrap_or_else(|p| p.into_inner());
        paths.iter().filter(|path| !ahead.contains_key(*path)).cloned().collect()
    };
    let mut read: Vec<(PathBuf, SharedPixelBuffer<Rgb8Pixel>)> = Vec::with_capacity(wanted.len());
    for path in wanted {
        let Ok(picture) = image::open(&path).map(|p| p.to_rgb8()) else { continue };
        read.push((path, SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height())));
    }
    let mut ahead = AHEAD.write().unwrap_or_else(|p| p.into_inner());
    ahead.retain(|path, _| paths.contains(path));
    ahead.extend(read);
}

/// The small covers of songs as rows draw them, read when a row is shown and kept while it is
/// likely to be shown again; shared by every list that draws songs (the library's, a page's,
/// the wall of records).
pub struct Covers {
    /// The folder the small covers are made in.
    pub cache: PathBuf,
    /// The covers read, by the file each was read from: a cover's file is named by what it was
    /// made from (covers::made_name), so a file read once is that picture for as long as it is
    /// there, and covers made again keep those that did not change rather than every row's cover
    /// being read again on the window's thread (the first seconds stuttered on it).
    kept: RefCell<HashMap<PathBuf, Image>>,
    /// Covers made smaller for the close walls, by their file and size (of_any_at).
    kept_small: RefCell<HashMap<(PathBuf, u32), Image>>,
}

impl Covers {
    pub fn new(cache: PathBuf) -> Covers {
        Covers { cache, kept: RefCell::new(HashMap::new()), kept_small: RefCell::new(HashMap::new()) }
    }

    /// [track]'s small cover, or nothing until it is made.
    pub fn of(&self, track: &Track) -> Image {
        // A song out of the library (Discover's, one listened to) has no small cover made: its
        // sleeve, made small here.
        let (path, made_small) = match covers::small_for(&self.cache, track) {
            Some(path) => (path, false),
            None => match crate::youtube::discover_files::sleeve_of_played(&track.id) {
                Some(path) => (path, true),
                None => return Image::default(),
            },
        };
        if let Some(cover) = self.kept.borrow().get(&path) {
            return cover.clone();
        }
        let ready = AHEAD.read().unwrap_or_else(|p| p.into_inner()).get(&path).cloned();
        if let Some(pixels) = ready {
            let cover = Image::from_rgb8(pixels);
            self.keep(path, cover.clone());
            return cover;
        }
        let picture = image::open(&path).ok().map(|p| {
            if made_small { image::imageops::thumbnail(&p.to_rgb8(), covers::SMALL, covers::SMALL) } else { p.to_rgb8() }
        });
        let Some(picture) = picture else { return Image::default() };
        let pixels = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
        let cover = Image::from_rgb8(pixels);
        self.keep(path, cover.clone());
        cover
    }

    fn keep(&self, path: PathBuf, cover: Image) {
        let mut kept = self.kept.borrow_mut();
        if kept.len() >= COVERS_KEPT {
            kept.clear();
        }
        kept.insert(path, cover);
    }

    /// The cover that stands for several songs, a record's (useAlbumArtwork): the cover the app
    /// holds that most of them wear, else the first of them with a picture of its own, else the
    /// first one's sleeve.
    pub fn of_any(&self, tracks: &[Track]) -> Image {
        self.standing_for(tracks).map_or_else(Image::default, |track| self.of(track))
    }

    /// The songs an artist's cover is found among: the first of their records with a picture of
    /// its own, else their first record (Artist::sleeve), whose paper sleeve they then wear
    /// (artists whose songs had pictures wore a sleeve, their first record having none).
    pub fn sleeve_of<'a>(&self, artist: &'a crate::artists::Artist) -> &'a [Track] {
        let own = |track: &Track| covers::small_for(&self.cache, track).is_some_and(|path| !covers::is_sleeve(&path));
        artist.albums.iter().find(|album| album.tracks.iter().any(own)).map_or_else(|| artist.sleeve(), |album| &album.tracks[..])
    }

    /// The song whose cover stands for [tracks] (of_any's).
    pub fn standing_for<'a>(&self, tracks: &'a [Track]) -> Option<&'a Track> {
        let own = covers::worn_most(tracks).or_else(|| tracks.iter().find(|track| covers::small_path(&self.cache, track).is_file()));
        own.or(tracks.first())
    }

    /// [of_any], made [side] pixels across where that is less than the small cover: the walls of
    /// thirteen and twenty-one covers to a line, hundreds of covers in sight, each kept at the
    /// size it is drawn (the phone's CoverRow draws each at its cell) rather than four times it
    /// (345 MB with the small covers on a wall of twenty-one scrolled through).
    pub fn of_any_at(&self, tracks: &[Track], side: u32) -> Image {
        if side >= covers::SMALL {
            return self.of_any(tracks);
        }
        let own = covers::worn_most(tracks).or_else(|| tracks.iter().find(|track| covers::small_path(&self.cache, track).is_file()));
        let Some(track) = own.or(tracks.first()) else { return Image::default() };
        let Some(path) = covers::small_for(&self.cache, track) else { return Image::default() };
        let key = (path.clone(), side);
        if let Some(cover) = self.kept_small.borrow().get(&key) {
            return cover.clone();
        }
        let ready = AHEAD.read().unwrap_or_else(|p| p.into_inner()).get(&path).cloned();
        let read = match ready {
            Some(pixels) => image::RgbImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec()),
            None => image::open(&path).map(|p| p.to_rgb8()).ok(),
        };
        let Some(picture) = read.map(|p| image::imageops::thumbnail(&p, side, side)) else { return Image::default() };
        let pixels = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
        let cover = Image::from_rgb8(pixels);
        let mut kept = self.kept_small.borrow_mut();
        if kept.len() >= COVERS_KEPT {
            kept.clear();
        }
        kept.insert(key, cover.clone());
        cover
    }

    /// Covers made since they were read: those whose file changed are read from their new one as
    /// they are shown, by its name; those that did not are kept as read. Nothing to let go of.
    pub fn forget(&self) {}
}


/// What has been read again and how many songs it found, or what went wrong.
pub type Read = Box<dyn FnOnce(Result<usize, String>) + Send>;

/// The window's `songs::read_again`: the music folder read again into the rows.
pub static READ_AGAIN: Hook<fn(Read)> = Hook::new();
/// The window's `songs::covers_changed`: the covers of the songs shown made again.
pub static COVERS_CHANGED: Hook<fn()> = Hook::new();

/// Reads the music folder again into the window's rows; [done] is told on the window's thread
/// once they are in (the window's `songs::read_again`).
pub fn read_again(done: impl FnOnce(Result<usize, String>) + Send + 'static) {
    if let Some(read_again) = READ_AGAIN.get() {
        read_again(Box::new(done));
    }
}

/// What the app holds for songs' covers has changed: their covers made again (the window's
/// `songs::covers_changed`).
pub fn covers_changed() {
    if let Some(covers_changed) = COVERS_CHANGED.get() {
        covers_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An artist wears the cover of the first of their records with a picture of its own, not the
    /// sleeve of their first record where that has none.
    #[test]
    fn an_artist_wears_a_record_with_a_picture() {
        let cache = tempfile::tempdir().unwrap();
        let song = |id: &str, album: &str| Track {
            id: id.into(),
            title: format!("Song {id}"),
            artist: Some("Somebody".into()),
            album: Some(album.into()),
            path: std::path::PathBuf::from(format!("/music/{id}.mp3")),
            ..Track::default()
        };
        let tracks = vec![song("a", "First Record"), song("b", "Second Record")];
        let artist = crate::artists::artists_of(&tracks, &Default::default(), "Unknown").remove(0);
        assert_eq!(artist.albums.len(), 2);
        let (first, other) = (&artist.albums[0].tracks[0], &artist.albums[1].tracks[0]);
        // The first record only a sleeve, the other a picture of its own.
        for path in [covers::sleeve_path(cache.path(), first), covers::small_path(cache.path(), other)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"a picture").unwrap();
        }
        let covers = Covers::new(cache.path().to_path_buf());
        assert_eq!(covers.sleeve_of(&artist)[0].id, other.id);
        // With no picture anywhere, their first record, which wears its sleeve.
        std::fs::remove_file(covers::small_path(cache.path(), other)).unwrap();
        assert_eq!(covers.sleeve_of(&artist)[0].id, first.id);
    }
}
