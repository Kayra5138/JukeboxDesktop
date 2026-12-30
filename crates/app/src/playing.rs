//! What is playing: a song played from a list (the library's, a page's: a record, an artist, a
//! folder), and the list as it was then going on after it (the queue: searching or sorting the
//! list afterwards leaves what plays next as it was, as on the phone); the mini player and the
//! player; the keyboard's media keys and the desktop's own controls (MPRIS on Linux, through
//! souvlaki); and the next song, which the player is told of ahead so that it goes on to it by
//! itself, gaplessly or crossfaded as the phone's settings say. A tape is played on from where it
//! was left and kept as it plays (tapes::keeper, the phone's TapeKeeper), at its own speed with
//! its voice at its own pitch, the music's speed untouched. How the queue goes on is the
//! phone's (src/next, queue.rs): the repeat and where Next and Previous go under it, the queue
//! shuffled round the song playing, what a click on a song plays, songs like these added before
//! the queue runs out, and the sleep timer.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer};
use souvlaki::{LoopStatus, MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};

use crate::audio::loudness::Queued;
use crate::audio::loudness::normaliser::{Normaliser, hearing_order};
use crate::audio::mix::MixPlan;
use crate::audio::music_speed::MusicSpeed;
use crate::audio::{equalizer, shaping};
use crate::audio::player::{Event, Fade, Player, Source, Upcoming};
use crate::audio::transitions::Transitions;
use crate::audio::wind_down;
use crate::library::Track;
use crate::listening;
use crate::sync::linked::Want;
use crate::sync::live::{Command, Put};
use crate::lists::smart;
use crate::next::plan::{AutoplayMode, BatchSizes, Standing, TopUp, top_up};
use crate::next::shuffle::{artist_key, shuffle_queue, spread_shuffle};
use crate::next::sleep::{self as sleeping, Expiry, Kind, Preferences, Timer as SleepTimer};
use crate::next::tap::{TapMode, tap_queue};
use crate::next::{self, pages, similar};
use crate::queue::{
    Back, Plan, Repeat, after_end, after_moving, after_removing, divider_at, index_after_insert, index_after_move, index_after_remove,
    insert_plan, next_pressed, pending_from, place_queued, play_next_position, previous_pressed, queue_move, shown_index,
};
use crate::songs::Rows;
use crate::jumps::Steps;
use crate::tapes::keeper::Keeper;
use crate::trim::{self, Part};
use crate::tapes::speed::{next_tape_speed, set_tape_speed, speed_label, tape_key_of, tape_speed_of};
use crate::{AppWindow, Going, Library, Queue, Sleep, Tape, covers, db, library, places, sections, settings, tapes};

/// Whether the queue's rows have their cross (the phone's removeButton.ts, `'false'` where not).
const QUEUE_CROSSES: &str = "ui:removeButton:queue";

struct Now {
    player: Player,
    /// The parts of the tape playing to pass over (SponsorBlock's, tapes::sponsors), none for a
    /// song or with the switch off.
    skips: Vec<tapes::sponsors::Skip>,
    rows: Rc<Rows>,
    /// The songs of the page opened over the library, whose row of the song playing is marked.
    page: Rc<Rows>,
    /// The queue's rows in the player, every song of it, each read as it is shown.
    queue_rows: Rc<Rows>,
    /// The queue as its rows were last given it, and the song playing then and its place: the
    /// rows are given the queue again only when it has changed, and the list shows the one playing
    /// only when the player went to another song, not for an edit made in the list (`kept`).
    rows_of: u64,
    shown_place: Option<(String, usize)>,
    kept: bool,
    follow: i32,
    /// The songs played from, as the list was when one was chosen, and which of them plays.
    queue: Vec<Track>,
    at_queue: Option<usize>,
    /// Whether the player holds the song at `at_queue`: not where a song was put into an empty
    /// queue from its menu, which waits there to be played (insertPlan's replace).
    ready: bool,
    playing: bool,
    /// Where the song is, in seconds into its file, as last heard.
    at: f64,
    /// The part of its file the song at `at_queue` is played in (src/trim.rs), as it was when it
    /// came on: a trim changed while it plays holds from its next start (§5.4). The windows show
    /// its places counted from the part's start (`place_shown`).
    part: Part,
    /// The desktop's own controls, told what plays: none where the desktop has none.
    keys: Option<MediaControls>,
    /// The shuffle and repeat the desktop's controls were last told, told again only when they
    /// change (or when the controls asked for one, `None`): every change is a signal on the bus.
    told_modes: Option<(bool, Repeat)>,
    /// The song whose large cover is shown or being made.
    cover_of: Option<String>,
    /// How songs give way to each other and the fades, read again as each song is played and
    /// told at once when Settings changes them (transitions_changed).
    transitions: Transitions,
    /// How far the player's buttons jump back and on, in seconds, for what plays (src/jumps.rs),
    /// and the tape it was read for (None: the music's), read again only when that changes.
    jumps: Steps,
    jumps_of: Option<Option<String>>,
    /// Songs' loudness evened out, the gains kept in step with the queue (loudness/), and
    /// whether it is on (Settings › Sound › Even out loudness).
    normaliser: RefCell<Normaliser>,
    even: bool,
    /// Where the tapes were left, kept as they play.
    keeper: Keeper,
    /// The speed of what plays: a tape's own, the music's for the music.
    speed: f64,
    /// The music's speed and pitch: one, or Nightcore's or Slowed's (audio::music_speed), kept
    /// beside the database; a tape plays at its own at its own pitch.
    music: MusicSpeed,
    /// Which queue this is, a number moved on at every change of it: songs picked for one
    /// queue on a thread of their own are not added to another (the phone's `basis`).
    queue_id: u64,
    /// The player's repeat, kept under the phone's key.
    repeat: Repeat,
    /// The desktop's controls' shuffle, lit a moment after each shuffle (ShuffleLight).
    shuffle_light: ShuffleLight,
    /// Where the songs picked to follow begin, -1 for none (autoFrom, queue.rs).
    auto_from: isize,
    /// The picks were taken away: no more are added to this queue until another replaces it
    /// (the phone's dismissPicks).
    dismissed: bool,
    /// Begun as similar songs to one, which have not come yet (the tap's `similar`).
    similar: bool,
    /// The player ran off the end of the queue and stands there.
    ended: bool,
    /// The songs picked last, not picked again straight away.
    last_batch: HashSet<String>,
    /// What the last look at the end of the queue was about, not taken twice (lastAbout).
    asked_about: Option<(u64, usize, isize, bool)>,
    /// The same for Discover asked to get new songs ready ahead of a top-up.
    prepared_about: Option<(u64, usize, isize, bool)>,
    /// The sleep timer, the window's timer that wakes at its end and the one that counts it
    /// down on the player each second.
    sleep: SleepTimer,
    wake: Option<slint::Timer>,
    ticking: Option<slint::Timer>,
    /// The listen of the song playing, written down when it ends (jukebox_logic::listening, the
    /// phone's session.ts): Stats, Recap and the paired phone read it.
    listen: Option<listening::Session>,
    /// A start set ahead, playing together with a phone (src/together.rs, §7.3): when (ms since
    /// 1970) the sound [from] seconds into the song is handed to the card, which a phone is told
    /// until then.
    held: Option<(i64, f64)>,
}

/// The time now, in milliseconds since 1970, as a place is dated.
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Now {
    /// The song playing, if any: not one waiting in the queue to be played.
    fn current(&self) -> Option<&Track> {
        self.at_queue.filter(|_| self.ready).and_then(|at| self.queue.get(at))
    }

    fn is_tape(&self, track: &Track) -> bool {
        library::is_tape(&track.folder, &self.rows.root())
    }

    /// The tape playing, if what plays is one.
    fn tape(&self) -> Option<Track> {
        self.current().filter(|track| self.is_tape(track)).cloned()
    }

    /// The part of [track] that is played: the phone's word while linked (§5.4), a tape whole.
    fn part_of(&self, track: &Track) -> Part {
        if self.is_tape(track) { Part::default() } else { crate::linked::trim_of(track).unwrap_or_else(|| trim::of(track)).into() }
    }

    /// What is trimmed of the queue from [at] on, as a phone is told it: the one playing by the
    /// part it is being played in, the rest as they will be.
    fn trims(&self, at: usize) -> std::collections::HashMap<String, trim::Trim> {
        let window = self.queue.iter().skip(at).take(crate::sync::live::WINDOW);
        let mut trims: std::collections::HashMap<_, _> = window.filter_map(|track| Some((track.id.clone(), self.part_of(track).trim()?))).collect();
        if let Some(track) = self.queue.get(at) {
            trims.remove(&track.id);
            trims.extend(self.part.trim().map(|trim| (track.id.clone(), trim)));
        }
        trims
    }

    /// The song at `at_queue` stood at the start of its part: waiting to be played, or come on.
    fn at_its_start(&mut self) {
        self.part = self.at_queue.and_then(|at| self.queue.get(at)).map_or(Part::default(), |track| self.part_of(track));
        self.at = self.part.from;
    }

    /// The listen of the song playing ended: written down, a skip where [skipped] (moved on from
    /// while it played: next, previous, another song chosen), heard to its end where [completed]
    /// (flushSession).
    fn listen_ended(&mut self, completed: bool, skipped: bool) {
        let Some(session) = self.listen.take() else { return };
        let tape = self.is_tape(&session.track);
        let play = session.finish(completed, now_ms());
        match db::open(&places::database()) {
            Ok(shared) => listening::ended(&shared, &play, tape, skipped),
            Err(error) => eprintln!("a listen could not be written down: {error}"),
        }
    }

    /// [track] come on: its listen begun, counted while it plays.
    fn listen_began(&mut self, track: &Track) {
        // Judged by what is played of it (§5.4), as is a skip.
        let track = Track { duration_sec: self.part.length(track.duration_sec), ..track.clone() };
        self.listen = Some(listening::Session::begin(track, self.playing, now_ms()));
    }

    fn listen_playing(&mut self, playing: bool) {
        if let Some(session) = &mut self.listen {
            session.set_playing(playing, now_ms());
        }
    }

    /// The tape playing left where it is now: for another track, a place sought, the app closing.
    fn leave(&mut self) {
        if let Some(tape) = self.tape() {
            let at = self.at;
            tapes::places::with(|kept| self.keeper.left(kept, &tape.id, at, tape.duration_sec, now_ms()));
        }
    }
}

/// The transitions in force: the phone's while the two are linked (§7.4: both fade alike), else
/// this computer's own.
fn transitions_read() -> Transitions {
    crate::linked::transitions().unwrap_or_else(|| Transitions::read(&places::transitions()))
}

/// [track]'s speed: a tape's own, kept by its book or show (tapeSpeedOf); none for the music.
fn tape_speed(track: &Track) -> f64 {
    db::open(&places::database()).map_or(1., |shared| tape_speed_of(&shared, &tape_key_of(&track.folder, &track.id)))
}

thread_local! {
    static NOW: RefCell<Option<Now>> = const { RefCell::new(None) };
}

/// JUKEBOX_PLAY=<n>: the library's n-th song played once the library is read, for listening to
/// the sound card without a hand on the window: with the app's volume at nothing, how often the
/// card runs dry is counted from what it says. JUKEBOX_PLAY=tape<n>: its n-th tape, on its
/// own, for a picture of the player with a tape in it. JUKEBOX_PLAY=<id>,<id>…: those songs, in
/// that order, for a picture with songs worth showing (one alone with a comma after it).
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let asked = std::env::var("JUKEBOX_PLAY").ok()?;
    let chosen: Vec<String> = asked.split(',').filter(|id| asked.contains(',') && !id.is_empty()).map(String::from).collect();
    let (tape, row): (bool, usize) = match asked.strip_prefix("tape") {
        Some(n) => (true, n.parse().ok()?),
        None if chosen.is_empty() => (false, asked.parse().ok()?),
        None => (false, 0),
    };
    let nth_tape = move |now: &mut Now| now.rows.library().into_iter().filter(|track| now.is_tape(track)).nth(row);
    let timer = slint::Timer::default();
    let weak = window.as_weak();
    let played = std::cell::Cell::new(false);
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        if played.get() {
            return;
        }
        let ready = with_now(|now| if tape { nth_tape(now).is_some() } else { now.rows.shown_tracks().len() > row }).unwrap_or(false);
        if let (true, Some(window)) = (ready, weak.upgrade()) {
            played.set(true);
            if !chosen.is_empty() {
                let library = with_now(|now| now.rows.library()).unwrap_or_default();
                let tracks = chosen.iter().filter_map(|id| library.iter().find(|track| track.id == *id).cloned()).collect();
                play_list(&window, tracks, 0);
                return;
            }
            match with_now(&nth_tape).flatten().filter(|_| tape) {
                Some(track) => play_list(&window, vec![track], 0),
                None => play_row(&window, row),
            }
        }
    });
    Some(timer)
}

/// Where the song in the player is and how long it is, as the windows show it: in its part.
fn place_shown(window: &AppWindow) {
    let Some((at, length, from)) = with_now(|now| {
        let track = now.at_queue.and_then(|at| now.queue.get(at))?;
        Some((now.at - now.part.from, now.part.length(track.duration_sec), now.part.from))
    })
    .flatten() else {
        return;
    };
    window.set_duration(length as f32);
    window.set_position(at.max(0.) as f32);
    // The words are timed to the file.
    window.global::<crate::Lyrics>().set_from(from as f32);
}

fn with_now<T>(work: impl FnOnce(&mut Now) -> T) -> Option<T> {
    NOW.with(|now| now.borrow_mut().as_mut().map(work))
}

