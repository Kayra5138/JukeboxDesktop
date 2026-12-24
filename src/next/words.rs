//! The words of what plays next, the phone's own in the language in use (the words' `next`,
//! src/words): Settings › What plays next and Mini player, the player's shuffle and repeat, the
//! sleep timer.

use std::collections::HashMap;

use serde::Deserialize;


#[derive(Deserialize, Clone)]
pub struct Choice {
    pub label: String,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct Titled {
    pub title: String,
    pub note: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TapWords {
    pub title: String,
    pub note: String,
    pub sheet_note: String,
    pub modes: HashMap<String, Choice>,
    pub everywhere: Titled,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AutoplayWords {
    pub title: String,
    pub note: String,
    pub sheet_note: String,
    pub modes: HashMap<String, Choice>,
}

#[derive(Deserialize, Clone)]
pub struct SizeWords {
    pub title: String,
    pub library: String,
    pub fresh: String,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct PlayerWords {
    pub shuffle: String,
    pub repeat: HashMap<String, String>,
}

#[derive(Deserialize, Clone)]
pub struct Finish {
    pub title: String,
    pub note: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TapeSleep {
    pub about: String,
    pub end_of_track: String,
    pub finish: Finish,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TapeLine {
    pub end_of_track: String,
    pub then_to_the_end: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SleepLine {
    pub end_of_track: String,
    pub then_to_the_end: String,
    pub fading_out: String,
    pub pauses_in: String,
    pub tape: TapeLine,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SleepWords {
    pub title: String,
    pub cancel: String,
    pub about: String,
    pub custom: String,
    pub end_of_track: String,
    pub how_many: String,
    pub minutes: String,
    pub start: String,
    /// `{most}` where the figure goes.
    pub refused: String,
    pub finish: Finish,
    pub tape: TapeSleep,
    pub line: SleepLine,
    /// A number of minutes on a chip.
    pub chip: crate::words::Counted,
    pub cancel_short: String,
}

#[derive(Deserialize, Clone)]
pub struct Progress {
    pub title: String,
    pub none: String,
    pub line: String,
    pub fill: String,
    pub note: String,
}

/// Its `aside`, up to four, is the phone's narrow bar's and not read: the desktop says its own
/// (`miniButtonsAside`).
#[derive(Deserialize, Clone)]
pub struct Buttons {
    pub title: String,
    pub names: HashMap<String, String>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MiniWords {
    pub shows: String,
    pub progress: Progress,
    /// Its `title` and `note`, and a name for each of the lines.
    pub line: HashMap<String, String>,
    pub cover: HashMap<String, String>,
    pub buttons: Buttons,
    pub move_up: String,
    pub move_down: String,
    pub up_next: String,
    pub last_in_queue: String,
    pub time_left: String,
    /// How it answers the pointer: the heading, and what pulling it sideways does, `title`,
    /// `note` and a name for each choice (MINI_SWIPES).
    pub handling: String,
    pub swipe: HashMap<String, String>,
    /// What holding the song on it opens: `title`, `note` and a name for each choice (MINI_HOLDS).
    pub hold: HashMap<String, String>,
    /// What a pull for the volume says, `{share}` where the share goes.
    pub volume: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub tap: TapWords,
    pub autoplay: AutoplayWords,
    pub sizes: SizeWords,
    pub player: PlayerWords,
    pub sleep: SleepWords,
    pub mini: MiniWords,
}

/// What plays next's words in the language in use (the words' `next`).
pub fn words() -> Words {
    (*crate::words::part::<Words>("next")).clone()
}
