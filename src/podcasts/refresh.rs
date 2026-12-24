//! Keeping up with the podcasts followed (the phone's podcasts/refresh.ts and next.ts): their
//! feeds read again now and then, and for each show that fetches by itself its newest episodes
//! fetched, as many as it keeps, whether they came out before it was followed or after; for one
//! that fetches the next, the episodes after the one being heard.
//!
//! Asked the same each time, so it does what is still to do and nothing twice: an episode is
//! fetched where it has no job in the download queue at all. One that was fetched and then
//! deleted has a job, and is not fetched again. Which episodes are owed is worked out here
//! without the queue (`owed_newest`, `owed_next`, `videos_of`), tested; the rest asks the queue
//! (youtube::store) and the feed.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::episodes::{Episode, Show, episode_id, episode_video, episodes_after, newest_first};
use super::feed;
use super::store::{self, Subscription};
use crate::{db, library, places, settings};

/// How often a followed show's feed is read again, at most (CHECK_EVERY_MS).
pub const CHECK_EVERY_MS: i64 = 6 * 60 * 60 * 1000;
/// A look soon after the app starts, and every hour after (keepPodcastsChecked).
pub const FIRST_LOOK: Duration = Duration::from_secs(20);
pub const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);

/// The phone's key for "New episodes on Wi‑Fi only" (podcastsWifiOnly): on unless turned off.
pub const WIFI_ONLY_SETTING: &str = "podcasts:wifiOnly";

/// The window told that the shows or their episodes changed: the Tapes view and a show's page
/// read again (set by crates/app's hooks).
pub static CHANGED: crate::hook::Hook<fn()> = crate::hook::Hook::new();

fn changed() {
    if let Some(told) = CHANGED.get() {
        told();
    }
}

/// Whether episodes fetched by themselves wait for Wi-Fi (podcastsWifiOnly). A computer knows of
/// no metered connection, so the queue lets them go whatever this says; it is kept for the
/// phone, whose own setting it is.
pub fn wifi_only() -> bool {
    settings::read(WIFI_ONLY_SETTING).as_deref() != Some("false")
}

/// How an episode is put in the queue: [automatic] waits for a quiet time, as Discover's own do;
/// [by_itself], fetched without anybody asking, waits for Wi-Fi where the podcasts are set to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct How {
    pub automatic: bool,
    pub by_itself: bool,
}

/// [episodes] of [show] as downloads, tapes in its folder [folder_name] (the one it was followed
/// under, should it have renamed itself since), as fetchEpisodes makes them.
pub fn videos_of(feed_url: &str, show: &Show, folder_name: &str, episodes: &[Episode], how: How, wifi_only: bool) -> Vec<Value> {
    let named = Show { title: folder_name.to_string(), ..show.clone() };
    episodes
        .iter()
        .map(|episode| {
            let mut video = episode_video(feed_url, &named, episode);
            if how.automatic {
                video["discoverAutomatic"] = json!(true);
            }
            if how.by_itself && wifi_only {
                video["discoverWifiOnly"] = json!(true);
            }
            video
        })
        .collect()
}

/// The newest, as many as [keep] (readShow, follow): one of them deleted, its job still in the
/// queue, is not fetched again and not made up for with an older one.
pub fn owed_newest(feed_url: &str, episodes: &[Episode], keep: i64, asked: &HashSet<String>) -> Vec<Episode> {
    newest_first(episodes)
        .into_iter()
        .take(keep.max(0) as usize)
        .filter(|episode| !asked.contains(&episode_id(feed_url, &episode.guid)))
        .collect()
}

/// The [next_count] episodes after the one whose job is [playing] (fetchNextAfter), those not
/// asked for already; none where it is no episode of this show.
pub fn owed_next(feed_url: &str, episodes: &[Episode], playing: &str, next_count: i64, asked: &HashSet<String>) -> Vec<Episode> {
    let Some(now) = episodes.iter().find(|episode| episode_id(feed_url, &episode.guid) == playing) else { return Vec::new() };
    episodes_after(episodes, &now.guid, next_count.max(0) as usize)
        .into_iter()
        .filter(|episode| !asked.contains(&episode_id(feed_url, &episode.guid)))
        .collect()
}

