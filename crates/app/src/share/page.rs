//! The page a song's link opens on (the phone's SharedSongPage and SharedText): a link of the
//! app's own, or a song's on YouTube Music or Spotify, found among whatever words came with it.
//! A desktop is given one by pasting it onto the window (Ctrl+V anywhere but in a box being typed
//! in) or by naming it as the app starts (`jukebox-desktop <link>`). The page is that of the tab it
//! was opened in, as a song's details are, until it is left.
//!
//! The song at its head; where the library has it (matchesOf), played from there or put at the
//! end of the queue, and whether the library's is another cut of it is said under; where it has
//! not, that is said. Nothing plays by itself: a link is from anyone, and the likeness may be
//! wrong. Listening from YouTube and fetching it into the library are the phone's Discover's,
//! which the desktop has not yet.

use std::cell::RefCell;

use serde::Deserialize;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use super::foreign::{self, ForeignLink};
use super::{Likeness, SharedSong, matches_of, song_of_link};
use crate::library::{self, Track};
use crate::playing::{self, Place};
use crate::{AppWindow, Opened, Shared, notice};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    title: String,
    unreadable: String,
    no_song_link: String,
    only_songs: String,
    not_reached: String,
    in_library: String,
    other_cut: String,
    not_in_library: String,
    queue: String,
    download: String,
    retry: String,
}

fn words() -> std::sync::Arc<Words> {
    crate::words::part("shared")
}

/// What the page is open for: the song a link says, or the link of theirs being asked about (and
/// how many times it has been asked, so that an answer to an asking given up is not shown).
#[derive(Default)]
struct Open {
    song: Option<SharedSong>,
    foreign: Option<ForeignLink>,
    tries: u32,
    /// Why there is no song, where there is none: the words, and whether asking again may help.
    problem: Option<(String, bool)>,
    found: Option<Track>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

/// What [text] is, as a share of words to the phone is read (SharedText): a song's link of the
/// app's own among its words, else one of YouTube's or Spotify's.
enum Read {
    Own(SharedSong),
    Foreign(ForeignLink),
    Nothing,
}

fn read(text: &str) -> Read {
    if let Some(song) = text.split_whitespace().find_map(song_of_link) {
        return Read::Own(song);
    }
    match foreign::foreign_link_in(text).and_then(foreign::foreign_link) {
        Some(link) => Read::Foreign(link),
        None => Read::Nothing,
    }
}

/// Whether [text] has a song's link in it that the page would open.
pub fn has_link(text: &str) -> bool {
    !matches!(read(text), Read::Nothing)
}

/// Opens the page for the link in [text] over the tab shown; where there is none, says so and
/// opens nothing (noSongLink).
pub fn open(window: &AppWindow, text: &str) {
    let open = match read(text) {
        Read::Own(song) => Open { song: Some(song), ..Open::default() },
        Read::Foreign(ForeignLink::Unsupported { service }) => {
            let said = crate::words::put(&words().only_songs, &[("service", service)]);
            Open { problem: Some((said, false)), ..Open::default() }
        }
        Read::Foreign(link) => Open { foreign: Some(link), ..Open::default() },
        Read::Nothing => {
            notice::tell(window, &words().no_song_link, true);
            return;
        }
    };
    // Over whatever was open in the tab: the details' own question is theirs, and they wait.
    window.set_player_open(false);
    let shared = window.global::<Shared>();
    shared.set_tab(window.get_tab());
    shared.set_shown(true);
    let asks = open.foreign.is_some();
    OPEN.with(|kept| *kept.borrow_mut() = Some(open));
    if asks {
        ask(window);
    }
    show(window);
}

/// Asks YouTube or Spotify which song the link is to, on a thread of its own.
fn ask(window: &AppWindow) {
    let Some((link, tries)) = OPEN.with(|kept| kept.borrow().as_ref().and_then(|open| Some((open.foreign.clone()?, open.tries)))) else { return };
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let answer = foreign::song_of_foreign(&link);
        let _ = slint::invoke_from_event_loop(move || {
            let still = OPEN.with(|kept| {
                let mut kept = kept.borrow_mut();
                let Some(open) = kept.as_mut().filter(|open| open.foreign.as_ref() == Some(&link) && open.tries == tries) else { return false };
                match answer {
                    Ok(Some(song)) => open.song = Some(song),
                    Ok(None) => open.problem = Some((words().unreadable.clone(), false)),
                    Err(_) => open.problem = Some((crate::words::put(&words().not_reached, &[("service", link.service())]), true)),
                }
                true
            });
            if let (true, Some(window)) = (still, weak.upgrade()) {
                show(&window);
            }
        });
    });
}

/// The library's songs, the tapes left out: a recording of somebody's own is nobody's shared song.
fn music() -> Vec<Track> {
    let (library, root) = crate::songs::library();
    library.into_iter().filter(|track| !library::is_tape(&track.folder, &root)).collect()
}

