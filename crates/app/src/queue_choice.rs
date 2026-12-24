//! Songs of the queue chosen to be done something to together (choosing
//! everywhere): Ctrl-click ticks a row and begins the choosing, Shift-click every row from the
//! one last ticked, a click while choosing ticks; along the foot of the queue, how many and what
//! to do: take them out of the queue, have them play next in the order they are in, or let go.
//! Escape lets go too. Chosen by their places in the queue: the queue changed under them, the
//! choosing ends.

use std::cell::RefCell;
use std::collections::BTreeSet;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, ButtonKind, CardAction, FootBarData, QueueChoice, playing};

#[derive(Default)]
struct Choice {
    on: bool,
    rows: BTreeSet<usize>,
    anchor: Option<usize>,
    /// How long the queue was as the choosing began: another length is another queue.
    of: usize,
}

thread_local! {
    static CHOICE: RefCell<Choice> = RefCell::new(Choice::default());
}

pub fn attach(window: &AppWindow) {
    let choice = window.global::<QueueChoice>();
    let weak = window.as_weak();
    choice.on_pick(move |row, _control, shift| {
        if let Some(window) = weak.upgrade() {
            pick(&window, row.max(0) as usize, shift);
        }
    });
    let weak = window.as_weak();
    choice.on_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        match at {
            0 => take_out(&window),
            1 => play_next(&window),
            _ => stop(&window),
        }
    });
    let weak = window.as_weak();
    choice.on_leave_keys(move || weak.upgrade().is_some_and(|window| crate::queue_keys::leave(&window)));
    let weak = window.as_weak();
    choice.on_stop(move || {
        let Some(window) = weak.upgrade() else { return false };
        let was = CHOICE.with(|choice| choice.borrow().on);
        stop(&window);
        was
    });
}

fn pick(window: &AppWindow, row: usize, shift: bool) {
    let (len, _) = playing::queue_shape();
    if row >= len {
        return;
    }
    CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        if !choice.on {
            *choice = Choice { on: true, of: len, ..Choice::default() };
        }
        match choice.anchor.filter(|_| shift) {
            Some(from) => choice.rows.extend(from.min(row)..=from.max(row)),
            None => {
                if !choice.rows.remove(&row) {
                    choice.rows.insert(row);
                }
            }
        }
        choice.anchor = Some(row);
    });
    show(window);
}

fn stop(window: &AppWindow) {
    CHOICE.with(|choice| *choice.borrow_mut() = Choice::default());
    show(window);
}

/// The queue given anew ([len] songs): the places chosen no longer what they were.
pub fn queue_changed(window: &AppWindow, len: usize) {
    if CHOICE.with(|choice| choice.borrow().on && choice.borrow().of != len) {
        stop(window);
    }
}

fn show(window: &AppWindow) {
    let (len, _) = playing::queue_shape();
    let (on, rows) = CHOICE.with(|choice| (choice.borrow().on, choice.borrow().rows.clone()));
    let queue = window.global::<QueueChoice>();
    queue.set_on(on);
    queue.set_ticks(ModelRc::new(VecModel::from((0..len).map(|at| rows.contains(&at)).collect::<Vec<bool>>())));
    let own = crate::words::own;
    let action = |label: &str, kind: ButtonKind, disabled: bool| CardAction { label: own(label).into(), kind, disabled, busy: false };
    let none = rows.is_empty();
    queue.set_foot(FootBarData {
        text: crate::words::put(&own(if rows.len() == 1 { "queueChosenOne" } else { "queueChosen" }), &[("n", &crate::words::format::number(rows.len() as f64))]).into(),
        note: Default::default(),
        actions: ModelRc::new(VecModel::from(vec![
            action("queueTakeOut", ButtonKind::Secondary, none),
            action("queuePutNext", ButtonKind::Secondary, none),
            action("queueLetGo", ButtonKind::Secondary, false),
        ])),
    });
}

fn chosen() -> Vec<usize> {
    CHOICE.with(|choice| choice.borrow().rows.iter().copied().collect())
}

/// The songs chosen out of the queue, the last first so that the places of the rest hold.
fn take_out(window: &AppWindow) {
    let rows = chosen();
    stop(window);
    for row in rows.into_iter().rev() {
        playing::take_out(window, row);
    }
}

/// The songs chosen to play next, in the order they are in, straight after the one in the player.
fn play_next(window: &AppWindow) {
    let rows = chosen();
    stop(window);
    let (len, at) = playing::queue_shape();
    for (from, to) in moves_to_next(len, at.unwrap_or(0), &rows) {
        playing::move_in_queue(window, from, to);
    }
}

/// The moves, one at a time, that bring the songs at [rows] of a queue of [len] to just after
/// [current], in their order; the one at [current] itself stays where it is.
pub fn moves_to_next(len: usize, current: usize, rows: &[usize]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..len).collect();
    let mut moves = Vec::new();
    // Where the next one chosen goes: after the one playing, then after the last one brought.
    let mut after = current;
    for &row in rows.iter().filter(|&&row| row != current && row < len) {
        let Some(from) = order.iter().position(|&at| at == row) else { continue };
        let Some(mark) = order.iter().position(|&at| at == after) else { continue };
        // Taken out first, the places after it one less.
        let to = if from < mark { mark } else { mark + 1 };
        if from != to {
            let song = order.remove(from);
            order.insert(to, song);
            moves.push((from, to));
        }
        after = row;
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The songs chosen come straight after the one playing in the order they were in, wherever
    /// they were, before it or after; the one playing chosen stays put.
    #[test]
    fn the_chosen_play_next_in_their_order() {
        let apply = |len: usize, current: usize, rows: &[usize]| {
            let mut order: Vec<usize> = (0..len).collect();
            for (from, to) in moves_to_next(len, current, rows) {
                let song = order.remove(from);
                order.insert(to, song);
            }
            order
        };
        assert_eq!(apply(8, 2, &[5, 7]), [0, 1, 2, 5, 7, 3, 4, 6]);
        assert_eq!(apply(8, 4, &[0, 6]), [1, 2, 3, 4, 0, 6, 5, 7]);
        assert_eq!(apply(5, 1, &[1, 2]), [0, 1, 2, 3, 4]);
        assert_eq!(apply(5, 1, &[3]), [0, 1, 3, 2, 4]);
    }
}
