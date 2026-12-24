//! The mini mode ("the mini player as it looks down the right, resized, what comes
//! next and the words going first as it is made smaller, a small mode at the smallest"): the
//! window itself made the player down the right alone, over every other window, at the size it
//! was last left at in the mode (`desktop:miniWindow`, and where it stood where the desktop lets
//! a window say); back to the big window as it was. Opened and closed by the player's button by
//! its settings, Ctrl+Shift+M and the tray's menu. The column fits itself to the room
//! (ui/columns.slint `PlayerColumn`: `roomy`, `cover-side`, `pill`).

use std::cell::RefCell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition};

use crate::{AppWindow, Columns, settings};

pub const KEY: &str = "desktop:miniWindow";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Kept {
    width: f32,
    height: f32,
    #[serde(default)]
    at: Option<(i32, i32)>,
}

impl Default for Kept {
    fn default() -> Self {
        Kept { width: 360., height: 640., at: None }
    }
}

thread_local! {
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn kept() -> Kept {
    settings::read(KEY).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn places_itself() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none()
}

pub fn attach(window: &AppWindow) {
    said(window);
    let weak = window.as_weak();
    window.on_mini_asked(move || {
        if let Some(window) = weak.upgrade() {
            toggle(&window);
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
    let columns = window.global::<Columns>();
    columns.set_mini_said(crate::words::own("miniWindow").into());
    columns.set_big_said(crate::words::own("bigWindow").into());
}

/// Whether the window is in its mini mode.
#[cfg(test)]
pub fn open(window: &AppWindow) -> bool {
    window.get_mini_mode()
}

/// Into the mini mode where it is not, out of it where it is.
pub fn toggle(window: &AppWindow) {
    if window.get_mini_mode() {
        leave(window);
    } else {
        enter(window);
    }
}

fn enter(window: &AppWindow) {
    // The big window as it is, to come back to.
    crate::window_kept::keep(window);
    let shown = window.window();
    shown.set_fullscreen(false);
    shown.set_maximized(false);
    window.set_player_open(false);
    window.set_mini_mode(true);
    let mini = kept();
    shown.set_size(LogicalSize::new(mini.width, mini.height));
    if let Some((x, y)) = mini.at.filter(|_| places_itself()) {
        shown.set_position(PhysicalPosition::new(x, y));
    }
    // Its size and place kept as it is made larger or smaller.
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_secs(2), move || {
        if let Some(window) = weak.upgrade() {
            keep(&window);
        }
    });
    TIMER.with(|kept| *kept.borrow_mut() = Some(timer));
}

fn leave(window: &AppWindow) {
    keep(window);
    TIMER.with(|kept| kept.borrow_mut().take());
    window.set_mini_mode(false);
    crate::window_kept::put_back(window);
}

/// The mini mode's size and place as they are now, kept where they changed.
pub fn keep(window: &AppWindow) {
    if !window.get_mini_mode() {
        return;
    }
    let shown = window.window();
    if !shown.is_visible() || shown.is_minimized() {
        return;
    }
    let size = shown.size().to_logical(shown.scale_factor());
    let at = places_itself().then(|| shown.position()).map(|at| (at.x, at.y));
    let now = Kept { width: size.width.round(), height: size.height.round(), at };
    if now != kept()
        && let Ok(text) = serde_json::to_string(&now)
    {
        settings::write(KEY, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Into the mini mode the window is the player alone at the mini size; made smaller, that is
    /// kept; out of it, the big window comes back as it was.
    #[test]
    fn the_window_goes_mini_and_back() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(1);
        crate::window_kept::open_for_test(&window);
        window.window().set_size(LogicalSize::new(1500., 900.));
        toggle(&window);
        assert!(open(&window));
        let size = window.window().size().to_logical(window.window().scale_factor());
        assert_eq!((size.width, size.height), (360., 640.));
        window.window().set_size(LogicalSize::new(300., 200.));
        toggle(&window);
        assert!(!open(&window));
        assert_eq!((kept().width, kept().height), (300., 200.), "the mini size kept");
        let size = window.window().size().to_logical(window.window().scale_factor());
        assert_eq!((size.width, size.height), (1500., 900.), "the big window as it was");
    }
}
