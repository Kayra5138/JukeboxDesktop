//! A song's details, to read and to put right, as the phone has them (its details screen,
//! components/details, lib/metadata, db/metadata.ts, db/tags.ts, lib/filetags): what the file
//! says, what the shared database keeps over it (`track_metadata`, `track_tags`), how it has been
//! listened to, and the file's own facts; a lookup of its names (Apple and MusicBrainz asked at
//! once, Apple's answer put in while MusicBrainz is still asked) and of its tags; Save writing
//! the row the phone writes, as somebody's own; and, on a button of its own, the details written
//! into the file itself.
//!
//! The deciding is the phone's, ported file for file and held to its answers (data/details.json):
//! genres.rs, musicbrainz.rs, itunes.rs, single.rs, edit.rs, store.rs, filetags.rs (jukebox_logic's
//! details). This file is the errands: the page opened over the tab the song was in, the lookups on threads of their own,
//! what they found handed to the window.
//!
//! The way in, for whatever opens a song's details (the song menu): `Details.open(id)` in Slint,
//! [open] in Rust.

mod lyrics;
pub mod many;
#[cfg(test)]
mod window_tests;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use rusqlite::Connection;
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::library::Track;
use crate::songs::Rows;
use crate::web::Failure;
use crate::covers::held;
use crate::{AppWindow, Details, DetailsFact, DetailsField, DetailsTag, DetailsWords, NoteTone, covers, db, places, playing, settings};
pub use jukebox_logic::details::*;
use edit::{FileSays, Fields};
use filetags::FileWrite;
use cover::Cover;
use single::{FoundGeneral, Source};
use store::{Row, TagEdit, TagSource};
use words::{put, words};

/// Which lookup is wanted now, counted: one for a song left or looked up again stops at its next
/// request and says nothing (the phone's AbortController).
static ASKING: AtomicU64 = AtomicU64::new(0);

/// A song's details as the page holds them while it is open.
struct Open {
    track: Track,
    file: FileSays,
    stored: Option<Row>,
    fields: Fields,
    /// What the cover is to be once saved: kept, chosen (by hand, the record's, or a lookup's),
    /// or taken off.
    cover: Cover,
    /// The cover the app holds for the song: its row's own, or the one its record gave it
    /// (readArtwork).
    held: Option<String>,
    tags: Vec<TagEdit>,
    kept_tags: Vec<TagEdit>,
    draft: String,
    /// Another song's details asked for while this one had something not saved.
    pending: Option<String>,
    lyrics: lyrics::Tab,
}

impl Open {
    /// The boxes as they would be were nothing typed.
    fn as_saved(&self) -> Fields {
        edit::fields_of(&self.file, self.stored.as_ref())
    }

    fn general_unsaved(&self) -> bool {
        self.cover.changed() || self.fields != self.as_saved()
    }

    fn tags_unsaved(&self) -> bool {
        let names = |list: &[TagEdit]| list.iter().map(|t| t.tag.clone()).collect::<Vec<_>>();
        names(&self.tags) != names(&self.kept_tags) || !crate::text::trim_js(&self.draft).is_empty()
    }

    /// Something typed or chosen and not kept, on any of the three tabs (useUnsavedGuard).
    fn unsaved(&self) -> bool {
        self.general_unsaved() || self.tags_unsaved() || self.lyrics.changed()
    }

    /// The song with what is kept laid over it, as a lookup of its tags asks about it.
    fn shown(&self) -> Asked {
        let stored = self.stored.as_ref();
        Asked {
            title: edit::title_shown(&self.file, stored, names()),
            artist: edit::artist_shown(&self.file, stored, names()),
            album: edit::album_shown(&self.file, stored),
            duration_sec: self.track.duration_sec,
        }
    }
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static ROWS: RefCell<Option<Rc<Rows>>> = const { RefCell::new(None) };
}

fn with_open<T>(work: impl FnOnce(&mut Open) -> T) -> Option<T> {
    OPEN.with(|open| open.borrow_mut().as_mut().map(work))
}

fn this_year() -> i64 {
    i64::from(crate::stats::clock::Calendar::here().fields(now_ms()).year)
}

/// The shared database; a test's own where a test keeps its settings apart (settings::keep_in).
fn shared() -> rusqlite::Result<Connection> {
    db::open(&settings::database())
}

