//! The Search tab's window side (the phone's search.tsx, VideoResults.tsx and DownloadsList.tsx):
//! the search made on its own thread and shown when it comes, the last ten searches kept for five
//! minutes as the phone keeps them, a playlist opened in the results' place and gone back from,
//! each video's download asked for and shown as it goes (its job's state, or a tick for a song
//! the library has already by a file no job knows of: `view::owned_videos`), the queue's page,
//! and the pictures of what was found, fetched one at a time and kept small.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use super::data::{self, Video};
use super::failure::Trouble;
use super::{innertube, store, view, words};
use crate::{ActionSign, AppWindow, JobEntry, RowAction, Search, SearchWords, VideoEntry};

/// How many results a search shows at most, a playlist's included (`results.slice(0, 500)`).
const SHOWN: usize = 500;
/// How long a search is kept, and how many of them (search.tsx `cache`).
const KEPT_FOR: Duration = Duration::from_secs(5 * 60);
const KEPT: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Discover,
    Videos,
    Playlist,
}

impl Mode {
    fn of(index: i32) -> Mode {
        match index {
            0 => Mode::Discover,
            2 => Mode::Playlist,
            _ => Mode::Videos,
        }
    }

    fn index(self) -> i32 {
        match self {
            Mode::Discover => 0,
            Mode::Videos => 1,
            Mode::Playlist => 2,
        }
    }
}

#[derive(Default)]
struct State {
    results: Vec<Video>,
    searched: bool,
    message: Option<String>,
    opened_from: Option<(String, Vec<Video>)>,
    adding: Option<String>,
    cache: Vec<(String, Instant, Vec<Video>)>,
    /// Which way of downloading was last open, to go back to from Discover.
    download_as: Option<Mode>,
    /// JUKEBOX_SEARCH_PROGRESS: a row drawn as being fetched, for a picture.
    shown_progress: Option<(usize, i64)>,
    /// Videos chosen among the results to be downloaded together, by their rows, while choosing.
    choosing: bool,
    chosen: std::collections::BTreeSet<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static WINDOW: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
    static PICTURES: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
}

/// The search under way, by its number: a newer one, or a stop, makes an older one's answer
/// nobody's.
static SEARCH: AtomicU64 = AtomicU64::new(0);
static SEARCH_STOPPED: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

pub fn the_window() -> Option<AppWindow> {
    WINDOW.with(|window| window.borrow().as_ref().and_then(slint::Weak::upgrade))
}

/// The phone's youtubeError: the sentence a failure's code is answered with, else [fallback].
fn said_error(trouble: &Trouble, fallback: &str) -> String {
    super::youtube_error_in(crate::words::now(), Some(trouble.failure.code()), "", fallback)
}

fn put_words(window: &AppWindow) {
    let w = words();
    let q = &w.queue;
    window.global::<Search>().set_words(SearchWords {
        discover: w.modes.discover.as_str().into(),
        download: w.modes.download.as_str().into(),
        videos: w.modes.videos.as_str().into(),
        playlists: w.modes.playlists.as_str().into(),
        go: w.search.as_str().into(),
        cancel: w.cancel.as_str().into(),
        searching: w.searching.as_str().into(),
        back_to_results: w.back_to_results.as_str().into(),
        mp3: w.formats.mp3.as_str().into(),
        original: w.formats.original.as_str().into(),
        downloads: w.downloads.as_str().into(),
        downloads_note: w.settings_note.as_str().into(),
        pause: q.pause.as_str().into(),
        resume: q.resume.as_str().into(),
        cancel_all: q.cancel_all.as_str().into(),
        clear: q.clear.as_str().into(),
        clear_said: q.clear_label.as_str().into(),
        empty_heading: q.empty.heading.as_str().into(),
        empty_body: q.empty.body.as_str().into(),
    });
}

/// The words Settings' search finds the downloads' pages by.
pub fn words_of(page: &str) -> Vec<String> {
    let w = words();
    let q = &w.queue;
    match page {
        "settings-downloads" => vec![w.downloads.clone(), w.settings_note.clone()],
        _ => vec![q.pause.clone(), q.resume.clone(), q.cancel_all.clone(), q.clear.clone()],
    }
}

fn mode(window: &AppWindow) -> Mode {
    Mode::of(window.global::<Search>().get_mode())
}

fn format(window: &AppWindow) -> &'static str {
    if window.global::<Search>().get_format() == 1 { "original" } else { "mp3" }
}

