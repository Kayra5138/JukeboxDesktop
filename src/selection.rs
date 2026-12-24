//! Choosing songs in the library, as the phone chooses them (media/selection.ts, useDragSelect.ts
//! and LibraryScreen.tsx in the Android repo): what is chosen is always songs, whichever view it is
//! chosen in. A record's, an artist's or a folder's row only says how many of its songs are (none,
//! all, some) and chooses or lets go of all of them at once, which is what lets the views agree
//! without being told: a song under two artists chosen under one leaves the other half ticked.
//! A run of rows is chosen by dragging down their boxes, from the box it began on, letting go of
//! the run instead where that box was ticked.
//!
//! The window's side, the library's choosing and the bar along its foot, is crates/app's
//! selection/library.rs.


use std::collections::HashSet;

/// What a group's box says (Mark): none of its songs chosen, all of them, or some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    All,
    Some,
}

impl Mark {
    /// The box's two marks: ticked, and half ticked.
    pub fn ticks(self) -> (bool, bool) {
        (self == Mark::All, self == Mark::Some)
    }
}

/// What the row for [ids] shows, given what is [selected] (markOf).
pub fn mark_of<'a>(ids: impl IntoIterator<Item = &'a str>, selected: &HashSet<String>) -> Mark {
    if selected.is_empty() {
        return Mark::None;
    }
    let (mut chosen, mut all) = (0, 0);
    for id in ids {
        all += 1;
        if selected.contains(id) {
            chosen += 1;
        }
    }
    if all == 0 || chosen == 0 {
        Mark::None
    } else if chosen == all {
        Mark::All
    } else {
        Mark::Some
    }
}

/// [selected] after the row for [ids] was pressed (withGroupToggled): all of them let go only
/// where all of them were chosen; some chosen becomes all, a half-ticked box finished, not undone.
pub fn with_group_toggled(selected: &HashSet<String>, ids: &[String]) -> HashSet<String> {
    let mut next = selected.clone();
    if mark_of(ids.iter().map(String::as_str), selected) == Mark::All {
        for id in ids {
            next.remove(id);
        }
    } else {
        next.extend(ids.iter().cloned());
    }
    next
}

/// Whether everything [shown] is chosen; never so of nothing (holdsAll).
pub fn holds_all(selected: &HashSet<String>, shown: &HashSet<String>) -> bool {
    !shown.is_empty() && selected.len() >= shown.len() && shown.iter().all(|id| selected.contains(id))
}

/// A run of rows being chosen by dragging down their boxes (useDragSelect's responder): begun on
/// a row, it chooses every row from there to the one the pointer is over, or lets go of them where
/// the row it began on was chosen ("what every other list with checkboxes does"), over what was
/// chosen before it began.
#[derive(Debug, Clone)]
pub struct DragRun {
    anchor: usize,
    deselects: bool,
    before: HashSet<String>,
    reached: usize,
}

impl DragRun {
    /// A run begun on row [at] of [ids] (the rows in the order they are drawn), [selected] what
    /// was chosen then; none where there is no such row. What is chosen once it has begun is
    /// [DragRun::to] of [at].
    pub fn begin(ids: &[String], selected: &HashSet<String>, at: usize) -> Option<DragRun> {
        let at = at.min(ids.len().checked_sub(1)?);
        let id = &ids[at];
        Some(DragRun { anchor: at, deselects: selected.contains(id), before: selected.clone(), reached: usize::MAX })
    }

    /// What is chosen with the pointer over row [to] (any row, kept within the list), or none where
    /// that is the row it was over already, which changes nothing.
    pub fn to(&mut self, ids: &[String], to: i64) -> Option<HashSet<String>> {
        let to = to.clamp(0, ids.len() as i64 - 1).max(0) as usize;
        if to == self.reached {
            return None;
        }
        self.reached = to;
        let (start, end) = if self.anchor <= to { (self.anchor, to) } else { (to, self.anchor) };
        let mut next = self.before.clone();
        for id in ids.iter().take(end + 1).skip(start) {
            if self.deselects {
                next.remove(id);
            } else {
                next.insert(id.clone());
            }
        }
        Some(next)
    }
}

/// The rows from [from] to [to], either way round, all chosen: a desktop's Shift-click (the phone
/// has none; a run there is dragged along the boxes).
pub fn with_run(selected: &HashSet<String>, ids: &[String], from: usize, to: usize) -> HashSet<String> {
    let (start, end) = if from <= to { (from, to) } else { (to, from) };
    let mut next = selected.clone();
    next.extend(ids.iter().take(end + 1).skip(start).cloned());
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn set(value: &Value) -> HashSet<String> {
        value.as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
    }

    fn ids(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
    }

    fn data() -> Value {
        serde_json::from_str(include_str!("../data/selection.json")).unwrap()
    }

    /// A group's box and a press of it, and whether all is chosen, as media/selection.ts answers
    /// (data/selection.json): none, all, some, nothing chosen anywhere, an empty group.
    #[test]
    fn marks_groups_as_the_phone_does() {
        for case in data()["groups"].as_array().unwrap() {
            let (group, selected) = (ids(&case["group"]), set(&case["selected"]));
            let mark = match &case["mark"] {
                Value::Bool(true) => Mark::All,
                Value::Bool(false) => Mark::None,
                _ => Mark::Some,
            };
            assert_eq!(mark_of(group.iter().map(String::as_str), &selected), mark, "{case}");
            assert_eq!(with_group_toggled(&selected, &group), set(&case["toggled"]), "{case}");
            assert_eq!(holds_all(&selected, &group.iter().cloned().collect()), case["holdsAll"].as_bool().unwrap(), "{case}");
        }
    }

    /// Runs dragged down the boxes, as the phone's own useDragSelect chooses them (its responder
    /// driven in Node with the rows' places, data/selection.json): begun on a box ticked or not,
    /// dragged down, up past where it began, beyond the ends, back over the same row.
    #[test]
    fn drags_runs_as_the_phone_does() {
        for case in data()["drags"].as_array().unwrap() {
            let list = ids(&case["ids"]);
            let mut selected = set(&case["selected"]);
            let rows: Vec<i64> = case["rows"].as_array().unwrap().iter().map(|r| r.as_i64().unwrap()).collect();
            let mut run = DragRun::begin(&list, &selected, rows[0].max(0) as usize).unwrap();
            for &row in &rows {
                if let Some(next) = run.to(&list, row) {
                    selected = next;
                }
            }
            assert_eq!(selected, set(&case["after"]), "{case}");
        }
    }

    /// A Shift-click's run: every row between, either way round, added to what was chosen.
    #[test]
    fn a_shift_click_chooses_the_rows_between() {
        let list: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let before: HashSet<String> = ["d".to_string()].into();
        assert_eq!(with_run(&before, &list, 2, 0), ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect());
        assert_eq!(with_run(&HashSet::new(), &list, 1, 1), ["b".to_string()].into());
    }
}
