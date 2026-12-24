//! The bar of what is playing answering the pointer as the phone's answers a finger (MiniSwipe in
//! mini-player.slint): pressed on its song and dragged sideways past the phone's claim, it is
//! the strip of songs (strip.rs), following the pointer and, let go, going on to the song
//! uncovered or springing back (spring.rs); or a pull through the song or of the volume
//! (pull.rs), shown in place of the line under the name as it goes. What is not dragged that far
//! is a click, which opens the player, or nothing. The wheel over the bar is the desktop's twin
//! of the pull where the pull is through the song or for the volume, a notch a jump or a step;
//! where it brings in another song the wheel is left to nothing, the phone having no such turn.
//! What a pull does to what plays goes through [Doing], the player's (playing.rs) or a test's.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::ComponentHandle;

use super::pull::{FADE_MS, LINGER_MS, Pull, Pulling};
use super::spring::{self, Spring};
use super::strip::{self, Pace, Queue, Release};
use super::Swipe;
use crate::{AppWindow, MiniSwipe, Song};

/// How far the wheel turns for one notch, as Slint is told it (a line of the wheel is 60).
const NOTCH: f64 = 60.;

/// What the bar's pulls do to what plays.
pub struct Doing {
    /// On to the song at a place in the queue, as the strip's own idea of it: by its place, not
    /// as Previous goes back (which starts a song again a few seconds in).
    pub go: Box<dyn Fn(&AppWindow, usize)>,
    /// To a place in the song, in seconds.
    pub seek: Box<dyn Fn(&AppWindow, f64)>,
    /// Where the song is and how long it is, in seconds.
    pub place: Box<dyn Fn(&AppWindow) -> (f64, f64)>,
    /// The volume's step and how many there are; set to a step.
    pub volume: Box<dyn Fn() -> (u32, u32)>,
    pub set_volume: Box<dyn Fn(u32)>,
    /// The player's jump on or back, a notch of the wheel through the song.
    pub jump: Box<dyn Fn(&AppWindow, bool)>,
}

/// A press on the strip under way.
struct Press {
    /// Where it went down, along the bar and down it.
    from: (f64, f64),
    /// A card's width, the strip's; the bar's.
    card: f64,
    bar: f64,
    /// Where the strip was when it was taken, mid-spring perhaps.
    base: f64,
    /// Whose it has become, once it has gone far enough sideways: none until then.
    claimed: Option<Claim>,
    pace: Pace,
}

enum Claim {
    Strip,
    Pull(Pull),
}

struct Bar {
    doing: Rc<Doing>,
    does: Swipe,
    queue: Queue,
    press: Option<Press>,
    /// The place in the queue a swipe went to, until the player is seen there: the strip's own
    /// idea of where it is, which a report of that place does not move it from.
    asked: Option<usize>,
    /// Which spring and which saying of a pull is the latest: a timer for an older one does nothing.
    springs: i32,
    sayings: u64,
    /// The wheel's way not yet come to a notch.
    wheel: f64,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    /// The spring under way, by its number, and when it was let go: apart from [BAR], since it
    /// is asked for at every frame while Slint draws.
    static SPRING: Cell<Option<(i32, Spring)>> = const { Cell::new(None) };
}

fn with_bar<T>(work: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BAR.with(|bar| bar.borrow_mut().as_mut().map(work))
}

/// The bar answering the pointer, doing what it does through the player.
pub fn connect(window: &AppWindow) {
    crate::audio::volume::load();
    attach(
        window,
        Doing {
            go: Box::new(|window, at| crate::playing::swiped_to(window, at)),
            seek: Box::new(|window, at| window.invoke_seek(at as f32)),
            place: Box::new(|window| (f64::from(window.get_position()), f64::from(window.get_duration()))),
            volume: Box::new(|| (crate::audio::volume::step(), crate::audio::volume::STEPS)),
            set_volume: Box::new(crate::audio::volume::set),
            jump: Box::new(|window, forward| window.invoke_jump(forward)),
        },
        Swipe::chosen(),
    );
}

