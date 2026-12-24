//! The podcasts followed, as the phone keeps them in the shared database (`podcasts`, see
//! src/lib/podcasts/store.ts), and which of them a tape is an episode of: the one whose folder
//! of the Tapes folder it is in, which is where every episode of it is put (series.ts). Their
//! feeds are read and their episodes fetched by src/podcasts; a show's episodes here are the
//! tapes in its folder.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::Connection;

use crate::backup::js_trim;
use crate::folders::folder_key;

/// A followed show (Subscription), as far as the library shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Show {
    pub feed_url: String,
    pub title: String,
    pub author: Option<String>,
    pub subscribed_at: i64,
    /// Its picture, as its feed gives it (the case it stands in on the bookcase).
    pub image: Option<String>,
    /// The name of its folder of the Tapes folder: its name when it was followed.
    pub folder: String,
}

/// The followed shows, by name (subscriptions): none where the table cannot be read.
pub fn subscriptions(shared: &Connection) -> Vec<Show> {
    let read = || -> rusqlite::Result<Vec<Show>> {
        let mut query =
            shared.prepare("SELECT feed_url, title, author, subscribed_at, folder, image FROM podcasts ORDER BY title COLLATE NOCASE")?;
        let rows = query.query_map([], |row| {
            let title: String = row.get(1)?;
            let folder: Option<String> = row.get(4)?;
            Ok(Show {
                feed_url: row.get(0)?,
                author: row.get(2)?,
                subscribed_at: row.get(3)?,
                image: crate::podcasts::episodes::secure_picture(row.get::<_, Option<String>>(5)?.as_deref()),
                folder: folder.unwrap_or_else(|| title.clone()),
                title,
            })
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

static UNFIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\/:*?"<>|\x00-\x1f]"#).expect("what a path cannot hold"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("spaces"));
static DOTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\.+|\.+$").expect("dots"));

/// [name] as a folder may be called: without what a path cannot hold, not too long, and never
/// nothing (folderNameOf).
pub fn folder_name_of(name: &str, otherwise: &str) -> String {
    let plain = UNFIT.replace_all(name, " ");
    let plain = SPACES.replace_all(&plain, " ");
    let plain = DOTS.replace_all(js_trim(&plain), "");
    let short: String = js_trim(&plain).chars().take(80).collect();
    let short = js_trim(&short);
    if short.is_empty() { otherwise.to_string() } else { short.to_string() }
}

/// The folder a tape called [name] is put in, in the library at [root] (tapeFolderOf).
pub fn tape_folder_of(root: &str, name: &str) -> String {
    let base = root.trim_matches('/');
    format!("{}Tapes/{}", if base.is_empty() { String::new() } else { format!("{base}/") }, folder_name_of(name, "Tape"))
}

/// A show's episodes' folder as it is compared: lowered (seriesFolderOf).
pub fn series_folder_of(show: &Show, root: &str) -> String {
    folder_key(&tape_folder_of(root, &show.folder)).to_lowercase()
}

/// The followed shows by the folder their episodes are in (seriesByFolder).
pub fn series_by_folder(followed: &[Show], root: &str) -> HashMap<String, Show> {
    followed.iter().map(|show| (series_folder_of(show, root), show.clone())).collect()
}

/// The show a tape in [folder] is an episode of, if any (seriesOf).
pub fn series_of<'a>(folder: &str, series: &'a HashMap<String, Show>) -> Option<&'a Show> {
    let key = folder_key(folder).to_lowercase();
    if key.is_empty() { None } else { series.get(&key) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A show's folder named as the phone names it, from names a path cannot hold as they are.
    #[test]
    fn names_folders_as_the_phone_does() {
        let phone: serde_json::Value = serde_json::from_str(include_str!("../../data/tapes.json")).unwrap();
        for case in phone["folders"].as_array().unwrap() {
            let (root, name, theirs) = (case[0].as_str().unwrap(), case[1].as_str().unwrap(), case[2].as_str().unwrap());
            assert_eq!(tape_folder_of(root, name), theirs, "{name:?}");
        }
    }
}
