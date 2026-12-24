//! The app in the tray ("closing the window shouldn't quit: stay in the tray and
//! keep playing"). Closing the window puts it away and the music goes on; the icon in the tray
//! brings it back, plays and pauses, goes on and back, turns the volume, and Quit there ends the
//! app as closing it used to (the tape kept where it is, main.rs). Settings › Player says whether
//! closing does this or quits (kept in `window.json` beside the database, the desktop's own: the
//! phone has no window to close). Without a tray to come back from, closing quits.
//!
//! A window put away is taken off the screen whole: on Wayland, which cannot hide a window,
//! Slint destroys it and its drawing surface, and on X11 it is asked to do the same
//! (SLINT_DESTROY_WINDOW_ON_HIDE, main.rs), so that nothing is drawn and the GPU's memory is let
//! go of; the memory freed with it is given back to the system (memory::give_back).
//!
//! What the menu says and what closing does are the model's (model.rs), drawn by the tray of
//! each system: the app's own StatusNotifierItem on Linux (sni.rs), Slint's SystemTrayIcon on
//! Windows and macOS (native.rs). A second start of the app is handed here (src/instance.rs).

pub mod model;
mod native;
#[cfg(target_os = "linux")]
mod sni;

use std::cell::RefCell;
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::instance::{Asked, First};
use crate::{AppWindow, InSight, Tray};
use model::{Act, Click, Closing, Item, Playing};

/// A tray that draws the model.
trait Drawn {
    fn draw(&self, items: &[Item], tooltip: &(String, String));
    /// Whether the desktop shows the icon now.
    fn shown(&self) -> bool;
}

thread_local! {
    static TRAY: RefCell<Option<Box<dyn Drawn>>> = RefCell::new(None);
    /// The song the player last told of, and what the tray last drew of it.
    static PLAYING: RefCell<Option<Playing>> = const { RefCell::new(None) };
    /// The way to continue here what a phone plays, as its line says it; none where none plays.
    static ELSEWHERE: RefCell<Option<String>> = const { RefCell::new(None) };
    static DRAWN: RefCell<Option<(Vec<Item>, (String, String))>> = const { RefCell::new(None) };
}

/// The setting's key in its file, and the file.
const KEEP_PLAYING: &str = "closeToTray";

fn settings_file() -> std::path::PathBuf {
    crate::places::database().with_file_name("window.json")
}

/// Whether closing the window keeps the app playing in the tray (the default) rather than
/// quitting.
pub fn keeps_playing() -> bool {
    std::fs::read_to_string(settings_file())
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .and_then(|kept| kept[KEEP_PLAYING].as_bool())
        .unwrap_or(true)
}

fn set_keeps_playing(on: bool) {
    let _ = crate::places::write_whole(&settings_file(), &serde_json::json!({ KEEP_PLAYING: on }).to_string());
}

/// Puts the icon in the tray (unless [testing]: a window drawn to a file or measured shows none
/// on the desktop's panel), closing the window to it, and has [first] bring the window back for
/// a second start. [apart] names a run kept in a data folder of its own, for its icon to be told
/// from the app's.
pub fn start(window: &AppWindow, testing: bool, apart: Option<String>, first: Option<First>) {
    if !testing {
        let tray = made(window, apart.as_deref());
        TRAY.with(|kept| *kept.borrow_mut() = tray);
    }
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        // As it was, before it goes (src/window_kept.rs).
        if let Some(window) = weak.upgrade() {
            crate::window_kept::keep(&window);
        }
        let closing = model::on_close(keeps_playing(), shown());
        match closing {
            Closing::Hide => {
                if let Some(window) = weak.upgrade() {
                    went_away(&window);
                }
            }
            Closing::Quit => quit(),
        }
        slint::CloseRequestResponse::HideWindow
    });
    if let Some(first) = first {
        let weak = window.as_weak();
        // The answer is given from the event loop, so that a window frozen gives none and the
        // second start opens in its place (src/instance.rs).
        let listened = first.listen(move |asked, answer| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                answer.heard();
                if let Some(window) = weak.upgrade() {
                    asked_again(&window, asked);
                }
            });
        });
        if let Err(error) = listened {
            eprintln!("a second start cannot be heard: {error}");
        }
    }
    let weak = window.as_weak();
    window.global::<Tray>().on_choose_closing(move || {
        if let Some(window) = weak.upgrade() {
            choose_closing(&window);
        }
    });
    said(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
        }
    });
    when_asked(window);
}

