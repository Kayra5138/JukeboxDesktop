//! The turning of the handle: an event in, the state it makes, the things to do about it out
//! (the phone's discover/loop.ts).
//!
//! `core` says what an event comes to and the engine does the things. In between is this, which
//! is nothing but order and care: one event at a time however they arrive, the state written
//! down when it is a different state, everybody watching told, and then the things done. It knows
//! nothing of Discover — it is handed the deciding and the doing — so that the part of the engine
//! most likely to go wrong in a way nobody sees can be run in a test, with a clock and a store
//! that are whatever the test says they are.
//!
//! WHAT MUST NOT BE ABLE TO HAPPEN. Everything Discover does comes through here, so anything that
//! could stop here stops all of it until the app is closed. An event that cannot be taken — the
//! deciding panicked — is dropped and said so, and the next is taken. One watcher that panics
//! does not keep the others from being told. One thing that cannot be done does not keep the rest
//! from being done. And "an event is being taken" is never left standing by any of them, which is
//! what it was left as on the phone before: one exception, and every tap after it was put in a
//! queue nobody was reading.
//!
//! It lives on one thread (the window's), and is shared by cloning: a watcher or a thing being
//! done may send it another event, which waits its turn.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

/// What a loop is made of. Each may panic: the loop goes on.
pub struct LoopParts<S, E, F> {
    /// The state to start from. Asked for once, the first time it is needed; an `Err` (no
    /// database yet) leaves nothing started, and it is asked again the next time.
    pub boot: Box<dyn Fn() -> Result<S, String>>,
    /// Events to take straight after starting, before anything else that is waiting.
    pub first: Option<Box<dyn Fn() -> Vec<E>>>,
    pub reduce: Box<dyn Fn(&S, E, i64) -> (S, Vec<F>)>,
    /// Writes down what differs between the state as it is and as it was last written. Called
    /// only when the state is a different state. If it fails, nothing is taken to have been
    /// written, and the next change is compared with the same "last written" again.
    pub persist: Box<dyn Fn(&S, &S) -> Result<(), String>>,
    pub run: Box<dyn Fn(F)>,
    pub now: Box<dyn Fn() -> i64>,
    /// After every round, whatever came of it: for setting the one timer.
    pub settled: Option<Box<dyn Fn(&S)>>,
    pub warn: Box<dyn Fn(String)>,
}

type Listener = Rc<dyn Fn()>;

struct Inner<S, E, F> {
    parts: LoopParts<S, E, F>,
    /// Events that arrived while one was being taken, in the order they came.
    waiting: RefCell<VecDeque<E>>,
    state: RefCell<Option<S>>,
    written: RefCell<Option<S>>,
    taking: Cell<bool>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next_listener: Cell<u64>,
}

/// The loop, shared by cloning.
pub struct Loop<S, E, F> {
    inner: Rc<Inner<S, E, F>>,
}

impl<S, E, F> Clone for Loop<S, E, F> {
    fn clone(&self) -> Self {
        Loop { inner: self.inner.clone() }
    }
}

/// What a panic said, as far as it can be read.
fn said(panic: Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|said| said.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a part of Discover's loop failed".into())
}

pub fn create_loop<S: Clone + PartialEq + 'static, E: 'static, F: 'static>(parts: LoopParts<S, E, F>) -> Loop<S, E, F> {
    Loop {
        inner: Rc::new(Inner {
            parts,
            waiting: RefCell::new(VecDeque::new()),
            state: RefCell::new(None),
            written: RefCell::new(None),
            taking: Cell::new(false),
            listeners: RefCell::new(Vec::new()),
            next_listener: Cell::new(0),
        }),
    }
}

