//! The tabs down the left (ui/columns.slint): a view picked there goes to its tab
//! as its own tray in the page's bar used to send it, the tab's view set and then chosen; and a
//! tab pressed again while it is open (the phone's tabReselect.ts), the way back to the start of
//! it, a step at a time.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use slint::{ComponentHandle, Model};

use crate::{AppWindow, Details, Library, Lists, Podcasts, Recap, Search, Selecting, Settings, Shared, TabTop, TapeMarks, Tabs};

thread_local! {
    /// Where each tab's page's own list rests, how far down (TabTop.rested), by the window's tab.
    static RESTED: RefCell<[f32; 5]> = const { RefCell::new([0.; 5]) };
    /// The Library's view a press of its tab went on to last, while it is the one open.
    static CYCLED_TO: Cell<Option<i32>> = const { Cell::new(None) };
}

/// Connects what the tree is told back to the tabs it stands for.
pub fn attach(window: &AppWindow) {
    let weak = window.as_weak();
    window.global::<Tabs>().on_picked(move |tab, view| {
        let Some(window) = weak.upgrade() else { return };
        picked(&window, tab, view);
    });
    let weak = window.as_weak();
    window.global::<Tabs>().on_again(move |tab, own_row| {
        let Some(window) = weak.upgrade() else { return };
        again(&window, tab, own_row);
    });
    let weak = window.as_weak();
    window.global::<TabTop>().on_rested(move |tab, y| {
        let Some(window) = weak.upgrade() else { return };
        let tab = if tab < 0 { window.get_tab() } else { tab };
        RESTED.with(|rested| {
            if let Some(at) = rested.borrow_mut().get_mut(tab.max(0) as usize) {
                *at = y;
            }
        });
    });
}

/// [view] picked on tab [tab] (the window's numbers: 0 Library, 1 Lists, 4 Search).
pub fn picked(window: &AppWindow, tab: i32, view: i32) {
    CYCLED_TO.with(|cycled| cycled.set(None));
    match tab {
        0 => {
            let library = window.global::<Library>();
            library.set_view(view);
            library.invoke_choose_view(view);
        }
        1 => {
            let lists = window.global::<Lists>();
            lists.set_view(view);
            lists.invoke_choose_view(view);
        }
        // Discover, or Download on the way of downloading last used.
        4 => window.global::<Search>().invoke_choose_mode(if view == 0 { 0 } else { -1 }),
        _ => {}
    }
}

/// Tab [tab] pressed again while it is open ([own_row]: on its own row in the tree, not on the
/// view of it already chosen). As the phone has it, from the nearest thing to the furthest, one
/// step a press (the tree is hidden under the whole player, never over it): songs or lists being
/// chosen let go of; every page opened over the tab's own closed at once (the phone's stack going
/// back to its first page); the records' rack brought home; its list back to its top; and then the tab's own last step: the Library's search emptied and then
/// its next view (on its own row: a view's row is that view, its next one a row below it),
/// Settings' search emptied, Search's box gone into.
pub fn again(window: &AppWindow, tab: i32, own_row: bool) {
    // Choosing ended first, as the phone's (stopSelecting before closeAlbum).
    if (tab == 0 || tab == 1) && window.global::<Selecting>().invoke_escape() {
        return;
    }
    if back_to_its_page(window, tab) {
        return;
    }
    // The records' rack: brought back near, then to its first record (it has no list to go up).
    let library = window.global::<Library>();
    if tab == 0 && library.get_view() == 1 && library.get_rack() && crate::flow::rack::back_home() {
        return;
    }
    // The artists' map: the lasso put away, the chosen let go, then the whole map in sight.
    if tab == 0 && crate::artist_map::back() {
        return;
    }
    if to_top(window, tab) {
        return;
    }
    match tab {
        0 => {
            if !window.get_library_query().is_empty() {
                window.set_library_query("".into());
                window.invoke_search("".into());
            } else if own_row {
                next_view(window);
            }
        }
        3 => {
            let settings = window.global::<Settings>();
            if !settings.get_query().is_empty() {
                settings.set_query("".into());
                settings.invoke_search("".into());
            }
        }
        4 if own_row => into_the_box(window, 4),
        _ => {}
    }
}

