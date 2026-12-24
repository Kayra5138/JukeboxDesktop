//! The window's side of what the player's buttons do when pressed again and again (Fun,
//! ui/fun.slint): the presses counted into runs, what each lets go worked out
//! (jukebox_logic::fun), put in the layer over the window and let go of once landed; how hard
//! shuffle shakes the player; the record repeat spins, stepped here.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub use jukebox_logic::fun::*;
use slint::{Color, ComponentHandle, Model, VecModel};

use crate::{AppWindow, Fun, HeartFlight, Motion, WordFlight};

#[derive(Default)]
struct Sky {
    heart: Run,
    shuffle: Run,
    repeat: Run,
    lyrics: Run,
    /// The hearts in the air, and each one's key, in the same order.
    hearts: Rc<VecModel<HeartFlight>>,
    keys: Vec<String>,
    /// The words in the air, and each one's key, in the same order.
    words: Rc<VecModel<WordFlight>>,
    word_keys: Vec<String>,
    /// The record repeat spins and, at the height of a run, the player; stepped while they turn.
    record: Spinner,
    screen: Spinner,
    turning: Option<slint::Timer>,
    /// Which run of repeat or lyrics presses the last let-go belongs to, for what ends it later.
    repeat_press: u64,
    lyrics_press: u64,
}

thread_local! {
    static SKY: RefCell<Sky> = RefCell::new(Sky::default());
}

pub fn attach(window: &AppWindow) {
    let (hearts, words) = SKY.with(|sky| (sky.borrow().hearts.clone(), sky.borrow().words.clone()));
    window.global::<Fun>().set_hearts(hearts.into());
    window.global::<Fun>().set_words(words.into());
    let weak = window.as_weak();
    window.global::<Fun>().on_shuffle_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        shuffle_pressed(&window, at);
    });
    let weak = window.as_weak();
    window.global::<Fun>().on_repeat_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        repeat_pressed(&window, at);
    });
    let weak = window.as_weak();
    window.global::<Fun>().on_lyrics_pressed(move |x, y, at| {
        let Some(window) = weak.upgrade() else { return };
        lyrics_pressed(&window, x, y, at);
    });
    let weak = window.as_weak();
    window.global::<Fun>().on_heart_pressed(move |x, y, reach, filling, at| {
        let Some(window) = weak.upgrade() else { return };
        heart_pressed(&window, x, y, reach, filling, at);
    });
}

/// A press of the heart: every press is one of a run; one that empties it lets nothing go unless
/// it is one of a run, and held still nothing goes at all (the heart filling in is already the
/// whole of what the press says).
fn heart_pressed(window: &AppWindow, x: f32, y: f32, reach: f32, filling: bool, now: i64) {
    let run = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        sky.heart = pressed(sky.heart, now);
        sky.heart
    });
    if window.global::<Motion>().get_still() || (!filling && run.count < 2) {
        return;
    }
    let size = window.window().size().to_logical(window.window().scale_factor());
    let flights = flights_of(run, &mut crate::lists::smart::coin());
    SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        for flight in flights {
            let colour = colour_of(&flight);
            let (place_x, place_y) = flight.at.unwrap_or_default();
            let landing = Duration::from_millis((flight.wait + flight.ms) as u64 + 50);
            sky.hearts.push(HeartFlight {
                origin_x: x,
                origin_y: y,
                reach,
                size: flight.size as f32,
                drift: flight.drift as f32,
                rise: flight.rise as f32,
                turn: flight.turn as f32,
                ms: flight.ms as f32,
                wait: flight.wait as f32,
                swell: flight.swell,
                placed: flight.at.is_some(),
                place_x: place_x as f32 * size.width,
                place_y: place_y as f32 * size.height,
                spark: flight.spark,
                accent: colour.is_none(),
                colour: colour.map_or(Color::default(), |(h, s, l)| hsl(h, s, l)),
            });
            sky.keys.push(flight.key.clone());
            slint::Timer::single_shot(landing, move || landed(&flight.key));
        }
        // A longer run lets the oldest go.
        while sky.keys.len() > MOST_AT_ONCE {
            sky.keys.remove(0);
            sky.hearts.remove(0);
        }
    });
}

/// The heart [key] has landed: let go of, the others drawn on as they are.
fn landed(key: &str) {
    SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        if let Some(at) = sky.keys.iter().position(|k| k == key) {
            sky.keys.remove(at);
            if at < sky.hearts.row_count() {
                sky.hearts.remove(at);
            }
        }
    });
}

