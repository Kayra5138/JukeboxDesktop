//! New songs like the ones just listened to, out of what Discover has (the phone's
//! player/autoplay/fresh.ts). Pure: Discover's list and pool are handed in as they are, with the
//! seeds already read; what comes back is which of its songs that are ready to play are nearest,
//! in order, and which that are not ready are near enough to be worth having Discover get ready.
//! Near is said the way Discover itself says why a song is on its list: by an artist the seed is
//! by ("More from X"), or Discover came to it from that artist ("Like X"), or, more faintly, it is
//! tagged as the seed is.

use std::collections::HashSet;

use crate::discover::song::Song;

/// One song of Discover's list, as far as this needs it (FreshItem): its file once it is ready,
/// whether it was played from the list already, and whether it can never be made ready.
pub struct FreshItem<'a, T> {
    pub song: &'a Song,
    pub track: Option<T>,
    pub heard: bool,
    pub lost: bool,
}

/// A seed as this reads it: who it is by, folded, how it is tagged, and how much it counts.
pub struct FreshSeed {
    pub names: Vec<String>,
    pub tags: Vec<String>,
    pub weight: f64,
}

/// By an artist the seed is by.
pub const SAME_ARTIST: f64 = 3.;
/// Reached from an artist the seed is by, at Discover's nearness; middling where it did not say.
pub const LED_HERE: f64 = 2.;
/// Each tag shared with a seed, up to [TAGS_COUNTED] of them.
pub const SHARED_TAG: f64 = 0.5;
pub const TAGS_COUNTED: usize = 3;

/// How near one song is to the seeds; nought is not near at all (nearness).
pub fn nearness(song: &Song, seeds: &[FreshSeed], fold: &dyn Fn(&str) -> String) -> f64 {
    let artist = fold(&song.artist);
    let mut led: HashSet<String> = HashSet::new();
    if let Some(why) = &song.why {
        led.extend(why.seeds.iter().chain(why.via.iter().flatten()).map(|name| fold(name)));
    } else {
        // A song kept from before the reasons were kept apart names its seeds in one line.
        led.extend(song.because.split(" · ").map(fold));
    }
    let tags: HashSet<String> = song.tags.iter().flatten().chain(song.why.iter().flat_map(|why| why.tags.iter())).map(|tag| tag.to_lowercase()).collect();
    let similarity = song.why.as_ref().and_then(|why| why.similarity).unwrap_or(0.5).clamp(0.2, 1.);
    let mut score = 0.;
    for seed in seeds {
        if seed.weight.is_nan() || seed.weight <= 0. {
            continue;
        }
        let mut mine = 0.;
        if !artist.is_empty() && seed.names.contains(&artist) {
            mine += SAME_ARTIST;
        } else if seed.names.iter().any(|name| !name.is_empty() && led.contains(name)) {
            mine += LED_HERE * similarity;
        }
        let shared = seed.tags.iter().filter(|tag| tags.contains(&tag.to_lowercase())).count();
        mine += SHARED_TAG * shared.min(TAGS_COUNTED) as f64;
        score += seed.weight * mine;
    }
    score
}

/// How many songs Discover is asked to get ready at once for the player (CALL_AT_ONCE).
pub const CALL_AT_ONCE: usize = 4;

/// Which of Discover's songs to play next and which to have it get ready (FreshChoice).
pub struct FreshChoice<T> {
    /// Ready to play, the nearest first; songs that are not near at all after them.
    pub ready: Vec<T>,
    /// Near, not ready, and worth having Discover get ready: on its list or still in its pool.
    pub call: Vec<Song>,
    /// How many songs Discover has that are near at all: none is the time to look further afield.
    pub near: usize,
}