/// Plays from [window]'s rows: a row's song when it is chosen, the mini player's and the
/// player's buttons, the media keys, the next song when one ends; [page] is the songs of the
/// page opened over the library, played from with `play_list`.
pub fn start(window: &AppWindow, rows: Rc<Rows>, page: Rc<Rows>) {
    // The equalizer and the effects as they were left, in force before anything plays.
    shaping::load(&places::effects(), &places::audio_effects());
    names_lead(window);
    let weak = window.as_weak();
    let player = Player::start(move |event| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                heard(&window, event);
            }
        });
    });
    let mut player = match player {
        Ok(player) => player,
        Err(error) => {
            eprintln!("nothing can be played: {error}");
            return;
        }
    };
    // What is heard, for what moves with the music in the player to be drawn from.
    if let Some(hearing) = player.take_hearing() {
        crate::face::music::hear_from(hearing);
    }
    for list in [&rows, &page] {
        let weak = window.as_weak();
        list.on_changed(move || {
            if let Some(window) = weak.upgrade() {
                shown(&window);
            }
        });
    }
    // Covers made, or made again from another (a found one kept, a record's handed round): the
    // song shown wears its own, small and large, rather than what there was when it came up.
    let weak = window.as_weak();
    rows.on_read(move || {
        if let Some(window) = weak.upgrade() {
            with_now(|now| {
                now.cover_of = None;
                now.queue_rows.redraw();
            });
            shown(&window);
        }
    });
    // The queue's rows, read as they are shown, as every list of songs is.
    let queue_rows = Rc::new(Rows::plain(rows.covers()));
    window.global::<Queue>().set_songs(ModelRc::from(queue_rows.clone()));
    // Windows ties its controls to the window, which is not made until it is shown.
    let keys = if cfg!(windows) { None } else { media_keys(window, None) };
    #[cfg(windows)]
    keys_once_shown(window.as_weak());
    NOW.with(|now| {
        *now.borrow_mut() = Some(Now {
            player,
            queue_rows: queue_rows.clone(),
            rows_of: u64::MAX,
            shown_place: None,
            kept: false,
            follow: 0,
            rows,
            page,
            queue: Vec::new(),
            at_queue: None,
            ready: false,
            playing: false,
            at: 0.,
            part: Part::default(),
            keys,
            cover_of: None,
            transitions: transitions_read(),
            jumps: crate::jumps::now(None),
            jumps_of: None,
            normaliser: RefCell::new(Normaliser::new(places::loudness_gains(), Arc::new(gain_arrived))),
            even: crate::audio::loudness::enabled(&places::loudness()),
            keeper: Keeper::new(tapes::places::smart_rewind()),
            speed: 1.,
            music: MusicSpeed::read(&places::music_speed()),
            queue_id: 0,
            repeat: Repeat::from(settings::read(next::REPEAT).as_deref()),
            shuffle_light: ShuffleLight::default(),
            told_modes: None,
            auto_from: -1,
            dismissed: false,
            similar: false,
            ended: false,
            last_batch: HashSet::new(),
            asked_about: None,
            prepared_about: None,
            sleep: SleepTimer::default(),
            wake: None,
            ticking: None,
            skips: Vec::new(),
            listen: None,
            held: None,
        })
    });
    going(window);
    // In a language chosen, what the player and its cards say, said again.
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        let Some(window) = weak.upgrade() else { return };
        window.global::<Going>().set_shuffle_said(pages::words().player.shuffle.as_str().into());
        shown(&window);
        sleep_shown(&window);
    });
    let weak = window.as_weak();
    window.global::<Tape>().on_next_speed(move || {
        if let Some(window) = weak.upgrade() {
            next_speed(&window);
        }
    });

    let weak = window.as_weak();
    window.on_play(move |row| {
        if let Some(window) = weak.upgrade() {
            let tracks = with_now(|now| now.rows.shown_tracks()).unwrap_or_default();
            play_tapped(&window, tracks, row.max(0) as usize, false);
        }
    });
    // A song's row of Tracks pulled sideways: next in the queue, or at its end, as the menu's
    // Play next and Add to queue (LibraryScreen's SwipeRow).
    let weak = window.as_weak();
    window.global::<Library>().on_pull_into_queue(move |row, next| {
        let Some(window) = weak.upgrade() else { return };
        let Some(track) = with_now(|now| now.rows.shown_tracks().into_iter().nth(row.max(0) as usize)).flatten() else { return };
        insert(&window, track, if next { Place::Next } else { Place::End });
    });
    let weak = window.as_weak();
    window.on_toggle(move || {
        if let Some(window) = weak.upgrade() {
            toggle(&window);
        }
    });
    let weak = window.as_weak();
    window.on_next(move || {
        if let Some(window) = weak.upgrade() {
            skip(&window, true);
        }
    });
    let weak = window.as_weak();
    window.on_previous(move || {
        if let Some(window) = weak.upgrade() {
            skip(&window, false);
        }
    });
    let weak = window.as_weak();
    window.on_seek(move |seconds| {
        if let Some(window) = weak.upgrade() {
            seek(&window, f64::from(seconds));
        }
    });
    let weak = window.as_weak();
    window.on_jump(move |forward| {
        if let Some(window) = weak.upgrade() {
            jump(&window, forward);
        }
    });
    queue_list(window);
    shown(window);
}

