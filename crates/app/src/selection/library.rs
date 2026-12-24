//! Songs chosen in the Library tab to be done something to together, as the phone's library
//! chooses them (LibraryScreen.tsx's `selecting`, SelectionActions.tsx): a mode, begun from the
//! box on the bar (Select tracks) or by holding a record, an artist or a folder (the other button
//! here, the phone's long press), which chooses its songs; while it is on, a click ticks a song's
//! row or all of a group's songs, and a drag down the songs' boxes chooses a run (useDragSelect).
//! A desktop's list is chosen in with Ctrl and Shift as well: Ctrl-click ticks one row, beginning
//! the choosing where it was not on, Shift-click every row from the one last ticked. Escape ends
//! it, as the phone's Back does; so does going to the tapes, which are not songs.
//!
//! Along the foot, a bar that says how many are chosen and does the phone's bar's things in its
//! order: Select all (or Clear), Add to queue, Add to list, Add tag, to the trash, and More…, the
//! phone's sheet of everything, less what the desktop cannot do yet (their lyrics, writing to the
//! files), which is left out rather than drawn dead. Their details edited together open as the
//! details' page over the tab (`details::many`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{DragRun, holds_all, mark_of, with_group_toggled, with_run};
use crate::library::Track;
use crate::playing::{self, Place};
use crate::words::counted::Counted;
use crate::{AppWindow, ButtonKind, CardAction, FootBarData, MenuItem, Selecting, Song, db, menu, notice, places, sections};

#[derive(Deserialize)]
struct Said {
    label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    select: String,
    stop: String,
    selected: Counted,
    select_all: String,
    clear: String,
    add_to_queue: String,
    add_to_list: String,
    add_tag: String,
    add: String,
    more: String,
    heading: Counted,
    quick_list: String,
    quick_edit: String,
    quick_look_up: String,
    actions: HashMap<String, Said>,
    busy: String,
    tag_heading: Counted,
    tag_placeholder: String,
    tag_added: Counted,
    remove_tag_heading: Counted,
    tag_option: Counted,
    no_tags: String,
    tag_removed: Counted,
    reset_question: Counted,
    reset_body: String,
    reset: String,
    cover_chosen: Counted,
    picture_failed: String,
}

fn words() -> std::sync::Arc<Words> {
    crate::words::part("selection")
}

/// The choosing: whether it is on, the songs chosen (by id), the row of the songs last ticked for
/// a Shift-click to run from, and a run being dragged down the boxes with the rows it is over.
#[derive(Default)]
struct Choice {
    on: bool,
    ids: HashSet<String>,
    /// The list of songs the last pick was in ("tracks", "page", "list"), whose order Shift and
    /// what is done to the songs follow.
    from: String,
    anchor: Option<usize>,
    run: Option<(DragRun, Vec<String>)>,
}

thread_local! {
    static CHOICE: RefCell<Choice> = RefCell::new(Choice::default());
}

/// Whether the song [id] is chosen, for its row to tick it.
/// Whether songs are being chosen: the rack stands aside for its list while they are.
pub fn on() -> bool {
    CHOICE.with(|choice| choice.borrow().on)
}

pub fn is_ticked(id: &str) -> bool {
    CHOICE.with(|choice| choice.borrow().ids.contains(id))
}

/// The box of a row that stands for the songs [ids] (a record, an artist, a folder): ticked, half
/// ticked or not (markOf), as the rest of a song's row (`..`) takes it.
pub fn song_ticks<'a>(ids: impl IntoIterator<Item = &'a str>) -> Song {
    let (checked, mixed) = CHOICE.with(|choice| mark_of(ids, &choice.borrow().ids).ticks());
    Song { checked, mixed, ..Song::default() }
}

/// What is chosen made [next]: the rows whose tick changed drawn again, the bar along the foot
/// said again.
fn choose(window: &AppWindow, next: HashSet<String>) {
    let changed: HashSet<String> = CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        let changed = choice.ids.symmetric_difference(&next).cloned().collect();
        choice.ids = next;
        changed
    });
    sections::ticks_changed(&changed);
    crate::lists::ticks_changed(&changed);
    show(window);
}