/// Which of Discover's songs to play next, and which to have it get ready (chooseFresh): never a
/// song already played from the list, one already in the queue ([queued], by file), one played
/// lately ([played], by file), nor one that cannot be had. [id] says a file's id.
#[allow(clippy::too_many_arguments)]
pub fn choose_fresh<T: Clone>(
    items: &[FreshItem<T>],
    pool: &[Song],
    seeds: &[FreshSeed],
    queued: &HashSet<String>,
    played: &HashSet<String>,
    fold: &dyn Fn(&str) -> String,
    id: &dyn Fn(&T) -> String,
    call_at_once: usize,
) -> FreshChoice<T> {
    let listed: HashSet<&str> = items.iter().map(|item| item.song.recording_mbid.as_str()).collect();
    let usable: Vec<&FreshItem<T>> = items
        .iter()
        .filter(|item| !item.heard && !item.lost && !item.track.as_ref().is_some_and(|t| queued.contains(&id(t)) || played.contains(&id(t))))
        .collect();
    let rated: Vec<(&FreshItem<T>, usize, f64)> = usable.iter().enumerate().map(|(order, item)| (*item, order, nearness(item.song, seeds, fold))).collect();
    let best = |a: &(f64, usize), b: &(f64, usize)| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1));
    let mut ready: Vec<&(&FreshItem<T>, usize, f64)> = rated.iter().filter(|entry| entry.0.track.is_some()).collect();
    ready.sort_by(|a, b| best(&(a.2, a.1), &(b.2, b.1)));
    let mut unready: Vec<&(&FreshItem<T>, usize, f64)> = rated.iter().filter(|entry| entry.0.track.is_none() && entry.2 > 0.).collect();
    unready.sort_by(|a, b| best(&(a.2, a.1), &(b.2, b.1)));
    let mut from_pool: Vec<(&Song, usize, f64)> = pool
        .iter()
        .filter(|song| !listed.contains(song.recording_mbid.as_str()))
        .enumerate()
        .map(|(order, song)| (song, order, nearness(song, seeds, fold)))
        .filter(|entry| entry.2 > 0.)
        .collect();
    from_pool.sort_by(|a, b| best(&(a.2, a.1), &(b.2, b.1)));
    // The list's own songs first among equals: Discover has looked for them already.
    let mut call: Vec<(&Song, f64, u8)> = unready.iter().map(|entry| (entry.0.song, entry.2, 1)).chain(from_pool.iter().map(|entry| (entry.0, entry.2, 0))).collect();
    call.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(b.2.cmp(&a.2)));
    let near_ready = rated.iter().filter(|entry| entry.0.track.is_some() && entry.2 > 0.).count();
    FreshChoice {
        ready: ready.iter().filter_map(|entry| entry.0.track.clone()).collect(),
        call: call.into_iter().take(call_at_once).map(|entry| entry.0.clone()).collect(),
        near: near_ready + unready.len() + from_pool.len(),
    }
}

/// Why new songs cannot be had now, where they cannot (FreshTrouble).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreshTrouble {
    Unavailable,
    Offline,
    Wifi,
}

/// Whether Discover can fetch anything now, and if not why (freshTrouble).
pub fn fresh_trouble(usable: bool, network: Option<(bool, bool)>, wifi_only: bool) -> Option<FreshTrouble> {
    if !usable {
        return Some(FreshTrouble::Unavailable);
    }
    if network.is_some_and(|(connected, _)| !connected) {
        return Some(FreshTrouble::Offline);
    }
    if wifi_only && network.is_some_and(|(_, wifi)| !wifi) {
        return Some(FreshTrouble::Wifi);
    }
    None
}

#[cfg(test)]
mod tests {
    //! The cases of the phone's autoplay-fresh.test.ts.
    use super::*;

    fn fold(name: &str) -> String {
        name.trim().to_lowercase()
    }

    fn tune(n: u32, artist: &str, more: serde_json::Value) -> Song {
        let mut song = serde_json::json!({
            "recordingMbid": format!("rec-{n}"), "title": format!("Song {n}"), "artist": artist,
            "artistMbid": format!("artist-{artist}"), "because": "", "familiar": false, "score": 0,
        });
        for (key, value) in more.as_object().unwrap() {
            song[key] = value.clone();
        }
        serde_json::from_value(song).unwrap()
    }

    fn why(seeds: &[&str], similarity: f64) -> serde_json::Value {
        serde_json::json!({"why": {"kind": "near", "seeds": seeds, "searched": [], "tags": [], "similarity": similarity, "fresh": false}})
    }

    fn seed() -> Vec<FreshSeed> {
        vec![FreshSeed { names: vec!["beach house".into()], tags: vec!["dream pop".into()], weight: 1. }]
    }