pub fn attach(window: &AppWindow) {
    WINDOW.with(|kept| *kept.borrow_mut() = Some(window.as_weak()));
    put_words(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            put_words(&window);
            show(&window);
        }
    });
    // Told from the worker's thread; shown on the window's.
    store::when_told(|_| {
        let _ = slint::invoke_from_event_loop(|| {
            if let Some(window) = the_window() {
                show(&window);
            }
        });
    });
    let search = window.global::<Search>();
    let weak = window.as_weak();
    search.on_shown(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    let weak = window.as_weak();
    search.on_search(move || {
        if let Some(window) = weak.upgrade() {
            let query = window.global::<Search>().get_query().to_string();
            let as_mode = mode(&window);
            run_search(&window, &query, false, as_mode);
        }
    });
    let weak = window.as_weak();
    search.on_cancel_search(move || {
        stop_search();
        if let Some(window) = weak.upgrade() {
            window.global::<Search>().set_searching(false);
            show(&window);
        }
    });
    let weak = window.as_weak();
    search.on_choose_mode(move |chosen| {
        let Some(window) = weak.upgrade() else { return };
        stop_search();
        let s = window.global::<Search>();
        let to = if chosen < 0 { with(|state| state.download_as).unwrap_or(Mode::Videos) } else { Mode::of(chosen) };
        let was = mode(&window);
        with(|state| state.opened_from = None);
        if to != Mode::Discover && was != Mode::Discover && to != was {
            // Another way of downloading: what was found the other way is not this one's.
            with(|state| {
                state.results.clear();
                state.searched = false;
                state.message = None;
            });
        }
        if to != Mode::Discover {
            with(|state| state.download_as = Some(to));
        }
        s.set_mode(to.index());
        show(&window);
    });
    let weak = window.as_weak();
    search.on_choose_format(move |chosen| {
        if let Some(window) = weak.upgrade() {
            window.global::<Search>().set_format(chosen);
            show(&window);
        }
    });
    let weak = window.as_weak();
    search.on_open(move |row| {
        let Some(window) = weak.upgrade() else { return };
        let Some(video) = with(|state| state.results.get(row as usize).cloned()) else { return };
        if !video.is_playlist() || with(|state| state.adding.is_some()) {
            return;
        }
        let query = window.global::<Search>().get_query().to_string();
        with(|state| state.opened_from = Some((query, state.results.clone())));
        window.global::<Search>().set_query(video.url.as_str().into());
        run_search(&window, &video.url, true, Mode::Playlist);
    });
    let weak = window.as_weak();
    search.on_back(move || {
        let Some(window) = weak.upgrade() else { return };
        stop_search();
        let Some((query, results)) = with(|state| state.opened_from.take()) else { return };
        window.global::<Search>().set_query(query.into());
        window.global::<Search>().set_searching(false);
        with(|state| {
            state.results = results;
            state.choosing = false;
            state.chosen.clear();
            state.searched = true;
            state.message = None;
        });
        show(&window);
    });
    let weak = window.as_weak();
    search.on_action(move |row, action| {
        let Some(window) = weak.upgrade() else { return };
        // The row's actions in the order it draws them: Listen first where it is offered.
        let listens = window.global::<Search>().get_results().row_data(row as usize)
            .and_then(|entry| entry.actions.row_data(action as usize))
            .is_some_and(|shown| shown.sign == ActionSign::Play);
        if listens { listen(&window, row as usize) } else { add(&window, row as usize) }
    });
    let weak = window.as_weak();
    search.on_choose(move |on| {
        let Some(window) = weak.upgrade() else { return };
        with(|state| {
            state.choosing = on;
            state.chosen.clear();
        });
        show(&window);
    });
    let weak = window.as_weak();
    search.on_tick(move |row| {
        let Some(window) = weak.upgrade() else { return };
        let row = row.max(0) as usize;
        with(|state| {
            if !state.chosen.remove(&row) {
                state.chosen.insert(row);
            }
        });
        show(&window);
    });
    let weak = window.as_weak();
    search.on_download_chosen(move || {
        let Some(window) = weak.upgrade() else { return };
        let rows: Vec<usize> = with(|state| {
            state.choosing = false;
            std::mem::take(&mut state.chosen).into_iter().collect()
        });
        for row in rows {
            add(&window, row);
        }
        show(&window);
    });
    let weak = window.as_weak();
    search.on_download_all(move || {
        if let Some(window) = weak.upgrade() {
            add_playlist(&window);
        }
    });
    let weak = window.as_weak();
    search.on_open_queue(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Search>().set_queue_open(true);
            show(&window);
        }
    });
    let weak = window.as_weak();
    search.on_job_action(move |row, action| {
        if let Some(window) = weak.upgrade() {
            job_action(&window, row as usize, action as usize);
        }
    });
    search.on_pause(|| store::set_paused(!store::paused()));
    let weak = window.as_weak();
    search.on_cancel_all(move || {
        let Some(window) = weak.upgrade() else { return };
        let q = &words().queue;
        crate::menu::ask_with(&window, &q.cancel_all_question, &q.cancel_all_hint, &q.keep, &q.cancel_all, true, store::cancel_all);
    });
    search.on_clear(store::clear_finished);

    // JUKEBOX_SEARCH=<a recorded answer> shows its results, as if searched for, for a picture of
    // the tab: nothing is asked of YouTube. JUKEBOX_SEARCH_PROGRESS=<row>,<percent> draws that
    // row's download as under way.
    if let Some(recorded) = std::env::var_os("JUKEBOX_SEARCH") {
        // Nor their pictures: a picture of the tab asks nobody anything.
        NO_PICTURES.store(true, Ordering::SeqCst);
        let answer: Value = std::fs::read_to_string(&recorded).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let (entries, _) = innertube::entries_of(&answer);
        let found = data::results(&serde_json::json!({ "entries": entries }), 20);
        window.global::<Search>().set_query("barış manço dağlar dağlar".into());
        with(|state| {
            state.results = found;
            state.searched = true;
        });
        window.global::<Search>().set_mode(Mode::Videos.index());
    }
    if let Some((row, percent)) = std::env::var("JUKEBOX_SEARCH_PROGRESS").ok().and_then(|said| {
        let (row, percent) = said.split_once(',')?;
        Some((row.parse().ok()?, percent.parse().ok()?))
    }) {
        with(|state| state.shown_progress = Some((row, percent)));
    }
    // JUKEBOX_DOWNLOADS_OPEN=1 opens the queue's page, for a picture of it.
    if std::env::var_os("JUKEBOX_DOWNLOADS_OPEN").is_some() {
        window.global::<Search>().set_queue_open(true);
    }
    // Jobs left from last time are taken up as the app opens, as the phone's are when it is opened,
    // and what came meanwhile put in the lists it was asked for in.
    std::thread::spawn(|| {
        store::sync_lists();
        store::wake();
    });
    show(window);
}

