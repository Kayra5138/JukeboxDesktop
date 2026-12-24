//! Cover glass's sky in the window (the phone's useCoverSky, ChangingSky and SkyPatternView): the
//! mesh of the cover playing as the sky's layers, its beams and ribbons drawn over it as one
//! picture the window's size, made again only when the cover, the theme or the window's size
//! changes; a new record's sky comes in under the last, which fades away over it (CHANGE,
//! Effects.fadesOver), at once where the decoration is held still. The sky itself is the logic's
//! (`cover_sky`); only the theme in use and the cover playing are kept here.

use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

pub use jukebox_logic::cover_sky::*;

use crate::{AppWindow, Motion, Theme};

/// How long a new record's sky takes to come in under the last (ChangingSky's CHANGE_MS).
const CHANGE: Duration = Duration::from_millis(1_500);

/// The side of Cover glass in use: by day or by night, plain or not, and the palette a plain sky
/// is read under.
pub struct Side {
    pub id: String,
    pub day: bool,
    pub plain: bool,
    pub palette: Palette,
}

#[derive(Default)]
struct Now {
    kept: Kept,
    /// The hues of the cover playing, once read; none before.
    cover: Option<Vec<Hue>>,
    side: Option<Side>,
    /// What is drawn: its hues, side and size, so that nothing is made again for nothing.
    drawn: Option<(Vec<Hue>, bool, bool, (u32, u32))>,
    pattern: Image,
    /// Puts the going sky away once it has faded.
    timer: Option<slint::Timer>,
}

thread_local! {
    static NOW: RefCell<Now> = RefCell::default();
}

/// The theme put in: Cover glass's [side], or another theme (`None`). Its sky drawn at once,
/// with no fade: only a new record fades in.
pub fn theme_is(window: &AppWindow, side: Option<Side>) {
    let off = side.is_none();
    NOW.with(|now| {
        let mut now = now.borrow_mut();
        now.side = side;
        if off {
            now.drawn = None;
            now.pattern = Image::default();
        }
    });
    if off {
        window.global::<Theme>().set_sky_pattern(Image::default());
        return;
    }
    // The theme put in again (its corners, say) has had its sky set to the exported one: the
    // cover's laid back, its picture made again only if something it is made of changed.
    draw(window, false, true);
}

/// Watches the window's size, for the beams and ribbons to be drawn to it; the timer returned
/// keeps it going while it is held.
pub fn watch(window: &AppWindow) -> slint::Timer {
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
        if let Some(window) = weak.upgrade() {
            resized(&window);
        }
    });
    timer
}

/// The cover playing read as [hues] (none for a song without one: the last record's sky stays).
pub fn cover_is(window: &AppWindow, hues: Option<Vec<Hue>>) {
    let Some(hues) = hues else { return };
    NOW.with(|now| now.borrow_mut().cover = Some(hues));
    draw(window, true, false);
}

/// The window's size may have changed: the beams and ribbons drawn again to it.
pub fn resized(window: &AppWindow) {
    draw(window, false, false);
}

/// The sky as it stands drawn into the window: its mesh as the sky's layers, its beams and
/// ribbons as a picture over them; [fades], the one there was fading away over the new.
fn draw(window: &AppWindow, fades: bool, again: bool) {
    let size = window.window().size();
    let density = window.window().scale_factor();
    NOW.with(|cell| {
        let mut now = cell.borrow_mut();
        let Some(side) = now.side.as_ref() else { return };
        let (day, plain, id) = (side.day, side.plain, side.id.clone());
        let cover = now.cover.clone();
        let hues = now.kept.hues_for(cover);
        let key = (hues.clone(), day, plain, (size.width, size.height));
        let same = now.drawn.as_ref() == Some(&key);
        if same && !again {
            return;
        }
        let new_sky = now.drawn.as_ref().is_none_or(|(was, d, p, _)| *was != hues || *d != day || *p != plain);
        let Some(side) = now.side.as_ref() else { return };
        let sky = if plain { plain_sky_of(&hues, day, &side.palette) } else { cover_sky_of(&hues, day) };
        let pattern = if same {
            now.pattern.clone()
        } else if sky.pattern.beams.is_empty() && sky.pattern.ribbons.is_empty() || size.width == 0 || size.height == 0 {
            Image::default()
        } else {
            pattern_pixels(&sky.pattern, size.width, size.height, density)
                .map(|pixels| Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, size.width, size.height)))
                .unwrap_or_default()
        };
        let g = window.global::<Theme>();
        // The sky there was, over the new one, fading away (ChangingSky); held still, just gone.
        if fades && new_sky && now.drawn.is_some() && !window.global::<Motion>().get_still() {
            g.set_going_sky(g.get_sky());
            g.set_going_pattern(now.pattern.clone());
            g.set_sky_going(true);
            let weak = window.as_weak();
            let timer = slint::Timer::default();
            // Let go of a moment after it is shown, for its leaving to be animated.
            timer.start(slint::TimerMode::SingleShot, Duration::from_millis(30), move || {
                let Some(window) = weak.upgrade() else { return };
                window.global::<Theme>().set_sky_going(false);
                let weak = window.as_weak();
                slint::Timer::single_shot(CHANGE + Duration::from_millis(50), move || {
                    let Some(window) = weak.upgrade() else { return };
                    let g = window.global::<Theme>();
                    if !g.get_sky_going() {
                        g.set_going_sky(Default::default());
                        g.set_going_pattern(Image::default());
                    }
                });
            });
            now.timer = Some(timer);
        }
        g.set_sky(crate::theme::layers_of(&id, &sky.backdrop));
        g.set_sky_pattern(pattern.clone());
        now.pattern = pattern;
        now.drawn = Some(key);
    });
}
