//! The places marked in tapes, the window's side (the phone's PlayerSheet marks, MarksSheet and
//! MarksPage): the player's button that marks the place a tape is at, a note asked for; where
//! its marks are along its bar and the button to them, lit where it has some; their card, a mark
//! pressed gone to, held its note written again, crossed out taken away; and every mark of every
//! tape on a page over the Tapes view, a mark pressed playing its tape from there with the rest
//! of its record after it. Marks are read once and again only when one changes
//! (marks::generation).

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use jukebox_logic::tapes::marks::{self as kept, TapeMark, by_tape, of_track, time_label};
use super::{MarksSaid, parts_of, said};
use crate::library::{Track, is_tape, now_ms};
use crate::songs::Rows;
use crate::{AppWindow, MarkRow, MarkedTape, Tape, TapeMarks, db, menu, playing};

/// What is shown of the marks: all of them as last read, by when they were (generation), the
/// tape whose card is up and the tapes on the page, for a press to find its mark by its place.
#[derive(Default)]
struct Shown {
    marks: Vec<TapeMark>,
    read_at: Option<u64>,
    card: Vec<TapeMark>,
    page: Vec<(Track, Vec<TapeMark>)>,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::default();
    static LIBRARY: RefCell<Option<Rc<Rows>>> = const { RefCell::new(None) };
}

/// Every mark, read again only where one has changed since.
fn marks() -> Vec<TapeMark> {
    SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        if shown.read_at != Some(kept::generation()) {
            shown.read_at = Some(kept::generation());
            shown.marks = db::open(&crate::settings::database()).map(|shared| kept::all(&shared)).unwrap_or_default();
        }
        shown.marks.clone()
    })
}

fn words() -> std::sync::Arc<super::Said> {
    said()
}

/// A mark as a row says it: where, its note or that it has none, when it was made, its cross.
fn row_of(mark: &TapeMark, said: &MarksSaid, dated: bool) -> MarkRow {
    let at = time_label(mark.position_sec);
    MarkRow {
        text: mark.note.clone().unwrap_or_else(|| said.no_note.clone()).into(),
        empty: mark.note.is_none(),
        detail: if dated { crate::words::format::date_at(mark.created_at).into() } else { SharedString::new() },
        remove_said: said.remove(&at).into(),
        at: at.into(),
    }
}

/// The player shows [tape] (None: what plays is no tape): where its marks are along its bar, and
/// its buttons' names, the second with how many there are; its card, where it is up, again.
pub fn player_shows(window: &AppWindow, tape: Option<&Track>) {
    let said = words();
    let mine = tape.map(|tape| of_track(&marks(), &tape.id)).unwrap_or_default();
    let length = tape.map_or(0., |tape| tape.duration_sec);
    let at: Vec<f32> = if length > 0. { mine.iter().map(|mark| (mark.position_sec / length) as f32).collect() } else { Vec::new() };
    let player = window.global::<Tape>();
    player.set_marks(ModelRc::new(VecModel::from(at)));
    player.set_mark_said(said.marks.add.as_str().into());
    player.set_marks_said(said.marks.list(mine.len()).into());
    let rows: Vec<MarkRow> = mine.iter().map(|mark| row_of(mark, &said.marks, false)).collect();
    window.global::<TapeMarks>().set_rows(ModelRc::new(VecModel::from(rows)));
    SHOWN.with(|shown| shown.borrow_mut().card = mine);
}

/// A mark has been made, changed or taken away: the player, its card and the page shown again.
fn changed(window: &AppWindow) {
    let tape = playing::tape_now().map(|(tape, _)| tape);
    player_shows(window, tape.as_ref());
    page_shows(window);
}

/// The page of every mark, a tape at a time (MarksPage), and whether there is any mark at all.
fn page_shows(window: &AppWindow) {
    let all = marks();
    let page = window.global::<TapeMarks>();
    page.set_any(!all.is_empty());
    if !page.get_page() {
        return;
    }
    let rows = LIBRARY.with(|rows| rows.borrow().clone());
    let sections = by_tape(&all, &every_tape());
    let said = words();
    let covers = rows.map(|rows| rows.covers());
    let shown: Vec<MarkedTape> = sections
        .iter()
        .map(|(tape, marks)| {
            let count = said.marks.count(marks.len());
            let line = match tape.artist.as_deref().filter(|artist| !artist.is_empty()) {
                Some(artist) => format!("{artist} · {count}"),
                None => count,
            };
            let rows: Vec<MarkRow> = marks.iter().map(|mark| row_of(mark, &said.marks, true)).collect();
            MarkedTape {
                title: tape.title.as_str().into(),
                line: line.into(),
                cover: covers.as_ref().map(|covers| covers.of(tape)).unwrap_or_default(),
                marks: ModelRc::new(VecModel::from(rows)),
            }
        })
        .collect();
    page.set_tapes(ModelRc::new(VecModel::from(shown)));
    SHOWN.with(|kept| kept.borrow_mut().page = sections);
}

/// Every tape in the library.
fn every_tape() -> Vec<Track> {
    LIBRARY.with(|rows| {
        let rows = rows.borrow();
        let Some(rows) = rows.as_ref() else { return Vec::new() };
        let root = rows.root();
        rows.library().into_iter().filter(|track| is_tape(&track.folder, &root)).collect()
    })
}