/// A press of shuffle: the button turns the more, and the player shakes the harder, the further
/// into a run it is; at its height the songs are thrown all over and put back.
fn shuffle_pressed(window: &AppWindow, now: i64) {
    let run = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        sky.shuffle = pressed(sky.shuffle, now);
        sky.shuffle
    });
    let mood = mood_of(run);
    let fun = window.global::<Fun>();
    let (queue, screen) = shake(mood);
    fun.set_turns(shuffle_turns(mood));
    fun.set_deal_step(mood.step());
    fun.set_queue_shake(queue as f32);
    fun.set_screen_shake(screen as f32);
    fun.set_dealt(fun.get_dealt() + 1);
    if mood == Mood::Glory && !window.global::<Motion>().get_still() {
        fun.set_scattered(fun.get_scattered() + 1);
    }
}

/// A press of repeat: the button turns one way and the other, the further into a run the
/// further; from a flurry on the cover becomes a record spinning the faster for every press and
/// running down when they stop, and at the height of a run the whole player turns round.
fn repeat_pressed(window: &AppWindow, now: i64) {
    let run = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        sky.repeat = pressed(sky.repeat, now);
        sky.repeat
    });
    let mood = mood_of(run);
    let fun = window.global::<Fun>();
    let (turned, upright) = repeat_turn(run.count, mood);
    fun.set_repeat_turned(turned as f32);
    fun.set_repeat_upright(upright as f32);
    if mood == Mood::One || window.global::<Motion>().get_still() {
        return;
    }
    fun.set_vinyl(true);
    let press = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        sky.record.kick(repeat_turns(mood).1);
        if mood == Mood::Glory {
            sky.screen.kick(0.35);
        }
        sky.repeat_press += 1;
        sky.repeat_press
    });
    turn_on(window);
    // However the running down goes, the record is a cover again and the player upright a while
    // after the last press.
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(RECORD_LIMIT_MS), move || {
        let Some(window) = weak.upgrade() else { return };
        let last = SKY.with(|sky| {
            let mut sky = sky.borrow_mut();
            let last = sky.repeat_press == press;
            if last {
                sky.record.stop();
                sky.screen.stop();
                sky.turning = None;
            }
            last
        });
        if last {
            let fun = window.global::<Fun>();
            fun.set_record(0.0);
            fun.set_screen_round(0.0);
            fun.set_vinyl(false);
        }
    });
}

/// The record and the player stepped on while either turns (a frame's worth at a time, the
/// time gone by measured), and once both are at rest the cover a cover again a moment after.
fn turn_on(window: &AppWindow) {
    if SKY.with(|sky| sky.borrow().turning.is_some()) {
        return;
    }
    let timer = slint::Timer::default();
    let weak = window.as_weak();
    let last = std::cell::Cell::new(std::time::Instant::now());
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(window) = weak.upgrade() else { return };
        let now = std::time::Instant::now();
        let ms = (now - last.replace(now)).as_secs_f64() * 1000.0;
        let (record, screen, still) = SKY.with(|sky| {
            let mut sky = sky.borrow_mut();
            let record = sky.record.turning() && sky.record.step(ms);
            let screen = sky.screen.turning() && sky.screen.step(ms);
            (sky.record.angle, sky.screen.angle, !record && !screen)
        });
        let fun = window.global::<Fun>();
        fun.set_record(record.rem_euclid(1.0) as f32);
        fun.set_screen_round(screen.rem_euclid(1.0) as f32);
        if still {
            // Stopped from inside its own tick: let go of once the tick is over, unless a press
            // has set them turning again since.
            slint::Timer::single_shot(Duration::ZERO, || {
                let timer = SKY.with(|sky| {
                    let mut sky = sky.borrow_mut();
                    if sky.record.turning() || sky.screen.turning() { None } else { sky.turning.take() }
                });
                drop(timer);
            });
            let weak = window.as_weak();
            slint::Timer::single_shot(Duration::from_millis(400), move || {
                let Some(window) = weak.upgrade() else { return };
                if SKY.with(|sky| sky.borrow().turning.is_none()) {
                    window.global::<Fun>().set_vinyl(false);
                }
            });
        }
    });
    SKY.with(|sky| sky.borrow_mut().turning = Some(timer));
}

