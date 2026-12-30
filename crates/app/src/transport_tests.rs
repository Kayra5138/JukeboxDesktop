//! The buttons that play (ui/transport.slint), in a window of Slint's own that draws nothing:
//! the jump buttons say on themselves, and to a screen reader, as far as Settings › Player has
//! them go ("on Android the length can be chosen and it shows on the button"),
//! and what a press sets moving holds still with the rest of the decoration.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery, mock_elapsed_time};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{AppWindow, Heart, Jumps, MiniLook, Motion, Sound, settings};

/// The window with the mini player's [buttons], its settings in a database of the test's own.
fn window_with(buttons: &[&str]) -> (AppWindow, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    settings::keep_in(&folder.path().join("jukebox.db"));
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    crate::sound::connect(&window);
    let buttons: Vec<SharedString> = buttons.iter().map(|&name| name.into()).collect();
    window.global::<MiniLook>().set_buttons(ModelRc::new(VecModel::from(buttons)));
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    (window, folder)
}

fn all(window: &AppWindow, label: &str, role: AccessibleRole) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all()
}

/// Jump by chosen in Settings › Player: the buttons go as far, say it on themselves beside
/// their chevrons and are called so; again when it is chosen again.
#[test]
fn the_jump_buttons_show_how_far_the_setting_goes() {
    let (window, _folder) = window_with(&["back", "playPause", "forward"]);
    // Nothing chosen: the phone's ten.
    assert_eq!((window.global::<Jumps>().get_back(), window.global::<Jumps>().get_forward()), (10, 10));
    assert!(!all(&window, "Back 10 seconds", AccessibleRole::Button).is_empty());

    for seconds in [30, 5] {
        window.global::<Sound>().invoke_choose_jump(seconds);
        assert_eq!(settings::read(settings::JUMP_SECONDS).as_deref(), Some(seconds.to_string().as_str()));
        let jumps = window.global::<Jumps>();
        assert_eq!((jumps.get_back(), jumps.get_forward()), (seconds, seconds));
        let back = all(&window, &format!("Back {seconds} seconds"), AccessibleRole::Button);
        let forward = all(&window, &format!("Forward {seconds} seconds"), AccessibleRole::Button);
        assert!(!back.is_empty() && !forward.is_empty(), "the buttons are called by {seconds}");
        // The figure written on each of the mini player's two, inside the button.
        let figures = all(&window, &seconds.to_string(), AccessibleRole::Text);
        for button in back.iter().chain(&forward).filter(|button| button.size().width > 0.) {
            let (at, size) = (button.absolute_position(), button.size());
            let inside = figures.iter().any(|figure| {
                let p = figure.absolute_position();
                p.x >= at.x && p.y >= at.y && p.x <= at.x + size.width && p.y <= at.y + size.height
            });
            assert!(inside, "{seconds} is written on the button");
        }
    }
}

/// The heart pressed: it fills, and a heart rises from it and is gone within its second and a
/// bit; held still, it fills all the same and nothing rises.
#[test]
fn the_heart_lets_one_go_unless_held_still() {
    let (window, _folder) = window_with(&["heart"]);
    let heart = window.global::<Heart>();
    heart.set_shown(true);
    heart.set_said("Favorite".into());
    let weak = window.as_weak();
    heart.on_toggle(move || {
        let window = weak.unwrap();
        let heart = window.global::<Heart>();
        heart.set_on(!heart.get_on());
    });
    // The heart is the whole player's (the bar of what is playing that had one is gone: three columns).
    window.set_player_open(true);
    crate::fun::attach(&window);
    let rising = || ElementQuery::from_root(&window).match_id("Flying::risen").find_all().len();
    let press = || all(&window, "Favorite", AccessibleRole::Button)[0].mock_single_click(PointerEventButton::Left);

    press();
    assert!(heart.get_on());
    assert_eq!(rising(), 1, "a heart rises as it fills");
    mock_elapsed_time(Duration::from_millis(700));
    assert_eq!(rising(), 1, "still on its way");
    mock_elapsed_time(Duration::from_millis(1_400));
    assert_eq!(rising(), 0, "and gone");

    // Emptied by a press by itself: nothing goes.
    mock_elapsed_time(Duration::from_millis(1_000));
    press();
    assert!(!heart.get_on());
    assert_eq!(rising(), 0);

    window.global::<Motion>().set_still(true);
    mock_elapsed_time(Duration::from_millis(1_000));
    press();
    assert!(heart.get_on(), "filled all the same");
    assert_eq!(rising(), 0, "nothing moves while the decoration holds still");
}

