//! Settings › Listening as far as the desktop's player goes, the window's side (the words and the
//! rules are jukebox_logic's sound): the Sound page's row to Crossfade,
//! the Crossfade page (the phone's TransitionsPage.tsx and its useTransitions), and the Player
//! page's jump (jump.ts). The words are the phone's (data/sound.json, from
//! scripts/export-phone.mjs), and so are the rules for snapping a length to its step, writing it
//! and reading a stored jump, which the tests hold to the phone's own answers in the same file.
//! A change reaches the player at once (playing::transitions_changed, playing::jump_changed);
//! the crossfade is kept where the phone keeps it (transitions.json) and the jump in the shared
//! database under the phone's key.

use std::path::{Path, PathBuf};

use slint::ComponentHandle;

use crate::audio::transitions::{MAX_AUTO_MS, MAX_MANUAL_MS, MAX_PAUSE_MS, MAX_SEEK_MS, Transitions};
use crate::{AppWindow, Sound, SoundWords, playing, places, settings};

pub use jukebox_logic::sound::*;

pub mod shaping;

#[cfg(test)]
const SOUND: &str = include_str!("../../../data/sound.json");

/// The Listening pages' words as the window shows them and as Settings' search reads them.
pub trait Shown {
    fn shown(&self) -> SoundWords;
    fn of_page(&self, page: &str) -> Vec<String>;
}

impl Shown for Words {
    fn shown(&self) -> SoundWords {
        SoundWords {
            crossfade: self.crossfade.as_str().into(),
            crossfade_note: self.crossfade_note.as_str().into(),
            title: self.title.as_str().into(),
            about: self.about.as_str().into(),
            between_tracks: self.between_tracks.as_str().into(),
            overlap: self.overlap.as_str().into(),
            overlap_note: self.overlap_note.as_str().into(),
            albums: self.albums.as_str().into(),
            albums_note: self.albums_note.as_str().into(),
            skipping: self.skipping.as_str().into(),
            skipping_note: self.skipping_note.as_str().into(),
            pausing: self.pausing.as_str().into(),
            pausing_note: self.pausing_note.as_str().into(),
            seeking: self.seeking.as_str().into(),
            seeking_note: self.seeking_note.as_str().into(),
            equal_power: self.equal_power.as_str().into(),
            equal_power_note: self.equal_power_note.as_str().into(),
            more: self.more.as_str().into(),
            fewer: self.fewer.as_str().into(),
            reset: self.reset.as_str().into(),
            jump: self.jump.as_str().into(),
            jump_note: self.jump_note.as_str().into(),
        }
    }

    /// The words of [page], for Settings' search; none for a page that is not one of these.
    fn of_page(&self, page: &str) -> Vec<String> {
        let texts: &[&String] = match page {
            "settings-sound" => &[&self.crossfade, &self.crossfade_note],
            "transitions" => &[
                &self.title, &self.about, &self.between_tracks, &self.overlap, &self.overlap_note, &self.albums,
                &self.albums_note, &self.skipping, &self.skipping_note, &self.pausing, &self.pausing_note,
                &self.seeking, &self.seeking_note, &self.equal_power, &self.equal_power_note, &self.reset,
            ],
            "settings-player" => &[&self.jump, &self.jump_note],
            _ => &[],
        };
        // The shaping's pages and rows (shaping.rs): the Sound page's first, its own after.
        let mut all = shaping::words().of_page(page);
        all.extend(texts.iter().map(|text| text.to_string()));
        all
    }}

/// The settings as the page shows them.
fn show(sound: &Sound, transitions: &Transitions) {
    sound.set_enabled(transitions.enabled);
    sound.set_auto_ms(transitions.auto_ms as f32);
    sound.set_manual_ms(transitions.manual_ms as f32);
    sound.set_pause_ms(transitions.pause_ms as f32);
    sound.set_seek_ms(transitions.seek_ms as f32);
    sound.set_skip_same_album(transitions.skip_same_album);
    sound.set_equal_power(transitions.equal_power);
}

