//! What the player's buttons do when they are pressed again and again (the phone's `ui/heart.ts`,
//! `ui/playerFun.ts`, `ui/spinner.ts` and the tables in PlayerSheet.tsx and Shuffle.tsx): how
//! presses close together add up to a run, how far into a run each press is (its mood), what a
//! press of the heart and of the lyrics button lets go, how hard shuffle shakes, how far repeat
//! turns, and the record that turns with momentum. Nothing here knows about a window;
//! `ui/fun.slint` draws it.
//! The heart keeps nothing: pressing it puts the song in Favorites or takes it out, and pressing
//! it again and again sends more hearts, and stranger ones; that is all it is for.

/// Presses no further apart than this are one run.
pub const RUN_GAP_MS: i64 = 650;

/// How a run is going: more is let go at each press, and from `Storm` on it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    One,
    Flurry,
    Storm,
    Frenzy,
    Glory,
}

/// How many presses into a run each mood begins.
const FLURRY_AT: u32 = 8;
const STORM_AT: u32 = 18;
const FRENZY_AT: u32 = 30;
/// Some seconds of it without a pause: nobody gets here by accident.
pub const GLORY_AT: u32 = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub count: u32,
    pub at: i64,
}

/// The run after a press at [now]: one longer, or begun again where the last press was too long ago.
pub fn pressed(run: Run, now: i64) -> Run {
    Run { count: if now - run.at <= RUN_GAP_MS { run.count + 1 } else { 1 }, at: now }
}

pub fn mood_of(run: Run) -> Mood {
    match run.count {
        n if n >= GLORY_AT => Mood::Glory,
        n if n >= FRENZY_AT => Mood::Frenzy,
        n if n >= STORM_AT => Mood::Storm,
        n if n >= FLURRY_AT => Mood::Flurry,
        _ => Mood::One,
    }
}

/// One heart on its way up. Every length is a share of how far the tallest may rise.
#[derive(Clone, Debug, PartialEq)]
pub struct Flight {
    pub key: String,
    /// How far to one side it ends up, from -1 to 1.
    pub drift: f64,
    /// How far it rises, from nought to one.
    pub rise: f64,
    /// Its size, in times the button's own heart.
    pub size: f64,
    /// Degrees it has turned by the top.
    pub turn: f64,
    pub ms: f64,
    /// Milliseconds it waits before setting off, so that several let go at once do not go as one.
    pub wait: f64,
    /// Which of the mood's colours it wears.
    pub shade: u32,
    /// One that swells where it stands and does not rise: the heart of a frenzy.
    pub swell: bool,
    /// The mood it was let go in, which is what it wears however the run goes on.
    pub mood: Mood,
    /// For one that does not come from the button at all: where in the window it appears, each
    /// from nought to one. It glitters there and drifts up a little; `rise` and `drift` are not read.
    pub at: Option<(f64, f64)>,
    /// A glint and not a heart.
    pub spark: bool,
}

fn per_press(mood: Mood) -> usize {
    match mood {
        Mood::One => 1,
        Mood::Flurry => 3,
        Mood::Storm => 6,
        Mood::Frenzy => 9,
        Mood::Glory => 7,
    }
}

/// What the whole window is given at each press of a run at its very height, and at the press that reaches it.
const GLITTER_HEARTS: usize = 7;
const GLITTER_SPARKS: usize = 6;
const GLITTER_AT_FIRST: usize = 34;