/// The heart pressed again and again lets more go at each press the longer the run (the phone's
/// flurry and storm), and only what is in the air is kept; a pause begins the run again.
#[test]
fn a_run_of_hearts_grows() {
    let (window, _folder) = window_with(&["heart"]);
    let heart = window.global::<Heart>();
    heart.set_shown(true);
    heart.set_said("Favorite".into());
    let weak = window.as_weak();
    heart.on_toggle(move || {
        let window = weak.unwrap();
        let heart = window.global::<Heart>();
        heart.set_on(!heart.get_on());
    });
    window.set_player_open(true);
    crate::fun::attach(&window);
    let in_air = || window.global::<crate::Fun>().get_hearts().row_count();
    let press = || all(&window, "Favorite", AccessibleRole::Button)[0].mock_single_click(PointerEventButton::Left);
    use slint::Model;
    for _ in 0..18 {
        press();
        mock_elapsed_time(Duration::from_millis(100));
    }
    // Seven presses of one each, ten of a flurry's three, the storm's first six: those of the last
    // second or so still in the air.
    assert!(in_air() >= 6 + 3 * 5, "a run lets many go: {}", in_air());
    mock_elapsed_time(Duration::from_millis(2_500));
    assert_eq!(in_air(), 0, "all landed");
    press();
    assert_eq!(in_air(), 1, "a pause begins the run again");
}

/// A button pressed ripples as Android's do, and the ripple is gone once it has run out (450 ms
/// at the least, then 375 to fade); held still, the flat wash and no ripple.
#[test]
fn a_press_ripples_unless_held_still() {
    let (window, _folder) = window_with(&["back"]);
    let waves = || ElementQuery::from_root(&window).match_id("Pressable::wave").find_all().len();
    let press = || all(&window, "Back 10 seconds", AccessibleRole::Button)[0].mock_single_click(PointerEventButton::Left);
    assert_eq!(waves(), 0);
    press();
    assert_eq!(waves(), 1, "it ripples");
    mock_elapsed_time(Duration::from_millis(400));
    assert_eq!(waves(), 1, "still spreading");
    mock_elapsed_time(Duration::from_millis(500));
    assert_eq!(waves(), 0, "run out");

    window.global::<Motion>().set_still(true);
    press();
    assert_eq!(waves(), 0, "held still");
}

/// An effect's chip on the player's card ripples where it is pressed, and keeps rippling as the
/// effect comes on (the chips showed none).
#[test]
fn an_effects_chip_ripples() {
    let (window, _folder) = window_with(&[]);
    window.set_player_open(true);
    window.global::<crate::Panel>().invoke_show(0);
    mock_elapsed_time(Duration::from_millis(100));
    let waves = || ElementQuery::from_root(&window).match_id("Pressable::wave").find_all().len();
    use slint::Model;
    let first = window.global::<crate::Panel>().get_first_chips().row_data(0).expect("an effect's chip");
    let chip = ElementQuery::from_root(&window).match_accessible_label(first.label.as_str()).find_first().expect("its chip drawn");
    assert_eq!(waves(), 0);
    chip.mock_single_click(PointerEventButton::Left);
    assert_eq!(waves(), 1, "it ripples");
    mock_elapsed_time(Duration::from_millis(100));
    assert_eq!(waves(), 1, "still rippling");
}