#[cfg(target_os = "linux")]
fn made(window: &AppWindow, apart: Option<&str>) -> Option<Box<dyn Drawn>> {
    sni::Sni::start(window, apart).map(|tray| Box::new(tray) as Box<dyn Drawn>)
}

#[cfg(not(target_os = "linux"))]
fn made(window: &AppWindow, _apart: Option<&str>) -> Option<Box<dyn Drawn>> {
    native::Native::start(window).map(|tray| Box::new(tray) as Box<dyn Drawn>)
}

/// Whether there is an icon in the tray to bring the window back from.
fn shown() -> bool {
    TRAY.with(|tray| tray.borrow().as_ref().is_some_and(|tray| tray.shown()))
}

/// The app's end, as Quit in the tray's menu or the desktop's media controls ask: the event loop
/// let go of, after which main.rs keeps the tape where it is and the tray's icon goes.
pub fn quit() {
    let _ = slint::quit_event_loop();
}

/// The tray's icon taken away, as the app ends.
pub fn end() {
    TRAY.with(|tray| tray.borrow_mut().take());
}

/// The player telling what it plays now (playing.rs), for the menu and the tooltip; drawn again
/// only where that changed.
pub fn playing_is(playing: Option<Playing>) {
    PLAYING.with(|kept| *kept.borrow_mut() = playing);
    draw();
}

/// What a phone plays, to be continued here (src/handoff.rs): its line in the menu, or none.
pub fn elsewhere_is(label: Option<String>) {
    ELSEWHERE.with(|kept| *kept.borrow_mut() = label);
    draw();
}

fn draw() {
    let words = words();
    let elsewhere = ELSEWHERE.with(|kept| kept.borrow().clone());
    let (items, tooltip) = PLAYING.with(|playing| {
        let playing = playing.borrow();
        (model::menu(playing.as_ref(), elsewhere.as_deref(), &words), model::tooltip(playing.as_ref()))
    });
    let drawn = (items, tooltip);
    if DRAWN.with(|last| last.borrow().as_ref() == Some(&drawn)) {
        return;
    }
    TRAY.with(|tray| {
        if let Some(tray) = tray.borrow().as_ref() {
            tray.draw(&drawn.0, &drawn.1);
        }
    });
    DRAWN.with(|last| *last.borrow_mut() = Some(drawn));
}

fn words() -> model::Words {
    let buttons = crate::words::buttons();
    model::Words {
        play: buttons.play,
        pause: buttons.pause,
        next: buttons.next,
        previous: buttons.previous,
        show: crate::words::own("showJukebox"),
        quit: crate::words::own("quit"),
        mini_window: crate::words::own("miniWindow"),
    }
}

/// The words of the setting in the language in use, and the menu's again.
fn said(window: &AppWindow) {
    let tray = window.global::<Tray>();
    tray.set_closing_title(crate::words::own("closingWindow").into());
    tray.set_closing_value(crate::words::own(if keeps_playing() { "keepInTray" } else { "quit" }).into());
    draw();
}

/// Settings › Player's choice of what closing the window does.
fn choose_closing(window: &AppWindow) {
    let own = crate::words::own;
    let options = [(own("keepInTray"), own("keepInTrayNote")), (own("quit"), own("quitOnCloseNote"))];
    let chosen = if keeps_playing() { 0 } else { 1 };
    let weak = window.as_weak();
    crate::menu::choose(window, &own("closingWindow"), "", &options, chosen, move |at| {
        set_keeps_playing(at == 0);
        if let Some(window) = weak.upgrade() {
            said(&window);
        }
    });
}

/// The words Settings searches the Player page by.
pub fn words_of() -> Vec<String> {
    ["closingWindow", "keepInTray", "keepInTrayNote", "quitOnCloseNote"].iter().map(|key| crate::words::own(key)).collect()
}

