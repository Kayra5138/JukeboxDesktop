//! Several songs' details put right at once (the phone's SelectionActions: `edit`, EditSheet,
//! EditForm): opened from the songs chosen in the library, as the details' page over the tab.
//! What can be the same on all of them, the artist, the album artist, the album and the year,
//! each box saying faintly what every song says now ("Each keeps its own" where they differ); a
//! box left empty leaves each song its own, the tick under it empties the field on all of them.
//! Save writes each song's row as the details' Save writes one (`edit::shared_edit_entry`, held to
//! the phone's own answers), as somebody's own; leaving with something typed or ticked asks first.

use std::cell::RefCell;
use std::sync::Arc;

use serde::Deserialize;
use slint::{ComponentHandle, SharedString};

use super::edit::{self, FileSays, SHARED_FIELDS, SharedEdit, SharedField};
use super::store::{self, Row};
use super::{file_says, model, now_ms, shared, single, this_year, words};
use crate::library::Track;
use crate::{AppWindow, Details, DetailsManyField, notice};

/// What clearing a field comes to, said under its box and in it (`clearOn`, `cleared`).
#[derive(Deserialize)]
struct Clears {
    remove: String,
    own: String,
}

impl Clears {
    fn of(&self, field: SharedField) -> &str {
        if field.clears_to_own() { &self.own } else { &self.remove }
    }
}

/// The selection's words this page says (the phone's `details.selection`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    edit_heading: crate::words::Counted,
    edit_hint: String,
    keep_each: String,
    empty: String,
    clear_on: Clears,
    cleared: Clears,
    edited: crate::words::Counted,
    cancel: String,
}

fn said() -> Arc<Words> {
    crate::words::part("selection")
}

/// The songs being edited, what each field says on all of them now, and what was typed and
/// ticked.
struct Many {
    tracks: Vec<Track>,
    shared: [Option<String>; 4],
    edit: SharedEdit,
}

impl Many {
    /// A year typed that is no year, unless the year is being cleared (then it is not read).
    fn complaint(&self) -> Option<String> {
        let at = SHARED_FIELDS.iter().position(|f| *f == SharedField::Year)?;
        let typed = crate::text::trim_js(&self.edit.typed[at]);
        let wrong = !self.edit.cleared.contains(&SharedField::Year) && !typed.is_empty() && single::typed_year(typed, this_year()).is_none();
        wrong.then(|| words().not_a_year.clone())
    }

    fn can_save(&self) -> bool {
        self.complaint().is_none() && !self.edit.fields_set().is_empty()
    }
}

thread_local! {
    static MANY: RefCell<Option<Many>> = const { RefCell::new(None) };
}

fn with_many<T>(work: impl FnOnce(&mut Many) -> T) -> Option<T> {
    MANY.with(|many| many.borrow_mut().as_mut().map(work))
}

/// Whether the page is the edit of several songs.
pub fn is_open() -> bool {
    MANY.with(|many| many.borrow().is_some())
}

/// Something typed or ticked and not saved.
pub fn unsaved() -> bool {
    with_many(|many| !many.edit.fields_set().is_empty()) == Some(true)
}

/// Each song as its file says and its row keeps it.
fn songs_of(tracks: &[Track]) -> Vec<(FileSays, Option<Row>)> {
    let database = shared().ok();
    tracks
        .iter()
        .map(|track| (file_says(track), database.as_ref().and_then(|db| store::read(db, &track.id).ok().flatten())))
        .collect()
}

/// The edit of [tracks] opened over the tab that is open (startEdit), from the top, nothing typed.
pub fn open(window: &AppWindow, tracks: Vec<Track>) {
    if tracks.is_empty() {
        return;
    }
    // A song's details open with something not saved are asked about first.
    super::leave_then(window, move |window| open_now(window, tracks));
}

fn open_now(window: &AppWindow, tracks: Vec<Track>) {
    let shared = edit::shared_fields(&songs_of(&tracks));
    let details = window.global::<Details>();
    details.set_many_title(said().edit_heading.say(tracks.len() as i64).into());
    MANY.with(|many| *many.borrow_mut() = Some(Many { tracks, shared, edit: SharedEdit::default() }));
    details.set_many(true);
    details.set_tab(window.get_tab());
    details.set_shown(true);
    show(window);
}