/// What a press lets go.
///
/// One heart, straight up, for a press by itself. A run fans them out, then makes them many,
/// bigger and turning, and at its height adds one that swells over the whole button at every
/// fourth press. Kept up for some seconds it stops being about the button: hearts and glints
/// come out all over the window, a great many at the press that gets there and more at every
/// press after. [random] is where the variety comes from, handed in so that a test can know
/// what it will be.
pub fn flights_of(run: Run, random: &mut dyn FnMut() -> f64) -> Vec<Flight> {
    let mood = mood_of(run);
    let wild = matches!(mood, Mood::Storm | Mood::Frenzy | Mood::Glory);
    let mut flights = Vec::new();
    for index in 0..per_press(mood) {
        let spread = match mood {
            Mood::One => 0.18,
            Mood::Flurry => 0.55,
            _ => 1.0,
        };
        flights.push(Flight {
            key: format!("{}-{}-{index}", run.at, run.count),
            drift: (random() * 2.0 - 1.0) * spread,
            rise: if mood == Mood::One { 0.55 + random() * 0.15 } else { 0.5 + random() * 0.5 },
            size: if wild { 0.8 + random() * 1.3 } else { 0.9 + random() * 0.4 },
            turn: if wild { (random() * 2.0 - 1.0) * 70.0 } else { (random() * 2.0 - 1.0) * 18.0 },
            ms: 900.0 + random() * if wild { 900.0 } else { 400.0 },
            wait: if index == 0 { 0.0 } else { random() * 160.0 },
            shade: (random() * 1000.0).floor() as u32,
            swell: false,
            mood,
            at: None,
            spark: false,
        });
    }
    if matches!(mood, Mood::Frenzy | Mood::Glory) && run.count % 4 == 0 {
        flights.push(Flight {
            key: format!("{}-{}-swell", run.at, run.count),
            drift: 0.0,
            rise: 0.35,
            size: 4.5,
            turn: 0.0,
            ms: 700.0,
            wait: 0.0,
            shade: 0,
            swell: true,
            mood,
            at: None,
            spark: false,
        });
    }
    if mood == Mood::Glory {
        let first = run.count == GLORY_AT;
        let hearts = GLITTER_HEARTS + if first { GLITTER_AT_FIRST } else { 0 };
        let sparks = GLITTER_SPARKS + if first { GLITTER_AT_FIRST / 2 } else { 0 };
        for index in 0..hearts + sparks {
            let spark = index >= hearts;
            flights.push(Flight {
                key: format!("{}-{}-{}-{index}", run.at, run.count, if spark { "spark" } else { "glitter" }),
                drift: 0.0,
                rise: 0.0,
                size: if spark { 0.5 + random() * 0.9 } else { 0.9 + random() * 2.2 },
                turn: (random() * 2.0 - 1.0) * 35.0,
                ms: if spark { 700.0 + random() * 900.0 } else { 1500.0 + random() * 1500.0 },
                // Not all at once: the window fills over most of a second, which is what makes it a shower.
                wait: random() * if first { 900.0 } else { 350.0 },
                shade: (random() * 1000.0).floor() as u32,
                swell: false,
                mood,
                at: Some((random(), random())),
                spark,
            });
        }
    }
    flights
}

/// No more than this many are in the air; a longer run lets the oldest go.
pub const MOST_AT_ONCE: usize = 160;

/// What a heart wears, as hue (degrees), saturation and lightness (shares), or None for the
/// theme's accent. The accent until a run of presses has earned something else: then reds and
/// pinks, and at its height every colour there is. These are the only colours in the app that
/// no theme chose, and they are meant to look it (the phone's `colourOf`).
pub fn colour_of(flight: &Flight) -> Option<(f64, f64, f64)> {
    let shade = flight.shade;
    match flight.mood {
        // Gold and near white among the colours, which is most of what glitter is.
        Mood::Glory if flight.spark => {
            Some(if shade % 3 == 0 { (0.0, 0.0, 1.0) } else { ((40 + shade % 20) as f64, 1.0, (76 + shade % 16) as f64 / 100.0) })
        }
        Mood::Glory => Some(if shade % 4 == 0 { ((42 + shade % 14) as f64, 1.0, 0.72) } else { ((shade % 360) as f64, 0.96, 0.68) }),
        Mood::Frenzy => Some(((shade % 360) as f64, 0.92, 0.64)),
        Mood::Storm => Some(((325 + shade % 40) as f64, 0.90, (58 + shade % 14) as f64 / 100.0)),
        _ => None,
    }
}

impl Mood {
    /// Its place in the run, nought for a press by itself to four at its height, as the window
    /// reads the tables by it.
    pub fn step(self) -> i32 {
        match self {
            Mood::One => 0,
            Mood::Flurry => 1,
            Mood::Storm => 2,
            Mood::Frenzy => 3,
            Mood::Glory => 4,
        }
    }
}

/// How many times the shuffle button turns at a press, by how far into a run it is (Shuffle.tsx's TURNS).
pub fn shuffle_turns(mood: Mood) -> i32 {
    match mood {
        Mood::One => 1,
        Mood::Flurry => 2,
        Mood::Storm => 3,
        Mood::Frenzy => 4,
        Mood::Glory => 6,
    }
}

/// How far the queue and the whole player shake at a press of shuffle, in times a nudge
/// (PlayerSheet.tsx's SHAKE).
pub fn shake(mood: Mood) -> (f64, f64) {
    match mood {
        Mood::One => (1.0, 0.0),
        Mood::Flurry => (1.4, 0.0),
        Mood::Storm => (2.0, 0.5),
        Mood::Frenzy => (2.8, 1.5),
        Mood::Glory => (3.5, 2.6),
    }
}

