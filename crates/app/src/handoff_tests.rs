//! The strip of what a phone plays in a window of Slint's own that draws nothing (no sync and no
//! player: the strip is given what the phones play): shown only while a phone plays, as the
//! phone's own (its song and artist on two lines, the phone's mark where the bar's cover is, over
//! the song's cover where there is one, the phone named only for a screen reader), put away by
//! its cross until the phone's song changes, gone when the phone pauses or the player is open,
//! and saying how far its song has come while it is fetched first.

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use super::*;
use crate::sync::live::Now;

fn found(window: &AppWindow, label: &str, role: AccessibleRole) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all()
}

/// The strip's part [id] (`HandoffStrip::<id>`), where it is drawn.
fn part(window: &AppWindow, id: &str) -> Option<ElementHandle> {
    ElementQuery::from_root(window).match_id(format!("HandoffStrip::{id}")).find_first()
}

fn phone_plays(sid: &str, playing: bool) -> Vec<Theirs> {
    phone_plays_with(sid, playing, None)
}

fn phone_plays_with(sid: &str, playing: bool, cover_hash: Option<String>) -> Vec<Theirs> {
    vec![Theirs {
        peer: "phone".into(),
        name: "My phone".into(),
        now: Now {
            sid: Some(sid.into()),
            pos: 134_000,
            at: crate::library::now_ms(),
            playing,
            speed: 1.,
            queue: vec![sid.into()],
            index: 0,
            title: "Bir Tat".into(),
            artist: Some("Cem Yılmaz".into()),
            device: Some("Pixel".into()),
            cover_hash,
            dur: None,
            trims: Default::default(),
        },
        track: None,
    }]
}

