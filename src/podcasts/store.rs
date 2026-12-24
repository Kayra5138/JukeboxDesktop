//! The podcasts followed and what their feeds were last seen to hold, in the shared database as
//! the phone keeps them (podcasts/store.ts: the `podcasts` and `podcast_episodes` tables).
//! Whether an episode has been fetched is not here: it is the download queue's, by the episode's
//! job. Following and letting go are logged for the sync (`tape.follow`, sync::lists).

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};

use super::episodes::{Episode, Show, newest_first, secure_picture};

/// A podcast followed (Subscription).
#[derive(Debug, Clone, PartialEq)]
pub struct Subscription {
    pub feed_url: String,
    pub show: Show,
    pub subscribed_at: i64,
    pub checked_at: Option<i64>,
    /// Whether new episodes are fetched by themselves.
    pub auto_download: bool,
    /// How many of the newest are kept fetched, for one that fetches by itself.
    pub keep: i64,
    /// Whether the episodes after the one being listened to are fetched.
    pub fetch_next: bool,
    /// How many after it.
    pub next_count: i64,
    /// Its folder of the Tapes folder: its name when it was followed, kept should it rename itself.
    pub folder: String,
}

/// How many of the newest a show keeps fetched, or fetches after the one heard (KEEP_RANGE).
pub const KEEP_RANGE: (i64, i64) = (1, 10);

/// No more than this many episodes of a show are remembered: a feed of thousands is its newest
/// few hundred (EPISODES_KEPT).
const EPISODES_KEPT: usize = 400;

const COLUMNS: &str = "feed_url, title, author, image, summary, subscribed_at, checked_at, auto_download, keep, fetch_next, next_count, folder";

fn subscription_of(row: &rusqlite::Row) -> rusqlite::Result<Subscription> {
    let title: String = row.get(1)?;
    let image: Option<String> = row.get(3)?;
    let folder: Option<String> = row.get(11)?;
    Ok(Subscription {
        feed_url: row.get(0)?,
        show: Show { title: title.clone(), author: row.get(2)?, image: secure_picture(image.as_deref()), summary: row.get(4)?, link: None },
        subscribed_at: row.get(5)?,
        checked_at: row.get(6)?,
        auto_download: row.get::<_, i64>(7)? == 1,
        keep: row.get(8)?,
        fetch_next: row.get::<_, i64>(9)? == 1,
        next_count: row.get(10)?,
        folder: folder.unwrap_or(title),
    })
}

/// The shows followed, by name (subscriptions): none where the table cannot be read.
pub fn subscriptions(db: &Connection) -> Vec<Subscription> {
    let read = || -> rusqlite::Result<Vec<Subscription>> {
        db.prepare(&format!("SELECT {COLUMNS} FROM podcasts ORDER BY title COLLATE NOCASE"))?.query_map([], subscription_of)?.collect()
    };
    read().unwrap_or_default()
}

pub fn subscription(db: &Connection, feed_url: &str) -> Option<Subscription> {
    db.query_row(&format!("SELECT {COLUMNS} FROM podcasts WHERE feed_url = ?1"), [feed_url], subscription_of).optional().ok().flatten()
}

/// Followed from [at] (subscribe): its details as the feed has them, its folder its name now.
pub fn subscribe(db: &Connection, feed_url: &str, show: &Show, at: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO podcasts (feed_url, title, author, image, summary, subscribed_at, checked_at, folder)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(feed_url) DO UPDATE SET title = excluded.title, author = excluded.author, image = excluded.image, summary = excluded.summary",
        params![feed_url, show.title, show.author, show.image, show.summary, at, at, show.title],
    )?;
    crate::sync::lists::follow_changed(db, feed_url);
    Ok(())
}

/// Followed no longer (unsubscribe). What was fetched of it stays, as files are not taken away
/// unasked.
pub fn unsubscribe(db: &Connection, feed_url: &str) -> rusqlite::Result<()> {
    let work = crate::db::work(db)?;
    work.execute("DELETE FROM podcasts WHERE feed_url = ?1", [feed_url])?;
    work.execute("DELETE FROM podcast_episodes WHERE feed_url = ?1", [feed_url])?;
    crate::sync::lists::follow_changed(&work, feed_url);
    work.commit()
}

