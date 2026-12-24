//! The keyboard in the queue: Tab or F6 gives it the queue down the right
//! and back to the page, from the song in the player (or the first); while it has it, ↑ ↓ go
//! along the rows, Home and End to the first and the last, Enter plays the row, Delete takes it out
//! of the queue (offered back, as its cross does), Alt and ↑ ↓ move it a row; Escape, or Tab
//! again, gives the keyboard back to the page. A ring round the row it is on (Queue.cursor); the
//! list keeps it in sight (ui/queue.slint).

use std::cell::Cell;

use slint::ComponentHandle;

use crate::keys::Action;
use crate::{AppWindow, Queue, playing};

thread_local! {
    static AT: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Whether the keyboard has the queue.
pub fn has() -> bool {
    AT.with(Cell::get).is_some()
}

fn put(window: &AppWindow, at: Option<usize>) {
    AT.with(|kept| kept.set(at));
    window.global::<Queue>().set_cursor(at.map_or(-1, |at| at as i32));
}

/// Tab or F6 with the keyboard on the page: the queue's, from the song in the player. Whether
/// there was a queue to give it.
pub fn take(window: &AppWindow) -> bool {
    let (len, at) = playing::queue_shape();
    if len == 0 {
        return false;
    }
    put(window, Some(at.unwrap_or(0).min(len - 1)));
    true
}

/// [action] while the keyboard has the queue: what it does there, None for what it leaves to the
/// window (the shortcuts that are not the queue's).
pub fn pressed(window: &AppWindow, action: Action) -> Option<bool> {
    let (len, _) = playing::queue_shape();
    let Some(at) = AT.with(Cell::get).filter(|at| *at < len) else {
        put(window, None);
        return None;
    };
    match action {
        Action::Pane => put(window, None),
        Action::Cursor(_, down) => put(window, Some((at as i64 + down as i64).clamp(0, len as i64 - 1) as usize)),
        Action::CursorEnd(last) => put(window, Some(if last { len - 1 } else { 0 })),
        Action::Enter => window.global::<Queue>().invoke_play(at as i32),
        Action::TakeOut => {
            playing::take_out_offering_back(window, at);
            let (len, _) = playing::queue_shape();
            put(window, (len > 0).then(|| at.min(len - 1)));
        }
        Action::Shift(by) => {
            let to = at as i64 + by as i64;
            if to >= 0 && (to as usize) < len {
                playing::move_in_queue(window, at, to as usize);
                put(window, Some(to as usize));
            }
        }
        _ => return None,
    }
    Some(true)
}

/// Escape: the keyboard back to the page. Whether it had the queue.
pub fn leave(window: &AppWindow) -> bool {
    let had = has();
    put(window, None);
    had
}
