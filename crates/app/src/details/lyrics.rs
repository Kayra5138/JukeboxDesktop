//! A song's Lyrics tab, as the phone's LyricsTab.tsx has it: a search typed by hand that looks
//! everywhere at once, the song's file, a `.lrc` beside it and LRCLIB with nothing ruled out
//! (the way round the automatic lookup's refusing a song whose recorded length disagrees), its
//! answers offered the same length as the song first and chosen with a press; one box for the
//! words themselves, kept as somebody's own, which no lookup replaces, saved empty to take them
//! away; Forget to give them back to the lookups; and their timings shifted earlier or later, a
//! quarter of a second at a press or typed. Everything kept as the phone's db/lyrics.ts keeps it
//! (crate::lyrics::store), and the player shown the words again where it shows this song.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;
use slint::{ComponentHandle, SharedString};

use super::words::words;
use super::{model, now_ms, shared, with_open};
use crate::lyrics::local::{Found, Lyrics, Source};
use crate::lyrics::lrclib::{self, Candidate, Failure};
use crate::lyrics::store::{self, Stored};
use crate::lyrics::{lrc, offset};
use crate::text::trim_js;
use crate::{AppWindow, CardRowData, Details};

/// One step of the shift, in milliseconds (STEP_MS).
pub const STEP_MS: i64 = 250;

/// Which search by hand is wanted now, counted: one for a song left, or searched for again, says
/// nothing when it comes back (the phone's AbortController).
static SEARCHING: AtomicU64 = AtomicU64::new(0);

/// The tab as the page holds it while it is open.
#[derive(Default)]
pub struct Tab {
    /// What is kept for the song.
    pub stored: Option<Stored>,
    /// The words were taken away by hand: there are none, and no lookup is to bring them back.
    pub removed: bool,
    /// The words as they are being edited.
    pub edited: String,
    /// What the search found, ranked; none while nothing has been searched for or it was closed.
    pub results: Option<Vec<Candidate>>,
    /// The words on the computer itself, offered above what LRCLIB found.
    pub on_computer: Option<Found>,
    pub searching: bool,
    pub note: String,
}

impl Tab {
    /// The timed text where there is one, since that is the one that carries everything; the
    /// plain words otherwise.
    fn stored_text(&self) -> String {
        self.stored.as_ref().and_then(|s| s.lyrics.synced.clone().or_else(|| s.lyrics.plain.clone())).unwrap_or_default()
    }

    /// Words typed or pasted in and not kept, asked about on the way out.
    pub fn changed(&self) -> bool {
        trim_js(&self.edited) != trim_js(&self.stored_text())
    }

    fn offset(&self) -> i64 {
        self.stored.as_ref().map_or(0, |s| s.offset_ms)
    }

    fn timed_lines(&self) -> usize {
        self.stored.as_ref().and_then(|s| s.lyrics.synced.as_deref()).map_or(0, crate::lyrics::timed_lines)
    }
}

/// What is kept for [id], read afresh, the box showing it (refresh, and the effect that puts
/// what is stored in the box whenever it changes).
pub fn read(database: Option<&Connection>, id: &str) -> Tab {
    let stored = database.and_then(|db| store::read(db, id).ok().flatten());
    let removed = stored.is_none() && database.is_some_and(|db| store::is_manual(db, id).unwrap_or(false));
    let mut tab = Tab { stored, removed, ..Tab::default() };
    tab.edited = tab.stored_text();
    tab
}

