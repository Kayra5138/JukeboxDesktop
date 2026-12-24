//! The window's side of the Lists tab and a list's page: the tab, the pages, the menus that add
//! to a list (the lists themselves are jukebox_logic's lists).

mod edit;
mod pages;
mod tab;

pub use jukebox_logic::lists::*;

pub use edit::{add_to_list, favorites_shown, heart_for, is_favorite, open_arranged, put_into, set_favorite, take_out_of_open};
pub use tab::{Entry, attach, cursor_enter, cursor_step, library_read, now_playing, open_entry_from_elsewhere, open_songs, play_entry, ticks_changed, track_at, tree_lists, when_changed};

/// The lists read again after they were changed from somewhere other than the tab: a playlist
/// downloaded from YouTube filling as its songs arrive (youtube/playlists.rs).
pub fn changed_elsewhere() {
    tab::changed();
}
