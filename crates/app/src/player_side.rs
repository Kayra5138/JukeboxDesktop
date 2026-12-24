//! Keep and let go beside the name of what plays (ui/player-side.slint; the phone
//! has them): a song of Discover's playing is kept (fetched into the library) or turned away; a
//! song listened to from Search and not kept is kept (copied into the library) or taken out of the
//! queue, offered back for a moment as its cross does. Kept, a tick for as long as it plays.
//! Looked at again as the player shows another song and as Discover changes.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use slint::ComponentHandle;

use crate::{AppWindow, PlayerSide, playing};

thread_local! {
    /// The song in the player as last told.
    static NOW: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The songs kept while the app runs, for the tick: a song of Discover's kept leaves its list.
    static KEPT: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

/// What the song [id] has beside its name.
enum Side {
    None,
    Kept,
    Listened,
    Discover(String),
}

fn side_of(id: &str) -> Side {
    if KEPT.with(|kept| kept.borrow().contains(id)) || crate::listen::kept_as(id) != id {
        return Side::Kept;
    }
    if crate::listen::is_listened(id) {
        return Side::Listened;
    }
    let entry = crate::discover::engine::view()
        .and_then(|view| view.entries.iter().find(|entry| entry.track_id.as_deref() == Some(id)).map(|entry| entry.id.clone()));
    match entry {
        Some(entry) => Side::Discover(entry),
        None => Side::None,
    }
}

pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    said(window);
    let side = window.global::<PlayerSide>();
    let weak = window.as_weak();
    side.on_keep(move || {
        if let Some(window) = weak.upgrade() {
            keep(&window);
        }
    });
    let weak = window.as_weak();
    side.on_drop(move || {
        if let Some(window) = weak.upgrade() {
            drop_it(&window);
        }
    });
    let weak = window.as_weak();
    crate::discover::engine::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
        }
    });
}

fn said(window: &AppWindow) {
    let side = window.global::<PlayerSide>();
    side.set_keep_said(crate::words::own("sideKeep").into());
    side.set_drop_said(crate::words::own("sideDrop").into());
    side.set_kept_said(crate::words::own("sideKept").into());
}

/// The song in the player now (playing.rs, as it is shown).
pub fn playing_is(window: &AppWindow, id: Option<String>) {
    let same = NOW.with(|now| *now.borrow() == id);
    if !same {
        NOW.with(|now| *now.borrow_mut() = id);
        BUSY.with(|busy| busy.set(false));
        shown(window);
    }
}

fn shown(window: &AppWindow) {
    let side = window.global::<PlayerSide>();
    let shows = match NOW.with(|now| now.borrow().clone()).as_deref().map(side_of) {
        Some(Side::Kept) => 2,
        Some(Side::Listened | Side::Discover(_)) => 1,
        _ => 0,
    };
    side.set_shows(shows);
    side.set_busy(BUSY.with(Cell::get));
}

fn keep(window: &AppWindow) {
    let Some(id) = NOW.with(|now| now.borrow().clone()) else { return };
    match side_of(&id) {
        Side::Listened => {
            BUSY.with(|busy| busy.set(true));
            shown(window);
            // Copied off the window's thread (keep_listened says so), told back on it.
            std::thread::spawn(move || {
                let done = crate::listen::keep_listened(&id).is_some();
                let _ = slint::invoke_from_event_loop(move || {
                    if done {
                        KEPT.with(|kept| kept.borrow_mut().insert(id));
                    }
                    BUSY.with(|busy| busy.set(false));
                    if let Some(window) = WINDOW.with(|kept| kept.borrow().as_ref().and_then(|weak| weak.upgrade())) {
                        shown(&window);
                    }
                });
            });
        }
        Side::Discover(entry) => {
            crate::discover::engine::keep(&entry);
            KEPT.with(|kept| kept.borrow_mut().insert(id));
            shown(window);
        }
        Side::Kept | Side::None => {}
    }
}

fn drop_it(window: &AppWindow) {
    let Some(id) = NOW.with(|now| now.borrow().clone()) else { return };
    match side_of(&id) {
        Side::Listened => {
            if let (_, Some(at)) = playing::queue_shape() {
                playing::take_out_offering_back(window, at);
            }
        }
        Side::Discover(entry) => crate::discover::engine::exclude(&entry, false),
        Side::Kept | Side::None => {}
    }
}
