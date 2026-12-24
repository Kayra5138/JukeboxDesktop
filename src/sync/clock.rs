//! How far the other device's clock is from this one's (docs/sync-protocol.md §7.1): one ping's
//! offset and round trip, and the offset kept, the one from the quickest of the last eight.

use std::collections::VecDeque;

/// One ping's answer: [t0] sent here, [t1] received there, [t2] answered there, [t3] back here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// How far ahead the other clock is, in ms.
    pub offset: f64,
    pub rtt: i64,
}

pub fn sample(t0: i64, t1: i64, t2: i64, t3: i64) -> Sample {
    Sample { offset: ((t1 - t0) + (t2 - t3)) as f64 / 2., rtt: (t3 - t0) - (t2 - t1) }
}

/// The last eight samples; the offset is the quickest one's.
#[derive(Default)]
pub struct Offset {
    last: VecDeque<Sample>,
}

impl Offset {
    pub const KEPT: usize = 8;

    pub fn add(&mut self, sample: Sample) {
        if self.last.len() == Self::KEPT {
            self.last.pop_front();
        }
        self.last.push_back(sample);
    }

    pub fn offset(&self) -> Option<f64> {
        self.last.iter().min_by_key(|s| s.rtt).map(|s| s.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::vectors;

    #[test]
    fn measures_as_the_vectors_do() {
        let c = &vectors()["clock"];
        let t = |k: &str| c[k].as_i64().unwrap();
        let s = sample(t("t0"), t("t1"), t("t2"), t("t3"));
        assert_eq!(s.offset, c["offset"].as_f64().unwrap());
        assert_eq!(s.rtt, t("rtt"));
        let mut kept = Offset::default();
        kept.add(Sample { offset: 9., rtt: 30 });
        kept.add(s);
        kept.add(Sample { offset: 1., rtt: 20 });
        assert_eq!(kept.offset(), Some(526.));
        for _ in 0..Offset::KEPT {
            kept.add(Sample { offset: 3., rtt: 50 });
        }
        assert_eq!(kept.offset(), Some(3.), "only the last eight count");
    }
}