/// Shuffle pressed again and again turns the more and shakes the player the harder the further
/// into a run, and at its height throws the songs; a pause begins it again.
#[test]
fn a_run_of_shuffles_shakes_the_harder() {
    let (window, _folder) = window_with(&[]);
    window.global::<crate::Going>().set_shuffle_said("Shuffle".into());
    window.set_player_open(true);
    crate::fun::attach(&window);
    let fun = window.global::<crate::Fun>();
    let press = || all(&window, "Shuffle", AccessibleRole::Button)[0].mock_single_click(PointerEventButton::Left);
    press();
    assert_eq!((fun.get_turns(), fun.get_screen_shake()), (1, 0.0), "by itself: a turn, the queue nudged");
    for _ in 1..18 {
        mock_elapsed_time(Duration::from_millis(100));
        press();
    }
    assert_eq!((fun.get_turns(), fun.get_screen_shake()), (3, 0.5), "a storm: the player shakes too");
    assert_eq!(fun.get_scattered(), 0);
    for _ in 18..50 {
        mock_elapsed_time(Duration::from_millis(100));
        press();
    }
    assert_eq!(fun.get_turns(), 6);
    assert_eq!(fun.get_scattered(), 1, "at its height the songs are thrown");
    mock_elapsed_time(Duration::from_millis(1_000));
    press();
    assert_eq!(fun.get_turns(), 1, "a pause begins the run again");
}

/// Repeat pressed again and again turns the cover into a record that spins, which is a cover
/// again once the presses stop; by itself the button only turns, and comes to rest upright.
#[test]
fn a_run_of_repeats_spins_the_record() {
    let (window, _folder) = window_with(&[]);
    window.global::<crate::Going>().set_repeat_said("Repeat".into());
    window.set_player_open(true);
    crate::fun::attach(&window);
    let fun = window.global::<crate::Fun>();
    let press = || all(&window, "Repeat", AccessibleRole::Button)[0].mock_single_click(PointerEventButton::Left);
    press();
    assert!(!fun.get_vinyl());
    assert_eq!(fun.get_repeat_turned(), 1.0, "once round, in one movement");
    for _ in 1..9 {
        mock_elapsed_time(Duration::from_millis(100));
        press();
    }
    assert!(fun.get_vinyl(), "a flurry: the cover is a record");
    mock_elapsed_time(Duration::from_millis(12_000));
    assert!(!fun.get_vinyl(), "a cover again once the presses stop");
    window.global::<Motion>().set_still(true);
    mock_elapsed_time(Duration::from_millis(1_000));
    for _ in 0..9 {
        press();
        mock_elapsed_time(Duration::from_millis(100));
    }
    assert!(!fun.get_vinyl(), "held still, nothing spins");
}

/// The seek bar held and let go away from it, above, below or past either end, moves the song to
/// the time it showed, as let go on it does; once each time, and never by a drag of the other
/// button.
#[test]
fn the_seek_bar_let_go_away_from_it_moves_the_song() {
    let (window, _folder) = window_with(&["playPause"]);
    window.set_duration(200.);
    window.set_position(50.);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let told = asked.clone();
    window.on_seek(move |at| told.borrow_mut().push(at));
    let bar = all(&window, "Playback position", AccessibleRole::Slider).into_iter().find(|bar| bar.size().width > 0.).expect("a seek bar");
    let (at, size) = (bar.absolute_position(), bar.size());
    let from = slint::LogicalPosition::new(at.x + size.width / 4., at.y + size.height / 2.);
    let half = size.width / 2.;
    for (by, to) in [((half, 0.), 150.), ((half, -60.), 150.), ((half, 60.), 150.), ((size.width, -60.), 200.), ((-half, 60.), 0.)] {
        crate::presses_tests::drag(&window, from, by);
        let seeks = std::mem::take(&mut *asked.borrow_mut());
        assert_eq!(seeks.len(), 1, "one seek for a drag by {by:?}: {seeks:?}");
        assert!((seeks[0] - to).abs() < 1., "a drag by {by:?} goes to {to}: {seeks:?}");
    }

    let pointer = window.window();
    let away = slint::LogicalPosition::new(from.x + half, from.y - 60.);
    let button = PointerEventButton::Right;
    pointer.dispatch_event(slint::platform::WindowEvent::PointerPressed { position: from, button });
    pointer.dispatch_event(slint::platform::WindowEvent::PointerMoved { position: away });
    pointer.dispatch_event(slint::platform::WindowEvent::PointerReleased { position: away, button });
    assert!(asked.borrow().is_empty(), "the other button moves nothing");
}