/// What a song's words are searched for by at first: what it calls itself, as a lyrics site has
/// it, the artist before the song's own name; the point of typing is to change it.
pub fn query_for(title: &str, artist: Option<&str>) -> String {
    let song = crate::credit::without_packaging(&crate::text::bare_title(title, artist));
    [artist.unwrap_or_default(), song.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")
}

/// What the box is kept as: timed or not decided by what is in it, not by asking: words with a
/// time in them are timed whatever they are called; nothing in it is a choice too, words taken
/// away (LyricsTab's save).
pub fn typed(edited: &str) -> Lyrics {
    let body = trim_js(edited);
    if body.is_empty() {
        return Lyrics::default();
    }
    let timed = lrc::is_synced(Some(body));
    Lyrics { plain: (!timed).then(|| body.to_string()), synced: timed.then(|| body.to_string()) }
}

/// A length as the answers show it, `m:ss`, or a dash where it is not known (seconds).
fn length(value: Option<f64>) -> String {
    match value.filter(|v| *v > 0.) {
        None => "—".into(),
        Some(seconds) => {
            let total = crate::text::js_round(seconds) as i64;
            format!("{}:{:02}", total / 60, total % 60)
        }
    }
}

/// How a shift is written in the language in use: `+1.5s`, `−0.25s`, `no shift` (formatOffset).
pub fn shift_said(milliseconds: i64) -> String {
    let said = &words().lyrics_edit;
    offset::format_offset(milliseconds, &said.no_shift, &said.shifted_earlier, &said.shifted_later, crate::words::format::decimal)
}

/// What kind of words are kept and where they came from, with the count of timed lines; removed
/// by hand; or none yet.
fn kept_said(tab: &Tab) -> String {
    let w = words();
    let Some(stored) = &tab.stored else {
        return if tab.removed { w.lyrics_edit.removed_by_hand.clone() } else { w.lyrics_none.clone() };
    };
    let timed = stored.lyrics.synced.is_some();
    let what = match stored.source {
        Source::File | Source::Lrc => {
            let from = if stored.source == Source::Lrc { "lrc" } else { "file" };
            w.stored.iter().find(|s| s.timed == timed && s.from == from).map(|s| s.said.clone())
        }
        source => w.kept.iter().find(|k| k.timed == timed && k.by_hand == (source == Source::Manual)).map(|k| k.said.clone()),
    };
    format!("{}{}", what.unwrap_or_default(), w.kept_lines.say(tab.timed_lines() as i64))
}

/// The answers as rows: the words on the computer first, then LRCLIB's, each with its names, its
/// length, whether it is timed and whether it is as long as the song.
fn rows(tab: &Tab, duration: Option<f64>) -> Vec<CardRowData> {
    let said = &words().lyrics_edit;
    let kind = |timed: bool| if timed { said.candidate_timed.clone() } else { said.candidate_plain.clone() };
    let row = |title: String, subtitle: String| CardRowData {
        said: title.as_str().into(),
        title: title.into(),
        subtitle: subtitle.into(),
        pressable: true,
        ..CardRowData::default()
    };
    let mut rows = Vec::new();
    if let Some(found) = &tab.on_computer {
        rows.push(row(said.on_computer.of(found.source == Source::Lrc).to_string(), kind(found.lyrics.synced.is_some())));
    }
    for candidate in tab.results.iter().flatten() {
        let parts = [
            Some(candidate.artist.clone()).filter(|a| !a.is_empty()),
            candidate.album.clone().filter(|a| !a.is_empty()),
            Some(length(candidate.duration_sec)),
            Some(kind(candidate.synced)),
            lrclib::same_length(candidate, duration).then(|| said.same_length.clone()),
        ];
        rows.push(row(candidate.title.clone(), parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")));
    }
    rows
}

/// Everything the tab shows, from what the page holds.
pub fn show(window: &AppWindow) {
    let Some((tab_rows, kept, edited, changed, save, chosen, timed, offset, note, searching)) = with_open(|open| {
        let tab = &open.lyrics;
        let save = save_said(tab);
        let chosen = tab.removed || tab.stored.as_ref().is_some_and(|s| s.source == Source::Manual);
        (
            rows(tab, Some(open.track.duration_sec)),
            kept_said(tab),
            tab.edited.clone(),
            tab.changed(),
            save,
            chosen,
            tab.timed_lines() > 0,
            tab.offset(),
            tab.note.clone(),
            tab.searching,
        )
    }) else {
        return;
    };
    let details = window.global::<Details>();
    let count = tab_rows.len();
    details.set_lyrics_found(words().lyrics_edit.results.say(count as i64).into());
    details.set_lyrics_results(model(tab_rows));
    details.set_lyrics_kept(kept.into());
    if details.get_lyrics_text().as_str() != edited {
        details.set_lyrics_text(edited.into());
    }
    details.set_lyrics_changed(changed);
    details.set_lyrics_save(save.into());
    details.set_lyrics_chosen(chosen);
    details.set_lyrics_timed(timed);
    details.set_lyrics_shift(shift_said(offset).into());
    details.set_lyrics_shifted(offset != 0);
    details.set_lyrics_note(note.into());
    details.set_lyrics_searching(searching);
    super::refresh(window);
}

/// What is kept read again after a change, the player told. The box shows what is kept where
/// that changed, and what was being typed in it where it did not (a shift kept): the phone's
/// effect on the stored text.
fn kept_again(window: &AppWindow, note: String) {
    let database = shared().ok();
    let id = with_open(|open| {
        let id = open.track.id.clone();
        let before = std::mem::take(&mut open.lyrics);
        let mut tab = read(database.as_ref(), &id);
        if tab.stored_text() == before.stored_text() {
            tab.edited = before.edited;
        }
        open.lyrics = Tab { note, searching: before.searching, results: before.results, on_computer: before.on_computer, ..tab };
        id
    });
    show(window);
    if let Some(id) = id {
        crate::lyrics::changed(window, &id);
    }
}

/// The tab's presses answered.
pub fn connect(window: &AppWindow) {
    let details = window.global::<Details>();
    let weak = window.as_weak();
    let on = move |work: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(window) = weak.upgrade() {
                work(&window);
            }
        }
    };
    details.on_lyrics_look(on(look));
    details.on_lyrics_close_results(on(close_results));
    details.on_lyrics_clear_box(on(|window| edit(window, String::new())));
    details.on_lyrics_undo(on(|window| {
        let kept = with_open(|open| open.lyrics.stored_text()).unwrap_or_default();
        edit(window, kept);
    }));
    details.on_lyrics_keep(on(keep));
    details.on_lyrics_forget(on(forget));
    details.on_lyrics_reset_shift(on(|window| {
        let offset = with_open(|open| open.lyrics.offset()).unwrap_or(0);
        nudge(window, -offset);
    }));
    details.on_lyrics_type_shift(on(type_shift));
    let weak = window.as_weak();
    details.on_lyrics_edited(move |text| {
        if let Some(window) = weak.upgrade() {
            edit(&window, text.to_string());
        }
    });
    let weak = window.as_weak();
    details.on_lyrics_nudge(move |steps| {
        if let Some(window) = weak.upgrade() {
            nudge(&window, i64::from(steps) * STEP_MS);
        }
    });
    let weak = window.as_weak();
    details.on_lyrics_choose(move |at| {
        if let Some(window) = weak.upgrade() {
            choose(&window, at.max(0) as usize);
        }
    });
}

/// The box changed: only what follows from it said again, at each letter typed.
fn edit(window: &AppWindow, text: String) {
    let Some((changed, save)) = with_open(|open| {
        open.lyrics.edited = text;
        (open.lyrics.changed(), save_said(&open.lyrics))
    }) else {
        return;
    };
    let details = window.global::<Details>();
    let edited = with_open(|open| open.lyrics.edited.clone()).unwrap_or_default();
    if details.get_lyrics_text().as_str() != edited {
        details.set_lyrics_text(edited.into());
    }
    details.set_lyrics_changed(changed);
    details.set_lyrics_save(save.into());
    super::refresh(window);
}

/// The save button's word: Remove lyrics where the box has been emptied, which is what saving
/// it then does.
fn save_said(tab: &Tab) -> String {
    if tab.changed() && trim_js(&tab.edited).is_empty() { words().lyrics_edit.remove_words.clone() } else { words().save.clone() }
}

fn close_results(window: &AppWindow) {
    with_open(|open| {
        open.lyrics.results = None;
        open.lyrics.on_computer = None;
    });
    show(window);
}

/// Looks everywhere there is to look, for a person to choose from (find). Nothing is replaced
/// until they do: what is kept stays if nothing found is any good.
pub fn look(window: &AppWindow) {
    let typed = window.global::<Details>().get_lyrics_query().to_string();
    let Some(track) = with_open(|open| {
        open.lyrics.searching = true;
        open.lyrics.note.clear();
        open.track.clone()
    }) else {
        return;
    };
    show(window);
    let mine = SEARCHING.fetch_add(1, Ordering::SeqCst) + 1;
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let here = crate::lyrics::read_local(&track);
        let stopped = || SEARCHING.load(Ordering::SeqCst) != mine;
        let found = lrclib::find_candidates(&typed, &mut |path| lrclib::ask_lrclib(path, &stopped));
        let _ = slint::invoke_from_event_loop(move || {
            if SEARCHING.load(Ordering::SeqCst) != mine {
                return;
            }
            if let Some(window) = weak.upgrade() {
                heard(&window, &track.id, here, found);
            }
        });
    });
}

