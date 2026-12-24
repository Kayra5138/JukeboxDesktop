//! The lists changed from the window, as the phone changes them: songs put in a list from their
//! menu or the player (PlaylistPicker), a list named there or from the tab's plus (TextPrompt),
//! Favorites filled by the heart (playlists/favorites.ts), a song taken out of the list it is on
//! the page of, moved within it by its handle (QueueList's drag), and a list's own menu
//! (ListMenu): played, pinned, renamed, copied, deleted. Every change is the phone's own
//! (write.rs), and the tab is read again after it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;

use crate::words::Counted;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::store::{self, List};
use super::tab;
use super::write;
use crate::library::{self, Track};
use crate::menu;
use crate::notice;
use crate::playing::{self, Place};
use crate::{AddToList, AppWindow, HeadLink, Heart, ListArtData, ListMenu, Lists, MenuItem, PickRow, db, places};

/// The lists the picker put something in last, most recent first (SETTINGS.listsRecent).
const RECENT: &str = "lists:recent";
/// Whether Favorites is among the lists and its heart on the player and in the menu
/// (SETTINGS.favoritesShown).
const FAVORITES_SHOWN: &str = "lists:favoritesShown";
/// Whether the player has the button that puts the song playing in a list (SETTINGS.listButton,
/// under the phone's key: it was `ui:listButton` here at first, a key the phone never had).
const LIST_BUTTON: &str = "player:listButton";