fn clamp(value: i64) -> i64 {
    value.clamp(KEEP_RANGE.0, KEEP_RANGE.1)
}

pub fn set_auto_download(db: &Connection, feed_url: &str, on: bool) -> rusqlite::Result<()> {
    db.execute("UPDATE podcasts SET auto_download = ?1 WHERE feed_url = ?2", params![on as i64, feed_url]).map(|_| ())
}

pub fn set_fetch_next(db: &Connection, feed_url: &str, on: bool) -> rusqlite::Result<()> {
    db.execute("UPDATE podcasts SET fetch_next = ?1 WHERE feed_url = ?2", params![on as i64, feed_url]).map(|_| ())
}

/// How many after the one heard are fetched (setNextCount): it travels to the other device.
pub fn set_next_count(db: &Connection, feed_url: &str, count: i64) -> rusqlite::Result<()> {
    db.execute("UPDATE podcasts SET next_count = ?1 WHERE feed_url = ?2", params![clamp(count), feed_url])?;
    crate::sync::lists::follow_changed(db, feed_url);
    Ok(())
}

pub fn set_keep(db: &Connection, feed_url: &str, keep: i64) -> rusqlite::Result<()> {
    db.execute("UPDATE podcasts SET keep = ?1 WHERE feed_url = ?2", params![clamp(keep), feed_url]).map(|_| ())
}

/// The show's details as its feed now has them, and that it was looked at (noteChecked).
pub fn note_checked(db: &Connection, feed_url: &str, show: &Show, at: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE podcasts SET title = ?1, author = ?2, image = ?3, summary = ?4, checked_at = ?5 WHERE feed_url = ?6",
        params![show.title, show.author, show.image, show.summary, at, feed_url],
    )?;
    crate::sync::lists::follow_changed(db, feed_url);
    Ok(())
}

/// The guids of the episodes of [feed_url] seen before (knownGuids).
pub fn known_guids(db: &Connection, feed_url: &str) -> HashSet<String> {
    let read = || -> rusqlite::Result<HashSet<String>> {
        db.prepare("SELECT guid FROM podcast_episodes WHERE feed_url = ?1")?.query_map([feed_url], |r| r.get(0))?.collect()
    };
    read().unwrap_or_default()
}

/// [episodes] remembered as seen, and the oldest past what is kept let go (saveEpisodes): the
/// newest of them, whichever way round the feed lists them.
pub fn save_episodes(db: &Connection, feed_url: &str, episodes: &[Episode], at: i64) -> rusqlite::Result<()> {
    let work = crate::db::work(db)?;
    {
        let mut insert = work.prepare(
            "INSERT INTO podcast_episodes (feed_url, guid, title, url, published_at, duration_sec, image, summary, chapters_url, transcript_url, transcript_type, seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(feed_url, guid) DO UPDATE SET title = excluded.title, url = excluded.url,
               published_at = excluded.published_at, duration_sec = excluded.duration_sec, image = excluded.image, summary = excluded.summary,
               chapters_url = excluded.chapters_url, transcript_url = excluded.transcript_url, transcript_type = excluded.transcript_type",
        )?;
        for episode in newest_first(episodes).iter().take(EPISODES_KEPT) {
            insert.execute(params![
                feed_url,
                episode.guid,
                episode.title,
                episode.url,
                episode.published_at,
                episode.duration_sec,
                episode.image,
                episode.summary,
                episode.chapters_url,
                episode.transcript_url,
                episode.transcript_type,
                at
            ])?;
        }
    }
    work.execute(
        "DELETE FROM podcast_episodes WHERE feed_url = ?1 AND guid NOT IN (
           SELECT guid FROM podcast_episodes WHERE feed_url = ?1 ORDER BY published_at DESC LIMIT ?2)",
        params![feed_url, EPISODES_KEPT as i64],
    )?;
    work.commit()
}