/// The player's queue answered (the phone's QueueList): a song clicked goes to it as the
/// phone's skipToIndex does, a row dragged moves it, a cross or a screen reader's step, and the
/// picks taken away.
fn queue_list(window: &AppWindow) {
    let queue = window.global::<Queue>();
    // JUKEBOX_QUEUE_DRAG=<row>,<rows>: that row of the queue in the hand, dragged that many rows,
    // a few seconds in (once JUKEBOX_PLAY has a queue), for a picture of a drag.
    if let Some((row, by)) = std::env::var("JUKEBOX_QUEUE_DRAG").ok().and_then(|s| {
        let (row, by) = s.split_once(',')?;
        Some((row.parse::<i32>().ok()?, by.parse::<f32>().ok()?))
    }) {
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::from_secs(4), move || {
            if let Some(window) = weak.upgrade() {
                let queue = window.global::<Queue>();
                queue.set_held_rows(by);
                queue.set_held_row(row);
            }
        });
    }
    queue.set_crosses(settings::read(QUEUE_CROSSES).as_deref() != Some("false"));
    queue.on_cross_said(|title, _| crate::player_panel::words().remove.replace("{title}", &title).into());
    let weak = window.as_weak();
    queue.on_play(move |at| {
        if let Some(window) = weak.upgrade() {
            swiped_to(&window, at.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    queue.on_move(move |from, to| {
        if let Some(window) = weak.upgrade() {
            dragged(&window, from as isize, to as isize);
        }
    });
    let weak = window.as_weak();
    queue.on_step(move |at, by| {
        if let Some(window) = weak.upgrade() {
            let to = at as isize + by as isize;
            if at >= 0 && to >= 0 {
                move_in_queue(&window, at as usize, to as usize);
            }
        }
    });
    let weak = window.as_weak();
    queue.on_take_out(move |at| {
        if let Some(window) = weak.upgrade() {
            take_out_offering_back(&window, at.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    queue.on_remove_picks(move || {
        if let Some(window) = weak.upgrade() {
            remove_picks(&window);
        }
    });
}

/// A row dragged in the queue from row [from] to row [to] on screen, the heading over the picks
/// one of the rows (queueMove), moved there in the queue.
fn dragged(window: &AppWindow, from: isize, to: isize) {
    let divider = with_now(|now| divider_at(now.auto_from, now.queue.len())).unwrap_or(-1);
    let Some((from, to)) = queue_move(from, to, divider) else { return };
    if from >= 0 && to >= 0 {
        move_in_queue(window, from as usize, to as usize);
    }
}

/// Moves the song at [from] in the queue to [to] (moveInQueue): the one playing follows where it
/// went, the picks begin where afterMoving says, and the player is told what now comes next. An
/// edit made in the list, which the list does not follow.
pub fn move_in_queue(window: &AppWindow, from: usize, to: usize) {
    let here = with_now(|now| now.at_queue.unwrap_or(0)).unwrap_or(0);
    if from >= here && to >= here && crate::linked::wants(Want::QueueMove { from: from - here, to: to - here }) {
        return;
    }
    with_now(|now| {
        let length = now.queue.len();
        if from >= length || to >= length || from == to {
            return;
        }
        let moved = now.queue.remove(from);
        now.queue.insert(to, moved);
        if let Some(here) = now.at_queue {
            now.at_queue = Some(index_after_move(here as isize, from as isize, to as isize) as usize);
        }
        now.auto_from = after_moving(now.auto_from, from as isize, to as isize, length);
        now.queue_id += 1;
        now.kept = true;
        tell_next(now);
    });
    shown(window);
    see_to_end(window);
}

/// Takes the song at [at] out of the queue and offers it back for a few seconds where it was, as
/// one taken out of a list is (PlayerSheet's takeOutOfQueue: its cross, its menu): an edit made
/// in the list, which the list does not follow.
pub fn take_out_offering_back(window: &AppWindow, at: usize) {
    let Some(track) = with_now(|now| {
        now.kept = true;
        now.queue.get(at).cloned()
    })
    .flatten() else {
        return;
    };
    take_out(window, at);
    let weak = window.as_weak();
    let said = crate::notice::words().removed_from_queue(&track.title);
    crate::notice::offer_undo(window, &said, move || {
        if let Some(window) = weak.upgrade() {
            with_now(|now| now.kept = true);
            insert(&window, track, Place::At(at));
        }
    });
}

/// The songs picked to keep the music going taken away, those still to come (removePicked), and
/// no more picked for this queue until something else is played (dismissPicks).
fn remove_picks(window: &AppWindow) {
    with_now(|now| {
        let current = now.at_queue.map_or(-1, |at| at as isize);
        let from = pending_from(now.auto_from, current, now.queue.len());
        now.dismissed = true;
        now.auto_from = -1;
        if from >= 0 {
            now.queue.truncate(from as usize);
            now.queue_id += 1;
            now.kept = true;
            tell_next(now);
        }
    });
    shown(window);
}

/// Windows gives its media controls to a window, by its handle, and Slint makes the window only
/// once the event loop runs and shows it: the controls are made then, asked for again until the
/// handle is there.
#[cfg(windows)]
fn keys_once_shown(weak: slint::Weak<AppWindow>) {
    slint::Timer::single_shot(Duration::from_millis(100), move || {
        let Some(window) = weak.upgrade() else { return };
        let Some(hwnd) = window_handle(&window) else { return keys_once_shown(weak) };
        let keys = media_keys(&window, Some(hwnd));
        with_now(|now| {
            now.keys = keys;
            now.told_modes = None;
        });
        shown(&window);
    });
}

/// The window's HWND, once there is a window.
#[cfg(windows)]
fn window_handle(window: &AppWindow) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

/// The keyboard's media keys and the desktop's controls, sending what they are pressed for to
/// the window's thread. [hwnd] is the window's handle, which only Windows asks for.
fn media_keys(window: &AppWindow, hwnd: Option<*mut std::ffi::c_void>) -> Option<MediaControls> {
    let config = PlatformConfig { dbus_name: "jukebox_desktop", display_name: "Jukebox", desktop_entry: "jukebox-desktop", hwnd };
    let mut keys = MediaControls::new(config).map_err(|e| eprintln!("no media keys: {e:?}")).ok()?;
    let weak = window.as_weak();
    let attached = keys.attach(move |event| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            let playing = with_now(|now| now.playing).unwrap_or(false);
            match event {
                MediaControlEvent::Toggle => toggle(&window),
                MediaControlEvent::Play if !playing => toggle(&window),
                MediaControlEvent::Pause | MediaControlEvent::Stop if playing => toggle(&window),
                MediaControlEvent::Next => skip(&window, true),
                MediaControlEvent::Previous => skip(&window, false),
                // Plasma's media applet and macOS's controls: shuffle and repeat as the player's
                // own buttons have them (mpris_shuffle, repeat_of).
                MediaControlEvent::SetShuffle(on) => mpris_shuffle(&window, on),
                MediaControlEvent::SetLoop(status) => {
                    with_now(|now| now.told_modes = None);
                    set_repeat(&window, repeat_of(status));
                }
                MediaControlEvent::SetPosition(MediaPosition(at)) => seek(&window, at.as_secs_f64()),
                MediaControlEvent::SeekBy(direction, by) => {
                    let by = by.as_secs_f64() * if direction == SeekDirection::Forward { 1. } else { -1. };
                    seek(&window, f64::from(window.get_position()) + by);
                }
                MediaControlEvent::Seek(direction) => jump(&window, direction == SeekDirection::Forward),
                // The desktop's media controls bringing the window back from the tray, or ending
                // the app as the tray's Quit does (src/tray).
                MediaControlEvent::Raise => crate::tray::bring_back(&window, None),
                MediaControlEvent::Quit => crate::tray::quit(),
                _ => {}
            }
        });
    });
    attached.map_err(|e| eprintln!("no media keys: {e:?}")).ok()?;
    Some(keys)
}

/// A press of a jump button, the mini player's or a media key's: back or on by as far as the
/// buttons say for what plays, a tape's own or the music's.
fn jump(window: &AppWindow, forward: bool) {
    let Some(jumps) = with_now(|now| now.jumps) else { return };
    let by = if forward { f64::from(jumps.forward) } else { -f64::from(jumps.back) };
    seek(window, f64::from(window.get_position()) + by);
}

/// The jumps for [track] put where the buttons read them and say them, read again from the
/// settings only for another tape, or music after a tape, or when [afresh] (a setting changed).
fn show_jumps(window: &AppWindow, now: &mut Now, track: Option<&Track>, afresh: bool) {
    let of = track.filter(|track| now.is_tape(track)).map(|tape| tape_key_of(&tape.folder, &tape.id));
    if afresh || now.jumps_of.as_ref() != Some(&of) {
        now.jumps = crate::jumps::now(of.as_deref());
        now.jumps_of = Some(of);
    }
    put_jumps(window, now.jumps);
}

/// [steps] where the jump buttons read them (the `Jumps` global) and in the words a screen
/// reader is told for them, where they changed.
fn put_jumps(window: &AppWindow, steps: Steps) {
    let shown = window.global::<crate::Jumps>();
    if shown.get_back() as u32 != steps.back || shown.get_forward() as u32 != steps.forward {
        shown.set_back(steps.back as i32);
        shown.set_forward(steps.forward as i32);
        crate::words::show_jumps(window, steps.back, steps.forward);
    }
}

/// Settings changed how songs give way to each other: the fades take it from the next one, and
/// the song after the one playing is booked again by it, now (a crossfade already under way is
/// called off back to the old song if its plan changed under it, as the player does).
pub fn transitions_changed(transitions: Transitions) {
    with_now(|now| {
        now.transitions = transitions;
        tell_next(now);
    });
}

/// Settings changed how far the jump buttons go: read again, and shown on them (the music's
/// own where nothing plays yet, or the player is not there, as in a test).
pub fn jump_changed(window: &AppWindow) {
    let shown = with_now(|now| {
        let track = now.at_queue.and_then(|at| now.queue.get(at)).cloned();
        show_jumps(window, now, track.as_ref(), true);
    });
    if shown.is_none() {
        put_jumps(window, crate::jumps::now(None));
    }
}

/// The list as it is shown now becomes what plays, from [row].
fn play_row(window: &AppWindow, row: usize) {
    let Some(tracks) = with_now(|now| now.rows.shown_tracks()) else { return };
    play_list(window, tracks, row);
}

/// [tracks] become what plays, from the one [at]: a page's songs, a tape with its record.
pub fn play_list(window: &AppWindow, tracks: Vec<Track>, at: usize) {
    play_queue(window, tracks, at, false);
}

/// [tracks] become what plays, from the one [at], begun [seconds] into it: playing handed over
/// from the phone (src/handoff.rs, docs/sync-protocol.md §7.3).
pub fn play_from(window: &AppWindow, tracks: Vec<Track>, at: usize, seconds: f64) {
    play_queue_from(window, tracks, at, false, Some(seconds));
}

/// [tracks] become what plays, from the one [at], [seconds] into it, held silent until [begin]
/// ([begin_ms] on the wall's clock), then heard: played together with a phone (src/together.rs).
pub fn play_held(window: &AppWindow, tracks: Vec<Track>, at: usize, seconds: f64, begin: std::time::Instant, begin_ms: i64) {
    play_queue_held(window, tracks, at, false, Some(seconds), Some((begin, begin_ms)));
}

/// The song playing gone to [seconds] at [begin] ([begin_ms] on the wall's clock): joined where
/// a phone will be then (src/together.rs).
pub fn seek_at(seconds: f64, begin: std::time::Instant, begin_ms: i64) {
    with_now(|now| {
        if now.at_queue.is_some() && now.ready {
            let seconds = now.part.held(seconds);
            now.player.seek_at(begin, seconds, Fade { ms: 0, equal_power: now.transitions.equal_power });
            now.held = Some((begin_ms, seconds));
        }
    });
}

/// Linked (§7.4): the queue becomes [tracks], the phone's window from the song playing, that
/// song kept as it plays; what comes after it told to the player anew.
pub fn follow_queue(window: &AppWindow, tracks: Vec<Track>) {
    with_now(|now| {
        now.queue = tracks;
        now.at_queue = Some(0);
        now.queue_id += 1;
        now.auto_from = -1;
        tell_next(now);
    });
    shown(window);
}

/// Whether [track] is a tape.
pub fn is_tape(track: &Track) -> bool {
    with_now(|now| now.is_tape(track)).unwrap_or(false)
}

/// The song in the player, if any: playing, paused, or the last played as the app opened.
/// The song the players show: the one playing, else the one they show while nothing does.
pub fn shown_track() -> Option<Track> {
    with_now(|now| now.at_queue.and_then(|at| now.queue.get(at)).cloned().or_else(|| now.rows.shown_tracks().into_iter().next())).flatten()
}

/// The names under the song in the players lead to their pages: who it is by (the
/// first named of its credit) and its record, in the Library, the player put away and the window
/// whole again where it was the mini one.
fn names_lead(window: &AppWindow) {
    fn go(window: &AppWindow) {
        window.set_player_open(false);
        if window.get_mini_mode() {
            crate::mini_window::toggle(window);
        }
        window.set_tab(0);
    }
    let said = window.global::<crate::SongSaid>();
    let weak = window.as_weak();
    said.on_artist(move || {
        let (Some(window), Some(track)) = (weak.upgrade(), shown_track()) else { return };
        let Some(name) = crate::credit::split_credit(track.artist.as_deref(), None).into_iter().next() else { return };
        go(&window);
        crate::sections::go_to_artist(&name);
    });
    let weak = window.as_weak();
    said.on_album(move || {
        let (Some(window), Some(track)) = (weak.upgrade(), shown_track()) else { return };
        go(&window);
        crate::sections::go_to_album(&track);
    });
}

pub fn current_track() -> Option<Track> {
    with_now(|now| now.current().cloned()).flatten()
}

/// The id of the song in the player, if any.
pub fn current_id() -> Option<String> {
    with_now(|now| now.current().map(|track| track.id.clone())).flatten()
}

/// Paused where it plays, gone to [seconds] where it is more than a step from there (§7.4
/// `playing: false`), as the phone asked.
pub fn pause_at(window: &AppWindow, seconds: f64) {
    set_playing(window, false);
    let off = with_now(|now| (now.at - seconds).abs() > 0.04).unwrap_or(false);
    if off {
        seek_here(window, seconds);
    }
}

/// Played where [on], paused where not, as the play button does; nothing where it stands so.
pub fn set_playing(window: &AppWindow, on: bool) {
    if with_now(|now| now.playing && now.ready && !now.ended).unwrap_or(false) != on {
        toggle(window);
    }
}

/// Next or Previous, as their buttons go.
pub fn step(window: &AppWindow, forward: bool) {
    skip(window, forward);
}

/// The song playing gone to [seconds] into its file, as a phone says a place (§5.4).
pub fn seek_to(window: &AppWindow, seconds: f64) {
    seek_file(window, seconds);
}

/// The library's songs by their ids, each none where it is not in the library.
pub fn tracks_of(ids: &[Option<String>]) -> Vec<Option<Track>> {
    with_now(|now| {
        let library = now.rows.library();
        ids.iter().map(|id| id.as_ref().and_then(|id| library.iter().find(|track| &track.id == id).cloned())).collect()
    })
    .unwrap_or_else(|| ids.iter().map(|_| None).collect())
}

/// [track]'s small cover, as its row wears it.
pub fn cover_of(track: &Track) -> Option<Image> {
    with_now(|now| now.rows.song_of(track).cover)
}

/// The queue from the song in the player onward (at most the window a phone is told of), and
/// where it is in its song: what "Continue on the phone" hands over.
pub fn onward() -> Option<(Vec<String>, f64)> {
    with_now(|now| {
        let at = now.at_queue.filter(|_| now.ready)?;
        let ids = crate::sync::live::window_of(&now.queue, at).into_iter().map(|track| track.id).collect();
        Some((ids, now.at))
    })
    .flatten()
}

/// What plays now as a paired phone is told it (§7.2): the song in the player, where it is,
/// whether it plays, its speed, the queue from it onward; none where nothing is in the player.
pub fn live() -> Option<crate::sync::live::Playing> {
    with_now(|now| {
        let at = now.at_queue.filter(|_| now.ready)?;
        let track = now.queue.get(at)?;
        // Where the sound handed to the card is (§7.3: a phone takes the latency off for where it
        // is heard): the player's own look of a few ms ago, dated, rather than the window's
        // position of up to a quarter second ago; a start set ahead as it will be then.
        let latency = crate::audio::player::output_latency_ms().unwrap_or(0);
        let held = now.held.filter(|(begin, _)| *begin > now_ms());
        let heard = now.player.heard_now().filter(|heard| heard.id == track.id && (heard.seconds - now.at).abs() < 1.);
        let (pos, said_at) = match (held, heard) {
            (Some((begin, from)), _) => ((from * 1000.).round() as i64, begin),
            (None, Some(heard)) => ((heard.seconds * 1000.).round() as i64 + latency, heard.at),
            (None, None) => ((now.at * 1000.).round() as i64 + latency, now_ms()),
        };
        Some(crate::sync::live::Playing {
            track: Some(track.id.clone()),
            pos,
            at: said_at,
            playing: now.playing && !now.ended,
            speed: now.speed,
            queue: crate::sync::live::window_of(&now.queue, at).into_iter().map(|track| track.id).collect(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            // Its own picture's hash, worked out where it is told (handoff::playing_changed).
            cover_hash: None,
            dur: Some((track.duration_sec * 1000.).round() as i64).filter(|dur| *dur > 0),
            trims: now.trims(at),
        })
    })
    .flatten()
}

/// [tracks] become the queue, from the one [at], none of it picked or shuffled; [similar]: begun
/// as songs like the one it holds, which are picked at once (playQueue's `similar`).
fn play_queue(window: &AppWindow, tracks: Vec<Track>, at: usize, similar: bool) {
    play_queue_from(window, tracks, at, similar, None);
}

/// As `play_queue`, the song begun [start] seconds into it where given.
fn play_queue_from(window: &AppWindow, tracks: Vec<Track>, at: usize, similar: bool, start: Option<f64>) {
    play_queue_held(window, tracks, at, similar, start, None);
}

/// As `play_queue_from`, held silent until [held] where given (`play_held`). Another queue begun
/// here by hand ends playing together with a phone.
fn play_queue_held(window: &AppWindow, tracks: Vec<Track>, at: usize, similar: bool, start: Option<f64>, held: Option<(std::time::Instant, i64)>) {
    // Linked, a new queue is the phone's to play on both; a tape lets the link go (§7.4).
    if crate::linked::is_linked() && crate::together::by_hand_now() {
        let tape = with_now(|now| tracks.iter().any(|track| now.is_tape(track))).unwrap_or(false);
        if tape {
            crate::linked::let_go(window);
        } else {
            let ids = crate::sync::live::window_of(&tracks, 0).into_iter().map(|track| track.id).collect();
            crate::linked::wants(Want::PlayThese { tracks: ids, index: at.min(crate::sync::live::WINDOW - 1) });
            return;
        }
    }
    crate::together::new_song_by_hand(window);
    let chosen = with_now(|now| {
        now.queue = tracks;
        now.queue_id += 1;
        now.shuffle_light.put_out();
        now.auto_from = -1;
        // Nothing in it was picked, and having said no to the last queue's picks is not saying no
        // to this one's.
        now.dismissed = false;
        now.similar = similar;
        now.ended = false;
        at < now.queue.len()
    });
    if chosen == Some(true) {
        play_index_held(window, at, false, start, held);
    }
}

/// A song clicked at [at] in [tracks], played as Settings › What plays next says a tap plays
/// (usePlayTapped): on Tracks and in the library's search always, on the page of a record, a
/// list, an artist or a folder ([on_page]) only where that was asked for too.
pub fn play_tapped(window: &AppWindow, tracks: Vec<Track>, at: usize, on_page: bool) {
    let mode = TapMode::from(settings::read(next::ON_TAP).as_deref());
    let everywhere = settings::read(next::ON_TAP_EVERYWHERE).as_deref() == Some("1");
    let mode = if !on_page || everywhere { mode } else { TapMode::List };
    let queue = tap_queue(mode, &tracks, at as isize, |rest| {
        spread_shuffle(&rest, |track: &Track| artist_key(track.artist.as_deref()), None, &mut smart::coin())
    });
    play_queue(window, queue.tracks, queue.start, queue.similar);
}

/// [track], then songs like it (the song menu's Play with similar songs).
pub fn play_similar(window: &AppWindow, track: Track) {
    play_queue(window, vec![track], 0, true);
}

/// Plays the queue's song at [at]; [pressed] by next or previous, it rises over the phone's
/// fade for a pressed button when something was playing (Crossfader.skip).
fn play_index(window: &AppWindow, at: usize, pressed: bool) {
    play_index_from(window, at, pressed, None);
}

/// As `play_index`, begun [start] seconds into the song where given, over where a tape was left.
fn play_index_from(window: &AppWindow, at: usize, pressed: bool, start: Option<f64>) {
    play_index_held(window, at, pressed, start, None);
}

/// As `play_index_from`, held silent until [held] where given, then heard at once.
fn play_index_held(window: &AppWindow, at: usize, pressed: bool, start: Option<f64>, held: Option<(std::time::Instant, i64)>) {
    let track = with_now(|now| {
        let track = now.queue.get(at)?.clone();
        // The tape being left: where it was, as it was left.
        now.leave();
        now.transitions = transitions_read();
        let ms = if pressed && now.playing { now.transitions.manual() } else { 0 };
        // A tape from where it was left, at its own speed and pitch; the music at its own.
        let (from, speed, pitch) = if now.is_tape(&track) {
            let from = tapes::places::with(|kept| now.keeper.came_on(kept, &track.id, now_ms()));
            (from.unwrap_or(0.), tape_speed(&track), 1.)
        } else {
            now.keeper.music_came_on();
            (0., f64::from(now.music.speed), now.music.pitch)
        };
        // In the file's time; a place outside its part (nought) is the part's start.
        let part = now.part_of(&track);
        let from = part.start_at(start.map_or(from, |start| start.clamp(0., track.duration_sec.max(0.))));
        let source = Source { id: track.id.clone(), path: track.path.clone(), part, speed: speed as f32, pitch };
        let fade = Fade { ms, equal_power: now.transitions.equal_power };
        // Moved on from a song while it played: a skip (the phone's recordSkip).
        let skipped = now.playing && now.ready && !now.ended;
        now.listen_ended(false, skipped);
        match held {
            Some((begin, begin_ms)) => {
                now.player.play_held(source, from);
                now.player.resume_at(begin, Fade { ms: 0, equal_power: now.transitions.equal_power });
                now.held = Some((begin_ms, from));
            }
            None => {
                now.player.play_at(source, fade, from);
                now.held = None;
            }
        }
        now.at_queue = Some(at);
        now.part = part;
        now.ready = true;
        now.playing = true;
        now.listen_began(&track);
        now.ended = false;
        now.at = from;
        now.speed = speed;
        music_started(now);
        tell_next(now);
        Some(track)
    })
    .flatten();
    let Some(track) = track else { return };
    hear_as_tape(&track);
    place_shown(window);
    sections::places_moved();
    shown(window);
    see_to_end(window);
}

/// The tape playing at the next of its speeds (the player's speed button), kept for its book or
/// show and heard at once from where it is.
fn next_speed(window: &AppWindow) {
    with_now(|now| {
        let Some(tape) = now.tape() else { return };
        let speed = next_tape_speed(now.speed);
        if let Ok(shared) = db::open(&places::database()) {
            set_tape_speed(&shared, &tape_key_of(&tape.folder, &tape.id), speed);
        }
        now.speed = speed;
        now.player.set_speed(speed as f32, 1., Fade { ms: now.transitions.seek(), equal_power: now.transitions.equal_power });
        tell_next(now);
    });
    shown(window);
}

/// The tape playing at [speed] from the player's card of settings, heard at once; [keep]: let
/// go there, and kept for its book or show as the speed button keeps it.
pub fn tape_speed_to(window: &AppWindow, speed: f64, keep: bool) {
    with_now(|now| {
        let Some(tape) = now.tape() else { return };
        if keep && let Ok(shared) = db::open(&places::database()) {
            set_tape_speed(&shared, &tape_key_of(&tape.folder, &tape.id), speed);
        }
        if (now.speed - speed).abs() < 1e-9 {
            return;
        }
        now.speed = speed;
        now.player.set_speed(speed as f32, 1., Fade { ms: 0, equal_power: now.transitions.equal_power });
        tell_next(now);
    });
    shown(window);
}

/// Pauses what plays, plays what is paused, the phone told the same while the two play together.
fn toggle(window: &AppWindow) {
    let on = !with_now(|now| now.playing && now.ready && !now.ended).unwrap_or(false);
    // Linked, asked of the phone, which starts both; a pause is made here at once too (§7.4).
    if crate::linked::wants(if on { Want::Play } else { Want::Pause }) {
        if !on {
            crate::together::quietly(|| toggle_here(window));
        }
        return;
    }
    crate::together::by_hand(if on { Command::Play } else { Command::Pause });
    crate::together::quietly(|| toggle_here(window));
}

/// Pauses what plays, plays what is paused; with nothing chosen yet, the list from its first;
/// a song waiting in the queue from its menu, from its start; a queue put back as the window
/// opened, from where it was left.
fn toggle_here(window: &AppWindow) {
    // Stopped at the end of the queue: the song it stopped on again from its start, as the
    // phone's player plays an ended queue.
    // A queue put back as the window opened (put_back) from where it was left, a tape from where
    // its own place says.
    let waiting = with_now(|now| {
        let at = now.at_queue.filter(|_| !now.ready || now.ended)?;
        let tape = now.queue.get(at).is_some_and(|track| now.is_tape(track));
        let from = (!now.ended && !tape && now.at > 0.).then_some(now.at);
        Some((at, from))
    })
    .flatten();
    if let Some((at, from)) = waiting {
        return play_index_from(window, at, false, from);
    }
    let chosen = with_now(|now| {
        if now.at_queue.is_none() {
            return false;
        }
        now.held = None;
        let fade = Fade { ms: now.transitions.pause(), equal_power: now.transitions.equal_power };
        let tape = now.tape();
        now.listen_playing(!now.playing);
        if now.playing {
            now.player.pause(fade);
            // Run out and letting the song finish: stopped some other way, there is nothing
            // left to wait for. A wait for the end of a song asked for as such is kept.
            if now.sleep.finishing {
                reset_sleep(now);
            }
            if let Some(tape) = &tape {
                let at = now.at;
                tapes::places::with(|kept| now.keeper.paused(kept, &tape.id, at, tape.duration_sec, now_ms()));
            }
        } else {
            now.player.resume(fade);
            music_started(now);
            // Played again after a while: a little of it again first (smart rewind).
            if tape.is_some()
                && let Some(back) = now.keeper.resumed(now.at, now_ms())
            {
                now.player.seek(back, Fade { ms: now.transitions.seek(), equal_power: now.transitions.equal_power });
                now.at = back;
            }
        }
        now.playing = !now.playing;
        true
    });
    match chosen {
        Some(false) => play_row(window, 0),
        _ => {
            place_shown(window);
            sections::places_moved();
            shown(window);
            sleep_shown(window);
        }
    }
}

/// Next or Previous pressed, the phone told the same while the two play together.
fn skip(window: &AppWindow, forward: bool) {
    if crate::linked::wants(if forward { Want::Next } else { Want::Previous }) {
        return;
    }
    crate::together::by_hand(if forward { Command::Next } else { Command::Previous });
    crate::together::quietly(|| skip_here(window, forward));
}

/// Next or Previous pressed, as the phone's player goes (queue.rs): Next on to the song after,
/// round only with repeat all, nothing from the last; Previous back to the song before in a
/// song's first three seconds, else this one from its start. With nothing chosen yet, the list
/// from its first.
fn skip_here(window: &AppWindow, forward: bool) {
    enum Go {
        To(usize),
        Restart(usize),
        Nothing,
        First,
    }
    let go = with_now(|now| {
        let Some(here) = now.at_queue else { return Go::First };
        let count = now.queue.len();
        if forward {
            return next_pressed(here, count, now.repeat).map_or(Go::Nothing, Go::To);
        }
        let tape = now.queue.get(here).is_some_and(|track| now.is_tape(track));
        match previous_pressed(here, count, now.repeat, (now.at - now.part.from) * 1000., tape) {
            Back::To(at) => Go::To(at),
            Back::Restart => Go::Restart(here),
            Back::Nothing => Go::Nothing,
        }
    });
    match go {
        Some(Go::To(at)) => play_index(window, at, true),
        // A song that is not in the player yet is begun; one that is, is gone back to the start of.
        Some(Go::Restart(here)) => {
            if with_now(|now| now.ready && !now.ended) == Some(true) {
                seek(window, 0.);
            } else {
                play_index(window, here, false);
            }
        }
        Some(Go::First) => play_row(window, 0),
        Some(Go::Nothing) | None => {}
    }
}

/// The song after the one playing in the queue, round from the last to the first as [step]
/// goes, and the crossfade into it where the settings book one (Crossfader.book), told to the
/// player so that it goes on to it by itself. Told again whenever the song or the queue changes.
fn tell_next(now: &Now) {
    let Some(at) = now.at_queue.filter(|_| now.ready) else { return };
    let Some(current) = now.queue.get(at) else { return };
    // Nothing after a song the sleep timer stops the music at the end of; the same song again
    // with repeat one, round with repeat all.
    // Linked (§7.4), the phone's queue is followed as it is: no repeat or sleep of this
    // computer's, and the crossfade where the phone begins its own.
    let linked = crate::linked::is_linked();
    let stops_here = !linked && now.sleep.stops_here();
    let repeat = if linked { Repeat::Off } else { now.repeat };
    let next = if stops_here { None } else { after_end(at, now.queue.len(), repeat).and_then(|next| now.queue.get(next)) };
    let upcoming = next.map(|next| {
        // Reckoned by what is played of it: out of its part's end, in the file's time.
        let ms = |seconds: f64| (seconds * 1000.).round().max(0.) as u64;
        let duration_ms = ms(now.part.length(current.duration_sec));
        let next_ms = ms(now.part_of(next).length(next.duration_sec));
        // Nothing is crossfaded into a tape, as on the phone (its Prefix decodes no tape ahead),
        // nor out of one played at another speed. Songs at the music's speed, Nightcore's or
        // Slowed's, are crossfaded in their own time (Song::at_speed), as the phone's are under
        // the AudioTrack's speed.
        let tape = now.is_tape(next);
        let (speed, pitch) = if tape { (tape_speed(next), 1.) } else { (f64::from(now.music.speed), now.music.pitch) };
        let start = now
            .transitions
            .crossfade_start(duration_ms, next_ms, true, current.album.as_deref(), next.album.as_deref(), now.repeat == Repeat::One, stops_here)
            .filter(|_| !tape && (!now.is_tape(current) || now.speed == 1.))
            .map(|start| (now.part.from + start as f64 / 1000., (duration_ms - start) as f64 / 1000.));
        let start = if linked { crate::linked::crossfade_of(&current.id) } else { start };
        // A song into itself is a loop, which is joined without a gap.
        let crossfade = start.filter(|_| next.id != current.id).map(|(start, length)| MixPlan {
            from: current.id.clone(),
            to: next.id.clone(),
            start,
            length,
            equal_power: now.transitions.equal_power,
        });
        let source = Source { id: next.id.clone(), path: next.path.clone(), part: now.part_of(next), speed: speed as f32, pitch };
        Upcoming { source, crossfade }
    });
    now.player.next(current.id.clone(), upcoming);
    level(now);
}

/// The gains of the songs around the one playing worked out again (Normaliser.refresh): on
/// every change of song or queue, as the next song is.
fn level(now: &Now) {
    let Some(at) = now.at_queue.filter(|&at| now.ready && at < now.queue.len()) else { return };
    let (places, centre) = hearing_order(now.queue.len(), at);
    let order: Vec<(Queued, PathBuf)> = places
        .into_iter()
        .map(|i| {
            let track = &now.queue[i];
            let queued = Queued {
                id: track.id.clone(),
                album: track.album.clone(),
                folder: Some(track.folder.clone()),
                track_number: track.track.map_or(-1, i64::from),
                duration_sec: track.duration_sec,
            };
            (queued, track.path.clone())
        })
        .collect();
    now.normaliser.borrow_mut().refresh(now.even, &order, centre);
}

/// What the normaliser's thread found for song [id], on whatever thread it found it: taken to
/// the window's, and the gains worked out again with it.
fn gain_arrived(id: String, gain: Option<crate::audio::loudness::FileGain>, late: bool) {
    let _ = slint::invoke_from_event_loop(move || {
        with_now(|now| {
            let playing = now.at_queue.and_then(|at| now.queue.get(at)).map(|t| t.id.clone());
            now.normaliser.borrow_mut().arrived(id, gain, late, playing.as_deref());
            level(now);
        });
    });
}

/// Songs trimmed, or whole again ([changed]): their rows in the queue drawn again, the next song
/// and the way into it told anew. The one playing goes on as it was started (§5.4), but one
/// waiting to be played is at its new start.
pub fn trims_changed(window: &AppWindow, changed: &HashSet<String>) {
    with_now(|now| {
        now.queue_rows.ticks_changed(changed);
        if !now.ready {
            now.at_its_start();
        }
        tell_next(now);
    });
    place_shown(window);
    crate::handoff::playing_changed(true);
}

/// Whether a song is in the player, playing or paused: the equalizer is then shaping it.
pub fn is_playing() -> bool {
    with_now(|now| now.ready && now.at_queue.is_some()).unwrap_or(false)
}

/// Settings turned evening out loudness on or off: in force from here, nothing eased in.
pub fn loudness_changed(even: bool) {
    with_now(|now| {
        now.even = even;
        now.normaliser.borrow_mut().switched();
        level(now);
    });
}

/// The music played at [music] from now on (the Effects' Nightcore and Slowed, which keep it):
/// the song playing heard so at once from where it is, unless it is a tape, which keeps its own;
/// what comes next told again at it.
pub fn music_speed_to(music: MusicSpeed) {
    if crate::linked::wants(Want::Speed { speed: f64::from(music.speed), pitch: f64::from(music.pitch) }) {
        return;
    }
    with_now(|now| {
        if now.music == music {
            return;
        }
        now.music = music;
        if now.current().is_some_and(|track| !now.is_tape(track)) {
            now.speed = f64::from(music.speed);
            now.player.set_speed(music.speed, music.pitch, Fade { ms: now.transitions.seek(), equal_power: now.transitions.equal_power });
        }
        tell_next(now);
    });
}

/// Whether a tape is what plays: the music's speed and pitch are not offered over it.
pub fn tape_plays() -> bool {
    with_now(|now| now.tape().is_some()).unwrap_or(false)
}

/// Settings › Tapes turned smart rewind on or off: the tape playing goes by it from now.
pub fn smart_rewind_changed(on: bool) {
    with_now(|now| now.keeper.smart_rewind = on);
}

/// Settings › Tapes turned the clearer voice on or off: the tape playing heard by it now.
pub fn voice_clarity_changed() {
    if let Some(track) = with_now(|now| now.current().cloned()).flatten() {
        hear_as_tape(&track);
    }
}

/// The tape playing and where it is in it now, in seconds: what a mark is made of.
pub fn tape_now() -> Option<(Track, f64)> {
    with_now(|now| now.tape().map(|tape| (tape, now.at))).flatten()
}

/// The tape playing gone to [seconds] into it, and played from there where it was paused: gone
/// to is to be heard (MarksSheet's onSeek, MarksPage's play).
pub fn go_to(window: &AppWindow, seconds: f64) {
    seek(window, seconds);
    if with_now(|now| !now.playing).unwrap_or(false) {
        toggle(window);
    }
}

/// Whether [track] is a tape, which is heard as it was recorded: none of the music's equalizer
/// or effects over it (the phone's Tapes.playing, equalizer::tape_playing); its voice made
/// clearer where the tapes' switch says (Tapes.applyListening).
fn hear_as_tape(track: &Track) {
    let tape = with_now(|now| now.is_tape(track)).unwrap_or(false);
    equalizer::tape_playing(tape, tape && tapes::places::voice_clarity());
    read_skips(track, tape);
    // An episode of a show that fetches the next: the next fetched (the phone's fetchNextAfter,
    // asked as each tape begins), in the background, as it asks the queue and the database.
    if tape {
        let id = track.id.clone();
        let _ = std::thread::Builder::new().name("jukebox-podcasts-next".into()).spawn(move || jukebox_logic::podcasts::refresh::fetch_next_after(&id));
    }
}

/// The parts of [track] to pass over, where it is a [tape] and the switch is on (TapeKeeper's
/// readSkips); a tape fetched from a video not yet looked up asked of SponsorBlock now, in the
/// background, and kept found or not (prepareTape's readSkips: asked once).
fn read_skips(track: &Track, tape: bool) {
    use tapes::sponsors;
    let path = places::tape_settings();
    let on = tape && tapes::places::switch_at(&path, sponsors::SWITCH, true);
    let skips = if on { sponsors::skips_of(&path, &track.id) } else { Vec::new() };
    with_now(|now| now.skips = skips);
    if !on || sponsors::known(&path, &track.id) {
        return;
    }
    let Some(tapes::captions::Source::Video(video)) = tapes::captions::source_of(&track.id) else { return };
    let id = track.id.clone();
    std::thread::spawn(move || {
        let Some(found) = sponsors::look_up(&video) else { return };
        sponsors::keep(&places::tape_settings(), &id, &found);
        let _ = slint::invoke_from_event_loop(move || {
            with_now(|now| {
                if now.current().is_some_and(|track| track.id == id) {
                    now.skips = found;
                }
            });
        });
    });
}

/// Settings › Tapes turned passing over sponsors on or off: the tape playing goes by it now
/// (sponsorsTurnedOn, reskip).
pub fn sponsors_changed() {
    if let Some(track) = with_now(|now| now.current().cloned()).flatten() {
        let tape = with_now(|now| now.is_tape(&track)).unwrap_or(false);
        read_skips(&track, tape);
    }
}

/// The player has gone on by itself to song [id], the next one it was told of: the queue moves
/// on with it, nothing started again.
fn moved(window: &AppWindow, id: &str) {
    let track = with_now(|now| {
        let here = now.at_queue?;
        let count = now.queue.len();
        // The one after, as it was told; failing that, wherever it is after this one.
        let told = after_end(here, count, now.repeat).filter(|&at| now.queue[at].id == id);
        let at = told.or_else(|| (1..=count).map(|by| (here + by) % count).find(|&at| now.queue[at].id == id))?;
        // The tape run out by itself: heard to the end.
        if let Some(tape) = now.tape() {
            tapes::places::with(|kept| now.keeper.ran_out(kept, &tape.id, tape.duration_sec, now_ms()));
        }
        // Gone on by itself: heard to its end.
        now.listen_ended(true, false);
        now.at_queue = Some(at);
        now.transitions = transitions_read();
        now.at_its_start();
        let track = now.queue[at].clone();
        now.listen_began(&track);
        // Come on by itself from its top: a tape is sent on to where it was left.
        if now.is_tape(&track) {
            now.speed = tape_speed(&track);
            if let Some(to) = tapes::places::with(|kept| now.keeper.came_on(kept, &track.id, now_ms())) {
                now.player.seek(to, Fade { ms: 0, equal_power: now.transitions.equal_power });
                now.at = to;
            }
        } else {
            now.keeper.music_came_on();
            now.speed = f64::from(now.music.speed);
        }
        tell_next(now);
        Some(track)
    })
    .flatten();
    let Some(track) = track else { return };
    hear_as_tape(&track);
    place_shown(window);
    sections::places_moved();
    shown(window);
    see_to_end(window);
}

/// The bar's strip pulled on to the song at [at] in the queue (the phone's skipToIndex): played
/// from its start where a song was playing, as a skip is with its fade; where nothing was, it
/// waits there to be played, as the phone's player moved to it paused stays paused.
pub fn swiped_to(window: &AppWindow, at: usize) {
    // Linked: the queue from its song, played on both from the one chosen.
    if crate::linked::is_linked() && crate::together::by_hand_now() {
        let ids: Option<(Vec<String>, usize)> = with_now(|now| {
            let from = now.at_queue.unwrap_or(0).min(at);
            (crate::sync::live::window_of(&now.queue, from).into_iter().map(|track| track.id).collect(), at - from)
        });
        if let Some((tracks, index)) = ids {
            crate::linked::wants(Want::PlayThese { tracks, index });
        }
        return;
    }
    // Another song chosen here: no longer together with a phone.
    if with_now(|now| now.at_queue != Some(at)).unwrap_or(false) {
        crate::together::new_song_by_hand(window);
    }
    let playing = with_now(|now| {
        if at >= now.queue.len() {
            return None;
        }
        if now.playing && now.ready && !now.ended {
            return Some(true);
        }
        now.leave();
        now.listen_ended(false, false);
        now.at_queue = Some(at);
        now.ready = false;
        now.ended = false;
        now.at_its_start();
        Some(false)
    })
    .flatten();
    match playing {
        Some(true) => play_index(window, at, true),
        Some(false) => {
            place_shown(window);
            shown(window);
        }
        None => {}
    }
}

/// Goes to [seconds] into the song playing as the windows show it, counted from its part's start.
fn seek(window: &AppWindow, seconds: f64) {
    let from = with_now(|now| now.part.from).unwrap_or(0.);
    seek_file(window, from + seconds.clamp(0., f64::from(window.get_duration()).max(0.)));
}

/// Goes to [seconds] into the file of the song playing, the phone told the same while the two
/// play together.
fn seek_file(window: &AppWindow, seconds: f64) {
    let seconds = with_now(|now| {
        let length = now.current().map_or(0., |track| track.duration_sec);
        now.part.held(seconds.clamp(0., length.max(0.)))
    })
    .unwrap_or(0.);
    if crate::linked::wants(Want::Seek((seconds * 1000.).round() as i64)) {
        return;
    }
    crate::together::by_hand(Command::Seek((seconds * 1000.).round() as i64));
    crate::together::quietly(|| seek_here(window, seconds));
}

/// Goes to [seconds] into the file of the song playing.
fn seek_here(window: &AppWindow, seconds: f64) {
    with_now(|now| {
        let seconds = now.part.held(seconds);
        if now.at_queue.is_some() && now.ready {
            now.held = None;
            // A tape moved about in: where it was, kept.
            now.leave();
            now.player.seek(seconds, Fade { ms: now.transitions.seek(), equal_power: now.transitions.equal_power });
            now.at = seconds;
        }
    });
    place_shown(window);
    shown(window);
}

fn heard(window: &AppWindow, event: Event) {
    match event {
        // Nothing was after it, or what was could not be opened: on round the queue as before.
        Event::Ended => ended(window),
        Event::Moved(id) => moved(window, &id),
        Event::Failed => {
            with_now(|now| {
                now.listen_ended(false, false);
                now.playing = false;
            });
            shown(window);
        }
        Event::At(at) => {
            // Come into a part to pass over from its start: on to its end (TapeKeeper's skipper).
            let passed = with_now(|now| tapes::sponsors::skip_at(&now.skips, (at * 1000.) as i64)).flatten();
            if let Some(to) = passed {
                crate::together::quietly(|| seek_here(window, to as f64 / 1000.));
                return;
            }
            let kept = with_now(|now| {
                now.at = at;
                let tape = now.tape()?;
                let before = tapes::places::generation();
                tapes::places::with(|kept| now.keeper.playing(kept, &tape.id, at, tape.duration_sec, now_ms()));
                Some(before != tapes::places::generation())
            });
            place_shown(window);
            if kept.flatten() == Some(true) {
                sections::places_moved();
            }
            mini_line(window);
        }
    }
}

/// Where a song is put into the queue from its menu: straight after the one playing (Play next)
/// or at the end (Add to queue); or back in the place it was taken out of (its Undo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Next,
    End,
    At(usize),
}

/// Puts [track] into the queue at [place], as the phone's insertOne does (queue.rs): into an
/// empty queue as the whole of it, waiting to be played, since reaching for "play next" is
/// choosing not to press play; else in its place, the one playing kept where it is and the
/// player told what now comes after it.
pub fn insert(window: &AppWindow, track: Track, place: Place) {
    if crate::linked::wants(Want::QueueAdd { tracks: vec![track.id.clone()], put: if place == Place::Next { Put::Next } else { Put::End } }) {
        return;
    }
    let waiting = with_now(|now| {
        let current = now.at_queue.map_or(-1, |at| at as isize);
        let at = match place {
            Place::Next => play_next_position(current),
            Place::End => -1,
            Place::At(at) => at as isize,
        };
        match insert_plan(now.queue.len(), at) {
            Plan::Replace => {
                // A tape played until now: where it was, kept.
                now.leave();
                now.queue_id += 1;
                now.shuffle_light.put_out();
                now.auto_from = -1;
                now.dismissed = false;
                now.similar = false;
                now.ended = false;
                now.listen_ended(false, false);
                now.queue = vec![track];
                now.at_queue = Some(0);
                now.ready = false;
                now.playing = false;
                now.at_its_start();
                Some(())
            }
            Plan::Insert(at) => {
                // In front of any picked songs still to come: what somebody queued is never
                // buried under songs they did not choose (placeQueued).
                let (at, auto_from) = place_queued(now.queue.len(), now.auto_from, current, at as isize, place == Place::End);
                let at = at as usize;
                now.auto_from = auto_from;
                now.queue_id += 1;
                now.queue.insert(at, track);
                if current >= 0 {
                    now.at_queue = Some(index_after_insert(current, at as isize) as usize);
                }
                tell_next(now);
                None
            }
        }
    })
    .flatten();
    if waiting.is_some() {
        place_shown(window);
    }
    shown(window);
}

/// The queue as it was left when the window last closed (src/kept_queue.rs), put back waiting
/// at [at], [seconds] into it, paused, as a song put into an empty queue waits: nothing played,
/// nothing heard. Only into a queue with nothing in it.
pub fn put_back(window: &AppWindow, tracks: Vec<Track>, at: usize, seconds: f64) {
    let put = with_now(|now| {
        if !now.queue.is_empty() || now.at_queue.is_some() || at >= tracks.len() {
            return None;
        }
        let duration = tracks[at].duration_sec;
        let seconds = seconds.clamp(0., duration.max(0.));
        now.queue = tracks;
        now.queue_id += 1;
        now.at_queue = Some(at);
        now.ready = false;
        now.playing = false;
        now.ended = false;
        now.at_its_start();
        now.at = now.part.start_at(seconds);
        Some(())
    })
    .flatten();
    if put.is_none() {
        return;
    }
    place_shown(window);
    shown(window);
}

/// The queue's songs, which of them is in the player and how far into it, as it is to be kept
/// (src/kept_queue.rs); a queue run off its end at the start of its last song, which played again
/// at once would otherwise be over. None with nothing in the player.
pub fn queue_left() -> Option<(Vec<String>, usize, f64)> {
    with_now(|now| {
        let at = now.at_queue?;
        let ids = now.queue.iter().map(|track| track.id.clone()).collect();
        Some((ids, at, if now.ended { 0. } else { now.at }))
    })
    .flatten()
}

/// The song at [at] in the queue (a row of the player's queue), and its place.
pub fn queued(at: usize) -> Option<(Track, usize)> {
    with_now(|now| Some((now.queue.get(at)?.clone(), at))).flatten()
}

/// The song in the player now, playing or waiting to be (its heart's, its list button's).
pub fn in_player() -> Option<Track> {
    with_now(|now| now.at_queue.and_then(|at| now.queue.get(at)).cloned()).flatten()
}

/// The song the bar of what is playing shows: the one in the player, or, before anything has
/// been played, the first of the list, as a press of play would play it (`shown`). Its menu is
/// that song's: on the first start the bar showed one and holding it opened nothing.
pub fn on_the_bar() -> Option<Track> {
    with_now(|now| now.at_queue.and_then(|at| now.queue.get(at)).cloned().or_else(|| now.rows.shown_tracks().into_iter().next())).flatten()
}

/// How long the queue is and which of it is in the player (src/queue_choice.rs).
pub fn queue_shape() -> (usize, Option<usize>) {
    with_now(|now| (now.queue.len(), now.at_queue)).unwrap_or((0, None))
}

/// The songs of the queue, the tapes left out: a list made of it (the Lists tab's From the queue).
pub fn queued_songs() -> Vec<Track> {
    with_now(|now| now.queue.iter().filter(|track| !now.is_tape(track)).cloned().collect()).unwrap_or_default()
}

/// Takes the song at [index] out of the queue (removeFromQueue). The one playing taken out, what
/// slid into its place plays, or waits where nothing was playing; the last taken out, nothing does.
pub fn take_out(window: &AppWindow, index: usize) {
    let from = with_now(|now| now.at_queue.unwrap_or(0)).unwrap_or(0);
    if index >= from && crate::linked::wants(Want::QueueRemove(index - from)) {
        return;
    }
    let then = with_now(|now| {
        if index >= now.queue.len() {
            return None;
        }
        // A tape taken out as it plays: where it was, kept.
        if now.at_queue == Some(index) {
            now.leave();
        }
        now.queue.remove(index);
        now.queue_id += 1;
        now.auto_from = after_removing(now.auto_from, index as isize, now.queue.len());
        let here = now.at_queue?;
        if index != here {
            now.at_queue = Some(index_after_remove(here as isize, index as isize) as usize);
            tell_next(now);
            return None;
        }
        if now.queue.is_empty() {
            if now.playing {
                now.player.pause(Fade { ms: now.transitions.pause(), equal_power: now.transitions.equal_power });
            }
            now.listen_ended(false, false);
            now.at_queue = None;
            now.ready = false;
            now.playing = false;
            return None;
        }
        // Round to the first from the last, as the queue goes on (step).
        let at = index_after_remove(here as isize, index as isize) as usize % now.queue.len();
        if now.playing {
            return Some(Ok(at));
        }
        now.at_queue = Some(at);
        now.ready = false;
        now.at_its_start();
        Some(Err(()))
    })
    .flatten();
    match then {
        Some(Ok(at)) => play_index(window, at, true),
        // Waiting from its start, as a song put into the queue does.
        Some(Err(())) => {
            place_shown(window);
            shown(window);
        }
        None => shown(window),
    }
}

/// The large cover of the song playing, made on a thread of its own and shown when it is.
fn large_cover(window: &AppWindow, track: Track) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let cache = cache_folder();
        let root = db::open(&places::database()).map(|shared| places::music(&shared)).unwrap_or_default();
        let id = track.id.clone();
        // Cover flat's colour, the cover's as the phone reads it (CoverColour): none for no
        // cover, a paper sleeve or a grey one, the theme being then its default.
        let told = weak.clone();
        let colour_is = move |stops: Option<Vec<String>>| {
            let weak = told;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(window) = weak.upgrade() else { return };
                if with_now(|now| now.cover_of.as_deref() == Some(&id)) == Some(true) {
                    crate::look::cover_is(&window, stops);
                }
            });
        };
        let Some(path) = covers::large(&cache, &root, &track) else { return colour_is(None) };
        let sleeve = covers::is_sleeve(&path);
        let Ok(picture) = image::open(&path) else { return colour_is(None) };
        let reading = (!sleeve).then(|| crate::recap::cover_colour::reading_of(&picture, false)).flatten();
        colour_is(reading.and_then(|(stops, main)| jukebox_logic::look::worked::coloured_stops(stops, &main)));
        let picture = picture.to_rgb8();
        // The families of colour on it, for Cover glass's sky: none for a paper sleeve, whose
        // record has no cover (src/cover_sky); read off a small copy, as the phone samples it.
        let hues = (!sleeve).then(|| {
            let small = image::imageops::thumbnail(&picture, 64, 64);
            crate::cover_sky::hues_of(small.pixels().map(|p| p.0))
        });
        let large = path.clone();
        let (width, height, pixels) = (picture.width(), picture.height(), picture.into_raw());
        let id = track.id.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = weak.upgrade() else { return };
            // Still the song shown: a cover made late for one gone by is not shown for the next.
            if with_now(|now| now.cover_of.as_deref() == Some(&id)) == Some(true) {
                let buffer = SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&pixels, width, height);
                window.set_now_cover(Image::from_rgb8(buffer));
                // A record or a cassette wears a sleeve's own label (src/face).
                crate::face::stand_in_is(&window, sleeve);
                // And what moves with the music round it may be drawn in its colours.
                crate::face::music::cover_is(&window, large, sleeve);
                // And Cover glass's sky made of them.
                crate::cover_sky::cover_is(&window, hues);
            }
        });
    });
}

