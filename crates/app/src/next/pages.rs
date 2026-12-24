//! Settings › What plays next and Mini player as the desktop has them, and the mini player as
//! they set it: the phone's rows (settings-queue.tsx, TapSetting, AutoplaySetting,
//! AutoplaySizes, settings-miniplayer.tsx) for what the desktop does, each choice kept under the
//! phone's key so that the shared database agrees, and read again where it is acted on (a
//! click on a song, the end of the queue) rather than held. The bar's buttons are any number
//! here, where it is wide (the phone keeps to four on its narrow screen), and what pulling it
//! sideways does is the phone's swipe, done by pressing and dragging (src/mini), and what holding
//! its song opens the phone's long press, done by the other button (mini::hold). What the phone
//! has and the desktop does not (where the first similar songs come from, its tint, its left
//! hand, floating) is left off rather than drawn as settings that do nothing.


use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::plan::{AUTOPLAY_MODES, AutoplayMode, BatchSizes, FRESH_RANGE, LIBRARY_RANGE};
use super::tap::{TAP_MODES, TapMode};
use super::words::{self as said, Words};
use crate::mini::{MINI_SWIPE, SWIPES, Swipe};
use crate::queue::Repeat;
use crate::{AppWindow, MiniLook, Next, NextWords, menu, settings};

/// The words, in the language in use.
pub fn words() -> Words {
    said::words()
}

/// What a screen reader is told of the repeat button, as it stands.
pub fn repeat_said(repeat: Repeat) -> String {
    words().player.repeat.get(repeat.key()).cloned().unwrap_or_default()
}

/// The choices of the end of the queue: off, from the library, new songs from Discover, or both.
const AUTOPLAY_HERE: [AutoplayMode; 4] = AUTOPLAY_MODES;

/// How far into the song the bar shows (MINI_PROGRESS), its default the line.
const PROGRESS: [&str; 3] = ["none", "line", "fill"];
/// What the line under the name says (MINI_LINES).
const LINES: [&str; 5] = ["artist", "album", "both", "left", "next"];
/// The cover's shape (MINI_COVERS), round by default.
const COVERS: [&str; 3] = ["square", "round", "record"];
/// The buttons it can have (MINI_BUTTONS), three by default. The phone shows four at most, the
/// most its narrow bar has room for, and reads no more than four of what is kept (the first
/// four in this order); the desktop's bar is wide and shows as many as are chosen, kept under
/// the same key in the same way, so that a phone given a backup made here shows four of them.
const BUTTONS: [&str; 8] = ["previous", "playPause", "next", "back", "forward", "heart", "shuffle", "repeat"];
const SHOWN_BY_DEFAULT: [&str; 3] = ["previous", "playPause", "next"];

/// A choice kept under [key] among [all], [default] for anything else (choiceSetting).
fn choice(key: &str, all: &[&str], default: usize) -> usize {
    settings::read(key).and_then(|kept| all.iter().position(|one| *one == kept)).unwrap_or(default)
}

/// The order the buttons stand in (orderFrom): those named, each once, then the rest in their
/// own order.
pub fn button_order(stored: Option<&str>) -> Vec<&'static str> {
    let mut named: Vec<&'static str> = Vec::new();
    for name in stored.unwrap_or("").split(',') {
        if let Some(&one) = BUTTONS.iter().find(|one| **one == name)
            && !named.contains(&one)
        {
            named.push(one);
        }
    }
    let rest: Vec<&'static str> = BUTTONS.iter().filter(|one| !named.contains(one)).copied().collect();
    named.extend(rest);
    named
}

/// Which buttons are shown: those kept, each once, or the three it comes with.
pub fn buttons_shown(stored: Option<&str>) -> Vec<&'static str> {
    match stored {
        None => SHOWN_BY_DEFAULT.to_vec(),
        Some(kept) => {
            let mut shown: Vec<&'static str> = Vec::new();
            for one in kept.split(',').filter_map(|name| BUTTONS.iter().find(|one| **one == name).copied()) {
                if !shown.contains(&one) {
                    shown.push(one);
                }
            }
            shown
        }
    }
}

