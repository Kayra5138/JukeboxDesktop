//! What the tray says and does, apart from any tray: its menu, its tooltip, what a turn of the
//! wheel over it comes to, and what closing the window does. The tray of each system (sni.rs on
//! Linux, native.rs elsewhere) only draws this, so that the tests read it without a desktop.

/// What a press in the tray's menu, or on the icon, asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Toggle,
    Next,
    Previous,
    Show,
    Quit,
    /// What a phone plays continued here (src/handoff.rs, docs/sync-protocol.md §7.3).
    Continue,
    /// The mini window opened or closed (src/mini_window.rs).
    MiniWindow,
}

impl Act {
    /// Every act, by the place Slint's tray menu names it by (ui/tray.slint, `TrayLine.act`).
    pub const ALL: [Act; 7] = [Act::Toggle, Act::Next, Act::Previous, Act::Show, Act::Quit, Act::Continue, Act::MiniWindow];

    pub fn place(self) -> i32 {
        Self::ALL.iter().position(|act| *act == self).unwrap_or(0) as i32
    }

    pub fn at(place: i32) -> Option<Act> {
        usize::try_from(place).ok().and_then(|place| Self::ALL.get(place)).copied()
    }
}

/// The menu's lines in the groups a line is drawn between, for a tray that draws the groups
/// rather than the lines between them (Slint's: its menu lays out its separators by itself).
pub fn groups(items: &[Item]) -> Vec<Vec<Item>> {
    items.split(|item| *item == Item::Rule).map(<[Item]>::to_vec).collect()
}

/// A line of the tray's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The song playing, title and artist, shown and not pressed.
    Song(String),
    /// A line between groups.
    Rule,
    /// A line that does something when pressed; `enabled` false where there is nothing to do.
    Does { label: String, act: Act, enabled: bool },
}

/// The song the tray tells of, as the player has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    pub title: String,
    pub artist: Option<String>,
    /// Whether it is playing now rather than paused.
    pub on: bool,
}

/// The menu's words, in the language in use: the window's own for the player's buttons, the
/// desktop's for the rest.
#[derive(Clone, Debug, Default)]
pub struct Words {
    pub play: String,
    pub pause: String,
    pub next: String,
    pub previous: String,
    pub show: String,
    pub quit: String,
    pub mini_window: String,
}

/// "Title — Artist", or the title alone where nobody is named.
pub fn named(playing: &Playing) -> String {
    match playing.artist.as_deref().filter(|artist| !artist.trim().is_empty()) {
        Some(artist) => format!("{} — {artist}", playing.title),
        None => playing.title.clone(),
    }
}

/// The tray's menu: the song playing where there is one, the player's three buttons (Play
/// becoming Pause while it plays, as the button does), then the window and the end of the app.
/// With nothing chosen yet, Play plays what a press of the mini player's would, and Next and
/// Previous have nowhere to go. Where a phone plays something, the way to continue it here
/// ([elsewhere], "Continue here: its song") heads the buttons, as the strip over the mini player
/// offers it.
pub fn menu(playing: Option<&Playing>, elsewhere: Option<&str>, words: &Words) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(playing) = playing {
        items.push(Item::Song(named(playing)));
        items.push(Item::Rule);
    }
    let on = playing.is_some_and(|playing| playing.on);
    let chosen = playing.is_some();
    if let Some(label) = elsewhere {
        items.push(Item::Does { label: label.into(), act: Act::Continue, enabled: true });
    }
    items.push(Item::Does { label: if on { &words.pause } else { &words.play }.clone(), act: Act::Toggle, enabled: true });
    items.push(Item::Does { label: words.next.clone(), act: Act::Next, enabled: chosen });
    items.push(Item::Does { label: words.previous.clone(), act: Act::Previous, enabled: chosen });
    items.push(Item::Rule);
    items.push(Item::Does { label: words.show.clone(), act: Act::Show, enabled: true });
    items.push(Item::Does { label: words.mini_window.clone(), act: Act::MiniWindow, enabled: true });
    items.push(Item::Does { label: words.quit.clone(), act: Act::Quit, enabled: true });
    items
}

/// The tooltip over the icon: the app's name, and under it the song playing.
pub fn tooltip(playing: Option<&Playing>) -> (String, String) {
    ("Jukebox".to_string(), playing.map(named).unwrap_or_default())
}

/// How far the wheel turns for one notch as a tray is told it: Qt's eighths of a degree, a
/// notch fifteen degrees, which is what Plasma passes on; a touchpad's smaller turns add up to
/// one.
pub const NOTCH: i32 = 120;

/// The wheel turned [delta] more (up is more) with [rest] of a notch left from before: how many
/// whole notches that comes to, the rest kept for the next turn.
pub fn notches(rest: &mut i32, delta: i32) -> i32 {
    *rest += delta;
    let whole = *rest / NOTCH;
    *rest -= whole * NOTCH;
    whole
}

/// The volume's [step] of [steps] moved by [notches], kept between silence and the whole.
pub fn volume_after(step: u32, steps: u32, notches: i32) -> u32 {
    (i64::from(step) + i64::from(notches)).clamp(0, i64::from(steps)) as u32
}

/// What closing the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// The window goes and the app stays, playing, in the tray.
    Hide,
    /// The app ends, as Quit in the tray's menu ends it.
    Quit,
}

/// Closing the window, where [keep_playing] is the setting (Settings › Player, kept playing by
/// default) and [tray_shown] whether the desktop shows the tray's icon now: without the icon
/// there would be nothing left on the screen to bring the window back with, so the app ends.
pub fn on_close(keep_playing: bool, tray_shown: bool) -> Closing {
    if keep_playing && tray_shown { Closing::Hide } else { Closing::Quit }
}