/// How far the repeat button turns at a press, in turns, and how much a press adds to the
/// record's speed in turns a second (PlayerSheet.tsx's RECORD_TURNS).
pub fn repeat_turns(mood: Mood) -> (f64, f64) {
    match mood {
        Mood::One => (1.0, 0.0),
        Mood::Flurry => (1.0, 0.25),
        Mood::Storm => (1.0, 0.35),
        Mood::Frenzy => (2.0, 0.45),
        Mood::Glory => (2.0, 0.6),
    }
}

/// How far the repeat button turns at press [count] of a run in [mood]: the other way at every
/// other press, and always by whole turns, so that one movement leaves it upright. It went half
/// way and then on to upright, and the two were seen as two turns.
pub fn repeat_turn(count: u32, mood: Mood) -> f64 {
    if count % 2 == 0 { -repeat_turns(mood).0 } else { repeat_turns(mood).0 }
}

/// The longest the record goes on after the last press of repeat; at the fastest it runs down in
/// about eight seconds, and is stopped here if it has somehow not.
pub const RECORD_LIMIT_MS: u64 = 11_000;

/// Something that turns with momentum (the phone's useSpinner): each kick adds to how fast it is
/// going, and when the kicks stop it runs down under friction and comes to rest on a whole turn.
/// In turns, and turns a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spinner {
    pub angle: f64,
    pub speed: f64,
    /// On its way to rest: from where, to which whole turn, over how long, and how far in.
    pub settling: Option<Settling>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settling {
    pub from: f64,
    pub to: f64,
    pub ms: f64,
    pub done: f64,
}

const FRICTION: f64 = 0.45;
const STOPPING: f64 = 0.08;
const SETTLE_BELOW: f64 = 0.35;
/// Turns a second, at most: past this a picture is a blur.
const MOST_SPEED: f64 = 6.0;

impl Spinner {
    /// Faster by [turns_per_second]; caught on its way to rest, it carries on from where it got to.
    pub fn kick(&mut self, turns_per_second: f64) {
        self.settling = None;
        self.speed = (self.speed + turns_per_second).min(MOST_SPEED);
    }

    /// Moved on by [ms]: true while it still turns, false once at rest on a whole turn.
    pub fn step(&mut self, ms: f64) -> bool {
        if let Some(settling) = &mut self.settling {
            settling.done = (settling.done + ms).min(settling.ms);
            let t = settling.done / settling.ms;
            self.angle = settling.from + (settling.to - settling.from) * (1.0 - (1.0 - t) * (1.0 - t));
            if settling.done >= settling.ms {
                self.angle = settling.to;
                self.speed = 0.0;
                self.settling = None;
                return false;
            }
            return true;
        }
        let seconds = (ms / 1000.0).min(0.05);
        self.angle += self.speed * seconds;
        // Friction: about a third of the speed gone each second, and a little more when slow.
        self.speed = (self.speed * (-FRICTION * seconds).exp() - STOPPING * seconds).max(0.0);
        if self.speed > SETTLE_BELOW {
            return true;
        }
        // Slow enough: onto the next whole turn, so that what turns is upright when it stops.
        let to = self.angle.ceil();
        let left = to - self.angle;
        let ms = (left / self.speed.max(0.2) * 2000.0).clamp(200.0, 1400.0);
        self.settling = Some(Settling { from: self.angle, to, ms, done: 0.0 });
        true
    }

    /// Brought to rest at once, upright.
    pub fn stop(&mut self) {
        self.speed = 0.0;
        self.settling = None;
        self.angle = self.angle.round();
    }

    pub fn turning(&self) -> bool {
        self.speed > 0.0 || self.settling.is_some()
    }
}

/// The song's own words where it has lyrics, its name and its artist's where it has not; each
/// once, in order (playerFun.ts's wordsOf).
pub fn words_of(lyrics: Option<&crate::lyrics::local::Lyrics>, title: &str, artist: Option<&str>) -> Vec<String> {
    let lines = lines_of(lyrics);
    let source = if lines.is_empty() { format!("{title} {}", artist.unwrap_or("")) } else { lines.join(" ") };
    let mut seen = std::collections::HashSet::new();
    let mut words = Vec::new();
    for word in source.split_whitespace() {
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        if bare.chars().count() < 2 || !seen.insert(bare.to_lowercase()) {
            continue;
        }
        words.push(bare.to_string());
    }
    if words.is_empty() { vec![title.to_string()] } else { words }
}

