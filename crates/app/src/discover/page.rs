//! Discover's page on the Search tab (the phone's DiscoverPanel, DiscoverBar, DiscoverHeader,
//! DiscoverRow, DiscoverMenu, DiscoverNotice, DiscoverAbout and ListEdges): the engine's view
//! put on the window as show.rs says to show it, and what is pressed handed to the engine.

use std::cell::RefCell;
use std::sync::Arc;

use serde::Deserialize;
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use super::core::Dismissed;
use super::engine;
use super::show::{self, Action, EmptyShows, ListFoot, Mark, StatusLine, Tone};
use super::view::{DiscoverView, EntryView, NoticeKind};
use crate::words::counted::Counted;
use crate::{ActionSign, AppWindow, Discover, DiscoverAway, DiscoverRowData, DiscoverSettingsWords, DiscoverWords, LineTone, RowAction, RowMark};

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct Panel {
    refresh: String,
    slide_to_refresh: String,
    release_to_refresh: String,
    updated: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct Header {
    not_yet: String,
    about: String,
    settings: String,
    find_more: String,
    dismiss: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct Empty {
    building: String,
    none: String,
    finding_more: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct About {
    heading: String,
    what: String,
    source: String,
    keep: String,
    exclude: String,
    room: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct StatusWords {
    show_now: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct SettingsWords {
    heading: String,
    count: String,
    count_note: String,
    refresh: String,
    every_days: Counted,
    manual: String,
    refresh_note: String,
    ready: String,
    ready_none: String,
    ready_note: String,
    wifi: String,
    wifi_note: String,
    preview: String,
    preview_note: String,
    next_list: String,
    excluded: String,
    none_excluded: String,
    allow_again: String,
    allow_again_label: String,
    unblock: String,
    unblock_label: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct Taste {
    popularity: String,
    popularity_known: String,
    popularity_any: String,
    popularity_deep: String,
    popularity_note: String,
    blocked_artists: String,
    none_blocked_artists: String,
    blocked_artists_note: String,
}

#[derive(Deserialize, Default, Clone)]
struct ListenDays {
    title: String,
    note: String,
    days: Counted,
}

#[derive(Deserialize, Default, Clone)]
struct Listen {
    days: ListenDays,
}

#[derive(Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
struct PageWords {
    settings: SettingsWords,
    taste: Taste,
    listen: Listen,
    panel: Panel,
    header: Header,
    empty: Empty,
    about: About,
    status: StatusWords,
}

#[derive(Deserialize, Default, Clone)]
struct SharedWords {
    retry: String,
}

fn words() -> Arc<PageWords> {
    crate::words::part("discover")
}

thread_local! {
    /// What was last put on the window, so that the same view is not put there again.
    static SHOWN: RefCell<Option<Arc<DiscoverView>>> = const { RefCell::new(None) };
    /// The notice last said, so that one is said once.
    static SAID: RefCell<Option<(NoticeKind, i64)>> = const { RefCell::new(None) };
}

pub fn attach(window: &AppWindow) {
    let d = window.global::<Discover>();
    let weak = window.as_weak();
    d.on_shown(move || {
        engine::maintain();
        if let Some(window) = weak.upgrade() {
            show(&window, true);
        }
    });
    d.on_play(|row| {
        if let Some(id) = id_on(row as usize) {
            engine::play(&id);
        }
    });
    d.on_action(|row, action| {
        let Some(entry) = entry_on(row as usize) else { return };
        // Keep where it is offered, then not this song: the row's two signs in their order.
        if action == 0 && !entry.keeping {
            engine::keep(&entry.id);
        } else {
            engine::exclude(&entry.id, false);
        }
    });
    let weak = window.as_weak();
    d.on_ask_menu(move |row, x, y| {
        if let (Some(window), Some(entry)) = (weak.upgrade(), entry_on(row as usize)) {
            menu(&window, &entry, x, y);
        }
    });
    d.on_refresh(engine::refresh);
    d.on_find_more(engine::find_more);
    d.on_dismiss(|| engine::dismiss(Dismissed::Problem));
    let weak = window.as_weak();
    d.on_about(move || {
        if let Some(window) = weak.upgrade() {
            let a = &words().about;
            let body = [a.what.as_str(), a.source.as_str(), a.keep.as_str(), a.exclude.as_str(), a.room.as_str()].join("\n\n");
            crate::menu::tell_card(&window, &a.heading, &body, || {});
        }
    });
    let weak = window.as_weak();
    d.on_settings(move || {
        if let Some(window) = weak.upgrade() {
            // Discover's settings are Settings › Downloads & Discover's, opened there.
            window.set_tab(3);
            window.global::<crate::Settings>().invoke_open("settings-downloads".into());
        }
    });
    let weak = window.as_weak();
    d.on_set(move |which, value| {
        if let Some(name) = SETTINGS.get(which as usize) {
            set(name, value);
        }
        if let Some(window) = weak.upgrade() {
            show_settings(&window);
        }
    });
    let weak = window.as_weak();
    d.on_fold(move |which| {
        let Some(window) = weak.upgrade() else { return };
        let d = window.global::<Discover>();
        if which == 0 {
            d.set_excluded_open(!d.get_excluded_open());
        } else {
            d.set_blocked_open(!d.get_blocked_open());
        }
        show_settings(&window);
    });
    let weak = window.as_weak();
    d.on_allow(move |row| {
        let Some(shared) = crate::db::open(&crate::places::database()).ok() else { return };
        if let Some(song) = super::store::blocked_songs(&shared).get(row as usize) {
            engine::allow_again(&song.id, &super::policy::song_key(&song.title, Some(&song.artist)));
        }
        if let Some(window) = weak.upgrade() {
            show_settings(&window);
        }
    });
    let weak = window.as_weak();
    d.on_unblock(move |row| {
        let Some(shared) = crate::db::open(&crate::places::database()).ok() else { return };
        if let Some(artist) = super::feedback::blocked_artists(&shared).get(row as usize) {
            super::feedback::unblock_artist(&shared, &artist.id);
            engine::maintain();
        }
        if let Some(window) = weak.upgrade() {
            show_settings(&window);
        }
    });
    let weak = window.as_weak();
    engine::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window, false);
            crate::heard::show(&window);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window, true);
        }
    });
    engine::attach();
}

/// The settings the page changes, by their place in `Discover.set` and their names as the
/// phone's settings keep them.
const SETTINGS: [&str; 7] = ["count", "refreshDays", "ready", "wifiOnly", "preview", "popularity", "listenDays"];

fn id_on(row: usize) -> Option<String> {
    entry_on(row).map(|entry| entry.id.clone())
}

fn entry_on(row: usize) -> Option<Arc<EntryView>> {
    SHOWN.with(|shown| shown.borrow().as_ref().and_then(|view| view.entries.get(row).cloned()))
}

fn mark_of(mark: Mark) -> RowMark {
    match mark {
        Mark::None => RowMark::None,
        Mark::Queued => RowMark::Queued,
        Mark::Working => RowMark::Working,
        Mark::Progress => RowMark::Progress,
        Mark::Ready => RowMark::Ready,
        Mark::Playing => RowMark::Playing,
        Mark::Alert => RowMark::Alert,
    }
}

fn tone_of(tone: Tone) -> LineTone {
    match tone {
        Tone::Plain => LineTone::Plain,
        Tone::Accent => LineTone::Accent,
        Tone::Muted => LineTone::Muted,
        Tone::Danger => LineTone::Danger,
    }
}

fn action_of(action: Option<Action>) -> i32 {
    match action {
        None => 0,
        Some(Action::Refresh) => 1,
        Some(Action::FindMore) => 2,
    }
}

/// The picture of a song: the cover the list came with where the app has it as a file (fetched
/// ahead by the queue's sleeves), the file's own once there is one; an empty tile meanwhile.
fn cover_of(entry: &EntryView) -> Image {
    let kept = entry.cover_url.as_deref().and_then(|cover| crate::covers::artwork::kept_in(&crate::places::artwork(), cover));
    let kept = kept.or_else(|| {
        let uri = entry.track.as_ref()?.artwork_uri.clone().flatten()?;
        url::Url::parse(&uri).ok()?.to_file_path().ok()
    });
    if kept.is_none() {
        // Asked for once, a file by the time the list is drawn again.
        crate::youtube::sleeve::ahead(entry.cover_url.as_deref());
    }
    kept.and_then(|path| Image::load_from_path(&path).ok()).unwrap_or_default()
}

fn row_of(entry: &EntryView, said: &show::Words) -> DiscoverRowData {
    let shows = show::row_shows(entry, said);
    let mut actions = Vec::new();
    if !shows.gone {
        actions.push(RowAction { sign: ActionSign::Keep, state: if shows.keeping { 1 } else { 0 }, percent: SharedString::new(), label: said.row.keep.as_str().into(), enabled: !shows.keeping });
        actions.push(RowAction { sign: ActionSign::Exclude, state: 0, percent: SharedString::new(), label: said.row.exclude.as_str().into(), enabled: true });
    }
    DiscoverRowData {
        title: entry.title.as_str().into(),
        line: shows.line.as_str().into(),
        tone: tone_of(shows.tone),
        mark: mark_of(shows.mark),
        progress: shows.progress as f32,
        caption: shows.caption.as_str().into(),
        chosen: shows.chosen,
        playing: entry.is_playing,
        gone: shows.gone,
        cover: cover_of(entry),
        said: show::row_label(entry, said).into(),
        mark_said: entry.said.as_str().into(),
        actions: ModelRc::new(VecModel::from(actions)),
    }
}

/// Puts the view on the window, unless it is the one there already ([again]: in any case).
pub fn show(window: &AppWindow, again: bool) {
    let Some(view) = engine::view() else { return };
    let same = SHOWN.with(|shown| shown.borrow().as_ref().is_some_and(|was| Arc::ptr_eq(was, &view) || **was == *view));
    if same && !again {
        return;
    }
    SHOWN.with(|shown| *shown.borrow_mut() = Some(view.clone()));
    let w = words();
    let said = show::words();
    let d = window.global::<Discover>();
    d.set_words(DiscoverWords {
        refresh: w.panel.refresh.as_str().into(),
        slide: w.panel.slide_to_refresh.as_str().into(),
        release: w.panel.release_to_refresh.as_str().into(),
        about: w.header.about.as_str().into(),
        settings: w.header.settings.as_str().into(),
        find_more: w.header.find_more.as_str().into(),
        finding_more: w.empty.finding_more.as_str().into(),
        dismiss: w.header.dismiss.as_str().into(),
        retry: crate::words::part::<SharedWords>("shared").retry.as_str().into(),
        building: w.empty.building.as_str().into(),
        none: w.empty.none.as_str().into(),
    });
    let rows: Vec<DiscoverRowData> = view.entries.iter().map(|entry| row_of(entry, &said)).collect();
    d.set_rows(ModelRc::new(VecModel::from(rows)));
    let status = &view.status;
    d.set_has_list(!view.entries.is_empty());
    d.set_building(status.building.is_some());
    let showable = status.preparing.as_ref().is_some_and(|p| p.ready > 0);
    d.set_refresh_off(status.building.is_some() || (status.preparing.is_some() && !showable));
    d.set_ready_said(if showable { w.status.show_now.as_str() } else { "" }.into());
    d.set_updated(
        status
            .updated_at
            .map_or_else(|| w.header.not_yet.clone(), |at| crate::words::put(&w.panel.updated, &[("date", &crate::words::format::date_time_at(at))]))
            .into(),
    );
    let (kind, text, fraction, action) = match show::status_line(status) {
        StatusLine::None => (0, String::new(), -1., 0),
        StatusLine::Problem { text, action } => (1, text, -1., action_of(action)),
        StatusLine::Building { text, fraction } => (2, text, fraction.unwrap_or(-1.), 0),
        StatusLine::Preparing { text, fraction } => (3, text, fraction, 0),
        StatusLine::Waiting { text } => (4, text, -1., 0),
    };
    d.set_status_kind(kind);
    d.set_status_text(text.into());
    d.set_status_fraction(fraction as f32);
    d.set_status_action(action);
    let (kind, text, action) = match show::empty_shows(status) {
        EmptyShows::None => (0, String::new(), 0),
        EmptyShows::Skeleton => (1, String::new(), 0),
        EmptyShows::Problem { text, action } => (2, text, action_of(action)),
    };
    d.set_empty_kind(kind);
    d.set_empty_text(text.into());
    d.set_empty_action(action);
    let foot = show::list_foot(status, view.entries.len());
    d.set_foot(match foot {
        ListFoot::None => 0,
        ListFoot::Finding => 1,
        ListFoot::FindMore => 2,
    });
    d.set_foot_said(show::short_said(status.vacancies).into());
    notice(window, &view);
    show_settings(window);
}

/// One of Discover's settings changed, at once (DiscoverSettings' `change`); how long a song
/// listened to stays is listening's own.
fn set(name: &str, value: i32) {
    if name == "listenDays" {
        return crate::listen::set_listen_days(value as i64);
    }
    let Some(view) = engine::view() else { return };
    let mut settings = serde_json::to_value(&view.settings).unwrap_or_default();
    settings[name] = match name {
        "wifiOnly" | "preview" => serde_json::json!(value != 0),
        "popularity" => serde_json::json!(["known", "any", "deep"][value.clamp(0, 2) as usize]),
        _ => serde_json::json!(value),
    };
    engine::configure(super::policy::settings_from(&settings));
}

/// Discover's settings as they stand, put on the window (DiscoverSettings).
fn show_settings(window: &AppWindow) {
    let Some(view) = engine::view() else { return };
    let w = words();
    let s = &w.settings;
    let d = window.global::<Discover>();
    d.set_settings_words(DiscoverSettingsWords {
        heading: s.heading.as_str().into(),
        count: s.count.as_str().into(),
        count_note: s.count_note.as_str().into(),
        refresh: s.refresh.as_str().into(),
        refresh_note: s.refresh_note.as_str().into(),
        ready: s.ready.as_str().into(),
        ready_note: s.ready_note.as_str().into(),
        wifi: s.wifi.as_str().into(),
        wifi_note: s.wifi_note.as_str().into(),
        preview: s.preview.as_str().into(),
        preview_note: s.preview_note.as_str().into(),
        popularity: w.taste.popularity.as_str().into(),
        // What it chooses, and that the list on show stays as it is: the phone's two lines under it.
        popularity_note: format!("{}\n{}", w.taste.popularity_note, s.next_list).into(),
        next_list: s.next_list.as_str().into(),
        known: w.taste.popularity_known.as_str().into(),
        any: w.taste.popularity_any.as_str().into(),
        deep: w.taste.popularity_deep.as_str().into(),
        excluded: s.excluded.as_str().into(),
        none_excluded: s.none_excluded.as_str().into(),
        allow_again: s.allow_again.as_str().into(),
        blocked: w.taste.blocked_artists.as_str().into(),
        none_blocked: w.taste.none_blocked_artists.as_str().into(),
        blocked_note: w.taste.blocked_artists_note.as_str().into(),
        unblock: s.unblock.as_str().into(),
        listen: w.listen.days.title.as_str().into(),
        listen_note: w.listen.days.note.as_str().into(),
    });
    let settings = &view.settings;
    let number = |n: u32| crate::words::format::number(n as f64);
    d.set_count(settings.count as i32);
    d.set_count_said(number(settings.count).into());
    d.set_refresh_days(settings.refresh_days as i32);
    d.set_refresh_said(if settings.refresh_days == 0 { s.manual.clone() } else { s.every_days.say(settings.refresh_days as i64) }.into());
    d.set_ready(settings.ready as i32);
    d.set_ready_said_number(if settings.ready == 0 { s.ready_none.clone() } else { number(settings.ready) }.into());
    d.set_wifi_only(settings.wifi_only);
    d.set_previews(super::policy::previews_on(settings));
    d.set_popularity(match settings.popularity() {
        super::policy::Popularity::Known => 0,
        super::policy::Popularity::Any => 1,
        super::policy::Popularity::Deep => 2,
    });
    let days = crate::listen::listen_days();
    d.set_listen_days(days as i32);
    d.set_listen_said(w.listen.days.days.say(days).into());
    // The two lists of what was turned away, read when one is open and not kept up from anywhere.
    let shared = crate::db::open(&crate::places::database()).ok();
    let excluded: Vec<DiscoverAway> = match (&shared, d.get_excluded_open()) {
        (Some(shared), true) => super::store::blocked_songs(shared)
            .into_iter()
            .map(|song| DiscoverAway {
                said: crate::words::put(&s.allow_again_label, &[("title", &song.title)]).into(),
                title: song.title.into(),
                subtitle: song.artist.into(),
            })
            .collect(),
        _ => Vec::new(),
    };
    d.set_excluded(ModelRc::new(VecModel::from(excluded)));
    let blocked: Vec<DiscoverAway> = match (&shared, d.get_blocked_open()) {
        (Some(shared), true) => super::feedback::blocked_artists(shared)
            .into_iter()
            .map(|artist| DiscoverAway {
                said: crate::words::put(&s.unblock_label, &[("artist", &artist.artist)]).into(),
                title: artist.artist.into(),
                subtitle: SharedString::new(),
            })
            .collect(),
        _ => Vec::new(),
    };
    d.set_blocked(ModelRc::new(VecModel::from(blocked)));
}

/// The last thing done that somebody may want to know of, or take back (DiscoverNotice), said
/// once as the app says any such thing.
fn notice(window: &AppWindow, view: &DiscoverView) {
    let Some(notice) = view.notice.as_ref() else { return };
    let key = (notice.kind, notice.until);
    if SAID.with(|said| *said.borrow() == Some(key)) {
        return;
    }
    SAID.with(|said| *said.borrow_mut() = Some(key));
    if notice.can_undo {
        crate::notice::offer_undo(window, &notice.text, engine::undo);
    } else {
        crate::notice::tell(window, &notice.text, notice.kind == NoticeKind::KeepFailed);
    }
}

/// Everything that can be done to one song of the list and everything there is to say about it
/// (DiscoverMenu): its four entries, and under its name its state in full and why it was chosen,
/// at length.
fn menu(window: &AppWindow, entry: &EntryView, x: f32, y: f32) {
    let said = show::words();
    let m = &said.menu;
    let item = |key: &str, label: &str, hint: &str, icon: &str, danger: bool| crate::MenuItem {
        key: key.into(),
        label: label.into(),
        short: label.into(),
        detail: hint.into(),
        icon: icon.into(),
        danger,
        ..Default::default()
    };
    let mut entries = Vec::new();
    if entry.can_play {
        entries.push(item("play", &m.play.label, &m.play.hint, "play-outline", false));
        let keep = if entry.keeping { said.row.keeping.clone() } else { m.keep.label.clone() };
        entries.push(item("keep", &keep, &m.keep.hint, "plus", false));
        entries.push(item("exclude", &m.exclude.label, &m.exclude.hint, "minus", false));
        let never = crate::words::put(&m.never_artist.label, &[("artist", &entry.artist)]);
        entries.push(item("neverArtist", &never, &m.never_artist.hint, "cross", true));
    }
    let detail = format!("{}\n{}", entry.artist, entry.said);
    let about = std::iter::once(crate::words::format::upper(&m.why)).chain(show::why_lines(entry, &said)).collect::<Vec<_>>().join("\n");
    let id = entry.id.clone();
    let keeping = entry.keeping;
    crate::menu::plain_about(window, &entry.title, &detail, &about, Vec::new(), entries, (x, y), move |chosen| match chosen.as_str() {
        "play" => engine::play(&id),
        "keep" if !keeping => engine::keep(&id),
        "exclude" => engine::exclude(&id, false),
        "neverArtist" => engine::exclude(&id, true),
        _ => {}
    });
}