/// The page's words and what is pressed on it.
pub fn attach(window: &AppWindow, rows: Rc<Rows>) {
    ROWS.with(|kept| *kept.borrow_mut() = Some(rows));
    connect(window);

    // JUKEBOX_DETAILS_MANY=<n> opens the edit of the library's first n songs together, for
    // pictures of that page.
    if let Some(count) = std::env::var("JUKEBOX_DETAILS_MANY").ok().and_then(|n| n.parse::<usize>().ok()) {
        let tracks: Vec<Track> = ROWS.with(|rows| rows.borrow().as_ref().map(|rows| rows.library()).unwrap_or_default()).into_iter().take(count).collect();
        many::open(window, tracks);
    }
    // JUKEBOX_DETAILS=<n> opens the details of the library's n-th song (or of the song of that
    // id), for pictures of the page; JUKEBOX_DETAILS_PANE=<0–2> on another of its tabs.
    if let Ok(wanted) = std::env::var("JUKEBOX_DETAILS") {
        let id = ROWS.with(|rows| {
            let library = rows.borrow().as_ref().map(|rows| rows.library()).unwrap_or_default();
            match wanted.parse::<usize>() {
                Ok(at) => library.get(at).map(|t| t.id.clone()),
                Err(_) => Some(wanted.clone()),
            }
        });
        if let Some(id) = id {
            open(window, &id);
            if let Some(pane) = std::env::var("JUKEBOX_DETAILS_PANE").ok().and_then(|s| s.parse().ok()) {
                window.global::<Details>().set_pane(pane);
            }
            // JUKEBOX_LYRICS_LOOK=1 searches for the song's words on its Lyrics tab as Search
            // would, LRCLIB asked once, for a picture of the answers (with JUKEBOX_SNAPSHOT_AT).
            if std::env::var_os("JUKEBOX_LYRICS_LOOK").is_some() {
                window.global::<Details>().set_pane(2);
                lyrics::look(window);
            }
        }
    }
}

/// The page's words put in, and what is pressed on it answered; in a language chosen, the
/// words and the song open said again.
fn connect(window: &AppWindow) {
    said(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        let Some(window) = weak.upgrade() else { return };
        said(&window);
        let id = with_open(|open| open.track.id.clone());
        if let Some(id) = id {
            let database = shared().ok();
            window.global::<Details>().set_listening(model(listening_facts(database.as_ref(), &id)));
            lyrics::show(&window);
            show_fields(&window);
            show_tags(&window);
        }
    });
    connect_presses(window);
}

/// The page's own words, in the language in use.
fn said(window: &AppWindow) {
    let details = window.global::<Details>();
    let w = words();
    let mut said = DetailsWords {
        bar: w.bar.as_str().into(),
        tabs: model(w.tabs.iter().map(|t| SharedString::from(t.as_str())).collect()),
        look_up: w.look_up.as_str().into(),
        save: w.save.as_str().into(),
        keep_cover: w.keep_cover.as_str().into(),
        choose_picture: w.choose_picture.as_str().into(),
        remove_cover: w.remove_cover.as_str().into(),
        no_cover: w.no_cover.as_str().into(),
        look_up_hint: w.look_up_hint.as_str().into(),
        save_hint: w.save_hint.as_str().into(),
        discard_edit: w.discard.as_str().into(),
        in_file: w.in_file.as_str().into(),
        write_to_file: w.write_to_file.as_str().into(),
        save_first: w.save_first.as_str().into(),
        write_hint: w.write_hint.as_str().into(),
        cannot_write: w.cannot_write.as_str().into(),
        listening: w.listening.as_str().into(),
        file: w.file.as_str().into(),
        tags_look_up_hint: w.tags_look_up_hint.as_str().into(),
        tags_save_hint: w.tags_save_hint.as_str().into(),
        tags_label: w.editor_label.as_str().into(),
        tag_add: w.editor_add.as_str().into(),
        ..DetailsWords::default()
    };
    lyrics::put_words(&mut said);
    many::put_words(&mut said);
    details.set_words(said);
}

/// What is pressed on the page, answered.
fn connect_presses(window: &AppWindow) {
    let details = window.global::<Details>();
    let weak = window.as_weak();
    let on = move |work: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(window) = weak.upgrade() {
                work(&window);
            }
        }
    };
    details.on_back(on(back));
    details.on_look_up(on(look_up));
    details.on_save(on(save));
    details.on_discard_edit(on(discard_edit));
    details.on_keep_cover(on(keep_cover));
    details.on_choose_cover(on(choose_cover));
    details.on_remove_cover(on(remove_cover));
    details.on_write_file(on(write_file));
    details.on_tags_look_up(on(tags_look_up));
    details.on_tags_save(on(tags_save));
    lyrics::connect(window);
    many::connect(window);
    let weak = window.as_weak();
    details.on_open(move |id| {
        if let Some(window) = weak.upgrade() {
            open(&window, &id);
        }
    });
    let weak = window.as_weak();
    details.on_edit(move |at, text| {
        let Some(window) = weak.upgrade() else { return };
        with_open(|open| {
            if let Some(field) = open.fields.get_mut(at.max(0) as usize) {
                *field = text.to_string();
            }
        });
        refresh(&window);
    });
    let weak = window.as_weak();
    details.on_draft_edited(move |text| {
        let Some(window) = weak.upgrade() else { return };
        with_open(|open| open.draft = text.to_string());
        refresh(&window);
    });
    let weak = window.as_weak();
    details.on_tag_add(move |raw| {
        let Some(window) = weak.upgrade() else { return };
        // The one spelling tags are kept in, so that holding shift is not a decision (TagEditor's add).
        let tag = crate::order::canonical_label(&raw);
        with_open(|open| {
            if !tag.is_empty() && !open.tags.iter().any(|t| t.tag == tag) {
                open.tags.push(TagEdit { tag, source: TagSource::Manual });
            }
            open.draft.clear();
        });
        window.global::<Details>().set_draft(SharedString::new());
        show_tags(&window);
    });
    let weak = window.as_weak();
    details.on_tag_move(move |at, by| {
        let Some(window) = weak.upgrade() else { return };
        with_open(|open| {
            let (at, to) = (at.max(0) as usize, at + by);
            if to >= 0 && (to as usize) < open.tags.len() && at < open.tags.len() {
                open.tags.swap(at, to as usize);
            }
        });
        show_tags(&window);
    });
    let weak = window.as_weak();
    details.on_tag_remove(move |at| {
        let Some(window) = weak.upgrade() else { return };
        with_open(|open| {
            if (at.max(0) as usize) < open.tags.len() {
                open.tags.remove(at as usize);
            }
        });
        show_tags(&window);
    });
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// A song's details opened over the tab that is open, by the song's id. Asked about first where
/// another song's are open with something not saved.
pub fn open(window: &AppWindow, id: &str) {
    // From the edit of several songs, asked about first where something is typed there.
    if many::is_open() {
        let id = id.to_string();
        many::leave(window, move |window| open(window, &id));
        return;
    }
    let unsaved = with_open(|open| open.track.id != id && open.unsaved());
    if unsaved == Some(true) {
        with_open(|open| open.pending = Some(id.to_string()));
        ask_to_leave(window);
        return;
    }
    let track = ROWS.with(|rows| rows.borrow().as_ref().and_then(|rows| rows.library().into_iter().find(|t| t.id == id)));
    let Some(track) = track else { return };
    show(window, track, shared().ok().as_ref());
}

