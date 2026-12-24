//! A thread of its own that makes the pictures the window wants drawn sharp, the most wanted first,
//! what it is asked replaced each time the window moves on: a throw past a hundred records, or a
//! wall scrolled through, makes only those it comes to rest among. The rack's sleeves
//! (`flow::pictures`) and the walls' and larger lists' covers (`Sharp` in the window) each have
//! one.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

pub struct Maker<W: Send + 'static> {
    queue: Arc<(Mutex<VecDeque<W>>, Condvar)>,
}

impl<W: Send + 'static> Maker<W> {
    /// The maker, its thread named [name], [make] doing each thing wanted there in its turn (and
    /// handing it to the window's thread itself, `slint::invoke_from_event_loop`).
    pub fn new(name: &str, make: impl Fn(W) + Send + 'static) -> Maker<W> {
        let queue: Arc<(Mutex<VecDeque<W>>, Condvar)> = Arc::default();
        let asked = queue.clone();
        let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
            loop {
                let wanted = {
                    let (list, ready) = &*asked;
                    let mut list = list.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    loop {
                        if let Some(next) = list.pop_front() {
                            break next;
                        }
                        list = ready.wait(list).unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                };
                make(wanted);
            }
        });
        Maker { queue }
    }

    /// What is wanted now, the most wanted first, in place of what was.
    pub fn want(&self, wanted: Vec<W>) {
        // A test's made-up songs have no covers to make, and their sleeves would be written into
        // the cache of the library on the computer.
        if cfg!(any(test, feature = "testing")) {
            return;
        }
        let (list, ready) = &*self.queue;
        let mut list = list.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *list = wanted.into();
        ready.notify_one();
    }
}
