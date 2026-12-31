//! The window's side of the library's upkeep: the rows on Library › Library that lead to it, and
//! the pages they open (the phone's set-aside.tsx, duplicates.tsx, free-space.tsx), each read
//! again as it is opened, as the phone's read theirs each time they are come back to; and
//! deleting songs from them and from the song menu, to the system's trash once asked.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use rusqlite::Connection;
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::aside::{self, SetAside};
use super::choosing::Choosing;
use super::merge;
use super::remove::{self, Leaving};
use super::space::{self, Candidate, CopyGroup, Group, ListsOf, Listening, Reason, SpaceTrack};
use crate::copies::{self, CopyCandidate, KeepReason, Weighed};
use crate::library::{self, Track};
use crate::stats::clock::Calendar;
use crate::words::counted::Counted;
use crate::{
    AppWindow, AsideKind, AsideRow, ButtonKind, CardAction, CardGroupData, CardRowData, CheckShape, FootBarData, ListCardData, Settings,
    Upkeep, UpkeepWords, db, notice, places, settings, songs,
};

/// The pairs somebody said are different songs (SETTINGS.libraryNotCopies).
const NOT_COPIES: &str = "library:notCopies";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    clear: String,
    tidy: String,
    unknown_artist: String,
    aside: AsideWords,
    copies: CopiesWords,
    space: SpaceWords,
    favorites: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AsideWords {
    title: String,
    none: String,
    some: Counted,
    note: String,
    empty: String,
    kinds: HashMap<String, String>,
    songs: Counted,
    bring_back: String,
    bring_back_spoken: String,
    add_tag: String,
    no_tags: String,
    /// Under the head of a record's, an artist's or a folder's page, by its kind.
    links: HashMap<String, SetBack>,
}