/// Reads everything there is about [track] and shows it, from the top, on its first tab.
fn show(window: &AppWindow, track: Track, database: Option<&Connection>) {
    ASKING.fetch_add(1, Ordering::SeqCst);
    let stored = database.and_then(|db| store::read(db, &track.id).ok().flatten());
    let held = database.and_then(|db| store::read_artwork(db, &track.id).ok().flatten());
    let tags = database.and_then(|db| store::tags(db, &track.id).ok()).unwrap_or_default();
    let file = file_says(&track);
    let fields = edit::fields_of(&file, stored.as_ref());
    let details = window.global::<Details>();
    details.set_many(false);
    details.set_shown(true);
    details.set_tab(window.get_tab());
    details.set_pane(0);
    details.set_looking(false);
    details.set_tags_looking(false);
    details.set_writing(false);
    details.set_draft(SharedString::new());
    tell(window, "", false);
    tell_tags(window, "", false);
    tell_file(window, "", NoteTone::Muted);
    details.set_listening(model(listening_facts(database, &track.id)));
    let words = lyrics::read(database, &track.id);
    let asked = Asked {
        title: edit::title_shown(&file, stored.as_ref(), names()),
        artist: edit::artist_shown(&file, stored.as_ref(), names()),
        ..Asked::default()
    };
    details.set_lyrics_query(lyrics::query_for(&asked.title, asked.artist.as_deref()).into());
    OPEN.with(|open| {
        *open.borrow_mut() = Some(Open {
            track,
            file,
            stored,
            fields,
            cover: Cover::Kept,
            held,
            kept_tags: tags.clone(),
            tags,
            draft: String::new(),
            pending: None,
            lyrics: words,
        })
    });
    show_fields(window);
    show_tags(window);
    lyrics::show(window);
    show_cover(window);
}

/// What the head, the boxes and the buttons say now.
fn refresh(window: &AppWindow) {
    let details = window.global::<Details>();
    let Some((title, artist, unsaved, can_save, manual, facts, writable, chosen, removable)) = with_open(|open| {
        let stored = open.stored.as_ref();
        let general = open.general_unsaved();
        let valid = complaints(&open.fields).iter().all(Option::is_none);
        (
            edit::title_shown(&open.file, stored, names()),
            edit::artist_shown(&open.file, stored, names()).unwrap_or_default(),
            open.unsaved(),
            general && valid,
            stored.is_some_and(Row::manual),
            file_facts(&open.track, stored),
            filetags::writable(Some(&open.track.filename)),
            open.cover.changed(),
            open.cover.removable(stored, open.held.as_deref()),
        )
    }) else {
        return;
    };
    details.set_title(title.into());
    details.set_artist(artist.into());
    details.set_unsaved(unsaved);
    details.set_can_save(can_save);
    details.set_manual(manual);
    details.set_facts(model(facts));
    details.set_writable(writable);
    details.set_cover_chosen(chosen);
    details.set_cover_removable(removable);
    let tags_changed = with_open(|open| {
        let names = |list: &[TagEdit]| list.iter().map(|t| t.tag.clone()).collect::<Vec<_>>();
        names(&open.tags) != names(&open.kept_tags)
    });
    details.set_tags_can_save(tags_changed == Some(true));
    // The complaints under the boxes, in the boxes' model, each only where it changed.
    let shown = details.get_fields();
    let Some(fields) = with_open(|open| open.fields.clone()) else { return };
    let said = complaints(&fields);
    for (at, complaint) in said.iter().enumerate() {
        if let Some(mut row) = slint::Model::row_data(&shown, at) {
            let complaint = SharedString::from(complaint.as_deref().unwrap_or(""));
            if row.complaint != complaint || row.value.as_str() != fields[at] {
                row.complaint = complaint;
                row.value = fields[at].as_str().into();
                slint::Model::set_row_data(&shown, at, row);
            }
        }
    }
}

