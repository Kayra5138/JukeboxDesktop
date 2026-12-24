//! The pages the Lists tab opens in its own place (ui/pages/list-pages.slint), as the phone opens
//! them in the tab: a smart list's rules written (smart-list.tsx), a list made out of a tag (the
//! tag page of PlaylistsScreen), a list's cover chosen (playlist.tsx's CoverPage, ImagePicker.kt)
//! and songs fetched into a list (TrackPicker). What each writes is the phone's (write.rs, the
//! rules by smart.rs's writeSmartRules); the tab is read again after it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use serde::Deserialize;
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::members::smart_tracks;
use super::smart::{self, Field, Op, Rule, Rules, SmartOrder, SmartTrack, Stats};
use super::store;
use super::tab;
use super::write;
use crate::library::{self, Track};
use crate::songs::{Looking, Rows};
use crate::words::Counted;
use crate::{AppWindow, ButtonKind, CardAction, FootBarData, ListPages, ListPagesWords, RuleRow, TagRow, db, menu, notice, places};

/// Enough tags to pick from without the page becoming the tag screen (TAG_CHOICES).
const TAG_CHOICES: usize = 60;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Problems {
    name: String,
    text: String,
    value: String,
    range: String,
    rule: Counted,
}

#[derive(Deserialize)]
struct Units {
    days: Counted,
    minutes: Counted,
    times: Counted,
    songs: Counted,
}

#[derive(Deserialize)]
struct Unsaved {
    title: String,
    body: String,
    keep: String,
    discard: String,
}

/// The editor's words (the words' `smart`, from the phone's t.smart).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmartWords {
    new_title: String,
    edit_title: String,
    name: String,
    name_placeholder: String,
    #[serde(rename = "match")]
    must_meet: String,
    all: String,
    any: String,
    rules: String,
    no_rules: String,
    add_rule: String,
    remove_rule: Counted,
    choose_field: String,
    asks_about: String,
    choose_tag: String,
    tag_sheet: String,
    no_tags: String,
    text_placeholder: String,
    tag_placeholder: String,
    value_of: String,
    from_of: String,
    to_of: String,
    and: String,
    limit: String,
    limit_off: String,
    limit_on: String,
    order: String,
    matching: Counted,
    matching_kept: Counted,
    save: String,
    create: String,
    problems: Problems,
    fields: std::collections::HashMap<String, String>,
    /// How a rule asks: words by the way's key, a number's more and less by what it counts.
    ops: Value,
    units: Units,
    orders: std::collections::HashMap<String, String>,
    unsaved: Unsaved,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagSheet {
    heading: String,
    follows: String,
    copy: String,
    follows_hint: String,
    copy_hint: String,
    no_tags: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackPicker {
    heading: String,
    search: String,
    add: Counted,
}

/// The lists' words these pages say (the words' `lists`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListWords {
    tag_sheet: TagSheet,
    cover: String,
    choose_picture: String,
    first_four: String,
    picture_failed: String,
    track_picker: TrackPicker,
    done: String,
}

fn smart_words() -> std::sync::Arc<SmartWords> {
    crate::words::part("smart")
}

fn list_words() -> std::sync::Arc<ListWords> {
    crate::words::part("lists")
}

/// A smart list's rules being written.
struct Editor {
    /// The list whose rules they are, none for a new one.
    id: Option<i64>,
    /// What was there to begin with, to tell whether anything changed.
    start_name: String,
    start_rules: String,
    name: String,
    rules: Rules,
    /// Set once Save has been pressed, from when what is wrong is said as well as kept from saving.
    tried: bool,
    /// Saved once: a second press while the page goes would make a second list.
    saved: bool,
    /// The songs as the rules ask about them, and what has been listened to, read once.
    tracks: Vec<SmartTrack>,
    stats: Stats,
    now: i64,
}

/// Songs being fetched into a list.
struct Adding {
    list: i64,
    songs: Vec<(Track, [String; 3])>,
    already: HashSet<String>,
    /// Those ticked, in the order they were.
    chosen: Vec<String>,
    found: Rc<Rows>,
    ticks: Rc<VecModel<i32>>,
}