/// What a search came back with, put before the person (find's ending): the words on the
/// computer first, LRCLIB's ranked; what went wrong, or that nothing came back, said.
pub fn heard(window: &AppWindow, id: &str, here: Option<Found>, found: Result<Vec<Candidate>, Failure>) {
    if found == Err(Failure::Stopped) {
        return;
    }
    let shown = with_open(|open| {
        if open.track.id != id {
            return false;
        }
        let tab = &mut open.lyrics;
        tab.searching = false;
        let any = here.is_some() || found.as_ref().is_ok_and(|f| !f.is_empty());
        tab.note = match &found {
            Err(_) => words().search_failed.clone(),
            Ok(_) if !any => words().lyrics_edit.nothing_came_back.clone(),
            Ok(_) => String::new(),
        };
        tab.on_computer = here;
        tab.results = Some(lrclib::rank_candidates(found.as_deref().unwrap_or_default(), Some(open.track.duration_sec)));
        true
    });
    if shown == Some(true) {
        show(window);
    }
}

/// One of the answers chosen: kept as somebody's own (writeManualLyrics); words on the computer
/// kept as found there, with nothing of the old words' shift or renderings (chooseOnPhone).
fn choose(window: &AppWindow, at: usize) {
    let Ok(database) = shared() else { return };
    let Some(Some((id, note))) = with_open(|open| {
        let id = open.track.id.clone();
        let tab = &open.lyrics;
        let local = usize::from(tab.on_computer.is_some());
        let written = if at < local {
            let found = tab.on_computer.as_ref()?;
            store::clear(&database, &id)
                .and_then(|()| store::write_local(&database, &id, found, now_ms()))
                .map(|()| words().lyrics_edit.found_here.of(found.source == Source::Lrc).to_string())
        } else {
            let candidate = tab.results.as_ref()?.get(at - local)?;
            store::write_manual(&database, &id, &candidate.lyrics, now_ms()).map(|()| words().saved.clone())
        };
        Some((id, written.unwrap_or_else(|error| error.to_string())))
    }) else {
        return;
    };
    with_open(|open| {
        if open.track.id == id {
            open.lyrics.results = None;
            open.lyrics.on_computer = None;
        }
    });
    kept_again(window, note);
}