/// [text] looked for among YouTube's videos in the Search tab, opened for it (a song shared that
/// the library has not got: the phone's search tab given `q` and `run`).
pub fn search_for(window: &AppWindow, text: &str) {
    let s = window.global::<Search>();
    s.set_queue_open(false);
    s.set_mode(Mode::Videos.index());
    s.set_query(text.into());
    with(|state| state.download_as = Some(Mode::Videos));
    window.set_tab(4);
    run_search(window, text, false, Mode::Videos);
}

fn stop_search() {
    SEARCH.fetch_add(1, Ordering::SeqCst);
    if let Some(stop) = SEARCH_STOPPED.lock().unwrap_or_else(|p| p.into_inner()).take() {
        stop.store(true, Ordering::SeqCst);
    }
}

/// The phone's search(): [text] looked for as [as_mode] says, from the kept searches where it was
/// asked lately; [from_results] where a playlist of the results is being opened.
fn run_search(window: &AppWindow, text: &str, from_results: bool, as_mode: Mode) {
    let text = text.trim().to_string();
    if !from_results {
        with(|state| state.opened_from = None);
    }
    if text.is_empty() || as_mode == Mode::Discover {
        show(window);
        return;
    }
    stop_search();
    with(|state| {
        state.message = None;
        state.searched = false;
        state.results.clear();
    });
    let key = format!("{}:{text}", if as_mode == Mode::Playlist { "playlist" } else { "videos" });
    let kept = with(|state| {
        state.cache.retain(|(_, at, _)| at.elapsed() < KEPT_FOR);
        state.cache.iter().find(|(known, _, _)| *known == key).map(|(_, _, videos)| videos.clone())
    });
    if let Some(videos) = kept {
        with(|state| {
            state.results = videos;
            state.searched = true;
        });
        show(window);
        return;
    }
    let number = SEARCH.load(Ordering::SeqCst);
    let stop = Arc::new(AtomicBool::new(false));
    *SEARCH_STOPPED.lock().unwrap_or_else(|p| p.into_inner()) = Some(stop.clone());
    window.global::<Search>().set_searching(true);
    show(window);
    std::thread::spawn(move || {
        let stopped = || stop.load(Ordering::SeqCst);
        let answer = look_up(as_mode == Mode::Playlist, &text, &stopped);
        let _ = slint::invoke_from_event_loop(move || {
            if SEARCH.load(Ordering::SeqCst) != number {
                return;
            }
            let Some(window) = the_window() else { return };
            window.global::<Search>().set_searching(false);
            store::touched();
            match answer {
                Ok(videos) => with(|state| {
                    if state.cache.len() >= KEPT {
                        state.cache.remove(0);
                    }
                    state.cache.push((key, Instant::now(), videos.clone()));
                    state.results = videos;
                    state.searched = true;
                }),
                Err(trouble) => {
                    eprintln!("search: {trouble}");
                    let fallback = words().failed.get("search").cloned().unwrap_or_default();
                    with(|state| state.message = Some(said_error(&trouble, &fallback)));
                }
            }
            show(&window);
        });
    });
}

