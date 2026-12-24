//! Looking many songs up at once, as the phone does only when asked (the phone's
//! metadata/bulk.ts, pipeline.ts, albumLookup.ts, album/rest.ts and covers.ts): Tags' "Look up
//! missing" over the whole library, covers alone for the whole library (Tags' Select all and
//! Look up covers), and a record's page's "Look up this album". One run at a time for the whole
//! app, as on the phone: two would share the services' pace and double what is asked of them. It
//! goes on behind whatever page is open, says how far it has got where a run is shown, and is
//! stopped by Stop; what was found before a stop stays written, and a run begun again passes over
//! what was tried, so it carries on where it stopped.
//!
//! Every row, tag and cover is written as the phone writes it (`store`, the details' and the
//! covers' writes), so a backup back to the phone carries them; a cover is kept in
//! `album-artwork` under the phone's name for it (`covers::artwork`), and the covers are made
//! again as soon as some have landed.

//! The runs themselves, what is shown of them and the buttons that start them are the window's
//! (crates/app, lookup/); here are the steps and the real catalogues and database they use.

pub mod album;
pub mod pipeline;
// Where a download belongs, read by Discover (verify.rs), which nothing shows yet.
#[allow(dead_code)]
pub mod placement;
pub mod records;
pub mod rest;
pub mod store;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};

use rusqlite::Connection;
use serde_json::Value;

use crate::covers::spread::Fill;
use crate::details::Asked;
use crate::details::itunes::{Itunes, Match as AppleMatch};
use crate::details::musicbrainz::{Match as BrainzMatch, MusicBrainz};
use crate::details::store::{Row, TagSource};
use crate::library::Track;
use crate::web::Failure;
use crate::{db, places};
use album::AlbumDeps;
use pipeline::{Catalogues, Covers, Mode, Outcome, Progress, Store};
use rest::{AlbumRest, Owned, RestFailure};

/// The window's `lookup::describe` (crates/app).
pub static DESCRIBE: crate::hook::Hook<fn(&str)> = crate::hook::Hook::new();

/// A song that has just been downloaded, looked up as the phone describes a download (the
/// window's `lookup::describe`, which runs it beside whatever run is shown).
pub fn describe(id: &str) {
    if let Some(describe) = DESCRIBE.get() {
        describe(id);
    }
}

// ---- the real catalogues and database ----

/// The two catalogues as the app asks them, and the app's own copy of a picture.
pub struct Web<'a> {
    pub brainz: &'a MusicBrainz<'a>,
    pub apple: &'a Itunes<'a>,
}

impl Catalogues for Web<'_> {
    fn musicbrainz(&self, asked: &Asked) -> Result<Option<BrainzMatch>, Failure> {
        self.brainz.lookup_track(asked)
    }

    fn itunes(&self, asked: &Asked) -> Result<Option<AppleMatch>, Failure> {
        self.apple.lookup_track(asked)
    }

    fn download(&self, url: &str) -> Result<String, Failure> {
        let kept = crate::covers::artwork::download(url)?;
        url::Url::from_file_path(&kept).map(|uri| uri.to_string()).map_err(|()| Failure::Unreadable)
    }
}

/// MusicBrainz's answers about records kept for a while (album/index.ts `remembering`): a record
/// is two or three of them, so these are the last few records looked at.
static REMEMBERED: LazyLock<Mutex<VecDeque<(String, Value)>>> = LazyLock::new(Mutex::default);
const REMEMBER: usize = 12;

fn remembering(brainz: &MusicBrainz, path: &str) -> Result<Value, Failure> {
    let kept = REMEMBERED.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(asked, _)| asked == path).map(|(_, v)| v.clone());
    if let Some(kept) = kept {
        return Ok(kept);
    }
    let answer = brainz.get_path(path)?;
    let mut remembered = REMEMBERED.lock().unwrap_or_else(|p| p.into_inner());
    if remembered.len() >= REMEMBER {
        remembered.pop_front();
    }
    remembered.push_back((path.to_string(), answer.clone()));
    Ok(answer)
}

/// The shared database as a run writes it.
pub struct DbStore {
    pub db: Connection,
}

