//! Where the app's logic must have the window do something it cannot name: this crate is built
//! without the code Slint writes for the window (crates/ui), so the window's side
//! (crates/app) hands its function in as it starts (`hooks::connect` there), and the logic calls
//! it through a `Hook`. The library read again after a download, its covers made again after a
//! lookup, the Lists tab told that a list changed. Unset, as in this crate's own tests, a call
//! does nothing.

use std::sync::OnceLock;

/// One function of the window's side, set once, as the app starts.
pub struct Hook<F: Copy>(OnceLock<F>);

impl<F: Copy> Hook<F> {
    pub const fn new() -> Hook<F> {
        Hook(OnceLock::new())
    }

    /// Hands in the window's function; a second hand (each test window connects) changes nothing.
    pub fn set(&self, function: F) {
        let _ = self.0.set(function);
    }

    /// The window's function, if it has been handed in.
    pub fn get(&self) -> Option<F> {
        self.0.get().copied()
    }
}

impl<F: Copy> Default for Hook<F> {
    fn default() -> Hook<F> {
        Hook::new()
    }
}