/// Whether the song playing now is one of [tracks] (useHoldsCurrent: the rack's record in front).
pub fn playing_one_of(tracks: &[Track]) -> bool {
    playing_id().is_some_and(|id| tracks.iter().any(|track| track.id == id))
}

/// Whether the song in the player is sounding now, not paused.
pub fn is_sounding() -> bool {
    with_now(|now| now.playing).unwrap_or(false)
}

/// The song playing now, by its id: the one whose file is not written to while it plays.
pub fn playing_id() -> Option<String> {
    with_now(|now| now.at_queue.and_then(|at| now.queue.get(at)).map(|track| track.id.clone())).flatten()
}

pub use crate::places::cache_folder;

/// The mini player, the player and the desktop's controls as they stand: the song playing,
/// the songs to come, the row it is in the list, whether it is playing.
fn shown(window: &AppWindow) {
    crate::stalls::timed("player shown", || shown_now(window));
}

fn shown_now(window: &AppWindow) {
    shown_in_player(window);
    // The Tapes view's buttons say Pause on what sounds and Continue on what does not: told once
    // the player is let go of, the view asking it again as it is drawn.
    if let Some((id, playing)) = with_now(|now| (now.at_queue.and_then(|at| now.queue.get(at)).map(|t| t.id.clone()), now.playing)) {
        sections::playing_is(id, playing);
    }
}