/// The boxes laid out again from what is typed and ticked: on opening and on a tick, which
/// changes what a box shows (made again, so that its words follow the model).
fn show(window: &AppWindow) {
    let w = said();
    let labels = &words().fields;
    let Some(rows) = with_many(|many| {
        let complaint = many.complaint().unwrap_or_default();
        SHARED_FIELDS
            .iter()
            .enumerate()
            .map(|(at, &field)| {
                let cleared = many.edit.cleared.contains(&field);
                let hint = if cleared {
                    w.cleared.of(field).to_string()
                } else {
                    edit::shared_placeholder(many.shared[at].as_deref(), &w.keep_each, &w.empty).to_string()
                };
                DetailsManyField {
                    label: labels.get(field.at()).map_or_else(SharedString::new, |l| l.as_str().into()),
                    value: many.edit.typed[at].as_str().into(),
                    hint: hint.into(),
                    cleared,
                    clear_label: w.clear_on.of(field).into(),
                    complaint: if field == SharedField::Year { complaint.as_str().into() } else { SharedString::new() },
                }
            })
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    window.global::<Details>().set_many_fields(model(rows));
    refresh(window);
}

/// Whether Save can be pressed, and the year's complaint, in place (each box keeps its focus).
fn refresh(window: &AppWindow) {
    let Some((can_save, complaint)) = with_many(|many| (many.can_save(), many.complaint().unwrap_or_default())) else { return };
    let details = window.global::<Details>();
    details.set_many_can_save(can_save);
    let fields = details.get_many_fields();
    let year = SHARED_FIELDS.iter().position(|f| *f == SharedField::Year).unwrap_or(3);
    if let Some(mut row) = slint::Model::row_data(&fields, year) {
        if row.complaint.as_str() != complaint {
            row.complaint = complaint.into();
            slint::Model::set_row_data(&fields, year, row);
        }
    }
}

/// The page's words, in the language in use.
pub fn put_words(said_now: &mut crate::DetailsWords) {
    let w = said();
    said_now.edit_hint = w.edit_hint.as_str().into();
    said_now.cancel = w.cancel.as_str().into();
}

/// What is pressed on the page, answered.
pub fn connect(window: &AppWindow) {
    let details = window.global::<Details>();
    let weak = window.as_weak();
    details.on_many_edit(move |at, text| {
        let Some(window) = weak.upgrade() else { return };
        with_many(|many| {
            if let Some(typed) = many.edit.typed.get_mut(at.max(0) as usize) {
                *typed = text.to_string();
            }
        });
        refresh(&window);
    });
    let weak = window.as_weak();
    details.on_many_clear(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let Some(&field) = SHARED_FIELDS.get(at.max(0) as usize) else { return };
        with_many(|many| match many.edit.cleared.iter().position(|f| *f == field) {
            Some(was) => {
                many.edit.cleared.remove(was);
            }
            None => many.edit.cleared.push(field),
        });
        show(&window);
    });
    let weak = window.as_weak();
    details.on_many_save(move || {
        if let Some(window) = weak.upgrade() {
            save(&window);
        }
    });
}

/// Each song's row written as one (saveEdit): every field typed goes onto each song, the rest is
/// what each showed, now the person's own; the genre stays the first tag's. The page closes and
/// says what was saved; the chosen songs stay chosen, for one thing to follow another on them.
fn save(window: &AppWindow) {
    let Some((tracks, edit)) = with_many(|many| (many.tracks.clone(), many.edit.clone())) else { return };
    if with_many(|many| many.can_save()) != Some(true) {
        return;
    }
    let Ok(database) = shared() else { return };
    let year = this_year();
    let entries: Vec<Row> = tracks
        .iter()
        .filter_map(|track| {
            let kept = store::read(&database, &track.id).ok().flatten();
            // The genre is the first tag, which the tags decide.
            let genre = store::tags(&database, &track.id).ok().and_then(|tags| tags.into_iter().next()).map(|t| t.tag);
            edit::shared_edit_entry(&track.id, &file_says(track), kept.as_ref(), &edit, genre.as_deref(), year)
        })
        .collect();
    if let Err(error) = store::save_many(&database, &entries, now_ms()) {
        notice::tell(window, &error.to_string(), true);
        return;
    }
    close(window);
    notice::tell(window, &said().edited.say(entries.len() as i64), false);
    // A record renamed or moved under another artist may show another cover, and a song moved
    // onto a record by its name takes the record's.
    crate::songs::metadata_changed();
    crate::songs::covers_changed();
    let saved: Vec<Track> = tracks.into_iter().filter(|track| entries.iter().any(|e| e.track_id == track.id)).collect();
    super::write_saved(window, saved);
}

/// The page let go.
pub fn close(window: &AppWindow) {
    MANY.with(|many| *many.borrow_mut() = None);
    let details = window.global::<Details>();
    details.set_many(false);
    details.set_shown(false);
}

/// Back to the page under it (Cancel, Escape, the bar's arrow), asked about first where something
/// is typed or ticked (the details' unsaved guard); then [then], once it is let go.
pub fn leave(window: &AppWindow, then: impl FnOnce(&AppWindow) + 'static) {
    if !unsaved() {
        close(window);
        then(window);
        return;
    }
    let said = &words().unsaved;
    let weak = window.as_weak();
    crate::menu::ask_with(window, &said.title, &said.body, &said.keep, &said.discard, true, move || {
        if let Some(window) = weak.upgrade() {
            close(&window);
            then(&window);
        }
    });
}

/// The words a test reads off the page.
#[cfg(test)]
pub struct TestWords {
    pub keep_each: String,
    pub empty: String,
    pub clear_on_remove: String,
    pub cleared_remove: String,
}

#[cfg(test)]
pub fn tests_words() -> TestWords {
    let w = said();
    TestWords { keep_each: w.keep_each.clone(), empty: w.empty.clone(), clear_on_remove: w.clear_on.remove.clone(), cleared_remove: w.cleared.remove.clone() }
}
