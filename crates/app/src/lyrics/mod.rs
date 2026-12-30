//! The words of the song the player shows, as the phone has them (src/lib/lyrics/useLyrics.ts):
//! words somebody chose win; then words in the file itself and a `.lrc` beside it, looked at
//! every time a song is shown, being cheap and how a `.lrc` copied in yesterday comes to replace
//! what LRCLIB said last month; then LRCLIB, asked once and kept, a miss for a month and a
//! failure to reach it for an hour. All of it is kept in the shared database as the phone keeps
//! it (store.rs), and asked only while the words are shown, as on the phone.
//!
//! The deciding is ported from the phone file for file and held to its answers (data/lyrics.json):
//! lrc.rs, local.rs, decode.rs, offset.rs, lrclib.rs; the reading of a file's tags (embedded.rs)
//! is the phone's native reader, with lofty for TagLib; all of that is jukebox_logic's lyrics. This
//! is the window's side, the errands: a thread for each song shown, what it finds handed to the
//! window, the line sung worked out as the song goes.

pub(crate) mod folders;
pub mod translate;

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::library::Track;
use crate::{AppWindow, Lyrics as LyricsGlobal, LyricsShape};
pub use jukebox_logic::lyrics::*;
use lrc::LyricLine;

/// What the window shows of the words, kept here for the line sung and the press on a line.
#[derive(Default)]
struct Shown {
    /// The song asked about, and which asking it was.
    track: Option<String>,
    asking: u64,
    lines: Vec<LyricLine>,
    /// The words last shown, timed or plain: new ones start at the top.
    words: Option<(String, Option<String>)>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
    /// The words last read and the song they are of, for the lyrics button's run of presses,
    /// which closes them again as often as it opens them (crate::fun).
    static HEARD: RefCell<Option<(String, local::Lyrics)>> = const { RefCell::new(None) };
}

/// The words last read for [track], if they are its.
pub fn heard(track: &str) -> Option<local::Lyrics> {
    HEARD.with(|heard| heard.borrow().as_ref().filter(|(id, _)| id == track).map(|(_, lyrics)| lyrics.clone()))
}

/// The player's words: the line sung, a press on a line going there in the song, the button
/// that shows them; and Settings' row for the folders of `.lrc` files.
pub fn attach(window: &AppWindow) {
    translate::attach(window);
    folders::attach(window);
    // In a language chosen, the words shown again, for where they came from to be said in it
    // (kept by the song, they are read back rather than looked for again).
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        let Some(window) = weak.upgrade() else { return };
        SHOWN.with(|shown| shown.borrow_mut().track = None);
        let track = PENDING.with(|pending| pending.borrow().clone());
        showing(&window, track.as_ref());
    });
    let lyrics = window.global::<LyricsGlobal>();
    lyrics.on_line_at(|at, _words| {
        SHOWN.with(|shown| lrc::line_at(&shown.borrow().lines, f64::from(at)).map_or(-1, |line| line as i32))
    });
    let weak = window.as_weak();
    lyrics.on_seek(move |line| {
        let Some(window) = weak.upgrade() else { return };
        let at = SHOWN.with(|shown| shown.borrow().lines.get(line.max(0) as usize).map(|line| line.at));
        if let Some(at) = at {
            let lyrics = window.global::<LyricsGlobal>();
            window.invoke_seek((at + f64::from(lyrics.get_offset() - lyrics.get_from())) as f32);
        }
    });
    let weak = window.as_weak();
    lyrics.on_show(move |on| {
        let Some(window) = weak.upgrade() else { return };
        window.global::<LyricsGlobal>().set_shown(on);
        let track = PENDING.with(|pending| pending.borrow().clone());
        showing(&window, track.as_ref());
    });
}

thread_local! {
    /// The song the player shows, kept for when the words are asked for after it came.
    static PENDING: RefCell<Option<Track>> = const { RefCell::new(None) };
}

