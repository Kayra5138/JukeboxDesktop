//! Choosing songs in the library, the window's side: the library's selection and its bar (the
//! rules are jukebox_logic's selection).

pub mod library;
#[cfg(test)]
mod window_tests;

pub use jukebox_logic::selection::*;
