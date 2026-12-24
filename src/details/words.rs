//! The details' words, the phone's own in the language in use (the words' `details`, from its
//! i18n/<id>/details.ts and the native side's res/values*/strings.xml): `{…}` marks where a name
//! goes, and a count is said as the language says it (Counted).

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::words::Counted;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unsaved {
    pub title: String,
    pub body: String,
    pub keep: String,
    pub discard: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct From {
    pub not_looked_up: String,
    pub your_edit: String,
    pub not_found: String,
    pub lookup: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub timed: bool,
    pub by_hand: bool,
    pub said: String,
}

#[derive(Deserialize)]
pub struct Stored {
    pub timed: bool,
    pub from: String,
    pub said: String,
}

/// Where words on the computer were found, said by where (`file`, `lrc`).
#[derive(Deserialize)]
pub struct ByPlace {
    pub file: String,
    pub lrc: String,
}

impl ByPlace {
    pub fn of(&self, lrc: bool) -> &str {
        if lrc { &self.lrc } else { &self.file }
    }
}

/// The Lyrics tab's words (LyricsTab.tsx): its search, its box of words, its shift; the shift's
/// figure with `{written}` where the seconds go.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsEdit {
    pub find: String,
    pub query_placeholder: String,
    pub search: String,
    pub close: String,
    pub results: Counted,
    pub on_computer: ByPlace,
    pub candidate_timed: String,
    pub candidate_plain: String,
    pub same_length: String,
    pub nothing_came_back: String,
    pub found_here: ByPlace,
    pub words_field: String,
    pub words_placeholder: String,
    pub clear_box: String,
    pub undo: String,
    pub remove_words: String,
    pub removed: String,
    pub removed_by_hand: String,
    pub cleared: String,
    pub forget: String,
    pub timed_hint: String,
    pub timing: String,
    pub timing_hint: String,
    pub earlier: String,
    pub later: String,
    pub shifted_earlier: String,
    pub shifted_later: String,
    pub no_shift: String,
    pub reset: String,
    pub offset_heading: String,
    pub offset_placeholder: String,
    pub type_offset: String,
    pub not_seconds: String,
}

/// A run of files written (summarise): each part said alone, joined by [between].
#[derive(Deserialize)]
pub struct Summary {
    pub written: Counted,
    pub unchanged: Counted,
    pub skipped: Counted,
    pub failed: Counted,
    pub between: String,
    pub nothing: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub bar: String,
    pub tabs: Vec<String>,
    pub look_up: String,
    pub save: String,
    pub saved: String,
    pub search_failed: String,
    pub unsaved: Unsaved,
    pub fields: Vec<String>,
    pub not_a_year: String,
    pub not_a_place: String,
    pub keep_cover: String,
    pub no_cover: String,
    pub choose_picture: String,
    pub picture_failed: String,
    pub remove_cover: String,
    pub cover_chosen: String,
    pub look_up_hint: String,
    pub nothing_found: String,
    pub still_asking: String,
    pub found: String,
    pub found_with_cover: String,
    pub discard: String,
    pub save_hint: String,
    pub edit_gone: String,
    pub in_file: String,
    pub write_to_file: String,
    pub save_first: String,
    pub write_hint: String,
    pub cannot_write: String,
    pub listening: String,
    pub times_played: String,
    pub played_to_end: String,
    pub time_spent: String,
    pub first_played: String,
    pub last_played: String,
    pub never: String,
    pub file: String,
    pub name: String,
    pub folder: String,
    pub length: String,
    pub details_from: String,
    pub unknown: String,
    pub from: From,
    pub tags_look_up_hint: String,
    pub tags_none_found: String,
    /// How many tags a lookup found, `{source}` where the catalogue's name goes.
    pub tags_found: Counted,
    pub tags_save_hint: String,
    pub editor_label: String,
    pub editor_add: String,
    pub move_up: String,
    pub move_down: String,
    pub remove: String,
    pub lyrics_none: String,
    pub lyrics_edit: LyricsEdit,
    pub listened_seconds: Counted,
    pub listened_minutes: Counted,
    pub listened_hours: Counted,
    pub kept: Vec<Kept>,
    pub stored: Vec<Stored>,
    /// How many lines, after what kind of words they are.
    pub kept_lines: Counted,
    pub written: String,
    pub written_nothing: String,
    pub field_names: HashMap<String, String>,
    pub listed_two: String,
    pub listed_three: String,
    pub unchanged: String,
    pub skipped_playing: String,
    pub skipped_format: String,
    pub failed: String,
    pub summary: Summary,
}

/// The details' words in the language in use.
pub fn words() -> Arc<Words> {
    crate::words::part("details")
}

/// Why a file was not written, by the native side's name for it (`untouched`, `field_title`),
/// in the language in use.
pub fn reason(name: &str) -> String {
    #[derive(Deserialize)]
    struct Reasons {
        reasons: HashMap<String, String>,
    }
    let said: Arc<Reasons> = crate::words::part("details");
    said.reasons.get(name).cloned().unwrap_or_else(|| name.to_string())
}

/// [said] with each `{key}` put in.
pub fn put(said: &str, with: &[(&str, &str)]) -> String {
    with.iter().fold(said.to_string(), |out, (key, value)| out.replace(&format!("{{{key}}}"), value))
}

/// Names as a list is said: `a`, `a and b`, `a, b and c` (listed).
pub fn listed(items: &[String]) -> String {
    let w = words();
    let and = w.listed_two.replace("{a}", "").replace("{b}", "");
    let comma = w.listed_three.split("{b}").next().unwrap_or_default().replace("{a}", "");
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{}{and}{last}", rest.join(&comma)),
    }
}