/// What each box that takes a number is told about what is in it (numberComplaint).
fn complaints(fields: &Fields) -> Vec<Option<String>> {
    let w = words();
    let year = this_year();
    (0..fields.len())
        .map(|at| {
            let text = crate::text::trim_js(&fields[at]);
            if text.is_empty() {
                return None;
            }
            match at {
                edit::YEAR => single::typed_year(text, year).is_none().then(|| w.not_a_year.clone()),
                edit::TRACK | edit::DISC => single::typed_place(text).is_none().then(|| w.not_a_place.clone()),
                _ => None,
            }
        })
        .collect()
}

/// The boxes laid out again from what the page holds: on opening, after a lookup or a save.
fn show_fields(window: &AppWindow) {
    let Some(fields) = with_open(|open| open.fields.clone()) else { return };
    let said = complaints(&fields);
    let rows = words()
        .fields
        .iter()
        .zip(fields.iter())
        .zip(said)
        .map(|((label, value), complaint)| DetailsField {
            label: label.as_str().into(),
            value: value.as_str().into(),
            complaint: complaint.unwrap_or_default().into(),
        })
        .collect();
    window.global::<Details>().set_fields(model(rows));
    refresh(window);
}

fn show_tags(window: &AppWindow) {
    let w = words();
    let Some(tags) = with_open(|open| open.tags.clone()) else { return };
    let rows = tags
        .iter()
        .map(|t| DetailsTag {
            tag: t.tag.as_str().into(),
            up: put(&w.move_up, &[("tag", &t.tag)]).into(),
            down: put(&w.move_down, &[("tag", &t.tag)]).into(),
            remove: put(&w.remove, &[("tag", &t.tag)]).into(),
        })
        .collect();
    window.global::<Details>().set_tags(model(rows));
    refresh(window);
}

fn tell(window: &AppWindow, text: &str, bad: bool) {
    let details = window.global::<Details>();
    details.set_note(text.into());
    details.set_tone(if bad { NoteTone::Bad } else { NoteTone::Good });
}

fn tell_tags(window: &AppWindow, text: &str, bad: bool) {
    let details = window.global::<Details>();
    details.set_tags_note(text.into());
    details.set_tags_tone(if bad { NoteTone::Bad } else { NoteTone::Good });
}

fn tell_file(window: &AppWindow, text: &str, tone: NoteTone) {
    let details = window.global::<Details>();
    details.set_file_note(text.into());
    details.set_file_tone(tone);
}

// ---- what is known and cannot be changed here ----

fn fact(label: &str, value: String) -> DetailsFact {
    DetailsFact { label: label.into(), value: value.into() }
}

/// m:ss, or unknown (formatDuration).
fn duration(seconds: f64) -> String {
    if seconds <= 0. {
        return words().unknown.clone();
    }
    let total = crate::text::js_round(seconds) as i64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Time listened, in the largest unit it fills (formatListened).
fn listened(seconds: f64) -> String {
    let w = words();
    if seconds < 60. {
        return w.listened_seconds.say(crate::text::js_round(seconds) as i64);
    }
    let minutes = crate::text::js_round(seconds / 60.) as i64;
    if minutes < 60 {
        return w.listened_minutes.say(minutes);
    }
    w.listened_hours.say2(minutes / 60, minutes % 60)
}

/// A moment as the app writes it: 23/09/2026 14:05 (format.dateTime), or never.
fn played(at: Option<i64>) -> String {
    let Some(at) = at else { return words().never.clone() };
    crate::words::format::date_time_at(at)
}

fn listening_facts(database: Option<&Connection>, id: &str) -> Vec<DetailsFact> {
    let w = words();
    let heard = database.and_then(|db| store::listening(db, id).ok()).unwrap_or_default();
    let number = |n: i64| crate::stats::words::number(n as f64);
    vec![
        fact(&w.times_played, number(heard.play_count)),
        fact(&w.played_to_end, number(heard.completed_count)),
        fact(&w.time_spent, listened(heard.total_seconds)),
        fact(&w.first_played, played(heard.first_played)),
        fact(&w.last_played, played(heard.last_played)),
    ]
}

/// Where the details came from (cameFrom).
fn came_from(stored: Option<&Row>) -> String {
    let from = &words().from;
    match stored {
        None => from.not_looked_up.clone(),
        Some(row) if row.manual() => from.your_edit.clone(),
        Some(row) if row.not_found() => from.not_found.clone(),
        Some(row) => match row.source.as_deref() {
            Some("itunes") => Source::Apple.name().into(),
            Some("musicbrainz") => Source::MusicBrainz.name().into(),
            Some(other) => other.to_string(),
            None => from.lookup.clone(),
        },
    }
}

fn file_facts(track: &Track, stored: Option<&Row>) -> Vec<DetailsFact> {
    let w = words();
    vec![
        fact(&w.name, track.filename.clone()),
        fact(&w.folder, track.folder.clone()),
        fact(&w.length, duration(track.duration_sec)),
        fact(&w.details_from, came_from(stored)),
    ]
}

// ---- the cover ----

/// The cover shown (GeneralTab's `shown`): one chosen and not saved; with the cover taken off,
/// what the song shows of its own (`covers::beneath`), else nothing, the box saying so; else the
/// one it has, its paper sleeve where it has none (made on a thread, as the player's is).
fn show_cover(window: &AppWindow) {
    // A test's song has no cover, and the sleeve drawn for one would go into the real cache.
    if cfg!(test) {
        return;
    }
    let Some((track, cover, own)) = with_open(|open| {
        let own = open.stored.as_ref().filter(|r| !r.not_found()).and_then(|r| r.artwork_url.as_deref()).and_then(held::stored_path);
        (open.track.clone(), open.cover.clone(), own)
    }) else {
        return;
    };
    let weak = window.as_weak();
    let id = track.id.clone();
    std::thread::spawn(move || {
        let root = || shared().map(|db| places::music(&db)).unwrap_or_default();
        let read = |path: Option<PathBuf>| path.and_then(|p| image::open(p).ok());
        let picture = match cover {
            Cover::Chosen(uri) => read(held::stored_path(&uri)),
            Cover::Removed => covers::beneath(&track, &root()),
            Cover::Kept => read(own.or_else(|| covers::large(&playing::cache_folder(), &root(), &track))),
        };
        let picture = picture.map(|p| covers::squared(&p, covers::LARGE));
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            if with_open(|open| open.track.id == id) != Some(true) {
                return;
            }
            let details = window.global::<Details>();
            details.set_cover_none(picture.is_none());
            details.set_cover(picture.map_or_else(Image::default, |p| {
                let (width, height) = (p.width(), p.height());
                Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(p.as_raw(), width, height))
            }));
        });
    });
}