/// Which page is open, and what it holds.
enum Open {
    Rules(Editor),
    Tag { live: bool, tags: Vec<(String, i64)>, made: bool },
    Cover { list: i64, songs: Vec<Track> },
    Add(Adding),
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn shared() -> Option<rusqlite::Connection> {
    db::open(&places::database()).ok()
}

fn with_open<T>(work: impl FnOnce(&mut Open) -> T) -> Option<T> {
    OPEN.with(|open| open.borrow_mut().as_mut().map(work))
}

/// The words of the pages, put in the window once each is opened (the language may have changed).
fn put_words(window: &AppWindow) {
    let smart = smart_words();
    let lists = list_words();
    let strings = |list: Vec<&str>| ModelRc::new(VecModel::from(list.into_iter().map(Into::into).collect::<Vec<slint::SharedString>>()));
    window.global::<ListPages>().set_words(ListPagesWords {
        name: smart.name.as_str().into(),
        name_placeholder: smart.name_placeholder.as_str().into(),
        r#match: smart.must_meet.as_str().into(),
        match_options: strings(vec![&smart.all, &smart.any]),
        rules: smart.rules.as_str().into(),
        no_rules: smart.no_rules.as_str().into(),
        add_rule: smart.add_rule.as_str().into(),
        choose_tag: smart.choose_tag.as_str().into(),
        and: smart.and.as_str().into(),
        limit: smart.limit.as_str().into(),
        limit_options: strings(vec![&smart.limit_off, &smart.limit_on]),
        limit_name: smart.limit_on.as_str().into(),
        order: smart.order.as_str().into(),
        orders: strings(smart::ORDERS.iter().map(|(key, _)| smart.orders.get(*key).map_or(*key, String::as_str)).collect()),
        tag_kinds: strings(vec![&lists.tag_sheet.follows, &lists.tag_sheet.copy]),
        no_tags: lists.tag_sheet.no_tags.as_str().into(),
        choose_picture: lists.choose_picture.as_str().into(),
        first_four: lists.first_four.as_str().into(),
        search: lists.track_picker.search.as_str().into(),
    });
}

/// [open] shown under [title].
fn show(window: &AppWindow, open: Open, title: &str, page: i32) {
    put_words(window);
    OPEN.with(|kept| *kept.borrow_mut() = Some(open));
    let pages = window.global::<ListPages>();
    pages.set_title(title.into());
    pages.set_page(page);
    refresh(window);
}

/// The page open put away, whatever was on it.
fn close(window: &AppWindow) {
    OPEN.with(|kept| *kept.borrow_mut() = None);
    window.global::<ListPages>().set_page(0);
}

/// Back from the page open: where rules were written and not saved, asked first, as the phone
/// asks before its page goes (usePreventRemove + ConfirmSheet).
pub(super) fn back(window: &AppWindow) {
    let unsaved = with_open(|open| match open {
        Open::Rules(editor) => !editor.saved && changed(editor),
        _ => false,
    })
    .unwrap_or(false);
    if !unsaved {
        close(window);
        return;
    }
    let words = smart_words();
    let weak = window.as_weak();
    menu::ask_with(window, &words.unsaved.title, &words.unsaved.body, &words.unsaved.keep, &words.unsaved.discard, true, move || {
        if let Some(window) = weak.upgrade() {
            close(&window);
        }
    });
}

/// The rules of list [id] opened to be written, or a new smart list's (none).
pub(super) fn open_rules(window: &AppWindow, id: Option<i64>) {
    let Some(shared) = shared() else { return };
    let list = id.and_then(|id| store::lists(&shared).unwrap_or_default().into_iter().find(|list| list.id == id));
    let (name, rules) = match &list {
        Some(list) if list.smart() => (list.name.clone(), smart::read_smart_rules(list.rules.as_deref())),
        Some(list) => (list.name.clone(), smart::empty_rules()),
        None => (String::new(), smart::empty_rules()),
    };
    let (music, _) = tab::music();
    let songs: Vec<&Track> = music.iter().collect();
    let (tracks, stats) = smart_tracks(&shared, &songs);
    let editor = Editor {
        id: list.as_ref().map(|list| list.id),
        start_name: name.clone(),
        start_rules: smart::write_smart_rules(&rules),
        name,
        rules,
        tried: false,
        saved: false,
        tracks,
        stats,
        now: library::now_ms(),
    };
    let words = smart_words();
    let title = if editor.id.is_some() { &words.edit_title } else { &words.new_title };
    show(window, Open::Rules(editor), title, 1);
}

/// The page that makes a list out of a tag.
pub(super) fn open_tag(window: &AppWindow) {
    let Some(shared) = shared() else { return };
    let mut tags = store::tag_counts(&shared).unwrap_or_default();
    tags.truncate(TAG_CHOICES);
    show(window, Open::Tag { live: true, tags, made: false }, &list_words().tag_sheet.heading, 2);
}

/// The page that chooses list [list]'s cover, from its songs as the tab has them.
pub(super) fn open_cover(window: &AppWindow, list: i64) {
    let Some((songs, _, _)) = tab::about(list) else { return };
    if songs.is_empty() {
        return;
    }
    show(window, Open::Cover { list, songs }, &list_words().cover, 3);
}

/// The page that fetches songs into list [list].
pub(super) fn open_add(window: &AppWindow, list: i64) {
    let (music, covers) = tab::music();
    let songs = music
        .into_iter()
        .map(|track| {
            let folded = Looking::folded(&track);
            (track, folded)
        })
        .collect();
    let found = Rc::new(Rows::plain(covers));
    let ticks = Rc::new(VecModel::default());
    let pages = window.global::<ListPages>();
    pages.set_query("".into());
    pages.set_found(ModelRc::from(found.clone()));
    pages.set_ticks(ModelRc::from(ticks.clone()));
    let adding = Adding { list, songs, already: members_of(list), chosen: Vec::new(), found, ticks };
    show(window, Open::Add(adding), &list_words().track_picker.heading, 4);
}

/// What list [id] holds now, by id.
fn members_of(id: i64) -> HashSet<String> {
    shared().and_then(|shared| write::list_track_ids(&shared, id).ok()).unwrap_or_default().into_iter().collect()
}

/// Whether the rules or the name are not what they were.
fn changed(editor: &Editor) -> bool {
    editor.name != editor.start_name || smart::write_smart_rules(&editor.rules) != editor.start_rules
}

/// What is wrong with saving the rules as they stand (the name, then the first rule that cannot
/// be asked), none where nothing is.
fn problem(editor: &Editor, words: &SmartWords) -> Option<String> {
    if editor.name.trim().is_empty() {
        return Some(words.problems.name.clone());
    }
    let at = editor.rules.rules.iter().position(|rule| smart::rule_problem(rule).is_some())?;
    Some(words.problems.rule.say(at as i64 + 1))
}

/// How [op] reads for [field]: the words for more and less depend on what is counted (opLabel).
fn op_label(words: &SmartWords, field: Field, op: Op) -> String {
    let said = |value: &Value| value.as_str().unwrap_or_default().to_string();
    if matches!(op, Op::More | Op::Less) {
        let kind = match field {
            Field::Year => "year",
            Field::Length => "length",
            _ => "count",
        };
        return said(&words.ops[kind][op.key()]);
    }
    said(&words.ops[op.key()])
}

/// A rule's number, said with what it counts (unitOf): a year as it is written, without a
/// thousands mark.
fn unit_of(words: &SmartWords, field: Field, value: f64) -> String {
    let count = value as i64;
    match field {
        Field::Year => count.to_string(),
        Field::Length => words.units.minutes.say(count),
        Field::Added | Field::LastPlayed => words.units.days.say(count),
        _ => words.units.times.say(count),
    }
}

/// What is wrong with [rule], as the card under it says once Save has been pressed (problemText).
fn problem_text(words: &SmartWords, rule: &Rule) -> String {
    match smart::rule_problem(rule) {
        Some(smart::Problem::Text) => words.problems.text.clone(),
        Some(smart::Problem::Range) => words.problems.range.clone(),
        Some(smart::Problem::Value | smart::Problem::Op) => words.problems.value.clone(),
        None => String::new(),
    }
}

/// A number of the window's, as a rule's number held in it.
fn whole(value: f64) -> i32 {
    if value.is_finite() { value.clamp(i32::MIN as f64, i32::MAX as f64) as i32 } else { 0 }
}

/// [rule], at [at], as its card shows it.
fn rule_row(words: &SmartWords, rule: &Rule, at: usize, tried: bool) -> RuleRow {
    let field = words.fields.get(rule.field.key()).cloned().unwrap_or_default();
    let ops = smart::ops_for(rule.field);
    let op = rule.op.unwrap_or(ops[0]);
    let (min, max, _) = smart::range_of(rule.field);
    // Fewer than nought is nothing, so the least a `less` can ask is one.
    let least = if op == Op::Less { min.max(1.) } else { min };
    let asked = op_label(words, rule.field, op);
    let put = |said: &str, with: &[(&str, &str)]| crate::words::put(said, with);
    RuleRow {
        field: field.as_str().into(),
        field_said: put(&words.asks_about, &[("field", &field)]).into(),
        remove_said: words.remove_rule.say(at as i64 + 1).into(),
        ops: ModelRc::new(VecModel::from(ops.iter().map(|&op| op_label(words, rule.field, op).into()).collect::<Vec<slint::SharedString>>())),
        op: ops.iter().position(|&one| one == op).map_or(-1, |at| at as i32),
        words: smart::asks_words(rule.field),
        tag: rule.field == Field::Tag,
        text: rule.text.as_str().into(),
        placeholder: if rule.field == Field::Tag { &words.tag_placeholder } else { &words.text_placeholder }.as_str().into(),
        text_said: put(&words.value_of, &[("field", &field), ("op", &asked)]).into(),
        never: op == Op::Never,
        between: op == Op::Between,
        value: whole(rule.value),
        to: whole(rule.to),
        least: whole(least),
        most: whole(max),
        value_said: unit_of(words, rule.field, rule.value).into(),
        to_said: unit_of(words, rule.field, rule.to).into(),
        from_label: put(&words.from_of, &[("field", &field)]).into(),
        to_label: put(&words.to_of, &[("field", &field)]).into(),
        wrong: if tried { problem_text(words, rule).into() } else { Default::default() },
    }
}

/// The page open drawn again from what it holds: [whole] where the rules came or went or a
/// rule's words were put in from elsewhere (a tag chosen), which makes its cards again; else
/// only what changed is written into them, so that a box being typed in keeps its place.
fn refresh(window: &AppWindow) {
    draw(window, true);
}

fn draw(window: &AppWindow, whole: bool) {
    let pages = window.global::<ListPages>();
    with_open(|open| match open {
        Open::Rules(editor) => {
            let words = smart_words();
            let rows: Vec<RuleRow> =
                editor.rules.rules.iter().enumerate().map(|(at, rule)| rule_row(&words, rule, at, editor.tried)).collect();
            if whole {
                pages.set_name(editor.name.as_str().into());
                pages.set_rules(ModelRc::new(VecModel::from(rows)));
            } else {
                let model = pages.get_rules();
                for (at, row) in rows.into_iter().enumerate() {
                    // What is typed stays as it is in its box: written back, it would move the cursor.
                    let had = model.row_data(at);
                    let row = RuleRow { text: had.map_or(row.text.clone(), |had| had.text), ..row };
                    model.set_row_data(at, row);
                }
            }
            pages.set_match(if editor.rules.every { 0 } else { 1 });
            pages.set_limited(editor.rules.limit.is_some());
            let limit = editor.rules.limit.unwrap_or(smart::LIMIT_START);
            pages.set_limit(limit as i32);
            pages.set_limit_least(smart::LIMIT_RANGE.0 as i32);
            pages.set_limit_most(smart::LIMIT_RANGE.1 as i32);
            pages.set_limit_said(words.units.songs.say(limit as i64).into());
            pages.set_order(smart::ORDERS.iter().position(|(_, order)| *order == editor.rules.order).unwrap_or(0) as i32);
            pages.set_name_wrong(if editor.tried && editor.name.trim().is_empty() { words.problems.name.as_str().into() } else { Default::default() });
            // The count, as the rules stand, of the songs and not the tapes; and how many the limit keeps.
            let count = smart::smart_list_matches(&editor.tracks, &editor.rules, &editor.stats, editor.now);
            let kept = editor.rules.limit.map_or(count, |limit| limit.min(count));
            let text = if kept < count { words.matching_kept.say2(count as i64, kept as i64) } else { words.matching.say(count as i64) };
            let label = if editor.id.is_some() { &words.save } else { &words.create };
            pages.set_foot(FootBarData {
                text: text.into(),
                // Said once Save has been pressed, not while a rule is still being written.
                note: if editor.tried { problem(editor, &words).unwrap_or_default().into() } else { Default::default() },
                actions: ModelRc::new(VecModel::from(vec![action(label, ButtonKind::Primary, false)])),
            });
        }
        Open::Tag { live, tags, .. } => {
            let words = list_words();
            pages.set_kind(if *live { 0 } else { 1 });
            pages.set_kind_hint(if *live { &words.tag_sheet.follows_hint } else { &words.tag_sheet.copy_hint }.as_str().into());
            let rows: Vec<TagRow> = tags
                .iter()
                .map(|(tag, count)| TagRow { tag: tag.as_str().into(), count: crate::words::format::number(*count as f64).into() })
                .collect();
            pages.set_tags(ModelRc::new(VecModel::from(rows)));
        }
        Open::Cover { songs, .. } => {
            let (_, covers) = tab::music();
            let rows = Rc::new(Rows::plain(covers));
            rows.set(songs.clone());
            pages.set_songs(ModelRc::from(rows));
        }
        Open::Add(adding) => {
            let words = list_words();
            let looking = Looking::for_(&pages.get_query());
            let found: Vec<Track> =
                adding.songs.iter().filter(|(track, folded)| looking.finds(track, folded)).map(|(track, _)| track.clone()).collect();
            let ticks: Vec<i32> = found
                .iter()
                .map(|track| if adding.already.contains(&track.id) { 2 } else if adding.chosen.contains(&track.id) { 1 } else { 0 })
                .collect();
            if whole {
                adding.found.set(found);
                adding.ticks.set_vec(ticks);
            } else {
                for (at, tick) in ticks.into_iter().enumerate() {
                    if adding.ticks.row_data(at) != Some(tick) {
                        adding.ticks.set_row_data(at, tick);
                    }
                }
            }
            let count = adding.chosen.len();
            pages.set_add_foot(FootBarData {
                text: Default::default(),
                note: Default::default(),
                actions: ModelRc::new(VecModel::from(vec![
                    action(&words.done, ButtonKind::Secondary, false),
                    action(&words.track_picker.add.say(count as i64), ButtonKind::Primary, count == 0),
                ])),
            });
        }
    });
}

fn action(label: &str, kind: ButtonKind, disabled: bool) -> CardAction {
    CardAction { label: label.into(), kind, disabled, busy: false }
}

/// A change to the rules: [work] done to the editor, and the page drawn again, wholly or not.
fn edit_rules(window: &AppWindow, whole: bool, work: impl FnOnce(&mut Editor)) {
    let done = with_open(|open| {
        if let Open::Rules(editor) = open {
            work(editor);
            true
        } else {
            false
        }
    });
    if done == Some(true) {
        draw(window, whole);
    }
}

/// The rule at [at] changed by [work].
fn edit_rule(window: &AppWindow, at: i32, whole: bool, work: impl FnOnce(&mut Rule)) {
    edit_rules(window, whole, |editor| {
        if let Some(rule) = editor.rules.rules.get_mut(at.max(0) as usize) {
            work(rule);
        }
    });
}

/// The rules saved: a list's own written over, or a new smart list made and opened on its page
/// in place of this one; where something is wrong, said, and nothing saved.
fn save(window: &AppWindow) {
    let words = smart_words();
    let Some(Some((id, name, written, renamed))) = with_open(|open| {
        let Open::Rules(editor) = open else { return None };
        if editor.saved {
            return None;
        }
        editor.tried = true;
        if problem(editor, &words).is_some() {
            return None;
        }
        editor.saved = true;
        let renamed = editor.name.trim() != editor.start_name;
        Some((editor.id, editor.name.clone(), smart::write_smart_rules(&editor.rules), renamed))
    }) else {
        draw(window, true);
        return;
    };
    let Some(shared) = shared() else { return };
    let at = library::now_ms();
    close(window);
    match id {
        Some(id) => {
            let _ = write::set_smart_rules(&shared, id, &written, at);
            if renamed {
                let _ = write::rename_list(&shared, id, &name, at);
            }
            tab::changed();
        }
        None => {
            if let Ok(made) = write::create_smart_list(&shared, &name, &written, at) {
                tab::open_list_page(made);
            }
        }
    }
}

/// A list made of [tag] (createFromTag): following it, read from the tag every time it is opened;
/// or a copy of what carries it now, which is somebody's to arrange from then on. Opened in place
/// of the page of tags.
fn make_from_tag(window: &AppWindow, at: usize) {
    let Some(Some((tag, live))) = with_open(|open| {
        let Open::Tag { live, tags, made } = open else { return None };
        // A second press while the page goes makes no second list.
        if *made {
            return None;
        }
        let tag = tags.get(at)?.0.clone();
        *made = true;
        Some((tag, *live))
    }) else {
        return;
    };
    let Some(shared) = shared() else { return };
    let now = library::now_ms();
    let made = if live {
        write::create_tag_list(&shared, &tag, &tag, now)
    } else {
        write::create_list(&shared, &tag, now).and_then(|id| {
            write::add_to_list(&shared, id, &store::tagged(&shared, &tag).unwrap_or_default(), now)?;
            Ok(id)
        })
    };
    close(window);
    if let Ok(id) = made {
        tab::open_list_page(id);
    }
}

/// The cover of the list whose cover is being chosen: one of its songs' (none for its first four).
fn choose_song(window: &AppWindow, song: Option<usize>) {
    let Some(Some((list, track))) = with_open(|open| {
        let Open::Cover { list, songs } = open else { return None };
        Some((*list, song.and_then(|at| songs.get(at)).map(|track| track.id.clone())))
    }) else {
        return;
    };
    if let Some(shared) = shared() {
        let _ = write::set_list_cover(&shared, list, track.as_deref());
    }
    close(window);
    tab::changed();
}

/// A picture of somebody's own made the cover of the list whose cover is being chosen: chosen in
/// the system's own dialog and kept as the phone keeps one (`pick::picture`), the list pointed at
/// the copy. Backing out of the dialog leaves the cover as it was; a picture that will not read
/// is said to.
fn choose_picture(window: &AppWindow) {
    let Some(Some(list)) = with_open(|open| if let Open::Cover { list, .. } = open { Some(*list) } else { None }) else { return };
    close(window);
    crate::pick::picture(window, move |window, kept| match kept {
        Some(uri) => {
            if let Some(shared) = shared() {
                let _ = write::set_list_picture(&shared, list, Some(&uri));
            }
            tab::changed();
        }
        None => notice::tell(window, &list_words().picture_failed, true),
    });
}

/// What the bar along the foot of songs being fetched was pressed for: Done, or the songs ticked
/// added to the list (addToPlaylist), the page left open for the next search.
fn add_pressed(window: &AppWindow, at: i32) {
    if at == 0 {
        close(window);
        return;
    }
    let Some(Some((list, chosen))) = with_open(|open| {
        let Open::Add(adding) = open else { return None };
        Some((adding.list, std::mem::take(&mut adding.chosen)))
    }) else {
        return;
    };
    if chosen.is_empty() {
        return;
    }
    if let Some(shared) = shared() {
        let _ = write::add_to_list(&shared, list, &chosen, library::now_ms());
    }
    with_open(|open| {
        if let Open::Add(adding) = open {
            adding.already = members_of(list);
        }
    });
    window.global::<ListPages>().set_query("".into());
    draw(window, true);
    tab::changed();
}

/// [work] given the window, for a press with no argument, one, or two.
fn on0(window: &AppWindow, work: impl Fn(&AppWindow) + 'static) -> impl Fn() + 'static {
    let weak = window.as_weak();
    move || {
        if let Some(window) = weak.upgrade() {
            work(&window);
        }
    }
}

fn on1<A>(window: &AppWindow, work: impl Fn(&AppWindow, A) + 'static) -> impl Fn(A) + 'static {
    let weak = window.as_weak();
    move |a| {
        if let Some(window) = weak.upgrade() {
            work(&window, a);
        }
    }
}

fn on2<A, B>(window: &AppWindow, work: impl Fn(&AppWindow, A, B) + 'static) -> impl Fn(A, B) + 'static {
    let weak = window.as_weak();
    move |a, b| {
        if let Some(window) = weak.upgrade() {
            work(&window, a, b);
        }
    }
}

/// The song on row [at] of those found ticked or no longer; one already in the list is ticked,
/// and stays so here.
fn toggle(window: &AppWindow, at: usize) {
    with_open(|open| {
        let Open::Add(adding) = open else { return };
        let Some(track) = adding.found.shown_tracks().into_iter().nth(at) else { return };
        if adding.already.contains(&track.id) {
            return;
        }
        match adding.chosen.iter().position(|one| *one == track.id) {
            Some(had) => {
                adding.chosen.remove(had);
            }
            None => adding.chosen.push(track.id),
        }
    });
    draw(window, false);
}

/// Connects the pages' presses.
pub(super) fn attach(window: &AppWindow) {
    let pages = window.global::<ListPages>();
    pages.on_back(on0(window, back));
    pages.on_named(on1(window, |window, name: slint::SharedString| edit_rules(window, false, |editor| editor.name = name.to_string())));
    pages.on_matched(on1(window, |window, at: i32| edit_rules(window, false, |editor| editor.rules.every = at == 0)));
    pages.on_op_chosen(on2(window, |window, at: i32, op: i32| {
        edit_rule(window, at, false, |rule| rule.op = smart::ops_for(rule.field).get(op.max(0) as usize).copied().or(rule.op));
    }));
    pages.on_typed(on2(window, |window, at: i32, text: slint::SharedString| edit_rule(window, at, false, |rule| rule.text = text.to_string())));
    pages.on_value_chosen(on2(window, |window, at: i32, value: i32| edit_rule(window, at, false, |rule| rule.value = value as f64)));
    pages.on_to_chosen(on2(window, |window, at: i32, value: i32| edit_rule(window, at, false, |rule| rule.to = value as f64)));
    pages.on_removed(on1(window, |window, at: i32| {
        edit_rules(window, true, |editor| {
            if (at.max(0) as usize) < editor.rules.rules.len() {
                editor.rules.rules.remove(at.max(0) as usize);
            }
        });
    }));
    pages.on_added(on0(window, |window| edit_rules(window, true, |editor| editor.rules.rules.push(smart::new_rule(Field::Tag)))));
    pages.on_limit_kind(on1(window, |window, at: i32| {
        edit_rules(window, false, |editor| editor.rules.limit = if at == 0 { None } else { Some(editor.rules.limit.unwrap_or(smart::LIMIT_START)) });
    }));
    pages.on_limit_chosen(on1(window, |window, value: i32| edit_rules(window, false, |editor| editor.rules.limit = Some(value.max(1) as usize))));
    pages.on_order_chosen(on1(window, |window, at: i32| {
        edit_rules(window, false, |editor| {
            editor.rules.order = smart::ORDERS.get(at.max(0) as usize).map_or(SmartOrder::Title, |(_, order)| *order);
        });
    }));
    pages.on_foot_pressed(on1(window, |window, _at: i32| save(window)));
    // What a rule asks about, chosen on a card of the fields (the phone's OptionSheet).
    let ask = on1(window, |window, at: i32| ask_field(window, at));
    pages.on_field_asked(move |at, _, _| ask(at));
    pages.on_tag_asked(on1(window, |window, at: i32| ask_tag(window, at)));
    pages.on_kind_chosen(on1(window, |window, at: i32| {
        with_open(|open| {
            if let Open::Tag { live, .. } = open {
                *live = at == 0;
            }
        });
        draw(window, true);
    }));
    pages.on_tag_pressed(on1(window, |window, at: i32| make_from_tag(window, at.max(0) as usize)));
    pages.on_picture(on0(window, choose_picture));
    pages.on_first_four(on0(window, |window| choose_song(window, None)));
    pages.on_song_chosen(on1(window, |window, at: i32| choose_song(window, Some(at.max(0) as usize))));
    pages.on_search(on1(window, |window, _text: slint::SharedString| draw(window, true)));
    pages.on_toggled(on1(window, |window, at: i32| toggle(window, at.max(0) as usize)));
    pages.on_add_foot_pressed(on1(window, |window, at: i32| add_pressed(window, at)));
}

/// What the rule at [at] asks about, chosen from every field.
fn ask_field(window: &AppWindow, at: i32) {
    let words = smart_words();
    let Some(Some(field)) = with_open(|open| match open {
        Open::Rules(editor) => editor.rules.rules.get(at.max(0) as usize).map(|rule| rule.field),
        _ => None,
    }) else {
        return;
    };
    let options: Vec<(String, String)> =
        smart::FIELDS.iter().map(|(key, _)| (words.fields.get(*key).cloned().unwrap_or_default(), String::new())).collect();
    let chosen = smart::FIELDS.iter().position(|(_, one)| *one == field).unwrap_or(0);
    let weak = window.as_weak();
    menu::choose(window, &words.choose_field, "", &options, chosen, move |picked| {
        let (Some(window), Some((_, field))) = (weak.upgrade(), smart::FIELDS.get(picked)) else { return };
        let field = *field;
        edit_rule(&window, at, true, |rule| *rule = smart::with_field(rule, field));
    });
}

/// The tag the rule at [at] asks for, chosen from those there are, the most carried first.
fn ask_tag(window: &AppWindow, at: i32) {
    let words = smart_words();
    let Some(shared) = shared() else { return };
    let mut tags = store::tag_counts(&shared).unwrap_or_default();
    tags.truncate(TAG_CHOICES);
    let had = with_open(|open| match open {
        Open::Rules(editor) => editor.rules.rules.get(at.max(0) as usize).map(|rule| rule.text.clone()),
        _ => None,
    })
    .flatten()
    .unwrap_or_default();
    let options: Vec<(String, String)> = tags.iter().map(|(tag, count)| (tag.clone(), words.units.songs.say(*count))).collect();
    let chosen = tags.iter().position(|(tag, _)| *tag == had).unwrap_or(usize::MAX);
    let note = if tags.is_empty() { words.no_tags.as_str() } else { "" };
    let weak = window.as_weak();
    menu::choose(window, &words.tag_sheet, note, &options, chosen, move |picked| {
        let (Some(window), Some((tag, _))) = (weak.upgrade(), tags.get(picked)) else { return };
        let tag = tag.clone();
        edit_rule(&window, at, true, |rule| rule.text = tag);
    });
}