/// The settings as the page has them now, each length on its step.
fn shown(sound: &Sound) -> Transitions {
    let length = |ms: f32, ceiling: u64| round_transition(f64::from(ms), ceiling as f64).max(0.) as u64;
    Transitions {
        enabled: sound.get_enabled(),
        auto_ms: length(sound.get_auto_ms(), MAX_AUTO_MS),
        manual_ms: length(sound.get_manual_ms(), MAX_MANUAL_MS),
        pause_ms: length(sound.get_pause_ms(), MAX_PAUSE_MS),
        seek_ms: length(sound.get_seek_ms(), MAX_SEEK_MS),
        skip_same_album: sound.get_skip_same_album(),
        equal_power: sound.get_equal_power(),
    }
}

/// Fills the Sound pages in [window] and answers them, the crossfade kept at the phone's place
/// beside the database and told to the player.
pub fn connect(window: &AppWindow) {
    connect_at(window, places::transitions(), playing::transitions_changed);
    shaping::connect(window);
    let sound = window.global::<Sound>();
    sound.set_jump(step_from(settings::read(settings::JUMP_SECONDS).as_deref()) as i32);
    let weak = window.as_weak();
    sound.on_choose_jump(move |seconds| {
        let seconds = (seconds.max(0) as u32).clamp(JUMP_LEAST, JUMP_MOST);
        settings::write(settings::JUMP_SECONDS, &seconds.to_string());
        // The player's jump buttons go as far and say so.
        if let Some(window) = weak.upgrade() {
            playing::jump_changed(&window);
        }
    });
}

/// The crossfade's part of [connect], kept at [file] and told to [tell]: a test keeps it in a
/// folder of its own and tells nothing.
fn connect_at(window: &AppWindow, file: PathBuf, tell: fn(Transitions)) {
    let sound = window.global::<Sound>();
    sound.set_words(words().shown());
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            window.global::<Sound>().set_words(words().shown());
        }
    });
    sound.set_max_auto_ms(MAX_AUTO_MS as f32);
    sound.set_max_manual_ms(MAX_MANUAL_MS as f32);
    sound.set_max_pause_ms(MAX_PAUSE_MS as f32);
    sound.set_max_seek_ms(MAX_SEEK_MS as f32);
    sound.set_jump_least(JUMP_LEAST as i32);
    sound.set_jump_most(JUMP_MOST as i32);
    show(&sound, &Transitions::read(&file));

    sound.on_round(|ms, ceiling| round_transition(f64::from(ms), f64::from(ceiling)) as f32);
    sound.on_nudge(|from, direction, ceiling| {
        let ceiling = f64::from(ceiling);
        nudge(f64::from(from), direction, 0., ceiling, |ms| round_transition(ms, ceiling)) as f32
    });
    sound.on_seconds(move |ms, _language| {
        transition_seconds(f64::from(ms), &words(), &crate::words::format::now_format()).into()
    });
    let weak = window.as_weak();
    let read_from = file.clone();
    sound.on_read(move || {
        let Some(window) = weak.upgrade() else { return };
        show(&window.global::<Sound>(), &Transitions::read(&read_from));
    });
    let weak = window.as_weak();
    sound.on_push(move || {
        let Some(window) = weak.upgrade() else { return };
        tell(shown(&window.global::<Sound>()));
    });
    let weak = window.as_weak();
    let kept = file.clone();
    sound.on_commit(move || {
        let Some(window) = weak.upgrade() else { return };
        keep(&window.global::<Sound>(), &kept, shown(&window.global::<Sound>()), tell);
    });
    let weak = window.as_weak();
    sound.on_reset(move || {
        let Some(window) = weak.upgrade() else { return };
        let sound = window.global::<Sound>();
        keep(&sound, &file, shown(&sound).reset(), tell);
    });
}

/// Keeps [transitions] at [file], tells the player, and shows them as they were kept (the
/// phone's commit, which takes the player's answer as the new truth).
fn keep(sound: &Sound, file: &Path, transitions: Transitions, tell: fn(Transitions)) {
    let kept = match transitions.write(file) {
        Ok(()) => Transitions::read(file),
        Err(error) => {
            // Said and otherwise let go, as the phone's write is: it holds until the app closes.
            eprintln!("could not keep the crossfade: {error}");
            transitions
        }
    };
    tell(kept);
    show(sound, &kept);
}

#[cfg(test)]
mod tests;
