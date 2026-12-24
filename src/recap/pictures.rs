//! The pictures a recap's cards are drawn with, as the phone's ReportViewer finds them: the cover
//! of every song a card names, read once when the recap opens; never a song without one
//! (coverOfHeard): one whose file has gone takes the cover of the song in the library it is
//! likely to be, else its own cover found by its name on Deezer (coverByName), else a paper sleeve
//! made from its name. And the colours read out of the covers the cards are dressed in.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use image::DynamicImage;
use skia_safe::Image;

use super::cover_colour;
use super::draw::Assets;
use super::report::{Body, Card};
use crate::credit::lead_artist;
use crate::library::Track;
use crate::text::{fold_for_match, plain_title};
use crate::web::{self, Pacer};

/// How wide a cover is kept for the cards where nothing draws it larger: a tile of the opening's
/// wall, a card written out 1080 across in rows of three. Every other cover is kept as wide as
/// the largest any card draws it, no wider (`widths`): a year's forty-odd covers held at full
/// size came to a hundred megabytes.
const TILE: u32 = 384;
/// A card's unit, written out: a 360th of its 1080 pixels.
const UNIT: f32 = 3.0;
/// How wide a sleeve is drawn for a song known only by its name.
const SLEEVE: u32 = 600;
/// Deezer, eight a second at the very most (deezer.ts BETWEEN_MS).
static DEEZER: Pacer = Pacer::new(Duration::from_millis(120));

/// Every track a card asks a cover for, in the order the cards come (the viewer's `wanted`).
pub fn wanted(cards: &[Card]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |id: Option<&str>| {
        if let Some(id) = id
            && !out.iter().any(|known| known == id)
        {
            out.push(id.to_string());
        }
    };
    for card in cards {
        push(card.tint.as_deref());
        match &card.body {
            Body::Opening { wall, .. } | Body::Numbers { wall, .. } => wall.iter().for_each(|id| push(Some(id))),
            Body::Ranking { entries, .. } => entries.iter().for_each(|entry| push(entry.sample.as_deref())),
            Body::Closing { sample, artist_sample, .. } => {
                push(sample.as_deref());
                push(artist_sample.as_deref());
            }
            Body::Tapes { lines, .. } => lines.iter().for_each(|line| push(Some(&line.sample))),
            Body::Tape { line, .. } => push(Some(&line.sample)),
            Body::First { first, .. } => push(Some(&first.song.id)),
            Body::Obsession { obsession, .. } => push(Some(&obsession.song.id)),
            Body::NewFaces { faces, .. } => push(faces.stuck.as_ref().and_then(|stuck| stuck.sample.as_deref())),
            Body::Album { sample, rest, .. } => {
                push(Some(sample));
                rest.iter().for_each(|album| push(Some(&album.sample)));
            }
            Body::Months { months, .. } => push(months.song.as_ref().map(|song| song.id.as_str())),
            Body::Listener { listener, .. } => listener.pictures.iter().for_each(|picture| push(picture.sample.as_deref())),
            Body::Clock { .. } => {}
        }
    }
    out
}

/// The library as the pictures are looked for in it.
pub struct Shelf<'a> {
    pub tracks: HashMap<&'a str, &'a Track>,
    /// Each song's likely twin by its key, none where two share it.
    twins: HashMap<String, Option<&'a Track>>,
    pub music: PathBuf,
    pub cache: PathBuf,
}

/// A song's key: who leads its credit and its name said plainly, folded (songKey, loosely).
fn song_key(title: &str, artist: Option<&str>) -> Option<String> {
    let artist = artist.filter(|artist| !artist.trim().is_empty())?;
    let lead = lead_artist(artist);
    let (who, what) = (fold_for_match(&lead), fold_for_match(&plain_title(title, Some(artist))));
    (!who.is_empty() && !what.is_empty()).then(|| format!("{who}|{what}"))
}