/// The cover as it was, a choice or a taking off let go (keepCover).
fn keep_cover(window: &AppWindow) {
    with_open(|open| open.cover = Cover::Kept);
    refresh(window);
    show_cover(window);
}

/// A picture of somebody's own chosen for the cover, kept till Save (pick): backing out of the
/// dialog changes nothing; one that will not read is said to.
fn choose_cover(window: &AppWindow) {
    let Some(id) = with_open(|open| open.track.id.clone()) else { return };
    crate::pick::picture(window, move |window, kept| {
        if with_open(|open| open.track.id == id) != Some(true) {
            return;
        }
        match kept {
            Some(uri) => {
                with_open(|open| open.cover = Cover::Chosen(uri));
                tell(window, &words().cover_chosen, false);
                refresh(window);
                show_cover(window);
            }
            None => tell(window, &words().picture_failed, true),
        }
    });
}

/// The app's own cover taken off, till Save: the song shows its own picture again.
fn remove_cover(window: &AppWindow) {
    with_open(|open| open.cover = Cover::Removed);
    refresh(window);
    show_cover(window);
}

/// A cover a lookup found, fetched into the app's pictures as the phone fetches it
/// (AlbumArtwork.download, `covers::artwork`): not fetched twice. Its `file://` address.
/// The cover of the record [found] is on, where neither the song nor the rest of its record came
/// with one: Apple's for the record by its name (searchAlbumCover, as long as the library has of
/// it), else the Cover Art Archive's front of the release group MusicBrainz named.
fn record_cover_found(found: &FoundGeneral, typed_album: Option<&str>, typed_artist: Option<&str>, library: &[crate::library::Track], apple: &itunes::Itunes) -> Option<String> {
    let record = found.album.as_deref().or(typed_album).filter(|name| !name.trim().is_empty());
    let who = found.album_artist.as_deref().or(found.artist.as_deref()).or(typed_artist);
    if let Some(record) = record {
        let folded = crate::text::fold_for_match(record);
        let tracks = library.iter().filter(|t| t.album.as_deref().is_some_and(|a| crate::text::fold_for_match(a) == folded)).count().max(1);
        if let Ok(Some(address)) = apple.search_album_cover(record, who, tracks) {
            if let Some(cover) = fetch_cover(&address) {
                return Some(cover);
            }
        }
    }
    let group = found.release_group.as_deref()?;
    let address = format!("https://coverartarchive.org/release-group/{group}/front-500");
    crate::youtube::sleeve::archived(&address).ok().and_then(|path| url::Url::from_file_path(path).ok()).map(String::from)
}

fn fetch_cover(address: &str) -> Option<String> {
    crate::covers::artwork::download(address).ok().and_then(|path| url::Url::from_file_path(path).ok()).map(String::from)
}

// ---- looking up ----

/// The two catalogues as the app asks them, each at its own pace, all of it called off once
/// [mine] is no longer the lookup wanted.
fn catalogues(mine: u64, work: impl FnOnce(&musicbrainz::MusicBrainz, &itunes::Itunes)) {
    catalogues_until(&move || ASKING.load(Ordering::SeqCst) != mine, work);
}

/// What a lookup of the names found, for the window: Apple's early, or both at the end.
enum Heard {
    Early(FoundGeneral, Option<String>),
    Done(Result<Option<FoundGeneral>, Failure>, Option<String>),
}

