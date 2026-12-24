//! Discover, the Search tab's other half (the phone's src/lib/discover and what shows it): songs
//! the library does not have, chosen from what is listened to, fetched to be heard, kept or
//! sent away. Each file here is the phone's file of the same name, its rules whole; what the
//! phone's native side does for it (finding a song's video, its private files, its previews) is
//! in src/youtube.

pub mod before;
pub mod catalogue;
pub mod chance;
pub mod core;
pub mod deezer;
pub mod fault;
pub mod feedback;
pub mod identity;
pub mod js;
pub mod listenbrainz;
// The phone's loop.ts, held to its tests: the engine here keeps its one state itself (engine.rs).
#[cfg_attr(not(test), allow(dead_code))]
pub mod r#loop;
pub mod nearness;
pub mod policy;
pub mod pool;
pub mod preview;
pub mod rank;
pub mod show;
pub mod song;
pub mod songs;
pub mod store;
pub mod taste;
pub mod variants;
pub mod verify;
pub mod video;
pub mod view;
pub mod why;

#[cfg(test)]
#[path = "tests/core.rs"]
mod core_tests;
#[cfg(test)]
#[path = "tests/foundation.rs"]
mod foundation_tests;
#[cfg(test)]
#[path = "tests/loop.rs"]
mod loop_tests;
#[cfg(test)]
#[path = "tests/pool.rs"]
mod pool_tests;
#[cfg(test)]
#[path = "tests/replay.rs"]
mod replay;
#[cfg(test)]
#[path = "tests/sources.rs"]
mod sources_tests;
#[cfg(test)]
#[path = "tests/store.rs"]
mod store_tests;
#[cfg(test)]
#[path = "tests/view.rs"]
mod view_tests;