/// The episodes of [feed_url] as last seen, newest first (savedEpisodes).
pub fn saved_episodes(db: &Connection, feed_url: &str) -> Vec<Episode> {
    let read = || -> rusqlite::Result<Vec<Episode>> {
        db.prepare(
            "SELECT guid, title, url, published_at, duration_sec, image, summary, chapters_url, transcript_url, transcript_type
             FROM podcast_episodes WHERE feed_url = ?1 ORDER BY published_at DESC",
        )?
        .query_map([feed_url], |r| {
            let image: Option<String> = r.get(5)?;
            Ok(Episode {
                guid: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                published_at: r.get(3)?,
                duration_sec: r.get(4)?,
                image: secure_picture(image.as_deref()),
                summary: r.get(6)?,
                chapters_url: r.get(7)?,
                transcript_url: r.get(8)?,
                transcript_type: r.get(9)?,
            })
        })?
        .collect()
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        db
    }

    fn episode(guid: &str, at: Option<i64>) -> Episode {
        Episode { guid: guid.into(), title: format!("Episode {guid}"), url: format!("https://example.org/{guid}.mp3"), published_at: at, ..Episode::default() }
    }

    /// Followed with the phone's defaults (three of the newest kept, fetched by themselves, the
    /// next three after the one heard where asked), its settings kept within their range, let go
    /// with its episodes.
    #[test]
    fn follows_and_lets_go_as_the_phone_does() {
        let db = database();
        let show = Show { title: "Talk: A Show?".into(), author: Some("Ada".into()), image: Some("http://x.example/a.jpg".into()), ..Show::default() };
        subscribe(&db, "https://feed", &show, 5).unwrap();
        let followed = subscription(&db, "https://feed").unwrap();
        assert!(followed.auto_download && !followed.fetch_next);
        assert_eq!((followed.keep, followed.next_count, followed.subscribed_at, followed.checked_at), (3, 3, 5, Some(5)));
        assert_eq!(followed.folder, "Talk: A Show?");
        assert_eq!(followed.show.image.as_deref(), Some("https://x.example/a.jpg"));
        set_keep(&db, "https://feed", 40).unwrap();
        set_next_count(&db, "https://feed", 0).unwrap();
        set_fetch_next(&db, "https://feed", true).unwrap();
        let followed = subscription(&db, "https://feed").unwrap();
        assert_eq!((followed.keep, followed.next_count, followed.fetch_next), (10, 1, true));
        // Renamed by its feed, its folder stays the one it was followed under.
        note_checked(&db, "https://feed", &Show { title: "New Name".into(), ..show.clone() }, 9).unwrap();
        let followed = subscription(&db, "https://feed").unwrap();
        assert_eq!((followed.show.title.as_str(), followed.folder.as_str(), followed.checked_at), ("New Name", "Talk: A Show?", Some(9)));
        save_episodes(&db, "https://feed", &[episode("a", Some(1)), episode("b", Some(3)), episode("c", None)], 9).unwrap();
        assert_eq!(saved_episodes(&db, "https://feed").iter().map(|e| e.guid.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        assert_eq!(known_guids(&db, "https://feed").len(), 3);
        unsubscribe(&db, "https://feed").unwrap();
        assert!(subscription(&db, "https://feed").is_none());
        assert!(saved_episodes(&db, "https://feed").is_empty());
    }

    /// A feed of thousands is remembered as its newest four hundred.
    #[test]
    fn remembers_the_newest_four_hundred() {
        let db = database();
        let many: Vec<Episode> = (0..450).map(|n| episode(&format!("e{n}"), Some(n))).collect();
        save_episodes(&db, "https://feed", &many, 1).unwrap();
        let kept = saved_episodes(&db, "https://feed");
        assert_eq!(kept.len(), 400);
        assert_eq!(kept[0].guid, "e449");
        assert_eq!(kept[399].guid, "e50");
    }
}