/// The box kept as it is (save): words, or none, which takes them away for good.
fn keep(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    let Some((id, lyrics)) = with_open(|open| (open.track.id.clone(), typed(&open.lyrics.edited))) else { return };
    let empty = lyrics == Lyrics::default();
    let note = match store::write_manual(&database, &id, &lyrics, now_ms()) {
        Ok(()) if empty => words().lyrics_edit.removed.clone(),
        Ok(()) => words().saved.clone(),
        Err(error) => error.to_string(),
    };
    kept_again(window, note);
}

/// A choice by hand given back: the row goes, and the next lookup searches again (revert).
fn forget(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    let Some(id) = with_open(|open| {
        open.lyrics.results = None;
        open.lyrics.on_computer = None;
        open.track.id.clone()
    }) else {
        return;
    };
    let note = match store::clear(&database, &id) {
        Ok(()) => words().lyrics_edit.cleared.clone(),
        Err(error) => error.to_string(),
    };
    kept_again(window, note);
}

/// The timings moved by [milliseconds] more (nudge).
fn nudge(window: &AppWindow, milliseconds: i64) {
    let Some(next) = with_open(|open| open.lyrics.offset() + milliseconds) else { return };
    set_shift(window, next, String::new());
}

fn set_shift(window: &AppWindow, milliseconds: i64, note: String) {
    let Ok(database) = shared() else { return };
    let Some(id) = with_open(|open| open.track.id.clone()) else { return };
    let note = match store::write_offset(&database, &id, milliseconds) {
        Ok(()) => note,
        Err(error) => error.to_string(),
    };
    kept_again(window, note);
}