/// The words kept for [track] were changed elsewhere (its Lyrics tab: chosen, typed, shifted,
/// given back): read again where the player shows them.
pub fn changed(window: &AppWindow, track: &str) {
    let shown = SHOWN.with(|shown| shown.borrow().track.as_deref() == Some(track));
    if shown {
        SHOWN.with(|shown| shown.borrow_mut().track = None);
        let pending = PENDING.with(|pending| pending.borrow().clone());
        showing(window, pending.as_ref());
    }
}

/// The player shows [track]: its words are asked for while they are shown, and only then.
pub fn showing(window: &AppWindow, track: Option<&Track>) {
    PENDING.with(|pending| *pending.borrow_mut() = track.cloned());
    translate::playing(window, track);
    let lyrics = window.global::<LyricsGlobal>();
    let wanted = track.filter(|_| lyrics.get_shown() || lyrics.get_beside());
    let same = SHOWN.with(|shown| shown.borrow().track.as_deref() == wanted.map(|t| t.id.as_str()));
    if same {
        return;
    }
    let asking = ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.track = wanted.map(|t| t.id.clone());
        shown.asking = asking;
    });
    let Some(track) = wanted.cloned() else {
        put(window, asking, Said::Nothing);
        return;
    };
    put(window, asking, Said::Looking);
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let tell = |said: Said| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    put(&window, asking, said);
                }
            });
        };
        if let Err(error) = words_for(&track, asking, &tell) {
            eprintln!("the words of {} could not be looked for: {error}", track.id);
            tell(Said::Nothing);
        }
    });
}

/// Shows what the asking [asking] found, unless another song has been asked about since.
fn put(window: &AppWindow, asking: u64, said: Said) {
    let current = SHOWN.with(|shown| shown.borrow().asking == asking);
    if !current {
        return;
    }
    let lyrics = window.global::<LyricsGlobal>();
    let (shape, lines, texts, words, origin_text, offset) = match said {
        Said::Looking => (LyricsShape::Looking, Vec::new(), Vec::new(), None, String::new(), 0.),
        Said::Nothing => (LyricsShape::None, Vec::new(), Vec::new(), None, String::new(), 0.),
        Said::Words(stored) => {
            let lines = stored.lyrics.synced.as_deref().map(lrc::parse_lrc).unwrap_or_default();
            let (shape, texts) = if lines.is_empty() {
                // Plain words split as timed ones are, a line to a row.
                let plain = if stored.lyrics.synced.is_some() { "" } else { stored.lyrics.plain.as_deref().unwrap_or("") };
                (LyricsShape::Plain, plain.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect())
            } else {
                (LyricsShape::Timed, lines.iter().map(|line| line.text.clone()).collect())
            };
            let words = SHOWN.with(|shown| shown.borrow().track.clone()).map(|id| (id, stored.lyrics.synced.clone()));
            if let Some((id, _)) = &words {
                HEARD.with(|heard| *heard.borrow_mut() = Some((id.clone(), stored.lyrics.clone())));
            }
            (shape, lines, texts, words, origin(stored.source), stored.offset_ms as f32 / 1000.)
        }
    };
    let changed = SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.lines = lines;
        let changed = words.is_some() && shown.words != words;
        if words.is_some() {
            shown.words = words;
        }
        changed
    });
    lyrics.set_shape(shape);
    lyrics.set_offset(offset);
    lyrics.set_origin(origin_text.into());
    // The words to translate, with their timings where they have some (for romanised words,
    // whose translation is laid against them).
    let times = SHOWN.with(|shown| {
        let shown = shown.borrow();
        (!shown.lines.is_empty()).then(|| shown.lines.iter().map(|line| line.at).collect::<Vec<_>>())
    });
    let track = PENDING.with(|pending| pending.borrow().clone()).filter(|_| !texts.is_empty());
    translate::shown(window, track.as_ref(), &texts, times);
    let texts: Vec<SharedString> = texts.into_iter().map(SharedString::from).collect();
    lyrics.set_lines(ModelRc::new(VecModel::from(texts)));
    // New words, or another song's, start at the top and follow the song.
    if changed {
        lyrics.set_words(lyrics.get_words() + 1);
    }
}