/// [shown] as they are kept: in the order they are offered, as the phone writes them, which is
/// also the order its four are read in.
#[cfg(test)]
fn stored_buttons(shown: &[&str]) -> String {
    BUTTONS.iter().filter(|one| shown.contains(one)).copied().collect::<Vec<_>>().join(",")
}

/// The line under the name (SecondLine): who it is by, its record (or who it is by where it has
/// none), both, how long is left of it or what comes next, the last two only for a song playing.
pub fn second_line(artist: &str, album: Option<&str>, playing: bool, left: f64, next: Option<&str>) -> String {
    let w = words().mini;
    let album = album.filter(|a| !a.is_empty());
    match LINES[choice(super::MINI_LINE, &LINES, 0)] {
        "album" => album.unwrap_or(artist).to_string(),
        "both" => album.map_or_else(|| artist.to_string(), |album| format!("{artist} · {album}")),
        "left" if playing => w.time_left.replace("{clock}", &clock(left)),
        "next" if playing => next.map_or_else(|| w.last_in_queue.clone(), |title| w.up_next.replace("{title}", title)),
        _ => artist.to_string(),
    }
}

/// A time as the player's clock writes it (formatClock): minutes and seconds, hours where it
/// has them.
fn clock(seconds: f64) -> String {
    let total = seconds.max(0.).floor() as u64;
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The words of [page] for Settings' search.
pub fn of_page(page: &str) -> Vec<String> {
    let w = words();
    match page {
        "settings-queue" => {
            let mut texts = vec![w.tap.title, w.tap.note, w.tap.everywhere.title, w.tap.everywhere.note, w.autoplay.title, w.autoplay.note, w.sizes.title];
            texts.extend(TAP_MODES.iter().filter_map(|mode| w.tap.modes.get(mode.key()).map(|c| c.label.clone())));
            texts
        }
        "settings-miniplayer" => ["title", "note"].iter().filter_map(|key| w.mini.swipe.get(*key).cloned()).collect(),
        _ => Vec::new(),
    }
}

/// The two pages and the mini player filled from the shared settings, and answered.
pub fn connect(window: &AppWindow) {
    said(window);
    let next = window.global::<Next>();
    next.set_sizes_least(LIBRARY_RANGE.0 as i32);
    next.set_sizes_most(LIBRARY_RANGE.1 as i32);
    next.set_fresh_least(FRESH_RANGE.0 as i32);
    next.set_fresh_most(FRESH_RANGE.1 as i32);
    shown(window);
    // In a language chosen, the pages said again.
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
            shown(&window);
        }
    });
    connect_choices(window);
}

/// The pages' words and the mini player's, in the language in use.
fn said(window: &AppWindow) {
    let w = words();
    let mini = &w.mini;
    let next = window.global::<Next>();
    next.set_words(NextWords {
        tap_title: w.tap.title.as_str().into(),
        tap_note: w.tap.note.as_str().into(),
        everywhere_title: w.tap.everywhere.title.as_str().into(),
        everywhere_note: w.tap.everywhere.note.as_str().into(),
        autoplay_title: w.autoplay.title.as_str().into(),
        autoplay_note: w.autoplay.note.as_str().into(),
        sizes_title: w.sizes.title.as_str().into(),
        sizes_library: w.sizes.library.as_str().into(),
        sizes_fresh: w.sizes.fresh.as_str().into(),
        sizes_note: w.sizes.note.as_str().into(),
        swipe_title: mini.swipe.get("title").cloned().unwrap_or_default().into(),
        swipe_note: mini.swipe.get("note").cloned().unwrap_or_default().into(),
    });
}