/// The bar answering the pointer, doing what it does through [doing], a pull doing [does].
pub fn attach(window: &AppWindow, doing: Doing, does: Swipe) {
    BAR.with(|bar| {
        *bar.borrow_mut() = Some(Bar {
            doing: Rc::new(doing),
            does,
            queue: Queue { centre: None, count: 0, round: false },
            press: None,
            asked: None,
            springs: 0,
            sayings: 0,
            wheel: 0.,
        })
    });
    let swipe = window.global::<MiniSwipe>();
    swipe.set_fade(FADE_MS as i64);
    swipe.set_does(does.index());
    swipe.on_spring_at(|number, ms| {
        SPRING.with(|spring| match spring.get() {
            Some((at, spring)) if at == number => spring.place(ms.max(0) as u64) as f32,
            _ => 0.,
        })
    });
    let weak = window.as_weak();
    swipe.on_pressed(move |x, y, ms, card, bar| {
        if let Some(window) = weak.upgrade() {
            pressed(&window, (f64::from(x), f64::from(y)), ms, f64::from(card), f64::from(bar));
        }
    });
    let weak = window.as_weak();
    swipe.on_dragged(move |x, y, ms| {
        if let Some(window) = weak.upgrade() {
            dragged(&window, f64::from(x), f64::from(y), ms);
        }
    });
    let weak = window.as_weak();
    swipe.on_let_go(move |x, _y, ms| {
        if let Some(window) = weak.upgrade() {
            let_go(&window, f64::from(x), ms);
        }
    });
    let weak = window.as_weak();
    swipe.on_wheeled(move |delta| {
        if let Some(window) = weak.upgrade() {
            wheeled(&window, f64::from(delta));
        }
    });
}

/// Settings › Mini player chose what a pull does.
pub fn swipe_changed(window: &AppWindow) {
    pull_does(window, Swipe::chosen());
}

/// A pull doing [does] from now on.
pub fn pull_does(window: &AppWindow, does: Swipe) {
    with_bar(|bar| bar.does = does);
    window.global::<MiniSwipe>().set_does(does.index());
}

/// The queue round the song shown, and the songs either side of it with the line under each
/// name (none where there is nothing that way): as the player has them now. A song the strip
/// was not sent to is the player moving on by itself (a song ended, a button, the media keys),
/// and the strip is put on it where it stands, the spring called off; the song a swipe went to
/// is the strip's already.
pub fn queue_is(window: &AppWindow, queue: Queue, before: Option<(Song, String)>, after: Option<(Song, String)>) {
    let adopt = with_bar(|bar| {
        let moved = bar.queue.centre != queue.centre && bar.asked != queue.centre;
        if bar.asked == queue.centre {
            bar.asked = None;
        }
        bar.queue = queue;
        if moved {
            bar.asked = None;
            bar.springs += 1;
        }
        moved
    })
    .unwrap_or(false);
    let swipe = window.global::<MiniSwipe>();
    if adopt {
        SPRING.with(|spring| spring.set(None));
        swipe.set_springing(false);
        swipe.set_held(0.);
    }
    swipe.set_has_before(before.is_some());
    swipe.set_has_after(after.is_some());
    let (song, second) = before.unwrap_or_default();
    swipe.set_before(song);
    swipe.set_before_second(second.into());
    let (song, second) = after.unwrap_or_default();
    swipe.set_after(song);
    swipe.set_after_second(second.into());
}

/// Where the strip is now: where it is held, or where its spring has it at [ms].
fn strip_at(window: &AppWindow, ms: i64) -> f64 {
    let swipe = window.global::<MiniSwipe>();
    if !swipe.get_springing() {
        return f64::from(swipe.get_held());
    }
    let since = ms - swipe.get_sprung();
    SPRING.with(|spring| spring.get().map_or(0., |(_, spring)| spring.place(since.max(0) as u64)))
}

fn pressed(window: &AppWindow, from: (f64, f64), ms: i64, card: f64, bar: f64) {
    // Taken again before what the last pull said has gone: it stays, wholly seen.
    stay(window);
    // Carried on from wherever the spring had got to, rather than snapped back to the middle.
    let base = strip_at(window, ms);
    with_bar(|state| {
        state.springs += 1;
        let mut pace = Pace::default();
        pace.at(ms as f64, from.0);
        state.press = Some(Press { from, card, bar, base, claimed: None, pace });
    });
    SPRING.with(|spring| spring.set(None));
    let swipe = window.global::<MiniSwipe>();
    swipe.set_springing(false);
    swipe.set_held(base as f32);
}

/// What a move of the pointer comes to, done once the bar's state is let go of.
enum Then {
    Nothing,
    Held(f64),
    /// A pull shown, the volume set to a step first where it moved to one.
    Shown(Pull, Option<u32>),
}

