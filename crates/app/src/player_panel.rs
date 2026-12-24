//! The player's card of settings (the phone's PlayerPanel and PlayerSettings.tsx; the window's
//! side is ui/player-panel.slint): its words, the phone's own in the language in use (the words'
//! `panel`), whether a tape plays, for which it holds only what is a tape's, and a picture of it
//! open (JUKEBOX_PANEL). The quick effects in it are the Effects page's chips, which
//! src/sound/shaping.rs puts in; the sleep timer's tab is src/playing.rs's, as its card was.

use serde::Deserialize;
use slint::ComponentHandle;

use crate::{AppWindow, Panel};

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub settings: String,
    pub tabs: Tabs,
    pub sleep: String,
    pub effects: String,
    pub more_effects: String,
    pub fewer_effects: String,
    pub all_effects: Named,
    pub equalizer_note: String,
    pub playback: String,
    pub normal: String,
    pub back_to_normal: String,
    pub speed: String,
    /// A queue row's cross, with `{title}` where the song's name goes.
    pub remove: String,
    pub auto: Picks,
}

#[derive(Deserialize, Clone)]
pub struct Tabs {
    pub sound: String,
    pub sleep: String,
    pub look: String,
}

#[derive(Deserialize, Clone)]
pub struct Named {
    pub title: String,
    pub note: String,
}

/// The heading over the songs picked to keep the music going, by what they turned out to be, and
/// its button (AutoplayDivider).
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Picks {
    pub library: String,
    pub fresh: String,
    pub mixed: String,
    pub remove: String,
    pub remove_label: String,
    pub remove_hint: String,
}

/// A tape's speed on the slider (player/playback.ts SPEED): from half to double, a twentieth a
/// step, normal a little wider than half a step either side, two places kept.
const SPEED_LEAST: f64 = 0.5;
const SPEED_MOST: f64 = 2.;
const SPEED_STEP: f64 = 0.05;
const SPEED_DETENT: f64 = 0.035;

/// Where a speed dragged to stops (snap with SPEED): at normal near it, else on a step.
pub fn snap_speed(value: f64) -> f64 {
    if !value.is_finite() {
        return 1.;
    }
    let held = value.clamp(SPEED_LEAST, SPEED_MOST);
    if (held - 1.).abs() <= SPEED_DETENT {
        return 1.;
    }
    let stepped = SPEED_LEAST + ((held - SPEED_LEAST) / SPEED_STEP).round() * SPEED_STEP;
    ((stepped * 100.).round() / 100.).clamp(SPEED_LEAST, SPEED_MOST)
}

/// A speed as the slider writes it, with the language's decimal mark and no zeros after it
/// (formatSpeed): `1,2×`.
pub fn speed_written(value: f64, format: &crate::words::format::Format) -> String {
    let written = format.decimal(value, 2);
    let trimmed = if written.contains(['.', ',']) { written.trim_end_matches('0').trim_end_matches(['.', ',']) } else { &written };
    format!("{trimmed}×")
}

/// The card's words in the language in use.
pub fn words() -> Words {
    (*crate::words::part::<Words>("panel")).clone()
}

/// The card's words put in, and again in a language chosen; and JUKEBOX_PANEL=<sound|sleep|look>
/// opens the player with the card at that tab, JUKEBOX_PANEL_PAGE=<equalizer|effects|transitions|autoeq>
/// with that page open in it, for pictures of them.
pub fn connect(window: &AppWindow) {
    show_words(window);
    let panel = window.global::<Panel>();
    panel.on_snap_speed(|value| snap_speed(f64::from(value)) as f32);
    panel.on_nudge_speed(|value, by| crate::sound::nudge(f64::from(value), by, SPEED_LEAST, SPEED_MOST, snap_speed) as f32);
    panel.on_speed_said(|value, _| speed_written(f64::from(value), &crate::words::format::now_format()).into());
    let weak = window.as_weak();
    panel.on_speed_moved(move |value, keep| {
        if let Some(window) = weak.upgrade() {
            crate::playing::tape_speed_to(&window, snap_speed(f64::from(value)), keep);
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show_words(&window);
        }
    });
    if let Ok(tab) = std::env::var("JUKEBOX_PANEL") {
        window.set_player_open(true);
        let panel = window.global::<Panel>();
        panel.invoke_show(match tab.as_str() {
            "sleep" => 1,
            "look" => 2,
            _ => 0,
        });
        if let Ok(page) = std::env::var("JUKEBOX_PANEL_PAGE") {
            panel.invoke_go(page.into());
        }
    }
}

