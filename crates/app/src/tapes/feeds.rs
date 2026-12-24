//! The podcasts followed, the window's side (the phone's PodcastsPane.tsx and podcast.tsx;
//! jukebox_logic's podcasts): the page of them over the Tapes view, opened from the Add tapes
//! button beside the bar of what is playing, the shows followed or a search of Apple's directory
//! (a feed's address opens it at once); one show's page, its feed read as it opens (what was last
//! read of a followed one shown meanwhile), Follow and Stop following, how it fetches by itself,
//! its episodes by when they came out, each fetched as a tape into its folder or, once here,
//! played with the rest in the order they came out. Feeds are read on threads of their own and
//! what they bring shown on the window's. Also the episodes heard long enough ago taken away
//! (cleanup.ts), where that is set, after each look at the feeds.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{LazyLock, Mutex};

use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use jukebox_logic::podcasts::episodes::{Episode, Show, episode_id, is_feed_address, newest_first};
use jukebox_logic::podcasts::feed::{self, FoundShow};
use jukebox_logic::podcasts::played::{DELETE_DAYS_SETTING, delete_days_from, played_long_ago};
use jukebox_logic::podcasts::refresh::{self, How};
use jukebox_logic::podcasts::store::{self, KEEP_RANGE, Subscription};
use jukebox_logic::podcasts::when::{When, episodes_when, years_of};
use jukebox_logic::youtube::view;

use crate::library::{Track, is_tape, now_ms};
use crate::songs::Rows;
use crate::{ActionSign, AppWindow, FoundShow as FoundRow, Podcasts, PodcastsWords, RowAction, ShowLine, Song, db, playing};

/// One show's page as it stands.
struct ShowPage {
    feed: String,
    show: Option<Show>,
    episodes: Vec<Episode>,
    loading: bool,
    failed: bool,
    when: When,
    oldest: bool,
    /// The episodes shown, in their order: what a line's place is a place of (after its head and
    /// its label).
    shown: Vec<Episode>,
    following: bool,
}

