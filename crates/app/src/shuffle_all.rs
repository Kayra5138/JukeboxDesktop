//! The library's shuffle button, the window's side of it (the phone's Shuffle all in
//! LibraryScreen, and components/ShuffleSettings.tsx): over the bar of what is playing while the
//! Library tab is open (BesidePlayer, app.slint, which also says when it stands there). Clicked,
//! what it plays (everything but what is set aside, or the list chosen for it:
//! lists/shuffle_source.rs) becomes the queue, spread so that an artist does not come up twice
//! running, as the player shuffles one (spreadShuffle), from its first song. Held, or pressed
//! with the other button, a menu of everything it can play with how many songs each holds, the
//! one it plays ticked, played from there for once; at its foot a way to change what it plays.
//! A list chosen for good that is no more is everything again. Under Settings › Library, what it
//! plays and what it says.

use std::collections::HashSet;

use rusqlite::Connection;
use slint::ComponentHandle;

use crate::library::Track;
use crate::lists::auto::auto_list_track_ids;
use crate::lists::shuffle_source::{
    LABEL_SETTING, Listed, Names, SOURCE_SETTING, ShuffleLabel, ShuffleSource, shuffle_choices, shuffle_tracks, shuffle_words_for, source_name,
};
use crate::lists::{member_ids, smart, store};
use crate::next::shuffle::{artist_key, spread_shuffle};
use crate::{AppWindow, MenuItem, ShuffleAll, library, menu, places, playing, sections, settings, words};

/// Connects the button and its settings, and says what it says now.
pub fn attach(window: &AppWindow) {
    let shuffle = window.global::<ShuffleAll>();
    let weak = window.as_weak();
    shuffle.on_pressed(move || {
        if let Some(window) = weak.upgrade() {
            play(&window, wanted());
        }
    });
    let weak = window.as_weak();
    shuffle.on_asked(move |x, y| {
        if let Some(window) = weak.upgrade() {
            offer(&window, (x, y));
        }
    });
    let weak = window.as_weak();
    shuffle.on_choose_source(move || {
        if let Some(window) = weak.upgrade() {
            choose_source(&window);
        }
    });
    let weak = window.as_weak();
    shuffle.on_choose_label(move || {
        if let Some(window) = weak.upgrade() {
            choose_label(&window);
        }
    });
    show(window);
    // Its words in the language chosen; a list renamed, made or deleted names it afresh.
    let weak = window.as_weak();
    words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    let weak = window.as_weak();
    crate::lists::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
}

/// The library read again: whether there is anything to shuffle (main.rs).
pub fn library_read(window: &AppWindow) {
    show(window);
}

/// The shared database, the test's own in a test.
fn shared() -> Option<Connection> {
    crate::db::open(&settings::database()).ok()
}

/// What the button plays now (shuffleSource).
fn wanted() -> ShuffleSource {
    ShuffleSource::of_key(settings::read(SOURCE_SETTING).as_deref())
}

/// What it says now (shuffleLabel).
fn label() -> ShuffleLabel {
    ShuffleLabel::of_setting(settings::read(LABEL_SETTING).as_deref())
}

fn names() -> Names {
    Names::in_language(words::now())
}

/// The user's lists, most recently touched first (playlists).
fn listed(shared: &Connection) -> Vec<Listed> {
    store::lists(shared)
        .unwrap_or_default()
        .into_iter()
        .map(|list| Listed { id: list.id, favorites: list.favorites(), smart: list.smart(), name: list.name })
        .collect()
}

/// What a list holds and what it is called (listMemberIds), of [music] (the library's songs,
/// the tapes left out): a list that is no more is none.
fn members<'a>(shared: &'a Connection, music: &'a [Track], names: &'a Names) -> impl Fn(ShuffleSource) -> Option<(String, Vec<String>)> + 'a {
    let lists = listed(shared);
    move |source| match source {
        ShuffleSource::All => None,
        ShuffleSource::List(id) => lists.iter().find(|list| list.id == id).map(|list| (list.name.clone(), member_ids(shared, id, music))),
        ShuffleSource::Auto(id) => {
            let ids: Vec<String> = music.iter().map(|track| track.id.clone()).collect();
            let held = auto_list_track_ids(shared, id, library::now_ms(), &ids).unwrap_or_default();
            Some((source_name(source, names, &[]).unwrap_or_default(), held))
        }
    }
}

