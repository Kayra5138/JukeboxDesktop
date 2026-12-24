//! The desktop told of the app: a song that begins while the window is not
//! in front said in a notice of the system's (freedesktop Notifications), with the way on to the
//! next, the last one's place taken by each new one; and the downloads' progress on the app's
//! button in the task bar (the LauncherEntry signal KDE's and others' task managers read). One
//! connection to the session's bus, on a thread of its own; the window's thread only asks.
//! Linux alone: elsewhere none of it is.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use slint::ComponentHandle;

use crate::library::Track;
use crate::{AppWindow, Tray, settings};

/// Whether songs are said as they begin (Settings › Player), on unless turned off.
pub const KEY: &str = "desktop:songNotices";

/// What the bus's thread is asked.
enum Ask {
    /// A song begun: its name, who it is by (and its record), its small cover's file, and the
    /// word on the button to the next.
    Song { title: String, body: String, cover: Option<String>, next: String },
    /// The downloads' share done, none where nothing is coming.
    Progress(Option<f64>),
}

thread_local! {
    static ASKS: RefCell<Option<Sender<Ask>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
    /// The song last said, or seen begin with the window in front: never said twice.
    static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
    static SHOWN_PROGRESS: Cell<Option<u32>> = const { Cell::new(None) };
}

pub fn wanted() -> bool {
    settings::read(KEY).as_deref() != Some("false")
}

pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    let tray = window.global::<Tray>();
    tray.set_notices_title(crate::words::own("songNotices").into());
    tray.set_notices_note(crate::words::own("songNoticesNote").into());
    tray.set_notices_on(wanted());
    tray.on_notices_turned(|on| settings::write(KEY, if on { "true" } else { "false" }));
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            let tray = window.global::<Tray>();
            tray.set_notices_title(crate::words::own("songNotices").into());
            tray.set_notices_note(crate::words::own("songNoticesNote").into());
        }
    });
    #[cfg(target_os = "linux")]
    {
        let (asks, asked) = channel();
        if std::thread::Builder::new().name("notices".into()).spawn(move || bus(asked)).is_ok() {
            ASKS.with(|kept| *kept.borrow_mut() = Some(asks));
        }
    }
}

fn ask(asked: Ask) {
    ASKS.with(|asks| {
        if let Some(asks) = asks.borrow().as_ref() {
            let _ = asks.send(asked);
        }
    });
}

/// What plays now, told by the player as it is shown: a song newly begun said where the window
/// is not in front (hidden in the tray, minimized, another window over it) and songs are said.
pub fn playing(window: &AppWindow, track: Option<&Track>, on: bool, cover: Option<String>) {
    let Some(track) = track.filter(|_| on) else { return };
    let new = LAST.with(|last| last.borrow().as_deref() != Some(track.id.as_str()));
    if !new {
        return;
    }
    LAST.with(|last| *last.borrow_mut() = Some(track.id.clone()));
    if !wanted() || in_front(window) {
        return;
    }
    let body = match (&track.artist, &track.album) {
        (Some(artist), Some(album)) => format!("{artist} — {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => String::new(),
    };
    let next = window.global::<crate::Words>().get_say().next.to_string();
    ask(Ask::Song { title: track.title.clone(), body, cover, next });
}

fn in_front(window: &AppWindow) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    let shown = window.window();
    shown.is_visible() && !shown.is_minimized() && shown.with_winit_window(|winit| winit.has_focus()).unwrap_or(false)
}

/// The downloads' share done on the task bar's button, a whole hundredth at a time; none, gone.
pub fn progress(share: Option<f64>) {
    let hundredths = share.map(|share| (share.clamp(0., 1.) * 100.).round() as u32);
    if SHOWN_PROGRESS.with(|shown| shown.replace(hundredths)) != hundredths {
        ask(Ask::Progress(share));
    }
}

/// The notice's button pressed: on to the next, on the window's thread.
fn next_pressed() {
    let _ = slint::invoke_from_event_loop(|| {
        if let Some(window) = WINDOW.with(|kept| kept.borrow().as_ref().and_then(|weak| weak.upgrade())) {
            window.invoke_next();
        }
    });
}

