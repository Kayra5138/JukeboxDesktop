//! Rows put in a window's list without making its rows anew where they are the same rows: a
//! model replaced has every row of it drawn from nothing, and what was drawn on one (a press's
//! ripple, chips and a list's songs lost theirs as they were pressed) is gone.

use slint::{Model, ModelRc, VecModel};

use crate::{CardGroupData, FootBarData, ListCardData};

/// [rows] in the place of [now]: where as many, those that differ changed in it, the rest left
/// as they are; else a list of them given to [set].
pub fn put<T: Clone + PartialEq + 'static>(now: ModelRc<T>, rows: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    // Every list put by this is a VecModel, which takes a row changed in it.
    if now.row_count() == rows.len() {
        for (at, row) in rows.into_iter().enumerate() {
            if now.row_data(at).as_ref() != Some(&row) {
                now.set_row_data(at, row);
            }
        }
        return;
    }
    set(ModelRc::new(VecModel::from(rows)));
}

/// A thing on a list with lists of its own in it (a card and its rows): one given anew is
/// another list to the window even where it says the same, so what holds it takes it for changed.
pub trait Holds {
    /// The lists of [was], the thing in this one's place until now, taken over: what differs
    /// changed in them.
    fn take_over(&mut self, was: &Self);
}

/// [rows] in the list [was], where as many; else a list of them.
fn taken_over<T: Clone + PartialEq + 'static>(was: &ModelRc<T>, rows: &mut ModelRc<T>) {
    if *was != *rows && was.row_count() == rows.row_count() {
        put(was.clone(), rows.iter().collect(), |_| {});
        *rows = was.clone();
    }
}

impl Holds for CardGroupData {
    fn take_over(&mut self, was: &Self) {
        taken_over(&was.rows, &mut self.rows);
    }
}

impl Holds for ListCardData {
    fn take_over(&mut self, was: &Self) {
        taken_over(&was.rows, &mut self.rows);
        taken_over(&was.actions, &mut self.actions);
    }
}

impl Holds for FootBarData {
    fn take_over(&mut self, was: &Self) {
        taken_over(&was.actions, &mut self.actions);
    }
}

/// Cards put as `put` puts rows, the lists in each kept too: a page of them stays scrolled to
/// where it was as one is ticked (its cards are of many heights, and made anew it cannot tell
/// where it stood).
pub fn put_cards<T: Holds + Clone + PartialEq + 'static>(now: ModelRc<T>, mut cards: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if now.row_count() == cards.len() {
        for (at, card) in cards.iter_mut().enumerate() {
            if let Some(was) = now.row_data(at) {
                card.take_over(&was);
            }
        }
    }
    put(now, cards, set);
}

/// A bar's buttons kept as they are where they are as many: one pressed keeps its ripple.
pub fn kept<T: Holds>(was: T, mut now: T) -> T {
    now.take_over(&was);
    now
}

/// [rows] in [model], a list of the window's own kept as it is: where as many, those that differ
/// changed in it, the rest left as they are; else all of it set anew.
pub fn put_vec<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (at, row) in rows.into_iter().enumerate() {
            if model.row_data(at).as_ref() != Some(&row) {
                model.set_row_data(at, row);
            }
        }
        return;
    }
    model.set_vec(rows);
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