/// The ids of every video the queue has a job for, fetched, deleted or under way.
fn asked() -> HashSet<String> {
    crate::youtube::store::jobs()
        .iter()
        .filter_map(|job| job.get("video")?.get("id")?.as_str().map(str::to_string))
        .collect()
}

fn shared() -> Option<Connection> {
    db::open(&settings::database()).ok()
}

/// Episodes of [show] put in the download queue, as tapes in its folder (fetchEpisodes).
pub fn fetch_episodes(db: &Connection, feed_url: &str, show: &Show, episodes: &[Episode], how: How) -> Result<usize, crate::youtube::failure::Trouble> {
    if episodes.is_empty() {
        return Ok(0);
    }
    let name = store::subscription(db, feed_url).map_or_else(|| show.title.clone(), |followed| followed.folder);
    let videos = videos_of(feed_url, show, &name, episodes, how, wifi_only());
    let folder = crate::tapes::shows::tape_folder_of(&places::root(db), &name);
    let count = videos.len();
    #[cfg(any(test, feature = "testing"))]
    if let Some(kept) = KEPT_ASIDE.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        kept.extend(videos.into_iter().map(|video| (video, folder.clone())));
        return Ok(count);
    }
    crate::youtube::store::enqueue_batch_into(videos, "original", &folder)?;
    Ok(count)
}

/// Where a window's test keeps what would have been put in the download queue, and the folder
/// it was for, so that nothing is fetched: on while it is Some.
#[cfg(any(test, feature = "testing"))]
pub static KEPT_ASIDE: Mutex<Option<Vec<(Value, String)>>> = Mutex::new(None);

/// Followed from now (follow): its episodes noted as there already, and the newest fetched, as
/// many as it keeps, where it fetches by itself.
pub fn follow(db: &Connection, feed_url: &str, show: &Show, episodes: &[Episode], now: i64) -> rusqlite::Result<()> {
    store::subscribe(db, feed_url, show, now)?;
    store::save_episodes(db, feed_url, episodes, now)?;
    if let Some(followed) = store::subscription(db, feed_url)
        && followed.auto_download
    {
        let newest = owed_newest(feed_url, episodes, followed.keep, &asked());
        if let Err(trouble) = fetch_episodes(db, feed_url, show, &newest, How { automatic: false, by_itself: true }) {
            eprintln!("podcasts: the newest of {feed_url} could not be put in the queue: {trouble}");
        }
    }
    changed();
    Ok(())
}

/// Followed no longer: what it was fetching by itself and has not begun goes with it.
pub fn unfollow(db: &Connection, feed_url: &str) -> rusqlite::Result<()> {
    if let Some(followed) = store::subscription(db, feed_url) {
        drop_waiting(&followed.folder);
    }
    store::unsubscribe(db, feed_url)?;
    changed();
    Ok(())
}

/// The episodes of the show in [folder] put in the queue by themselves and not begun, taken out
/// of it (dropWaiting): the show is no longer followed, or no longer fetches by itself. One
/// somebody asked for stays.
pub fn drop_waiting(folder: &str) {
    for job in crate::youtube::store::jobs() {
        let video = &job["video"];
        let queued = job["status"].as_str() == Some("queued");
        let ours = video["tape"]["name"].as_str() == Some(folder);
        let by_itself = video["discoverWifiOnly"].as_bool().unwrap_or(false) || job["automatic"].as_bool().unwrap_or(false);
        if queued && ours && by_itself
            && let Some(id) = job["id"].as_str()
        {
            crate::youtube::store::cancel(id);
        }
    }
}

/// The reading of each show under way, so that two asked at once do not both put the same
/// episodes in the queue.
static READING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// One show read again, and what it is owed fetched (refreshShow, readShow): answers with how
/// many episodes were put in the queue. As it stands once the feed has been read: let go of
/// meanwhile, nothing of it is written or fetched; its settings changed, the new ones count.
pub fn refresh_show(db: &Connection, feed_url: &str, now: i64) -> Result<usize, feed::Trouble> {
    // One at a time for a show: a second asking waits for the first.
    loop {
        let mut reading = READING.lock().unwrap_or_else(|p| p.into_inner());
        if !reading.iter().any(|f| f == feed_url) {
            reading.push(feed_url.to_string());
            break;
        }
        drop(reading);
        std::thread::sleep(Duration::from_millis(100));
    }
    let done = read_show(db, feed_url, now);
    READING.lock().unwrap_or_else(|p| p.into_inner()).retain(|f| f != feed_url);
    done
}

