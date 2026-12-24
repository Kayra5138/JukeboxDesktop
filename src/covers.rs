//! Each song's cover, small enough for a row, kept in the cache folder, from what the phone
//! shows for it, in the phone's order (media/artwork.ts useTrackArtwork): a cover the app holds
//! a copy of (a lookup's or an edit's, a backup's among them, or the one its record gave it:
//! `held`) first, then the picture in the file (MediaStoreLibrary.embeddedArtwork), else the
//! picture of the record's folder (folder.jpg and its kind: the desktop's own),
//! else a paper sleeve standing in for a cover there is none of (the phone's
//! StandIn.kt, drawn here the same). A cover the app knows only by its address is fetched once
//! and kept (`artwork`); a record's cover is handed to its bare songs (`spread`); a song the
//! phone downloaded wears the picture its download kept there (`downloaded`). Made in the
//! background after a scan; a row reads its own when it is shown.

pub mod artwork;
pub mod downloaded;
pub mod held;
pub mod maker;
pub mod picked;
pub mod spread;
#[cfg(test)]
mod phone_tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use image::imageops::FilterType;
use lofty::picture::PictureType;
use lofty::prelude::*;
use rayon::prelude::*;
use rusqlite::Connection;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, RadialGradient, Rect,
    SpreadMode, Stroke, Transform,
};

use crate::library::Track;

/// How many pixels across a row's cover is kept at: a row's cover (46) on a screen drawn at up to
/// two and a half times the app's measures.
pub const SMALL: u32 = 128;

/// How many pixels across the cover of the song playing is kept at: the player's (up to 320
/// points on the phone) on a screen drawn at up to twice the app's measures, as the phone's
/// sleeves are drawn (StandIn.SIZE).
pub const LARGE: u32 = 600;

/// The pictures a record's folder is known by, in the order they are looked for.
const FOLDER_PICTURES: &[&str] = &["cover", "folder", "front", "album"];

/// The covers the app holds a copy of, by song, as the shared database last said (`hold`): read
/// once for the whole library, as the phone reads its catalogue (readAllArtwork), and again when
/// one changes, rather than once for every row drawn.
static HELD: LazyLock<RwLock<Arc<HashMap<String, PathBuf>>>> = LazyLock::new(RwLock::default);

/// One making of covers at a time: a second, asked for while one runs, would clear away what the
/// first is writing.
static MAKING: Mutex<()> = Mutex::new(());

/// Reads again which covers the app holds a copy of (`held::read_all`, only those whose picture
/// is here), for every row and cover drawn from now on.
pub fn hold(db: &Connection) {
    let held = held::read_all(db).unwrap_or_default();
    let mut stored: HashMap<String, PathBuf> =
        held.iter().filter_map(|(id, address)| held::stored_path(address).map(|path| (id.clone(), path))).collect();
    // After what the app holds and before the file's own picture, the sleeve a download kept
    // for the song it became (getEmbeddedArtworkAsync: DownloadStore.artwork, then the file's).
    for (id, path) in crate::youtube::store::artworks() {
        stored.entry(id).or_insert(path);
    }
    // And the one the phone's download kept for a song downloaded there, found again from the
    // file (`downloaded`).
    for (id, path) in downloaded::now().iter() {
        stored.entry(id.clone()).or_insert_with(|| path.clone());
    }
    *HELD.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(stored);
}

/// The covers the app holds a copy of, by song, as last read.
pub fn held_now() -> Arc<HashMap<String, PathBuf>> {
    HELD.read().unwrap_or_else(|p| p.into_inner()).clone()
}