#[derive(Default)]
struct State {
    window: Option<slint::Weak<AppWindow>>,
    rows: Option<Rc<Rows>>,
    /// What the directory found for the words last searched for; none while the shows followed
    /// are listed.
    found: Option<Vec<FoundShow>>,
    /// The feeds of the rows on the page, in their order.
    listed: Vec<String>,
    asked: u64,
    show: Option<ShowPage>,
    read: u64,
    /// Pictures shown, by their address: made small once.
    pictures: HashMap<String, Image>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Pictures fetched, by their address, kept as files (`album-artwork`, as the downloads keep a
/// show's): fetched on a thread of their own, once.
static PICTURES: LazyLock<Mutex<HashMap<String, Option<PathBuf>>>> = LazyLock::new(Default::default);

fn database() -> Option<rusqlite::Connection> {
    db::open(&crate::settings::database()).ok()
}

fn the_window() -> Option<AppWindow> {
    STATE.with(|state| state.borrow().window.as_ref().and_then(|w| w.upgrade()))
}

/// On the window's thread, from anywhere; in a test's window, which has no event loop, at once.
fn later(work: impl FnOnce() + Send + 'static) {
    if cfg!(test) {
        work();
    } else {
        let _ = slint::invoke_from_event_loop(work);
    }
}

/// On a thread of its own; in a test's window, at once, on its own thread.
fn apart(name: &str, work: impl FnOnce() + Send + 'static) {
    if cfg!(test) {
        work();
    } else {
        let _ = std::thread::Builder::new().name(name.into()).spawn(work);
    }
}

/// A test's recorded feeds, by their address: read in place of the network (none in a test).
#[cfg(test)]
pub static RECORDED: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(Default::default);

/// The feed at [feed_url], read (a test's from what it recorded).
fn read_feed(feed_url: &str) -> Result<(Show, Vec<Episode>), feed::Trouble> {
    #[cfg(test)]
    {
        let bytes = RECORDED.lock().unwrap_or_else(|p| p.into_inner()).get(feed_url).cloned();
        return match bytes {
            Some(bytes) => Ok(feed::show_of(feed::parse(&bytes)?, feed_url)),
            None => Err(feed::Trouble::NotAFeed),
        };
    }
    #[cfg(not(test))]
    feed::fetch_show(feed_url)
}

/// The picture at [address], [side] points across at the window's scale (a show's on its case on
/// the bookcase as well), where it has been fetched; asked for otherwise, and the pages shown
/// again once it is here.
pub fn picture_at(address: &str, side: f32) -> Image {
    picture(Some(address), side)
}

fn picture(address: Option<&str>, side: f32) -> Image {
    let Some(address) = address.filter(|a| !a.is_empty()) else { return Image::default() };
    if let Some(made) = STATE.with(|state| state.borrow().pictures.get(address).cloned()) {
        return made;
    }
    let held = PICTURES.lock().unwrap_or_else(|p| p.into_inner()).get(address).cloned();
    match held {
        Some(Some(path)) => {
            let scale = the_window().map_or(1., |w| w.window().scale_factor());
            let pixels = crate::wall::cover_pixels(side, scale);
            let made = crate::covers::picture(&path, Some(pixels)).unwrap_or_default();
            STATE.with(|state| state.borrow_mut().pictures.insert(address.to_string(), made.clone()));
            made
        }
        Some(None) => Image::default(),
        // A test's window asks nobody for a picture.
        None if cfg!(test) => Image::default(),
        None => {
            PICTURES.lock().unwrap_or_else(|p| p.into_inner()).insert(address.to_string(), None);
            let address = address.to_string();
            let _ = std::thread::Builder::new().name("jukebox-podcast-pictures".into()).spawn(move || {
                let kept = crate::covers::artwork::keep_into(
                    &crate::places::artwork(),
                    &address,
                    &|url| crate::web::secure(url).is_some(),
                    &|at| crate::web::get_secure(at, 10 << 20, "image/*"),
                )
                .ok();
                if kept.is_some() {
                    PICTURES.lock().unwrap_or_else(|p| p.into_inner()).insert(address, kept);
                    later(|| {
                        show_all();
                        crate::sections::places_moved_now();
                    });
                }
            });
            Image::default()
        }
    }
}

/// The page and the show's page drawn again.
fn show_all() {
    if let Some(window) = the_window() {
        show_list(&window);
        show_page(&window);
    }
}

fn words(window: &AppWindow) {
    let said = super::said();
    let p = &said.podcasts;
    window.global::<Podcasts>().set_words(PodcastsWords {
        title: p.add.as_str().into(),
        intro: crate::words::own("podcastsIntro").into(),
        placeholder: crate::words::own("podcastsPlaceholder").into(),
        search: window.global::<crate::Words>().get_say().search,
        show_title: p.show_title.as_str().into(),
        follow: p.follow.as_str().into(),
        unfollow: p.unfollow.as_str().into(),
        without_following: p.without_following.as_str().into(),
        auto_download: p.auto_download.as_str().into(),
        fetch_next: p.fetch_next.as_str().into(),
    });
}

/// The rows of the page: the shows followed, or those found.
fn show_list(window: &AppWindow) {
    let said = super::said();
    let p = &said.podcasts;
    let page = window.global::<Podcasts>();
    let (rows, heading, empty): (Vec<(String, String, String, Option<String>)>, String, String) = STATE.with(|state| {
        let state = state.borrow();
        match &state.found {
            Some(found) => (
                found.iter().map(|f| (f.feed_url.clone(), f.title.clone(), f.author.clone().unwrap_or_default(), f.image.clone())).collect(),
                if found.is_empty() { String::new() } else { p.podcasts_heading.clone() },
                if found.is_empty() { p.nothing_found.clone() } else { String::new() },
            ),
            None => {
                let followed = database().map(|db| store::subscriptions(&db)).unwrap_or_default();
                (
                    followed.iter().map(|s| (s.feed_url.clone(), s.show.title.clone(), s.show.author.clone().unwrap_or_default(), s.show.image.clone())).collect(),
                    p.yours.clone(),
                    p.none_yet.clone(),
                )
            }
        }
    });
    let shown: Vec<FoundRow> = rows
        .iter()
        .map(|(_, title, line, image)| FoundRow { title: title.as_str().into(), line: line.as_str().into(), cover: picture(image.as_deref(), 56.) })
        .collect();
    STATE.with(|state| state.borrow_mut().listed = rows.into_iter().map(|(feed, ..)| feed).collect());
    page.set_heading(heading.into());
    page.set_empty(empty.into());
    page.set_shows(ModelRc::new(VecModel::from(shown)));
}

/// Words searched for in Apple's directory; a feed's own address opened at once; nothing, the
/// shows followed again.
fn search(window: &AppWindow, words: &str) {
    let words = words.trim().to_string();
    let page = window.global::<Podcasts>();
    page.set_note(SharedString::new());
    let turn = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.asked += 1;
        state.asked
    });
    if words.is_empty() {
        STATE.with(|state| state.borrow_mut().found = None);
        page.set_searching(false);
        show_list(window);
        return;
    }
    if is_feed_address(&words) {
        page.set_searching(false);
        open_show(window, &words);
        return;
    }
    page.set_searching(true);
    let _ = std::thread::Builder::new().name("jukebox-podcast-search".into()).spawn(move || {
        let found = feed::search_shows(&words);
        later(move || {
            if STATE.with(|state| state.borrow().asked) != turn {
                return;
            }
            let Some(window) = the_window() else { return };
            let page = window.global::<Podcasts>();
            page.set_searching(false);
            match found {
                Ok(found) => STATE.with(|state| state.borrow_mut().found = Some(found)),
                Err(_) => {
                    page.set_note(super::said().podcasts.search_failed.as_str().into());
                    page.set_note_bad(true);
                    STATE.with(|state| state.borrow_mut().found = Some(Vec::new()));
                }
            }
            show_list(&window);
        });
    });
}