#[test]
fn the_strip_shows_what_the_phone_plays_while_it_plays() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    crate::settings::keep_in(&folder.path().join("jukebox.db"));
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    attach(&window);
    crate::columns::page_size(&window, 1200., 900.);
    window.show().unwrap();
    let continue_here = own("syncContinueHere");
    let strip = |window: &AppWindow| found(window, &continue_here, AccessibleRole::Button).len();

    // Nothing plays there: no strip.
    shows(&window, Vec::new());
    assert_eq!(strip(&window), 0);
    assert!(!window.global::<Handoff>().get_shown());

    // The phone plays: its song and its artist each on a line, the phone named only for a
    // screen reader, Continue here.
    shows(&window, phone_plays("one", true));
    assert_eq!(strip(&window), 1);
    let handoff = window.global::<Handoff>();
    assert_eq!((handoff.get_title().as_str(), handoff.get_artist().as_str()), ("Bir Tat", "Cem Yılmaz"));
    assert_eq!(found(&window, "Bir Tat", AccessibleRole::Text).len(), 1);
    assert_eq!(found(&window, "Cem Yılmaz", AccessibleRole::Text).len(), 1);
    let said = crate::words::put(&own("syncPlayingThere"), &[("device", "Pixel"), ("song", "Bir Tat · Cem Yılmaz")]);
    assert_eq!(found(&window, &said, AccessibleRole::Text).len(), 1, "{said}");
    let device_written = ElementQuery::from_root(&window).match_predicate(|element| {
        element.accessible_role() == Some(AccessibleRole::Text) && element.accessible_label().is_some_and(|label| label == "Pixel")
    });
    assert!(device_written.find_first().is_none(), "the phone's name is written nowhere");

    // No cover: the mark alone, the larger, nothing under it.
    assert!(!handoff.get_has_cover(), "no cover of a song not here");
    let sign = part(&window, "sign").expect("the phone's mark");
    let mark = part(&window, "mark").expect("where the cover is");
    assert!(part(&window, "cover").is_none() && part(&window, "shadow").is_none());
    let alone = sign.size();
    assert!(alone.width < mark.size().width, "inside the cover's place");
    assert_eq!(mark.size().width, mark.size().height, "the cover's square");
    // The strip floats over the page's foot, between the tree and the player (three columns),
    // a page's side in from each and from the window's foot.
    let nav = ElementQuery::from_root(&window).match_type_name("NavColumn").find_first().expect("the tree");
    let player = ElementQuery::from_root(&window).match_type_name("PlayerColumn").find_first().expect("the player");
    let strip_frame = ElementQuery::from_root(&window).match_type_name("HandoffStrip").find_first().expect("the strip");
    assert_eq!(strip_frame.absolute_position().x, nav.absolute_position().x + nav.size().width + 16., "a side in from the tree");
    assert_eq!(strip_frame.absolute_position().x + strip_frame.size().width, player.absolute_position().x - 16., "and from the player");
    assert_eq!(strip_frame.absolute_position().y + strip_frame.size().height, 900. - 16., "and from the foot");

    // The phone's cover by its hash, once it has come: under the mark, which is smaller over it,
    // white, with its shadow a step under it.
    let hash = "ab".repeat(32);
    let pixels = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(4, 4);
    with(|state| state.their_cover = Some((hash.clone(), slint::Image::from_rgb8(pixels))));
    shows(&window, phone_plays_with("one", true, Some(hash.clone())));
    assert!(handoff.get_has_cover(), "the phone's cover shown");
    let cover = part(&window, "cover").expect("the cover");
    assert_eq!(cover.size(), mark.size(), "the cover fills the bar's cover's place");
    let (sign, shadow) = (part(&window, "sign").unwrap(), part(&window, "shadow").expect("the mark's shadow"));
    assert!(sign.size().width < alone.width, "smaller over a cover");
    assert_eq!(shadow.size(), sign.size());
    assert!(shadow.absolute_position().y > sign.absolute_position().y, "a step under it");
    assert_eq!(shadow.absolute_position().x, sign.absolute_position().x);
    // A hash with no picture here yet: the mark alone again.
    shows(&window, phone_plays_with("one", true, Some("cd".repeat(32))));
    assert!(!handoff.get_has_cover() && part(&window, "shadow").is_none(), "not come yet");
    with(|state| state.their_cover = None);
    shows(&window, phone_plays("one", true));

    // Its cross puts it away, also when the same song is said again; another song brings it back.
    let close = window.global::<crate::Words>().get_say().close.to_string();
    let crosses = found(&window, &close, AccessibleRole::Button);
    assert!(!crosses.is_empty());
    crosses.last().unwrap().mock_single_click(PointerEventButton::Left);
    assert_eq!(strip(&window), 0, "put away");
    shows(&window, phone_plays("one", true));
    assert_eq!(strip(&window), 0, "still away for the same song");
    shows(&window, phone_plays("two", true));
    assert_eq!(strip(&window), 1, "back for the next song");

    // Not over the player: gone while it is open, back as it closes.
    window.set_player_open(true);
    assert!(part(&window, "sign").is_none(), "not over the player");
    window.set_player_open(false);
    assert_eq!(strip(&window), 1);

    // Paused there: gone.
    shows(&window, phone_plays("two", false));
    assert_eq!(strip(&window), 0);

    // A song handed here being fetched first: how far it has come, nothing to press.
    with(|state| {
        state.waiting = Some((Handed { peer: "phone".into(), title: "Bir Tat".into(), sids: vec!["x".into()], tracks: vec![None], ..Default::default() }, 0.42))
    });
    shown(&window);
    assert!(window.global::<Handoff>().get_shown());
    let line = window.global::<Handoff>().get_title().to_string();
    assert!(line.contains("Bir Tat") && line.contains("42"), "{line}");
    assert_eq!(strip(&window), 0, "nothing to press while it comes");
    with(|state| state.waiting = None);
    shown(&window);
    assert!(!window.global::<Handoff>().get_shown());
}

