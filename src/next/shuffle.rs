//! How the queue is shuffled, the phone's media/shuffle.ts carried whole: each artist's songs
//! shuffled on their own and dealt out evenly round a circle, each artist from a place of their
//! own, the list begun anywhere on it, so that one artist does not come round twice in a row
//! (spreadShuffle); and who counts as the same artist (artistKey). The coin is handed in, as
//! the lists' shuffle has it (lists::smart::coin), so that the tests can toss the phone's.

use std::collections::HashMap;

use crate::credit::split_credit;
use crate::lists::smart;
use crate::text::fold_for_match;

/// How far a song may wander from its share of the list, as a fraction of the gap between one
/// of its artist's songs and the next (WANDER): under a half, so that the wandering blurs the
/// even spacing without reordering it.
const WANDER: f64 = 0.4;

/// Below this there is nothing to spread; the plain shuffle is the answer (WORTH_SPREADING).
const WORTH_SPREADING: usize = 3;

/// [items] in an order that keeps one artist from clumping (spreadShuffle): grouped by
/// [key_of], each group shuffled, dealt round a circle a gap apart from a start of its own, each
/// a little off its place, the circle then read from anywhere. [start_after] is the artist of
/// what is playing, which the first one dealt is swapped away from where it is the same.
pub fn spread_shuffle<T: Clone>(
    items: &[T],
    key_of: impl Fn(&T) -> String,
    start_after: Option<&str>,
    random: &mut dyn FnMut() -> f64,
) -> Vec<T> {
    if items.len() < WORTH_SPREADING {
        let mut result = items.to_vec();
        smart::shuffle(&mut result, random);
        return result;
    }
    // In the order each artist is first met, as the phone's Map keeps them.
    let mut groups: Vec<Vec<T>> = Vec::new();
    let mut at_group: HashMap<String, usize> = HashMap::new();
    for item in items {
        let key = key_of(item);
        match at_group.get(&key) {
            Some(&at) => groups[at].push(item.clone()),
            None => {
                at_group.insert(key, groups.len());
                groups.push(vec![item.clone()]);
            }
        }
    }
    let mut dealt: Vec<(f64, T)> = Vec::with_capacity(items.len());
    for mut order in groups {
        smart::shuffle(&mut order, random);
        let gap = 1. / order.len() as f64;
        let start = random() * gap;
        for (i, item) in order.into_iter().enumerate() {
            let at = start + i as f64 * gap + (random() - 0.5) * gap * WANDER;
            // Round the circle: past one end is the other (JavaScript's % is the remainder too).
            dealt.push((((at % 1.) + 1.) % 1., item));
        }
    }
    // Stable, as JavaScript's sort is.
    dealt.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let from = (random() * dealt.len() as f64).floor() as usize;
    let mut result: Vec<T> = dealt.into_iter().map(|(_, item)| item).collect();
    let count = result.len();
    result.rotate_left(from.min(count));
    // The join with what is playing, the one place two of an artist's songs can still touch.
    if let Some(after) = start_after
        && result.len() > 1
        && key_of(&result[0]) == after
        && let Some(clear) = result.iter().position(|item| key_of(item) != after)
        && clear > 0
    {
        result.swap(0, clear);
    }
    result
}

/// Who a song counts as being by, for the spread (artistKey): the first name in its credit,
/// folded, so that `Sertab Erener feat. Ozan` and `AURORA` and `Aurora` are one artist each; no
/// name at all is one group of its own.
pub fn artist_key(artist: Option<&str>) -> String {
    split_credit(artist, None).first().map(|name| fold_for_match(name)).unwrap_or_default()
}