/// [feed]'s page opened (podcast.tsx): what was last read of it shown at once where it is
/// followed, and its feed read.
pub fn open_show(window: &AppWindow, feed_url: &str) {
    let feed_url = feed_url.trim().to_string();
    let db = database();
    let followed = db.as_ref().and_then(|db| store::subscription(db, &feed_url));
    let saved = db.as_ref().map(|db| store::saved_episodes(db, &feed_url)).unwrap_or_default();
    let turn = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.read += 1;
        state.show = Some(ShowPage {
            feed: feed_url.clone(),
            show: followed.map(|f| f.show),
            episodes: saved,
            loading: true,
            failed: false,
            when: When::All,
            oldest: false,
            shown: Vec::new(),
            following: false,
        });
        state.read
    });
    window.global::<Podcasts>().set_show_open(true);
    show_page(window);
    apart("jukebox-podcast-feed", move || {
        let read = read_feed(&feed_url);
        later(move || {
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                if state.read != turn {
                    return;
                }
                let Some(page) = state.show.as_mut() else { return };
                page.loading = false;
                match read {
                    Ok((show, episodes)) => {
                        page.show = Some(show);
                        page.episodes = newest_first(&episodes);
                    }
                    Err(_) => page.failed = true,
                }
            });
            if let Some(window) = the_window() {
                show_page(&window);
            }
        });
    });
}

/// The tapes of the library in [show]'s folder: its episodes here, in the order they came out.
fn here_of(folder: &str) -> Vec<Track> {
    let (library, root) = crate::songs::library();
    let key = crate::tapes::shows::tape_folder_of(&root, folder);
    let key = crate::folders::folder_key(&key).to_lowercase();
    let mine: Vec<Track> = library
        .into_iter()
        .filter(|track| is_tape(&track.folder, &root) && crate::folders::folder_key(&track.folder).to_lowercase() == key)
        .collect();
    crate::tapes::in_series_order(mine)
}