fn dragged(window: &AppWindow, x: f64, y: f64, ms: i64) {
    let Some(doing) = with_bar(|bar| bar.doing.clone()) else { return };
    // A pull through the song or of the volume begins from where the song or the volume is.
    let place = (doing.place)(window);
    let volume = (doing.volume)();
    let then = with_bar(|bar| {
        let does = bar.does;
        let queue = bar.queue;
        let Some(press) = bar.press.as_mut() else { return Then::Nothing };
        press.pace.at(ms as f64, x);
        let (dx, dy) = (x - press.from.0, y - press.from.1);
        if press.claimed.is_none() {
            press.claimed = match does {
                Swipe::Track if strip::claims(dx, dy, press.card, true) => Some(Claim::Strip),
                Swipe::Seek if strip::claims(dx, dy, 1., true) => Some(Claim::Pull(Pull::seek(place.0, place.1, 0., press.bar))),
                Swipe::Volume if strip::claims(dx, dy, 1., true) => Some(Claim::Pull(Pull::volume(volume.0, volume.1, press.card))),
                _ => None,
            };
        }
        match press.claimed.as_mut() {
            None => Then::Nothing,
            Some(Claim::Strip) => Then::Held(strip::follow(press.base, dx, press.card, queue)),
            Some(Claim::Pull(pull)) => {
                let step = pull.moved(dx, x);
                Then::Shown(pull.clone(), step)
            }
        }
    })
    .unwrap_or(Then::Nothing);
    match then {
        Then::Nothing => {}
        Then::Held(at) => window.global::<MiniSwipe>().set_held(at as f32),
        Then::Shown(pull, step) => {
            if let Some(step) = step {
                (doing.set_volume)(step);
            }
            show(window, &pull, pull.shown());
        }
    }
}

fn let_go(window: &AppWindow, x: f64, ms: i64) {
    let Some((doing, press, queue)) = with_bar(|bar| bar.press.take().map(|press| (bar.doing.clone(), press, bar.queue))).flatten() else { return };
    let Press { card, claimed, mut pace, .. } = press;
    // A press stays what a pull said (`stay`); let go without a pull of its own, it must still go,
    // or it stands for good: a wheel's jump said, then a press of the bar within its second, and
    // the bar showed that time and place, still, until the app was opened again.
    if !matches!(claimed, Some(Claim::Pull(_))) && window.global::<MiniSwipe>().get_pulled() {
        let_go_of_saying(window);
    }
    match claimed {
        None => {}
        Some(Claim::Pull(pull)) => {
            if pull.does == Pulling::Seek && pull.most > 0. {
                (doing.seek)(window, pull.at);
            }
            let_go_of_saying(window);
        }
        Some(Claim::Strip) => {
            let total = f64::from(window.global::<MiniSwipe>().get_held());
            match strip::release(total, card, pace.now(ms as f64, x), queue) {
                Release::Stay => {}
                Release::Back { velocity } => spring_home(window, spring::BACK, total, velocity, ms),
                Release::Go { to, nudge, velocity } => {
                    with_bar(|bar| bar.asked = Some(to));
                    // The cards move one place as the song is changed; the strip put back by a
                    // card the other way in the same breath, nothing seems to have moved, and
                    // the spring from there is the whole of what is seen.
                    (doing.go)(window, to);
                    spring_home(window, spring::ON, total + nudge * card, velocity, ms);
                }
            }
        }
    }
}

/// The strip let go at [from], springing home on the spring of [bounciness] at [velocity],
/// begun at [ms]; at rest, it is simply home.
fn spring_home(window: &AppWindow, bounciness: f64, from: f64, velocity: f64, ms: i64) {
    // Held still, simply home (TrackStrip's unlessStill), any spring under way called off.
    if crate::look::still() {
        with_bar(|bar| bar.springs += 1);
        SPRING.with(|kept| kept.set(None));
        let swipe = window.global::<MiniSwipe>();
        swipe.set_held(0.);
        swipe.set_springing(false);
        return;
    }
    let spring = Spring::new(bounciness, from, velocity);
    let Some(number) = with_bar(|bar| {
        bar.springs += 1;
        bar.springs
    }) else {
        return;
    };
    SPRING.with(|kept| kept.set(Some((number, spring))));
    let swipe = window.global::<MiniSwipe>();
    swipe.set_held(0.);
    swipe.set_spring(number);
    swipe.set_sprung(ms);
    swipe.set_springing(true);
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(spring.rest_ms()), move || {
        let Some(window) = weak.upgrade() else { return };
        if with_bar(|bar| bar.springs == number) == Some(true) {
            SPRING.with(|kept| kept.set(None));
            window.global::<MiniSwipe>().set_springing(false);
        }
    });
}

/// What a pull is at said in place of the line under the name, and how far along the line.
fn show(window: &AppWindow, pull: &Pull, value: f64) {
    let volume = crate::next::pages::words().mini.volume;
    let swipe = window.global::<MiniSwipe>();
    swipe.set_pulled(true);
    swipe.set_pulled_share(pull.share(value) as f32);
    swipe.set_pulled_said(pull.said(value, &volume, &crate::words::format::now_format()).into());
}

