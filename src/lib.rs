//! Jukebox on the desktop, its logic: the library, the shared database, the player's sound, the
//! phone's rules ported and held to its answers, everything that is not the window. Built apart
//! from the code Slint writes for the window (crates/ui, some 60 MB of Rust), so that the
//! tests of all this, which are most of the tests, never build the window, and a change here
//! never makes it again. The window's side is crates/app, which reaches the window through
//! `hook` where this crate must have it do something.

pub mod album;
pub mod albums;
pub mod artist_map;
pub mod artists;
pub mod audio;
pub mod backdrop;
pub mod backup;
pub mod colour;
pub mod copies;
pub mod cover_sky;
pub mod covers;
pub mod credit;
pub mod db;
pub mod details;
pub mod discover;
pub mod face;
pub mod flow;
pub mod folder_tree;
pub mod folders;
pub mod fun;
pub mod gradient;
pub mod hook;
pub mod identify;
pub mod instance;
pub mod jumps;
pub mod library;
pub mod listening;
pub mod lists;
pub mod look;
pub mod lookup;
pub mod lyrics;
pub mod memory;
pub mod mini;
pub mod next;
pub mod order;
pub mod places;
pub mod podcasts;
pub mod queue;
pub mod rain;
pub mod recap;
pub mod scan;
pub mod selection;
pub mod settings;
pub mod shelves;
pub mod shadow;
pub mod share;
pub mod songs;
pub mod sound;
pub mod stats;
pub mod sync;
pub mod table;
pub mod tapes;
pub mod text;
pub mod theme;
pub mod trim;
pub mod upkeep;
pub mod wall;
pub mod warmth;
pub mod web;
pub mod words;
pub mod youtube;
