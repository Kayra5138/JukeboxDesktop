use std::cell::RefCell;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use serde_json::Value;
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, LogicalPosition};

use super::*;
use crate::Settings;

/// The phone's own answers, from data/sound.json.
fn phone() -> Value {
    serde_json::from_str(SOUND).unwrap()
}

/// A length is snapped as the phone's roundTransition snaps it, to the step its ceiling asks
/// for, halves up as JavaScript rounds them, below nothing too.
#[test]
fn snaps_as_the_phone_does() {
    let cases = phone()["round"].as_array().unwrap().clone();
    assert!(cases.len() > 1_000);
    for case in cases {
        let (ms, ceiling, want) = (case[0].as_f64().unwrap(), case[1].as_f64().unwrap(), case[2].as_f64().unwrap());
        assert_eq!(round_transition(ms, ceiling), want, "{ms} under {ceiling}");
    }
}

/// A length is written as the phone's transitionSeconds writes it in each language: "Off"
/// under fifty milliseconds, whole seconds as they are, the rest to two places less a last
/// nought, as the language writes a decimal.
#[test]
fn writes_lengths_as_the_phone_does() {
    for language in crate::words::languages() {
        let place = crate::words::place_of(&language.id).unwrap();
        let words: std::sync::Arc<Words> = crate::words::part_in(place, "sound");
        let format = crate::words::format::of(place);
        for case in phone()["seconds"][&language.id].as_array().unwrap() {
            let ms = case[0].as_f64().unwrap();
            assert_eq!(transition_seconds(ms, &words, &format), case[1].as_str().unwrap(), "{}: {ms}", language.id);
        }
    }
}

/// A stored jump means what it means to the phone's stepFrom, ten for anything it cannot read.
#[test]
fn reads_the_jump_as_the_phone_does() {
    for case in phone()["jump"].as_array().unwrap() {
        let saved = case[0].as_str();
        assert_eq!(u64::from(step_from(saved)), case[1].as_u64().unwrap(), "{saved:?}");
    }
}

/// A step of the arrow keys or a screen reader goes to the next value the slider may stop at,
/// never past either end.
#[test]
fn nudges_to_the_next_step() {
    let snapped = |ceiling: f64| move |ms: f64| round_transition(ms, ceiling);
    assert_eq!(nudge(2_500., 1, 0., 8_000., snapped(8_000.)), 2_600.);
    assert_eq!(nudge(2_500., -1, 0., 8_000., snapped(8_000.)), 2_400.);
    assert_eq!(nudge(0., 1, 0., 1_000., snapped(1_000.)), 50.);
    assert_eq!(nudge(0., -1, 0., 8_000., snapped(8_000.)), 0.);
    assert_eq!(nudge(8_000., 1, 0., 8_000., snapped(8_000.)), 8_000.);
    assert_eq!(nudge(5., 1, 5., 5., snapped(8_000.)), 5., "a slider with no room does not move");
}

/// Reset puts back the phone's defaults and leaves the switch as it was.
#[test]
fn reset_keeps_the_switch() {
    let changed = Transitions { enabled: true, auto_ms: 6_000, seek_ms: 300, equal_power: false, ..Transitions::default() };
    assert_eq!(changed.reset(), Transitions { enabled: true, ..Transitions::default() });
    let off = Transitions { enabled: false, ..changed };
    assert_eq!(off.reset(), Transitions::default());
}

thread_local! {
    /// What the page told the player, in a test.
    static TOLD: RefCell<Vec<Transitions>> = const { RefCell::new(Vec::new()) };
}

fn told(transitions: Transitions) {
    TOLD.with(|told| told.borrow_mut().push(transitions));
}

/// The Crossfade page in a window of Slint's own that draws nothing, its settings kept in
/// [file].
fn crossfade_page(file: &Path) -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    connect_at(&window, file.to_path_buf(), told);
    window.set_tab(3);
    window.global::<Settings>().set_page("transitions".into());
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

/// What a screen reader calls [label] and takes for a [role].
fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// The overlap's slider as it is pressed, dragged and stepped: its value stops only on the
/// phone's steps, is written as the phone writes it, reaches the player while dragged and is
/// kept where the phone keeps it once let go; Reset puts it back.
#[test]
fn the_overlap_slider_snaps_and_keeps() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("transitions.json");
    Transitions { enabled: true, ..Transitions::default() }.write(&file).unwrap();
    let window = crossfade_page(&file);
    let slider = only(&window, "Overlap", AccessibleRole::Slider);
    assert_eq!(slider.accessible_value().as_deref(), Some("2.5s"));

    // A step of a screen reader, or of the arrow keys: a tenth of a second on.
    slider.invoke_accessible_increment_action();
    assert_eq!(slider.accessible_value().as_deref(), Some("2.6s"));
    assert_eq!(Transitions::read(&file).auto_ms, 2_600);

    // Dragged from the middle of the rail twice its length to the right: as far as it goes.
    let (at, size) = (slider.absolute_position(), slider.size());
    TOLD.with(|told| told.borrow_mut().clear());
    slider.mock_drag(LogicalPosition::new(at.x + 2. * size.width, at.y + size.height / 2.), PointerEventButton::Left);
    assert_eq!(slider.accessible_value().as_deref(), Some("8s"));
    assert_eq!(Transitions::read(&file).auto_ms, 8_000);
    assert!(TOLD.with(|told| told.borrow().iter().all(|t| t.auto_ms % 100 == 0)), "only steps reach the player");

    // Pressed in the middle without moving: it goes there, the middle of eight seconds.
    slider.mock_single_click(PointerEventButton::Left);
    assert_eq!(slider.accessible_value().as_deref(), Some("4s"));
    assert_eq!(Transitions::read(&file).auto_ms, 4_000);

    // Back to how it came, the switch left on.
    only(&window, "Reset to defaults", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(Transitions::read(&file), Transitions { enabled: true, ..Transitions::default() });
    assert_eq!(slider.accessible_value().as_deref(), Some("2.5s"));
}


/// Off, the settings under the switch stay as they were and cannot be moved, and the switch
/// turns them on again and keeps that.
#[test]
fn off_the_settings_stay_still() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("transitions.json");
    let window = crossfade_page(&file);
    let slider = only(&window, "Overlap", AccessibleRole::Slider);
    slider.mock_single_click(PointerEventButton::Left);
    slider.invoke_accessible_increment_action();
    assert_eq!(slider.accessible_value().as_deref(), Some("2.5s"));
    assert!(!file.exists(), "nothing kept");
    only(&window, "Crossfade", AccessibleRole::Switch).mock_single_click(PointerEventButton::Left);
    assert_eq!(Transitions::read(&file), Transitions { enabled: true, ..Transitions::default() });
    slider.invoke_accessible_increment_action();
    assert_eq!(Transitions::read(&file).auto_ms, 2_600);
}