#[derive(Deserialize)]
struct SetBack {
    set: String,
    back: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopiesWords {
    title: String,
    some: Counted,
    note: String,
    empty: String,
    clean_all: Counted,
    delete_others: Counted,
    different: String,
    choose: String,
    keeps: String,
    goes: String,
    why: HashMap<String, String>,
    your_choice: String,
    listens: Counted,
    described: String,
    cover: String,
    outside: String,
    deleted: Counted,
    not_deleted: String,
    failed: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpaceWords {
    title: String,
    row_note: String,
    groups: HashMap<String, String>,
    group_size: Counted,
    megabytes: String,
    gigabytes: String,
    why: SpaceWhy,
    list_separator: String,
    in_lists: String,
    show_hint: String,
    tick_group: String,
    delete: Counted,
    freed: Counted,
    not_deleted: String,
    empty: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpaceWhy {
    copy: String,
    skipped: Counted,
    forgotten: String,
    large: String,
}

fn words() -> Arc<Words> {
    crate::words::part("upkeep")
}

/// What the pages hold between one press and the next.
#[derive(Default)]
struct State {
    /// What Set aside lists, by kind and row: the kind and the key each brings back.
    aside: Vec<(String, Vec<String>)>,
    /// The songs held twice, each as its copies; the copy chosen by hand for one, by its key;
    /// what weighs each copy.
    copies: Vec<Vec<Track>>,
    picked: HashMap<String, String>,
    weighed: HashMap<String, Weighed>,
    /// What could go, which groups are open and which songs ticked; the songs, the lists they
    /// are in.
    groups: Vec<Group>,
    open: HashSet<Reason>,
    choosing: Choosing,
    tracks: HashMap<String, Track>,
    lists: std::collections::BTreeMap<String, ListsOf>,
    busy: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

/// The library's songs, its tapes left out, as the pages go through them.
fn music() -> Vec<Track> {
    let (library, root) = songs::library();
    library.into_iter().filter(|track| !library::is_tape(&track.folder, &root)).collect()
}

/// The shared database: the one Settings keeps its choices in, which a test keeps apart from the
/// real one (settings::keep_in).
fn shared() -> Option<Connection> {
    db::open(&crate::settings::database()).ok()
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// The pages' words in the language in use.
fn put_words(window: &AppWindow) {
    let w = words();
    window.global::<Upkeep>().set_words(UpkeepWords {
        // In capitals as the language writes them: Slint's own would take the dot off a Turkish İ.
        tidy: crate::words::format::upper(&w.tidy).into(),
        aside_title: w.aside.title.as_str().into(),
        aside_note: w.aside.note.as_str().into(),
        aside_empty: w.aside.empty.as_str().into(),
        add_tag: w.aside.add_tag.as_str().into(),
        copies_title: w.copies.title.as_str().into(),
        copies_note: w.copies.note.as_str().into(),
        copies_empty: w.copies.empty.as_str().into(),
        space_title: w.space.title.as_str().into(),
        space_row_note: w.space.row_note.as_str().into(),
        space_note: crate::words::own("spaceNote").into(),
        space_empty: w.space.empty.as_str().into(),
        space_open_hint: w.space.show_hint.as_str().into(),
    });
}

/// The pages' names in Settings' tree: each opened from the page the phone opens it from.
pub const PAGES: [(&str, &str); 3] = [("set-aside", "settings-library"), ("duplicates", "settings-library"), ("free-space", "settings-storage")];

/// A page's name, the phone's.
pub fn title_of(page: &str) -> String {
    let w = words();
    match page {
        "set-aside" => w.aside.title.clone(),
        "duplicates" => w.copies.title.clone(),
        "free-space" => w.space.title.clone(),
        _ => String::new(),
    }
}

/// The words a page shows, for Settings' search.
pub fn words_of(page: &str) -> Vec<String> {
    let w = words();
    match page {
        "settings-library" => vec![w.tidy.clone(), w.aside.title.clone(), w.copies.title.clone()],
        "settings-storage" => vec![w.space.title.clone(), w.space.row_note.clone()],
        "set-aside" => vec![w.aside.note.clone(), w.aside.add_tag.clone()],
        "duplicates" => vec![w.copies.note.clone()],
        "free-space" => w.space.groups.values().cloned().collect(),
        _ => Vec::new(),
    }
}

// --- Library › Library's rows ------------------------------------------------------------------

/// How many songs are set aside and how many the library holds twice, for the rows that lead to
/// their pages.
fn show_tidy(window: &AppWindow) {
    let w = words();
    let music = music();
    let upkeep = window.global::<Upkeep>();
    let aside = shared().map_or(0, |db| {
        let ids = aside::ids_in(&db, &music, &aside::rules(&db));
        music.iter().filter(|track| ids.contains(&track.id)).count()
    });
    upkeep.set_aside_hint(if aside > 0 { w.aside.some.say(aside as i64) } else { w.aside.none.clone() }.into());
    let copies = copy_groups(&music).len();
    upkeep.set_copies(copies as i32);
    upkeep.set_copies_hint(w.copies.some.say(copies as i64).into());
}

// --- Set aside ---------------------------------------------------------------------------------

/// Everything set aside, by kind, each with how many of the library's songs it keeps out; one no
/// longer in the library still listed, by what it was set aside as, so that it can be brought
/// back.
fn show_aside(window: &AppWindow) {
    let Some(db) = shared() else { return };
    let w = words();
    let music = music();
    let rules = aside::rules(&db);
    let by_id: HashMap<&str, &Track> = music.iter().map(|track| (track.id.as_str(), track)).collect();
    let albums = if rules.keys("album").next().is_some() { crate::albums::albums_of(&music) } else { Vec::new() };
    let artists = if rules.keys("artist").next().is_some() {
        crate::artists::artists_of(&music, &crate::credit::Verdicts::read(&db), &w.unknown_artist)
    } else {
        Vec::new()
    };
    let lists = crate::lists::store::lists(&db).unwrap_or_default();
    let mut kinds: Vec<AsideKind> = Vec::new();
    let mut keys: Vec<(String, Vec<String>)> = Vec::new();
    for kind in aside::KINDS {
        let mut rows: Vec<(String, String, String)> = rules
            .keys(kind)
            .map(|key| {
                let one = SetAside::of([(kind, key.as_str())]);
                let songs = w.aside.songs.say(aside::ids_in(&db, &music, &one).len() as i64);
                let (name, detail) = match kind {
                    "album" => {
                        let album = albums.iter().find(|album| &album.key == key);
                        let detail: Vec<String> = album.and_then(|a| a.artist.clone()).into_iter().chain([songs]).collect();
                        (album.map_or_else(|| key.clone(), |a| a.name.clone()), detail.join(" · "))
                    }
                    "artist" => (artists.iter().find(|a| &a.key == key).map_or_else(|| key.clone(), |a| a.name.clone()), songs),
                    "list" => (lists.iter().find(|l| &l.id.to_string() == key).map_or_else(|| key.clone(), |l| l.name.clone()), songs),
                    "track" => match by_id.get(key.as_str()) {
                        Some(track) => (track.title.clone(), track.artist.clone().unwrap_or_default()),
                        None => (key.clone(), String::new()),
                    },
                    _ => (key.clone(), songs),
                };
                (key.clone(), name, detail)
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        rows.sort_by(|a, b| crate::lists::order::compare_names(&a.1, &b.1));
        kinds.push(AsideKind {
            label: crate::words::format::upper(&w.aside.kinds.get(kind).cloned().unwrap_or_default()).into(),
            rows: model(
                rows.iter()
                    .map(|(_, name, detail)| AsideRow {
                        name: name.as_str().into(),
                        detail: detail.as_str().into(),
                        back: w.aside.bring_back.as_str().into(),
                        back_said: crate::words::put(&w.aside.bring_back_spoken, &[("name", name)]).into(),
                    })
                    .collect(),
            ),
        });
        keys.push((kind.to_string(), rows.into_iter().map(|(key, _, _)| key).collect()));
    }
    window.global::<Upkeep>().set_aside(model(kinds));
    with_state(|state| state.aside = keys);
}

/// Sets [keys] of [kind] aside or brings them back, and shows the library and the page as they
/// now are.
fn set_aside(window: &AppWindow, kind: &str, keys: &[String], on: bool) {
    let Some(db) = shared() else { return };
    if let Err(error) = aside::set_aside(&db, kind, keys, on, library::now_ms()) {
        eprintln!("could not set aside: {error}");
        return;
    }
    songs::aside_changed();
    if window.global::<Settings>().get_page() == "set-aside" {
        show_aside(window);
    }
}

/// Songs set aside each by itself, or brought back (the selection's Set aside, Bring back:
/// setAsideMany('track')).
pub fn set_songs_aside(window: &AppWindow, ids: &[String], on: bool) {
    set_aside(window, "track", ids, on);
}

/// A record set aside, or brought back (AlbumMenu: setAside('album', key)).
pub fn set_album_aside(window: &AppWindow, key: &str, on: bool) {
    set_kind_aside(window, "album", key, on);
}

/// A record, an artist or a folder ([kind]) by its [key] set aside, or brought back (its page's
/// link, SetAsideLink).
pub fn set_kind_aside(window: &AppWindow, kind: &str, key: &str, on: bool) {
    set_aside(window, kind, &[key.to_string()], on);
}

/// Whether [kind]'s [key] is set aside as a whole.
pub fn is_aside(kind: &str, key: &str) -> bool {
    shared().is_some_and(|db| aside::rules(&db).has(kind, key))
}

/// What the link under the head of [kind]'s page says: set it aside, or ([aside]) bring it back.
pub fn aside_link(kind: &str, aside: bool) -> String {
    words().aside.links.get(kind).map(|said| if aside { said.back.clone() } else { said.set.clone() }).unwrap_or_default()
}

/// A song set aside by itself from its menu, or brought back.

pub fn set_song_aside(window: &AppWindow, id: &str, on: bool) {
    set_aside(window, "track", &[id.to_string()], on);
}

/// The tags there are to set aside, every one some song wears but those set aside already, with
/// how many wear each (tagCounts), on a card to choose one from.
fn add_tag(window: &AppWindow) {
    let Some(db) = shared() else { return };
    let w = words();
    let rules = aside::rules(&db);
    let read = || -> rusqlite::Result<Vec<(String, i64)>> {
        let mut query = db.prepare("SELECT tag, COUNT(*) AS n FROM track_tags GROUP BY tag ORDER BY n DESC, tag ASC")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    let tags: Vec<(String, i64)> = read().unwrap_or_default().into_iter().filter(|(tag, _)| !rules.has("tag", tag)).collect();
    let options: Vec<(String, String)> = tags.iter().map(|(tag, n)| (tag.clone(), w.aside.songs.say(*n))).collect();
    let note = if tags.is_empty() { w.aside.no_tags.clone() } else { String::new() };
    let weak = window.as_weak();
    crate::menu::choose(window, &w.aside.add_tag, &note, &options, usize::MAX, move |at| {
        let (Some(window), Some((tag, _))) = (weak.upgrade(), tags.get(at)) else { return };
        set_aside(&window, "tag", std::slice::from_ref(tag), true);
    });
}

// --- Copies of the same song -------------------------------------------------------------------

/// The songs [music] holds more than once (useCopies): songs only, never a tape, less the pairs
/// somebody said are different songs.
fn copy_groups(music: &[Track]) -> Vec<Vec<Track>> {
    let candidates: Vec<CopyCandidate> = music
        .iter()
        .map(|track| CopyCandidate {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            filename: Some(track.filename.clone()),
            duration_sec: track.duration_sec,
            size: Some(track.size as f64),
        })
        .collect();
    let apart = copies::parse_apart(settings::read(NOT_COPIES).as_deref());
    let by_id: HashMap<&str, &Track> = music.iter().map(|track| (track.id.as_str(), track)).collect();
    copies::find_copies(&candidates, &apart)
        .into_iter()
        .map(|group| group.into_iter().filter_map(|c| by_id.get(c.id.as_str()).map(|t| (*t).clone())).collect())
        .collect()
}

/// What a song's copies are known by on the page: the ids of all of them, in the order found.
fn key_of(group: &[Track]) -> String {
    group.iter().map(|track| track.id.as_str()).collect::<Vec<_>>().join(",")
}

/// Whether a file sits in the library folder or below it.
fn inside(folder: &str, root: &str) -> bool {
    let at = folder.trim_end_matches('/');
    let root = root.trim_end_matches('/');
    at == root || at.starts_with(&format!("{root}/"))
}

/// What each song has to its name, for choosing which copy to keep (Weighed): its listens, its
/// details or cover, whether it is in the library folder, its size and when it came.
fn weigh_all(db: &Connection, tracks: &[&Track], listening: &HashMap<String, Listening>) -> HashMap<String, Weighed> {
    let described: HashSet<String> = (|| -> rusqlite::Result<HashSet<String>> {
        let mut query = db.prepare("SELECT track_id FROM track_metadata WHERE status != 'not_found'")?;
        let rows = query.query_map([], |row| row.get(0))?;
        rows.collect()
    })()
    .unwrap_or_default();
    let root = places::root(db);
    let cache = crate::playing::cache_folder();
    tracks
        .iter()
        .map(|track| {
            let weighed = Weighed {
                id: track.id.clone(),
                listens: listening.get(&track.id).map_or(0, |heard| heard.plays),
                described: described.contains(&track.id),
                cover: crate::covers::small_path(&cache, track).is_file(),
                in_library: inside(&track.folder, &root),
                duration_sec: track.duration_sec,
                size: Some(track.size as f64),
                added_at: Some(track.added_at as f64).filter(|&at| at > 0.),
            };
            (track.id.clone(), weighed)
        })
        .collect()
}

/// Which copy of a song is kept, and why: the one chosen by hand, or else the suggestion.
fn decide(state: &State, group: &[Track]) -> (String, Option<KeepReason>) {
    let weighed: Vec<Weighed> = group.iter().filter_map(|track| state.weighed.get(&track.id).cloned()).collect();
    let (keep, reason) = copies::choose_keep(&weighed);
    match state.picked.get(&key_of(group)) {
        Some(chosen) if *chosen != keep && group.iter().any(|track| &track.id == chosen) => (chosen.clone(), None),
        _ => (keep, Some(reason)),
    }
}

/// Seconds as a song's length: 3:42.
fn clock(seconds: f64) -> String {
    let total = crate::text::js_round(seconds) as i64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// What a copy has to its name, in as few words as say it (holds).
fn holds(w: &CopiesWords, weighed: &Weighed) -> String {
    let mut parts = vec![w.listens.say(weighed.listens)];
    if weighed.described {
        parts.push(w.described.clone());
    }
    if weighed.cover {
        parts.push(w.cover.clone());
    }
    if !weighed.in_library {
        parts.push(w.outside.clone());
    }
    parts.join(" · ")
}

fn read_copies(window: &AppWindow) {
    let music = music();
    let groups = copy_groups(&music);
    let Some(db) = shared() else { return };
    let listening = space::read_listening(&db).unwrap_or_default();
    let tracks: Vec<&Track> = groups.iter().flatten().collect();
    let weighed = weigh_all(&db, &tracks, &listening);
    with_state(|state| {
        let keys: HashSet<String> = groups.iter().map(|group| key_of(group)).collect();
        state.picked.retain(|key, _| keys.contains(key));
        state.copies = groups;
        state.weighed = weighed;
    });
    show_copies(window);
}

/// The copies as cards: each song's copies one choice among themselves, whichever is marked
/// staying and the rest going; why that one, and what can be done to the song alone.
fn show_copies(window: &AppWindow) {
    let w = words();
    let upper = |text: &str| crate::words::format::upper(text);
    with_state(|state| {
        let cards: Vec<ListCardData> = state
            .copies
            .iter()
            .map(|group| {
                let (keep, reason) = decide(state, group);
                let rows: Vec<CardRowData> = group
                    .iter()
                    .map(|track| {
                        let kept = track.id == keep;
                        let artist = track.artist.clone().unwrap_or_else(|| w.unknown_artist.clone());
                        let whereabouts = format!("{}{}", track.folder, track.filename);
                        let had = state.weighed.get(&track.id).map(|weighed| holds(&w.copies, weighed)).unwrap_or_default();
                        CardRowData {
                            caption: upper(if kept { &w.copies.keeps } else { &w.copies.goes }).into(),
                            title: track.title.as_str().into(),
                            subtitle: artist.as_str().into(),
                            hint: whereabouts.as_str().into(),
                            extra: format!("{} · {had}", clock(track.duration_sec)).into(),
                            choice: true,
                            on: kept,
                            shape: CheckShape::Radio,
                            pressable: true,
                            said: format!("{}, {artist}, {whereabouts}", track.title).into(),
                            ..Default::default()
                        }
                    })
                    .collect();
                let note = reason.map_or_else(|| w.copies.your_choice.clone(), |reason| w.copies.why.get(reason.key()).cloned().unwrap_or_default());
                ListCardData {
                    rows: model(rows),
                    note: note.into(),
                    actions: model(vec![
                        CardAction { label: w.copies.different.as_str().into(), kind: ButtonKind::Secondary, disabled: state.busy, busy: false },
                        CardAction {
                            label: w.copies.delete_others.say(group.len() as i64 - 1).into(),
                            kind: ButtonKind::Danger,
                            disabled: state.busy,
                            busy: false,
                        },
                    ]),
                    check: false,
                    on: false,
                    said: w.copies.choose.as_str().into(),
                }
            })
            .collect();
        let upkeep = window.global::<Upkeep>();
        let clean_all = if state.copies.len() > 1 {
            CardAction { label: w.copies.clean_all.say(state.copies.len() as i64).into(), kind: ButtonKind::Danger, disabled: false, busy: state.busy }
        } else {
            CardAction::default()
        };
        upkeep.set_clean_all(clean_all);
        crate::models::put_cards(upkeep.get_copy_cards(), cards, |cards| upkeep.set_copy_cards(cards));
        upkeep.set_copies_loading(false);
    });
}

/// Every copy that is not the one kept, each with the copy it goes to.
fn leaving_of(state: &State, groups: &[Vec<Track>]) -> Vec<(Track, String)> {
    groups
        .iter()
        .flat_map(|group| {
            let (keep, _) = decide(state, group);
            group.iter().filter(|copy| copy.id != keep).map(|copy| (copy.clone(), keep.clone())).collect::<Vec<_>>()
        })
        .collect()
}

/// Deletes every copy but the one kept of [groups], once asked: each copy's history goes to the
/// one kept as it is deleted, so that it takes nothing with it but the file; a file that will not
/// go keeps all of its own.
fn clean(window: &AppWindow, groups: Vec<Vec<Track>>) {
    let leaving = with_state(|state| leaving_of(state, &groups));
    if leaving.is_empty() {
        return;
    }
    let weak = window.as_weak();
    ask_trash(window, leaving.len(), None, move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let onto: HashMap<String, String> = leaving.iter().map(|(copy, keep)| (copy.id.clone(), keep.clone())).collect();
        let tracks: Vec<Track> = leaving.into_iter().map(|(copy, _)| copy).collect();
        let failed_move: Rc<RefCell<Option<String>>> = Rc::default();
        let noted = failed_move.clone();
        let (gone, _) = erase(&window, &tracks, move |db, gone| {
            let moves: Vec<(String, String)> = gone.iter().filter_map(|id| onto.get(id).map(|keep| (id.clone(), keep.clone()))).collect();
            // Each move all or nothing, one that fails changing nothing, and the rest still go.
            for one in moves.chunks(1) {
                if let Err(error) = merge::merge_songs(db, one, |_| true) {
                    noted.borrow_mut().get_or_insert(error.to_string());
                }
            }
        });
        if let Some(error) = failed_move.borrow().clone() {
            notice::tell(&window, &crate::words::put(&w.copies.failed, &[("error", &error)]), true);
        } else if gone.is_empty() {
            notice::tell(&window, &w.copies.not_deleted, true);
        } else {
            notice::tell(&window, &w.copies.deleted.say(gone.len() as i64), false);
        }
        songs::plays_changed();
    });
}

/// Writes down that a song's copies are different songs, every pair of them, so that it is not
/// shown again (markNotCopies).
fn mark_different(window: &AppWindow, group: &[Track]) {
    let ids: Vec<String> = group.iter().map(|track| track.id.clone()).collect();
    let mut apart: Vec<String> = copies::parse_apart(settings::read(NOT_COPIES).as_deref()).into_iter().collect();
    apart.sort();
    for pair in copies::pairs_of(&ids) {
        if !apart.contains(&pair) {
            apart.push(pair);
        }
    }
    settings::write(NOT_COPIES, &serde_json::to_string(&apart).unwrap_or_default());
    read_copies(window);
}

// --- Free up space -----------------------------------------------------------------------------

/// A size as the page says it: in gigabytes from one up, in megabytes below.
fn size(w: &SpaceWords, bytes: f64) -> String {
    let mb = bytes / (1024. * 1024.);
    let (line, value) = if mb >= 1024. { (&w.gigabytes, mb / 1024.) } else { (&w.megabytes, mb) };
    crate::words::put(line, &[("size", &crate::words::format::decimal(value, 1))])
}

/// A size in the words the space's page says it in (`12.4 MB`, `1.2 GB`): Sync's songs say theirs
/// so too.
pub fn size_said(bytes: f64) -> String {
    size(&words().space, bytes)
}

/// A moment as the page writes its date.
fn date_of(at: i64) -> String {
    let f = Calendar::here().fields(at);
    crate::words::format::now_format().date(f.year, f.month as u32 + 1, f.day as u32)
}

/// Why a song is there, in words.
fn why(w: &SpaceWords, candidate: &Candidate) -> String {
    let heard = &candidate.listening;
    let number = |n: f64| crate::words::format::number(n);
    match candidate.reason {
        Reason::Copy => w.why.copy.clone(),
        Reason::Skipped => crate::words::put(
            &w.why.skipped.say(heard.completed),
            &[("skips", &number(heard.skips as f64)), ("after", &number(crate::text::js_round(heard.skipped_after.unwrap_or(0.))))],
        ),
        Reason::NeverPlayed if candidate.added_at.is_some() => {
            crate::words::put(&crate::words::own("neverPlayedHere"), &[("date", &date_of(candidate.added_at.unwrap_or(0)))])
        }
        Reason::Forgotten if heard.last_played_at.is_some() => {
            crate::words::put(&w.why.forgotten, &[("date", &date_of(heard.last_played_at.unwrap_or(0)))])
        }
        _ => w.why.large.clone(),
    }
}

/// The lists a song is in, Favorites first under its own name.
fn lists_line(w: &Words, lists: &ListsOf) -> Option<String> {
    let names: Vec<&str> = lists.favorite.then_some(w.favorites.as_str()).into_iter().chain(lists.names.iter().map(String::as_str)).collect();
    (!names.is_empty()).then(|| crate::words::put(&w.space.in_lists, &[("names", &names.join(&w.space.list_separator))]))
}

fn read_space(window: &AppWindow) {
    let Some(db) = shared() else { return };
    let music = music();
    let listening = space::read_listening(&db).unwrap_or_default();
    let lists = space::read_lists(&db).unwrap_or_default();
    // Which copy of each song stays, as the copies' page suggests it.
    let groups_held = copy_groups(&music);
    let held: Vec<&Track> = groups_held.iter().flatten().collect();
    let weighed = weigh_all(&db, &held, &listening);
    let copies: Vec<CopyGroup> = groups_held
        .iter()
        .map(|group| {
            let weighs: Vec<Weighed> = group.iter().filter_map(|t| weighed.get(&t.id).cloned()).collect();
            CopyGroup { keep: copies::choose_keep(&weighs).0, ids: group.iter().map(|t| t.id.clone()).collect() }
        })
        .collect();
    let tracks: Vec<SpaceTrack> = music
        .iter()
        .map(|track| SpaceTrack { id: track.id.clone(), size: Some(track.size as f64), added_at: Some(track.added_at).filter(|&at| at > 0) })
        .collect();
    let groups = space::free_up_candidates(&Calendar::here(), &tracks, &listening, &copies, library::now_ms(), space::LONG_AGO_MONTHS);
    with_state(|state| {
        let keys: Vec<String> = groups.iter().flat_map(|g| g.candidates.iter().map(|c| c.id.clone())).collect();
        state.choosing.keep_to(&keys);
        // JUKEBOX_UPKEEP_TICK=<n> opens every group and ticks the first n songs of the first, for
        // a picture of the page as it is gone through and of the bar along its foot.
        if let Some(n) = std::env::var("JUKEBOX_UPKEEP_TICK").ok().and_then(|n| n.parse::<usize>().ok()).filter(|_| state.open.is_empty()) {
            state.open = groups.iter().map(|g| g.reason).collect();
            let first: Vec<String> = groups.first().map(|g| g.candidates.iter().take(n).map(|c| c.id.clone()).collect()).unwrap_or_default();
            state.choosing.set(&first, true);
        }
        state.groups = groups;
        state.tracks = music.into_iter().map(|track| (track.id.clone(), track)).collect();
        state.lists = lists;
    });
    show_space(window);
}

/// The groups as the page shows them, the bar along its foot while anything is ticked.
fn show_space(window: &AppWindow) {
    let w = words();
    let shown = with_state(|state| {
        let groups: Vec<CardGroupData> = state
            .groups
            .iter()
            .map(|group| {
                let ids: Vec<String> = group.candidates.iter().map(|c| c.id.clone()).collect();
                let all = ids.iter().all(|id| state.choosing.has(id));
                let some = !all && ids.iter().any(|id| state.choosing.has(id));
                let name = w.space.groups.get(group.reason.key()).cloned().unwrap_or_default();
                let open = state.open.contains(&group.reason);
                let rows: Vec<CardRowData> = if !open {
                    Vec::new()
                } else {
                    group
                        .candidates
                        .iter()
                        .map(|candidate| {
                            let track = state.tracks.get(&candidate.id);
                            let artist = track.and_then(|t| t.artist.clone()).unwrap_or_else(|| w.unknown_artist.clone());
                            let subtitle = if candidate.bytes > 0. { format!("{artist} · {}", size(&w.space, candidate.bytes)) } else { artist };
                            let lists = state.lists.get(&candidate.id).and_then(|held| lists_line(&w, held)).unwrap_or_default();
                            CardRowData {
                                title: track.map_or(candidate.id.as_str(), |t| t.title.as_str()).into(),
                                subtitle: subtitle.into(),
                                hint: why(&w.space, candidate).into(),
                                extra: lists.into(),
                                extra_accent: true,
                                choice: true,
                                on: state.choosing.has(&candidate.id),
                                shape: CheckShape::Box,
                                pressable: true,
                                ..Default::default()
                            }
                        })
                        .collect()
                };
                CardGroupData {
                    title: name.as_str().into(),
                    subtitle: crate::words::put(&w.space.group_size.say(group.candidates.len() as i64), &[("size", &size(&w.space, group.bytes))]).into(),
                    open,
                    check: true,
                    on: all,
                    mixed: some,
                    check_said: crate::words::put(&w.space.tick_group, &[("group", &name)]).into(),
                    rows: model(rows),
                }
            })
            .collect();
        let ticked: HashSet<String> = state.choosing.picked(&ticked_keys(state)).into_iter().collect();
        let freed = space::bytes_freed(&state.groups, &ticked);
        let count = state.choosing.count();
        let foot = FootBarData {
            text: "".into(),
            note: "".into(),
            actions: model(vec![
                CardAction { label: w.clear.as_str().into(), kind: ButtonKind::Secondary, disabled: false, busy: false },
                CardAction {
                    label: crate::words::put(&w.space.delete.say(count as i64), &[("size", &size(&w.space, freed))]).into(),
                    kind: ButtonKind::Danger,
                    disabled: count == 0,
                    busy: state.busy,
                },
            ]),
        };
        (groups, foot, count)
    });
    let (groups, foot, count) = shown;
    let upkeep = window.global::<Upkeep>();
    crate::models::put_cards(upkeep.get_space_groups(), groups, |groups| upkeep.set_space_groups(groups));
    upkeep.set_space_foot(crate::models::kept(upkeep.get_space_foot(), foot));
    upkeep.set_space_footed(count > 0);
    upkeep.set_space_loading(false);
    // Back unticks them all before it leaves the page; set outside the state, as what it sets
    // off comes back to it.
    window.global::<Settings>().set_unfolded(count > 0);
}

fn ticked_keys(state: &State) -> Vec<String> {
    state.groups.iter().flat_map(|g| g.candidates.iter().map(|c| c.id.clone())).collect()
}

/// The songs ticked deleted, once asked; a copy's listens go to the copy kept as it goes.
fn free_up(window: &AppWindow) {
    let (tracks, onto, freed) = with_state(|state| {
        let keys = ticked_keys(state);
        let picked = state.choosing.picked(&keys);
        let mut seen = HashSet::new();
        let tracks: Vec<Track> = picked.iter().filter(|id| seen.insert((*id).clone())).filter_map(|id| state.tracks.get(id).cloned()).collect();
        let onto: HashMap<String, String> = state
            .groups
            .iter()
            .flat_map(|g| &g.candidates)
            .filter(|c| c.reason == Reason::Copy && picked.contains(&c.id))
            .filter_map(|c| c.keep.clone().map(|keep| (c.id.clone(), keep)))
            .collect();
        let freed = space::bytes_freed(&state.groups, &picked.iter().cloned().collect());
        (tracks, onto, freed)
    });
    if tracks.is_empty() || with_state(|state| state.busy) {
        return;
    }
    let weak = window.as_weak();
    ask_trash(window, tracks.len(), None, move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let (gone, _) = erase(&window, &tracks, move |db, gone| {
            for id in gone {
                if let Some(keep) = onto.get(id) {
                    if let Err(error) = merge::merge_songs(db, &[(id.clone(), keep.clone())], |_| true) {
                        eprintln!("the history of a copy could not be moved to the copy kept: {error}");
                    }
                }
            }
        });
        if gone.is_empty() {
            notice::tell(&window, &w.space.not_deleted, true);
        } else {
            with_state(|state| state.choosing.clear());
            let said = crate::words::put(&w.space.freed.say(gone.len() as i64), &[("size", &size(&w.space, freed))]);
            notice::tell(&window, &said, false);
        }
        songs::plays_changed();
    });
}

// --- Deleting ----------------------------------------------------------------------------------

/// Asks before files go to the trash, as Android asks before it deletes them: one song by its
/// name, several by how many.
fn ask_trash(window: &AppWindow, count: usize, name: Option<&str>, then: impl FnOnce() + 'static) {
    let title = match name {
        Some(name) => crate::words::put(&crate::words::own("trashOne"), &[("name", name)]),
        None => crate::words::put(&crate::words::own("trashMany"), &[("files", &crate::words::common().files.say(count as i64))]),
    };
    crate::menu::ask(window, &title, &crate::words::own("trashBody"), &crate::words::own("moveToTrash"), true, then);
}

/// A song deleted from its menu, once asked; nothing said where it went, as the phone says
/// nothing, its row gone being the answer, and said where it did not.
pub fn ask_to_delete(window: &AppWindow, tracks: Vec<Track>) {
    ask_to_delete_then(window, tracks, || {});
}

/// [ask_to_delete], [then] told once any went (the selection, over once its songs are gone).
pub fn ask_to_delete_then(window: &AppWindow, tracks: Vec<Track>, then: impl FnOnce() + 'static) {
    let name = (tracks.len() == 1).then(|| tracks[0].title.clone());
    let weak = window.as_weak();
    ask_trash(window, tracks.len(), name.as_deref(), move || {
        let Some(window) = weak.upgrade() else { return };
        let (gone, _) = erase(&window, &tracks, |_, _| {});
        if gone.is_empty() {
            notice::tell(&window, &words().space.not_deleted, true);
        } else {
            then();
        }
    });
}

/// Deletes [tracks] (useTrackMenu's erase): to the trash, [before_forgetting] for those that
/// went, what was known of them let go of, then out of the queue wherever they wait there, and
/// the library read again, every page following. Answers the ids that went, and why one did not.
fn erase(
    window: &AppWindow,
    tracks: &[Track],
    before_forgetting: impl FnOnce(&Connection, &[String]),
) -> (Vec<String>, Option<String>) {
    let Some(db) = shared() else { return (Vec::new(), None) };
    with_state(|state| state.busy = true);
    let leaving: Vec<Leaving> = tracks.iter().map(|track| Leaving { id: track.id.clone(), path: track.path.clone() }).collect();
    let (gone, failed) = remove::delete_tracks(&db, &leaving, remove::to_trash, before_forgetting);
    with_state(|state| state.busy = false);
    if !gone.is_empty() {
        crate::playing::take_out_songs(window, &gone);
        let weak = window.as_weak();
        songs::read_again(move |_| {
            if let Some(window) = weak.upgrade() {
                opened(&window, &window.global::<Settings>().get_page());
            }
        });
    }
    (gone, failed)
}

// --- Wiring ------------------------------------------------------------------------------------

/// A page opened: read again, as the phone reads its pages each time they are come back to.
fn opened(window: &AppWindow, page: &str) {
    match page {
        "settings-library" => show_tidy(window),
        "set-aside" => show_aside(window),
        "duplicates" => read_copies(window),
        "free-space" => read_space(window),
        _ => {}
    }
}

/// Connects the upkeep's rows and pages in [window], and says them again in a language chosen.
pub fn attach(window: &AppWindow) {
    put_words(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            put_words(&window);
            opened(&window, &window.global::<Settings>().get_page());
        }
    });
    let upkeep = window.global::<Upkeep>();
    let on = |work: fn(&AppWindow)| {
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                work(&window);
            }
        }
    };
    let weak = window.as_weak();
    upkeep.on_opened(move |page| {
        if let Some(window) = weak.upgrade() {
            opened(&window, &page);
        }
    });

    let weak = window.as_weak();
    upkeep.on_bring_back(move |kind, row| {
        let Some(window) = weak.upgrade() else { return };
        let found = with_state(|state| {
            let (kind, keys) = state.aside.get(kind.max(0) as usize)?;
            Some((kind.clone(), keys.get(row.max(0) as usize)?.clone()))
        });
        if let Some((kind, key)) = found {
            set_aside(&window, &kind, &[key], false);
        }
    });
    upkeep.on_add_tag(on(add_tag));

    let weak = window.as_weak();
    upkeep.on_copy_row(move |card, row| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            let Some(group) = state.copies.get(card.max(0) as usize) else { return };
            let Some(track) = group.get(row.max(0) as usize) else { return };
            let key = key_of(group);
            state.picked.insert(key, track.id.clone());
        });
        show_copies(&window);
    });
    let weak = window.as_weak();
    upkeep.on_copy_action(move |card, action| {
        let Some(window) = weak.upgrade() else { return };
        let Some(group) = with_state(|state| state.copies.get(card.max(0) as usize).cloned()) else { return };
        match action {
            0 => mark_different(&window, &group),
            _ => clean(&window, vec![group]),
        }
    });
    upkeep.on_clean_all_pressed(on(|window| {
        let groups = with_state(|state| state.copies.clone());
        clean(window, groups);
    }));

