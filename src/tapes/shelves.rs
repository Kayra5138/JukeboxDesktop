//! What a tape is on the bookcase, the Tapes view's second look (the phone's tapes/shelves.ts):
//! how much of it has been heard, whether it is begun or finished, how many of a
//! show's episodes are not begun, and how long it is, what its spine is sized and marked by; and
//! the order a shelf stands its things in. The bookcase itself (TapeShelves.tsx) is not drawn on
//! the desktop yet: this is the part of it it will stand on.

use std::collections::HashMap;

use super::places::TapePlace;
use crate::library::Track;

/// A tape on the bookcase as heard (Heard).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heard {
    /// Of all its parts' length, the share heard, nought to one.
    pub share: f64,
    pub begun: bool,
    pub finished: bool,
    /// Parts not begun: a show's new episodes.
    pub fresh: usize,
    /// How long it is, all its parts together.
    pub seconds: f64,
}

/// Under this much in, a part is not taken to have been begun (BEGUN_AFTER_SEC).
const BEGUN_AFTER_SEC: f64 = 10.;

/// [parts] as heard, from [places] (heardOf).
pub fn heard_of(parts: &[Track], places: &HashMap<String, TapePlace>) -> Heard {
    let (mut seconds, mut heard, mut fresh) = (0., 0., 0);
    let mut finished = !parts.is_empty();
    for part in parts {
        let place = places.get(&part.id);
        let length = place.map(TapePlace::duration_sec).filter(|d| *d > 0.).unwrap_or(part.duration_sec);
        seconds += length;
        if place.is_some_and(|p| p.finished) {
            heard += length;
            continue;
        }
        finished = false;
        let at = place.map_or(0., TapePlace::position_sec);
        if at < BEGUN_AFTER_SEC {
            fresh += 1;
        } else {
            heard += at.min(length);
        }
    }
    Heard { share: if seconds > 0. { (heard / seconds).min(1.) } else { 0. }, begun: heard > 0., finished, fresh, seconds }
}

/// Begun and not yet heard to the end: a book being read, which stands face out (reading).
pub fn reading(heard: &Heard) -> bool {
    heard.begun && !heard.finished
}

/// [items] as a shelf holds them: those not finished in the order given, the finished after them
/// (finishedLast).
pub fn finished_last<T: Clone>(items: &[T], heard: impl Fn(&T) -> Heard) -> Vec<T> {
    let (done, rest): (Vec<T>, Vec<T>) = items.iter().cloned().partition(|item| heard(item).finished);
    rest.into_iter().chain(done).collect()
}

/// A shelf of books as it stands: those being read first, face out; then the rest spine out;
/// those heard to the end last (readingFirst).
pub fn reading_first<T: Clone>(items: &[T], heard: impl Fn(&T) -> Heard) -> Vec<T> {
    let (open, rest): (Vec<T>, Vec<T>) = items.iter().cloned().partition(|item| reading(&heard(item)));
    open.into_iter().chain(finished_last(&rest, heard)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: &str) -> Track {
        Track { id: id.into(), duration_sec: 600., ..Track::default() }
    }

    fn place(position_sec: f64, duration_sec: f64, finished: bool) -> TapePlace {
        TapePlace { position_ms: (position_sec * 1000.) as i64, duration_ms: (duration_sec * 1000.) as i64, at: 1, finished }
    }

    /// The phone's own cases (shelves.test.ts), the same answers.
    #[test]
    fn hears_as_the_phone_does() {
        let parts = [part("1"), part("2"), part("3")];
        let none = HashMap::new();
        assert_eq!(heard_of(&parts, &none), Heard { share: 0., begun: false, finished: false, fresh: 3, seconds: 1800. });
        let some = HashMap::from([("1".to_string(), place(600., 600., true)), ("2".to_string(), place(300., 600., false))]);
        let heard = heard_of(&parts, &some);
        assert_eq!((heard.share, heard.begun, heard.finished, heard.fresh), (0.5, true, false, 1));
        let all: HashMap<String, TapePlace> = parts.iter().map(|p| (p.id.clone(), place(600., 600., true))).collect();
        assert!(heard_of(&parts, &all).finished);
        assert_eq!(heard_of(&parts, &all).share, 1.);
        assert!(!heard_of(&parts, &HashMap::from([("1".to_string(), place(4., 600., false))])).begun);
    }

    #[test]
    fn stands_them_as_the_phone_does() {
        let at = |begun: bool, finished: bool| Heard { share: 0., begun, finished, fresh: 0, seconds: 0. };
        let items = [("a", at(false, true)), ("b", at(false, false)), ("c", at(false, true)), ("d", at(false, false))];
        fn names(list: Vec<(&'static str, Heard)>) -> Vec<&'static str> {
            list.into_iter().map(|(name, _)| name).collect()
        }
        assert_eq!(names(finished_last(&items, |(_, h)| *h)), ["b", "d", "a", "c"]);
        let books = [("done", at(true, true)), ("new", at(false, false)), ("reading", at(true, false)), ("other", at(false, false))];
        assert_eq!(names(reading_first(&books, |(_, h)| *h)), ["reading", "new", "other", "done"]);
    }
}