/// What a song's cover made from a held picture is named by: the picture's own place, so that
/// another picture held for the song is made again, under another name.
fn stamp(held: &Path) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, held.as_os_str().as_encoded_bytes());
    digest.as_ref()[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A song's cover's name in a cache folder: by the held picture it was made from, else by when
/// the song's file last changed, so that a file whose picture changed has it read again.
fn made_name(track: &Track, held: Option<&Path>) -> String {
    let id = track.id.replace(':', "-");
    match held {
        Some(held) => format!("{id}-c{}.jpg", stamp(held)),
        None => format!("{id}-{}.jpg", track.modified),
    }
}

/// Where a song's small cover is kept.
pub fn small_path(cache: &Path, track: &Track) -> PathBuf {
    small_path_with(cache, track, held_now().get(&track.id).map(PathBuf::as_path))
}

fn small_path_with(cache: &Path, track: &Track, held: Option<&Path>) -> PathBuf {
    cache.join("covers").join(made_name(track, held))
}

/// Where the paper sleeve for a song with no cover is kept: by its record (StandIn.nameOf).
pub fn sleeve_path(cache: &Path, track: &Track) -> PathBuf {
    cache.join("sleeves").join(SLEEVE_DRAWING.to_string()).join(format!("{}.jpg", name_of(&identity_of(track))))
}

/// The small cover a row draws: its own where it has one, else its sleeve; None until made.
pub fn small_for(cache: &Path, track: &Track) -> Option<PathBuf> {
    let own = small_path(cache, track);
    if own.is_file() {
        return Some(own);
    }
    let sleeve = sleeve_path(cache, track);
    sleeve.is_file().then_some(sleeve)
}

/// Of songs standing for one record, the one wearing the cover the app holds that most of them
/// wear, the first met between equals (storedSleeve): None where none wears one.
pub fn worn_most(tracks: &[Track]) -> Option<&Track> {
    let held = held_now();
    let mut counts: HashMap<&Path, usize> = HashMap::new();
    let mut best: Option<&Path> = None;
    for track in tracks {
        let Some(path) = held.get(&track.id) else { continue };
        let count = counts.entry(path).or_default();
        *count += 1;
        let count = *count;
        if best.is_none_or(|best| count > counts[best]) {
            best = Some(path);
        }
    }
    let best = best?;
    tracks.iter().find(|track| held.get(&track.id).map(PathBuf::as_path) == Some(best))
}

/// A picture kept on disk as the window draws it, made [side] across where it is given (a
/// list's chosen picture, kept at whatever size it came) and as it is otherwise (a cover this
/// file made). None where it cannot be read.
pub fn picture(path: &Path, side: Option<u32>) -> Option<slint::Image> {
    let read = image::open(path).ok()?;
    let picture = match side {
        Some(side) => read.resize_to_fill(side, side, FilterType::Lanczos3).to_rgb8(),
        None => read.to_rgb8(),
    };
    let pixels = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height());
    Some(slint::Image::from_rgb8(pixels))
}

/// A cover as the desktop's media controls take it. MPRIS on Linux wants a file:// URI, its path
/// percent-encoded; souvlaki on Windows and macOS cuts the "file://" off and opens the rest as a
/// path of that system's own (`C:\Users\…`), so there the path follows as it is.
pub fn url_of(path: &Path) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        return format!("file://{}", path.display());
    }
    let mut url = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// Whether a cover [large] gave is a paper sleeve standing in for none (the phone's isStandIn).
pub fn is_sleeve(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str() == "sleeves")
}

/// The large cover of [track], made if it is not yet (on the thread that asks): its own, else its
/// paper sleeve. None where neither can be written.
pub fn large(cache: &Path, root: &Path, track: &Track) -> Option<PathBuf> {
    let held = held_now().get(&track.id).cloned();
    let own = cache.join("covers-large").join(made_name(track, held.as_deref()));
    let sleeve = cache.join("sleeves").join(SLEEVE_DRAWING.to_string()).join(format!("{}-{LARGE}.jpg", name_of(&identity_of(track))));
    if own.is_file() {
        return Some(own);
    }
    // Its sleeve only where the song is known to have nothing else: the sleeve is its record's,
    // and may have been made for another of its songs.
    if small_path_with(cache, track, held.as_deref()).with_extension(BARE).is_file() && sleeve.is_file() {
        return Some(sleeve);
    }
    let _ = std::fs::create_dir_all(own.parent()?);
    let _ = std::fs::create_dir_all(sleeve.parent()?);
    match own_picture(track, root, held.as_deref()) {
        Some(picture) => write_at(&picture, &own, LARGE).then_some(own),
        None => write_at(&sleeve_drawing(track, LARGE), &sleeve, LARGE).then_some(sleeve),
    }
}