/// The show's folder: the one it was followed under, else its name now.
fn folder_of(feed: &str, show: Option<&Show>) -> String {
    database()
        .and_then(|db| store::subscription(&db, feed))
        .map(|followed| followed.folder)
        .or_else(|| show.map(|show| show.title.clone()))
        .unwrap_or_default()
}

/// The words of a time to choose (when.ts's chips): all, the past week, month, three months,
/// then each year there are episodes of.
fn times_of(episodes: &[Episode]) -> Vec<When> {
    [When::All, When::Week, When::Month, When::Quarter].into_iter().chain(years_of(episodes).into_iter().map(When::Year)).collect()
}

/// The show's page drawn as it stands.
fn show_page(window: &AppWindow) {
    let page = window.global::<Podcasts>();
    let said = super::said();
    let p = &said.podcasts;
    let Some((feed, show, episodes, loading, failed, when, oldest, following)) = STATE.with(|state| {
        state.borrow().show.as_ref().map(|s| (s.feed.clone(), s.show.clone(), s.episodes.clone(), s.loading, s.failed, s.when, s.oldest, s.following))
    }) else {
        page.set_show_open(false);
        return;
    };
    let followed: Option<Subscription> = database().and_then(|db| store::subscription(&db, &feed));
    let folder = folder_of(&feed, show.as_ref());
    let here = here_of(&folder);
    let by_id: HashMap<&str, &Track> = here.iter().map(|track| (track.id.as_str(), track)).collect();
    let jobs = crate::youtube::store::jobs();
    let places = crate::tapes::places::with(|kept| kept.all().clone());
    let rows = STATE.with(|state| state.borrow().rows.clone());
    let playing_id = playing::playing_id();

    let show_cover = picture(show.as_ref().and_then(|s| s.image.as_deref()), 96.);
    page.set_show_title(show.as_ref().map_or_else(|| feed.clone(), |s| s.title.clone()).into());
    let stats = (!episodes.is_empty()).then(|| said.episodes_here(episodes.len(), here.len()));
    let line: Vec<String> = [show.as_ref().and_then(|s| s.author.clone()), stats].into_iter().flatten().filter(|l| !l.is_empty()).collect();
    page.set_show_line(line.join(" · ").into());
    page.set_show_about(show.as_ref().and_then(|s| s.summary.clone()).unwrap_or_default().into());
    page.set_show_cover(show_cover.clone());
    page.set_followed(followed.is_some());
    page.set_following_busy(following);
    page.set_least(KEEP_RANGE.0 as i32);
    page.set_most(KEEP_RANGE.1 as i32);
    if let Some(followed) = &followed {
        page.set_auto_download(followed.auto_download);
        page.set_keep(followed.keep as i32);
        page.set_keep_note(p.auto_download_note(followed.keep).into());
        page.set_fetch_next(followed.fetch_next);
        page.set_next_count(followed.next_count as i32);
        page.set_next_note(p.fetch_next_note(followed.next_count).into());
    }

    let shown = episodes_when(&episodes, when, oldest, now_ms());
    let times = times_of(&episodes);
    page.set_times(ModelRc::new(VecModel::from(
        times
            .iter()
            .map(|time| -> SharedString {
                match time {
                    When::All => p.when.get("all").cloned().unwrap_or_default().into(),
                    When::Week => p.when.get("week").cloned().unwrap_or_default().into(),
                    When::Month => p.when.get("month").cloned().unwrap_or_default().into(),
                    When::Quarter => p.when.get("quarter").cloned().unwrap_or_default().into(),
                    When::Year(year) => year.to_string().into(),
                }
            })
            .collect::<Vec<_>>(),
    )));
    page.set_time(times.iter().position(|t| *t == when).unwrap_or(0) as i32);
    page.set_order_said(format!("⇅ {}", if oldest { &p.oldest } else { &p.newest }).into());
    page.set_episodes_label(p.episodes(shown.len()).into());

    let mut lines = vec![ShowLine { kind: 0, ..Default::default() }];
    if !episodes.is_empty() {
        lines.push(ShowLine { kind: 1, ..Default::default() });
    }
    for episode in &shown {
        let job = view::job_for_video(&jobs, &episode_id(&feed, &episode.guid));
        let date = episode.published_at.map(crate::words::format::date_at).unwrap_or_default();
        let subtitle = p.line(&date, &view::duration_label(episode.duration_sec));
        let track = job
            .filter(|job| job["status"].as_str() == Some("done"))
            .and_then(|job| job["trackId"].as_str())
            .and_then(|id| by_id.get(id).copied());
        match track {
            Some(track) => {
                let place = places.get(&track.id);
                let state = match crate::tapes::row_said(&track.id, track.duration_sec) {
                    Some((said, _)) => said,
                    None => view::duration_label(Some(track.duration_sec)),
                };
                let progress = crate::tapes::places::progress_of(place).unwrap_or(0.) as f32;
                lines.push(ShowLine {
                    kind: 2,
                    song: Song {
                        title: episode.title.as_str().into(),
                        artist: subtitle.into(),
                        length: state.into(),
                        cover: rows.as_ref().map(|rows| rows.covers().of(track)).unwrap_or_default(),
                        progress,
                        ..Default::default()
                    },
                    playing: playing_id.as_deref() == Some(track.id.as_str()),
                    ..Default::default()
                });
            }
            None => {
                // Fetched and deleted since, or never: it can be fetched (again); under way, how
                // far it has got.
                let (state, percent) = match view::job_state(job) {
                    view::Action::Busy(percent) => (1, percent),
                    view::Action::Done if job.is_some_and(|job| job["finishedAt"].as_i64().unwrap_or(0) > now_ms() - 30_000) => (2, None),
                    _ => (0, None),
                };
                let action = RowAction {
                    sign: ActionSign::Download,
                    state,
                    percent: percent.map(|p| format!("{p}%")).unwrap_or_default().into(),
                    label: p.download_named(&episode.title).into(),
                    enabled: state == 0,
                };
                lines.push(ShowLine {
                    kind: 2,
                    song: Song {
                        title: episode.title.as_str().into(),
                        artist: subtitle.into(),
                        cover: picture(episode.image.as_deref().or(show.as_ref().and_then(|s| s.image.as_deref())), 46.),
                        ..Default::default()
                    },
                    actions: ModelRc::new(VecModel::from(vec![action])),
                    ..Default::default()
                });
            }
        }
    }
    let why = if episodes.is_empty() {
        if failed {
            p.feed_failed.clone()
        } else if loading {
            String::new()
        } else {
            p.no_episodes.clone()
        }
    } else if shown.is_empty() {
        p.none_then.clone()
    } else {
        String::new()
    };
    if !why.is_empty() {
        lines.push(ShowLine { kind: 3, text: why.into(), ..Default::default() });
    }
    page.set_lines(ModelRc::new(VecModel::from(lines)));
    STATE.with(|state| {
        if let Some(page) = state.borrow_mut().show.as_mut() {
            page.shown = shown;
        }
    });
}