/// The shift typed, in seconds, for when it is known (setOffset): what is not a number of seconds
/// is said so and nothing changes.
fn type_shift(window: &AppWindow) {
    let Some(offset) = with_open(|open| open.lyrics.offset()) else { return };
    let said = &words().lyrics_edit;
    // As JavaScript writes the seconds, `1.5`, `-0.25`, for the box to start from.
    let initial = if offset == 0 { String::new() } else { (offset as f64 / 1000.).to_string() };
    let weak = window.as_weak();
    crate::menu::prompt(window, &said.offset_heading, &said.offset_placeholder, &initial, &words().save, move |typed| {
        let Some(window) = weak.upgrade() else { return };
        match offset::parse_offset_ms(&typed) {
            Some(milliseconds) => set_shift(&window, milliseconds, String::new()),
            None => {
                with_open(|open| open.lyrics.note = words().lyrics_edit.not_seconds.clone());
                show(&window);
            }
        }
    });
}

/// The words of the tab, as the window's own words carry them.
pub fn put_words(details: &mut crate::DetailsWords) {
    let said = &words().lyrics_edit;
    let s = |text: &str| SharedString::from(text);
    details.lyrics_find = s(&said.find);
    details.lyrics_query_hint = s(&said.query_placeholder);
    details.lyrics_search = s(&said.search);
    details.lyrics_close = s(&said.close);
    details.lyrics_words = s(&said.words_field);
    details.lyrics_words_hint = s(&said.words_placeholder);
    details.lyrics_clear_box = s(&said.clear_box);
    details.lyrics_undo = s(&said.undo);
    details.lyrics_timed_hint = s(&words().lyrics_edit.timed_hint);
    details.lyrics_forget = s(&said.forget);
    details.lyrics_timing = s(&said.timing);
    details.lyrics_timing_hint = s(&said.timing_hint);
    details.lyrics_earlier = s(&said.earlier);
    details.lyrics_later = s(&said.later);
    details.lyrics_reset = s(&said.reset);
    details.lyrics_type_shift = s(&said.type_offset);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// A shift written as each language writes it, held to the phone's formatOffset in all ten
    /// (data/lyrics-edits.json `shifts`).
    #[test]
    fn writes_shifts_as_the_phone_does() {
        let data: Value = serde_json::from_str(include_str!("../../../../data/lyrics-edits.json")).unwrap();
        for (place, language) in crate::words::languages().iter().enumerate() {
            crate::words::speak(place);
            for pair in data["shifts"][&language.id].as_array().unwrap() {
                let milliseconds = pair[0].as_i64().unwrap();
                assert_eq!(shift_said(milliseconds), pair[1].as_str().unwrap(), "{} {milliseconds}", language.id);
            }
        }
        crate::words::speak(0);
    }

    /// What the box is kept as: timed where there is a time in it, plain otherwise, nothing at all
    /// where it is empty, as the phone's save decides it.
    #[test]
    fn the_box_is_kept_as_what_is_in_it() {
        use crate::lyrics::local::Lyrics;
        assert_eq!(typed("  \n "), Lyrics::default());
        assert_eq!(typed(" la la \n"), Lyrics { plain: Some("la la".into()), synced: None });
        assert_eq!(typed("\n[00:01.00]la\nla\n"), Lyrics { plain: None, synced: Some("[00:01.00]la\nla".into()) });
        assert_eq!(query_for("Nobody Real - Paper Lanterns (Official Video)", Some("Nobody Real")), "Nobody Real Paper Lanterns");
        assert_eq!(query_for("Paper Lanterns", None), "Paper Lanterns");
    }
}