/// [track]'s cover square, for a picture drawn [side] pixels across (on the thread that asks):
/// the large cover where that has as many, else the picture it is made from, cut square at its
/// own size (more than it has would show nothing more), else its paper sleeve drawn at [side].
/// The large cover is kept at a size for the player; the rack's sleeve in front is drawn larger,
/// and made from it was drawn soft.
pub fn at_least(cache: &Path, root: &Path, track: &Track, side: u32) -> Option<image::DynamicImage> {
    let large = large(cache, root, track)?;
    if side <= LARGE {
        return image::open(&large).ok();
    }
    if is_sleeve(&large) {
        return Some(sleeve_drawing(track, side));
    }
    let held = held_now().get(&track.id).cloned();
    let Some(picture) = own_picture(track, root, held.as_deref()) else { return image::open(&large).ok() };
    let (width, height) = (picture.width(), picture.height());
    let square = width.min(height);
    Some(picture.crop_imm((width - square) / 2, (height - square) / 2, square, square))
}

/// [track]'s cover as the window draws it [side] pixels across (on the thread that asks; the
/// walls and the larger lists, `Sharp` in the window): from [at_least], so never from fewer
/// pixels than it covers where the cover has them.
pub fn square_at(cache: &Path, root: &Path, track: &Track, side: u32) -> Option<image::RgbImage> {
    at_least(cache, root, track, side).map(|picture| squared(&picture, side))
}

/// [picture] cut square and made [side] across; kept at its own size where it has fewer, which
/// more would show nothing more of.
pub fn squared(picture: &image::DynamicImage, side: u32) -> image::RgbImage {
    let side = side.min(picture.width().min(picture.height())).max(1);
    if picture.width() == side && picture.height() == side {
        return picture.to_rgb8();
    }
    picture.resize_to_fill(side, side, FilterType::Lanczos3).to_rgb8()
}

/// Makes the small covers and sleeves the library does not have yet, side by side, from the
/// covers the app holds as last read (`hold`); [root] is the music folder, whose own pictures
/// are no record's. Says how many it made.
pub fn make(cache: &Path, root: &Path, tracks: &[Track]) -> usize {
    make_with(cache, root, tracks, &held_now())
}

/// [make] with the covers [held] for the songs. A cover made from something the song no longer
/// shows (a picture held for it since, or taken off it) is cleared away, the large ones too.
pub fn make_with(cache: &Path, root: &Path, tracks: &[Track], held: &HashMap<String, PathBuf>) -> usize {
    // No music folder known (the database not opened) is no other music folder: nothing is made,
    // and nothing cleared away (an empty one, taken for another, had every cover cleared
    // and made again at each of the sync's rounds, some of them wrongly).
    if !root.is_absolute() {
        return 0;
    }
    let _making = MAKING.lock().unwrap_or_else(|p| p.into_inner());
    // Made for another music folder, whose own pictures were no record's where this one's may be
    // (made with ~/Music as the root, ~/Music/Jukebox's Folder.jpg was every untagged
    // song's cover): made again.
    let made_for = cache.join("covers").join("root");
    if std::fs::read_to_string(&made_for).ok().as_deref() != Some(&*root.to_string_lossy()) {
        let _ = std::fs::remove_dir_all(cache.join("covers"));
    }
    let _ = std::fs::create_dir_all(cache.join("covers"));
    let _ = std::fs::write(&made_for, root.to_string_lossy().as_bytes());
    let _ = std::fs::create_dir_all(cache.join("sleeves").join(SLEEVE_DRAWING.to_string()));
    let names: HashSet<String> = tracks
        .iter()
        .flat_map(|track| {
            let name = made_name(track, held.get(&track.id).map(PathBuf::as_path));
            [bare_name(&name), name]
        })
        .collect();
    for folder in ["covers", "covers-large"] {
        clear_away(&cache.join(folder), &names);
    }
    // On the few decoding threads: a picture each, decoded whole, is the most this ever holds;
    // and what the pictures took given back once they are all let go.
    let made = crate::memory::decoding(|| tracks
        .par_iter()
        .filter(|track| {
            let own = small_path_with(cache, track, held.get(&track.id).map(PathBuf::as_path));
            !own.is_file() && !own.with_extension(BARE).is_file()
        })
        .map(|track| {
            let own = small_path_with(cache, track, held.get(&track.id).map(PathBuf::as_path));
            let made = match own_picture(track, root, held.get(&track.id).map(PathBuf::as_path)) {
                Some(picture) => write(&picture, &own),
                None => {
                    // Its record's sleeve, which another of its songs may have had made already;
                    // and a note that this song has nothing else, so that its file is not opened
                    // again until it changes. Known by the sleeve alone, a song of a record with
                    // a sleeve was never asked whether its own file had a picture.
                    let sleeve = sleeve_path(cache, track);
                    let drawn = sleeve.is_file() || write(&sleeve_drawing(track, SMALL), &sleeve);
                    drawn && std::fs::write(own.with_extension(BARE), b"").is_ok()
                }
            };
            usize::from(made)
        })
        .sum());
    crate::memory::give_back();
    made
}