impl<'a> Shelf<'a> {
    pub fn new(tracks: &'a [Track], music: PathBuf, cache: PathBuf) -> Shelf<'a> {
        let mut twins: HashMap<String, Option<&Track>> = HashMap::new();
        for track in tracks {
            if let Some(key) = song_key(&track.title, track.artist.as_deref()) {
                twins.entry(key).and_modify(|twin| *twin = None).or_insert(Some(track));
            }
        }
        Shelf { tracks: tracks.iter().map(|track| (track.id.as_str(), track)).collect(), twins, music, cache }
    }

    /// The picture of a library track: its own at its size, else its sleeve.
    fn of_track(&self, track: &Track) -> Option<(DynamicImage, bool)> {
        if let Some(picture) = crate::covers::original(track, &self.music).and_then(|bytes| image::load_from_memory(&bytes).ok()) {
            return Some((picture, false));
        }
        let path = crate::covers::large(&self.cache, &self.music, track)?;
        Some((image::open(path).ok()?, true))
    }
}

/// The picture of [id] (coverOfHeard), whether it is a sleeve, and how many may yet be asked of
/// Deezer by name ([asks], for pictures of the app taken without asking a service much).
pub fn picture_of(id: &str, name: Option<&(String, Option<String>)>, shelf: &Shelf, asks: &mut usize) -> Option<(DynamicImage, bool)> {
    if let Some(track) = shelf.tracks.get(id) {
        return shelf.of_track(track);
    }
    let (title, artist) = name?;
    if let Some(Some(twin)) = song_key(title, artist.as_deref()).and_then(|key| shelf.twins.get(&key)) {
        return shelf.of_track(twin);
    }
    if let Some(found) = by_name(title, artist.as_deref(), &shelf.cache, asks) {
        return Some((found, false));
    }
    Some((crate::covers::sleeve_of_song(title, artist.as_deref(), SLEEVE), true))
}

/// Songs asked of Deezer this run and found to have nothing.
static NOTHING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// A cover of the song [title] by [artist] found on Deezer the way Discover asks it (coverByName):
/// taken only where the name and the artist both answer to the song's, said plainly; the
/// thousand-wide one. Kept on disk once found, so that it is asked once.
fn by_name(title: &str, artist: Option<&str>, cache: &Path, asks: &mut usize) -> Option<DynamicImage> {
    let name = plain_title(title, artist);
    let lead = lead_artist(artist?);
    if name.trim().is_empty() || lead.is_empty() {
        return None;
    }
    let key = format!("{}|{}", fold_for_match(&lead), fold_for_match(&name));
    let digest = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
    let file = cache.join("recap-covers").join(format!("{}.jpg", digest.as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>()));
    if let Ok(picture) = image::open(&file) {
        return Some(picture);
    }
    if *asks == 0 || NOTHING.lock().unwrap_or_else(|p| p.into_inner()).contains(&key) {
        return None;
    }
    *asks -= 1;
    let found = (|| -> Option<Vec<u8>> {
        DEEZER.turn(&|| false).ok()?;
        let answer = web::get_json(&format!("https://api.deezer.com/search/track?q={}&limit=8", web::encode(&format!("{lead} {name}")))).ok()?;
        let (wanted, by) = (fold_for_match(&name), fold_for_match(&lead));
        let cover = answer["data"].as_array()?.iter().find_map(|track| {
            let title = track["title"].as_str()?;
            let artist_name = track["artist"]["name"].as_str().unwrap_or("");
            let short = track["title_short"].as_str().filter(|s| !s.is_empty()).unwrap_or(title);
            let answers = fold_for_match(&lead_artist(artist_name)) == by
                && (fold_for_match(&plain_title(title, Some(artist_name))) == wanted || fold_for_match(short) == wanted);
            answers.then(|| track["album"]["cover_medium"].as_str().or(track["album"]["cover"].as_str())).flatten()
        })?;
        // The search answers with its middling size; the same picture is to be had a thousand across.
        let large = regex::Regex::new(r"/\d+x\d+-").ok()?.replace(cover, "/1000x1000-").into_owned();
        web::get_bytes(&large, 8 << 20).ok()
    })();
    match found {
        Some(bytes) => {
            let _ = std::fs::create_dir_all(file.parent()?);
            // Written aside and renamed, so that a half-written picture is never found and trusted.
            let aside = file.with_extension("part");
            if std::fs::write(&aside, &bytes).is_ok() {
                let _ = std::fs::rename(&aside, &file);
            }
            image::load_from_memory(&bytes).ok()
        }
        None => {
            NOTHING.lock().unwrap_or_else(|p| p.into_inner()).insert(key);
            None
        }
    }
}

/// How wide each cover is drawn at its largest on [cards] written out, in pixels: the songs'
/// leader across the whole card, the cover out of focus behind one, the large covers of the
/// later cards, the sounds' squares; the rest a tile of the wall at most.
fn widths(cards: &[Card], blurred: bool) -> HashMap<String, u32> {
    let mut widths: HashMap<String, u32> = HashMap::new();
    let mut at_least = |id: Option<&str>, units: f32| {
        if let Some(id) = id {
            let width = widths.entry(id.to_string()).or_insert(TILE);
            *width = (*width).max((units * UNIT).round() as u32);
        }
    };
    for card in cards {
        if blurred {
            at_least(card.tint.as_deref(), 360.0);
        }
        match &card.body {
            Body::Ranking { of: "tracks", entries, .. } => at_least(entries.first().and_then(|entry| entry.sample.as_deref()), 360.0),
            // The golden rectangle's squares, each the last's 1/φ, the first as wide as the card's room.
            Body::Ranking { of: "genres", entries, .. } => {
                let mut side = 308.0;
                for entry in entries {
                    at_least(entry.sample.as_deref(), side);
                    side /= 1.618;
                }
            }
            Body::Ranking { entries, .. } => entries.iter().for_each(|entry| at_least(entry.sample.as_deref(), 132.0)),
            Body::First { first, .. } => at_least(Some(&first.song.id), 196.0),
            Body::Obsession { obsession, .. } => at_least(Some(&obsession.song.id), 150.0),
            Body::Album { sample, .. } => at_least(Some(sample), 206.0),
            Body::Tape { line, .. } => at_least(Some(&line.sample), 170.0),
            Body::Closing { sample, artist_sample, .. } => {
                at_least(sample.as_deref(), 144.0);
                at_least(artist_sample.as_deref(), 112.0);
            }
            Body::NewFaces { faces, .. } => at_least(faces.stuck.as_ref().and_then(|stuck| stuck.sample.as_deref()), 104.0),
            Body::Listener { listener, .. } => listener.pictures.iter().for_each(|picture| at_least(picture.sample.as_deref(), 140.0)),
            _ => {}
        }
    }
    widths
}

/// [picture] as the cards draw it, no wider than [widest]: kept as the JPEG it is written to, which
/// Skia reads when a card draws it and holds in its own bounded cache, rather than as forty-odd
/// pictures' worth of pixels for as long as the recap is open.
fn skia_of(picture: &DynamicImage, widest: u32) -> Option<Image> {
    // Made smaller where it is wider, and copied only once into the encoder's pixels.
    let smaller;
    let picture = if picture.width() > widest {
        smaller = picture.resize(widest, widest * picture.height() / picture.width(), image::imageops::FilterType::Triangle);
        &smaller
    } else {
        picture
    };
    let mut written = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut written, 92).encode_image(&picture.to_rgb8()).ok()?;
    Image::from_encoded(skia_safe::Data::new_copy(written.get_ref()))
}