fn read_show(db: &Connection, feed_url: &str, now: i64) -> Result<usize, feed::Trouble> {
    let (show, episodes) = feed::fetch_show(feed_url)?;
    let Some(followed) = store::subscription(db, feed_url) else { return Ok(0) };
    let saved = store::save_episodes(db, feed_url, &episodes, now).and_then(|_| store::note_checked(db, feed_url, &show, now));
    if let Err(error) = saved {
        eprintln!("podcasts: {feed_url} could not be kept: {error}");
    }
    changed();
    if !followed.auto_download {
        return Ok(0);
    }
    let wanted = owed_newest(feed_url, &episodes, followed.keep, &asked());
    fetch_episodes(db, feed_url, &show, &wanted, How { automatic: true, by_itself: true }).map_err(|_| feed::Trouble::NotAFeed)
}

/// The shows due to be read again at [now]: never read, or not for six hours.
pub fn due(followed: &[Subscription], now: i64) -> Vec<&Subscription> {
    followed.iter().filter(|show| show.checked_at.is_none_or(|at| now - at >= CHECK_EVERY_MS)).collect()
}

/// Every followed show not read for a while, read again, one at a time (checkPodcasts).
pub fn check_podcasts(now: i64) {
    let Some(db) = shared() else { return };
    let followed = store::subscriptions(&db);
    for show in due(&followed, now) {
        if let Err(trouble) = refresh_show(&db, &show.feed_url, now) {
            eprintln!("podcasts: could not read {}: {trouble:?}", show.feed_url);
        }
    }
}

/// Tape [track] begun (fetchNextAfter): if it is an episode of a show that fetches the next, the
/// next fetched, as many as the show is set to.
pub fn fetch_next_after(track: &str) {
    let Some(db) = shared() else { return };
    let shows: Vec<Subscription> = store::subscriptions(&db).into_iter().filter(|show| show.fetch_next).collect();
    if shows.is_empty() {
        return;
    }
    let jobs = crate::youtube::store::jobs();
    let Some(playing) = jobs.iter().find(|job| job["trackId"].as_str() == Some(track)).and_then(|job| job["video"]["id"].as_str()) else { return };
    let asked: HashSet<String> = jobs.iter().filter_map(|job| job["video"]["id"].as_str().map(str::to_string)).collect();
    for show in shows {
        let episodes = store::saved_episodes(&db, &show.feed_url);
        if !episodes.iter().any(|episode| episode_id(&show.feed_url, &episode.guid) == playing) {
            continue;
        }
        let wanted = owed_next(&show.feed_url, &episodes, playing, show.next_count, &asked);
        if let Err(trouble) = fetch_episodes(&db, &show.feed_url, &show.show, &wanted, How { automatic: false, by_itself: true }) {
            eprintln!("podcasts: the next of {} could not be put in the queue: {trouble}", show.feed_url);
        }
        return;
    }
}