/// What the note that a song has no picture of its own ends in, beside where its cover would be.
const BARE: &str = "bare";

fn bare_name(name: &str) -> String {
    format!("{}.{BARE}", name.trim_end_matches(".jpg"))
}

/// Takes out of [folder] the covers named by nothing in [names]: those of songs gone, and those
/// made from what a song no longer shows.
fn clear_away(folder: &Path, names: &HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let made_here = name.ends_with(".jpg") || name.ends_with(".part") || name.ends_with(&format!(".{BARE}"));
        if made_here && !names.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The cover of [track] at the size it has, for a picture drawn larger than the player's (a
/// recap card, written out 1080 across): the one the app holds, else the file's own, else its
/// record's folder's; none where it has none (its sleeve is then `large`).
pub fn original(track: &Track, root: &Path) -> Option<Vec<u8>> {
    let held = held_now().get(&track.id).cloned();
    held.and_then(|path| std::fs::read(path).ok().filter(|bytes| image::load_from_memory(bytes).is_ok()))
        .or_else(|| embedded(&track.path))
        .or_else(|| folder_picture(&track.path, root))
}

/// The picture [track] shows of its own once the app holds none for it (getEmbeddedArtworkAsync:
/// what the details show where a cover is taken off): the sleeve its download kept, else the
/// file's own picture, else its record's folder's under [root]; None where it has none.
pub fn beneath(track: &Track, root: &Path) -> Option<image::DynamicImage> {
    let read = |bytes: Vec<u8>| image::load_from_memory(&bytes).ok();
    let downloaded = crate::youtube::store::artworks().remove(&track.id).or_else(|| downloaded::now().get(&track.id).cloned());
    downloaded.and_then(|path| std::fs::read(path).ok()).and_then(read)
        .or_else(|| embedded(&track.path).and_then(read))
        .or_else(|| folder_picture(&track.path, root).and_then(read))
}

/// Whether [track]'s file carries a picture of its own: the one thing that keeps a song from
/// taking its record's cover, or a found one (spread.ts, the run's hasOwnPicture).
pub fn has_picture(track: &Track) -> bool {
    embedded(&track.path).is_some()
}

/// Whether [track] shows a picture of its own here without the app holding one: its file's, or
/// its record's folder's under [root]. A run of lookups leaves such a song alone, for the reason
/// the phone leaves one with a picture in its file alone: a found cover would be shown in place
/// of the one it came with (src/lookup).
pub fn shows_own_picture(track: &Track, root: &Path) -> bool {
    has_picture(track) || folder_picture(&track.path, root).is_some()
}

/// The picture a song shows, in the phone's order: the one the app holds for it, the file's
/// own, its record's folder's; the next where one cannot be read.
fn own_picture(track: &Track, root: &Path, held: Option<&Path>) -> Option<image::DynamicImage> {
    let read = |bytes: Vec<u8>| image::load_from_memory(&bytes).ok();
    held.and_then(|path| std::fs::read(path).ok()).and_then(read)
        .or_else(|| embedded(&track.path).and_then(read))
        .or_else(|| folder_picture(&track.path, root).and_then(read))
}

/// The paper sleeve of a song known only by its name and its artist, as its history has it
/// (standInForSong): the sleeve a track of that name with no record would have, [size] across.
pub fn sleeve_of_song(title: &str, artist: Option<&str>, size: u32) -> image::DynamicImage {
    let track = Track {
        genre: None,
        id: String::new(),
        path: PathBuf::new(),
        filename: String::new(),
        folder: String::new(),
        title: title.to_string(),
        artist: artist.map(str::to_string),
        album: None,
        album_artist: None,
        track: None,
        duration_sec: 0.0,
        size: 0,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    };
    sleeve_drawing(&track, size)
}

/// The picture in the file: its front cover, else the first it has.
fn embedded(path: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(path).ok()?;
    let pictures: Vec<_> = file.tags().iter().flat_map(|tag| tag.pictures()).collect();
    let front = pictures.iter().find(|p| p.pic_type() == PictureType::CoverFront).or(pictures.first())?;
    Some(front.data().to_vec())
}

/// The picture of the folder a record is in, by the names such pictures go by; none in the music
/// folder itself, whose songs are no one record (the phone's library is one folder of them, with
/// a Folder.jpg some player once left there).
fn folder_picture(path: &Path, root: &Path) -> Option<Vec<u8>> {
    let folder = path.parent()?;
    if folder == root {
        return None;
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    FOLDER_PICTURES.iter().find_map(|name| {
        entries.iter().find(|entry| {
            let stem = entry.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let ext = entry.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            stem.eq_ignore_ascii_case(name) && matches!(ext.as_str(), "jpg" | "jpeg" | "png")
        })
    })
    .and_then(|found| std::fs::read(found).ok())
}

/// [picture] made SMALL across (its shape kept, filling the square as a cover does), written
/// aside and renamed, so that a half-written file is never found and trusted.
fn write(picture: &image::DynamicImage, to: &Path) -> bool {
    write_at(picture, to, SMALL)
}

/// [picture] made [side] across, filling the square; written aside and renamed.
fn write_at(picture: &image::DynamicImage, to: &Path, side: u32) -> bool {
    let small = picture.resize_to_fill(side, side, FilterType::Lanczos3).to_rgb8();
    let aside = to.with_extension("part");
    small.save_with_format(&aside, image::ImageFormat::Jpeg).is_ok() && std::fs::rename(&aside, to).is_ok()
}

/// The sleeves are kept by the drawing they were made with: drawn otherwise, drawn again.
const SLEEVE_DRAWING: u32 = 3;

/// The colours a sleeve's label can be: the artists' map's (StandIn.LABELS).
const LABELS: [u32; 12] = [
    0xE57373, 0x64B5F6, 0x81C784, 0xFFB74D, 0xBA68C8, 0x4DD0E1, 0xF06292, 0xAED581, 0xFFD54F, 0x7986CB,
    0x4DB6AC, 0xFF8A65,
];

/// Which record a sleeve is for (StandIn.identityOf): its name and whose it is, or failing a
/// name the song's; and its genre, unknown here until the song's details are kept.
fn identity_of(track: &Track) -> String {
    let plain = |text: Option<&str>| text.unwrap_or("").trim().to_lowercase();
    let record = plain(track.album.as_deref());
    let who = if !record.is_empty() {
        let whose = plain(track.album_artist.as_deref());
        let whose = if whose.is_empty() { plain(track.artist.as_deref()) } else { whose };
        format!("a\u{0}{record}\u{0}{whose}")
    } else {
        format!("t\u{0}{}\u{0}{}", plain(Some(&track.title)), plain(track.artist.as_deref()))
    };
    format!("{who}\u{0}")
}

/// The file name for [identity]: two hashes of it side by side, as StandIn.nameOf works them out
/// over its UTF-16 code units, in base 36.
fn name_of(identity: &str) -> String {
    let units: Vec<u16> = identity.encode_utf16().collect();
    let mut a: i32 = 0x811c9dc5u32 as i32;
    let mut b: i32 = 0x01000193 ^ units.len() as i32;
    for unit in units {
        let code = i32::from(unit);
        a = (a ^ code).wrapping_mul(0x01000193);
        b = ((b ^ code).wrapping_mul(0x5bd1e995)) ^ ((b as u32) >> 13) as i32;
    }
    format!("{}{}", base36(a as u32), base36(b as u32))
}

fn base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut digits = Vec::new();
    while n > 0 {
        digits.push(char::from_digit(n % 36, 36).unwrap());
        n /= 36;
    }
    digits.iter().rev().collect()
}

/// The label's colour (StandIn.labelColour): the genre's, failing one the record's own, chosen by
/// Java's hash of the text as the phone chooses it.
fn label_colour(identity: &str) -> u32 {
    let hash = identity.encode_utf16().fold(0i32, |h, unit| h.wrapping_mul(31).wrapping_add(i32::from(unit)));
    LABELS[hash.rem_euclid(LABELS.len() as i32) as usize]
}

fn colour(rgb: u32, alpha: u8) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, alpha)
}