/// The ids of [music] set aside now (setAsideIdsIn).
fn aside(shared: &Connection, music: &[Track]) -> HashSet<String> {
    crate::upkeep::aside::ids_in(shared, music, &crate::upkeep::aside::rules(shared))
}

/// Says what the button says and whether there is anything for it to shuffle, and what its two
/// rows under Settings say.
fn show(window: &AppWindow) {
    let shuffle = window.global::<ShuffleAll>();
    let said = words::library();
    let names = names();
    let lists = shared().map(|shared| listed(&shared)).unwrap_or_default();
    let wanted = wanted();
    let label = label();
    let name = source_name(wanted, &names, &lists).unwrap_or_else(|| names.all.clone());
    let (shown, spoken) = shuffle_words_for(&said, wanted, &label, &name);
    shuffle.set_ready(sections::music().len() > 1);
    shuffle.set_said(shown.unwrap_or_default().into());
    shuffle.set_spoken(spoken.into());
    shuffle.set_section(said.shuffle.menu.as_str().into());
    shuffle.set_plays_title(said.shuffle.heading.as_str().into());
    shuffle.set_plays(name.into());
    shuffle.set_plays_note(words::own("shuffleNote").into());
    shuffle.set_says_title(said.shuffle.label_heading.as_str().into());
    let saying = match &label {
        ShuffleLabel::Words(own) => own.clone(),
        other => said.shuffle.label.get(other.mode()).cloned().unwrap_or_default(),
    };
    shuffle.set_says(saying.into());
}

/// [wanted] played: its songs in a new order, from the first (shuffleFrom). A list chosen for
/// good that is no more, or holds none of the library's songs now, is everything again, and
/// everything is played.
fn play(window: &AppWindow, wanted: ShuffleSource) {
    let Some(shared) = shared() else { return };
    let music = sections::music();
    let names = names();
    let root = places::root(&shared);
    let (tracks, _, gone) = shuffle_tracks(wanted, &music, &root, &names, &aside(&shared, &music), &members(&shared, &music, &names));
    if gone && wanted.key() == self::wanted().key() {
        settings::write(SOURCE_SETTING, &ShuffleSource::All.key());
        show(window);
    }
    if tracks.is_empty() {
        return;
    }
    let queue = spread_shuffle(&tracks, |track: &Track| artist_key(track.artist.as_deref()), None, &mut smart::coin());
    start(window, queue);
}

/// The queue begun: the player's, and in a test, what a test reads back.
fn start(window: &AppWindow, queue: Vec<Track>) {
    #[cfg(test)]
    STARTED.with(|started| started.borrow_mut().push(queue.iter().map(|track| track.id.clone()).collect()));
    playing::play_list(window, queue, 0);
}