/// What a click on the icon does to the window: shown where it is gone, or behind others or
/// folded away; put away where it is in front already, so that the icon goes both ways as a
/// player's tray icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Show,
    Hide,
}

pub fn on_click(visible: bool, in_front: bool) -> Click {
    if visible && in_front { Click::Hide } else { Click::Show }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> Words {
        Words {
            play: "Play".into(),
            pause: "Pause".into(),
            next: "Next track".into(),
            previous: "Previous track".into(),
            show: "Show Jukebox".into(),
            quit: "Quit".into(),
            mini_window: "Mini window".into(),
        }
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Song(named) => format!("[{named}]"),
                Item::Rule => "—".into(),
                Item::Does { label, enabled: true, .. } => label.clone(),
                Item::Does { label, enabled: false, .. } => format!("({label})"),
            })
            .collect()
    }

    /// The song playing heads the menu, not pressed, then the buttons with Pause while it
    /// plays, then the window and Quit.
    #[test]
    fn the_menu_tells_of_the_song_and_its_buttons() {
        let playing = Playing { title: "Bir Tat".into(), artist: Some("Cem Yılmaz".into()), on: true };
        assert_eq!(
            labels(&menu(Some(&playing), None, &words())),
            ["[Bir Tat — Cem Yılmaz]", "—", "Pause", "Next track", "Previous track", "—", "Show Jukebox", "Mini window", "Quit"]
        );
        let paused = Playing { on: false, ..playing };
        assert_eq!(labels(&menu(Some(&paused), None, &words()))[2], "Play");
        let acts: Vec<Act> = menu(Some(&paused), None, &words())
            .into_iter()
            .filter_map(|item| match item {
                Item::Does { act, .. } => Some(act),
                _ => None,
            })
            .collect();
        assert_eq!(acts, [Act::Toggle, Act::Next, Act::Previous, Act::Show, Act::MiniWindow, Act::Quit]);
    }

    /// What a phone plays, to be continued here, heads the buttons; it is an act of its own.
    #[test]
    fn what_a_phone_plays_is_continued_from_the_menu() {
        let playing = Playing { title: "Here".into(), artist: None, on: false };
        let items = menu(Some(&playing), Some("Continue here: There"), &words());
        assert_eq!(labels(&items), ["[Here]", "—", "Continue here: There", "Play", "Next track", "Previous track", "—", "Show Jukebox", "Mini window", "Quit"]);
        assert!(matches!(items[2], Item::Does { act: Act::Continue, .. }));
        assert_eq!(labels(&menu(None, Some("Continue here: There"), &words()))[0], "Continue here: There");
        assert_eq!(Act::at(Act::Continue.place()), Some(Act::Continue));
    }

    /// With nothing chosen yet there is no song to name, Play still plays, Next and Previous
    /// have nowhere to go.
    #[test]
    fn with_nothing_chosen_the_menu_has_no_song() {
        assert_eq!(labels(&menu(None, None, &words())), ["Play", "(Next track)", "(Previous track)", "—", "Show Jukebox", "Mini window", "Quit"]);
    }

    /// Slint's menu gets the lines in their groups, each act by its place.
    #[test]
    fn the_groups_are_between_the_lines() {
        let playing = Playing { title: "Song".into(), artist: None, on: false };
        let with_song = groups(&menu(Some(&playing), None, &words()));
        assert_eq!(with_song.iter().map(Vec::len).collect::<Vec<_>>(), [1, 3, 3]);
        assert_eq!(groups(&menu(None, None, &words())).len(), 2);
        assert!(Act::ALL.iter().all(|act| Act::at(act.place()) == Some(*act)));
        assert_eq!(Act::at(7), None);
        assert_eq!(Act::at(-1), None);
    }

    #[test]
    fn the_tooltip_names_the_song() {
        let playing = Playing { title: "Song".into(), artist: None, on: true };
        assert_eq!(tooltip(Some(&playing)), ("Jukebox".into(), "Song".into()));
        let blank = Playing { artist: Some("  ".into()), ..playing.clone() };
        assert_eq!(named(&blank), "Song");
        assert_eq!(tooltip(None), ("Jukebox".into(), String::new()));
    }

    /// The window goes to the tray only where the setting keeps playing and the tray is there
    /// to come back from.
    #[test]
    fn closing_hides_only_to_a_tray_that_is_there() {
        assert_eq!(on_close(true, true), Closing::Hide);
        assert_eq!(on_close(true, false), Closing::Quit);
        assert_eq!(on_close(false, true), Closing::Quit);
        assert_eq!(on_close(false, false), Closing::Quit);
    }

    #[test]
    fn a_click_shows_what_is_not_in_front_and_hides_what_is() {
        assert_eq!(on_click(false, false), Click::Show);
        assert_eq!(on_click(true, false), Click::Show);
        assert_eq!(on_click(true, true), Click::Hide);
    }

    /// A notch of the wheel is a step of the volume; a touchpad's small turns add up to one,
    /// and the volume stays between silence and the whole.
    #[test]
    fn the_wheel_turns_the_volume_a_notch_a_step() {
        let mut rest = 0;
        assert_eq!(notches(&mut rest, 120), 1);
        assert_eq!(notches(&mut rest, -240), -2);
        assert_eq!((notches(&mut rest, 50), notches(&mut rest, 50), notches(&mut rest, 50)), (0, 0, 1));
        assert_eq!(rest, 30);
        assert_eq!(volume_after(19, 20, 3), 20);
        assert_eq!(volume_after(1, 20, -3), 0);
        assert_eq!(volume_after(10, 20, 1), 11);
    }
}