/// The lines of the lyrics, without the timings a synced copy carries and without the empty ones.
pub fn lines_of(lyrics: Option<&crate::lyrics::local::Lyrics>) -> Vec<String> {
    let text = lyrics.and_then(|l| l.plain.as_deref().or(l.synced.as_deref())).unwrap_or("");
    let timing = regex::Regex::new(r"\[[^\]]*\]").expect("a pattern");
    text.split('\n').map(|line| timing.replace_all(line, "").trim().to_string()).filter(|line| !line.is_empty()).collect()
}

/// One word on its way: up from the button, or down the window. Lengths are shares of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Flying {
    pub key: String,
    pub text: String,
    /// Rising from the button, or one of the lines falling over everything.
    pub falls: bool,
    /// For a falling line, where across the window, from nought to one; for a rising word, how
    /// far to one side, from -1 to 1.
    pub x: f64,
    pub size: f64,
    pub turn: f64,
    pub ms: f64,
    pub wait: f64,
}

fn words_per_press(mood: Mood) -> usize {
    match mood {
        Mood::One => 0,
        Mood::Flurry => 2,
        Mood::Storm => 3,
        Mood::Frenzy | Mood::Glory => 4,
    }
}

/// Lines over the window at the press that reaches the height of a run, and at each press after.
const RAIN_FIRST: usize = 18;
const RAIN_AFTER: usize = 6;

/// What a press of the lyrics button lets go, [run] presses into a run, out of [words] and [lines].
pub fn flying_of(run: Run, words: &[String], lines: &[String], random: &mut dyn FnMut() -> f64) -> Vec<Flying> {
    let mood = mood_of(run);
    let mut flying = Vec::new();
    let pick = |from: &[String], random: &mut dyn FnMut() -> f64| from[((random() * from.len() as f64).floor() as usize).min(from.len() - 1)].clone();
    if !words.is_empty() {
        for index in 0..words_per_press(mood) {
            flying.push(Flying {
                key: format!("{}-{}-w{index}", run.at, run.count),
                text: pick(words, random),
                falls: false,
                x: random() * 2.0 - 1.0,
                size: if mood == Mood::Flurry { 14.0 + random() * 4.0 } else { 15.0 + random() * 9.0 },
                turn: (random() * 2.0 - 1.0) * if mood == Mood::Flurry { 10.0 } else { 30.0 },
                ms: 1100.0 + random() * 700.0,
                wait: if index == 0 { 0.0 } else { random() * 150.0 },
            });
        }
    }
    if mood == Mood::Glory {
        let first = run.count == GLORY_AT;
        let from = if lines.is_empty() { words } else { lines };
        let count = if first { RAIN_FIRST } else { RAIN_AFTER };
        for index in 0..if from.is_empty() { 0 } else { count } {
            flying.push(Flying {
                key: format!("{}-{}-r{index}", run.at, run.count),
                text: pick(from, random),
                falls: true,
                x: random(),
                size: 13.0 + random() * 13.0,
                turn: (random() * 2.0 - 1.0) * 8.0,
                ms: 1800.0 + random() * 1600.0,
                wait: random() * if first { 900.0 } else { 300.0 },
            });
        }
    }
    flying
}

/// No more than this many words are in the window at once. A longer run lets the newest go rather
/// than the oldest: a line half way down taken away for a new one at the top looked like the rain
/// starting over at every press.
pub const MOST_FLYING: usize = 90;

