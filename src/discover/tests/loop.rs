//! The phone's loop.test.ts, its first half: the handle the engine turns, with a store, a clock
//! and things-to-do that are whatever each test says, on a state that is a number. (Its second
//! half, Discover's own deciding put through it, is `core`'s last test.) The panics in these tests
//! are on purpose, and are printed: what is held to is that the loop goes on after them.

use std::cell::RefCell;
use std::rc::Rc;

use crate::discover::r#loop::{Loop, LoopParts, create_loop};

#[derive(Clone, Debug, PartialEq)]
struct Counted {
    count: i64,
}

#[derive(Clone, Debug)]
enum Step {
    Add(i64),
    Fail,
    Again(i64),
}

#[derive(Default)]
struct Seen {
    written: Vec<i64>,
    ran: Vec<String>,
    warned: Vec<String>,
}

type Shared = Rc<RefCell<Seen>>;

fn parts(seen: &Shared) -> LoopParts<Counted, Step, String> {
    let (written, ran, warned) = (seen.clone(), seen.clone(), seen.clone());
    LoopParts {
        boot: Box::new(|| Ok(Counted { count: 0 })),
        first: None,
        reduce: Box::new(|state, step, _| match step {
            Step::Fail => panic!("could not be decided"),
            Step::Again(n) => (state.clone(), vec![format!("again:{n}")]),
            Step::Add(0) => (state.clone(), Vec::new()),
            Step::Add(n) => (Counted { count: state.count + n }, vec![format!("added:{n}")]),
        }),
        persist: Box::new(move |state, _| {
            written.borrow_mut().written.push(state.count);
            Ok(())
        }),
        run: Box::new(move |effect| ran.borrow_mut().ran.push(effect)),
        now: Box::new(|| 0),
        settled: None,
        warn: Box::new(move |error| warned.borrow_mut().warned.push(error)),
    }
}

fn count(made: &Loop<Counted, Step, String>) -> i64 {
    made.state().unwrap().count
}

#[test]
fn an_event_that_cannot_be_taken_is_dropped_and_the_ones_after_it_are_taken() {
    let seen: Shared = Rc::default();
    let made = create_loop(parts(&seen));
    made.dispatch(Step::Add(1));
    made.dispatch(Step::Fail);
    assert_eq!(seen.borrow().warned.len(), 1);
    // Not left as "an event is being taken", with everything after it put in a queue nobody reads.
    made.dispatch(Step::Add(2));
    assert_eq!(count(&made), 3);
}

#[test]
fn a_watcher_that_panics_does_not_keep_the_others_from_being_told_or_the_things_from_being_done() {
    let seen: Shared = Rc::default();
    let made = create_loop(parts(&seen));
    let told: Rc<RefCell<Vec<&str>>> = Rc::default();
    let first = told.clone();
    made.subscribe(move || first.borrow_mut().push("first"));
    made.subscribe(|| panic!("a screen fell over"));
    let third = told.clone();
    made.subscribe(move || third.borrow_mut().push("third"));
    made.dispatch(Step::Add(1));
    assert_eq!(*told.borrow(), ["first", "third"]);
    assert_eq!(seen.borrow().ran, ["added:1"]);
    assert_eq!(seen.borrow().warned.len(), 1);
    made.dispatch(Step::Add(1));
    assert_eq!(*told.borrow(), ["first", "third", "first", "third"]);
    assert_eq!(count(&made), 2);
}

#[test]
fn an_event_sent_from_a_watcher_or_from_a_thing_being_done_waits_its_turn_and_is_then_taken() {
    let seen: Shared = Rc::default();
    let order: Rc<RefCell<Vec<String>>> = Rc::default();
    let handle: Rc<RefCell<Option<Loop<Counted, Step, String>>>> = Rc::default();
    let mut made_parts = parts(&seen);
    let (running, ran_from) = (order.clone(), handle.clone());
    made_parts.run = Box::new(move |effect| {
        running.borrow_mut().push(effect.clone());
        if effect == "added:1" {
            ran_from.borrow().as_ref().unwrap().dispatch(Step::Add(10));
        }
    });
    let made = create_loop(made_parts);
    *handle.borrow_mut() = Some(made.clone());
    let sent = Rc::new(RefCell::new(false));
    let (telling, told_from) = (order.clone(), made.clone());
    made.subscribe(move || {
        telling.borrow_mut().push(format!("told:{}", told_from.state().unwrap().count));
        if !*sent.borrow() {
            *sent.borrow_mut() = true;
            told_from.dispatch(Step::Add(100));
        }
    });
    made.dispatch(Step::Add(1));
    assert_eq!(count(&made), 111);
    assert_eq!(*order.borrow(), ["told:1", "told:101", "added:100", "added:1", "told:111", "added:10"]);
    *handle.borrow_mut() = None;
}