impl Store for DbStore {
    fn filter_unenriched(&mut self, ids: &[String]) -> rusqlite::Result<Vec<String>> {
        store::filter_unenriched(&self.db, ids)
    }
    fn manual_track_ids(&mut self) -> rusqlite::Result<HashSet<String>> {
        store::manual_track_ids(&self.db)
    }
    fn save_metadata(&mut self, entry: &Row) -> rusqlite::Result<bool> {
        crate::details::store::save(&self.db, entry, crate::details::now_ms())
    }
    fn save_lookup_tags(&mut self, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()> {
        store::save_lookup_tags(&self.db, id, tags, source)
    }
    fn save_credit(&mut self, credit: &str, one_artist: bool) -> rusqlite::Result<()> {
        store::save_credit(&self.db, credit, one_artist, crate::details::now_ms())
    }
    fn read_all_metadata(&mut self) -> rusqlite::Result<HashMap<String, Row>> {
        crate::details::store::read_all(&self.db)
    }
    fn read_shared_covers(&mut self) -> rusqlite::Result<HashMap<String, String>> {
        crate::covers::held::shared_covers(&self.db)
    }
    fn fill_covers(&mut self, fills: &[Fill]) -> rusqlite::Result<Vec<String>> {
        crate::covers::spread::fill_covers(&self.db, fills, crate::details::now_ms())
    }
    fn mark_cover_searched(&mut self, ids: &[String]) -> rusqlite::Result<()> {
        store::mark_cover_searched(&self.db, ids, crate::details::now_ms())
    }
}

/// A record looked up as a whole, with the real catalogues and database (enrichAlbum).
pub struct RecordDeps<'a> {
    pub db: Connection,
    pub web: &'a Web<'a>,
    pub stop: &'a (dyn Fn() -> bool + Sync),
    pub library: &'a [Track],
    pub own: &'a (dyn Fn(&str) -> bool + Sync),
}

impl AlbumDeps for RecordDeps<'_> {
    fn release(&mut self, name: &str, artist: Option<&str>, tracks: &[Owned]) -> Result<AlbumRest, RestFailure> {
        rest::find_album_rest(name, artist, tracks, &|path| remembering(self.web.brainz, path))
    }
    fn genres(&mut self, group_id: &str) -> Result<Vec<String>, Failure> {
        self.web.brainz.record_genres(group_id)
    }
    fn cover(&mut self, album: &str, artist: Option<&str>, tracks: usize) -> Result<Option<String>, Failure> {
        self.web.apple.search_album_cover(album, artist, tracks)
    }
    fn download(&mut self, url: &str) -> Result<String, Failure> {
        self.web.download(url)
    }
    fn pictures(&mut self, ids: &[String]) -> HashMap<String, bool> {
        ids.iter().map(|id| (id.clone(), (self.own)(id))).collect()
    }
    fn read_all_metadata(&mut self) -> rusqlite::Result<HashMap<String, Row>> {
        crate::details::store::read_all(&self.db)
    }
    fn save_metadata(&mut self, entry: &Row) -> rusqlite::Result<bool> {
        crate::details::store::save(&self.db, entry, crate::details::now_ms())
    }
    fn save_lookup_tags(&mut self, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()> {
        store::save_lookup_tags(&self.db, id, tags, source)
    }
    fn choose_covers(&mut self, ids: &[String], uri: &str, keep: &HashSet<String>) -> rusqlite::Result<Vec<String>> {
        store::choose_covers(&self.db, ids, uri, crate::details::now_ms(), keep)
    }
    fn forget_metadata(&mut self, ids: &[String]) -> rusqlite::Result<()> {
        store::forget_found(&self.db, ids)
    }
    fn look_up_each(&mut self, tracks: &[Track], on_progress: &(dyn Fn(&Progress) + Sync)) -> rusqlite::Result<Outcome> {
        let shared = db::open(&places::database())?;
        let covers = Covers { library: self.library, has_own_picture: self.own };
        pipeline::run(tracks, on_progress, self.stop, DbStore { db: shared }, self.web, Some(covers), Mode::Everything)
    }
    fn stopped(&self) -> bool {
        (self.stop)()
    }
}