fn show_words(window: &AppWindow) {
    let w = words();
    let panel = window.global::<Panel>();
    panel.set_settings_said(w.settings.as_str().into());
    panel.set_sleep_said(w.sleep.as_str().into());
    panel.set_sound_tab(w.tabs.sound.as_str().into());
    panel.set_sleep_tab(w.tabs.sleep.as_str().into());
    panel.set_look_tab(w.tabs.look.as_str().into());
    panel.set_effects(w.effects.as_str().into());
    panel.set_more_effects(w.more_effects.as_str().into());
    panel.set_fewer_effects(w.fewer_effects.as_str().into());
    panel.set_all_effects(w.all_effects.title.as_str().into());
    panel.set_all_effects_note(w.all_effects.note.as_str().into());
    panel.set_equalizer_note(w.equalizer_note.as_str().into());
    panel.set_playback(w.playback.as_str().into());
    panel.set_normal(w.normal.as_str().into());
    panel.set_back_to_normal(w.back_to_normal.as_str().into());
    panel.set_speed_title(w.speed.as_str().into());
}

/// Whether what plays now is a tape, for which the card holds only what is a tape's, and its speed.
pub fn tape_is(window: &AppWindow, tape: bool, speed: f64) {
    let panel = window.global::<Panel>();
    panel.set_tape(tape);
    panel.set_speed(speed as f32);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tape's speed snapped and written as the phone's slider does, in every language
    /// (data/panel.json, from player/playback.ts).
    #[test]
    fn snaps_and_writes_the_speed_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../../data/panel.json")).unwrap();
        for case in data["snap"].as_array().unwrap() {
            assert_eq!(snap_speed(case[0].as_f64().unwrap()), case[1].as_f64().unwrap(), "{case}");
        }
        for (place, language) in crate::words::languages().iter().enumerate() {
            let format = crate::words::format::of(place);
            for case in data["written"][&language.id].as_array().unwrap() {
                assert_eq!(speed_written(case[0].as_f64().unwrap(), &format), case[1].as_str().unwrap(), "{} {case}", language.id);
            }
        }
    }

    /// Every language says every word of the card, the cross's with the song's name in it.
    #[test]
    fn says_the_card_in_every_language() {
        for (place, language) in crate::words::languages().iter().enumerate() {
            let language = &language.id;
            let w = crate::words::part_in::<Words>(place, "panel");
            assert!(w.remove.contains("{title}"), "{language}: {}", w.remove);
            for said in [&w.settings, &w.tabs.sound, &w.tabs.sleep, &w.tabs.look, &w.effects, &w.more_effects, &w.all_effects.title, &w.auto.remove] {
                assert!(!said.is_empty(), "{language}");
            }
        }
    }
}

/// The card in a window of Slint's own that draws nothing: opened at the gear and at a tape's
/// moon, its tabs pressed, a page opened in it, and Escape going back a step at a time: the page,
/// the card, the player.
#[cfg(test)]
mod window_tests {
    use i_slint_backend_testing::ElementQuery;
    use slint::ComponentHandle;
    use slint::platform::{Key, PointerEventButton, WindowEvent};

    use super::show_words;
    use crate::{AppWindow, Panel};

    fn escape(window: &AppWindow) {
        let key: slint::SharedString = Key::Escape.into();
        window.window().dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        window.window().dispatch_event(WindowEvent::KeyReleased { text: key });
    }

    fn press(window: &AppWindow, label: &str) {
        let found = ElementQuery::from_root(window).match_accessible_label(label).find_first();
        found.unwrap_or_else(|| panic!("{label} is there")).mock_single_click(PointerEventButton::Left);
    }

    #[test]
    fn the_card_opens_changes_tab_and_goes_with_escape() {
        let (window, _) = crate::presses_tests::library(3);
        show_words(&window);
        window.set_player_open(true);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
        let panel = window.global::<Panel>();
        assert!(!panel.get_open());

        press(&window, &panel.get_settings_said());
        assert!(panel.get_open(), "the gear opens it");
        assert_eq!(panel.get_tab(), 0, "at how it sounds");
        press(&window, &panel.get_sleep_tab());
        assert_eq!(panel.get_tab(), 1, "its other tab pressed");

        // A page opened in it: Escape back to the tab, the card away, then the player.
        panel.invoke_go("transitions".into());
        escape(&window);
        assert_eq!(panel.get_page(), "", "back to the tab");
        assert!(panel.get_open());
        escape(&window);
        assert!(!panel.get_open(), "the card put away");
        assert!(window.get_player_open(), "the player still open");
        escape(&window);
        assert!(!window.get_player_open(), "then the player");

        // Its cross closes it; opened again, from the top of the sound.
        window.set_player_open(true);
        panel.invoke_show(1);
        assert_eq!(panel.get_tab(), 1, "the sleep timer's count opens it at its tab");
        press(&window, &window.global::<crate::Words>().get_say().close);
        assert!(!panel.get_open(), "its cross");
        // The player closing puts it away too.
        panel.invoke_show(0);
        window.set_player_open(false);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
        assert!(!panel.get_open());
    }
}