/// Looks the song up by what is in the boxes, not by what is kept: fixing a misspelt artist and
/// looking again is the whole use of having both (lookUp).
fn look_up(window: &AppWindow) {
    let Some((asked, typed, has_cover, id)) = with_open(|open| {
        let typed = |at: usize| Some(crate::text::trim_js(&open.fields[at]).to_string()).filter(|t| !t.is_empty());
        let asked = Asked {
            title: typed(0).unwrap_or_else(|| open.track.title.clone()),
            artist: typed(1),
            album: typed(3),
            duration_sec: open.track.duration_sec,
        };
        // The record as its boxes name it now, for the cover the rest of it has.
        let named = [typed(1), typed(2), typed(3)];
        (asked, named, open.cover.has_cover(open.stored.as_ref(), open.held.as_deref()), open.track.id.clone())
    }) else {
        return;
    };
    let library = ROWS.with(|rows| rows.borrow().as_ref().map(|rows| rows.library()).unwrap_or_default());
    let mine = ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    let details = window.global::<Details>();
    details.set_looking(true);
    details.set_tags_looking(false);
    tell(window, "", false);
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let tell = |heard: Heard| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    if ASKING.load(Ordering::SeqCst) == mine {
                        heard_general(&window, heard);
                    }
                }
            });
        };
        // The cover looked for once, by whichever answer came first: the one the rest of the
        // record already has, before the one that came with the answer (a catalogue sells one
        // song on several releases, and the one it answered with can be the single's while every
        // other song of the album wears the album's). Only ever to fill a gap: a song with a
        // cover of its own, saved or just chosen, is offered neither.
        let fetched: Mutex<Option<Option<String>>> = Mutex::new(if has_cover { Some(None) } else { None });
        let [artist, album_artist, album] = typed;
        let cover_for = |found: &FoundGeneral| -> Option<String> {
            let mut fetched = fetched.lock().unwrap_or_else(|p| p.into_inner());
            if fetched.is_none() {
                let record = found.album.clone().or_else(|| album.clone());
                let by = if found.album.is_some() { found.album_artist.clone().or_else(|| album_artist.clone()) } else { album_artist.clone() };
                let who = found.artist.clone().or_else(|| artist.clone());
                let given = shared().ok().and_then(|db| {
                    let rows = store::read_all(&db).ok()?;
                    let given = held::shared_covers(&db).ok()?;
                    cover::record_cover(record.as_deref(), by.as_deref(), who.as_deref(), &id, &library, &rows, &given)
                });
                if given.is_some() {
                    *fetched = Some(given);
                } else if let Some(address) = &found.artwork_url {
                    *fetched = fetch_cover(address).map(Some);
                }
            }
            fetched.clone().flatten()
        };
        catalogues(mine, |brainz, apple| {
            let answer = single::look_up_general(
                || brainz.lookup_track_named(&asked),
                || apple.lookup_track(&asked),
                &|early| {
                    let cover = cover_for(&early);
                    tell(Heard::Early(early, cover));
                },
            );
            let mut cover = answer.as_ref().ok().and_then(|found| found.as_ref()).and_then(&cover_for);
            // None with the song, and none on the rest of its record (a single
            // Apple's song search does not list stood with its video's picture): the record's own
            // cover asked of Apple by the record's name, as a run over the library asks it; then
            // of the Cover Art Archive, by the record MusicBrainz heard it on.
            if cover.is_none() && !has_cover {
                if let Ok(Some(found)) = &answer {
                    cover = record_cover_found(found, album.as_deref(), artist.as_deref(), &library, apple);
                    *fetched.lock().unwrap_or_else(|p| p.into_inner()) = Some(cover.clone());
                }
            }
            tell(Heard::Done(answer, cover));
        });
    });
}

/// What a catalogue said put into the boxes: only what it had, a box it said nothing of keeping
/// what was in it; the album artist goes with the album it is the artist of (fill).
fn fill(window: &AppWindow, found: &FoundGeneral, cover: Option<String>) {
    with_open(|open| {
        let f = &mut open.fields;
        let number = |n: Option<i64>, before: &str| n.map_or_else(|| before.to_string(), |n| n.to_string());
        if let Some(title) = &found.title {
            f[0] = title.clone();
        }
        if let Some(artist) = &found.artist {
            f[1] = artist.clone();
        }
        if let Some(album) = &found.album {
            if let Some(by) = &found.album_artist {
                f[2] = by.clone();
            }
            f[3] = album.clone();
        }
        f[edit::YEAR] = number(found.year, &f[edit::YEAR]);
        f[edit::TRACK] = number(found.track_number, &f[edit::TRACK]);
        f[edit::DISC] = number(found.disc_number, &f[edit::DISC]);
        if let Some(cover) = cover {
            open.cover = Cover::Chosen(cover);
        }
    });
    show_fields(window);
    show_cover(window);
}

fn heard_general(window: &AppWindow, heard: Heard) {
    let w = words();
    match heard {
        Heard::Early(found, cover) => {
            fill(window, &found, cover);
            tell(window, &w.still_asking, false);
        }
        Heard::Done(answer, cover) => {
            window.global::<Details>().set_looking(false);
            match answer {
                Ok(Some(found)) => {
                    let with_cover = cover.is_some();
                    fill(window, &found, cover);
                    let names: Vec<String> = found.sources.iter().map(|s| s.name().to_string()).collect();
                    let said = if with_cover { &w.found_with_cover } else { &w.found };
                    tell(window, &put(said, &[("sources", &names.join(" and "))]), false);
                }
                Ok(None) => tell(window, &w.nothing_found, true),
                Err(Failure::Stopped) => {}
                Err(_) => tell(window, &w.search_failed, true),
            }
        }
    }
}

