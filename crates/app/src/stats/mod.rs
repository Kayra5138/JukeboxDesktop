//! The Stats tab, the window's side: the period and the reading chosen on the bar and kept under
//! the phone's settings, the history read for it in the background, a reading overtaken by a later
//! one let go, and what `view` worked out laid out on the page. The readings and the phone's pure
//! parts are jukebox_logic's stats.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::library::{Cache, now_ms};
use crate::{AppWindow, ChartColumn, StatFigure, StatFigureRow, StatList, StatRow, Stats, db, places, settings};

pub use jukebox_logic::stats::*;
use clock::Calendar;
use period::{PERIODS, PeriodId, WHICH, Which};

/// The page's state on the window's thread.
struct Page {
    id: PeriodId,
    which: Which,
    metric: Metric,
    /// The moment the column held by a press covers, which every chart can be asked about.
    pinned: Option<i64>,
    shown: Option<Reading>,
    /// What the last reading was of and when, with the history's mark then.
    last: Option<(String, Instant, PeriodId, Which)>,
    /// Readings asked for so far: one coming back after a later was asked for is let go.
    asked: u64,
    /// Readings shown so far, for the chart to know its columns are new.
    readings: i32,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// The period chosen and which reading of it, and when it was read: what the recap is of.
pub fn chosen() -> Option<(PeriodId, Which, i64)> {
    with_page(|page| (page.id, page.which, page.shown.as_ref().map_or_else(now_ms, |reading| reading.at)))
}

fn with_page<T>(work: impl FnOnce(&mut Page) -> T) -> Option<T> {
    PAGE.with(|page| page.borrow_mut().as_mut().map(work))
}

/// Puts the page on [window]: the choices as last made, the words that do not change, what is
/// pressed, and the history read straight away, before the tab is first opened.
pub fn attach(window: &AppWindow) {
    let id = settings::read(settings::STATS_PERIOD).and_then(|id| PeriodId::named(&id)).unwrap_or(PeriodId::Week);
    let which = settings::read(settings::STATS_WHICH).and_then(|which| Which::named(&which)).unwrap_or(Which::This);
    PAGE.with(|page| {
        *page.borrow_mut() =
            Some(Page { id, which, metric: Metric::Time, pinned: None, shown: None, last: None, asked: 0, readings: 0 })
    });
    let stats = window.global::<Stats>();
    stats.set_period(PERIODS.iter().position(|&p| p == id).unwrap_or(1) as i32);
    stats.set_which(WHICH.iter().position(|&w| w == which).unwrap_or(1) as i32);
    said(window, id);
    // In a language chosen, its words, and the history read again for its columns' names.
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        let Some(window) = weak.upgrade() else { return };
        let id = with_page(|page| page.id).unwrap_or(PeriodId::Week);
        said(&window, id);
        refresh(&weak);
    });

    let weak = window.as_weak();
    stats.on_opened(move || refresh(&weak));
    // An artist of the chart opens their page in the library, as the phone's does at a tap.
    let weak = window.as_weak();
    stats.on_open_artist(move |name| {
        let Some(window) = weak.upgrade() else { return };
        window.set_tab(0);
        crate::sections::go_to_artist(&name);
    });
    let weak = window.as_weak();
    stats.on_choose_period(move |at| {
        let id = PERIODS[at.clamp(0, 4) as usize];
        settings::write(settings::STATS_PERIOD, id.id());
        with_page(|page| page.id = id);
        if let Some(window) = weak.upgrade() {
            window.global::<Stats>().set_which_options(strings(WHICH.map(|w| words::which(id, w))));
        }
        refresh(&weak);
    });
    let weak = window.as_weak();
    // One choice for all four periods: last week and then the month is the same question of a
    // longer stretch.
    stats.on_choose_which(move |at| {
        let which = WHICH[at.clamp(0, 2) as usize];
        settings::write(settings::STATS_WHICH, which.id());
        with_page(|page| page.which = which);
        refresh(&weak);
    });
    let weak = window.as_weak();
    stats.on_choose_metric(move |at| {
        with_page(|page| page.metric = if at == 0 { Metric::Time } else { Metric::Plays });
        show(&weak);
    });
    let weak = window.as_weak();
    stats.on_pin(move |at| {
        with_page(|page| {
            let Some(reading) = &page.shown else { return };
            let held = period::column_holding(page.pinned, &reading.buckets);
            page.pinned = if held == Some(at as usize) { None } else { reading.buckets.get(at as usize).map(|bucket| bucket.start) };
        });
        show_pinned(&weak);
    });
    stats.on_labelled(|step, room, touched, _reading| {
        let placed = with_page(|page| {
            page.shown.as_ref().map(|reading| labelled(&reading.buckets, step, room, usize::try_from(touched).ok()))
        });
        ModelRc::new(VecModel::from(placed.flatten().unwrap_or_default()))
    });
    refresh(&window.as_weak());
}

/// Plays arrived from the paired phone (sync): the page read again where it is shown.
pub fn plays_arrived(window: &AppWindow) {
    refresh(&window.as_weak());
}