#[cfg(test)]
thread_local! {
    /// Every queue a test's button began, by the ids of its songs.
    pub static STARTED: std::cell::RefCell<Vec<Vec<String>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Everything the button can play, with how many songs each holds today (shuffleChoices).
fn choices(shared: &Connection) -> Vec<crate::lists::shuffle_source::ShuffleChoice> {
    let music = sections::music();
    let names = names();
    let root = places::root(shared);
    let favorites = crate::lists::favorites_shown();
    shuffle_choices(&music, &root, &names, favorites, &listed(shared), &aside(shared, &music), &members(shared, &music, &names))
}

/// Held, or pressed with the other button: the menu of what it can play, at the pointer
/// ([at], in the window), the one it plays ticked, each played from there for once; at its foot
/// what it plays from now on (shuffleMenu).
fn offer(window: &AppWindow, at: (f32, f32)) {
    let Some(shared) = shared() else { return };
    let said = words::library();
    let chosen = wanted().key();
    let tracks = &words::common().tracks;
    let mut entries: Vec<MenuItem> = choices(&shared)
        .into_iter()
        .map(|choice| {
            // The one it plays ticked; the rest by what sort of list they are.
            let icon = if choice.key == chosen {
                "tick"
            } else {
                match choice.sort {
                    "all" => "library",
                    "smart" => "smart",
                    "auto" => "sparkle",
                    _ => "lists",
                }
            };
            MenuItem {
                key: choice.key.into(),
                label: choice.name.as_str().into(),
                short: choice.name.into(),
                icon: icon.into(),
                detail: tracks.say(choice.count as i64).into(),
                ..MenuItem::default()
            }
        })
        .collect();
    entries.push(MenuItem {
        key: "change".into(),
        label: said.shuffle.change.as_str().into(),
        short: said.shuffle.change.as_str().into(),
        icon: "pencil".into(),
        ..MenuItem::default()
    });
    let weak = window.as_weak();
    menu::plain(window, &said.shuffle.menu, "", Vec::new(), entries, at, move |key| {
        let Some(window) = weak.upgrade() else { return };
        if key == "change" {
            choose_source(&window);
        } else {
            play(&window, ShuffleSource::of_key(Some(&key)));
        }
    });
}

/// What it plays from now on, on a card of everything it can play (ShuffleSourceSheet).
fn choose_source(window: &AppWindow) {
    let Some(shared) = shared() else { return };
    let said = words::library();
    let choices = choices(&shared);
    let tracks = &words::common().tracks;
    let options: Vec<(String, String)> = choices.iter().map(|choice| (choice.name.clone(), tracks.say(choice.count as i64))).collect();
    let chosen = wanted().key();
    let at = choices.iter().position(|choice| choice.key == chosen).unwrap_or(usize::MAX);
    let weak = window.as_weak();
    menu::choose(window, &said.shuffle.heading, &words::own("shuffleNote"), &options, at, move |picked| {
        let Some(choice) = choices.get(picked) else { return };
        settings::write(SOURCE_SETTING, &choice.key);
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
}

/// What it says from now on: the name of what it plays, words of one's own (asked for), or
/// nothing beside its icon (the label's OptionSheet and TextPrompt).
fn choose_label(window: &AppWindow) {
    let said = words::library();
    const MODES: [&str; 3] = ["name", "words", "icon"];
    let options: Vec<(String, String)> = MODES.iter().map(|mode| (said.shuffle.label.get(*mode).cloned().unwrap_or_default(), String::new())).collect();
    let now = label();
    let at = MODES.iter().position(|mode| *mode == now.mode()).unwrap_or(0);
    let weak = window.as_weak();
    menu::choose(window, &said.shuffle.label_heading, "", &options, at, move |picked| {
        let Some(window) = weak.upgrade() else { return };
        match MODES.get(picked) {
            Some(&"words") => {
                let initial = if let ShuffleLabel::Words(own) = &now { own.clone() } else { String::new() };
                let said = words::library();
                let weak = window.as_weak();
                menu::prompt(&window, &said.shuffle.words_heading, &said.shuffle.words_placeholder, &initial, &crate::details::words::words().save, move |typed| {
                    let typed = typed.trim().to_string();
                    let label = if typed.is_empty() { ShuffleLabel::Name } else { ShuffleLabel::Words(typed) };
                    settings::write(LABEL_SETTING, &label.setting());
                    if let Some(window) = weak.upgrade() {
                        show(&window);
                    }
                });
            }
            Some(&"icon") => {
                settings::write(LABEL_SETTING, &ShuffleLabel::Icon.setting());
                show(&window);
            }
            Some(_) => {
                settings::write(LABEL_SETTING, &ShuffleLabel::Name.setting());
                show(&window);
            }
            None => {}
        }
    });
}

/// The words Settings searches the Library page by.
pub fn words_of() -> Vec<String> {
    let said = words::library();
    vec![said.shuffle.menu.clone(), said.shuffle.heading.clone(), said.shuffle.label_heading.clone()]
}

#[cfg(test)]
#[path = "shuffle_all_tests.rs"]
mod tests;
