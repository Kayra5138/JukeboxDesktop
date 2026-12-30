//! Jukebox on the desktop: the window with its tabs, in the Android app's themes and
//! measures (theme/, written from its sources by scripts/export-theme.mjs). This crate is the
//! window's side of the app: the logic is jukebox_logic (src/), the window as Slint writes it
//! jukebox_ui (crates/ui).

// Windows opens a console beside a program that does not say it has a window of its own; a
// debug build keeps it, for what the app prints.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The logic (jukebox_logic, the repository's src/) and the window Slint makes (jukebox_ui,
// crates/ui) at the top of this crate, as when they were one crate: `crate::db`, `crate::Song`.
// A module of the same name here is the window's side of that module, and takes its place
// (each such module takes the logic's in with `pub use jukebox_logic::<module>::*`).
use jukebox_logic::*;
use jukebox_ui::*;

mod autoscroll;
mod backdrop;
#[cfg(test)]
mod autoscroll_tests;
mod backup;
mod artist_tab;
mod columns;
mod cover_sky;
mod details;
mod discover;
mod face;
mod flow;
mod fun;
#[cfg(test)]
mod folder_tree_window_tests;
mod frames;
mod handoff;
mod heard;
mod hooks;
mod carry;
mod dropped;
mod album_menu;
mod album_rest;
mod artist_map;
mod table;
mod keys;
mod player_side;
mod queue_keys;
mod mini_window;
mod models;
mod queue_choice;
mod notify;
mod window_kept;
mod winit_events;
mod zoom;
mod kept_queue;
mod trimming;
mod listen;
mod linked;
mod lists;
mod lookup;
mod look;
mod lyrics;
mod menu;
mod mini;
mod next;
mod notice;
mod tabs;
#[cfg(test)]
mod tabs_tests;
#[cfg(test)]
mod prompt_tests;
mod pick;
mod rain;
mod placeholder;
mod player_panel;
mod playing;
#[cfg(test)]
mod presses_tests;
#[cfg(test)]
mod gestures_tests;
mod quick;
mod recap;
mod sections;
mod selection;
mod settings;
mod shelves;
mod share;
mod shuffle_all;
mod snapshot;
mod songs;
mod stalls;
mod sound;
mod stats;
mod sync;
mod tapes;
mod theme;
mod together;
#[cfg(test)]
mod transport_tests;
mod tray;
mod upkeep;
mod words;
mod youtube;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use frames::Frames;
use theme::Themes;