/// A playlist's videos or a search's results, whichever is asked (lookUp → searchAsync or
/// playlistAsync on the phone, YouTubeEngine.search).
fn look_up(playlist: bool, text: &str, stopped: &dyn Fn() -> bool) -> Result<Vec<Video>, Trouble> {
    if playlist {
        let input = data::playlist_query(text)?;
        if input.starts_with("https://www.youtube.com/results?") {
            let answer = innertube::search(text, innertube::PLAYLISTS_ONLY, 20, stopped)?;
            return Ok(data::playlists(&answer));
        }
        let id = input.split_once("list=").map_or("", |(_, id)| id).to_string();
        let answer = innertube::playlist(&id, stopped)?;
        let name = answer.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).unwrap_or("YouTube playlist").to_string();
        let mut videos = data::results(&answer, SHOWN);
        for video in &mut videos {
            video.source_playlist = Some(data::SourcePlaylist { id: id.clone(), name: name.clone() });
        }
        return Ok(videos);
    }
    let input = data::input(text)?;
    if let Some(query) = input.strip_prefix("ytsearch20:") {
        let answer = innertube::search(query, innertube::VIDEOS_ONLY, 20, stopped)?;
        return Ok(data::results(&answer, 20));
    }
    // A video's own link: that video, as yt-dlp answers for one.
    let id = input.rsplit_once("v=").map_or("", |(_, id)| id).to_string();
    let player = innertube::player(&id)?;
    Ok(data::video(&player.info).into_iter().collect())
}

/// The jobs that are downloads, a song listened to aside, and the library's songs as the
/// results compare them.
fn owned_now(results: &[Video], jobs: &[Value]) -> HashMap<String, String> {
    let _ = jobs;
    // The same videos over the same library: the answer already worked out. The page is shown
    // again for each picture that comes, and working it out each time, every song's name taken
    // apart by its patterns, was the window's first seconds' stutter (sampled,
    // a quarter of the window's time in the first ten seconds).
    let key: (u64, Vec<(String, String, Option<f64>)>) = (
        crate::songs::generation(),
        results.iter().map(|video| (video.id.clone(), video.title.clone(), video.duration)).collect(),
    );
    if let Some(owned) = OWNED.with(|kept| kept.borrow().as_ref().filter(|(was, _)| *was == key).map(|(_, owned)| owned.clone())) {
        return owned;
    }
    let owned = owned_of(results);
    OWNED.with(|kept| *kept.borrow_mut() = Some((key, owned.clone())));
    owned
}

thread_local! {
    /// The videos last found in the library, and what they were found among (owned_now).
    static OWNED: RefCell<Option<((u64, Vec<(String, String, Option<f64>)>), HashMap<String, String>)>> = const { RefCell::new(None) };
}

fn owned_of(results: &[Video]) -> HashMap<String, String> {
    let (library, _) = crate::songs::library();
    let videos: Vec<view::OwnedVideo> = results
        .iter()
        .filter(|video| !video.is_playlist())
        .map(|video| view::OwnedVideo { id: &video.id, title: &video.title, duration: video.duration })
        .collect();
    let tracks: Vec<view::OwnedTrack> = library
        .iter()
        .map(|track| view::OwnedTrack {
            id: &track.id,
            title: &track.title,
            filename: Some(&track.filename),
            duration_sec: track.duration_sec,
            artist: track.artist.as_deref(),
        })
        .collect();
    view::owned_videos(&videos, &tracks)
}

