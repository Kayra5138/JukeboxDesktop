//! The player column's Artist tab (ui/columns.slint `ArtistNow`): the artist of the
//! song in the player, the first name of its credit; their photograph where Commons has one, found
//! and kept as the recap's are (recap::photos: what is kept at once, the rest looked up on a thread
//! of its own and put in as it comes), else the song's cover; how often and how long they have
//! been heard; the songs of theirs heard longest, a press playing them from there; their name opens
//! their page.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, params_from_iter};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::credit::lead_artist;
use crate::library::Track;
use crate::recap::photos::{self, Finding, Photo};
use crate::{AppWindow, ArtistNow, db, places, playing, sections};

/// How many of their songs are listed.
const SONGS: usize = 5;

thread_local! {
    /// The songs listed, for a press to play them from.
    static LISTED: std::cell::RefCell<(String, Vec<Track>)> = const { std::cell::RefCell::new((String::new(), Vec::new())) };
}

/// How many times and how many seconds each of [ids] was heard.
fn heard(db: &Connection, ids: &[String]) -> HashMap<String, (i64, f64)> {
    if ids.is_empty() {
        return HashMap::new();
    }
    let marks = vec!["?"; ids.len()].join(",");
    let Ok(mut query) = db.prepare(&format!(
        "SELECT track_id, COUNT(*), COALESCE(SUM(seconds_played), 0) FROM plays WHERE track_id IN ({marks}) GROUP BY track_id"
    )) else {
        return HashMap::new();
    };
    query
        .query_map(params_from_iter(ids), |row| Ok((row.get::<_, String>(0)?, (row.get::<_, i64>(1)?, row.get::<_, f64>(2)?))))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

/// [path]'s picture made [side] pixels on its shorter side where it has more, for the window.
pub(crate) fn picture_of(path: &Path, side: u32) -> Option<Image> {
    pixels_of(path, side).map(Image::from_rgba8)
}

/// [picture_of]'s pixels, made on any thread: a picture read and made smaller off the window's
/// thread, which takes the pixels to make the picture it draws.
pub(crate) fn pixels_of(path: &Path, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let picture = image::open(path).ok()?;
    let shorter = picture.width().min(picture.height()).max(1);
    let picture = if shorter > side {
        picture.resize_exact(picture.width() * side / shorter, picture.height() * side / shorter, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

/// How many pixels across the picture is drawn at in [window].
fn side_of(window: &AppWindow) -> u32 {
    (window.global::<ArtistNow>().get_picture_side() * window.window().scale_factor()).ceil() as u32
}

fn put_photo(window: &AppWindow, photo: &Photo) {
    let now = window.global::<ArtistNow>();
    if let Some(picture) = picture_of(&photo.path, side_of(window)) {
        now.set_picture(picture);
        now.set_photo(true);
        now.set_credit(photos::credit_of(photo, &crate::recap::words::words()).unwrap_or_default().into());
    }
}

/// The tab filled for the song in the player.
fn show(window: &AppWindow) {
    let now = window.global::<ArtistNow>();
    // The song in the player, or, where nothing is in it yet, the last played that the window
    // shows (its queue is not made until something plays).
    let (credit, cover) = match playing::current_track() {
        Some(track) => (track.artist.clone().unwrap_or_default(), sections::song_of(&track).cover),
        None => (window.get_now().artist.to_string(), window.get_now_cover()),
    };
    let name = lead_artist(&credit);
    if name.trim().is_empty() {
        now.set_name("".into());
        now.set_songs(ModelRc::default());
        return;
    }
    now.set_name(name.as_str().into());
    now.set_picture(cover);
    now.set_photo(false);
    now.set_credit("".into());
    let shared = db::open(&places::database()).ok();
    // Their songs heard longest, and how much of them was heard.
    let theirs: Vec<Track> = sections::artist_named(&name).map(|artist| artist.tracks).unwrap_or_default();
    let ids: Vec<String> = theirs.iter().map(|track| track.id.clone()).collect();
    let heard = shared.as_ref().map(|db| self::heard(db, &ids)).unwrap_or_default();
    let mut ranked: Vec<&Track> = theirs.iter().filter(|track| heard.contains_key(&track.id)).collect();
    ranked.sort_by(|a, b| heard[&b.id].1.total_cmp(&heard[&a.id].1));
    let listed: Vec<Track> = if ranked.is_empty() { theirs.iter().take(SONGS).cloned().collect() } else { ranked.into_iter().take(SONGS).cloned().collect() };
    let (plays, seconds) = heard.values().fold((0, 0.), |(n, s), (plays, seconds)| (n + plays, s + seconds));
    let said = crate::recap::words::words();
    now.set_line(if plays > 0 { format!("{} · {}", said.plays(plays), said.minutes_short((seconds / 60.).round() as i64)) } else { String::new() }.into());
    now.set_songs(ModelRc::new(VecModel::from(listed.iter().map(sections::song_of).collect::<Vec<_>>())));
    LISTED.with(|kept| *kept.borrow_mut() = (name.clone(), listed));

    // Their photograph: kept already, at once; otherwise asked about on a thread of its own, put
    // in where the tab still shows them when it comes.
    let Some(shared) = shared else { return };
    if let Some(photo) = photos::photo_for(&shared, &name, None) {
        put_photo(window, &photo);
        return;
    }
    if photos::read(&shared, &name).is_some() || name.trim().is_empty() {
        return;
    }
    let weak = window.as_weak();
    std::thread::Builder::new()
        .name("artist-photo".into())
        .spawn(move || {
            let Ok(shared) = db::open(&places::database()) else { return };
            let lookup = |name: &str| crate::details::artist_photo::look_up(name);
            let keep = |url: &str| crate::covers::artwork::download(url);
            let finding = Finding { lookup: &lookup, keep: &keep, now_ms: crate::details::now_ms() };
            let Some(photo) = photos::photo_for(&shared, &name, Some(&finding)) else { return };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(window) = weak.upgrade() else { return };
                if window.global::<ArtistNow>().get_name() == name.as_str() {
                    put_photo(&window, &photo);
                }
            });
        })
        .ok();
}

/// The tab's words in the language in use.
fn said(window: &AppWindow) {
    let now = window.global::<ArtistNow>();
    now.set_heading(crate::recap::words::words().choice("anArtist").into());
}

/// For pictures of it: JUKEBOX_ARTIST=1 opens with the player column on its Artist tab.
pub fn attach(window: &AppWindow) {
    said(window);
    if std::env::var_os("JUKEBOX_ARTIST").is_some() {
        window.global::<crate::Columns>().set_artist(true);
    }
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
            if window.global::<crate::Columns>().get_artist() {
                show(&window);
            }
        }
    });
    let now = window.global::<ArtistNow>();
    let weak = window.as_weak();
    now.on_asked(move |_| {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    let weak = window.as_weak();
    now.on_go(move || {
        let Some(window) = weak.upgrade() else { return };
        let name = window.global::<ArtistNow>().get_name().to_string();
        window.set_tab(0);
        sections::go_to_artist(&name);
    });
    let weak = window.as_weak();
    now.on_play(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let tracks = LISTED.with(|kept| kept.borrow().1.clone());
        if (at as usize) < tracks.len() {
            playing::play_list(&window, tracks, at as usize);
        }
    });
}