/// The episode on line [at] of the show's page, after its head and its label.
fn episode_at(at: usize) -> Option<(String, Option<Show>, Episode)> {
    STATE.with(|state| {
        let state = state.borrow();
        let page = state.show.as_ref()?;
        let first = if page.episodes.is_empty() { 1 } else { 2 };
        let episode = page.shown.get(at.checked_sub(first)?)?.clone();
        Some((page.feed.clone(), page.show.clone(), episode))
    })
}

/// An episode pressed: played where it is here, with the show's other episodes here after it in
/// the order they came out; the one playing played on where it was paused.
fn press(window: &AppWindow, at: usize) {
    let Some((feed, show, episode)) = episode_at(at) else { return };
    let jobs = crate::youtube::store::jobs();
    let Some(track) = view::job_for_video(&jobs, &episode_id(&feed, &episode.guid)).and_then(|job| job["trackId"].as_str()).map(str::to_string) else {
        return;
    };
    let here = here_of(&folder_of(&feed, show.as_ref()));
    let Some(index) = here.iter().position(|t| t.id == track) else { return };
    if playing::playing_id().as_deref() == Some(track.as_str()) {
        if !playing::is_playing() {
            playing::set_playing(window, true);
        }
        return;
    }
    playing::play_list(window, here, index);
}

