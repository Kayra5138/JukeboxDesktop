//! The window's own words put in its `Words` global, in the language in use (the words
//! themselves are jukebox_logic's words).

use slint::ComponentHandle;

pub use jukebox_logic::words::*;

/// Puts the window's own words in [window] (the `Words` global), in the language in use; the
/// player's jumps by the seconds they jump for what plays, as the buttons have them (the `Jumps`
/// global, src/jumps.rs). The heading over what comes next is the player's to put in, by how
/// much does (`up_next_heading`).
pub fn show(window: &crate::AppWindow) {
    let jumps = window.global::<crate::Jumps>();
    show_both(window, i64::from(jumps.get_back()), i64::from(jumps.get_forward()));
}

/// [show], the jumps by [jump_seconds] both ways: for a test's window, which reads no settings.
#[cfg(test)]
pub fn show_with(window: &crate::AppWindow, jump_seconds: i64) {
    show_both(window, jump_seconds, jump_seconds);
}

/// What the jump buttons are called, by how far each goes: told as what plays or the setting
/// changes them.
pub fn show_jumps(window: &crate::AppWindow, back: u32, forward: u32) {
    let w = part::<WindowPart>("window");
    let words = window.global::<crate::Words>();
    let mut say = words.get_say();
    say.back_seconds = w.back_seconds.say(i64::from(back)).into();
    say.forward_seconds = w.forward_seconds.say(i64::from(forward)).into();
    words.set_say(say);
}

fn show_both(window: &crate::AppWindow, back_seconds: i64, forward_seconds: i64) {
    let w = part::<WindowPart>("window");
    let (before, after) = w.shuffle_list.split_once("{list}").unwrap_or((&w.shuffle_list, ""));
    let tab = |name: &str| slint::SharedString::from(w.tabs.get(name).map_or("", String::as_str));
    let say = crate::WindowWords {
        library: tab("library"),
        lists: tab("lists"),
        search: tab("search"),
        stats: tab("stats"),
        settings: tab("settings"),
        back: w.back.as_str().into(),
        close: w.close.as_str().into(),
        cancel: w.cancel.as_str().into(),
        save: w.save.as_str().into(),
        play: w.play.as_str().into(),
        pause: w.pause.as_str().into(),
        next: w.next.as_str().into(),
        previous: w.previous.as_str().into(),
        shuffle: w.shuffle.as_str().into(),
        clear_search: w.clear_search.as_str().into(),
        position: w.position.as_str().into(),
        lyrics: w.lyrics.as_str().into(),
        lyrics_heading: format::upper(&w.lyrics).into(),
        up_next_heading: window.global::<crate::Words>().get_say().up_next_heading,
        // Said by the queue as it changes (playing.rs); until there is one, for none.
        up_next: Some(window.global::<crate::Words>().get_say().up_next).filter(|said| !said.is_empty()).unwrap_or_else(|| up_next(0, false).into()),
        back_seconds: w.back_seconds.say(back_seconds).into(),
        forward_seconds: w.forward_seconds.say(forward_seconds).into(),
        jump_back: w.jump_back.as_str().into(),
        jump_forward: w.jump_forward.as_str().into(),
        opens_player: w.opens_player.as_str().into(),
        close_player: own("closePlayer").into(),
        no_lyrics: w.no_lyrics.as_str().into(),
        follow_lyrics: w.follow_lyrics.as_str().into(),
        track_menu: w.track_menu.as_str().into(),
        view: w.view.as_str().into(),
        pinned: w.pinned.as_str().into(),
        list_menu: w.list_menu.as_str().into(),
        new_list: w.new_list.as_str().into(),
        your_lists: w.your_lists.as_str().into(),
        from_listening: w.from_listening.as_str().into(),
        search_lists: w.search_lists.as_str().into(),
        follows_tag: w.follows_tag.as_str().into(),
        smart_list: w.smart_list.as_str().into(),
        shuffle_list_before: before.into(),
        shuffle_list_after: after.into(),
        r#move: own("move").into(),
        remove: common().remove.as_str().into(),
        swipe_play_next: common().swipe_play_next.as_str().into(),
        swipe_queue: common().swipe_queue.as_str().into(),
    };
    let words = window.global::<crate::Words>();
    words.set_say(say);
    words.on_upper(|line, _tag| format::upper(&line).into());
    words.set_tag(tag().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A language chosen is spoken by the whole window at once: whatever put words in it puts
    /// them in again, the rail's tabs among them, found by what a screen reader is told.
    #[test]
    fn the_window_changes_language_at_once() {
        use i_slint_backend_testing::{AccessibleRole, ElementQuery};
        use slint::ComponentHandle;

        i_slint_backend_testing::init_no_event_loop();
        let window = crate::AppWindow::new().unwrap();
        show_with(&window, 10);
        let weak = window.as_weak();
        when_changed(move || {
            if let Some(window) = weak.upgrade() {
                show_with(&window, 10);
            }
        });
        crate::columns::page_size(&window, 1200., 800.);
        window.show().unwrap();
        let tab = |label: &str| {
            ElementQuery::from_root(&window).match_accessible_label(label).match_accessible_role(AccessibleRole::Tab).find_all().len()
        };
        assert_eq!(tab("Library"), 1);
        speak(place_of("tr").unwrap());
        assert_eq!(tab("Library"), 0);
        assert_eq!(tab("Kütüphane"), 1);
        assert_eq!(window.global::<crate::Words>().get_tag(), "tr");
        assert_eq!(window.global::<crate::Words>().get_say().back_seconds, "10 saniye geri");
        speak(place_of("ja").unwrap());
        assert_eq!(tab(&window.global::<crate::Words>().get_say().library), 1);
        assert_ne!(window.global::<crate::Words>().get_say().library, "Library");
        speak(0);
        assert_eq!(tab("Library"), 1);
    }
}
