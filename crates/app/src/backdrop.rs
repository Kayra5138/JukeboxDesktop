//! The theme's photograph in the window (the logic's `backdrop`): cut to the window's pixels and
//! given to the sky as `Theme.picture-cut`, made again when the theme or the window's size
//! changes. A new theme's is cut at once, so that the page is never seen without it; a new size
//! is cut beside the window, the last cut stretched over it meanwhile (as cover_sky does with its
//! beams, the size looked at four times a second). While the rain's pane lies over the whole of
//! it (Rainy glass, src/rain), none is held.

use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, Image};

pub use jukebox_logic::backdrop::*;

use crate::{AppWindow, Theme};

/// What is wanted and what is held: a photograph by name and how it is cut.
type Key = (String, Cut);

#[derive(Default)]
struct Now {
    /// The theme's photograph and where an upright window cuts it, or none.
    wanted: Option<(String, f32)>,
    /// What `Theme.picture-cut` was last made from.
    made: Option<Key>,
    /// A cut being made beside the window.
    making: Option<Key>,
    /// The rain's pane lies over it all.
    covered: bool,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::default();
}

/// The theme put in: its photograph by [name] (none for a theme without one, or a plain page),
/// cut across at [across] in an upright window.
pub fn theme_is(window: &AppWindow, name: Option<&str>, across: f32) {
    NOW.with(|now| now.borrow_mut().wanted = name.map(|name| (name.to_owned(), across)));
    draw(window);
}

/// Whether the rain's pane lies over the whole photograph: while it does, the photograph is let
/// go of; when it no longer does, it is cut again at once.
pub fn covered(window: &AppWindow, covered: bool) {
    let was = NOW.with(|now| std::mem::replace(&mut now.borrow_mut().covered, covered));
    if was != covered {
        draw(window);
    }
}

/// Watches the window's size, for the photograph to be cut to it; the timer returned keeps it
/// going while it is held.
pub fn watch(window: &AppWindow) -> slint::Timer {
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
        if let Some(window) = weak.upgrade() {
            draw(&window);
        }
    });
    timer
}

fn draw(window: &AppWindow) {
    let size = window.window().size();
    let theme = window.global::<Theme>();
    let wanted = NOW.with(|now| {
        let now = now.borrow();
        // One the app was built without is none: the last theme's must not stay in its place.
        now.wanted.clone().filter(|(name, _)| !now.covered && bytes(name).is_some())
    });
    let Some((name, across)) = wanted else {
        NOW.with(|now| now.borrow_mut().made = None);
        if theme.get_picture_cut().size().width > 0 {
            theme.set_picture_cut(Image::default());
            jukebox_logic::memory::give_back();
        }
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let Some(bytes) = bytes(&name) else { return };
    let key: Key = (name, Cut { width: size.width, height: size.height, across });
    let (same, new_picture, busy) = NOW.with(|now| {
        let now = now.borrow();
        let same = now.made.as_ref() == Some(&key);
        (same, now.made.as_ref().is_none_or(|(made, _)| *made != key.0), now.making.is_some())
    });
    if same {
        return;
    }
    if new_picture {
        // A new photograph: cut now, the page not shown without it.
        let made = cut(bytes, key.1).map(Image::from_rgba8_premultiplied).unwrap_or_default();
        theme.set_picture_cut(made);
        NOW.with(|now| now.borrow_mut().made = Some(key));
        jukebox_logic::memory::give_back();
        return;
    }
    if busy {
        // One cut at a time: the size is looked at again when this one is in.
        return;
    }
    NOW.with(|now| now.borrow_mut().making = Some(key.clone()));
    let weak = window.as_weak();
    let spawned = std::thread::Builder::new()
        .name("backdrop".into())
        .spawn(move || {
            let pixels = cut(bytes, key.1);
            jukebox_logic::memory::give_back();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(window) = weak.upgrade() else { return };
                let still = NOW.with(|now| {
                    let mut now = now.borrow_mut();
                    now.making = None;
                    let still = now.wanted.as_ref().is_some_and(|(name, across)| *name == key.0 && *across == key.1.across) && !now.covered;
                    if still {
                        now.made = Some(key);
                    }
                    still
                });
                if still && let Some(pixels) = pixels {
                    window.global::<Theme>().set_picture_cut(Image::from_rgba8_premultiplied(pixels));
                }
                // The size may have moved on while it was cut.
                draw(&window);
            });
        });
    if spawned.is_err() {
        NOW.with(|now| now.borrow_mut().making = None);
    }
}