fn shown_in_player(window: &AppWindow) {
    // The queue as it is now, for what keeps a file while the queue has it (src/listen.rs).
    if let Some((ids, current, playing)) = with_now(|now| {
        let current = now.at_queue.and_then(|at| now.queue.get(at)).map(|track| track.id.clone());
        (now.queue.iter().map(|track| track.id.clone()).collect::<Vec<_>>(), current, now.playing)
    }) {
        crate::listen::queue_changed(ids.clone());
        // And Discover, which reads what is playing off the player (playerChanged).
        crate::discover::engine::player_changed(current, ids, playing);
    }
    with_now(|now| {
        let track = now.at_queue.and_then(|at| now.queue.get(at)).cloned();
        // Nothing chosen yet: the first of the list, as what a press of play would play.
        let showing = track.clone().or_else(|| now.rows.shown_tracks().into_iter().next());
        if let Some(showing) = &showing {
            window.set_now(now.rows.song_of(showing));
            if track.is_none() {
                window.set_duration(now.part_of(showing).length(showing.duration_sec) as f32);
            }
            if now.cover_of.as_deref() != Some(&showing.id) {
                now.cover_of = Some(showing.id.clone());
                large_cover(window, showing.clone());
            }
        }
        crate::lyrics::showing(window, showing.as_ref());
        window.set_playing(track.as_ref().and_then(|t| now.rows.row_of(&t.id)).map_or(-1, |row| row as i32));
        let on_page = track.as_ref().and_then(|t| now.page.row_of(&t.id)).map_or(-1, |row| row as i32);
        window.global::<Library>().set_page_playing(on_page);
        window.global::<crate::FolderTree>().set_playing(track.as_ref().map_or_else(slint::SharedString::default, |t| t.id.as_str().into()));
        crate::lists::now_playing(window, track.as_ref().map(|t| t.id.as_str()));
        // A listen written as the song changes: what was heard lately, made again.
        crate::quick::refresh(window);
        crate::lists::heart_for(window, track.as_ref().filter(|t| !now.is_tape(t)));
        show_jumps(window, now, track.as_ref(), false);
        window.set_is_playing(now.playing);
        let tape = window.global::<Tape>();
        tape.set_playing(track.as_ref().is_some_and(|t| now.is_tape(t)));
        crate::player_panel::tape_is(window, track.as_ref().is_some_and(|t| now.is_tape(t)), now.speed);
        tape.set_speed(speed_label(now.speed).into());
        crate::tapes::marks::player_shows(window, track.as_ref().filter(|t| now.is_tape(t)));
        tape.set_speed_said(tapes::said().speed(&speed_label(now.speed)).into());
        // The queue's rows given the queue again only where it changed; the one playing marked,
        // and shown where the player went to another song rather than the list being edited.
        if now.rows_of != now.queue_id {
            now.rows_of = now.queue_id;
            now.queue_rows.set(now.queue.clone());
            crate::queue_choice::queue_changed(window, now.queue.len());
        }
        let place = now.at_queue.and_then(|at| now.queue.get(at).map(|t| (t.id.clone(), at)));
        if place != now.shown_place && !now.kept {
            now.follow += 1;
        }
        now.shown_place = place;
        now.kept = false;
        let queue = window.global::<Queue>();
        queue.set_at(now.at_queue.map_or(-1, |at| at as i32));
        queue.set_follow(now.follow);
        let picks = divider_at(now.auto_from, now.queue.len());
        queue.set_picks(picks as i32);
        if picks >= 0 {
            let words = crate::player_panel::words();
            let kind = crate::next::plan::section_kind(now.queue[picks as usize..].iter().map(|t| t.id.as_str()));
            let heading = match kind {
                "fresh" => &words.auto.fresh,
                "mixed" => &words.auto.mixed,
                _ => &words.auto.library,
            };
            queue.set_picks_heading(heading.as_str().into());
            queue.set_picks_remove(words.auto.remove.as_str().into());
            queue.set_picks_remove_said(words.auto.remove_label.as_str().into());
            queue.set_picks_remove_hint(words.auto.remove_hint.as_str().into());
        }
        // The one playing's row on screen, the heading one of the rows, for the list to show it.
        queue.set_at_row(now.at_queue.map_or(-1, |at| shown_index(at as isize, picks) as i32));
        // The songs either side of the one shown, for the bar's strip to bring in (TrackStrip):
        // round the ends of the queue on repeat all, each with the line under its name.
        let queue = crate::mini::strip::Queue { centre: now.at_queue, count: now.queue.len(), round: now.repeat == Repeat::All };
        let side = |at: Option<usize>| {
            at.and_then(|at| now.queue.get(at)).map(|track| {
                let song = now.rows.song_of(track);
                let second = pages::second_line(&song.artist, track.album.as_deref(), false, 0., None);
                (song, second)
            })
        };
        crate::mini::bar::queue_is(window, queue, side(queue.behind()), side(queue.ahead()));
        // Over the queue, how many songs are in it, the one playing and those gone by too
        // (upNext(queue.length)).
        let tape_on = track.as_ref().is_some_and(|t| now.is_tape(t));
        let words = window.global::<crate::Words>();
        let mut say = words.get_say();
        say.up_next_heading = crate::words::up_next_heading(now.queue.len(), tape_on).into();
        say.up_next = crate::words::up_next(now.queue.len(), tape_on).into();
        words.set_say(say);
        let going = window.global::<Going>();
        going.set_repeat(match now.repeat {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => 2,
        });
        going.set_repeat_said(pages::repeat_said(now.repeat).into());
        // The tray's menu and tooltip (src/tray).
        let told = track.as_ref().map(|t| crate::tray::model::Playing { title: t.title.clone(), artist: t.artist.clone(), on: now.playing });
        crate::tray::playing_is(told);
        // Keep and let go beside its name, where it is Discover's or listened to (src/player_side.rs).
        crate::player_side::playing_is(window, track.as_ref().map(|t| t.id.clone()));
        // A song newly begun said in the system's notice, the window not in front (src/notify.rs).
        let cover = track.as_ref().and_then(|t| covers::small_for(&cache_folder(), t)).map(|path| path.to_string_lossy().to_string());
        crate::notify::playing(window, track.as_ref(), now.playing && now.ready && !now.ended, cover);
        let Some(keys) = now.keys.as_mut() else { return };
        if let Some(track) = &track {
            let cover = covers::small_for(&cache_folder(), track).map(|path| covers::url_of(&path));
            let _ = keys.set_metadata(MediaMetadata {
                title: Some(&track.title),
                artist: track.artist.as_deref(),
                album: track.album.as_deref(),
                cover_url: cover.as_deref(),
                duration: Some(Duration::from_secs_f64(now.part.length(track.duration_sec))),
            });
        }
        let progress = Some(MediaPosition(Duration::from_secs_f64((now.at - now.part.from).max(0.))));
        let _ = keys.set_playback(match (&track, now.playing) {
            (None, _) => MediaPlayback::Stopped,
            (Some(_), true) => MediaPlayback::Playing { progress },
            (Some(_), false) => MediaPlayback::Paused { progress },
        });
        tell_modes(now);
    });
    mini_line(window);
    // And a paired phone, which shows it to be continued there (src/handoff.rs).
    crate::handoff::playing_changed(false);
}

