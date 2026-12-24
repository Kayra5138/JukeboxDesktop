//! The floating downloads button, the window's side (the phone's DownloadsButton and
//! useSteadyShown): what it says is the run of the queue (view::batch_of), looked at again as the
//! jobs change and twice a second for a run that has ended to go; it comes only once there has
//! been something to say for a moment, and once there stays a few seconds, so that a download
//! over in a moment, as Discover's own often are, never blinks it in and out.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use serde_json::Value;
use slint::{ComponentHandle, ModelRc, VecModel};

use super::view::{self, Batch};
use super::{store, words};
use crate::words::{own, put};
use crate::{AppWindow, DownloadCount, DownloadsFloat, Search, settings};

/// Wanted this long before it comes (COME_AFTER_MS).
const COME_AFTER: Duration = Duration::from_millis(700);
/// And once there, there at least this long (STAY_AT_LEAST_MS).
const STAY_AT_LEAST: Duration = Duration::from_millis(4000);
/// The setting that turns it off (SETTINGS.downloadsButton), on unless turned off.
pub const KEY: &str = "ui:downloadsButton";

#[derive(Default)]
struct Steady {
    /// When there was first something to say, while it has not yet come.
    wanted_since: Option<Instant>,
    /// When it came, while it is there.
    shown_at: Option<Instant>,
    /// When the downloads were last looked at: the card shut, or their page open.
    looked_at: i64,
    /// What it said last, drawn while it goes.
    kept: Batch,
    /// A made-up run drawn for a picture (JUKEBOX_DOWNLOADS_BUTTON): the jobs left alone.
    picture: bool,
    timer: Option<slint::Timer>,
}

thread_local! {
    static STEADY: RefCell<Steady> = RefCell::new(Steady { looked_at: i64::MIN, ..Steady::default() });
}

/// Whether it is wanted at all (Settings › Downloads & Discover).
pub fn wanted() -> bool {
    settings::read(KEY).as_deref() != Some("false")
}

fn set_wanted(window: &AppWindow, on: bool) {
    settings::write(KEY, if on { "true" } else { "false" });
    window.global::<Search>().set_floating_button(on);
    refresh(window);
}

pub fn attach(window: &AppWindow) {
    let search = window.global::<Search>();
    search.set_floating_title(own("dlButtonTitle").into());
    search.set_floating_note(own("dlButtonNote").into());
    search.set_floating_button(wanted());
    let weak = window.as_weak();
    search.on_floating_turned(move |on| {
        if let Some(window) = weak.upgrade() {
            set_wanted(&window, on);
        }
    });
    let float = window.global::<DownloadsFloat>();
    let weak = window.as_weak();
    float.on_opened(move || {
        if let Some(window) = weak.upgrade() {
            refresh(&window);
        }
    });
    let weak = window.as_weak();
    float.on_closed(move || {
        if let Some(window) = weak.upgrade() {
            looked(&window);
        }
    });
    let weak = window.as_weak();
    float.on_open_downloads(move || {
        let Some(window) = weak.upgrade() else { return };
        window.global::<DownloadsFloat>().set_open(false);
        window.set_player_open(false);
        window.set_tab(4);
        window.global::<Search>().invoke_open_queue();
        looked(&window);
    });
    let weak = window.as_weak();
    store::when_told(move |_| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                refresh(&window);
            }
        });
    });
    let timer = slint::Timer::default();
    let weak = window.as_weak();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        if let Some(window) = weak.upgrade() {
            refresh(&window);
        }
    });
    STEADY.with(|steady| steady.borrow_mut().timer = Some(timer));
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            let search = window.global::<Search>();
            search.set_floating_title(own("dlButtonTitle").into());
            search.set_floating_note(own("dlButtonNote").into());
            refresh(&window);
        }
    });
    // JUKEBOX_DOWNLOADS_BUTTON=1 draws the button over a made-up run, one song coming and two
    // waiting (=open: its card open too), for a picture of it: no job is made.
    if let Ok(asked) = std::env::var("JUKEBOX_DOWNLOADS_BUTTON") {
        let current = serde_json::json!({"id": "picture", "status": "downloading", "progress": 40,
            "video": {"id": "picture", "title": "Barış Manço - Dağlar Dağlar", "channel": "Barış Manço"}});
        let batch = Batch { current: Some(current), under_way: 1, waiting: 2, done: 3, total: 6, ..Batch::default() };
        STEADY.with(|steady| {
            let mut steady = steady.borrow_mut();
            steady.timer = None;
            steady.picture = true;
        });
        let float = window.global::<DownloadsFloat>();
        float.set_shown(true);
        show(&float, &batch);
        if asked == "open" {
            // Once the window has its size, where the button stands in it.
            let weak = window.as_weak();
            slint::Timer::single_shot(Duration::from_millis(300), move || {
                let Some(window) = weak.upgrade() else { return };
                let size = window.window().size().to_logical(window.window().scale_factor());
                let float = window.global::<DownloadsFloat>();
                float.set_at_x(size.width - 60.);
                float.set_at_y(size.height - 170.);
                float.set_open(true);
            });
        }
        return;
    }
    refresh(window);
}

/// The downloads looked at now: a failure from before is no longer news, and a run that has
/// ended goes.
fn looked(window: &AppWindow) {
    STEADY.with(|steady| steady.borrow_mut().looked_at = crate::library::now_ms());
    refresh(window);
}