/// The page as it stands: the song and whether the library has it, or why there is none.
fn show(window: &AppWindow) {
    let words = words();
    let shared = window.global::<Shared>();
    shared.set_kind(words.title.as_str().into());
    shared.set_queue_said(words.queue.as_str().into());
    let music = music();
    let state = OPEN.with(|kept| {
        let mut kept = kept.borrow_mut();
        let open = kept.as_mut()?;
        let found = open.song.as_ref().and_then(|song| matches_of(song, &music).first().map(|(track, likeness)| ((*track).clone(), *likeness)));
        open.found = found.as_ref().map(|(track, _)| track.clone());
        Some((open.song.clone(), found, open.problem.clone(), open.foreign.is_some()))
    });
    let Some((song, found, problem, foreign)) = state else { return };
    let reading = song.is_none() && problem.is_none() && foreign;
    shared.set_reading(reading);
    let (problem, again) = problem.filter(|_| song.is_none()).unwrap_or_default();
    shared.set_problem(problem.into());
    shared.set_retry(if again { words.retry.as_str().into() } else { "".into() });
    let Some(song) = song else {
        shared.set_head(Opened::default());
        shared.set_found(false);
        shared.set_note("".into());
        return;
    };
    // Who it is by, then its record and its length (the phone's lines).
    let length = song.duration_sec.map(|seconds| crate::mini::pull::duration_label(Some(seconds))).unwrap_or_default();
    let second: Vec<&str> = [song.album.as_deref().unwrap_or(""), length.as_str()].into_iter().filter(|part| !part.is_empty()).collect();
    let cover = match &found {
        Some((track, _)) => crate::sections::song_of(track).cover,
        None => sleeve(&song),
    };
    shared.set_head(Opened {
        open: true,
        kind: words.title.as_str().into(),
        title: song.title.as_str().into(),
        line: song.artist.clone().unwrap_or_default().into(),
        hint: second.join(" · ").into(),
        cover,
        shuffles: false,
    });
    shared.set_found(found.is_some());
    let note = match &found {
        Some((_, Likeness::Same)) => words.in_library.clone(),
        Some((track, Likeness::Version)) => {
            crate::words::put(&words.other_cut, &[("length", &crate::mini::pull::duration_label(Some(track.duration_sec)))])
        }
        None => words.not_in_library.clone(),
    };
    shared.set_note(note.into());
    // Not in the library: looked for on YouTube in the Search tab, to be fetched from there (the
    // phone's Download on this page, which finds the video by the song's name).
    let (link, enabled) = match (&found, &song.artist) {
        (None, Some(_)) => (words.download.clone(), true),
        _ => (String::new(), false),
    };
    shared.set_link(link.into());
    shared.set_link_enabled(enabled);
}

/// The paper sleeve a song known only by its name has (standInForSong), as large as a page's head
/// draws a cover.
fn sleeve(song: &SharedSong) -> Image {
    let picture = crate::covers::sleeve_of_song(&song.title, song.artist.as_deref(), SLEEVE).to_rgba8();
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(picture.as_raw(), picture.width(), picture.height()))
}

/// The sleeve's side in pixels: a page's head cover (96) on a screen of twice the pixels.
const SLEEVE: u32 = 192;

/// The library has been read again: what it has of the song shown is looked for again.
pub fn library_read(window: &AppWindow) {
    if OPEN.with(|kept| kept.borrow().is_some()) {
        show(window);
    }
}

fn close(window: &AppWindow) {
    OPEN.with(|kept| *kept.borrow_mut() = None);
    window.global::<Shared>().set_shown(false);
}

/// Connects the page's buttons, and Ctrl+V on the window (`pasted`).
pub fn attach(window: &AppWindow) {
    let shared = window.global::<Shared>();
    let weak = window.as_weak();
    shared.on_back(move || {
        if let Some(window) = weak.upgrade() {
            close(&window);
        }
    });
    let found = || OPEN.with(|kept| kept.borrow().as_ref().and_then(|open| open.found.clone()));
    let weak = window.as_weak();
    shared.on_play(move || {
        if let (Some(window), Some(track)) = (weak.upgrade(), found()) {
            playing::play_list(&window, vec![track], 0);
        }
    });
    let weak = window.as_weak();
    shared.on_queue(move || {
        if let (Some(window), Some(track)) = (weak.upgrade(), found()) {
            playing::insert(&window, track, Place::End);
        }
    });
    let weak = window.as_weak();
    shared.on_download(move || {
        let Some(window) = weak.upgrade() else { return };
        let asked = OPEN.with(|kept| kept.borrow().as_ref().and_then(|open| open.song.clone()));
        let Some(song) = asked else { return };
        let words = [song.artist.clone().unwrap_or_default(), song.title.clone()].join(" ");
        close(&window);
        crate::youtube::page::search_for(&window, words.trim());
    });
    let weak = window.as_weak();
    shared.on_retried(move || {
        let Some(window) = weak.upgrade() else { return };
        OPEN.with(|kept| {
            if let Some(open) = kept.borrow_mut().as_mut() {
                open.tries += 1;
                open.problem = None;
            }
        });
        ask(&window);
        show(&window);
    });
    let weak = window.as_weak();
    window.on_pasted(move || {
        let Some(window) = weak.upgrade() else { return };
        if let Some(text) = super::paste() {
            open(&window, &text);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            if OPEN.with(|kept| kept.borrow().is_some()) {
                show(&window);
            }
        }
    });
}

/// A link named as the app starts (`jukebox-desktop <link>`), opened once the window is up.
pub fn open_from_arguments(window: &AppWindow) {
    let given: Vec<String> = std::env::args().skip(1).collect();
    open_given(window, &given);
}

/// The page for a link among [given], what an app was started with: this one, or a second start
/// handed to this one (src/instance.rs); nothing where there is none.
pub fn open_given(window: &AppWindow, given: &[String]) {
    let text = given.join(" ");
    if has_link(&text) {
        open(window, &text);
    }
}
