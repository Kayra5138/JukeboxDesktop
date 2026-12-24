//! The tree's ways in (ui/columns.slint `Quick`): under the tabs, the lists pinned,
//! a pin on their art, then those made from listening, each opened by a press and played or
//! shuffled from the buttons along its right. Made again as the lists change and as the song
//! changes.

use slint::ComponentHandle;

use crate::lists::Entry;
use crate::{AppWindow, Quick, QuickItem};

thread_local! {
    static SHOWN: std::cell::RefCell<Vec<Entry>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn refresh(window: &AppWindow) {
    let lists = crate::lists::tree_lists();
    let items: Vec<QuickItem> = lists.iter().map(|(_, name, art)| QuickItem { title: name.as_str().into(), detail: Default::default(), art: art.clone(), progress: -1. }).collect();
    // Only the rows that changed drawn again: refreshed as the player shows each song and as a
    // sync is heard, the side's lists blinked whole with nothing new.
    let quick = window.global::<Quick>();
    crate::models::put(quick.get_lists(), items, |items| quick.set_lists(items));
    SHOWN.with(|shown| *shown.borrow_mut() = lists.into_iter().map(|(entry, ..)| entry).collect());
}

/// The list at place [at] of the tree's ways in, where it is one somebody made (a song can be put
/// into it), and its name.
pub fn list_at(at: i32) -> Option<i64> {
    match entry_at(at)? {
        Entry::List(id) => Some(id),
        Entry::Auto(_) => None,
    }
}

fn entry_at(at: i32) -> Option<Entry> {
    SHOWN.with(|shown| shown.borrow().get(at.max(0) as usize).copied())
}

pub fn attach(window: &AppWindow) {
    let quick = window.global::<Quick>();
    let weak = window.as_weak();
    quick.on_open(move |at| {
        if let (Some(window), Some(entry)) = (weak.upgrade(), entry_at(at)) {
            crate::lists::open_entry_from_elsewhere(&window, entry);
        }
    });
    let weak = window.as_weak();
    quick.on_play(move |at| {
        if let (Some(window), Some(entry)) = (weak.upgrade(), entry_at(at)) {
            crate::lists::play_entry(&window, entry, false);
        }
    });
    let weak = window.as_weak();
    quick.on_shuffle(move |at| {
        if let (Some(window), Some(entry)) = (weak.upgrade(), entry_at(at)) {
            crate::lists::play_entry(&window, entry, true);
        }
    });
    let weak = window.as_weak();
    crate::lists::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            refresh(&window);
        }
    });
    // JUKEBOX_QUICK_BUTTONS=1 shows every row's Play and Shuffle, for a picture of them.
    window.global::<Quick>().set_buttons_shown(std::env::var_os("JUKEBOX_QUICK_BUTTONS").is_some());
    refresh(window);
}