/// The songs of a list of songs, in its order: the Library's Tracks (as its view shows them), the
/// page open over the Library's view, the list open in the Lists tab
/// (choosing everywhere). None for a list of groups (a wall, the rack, the tree).
fn songs_listed(list: &str) -> Option<Vec<Track>> {
    match list {
        "tracks" => Some(sections::songs_shown()),
        "page" => Some(sections::page_songs()),
        "list" => Some(crate::lists::open_songs()),
        // A record's songs beside its cover in the Albums list (`group:<its place>`): Shift runs
        // within the one record.
        group if group.starts_with("group:") => group["group:".len()..].parse().ok().map(sections::group_songs),
        _ => None,
    }
}

fn chosen_ids() -> HashSet<String> {
    CHOICE.with(|choice| choice.borrow().ids.clone())
}

/// Choosing begun, with nothing chosen yet.
fn begin(window: &AppWindow) {
    CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        choice.on = true;
        choice.anchor = None;
    });
    show(window);
}

/// Choosing over, nothing chosen (stopSelecting: one never outlives the other).
pub fn stop(window: &AppWindow) {
    if !CHOICE.with(|choice| choice.borrow().on) {
        return;
    }
    CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        choice.on = false;
        choice.anchor = None;
        choice.run = None;
    });
    choose(window, HashSet::new());
}

/// The library read again: what was chosen and is no longer there is no longer chosen.
pub fn library_read(window: &AppWindow) {
    let there: HashSet<String> = sections::music().into_iter().map(|track| track.id).collect();
    let next: HashSet<String> = chosen_ids().into_iter().filter(|id| there.contains(id)).collect();
    if next.len() != chosen_ids().len() {
        choose(window, next);
    }
}

/// The songs chosen, in the order the view shows them, then the rest as the library has them
/// (the phone's `chosen`): what is queued is queued as it was picked from.
fn chosen() -> Vec<Track> {
    let ids = chosen_ids();
    let mut placed = HashSet::new();
    let from = CHOICE.with(|choice| choice.borrow().from.clone());
    let listed = songs_listed(&from).unwrap_or_else(sections::songs_shown);
    let mut tracks: Vec<Track> = listed.into_iter().filter(|track| ids.contains(&track.id) && placed.insert(track.id.clone())).collect();
    tracks.extend(sections::music().into_iter().filter(|track| ids.contains(&track.id) && placed.insert(track.id.clone())));
    tracks
}

fn ids_of(tracks: &[Track]) -> Vec<String> {
    tracks.iter().map(|track| track.id.clone()).collect()
}

/// A row of [list] picked (a click while choosing, or with Ctrl or Shift held): a song ticked or
/// let go, or with Shift every song from the one last ticked to it; a group's songs all ticked, or
/// let go where all were (withGroupToggled).
fn pick(window: &AppWindow, list: &str, row: usize, shift: bool) {
    if list != "list" && !sections::view_chooses() {
        return;
    }
    let on = CHOICE.with(|choice| choice.borrow().on);
    if !on {
        begin(window);
    }
    let now = chosen_ids();
    let next = if let Some(listed) = songs_listed(list) {
        let shown = ids_of(&listed);
        let Some(id) = shown.get(row).cloned() else { return };
        // Shift runs from the last ticked only in the same list.
        let same = CHOICE.with(|choice| std::mem::replace(&mut choice.borrow_mut().from, list.to_string()) == list);
        let anchor = CHOICE.with(|choice| choice.borrow_mut().anchor.replace(row)).filter(|_| same);
        match anchor {
            Some(from) if shift && on => with_run(&now, &shown, from, row),
            _ => {
                let mut next = now;
                if !next.remove(&id) {
                    next.insert(id);
                }
                next
            }
        }
    } else {
        with_group_toggled(&now, &ids_of(&sections::songs_at(list, row)))
    };
    choose(window, next);
}

/// A record, an artist or a folder held: choosing begun with its songs, or, once begun, what a
/// click does (chooseUnder).
/// The songs of [row] of [list] chosen together, choosing begun where it was not (a held row;
/// the rack's record in front held).
pub fn hold_songs(window: &AppWindow, list: &str, row: usize) {
    hold(window, list, row);
}

fn hold(window: &AppWindow, list: &str, row: usize) {
    if list != "list" && !sections::view_chooses() {
        return;
    }
    if !CHOICE.with(|choice| choice.borrow().on) {
        begin(window);
    }
    let group = match songs_listed(list) {
        Some(listed) => listed.into_iter().nth(row).into_iter().collect(),
        None => sections::songs_at(list, row),
    };
    let next = with_group_toggled(&chosen_ids(), &ids_of(&group));
    choose(window, next);
}

