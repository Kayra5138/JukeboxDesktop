use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use serde_json::{Value, json};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle};

use super::*;
use crate::Settings;

/// The phone's own answers, from data/shaping.json.
fn phone() -> Value {
    serde_json::from_str(SHAPING).unwrap()
}

fn band(value: &Value) -> Band {
    Parametric::of_json(&json!({ "bands": [value] })).bands[0]
}

fn bands(value: &Value) -> Vec<Band> {
    Parametric::of_json(&json!({ "bands": value })).bands
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.)
}

/// The equalizer's bands, their filters, the curve and its preamp are the phone's (bands.ts,
/// presets.ts): every band held inside its limits as heldBand holds it, every filter's five
/// numbers, the curve at each of its points, how far its scale reaches, its highest point at
/// every rate, the room made for it, where the next band goes and which preset it is.
#[test]
fn the_equalizer_is_the_phones() {
    let eq = &phone()["equalizer"];
    let built_in: Vec<Preset> = eq["builtIn"].as_array().unwrap().iter().map(|p| Parametric::of_json(&json!({ "presets": [p] })).presets[0].clone()).collect();
    assert_eq!(built_in, equalizer::built_in());
    for case in eq["held"].as_array().unwrap() {
        let input = if case[0].is_object() { case[0].clone() } else { json!({}) };
        assert_eq!(band(&input), band(&case[1]), "{}", case[0]);
        assert_eq!(band(&case[1]), band(&case[1]).held());
    }
    for case in eq["preamps"].as_array().unwrap() {
        assert_eq!(Parametric::of_json(&json!({ "preampDb": case[0] })).preamp_db, case[1].as_f64(), "{}", case[0]);
    }
    for case in eq["sections"].as_array().unwrap() {
        let made = equalizer::section(band(&case[0]), case[1].as_u64().unwrap() as u32);
        match (made, case[2].as_array()) {
            (Some(made), Some(want)) => assert!(made.iter().zip(want).all(|(m, w)| close(*m, w.as_f64().unwrap())), "{case}"),
            (None, None) => {}
            (made, _) => panic!("{case}: {made:?}"),
        }
    }
    for curve in eq["curves"].as_array().unwrap() {
        let list = bands(&curve["bands"]);
        let response = equalizer::response(&list, POINTS);
        let want: Vec<f64> = curve["response"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(response.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-9), "{}", curve["bands"]);
        assert_eq!(curve_span(&response), curve["span"].as_f64().unwrap());
        for case in curve["peak"].as_array().unwrap() {
            let peak = equalizer::peak_db(&list, case[0].as_u64().unwrap() as u32);
            assert!((peak - case[1].as_f64().unwrap()).abs() < 1e-9, "{} at {}", curve["bands"], case[0]);
        }
        assert!((equalizer::auto_preamp_db(&list, equalizer::REFERENCE_RATE) - curve["preamp"].as_f64().unwrap()).abs() < 1e-9);
        assert_eq!(equalizer::next_band_hz(&list), curve["next"].as_f64().unwrap());
        assert_eq!(equalizer::matching(&list, None, &built_in), curve["matching"].as_str());
    }
}

/// A frequency, a gain and a width are rounded and written as the phone's bands.ts does it.
#[test]
fn figures_are_written_as_the_phone_writes_them() {
    let eq = &phone()["equalizer"];
    let pairs = |name: &str| eq[name].as_array().unwrap().iter().map(|c| (c[0].as_f64().unwrap(), c[1].clone())).collect::<Vec<_>>();
    for (hz, want) in pairs("roundedHz") {
        assert_eq!(equalizer::rounded_hz(hz), want.as_f64().unwrap(), "{hz}");
    }
    for (q, want) in pairs("roundedQ") {
        assert_eq!(equalizer::rounded_q(q), want.as_f64().unwrap(), "{q}");
    }
    // Written in each language, as each writes a decimal.
    for language in crate::words::languages() {
        crate::words::speak(crate::words::place_of(&language.id).unwrap());
        let pairs = |name: &str| {
            eq[name][&language.id].as_array().unwrap().iter().map(|c| (c[0].as_f64().unwrap(), c[1].clone())).collect::<Vec<_>>()
        };
        for (hz, want) in pairs("formatHz") {
            assert_eq!(format_hz(hz), want.as_str().unwrap(), "{}: {hz}", language.id);
        }
        for (db, want) in pairs("formatDb") {
            assert_eq!(format_db(db), want.as_str().unwrap(), "{}: {db}", language.id);
        }
        for (q, want) in pairs("formatQ") {
            assert_eq!(format_q(q), want.as_str().unwrap(), "{}: {q}", language.id);
        }
    }
    crate::words::speak(0);
}