fn subtitle_of(video: &Video) -> String {
    let w = words();
    let second = if video.is_playlist() { w.playlist.clone() } else { view::duration_label(video.duration) };
    [video.channel.as_str(), second.as_str()].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

fn action(sign: ActionSign, state: i32, percent: Option<i64>, label: String, enabled: bool) -> RowAction {
    RowAction {
        sign,
        state,
        percent: percent.map_or(SharedString::new(), |p| crate::words::format::percent(p as f64).into()),
        label: label.into(),
        enabled,
    }
}

/// Everything the tab shows, from the state and the queue as they are now.
fn show(window: &AppWindow) {
    let w = words();
    let s = window.global::<Search>();
    let now_mode = mode(window);
    let format = format(window);
    let all = store::jobs();
    let downloads: Vec<Value> = all.iter().filter(|job| !view::is_listen_job(job)).cloned().collect();
    let listen_jobs: Vec<Value> = all.iter().filter(|job| view::is_listen_job(job)).cloned().collect();
    let listening_to = crate::listen::listening().map(|waiting| waiting.job_id);
    let (results, searched, message, adding, opened_from, progress) =
        with(|state| (state.results.clone(), state.searched, state.message.clone(), state.adding.clone(), state.opened_from.is_some(), state.shown_progress));
    let owned = owned_now(&results, &downloads);
    let entries: Vec<VideoEntry> = results
        .iter()
        .take(SHOWN)
        .enumerate()
        .map(|(row, video)| {
            let picture = picture_of(video.thumbnail.as_deref());
            if video.is_playlist() {
                return VideoEntry {
                    title: video.title.as_str().into(),
                    subtitle: subtitle_of(video).into(),
                    picture,
                    playlist: true,
                    open_said: crate::words::put(&w.open_playlist_label, &[("title", &video.title)]).into(),
                    actions: ModelRc::default(),
                    chosen: false,
                };
            }
            let job = view::job_for_video(&downloads, &video.id);
            let have = job.is_none() && owned.contains_key(&video.id);
            let locked = have || job.is_some_and(|job| view::is_active(job) || job.get("status").and_then(Value::as_str) == Some("done"));
            let (state, percent) = match (adding.as_deref() == Some(video.id.as_str()), have, view::job_state(job)) {
                (true, _, _) => (1, None),
                (_, true, _) => (2, None),
                (_, _, view::Action::Busy(percent)) => (1, percent),
                (_, _, view::Action::Done) => (2, None),
                _ => (0, None),
            };
            let (state, percent) = match progress {
                Some((shown, at)) if shown == row => (1, Some(at)),
                _ => (state, percent),
            };
            let fetching = if adding.as_deref() == Some(video.id.as_str()) {
                Some(w.adding.clone())
            } else if have {
                Some(w.in_library.clone())
            } else if locked {
                job.map(super::status_label)
            } else {
                None
            };
            let label = crate::words::put(&w.download_label, &[("title", &video.title)]);
            let label = match fetching {
                Some(fetching) => format!("{label} · {fetching}"),
                None => label,
            };
            // Heard at once, kept only if kept (src/listen.rs); not for one in the library already.
            // A song listened to has a job of its own, which says nothing of whether it is in the
            // library: the newest, a Listen asked for again being the one getting ready.
            let mut actions = Vec::new();
            if !have {
                let heard = listen_jobs.iter().rev().find(|one| one.get("video").and_then(|v| v.get("id")).and_then(Value::as_str) == Some(video.id.as_str()));
                let heard_id = heard.and_then(|one| one.get("id")).and_then(Value::as_str);
                let readying = heard.is_some_and(|one| view::is_active(one) || listening_to.as_deref() == heard_id);
                let downloading = heard.filter(|one| one.get("status").and_then(Value::as_str) == Some("downloading"));
                let listening = readying.then(|| downloading.map_or_else(|| w.readying.clone(), |one| super::status_label(one)));
                let said = crate::words::put(&w.listen_label, &[("title", &video.title)]);
                let said = match listening {
                    Some(listening) => format!("{said} · {listening}"),
                    None => said,
                };
                let percent = downloading.and_then(|one| one.get("progress")).and_then(Value::as_f64).map(|p| p as i64);
                actions.push(action(ActionSign::Play, if readying { 1 } else { 0 }, percent, said, true));
            }
            actions.push(action(ActionSign::Download, state, percent, label, !locked && adding.is_none()));
            VideoEntry {
                title: video.title.as_str().into(),
                subtitle: subtitle_of(video).into(),
                picture,
                playlist: false,
                open_said: SharedString::new(),
                actions: ModelRc::new(VecModel::from(actions)),
                chosen: with(|state| state.chosen.contains(&row)),
            }
        })
        .collect();
    s.set_results(ModelRc::new(VecModel::from(entries)));
    let (choosing, count) = with(|state| (state.choosing, state.chosen.len()));
    s.set_choosing(choosing);
    s.set_any_chosen(count > 0);
    s.set_choose_said(crate::words::own(if choosing { "queueLetGo" } else { "chooseVideos" }).into());
    s.set_chosen_said(crate::words::put(&crate::words::own("downloadChosen"), &[("n", &crate::words::format::number(count as f64))]).into());
    let playlist = now_mode == Mode::Playlist;
    let by_kind = |kind: &super::ByKind| if playlist { kind.playlist.clone() } else { kind.videos.clone() };
    s.set_intro(by_kind(&w.intro).into());
    s.set_box_said(by_kind(&w.search_short).into());
    s.set_box_read(by_kind(&w.input_label).into());
    s.set_hint(if format == "mp3" { w.format_hint.mp3.as_str() } else { w.format_hint.original.as_str() }.into());
    s.set_empty(if searched { w.empty.none.clone() } else if playlist { w.empty.playlist.clone() } else { w.empty.videos.clone() }.into());
    s.set_results_said(if results.is_empty() { SharedString::new() } else { w.results.say(results.len().min(SHOWN) as i64).into() });
    s.set_message(message.unwrap_or_default().into());
    s.set_opened_from(opened_from);
    s.set_adding(adding.is_some());
    let batch = playlist && results.first().is_some_and(|first| !first.is_playlist());
    s.set_batch_said(if !batch {
        SharedString::new()
    } else if adding.as_deref() == Some("playlist") {
        w.adding_playlist.as_str().into()
    } else if format == "mp3" {
        w.download_listed.mp3.as_str().into()
    } else {
        w.download_listed.original.as_str().into()
    });
    s.set_batch_hint(w.listed_hint.as_str().into());
    show_queue(window, &all);
}

/// The way to the queue and the queue's page (QueueLink, DownloadsList).
fn show_queue(window: &AppWindow, all: &[Value]) {
    let w = words();
    let q = &w.queue;
    let s = window.global::<Search>();
    let shown: Vec<Value> = all.iter().filter(|job| job.get("hold").and_then(Value::as_bool) != Some(true)).map(super::said).collect();
    let paused = store::paused();
    let tally = view::tally_of(&shown);
    s.set_queue_said(q.short.say(tally, paused).into());
    s.set_queue_state(q.state.say(tally, paused).into());
    s.set_queue_note(if paused { q.paused_note.as_str() } else { "" }.into());
    s.set_paused(paused);
    s.set_any_waiting(tally.under_way + tally.waiting > 0);
    let history = view::history_of(&shown);
    s.set_any_finished(!history.is_empty());
    let mut entries = Vec::new();
    let queue = view::queue_of(&shown);
    for (at, job) in queue.iter().chain(history.iter()).enumerate() {
        let heading = if at == 0 && !queue.is_empty() && view::is_under_way(job) {
            q.sections.now.clone()
        } else if at < queue.len() && view::is_waiting(job) && (at == 0 || !view::is_waiting(&queue[at - 1])) {
            q.sections.next.clone()
        } else if at == queue.len() {
            q.sections.history.clone()
        } else {
            String::new()
        };
        let (title, artist) = view::names_of(job);
        let failed = job.get("status").and_then(Value::as_str) == Some("failed");
        // That it failed once and is to be tried again comes first: it is the news of the row.
        let detail = if failed {
            job.get("errorText").and_then(Value::as_str).map_or_else(|| super::status_label(job), str::to_string)
        } else if let Some(why) = view::retry_of(job) {
            match why {
                Some(why) => crate::words::put(&q.retrying_why, &[("why", &why)]),
                None => q.retrying.clone(),
            }
        } else if view::is_waiting(job) && job.get("automatic").and_then(Value::as_bool) == Some(true) {
            q.automatic.clone()
        } else {
            super::status_label(job)
        };
        let source = match view::source_of(job) {
            view::Source::Album(name) => crate::words::put(&q.source.get("album").cloned().unwrap_or_default(), &[("name", &name)]),
            view::Source::Playlist(name) => crate::words::put(&q.source.get("playlist").cloned().unwrap_or_default(), &[("name", &name)]),
            view::Source::Tape(name) => crate::words::put(&q.source.get("tape").cloned().unwrap_or_default(), &[("name", &name)]),
            view::Source::Discover => q.source.get("discover").cloned().unwrap_or_default(),
            view::Source::Listen => q.source.get("listen").cloned().unwrap_or_default(),
            view::Source::Search => q.source.get("search").cloned().unwrap_or_default(),
        };
        let subtitle = [artist.as_str(), source.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        let mut actions = Vec::new();
        if view::can_move(job) && at > first_waiting(&queue) {
            actions.push(action(ActionSign::Front, 0, None, q.do_next.clone(), true));
        }
        if view::can_retry(job) {
            actions.push(action(ActionSign::Retry, 0, None, crate::words::put(&q.retry_label, &[("title", &title)]), true));
        }
        if view::can_cancel(job) {
            actions.push(action(ActionSign::Cancel, 0, None, crate::words::put(&q.cancel_label, &[("title", &title)]), true));
        }
        let thumbnail = job.pointer("/video/thumbnail").and_then(Value::as_str);
        entries.push(JobEntry {
            heading: heading.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            detail: detail.into(),
            picture: picture_of(thumbnail),
            bad: failed,
            actions: ModelRc::new(VecModel::from(actions)),
        });
    }
    s.set_jobs(ModelRc::new(VecModel::from(entries)));
}

/// Where the jobs that wait begin in the queue's page.
fn first_waiting(queue: &[Value]) -> usize {
    queue.iter().position(view::is_waiting).unwrap_or(usize::MAX)
}

/// Which job a row of the queue's page is, in the order the page lists them.
fn job_at(row: usize) -> Option<Value> {
    let all: Vec<Value> = store::jobs().into_iter().filter(|job| job.get("hold").and_then(Value::as_bool) != Some(true)).collect();
    let queue = view::queue_of(&all);
    let history = view::history_of(&all);
    queue.into_iter().chain(history).nth(row)
}

fn job_action(window: &AppWindow, row: usize, action: usize) {
    let Some(job) = job_at(row) else { return };
    let id = job.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    // The actions in the order the row draws them: Retry where it can be retried, Cancel where
    // it can be cancelled.
    let mut kinds = Vec::new();
    let all: Vec<Value> = store::jobs().into_iter().filter(|job| job.get("hold").and_then(Value::as_bool) != Some(true)).collect();
    let queue = view::queue_of(&all);
    let first = first_waiting(&queue);
    if view::can_move(&job) && row > first {
        kinds.push("front");
    }
    if view::can_retry(&job) {
        kinds.push("retry");
    }
    if view::can_cancel(&job) {
        kinds.push("cancel");
    }
    match kinds.get(action) {
        Some(&"retry") => {
            if let Err(trouble) = store::retry(&id) {
                crate::notice::tell(window, &said_error(&trouble, &words().failed.get("queue").cloned().unwrap_or_default()), true);
            }
        }
        Some(&"cancel") => store::cancel(&id),
        // Do this next: before the first that waits.
        Some(&"front") => {
            let before = queue.get(first).and_then(|job| job.get("id")).and_then(Value::as_str).map(str::to_string);
            store::move_before(&id, before.as_deref());
        }
        _ => {}
    }
}

/// A video's download asked for (add).
fn add(window: &AppWindow, row: usize) {
    if with(|state| state.adding.is_some()) {
        return;
    }
    let Some(video) = with(|state| state.results.get(row).cloned()) else { return };
    if video.is_playlist() {
        return;
    }
    let format = format(window);
    with(|state| {
        state.adding = Some(video.id.clone());
        state.message = None;
    });
    show(window);
    let sent = serde_json::to_value(&video).unwrap_or_default();
    let outcome = store::enqueue(sent, format);
    with(|state| {
        state.adding = None;
        if let Err(trouble) = &outcome {
            let fallback = words().failed.get("queue").cloned().unwrap_or_default();
            state.message = Some(said_error(trouble, &fallback));
        }
    });
    show(window);
}

/// The video on [row] listened to without keeping it (listen): fetched first, played the moment
/// it is in, a preview meanwhile (src/listen.rs).
fn listen(window: &AppWindow, row: usize) {
    let Some(video) = with(|state| state.results.get(row).cloned()) else { return };
    if video.is_playlist() {
        return;
    }
    with(|state| state.message = None);
    let sent = serde_json::to_value(&video).unwrap_or_default();
    if let Err(trouble) = crate::listen::listen_to(sent, None) {
        let fallback = words().failed.get("queue").cloned().unwrap_or_default();
        with(|state| state.message = Some(said_error(&trouble, &fallback)));
        window.global::<Search>().set_message_bad(true);
    }
    show(window);
}

/// All of a playlist's videos at once, those the library has already left out (addPlaylist).
fn add_playlist(window: &AppWindow) {
    if with(|state| state.adding.is_some()) {
        return;
    }
    let selected: Vec<Video> = with(|state| state.results.iter().take(SHOWN).filter(|v| !v.is_playlist()).cloned().collect());
    if selected.is_empty() {
        return;
    }
    let w = words();
    let format = format(window);
    with(|state| {
        state.adding = Some("playlist".into());
        state.message = None;
    });
    show(window);
    let name = selected[0].source_playlist.as_ref().map_or_else(|| w.unnamed_playlist.clone(), |list| list.name.clone());
    let here = owned_now(&selected, &[]);
    let wanted: Vec<Value> = selected.iter().filter(|video| !here.contains_key(&video.id)).filter_map(|video| serde_json::to_value(video).ok()).collect();
    let created = crate::words::put(&w.list_created, &[("name", &name)]);
    let done = if here.is_empty() { created } else { format!("{created} {}", w.already_have.say(here.len() as i64)) };
    // Written down before anything is fetched, so that what comes after the app was closed still
    // finds its list (registerYouTubePlaylist).
    if let Ok(shared) = crate::db::open(&crate::places::database())
        && let Err(error) = super::playlists::register(&shared, &selected, &here, crate::library::now_ms())
    {
        eprintln!("downloads: the playlist could not be made a list: {error}");
    }
    crate::lists::changed_elsewhere();
    let outcome = if wanted.is_empty() { Ok(Vec::new()) } else { store::enqueue_batch(wanted, format) };
    with(|state| {
        state.adding = None;
        state.message = Some(match &outcome {
            Ok(_) => done,
            Err(trouble) => said_error(trouble, &w.failed.get("queuePlaylist").cloned().unwrap_or_default()),
        });
    });
    window.global::<Search>().set_message_bad(outcome.is_err());
    show(window);
}

// ---- the pictures of what was found ----

/// Pictures asked for and not yet in, one fetched at a time, the newest asked first.
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FETCHING: AtomicBool = AtomicBool::new(false);
static NO_PICTURES: AtomicBool = AtomicBool::new(false);

/// The size a picture is kept at: twice the row's cover, enough for the window's scale.
const PICTURE: u32 = 92;

/// The picture at [address], where it has come; asked for where it has not (the row is drawn
/// again when it comes).
fn picture_of(address: Option<&str>) -> Image {
    let Some(address) = address.filter(|a| a.starts_with("https://") && !NO_PICTURES.load(Ordering::SeqCst)) else { return Image::default() };
    if let Some(found) = PICTURES.with(|pictures| pictures.borrow().get(address).cloned()) {
        return found;
    }
    let mut wanted = WANTED.lock().unwrap_or_else(|p| p.into_inner());
    if !wanted.iter().any(|known| known == address) {
        wanted.push(address.to_string());
    }
    drop(wanted);
    if !FETCHING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(fetch_pictures);
    }
    Image::default()
}

/// One picture asked of YouTube's picture server at a time, a tenth of a second apart, as the
/// phone's list asks for the ones it shows: twenty a search, from the disk after the first time.
static PICTURE_TURNS: crate::web::Pacer = crate::web::Pacer::new(std::time::Duration::from_millis(100));

fn fetch_pictures() {
    loop {
        let next = WANTED.lock().unwrap_or_else(|p| p.into_inner()).pop();
        let Some(address) = next else { break };
        let Some(pixels) = small_picture(&address) else {
            continue;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let (width, height, bytes) = pixels;
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes, width, height);
            PICTURES.with(|pictures| pictures.borrow_mut().insert(address, Image::from_rgba8(buffer)));
            if let Some(window) = the_window() {
                refresh_pictures(&window);
            }
        });
    }
    FETCHING.store(false, Ordering::SeqCst);
}

