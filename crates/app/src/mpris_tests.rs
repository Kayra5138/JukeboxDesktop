//! The desktop's media controls' shuffle and repeat (Plasma's media applet's
//! buttons did nothing): the player's repeat as MPRIS's LoopStatus both ways, and the patched
//! souvlaki (patches/souvlaki-shuffle-loop.patch) offering Shuffle and LoopStatus on the bus,
//! a write passed on as a request and a published state read back and signalled; and the
//! applet's shuffle button lit a second after a shuffle and then out (shuffle is
//! done once here, not a mode).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::{loop_of, repeat_of};
use super::{Repeat, SHUFFLE_LIT, ShuffleLight};
use souvlaki::LoopStatus;

/// Lit as the queue is shuffled, out a second later and told so once; a shuffle while lit keeps
/// it lit for a second from then; put out (shuffle off asked for, the queue replaced) it is out at
/// once and nothing is told later.
#[test]
fn the_shuffle_lights_a_second_and_goes_out() {
    i_slint_backend_testing::init_no_event_loop();
    let light = ShuffleLight::default();
    let told = Rc::new(Cell::new(0));
    let tell = {
        let told = told.clone();
        move || told.set(told.get() + 1)
    };
    let pass = |ms: u64| i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(ms));
    assert_eq!(SHUFFLE_LIT, Duration::from_secs(1));
    assert!(!light.lit());

    light.light(tell.clone());
    assert!(light.lit(), "lit at once");
    pass(900);
    assert!(light.lit(), "still lit within its second");
    assert_eq!(told.get(), 0);
    pass(150);
    assert!(!light.lit(), "out after it");
    assert_eq!(told.get(), 1, "and told so");
    pass(2000);
    assert_eq!(told.get(), 1, "told once");

    // Shuffled again while lit: a second from the second shuffle.
    light.light(tell.clone());
    pass(600);
    light.light(tell.clone());
    pass(600);
    assert!(light.lit(), "lit again by the second shuffle");
    pass(500);
    assert!(!light.lit());
    assert_eq!(told.get(), 2);

    // Put out while lit: out now, and nothing more told.
    light.light(tell);
    pass(300);
    light.put_out();
    assert!(!light.lit());
    pass(2000);
    assert_eq!(told.get(), 2);
}

#[test]
fn repeat_is_loop_status_both_ways() {
    assert_eq!(loop_of(Repeat::Off), LoopStatus::None);
    assert_eq!(loop_of(Repeat::All), LoopStatus::Playlist);
    assert_eq!(loop_of(Repeat::One), LoopStatus::Track);
    for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
        assert_eq!(repeat_of(loop_of(repeat)), repeat);
    }
    for status in [LoopStatus::None, LoopStatus::Track, LoopStatus::Playlist] {
        assert_eq!(LoopStatus::from_name(status.as_str()), Some(status));
    }
    assert_eq!(LoopStatus::from_name("Off"), None);
}

#[cfg(target_os = "linux")]
#[test]
fn the_bus_offers_shuffle_and_loop_status() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    use dbus::blocking::Connection;
    use dbus::blocking::stdintf::org_freedesktop_dbus::{Properties, PropertiesPropertiesChanged};
    use dbus::message::SignalArgs;
    use souvlaki::{MediaControlEvent, MediaControls, PlatformConfig};

    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    // A machine without a session bus (a bare CI runner) has nothing to offer them on.
    let Ok(conn) = Connection::new_session() else {
        eprintln!("no session bus: the bus's half not tried");
        return;
    };
    let dbus_name = format!("jukebox_desktop_test_{}", std::process::id());
    let config = PlatformConfig { dbus_name: &dbus_name, display_name: "Jukebox test", desktop_entry: "", hwnd: None };
    let mut keys = MediaControls::new(config).unwrap();
    let (sent, asked) = mpsc::channel();
    keys.attach(move |event| {
        let _ = sent.send(event);
    })
    .unwrap();

    let changed = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let heard = changed.clone();
    conn.add_match(PropertiesPropertiesChanged::match_rule(None, None), move |signal: PropertiesPropertiesChanged, _, _| {
        if signal.interface_name == PLAYER {
            let mut heard = heard.lock().unwrap();
            for (name, value) in &signal.changed_properties {
                heard.push((name.clone(), format!("{:?}", value.0)));
            }
        }
        true
    })
    .unwrap();

    let player = conn.with_proxy(format!("org.mpris.MediaPlayer2.{dbus_name}"), "/org/mpris/MediaPlayer2", Duration::from_secs(5));
    // Before the player has said anything: off and None.
    assert!(!player.get::<bool>(PLAYER, "Shuffle").unwrap());
    assert_eq!(player.get::<String>(PLAYER, "LoopStatus").unwrap(), "None");

    // A write is a request handed to the app, the property left as the app has it.
    player.set(PLAYER, "Shuffle", true).unwrap();
    assert_eq!(asked.recv_timeout(Duration::from_secs(5)).unwrap(), MediaControlEvent::SetShuffle(true));
    player.set(PLAYER, "LoopStatus", "Track".to_string()).unwrap();
    assert_eq!(asked.recv_timeout(Duration::from_secs(5)).unwrap(), MediaControlEvent::SetLoop(LoopStatus::Track));
    assert!(player.set(PLAYER, "LoopStatus", "Sometimes".to_string()).is_err(), "a status MPRIS has no name for is refused");
    assert!(asked.try_recv().is_err());

    // What the app publishes is read back and signalled. The service takes it in between the
    // messages it answers, so it is asked again until it is there, for a few seconds at most.
    keys.set_shuffle(Some(true)).unwrap();
    keys.set_loop(LoopStatus::Playlist).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let shuffle = player.get::<bool>(PLAYER, "Shuffle").unwrap();
        let status = player.get::<String>(PLAYER, "LoopStatus").unwrap();
        let _ = conn.process(Duration::from_millis(50));
        let signalled = {
            let heard = changed.lock().unwrap();
            heard.iter().any(|(name, value)| name == "Shuffle" && value.contains("true"))
                && heard.iter().any(|(name, value)| name == "LoopStatus" && value.contains("Playlist"))
        };
        if shuffle && status == "Playlist" && signalled {
            break;
        }
        assert!(Instant::now() < until, "published {shuffle} {status}, signalled {:?}", changed.lock().unwrap());
    }
    keys.detach().unwrap();
}