#[derive(Deserialize, Clone)]
struct Labelled {
    label: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    short: String,
    #[serde(default)]
    hint: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Naming {
    heading: String,
    placeholder: String,
    create: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Picker {
    heading: Counted,
    no_lists: String,
    new_list: String,
    in_it: Counted,
    /// How many of how many are in a list, `{n}` and `{m}`.
    some_in_it: Counted,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Words {
    favorites: String,
    naming: Naming,
    rename_heading: String,
    rename: String,
    delete: String,
    delete_list: String,
    delete_question: String,
    delete_hint: String,
    pin: String,
    unpin: String,
    play: String,
    shuffle: String,
    move_up: String,
    move_down: String,
    copy: String,
    copy_name: String,
    list_menu: String,
    new_heading: String,
    new_empty: Labelled,
    new_queue: Labelled,
    queue_empty: String,
    next: Labelled,
    queue: Labelled,
    picker: Picker,
    new_smart: Labelled,
    new_tag: Labelled,
    add_tracks: String,
    cover: String,
    edit_rules: String,
    select: Labelled,
    stop_selecting: String,
    chosen: Counted,
    merge: String,
    merge_heading: String,
    merged: Counted,
    delete_many: Counted,
    deleted: Counted,
}

/// The lists' words in the language in use (the words' `lists`).
fn words() -> std::sync::Arc<Words> {
    crate::words::part("lists")
}

/// What the picker is open for: the songs, the lists offered in their order, and how many of
/// the songs each holds already.
struct Picking {
    tracks: Vec<String>,
    lists: Vec<(i64, String)>,
    held: HashMap<i64, usize>,
}

thread_local! {
    static PICKING: RefCell<Option<Picking>> = const { RefCell::new(None) };
    /// The list whose menu is open, none for the card of the ways a list is made.
    static MENU_FOR: RefCell<Option<List>> = const { RefCell::new(None) };
    /// What a picture's switches asked for, held until it is done.
    static ASKED: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// The shared database, where the window's changes go.
fn shared() -> Option<rusqlite::Connection> {
    db::open(&places::database()).ok()
}

/// Whether Favorites is on: among the lists, as the heart in the menu and on the player
/// (favoritesShown).
pub fn favorites_shown() -> bool {
    shared().and_then(|shared| store::setting(&shared, FAVORITES_SHOWN)).is_none_or(|on| on != "false")
}

/// Whether [track] is one of the favorites (isFavorite).
pub fn is_favorite(track: &str) -> bool {
    // A song listened to and kept is asked after as the song it became (listen.rs `kept_as`).
    let track = &crate::listen::kept_as(track);
    shared().is_some_and(|shared| {
        write::favorites_id(&shared).ok().flatten().is_some_and(|id| write::in_list(&shared, id, track).unwrap_or(false))
    })
}

/// [track] put in Favorites or taken out, as [on] says, Favorites made where there is none yet
/// under the name the app gives it (setFavorite); answers whether it is in now. The player's
/// heart and the lists follow.
pub fn set_favorite(window: &AppWindow, track: &str, on: bool) -> bool {
    let Some(shared) = shared() else { return !on };
    let now = library::now_ms();
    let Ok(id) = write::ensure_favorites(&shared, &words().favorites, now) else { return !on };
    let song = crate::listen::kept_as(track);
    let track = song.as_str();
    let done = if on {
        write::add_to_list(&shared, id, &[track.to_string()], now).is_ok()
    } else {
        write::remove_from_list(&shared, id, track, now).is_ok()
    };
    changed(window);
    if done { on } else { !on }
}

/// The player's list button and heart for the song in it ([track], none for nothing or a tape).
pub fn heart_for(window: &AppWindow, track: Option<&Track>) {
    let heart = window.global::<Heart>();
    let shown = favorites_shown();
    let on = track.is_some_and(|track| is_favorite(&track.id));
    heart.set_shown(shown && track.is_some());
    heart.set_on(on);
    heart.set_said(menu_heart_said(on).into());
    let button = shared().and_then(|shared| store::setting(&shared, LIST_BUTTON)).is_none_or(|on| on != "false");
    heart.set_list_shown(button && track.is_some());
    heart.set_list_said(menu_add_said().into());
}

/// What the heart says it does, in the song menu's words.
fn menu_heart_said(on: bool) -> String {
    #[derive(Deserialize)]
    struct Said {
        label: String,
    }
    #[derive(Deserialize)]
    struct Heart {
        add: Said,
        remove: Said,
    }
    #[derive(Deserialize)]
    struct File {
        heart: Heart,
    }
    let menus: std::sync::Arc<File> = crate::words::part("menus");
    if on { menus.heart.remove.label.clone() } else { menus.heart.add.label.clone() }
}

/// The song menu's name for putting a song in a list.
fn menu_add_said() -> String {
    #[derive(Deserialize)]
    struct Said {
        label: String,
    }
    #[derive(Deserialize)]
    struct File {
        entries: HashMap<String, Said>,
    }
    let menus: std::sync::Arc<File> = crate::words::part("menus");
    menus.entries.get("addToPlaylist").map_or_else(String::new, |said| said.label.clone())
}

/// Something about the lists changed: the tab read again, the player's heart with it.
fn changed(window: &AppWindow) {
    tab::changed();
    let track = playing::in_player().filter(|track| !library::is_tape(&track.folder, &places_root()));
    heart_for(window, track.as_ref());
}

/// Where the music is, for which songs are tapes.
fn places_root() -> String {
    shared().map(|shared| places::root(&shared)).unwrap_or_default()
}

/// The lists [tracks] can be put in, in the picker's order (PlaylistPicker): none that follows a
/// tag or keeps rules, whose songs are their answer, nor Favorites, which has its heart; the one
/// last put into first and so on back, then the rest as the tab has them.
fn offered(lists: &[List], recent: &[i64]) -> Vec<List> {
    let open: Vec<List> = lists.iter().filter(|list| list.tag.is_none() && !list.favorites() && !list.smart()).cloned().collect();
    write::by_recent(&open, recent, |list| list.id)
}

/// The picker opened for [tracks] at [x], [y] in the window (PlaylistPicker).
pub fn add_to_list(window: &AppWindow, tracks: Vec<String>, x: f32, y: f32) {
    let Some(shared) = shared() else { return };
    let words = words();
    let recent = write::recent_from(store::setting(&shared, RECENT).as_deref());
    let lists = offered(&store::lists(&shared).unwrap_or_default(), &recent);
    let members = store::members(&shared).unwrap_or_default();
    let wanted: std::collections::HashSet<&str> = tracks.iter().map(String::as_str).collect();
    let held: HashMap<i64, usize> = members
        .iter()
        .map(|(id, members)| (*id, members.iter().filter(|member| wanted.contains(member.as_str())).count()))
        .filter(|(_, count)| *count > 0)
        .collect();
    let rows: Vec<PickRow> = lists
        .iter()
        .map(|list| {
            let count = held.get(&list.id).copied().unwrap_or(0);
            let all = count >= tracks.len();
            let said = match count {
                0 => list.name.clone(),
                _ if all => format!("{}, {}", list.name, words.picker.in_it.say(tracks.len() as i64)),
                _ => format!(
                    "{}, {}",
                    list.name,
                    words.picker.some_in_it.say2(count as i64, tracks.len() as i64)
                ),
            };
            PickRow {
                name: list.name.as_str().into(),
                count: number(list.track_count.max(0) as usize).into(),
                state: if count == 0 { 0 } else if all { 2 } else { 1 },
                share: if count > 0 && !all { format!("{}/{}", number(count), number(tracks.len())).into() } else { SharedString::new() },
                said: said.into(),
            }
        })
        .collect();
    let picker = window.global::<AddToList>();
    picker.set_heading(words.picker.heading.say(tracks.len() as i64).into());
    picker.set_rows(ModelRc::new(VecModel::from(rows)));
    picker.set_none_said(words.picker.no_lists.as_str().into());
    picker.set_new_said(words.picker.new_list.as_str().into());
    picker.set_x(x);
    picker.set_y(y);
    PICKING.with(|picking| {
        *picking.borrow_mut() =
            Some(Picking { tracks, lists: lists.iter().map(|list| (list.id, list.name.clone())).collect(), held })
    });
    picker.set_open(true);
}

/// [tracks] put into list [id] (a song carried onto it in the tree, ui/carry.slint), the list
/// remembered as the one last put into, as the picker does; its name, where it was put in.
pub fn put_into(window: &AppWindow, id: i64, tracks: &[String]) -> Option<String> {
    let shared = shared()?;
    let recent = write::recent_from(store::setting(&shared, RECENT).as_deref());
    let used = serde_json::to_string(&write::used_now(&recent, id)).unwrap_or_default();
    let _ = store::write_setting(&shared, RECENT, &used);
    write::add_to_list(&shared, id, tracks, library::now_ms()).ok()?;
    changed(window);
    crate::lists::tree_lists().into_iter().find_map(|(entry, name, _)| matches!(entry, crate::lists::Entry::List(at) if at == id).then_some(name))
}

/// The songs being picked for put in list [id], or taken out where it holds every one of them
/// already: the tick, pressed again, comes off (PlaylistPicker's put); the list remembered as the
/// one last put into.
fn put(window: &AppWindow, id: i64, picking: &Picking) {
    let Some(shared) = shared() else { return };
    let recent = write::recent_from(store::setting(&shared, RECENT).as_deref());
    let used = serde_json::to_string(&write::used_now(&recent, id)).unwrap_or_default();
    let _ = store::write_setting(&shared, RECENT, &used);
    let now = library::now_ms();
    if picking.held.get(&id).copied().unwrap_or(0) >= picking.tracks.len() {
        for track in &picking.tracks {
            let _ = write::remove_from_list(&shared, id, track, now);
        }
    } else {
        let _ = write::add_to_list(&shared, id, &picking.tracks, now);
    }
    changed(window);
}

/// [track] taken out of the list open, where that list is an order somebody chose (the song
/// menu's Remove from this list), and offered back for a few seconds where it was, its date of
/// being put in with it (playlist.tsx's removal).
pub fn take_out_of_open(window: &AppWindow, track: &Track) {
    let Some(list) = tab::open_list().filter(tab::arranged) else { return };
    let Some(database) = shared() else { return };
    let place = write::remove_from_list(&database, list.id, &track.id, library::now_ms());
    tab::changed();
    let Ok(Some(place)) = place else { return };
    let id = track.id.clone();
    let weak = window.as_weak();
    notice::offer_undo(window, &notice::words().removed_from_list(&track.title), move || {
        if let Some(shared) = shared() {
            let _ = write::put_back(&shared, list.id, &id, place, library::now_ms());
        }
        if let Some(window) = weak.upgrade() {
            changed(&window);
        }
    });
}

/// Whether the list open is one somebody arranged, whose songs can be taken out and moved.
pub fn open_arranged() -> bool {
    tab::open_list().is_some_and(|list| tab::arranged(&list))
}

/// The song on row [from] of the list open put on row [to], by their ids (reorderPlaylist).
fn moved(from: usize, to: usize) {
    let Some(list) = tab::open_list().filter(tab::arranged) else { return };
    let ids = tab::open_track_ids();
    let (Some(moved), Some(target)) = (ids.get(from), ids.get(to)) else { return };
    let Some(shared) = shared() else { return };
    let _ = write::reorder(&shared, list.id, moved, target, library::now_ms());
    tab::changed();
}

fn item(key: &str, label: &str, short: &str, icon: &str, danger: bool) -> MenuItem {
    MenuItem { key: key.into(), label: label.into(), short: short.into(), icon: icon.into(), danger, ..Default::default() }
}

/// The menu of [list] at [x], [y] in the window (ListMenu): its four across the top, then pin,
/// select, rename, a smart list's rules, copy and delete in the phone's order, less what the
/// desktop does not do yet (writing out a file, setting aside); Favorites has no Delete.
fn open_list_menu(window: &AppWindow, list: List, x: f32, y: f32) {
    let words = words();
    let (_, detail, art) = tab::about(list.id).unwrap_or_else(|| (Vec::new(), String::new(), ListArtData::default()));
    let quick = vec![
        item("play", &words.play, &words.play, "play", false),
        item("shuffle", &words.shuffle, &words.shuffle, "shuffle", false),
        item("next", &words.next.label, &words.next.short, "play-next", false),
        item("queue", &words.queue.label, &words.queue.short, "queue", false),
    ];
    let mut entries = vec![
        item("pin", if list.pinned_at.is_some() { &words.unpin } else { &words.pin }, "", "pin", false),
        MenuItem { detail: words.select.hint.as_str().into(), ..item("select", &words.select.label, "", "select", false) },
        item("rename", &words.rename, "", "pencil", false),
    ];
    // What a smart list holds is changed by changing what it asks for.
    if list.smart() {
        entries.push(item("rules", &words.edit_rules, "", "smart", false));
    }
    entries.push(item("copy", &words.copy, "", "copy", false));
    if !list.favorites() {
        entries.push(item("delete", &words.delete_list, "", "trash", true));
    }
    let menu = window.global::<ListMenu>();
    menu.set_title(list.name.as_str().into());
    menu.set_detail(detail.into());
    menu.set_pictured(true);
    menu.set_art(art);
    menu.set_quick(ModelRc::new(VecModel::from(quick)));
    menu.set_entries(ModelRc::new(VecModel::from(entries)));
    menu.set_x(x);
    menu.set_y(y);
    MENU_FOR.with(|menu| *menu.borrow_mut() = Some(list));
    menu.set_open(true);
}

/// The ways a list is made, behind the tab's plus (the phone's New): an empty one, one of rules,
/// one from a tag, and the queue kept as one; files come with what they need.
fn open_new_menu(window: &AppWindow, x: f32, y: f32) {
    let words = words();
    let way = |key: &str, said: &Labelled, icon: &str| MenuItem {
        key: key.into(),
        label: said.label.as_str().into(),
        detail: said.detail.as_str().into(),
        icon: icon.into(),
        ..Default::default()
    };
    let mut entries = vec![way("list", &words.new_empty, "plus"), way("smart", &words.new_smart, "smart"), way("tag", &words.new_tag, "tag")];
    // Offered whatever the queue holds, as the phone offers it; read at the press (fromQueue).
    entries.push(MenuItem {
        key: "queue".into(),
        label: words.new_queue.label.as_str().into(),
        detail: words.new_queue.detail.as_str().into(),
        icon: "queue".into(),
        ..Default::default()
    });
    let menu = window.global::<ListMenu>();
    menu.set_title(words.new_heading.as_str().into());
    menu.set_detail("".into());
    menu.set_pictured(false);
    menu.set_quick(ModelRc::new(VecModel::from(Vec::<MenuItem>::new())));
    menu.set_entries(ModelRc::new(VecModel::from(entries)));
    menu.set_x(x);
    menu.set_y(y);
    MENU_FOR.with(|menu| *menu.borrow_mut() = None);
    menu.set_open(true);
}

/// A new list named, then made of [tracks] (none for an empty one), and opened on its page, as
/// the phone opens the list it has just made.
fn name_new_list(window: &AppWindow, tracks: Vec<String>) {
    let words = words();
    let weak = window.as_weak();
    menu::prompt(window, &words.naming.heading, &words.naming.placeholder, "", &words.naming.create, move |name| {
        let Some(shared) = shared() else { return };
        let now = library::now_ms();
        let made = if tracks.is_empty() { write::create_list(&shared, &name, now) } else { write::list_of(&shared, &name, &tracks, now) };
        if let (Ok(id), Some(window)) = (made, weak.upgrade()) {
            tab::open_list_page(id);
            changed(&window);
        }
    });
}

/// What the links under the head of [list]'s page are (playlist.tsx's): songs fetched into a list
/// whose order is chosen, a smart list's rules, pinned or not, renamed, its cover (only where it
/// has songs to make one of), deleted (never Favorites); and what each does, as the menu names it.
pub(super) fn links_of(list: &List, any: bool) -> (Vec<HeadLink>, Vec<&'static str>) {
    let words = words();
    let mut links = Vec::new();
    let mut put = |key: &'static str, label: &str, danger: bool, off: bool| {
        links.push((HeadLink { label: label.into(), danger, off }, key));
    };
    if tab::arranged(list) {
        put("addTracks", &words.add_tracks, false, false);
    }
    if list.smart() {
        put("rules", &words.edit_rules, false, false);
    }
    put("pin", if list.pinned_at.is_some() { &words.unpin } else { &words.pin }, false, false);
    put("rename", &words.rename, false, false);
    put("cover", &words.cover, false, !any);
    if !list.favorites() {
        put("delete", &words.delete_list, true, false);
    }
    links.into_iter().unzip()
}

/// What the box on the tab's bar says it does, how many lists are ticked, and the names of what
/// the bar along the foot does to them: put together, deleted.
pub(super) fn choosing_words(ticking: bool, count: usize) -> (String, String, String, String) {
    let words = words();
    let select = if ticking { words.stop_selecting.clone() } else { words.select.label.clone() };
    (select, words.chosen.say(count as i64), words.merge.clone(), words.delete.clone())
}

/// What the bar along the foot of the lists ticked was pressed for: the lists put together into
/// a new one under a name asked for, each song once, the lists left as they were (playlistOf);
/// or deleted, asked first, Favorites never.
fn foot_pressed(window: &AppWindow, at: i32) {
    let words = words();
    let picked = tab::picked();
    let weak = window.as_weak();
    if at == 0 {
        if picked.len() < 2 {
            return;
        }
        menu::prompt(window, &words.merge_heading, &words.naming.placeholder, "", &words.merge, move |name| {
            let Some(shared) = shared() else { return };
            let songs: Vec<String> = picked.iter().flat_map(|(_, songs)| songs.iter().map(|track| track.id.clone())).collect();
            let Ok(id) = write::list_of(&shared, &name, &songs, library::now_ms()) else { return };
            tab::stop_choosing();
            let Some(window) = weak.upgrade() else { return };
            let said = self::words().merged.say(picked.len() as i64);
            notice::tell(&window, &crate::words::put(&said, &[("name", &name)]), false);
            tab::open_list_page(id);
            changed(&window);
        });
    } else {
        let question = words.delete_many.say(picked.len() as i64);
        menu::ask(window, &question, &words.delete_hint, &words.delete, true, move || {
            let Some(shared) = shared() else { return };
            let gone: Vec<i64> = picked.iter().filter(|(list, _)| !list.favorites()).map(|(list, _)| list.id).collect();
            for &id in &gone {
                let _ = write::delete_list(&shared, id);
            }
            tab::stop_choosing();
            let Some(window) = weak.upgrade() else { return };
            notice::tell(&window, &self::words().deleted.say(gone.len() as i64), false);
            changed(&window);
        });
    }
}

/// What the list menu was asked to do, for [list] (none: the card of the ways a list is made).
pub(super) fn chose(window: &AppWindow, action: &str, list: Option<List>) {
    let Some(list) = list else {
        match action {
            "list" => name_new_list(window, Vec::new()),
            "smart" => super::pages::open_rules(window, None),
            "tag" => super::pages::open_tag(window),
            // A list of what is in the queue now, the tapes left out; with nothing in it, said so.
            "queue" => {
                let queued: Vec<String> = playing::queued_songs().into_iter().map(|track| track.id).collect();
                if queued.is_empty() {
                    notice::tell(window, &words().queue_empty, true);
                } else {
                    name_new_list(window, queued);
                }
            }
            _ => {}
        }
        return;
    };
    let words = words();
    let songs = || tab::about(list.id).map(|(songs, _, _)| songs).unwrap_or_default();
    let now = library::now_ms();
    match action {
        "play" => tab::play_list(window, list.id, songs()),
        "shuffle" => tab::shuffle_list(window, list.id, songs()),
        // Each put straight after the one playing, the last first, so that they play in the list's order.
        "next" => {
            for track in songs().into_iter().rev() {
                playing::insert(window, track, Place::Next);
            }
            notice::tell(window, &words.next.label, false);
        }
        "queue" => {
            for track in songs() {
                playing::insert(window, track, Place::End);
            }
            notice::tell(window, &words.queue.label, false);
        }
        "pin" => {
            if let Some(shared) = shared() {
                let _ = write::set_pinned(&shared, list.id, list.pinned_at.is_none(), now);
            }
            changed(window);
        }
        "rename" => {
            let weak = window.as_weak();
            menu::prompt(window, &words.rename_heading, &words.naming.placeholder, &list.name, &words.rename, move |name| {
                if let Some(shared) = shared() {
                    let _ = write::rename_list(&shared, list.id, &name, library::now_ms());
                }
                if let Some(window) = weak.upgrade() {
                    changed(&window);
                }
            });
        }
        "select" => tab::start_choosing(list.id),
        "rules" => super::pages::open_rules(window, Some(list.id)),
        "addTracks" => super::pages::open_add(window, list.id),
        "cover" => super::pages::open_cover(window, list.id),
        "copy" => {
            let copy = shared().and_then(|shared| write::copy_list(&shared, list.id, &words.copy_name.replace("{name}", &list.name), now).ok().flatten());
            if let Some(copy) = copy {
                tab::open_list_page(copy);
            }
            changed(window);
        }
        "delete" => {
            let weak = window.as_weak();
            let question = words.delete_question.replace("{name}", &list.name);
            menu::ask(window, &question, &words.delete_hint, &words.delete, true, move || {
                if let Some(shared) = shared() {
                    let _ = write::delete_list(&shared, list.id);
                }
                tab::close_list_page(list.id);
                if let Some(window) = weak.upgrade() {
                    changed(&window);
                }
            });
        }
        _ => {}
    }
}

/// Connects the window's ways of changing the lists.
pub fn attach(window: &AppWindow) {
    let words = words();
    let lists = window.global::<Lists>();
    lists.set_menu_said(words.list_menu.as_str().into());
    lists.set_new_said(words.new_heading.as_str().into());
    // The handle is moved a row at a time by a screen reader: up, or down.
    lists.set_grip_said(format!("{} / {}", words.move_up, words.move_down).into());
    let weak = window.as_weak();
    lists.on_ask_menu(move |row, x, y| {
        let (Some(window), Some(list)) = (weak.upgrade(), tab::list_on_row(row.max(0) as usize)) else { return };
        open_list_menu(&window, list, x, y);
    });
    let weak = window.as_weak();
    lists.on_page_menu(move |x, y| {
        let (Some(window), Some(list)) = (weak.upgrade(), tab::open_list()) else { return };
        open_list_menu(&window, list, x, y);
    });
    super::pages::attach(window);
    let weak = window.as_weak();
    lists.on_new_list(move |x, y| {
        if let Some(window) = weak.upgrade() {
            open_new_menu(&window, x, y);
        }
    });
    lists.on_move(|from, to| moved(from.max(0) as usize, to.max(0) as usize));
    let weak = window.as_weak();
    lists.on_link_at(move |at| {
        let (Some(window), Some(list), Some(key)) = (weak.upgrade(), tab::open_list(), tab::link_at(at.max(0) as usize)) else { return };
        chose(&window, key, Some(list));
    });
    let weak = window.as_weak();
    lists.on_foot_pressed(move |at| {
        if let Some(window) = weak.upgrade() {
            foot_pressed(&window, at);
        }
    });
    lists.on_step(|row, by| {
        let to = row + by;
        if row >= 0 && to >= 0 {
            moved(row as usize, to as usize);
        }
    });
    let weak = window.as_weak();
    window.global::<ListMenu>().on_chose(move |action| {
        let Some(window) = weak.upgrade() else { return };
        let list = MENU_FOR.with(|menu| menu.borrow_mut().take());
        chose(&window, &action, list);
    });
    let picker = window.global::<AddToList>();
    let weak = window.as_weak();
    picker.on_chose(move |row| {
        let Some(window) = weak.upgrade() else { return };
        let Some(picking) = PICKING.with(|picking| picking.borrow_mut().take()) else { return };
        if let Some(&(id, _)) = picking.lists.get(row.max(0) as usize) {
            put(&window, id, &picking);
        }
    });
    let weak = window.as_weak();
    picker.on_new_list(move || {
        let Some(window) = weak.upgrade() else { return };
        let Some(picking) = PICKING.with(|picking| picking.borrow_mut().take()) else { return };
        let words = self::words();
        let again = window.as_weak();
        menu::prompt(&window, &words.naming.heading, &words.naming.placeholder, "", &words.naming.create, move |name| {
            let (Some(window), Some(shared)) = (again.upgrade(), shared()) else { return };
            if let Ok(id) = write::create_list(&shared, &name, library::now_ms()) {
                put(&window, id, &picking);
            }
        });
    });
    let heart = window.global::<Heart>();
    let weak = window.as_weak();
    heart.on_toggle(move || {
        let (Some(window), Some(track)) = (weak.upgrade(), playing::in_player()) else { return };
        set_favorite(&window, &track.id, !is_favorite(&track.id));
    });
    let weak = window.as_weak();
    heart.on_to_list(move |x, y| {
        let (Some(window), Some(track)) = (weak.upgrade(), playing::in_player()) else { return };
        add_to_list(&window, vec![track.id], x, y);
    });
    when_asked(window);
}

/// JUKEBOX_LIST_MENU=<row> opens the menu of that row of the Lists tab (JUKEBOX_TAB=1), or of the
/// list open where JUKEBOX_OPEN opened one, and JUKEBOX_LIST_MENU=new the ways a list is made;
/// JUKEBOX_LIST_MENU_CHOOSE=<entry> presses one of its entries (`rename`, `delete`, `list`…), for
/// pictures of the menu, the name asked for and the question; at JUKEBOX_MENU_AT as the song's.
fn when_asked(window: &AppWindow) {
    let Ok(asked) = std::env::var("JUKEBOX_LIST_MENU") else { return };
    let at: Option<(f32, f32)> = std::env::var("JUKEBOX_MENU_AT").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    });
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(800), move || {
        let Some(window) = weak.upgrade() else { return };
        let size = window.window().size().to_logical(window.window().scale_factor());
        let (x, y) = at.unwrap_or((size.width / 3., size.height / 4.));
        if asked == "new" {
            open_new_menu(&window, x, y);
        } else {
            let list = if window.global::<Lists>().get_opened().open { tab::open_list() } else { asked.parse().ok().and_then(tab::list_on_row) };
            let Some(list) = list else { return };
            open_list_menu(&window, list, x, y);
        }
        if let Ok(action) = std::env::var("JUKEBOX_LIST_MENU_CHOOSE") {
            window.global::<ListMenu>().set_open(false);
            let list = MENU_FOR.with(|menu| menu.borrow_mut().take());
            chose(&window, &action, list);
        }
    });
    ASKED.with(|held| *held.borrow_mut() = Some(timer));
}