/// A press on the box of song [row]: a run begun there (useDragSelect's grant), the row ticked or,
/// where it was ticked, let go.
fn drag_from(window: &AppWindow, row: usize) {
    let shown = ids_of(&sections::songs_shown());
    let Some(mut run) = DragRun::begin(&shown, &chosen_ids(), row) else { return };
    let next = run.to(&shown, row as i64);
    CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        choice.anchor = Some(row);
        choice.run = Some((run, shown));
    });
    if let Some(next) = next {
        choose(window, next);
    }
}

/// The pointer, pressed on a box, over song [row] now: the run from where it began to here.
fn drag_to(window: &AppWindow, row: i64) {
    let next = CHOICE.with(|choice| {
        let mut choice = choice.borrow_mut();
        let (run, shown) = choice.run.as_mut()?;
        run.to(shown, row)
    });
    if let Some(next) = next {
        choose(window, next);
    }
}

/// Everything shown chosen, or nothing where everything was (the bar's Select all and Clear).
fn all(window: &AppWindow, or_clear: bool) {
    let shown: HashSet<String> = ids_of(&sections::songs_shown()).into_iter().collect();
    let now = chosen_ids();
    if or_clear && holds_all(&now, &shown) {
        choose(window, HashSet::new());
    } else {
        choose(window, now.union(&shown).cloned().collect());
    }
}

/// The box on the bar, and the bar along the foot, as the choosing stands.
fn show(window: &AppWindow) {
    let words = words();
    let (on, count) = CHOICE.with(|choice| (choice.borrow().on, choice.borrow().ids.len()));
    let selecting = window.global::<Selecting>();
    selecting.set_on(on);
    selecting.set_said(if on { words.stop.as_str() } else { words.select.as_str() }.into());
    selecting.set_shuffle_said(crate::words::own("shuffleChosen").into());
    selecting.set_shuffles(on && count >= 2);
    let shown: HashSet<String> = if on { ids_of(&sections::songs_shown()).into_iter().collect() } else { HashSet::new() };
    let every = holds_all(&chosen_ids(), &shown);
    let action = |label: &str, kind: ButtonKind, disabled: bool| CardAction { label: label.into(), kind, disabled, busy: false };
    let none = count == 0;
    selecting.set_foot(FootBarData {
        text: words.selected.say(count as i64).into(),
        note: Default::default(),
        actions: ModelRc::new(VecModel::from(vec![
            action(if every { &words.clear } else { &words.select_all }, ButtonKind::Secondary, false),
            action(&words.add_to_queue, ButtonKind::Secondary, none),
            action(&words.add_to_list, ButtonKind::Secondary, none),
            action(&words.add_tag, ButtonKind::Secondary, none),
            action(&crate::words::own("moveToTrash"), ButtonKind::Danger, none),
            action(&words.more, ButtonKind::Secondary, none),
        ])),
    });
}

/// What the bar along the foot was pressed for, [at] where in the window, for a card it opens.
fn foot_pressed(window: &AppWindow, which: usize, at: (f32, f32)) {
    match which {
        0 => all(window, true),
        1 => run(window, "addToQueue", at),
        2 => run(window, "addToList", at),
        3 => run(window, "addTag", at),
        4 => run(window, "delete", at),
        _ => more(window, at),
    }
}

/// The sheet of everything that can be done to the songs chosen (SelectionActions' ActionSheet):
/// across the top the most used, the rest under them, in the order of finding things out,
/// changing them and the others, the one that erases last; what the desktop does of them.
const QUICK: &[&str] = &["addToList", "share", "edit", "lookUp"];
const LISTED: &[&str] = &["covers", "addTag", "removeTag", "cover", "reset", "setAside", "bringBack", "delete"];

fn icon(action: &str) -> &'static str {
    match action {
        "lookUp" => "search",
        "covers" | "cover" => "picture",
        "edit" => "pencil",
        "addTag" => "tag",
        "removeTag" => "minus",
        "addToList" => "list-add",
        "share" => "share",
        "reset" => "refresh",
        "setAside" => "aside",
        "bringBack" => "brought-back",
        "delete" => "trash",
        _ => "",
    }
}

fn item(words: &Words, action: &str) -> MenuItem {
    let label = match action {
        // The phone's erases the files; here they go to the system's trash.
        "delete" => crate::words::own("moveToTrash"),
        _ => words.actions.get(action).map_or(action.to_string(), |said| said.label.clone()),
    };
    let short = match action {
        "addToList" => words.quick_list.clone(),
        "edit" => words.quick_edit.clone(),
        "lookUp" => words.quick_look_up.clone(),
        _ => label.clone(),
    };
    MenuItem { key: action.into(), label: label.as_str().into(), short: short.into(), icon: icon(action).into(), danger: action == "delete", ..Default::default() }
}

