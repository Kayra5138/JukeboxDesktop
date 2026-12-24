//! The tabs along the top: their order and the ones taken off (the phone's
//! src/lib/ui/tabChoice.ts, orderOf.ts and tabOrder.ts, ported whole). The phone's five, in the
//! order kept, Search among them where the phone keeps it (src/youtube).

use serde_json::Value;

/// The five tabs in the order they came (TABS).
pub const TABS: [&str; 5] = ["library", "lists", "search", "stats", "settings"];

/// The ones that can be taken off (OPTIONAL_TABS): Library is what the app is, and Settings the
/// only way back to this switch.
pub const OPTIONAL: [&str; 3] = ["lists", "search", "stats"];

/// The desktop's tabs, by the window's number for each (`AppWindow.tab`): Search came last, and
/// is 4 whatever its place on the rail.
pub const ON_THE_RAIL: [&str; 5] = ["library", "lists", "stats", "settings", "search"];

/// The tabs left off, from the kept words (hiddenFrom); anything unreadable leaves all on.
pub fn hidden_from(words: Option<&str>) -> Vec<&'static str> {
    let Some(Ok(Value::Array(named))) = words.filter(|w| !w.is_empty()).map(serde_json::from_str::<Value>) else {
        return Vec::new();
    };
    // In the order they are named, each once, as the phone's Set has them.
    let mut hidden: Vec<&'static str> = Vec::new();
    for name in named.iter().filter_map(Value::as_str) {
        if let Some(&tab) = OPTIONAL.iter().find(|tab| **tab == name)
            && !hidden.contains(&tab)
        {
            hidden.push(tab);
        }
    }
    hidden
}

/// The tabs left off as they are kept (storedHidden): JSON, in their own order.
pub fn stored_hidden(hidden: &[&str]) -> String {
    let named: Vec<&str> = OPTIONAL.iter().filter(|tab| hidden.contains(tab)).copied().collect();
    serde_json::to_string(&named).expect("names write")
}

/// [all] in the order kept (orderFrom): those named, each once, then the rest in their places.
pub fn order_from(stored: Option<&str>, all: &[&'static str]) -> Vec<&'static str> {
    let mut named: Vec<&'static str> = Vec::new();
    for name in stored.unwrap_or("").split(',') {
        if let Some(&one) = all.iter().find(|one| **one == name)
            && !named.contains(&one)
        {
            named.push(one);
        }
    }
    let rest: Vec<&'static str> = all.iter().filter(|one| !named.contains(one)).copied().collect();
    named.extend(rest);
    named
}

/// [order] with [item] a place earlier (-1) or later (1) where there is one (moved).
pub fn moved<T: PartialEq + Clone>(order: &[T], item: &T, by: i32) -> Vec<T> {
    let mut next = order.to_vec();
    let Some(at) = order.iter().position(|one| one == item) else { return next };
    let to = at as i64 + by as i64;
    if to < 0 || to >= order.len() as i64 {
        return next;
    }
    next.swap(at, to as usize);
    next
}

/// [order] with [item] past the next of the desktop's own tabs that way: past Search, which the
/// rail has not, too, so that a press of an arrow always moves it on the rail.
pub fn moved_on_the_rail(order: &[&'static str], item: &'static str, by: i32) -> Vec<&'static str> {
    let mut next = order.to_vec();
    loop {
        let after = moved(&next, &item, by);
        if after == next {
            return next;
        }
        next = after;
        let at = next.iter().position(|one| *one == item).unwrap_or(0);
        let passed = next[(at as i64 - by as i64) as usize];
        if ON_THE_RAIL.contains(&passed) {
            return next;
        }
    }
}