/// The picture fetched (YouTube's thumbnails only: `covers::artwork::allowed`), cropped square
/// as a row's cover is and made small; kept on the disk among what can be thrown away, so that a
/// picture seen once is not fetched again.
fn small_picture(address: &str) -> Option<(u32, u32, Vec<u8>)> {
    let folder = crate::places::library_cache().parent()?.join("thumbs");
    let kept = crate::covers::artwork::file_for(&folder, address);
    let bytes = match std::fs::read(&kept) {
        Ok(bytes) => bytes,
        Err(_) => {
            PICTURE_TURNS.turn(&|| false).ok()?;
            let bytes = crate::web::get_bytes_from(address, 2 * 1024 * 1024, &crate::covers::artwork::allowed).ok()?;
            let _ = std::fs::create_dir_all(&folder);
            let _ = std::fs::write(&kept, &bytes);
            bytes
        }
    };
    let picture = image::load_from_memory(&bytes).ok()?;
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side);
    let small = square.resize_exact(PICTURE, PICTURE, image::imageops::FilterType::Triangle).to_rgba8();
    Some((small.width(), small.height(), small.into_raw()))
}

/// The pictures that have come shown, without asking for the rest again: those that come close
/// together shown at once, the page made again once rather than for each.
fn refresh_pictures(window: &AppWindow) {
    if PICTURES_DUE.with(|due| due.replace(true)) {
        return;
    }
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(120), move || {
        PICTURES_DUE.with(|due| due.set(false));
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
}

thread_local! {
    /// Whether the pictures that came are waiting to be shown together (refresh_pictures).
    static PICTURES_DUE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

