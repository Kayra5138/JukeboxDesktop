//! Settings › Tapes (the phone's TapeSettings.tsx), as far as the desktop does what it sets:
//! smart rewind, passing over what SponsorBlock marked and the clearer voice, kept where the phone's player keeps them
//! (`tapes.json`, places::bring_switches), and the two jumps under the phone's keys
//! (`tapes:back`, `tapes:forward`), handed to the player's buttons and the media keys as they
//! change. The Tapes view's gear opens it here, as Discover's opens its own.

use slint::ComponentHandle;

use crate::jumps::{self, TAPE_JUMP_LEAST, TAPE_JUMP_MOST};
use crate::{AppWindow, Settings, Tape, TapeSettings, TapeSettingsWords};

use super::{places, said};
use jukebox_logic::podcasts::played::{DELETE_DAYS_RANGE, DELETE_DAYS_SETTING, delete_days_from};

/// Where the tapes' switches are kept, beside the database (places::tape_settings; a test's own
/// database where it has one, settings::keep_in).
fn switches() -> std::path::PathBuf {
    crate::settings::database().with_file_name("tapes.json")
}

/// The words of the page for Settings' search.
pub fn words_of() -> Vec<String> {
    let page = &said().page;
    vec![
        page.smart_rewind.title.clone(),
        page.smart_rewind.note.clone(),
        page.skip_sponsors.title.clone(),
        page.skip_sponsors.note.clone(),
        page.back.clone(),
        page.forward.clone(),
        page.jump_note.clone(),
        page.experimental.clone(),
        page.voice_clarity.title.clone(),
        page.voice_clarity.note.clone(),
        said().podcasts.section.clone(),
        said().podcasts.delete_played.title.clone(),
        crate::words::own("podcastsKeepHeard"),
    ]
}

/// The page filled from what is kept, and answered.
pub fn connect(window: &AppWindow) {
    let page = window.global::<TapeSettings>();
    page.set_least(TAPE_JUMP_LEAST as i32);
    page.set_most(TAPE_JUMP_MOST as i32);
    words(window);
    shown(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            words(&window);
        }
    });
    let weak = window.as_weak();
    page.on_set_smart_rewind(move |on| {
        places::bring_switches(&switches(), &[("smartRewind", on)]);
        crate::playing::smart_rewind_changed(on);
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    page.on_set_voice_clarity(move |on| {
        places::bring_switches(&switches(), &[("voiceClarity", on)]);
        crate::playing::voice_clarity_changed();
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    page.on_set_skip_sponsors(move |on| {
        places::bring_switches(&switches(), &[(super::sponsors::SWITCH, on)]);
        crate::playing::sponsors_changed();
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
    });
    let weak = window.as_weak();
    page.on_set_back(move |seconds| {
        jumps::set_tape_jump(jumps::Which::Back, seconds.clamp(TAPE_JUMP_LEAST as i32, TAPE_JUMP_MOST as i32) as u32);
        if let Some(window) = weak.upgrade() {
            crate::playing::jump_changed(&window);
            shown(&window);
        }
    });
    let weak = window.as_weak();
    page.on_set_forward(move |seconds| {
        jumps::set_tape_jump(jumps::Which::Forward, seconds.clamp(TAPE_JUMP_LEAST as i32, TAPE_JUMP_MOST as i32) as u32);
        if let Some(window) = weak.upgrade() {
            crate::playing::jump_changed(&window);
            shown(&window);
        }
    });
    // Heard episodes deleted some days on (podcasts:deletePlayedDays, the phone's cleanup.ts):
    // off is "0", as the phone writes it; turned on, a week.
    let weak = window.as_weak();
    page.on_set_delete_played(move |on| {
        crate::settings::write(DELETE_DAYS_SETTING, if on { "7" } else { "0" });
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
        if on {
            super::feeds::clean_up_soon();
        }
    });
    let weak = window.as_weak();
    page.on_set_delete_days(move |days| {
        let days = (days as i64).clamp(DELETE_DAYS_RANGE.0, DELETE_DAYS_RANGE.1);
        crate::settings::write(DELETE_DAYS_SETTING, &days.to_string());
        if let Some(window) = weak.upgrade() {
            shown(&window);
        }
        super::feeds::clean_up_soon();
    });
    // The Tapes view's gear: Settings › Tapes, on the Settings tab.
    let weak = window.as_weak();
    window.global::<Tape>().on_open_settings(move || {
        if let Some(window) = weak.upgrade() {
            window.set_tab(3);
            window.global::<Settings>().invoke_open("settings-tapes".into());
        }
    });
}

/// The page's words, and the gear's, in the language in use.
fn words(window: &AppWindow) {
    let said = said();
    let page = &said.page;
    window.global::<TapeSettings>().set_words(TapeSettingsWords {
        smart_rewind: page.smart_rewind.title.as_str().into(),
        smart_rewind_note: page.smart_rewind.note.as_str().into(),
        skip_sponsors: page.skip_sponsors.title.as_str().into(),
        skip_sponsors_note: page.skip_sponsors.note.as_str().into(),
        back: page.back.as_str().into(),
        forward: page.forward.as_str().into(),
        jump_note: page.jump_note.as_str().into(),
        experimental: page.experimental.as_str().into(),
        voice_clarity: page.voice_clarity.title.as_str().into(),
        voice_clarity_note: page.voice_clarity.note.as_str().into(),
        podcasts: said.podcasts.section.as_str().into(),
        delete_played: said.podcasts.delete_played.title.as_str().into(),
    });
    shown(window);
    window.global::<Tape>().set_settings_said(said.settings_button.as_str().into());
}

/// The page as what is kept stands.
fn shown(window: &AppWindow) {
    let page = window.global::<TapeSettings>();
    let kept = switches();
    page.set_smart_rewind(places::switch_at(&kept, "smartRewind", true));
    page.set_voice_clarity(places::switch_at(&kept, "voiceClarity", false));
    page.set_skip_sponsors(places::switch_at(&kept, super::sponsors::SWITCH, true));
    let steps = jumps::tape_jumps_now();
    page.set_back(steps.back as i32);
    page.set_forward(steps.forward as i32);
    let days = delete_days_from(crate::settings::read(DELETE_DAYS_SETTING).as_deref());
    page.set_delete_played(days.is_some());
    page.set_delete_days(days.unwrap_or(7) as i32);
    page.set_delete_note(match days {
        Some(days) => said().podcasts.delete_played.after(days),
        None => crate::words::own("podcastsKeepHeard"),
    }.into());
}