/// The app closing: the tape playing kept where it is (the service's saveCurrent as it stops).
pub fn stop() {
    with_now(|now| {
        now.leave();
        now.listen_ended(false, false);
    });
}

/// The player's shuffle and repeat and the sleep timer connected (`Going`, `Sleep`).
fn going(window: &AppWindow) {
    let going = window.global::<Going>();
    going.set_shuffle_said(pages::words().player.shuffle.as_str().into());
    let weak = window.as_weak();
    going.on_shuffle(move || {
        if let Some(window) = weak.upgrade() {
            shuffle(&window);
        }
    });
    let weak = window.as_weak();
    going.on_cycle_repeat(move || {
        if let Some(window) = weak.upgrade() {
            cycle_repeat(&window);
        }
    });
    let sleep = window.global::<Sleep>();
    let weak = window.as_weak();
    sleep.on_chose(move |at| {
        if let Some(window) = weak.upgrade() {
            sleep_chosen(&window, at.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    sleep.on_cancel_timer(move || {
        if let Some(window) = weak.upgrade() {
            with_now(reset_sleep);
            after_sleep_changed(&window);
        }
    });
    let weak = window.as_weak();
    sleep.on_let_finish(move |on| {
        if let Some(window) = weak.upgrade() {
            let_finish(&window, on);
        }
    });
    sleep_shown(window);
    // JUKEBOX_SLEEP=<minutes>|end sets the sleep timer, and JUKEBOX_SLEEP_CARD=1 opens its card:
    // for pictures of them.
    match std::env::var("JUKEBOX_SLEEP").ok().as_deref() {
        Some("end") => set_sleep(window, SleepTimer::end_of_track(true), None),
        Some(minutes) => {
            if let Some(minutes) = sleeping::minutes_from(minutes) {
                pause_after(window, minutes);
            }
        }
        None => {}
    }
    // Once the window is up, as the menus' pictures are (menu::when_asked): opening the player
    // puts away whatever card was open.
    if std::env::var_os("JUKEBOX_SLEEP_CARD").is_some() {
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::from_millis(700), move || {
            if let Some(window) = weak.upgrade() {
                window.set_player_open(true);
                window.global::<crate::Panel>().invoke_show(1);
            }
        });
    }
}

/// The queue shuffled round the song playing, again at each press (shuffleQueue): it plays on,
/// first now, everything else spread after it, the songs picked to follow kept at the end.
fn shuffle(window: &AppWindow) {
    if crate::linked::wants(Want::Shuffle(!crate::linked::shuffled())) {
        return;
    }
    with_now(|now| {
        let current = now.at_queue;
        // Only a queue that moves is a shuffled one: three songs or more, one of them playing.
        let moves = now.queue.len() >= 3 && current.is_some_and(|at| at < now.queue.len());
        let (order, at, auto_from) = shuffle_queue(&now.queue, current, now.auto_from, |t| artist_key(t.artist.as_deref()), &mut smart::coin());
        if moves {
            now.queue = order;
            now.at_queue = at;
            now.auto_from = auto_from;
            now.queue_id += 1;
            tell_next(now);
            // Lit on the desktop's controls a moment, then out: what is told after it.
            now.shuffle_light.light(|| {
                with_now(tell_modes);
            });
        }
    });
    shown(window);
}

/// The desktop's controls told the shuffle and the repeat, where either changed since they were
/// last told (or they asked for one: `told_modes` None).
fn tell_modes(now: &mut Now) {
    let modes = (now.shuffle_light.lit(), now.repeat);
    let Some(keys) = now.keys.as_mut() else { return };
    if now.told_modes != Some(modes) {
        now.told_modes = Some(modes);
        let _ = keys.set_shuffle(Some(modes.0));
        let _ = keys.set_loop(loop_of(modes.1));
    }
}

/// How long the desktop's controls show the shuffle lit after a shuffle.
const SHUFFLE_LIT: Duration = Duration::from_secs(1);

/// The shuffle as the desktop's controls show it (Plasma's media applet's button).
/// Shuffle here is something done once, the phone's press, not a mode the queue stays in: the
/// button lights as the queue is shuffled and goes out a second later ([SHUFFLE_LIT]), as a
/// button pressed does, ready to be pressed again. Lit all the while the queue stayed shuffled,
/// a second press of the applet's button asked for shuffle off rather than for another shuffle.
#[derive(Default)]
pub(crate) struct ShuffleLight {
    lit: Rc<std::cell::Cell<bool>>,
    timer: slint::Timer,
}

impl ShuffleLight {
    /// Lit now, again for the whole while if it was lit already; out [SHUFFLE_LIT] later, when
    /// [out] is called to tell it.
    pub(crate) fn light(&self, out: impl Fn() + 'static) {
        self.lit.set(true);
        let lit = self.lit.clone();
        self.timer.start(slint::TimerMode::SingleShot, SHUFFLE_LIT, move || {
            lit.set(false);
            out();
        });
    }

    /// Out at once: the queue replaced, or shuffle off asked for.
    pub(crate) fn put_out(&self) {
        self.timer.stop();
        self.lit.set(false);
    }

    pub(crate) fn lit(&self) -> bool {
        self.lit.get()
    }
}

/// The repeat round from off to all to one and back, kept under the phone's key.
fn cycle_repeat(window: &AppWindow) {
    let Some(repeat) = with_now(|now| now.repeat.next()) else { return };
    set_repeat(window, repeat);
}

/// The repeat as it is kept now, the paired phone's having arrived (sync).
pub fn repeat_arrived(window: &AppWindow) {
    let kept = Repeat::from(settings::read(next::REPEAT).as_deref());
    let changed = with_now(|now| {
        let changed = now.repeat != kept;
        now.repeat = kept;
        if changed {
            tell_next(now);
        }
        changed
    });
    if changed == Some(true) {
        shown(window);
        see_to_end(window);
    }
}

/// The player's repeat set, by its button or the desktop's controls, kept under the phone's key.
fn set_repeat(window: &AppWindow, repeat: Repeat) {
    if crate::linked::wants(Want::Repeat(repeat.key().into())) {
        return;
    }
    let changed = with_now(|now| {
        let changed = now.repeat != repeat;
        if changed {
            now.repeat = repeat;
            settings::write(next::REPEAT, now.repeat.key());
            tell_next(now);
        }
        changed
    });
    shown(window);
    if changed == Some(true) {
        see_to_end(window);
    }
}

/// The desktop's controls asking for shuffle on or off. The phone's shuffle is a press, not a
/// mode: on shuffles the queue round the song playing, again if it was shuffled already, as the
/// button does, and lights the button a second (ShuffleLight); off leaves the order as it is (the
/// order before is not kept to go back to) and puts the light out. Either way what
/// came of it is told back, even where nothing changed (a queue too short to shuffle: not lit),
/// for the applet to show it.
fn mpris_shuffle(window: &AppWindow, on: bool) {
    with_now(|now| now.told_modes = None);
    if on {
        shuffle(window);
    } else {
        with_now(|now| now.shuffle_light.put_out());
        shown(window);
    }
}

#[cfg(test)]
#[path = "mpris_tests.rs"]
mod mpris_tests;

/// The player's repeat as MPRIS says it: off None, all the whole Playlist, one the Track.
fn loop_of(repeat: Repeat) -> LoopStatus {
    match repeat {
        Repeat::Off => LoopStatus::None,
        Repeat::All => LoopStatus::Playlist,
        Repeat::One => LoopStatus::Track,
    }
}

/// The repeat MPRIS asks for, the other way round from [loop_of].
fn repeat_of(status: LoopStatus) -> Repeat {
    match status {
        LoopStatus::None => Repeat::Off,
        LoopStatus::Playlist => Repeat::All,
        LoopStatus::Track => Repeat::One,
    }
}

/// The song playing ended with nothing after it: the queue ran out with repeat off, the sleep
/// timer stopped the music at its end, or what was next could not be opened, which is gone on
/// from as before.
fn ended(window: &AppWindow) {
    enum Then {
        Play(usize),
        Stood,
    }
    let then = with_now(|now| {
        // Heard to its end.
        now.listen_ended(true, false);
        // A tape run out by itself is heard to the end.
        if let Some(tape) = now.tape() {
            now.at = tape.duration_sec;
            tapes::places::with(|kept| now.keeper.ran_out(kept, &tape.id, tape.duration_sec, now_ms()));
        }
        let here = now.at_queue?;
        // Linked, the end of the phone's window is stood at until its next word (§7.4).
        let linked = crate::linked::is_linked();
        let after = after_end(here, now.queue.len(), if linked { Repeat::Off } else { now.repeat });
        if !linked && now.sleep.stops_here() {
            // Gone to sleep at the end of a song: the next waits for the morning's press of play,
            // and nothing is begun under them (autoplayQueueEnded).
            reset_sleep(now);
            now.playing = false;
            now.ready = false;
            if let Some(next) = after {
                now.at_queue = Some(next);
            }
            now.at_its_start();
            return Some(Then::Stood);
        }
        match after {
            Some(next) => Some(Then::Play(next)),
            None => {
                now.ended = true;
                now.playing = false;
                Some(Then::Stood)
            }
        }
    })
    .flatten();
    match then {
        Some(Then::Play(at)) => play_index(window, at, false),
        Some(Then::Stood) => {
            place_shown(window);
            sections::places_moved();
            shown(window);
            sleep_shown(window);
            see_to_end(window);
        }
        None => {}
    }
}

/// The library's songs that may be picked: its music, not its tapes.
fn music_of(now: &Now) -> Vec<Track> {
    let root = now.rows.root();
    // Less what is set aside, which keeping the music going never picks (withoutSetAside).
    crate::upkeep::aside::without(now.rows.library().into_iter().filter(|track| !library::is_tape(&track.folder, &root)).collect())
}

/// Takes every song of [ids] out of the queue (useTrackMenu's erase): a queue entry is a copy of
/// the song made when it was queued, and its file gone would leave a row the player cannot open.
/// From the far end back, so that taking one out does not renumber those still to go; the one
/// playing too, the player moving on as it does when its row is taken out.
pub fn take_out_songs(window: &AppWindow, ids: &[String]) {
    let rows: Vec<usize> =
        with_now(|now| now.queue.iter().enumerate().filter(|(_, track)| ids.contains(&track.id)).map(|(at, _)| at).collect()).unwrap_or_default();
    for at in rows.into_iter().rev() {
        take_out(window, at);
    }
}

/// Whether the end of the queue wants seeing to, and seen to (the phone's autoplay controller):
/// on from a stop at an end that has picked songs after it now, or a batch of songs like these
/// picked on a thread of its own and added after everything, as Keep playing similar songs
/// says, or as a queue begun as similar songs asks once. Never with repeat on, never after a
/// tape.
fn see_to_end(window: &AppWindow) {
    // Linked, what plays next is the phone's to decide (§7.4).
    if crate::linked::is_linked() {
        return;
    }
    enum Asked {
        Resume(usize),
        /// Only time for Discover to be asked to get new songs ready.
        Prepare { queue: Vec<Track>, current: usize },
        Pick { music: Vec<Track>, queue: Vec<Track>, current: usize, mode: AutoplayMode, urgent: bool, similar: bool, last: HashSet<String>, basis: u64 },
    }
    let asked = with_now(|now| {
        // A queue begun as similar songs has its first batch from where the tap's choice says;
        // every other end of a queue as Keep playing similar songs says.
        let mode = if now.similar {
            match AutoplayMode::from(settings::read(next::ON_TAP_SIMILAR).as_deref()) {
                AutoplayMode::Off => AutoplayMode::Library,
                mode => mode,
            }
        } else {
            AutoplayMode::from(settings::read(next::AUTOPLAY).as_deref())
        };
        // Repeat all on a queue of one song waiting for its batch would play it on its own.
        let repeat = if now.similar && now.repeat == Repeat::All { Repeat::Off } else { now.repeat };
        let length = now.queue.len();
        let current = now.at_queue.map_or(-1, |at| at as isize);
        let standing = Standing {
            mode,
            repeat,
            dismissed: now.dismissed,
            length,
            current,
            ended: now.ended,
            next_is_picked: now.auto_from >= 0 && now.auto_from <= current + 1 && ((current + 1) as usize) < length,
        };
        if mode == AutoplayMode::Off || now.queue.last().is_some_and(|track| now.is_tape(track)) {
            return None;
        }
        match top_up(standing) {
            TopUp::None => None,
            TopUp::Prepare => {
                let about = (now.queue_id, length, current, now.ended);
                if now.prepared_about == Some(about) {
                    return None;
                }
                now.prepared_about = Some(about);
                Some(Asked::Prepare { queue: now.queue.clone(), current: current.max(0) as usize })
            }
            TopUp::Resume(at) => Some(Asked::Resume(at)),
            TopUp::Add { urgent } => {
                let about = (now.queue_id, length, current, now.ended);
                if now.asked_about == Some(about) {
                    return None;
                }
                now.asked_about = Some(about);
                Some(Asked::Pick {
                    music: music_of(now),
                    queue: now.queue.clone(),
                    current: current.max(0) as usize,
                    mode,
                    urgent,
                    similar: now.similar,
                    last: now.last_batch.clone(),
                    basis: now.queue_id,
                })
            }
        }
    })
    .flatten();
    match asked {
        Some(Asked::Resume(at)) => play_index(window, at, false),
        Some(Asked::Prepare { queue, current }) => {
            // Discover asked to get the next few near songs ready, nothing added yet.
            if let Some(source) = crate::discover::engine::autoplay_source() {
                std::thread::spawn(move || {
                    let shared = db::open(&places::database()).ok();
                    fresh_now(&source, &queue, current, shared.as_ref(), 0);
                });
            }
        }
        Some(Asked::Pick { music, queue, current, mode, urgent, similar, last, basis }) => {
            let weak = window.as_weak();
            let source = if mode == AutoplayMode::Library { None } else { crate::discover::engine::autoplay_source() };
            std::thread::spawn(move || {
                let shared = db::open(&places::database()).ok();
                let known = shared.as_ref().map(similar::read_known).unwrap_or_default();
                let sizes = BatchSizes::from(settings::read(next::AUTOPLAY_SIZES).as_deref());
                let plan = sizes.batch_for(mode);
                // New songs: whichever of Discover's are ready now, the nearest first; where none
                // can be had at all the library stands in for them, and where they are only not in
                // yet, with new songs only, nothing until the queue is down to its last song and
                // then a couple to bridge the gap (pick, controller.ts).
                let (fresh, trouble) = match &source {
                    Some(source) if plan.fresh > 0 => fresh_now(source, &queue, current, shared.as_ref(), plan.fresh as usize),
                    _ => (Vec::new(), (plan.fresh > 0).then_some(Trouble::Unavailable)),
                };
                let wanted = match mode {
                    AutoplayMode::Mixed => plan.library + plan.fresh - fresh.len() as u32,
                    AutoplayMode::Fresh if fresh.is_empty() => match trouble {
                        Some(Trouble::Waiting) => if urgent { next::plan::BRIDGE } else { 0 },
                        _ => sizes.library,
                    },
                    _ => plan.library,
                };
                let picked = similar::pick(&music, &known, shared.as_ref(), &queue, current, wanted as usize, similar, &last, now_ms(), &mut smart::coin());
                let lent: Vec<String> = fresh.iter().map(|track| track.id.clone()).collect();
                let tracks = if mode == AutoplayMode::Mixed {
                    next::plan::interleave(picked.tracks, fresh, 3)
                } else {
                    let after = queue.last().map(|t| similar::fold_name(crate::credit::split_credit(t.artist.as_deref(), None).first().map(String::as_str)));
                    let mut all = fresh;
                    all.extend(picked.tracks);
                    next::plan::apart(all, |t: &Track| similar::fold_name(crate::credit::split_credit(t.artist.as_deref(), None).first().map(String::as_str)), after)
                };
                let _ = slint::invoke_from_event_loop(move || {
                    if !lent.is_empty() {
                        crate::discover::engine::lend_to_autoplay(lent);
                    }
                    if let Some(window) = weak.upgrade() {
                        appended(&window, basis, tracks);
                    }
                });
            });
        }
        None => {}
    }
}

/// The songs picked for the queue [basis] added after everything (append): only onto that
/// queue, a changed one being looked at again; played at once where the queue had run out.
/// Why new songs were wanted and not added (FreshTrouble, and `waiting` for not in yet).
#[derive(Clone, Copy, PartialEq)]
enum Trouble {
    Unavailable,
    Waiting,
}

/// Discover's songs near the ones playing (pick's fresh half, controller.ts): the ready ones, the
/// nearest first, up to [count]; the next few near ones Discover is asked to get ready, and where
/// nothing it has is near, to look around the artists playing. Asked for even with no connection:
/// Discover waits for the one its settings allow.
fn fresh_now(source: &crate::discover::engine::Source, queue: &[Track], current: usize, shared: Option<&rusqlite::Connection>, count: usize) -> (Vec<Track>, Option<Trouble>) {
    use crate::next::fresh::{CALL_AT_ONCE, FreshItem, FreshSeed, choose_fresh, fresh_trouble};
    let known = shared.map(similar::read_known).unwrap_or_default();
    let none = similar::Known::default();
    let seeds: Vec<(usize, f64)> = similar::seeds_of(queue, current, |t| t.id.as_str());
    let fresh_seeds: Vec<FreshSeed> = seeds
        .iter()
        .map(|(at, weight)| {
            let t = &queue[*at];
            let candidate = similar::candidate_of(&t.id, &t.title, t.artist.as_deref(), t.album_artist.as_deref(), known.get(&t.id).unwrap_or(&none));
            FreshSeed { names: candidate.names, tags: candidate.tags, weight: *weight }
        })
        .collect();
    let items: Vec<FreshItem<Track>> =
        source.items.iter().map(|item| FreshItem { song: &item.song, track: item.track.clone(), heard: item.heard, lost: item.lost }).collect();
    let queued: HashSet<String> = queue.iter().map(|t| t.id.clone()).collect();
    let played = shared.map(|db| similar::played_since(db, now_ms() - 24 * 60 * 60 * 1000)).unwrap_or_default();
    let fold = |name: &str| similar::fold_name(Some(name));
    let choice = choose_fresh(&items, &source.pool, &fresh_seeds, &queued, &played, &fold, &|t: &Track| t.id.clone(), CALL_AT_ONCE.max(count));
    let problem = fresh_trouble(true, source.network, source.wifi_only);
    if !choice.call.is_empty() {
        crate::discover::engine::call_for_autoplay(choice.call.clone());
    }
    if choice.near == 0 {
        let mut artists: Vec<String> = Vec::new();
        for (at, _) in seeds.iter().take(2) {
            if let Some(first) = crate::credit::split_credit(queue[*at].artist.as_deref(), None).into_iter().next()
                && !artists.contains(&first)
            {
                artists.push(first);
            }
        }
        let _ = slint::invoke_from_event_loop(move || crate::discover::engine::grow_for_autoplay(artists));
    }
    let fresh: Vec<Track> = choice.ready.into_iter().take(count).collect();
    let trouble = (fresh.len() < count).then_some(if problem.is_some() { Trouble::Unavailable } else { Trouble::Waiting });
    (fresh, trouble)
}

fn appended(window: &AppWindow, basis: u64, tracks: Vec<Track>) {
    let start = with_now(|now| {
        if now.queue_id != basis {
            now.asked_about = None;
            return None;
        }
        if tracks.is_empty() {
            return None;
        }
        let at = now.queue.len();
        let current = now.at_queue.map_or(-1, |here| here as isize);
        // Joining the picks still to come, or beginning them: either way the end of the queue.
        if pending_from(now.auto_from, current, at) < 0 {
            now.auto_from = at as isize;
        }
        now.last_batch = tracks.iter().map(|track| track.id.clone()).collect();
        now.queue.extend(tracks);
        now.queue_id += 1;
        // Begun as similar songs, it has had them: from here it goes on as any queue does.
        now.similar = false;
        if now.ended {
            return Some(Some(at));
        }
        tell_next(now);
        Some(None)
    })
    .flatten();
    match start {
        Some(Some(at)) => play_index(window, at, false),
        Some(None) => shown(window),
        None => {}
    }
}

/// Music begun or played again: a duration that ran out while it was paused, before its late
/// wake, is done with, so that the wake does not come to stop music somebody asked for; and a
/// way down left by a timer that paused the music is lifted.
/// A preview takes the speaker as any player does (PreviewPlayer's audio focus): what plays
/// is paused, and stays so; nothing resumes it but a press.
pub fn give_speaker() {
    let Some(window) = crate::youtube::page::the_window() else { return };
    if with_now(|now| now.playing && now.at_queue.is_some()) == Some(true) {
        toggle(&window);
    }
}

fn music_started(now: &mut Now) {
    // The app's own player taking the speaker: a preview stops, and says so.
    crate::audio::preview::taken();
    crate::trimming::taken();
    if now.sleep.kind == Kind::Duration && !now.sleep.finishing && wind_down::now_ms() >= now.sleep.deadline {
        reset_sleep(now);
    }
    if now.sleep.kind == Kind::Off {
        now.player.wind_down.clear();
    }
}

/// Everything put back as if there had never been a timer (reset): the way down above all,
/// left in place a player that plays and cannot be heard.
fn reset_sleep(now: &mut Now) {
    now.player.wind_down.clear();
    now.sleep = SleepTimer::default();
    now.wake = None;
    now.ticking = None;
    tell_next(now);
}

/// A timer set, in place of any there was: the way down booked with it, and its wake.
fn set_sleep(window: &AppWindow, timer: SleepTimer, fade: Option<(u64, u64)>) {
    with_now(|now| {
        reset_sleep(now);
        now.sleep = timer;
        if let Some((from, to)) = fade {
            now.player.wind_down.over(from, to);
        }
        tell_next(now);
    });
    after_sleep_changed(window);
}

/// The wake at the timer's end and the countdown's ticking, as the timer now stands; and what
/// is shown of it.
fn after_sleep_changed(window: &AppWindow) {
    let due = with_now(|now| now.sleep.due_in(wind_down::now_ms())).flatten();
    let wake = due.map(|ms| {
        let weak = window.as_weak();
        let wake = slint::Timer::default();
        wake.start(slint::TimerMode::SingleShot, Duration::from_millis(ms), move || {
            if let Some(window) = weak.upgrade() {
                expire(&window);
            }
        });
        wake
    });
    let ticking = due.map(|_| {
        let weak = window.as_weak();
        let ticking = slint::Timer::default();
        ticking.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(window) = weak.upgrade() {
                sleep_shown(&window);
            }
        });
        ticking
    });
    with_now(|now| {
        now.wake = wake;
        now.ticking = ticking;
    });
    sleep_shown(window);
}

/// The time is up (expire): a song playing paused where it stands, or let finish where that
/// was asked; with nothing playing, the timer only goes.
fn expire(window: &AppWindow) {
    let early = with_now(|now| {
        if now.sleep.kind != Kind::Duration || now.sleep.finishing {
            return false;
        }
        if wind_down::now_ms() < now.sleep.deadline {
            return true;
        }
        match sleeping::at_expiry(now.playing, now.sleep.finish_track) {
            Expiry::Clear => reset_sleep(now),
            Expiry::Pause => {
                // Paused at once: the last half minute has taken it to silence already. Paused
                // and not stopped, the queue and the place in it for tomorrow's press of play;
                // the way down is lifted when the music is played again.
                now.player.pause(Fade { ms: 0, equal_power: now.transitions.equal_power });
                now.listen_playing(false);
                now.playing = false;
                if let Some(tape) = now.tape() {
                    let at = now.at;
                    tapes::places::with(|kept| now.keeper.paused(kept, &tape.id, at, tape.duration_sec, now_ms()));
                }
                reset_sleep(now);
                // Held silent until the card has been told of the pause, which the way down's
                // own end lets go of after a few seconds and a press of play at once.
                let silent = wind_down::now_ms();
                now.player.wind_down.over(silent.saturating_sub(1), silent);
            }
            Expiry::FinishTrack => {
                now.sleep.finishing = true;
                tell_next(now);
            }
        }
        false
    });
    if early == Some(true) {
        return after_sleep_changed(window);
    }
    with_now(|now| {
        now.wake = None;
        now.ticking = None;
    });
    sections::places_moved();
    shown(window);
    sleep_shown(window);
}

/// A chip of the sleep timer's card pressed: a duration, one typed, or the end of the song.
fn sleep_chosen(window: &AppWindow, at: usize) {
    let words = pages::words().sleep;
    let preferences = Preferences::from(settings::read(next::SLEEP_TIMER).as_deref());
    let chips = sleep_minutes(preferences);
    if let Some(&minutes) = chips.get(at) {
        return pause_after(window, minutes);
    }
    // Typed on a page of the player's card of settings, as the phone asks it.
    if at == chips.len() {
        let refused = words.refused.replace("{most}", &sleeping::MAX_SLEEP_MINUTES.to_string());
        let weak = window.as_weak();
        return crate::menu::prompt_in_panel(window, &words.how_many, &words.minutes, &preferences.minutes.to_string(), &words.start, move |typed| {
            let minutes = sleeping::minutes_from(&typed).ok_or_else(|| refused.clone())?;
            if let Some(window) = weak.upgrade() {
                pause_after(&window, minutes);
            }
            Ok(())
        });
    }
    let has_song = with_now(|now| now.at_queue.is_some()).unwrap_or(false);
    set_sleep(window, SleepTimer::end_of_track(has_song), None);
}

/// The music paused after [minutes], as last chosen, remembered for the next night.
fn pause_after(window: &AppWindow, minutes: u32) {
    let preferences = Preferences { minutes, ..Preferences::from(settings::read(next::SLEEP_TIMER).as_deref()) };
    settings::write(next::SLEEP_TIMER, &preferences.stored());
    let (timer, fade) = SleepTimer::duration(i64::from(minutes) * 60_000, preferences.finish_track, true, wind_down::now_ms());
    set_sleep(window, timer, fade);
}

/// Let the song finish, remembered, and applied to a timer already counting for what is left of
/// it (letTrackFinish): one already waiting for its song is left as it is.
fn let_finish(window: &AppWindow, on: bool) {
    let preferences = Preferences { finish_track: on, ..Preferences::from(settings::read(next::SLEEP_TIMER).as_deref()) };
    settings::write(next::SLEEP_TIMER, &preferences.stored());
    let left = with_now(|now| (now.sleep.kind == Kind::Duration && !now.sleep.finishing).then(|| now.sleep.deadline.saturating_sub(wind_down::now_ms()))).flatten();
    match left {
        Some(left) if left > sleeping::MIN_SLEEP_MS => {
            let (timer, fade) = SleepTimer::duration(left as i64, on, true, wind_down::now_ms());
            set_sleep(window, timer, fade);
        }
        _ => sleep_shown(window),
    }
}

/// The durations offered: the presets, and the last one typed where it is none of them.
fn sleep_minutes(preferences: Preferences) -> Vec<u32> {
    let mut minutes = sleeping::SLEEP_PRESETS.to_vec();
    if !minutes.contains(&preferences.minutes) {
        minutes.push(preferences.minutes);
    }
    minutes
}

/// The sleep timer as the player and its card show it: the countdown, what is read out for it
/// (in whole minutes, or it would be read every second), the line on the card, the chips and the
/// one it was started from.
fn sleep_shown(window: &AppWindow) {
    let Some((timer, tape)) = with_now(|now| (now.sleep, now.tape().is_some())) else { return };
    let words = pages::words().sleep;
    let preferences = Preferences::from(settings::read(next::SLEEP_TIMER).as_deref());
    let wall = now_ms() as f64;
    let shown = timer.shown(wind_down::now_ms(), wall);
    let line = sleeping::describe(&shown, wall, &words, tape);
    let left = sleeping::remaining_ms(&shown, wall);
    let spoken = left.map_or_else(
        || line.clone(),
        |left| sleeping::describe(&shown, wall - (60_000. - left % 60_000.) % 60_000., &words, tape),
    );
    let sleep = window.global::<Sleep>();
    // Beside the name of the sleep timer's tab, how long it has left (PlayerPanel's tabs).
    window.global::<crate::Panel>().set_sleep_left(left.map(sleeping::format_remaining).unwrap_or_default().into());
    sleep.set_running(shown.kind != Kind::Off);
    sleep.set_left(left.map_or_else(|| line.clone().unwrap_or_default(), sleeping::format_remaining).into());
    sleep.set_spoken(spoken.or(line.clone()).unwrap_or_default().into());
    sleep.set_line(line.unwrap_or_else(|| if tape { words.tape.about.clone() } else { words.about.clone() }).into());
    let minutes = sleep_minutes(preferences);
    let mut chips: Vec<slint::SharedString> = minutes.iter().map(|m| words.chip.say(i64::from(*m)).into()).collect();
    chips.push(words.custom.as_str().into());
    chips.push(if tape { words.tape.end_of_track.as_str() } else { words.end_of_track.as_str() }.into());
    let chosen = match shown.kind {
        Kind::Duration if !shown.finishing => minutes.iter().position(|&m| m == preferences.minutes).map_or(-1, |at| at as i32),
        Kind::EndOfTrack => chips.len() as i32 - 1,
        _ => -1,
    };
    crate::models::put(sleep.get_chips(), chips, |chips| sleep.set_chips(chips));
    sleep.set_chosen(chosen);
    sleep.set_finish_track(preferences.finish_track);
    let finish = if tape { &words.tape.finish } else { &words.finish };
    sleep.set_title(words.title.as_str().into());
    sleep.set_cancel(words.cancel_short.as_str().into());
    sleep.set_cancel_said(words.cancel.as_str().into());
    sleep.set_finish_title(finish.title.as_str().into());
    sleep.set_finish_note(finish.note.as_str().into());
}

/// The mini player's line under the name, as Settings › Mini player says (pages.rs).
fn mini_line(window: &AppWindow) {
    with_now(|now| {
        let track = now.at_queue.and_then(|at| now.queue.get(at));
        let Some(track) = track.cloned().or_else(|| now.rows.shown_tracks().into_iter().next()) else { return };
        let song = now.rows.song_of(&track);
        let next = now.at_queue.and_then(|at| now.queue.get(at + 1)).map(|next| next.title.clone());
        let playing = now.at_queue.is_some();
        let left = (f64::from(window.get_duration()) - (now.at - now.part.from)).max(0.);
        let line = pages::second_line(&song.artist, track.album.as_deref(), playing, left, next.as_deref());
        window.global::<crate::MiniLook>().set_second(line.into());
    });
}

/// Settings › Mini player changed what the line under the name says.
pub fn line_changed(window: &AppWindow) {
    mini_line(window);
}