/// What the pages' presses do.
fn connect_choices(window: &AppWindow) {
    let next = window.global::<Next>();
    let weak = window.as_weak();
    next.on_choose_tap(move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let options: Vec<(String, String)> =
            TAP_MODES.iter().map(|mode| w.tap.modes.get(mode.key()).map_or_else(Default::default, |c| (c.label.clone(), c.note.clone()))).collect();
        let chosen = TAP_MODES.iter().position(|mode| *mode == TapMode::from(settings::read(super::ON_TAP).as_deref())).unwrap_or(0);
        let weak = window.as_weak();
        menu::choose(&window, &w.tap.title, &w.tap.sheet_note, &options, chosen, move |at| {
            settings::write(super::ON_TAP, TAP_MODES[at.min(TAP_MODES.len() - 1)].key());
            if let Some(window) = weak.upgrade() {
                shown(&window);
            }
        });
    });
    let weak = window.as_weak();
    next.on_set_everywhere(move |on| {
        settings::write(super::ON_TAP_EVERYWHERE, if on { "1" } else { "0" });
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    next.on_choose_autoplay(move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let options: Vec<(String, String)> = AUTOPLAY_HERE
            .iter()
            .map(|mode| w.autoplay.modes.get(mode.key()).map_or_else(Default::default, |c| (c.label.clone(), c.note.clone())))
            .collect();
        let now = AutoplayMode::from(settings::read(super::AUTOPLAY).as_deref());
        let chosen = AUTOPLAY_HERE.iter().position(|mode| *mode == now).unwrap_or(1);
        let weak = window.as_weak();
        menu::choose(&window, &w.autoplay.title, &w.autoplay.sheet_note, &options, chosen, move |at| {
            settings::write(super::AUTOPLAY, AUTOPLAY_HERE[at.min(AUTOPLAY_HERE.len() - 1)].key());
            if let Some(window) = weak.upgrade() {
                shown(&window);
            }
        });
    });
    let weak = window.as_weak();
    next.on_set_fresh_sizes(move |count| {
        let kept = BatchSizes::from(settings::read(super::AUTOPLAY_SIZES).as_deref());
        settings::write(super::AUTOPLAY_SIZES, &BatchSizes { fresh: count.clamp(FRESH_RANGE.0 as i32, FRESH_RANGE.1 as i32) as u32, ..kept }.stored());
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    next.on_set_sizes(move |count| {
        let kept = BatchSizes::from(settings::read(super::AUTOPLAY_SIZES).as_deref());
        settings::write(super::AUTOPLAY_SIZES, &BatchSizes { library: count.clamp(LIBRARY_RANGE.0 as i32, LIBRARY_RANGE.1 as i32) as u32, ..kept }.stored());
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    next.on_choose_swipe(move || {
        let Some(window) = weak.upgrade() else { return };
        let mini = words().mini;
        let said = |key: &str| mini.swipe.get(key).cloned().unwrap_or_default();
        let options: Vec<(String, String)> = SWIPES.iter().map(|swipe| (said(swipe.key()), String::new())).collect();
        let chosen = Swipe::chosen().index() as usize;
        let weak = window.as_weak();
        menu::choose(&window, &said("title"), &said("note"), &options, chosen, move |at| {
            settings::write(MINI_SWIPE, SWIPES[at.min(SWIPES.len() - 1)].key());
            if let Some(window) = weak.upgrade() {
                crate::mini::bar::swipe_changed(&window);
                shown(&window);
            }
        });
    });
}

/// JUKEBOX_CHOOSE=tap|autoplay|language opens that choice's card once the window is up,
/// for a picture of it (with JUKEBOX_TAB=3 and JUKEBOX_SETTINGS on its page).
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let asked = std::env::var("JUKEBOX_CHOOSE").ok()?;
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(700), move || {
        let Some(window) = weak.upgrade() else { return };
        let next = window.global::<Next>();
        match asked.as_str() {
            "tap" => next.invoke_choose_tap(),
            "autoplay" => next.invoke_choose_autoplay(),
            // Settings › Language's card of languages.
            "language" => window.global::<crate::Settings>().invoke_choose_language(),
            _ => {}
        }
    });
    Some(timer)
}

/// The pages and the mini player as the settings now stand.
pub fn shown(window: &AppWindow) {
    let w = words();
    let next = window.global::<Next>();
    let tap = TapMode::from(settings::read(super::ON_TAP).as_deref());
    next.set_tap_value(w.tap.modes.get(tap.key()).map_or_else(String::new, |c| c.label.clone()).into());
    next.set_tap_list(tap == TapMode::List);
    next.set_everywhere(settings::read(super::ON_TAP_EVERYWHERE).as_deref() == Some("1"));
    let autoplay = AutoplayMode::from(settings::read(super::AUTOPLAY).as_deref());
    next.set_autoplay_value(w.autoplay.modes.get(autoplay.key()).map_or_else(String::new, |c| c.label.clone()).into());
    let sizes = BatchSizes::from(settings::read(super::AUTOPLAY_SIZES).as_deref());
    next.set_sizes(sizes.library as i32);
    next.set_fresh_sizes(sizes.fresh as i32);
    debug_assert_eq!(AUTOPLAY_MODES.len(), 4);
    let progress = choice(super::MINI_PROGRESS, &PROGRESS, 1);
    let cover = choice(super::MINI_COVER, &COVERS, 1);
    let order = button_order(settings::read(super::MINI_BUTTON_ORDER).as_deref());
    let on = buttons_shown(settings::read(super::MINI_BUTTONS).as_deref());
    next.set_swipe_value(w.mini.swipe.get(Swipe::chosen().key()).cloned().unwrap_or_default().into());
    let look = window.global::<MiniLook>();
    look.set_progress(progress as i32);
    look.set_cover(cover as i32);
    let buttons: Vec<SharedString> = order.iter().filter(|button| on.contains(button)).map(|button| SharedString::from(*button)).collect();
    look.set_buttons(ModelRc::new(VecModel::from(buttons)));
    crate::playing::line_changed(window);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The buttons' order and which are shown, read back as the phone's orderFrom and
    /// miniButtons read them.
    #[test]
    fn reads_the_buttons_as_the_phone_does() {
        assert_eq!(button_order(None), BUTTONS.to_vec());
        assert_eq!(button_order(Some("repeat,shuffle,nonsense,repeat")), vec!["repeat", "shuffle", "previous", "playPause", "next", "back", "forward", "heart"]);
        assert_eq!(buttons_shown(None), vec!["previous", "playPause", "next"]);
        assert_eq!(buttons_shown(Some("")), Vec::<&str>::new());
        // No four here: as many as are kept, each once, in the order kept.
        assert_eq!(buttons_shown(Some("heart,x,next,back,forward,shuffle,next")), vec!["heart", "next", "back", "forward", "shuffle"]);
    }

    /// More than the phone's four are kept as the phone keeps its own: a phone given them (a
    /// backup made here) reads the first four in the order offered and shows those, nothing
    /// broken; the desktop reads them all back.
    #[test]
    fn more_than_four_are_kept_for_the_phone_to_read() {
        let most = crate::mini::tests::data()["mostButtons"].as_u64().unwrap() as usize;
        let chosen = ["repeat", "previous", "heart", "next", "shuffle", "back"];
        let stored = stored_buttons(&chosen);
        assert_eq!(stored, "previous,next,back,heart,shuffle,repeat");
        // The phone's buttonsShown: what it names, in order, the first [most].
        let phone: Vec<&str> = stored.split(',').filter(|name| BUTTONS.contains(name)).take(most).collect();
        assert_eq!(phone, ["previous", "next", "back", "heart"]);
        assert_eq!(buttons_shown(Some(&stored)).len(), chosen.len());
    }
}