/// Looks the song's tags up, by its names as they now are (TagsTab's lookUp): what was typed
/// stays, what a catalogue said before is replaced by what it says now; nothing kept till Save.
fn tags_look_up(window: &AppWindow) {
    let Some(asked) = with_open(|open| open.shown()) else { return };
    let mine = ASKING.fetch_add(1, Ordering::SeqCst) + 1;
    let details = window.global::<Details>();
    details.set_tags_looking(true);
    details.set_looking(false);
    tell_tags(window, "", false);
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let mut answer = Err(Failure::Stopped);
        catalogues(mine, |brainz, apple| {
            answer = single::look_up_tags(|| brainz.lookup_track(&asked), || apple.lookup_track(&asked));
        });
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            if ASKING.load(Ordering::SeqCst) != mine {
                return;
            }
            let w = words();
            window.global::<Details>().set_tags_looking(false);
            match answer {
                Ok(Some(found)) => {
                    with_open(|open| open.tags = single::with_lookup_tags(&open.tags, &found));
                    show_tags(&window);
                    let source = if found.source == TagSource::Itunes { Source::Apple } else { Source::MusicBrainz };
                    let said = w.tags_found.say(found.tags.len() as i64);
                    tell_tags(&window, &put(&said, &[("source", source.name())]), false);
                }
                Ok(None) => tell_tags(&window, &w.tags_none_found, true),
                Err(Failure::Stopped) => {}
                Err(_) => tell_tags(&window, &w.search_failed, true),
            }
        });
    });
}

// ---- keeping it ----

/// The page read again from what is kept, what was typed let go (reset).
fn reset_general(window: &AppWindow) {
    let database = shared().ok();
    with_open(|open| {
        open.stored = database.as_ref().and_then(|db| store::read(db, &open.track.id).ok().flatten());
        open.held = database.as_ref().and_then(|db| store::read_artwork(db, &open.track.id).ok().flatten());
        open.fields = open.as_saved();
        open.cover = Cover::Kept;
    });
    show_fields(window);
    show_cover(window);
}

/// Keeps what is in the boxes as somebody's own, which no lookup writes over (save): the cover
/// a lookup found with it; the genre stays the first tag's.
fn save(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    let saved = with_open(|open| -> rusqlite::Result<()> {
        let id = open.track.id.clone();
        let kept = store::read(&database, &id)?;
        let genre = store::tags(&database, &id)?.first().map(|t| t.tag.clone());
        let mut entry = edit::manual_entry(&id, &open.file, kept.as_ref(), &open.fields, genre.as_deref(), this_year());
        (entry.artwork_url, entry.cover_removed_at) = open.cover.saved(kept.as_ref(), now_ms());
        store::save(&database, &entry, now_ms()).map(|_| ())
    });
    match saved {
        Some(Ok(())) => {
            reset_general(window);
            tell(window, &words().saved, false);
            // Its cover may be another now, and its record's other songs may take it (the
            // phone's spreadCovers straight after a save).
            crate::songs::metadata_changed();
            crate::songs::covers_changed();
            // Into the file as well, where somebody has asked for that on Save (files:writeEdits).
            if writes_edits() {
                write_file(window);
            }
        }
        Some(Err(error)) => tell(window, &error.to_string(), true),
        None => {}
    }
}

/// Gives back what was edited by hand: the row goes, and a lookup can fill it in again.
fn discard_edit(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    if let Some(id) = with_open(|open| open.track.id.clone()) {
        let _ = store::forget(&database, &id);
    }
    crate::songs::metadata_changed();
    crate::songs::covers_changed();
    reset_general(window);
    tell(window, &words().edit_gone, false);
}

/// Keeps the tags in the order they are in, the first as the genre (TagsTab's save).
fn tags_save(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    let kept = with_open(|open| -> rusqlite::Result<Vec<TagEdit>> {
        store::save_tags(&database, &open.track.id, &open.tags)?;
        let kept = store::tags(&database, &open.track.id)?;
        store::save_genre(&database, &open.track.id, kept.first().map(|t| t.tag.as_str()), now_ms())?;
        open.stored = store::read(&database, &open.track.id)?;
        open.tags = kept.clone();
        open.kept_tags = kept.clone();
        Ok(kept)
    });
    match kept {
        Some(Ok(_)) => {
            show_tags(window);
            tell_tags(window, &words().saved, false);
        }
        Some(Err(error)) => tell_tags(window, &error.to_string(), true),
        None => {}
    }
}

/// What the app shows for [track], as it goes into its file (writeToFiles' `shown`): its names as
/// kept over the file's, its tags, the year and places kept, and its cover of the app's own.
fn file_details(database: &Connection, track: &Track) -> filetags::FileDetails {
    let file = file_says(track);
    let stored = store::read(database, &track.id).ok().flatten();
    let stored = stored.as_ref().filter(|r| !r.not_found());
    let tags = store::tags(database, &track.id).unwrap_or_default();
    let shown = filetags::Shown {
        title: edit::title_shown(&file, stored, names()),
        artist: edit::artist_shown(&file, stored, names()),
        album: edit::album_shown(&file, stored),
        album_artist: edit::album_artist_shown(&file, stored),
        tags: tags.into_iter().map(|t| t.tag).collect(),
        year: stored.and_then(|r| r.year).map(|y| y as f64),
        track_number: stored.and_then(|r| r.track_number).or(file.track_number).map(|n| n as f64),
        disc_number: stored.and_then(|r| r.disc_number).map(|n| n as f64),
    };
    let shared: Option<String> =
        database.query_row("SELECT artwork_url FROM shared_covers WHERE track_id = ?", [&track.id], |row| row.get(0)).ok();
    let cover = stored.and_then(|r| r.artwork_url.clone()).filter(|a| a.starts_with("file://")).or(shared);
    filetags::details_for(&shown, cover.as_deref())
}

