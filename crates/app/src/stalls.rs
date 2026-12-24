//! The window's thread watched for the first seconds after the app opens: every pause long enough
//! to be seen (a frame of the mini player's turning missed) said in the log, with how long it was,
//! when, and what of the work named here ran in it (the first eight seconds stutter).
//! Read with `journalctl --user -b | grep stall:`. JUKEBOX_STALLS=<seconds> watches that long
//! instead, to measure what is done after the opening (a song changed, a page opened).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long after opening the thread is watched: the first seconds and as long again after them,
/// to tell the opening's pauses from those of every second.
const WATCHED: Duration = Duration::from_secs(40);

/// A pause this long or longer is said: a frame of the turning missed.
const STALL: Duration = Duration::from_millis(20);

/// Work this long or longer in all is named in the pause it ran in.
const WORTH_NAMING: Duration = Duration::from_millis(4);

thread_local! {
    /// The watch's ticking while it lasts.
    static WATCH: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// The work named since the last tick, with how long each name took in all: a row's cover
    /// read takes a millisecond, and forty of them in one frame are the pause.
    static DONE: RefCell<Vec<(&'static str, Duration)>> = const { RefCell::new(Vec::new()) };
    /// Whether the watch runs, for `timed` to cost nothing after.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    /// The frames drawn in the second under way, each how long it took to draw.
    static FRAMES: RefCell<Vec<Duration>> = const { RefCell::new(Vec::new()) };
}

/// Watches the window's thread from now for [WATCHED].
pub fn watch() {
    let watched = std::env::var("JUKEBOX_STALLS").ok().and_then(|s| s.parse().ok()).map_or(WATCHED, Duration::from_secs);
    let began = Instant::now();
    let last = Rc::new(Cell::new(began));
    // Once a second, how much of the processors the app took in it, its threads together: the
    // work behind the window (covers, the sync, files read) beside the pauses.
    let second = Rc::new(Cell::new((began, cpu_time())));
    WATCHING.with(|on| on.set(true));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(8), move || {
        let now = Instant::now();
        let gap = now - last.get();
        last.set(now);
        let mut done = DONE.with(|done| std::mem::take(&mut *done.borrow_mut()));
        let waited = crate::db::waited();
        if !waited.is_zero() {
            done.push(("waiting on the database", waited));
        }
        if gap >= STALL {
            let named: Vec<String> =
                done.iter().filter(|(_, took)| *took >= WORTH_NAMING).map(|(what, took)| format!("{what} {} ms", took.as_millis())).collect();
            let named = if named.is_empty() { "nothing named".to_string() } else { named.join(", ") };
            eprintln!("stall: {} ms at {:.1} s: {named}", gap.as_millis(), (now - began).as_secs_f64());
        }
        let (from, cpu_then) = second.get();
        if now - from >= Duration::from_secs(1) {
            let cpu_now = cpu_time();
            if let (Some(then), Some(at)) = (cpu_then, cpu_now) {
                let share = (at - then).as_secs_f64() / (now - from).as_secs_f64() * 100.0;
                let mut frames = FRAMES.with(|frames| std::mem::take(&mut *frames.borrow_mut()));
                frames.sort();
                let middle = frames.get(frames.len() / 2).map_or(0.0, |took| took.as_secs_f64() * 1000.0);
                eprintln!(
                    "stall: second {:.0}: the app took {share:.0}% of a processor, {} frames drawn, {middle:.1} ms the middle one",
                    (now - began).as_secs_f64(),
                    frames.len()
                );
            }
            second.set((now, cpu_now));
        }
        if now - began > watched {
            WATCHING.with(|on| on.set(false));
            // Stopped from inside its own tick: let go of once the tick is over.
            slint::Timer::single_shot(Duration::ZERO, || WATCH.with(|watch| drop(watch.borrow_mut().take())));
        }
    });
    WATCH.with(|watch| *watch.borrow_mut() = Some(timer));
}

/// [work] done, named [what] in the pause it falls in where it took long enough.
pub fn timed<T>(what: &'static str, work: impl FnOnce() -> T) -> T {
    if !WATCHING.with(Cell::get) {
        return work();
    }
    let began = Instant::now();
    let out = work();
    spent(what, began.elapsed());
    out
}

/// [took] spent on [what], named in the pause it falls in where it comes to enough: work timed
/// elsewhere (a frame drawn, between the renderer's two calls).
pub fn spent(what: &'static str, took: Duration) {
    if !WATCHING.with(Cell::get) {
        return;
    }
    if what == "frame drawn" {
        FRAMES.with(|frames| frames.borrow_mut().push(took));
    }
    DONE.with(|done| {
        let mut done = done.borrow_mut();
        match done.iter_mut().find(|(named, _)| *named == what) {
            Some((_, all)) => *all += took,
            None => done.push((what, took)),
        }
    });
}

/// The processor time the app has taken, all its threads together, where the system says it
/// (/proc/self/stat's user and system ticks, a hundredth of a second each on Linux).
fn cpu_time() -> Option<Duration> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // After the name in brackets, which may hold spaces: the 14th and 15th fields of the whole.
    let rest = &stat[stat.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    Some(Duration::from_millis(ticks * 10))
}
