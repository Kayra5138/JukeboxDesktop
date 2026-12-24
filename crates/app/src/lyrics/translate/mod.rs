//! The words of a song put into the language chosen, under each line, as the phone's player has
//! them (translate.ts, useTranslation.ts, useTarget.ts, PlayerSheet's button in the corner of the
//! words). Off until the button is pressed, each run, since the first translation into a language
//! fetches a model. Each part of a song is asked about in the language it is in (segments.rs);
//! romanised Japanese, which no model reads, is translated from the same song as it was written,
//! found on LRCLIB and laid line against line (partners.rs). A translation made is kept in the
//! shared database (store.rs) and never asked for twice. The language is the phone's setting,
//! `lyrics:target`, chosen on the Language page.
//!
//! The window's side: the button, the notes and the lines shown (the translating is
//! jukebox_logic's lyrics::translate).

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{AppWindow, Translate, db, places, settings};
pub use jukebox_logic::lyrics::translate::*;
use engine::Models;
use languages::{romaji, target_from};

/// The words the translation says, the phone's (`translate` in the tables).
#[derive(Deserialize)]
struct Words {
    translating: String,
    notes: Notes,
    button: String,
    transcript: Transcript,
    target: Titled,
    targets: Vec<Named>,
}

#[derive(Deserialize)]
struct Notes {
    romaji: String,
    unsupported: String,
    misaligned: String,
    failed: String,
}

#[derive(Deserialize)]
struct Transcript {
    heading: String,
    show: String,
    none: String,
}

#[derive(Deserialize)]
struct Titled {
    title: String,
}

/// A language to put lyrics into and its name, in the order a reader of the language in use
/// looks for them (namedTargets, written out by the phone in each language).
#[derive(Deserialize, Clone)]
struct Named {
    tag: String,
    name: String,
}

fn words() -> std::sync::Arc<Words> {
    crate::words::part("translate")
}

/// Why there is no translation, when that is worth saying (describe), in the language in use.
fn note_of(outcome: &Outcome) -> String {
    let w = words();
    match outcome {
        Outcome::Translated { .. } | Outcome::SameLanguage => String::new(),
        // The romanised kind has an answer: the same song in the writing it was written in.
        Outcome::Unsupported { language } if language.as_deref() == Some(romaji()) => w.notes.romaji.clone(),
        Outcome::Unsupported { .. } => w.notes.unsupported.clone(),
        Outcome::Failed { misaligned: true } => w.notes.misaligned.clone(),
        Outcome::Failed { misaligned: false } => w.notes.failed.clone(),
    }
}

/// The language lyrics are put into now.
fn target() -> String {
    target_from(settings::read(TARGET_KEY).as_deref())
}

/// Which translation is wanted now, counted: an answer for one gone by is not shown.
static ASKING: AtomicU64 = AtomicU64::new(0);

/// The words shown and what became of translating them.
#[derive(Default)]
struct Shown {
    track: Option<crate::library::Track>,
    lines: Vec<String>,
    times: Option<Vec<f64>>,
    /// What was asked last: the song, its words and the language, so the same is not asked again.
    asked: Option<(String, String, String)>,
    /// What came of it (or working, while none), kept so that the note is said again in a
    /// language chosen after.
    state: State,
}

#[derive(Default, Clone, PartialEq)]
enum State {
    #[default]
    Idle,
    Working,
    Done(Outcome),
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
}

/// The button, the words and the Language page's row.
pub fn attach(window: &AppWindow) {
    say(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            say(&window);
            draw(&window);
        }
    });
    let translate = window.global::<Translate>();
    let weak = window.as_weak();
    translate.on_turn(move |on| {
        let Some(window) = weak.upgrade() else { return };
        window.global::<Translate>().set_on(on);
        ask(&window);
    });
    let weak = window.as_weak();
    translate.on_choose_target(move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let now = target();
        let options: Vec<(String, String)> = w.targets.iter().map(|named| (named.name.clone(), String::new())).collect();
        let chosen = w.targets.iter().position(|named| named.tag == now).unwrap_or(0);
        let weak = window.as_weak();
        let note = crate::words::own("lyricsTargetNote");
        crate::menu::choose(&window, &w.target.title, &note, &options, chosen, move |place| {
            let Some(window) = weak.upgrade() else { return };
            let Some(named) = words().targets.get(place).cloned() else { return };
            let tag = target_from(Some(&named.tag));
            settings::write(TARGET_KEY, &tag);
            say(&window);
            // Words on screen are translated again, into the language just chosen.
            ask(&window);
        });
    });
    // JUKEBOX_TRANSLATE=1 has the button on from the start, for a picture of it.
    if std::env::var_os("JUKEBOX_TRANSLATE").is_some() {
        translate.set_on(true);
    }
}

/// What Settings' search finds the Language page by, for its row of the language lyrics are
/// put into: the row's name and note.
pub fn searched() -> Vec<String> {
    vec![words().target.title.clone(), crate::words::own("lyricsTargetNote")]
}

