//! The queue written down so that it outlives the window (the phone's QueueStore):
//! what is in it, kept whenever it changes, and where in it the player is, kept whenever that
//! moves, each under a key of its own in the shared database's settings, this computer's alone
//! (`desktop:`, never sent to a paired phone). The queue is thousands of songs and changes
//! rarely; the place is two numbers and changes all the time, so that writing the one never
//! brings the other along. Opened again, the queue is put back paused where it was.

use serde::{Deserialize, Serialize};

/// Where the queue is kept, and where in it the player was.
pub const QUEUE: &str = "desktop:queue";
pub const PLACE: &str = "desktop:queuePlace";

/// Beyond this the queue costs more to write than the rest of it is worth (MAX_ITEMS).
pub const MOST: usize = 2_000;
/// Of a queue longer than that, how many already played are kept before the song playing
/// (KEPT_BEHIND).
pub const BEHIND: usize = 200;

/// The queue as kept: its songs' ids from `from` in the whole queue, which of them was in the
/// player and how far into it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Kept {
    pub ids: Vec<String>,
    pub index: usize,
    pub seconds: f64,
    #[serde(default)]
    pub from: usize,
}

/// Where the player is: the song, its place in the whole queue and how far into it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Place {
    pub id: String,
    pub index: usize,
    pub seconds: f64,
}

/// Where the part of a queue of [all] kept round [current] begins (windowStart): a queue longer
/// than can be kept is kept round the song playing, a little of what has gone and the most of
/// what is to come.
pub fn window_start(all: usize, current: usize) -> usize {
    if all <= MOST { 0 } else { current.saturating_sub(BEHIND).min(all - MOST) }
}

/// The queue of [ids] with [current] in the player, [seconds] into it, as it is kept.
pub fn kept(ids: &[String], current: usize, seconds: f64) -> Kept {
    let current = current.min(ids.len().saturating_sub(1));
    let from = window_start(ids.len(), current);
    let ids: Vec<String> = ids.iter().skip(from).take(MOST).cloned().collect();
    Kept { index: (current - from).min(ids.len().saturating_sub(1)), seconds: seconds.max(0.), from, ids }
}

/// Which song to pick up on and where, out of the two kept (resumeFrom). The place is the later
/// word, but it is kept apart and nothing writes the two as one: it is believed only where its
/// index still holds the song it names in this queue; else the queue's own, true of it at least
/// when it was written.
pub fn resume_from(kept: &Kept, place: Option<&Place>) -> (usize, f64) {
    if let Some(place) = place
        && let Some(at) = place.index.checked_sub(kept.from)
        && kept.ids.get(at) == Some(&place.id)
    {
        return (at, place.seconds.max(0.));
    }
    (kept.index.min(kept.ids.len().saturating_sub(1)), kept.seconds.max(0.))
}

/// The songs kept that are still in the library ([known]: whether an id is), with the one to
/// pick up on found again among them: a song gone since takes nothing else with it, and where
/// it was the one in the player, the next that is still there is, from its start.
pub fn still_there(ids: &[String], at: usize, seconds: f64, known: impl Fn(&str) -> bool) -> Option<(Vec<String>, usize, f64)> {
    let mut left = Vec::new();
    let mut found = None;
    for (i, id) in ids.iter().enumerate() {
        if !known(id) {
            continue;
        }
        if found.is_none() && i >= at {
            found = Some((left.len(), if i == at { seconds } else { 0. }));
        }
        left.push(id.clone());
    }
    if left.is_empty() {
        return None;
    }
    let (index, seconds) = found.unwrap_or((left.len() - 1, 0.));
    Some((left, index, seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("s{i}")).collect()
    }

    /// A queue that fits is kept whole; a longer one round the song playing, two hundred behind
    /// and the rest ahead, never past its end (the phone's windowStart).
    #[test]
    fn a_long_queue_is_kept_round_the_song_playing() {
        assert_eq!(window_start(1_500, 1_400), 0);
        assert_eq!(window_start(3_000, 2_999), 1_000);
        assert_eq!(window_start(3_000, 500), 300);
        assert_eq!(window_start(3_000, 50), 0);
        let long = kept(&ids(3_000), 2_500, 12.5);
        assert_eq!((long.from, long.ids.len(), long.index), (1_000, 2_000, 1_500));
        assert_eq!(long.ids[long.index], "s2500");
        assert_eq!(kept(&ids(5), 9, -1.), Kept { ids: ids(5), index: 4, seconds: 0., from: 0 });
    }

    /// The place is believed where it still names the song at its index, counted in the whole
    /// queue; otherwise the queue's own (the phone's resumeFrom).
    #[test]
    fn the_place_is_believed_only_where_it_holds() {
        let queue = Kept { ids: ids(10), index: 2, seconds: 30., from: 100 };
        let place = Place { id: "s5".into(), index: 105, seconds: 61. };
        assert_eq!(resume_from(&queue, Some(&place)), (5, 61.));
        let changed = Place { id: "s7".into(), index: 105, seconds: 61. };
        assert_eq!(resume_from(&queue, Some(&changed)), (2, 30.));
        let before = Place { id: "s0".into(), index: 3, seconds: 1. };
        assert_eq!(resume_from(&queue, Some(&before)), (2, 30.));
        assert_eq!(resume_from(&queue, None), (2, 30.));
    }

    /// Songs gone from the library leave the rest; the one in the player gone, the next still
    /// there is picked up on from its start; none left, nothing.
    #[test]
    fn songs_gone_since_leave_the_rest() {
        let all = ids(5);
        let gone = |id: &str| id != "s1" && id != "s2";
        assert_eq!(still_there(&all, 3, 40., gone), Some((vec!["s0".into(), "s3".into(), "s4".into()], 1, 40.)));
        assert_eq!(still_there(&all, 2, 40., gone), Some((vec!["s0".into(), "s3".into(), "s4".into()], 1, 0.)));
        assert_eq!(still_there(&all, 4, 40., |id| id == "s0"), Some((vec!["s0".into()], 0, 0.)));
        assert_eq!(still_there(&all, 0, 40., |_| false), None);
    }
}
