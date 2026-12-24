//! The Lists tab and a list's page, as the phone has them (src/screens/PlaylistsScreen.tsx and
//! the playlist page in the Android repo): the lists the shared database keeps, their orders,
//! smart lists worked out from their rules, the lists made from listening. The window's side of
//! it is in crates/app (lists/).

pub mod auto;
pub mod members;
pub mod order;
pub mod shuffle_source;
pub mod smart;
pub mod store;
pub mod write;

pub use members::member_ids;

/// The window's `lists::changed_elsewhere` (crates/app).
pub static CHANGED_ELSEWHERE: crate::hook::Hook<fn()> = crate::hook::Hook::new();

/// The lists read again after they were changed from somewhere other than the tab: a playlist
/// downloaded from YouTube filling as its songs arrive (youtube/playlists.rs).
pub fn changed_elsewhere() {
    if let Some(changed) = CHANGED_ELSEWHERE.get() {
        changed();
    }
}