/// What plays here is told again only where something changed, not as the song goes on.
#[test]
fn what_plays_is_told_where_it_changed() {
    let playing = Playing {
        track: Some("desktop:1".into()),
        pos: 10_000,
        at: 1_000_000,
        playing: true,
        speed: 1.,
        queue: vec!["desktop:1".into()],
        title: "Song".into(),
        artist: None,
        cover_hash: None,
        dur: None,
        trims: Default::default(),
    };
    let on = Playing { pos: 15_000, at: 1_005_000, ..playing.clone() };
    assert!(!moved(Some(&playing), Some(&on)), "going on as it plays");
    assert!(moved(Some(&playing), Some(&Playing { pos: 60_000, ..on.clone() })), "a jump");
    assert!(moved(Some(&playing), Some(&Playing { playing: false, ..on.clone() })), "paused");
    assert!(moved(Some(&playing), None), "nothing in the player");
    assert!(moved(Some(&playing), Some(&Playing { cover_hash: Some("ab".repeat(32)), ..on.clone() })), "another cover");
    assert!(!moved(None, None));
}

/// Playing together with the phone (§7.3, together.rs): the strip stays while they are, paused
/// too, says so under the song ("Together with" the phone), offers Play apart in place of
/// Continue here and has no cross; Play apart ends it, and the strip is as before.
#[test]
fn the_strip_says_together_and_plays_apart() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    crate::settings::keep_in(&folder.path().join("jukebox.db"));
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    attach(&window);
    crate::columns::page_size(&window, 1200., 900.);
    window.show().unwrap();
    let handoff = window.global::<Handoff>();
    let apart = own("syncPlayApart");
    let close = window.global::<crate::Words>().get_say().close.to_string();

    crate::together::set_with(Some(crate::together::With { peer: "phone".into(), device: "Pixel".into() }));
    shows(&window, phone_plays("one", false));
    assert!(handoff.get_shown() && handoff.get_together(), "kept while together, paused too");
    assert_eq!(handoff.get_title().as_str(), "Bir Tat");
    let together_with = crate::words::put(&own("syncTogetherWith"), &[("device", "Pixel")]);
    assert_eq!(handoff.get_artist().as_str(), together_with);
    assert_eq!(found(&window, &together_with, AccessibleRole::Text).len(), 1, "written under the song");
    let said = crate::words::put(&own("syncPlayingTogether"), &[("device", "Pixel"), ("song", "Bir Tat · Cem Yılmaz")]);
    assert_eq!(found(&window, &said, AccessibleRole::Text).len(), 1, "{said}");
    assert!(found(&window, &own("syncContinueHere"), AccessibleRole::Button).is_empty(), "nothing to continue: both play");
    let crosses_together = found(&window, &close, AccessibleRole::Button).len();

    // Play apart: ended, the strip as it is apart (the phone paused: gone).
    let buttons = found(&window, &apart, AccessibleRole::Button);
    assert_eq!(buttons.len(), 1, "Play apart");
    buttons[0].mock_single_click(PointerEventButton::Left);
    assert!(crate::together::with_whom().is_none(), "apart");
    assert!(!handoff.get_together() && !handoff.get_shown());

    // Apart and playing: Continue here and its cross, as ever.
    shows(&window, phone_plays("one", true));
    assert_eq!(found(&window, &own("syncContinueHere"), AccessibleRole::Button).len(), 1);
    assert!(found(&window, &apart, AccessibleRole::Button).is_empty());
    assert_eq!(found(&window, &close, AccessibleRole::Button).len(), crosses_together + 1, "no cross while together");
}