/// An episode fetched, by hand: into the show's folder, followed or not (fetchOne).
fn fetch(at: usize) {
    let Some((feed, show, episode)) = episode_at(at) else { return };
    let show = show.unwrap_or_else(|| Show { title: feed.clone(), ..Show::default() });
    apart("jukebox-podcast-fetch", move || {
        if let Some(db) = database()
            && let Err(trouble) = refresh::fetch_episodes(&db, &feed, &show, &[episode], How::default())
        {
            eprintln!("podcasts: an episode of {feed} could not be put in the queue: {trouble}");
        }
        later(show_all);
    });
}

/// Follow, or Stop following (toggleFollow).
fn follow() {
    let Some((feed, show, episodes)) =
        STATE.with(|state| state.borrow().show.as_ref().and_then(|s| Some((s.feed.clone(), s.show.clone()?, s.episodes.clone()))))
    else {
        return;
    };
    STATE.with(|state| {
        if let Some(page) = state.borrow_mut().show.as_mut() {
            page.following = true;
        }
    });
    if let Some(window) = the_window() {
        show_page(&window);
    }
    apart("jukebox-podcast-follow", move || {
        if let Some(db) = database() {
            let done = if store::subscription(&db, &feed).is_some() {
                refresh::unfollow(&db, &feed)
            } else {
                refresh::follow(&db, &feed, &show, &episodes, now_ms())
            };
            if let Err(error) = done {
                eprintln!("podcasts: {feed} could not be followed or let go: {error}");
            }
        }
        later(|| {
            STATE.with(|state| {
                if let Some(page) = state.borrow_mut().show.as_mut() {
                    page.following = false;
                }
            });
            shown_elsewhere();
        });
    });
}

/// A setting of the show's changed: acted on a moment after the last press rather than at the
/// next reading six hours on (catchUp), the newest fetched up to the number now kept, or the
/// ones after the episode last listened to.
fn catch_up(newest: bool) {
    let Some(feed) = STATE.with(|state| state.borrow().show.as_ref().map(|s| s.feed.clone())) else { return };
    CATCH_UP.with(|timer| {
        timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(1200), move || {
            let Some(followed) = database().and_then(|db| store::subscription(&db, &feed)) else { return };
            if newest {
                if !followed.auto_download {
                    return;
                }
                let feed = feed.clone();
                let _ = std::thread::spawn(move || {
                    if let Some(db) = database() {
                        let _ = refresh::refresh_show(&db, &feed, now_ms());
                    }
                    later(show_all);
                });
                return;
            }
            if !followed.fetch_next {
                return;
            }
            // The one playing, if it is of this show; else the one listened to last.
            let here = here_of(&followed.folder);
            let places = crate::tapes::places::with(|kept| kept.all().clone());
            let playing_id = playing::playing_id();
            let last = here
                .iter()
                .find(|t| playing_id.as_deref() == Some(t.id.as_str()))
                .or_else(|| here.iter().max_by_key(|t| places.get(&t.id).map_or(0, |p| p.at)));
            if let Some(last) = last.map(|t| t.id.clone()) {
                let _ = std::thread::spawn(move || {
                    refresh::fetch_next_after(&last);
                    later(show_all);
                });
            }
        });
    });
}

