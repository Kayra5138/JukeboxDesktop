//! The record in front of the rack told under it (ui/rack-details.slint `RackAlbum`):
//! its name, whoever it is by, its year, its songs and how long, how often heard, and what
//! is done with it. Told a moment after the rack comes to rest on it, not at every record it
//! passes on the way.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::albums::Album;
use crate::next::shuffle::{artist_key, spread_shuffle};
use crate::playing::{self, Place};
use crate::{AppWindow, RackAlbum, db, places, sections};

/// How long the rack is at rest on a record before it is told.
const SETTLED: Duration = Duration::from_millis(150);

thread_local! {
    /// The record told, for what is done with it.
    static TOLD: RefCell<Option<Album>> = const { RefCell::new(None) };
    /// Counted at each record come to: a record passed before its moment is not told.
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

/// The song at [row] of the record told under the rack (its menu, Ctrl and a drag).
pub fn track_at(row: usize) -> Option<crate::library::Track> {
    TOLD.with(|told| told.borrow().as_ref().and_then(|album| album.tracks.get(row).cloned()))
}

/// [album] come to rest in front: told after [SETTLED], if it is still the one.
pub fn rested(window: &AppWindow, album: Album) {
    let asked = ASKED.with(|asked| {
        asked.set(asked.get() + 1);
        asked.get()
    });
    let weak = window.as_weak();
    slint::Timer::single_shot(SETTLED, move || {
        if ASKED.with(|now| now.get()) != asked {
            return;
        }
        if let Some(window) = weak.upgrade() {
            tell(&window, album);
        }
    });
}

/// How many times [album]'s songs were heard.
fn heard(album: &Album) -> i64 {
    let Ok(shared) = db::open(&places::database()) else { return 0 };
    let ids: Vec<&str> = album.tracks.iter().map(|track| track.id.as_str()).collect();
    if ids.is_empty() {
        return 0;
    }
    let marks = vec!["?"; ids.len()].join(",");
    shared
        .query_row(&format!("SELECT COUNT(*) FROM plays WHERE track_id IN ({marks})"), rusqlite::params_from_iter(ids), |row| row.get(0))
        .unwrap_or(0)
}

/// [album] told under the rack.
pub fn tell(window: &AppWindow, album: Album) {
    let told = window.global::<RackAlbum>();
    told.set_name(album.name.as_str().into());
    told.set_artist(album.artist.clone().unwrap_or_default().into());
    told.set_year(album.year.map(|year| year.to_string()).unwrap_or_default().into());
    let total: f64 = album.tracks.iter().map(|track| track.duration_sec).sum();
    let count = crate::words::common().tracks.say(album.tracks.len() as i64);
    told.set_count(if total > 0. { format!("{count} · {}", crate::words::duration(total)) } else { count }.into());
    let plays = heard(&album);
    told.set_heard(if plays > 0 { crate::recap::words::words().plays(plays) } else { String::new() }.into());
    told.set_songs(ModelRc::new(VecModel::from(album.tracks.iter().map(sections::song_of).collect::<Vec<_>>())));
    TOLD.with(|kept| *kept.borrow_mut() = Some(album));
}

pub fn attach(window: &AppWindow) {
    let told = window.global::<RackAlbum>();
    let menus: std::sync::Arc<serde_json::Value> = crate::words::part("menus");
    told.set_queue_said(menus["quick"]["addToQueue"].as_str().unwrap_or("").into());
    let album = || TOLD.with(|kept| kept.borrow().clone());
    let weak = window.as_weak();
    told.on_play(move |at| {
        let (Some(window), Some(album)) = (weak.upgrade(), album()) else { return };
        playing::play_tapped(&window, album.tracks, at.max(0) as usize, true);
    });
    let weak = window.as_weak();
    told.on_shuffle(move || {
        let (Some(window), Some(album)) = (weak.upgrade(), album()) else { return };
        let dealt = spread_shuffle(&album.tracks, |track: &crate::library::Track| artist_key(track.artist.as_deref()), None, &mut crate::lists::smart::coin());
        playing::play_list(&window, dealt, 0);
    });
    let weak = window.as_weak();
    told.on_queue(move || {
        let (Some(window), Some(album)) = (weak.upgrade(), album()) else { return };
        for track in album.tracks {
            playing::insert(&window, track, Place::End);
        }
    });
    told.on_go_artist(move || {
        if let Some(artist) = album().and_then(|album| album.artist) {
            sections::go_to_artist(&artist);
        }
    });
}