/// A whole number as the language in use writes one (format.number).
fn number(value: usize) -> String {
    crate::words::format::number(value as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: i64, kind: Option<&str>, tag: Option<&str>) -> List {
        List {
            id,
            name: format!("List {id}"),
            created_at: 0,
            track_count: 0,
            cover_track_id: None,
            cover_uri: None,
            tag: tag.map(Into::into),
            kind: kind.map(Into::into),
            rules: None,
            pinned_at: None,
            position: None,
        }
    }

    /// The picker offers the lists songs can be put in, the one last used first: never Favorites
    /// (it has its heart), a list following a tag or a smart list (their songs are their answer).
    #[test]
    fn offers_the_lists_the_phone_offers() {
        let lists = [list(1, None, None), list(2, Some("favorites"), None), list(3, None, Some("rock")), list(4, Some("smart"), None), list(5, None, None), list(6, None, None)];
        let ids: Vec<i64> = offered(&lists, &[6, 2, 9]).iter().map(|list| list.id).collect();
        assert_eq!(ids, [6, 1, 5]);
    }

    /// The words read, and the picker's counted ones said for one and for many.
    #[test]
    fn says_what_the_phone_says() {
        let words = words();
        assert_eq!(words.picker.heading.say(1), "Add 1 track to");
        assert_eq!(words.picker.heading.say(1200), "Add 1,200 tracks to");
        assert_eq!(words.picker.in_it.say(3), "All in it");
        assert!(words.delete_question.contains("{name}"));
        assert_eq!(words.queue_empty, "Nothing is in the queue");
        assert!(!menu_heart_said(true).is_empty() && !menu_add_said().is_empty());
    }
}