thread_local! {
    static CATCH_UP: slint::Timer = slint::Timer::default();
    static CLEAN_UP: slint::Timer = slint::Timer::default();
}

/// The shows followed have changed (here, from the feeds' own thread, or from the phone): the
/// pages, the Tapes view and its bookcase shown again.
fn shown_elsewhere() {
    show_all();
    crate::sections::places_moved_now();
}

/// Episodes of the followed shows heard to the end more than the days set ago, taken away
/// (cleanUpPlayed): only files the app fetched itself, to the system's trash; not the one
/// playing, nor one in the queue, nor one with marks in it. Answers how many went.
pub fn clean_up() -> usize {
    let Some(days) = delete_days_from(crate::settings::read(DELETE_DAYS_SETTING).as_deref()) else { return 0 };
    let Some(db) = database() else { return 0 };
    let shows = store::subscriptions(&db);
    if shows.is_empty() {
        return 0;
    }
    let (library, root) = crate::songs::library();
    let folders: HashSet<String> = shows
        .iter()
        .map(|show| crate::folders::folder_key(&crate::tapes::shows::tape_folder_of(&root, &show.folder)).to_lowercase())
        .collect();
    let places = crate::tapes::places::with(|kept| kept.all().clone());
    let tapes: Vec<(String, String)> =
        library.iter().filter(|t| is_tape(&t.folder, &root)).map(|t| (t.id.clone(), t.folder.clone())).collect();
    let mut kept: HashSet<String> = playing::queued_songs().into_iter().map(|t| t.id).collect();
    kept.extend(playing::playing_id());
    let marked: HashSet<String> = db
        .prepare("SELECT DISTINCT track_id FROM tape_marks")
        .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default();
    // Only what the app fetched itself: a file put there by hand is left.
    let own: HashSet<String> = crate::youtube::store::jobs().iter().filter_map(|job| job["trackId"].as_str().map(str::to_string)).collect();
    let paths: HashMap<&str, &Track> = library.iter().map(|t| (t.id.as_str(), t)).collect();
    let leaving: Vec<crate::upkeep::remove::Leaving> = played_long_ago(&tapes, &places, &folders, days, now_ms())
        .into_iter()
        .filter(|(id, _)| !kept.contains(id) && !marked.contains(id) && own.contains(id))
        .filter_map(|(id, _)| paths.get(id.as_str()).map(|t| crate::upkeep::remove::Leaving { id: id.clone(), path: t.path.clone() }))
        .collect();
    if leaving.is_empty() {
        return 0;
    }
    let (gone, _) = crate::upkeep::remove::throw_away(&leaving, crate::upkeep::remove::to_trash);
    if !gone.is_empty() {
        let _ = crate::upkeep::remove::forget_tracks(&db, &gone);
        crate::songs::read_again(|_| {});
    }
    gone.len()
}

/// The cleaning of heard episodes asked for a moment from now, once (the days changed).
pub fn clean_up_soon() {
    CLEAN_UP.with(|timer| {
        timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_secs(2), || {
            clean_up();
        });
    });
}