fn main() -> Result<(), slint::PlatformError> {
    // What the logic asks of the window, handed in before anything can ask it (src/hook.rs).
    hooks::connect();
    // Memory freed is given back as it is freed, not kept for later (src/memory.rs).
    memory::give_back_as_freed();
    // A window closed into the tray is taken away whole, its drawing surface with it, as Wayland
    // always does with a window hidden (src/tray): on X11 too, where Slint would otherwise only
    // unmap it and keep the surface. Not on Windows, whose media controls belong to the window.
    #[cfg(target_os = "linux")]
    // SAFETY: the first thing the app does, before any thread of its own or Slint's is started.
    unsafe {
        std::env::set_var("SLINT_DESTROY_WINDOW_ON_HIDE", "1");
    }
    // Skia draws the glass's blur and lens; SLINT_BACKEND still chooses another, to compare.
    if std::env::var_os("SLINT_BACKEND").is_none() {
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("skia".into())
            .select()?;
    }
    // A window opened to be measured or drawn to a file says so by its name, for the desktop to
    // put it out of the way (a KWin rule sends `jukebox-desktop-test` to the second desktop,
    // unfocused: "not in front of me").
    // Frames are measured only where they are drawn: JUKEBOX_VISIBLE=1 keeps a measuring window
    // on the screen (KWin draws nothing for a window on a desktop not shown).
    let testing = ["JUKEBOX_SNAPSHOT", "JUKEBOX_BENCH", "JUKEBOX_HIDDEN"].iter().any(|v| std::env::var_os(v).is_some());
    // JUKEBOX_TEST_WINDOW=1 does the same for a run that is otherwise the app's own, its tray and
    // all: trying the tray out of the way.
    let out_of_the_way = (testing && std::env::var_os("JUKEBOX_VISIBLE").is_none()) || std::env::var_os("JUKEBOX_TEST_WINDOW").is_some();
    slint::set_xdg_app_id(if out_of_the_way { "jukebox-desktop-test" } else { "jukebox-desktop" })?;
    // One app at a time for its data: a second start shows the first, handing it a song's link
    // it was given, and ends (src/instance.rs). A window drawn to a file or measured is a run of
    // its own beside whatever else is open.
    // Asked to quit (the desktop entry's Quit, `jukebox-desktop --quit`), it hands that to the one
    // running and ends, and starts nothing where none runs.
    let asked = instance::Asked::now();
    let first = if testing {
        None
    } else {
        match instance::claim(&places::data(), &asked) {
            Ok(instance::Start::Handed) => return Ok(()),
            Ok(instance::Start::First(_)) if asked.quits() => return Ok(()),
            Ok(instance::Start::First(first)) => Some(first),
            Err(error) => {
                eprintln!("the running Jukebox could not be asked to show itself: {error}");
                if asked.quits() {
                    return Ok(());
                }
                None
            }
        }
    };
    // JUKEBOX_IMPORT=<backup.zip> brings a backup in before the window opens, the music
    // folder read first so that its songs are found: for a data folder of one's own
    // (JUKEBOX_DATA_DIR) to be filled with real listening, as when working on Stats or Lists.
    if let Some(file) = std::env::var_os("JUKEBOX_IMPORT") {
        import_first(std::path::Path::new(&file));
    }
    // JUKEBOX_EXPORT=<file> writes everything out there as Export everything does, after the
    // import above if there is one: for a backup of a data folder of one's own to be carried to
    // the phone, or read by its code (scripts/check-backup.mjs).
    if let Some(file) = std::env::var_os("JUKEBOX_EXPORT") {
        match backup::export::export_from_places(std::path::Path::new(&file)) {
            Ok(document) => eprintln!("export: {} songs described", document["tracks"].as_array().map_or(0, Vec::len)),
            Err(error) => eprintln!("export: {error}"),
        }
    }
    // The language: chosen in Settings, else the system's (JUKEBOX_LANGUAGE=<tag> for pictures).
    words::start();
    let window = AppWindow::new()?;
    // The library, or JUKEBOX_PLACEHOLDER=1's two thousand made-up songs, the same every time,
    // for measuring frames and drawing pictures of the window that do not change with the music.
    // The bar of what is playing pulled and dragged as the phone's is swiped, before the player
    // first tells it the songs either side of the one shown.
    mini::bar::connect(&window);
    mini::hold::connect(&window);
    // JUKEBOX_PLAY's wait for the library, kept as long as the window is open.
    let mut _played = None;
    if std::env::var_os("JUKEBOX_PLACEHOLDER").is_some() {
        let made_up = placeholder::songs();
        window.set_songs(ModelRc::new(VecModel::from(made_up.clone())));
        sections::show_placeholder(&window, made_up);
        lists::attach(&window, Rc::new(songs::Covers::new(playing::cache_folder())));
    } else {
        // The first seconds watched for pauses (stalls.rs).
        stalls::watch();
        // The clock what moves on and on is stepped by (ui/moments.slint `Pacing`): the time since
        // the app opened, not the window's animation clock.
        let opened = std::time::Instant::now();
        window.global::<Pacing>().on_clock(move || opened.elapsed().as_millis() as i64);
        // Another step for what moves on and on, to measure.
        if let Some(ms) = std::env::var("JUKEBOX_PACE").ok().and_then(|ms| ms.parse::<i64>().ok()) {
            window.global::<Pacing>().set_step(ms);
        }
        let rows = stalls::timed("library shown", || songs::show(&window));
        let page = stalls::timed("sections shown", || sections::show(&window, rows.clone()));
        lists::attach(&window, rows.covers());
        rows.on_read(|| stalls::timed("lists read", lists::library_read));
        rows.on_read(|| stalls::timed("discover read", discover::engine::library_read));
        details::attach(&window, rows.clone());
        tapes::marks::attach(&window, rows.clone());
        tapes::feeds::attach(&window, rows.clone());
        // What is chosen let go of where it has gone, and a shared song looked for again, as the
        // library is read again.
        let weak = window.as_weak();
        rows.on_read(move || {
            if let Some(window) = weak.upgrade() {
                selection::library::library_read(&window);
                share::page::library_read(&window);
                shuffle_all::library_read(&window);
            }
        });
        selection::library::attach(&window);
        let kept_rows = rows.clone();
        playing::start(&window, rows, page);
        // The queue left as the window last closed, put back; kept as it plays. Never for a
        // window drawn to a file or measured, which leaves the queue kept as it was.
        if !testing {
            kept_queue::attach(&window, kept_rows);
        }
        _played = playing::when_asked(&window);
    }
    backup::attach(&window);
    // Settings › Sync: listening for a paired phone (src/sync).
    handoff::attach(&window);
    sync::attach(&window, testing);
    menu::attach(&window);
    trimming::attach(&window);
    keys::attach(&window);
    // The mouse's back button, as Escape.
    winit_events::mouse_back(&window);
    winit_events::control_holds_autoscroll(&window);
    // Songs dropped on the window from a file manager (src/dropped.rs).
    dropped::attach(&window);
    // A song carried by Ctrl and a drag to the player or a list (src/carry.rs).
    carry::attach(&window);
    // Songs of the queue chosen together (src/queue_choice.rs).
    queue_choice::attach(&window);
    // The window as the player alone, over every other (src/mini_window.rs).
    mini_window::attach(&window);
    // Keep and let go beside the name of what plays (src/player_side.rs).
    player_side::attach(&window);
    // Notices of new songs and the downloads on the task bar (src/notify.rs).
    if !testing {
        notify::attach(&window);
    }
    youtube::button::attach(&window);
    autoscroll::attach(&window);
    // The library's Shuffle all over the bar of what is playing, and its rows in Settings.
    shuffle_all::attach(&window);
    fun::attach(&window);
    notice::attach(&window);
    tabs::attach(&window);
    columns::attach(&window);
    artist_tab::attach(&window);
    quick::attach(&window);
    flow::front::attach(&window);
    stats::attach(&window);
    recap::page::attach(&window);
    lyrics::attach(&window);

    // The look: the theme, the corners, the bars, the rows, the decoration held still, as
    // Settings › Look keeps them (src/look).
    let themes = Rc::new(Themes::load());
    look::connect(&window, themes.clone());
    settings::connect(&window, themes);
    upkeep::pages::attach(&window);
    lookup::attach(&window);
    youtube::page::attach(&window);
    listen::attach(&window);
    discover::page::attach(&window);
    heard::attach(&window);
    sound::connect(&window);
    next::pages::connect(&window);
    tapes::pages::connect(&window);
    album_rest::connect(&window);
    table::attach(&window);
    artist_map::connect(&window);
    player_panel::connect(&window);
    face::connect(&window);
    // The window's own words, in the language in use and again in one chosen (each part of the
    // window above asks to be told for its own).
    words::show(&window);
    let weak = window.as_weak();
    words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            words::show(&window);
        }
    });

    // JUKEBOX_TAB=<0–4> opens another tab, for pictures of it (4 is Search, third on the rail).
    if let Some(tab) = std::env::var("JUKEBOX_TAB").ok().and_then(|s| s.parse().ok()) {
        window.set_tab(tab);
    }
    // JUKEBOX_MINI=1 starts in the mini mode, for pictures of it (the size JUKEBOX_SNAPSHOT_SIZE).
    if std::env::var_os("JUKEBOX_MINI").is_some() {
        window.set_mini_mode(true);
    }
    // JUKEBOX_PLAYER=1 starts with the player open, for pictures of it.
    if std::env::var_os("JUKEBOX_PLAYER").is_some() {
        window.set_player_open(true);
    }
    // JUKEBOX_LYRICS=1 starts with the player's words shown in place of the songs to come.
    if std::env::var_os("JUKEBOX_LYRICS").is_some() {
        window.global::<Lyrics>().invoke_show(true);
    }
    // Opened as it was left (src/window_kept.rs), the first time filling the screen
    // (three columns want the room); a window drawn to a file or measured keeps the size it
    // is given, or fills the screen where asked (JUKEBOX_MAXIMIZED).
    if !testing {
        window_kept::open(&window);
    } else if std::env::var("JUKEBOX_MAXIMIZED").is_ok() {
        window.window().set_maximized(true);
    }

    let frames = Rc::new(RefCell::new(Frames::default()));
    frames::watch_frames(&window, frames.clone());
    let shown = window.as_weak();
    let shown_frames = frames.clone();
    let ticker = slint::Timer::default();
    ticker.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
        if let Some(window) = shown.upgrade() {
            let summary = shown_frames.borrow_mut().take_second();
            window.set_stats(summary.into());
        }
    });
    // JUKEBOX_BENCH=<seconds> scrolls the library steadily for that long, prints what the
    // frames took and quits: the same run on every renderer, to compare them.
    let bench = std::env::var("JUKEBOX_BENCH").ok().and_then(|s| s.parse::<f64>().ok());
    let _scroller = bench.map(|seconds| frames::scroll_for(&window, frames.clone(), seconds));

    let _menu = menu::when_asked(&window);
    let _choice = next::pages::when_asked(&window);
    tapes::marks::when_asked(&window);
    mini::bar::when_asked(&window);
    let _import = backup::when_asked(&window);
    // The page a song's link opens on: pasted onto the window, or named as the app starts
    // (`jukebox-desktop <link>`).
    share::page::attach(&window);
    share::page::open_from_arguments(&window);
    // The tray, closing the window into it, and a second start shown this window (src/tray).
    let apart = std::env::var_os("JUKEBOX_DATA_DIR")
        .and_then(|folder| std::path::Path::new(&folder).file_name().map(|name| name.to_string_lossy().into_owned()));
    tray::start(&window, testing, apart, first);
    let _selecting = selection::library::when_asked(&window);
    // The rain on Rainy glass's pane, while the theme is in use (src/rain).
    // The theme's photograph cut again to the window's size (src/backdrop).
    let _backdrop = backdrop::watch(&window);
    let _rain = rain::start(&window, frames.clone());
    // Cover glass's beams and ribbons drawn again to the window's size (src/cover_sky).
    let _sky = cover_sky::watch(&window);
    let _snapshot = snapshot::when_asked(&window);

    // The loop goes on with the window closed into the tray, until the app is quit (src/tray).
    window.show()?;
    // Larger or smaller as chosen, now that the window has the system's scale (src/zoom.rs).
    if !testing {
        zoom::attach(&window);
    }
    let ran = slint::run_event_loop_until_quit();
    window_kept::keep(&window);
    let _ = window.hide();
    // The queue kept as it stands, a tape playing where it is, as the app closes, and the tray's
    // icon taken away.
    if !testing {
        kept_queue::keep();
    }
    playing::stop();
    sync::stop();
    tray::end();
    ran
}


/// Reads the music folder, then brings the backup [file] in (JUKEBOX_IMPORT), saying what came
/// of it.
fn import_first(file: &std::path::Path) {
    let read = (|| -> rusqlite::Result<()> {
        let shared = db::open(&places::database())?;
        let mut cache = library::Cache::open(&places::library_cache())?;
        scan::scan(&places::music(&shared), &places::home(), &shared, &mut cache)?;
        Ok(())
    })();
    if let Err(error) = read {
        eprintln!("the library could not be read before the import: {error}");
    }
    match backup::import_into_places(file) {
        Ok(outcome) => eprintln!("import: {}", backup::told(&outcome)),
        Err(refused) => eprintln!("import refused: {refused}"),
    }
}