/// The effects' presets and voices are the phone's (player/effects.ts), and so is which preset
/// the stereo half is on and whether nothing is on at all.
#[test]
fn the_effects_are_the_phones() {
    let fx = &phone()["effects"];
    assert_eq!(Effects::of(&fx["blank"]), Effects::default());
    let voices: Vec<&str> = fx["voices"].as_array().unwrap().iter().map(|v| v["id"].as_str().unwrap()).collect();
    assert_eq!(voices, effects::VOICES);
    for voice in fx["voices"].as_array().unwrap() {
        assert!((effects::judged_mix(voice["id"].as_str().unwrap()) - voice["mix"].as_f64().unwrap() as f32).abs() < 1e-6);
    }
    let presets: Vec<&str> = fx["presets"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(presets, effects::PRESETS);
    for preset in fx["presets"].as_array().unwrap() {
        let id = preset["id"].as_str().unwrap();
        let mut want = fx["blank"].clone();
        for (key, value) in preset["of"].as_object().unwrap() {
            want[key] = value.clone();
        }
        assert_eq!(effects::shape_of(id, &Effects::default()), Effects::of(&want), "{id}");
    }
    for case in fx["shapeOf"].as_array().unwrap() {
        let settings = Effects::of(&case[0]);
        assert_eq!(settings.shape_preset(), case[1].as_str(), "{}", case[0]);
        assert_eq!(settings.blank(), case[2].as_bool().unwrap(), "{}", case[0]);
    }
}

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

/// The Equalizer page as it is used: switched on and kept, a preset chosen, a band added flat
/// and dragged, all of it kept in the phone's file under `parametric` with the switch beside it.
/// Then the Effects page: a chip, the voice it names, the same chip again to go back.
#[test]
fn the_pages_change_and_keep() {
    let folder = tempfile::tempdir().unwrap();
    let (eq_at, fx_at, even_at) = (folder.path().join("effects.json"), folder.path().join("audio-effects.json"), folder.path().join("loudness.json"));
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    connect_at(&window, eq_at.clone(), fx_at.clone(), even_at, folder.path().join("music.json"));
    window.set_tab(3);
    window.global::<Settings>().set_page("equalizer".into());
    // Tall enough for the band opened under the curves kept and their actions: what is out of
    // sight in the page is not found.
    crate::columns::page_size(&window, 1200., 1000.);
    window.show().unwrap();

    only(&window, "Equalizer", AccessibleRole::Switch).mock_single_click(PointerEventButton::Left);
    assert!(shaping::read_equalizer(&eq_at).0.enabled);
    let shaping = window.global::<Shaping>();
    assert_eq!(shaping.get_preset(), 0, "no bands is Flat");

    shaping.invoke_choose_preset(3);
    let (_, kept) = shaping::read_equalizer(&eq_at);
    assert_eq!(kept.bands, equalizer::built_in()[3].bands);
    assert_eq!(shaping.get_preset(), 3);

    shaping.invoke_add_band();
    assert_eq!(shaping.get_open(), 2);
    assert!(window.global::<Settings>().get_unfolded(), "the band added is open");
    assert_eq!(shaping::read_equalizer(&eq_at).1.bands.len(), 3);
    assert_eq!(shaping.get_preset(), -1, "a band of its own is no preset");
    let gain = only(&window, "Gain", AccessibleRole::Slider);
    gain.invoke_accessible_increment_action();
    assert_eq!(gain.accessible_value().as_deref(), Some("+0.5 dB"));
    assert_eq!(shaping::read_equalizer(&eq_at).1.bands[2].gain_db, 0.5);

    window.global::<Settings>().set_page("effects".into());
    only(&window, "Robot", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    let fx = Effects::load(&fx_at);
    assert_eq!((fx.voice.as_str(), fx.voice_mix), ("robot", 0.85));
    only(&window, "Robot", AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
    assert_eq!(Effects::load(&fx_at).voice, "off");
}

/// A window with the shaping's pages, kept in [folder], open at Settings' [page].
fn window_at(folder: &std::path::Path, page: &str) -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    crate::menu::questions(&window);
    let at = |name: &str| folder.join(name);
    connect_at(&window, at("effects.json"), at("audio-effects.json"), at("loudness.json"), at("music.json"));
    window.set_tab(3);
    // The tree as far as these pages go (settings.rs connects the whole of it).
    window.global::<Settings>().on_parent_of(|page| if page == IMPORT_PAGE { "equalizer".into() } else { "settings".into() });
    window.global::<Settings>().set_page(page.into());
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

fn press(window: &AppWindow, label: &str) {
    only(window, label, AccessibleRole::Button).mock_single_click(PointerEventButton::Left);
}

/// The names of the curves kept of one's own, as the file has them.
fn kept_names(at: &std::path::Path) -> Vec<String> {
    shaping::read_equalizer(at).1.presets.into_iter().map(|p| p.name).collect()
}

/// Curves kept under names as the phone's Equalizer page keeps them: a curve made by hand saved
/// under a name asked for in the TextPrompt and then chosen as one's own, renamed to a built-in's
/// name and kept under the next free one with a line saying so, taken away with a second press of
/// Delete, the curve staying in force.
#[test]
fn curves_are_kept_under_names_renamed_and_taken_away() {
    let folder = tempfile::tempdir().unwrap();
    let eq_at = folder.path().join("effects.json");
    let window = window_at(folder.path(), "equalizer");
    let shaping = window.global::<Shaping>();
    let prompting = window.global::<crate::Prompting>();
    only(&window, "Equalizer", AccessibleRole::Switch).mock_single_click(PointerEventButton::Left);
    shaping.invoke_choose_preset(3);
    shaping.invoke_add_band();
    shaping.invoke_moved("gain".into(), 2, 3., true);
    assert_eq!(shaping.get_preset(), -1);
    assert!(!shaping.get_preset_mine());

    press(&window, "Save as…");
    assert!(prompting.get_open());
    assert_eq!(prompting.get_heading(), "Keep this curve as");
    assert_eq!(prompting.get_initial(), "", "a curve of nobody's naming offers no name");
    assert!(prompting.invoke_submitted("  Car ".into()));
    prompting.set_open(false);
    assert_eq!(kept_names(&eq_at), ["Car"]);
    let kept = &shaping::read_equalizer(&eq_at).1;
    assert_eq!(kept.presets[0].bands, kept.bands);
    assert_eq!(shaping.get_preset(), 7, "after the seven built-ins");
    assert!(shaping.get_preset_mine());
    assert_eq!(shaping.get_said(), "", "kept under the name typed: nothing to say");

    // Saved again, it offers its own name back, and is replaced rather than copied.
    press(&window, "Save as…");
    assert_eq!(prompting.get_initial(), "Car");
    assert!(prompting.invoke_submitted("car".into()));
    prompting.set_open(false);
    assert_eq!(kept_names(&eq_at), ["Car"]);

    press(&window, "Rename…");
    assert_eq!(prompting.get_heading(), "Rename");
    assert_eq!(prompting.get_initial(), "Car");
    assert!(prompting.invoke_submitted("Warm".into()));
    prompting.set_open(false);
    assert_eq!(kept_names(&eq_at), ["Warm 2"]);
    assert_eq!(shaping.get_said(), "Renamed to “Warm 2”.");
    assert_eq!(shaping.get_presets().row_data(7).unwrap(), "Warm 2");

    // Delete asks again in its own place; the second press takes the name away, not the curve.
    press(&window, "Delete");
    assert!(shaping.get_armed());
    assert_eq!(kept_names(&eq_at), ["Warm 2"]);
    press(&window, "Delete “Warm 2”?");
    assert!(kept_names(&eq_at).is_empty());
    assert_eq!(shaping::read_equalizer(&eq_at).1.bands.len(), 3, "the curve stays in force");
    assert!(!shaping.get_preset_mine());
}

/// A correction brought in from AutoEQ as the phone's ImportSheet brings it: text that holds no
/// filters is answered on the page, which stays with the text in it; a correction is in force at
/// once with its own preamp, said, the page left, and a name asked for, offered from a file's
/// name; a file that cannot be read is said so.
#[test]
fn a_correction_is_brought_in_from_autoeq() {
    let folder = tempfile::tempdir().unwrap();
    let eq_at = folder.path().join("effects.json");
    let window = window_at(folder.path(), "equalizer");
    let shaping = window.global::<Shaping>();
    let prompting = window.global::<crate::Prompting>();
    let settings = window.global::<Settings>();
    only(&window, "Equalizer", AccessibleRole::Switch).mock_single_click(PointerEventButton::Left);

    press(&window, "Import AutoEQ…");
    assert_eq!(settings.get_page(), IMPORT_PAGE);
    shaping.set_import_text("Sennheiser HD 650".into());
    press(&window, "Import");
    assert_eq!(settings.get_page(), IMPORT_PAGE, "nothing read, the page stays");
    assert!(shaping.get_import_problem().starts_with("No filters were found in that text."));
    assert_eq!(shaping.get_import_text(), "Sennheiser HD 650");
    assert!(!prompting.get_open());
    assert!(shaping::read_equalizer(&eq_at).1.bands.is_empty());
    shaping.invoke_import_edited();
    assert_eq!(shaping.get_import_problem(), "");

    let file = phone()["autoEq"]["texts"][0]["text"].as_str().unwrap().to_owned();
    shaping.set_import_text(file.as_str().into());
    press(&window, "Import");
    assert_eq!(settings.get_page(), "equalizer", "brought in, back to the equalizer");
    let kept = shaping::read_equalizer(&eq_at).1;
    assert_eq!(kept.bands, autoeq::parse(&file).bands);
    assert_eq!((kept.bands.len(), kept.preamp_db), (10, Some(-6.2)));
    assert_eq!(shaping.get_said(), "10 bands imported.");
    assert!(prompting.get_open());
    assert_eq!(prompting.get_heading(), "Keep this correction as");
    assert_eq!(prompting.get_initial(), "");
    assert!(prompting.invoke_submitted("HD 650".into()));
    prompting.set_open(false);
    assert_eq!(kept_names(&eq_at), ["HD 650"]);
    assert_eq!(shaping::read_equalizer(&eq_at).1.presets[0].preamp_db, Some(-6.2));

    // A file chosen: its name offered; one that would not read, said so.
    press(&window, "Import AutoEQ…");
    assert_eq!(shaping.get_import_text(), "", "each time opened, a new box");
    shaping.invoke_picked(true, file.as_str().into(), "Sennheiser HD 650 ParametricEQ.txt".into());
    assert_eq!(prompting.get_initial(), "Sennheiser HD 650");
    prompting.set_open(false);
    press(&window, "Import AutoEQ…");
    shaping.invoke_picked(false, "".into(), "".into());
    assert_eq!(shaping.get_import_problem(), "That file could not be read.");
    press(&window, "Cancel");
    assert_eq!(settings.get_page(), "equalizer");
}

/// Nightcore and Slowed among the effects as on the phone's Effects page: pressed, the music's
/// speed and pitch kept as the phone keeps them, Slowed's room with it; pressed again, the music
/// as it is; Off takes either away with the rest; neither offered while a tape plays.
#[test]
fn nightcore_and_slowed_are_among_the_effects() {
    let folder = tempfile::tempdir().unwrap();
    let (fx_at, music_at) = (folder.path().join("audio-effects.json"), folder.path().join("music.json"));
    let window = window_at(folder.path(), "effects");
    let shaping = window.global::<Shaping>();
    let on = |label: &str| shaping.get_chips().iter().find(|chip| chip.label == label).unwrap().on;

    press(&window, "Nightcore");
    let music = MusicSpeed::read(&music_at);
    assert_eq!(music.preset().map(|p| p.id), Some("nightcore"));
    assert_eq!((music.speed, music.pitch), (1.25, 2f64.powf(4. / 12.) as f32));
    assert!(on("Nightcore") && !on("Off"));
    assert_eq!(shaping.get_chip_hint(), "Faster and higher, as a record played too fast");

    press(&window, "Slowed + reverb");
    assert_eq!(MusicSpeed::read(&music_at).preset().map(|p| p.id), Some("slowed"));
    assert!((Effects::load(&fx_at).reverb - 0.35).abs() < 1e-6, "the room comes with it");
    assert!(on("Slowed + reverb") && !on("Nightcore"));

    press(&window, "Slowed + reverb");
    assert_eq!(MusicSpeed::read(&music_at), MusicSpeed::default());
    assert_eq!(Effects::load(&fx_at).reverb, 0., "and goes with it");
    assert!(on("Off"));

    press(&window, "Nightcore");
    press(&window, "Robot");
    press(&window, "Off");
    assert_eq!(MusicSpeed::read(&music_at), MusicSpeed::default());
    assert!(Effects::load(&fx_at).blank());

    // Beside the player: Nightcore and Slowed among the few always shown.
    let panel = window.global::<Panel>();
    let first: Vec<String> = panel.get_first_chips().iter().map(|chip| chip.label.to_string()).collect();
    assert_eq!(first, ["Off", "Mono", "Nightcore", "Slowed + reverb", "Vintage"]);

    // A tape plays: neither is offered, and the chips after them keep their places by their ids.
    assert!(fx_chips(true).iter().all(|chip| !matches!(chip, Fx::Play(_))));
    assert_eq!(chip_at("robot", true).map(|at| fx_chips(true)[at]), Some(Fx::Voice("robot")));
}

/// Every control of the Equalizer page is within the window at its narrowest, the band open
/// among them, in each language (not every option showed, some lay
/// past the right edge); the presets alone go on past it, in a row that scrolls.
#[test]
fn the_equalizer_fits_the_narrowest_window() {
    let folder = tempfile::tempdir().unwrap();
    let window = window_at(folder.path(), "equalizer");
    // The window's least width (Sizes.window-least-width), whatever its columns take of it.
    let least = 840.;
    window.window().set_size(slint::LogicalSize::new(least, 1000.));
    only(&window, "Equalizer", AccessibleRole::Switch).mock_single_click(PointerEventButton::Left);
    let shaping = window.global::<Shaping>();
    shaping.invoke_choose_preset(3);
    shaping.invoke_add_band();
    for language in 0..10 {
        crate::words::show_with(&window, language);
        use slint::Model;
        let presets: Vec<String> = shaping.get_presets().iter().map(|p| p.to_string()).collect();
        let past: Vec<String> = ElementQuery::from_root(&window)
            .find_all()
            .into_iter()
            .filter(|element| element.size().width > 0.)
            .filter_map(|element| {
                let label = element.accessible_label().map(|l| l.to_string()).unwrap_or_default();
                let right = element.absolute_position().x + element.size().width;
                (right > least + 0.5 && !label.is_empty() && !presets.contains(&label)).then(|| format!("{label} ends at {right}"))
            })
            .collect();
        assert!(past.is_empty(), "language {language}: {past:?}");
    }
    // What was looked at is the page with its band open, not an empty window.
    only(&window, "Gain", AccessibleRole::Slider);
}
