//! How smoothly the window draws: the time between frames and the time each took to draw,
//! shown in the mini player once a second, and a steady scroll to measure renderers by
//! (JUKEBOX_BENCH, see docs/BUILDING.md).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::AppWindow;

/// What the frames took: the time between one frame and the next, and the time the
/// renderer spent drawing each.
#[derive(Default)]
pub struct Frames {
    started: Option<Instant>,
    last: Option<Instant>,
    second: Vec<f64>,
    drawn: Vec<f64>,
    all: Vec<f64>,
    all_drawn: Vec<f64>,
    keep_all: bool,
    /// Told when a frame has been drawn (the rain, which works out its next frame then).
    drawn_hook: Option<Rc<dyn Fn()>>,
}

impl Frames {
    fn begin(&mut self) {
        self.started = Some(Instant::now());
    }

    fn end(&mut self) {
        let now = Instant::now();
        if let Some(started) = self.started.take() {
            // In the pause the first seconds' watch says, if any (stalls.rs).
            crate::stalls::spent("frame drawn", now - started);
            let ms = (now - started).as_secs_f64() * 1000.0;
            self.drawn.push(ms);
            if self.keep_all {
                self.all_drawn.push(ms);
            }
        }
        if let Some(last) = self.last.replace(now) {
            let ms = (now - last).as_secs_f64() * 1000.0;
            // A gap of a quarter second is the window resting, not a slow frame.
            if ms < 250.0 {
                self.second.push(ms);
                if self.keep_all {
                    self.all.push(ms);
                }
            }
        }
    }

    /// When the window last finished drawing a frame: what moves by itself waits for it before
    /// moving again (the rain), so that nothing is worked out for a window not being drawn
    /// (hidden, on another desktop, minimised).
    pub fn drawn_at(&self) -> Option<Instant> {
        self.last
    }

    /// [hook] called each time the window has drawn a frame, after it is drawn: what moves by
    /// itself at the window's own pace (the rain) asks for its next frame then, never for a
    /// window not being drawn.
    pub fn when_drawn(&mut self, hook: Option<Rc<dyn Fn()>>) {
        self.drawn_hook = hook;
    }

    pub fn take_second(&mut self) -> String {
        let between = std::mem::take(&mut self.second);
        let drawn = std::mem::take(&mut self.drawn);
        let memory = memory();
        if between.is_empty() {
            return format!("idle · {memory}");
        }
        format!(
            "{} fps · p99 {:.1} ms · draw {:.1} ms · {memory}",
            between.len(),
            percentile(&between, 0.99),
            percentile(&drawn, 0.5),
        )
    }
}

pub fn watch_frames(window: &AppWindow, frames: Rc<RefCell<Frames>>) {
    let watched = window.window().set_rendering_notifier(move |state, _| match state {
        slint::RenderingState::BeforeRendering => frames.borrow_mut().begin(),
        slint::RenderingState::AfterRendering => {
            frames.borrow_mut().end();
            // Called with the frames let go of, so that it may look at them.
            let hook = frames.borrow().drawn_hook.clone();
            if let Some(hook) = hook {
                hook();
            }
        }
        _ => {}
    });
    if let Err(error) = watched {
        eprintln!("frame times are not available with this renderer: {error}");
    }
}

/// Scrolls the list down at a steady 2000 px a second for [seconds] after a moment to settle,
/// then prints the frames' numbers and quits.
pub fn scroll_for(window: &AppWindow, frames: Rc<RefCell<Frames>>, seconds: f64) -> slint::Timer {
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    let mut began: Option<Instant> = None;
    let opened = Instant::now();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(1), move || {
        let Some(window) = weak.upgrade() else { return };
        if opened.elapsed() < Duration::from_secs(2) {
            return;
        }
        let began = *began.get_or_insert_with(|| {
            frames.borrow_mut().keep_all = true;
            Instant::now()
        });
        let t = began.elapsed().as_secs_f64();
        if t > seconds {
            let f = frames.borrow();
            if f.all.is_empty() {
                eprintln!(
                    "no frames were drawn: the window was not on the screen (a test window goes to \
                     the second desktop; JUKEBOX_VISIBLE=1 keeps it in sight to measure frames)"
                );
            }
            let median = percentile(&f.all, 0.5);
            println!(
                "renderer={} frames={} fps={:.1} between p50={:.2} p95={:.2} p99={:.2} max={:.2} ms; draw p50={:.2} p99={:.2} ms; late={} ; {}",
                std::env::var("SLINT_BACKEND").unwrap_or_else(|_| "default".into()),
                f.all.len(),
                f.all.len() as f64 / t,
                median,
                percentile(&f.all, 0.95),
                percentile(&f.all, 0.99),
                percentile(&f.all, 1.0),
                percentile(&f.all_drawn, 0.5),
                percentile(&f.all_drawn, 0.99),
                // Frames that came half a frame or more late, which the eye sees as a stutter.
                f.all.iter().filter(|&&ms| ms > 1.5 * median).count(),
                memory(),
            );
            let _ = slint::quit_event_loop();
            return;
        }
        // The songs, and the records' wall where it is shown (JUKEBOX_VIEW=1), scrolled alike.
        let y = -((t * 2000.0) % 120_000.0) as f32;
        window.set_list_y(y);
        window.global::<crate::Library>().set_wall_y(y);
    });
    timer
}

fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

/// The process's memory: resident, its proportional share of what it shares with others (the
/// graphics driver's libraries mostly), and the most it has been resident since it started (a
/// first run's covers are made and let go before the window has settled), from /proc on Linux.
pub fn memory() -> String {
    let field = |file: &str, name: &str| -> Option<u64> {
        let text = std::fs::read_to_string(file).ok()?;
        let line = text.lines().find(|l| l.starts_with(name))?;
        line.split_whitespace().nth(1)?.parse().ok()
    };
    let kinds = if std::env::var_os("JUKEBOX_SMAPS").is_some() { format!(" · {}", kinds()) } else { String::new() };
    match (field("/proc/self/status", "VmRSS:"), field("/proc/self/smaps_rollup", "Pss:"), field("/proc/self/status", "VmHWM:")) {
        (Some(rss), Some(pss), Some(peak)) => format!("RSS {} MB · PSS {} MB · peak {} MB{kinds}", rss / 1024, pss / 1024, peak / 1024),
        _ => String::new(),
    }
}

/// What the process holds by kind of mapping, in MB (JUKEBOX_SMAPS=1): the heap, anonymous
/// mappings (large allocations and the threads' arenas), the graphics driver's, the files'.
/// Where the memory is is read, not guessed.
fn kinds() -> String {
    let Ok(text) = std::fs::read_to_string("/proc/self/smaps") else { return String::new() };
    let mut held: std::collections::BTreeMap<&str, u64> = Default::default();
    let mut kind = "anonymous";
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or("");
        if first.contains('-') && !first.ends_with(':') {
            kind = match line.split_whitespace().nth(5).unwrap_or("") {
                "" => "anonymous",
                "[heap]" => "heap",
                path if path.starts_with("/dev/dri") || path.contains("drm") || path.starts_with("/memfd") => "driver",
                path if path.starts_with('[') => "other",
                _ => "files",
            };
        } else if first == "Rss:" {
            *held.entry(kind).or_default() += words.next().and_then(|kb| kb.parse::<u64>().ok()).unwrap_or(0);
        }
    }
    held.iter().map(|(kind, kb)| format!("{kind} {}", kb / 1024)).collect::<Vec<_>>().join(", ")
}