/// The words of the page that do not come from the history, in the language in use: the
/// periods, the readings of [id], the measures, what it says with nothing listened to.
fn said(window: &AppWindow, id: PeriodId) {
    let stats = window.global::<Stats>();
    let words = words::words();
    stats.set_period_options(strings(words::period_labels()));
    stats.set_which_options(strings(WHICH.map(|w| words::which(id, w))));
    stats.set_metric_options(strings([&words.screen.time, &words.screen.plays].map(|w| words::upper(w))));
    stats.set_empty_title(words.screen.empty_title.as_str().into());
    stats.set_empty_body(words.screen.empty_body.as_str().into());
}

fn strings<const N: usize, S: AsRef<str>>(words: [S; N]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(words.iter().map(|word| SharedString::from(word.as_ref())).collect::<Vec<_>>()))
}

/// Reads the history again for the period chosen, unless nothing has been played or taken away
/// since the last reading of the same, a little while ago; away from the window, the reading
/// put up when it comes back if nothing was asked for since.
fn refresh(weak: &slint::Weak<AppWindow>) {
    let mark = db::open(&places::database()).and_then(|shared| history::plays_mark(&shared)).unwrap_or_default();
    let Some((id, which, asked)) = with_page(|page| {
        if let Some((seen, when, of_id, of_which)) = &page.last
            && *seen == mark
            && (*of_id, *of_which) == (page.id, page.which)
            && when.elapsed() < STILL_FRESH
        {
            return None;
        }
        page.last = Some((mark.clone(), Instant::now(), page.id, page.which));
        page.asked += 1;
        Some((page.id, page.which, page.asked))
    })
    .flatten() else {
        return;
    };
    let weak = weak.clone();
    std::thread::spawn(move || {
        let reading = (|| -> rusqlite::Result<Reading> {
            let shared = db::open(&places::database())?;
            let names: HashMap<String, (String, Option<String>)> = Cache::open(&places::library_cache())
                .and_then(|cache| cache.tracks())
                .map(|tracks| tracks.into_iter().map(|track| (track.id, (track.title, track.artist))).collect())
                .unwrap_or_default();
            read(&shared, &Calendar::here(), id, which, now_ms(), &names)
        })();
        let reading = match reading {
            Ok(reading) => reading,
            Err(error) => {
                eprintln!("the listening history could not be read: {error}");
                return;
            }
        };
        let _ = slint::invoke_from_event_loop(move || {
            let current = with_page(|page| {
                if page.asked != asked {
                    return false;
                }
                page.shown = Some(reading);
                page.readings += 1;
                true
            });
            if current == Some(true) {
                show(&weak);
            }
        });
    });
}

/// Puts the reading shown on the page, its chart measuring what is chosen.
fn show(weak: &slint::Weak<AppWindow>) {
    let Some(window) = weak.upgrade() else { return };
    let calendar = Calendar::here();
    let Some(Some((view, readings))) =
        with_page(|page| page.shown.as_ref().map(|reading| (view(&calendar, reading, page.metric), page.readings)))
    else {
        return;
    };
    let stats = window.global::<Stats>();
    stats.set_read(true);
    let worth = with_page(|page| page.shown.as_ref().is_some_and(|reading| crate::recap::report::worth_reporting(&reading.summary)));
    crate::recap::page::offer(&window, worth == Some(true));
    stats.set_ever(view.ever);
    stats.set_title(view.title.into());
    stats.set_headline(view.headline.into());
    let (change, rose) = view.change.unwrap_or_default();
    stats.set_change(change.into());
    stats.set_rose(rose);
    stats.set_against(view.against.into());
    stats.set_quiet(view.quiet.into());
    stats.set_columns(ModelRc::new(VecModel::from(
        view.columns
            .into_iter()
            .map(|c| ChartColumn { share: c.share, label: c.label.into(), major: c.major, long: c.long.into(), said: c.said.into() })
            .collect::<Vec<_>>(),
    )));
    stats.set_current(view.current.map_or(-1, |at| at as i32));
    stats.set_chart_label(view.chart_label.into());
    let figures: Vec<StatFigure> = view
        .figures
        .into_iter()
        .map(|(label, value, before)| StatFigure { label: label.into(), value: value.into(), before: before.into() })
        .collect();
    stats.set_figure_rows(ModelRc::new(VecModel::from(
        figures
            .chunks(FIGURES_IN_A_ROW)
            .map(|row| StatFigureRow { figures: ModelRc::new(VecModel::from(row.to_vec())) })
            .collect::<Vec<_>>(),
    )));
    stats.set_lists(ModelRc::new(VecModel::from(
        view.lists
            .into_iter()
            .map(|list| StatList {
                heading: list.heading.into(),
                empty: list.empty.into(),
                opens: list.opens,
                rows: ModelRc::new(VecModel::from(
                    list.rows
                        .into_iter()
                        .map(|(title, detail, meta, share)| StatRow { title: title.into(), detail: detail.into(), meta: meta.into(), share })
                        .collect::<Vec<_>>(),
                )),
            })
            .collect::<Vec<_>>(),
    )));
    stats.set_reading(readings);
    show_pinned(weak);
}

/// The column held, as the columns shown now have it: the same moment, or none where it is not
/// among them.
fn show_pinned(weak: &slint::Weak<AppWindow>) {
    let Some(window) = weak.upgrade() else { return };
    let held = with_page(|page| page.shown.as_ref().and_then(|reading| period::column_holding(page.pinned, &reading.buckets))).flatten();
    window.global::<Stats>().set_pinned(held.map_or(-1, |at| at as i32));
}