impl<S: Clone + PartialEq + 'static, E: 'static, F: 'static> Loop<S, E, F> {
    fn carefully(&self, work: impl FnOnce()) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(work)) {
            (self.inner.parts.warn)(said(panic));
        }
    }

    /// The state, started if it had not been, or why it could not be.
    fn started(&self) -> Result<S, String> {
        if let Some(state) = self.inner.state.borrow().as_ref() {
            return Ok(state.clone());
        }
        let made = match catch_unwind(AssertUnwindSafe(|| (self.inner.parts.boot)())) {
            Ok(made) => made?,
            Err(panic) => return Err(said(panic)),
        };
        *self.inner.state.borrow_mut() = Some(made.clone());
        *self.inner.written.borrow_mut() = Some(made.clone());
        // Ahead of whatever is waiting: what they bring is what was so before anything was asked.
        if let Some(first) = &self.inner.parts.first {
            let mut waiting = self.inner.waiting.borrow_mut();
            for event in first().into_iter().rev() {
                waiting.push_front(event);
            }
        }
        Ok(made)
    }

    pub fn dispatch(&self, event: E) {
        self.inner.waiting.borrow_mut().push_back(event);
        if self.inner.taking.get() {
            return;
        }
        self.inner.taking.set(true);
        let mut effects: Vec<F> = Vec::new();
        let before = match self.started() {
            Ok(before) => Some(before),
            Err(why) => {
                // It could not be started. Nothing that was waiting can be taken, and none of it is kept to pile up.
                self.inner.waiting.borrow_mut().clear();
                (self.inner.parts.warn)(why);
                None
            }
        };
        if before.is_some() {
            loop {
                let Some(taken) = self.inner.waiting.borrow_mut().pop_front() else { break };
                let state = self.inner.state.borrow().clone().expect("a started loop has its state");
                let now = (self.inner.parts.now)();
                match catch_unwind(AssertUnwindSafe(|| (self.inner.parts.reduce)(&state, taken, now))) {
                    Ok((next, made)) => {
                        *self.inner.state.borrow_mut() = Some(next);
                        effects.extend(made);
                    }
                    Err(panic) => (self.inner.parts.warn)(said(panic)),
                }
            }
        }
        self.inner.taking.set(false);
        let Some(now) = self.inner.state.borrow().clone() else { return };
        if before.as_ref() != Some(&now) {
            let written = self.inner.written.borrow().clone().expect("a started loop has what it wrote");
            match catch_unwind(AssertUnwindSafe(|| (self.inner.parts.persist)(&now, &written))) {
                Ok(Ok(())) => *self.inner.written.borrow_mut() = Some(now.clone()),
                // Not written this time. What is in memory is still right, and the next change writes all of it.
                Ok(Err(why)) => (self.inner.parts.warn)(why),
                Err(panic) => (self.inner.parts.warn)(said(panic)),
            }
            let told: Vec<Listener> = self.inner.listeners.borrow().iter().map(|(_, listener)| listener.clone()).collect();
            for listener in told {
                self.carefully(|| listener());
            }
        }
        for effect in effects {
            self.carefully(|| (self.inner.parts.run)(effect));
        }
        if let Some(settled) = &self.inner.parts.settled {
            self.carefully(|| settled(&now));
        }
    }

    /// The state, started if it had not been; None where it cannot be started.
    pub fn state(&self) -> Option<S> {
        self.started().ok()
    }

    /// The state if there is one, and None where nothing has needed it yet.
    pub fn peek(&self) -> Option<S> {
        self.inner.state.borrow().clone()
    }

    /// Told after every change. Answers with what stops it being told (`unsubscribe`).
    pub fn subscribe(&self, listener: impl Fn() + 'static) -> u64 {
        let id = self.inner.next_listener.get();
        self.inner.next_listener.set(id + 1);
        self.inner.listeners.borrow_mut().push((id, Rc::new(listener)));
        id
    }

    pub fn unsubscribe(&self, id: u64) {
        self.inner.listeners.borrow_mut().retain(|(other, _)| *other != id);
    }

    pub fn watched(&self) -> bool {
        !self.inner.listeners.borrow().is_empty()
    }
}
