//! Rows put in a window's list without making its rows anew where they are the same rows: a
//! model replaced has every row of it drawn from nothing, and what was drawn on one (a press's
//! ripple, chips and a list's songs lost theirs as they were pressed) is gone.

use slint::{Model, ModelRc, VecModel};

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
