//! Which of a page's cards are ticked (the phone's useChoosing, CardList.tsx), by key: a card
//! that has gone, answered or settled by another, is no longer ticked; Back unticks them all
//! before it leaves the page (Settings.unfolded). Its Select all (toggleAll) comes with the first
//! page of cards ticked one by one; the page that ticks so far ticks a group's rows together.

use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
pub struct Choosing {
    ticked: HashSet<String>,
}

impl Choosing {
    /// The ticked among [keys], every card the page has, in order: what is not there is
    /// forgotten.
    pub fn keep_to(&mut self, keys: &[String]) {
        let there: HashSet<&String> = keys.iter().collect();
        self.ticked.retain(|key| there.contains(key));
    }

    pub fn count(&self) -> usize {
        self.ticked.len()
    }

    pub fn has(&self, key: &str) -> bool {
        self.ticked.contains(key)
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.ticked.remove(key) {
            self.ticked.insert(key.to_string());
        }
    }

    pub fn clear(&mut self) {
        self.ticked.clear();
    }

    /// [some] ticked or unticked together: a group's box (set).
    pub fn set(&mut self, some: &[String], on: bool) {
        for key in some {
            if on {
                self.ticked.insert(key.clone());
            } else {
                self.ticked.remove(key);
            }
        }
    }

    /// The ticked, in the order of [keys] (picked).
    pub fn picked(&self, keys: &[String]) -> Vec<String> {
        keys.iter().filter(|key| self.ticked.contains(*key)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ticked, a group, none, what has gone let go of, in the page's order: useChoosing.
    #[test]
    fn ticks_as_the_phone_does() {
        let keys: Vec<String> = ["a", "b", "c"].iter().map(|k| k.to_string()).collect();
        let mut choosing = Choosing::default();
        choosing.toggle("c");
        choosing.toggle("a");
        assert_eq!(choosing.picked(&keys), ["a", "c"]);
        choosing.toggle("a");
        assert_eq!(choosing.count(), 1);
        choosing.clear();
        choosing.set(&keys[1..], true);
        choosing.keep_to(&keys[..2]);
        assert_eq!(choosing.picked(&keys), ["b"]);
        choosing.set(&keys, false);
        assert_eq!(choosing.count(), 0);
    }
}