/// The queue shuffled by the player's button (the phone's shuffleQueue, its order worked out as
/// the app works it and laid out as its player lays it): the song playing first and playing
/// on, every other spread after it, and the songs picked to follow (from [auto_from], -1 for
/// none) kept at the end in their order. A queue of fewer than three, or with nothing playing,
/// comes back as it was. Answers the new queue, where the song playing is in it, and where the
/// picks now begin.
pub fn shuffle_queue<T: Clone>(
    queue: &[T],
    current: Option<usize>,
    auto_from: isize,
    key_of: impl Fn(&T) -> String,
    random: &mut dyn FnMut() -> f64,
) -> (Vec<T>, Option<usize>, isize) {
    let Some(current) = current.filter(|&at| queue.len() >= 3 && at < queue.len()) else {
        return (queue.to_vec(), current, auto_from);
    };
    let playing = &queue[current];
    let mine_end = if auto_from >= 0 { (auto_from as usize).min(queue.len()) } else { queue.len() };
    let mine: Vec<T> = (0..mine_end).filter(|&at| at != current).map(|at| queue[at].clone()).collect();
    let picks: Vec<T> = (mine_end..queue.len()).filter(|&at| at != current).map(|at| queue[at].clone()).collect();
    let after = key_of(playing);
    let mut order = vec![playing.clone()];
    order.extend(spread_shuffle(&mine, &key_of, Some(&after), random));
    let tail = order.len();
    order.extend(picks.iter().cloned());
    // The picks where they were asked to go, after the one playing, or none.
    let auto = if !picks.is_empty() && tail > 0 { tail as isize } else { -1 };
    (order, Some(0), auto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::next::tests::{data, minstd};

    /// Who counts as one artist, as the phone has it.
    #[test]
    fn keys_artists_as_the_phone_does() {
        for case in data()["shuffle"]["keys"].as_array().unwrap() {
            assert_eq!(artist_key(case[0].as_str()), case[1].as_str().unwrap(), "{case}");
        }
    }

    /// Every spread the phone dealt on made-up queues, with its coin.
    #[test]
    fn spreads_as_the_phone_does() {
        let cases = data()["shuffle"]["spread"].as_array().unwrap().clone();
        assert!(cases.len() > 100);
        for case in cases {
            let queue: Vec<(String, Option<String>)> = case["queue"]
                .as_array()
                .unwrap()
                .iter()
                .map(|song| (song["id"].as_str().unwrap().to_string(), song["artist"].as_str().map(str::to_string)))
                .collect();
            let mut coin = minstd(case["seed"].as_u64().unwrap());
            let order = spread_shuffle(&queue, |song| artist_key(song.1.as_deref()), case["after"].as_str(), &mut coin);
            let ids: Vec<&str> = order.iter().map(|song| song.0.as_str()).collect();
            let phone: Vec<&str> = case["order"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
            assert_eq!(ids, phone, "{}", case["queue"]);
        }
    }

    /// The song playing goes first and plays on; the picks stay at the end; a short queue stays.
    #[test]
    fn shuffles_the_queue_round_the_song_playing() {
        let queue: Vec<String> = (0..8).map(|at| format!("s{at}")).collect();
        let key = |song: &String| song.clone();
        let (order, at, auto) = shuffle_queue(&queue, Some(3), 6, key, &mut minstd(5));
        assert_eq!((order[0].as_str(), at, auto), ("s3", Some(0), 6));
        assert_eq!(&order[6..], ["s6", "s7"]);
        let mut rest = order[1..6].to_vec();
        rest.sort();
        assert_eq!(rest, ["s0", "s1", "s2", "s4", "s5"]);
        // The picks gone by: what is left of them is still the end.
        let (order, _, auto) = shuffle_queue(&queue, Some(7), 6, key, &mut minstd(5));
        assert_eq!((order[0].as_str(), order[7].as_str(), auto), ("s7", "s6", 7));
        let (order, _, auto) = shuffle_queue(&queue, Some(6), 6, key, &mut minstd(5));
        assert_eq!((order[7].as_str(), auto), ("s7", 7));
        let short = vec!["a".to_string(), "b".to_string()];
        assert_eq!(shuffle_queue(&short, Some(1), -1, key, &mut minstd(5)), (short.clone(), Some(1), -1));
        assert_eq!(shuffle_queue(&queue, None, -1, key, &mut minstd(5)).0, queue);
    }
}