/// What a pull said, kept wholly seen: a pull begun again before it has gone.
fn stay(window: &AppWindow) {
    with_bar(|bar| bar.sayings += 1);
    window.global::<MiniSwipe>().set_seen(1.);
}

/// What a pull said stays a second once let go, then fades, and the line it stood in for comes
/// back in its place.
fn let_go_of_saying(window: &AppWindow) {
    let Some(saying) = with_bar(|bar| {
        bar.sayings += 1;
        bar.sayings
    }) else {
        return;
    };
    let latest = move || with_bar(|bar| bar.sayings == saying) == Some(true);
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(LINGER_MS), move || {
        let Some(window) = weak.upgrade() else { return };
        if !latest() {
            return;
        }
        window.global::<MiniSwipe>().set_seen(0.);
        let weak = window.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(FADE_MS), move || {
            let Some(window) = weak.upgrade() else { return };
            if latest() {
                let swipe = window.global::<MiniSwipe>();
                swipe.set_pulled(false);
                swipe.set_seen(1.);
            }
        });
    });
}

/// The wheel turned over the bar [delta] (up is more): a notch a jump through the song or a
/// step of the volume, shown as a pull is and let go of at once.
fn wheeled(window: &AppWindow, delta: f64) {
    let Some((doing, does, notches)) = with_bar(|bar| {
        if !matches!(bar.does, Swipe::Seek | Swipe::Volume) {
            return (bar.doing.clone(), bar.does, 0);
        }
        bar.wheel += delta;
        let notches = (bar.wheel / NOTCH).trunc();
        bar.wheel -= notches * NOTCH;
        (bar.doing.clone(), bar.does, notches as i64)
    }) else {
        return;
    };
    if notches == 0 {
        return;
    }
    match does {
        Swipe::Seek => {
            for _ in 0..notches.unsigned_abs() {
                (doing.jump)(window, notches > 0);
            }
            said_place(window);
        }
        Swipe::Volume => {
            let (step, steps) = (doing.volume)();
            volume_by(window, (i64::from(step) + notches).clamp(0, i64::from(steps)) as u32);
        }
        Swipe::Nothing | Swipe::Track => {}
    }
}

/// The volume set to [to] (a step) and said on the bar as the wheel says it, a second and gone:
/// the wheel's notch, a key (keys.rs).
pub fn volume_by(window: &AppWindow, to: u32) {
    let Some(doing) = with_bar(|bar| bar.doing.clone()) else { return };
    let (step, steps) = (doing.volume)();
    stay(window);
    if to != step {
        (doing.set_volume)(to);
    }
    show(window, &Pull::volume(to, steps, 0.), f64::from(to));
    let_go_of_saying(window);
}

/// Where the song is said on the bar as the wheel says it, a second and gone: after a jump by
/// the wheel or a key (keys.rs).
pub fn said_place(window: &AppWindow) {
    let Some(doing) = with_bar(|bar| bar.doing.clone()) else { return };
    stay(window);
    let (at, most) = (doing.place)(window);
    show(window, &Pull::seek(at, most, 0., 0.), at);
    let_go_of_saying(window);
}

/// JUKEBOX_MINI_SHIFT=<points> draws the strip held that far from its middle (less than nought
/// towards the song after), for a picture of the bar mid-pull; JUKEBOX_MINI_SAID=<words> as a
/// pull through the song or of the volume says them, half way along. With made-up songs
/// (JUKEBOX_PLACEHOLDER), the first three are the song shown and the two either side of it.
pub fn when_asked(window: &AppWindow) {
    use slint::Model;
    let shift = std::env::var("JUKEBOX_MINI_SHIFT").ok().and_then(|shift| shift.parse::<f32>().ok());
    let said = std::env::var("JUKEBOX_MINI_SAID").ok();
    if shift.is_none() && said.is_none() {
        return;
    }
    let swipe = window.global::<MiniSwipe>();
    if std::env::var_os("JUKEBOX_PLACEHOLDER").is_some() {
        let songs = window.get_songs();
        if let (Some(before), Some(now), Some(after)) = (songs.row_data(0), songs.row_data(1), songs.row_data(2)) {
            let second = |song: &Song| song.artist.to_string();
            queue_is(window, Queue { centre: Some(1), count: 3, round: false }, Some((before.clone(), second(&before))), Some((after.clone(), second(&after))));
            window.global::<crate::MiniLook>().set_second(now.artist.clone());
            window.set_now(now);
        }
    }
    if let Some(shift) = shift {
        swipe.set_held(shift);
    }
    if let Some(said) = said {
        swipe.set_pulled(true);
        swipe.set_pulled_share(0.5);
        swipe.set_pulled_said(said.into());
    }
}
