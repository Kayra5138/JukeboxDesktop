//! The window as it was left: filling the screen or not, its size and, where the
//! desktop lets a window say where it stands, its place; kept under this computer's own key and
//! put back as the window opens. Never seen before, it fills the screen (three columns want the
//! room). Full screen (F11) is not kept: it is for the moment.

use std::cell::RefCell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition};

use crate::{AppWindow, settings};

pub const KEY: &str = "desktop:window";

/// How often the window is looked at; and once more as the app ends (main.rs).
const EVERY: Duration = Duration::from_secs(3);
/// Never put back smaller than this, whatever was kept.
const LEAST: (f32, f32) = (640., 420.);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Left {
    maximized: bool,
    /// Its size when it last did not fill the screen, in logical pixels.
    width: f32,
    height: f32,
    /// Where it stood, where the desktop says (not under Wayland, where only the compositor
    /// places windows).
    #[serde(default)]
    at: Option<(i32, i32)>,
}

thread_local! {
    static KEPT: RefCell<Option<Left>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// Whether the desktop lets a window place itself.
fn places_itself() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none()
}

/// The window put as it was left, before it is shown.
pub fn open(window: &AppWindow) {
    let left = settings::read(KEY).and_then(|text| serde_json::from_str::<Left>(&text).ok());
    put(window, left.as_ref());
    KEPT.with(|kept| *kept.borrow_mut() = left);
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, EVERY, move || {
        if let Some(window) = weak.upgrade() {
            keep(&window);
        }
    });
    TIMER.with(|kept| *kept.borrow_mut() = Some(timer));
}

fn put(window: &AppWindow, left: Option<&Left>) {
    let shown = window.window();
    match left {
        Some(left) if !left.maximized => {
            shown.set_size(LogicalSize::new(left.width.max(LEAST.0), left.height.max(LEAST.1)));
            if let Some((x, y)) = left.at.filter(|_| places_itself()) {
                shown.set_position(PhysicalPosition::new(x, y));
            }
        }
        _ => shown.set_maximized(true),
    }
}

/// The big window as it was last kept, out of the mini mode (src/mini_window.rs).
pub fn put_back(window: &AppWindow) {
    let left = KEPT.with(|kept| kept.borrow().clone());
    put(window, left.as_ref());
}

/// A test's window keeping itself as a window opened as it was left does.
#[cfg(test)]
pub fn open_for_test(_window: &AppWindow) {
    TIMER.with(|kept| *kept.borrow_mut() = Some(slint::Timer::default()));
}

/// The window kept where it changed: hidden into the tray, minimized or over the whole screen,
/// it is not looked at, as none of those is how it is to come back; nor in the mini mode, which
/// keeps its own size (src/mini_window.rs).
pub fn keep(window: &AppWindow) {
    if window.get_mini_mode() {
        return;
    }
    // Only a window opened as it was left keeps itself: not one drawn to a file or measured.
    if TIMER.with(|timer| timer.borrow().is_none()) {
        return;
    }
    let shown = window.window();
    if !shown.is_visible() || shown.is_minimized() || shown.is_fullscreen() {
        return;
    }
    let before = KEPT.with(|kept| kept.borrow().clone());
    let maximized = shown.is_maximized();
    let left = if maximized {
        // Its own size as it was before it filled the screen, to come back to.
        Left { maximized, ..before.clone().unwrap_or(Left { maximized, width: 1800., height: 1000., at: None }) }
    } else {
        let size = shown.size().to_logical(shown.scale_factor());
        let at = places_itself().then(|| shown.position()).map(|at| (at.x, at.y));
        Left { maximized, width: size.width.round(), height: size.height.round(), at }
    };
    if before.as_ref() == Some(&left) {
        return;
    }
    if let Ok(text) = serde_json::to_string(&left) {
        settings::write(KEY, &text);
    }
    KEPT.with(|kept| *kept.borrow_mut() = Some(left));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window left at a size of its own opens at it, never smaller than it can be used at, and
    /// a size changed is kept; a window never seen before, and one left filling the screen,
    /// fill it.
    #[test]
    fn the_window_opens_as_it_was_left() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(1);
        settings::write(KEY, r#"{"maximized":false,"width":1300,"height":300}"#);
        open(&window);
        let size = window.window().size().to_logical(window.window().scale_factor());
        assert_eq!((size.width, size.height), (1300., LEAST.1));

        window.window().set_size(LogicalSize::new(1111., 777.));
        keep(&window);
        let left: Left = serde_json::from_str(&settings::read(KEY).unwrap()).unwrap();
        assert_eq!((left.maximized, left.width, left.height), (false, 1111., 777.));

        settings::write(KEY, r#"{"maximized":true,"width":1300,"height":900}"#);
        open(&window);
        assert!(window.window().is_maximized());
    }
}