/// A press in the tray's menu or on the desktop's media controls (Raise, Quit). [token] is the
/// desktop's leave to bring the window to the front where it gave one.
pub fn act(window: &AppWindow, act: Act, token: Option<String>) {
    match act {
        Act::Toggle => window.invoke_toggle(),
        Act::Next => window.invoke_next(),
        Act::Previous => window.invoke_previous(),
        Act::Show => bring_back(window, token),
        Act::Quit => quit(),
        Act::Continue => crate::handoff::continue_here(window),
        Act::MiniWindow => crate::mini_window::toggle(window),
    }
}

/// A click on the icon: the window shown, or put away where it is in front already.
pub fn clicked(window: &AppWindow, token: Option<String>) {
    let visible = window.window().is_visible();
    let in_front = visible && !window.window().is_minimized() && window.window().with_winit_window(|winit| winit.has_focus()).unwrap_or(false);
    match model::on_click(visible, in_front) {
        Click::Show => bring_back(window, token),
        Click::Hide => put_away(window),
    }
}

/// The wheel over the icon turned [notches] (up is more): the app's own volume a step a notch,
/// as the wheel over the mini player turns it.
pub fn turned(notches: i32) {
    use crate::audio::volume;
    let to = model::volume_after(volume::step(), volume::STEPS, notches);
    if to != volume::step() {
        volume::set(to);
    }
}

/// The window put away into the tray, as closing it does.
fn put_away(window: &AppWindow) {
    let _ = window.hide();
    went_away(window);
}

/// The window gone: what it held given back to the system once Slint has let go of the window
/// and its surface.
fn went_away(window: &AppWindow) {
    // What moves with the music in the player stops with the window; the music goes on. So does
    // what moves by itself on the bar (its running name), which would wake the app for nothing.
    crate::face::music::put_away();
    window.global::<InSight>().set_window(false);
    slint::Timer::single_shot(Duration::from_millis(300), crate::memory::give_back);
}

/// The window shown again where it was put away, unfolded where it was folded into the taskbar,
/// and brought to the front. [token] is the desktop's leave to (Wayland's xdg-activation); a
/// window made afresh takes it from where winit reads it as it makes one, the environment.
pub fn bring_back(window: &AppWindow, token: Option<String>) {
    let shown = window.window();
    if !shown.is_visible() {
        #[cfg(target_os = "linux")]
        if let Some(token) = token.as_deref() {
            // SAFETY: on the window's thread, between events; the variable is read only by winit
            // as it makes the window, on this thread, which takes it out again at once.
            unsafe { std::env::set_var("XDG_ACTIVATION_TOKEN", token) };
        }
        let _ = window.show();
        window.global::<InSight>().set_window(true);
        crate::face::music::shown_again();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = token;
    if shown.is_minimized() {
        shown.set_minimized(false);
    }
    shown.with_winit_window(|winit| winit.focus_window());
}

/// A second start of the app, handed here: the window brought back, and a song's link it was
/// given opened (share::page); or, asked to quit (the desktop entry's Quit), the app ended as the
/// tray's Quit ends it, the window left where it is.
fn asked_again(window: &AppWindow, asked: Asked) {
    if asked.quits() {
        quit();
        return;
    }
    bring_back(window, asked.token);
    crate::share::page::open_given(window, &asked.args);
}

/// JUKEBOX_HIDDEN=<seconds>: the window closed into the tray that long after it opens, as the
/// close button would close it, and the memory of the app so put away printed three seconds
/// later before it quits: what an app left in the tray holds (scripts/memory.sh --hidden).
fn when_asked(window: &AppWindow) {
    let Some(after) = std::env::var("JUKEBOX_HIDDEN").ok().and_then(|s| s.parse::<f64>().ok()) else { return };
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_secs_f64(after), move || {
        let Some(window) = weak.upgrade() else { return };
        println!("shown: {}", crate::frames::memory());
        put_away(&window);
        slint::Timer::single_shot(Duration::from_secs(3), || {
            println!("hidden: {}", crate::frames::memory());
            quit();
        });
    });
}