/// A press of the lyrics button: from a flurry on, words of the song rise off it, from a storm
/// on the song's name waves for as long as the run goes on and a little after, and at the height
/// of a run lines of the song fall over the window. [x] and [y] are the middle of its top.
fn lyrics_pressed(window: &AppWindow, x: f32, y: f32, now: i64) {
    let run = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        sky.lyrics = pressed(sky.lyrics, now);
        sky.lyrics
    });
    let mood = mood_of(run);
    if mood == Mood::One || window.global::<Motion>().get_still() {
        return;
    }
    let Some(track) = crate::playing::current_track() else { return };
    // The words last read for this song: closed again by the very press that let these go, they
    // are not read now.
    let known = crate::lyrics::heard(&track.id);
    let words = words_of(known.as_ref(), &track.title, track.artist.as_deref());
    let lines = lines_of(known.as_ref());
    let flying = flying_of(run, &words, &lines, &mut crate::lists::smart::coin());
    let press = SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        let room = room_for(sky.word_keys.len(), flying.len());
        for word in flying.into_iter().take(room) {
            let landing = Duration::from_millis((word.wait + word.ms) as u64 + 50);
            sky.words.push(WordFlight {
                // From a little left of the button's middle and above it, as the phone's do.
                origin_x: x - 20.0,
                origin_y: y - 10.0,
                text: word.text.as_str().into(),
                falls: word.falls,
                x: word.x as f32,
                size: word.size as f32,
                turn: word.turn as f32,
                ms: word.ms as f32,
                wait: word.wait as f32,
            });
            sky.word_keys.push(word.key.clone());
            slint::Timer::single_shot(landing, move || word_landed(&word.key));
        }
        sky.lyrics_press += 1;
        sky.lyrics_press
    });
    if mood == Mood::Flurry {
        return;
    }
    let fun = window.global::<Fun>();
    if !fun.get_waving() {
        fun.set_wave_letters(slint::ModelRc::new(VecModel::from(wave_letters(&track.title))));
    }
    fun.set_waving(true);
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(1800), move || {
        let Some(window) = weak.upgrade() else { return };
        if SKY.with(|sky| sky.borrow().lyrics_press == press) {
            window.global::<Fun>().set_waving(false);
        }
    });
}

/// The most letters the waving name shows on a line (the phone's LONGEST_WAVE).
const LONGEST_WAVE: usize = 30;

/// The letters of a waving name: as much of it as a line holds, a stop where it is cut.
fn wave_letters(title: &str) -> Vec<slint::SharedString> {
    let all: Vec<char> = title.chars().collect();
    let shown: Vec<char> = if all.len() > LONGEST_WAVE { all[..LONGEST_WAVE - 1].iter().copied().chain(['…']).collect() } else { all };
    shown.into_iter().map(|letter| letter.to_string().into()).collect()
}

/// The word [key] has landed: let go of, the others drawn on as they are.
fn word_landed(key: &str) {
    SKY.with(|sky| {
        let mut sky = sky.borrow_mut();
        if let Some(at) = sky.word_keys.iter().position(|k| k == key) {
            sky.word_keys.remove(at);
            if at < sky.words.row_count() {
                sky.words.remove(at);
            }
        }
    });
}

/// CSS's hsl(): hue in degrees, saturation and lightness as shares.
fn hsl(hue: f64, saturation: f64, lightness: f64) -> Color {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let part = (hue / 60.0).rem_euclid(6.0);
    let second = chroma * (1.0 - (part % 2.0 - 1.0).abs());
    let (r, g, b) = match part as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = lightness - chroma / 2.0;
    let byte = |v: f64| ((v + lift) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::from_rgb_u8(byte(r), byte(g), byte(b))
}

#[cfg(test)]
mod tests {
    use super::hsl;
    use slint::Color;

    #[test]
    fn hsl_is_read_as_css_reads_it() {
        assert_eq!(hsl(0.0, 1.0, 0.5), Color::from_rgb_u8(255, 0, 0));
        assert_eq!(hsl(120.0, 1.0, 0.5), Color::from_rgb_u8(0, 255, 0));
        assert_eq!(hsl(240.0, 1.0, 0.25), Color::from_rgb_u8(0, 0, 128));
        assert_eq!(hsl(0.0, 0.0, 1.0), Color::from_rgb_u8(255, 255, 255));
    }
}