/// A paper sleeve [size] across (StandIn.draw): the record showing through the hole in the middle,
/// its grooves catching a little light, its label in its colour, the paper over it darker
/// towards its foot, folded over at the top with a seam down one side. Without the label's
/// print, which no row is large enough to read.
fn sleeve_drawing(track: &Track, size: u32) -> image::DynamicImage {
    let identity = identity_of(track);
    let mut canvas = Pixmap::new(size, size).expect("a sleeve's size");
    let s = size as f32;
    let middle = s / 2.;
    let fill = |canvas: &mut Pixmap, path: &tiny_skia::Path, paint: &Paint, rule: FillRule| {
        canvas.fill_path(path, paint, rule, Transform::identity(), None);
    };
    let circle = |r: f32| PathBuilder::from_circle(middle, middle, r).expect("a circle");
    let mut paint = Paint { anti_alias: true, ..Paint::default() };

    // The record, through the hole.
    let hole = s * 0.29;
    paint.shader = RadialGradient::new(
        Point::from_xy(middle, middle),
        0.,
        Point::from_xy(middle, middle),
        hole,
        vec![GradientStop::new(0., colour(0x2A2A2C, 255)), GradientStop::new(1., colour(0x141415, 255))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("the record's shading");
    fill(&mut canvas, &circle(hole), &paint, FillRule::Winding);
    paint.set_color(Color::from_rgba8(255, 255, 255, 40));
    let grooves = Stroke { width: s * 0.0025, ..Stroke::default() };
    let mut groove = s * 0.205;
    while groove < hole {
        canvas.stroke_path(&circle(groove), &paint, &grooves, Transform::identity(), None);
        groove += s * 0.013;
    }
    // The label, and its ring.
    let label = s * 0.175;
    paint.set_color(colour(label_colour(&identity), 255));
    fill(&mut canvas, &circle(label), &paint, FillRule::Winding);
    paint.set_color(Color::from_rgba8(0, 0, 0, 46));
    canvas.stroke_path(&circle(label * 0.84), &paint, &Stroke { width: s * 0.003, ..Stroke::default() }, Transform::identity(), None);

    // The sleeve over it all, a hole cut in the middle.
    let mut sleeve = PathBuilder::new();
    sleeve.push_rect(Rect::from_ltrb(0., 0., s, s).expect("the sleeve"));
    sleeve.push_circle(middle, middle, hole);
    paint.shader = LinearGradient::new(
        Point::from_xy(0., 0.),
        Point::from_xy(0., s),
        vec![GradientStop::new(0., colour(0xEDE7DA, 255)), GradientStop::new(1., colour(0xDCD3C1, 255))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .expect("the paper's shading");
    fill(&mut canvas, &sleeve.finish().expect("the sleeve"), &paint, FillRule::EvenOdd);
    // The cut's edge in the paper's shadow, the fold at the top and the seam.
    paint.set_color(Color::from_rgba8(0, 0, 0, 0x33));
    canvas.stroke_path(&circle(hole + s * 0.002), &paint, &Stroke { width: s * 0.006, ..Stroke::default() }, Transform::identity(), None);
    paint.set_color(Color::from_rgba8(0, 0, 0, 0x14));
    let mut fold = PathBuilder::new();
    fold.move_to(0., s * 0.035);
    fold.line_to(s, s * 0.035);
    fold.move_to(s * 0.03, s * 0.035);
    fold.line_to(s * 0.03, s);
    canvas.stroke_path(&fold.finish().expect("the fold"), &paint, &Stroke { width: s * 0.004, ..Stroke::default() }, Transform::identity(), None);
    // The spindle's hole.
    paint.set_color(colour(0x141415, 255));
    fill(&mut canvas, &circle(s * 0.012), &paint, FillRule::Winding);

    let pixels = image::RgbaImage::from_raw(size, size, canvas.take_demultiplied()).expect("the sleeve's pixels");
    image::DynamicImage::ImageRgba8(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asked with no music folder (the database not opened), the covers made are left as they
    /// are, none cleared away and none made (an empty folder cleared them all).
    #[test]
    fn no_music_folder_clears_nothing_away() {
        let cache = tempfile::tempdir().unwrap();
        let covers = cache.path().join("covers");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::write(covers.join("root"), "/home/someone/Music/Jukebox").unwrap();
        std::fs::write(covers.join("desktop-1-c0123456789abcdef.jpg"), b"a cover").unwrap();
        let track = Track { id: "desktop:1".into(), ..Track::default() };
        assert_eq!(make_with(cache.path(), Path::new(""), &[track], &HashMap::new()), 0);
        assert!(covers.join("desktop-1-c0123456789abcdef.jpg").is_file(), "the cover kept");
        assert_eq!(std::fs::read_to_string(covers.join("root")).unwrap(), "/home/someone/Music/Jukebox");
    }

    /// Names as the phone's StandIn.nameOf and its app's thumbName (src/lib/media/thumbs.ts) work
    /// them out: the values are that function's, run in Node, over Turkish and over text outside
    /// the first plane, which JavaScript counts in two units.
    #[test]
    fn names_a_sleeve_as_the_phone_does() {
        assert_eq!(name_of("a\u{0}abbey road\u{0}the beatles\u{0}"), "14mdr0a1l3xzm1");
        assert_eq!(name_of("t\u{0}şımarık\u{0}tarkan\u{0}"), "o4f0keeqag75");
        assert_eq!(name_of("a\u{0}東京 𝄞\u{0}\u{0}"), "1cqkfsxhdntjy");
    }

    /// A cover asked for at any size is made from at least as many pixels as it is drawn at,
    /// where its picture has them: under the large cover's size from the large cover, over it
    /// from the picture itself (the wall of three drew the small cover, soft); and never
    /// larger than the picture, which would show nothing more.
    #[test]
    fn a_cover_is_made_from_enough_pixels() {
        let cache = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Record");
        std::fs::create_dir_all(&folder).unwrap();
        let picture = image::RgbImage::from_fn(1400, 1200, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        picture.save(folder.join("cover.jpg")).unwrap();
        let track = Track {
            id: "desktop:1".into(),
            path: folder.join("song.mp3"),
            title: "Song".into(),
            album: Some("Record".into()),
            ..Track::default()
        };
        for side in [96, 128, 384, 600, 768, 1042, 1200] {
            let made = square_at(cache.path(), root.path(), &track, side).expect("a cover");
            assert_eq!((made.width(), made.height()), (side, side), "asked {side}");
        }
        let made = square_at(cache.path(), root.path(), &track, 2000).unwrap();
        assert_eq!(made.width(), 1200, "no more than the picture has");
        assert_eq!(squared(&image::DynamicImage::new_rgb8(64, 80), 200).dimensions(), (64, 64));
    }

    #[test]
    #[cfg(not(any(windows, target_os = "macos")))]
    fn gives_mpris_a_cover_as_a_uri() {
        let path = Path::new("/home/someone/.cache/jukebox/covers/desktop-1 (ç)%.jpg");
        assert_eq!(url_of(path), "file:///home/someone/.cache/jukebox/covers/desktop-1%20%28%C3%A7%29%25.jpg");
    }

    #[test]
    #[cfg(windows)]
    fn gives_souvlaki_a_cover_as_a_windows_path() {
        let path = Path::new(r"C:\Users\someone\AppData\Local\Jukebox\cache\covers\desktop-1.jpg");
        assert_eq!(url_of(path), r"file://C:\Users\someone\AppData\Local\Jukebox\cache\covers\desktop-1.jpg");
    }
}