#[test]
fn one_thing_that_cannot_be_done_does_not_keep_the_rest_from_being_done() {
    let seen: Shared = Rc::default();
    let done: Rc<RefCell<Vec<String>>> = Rc::default();
    let mut made_parts = parts(&seen);
    made_parts.reduce = Box::new(|state, _, _| (Counted { count: state.count + 1 }, vec!["one".into(), "two".into(), "three".into()]));
    let doing = done.clone();
    made_parts.run = Box::new(move |effect| {
        if effect == "two" {
            panic!("the phone said no");
        }
        doing.borrow_mut().push(effect);
    });
    let made = create_loop(made_parts);
    made.dispatch(Step::Add(1));
    assert_eq!(*done.borrow(), ["one", "three"]);
    assert_eq!(seen.borrow().warned.len(), 1);
}

#[test]
fn the_state_is_written_when_it_is_a_different_state_and_a_write_that_fails_is_made_again_with_the_next() {
    let seen: Shared = Rc::default();
    let refuse = Rc::new(RefCell::new(true));
    let pairs: Rc<RefCell<Vec<(i64, i64)>>> = Rc::default();
    let mut made_parts = parts(&seen);
    let (refusing, writing) = (refuse.clone(), pairs.clone());
    made_parts.persist = Box::new(move |state, was| {
        if *refusing.borrow() {
            return Err("disk full".into());
        }
        writing.borrow_mut().push((state.count, was.count));
        Ok(())
    });
    let made = create_loop(made_parts);
    let told = Rc::new(RefCell::new(0));
    let telling = told.clone();
    made.subscribe(move || *telling.borrow_mut() += 1);
    made.dispatch(Step::Add(0));
    made.dispatch(Step::Again(1));
    // Nothing changed: nothing written, nobody told.
    assert!(seen.borrow().warned.is_empty());
    assert_eq!(*told.borrow(), 0);
    made.dispatch(Step::Add(1));
    assert_eq!(seen.borrow().warned.len(), 1);
    assert_eq!(*told.borrow(), 1);
    *refuse.borrow_mut() = false;
    made.dispatch(Step::Add(1));
    // Compared with what was last written, which is still the start: nothing of the first change is lost.
    assert_eq!(*pairs.borrow(), [(2, 0)]);
    made.dispatch(Step::Add(1));
    assert_eq!(*pairs.borrow(), [(2, 0), (3, 2)]);
}

#[test]
fn a_start_that_fails_leaves_nothing_waiting_and_is_tried_again_the_next_time() {
    let seen: Shared = Rc::default();
    let fail = Rc::new(RefCell::new(true));
    let mut made_parts = parts(&seen);
    let failing = fail.clone();
    made_parts.boot = Box::new(move || if *failing.borrow() { Err("no database yet".into()) } else { Ok(Counted { count: 5 }) });
    let made = create_loop(made_parts);
    made.dispatch(Step::Add(1));
    assert_eq!(seen.borrow().warned.len(), 1);
    assert_eq!(made.peek(), None);
    *fail.borrow_mut() = false;
    made.dispatch(Step::Add(1));
    assert_eq!(count(&made), 6);
}

#[test]
fn what_was_so_before_anything_was_asked_is_taken_first() {
    let seen: Shared = Rc::default();
    let mut made_parts = parts(&seen);
    made_parts.first = Some(Box::new(|| vec![Step::Add(40)]));
    let made = create_loop(made_parts);
    made.dispatch(Step::Add(2));
    assert_eq!(count(&made), 42);
    assert!(!made.watched());
    let id = made.subscribe(|| {});
    assert!(made.watched());
    made.unsubscribe(id);
    assert!(!made.watched());
}