/// Keeps the followed podcasts up to date while the app runs (keepPodcastsChecked): a look soon
/// after it starts and every hour after, of which only the shows not read for six hours are
/// anything to; after each, [then] (the window's cleaning of heard episodes, cleanup.ts).
pub fn keep_checked(then: fn()) {
    let _ = std::thread::Builder::new().name("jukebox-podcasts".into()).spawn(move || {
        std::thread::sleep(FIRST_LOOK);
        loop {
            check_podcasts(library::now_ms());
            then();
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(guid: &str, at: Option<i64>) -> Episode {
        Episode { guid: guid.into(), title: format!("Episode {guid}"), url: format!("https://example.org/{guid}.mp3"), published_at: at, ..Episode::default() }
    }

    const FEED: &str = "https://feed.example/rss";

    /// The newest a show keeps fetched: as many as it keeps, newest first whichever way the feed
    /// lists them; one asked for before (fetched, then deleted) not fetched again, and not made
    /// up for with an older one.
    #[test]
    fn the_newest_as_many_as_are_kept() {
        let all = [episode("a", Some(1)), episode("b", Some(2)), episode("c", Some(3)), episode("d", Some(4)), episode("x", None)];
        let none = HashSet::new();
        let guids = |episodes: Vec<Episode>| episodes.into_iter().map(|e| e.guid).collect::<Vec<_>>();
        assert_eq!(guids(owed_newest(FEED, &all, 3, &none)), ["d", "c", "b"]);
        let deleted: HashSet<String> = [episode_id(FEED, "c")].into();
        assert_eq!(guids(owed_newest(FEED, &all, 3, &deleted)), ["d", "b"]);
        assert_eq!(guids(owed_newest(FEED, &all, 10, &none)), ["d", "c", "b", "a", "x"]);
    }

    /// The next after the one being heard, as many as the show's next_count, in the order they
    /// came out; those already asked for left out; none after the newest or for a stranger.
    #[test]
    fn the_next_after_the_one_heard() {
        let all = [episode("a", Some(1)), episode("b", Some(2)), episode("c", Some(3)), episode("d", Some(4)), episode("e", Some(5))];
        let none = HashSet::new();
        let guids = |episodes: Vec<Episode>| episodes.into_iter().map(|e| e.guid).collect::<Vec<_>>();
        let playing = episode_id(FEED, "b");
        assert_eq!(guids(owed_next(FEED, &all, &playing, 2, &none)), ["c", "d"]);
        assert_eq!(guids(owed_next(FEED, &all, &playing, 10, &none)), ["c", "d", "e"]);
        let fetched: HashSet<String> = [episode_id(FEED, "c")].into();
        assert_eq!(guids(owed_next(FEED, &all, &playing, 2, &fetched)), ["d"]);
        assert!(owed_next(FEED, &all, &episode_id(FEED, "e"), 3, &none).is_empty());
        assert!(owed_next(FEED, &all, "pod-stranger", 3, &none).is_empty());
    }

    /// Put in the queue as the phone puts them: tapes of the folder the show was followed under,
    /// waiting for a quiet time where they came by themselves.
    #[test]
    fn episodes_go_to_the_shows_folder() {
        let show = Show { title: "New Name".into(), author: Some("Host".into()), image: Some("https://x.example/s.jpg".into()), ..Show::default() };
        let videos = videos_of(FEED, &show, "Old Name", &[episode("a", Some(1_733_220_000_000))], How { automatic: true, by_itself: true }, true);
        let video = &videos[0];
        assert_eq!(video["tape"]["name"], "Old Name");
        assert_eq!(video["tape"]["album"], "Old Name");
        assert_eq!(video["channel"], "Host");
        assert_eq!(video["direct"], true);
        assert_eq!(video["discoverAutomatic"], true);
        assert_eq!(video["discoverWifiOnly"], true);
        let asked = &videos_of(FEED, &show, "Old Name", &[episode("a", None)], How::default(), true)[0];
        assert!(asked.get("discoverAutomatic").is_none() && asked.get("discoverWifiOnly").is_none());
        assert!(asked["tape"].get("date").is_none());
        assert_eq!(crate::tapes::shows::tape_folder_of("Music/Jukebox", "Old: Name?"), "Music/Jukebox/Tapes/Old Name");
    }

    /// Read again when never read, or six hours on.
    #[test]
    fn shows_are_read_again_after_six_hours() {
        let show = |checked: Option<i64>| Subscription {
            feed_url: format!("{checked:?}"),
            show: Show::default(),
            subscribed_at: 0,
            checked_at: checked,
            auto_download: true,
            keep: 3,
            fetch_next: false,
            next_count: 3,
            folder: String::new(),
        };
        let now = 10 * CHECK_EVERY_MS;
        let all = [show(None), show(Some(now - CHECK_EVERY_MS)), show(Some(now - CHECK_EVERY_MS + 1))];
        assert_eq!(due(&all, now).len(), 2);
    }
}
