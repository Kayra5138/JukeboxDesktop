//! The tapes, the window's side: their settings page (`pages`), the places marked in them
//! (`marks`: the player's buttons and card, the page of every mark), the podcasts followed and a
//! show's page (`feeds`), and the Tapes view as a bookcase (`bookcase`). The Tapes view itself is
//! sections.rs's, and playing a tape playing.rs's; what they go by is jukebox_logic's tapes.

pub mod bookcase;
pub mod feeds;
pub mod marks;
pub mod pages;
#[cfg(test)]
mod feeds_tests;
#[cfg(test)]
mod window_tests;

pub use jukebox_logic::tapes::*;
