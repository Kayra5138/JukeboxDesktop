//! The rain on Rainy glass's pane, kept going while it can be seen (the phone's RainPane): the
//! drops and the drawing are the logic's (`rain::sim`, `rain::pane`), worked out on a thread of
//! their own; the tiles that changed come back as pictures into `Rain.tiles`, which the window's
//! sky draws in place of the theme's photograph (src/backdrop lets go of it meanwhile).
//!
//! At the window's own pace (thirty frames a second looked poor on a 165 Hz
//! screen): the next frame of rain is asked for as soon as the window has drawn the last
//! (`Frames::when_drawn`), so that it moves as often as the screen shows a frame and never more,
//! and a window not being drawn (hidden, on another desktop, minimised) has none worked out. A
//! frame in which nothing changed enough to be seen draws nothing, and the next is asked a moment
//! later ([RESTING]).
//!
//! It runs while the window is in sight, the player is not over it and the decoration is not held
//! still (InSight, player-open, Motion: the phone's `active`); otherwise it stands where it was,
//! and held still from the start it is one frame of rain that never moves. Taken off with the
//! theme, the thread and all it holds go with it (the phone lets its surfaces go at once: kept,
//! they filled the graphics chip a theme switch at a time).

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

pub use jukebox_logic::rain::*;

use crate::frames::Frames;
use crate::{AppWindow, InSight, Motion, Rain, RainTile, Theme};
use pane::{Cut, Pane, Tile};

/// How often the theme, the window's size and whether the rain may move are looked at, and a
/// frame asked for if none has been (the window drawing nothing else).
const WATCH: Duration = Duration::from_millis(100);
/// How long after a frame that drew nothing the next is asked for: about a frame of a fast screen.
const RESTING: Duration = Duration::from_millis(6);

/// What the thread is asked: some rain more, this many seconds of it.
enum Ask {
    Step(f32),
}

/// The thread raining on one pane, the cut it rains for, and whether a frame asked of it has not
/// come back yet (one at a time: a slow frame is waited for, never queued behind).
struct Running {
    asks: mpsc::Sender<Ask>,
    cut: Cut,
    busy: Rc<Cell<bool>>,
    /// When its last frame was laid in the window.
    laid: Rc<Cell<Instant>>,
}

/// The rain in the window: the thread raining, if any, and when it was last asked for a frame.
struct Driver {
    window: slint::Weak<AppWindow>,
    frames: Rc<RefCell<Frames>>,
    tiles: Rc<VecModel<RainTile>>,
    running: RefCell<Option<Running>>,
    panes: Cell<u64>,
    asked: Cell<Instant>,
}

/// Starts watching for the rain; the timer returned keeps it going while it is held.
pub fn start(window: &AppWindow, frames: Rc<RefCell<Frames>>) -> slint::Timer {
    let tiles: Rc<VecModel<RainTile>> = Rc::new(VecModel::default());
    window.global::<Rain>().set_tiles(ModelRc::from(tiles.clone()));
    let driver = Rc::new(Driver {
        window: window.as_weak(),
        frames: frames.clone(),
        tiles,
        running: RefCell::default(),
        panes: Cell::new(0),
        asked: Cell::new(Instant::now()),
    });
    let weak = Rc::downgrade(&driver);
    frames.borrow_mut().when_drawn(Some(Rc::new(move || {
        if let Some(driver) = weak.upgrade() {
            driver.ask();
        }
    })));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, WATCH, move || driver.watch());
    timer
}

impl Driver {
    /// The theme and the window looked at: the rain begun, let go of or begun again for a new
    /// size; and a frame asked for if one is due.
    fn watch(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else { return };
        let theme = window.global::<Theme>();
        let picture = theme.get_picture();
        let bytes = crate::backdrop::bytes(&picture).filter(|_| theme.get_rain());
        let Some(bytes) = bytes else {
            // No rain: the thread let go of, and what it drew; the photograph cut again.
            if self.running.borrow_mut().take().is_some() {
                SHOWN.with(|shown| *shown.borrow_mut() = None);
                self.tiles.set_vec(Vec::new());
                crate::backdrop::covered(&window, false);
            }
            return;
        };
        let size = window.window().size();
        let cut = Cut { width: size.width, height: size.height, across: theme.get_picture_across(), scale: window.window().scale_factor() };
        if cut.width == 0 || cut.height == 0 {
            return;
        }
        if self.running.borrow().as_ref().is_none_or(|run| run.cut != cut) {
            self.panes.set(self.panes.get() + 1);
            let run = begin(&window, bytes, cut, self.tiles.clone(), self.panes.get(), Rc::downgrade(self));
            *self.running.borrow_mut() = Some(run);
            self.asked.set(Instant::now());
            return;
        }
        self.ask();
    }

