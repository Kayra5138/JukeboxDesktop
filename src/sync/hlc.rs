//! The hybrid logical clock every change log entry carries (docs/sync-protocol.md §5.1): the
//! wall clock in milliseconds, and a counter for changes within one millisecond or made while
//! the wall clock stands behind what has been seen. Entries are ordered by it, then by device.

use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Hlc {
    pub ms: i64,
    pub counter: u32,
}

/// The counter's ceiling (§5.1: 0–65535). Past it the clock steps a millisecond on, which keeps
/// the order and never repeats a time.
pub const MOST_COUNTER: u32 = 65_535;

impl Hlc {
    /// `"<ms>.<counter>"` read back.
    pub fn read(text: &str) -> Option<Hlc> {
        let (ms, counter) = text.split_once('.')?;
        let counter: u32 = counter.parse().ok()?;
        (counter <= MOST_COUNTER).then_some(Hlc { ms: ms.parse().ok()?, counter })
    }

    /// The time of a change made here at [now] after this one.
    pub fn local(self, now: i64) -> Hlc {
        if now > self.ms {
            Hlc { ms: now, counter: 0 }
        } else if self.counter < MOST_COUNTER {
            Hlc { ms: self.ms, counter: self.counter + 1 }
        } else {
            Hlc { ms: self.ms + 1, counter: 0 }
        }
    }

    /// The clock once [got] has been received: never behind anything seen.
    pub fn seen(self, got: Hlc) -> Hlc {
        self.max(got)
    }
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.ms, self.counter)
    }
}

/// Which of two entries is later: by clock, then by device id as a string (§5.1).
pub fn later(a: (Hlc, &str), b: (Hlc, &str)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::vectors;

    #[test]
    fn keeps_time_as_the_vectors_do() {
        for case in vectors()["hlc"].as_array().unwrap() {
            let last = Hlc::read(case["last"].as_str().unwrap()).unwrap();
            if let Some(now) = case["now"].as_i64() {
                assert_eq!(last.local(now).to_string(), case["local"], "{case}");
            } else {
                let seen = Hlc::read(case["seen"].as_str().unwrap()).unwrap();
                assert_eq!(last.seen(seen).to_string(), case["after"], "{case}");
            }
        }
        assert_eq!(Hlc { ms: 5, counter: MOST_COUNTER }.local(5), Hlc { ms: 6, counter: 0 });
        assert_eq!(Hlc::read("12.65536"), None);
        // The counter is a number, not text: 2 comes before 10.
        assert!(Hlc::read("1000.2").unwrap() < Hlc::read("1000.10").unwrap());
    }
}