fn refresh(window: &AppWindow) {
    if STEADY.with(|steady| steady.borrow().picture) {
        return;
    }
    let float = window.global::<DownloadsFloat>();
    // The downloads' own page open is the downloads looked at.
    if window.get_tab() == 4 && window.global::<Search>().get_queue_open() {
        STEADY.with(|steady| steady.borrow_mut().looked_at = crate::library::now_ms());
    }
    let now = crate::library::now_ms();
    let looked_at = STEADY.with(|steady| steady.borrow().looked_at);
    let batch = if wanted() { view::batch_of(&store::jobs(), now, looked_at) } else { Batch::default() };
    let (shown, said) = STEADY.with(|steady| {
        let mut steady = steady.borrow_mut();
        let wanted = batch.total > 0;
        let at = Instant::now();
        match (wanted, steady.shown_at) {
            (true, None) => {
                let since = *steady.wanted_since.get_or_insert(at);
                if at.duration_since(since) >= COME_AFTER {
                    steady.shown_at = Some(at);
                    steady.wanted_since = None;
                }
            }
            (false, Some(came)) if at.duration_since(came) >= STAY_AT_LEAST => steady.shown_at = None,
            (false, None) => steady.wanted_since = None,
            _ => {}
        }
        if wanted {
            steady.kept = batch.clone();
        }
        (steady.shown_at.is_some(), steady.kept.clone())
    });
    float.set_shown(shown);
    // The card stays until it is put away (it came up for a second and went): what
    // it says follows the downloads while it is open, nothing to say said as nothing under way.
    if shown {
        show(&float, &said);
    } else {
        // Nothing to say: the button at the foot bare, its card (where open) saying so.
        show(&float, &Batch::default());
    }
}

/// [batch] put where the button and its card read it (the phone's Floating).
fn show(float: &DownloadsFloat, batch: &Batch) {
    let paused = store::paused();
    let left = batch.under_way + batch.waiting;
    let finished = left == 0;
    let alarmed = batch.unseen > 0;
    // A tick or ! only for a run there was, and only until it has been looked at: gone as the
    // card opens, and the run with it once it is put away (a tick over "nothing
    // is being downloaded", and staying after a click).
    let (badge, tone) = if batch.total == 0 || (finished && float.get_open()) {
        (String::new(), 0)
    } else if finished {
        if alarmed {
            ("!".to_string(), 2)
        } else if batch.failed > 0 {
            (String::new(), 0)
        } else {
            ("✓".to_string(), 1)
        }
    } else if left > 1 {
        (if left > 99 { "99+".to_string() } else { crate::words::format::number(left as f64) }, 0)
    } else {
        (String::new(), 0)
    };
    float.set_badge(badge.into());
    float.set_badge_tone(tone);
    let current = batch.current.as_ref();
    let percent = |job: &Value| job.get("progress").and_then(Value::as_f64).unwrap_or(0.) / 100.;
    float.set_progress(if finished { 1. } else { current.map_or(0., percent) } as f32);
    // The run's share done on the app's button in the task bar, while some are still to come.
    let done = batch.total.saturating_sub(left) as f64 + current.map_or(0., percent);
    crate::notify::progress((batch.total > 0 && !finished).then(|| done / batch.total as f64));

    let w = words();
    let tally = view::Tally { under_way: batch.under_way, waiting: batch.waiting, automatic: 0 };
    let short = w.queue.short.say(tally, paused);
    let state = if paused {
        own("dlPaused")
    } else if batch.total == 0 {
        own("dlIdle")
    } else if finished {
        own("dlAllDone")
    } else if short.is_empty() {
        own("dlIdle")
    } else {
        short.clone()
    };
    float.set_heading(own("dlHeading").into());
    float.set_has_current(current.is_some());
    float.set_title(current.map(|job| view::names_of(job).0).unwrap_or_default().into());
    float.set_status(current.map(|job| super::status_label(&super::said(job))).unwrap_or_default().into());
    float.set_current_progress(current.map_or(0., percent) as f32);
    float.set_state(state.as_str().into());
    let counted = |many: &str, one: &str, n: usize| {
        put(&own(if n == 1 { one } else { many }), &[("n", &crate::words::format::number(n as f64))])
    };
    let mut counts = Vec::new();
    if batch.waiting > 0 {
        counts.push(DownloadCount { text: counted("dlWaiting", "dlWaitingOne", batch.waiting).into(), bad: false });
    }
    if batch.total > 0 {
        counts.push(DownloadCount { text: counted("dlDone", "dlDoneOne", batch.done).into(), bad: false });
    }
    if batch.failed > 0 {
        counts.push(DownloadCount { text: counted("dlFailed", "dlFailedOne", batch.failed).into(), bad: true });
    }
    float.set_counts(ModelRc::new(VecModel::from(counts)));
    float.set_open_said(own("dlOpen").into());
    let failed = (batch.failed > 0).then(|| counted("dlFailed", "dlFailedOne", batch.failed));
    let line = [Some(state), failed].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    float.set_said(format!("{}: {line}", own("dlHeading")).into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A tick or ! on the button only for a run there was, and gone once its card is open
    /// (a tick over "nothing is being downloaded", and staying after a click); a
    /// count while some are still to come, open or not.
    #[test]
    fn the_mark_on_the_button_is_for_a_run_not_yet_looked_at() {
        let (window, _) = crate::presses_tests::library(1);
        let float = window.global::<DownloadsFloat>();
        show(&float, &Batch::default());
        assert_eq!(float.get_badge().as_str(), "", "no run, no tick");
        let done = Batch { done: 4, total: 4, ended_at: Some(1), ..Batch::default() };
        show(&float, &done);
        assert_eq!(float.get_badge().as_str(), "✓");
        float.set_open(true);
        show(&float, &done);
        assert_eq!(float.get_badge().as_str(), "", "looked at");
        let coming = Batch { current: Some(json!({"id": "a", "status": "downloading"})), under_way: 1, waiting: 2, total: 3, ..Batch::default() };
        show(&float, &coming);
        assert_eq!(float.get_badge().as_str(), "3", "still coming, still counted");
    }
}