/// Every picture [cards] are drawn with, and the colours of the covers they are dressed in.
pub fn assets_of(cards: &[Card], names: &HashMap<String, (String, Option<String>)>, shelf: &Shelf, asks: &mut usize, blurred: bool) -> Assets {
    let mut assets = Assets::default();
    let tinted: HashSet<&str> = cards.iter().filter_map(|card| card.tint.as_deref()).collect();
    let widths = widths(cards, blurred);
    for id in wanted(cards) {
        let Some((picture, sleeve)) = picture_of(&id, names.get(&id), shelf, asks) else { continue };
        if tinted.contains(id.as_str())
            && let Some(stops) = cover_colour::stops_of(&picture, sleeve)
        {
            assets.tints.insert(id.clone(), stops);
        }
        if let Some(image) = skia_of(&picture, widths.get(&id).copied().unwrap_or(TILE)) {
            assets.covers.insert(id, image);
        }
    }
    assets
}

/// How wide each artist's photograph is drawn at its largest on [cards] written out, in pixels: a
/// podium's step, the last card's round, the new face's, the listener's picture; as their covers
/// are drawn there (`widths`).
pub fn photo_widths(cards: &[Card]) -> HashMap<String, u32> {
    let mut widths: HashMap<String, u32> = HashMap::new();
    let mut at_least = |name: Option<&str>, units: f32| {
        if let Some(name) = name {
            let width = widths.entry(name.to_string()).or_insert(0);
            *width = (*width).max((units * UNIT).round() as u32);
        }
    };
    for card in cards {
        match &card.body {
            Body::Ranking { of: "artists", entries, .. } => entries.iter().for_each(|entry| at_least(Some(&entry.key), 132.0)),
            Body::Closing { artist, .. } => at_least(artist.as_deref(), 112.0),
            Body::NewFaces { faces, .. } => at_least(faces.stuck.as_ref().map(|stuck| stuck.name.as_str()), 104.0),
            Body::Listener { listener, .. } => listener.pictures.iter().for_each(|picture| at_least(picture.name.as_deref(), 140.0)),
            _ => {}
        }
    }
    widths
}

/// An artist's photograph as the cards draw it, its shorter side [side] pixels where it has more:
/// drawn into a round it is cut to its middle square, which is as wide as its shorter side.
pub fn photo_image(path: &Path, side: u32) -> Option<Image> {
    let picture = image::open(path).ok()?;
    let shorter = picture.width().min(picture.height()).max(1);
    let picture = if shorter > side {
        let (w, h) = (picture.width() * side / shorter, picture.height() * side / shorter);
        picture.resize_exact(w.max(1), h.max(1), image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    skia_of(&picture, picture.width())
}