fn more(window: &AppWindow, at: (f32, f32)) {
    let words = words();
    let tracks = chosen();
    // Shared where some way is there for them (a link for one, their files shown).
    let shareable = tracks.iter().any(|track| track.path.is_file());
    let quick: Vec<MenuItem> = QUICK.iter().filter(|&&action| action != "share" || shareable).map(|action| item(&words, action)).collect();
    let entries: Vec<MenuItem> = LISTED.iter().map(|action| item(&words, action)).collect();
    // A lookup cannot be started while another is going, and the heading says so.
    let busy = if crate::lookup::running() { words.busy.clone() } else { String::new() };
    let weak = window.as_weak();
    menu::plain(window, &words.heading.say(tracks.len() as i64), &busy, quick, entries, at, move |action| {
        if let Some(window) = weak.upgrade() {
            run(&window, &action, at);
        }
    });
}

fn shared() -> Option<rusqlite::Connection> {
    db::open(&places::database()).ok()
}

/// Does [action] to the songs chosen (SelectionActions' run): after an edit they are still chosen,
/// for one thing to follow another on them; after what takes them away or back to nothing, and
/// after they are queued, the choosing is over.
fn run(window: &AppWindow, action: &str, at: (f32, f32)) {
    let tracks = chosen();
    if tracks.is_empty() {
        return;
    }
    let ids = ids_of(&tracks);
    let words = words();
    let weak = window.as_weak();
    match action {
        "addToQueue" => {
            for track in tracks {
                playing::insert(window, track, Place::End);
            }
            stop(window);
        }
        "addToList" => crate::lists::add_to_list(window, ids, at.0, at.1),
        "share" => crate::share::share(window, tracks),
        "lookUp" | "covers" => {
            if !crate::lookup::look_up_chosen(tracks, action == "covers") {
                notice::tell(window, &words.busy, true);
            }
        }
        "edit" => crate::details::many::open(window, tracks),
        // One picture for all of them (chooseCoverFor), over whatever each wore, a cover taken off
        // one of them included: somebody chose it for these songs.
        "cover" => crate::pick::picture(window, move |window, kept| {
            let Some(uri) = kept else {
                notice::tell(window, &self::words().picture_failed, true);
                return;
            };
            let Some(db) = shared() else { return };
            let now = crate::details::now_ms();
            let Ok(chosen) = crate::lookup::store::choose_covers(&db, &ids, &uri, now, &HashSet::new()) else { return };
            notice::tell(window, &self::words().cover_chosen.say(chosen.len() as i64), false);
            crate::songs::covers_changed();
            let saved: Vec<Track> = self::chosen().into_iter().filter(|track| chosen.contains(&track.id)).collect();
            crate::details::write_saved(window, saved);
        }),
        "addTag" => {
            let heading = words.tag_heading.say(ids.len() as i64);
            menu::prompt(window, &heading, &words.tag_placeholder, "", &words.add, move |typed| {
                let tag = crate::order::canonical_label(&typed);
                let (Some(window), Some(db), false) = (weak.upgrade(), shared(), tag.is_empty()) else { return };
                if crate::details::store::add_tag_to(&db, &ids, &tag).is_ok() {
                    let _ = crate::details::store::refresh_genres(&db, &ids);
                    let said = crate::words::put(&self::words().tag_added.say(ids.len() as i64), &[("tag", &tag)]);
                    notice::tell(&window, &said, false);
                }
            });
        }
        "removeTag" => {
            let carried = shared().and_then(|db| crate::details::store::tags_among(&db, &ids).ok()).unwrap_or_default();
            if carried.is_empty() {
                notice::tell(window, &words.no_tags, true);
                return;
            }
            let options: Vec<(String, String)> = carried
                .iter()
                .map(|(tag, count)| (crate::words::put(&words.tag_option.say(*count as i64), &[("tag", tag)]), String::new()))
                .collect();
            // None of them is the answer yet: nothing is ticked.
            menu::choose(window, &words.remove_tag_heading.say(ids.len() as i64), "", &options, usize::MAX, move |at| {
                let (Some(window), Some(db), Some((tag, count))) = (weak.upgrade(), shared(), carried.get(at)) else { return };
                if crate::details::store::remove_tag_from(&db, &ids, tag).is_ok() {
                    let _ = crate::details::store::refresh_genres(&db, &ids);
                    let said = crate::words::put(&self::words().tag_removed.say(*count as i64), &[("tag", tag)]);
                    notice::tell(&window, &said, false);
                }
            });
        }
        // Asked first: what lookups found cannot be had back but by looking again.
        "reset" => {
            menu::ask(window, &words.reset_question.say(ids.len() as i64), &words.reset_body, &words.reset, true, move || {
                let (Some(window), Some(db)) = (weak.upgrade(), shared()) else { return };
                let _ = crate::details::store::forget_found(&db, &ids);
                crate::songs::covers_changed();
                stop(&window);
            });
        }
        "setAside" | "bringBack" => {
            crate::upkeep::pages::set_songs_aside(window, &ids, action == "setAside");
            stop(window);
        }
        "delete" => {
            crate::upkeep::pages::ask_to_delete_then(window, tracks, move || {
                if let Some(window) = weak.upgrade() {
                    stop(&window);
                }
            });
        }
        _ => {}
    }
}