/// Writes what the app shows for the song into its file, as it is saved (writeFile): on a
/// thread, the playing song left alone, the library read again once it is written.
fn write_file(window: &AppWindow) {
    let Ok(database) = shared() else { return };
    let Some(track) = with_open(|open| open.track.clone()) else { return };
    if let Some(why) = filetags::decline(Some(&track.filename), &track.id, playing::playing_id().as_deref()) {
        tell_file(window, &filetags::line_for(&why), NoteTone::Bad);
        return;
    }
    let details = file_details(&database, &track);
    window.global::<Details>().set_writing(true);
    tell_file(window, "", NoteTone::Muted);
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = filetags::write(&track.path, &details);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            window.global::<Details>().set_writing(false);
            if with_open(|open| open.track.id == track.id) != Some(true) {
                return;
            }
            let bad = matches!(result, FileWrite::Failed(_) | FileWrite::SkippedFormat | FileWrite::SkippedPlaying);
            tell_file(&window, &filetags::line_for(&result), if bad { NoteTone::Bad } else { NoteTone::Good });
            if matches!(result, FileWrite::Written(_)) {
                crate::songs::read_again(|_| ());
            }
        });
    });
}

/// Whether what is saved goes into the files as well (files:writeEdits, the phone's setting).
fn writes_edits() -> bool {
    settings::read("files:writeEdits").as_deref() == Some("true")
}

/// What the app shows for each of [tracks] written into its file, one after another, the song
/// [playing] and a file that cannot take it passed over; what became of each.
fn write_all(database: &Connection, tracks: &[Track], playing: Option<&str>) -> Vec<FileWrite> {
    tracks
        .iter()
        .map(|track| {
            filetags::decline(Some(&track.filename), &track.id, playing)
                .unwrap_or_else(|| filetags::write(&track.path, &file_details(database, track)))
        })
        .collect()
}

/// Writes what the app shows for [tracks] into their files, where somebody asked for what they
/// save to go there (afterSaved): one after another on a thread, the song playing left alone,
/// then a line saying how the files went (summarise) and the library read again.
pub fn write_saved(window: &AppWindow, tracks: Vec<Track>) {
    if !writes_edits() || tracks.is_empty() {
        return;
    }
    let playing = playing::playing_id();
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let Ok(database) = shared() else { return };
        let results = write_all(&database, &tracks, playing.as_deref());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            crate::notice::tell(&window, &filetags::summarise(&results), results.iter().any(|r| matches!(r, FileWrite::Failed(_))));
            if results.iter().any(|r| matches!(r, FileWrite::Written(_))) {
                crate::songs::read_again(|_| ());
            }
        });
    });
}

// ---- leaving ----

fn close(window: &AppWindow) {
    ASKING.fetch_add(1, Ordering::SeqCst);
    OPEN.with(|open| *open.borrow_mut() = None);
    let details = window.global::<Details>();
    details.set_shown(false);
}

/// Back to the page under the details, asked about first where something is not saved
/// (useUnsavedGuard).
fn back(window: &AppWindow) {
    if many::is_open() {
        many::leave(window, |_| ());
        return;
    }
    if with_open(|open| {
        open.pending = None;
        open.unsaved()
    }) == Some(true)
    {
        ask_to_leave(window);
        return;
    }
    close(window);
}

/// Discard your changes? with the app's question: Keep editing stays, Discard goes on as the
/// leaving meant to.
fn ask_to_leave(window: &AppWindow) {
    let said = &words().unsaved;
    let weak = window.as_weak();
    crate::menu::ask_with(window, &said.title, &said.body, &said.keep, &said.discard, true, move || {
        if let Some(window) = weak.upgrade() {
            leave_anyway(&window);
        }
    });
}

/// The details let go, then [then]: asked about first where something is not saved, as leaving
/// them is (for the edit of several songs, opened over them).
pub fn leave_then(window: &AppWindow, then: impl FnOnce(&AppWindow) + 'static) {
    if with_open(|open| open.unsaved()) != Some(true) {
        close(window);
        then(window);
        return;
    }
    let said = &words().unsaved;
    let weak = window.as_weak();
    crate::menu::ask_with(window, &said.title, &said.body, &said.keep, &said.discard, true, move || {
        if let Some(window) = weak.upgrade() {
            close(&window);
            then(&window);
        }
    });
}

/// Discard pressed on the question: what was typed let go, and on as the leaving meant to go,
/// to the page under the details or to another song's.
fn leave_anyway(window: &AppWindow) {
    let pending = with_open(|open| open.pending.take()).flatten();
    close(window);
    if let Some(id) = pending {
        open(window, &id);
    }
}