#[cfg(target_os = "linux")]
fn bus(asked: Receiver<Ask>) {
    use dbus::arg::{PropMap, Variant};
    use dbus::blocking::Connection;
    use dbus::message::{MatchRule, Message};

    let Ok(bus) = Connection::new_session() else { return };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    // The notice last put up, which the next takes the place of, and whose button is heard.
    let said = Arc::new(AtomicU32::new(0));
    let heard = said.clone();
    let rule = MatchRule::new_signal("org.freedesktop.Notifications", "ActionInvoked");
    let _ = bus.add_match(rule, move |(id, action): (u32, String), _, _| {
        if id == heard.load(Ordering::Relaxed) && action == "next" {
            next_pressed();
        }
        true
    });
    let notices = bus.with_proxy("org.freedesktop.Notifications", "/org/freedesktop/Notifications", Duration::from_secs(2));
    loop {
        let _ = bus.process(Duration::from_millis(200));
        loop {
            match asked.try_recv() {
                Ok(Ask::Song { title, body, cover, next }) => {
                    let mut hints = PropMap::new();
                    hints.insert("desktop-entry".into(), Variant(Box::new("jukebox-desktop".to_string())));
                    hints.insert("transient".into(), Variant(Box::new(true)));
                    if let Some(cover) = &cover {
                        hints.insert("image-path".into(), Variant(Box::new(cover.clone())));
                    }
                    let actions = vec!["next".to_string(), next];
                    let icon = cover.unwrap_or_else(|| "jukebox-desktop".into());
                    let replaced: Result<(u32,), _> = notices.method_call(
                        "org.freedesktop.Notifications",
                        "Notify",
                        ("Jukebox", said.load(Ordering::Relaxed), icon, title, body, actions, hints, -1i32),
                    );
                    if let Ok((id,)) = replaced {
                        said.store(id, Ordering::Relaxed);
                    }
                }
                Ok(Ask::Progress(share)) => {
                    let mut props = PropMap::new();
                    props.insert("progress".into(), Variant(Box::new(share.unwrap_or(0.))));
                    props.insert("progress-visible".into(), Variant(Box::new(share.is_some())));
                    if let Ok(signal) = Message::new_signal("/com/canonical/unity/launcherentry/jukebox", "com.canonical.Unity.LauncherEntry", "Update") {
                        let _ = bus.channel().send(signal.append2("application://jukebox-desktop.desktop", props));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn bus(_: Receiver<Ask>) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song is said once as it begins, not again as the player is shown again, nor while it
    /// is paused; the next song is; turned off, none is. The task bar's share is sent only as it
    /// changes by a hundredth.
    #[test]
    fn each_song_is_said_once() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(1);
        let (asks, asked) = channel();
        ASKS.with(|kept| *kept.borrow_mut() = Some(asks));
        let song = |id: &str| Track { id: id.into(), title: format!("Song {id}"), artist: Some("Nobody Real".into()), ..Track::default() };
        let said = || asked.try_iter().filter(|ask| matches!(ask, Ask::Song { .. })).count();
        playing(&window, Some(&song("a")), false, None);
        assert_eq!(said(), 0, "paused, nothing");
        playing(&window, Some(&song("a")), true, None);
        playing(&window, Some(&song("a")), true, None);
        assert_eq!(said(), 1);
        playing(&window, Some(&song("b")), true, None);
        assert_eq!(said(), 1);
        settings::write(KEY, "false");
        playing(&window, Some(&song("c")), true, None);
        assert_eq!(said(), 0, "turned off");

        progress(Some(0.501));
        progress(Some(0.503));
        progress(None);
        let shares: Vec<Option<f64>> = asked.try_iter().filter_map(|ask| if let Ask::Progress(share) = ask { Some(share) } else { None }).collect();
        assert_eq!(shares, [Some(0.501), None]);
    }
}
