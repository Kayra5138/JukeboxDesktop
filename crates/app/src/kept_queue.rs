//! The queue kept as it plays and put back as the window opens (the phone's
//! QueueStore; jukebox_logic::next::kept): looked at every few seconds and as the app ends,
//! what is in it written only when that changed and where the player is only when that moved,
//! so that a crash loses no more than those few seconds. Opened again, once the library has been
//! read, the queue waits paused where it was left (playing::put_back); a press of play goes on
//! from there.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use jukebox_logic::next::kept::{self, Kept, Place};
use slint::ComponentHandle;

use crate::library::Track;
use crate::songs::Rows;
use crate::{AppWindow, playing, settings};

/// How often the queue is looked at.
const EVERY: Duration = Duration::from_secs(3);

thread_local! {
    /// What was last written: the queue's songs (as a hash) and the place.
    static WRITTEN: RefCell<(Option<u64>, Option<Place>)> = const { RefCell::new((None, None)) };
    /// Whether the queue kept has been put back, or there was none to put back.
    static PUT_BACK: Cell<bool> = const { Cell::new(false) };
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// After the player has started (playing::start): the library the cache had is read already,
/// the music folder's comes later.
pub fn attach(window: &AppWindow, rows: Rc<Rows>) {
    put_back(window, &rows);
    let weak = window.as_weak();
    let read = rows.clone();
    rows.on_read(move || {
        if let Some(window) = weak.upgrade() {
            put_back(&window, &read);
        }
    });
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, EVERY, keep);
    TIMER.with(|kept| *kept.borrow_mut() = Some(timer));
}

/// The queue kept, put back once, as soon as the library it names has been read.
fn put_back(window: &AppWindow, rows: &Rows) {
    if PUT_BACK.with(Cell::get) {
        return;
    }
    let library = rows.library();
    if library.is_empty() {
        return;
    }
    PUT_BACK.with(|done| done.set(true));
    let Some(queue) = settings::read(kept::QUEUE).and_then(|text| serde_json::from_str::<Kept>(&text).ok()) else { return };
    let place = settings::read(kept::PLACE).and_then(|text| serde_json::from_str::<Place>(&text).ok());
    let (at, seconds) = kept::resume_from(&queue, place.as_ref());
    let by_id: HashMap<&str, &Track> = library.iter().map(|track| (track.id.as_str(), track)).collect();
    let Some((ids, at, seconds)) = kept::still_there(&queue.ids, at, seconds, |id| by_id.contains_key(id)) else { return };
    let tracks = ids.iter().filter_map(|id| by_id.get(id.as_str()).map(|track| (*track).clone())).collect();
    playing::put_back(window, tracks, at, seconds);
    // What is written from now on is this queue, already kept.
    WRITTEN.with(|written| written.borrow_mut().0 = playing::queue_left().map(|(ids, _, _)| hash_of(&ids)));
}

/// The queue and the place written where they changed (also as the app ends: main.rs).
pub fn keep() {
    let Some((ids, at, seconds)) = playing::queue_left() else { return };
    let hash = hash_of(&ids);
    // A tenth of a second is close enough, and a place standing still is not written again.
    let place = Place { id: ids.get(at).cloned().unwrap_or_default(), index: at, seconds: (seconds * 10.).round() / 10. };
    let (queue_changed, place_changed) = WRITTEN.with(|written| {
        let written = written.borrow();
        (written.0 != Some(hash), written.1.as_ref() != Some(&place))
    });
    if queue_changed && let Ok(text) = serde_json::to_string(&kept::kept(&ids, at, place.seconds)) {
        settings::write(kept::QUEUE, &text);
    }
    if place_changed && let Ok(text) = serde_json::to_string(&place) {
        settings::write(kept::PLACE, &text);
    }
    WRITTEN.with(|written| *written.borrow_mut() = (Some(hash), Some(place)));
}

fn hash_of(ids: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    ids.hash(&mut hasher);
    hasher.finish()
}
