//! The card that trims a song (the phone's TrimCard, ui/trim.slint), asked for from its menu:
//! where the song starts and where it ends, chosen by ear. An end is heard as it is moved, along
//! the whole song or on the near view, by the buttons or the arrow keys; or the song is played and
//! an end put where it has got to (`trim::ear`, `trim::reader`). The silence at both is found and
//! proposed, and nothing kept until Save. And the trims in use read again wherever something else
//! wrote them (`read_again`), for the player and the rows to go by.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::library::Track;
use crate::trim::ear::Ear;
use crate::trim::reader::{End, Reader};
use crate::trim::shape::Shape;
use crate::trim::wave::{View, wave};
use crate::trim::{self, LEAST_MS, Trim};
use crate::{AppWindow, TrimBars, TrimEnds, Trimming, db, places, playing, songs};

/// How much of the song the near view shows, and how far one press of − or + moves an end
/// (TrimCard.tsx).
const NEAR_MS: f64 = 8_000.;
const STEP_MS: i64 = 100;
/// Where the song is played from by the button while its finish is being chosen: this long before it.
const BEFORE_END_MS: i64 = 5_000;
/// How far the pointer goes, away from an end, before it is a drag and not a click.
const SLACK: f32 = 6.;
/// How often the card looks at where what is heard has got to.
const LOOK: Duration = Duration::from_millis(16);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    title: String,
    start: String,
    end: String,
    start_earlier: String,
    start_later: String,
    end_earlier: String,
    end_later: String,
    start_here: String,
    end_here: String,
    play: String,
    stop: String,
    find_silence: String,
    no_silence: String,
    reset: String,
    plays: String,
    note: String,
}

fn words() -> std::sync::Arc<Words> {
    crate::words::part("trim")
}

/// The pointer on one of the views: where it went down, and once it has hold of an end, where
/// that end was then.
struct Pointer {
    x: f32,
    place: i64,
    holds: Option<i64>,
}

/// The song on the card, where its two ends are and which of them is being chosen.
struct Card {
    track: Track,
    duration_ms: i64,
    ends: [i64; 2],
    chosen: usize,
    shape: Option<Shape>,
    ear: Ear,
    pointer: Option<Pointer>,
    /// How much of the song was read when it was last drawn.
    drawn: usize,
}

impl Card {
    /// The two ends as what is heard goes by them.
    fn heard_ends(&self) -> (f64, f64) {
        (self.ends[0] as f64, self.ends[1] as f64)
    }

    fn end(&self) -> End {
        if self.chosen == 0 { End::Start } else { End::Finish }
    }

    /// [end] put at [to], or as near as the other lets it, and chosen.
    fn put(&mut self, end: usize, to: i64) {
        self.chosen = end;
        self.ends = moved(self.ends, end, to, self.duration_ms);
    }

    /// Does [what] with the two ends to what is heard, the app's own player giving way to it.
    fn hear(&self, what: impl FnOnce(&mut Reader, f64, f64)) {
        let (from, to) = self.heard_ends();
        self.ear.hear(|reader| what(reader, from, to));
    }

    fn hold(&self) {
        let end = self.end();
        self.hear(|reader, from, to| reader.hold(end, from, to));
    }

    fn near(&self) -> View {
        View { first: self.ends[self.chosen] as f64 - NEAR_MS / 2., seen: NEAR_MS }
    }

    fn whole(&self) -> View {
        View { first: 0., seen: self.duration_ms as f64 }
    }
}

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static LOOKING: Timer = Timer::default();
}

/// The opening of the card under way: what an earlier one's song came to is not this one's.
static OPENED: AtomicU64 = AtomicU64::new(0);

fn with_card<T>(work: impl FnOnce(&mut Card) -> T) -> Option<T> {
    CARD.with(|card| card.borrow_mut().as_mut().map(work))
}