/// Every page opened over [tab]'s own closed, all at once: whether there was any. A song's
/// details with something not saved ask first, as their Back does, and only they are left.
fn back_to_its_page(window: &AppWindow, tab: i32) -> bool {
    let details = window.global::<Details>();
    let shared = window.global::<Shared>();
    if details.get_shown() && details.get_tab() == tab {
        details.invoke_back();
        return true;
    }
    let mut went = false;
    // Each a step back, as Escape takes them (ui/app.slint), until there is none; never more
    // than a stack could hold, whatever a step does.
    for _ in 0..32 {
        let stepped = if shared.get_shown() && shared.get_tab() == tab {
            shared.invoke_back();
            true
        } else {
            match tab {
                0 => library_back(window),
                1 => window.global::<Lists>().get_opened().open && window.global::<Lists>().invoke_escape(),
                2 => {
                    let recap = window.global::<Recap>();
                    recap.get_open() && {
                        recap.invoke_close();
                        true
                    }
                }
                3 => window.global::<Settings>().invoke_back(),
                4 => {
                    let search = window.global::<Search>();
                    if search.get_queue_open() {
                        search.set_queue_open(false);
                        true
                    } else if search.get_opened_from() {
                        search.invoke_back();
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            }
        };
        if !stepped {
            break;
        }
        went = true;
    }
    went
}

/// A step back from a page over the Library's view, as Escape takes it.
fn library_back(window: &AppWindow) -> bool {
    let rest = window.global::<crate::AlbumRest>();
    if rest.get_page() {
        rest.set_page(false);
        return true;
    }
    let library = window.global::<Library>();
    if library.get_opened().open {
        library.invoke_back();
        return true;
    }
    let podcasts = window.global::<Podcasts>();
    if podcasts.get_show_open() {
        podcasts.invoke_close_show();
        return true;
    }
    if podcasts.get_page() {
        podcasts.set_page(false);
        return true;
    }
    let marks = window.global::<TapeMarks>();
    if marks.get_page() {
        marks.set_page(false);
        return true;
    }
    false
}

/// [tab]'s list back to its top, where it is not there already (the phone's backToTop).
fn to_top(window: &AppWindow, tab: i32) -> bool {
    let down = RESTED.with(|rested| rested.borrow().get(tab.max(0) as usize).copied().unwrap_or(0.));
    if down <= 1. {
        return false;
    }
    let top = window.global::<TabTop>();
    top.set_tab(tab);
    top.set_asked(top.get_asked() + 1);
    RESTED.with(|rested| rested.borrow_mut()[tab as usize] = 0.);
    true
}

/// The Library on to its next view; to its first where the one open was not come to by a press
/// of its tab (the phone's cycleFrom).
fn next_view(window: &AppWindow) {
    let tabs = window.global::<Tabs>();
    let count = tabs.get_library().row_count() as i32;
    if count < 2 {
        return;
    }
    let at = tabs.get_library_at();
    let next = if at != 0 && CYCLED_TO.with(Cell::get) != Some(at) { 0 } else { (at + 1) % count };
    picked(window, 0, next);
    CYCLED_TO.with(|cycled| cycled.set(Some(next)));
}

/// Ctrl+F: into the search box of the tab open, every page over its own closed first, and from
/// Discover into Search's; the Stats have none. What is in the box is chosen, to be typed over.
pub fn find(window: &AppWindow) {
    window.global::<Tabs>().set_box_typed(false);
    find_then(window, |_, _| {});
}

/// A letter typed with no box to take it (type to find): the tab's search
/// box gone into as Ctrl+F goes, the letter at the end of what is searched for, searched at once
/// where the box searches as it is typed in (not Search's, which waits for Enter). Whether there
/// was a box for it.
pub fn type_in(window: &AppWindow, text: &str) -> bool {
    if window.get_tab() == 2 {
        return false;
    }
    window.global::<Tabs>().set_box_typed(true);
    let text = text.to_string();
    find_then(window, move |window, tab| {
        match tab {
            0 => {
                let query = format!("{}{text}", window.get_library_query());
                window.set_library_query(query.as_str().into());
                window.invoke_search(query.into());
            }
            1 => {
                let lists = window.global::<Lists>();
                let query = format!("{}{text}", lists.get_query());
                lists.set_query(query.as_str().into());
                lists.invoke_search(query.into());
            }
            3 => {
                let settings = window.global::<Settings>();
                let query = format!("{}{text}", settings.get_query());
                settings.set_query(query.as_str().into());
                settings.invoke_search(query.into());
            }
            4 => {
                let search = window.global::<Search>();
                search.set_query(format!("{}{text}", search.get_query()).into());
            }
            _ => {}
        }
    });
    true
}

/// Into the tab's box as Ctrl+F goes, [then] done with the tab once it is there to be gone into.
fn find_then(window: &AppWindow, then: impl FnOnce(&AppWindow, i32) + 'static) {
    window.set_player_open(false);
    let tab = window.get_tab();
    if tab == 2 {
        return;
    }
    let mut closed = back_to_its_page(window, tab);
    let search = window.global::<Search>();
    if tab == 4 && (search.get_mode() == 0 || search.get_queue_open()) {
        search.set_queue_open(false);
        picked(window, 4, 1);
        closed = true;
    }
    if closed {
        // The box comes back with the tab's own page, drawn a moment later.
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::from_millis(80), move || {
            if let Some(window) = weak.upgrade() {
                then(&window, tab);
                into_the_box(&window, tab);
            }
        });
    } else {
        then(window, tab);
        into_the_box(window, tab);
    }
}

/// Into [tab]'s search box.
fn into_the_box(window: &AppWindow, tab: i32) {
    let tabs = window.global::<Tabs>();
    tabs.set_box_tab(tab);
    tabs.set_box_asked(tabs.get_box_asked() + 1);
}