    /// The next frame asked of the thread, if the rain may move, none is being worked out and the
    /// window has drawn the last one laid.
    fn ask(&self) {
        let Some(window) = self.window.upgrade() else { return };
        let now = Instant::now();
        let moving = window.global::<InSight>().get_window() && !window.get_player_open() && !window.global::<Motion>().get_still();
        if !moving {
            // Standing: no time passes for the rain, so that it does not leap when it moves again.
            self.asked.set(now);
            return;
        }
        let run = self.running.borrow();
        let Some(run) = run.as_ref() else { return };
        if run.busy.get() || self.frames.borrow().drawn_at().is_none_or(|drawn| drawn < run.laid.get()) {
            return;
        }
        let seconds = (now - self.asked.get()).as_secs_f32();
        self.asked.set(now);
        run.busy.set(true);
        let _ = run.asks.send(Ask::Step(seconds));
    }
}

/// A thread raining on a pane cut to [cut] from [picture]: it makes the pane, sends it whole, then
/// a frame of the tiles that changed each time it is asked; it ends when the one asking lets go
/// of it.
fn begin(window: &AppWindow, picture: &'static [u8], cut: Cut, tiles: Rc<VecModel<RainTile>>, pane: u64, driver: Weak<Driver>) -> Running {
    let (asks, asked) = mpsc::channel::<Ask>();
    let busy = Rc::new(Cell::new(true));
    let laid = Rc::new(Cell::new(Instant::now()));
    let scale = window.window().scale_factor();
    // The tiles and the flag live on the window's thread; the thread sends only pixels.
    let shown = Rc::new(ShownTiles { tiles, busy: busy.clone(), laid: laid.clone(), scale, pane, window: window.as_weak(), driver });
    let deliver = move |frame: Vec<Tile>, whole: bool| {
        let _ = slint::invoke_from_event_loop(move || {
            let shown = SHOWN.with(|shown| shown.borrow().as_ref().filter(|shown| shown.pane == pane).cloned());
            if let Some(shown) = shown {
                shown.lay(frame, whole);
            }
        });
    };
    SHOWN.with(|slot| *slot.borrow_mut() = Some(shown));
    std::thread::Builder::new()
        .name("rain".into())
        .spawn(move || {
            // Its frames are worked out beside the window, never in its way.
            let Some(mut made) = Pane::new(picture, cut) else { return };
            deliver(made.frame(), true);
            while let Ok(Ask::Step(seconds)) = asked.recv() {
                made.step(seconds);
                deliver(made.frame(), false);
            }
        })
        .ok();
    Running { asks, cut, busy, laid }
}

thread_local! {
    /// The pane being shown and where its tiles go, on the window's thread.
    static SHOWN: RefCell<Option<Rc<ShownTiles>>> = const { RefCell::new(None) };
}

struct ShownTiles {
    tiles: Rc<VecModel<RainTile>>,
    busy: Rc<Cell<bool>>,
    laid: Rc<Cell<Instant>>,
    scale: f32,
    /// Which pane this is, so that a frame from one let go of is not laid over its successor's.
    pane: u64,
    window: slint::Weak<AppWindow>,
    driver: Weak<Driver>,
}

impl ShownTiles {
    /// The tiles drawn laid where they are on the pane: all of them at first, each by its place
    /// after. A frame of a pane already let go of is dropped.
    fn lay(&self, frame: Vec<Tile>, whole: bool) {
        self.busy.set(false);
        if frame.is_empty() {
            // Nothing changed enough to be seen: nothing to draw, so no frame drawn to ask after;
            // the next asked a moment later.
            let driver = self.driver.clone();
            slint::Timer::single_shot(RESTING, move || {
                if let Some(driver) = driver.upgrade() {
                    driver.ask();
                }
            });
            return;
        }
        self.laid.set(Instant::now());
        let tile_of = |tile: Tile| RainTile {
            x: tile.x as f32 / self.scale,
            y: tile.y as f32 / self.scale,
            width: tile.width as f32 / self.scale,
            height: tile.height as f32 / self.scale,
            image: Image::from_rgba8_premultiplied(tile.pixels),
        };
        // The first frame is every tile, in their order (Pane::frame sorts them): the pane lies
        // over the whole photograph from then, which is let go of.
        if whole {
            self.tiles.set_vec(frame.into_iter().map(tile_of).collect::<Vec<_>>());
            if let Some(window) = self.window.upgrade() {
                crate::backdrop::covered(&window, true);
            }
            return;
        }
        for tile in frame {
            let index = tile.index;
            if index < self.tiles.row_count() {
                self.tiles.set_row_data(index, tile_of(tile));
            }
        }
    }
}