/// Both devices, one control (§7.4): the strip of what the phone plays offers Play on both
/// devices beside Continue here; linked, it stays, says "Both devices" and the phone under the
/// song, offers Let go and nothing else, no cross; Let go ends it.
#[test]
fn the_strip_offers_both_devices_and_lets_go() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    crate::settings::keep_in(&folder.path().join("jukebox.db"));
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    attach(&window);
    crate::columns::page_size(&window, 1200., 900.);
    window.show().unwrap();
    let both = own("syncPlayBoth");
    let let_go = own("syncLetGo");

    shows(&window, phone_plays("one", true));
    assert_eq!(found(&window, &both, AccessibleRole::Button).len(), 1, "offered beside Continue here");
    assert_eq!(found(&window, &own("syncContinueHere"), AccessibleRole::Button).len(), 1);

    crate::linked::set_linked(Some(("phone", "Pixel")));
    shows(&window, phone_plays("one", false));
    let handoff = window.global::<Handoff>();
    assert!(handoff.get_shown(), "kept while linked, paused too");
    assert_eq!(handoff.get_artist().as_str(), crate::words::put(&own("syncBothDevices"), &[("device", "Pixel")]));
    assert!(found(&window, &both, AccessibleRole::Button).is_empty() && found(&window, &own("syncContinueHere"), AccessibleRole::Button).is_empty());
    let said = crate::words::put(&own("syncPlayingBoth"), &[("device", "Pixel"), ("song", "Bir Tat · Cem Yılmaz")]);
    assert_eq!(found(&window, &said, AccessibleRole::Text).len(), 1, "{said}");
    let buttons = found(&window, &let_go, AccessibleRole::Button);
    assert_eq!(buttons.len(), 1, "Let go");
    buttons[0].mock_single_click(PointerEventButton::Left);
    assert!(!crate::linked::is_linked(), "let go");
    assert!(!handoff.get_shown(), "apart, the phone paused: gone");
}

/// A song's On the phone (the phone's SongOnComputer): a card of its own with the
/// song at its head and four entries, Play on both devices among them, each saying a line more;
/// one asked with no phone there says it could not be.
#[test]
fn a_song_on_the_phone_is_one_card() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    crate::settings::keep_in(&folder.path().join("jukebox.db"));
    let window = AppWindow::new().unwrap();
    crate::words::show(&window);
    crate::menu::attach(&window);
    crate::columns::page_size(&window, 1200., 900.);
    window.show().unwrap();
    let track = Track {
        genre: None,
        id: "desktop:1".into(),
        path: Default::default(),
        filename: "a.mp3".into(),
        folder: "Music/Jukebox/".into(),
        title: "Bir Tat".into(),
        artist: Some("Cem Yılmaz".into()),
        album: None,
        album_artist: None,
        track: None,
        duration_sec: 1.,
        size: 0,
        modified: 0,
        added_at: 0,
        disc: None,
        year: None,
    };
    crate::menu::on_the_phone(&window, track.clone(), (200., 200.), false);
    let menu = window.global::<crate::PlainMenu>();
    assert!(menu.get_open());
    assert_eq!((menu.get_title().as_str(), menu.get_detail().as_str()), ("Bir Tat", "Cem Yılmaz"));
    let entries: Vec<_> = menu.get_entries().iter().collect();
    let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(keys, ["phonePlay", "phoneBoth", "phoneNext", "phoneQueue"], "Play on both devices there directly");
    let said = [
        ("syncPlayOnPhone", "syncPlayOnPhoneHint"),
        ("syncPlayBoth", "syncPlayBothHint"),
        ("syncNextOnPhone", "syncNextOnPhoneHint"),
        ("syncQueueOnPhone", "syncQueueOnPhoneHint"),
    ];
    for (entry, (label, detail)) in entries.iter().zip(said) {
        assert_eq!((entry.label.as_str(), entry.detail.as_str()), (own(label).as_str(), own(detail).as_str()));
        assert!(!entry.icon.is_empty(), "{} has its mark", entry.key);
    }
    // No phone connected: said so.
    menu.set_open(false);
    menu.invoke_chose("phoneNext".into());
    let notice = window.global::<crate::Notice>();
    assert!(notice.get_shown() && notice.get_bad());
    assert_eq!(notice.get_text().as_str(), own("syncNotHanded"));
    // On both, with no phone: said too, and nothing linked or played (the card opened again: a
    // card answers once).
    notice.set_shown(false);
    crate::menu::on_the_phone(&window, track, (200., 200.), false);
    menu.set_open(false);
    menu.invoke_chose("phoneBoth".into());
    assert!(notice.get_shown() && notice.get_bad());
    assert!(!crate::linked::is_linked());
}