/// How many of [more] there is room for beside [now] words in the air.
pub fn room_for(now: usize, more: usize) -> usize {
    more.min(MOST_FLYING.saturating_sub(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady() -> impl FnMut() -> f64 {
        let mut at = 0.0;
        move || {
            at = (at + 0.37) % 1.0;
            at
        }
    }

    fn run_of(count: u32) -> Run {
        Run { count, at: 1000 }
    }

    #[test]
    fn presses_close_together_are_one_run() {
        let run = pressed(Run::default(), 10_000);
        assert_eq!(run.count, 1);
        let run = pressed(run, 10_000 + RUN_GAP_MS);
        assert_eq!(run.count, 2);
        let run = pressed(run, 10_000 + RUN_GAP_MS * 3);
        assert_eq!(run.count, 1, "too long after: begun again");
    }

    #[test]
    fn a_run_grows_through_its_moods() {
        assert_eq!(mood_of(run_of(1)), Mood::One);
        assert_eq!(mood_of(run_of(8)), Mood::Flurry);
        assert_eq!(mood_of(run_of(18)), Mood::Storm);
        assert_eq!(mood_of(run_of(30)), Mood::Frenzy);
        assert_eq!(mood_of(run_of(50)), Mood::Glory);
    }

    #[test]
    fn each_press_lets_go_as_much_as_its_mood_says() {
        let mut random = steady();
        assert_eq!(flights_of(run_of(1), &mut random).len(), 1);
        assert_eq!(flights_of(run_of(9), &mut random).len(), 3);
        assert_eq!(flights_of(run_of(19), &mut random).len(), 6);
        assert_eq!(flights_of(run_of(31), &mut random).len(), 9);
        // Every fourth press of a frenzy, one more that swells.
        let swelling = flights_of(run_of(32), &mut random);
        assert_eq!(swelling.len(), 10);
        assert!(swelling.last().unwrap().swell);
        // The press that reaches glory showers the window; those after it less.
        let first = flights_of(run_of(GLORY_AT), &mut random);
        assert_eq!(first.iter().filter(|f| f.at.is_some()).count(), 7 + 34 + 6 + 17);
        let after = flights_of(run_of(GLORY_AT + 1), &mut random);
        assert_eq!(after.iter().filter(|f| f.at.is_some()).count(), 7 + 6);
    }

    #[test]
    fn a_press_by_itself_goes_nearly_straight_up_in_the_accent() {
        let flights = flights_of(run_of(1), &mut steady());
        let flight = &flights[0];
        assert!(flight.drift.abs() <= 0.18);
        assert!((0.55..=0.7).contains(&flight.rise));
        assert_eq!(flight.wait, 0.0);
        assert_eq!(colour_of(flight), None);
    }

    #[test]
    fn the_repeat_button_comes_to_rest_upright() {
        assert_eq!(repeat_turn(1, Mood::One), 1.0);
        assert_eq!(repeat_turn(2, Mood::One), -1.0);
        for mood in [Mood::One, Mood::Flurry, Mood::Storm, Mood::Frenzy, Mood::Glory] {
            assert_eq!(repeat_turn(1, mood).fract(), 0.0, "{mood:?} leaves it on its side");
        }
    }

    #[test]
    fn the_record_runs_down_and_rests_on_a_whole_turn() {
        let mut record = Spinner::default();
        record.kick(0.6);
        record.kick(0.6);
        let mut steps = 0;
        while record.step(16.0) {
            steps += 1;
            assert!(steps < 2_000, "it comes to rest");
        }
        assert_eq!(record.angle, record.angle.round());
        assert!(record.angle >= 1.0);
        assert!(!record.turning());
        // Kicked again and again, it is never faster than a blur.
        for _ in 0..40 {
            record.kick(0.6);
        }
        assert!(record.speed <= 6.0);
    }

    #[test]
    fn words_are_the_songs_own_each_once() {
        let lyrics = crate::lyrics::local::Lyrics { plain: None, synced: Some("[00:01.00] Hello, hello!\n[00:02.00] it's me\n\n".into()) };
        assert_eq!(words_of(Some(&lyrics), "Song", None), vec!["Hello", "it's", "me"]);
        assert_eq!(lines_of(Some(&lyrics)), vec!["Hello, hello!", "it's me"]);
        assert_eq!(words_of(None, "Kuzu Kuzu", Some("Tarkan")), vec!["Kuzu", "Tarkan"]);
        assert_eq!(words_of(None, "A", None), vec!["A"], "the name itself where nothing else will do");
    }

    #[test]
    fn the_lyrics_button_lets_words_go_from_a_flurry_and_rain_at_its_height() {
        let words: Vec<String> = vec!["one".into(), "two".into()];
        let lines: Vec<String> = vec!["a line".into()];
        assert!(flying_of(run_of(1), &words, &lines, &mut steady()).is_empty());
        assert_eq!(flying_of(run_of(9), &words, &lines, &mut steady()).len(), 2);
        let first = flying_of(run_of(GLORY_AT), &words, &lines, &mut steady());
        assert_eq!(first.iter().filter(|f| f.falls).count(), 18);
        assert!(first.iter().filter(|f| f.falls).all(|f| f.text == "a line"));
        assert_eq!(room_for(85, 10), 5);
    }

    #[test]
    fn the_keys_of_one_press_differ() {
        let flights = flights_of(run_of(GLORY_AT), &mut steady());
        let mut keys: Vec<&str> = flights.iter().map(|f| f.key.as_str()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), flights.len());
    }
}