/// The note of [mark] asked for again (held, or the other button), and kept.
fn edit(window: &AppWindow, mark: TapeMark, then: impl FnOnce(&AppWindow) + 'static) {
    let said = words();
    let heading = said.marks.note_at(&time_label(mark.position_sec));
    let weak = window.as_weak();
    let save = window.global::<crate::Words>().get_say().save;
    menu::prompt_optional(
        window,
        &heading,
        "",
        &said.marks.note_placeholder,
        mark.note.as_deref().unwrap_or(""),
        &save,
        move |note| {
            if let Ok(shared) = db::open(&crate::settings::database()) {
                let _ = kept::set_note(&shared, mark.id, Some(&note));
            }
            if let Some(window) = weak.upgrade() {
                changed(&window);
                then(&window);
            }
        },
    );
}

fn remove(window: &AppWindow, mark: &TapeMark) {
    if let Ok(shared) = db::open(&crate::settings::database()) {
        let _ = kept::remove(&shared, mark.id);
    }
    changed(window);
}

/// The buttons, the card and the page answered; [rows] the library's, whose tapes the page lists
/// with their covers.
pub fn attach(window: &AppWindow, rows: Rc<Rows>) {
    LIBRARY.with(|kept| *kept.borrow_mut() = Some(rows));
    words_shown(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            words_shown(&window);
            changed(&window);
        }
    });
    page_shows(window);
    let player = window.global::<Tape>();
    // Where it is now, at the press, not where it has got to once the note is written; and in
    // the tape playing then, should it have gone on to its next part meanwhile.
    let weak = window.as_weak();
    player.on_mark_here(move || {
        let Some(window) = weak.upgrade() else { return };
        let Some((tape, at)) = playing::tape_now() else { return };
        let said = words();
        let weak = window.as_weak();
        menu::prompt_optional(
            &window,
            &said.marks.note_at(&time_label(at)),
            &said.marks.note_hint,
            &said.marks.note_placeholder,
            "",
            &said.marks.save,
            move |note| {
                if let Ok(shared) = db::open(&crate::settings::database()) {
                    let _ = kept::add(&shared, &tape.id, at, Some(&note), now_ms());
                }
                if let Some(window) = weak.upgrade() {
                    changed(&window);
                }
            },
        );
    });
    let weak = window.as_weak();
    player.on_show_marks(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<TapeMarks>().set_open(true);
        }
    });
    let card = window.global::<TapeMarks>();
    let weak = window.as_weak();
    card.on_go(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(mark) = SHOWN.with(|shown| shown.borrow().card.get(at as usize).cloned()) else { return };
        playing::go_to(&window, mark.position_sec);
    });
    // The card put away while its note is written, and up again after it is.
    let weak = window.as_weak();
    card.on_edit(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(mark) = SHOWN.with(|shown| shown.borrow().card.get(at as usize).cloned()) else { return };
        window.global::<TapeMarks>().set_open(false);
        edit(&window, mark, |window| window.global::<TapeMarks>().set_open(true));
    });
    let weak = window.as_weak();
    card.on_remove(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(mark) = SHOWN.with(|shown| shown.borrow().card.get(at as usize).cloned()) else { return };
        remove(&window, &mark);
    });
    // Every mark: the page over the Tapes view, from the player's card too (the player put away).
    let weak = window.as_weak();
    card.on_show_all(move || {
        let Some(window) = weak.upgrade() else { return };
        window.set_player_open(false);
        window.set_tab(0);
        window.global::<crate::Library>().invoke_choose_view(3);
        window.global::<crate::Library>().set_view(3);
        window.global::<TapeMarks>().set_page(true);
        page_shows(&window);
    });
    let at = |tape: i32, mark: i32| SHOWN.with(|shown| shown.borrow().page.get(tape as usize).and_then(|(t, list)| Some((t.clone(), list.get(mark as usize)?.clone()))));
    let weak = window.as_weak();
    card.on_play_at(move |tape, mark| {
        let Some(window) = weak.upgrade() else { return };
        let Some((tape, mark)) = at(tape, mark) else { return };
        if playing::playing_id().as_deref() != Some(tape.id.as_str()) {
            let (tracks, at) = parts_of(&tape, &every_tape());
            playing::play_list(&window, tracks, at);
        }
        playing::go_to(&window, mark.position_sec);
    });
    let weak = window.as_weak();
    card.on_edit_at(move |tape, mark| {
        let Some(window) = weak.upgrade() else { return };
        let Some((_, mark)) = at(tape, mark) else { return };
        edit(&window, mark, |_| {});
    });
    let weak = window.as_weak();
    card.on_remove_at(move |tape, mark| {
        let Some(window) = weak.upgrade() else { return };
        let Some((_, mark)) = at(tape, mark) else { return };
        remove(&window, &mark);
    });
}

/// The card's and the page's words in the language in use.
fn words_shown(window: &AppWindow) {
    let said = words();
    let m = &said.marks;
    let card = window.global::<TapeMarks>();
    card.set_heading(m.heading.as_str().into());
    card.set_screen(m.screen.as_str().into());
    card.set_none(m.none.as_str().into());
    card.set_none_anywhere(m.none_anywhere.as_str().into());
    card.set_how_to(m.how_to.as_str().into());
    card.set_all(m.all.as_str().into());
    card.set_edit_said(m.edit_note.as_str().into());
}

/// JUKEBOX_MARKS=card|page opens the tape's card of marks or the page of every mark once the
/// library is read, for pictures of them.
pub fn when_asked(window: &AppWindow) {
    let Ok(asked) = std::env::var("JUKEBOX_MARKS") else { return };
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(900), move || {
        let Some(window) = weak.upgrade() else { return };
        match asked.as_str() {
            "card" => window.global::<TapeMarks>().set_open(true),
            _ => window.global::<TapeMarks>().invoke_show_all(),
        }
    });
}