/// Connects the library's choosing in [window], and says it again in a language chosen.
pub fn attach(window: &AppWindow) {
    let selecting = window.global::<Selecting>();
    let weak = window.as_weak();
    selecting.on_shuffle(move || {
        if let Some(window) = weak.upgrade() {
            shuffle_chosen(&window);
        }
    });
    let weak = window.as_weak();
    selecting.on_select(move || {
        let Some(window) = weak.upgrade() else { return };
        if CHOICE.with(|choice| choice.borrow().on) {
            stop(&window);
        } else if sections::view_chooses() {
            begin(&window);
        }
    });
    let weak = window.as_weak();
    selecting.on_pick(move |list, row, _control, shift| {
        if let Some(window) = weak.upgrade() {
            pick(&window, &list, row.max(0) as usize, shift);
        }
    });
    let weak = window.as_weak();
    selecting.on_hold(move |list, row| {
        if let Some(window) = weak.upgrade() {
            hold(&window, &list, row.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    selecting.on_drag_from(move |row| {
        if let Some(window) = weak.upgrade() {
            drag_from(&window, row.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    selecting.on_drag_to(move |row| {
        if let Some(window) = weak.upgrade() {
            drag_to(&window, i64::from(row));
        }
    });
    let weak = window.as_weak();
    selecting.on_foot_pressed(move |which, x, y| {
        if let Some(window) = weak.upgrade() {
            foot_pressed(&window, which.max(0) as usize, (x, y));
        }
    });
    let weak = window.as_weak();
    selecting.on_escape(move || {
        let Some(window) = weak.upgrade() else { return false };
        let on = CHOICE.with(|choice| choice.borrow().on);
        stop(&window);
        on
    });
    let weak = window.as_weak();
    selecting.on_all(move || {
        if let Some(window) = weak.upgrade() {
            all(&window, false);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    show(window);
}

/// JUKEBOX_SELECT=<n> begins choosing with the first n songs of the view shown ticked, for
/// pictures of it, once the library is read.
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let count: usize = std::env::var("JUKEBOX_SELECT").ok()?.parse().ok()?;
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(700), move || {
        let Some(window) = weak.upgrade() else { return };
        begin(&window);
        let first: HashSet<String> = ids_of(&sections::songs_shown()).into_iter().take(count).collect();
        choose(&window, first);
    });
    Some(timer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::Mark;

    /// Every entry of the sheet and of the bar is said, in every language, and marked.
    #[test]
    fn says_every_entry() {
        let words = words();
        for action in QUICK.iter().chain(LISTED) {
            assert!(!item(&words, action).label.is_empty(), "{action}");
            assert!(!icon(action).is_empty(), "{action} has no mark");
        }
        assert!(words.selected.say(3).contains('3'));
        assert_eq!(Mark::All.ticks(), (true, false));
    }
}

/// The songs chosen shuffled and played, as Shuffle all shuffles the library: no artist twice in a
/// row where it can be helped (spread_shuffle). Choosing stays as it is.
fn shuffle_chosen(window: &AppWindow) {
    let tracks = chosen();
    if tracks.len() < 2 {
        return;
    }
    use crate::next::shuffle::{artist_key, spread_shuffle};
    let queue = spread_shuffle(&tracks, |track: &Track| artist_key(track.artist.as_deref()), None, &mut crate::lists::smart::coin());
    playing::play_list(window, queue, 0);
}