    fn item(song: &Song, track: Option<u32>) -> FreshItem<'_, String> {
        FreshItem { song, track: track.map(|n| format!("discover:job-{n}")), heard: false, lost: false }
    }

    #[test]
    fn ranks_the_same_artist_then_one_discover_came_to_then_a_shared_tag() {
        let same = nearness(&tune(1, "Beach House", serde_json::json!({})), &seed(), &fold);
        let led = nearness(&tune(2, "Alvvays", why(&["Beach House"], 0.9)), &seed(), &fold);
        let tagged = nearness(&tune(3, "Slowdive", serde_json::json!({"tags": ["dream pop"]})), &seed(), &fold);
        let none = nearness(&tune(4, "ABBA", serde_json::json!({"tags": ["disco"]})), &seed(), &fold);
        assert!(same > led && led > tagged && tagged > 0.);
        assert_eq!(none, 0.);
        assert!(nearness(&tune(5, "Alvvays", serde_json::json!({"because": "Beach House · Slowdive"})), &seed(), &fold) > 0.);
    }

    #[test]
    fn plays_what_is_ready_the_nearest_first() {
        let songs = [tune(1, "ABBA", serde_json::json!({})), tune(2, "Beach House", serde_json::json!({})), tune(3, "Alvvays", why(&["Beach House"], 0.5))];
        let items: Vec<_> = songs.iter().enumerate().map(|(i, s)| item(s, Some(i as u32 + 1))).collect();
        let choice = choose_fresh(&items, &[], &seed(), &HashSet::new(), &HashSet::new(), &fold, &|t: &String| t.clone(), CALL_AT_ONCE);
        assert_eq!(choice.ready, vec!["discover:job-2", "discover:job-3", "discover:job-1"]);
    }

    #[test]
    fn never_offers_a_song_heard_queued_played_or_lost() {
        let songs: Vec<Song> = (1..=5).map(|n| tune(n, "Beach House", serde_json::json!({}))).collect();
        let mut items: Vec<_> = songs.iter().enumerate().map(|(i, s)| item(s, Some(i as u32 + 1))).collect();
        items[0].heard = true;
        items[3].track = None;
        items[3].lost = true;
        let queued = HashSet::from(["discover:job-2".to_string()]);
        let played = HashSet::from(["discover:job-3".to_string()]);
        let choice = choose_fresh(&items, &[], &seed(), &queued, &played, &fold, &|t: &String| t.clone(), CALL_AT_ONCE);
        assert_eq!(choice.ready, vec!["discover:job-5"]);
        assert!(choice.call.is_empty());
    }

    #[test]
    fn asks_for_near_songs_not_ready_the_lists_before_the_pools() {
        let listed = [tune(1, "Beach House", serde_json::json!({})), tune(2, "ABBA", serde_json::json!({}))];
        let items: Vec<_> = listed.iter().map(|s| item(s, None)).collect();
        let pool = [tune(1, "Beach House", serde_json::json!({})), tune(3, "Beach House", serde_json::json!({})), tune(4, "Polka Band", serde_json::json!({})), tune(5, "Alvvays", why(&["Beach House"], 1.))];
        let choice = choose_fresh(&items, &pool, &seed(), &HashSet::new(), &HashSet::new(), &fold, &|t: &String| t.clone(), CALL_AT_ONCE);
        assert_eq!(choice.call.iter().map(|s| s.recording_mbid.as_str()).collect::<Vec<_>>(), ["rec-1", "rec-3", "rec-5"]);
        assert_eq!(choice.near, 3);
    }

    #[test]
    fn says_why_nothing_new_can_be_fetched() {
        assert_eq!(fresh_trouble(false, None, true), Some(FreshTrouble::Unavailable));
        assert_eq!(fresh_trouble(true, Some((false, false)), false), Some(FreshTrouble::Offline));
        assert_eq!(fresh_trouble(true, Some((true, false)), true), Some(FreshTrouble::Wifi));
        assert_eq!(fresh_trouble(true, Some((true, false)), false), None);
        assert_eq!(fresh_trouble(true, None, true), None);
    }
}