/// Minutes, seconds and a tenth: what an end is moved by.
fn clock(ms: i64) -> String {
    let tenths = (ms + 50) / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// [ends] of a song of [duration_ms] with [end] moved to [to], short of the other by the least
/// that must be left (endMoved).
fn moved(ends: [i64; 2], end: usize, to: i64, duration_ms: i64) -> [i64; 2] {
    match end {
        0 => [to.min(ends[1] - LEAST_MS).max(0), ends[1]],
        _ => [ends[0], to.max(ends[0] + LEAST_MS).min(duration_ms)],
    }
}

pub fn attach(window: &AppWindow) {
    if let Ok(shared) = db::open(&places::database()) {
        let _ = trim::read_again(&shared);
    }
    let card = window.global::<Trimming>();
    /// What one of the card's callbacks does, with the window it is on.
    macro_rules! on {
        ($callback:ident, |$window:ident $(, $given:ident)*| $work:expr) => {{
            let weak = window.as_weak();
            card.$callback(move |$($given),*| {
                if let Some(window) = weak.upgrade() {
                    let $window = &window;
                    $work;
                    shown($window);
                }
            });
        }};
    }
    on!(on_pressed, |window, near, x, wide| pressed(window, near, x, wide));
    on!(on_dragged, |window, near, x, wide| dragged(window, near, x, wide));
    on!(on_let_go, |window, cancelled| let_go(cancelled));
    on!(on_picked, |window, end| with_card(|card| card.chosen = (end as usize).min(1)));
    on!(on_stepped, |window, way| stepped(window, way));
    on!(on_toggle, |window| toggle());
    on!(on_put_here, |window| put_here(window));
    on!(on_find_silence, |window| find_silence(window));
    on!(on_reset_ends, |window| {
        with_card(|card| {
            card.ear.quietly(Reader::stop);
            card.ends = [0, card.duration_ms];
        });
        window.global::<Trimming>().set_said("".into());
    });
    let weak = window.as_weak();
    card.on_save(move || {
        if let Some(window) = weak.upgrade() {
            save(&window);
        }
    });
    card.on_closed(|| {
        OPENED.fetch_add(1, Ordering::SeqCst);
        LOOKING.with(Timer::stop);
        CARD.with(|card| card.borrow_mut().take());
    });
}

/// The card for [track], its sound read off the window's thread and drawn as it comes.
pub fn open(window: &AppWindow, track: Track) {
    let duration_ms = (track.duration_sec * 1000.).round() as i64;
    let held = trim::of(&track);
    let ends = [held.map_or(0, |trim| trim.from), held.and_then(|trim| trim.to).unwrap_or(duration_ms)];
    let said = words();
    let card = window.global::<Trimming>();
    card.set_title(said.title.as_str().into());
    card.set_song(track.title.as_str().into());
    card.set_find(said.find_silence.as_str().into());
    card.set_reset(said.reset.as_str().into());
    card.set_how(crate::words::own("trimHow").into());
    card.set_note(said.note.as_str().into());
    card.set_said("".into());
    card.set_reading(true);
    card.set_readable(false);
    // Its rows made once and written over from then on: a choice pressed is not made anew.
    card.set_choices(ModelRc::from(Rc::new(VecModel::from(vec![SharedString::default(); 2]))));
    let run = OPENED.fetch_add(1, Ordering::SeqCst) + 1;
    let weak = window.as_weak();
    let ear = Ear::open(track.path.clone(), duration_ms, !cfg!(test), move |shape| {
        let _ = weak.upgrade_in_event_loop(move |window| {
            if OPENED.load(Ordering::SeqCst) == run {
                heard_through(&window, shape);
            }
        });
    });
    CARD.with(|kept| {
        *kept.borrow_mut() = Some(Card { track, duration_ms, ends, chosen: 0, shape: None, ear, pointer: None, drawn: 0 });
    });
    shown(window);
    card.set_open(true);
    let weak = window.as_weak();
    LOOKING.with(|looking| {
        looking.start(TimerMode::Repeated, LOOK, move || {
            if let Some(window) = weak.upgrade() {
                look(&window);
            }
        });
    });
}

/// The song read from end to end: its silence there to be found, and its length as it was
/// decoded where the library had none.
fn heard_through(window: &AppWindow, shape: Option<Shape>) {
    let card = window.global::<Trimming>();
    card.set_reading(false);
    let Some(shape) = shape else { return };
    card.set_readable(true);
    with_card(|card| {
        if card.duration_ms <= 0 {
            card.duration_ms = shape.duration_ms;
            card.ends = [0, shape.duration_ms];
        }
        card.shape = Some(shape);
    });
    shown(window);
}

/// The pointer down at [x] of a view [wide]: on the near view it has hold of the chosen end, on
/// the whole song of one within reach.
fn pressed(window: &AppWindow, near: bool, x: f32, wide: f32) {
    let reach = window.global::<Trimming>().get_reach();
    let holds = with_card(|card| {
        if wide <= 0. || card.duration_ms <= 0 {
            return false;
        }
        let place = (f64::from((x / wide).clamp(0., 1.)) * card.duration_ms as f64).round() as i64;
        let away = card.ends.map(|end| (place - end).abs());
        if !near {
            card.chosen = usize::from(away[0] > away[1]);
        }
        let holds = near || away[card.chosen] as f32 / card.duration_ms as f32 * wide <= reach;
        card.pointer = Some(Pointer { x, place, holds: holds.then_some(card.ends[card.chosen]) });
        holds
    });
    if holds == Some(true) {
        window.global::<Trimming>().set_said("".into());
        playing::give_speaker();
        with_card(|card| card.hold());
    }
}

/// The pointer moved to [x] with the button down: the end it has hold of by as far as it went,
/// the song under it on the near view and so the other way.
fn dragged(window: &AppWindow, near: bool, x: f32, wide: f32) {
    let taken = with_card(|card| {
        let end = card.ends[card.chosen];
        let pointer = card.pointer.as_mut()?;
        let gone = x - pointer.x;
        let taken = pointer.holds.is_none();
        if taken && gone.abs() < SLACK {
            return None;
        }
        let from = *pointer.holds.get_or_insert(end);
        let each = if near { -NEAR_MS } else { card.duration_ms as f64 } / f64::from(wide);
        card.put(card.chosen, from + (f64::from(gone) * each).round() as i64);
        Some(taken)
    })
    .flatten();
    let Some(taken) = taken else { return };
    if taken {
        window.global::<Trimming>().set_said("".into());
        playing::give_speaker();
    }
    with_card(|card| card.hold());
}

/// The pointer let go of: the end it held is heard as it was left; held by none, it was a click,
/// and the song plays from there, outside its ends as well.
fn let_go(cancelled: bool) {
    let Some(pointer) = with_card(|card| card.pointer.take()).flatten() else { return };
    if pointer.holds.is_some() {
        with_card(|card| card.ear.quietly(Reader::let_go));
    } else if !cancelled {
        play(pointer.place);
    }
}

fn play(from: i64) {
    playing::give_speaker();
    with_card(|card| {
        card.hear(|reader, start, finish| {
            reader.ends(start, finish);
            reader.play(from as f64);
        });
    });
}

fn toggle() {
    let from = with_card(|card| {
        if card.ear.busy() {
            card.ear.quietly(Reader::stop);
            return None;
        }
        Some(if card.chosen == 0 { card.ends[0] } else { card.ends[0].max(card.ends[1] - BEFORE_END_MS) })
    });
    if let Some(from) = from.flatten() {
        play(from);
    }
}

/// The chosen end heard once where it is now.
fn hear_end() {
    playing::give_speaker();
    with_card(|card| {
        let end = card.end();
        card.hear(|reader, from, to| reader.hear(end, from, to));
    });
}

fn stepped(window: &AppWindow, way: i32) {
    window.global::<Trimming>().set_said("".into());
    with_card(|card| card.put(card.chosen, card.ends[card.chosen] + i64::from(way) * STEP_MS));
    hear_end();
}

/// The chosen end put where the song has got to: ended here, it ends; started here, it plays on.
fn put_here(window: &AppWindow) {
    with_card(|card| {
        let Some(place) = card.ear.place() else { return };
        card.put(card.chosen, place.round() as i64);
        let (from, to) = card.heard_ends();
        card.ear.quietly(|reader| {
            reader.ends(from, to);
            if card.chosen == 1 {
                reader.stop();
            }
        });
        window.global::<Trimming>().set_said("".into());
    });
}

fn find_silence(window: &AppWindow) {
    let found = with_card(|card| {
        let (from, to) = card.shape.as_ref()?.ends(card.duration_ms, STEP_MS)?;
        card.ends = [from, to];
        Some(())
    });
    let found = found.flatten().is_some();
    window.global::<Trimming>().set_said(if found { String::new() } else { words().no_silence.clone() }.into());
    if found {
        hear_end();
    }
}

/// The app's own player has taken the speaker: what is heard here stops.
pub fn taken() {
    with_card(|card| card.ear.quietly(Reader::stop));
}

fn save(window: &AppWindow) {
    let Some((id, trim)) = with_card(|card| {
        let to = Some(card.ends[1]).filter(|to| *to < card.duration_ms);
        (card.track.id.clone(), Trim::of(card.ends[0], to, card.duration_ms))
    }) else {
        return;
    };
    let kept = db::open(&places::database()).and_then(|shared| trim::set(&shared, &id, trim));
    match kept {
        Ok(true) => read_again(window),
        Ok(false) => {}
        Err(error) => eprintln!("the trim of {id} could not be kept: {error}"),
    }
}

/// The trims read again after something wrote them: the rows say how long the songs play for, and
/// the player goes by them from the next start.
pub fn read_again(window: &AppWindow) {
    let Ok(changed) = db::open(&places::database()).and_then(|shared| trim::read_again(&shared)) else { return };
    if changed.is_empty() {
        return;
    }
    songs::trims_changed(&changed);
    crate::sections::ticks_changed(&changed);
    crate::sections::trims_changed();
    crate::lists::ticks_changed(&changed);
    playing::trims_changed(window, &changed);
}

/// Looked at while the card is up: more of the song read, and where what is heard has got to.
fn look(window: &AppWindow) {
    if with_card(|card| card.ear.peaks(<[f32]>::len) != card.drawn) == Some(true) {
        shown(window);
    } else {
        place_shown(window);
    }
}

fn place_shown(window: &AppWindow) {
    let card = window.global::<Trimming>();
    with_card(|now| {
        let place = now.ear.place();
        let along = |view: View| place.filter(|_| view.seen > 0.).map_or(-1., |at| ((at - view.first) / view.seen) as f32);
        card.set_whole_at(along(now.whole()));
        card.set_near_at(along(now.near()));
        let heard = now.ear.busy();
        if card.get_heard() != heard || card.get_play().is_empty() {
            let said = words();
            card.set_heard(heard);
            card.set_play(if heard { &said.stop } else { &said.play }.as_str().into());
        }
    });
}

/// The song's sound, its ends and how long it plays for, as they are now.
fn shown(window: &AppWindow) {
    let said = words();
    let card = window.global::<Trimming>();
    with_card(|now| {
        let wide = card.get_wide();
        let ends = now.heard_ends();
        let (whole, near) = (now.whole(), now.near());
        let drawn = |view: View, tall: f32| {
            let [kept, out] = now.ear.peaks(|peaks| wave(peaks, view, ends, f64::from(wide), f64::from(tall)));
            TrimBars { kept: kept.into(), out: out.into(), wide, tall }
        };
        let along = |view: View| {
            let share = |ms: f64| ((ms - view.first) / view.seen) as f32;
            TrimEnds { from: share(ends.0), to: share(ends.1) }
        };
        let read = now.ear.peaks(<[f32]>::len);
        card.set_whole_bars(drawn(whole, card.get_whole_tall()));
        card.set_near_bars(drawn(near, card.get_near_tall()));
        card.set_whole_ends(if now.duration_ms > 0 { along(whole) } else { TrimEnds { from: 0., to: 1. } });
        card.set_near_ends(along(near));
        now.drawn = read;
        let choices = card.get_choices();
        for (end, name) in [&said.start, &said.end].into_iter().enumerate() {
            use slint::Model;
            let choice = SharedString::from(format!("{name}  {}", clock(now.ends[end])));
            if choices.row_data(end).as_ref() != Some(&choice) {
                choices.set_row_data(end, choice);
            }
        }
        let (earlier, later, here) = match now.chosen {
            0 => (&said.start_earlier, &said.start_later, &said.start_here),
            _ => (&said.end_earlier, &said.end_later, &said.end_here),
        };
        card.set_chosen(now.chosen as i32);
        card.set_earlier(earlier.as_str().into());
        card.set_later(later.as_str().into());
        card.set_here(here.as_str().into());
        card.set_untouched(now.ends == [0, now.duration_ms]);
        card.set_plays(crate::words::put(&said.plays, &[("length", &clock(now.ends[1] - now.ends[0]))]).into());
    });
    place_shown(window);
}

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_backend_testing::ElementQuery;

    #[test]
    fn an_end_is_moved_no_nearer_the_other_than_a_second_nor_out_of_the_song() {
        let ends = [2_000, 9_000];
        assert_eq!(moved(ends, 0, -5, 10_000), [0, 9_000]);
        assert_eq!(moved(ends, 0, 8_900, 10_000), [8_000, 9_000]);
        assert_eq!(moved(ends, 1, 12_000, 10_000), [2_000, 10_000]);
        assert_eq!(moved(ends, 1, 100, 10_000), [2_000, 3_000]);
    }

    #[test]
    fn a_place_is_written_to_the_tenth() {
        assert_eq!([0, 940, 59_960, 61_250, 600_000].map(clock), ["0:00.0", "0:00.9", "1:00.0", "1:01.3", "10:00.0"]);
    }

    fn window() -> (AppWindow, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        crate::settings::keep_in(&folder.path().join("jukebox.db"));
        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        crate::words::show(&window);
        attach(&window);
        crate::columns::page_size(&window, 1200., 800.);
        window.show().unwrap();
        open(&window, song());
        (window, folder)
    }

    fn song() -> Track {
        Track { id: "desktop:trimmed here".into(), title: "Glass River".into(), duration_sec: 180., path: "/nonexistent/song.mp3".into(), ..Default::default() }
    }

    fn press(window: &AppWindow, label: &str) {
        let found = ElementQuery::from_root(window).match_accessible_label(label).find_all();
        found.first().unwrap_or_else(|| panic!("{label} is on the card")).mock_single_click(slint::platform::PointerEventButton::Left);
    }

    fn ends() -> [i64; 2] {
        with_card(|card| card.ends).unwrap()
    }

    /// The next [ms] of what is heard, played to nobody: where it has got to then.
    fn listen(ms: usize) -> Option<i64> {
        with_card(|card| {
            card.ear.quietly(|reader| reader.render(|_, _| 0., &mut vec![0.; ms * 48 * 2]));
            card.ear.place().map(|at| at.round() as i64)
        })
        .unwrap()
    }

    fn near(found: Option<i64>, meant: i64) {
        assert!(found.is_some_and(|found| (found - meant).abs() <= 2), "{found:?} for {meant}");
    }

    /// The card's buttons do what they are called, for the end chosen, and nothing is kept until
    /// Save.
    #[test]
    fn the_card_moves_the_ends_and_keeps_them_only_when_saved() {
        let (window, _folder) = window();
        assert_eq!(ends(), [0, 180_000]);
        for _ in 0..3 {
            press(&window, "Start a little later");
        }
        press(&window, "End  3:00.0");
        press(&window, "End a little earlier");
        assert_eq!(ends(), [300, 179_900]);
        near(listen(10), 178_410);
        assert_eq!(window.global::<Trimming>().get_plays(), "Plays for 2:59.6");
        press(&window, "Reset");
        assert_eq!(ends(), [0, 180_000]);
        assert_eq!(listen(10), None, "put back, it is not heard");
        let card = window.global::<Trimming>();
        // The start taken hold of and moved a quarter of the way along.
        card.invoke_pressed(false, 4., 400.);
        card.invoke_dragged(false, 104., 400.);
        card.invoke_let_go(false);
        let kept = || trim::kept(&db::open(&places::database()).unwrap(), &song().id).unwrap();
        assert_eq!(kept(), None, "nothing is kept before Save");
        press(&window, "Save");
        assert_eq!(kept(), Some(Trim { from: 45_000, to: None }));
        assert_eq!(trim::length_of(&song()), 135.);
        assert!(!card.get_open(), "saved, the card is put away");
        assert!(with_card(|_| ()).is_none(), "and nothing of it is held");
    }

    /// A click away from both ends plays from there; a drag from there takes the nearer end, by
    /// as far as it goes; on the near view the song moves under the end, and so the other way.
    #[test]
    fn a_click_plays_from_there_and_a_drag_takes_the_nearer_end() {
        let (window, _folder) = window();
        let card = window.global::<Trimming>();
        card.invoke_pressed(false, 200., 400.);
        card.invoke_dragged(false, 203., 400.);
        card.invoke_let_go(false);
        assert_eq!(ends(), [0, 180_000]);
        near(listen(50), 90_050);
        assert!(card.get_heard());
        card.invoke_pressed(false, 300., 400.);
        card.invoke_dragged(false, 280., 400.);
        assert_eq!((ends(), card.get_chosen()), ([0, 171_000], 1));
        // Held, the finish is heard up to where it is.
        near(listen(10), 170_910);
        card.invoke_let_go(false);
        near(listen(10), 169_510);
        card.invoke_pressed(true, 10., 400.);
        card.invoke_dragged(true, 60., 400.);
        card.invoke_let_go(false);
        assert_eq!(ends(), [0, 170_000]);
    }

    /// The song played and an end put where it has got to: the start plays on, the end stops.
    #[test]
    fn an_end_is_put_where_the_song_has_got_to() {
        let (window, _folder) = window();
        let card = window.global::<Trimming>();
        card.invoke_toggle();
        listen(2_000);
        press(&window, "Start here");
        assert_eq!(ends()[0], 2_000);
        near(listen(100), 2_100);
        press(&window, "Stop");
        assert!(!card.get_heard());
        press(&window, "End  3:00.0");
        // Not by its name: the player behind the card has a Play of its own.
        card.invoke_toggle();
        near(listen(1_000), 176_000);
        press(&window, "End here");
        assert_eq!(ends()[1], 176_000);
        assert!(!card.get_heard(), "ended here, it ends");
    }

    /// The arrow keys move the chosen end and Space plays and stops, as the buttons do.
    #[test]
    fn the_card_has_keys() {
        use slint::platform::{Key, WindowEvent};
        let (window, _folder) = window();
        let key = |text: SharedString| {
            window.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.window().dispatch_event(WindowEvent::KeyReleased { text });
        };
        key(Key::RightArrow.into());
        key(Key::RightArrow.into());
        key(Key::LeftArrow.into());
        assert_eq!(ends()[0], 100);
        assert!(window.global::<Trimming>().get_heard());
        key(" ".into());
        assert!(!window.global::<Trimming>().get_heard());
    }
}