    let weak = window.as_weak();
    upkeep.on_space_group(move |at| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            if let Some(reason) = state.groups.get(at.max(0) as usize).map(|g| g.reason) {
                if !state.open.remove(&reason) {
                    state.open.insert(reason);
                }
            }
        });
        show_space(&window);
    });
    let weak = window.as_weak();
    upkeep.on_space_group_check(move |at| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            let Some(group) = state.groups.get(at.max(0) as usize) else { return };
            let ids: Vec<String> = group.candidates.iter().map(|c| c.id.clone()).collect();
            let all = ids.iter().all(|id| state.choosing.has(id));
            state.choosing.set(&ids, !all);
        });
        show_space(&window);
    });
    let weak = window.as_weak();
    upkeep.on_space_row(move |at, row| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            if let Some(candidate) = state.groups.get(at.max(0) as usize).and_then(|g| g.candidates.get(row.max(0) as usize)) {
                let id = candidate.id.clone();
                state.choosing.toggle(&id);
            }
        });
        show_space(&window);
    });
    let weak = window.as_weak();
    upkeep.on_space_foot_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        if at == 0 {
            with_state(|state| state.choosing.clear());
            show_space(&window);
        } else {
            free_up(&window);
        }
    });
    upkeep.on_space_unticked(on(|window| {
        with_state(|state| state.choosing.clear());
        show_space(window);
    }));
}