/// The words that do not change with what is shown, in the language in use.
fn say(window: &AppWindow) {
    let w = words();
    let translate = window.global::<Translate>();
    translate.set_button_said(w.button.as_str().into());
    translate.set_captions_said(w.transcript.show.as_str().into());
    // A heading, in capitals as the language writes them.
    translate.set_captions_heading(crate::words::format::upper(&w.transcript.heading).into());
    translate.set_captions_none(w.transcript.none.as_str().into());
    translate.set_target_title(w.target.title.as_str().into());
    translate.set_target_note(crate::words::own("lyricsTargetNote").into());
    let now = target();
    let name = w.targets.iter().find(|named| named.tag == now).map_or(now.clone(), |named| named.name.clone());
    translate.set_target_name(name.into());
}

/// Whether [track] is a tape, which has captions where a song has words.
fn is_tape(track: &crate::library::Track) -> bool {
    db::open(&places::database()).is_ok_and(|shared| crate::library::is_tape(&track.folder, &places::root(&shared)))
}

/// The player has come to [track]: for a tape, whether it has captions to have, for its button
/// (the phone's transcript button, there only where the tape has a video or a transcript kept).
pub fn playing(window: &AppWindow, track: Option<&crate::library::Track>) {
    let captions = track.is_some_and(|track| is_tape(track) && crate::tapes::captions::source_of(&track.id).is_some());
    window.global::<Translate>().set_captions(captions);
}

/// The player shows [lines] of [track]'s words (timed at [times], for timed ones), or none: a
/// translation is asked for while the button is on (useTranslation). A tape's captions are not
/// translated, as on the phone.
pub fn shown(window: &AppWindow, track: Option<&crate::library::Track>, lines: &[String], times: Option<Vec<f64>>) {
    let track = track.filter(|track| !is_tape(track));
    let offered = track.is_some() && !lines.is_empty();
    window.global::<Translate>().set_offered(offered);
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.track = track.filter(|_| offered).cloned();
        shown.lines = if offered { lines.to_vec() } else { Vec::new() };
        shown.times = times;
    });
    ask(window);
}

/// Asks for the translation of the words shown, if it is wanted and not asked for already.
fn ask(window: &AppWindow) {
    let on = window.global::<Translate>().get_on();
    let (track, lines, times, wanted) = SHOWN.with(|shown| {
        let shown = shown.borrow();
        let wanted = shown.track.as_ref().filter(|_| on).map(|track| (track.id.clone(), shown.lines.join("\n"), target()));
        (shown.track.clone(), shown.lines.clone(), shown.times.clone(), wanted)
    });
    let Some(wanted) = wanted else {
        ASKING.fetch_add(1, Ordering::SeqCst);
        SHOWN.with(|shown| {
            let mut shown = shown.borrow_mut();
            shown.asked = None;
            shown.state = State::Idle;
        });
        draw(window);
        return;
    };
    let fresh = SHOWN.with(|shown| shown.borrow().asked.as_ref() != Some(&wanted));
    if !fresh {
        return;
    }
    let asking = ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.asked = Some(wanted.clone());
        shown.state = State::Working;
    });
    draw(window);
    let Some(track) = track else { return };
    let target = wanted.2;
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let outcome = match db::open(&places::database()) {
            Ok(shared) => {
                let original = || original_for(&track, &lines, times.as_deref());
                translate_lines(&shared, &track.id, &lines, &target, &Models, &original)
            }
            Err(error) => {
                eprintln!("the words of {} could not be translated: {error}", track.id);
                Outcome::Failed { misaligned: false }
            }
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ASKING.load(Ordering::SeqCst) != asking {
                return;
            }
            let Some(window) = weak.upgrade() else { return };
            SHOWN.with(|shown| shown.borrow_mut().state = State::Done(outcome));
            draw(&window);
        });
    });
}

/// What the window shows of the translation as it stands (describe): the lines under the words,
/// or above them the work going on or why there is none.
fn draw(window: &AppWindow) {
    let translate = window.global::<Translate>();
    let state = SHOWN.with(|shown| shown.borrow().state.clone());
    let (lines, aside) = match &state {
        State::Idle => (Vec::new(), String::new()),
        State::Working => (Vec::new(), words().translating.clone()),
        // A line whose translation is only blank has none (`?.trim()`).
        State::Done(Outcome::Translated { lines, .. }) => {
            (lines.iter().map(|line| if line.trim().is_empty() { String::new() } else { line.clone() }).collect(), String::new())
        }
        State::Done(outcome) => (Vec::new(), note_of(outcome)),
    };
    let lines: Vec<SharedString> = lines.into_iter().map(SharedString::from).collect();
    translate.set_lines(ModelRc::new(VecModel::from(lines)));
    translate.set_aside(aside.into());
}