/// The page, the show's page and what they do, connected; the feeds looked at now and then.
pub fn attach(window: &AppWindow, rows: Rc<Rows>) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.window = Some(window.as_weak());
        state.rows = Some(rows.clone());
    });
    words(window);
    show_list(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            words(&window);
            show_list(&window);
            show_page(&window);
        }
    });
    let page = window.global::<Podcasts>();
    let weak = window.as_weak();
    page.on_search(move |words| {
        if let Some(window) = weak.upgrade() {
            search(&window, &words);
        }
    });
    let weak = window.as_weak();
    page.on_open(move |at| {
        let feed = STATE.with(|state| state.borrow().listed.get(at as usize).cloned());
        if let (Some(window), Some(feed)) = (weak.upgrade(), feed) {
            open_show(&window, &feed);
        }
    });
    let weak = window.as_weak();
    page.on_close_show(move || {
        STATE.with(|state| state.borrow_mut().show = None);
        if let Some(window) = weak.upgrade() {
            window.global::<Podcasts>().set_show_open(false);
            show_list(&window);
        }
    });
    page.on_follow(follow);
    let set = |change: fn(&rusqlite::Connection, &str, i64), newest: bool| {
        move |value: i32| {
            let Some(feed) = STATE.with(|state| state.borrow().show.as_ref().map(|s| s.feed.clone())) else { return };
            if let Some(db) = database() {
                change(&db, &feed, value as i64);
            }
            if let Some(window) = the_window() {
                show_page(&window);
            }
            catch_up(newest);
        }
    };
    page.on_set_keep(set(|db, feed, keep| drop(store::set_keep(db, feed, keep)), true));
    page.on_set_next_count(set(|db, feed, count| drop(store::set_next_count(db, feed, count)), false));
    let toggle = |change: fn(&rusqlite::Connection, &str, bool), newest: bool| {
        move |on: bool| {
            let Some(feed) = STATE.with(|state| state.borrow().show.as_ref().map(|s| s.feed.clone())) else { return };
            if let Some(db) = database() {
                change(&db, &feed, on);
                // With neither on, what was waiting to be fetched is not fetched later after all.
                if let Some(followed) = store::subscription(&db, &feed)
                    && !followed.auto_download
                    && !followed.fetch_next
                {
                    refresh::drop_waiting(&followed.folder);
                }
            }
            if let Some(window) = the_window() {
                show_page(&window);
            }
            if on {
                catch_up(newest);
            }
        }
    };
    page.on_set_auto_download(toggle(|db, feed, on| drop(store::set_auto_download(db, feed, on)), true));
    page.on_set_fetch_next(toggle(|db, feed, on| drop(store::set_fetch_next(db, feed, on)), false));
    let weak = window.as_weak();
    page.on_flip_order(move || {
        STATE.with(|state| {
            if let Some(page) = state.borrow_mut().show.as_mut() {
                page.oldest = !page.oldest;
            }
        });
        if let Some(window) = weak.upgrade() {
            show_page(&window);
        }
    });
    let weak = window.as_weak();
    page.on_choose_time(move |at| {
        STATE.with(|state| {
            if let Some(page) = state.borrow_mut().show.as_mut() {
                page.when = times_of(&page.episodes).get(at as usize).copied().unwrap_or(When::All);
            }
        });
        if let Some(window) = weak.upgrade() {
            show_page(&window);
        }
    });
    let weak = window.as_weak();
    page.on_press(move |at| {
        if let Some(window) = weak.upgrade() {
            press(&window, at as usize);
        }
    });
    page.on_fetch(|at| fetch(at as usize));
    // The queue's news, from the worker's thread: the episodes' downloads as they go.
    crate::youtube::store::when_told(|_| later(|| {
        if STATE.with(|state| state.borrow().show.is_some())
            && let Some(window) = the_window()
        {
            show_page(&window);
        }
    }));
    // The library read again: an episode fetched is here to play.
    rows.on_read(|| {
        if let Some(window) = the_window() {
            show_page(&window);
        }
    });
    // JUKEBOX_PODCASTS=1 opens the page of them, for a picture of it.
    if std::env::var_os("JUKEBOX_PODCASTS").is_some() {
        window.global::<Podcasts>().set_page(true);
    }
    // Not in a test's window, nor a run drawing a picture: those read no feed.
    let pictured = std::env::var_os("JUKEBOX_SNAPSHOT").is_some() || std::env::var_os("JUKEBOX_BENCH").is_some();
    if !cfg!(test) && !pictured {
        refresh::keep_checked(|| later(|| {
            clean_up();
        }));
    }
}

/// The shows followed changed outside the window's own doing (a feed read, the phone): shown
/// again (podcasts::refresh::CHANGED, connected by hooks.rs).
pub fn changed_elsewhere() {
    later(shown_elsewhere);
}
