//! The window's own keys (desktop-ui-todo 1; Spotify's and Roon's): what plays, the volume, the
//! tabs, and the card that shows every key, since nothing in the app has a tooltip.
//! Only a key no page and no card took comes here (app.slint's key handler, last): a box
//! being typed in keeps its letters and its Ctrl+arrows, the rack its arrows, a card its Escape.

use std::cell::Cell;

use slint::platform::Key;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::words::own;
use crate::{AppWindow, Bars, Going, ShortcutGroup, ShortcutLine, Shortcuts};

/// What a key is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Next,
    Previous,
    Jump(bool),
    Volume(bool),
    Mute,
    Shuffle,
    Repeat,
    /// The tab in this place along the bar, from nought.
    Tab(usize),
    Shortcuts,
    /// The window over the whole screen, or back (F11).
    FullScreen,
    /// Into the search box of the tab open (Ctrl+F).
    Find,
    /// The whole window a step larger (1), smaller (-1) or as it was (0): Ctrl and plus, minus,
    /// nought.
    Zoom(i32),
    /// The keyboard's place on the Library's wall or list moved: entries across, rows down (the
    /// arrows), or to its first or last (Home, End).
    Cursor(i32, i32),
    CursorEnd(bool),
    /// Enter on the keyboard's place.
    Enter,
    /// The mini window opened or closed (Ctrl+Shift+M).
    MiniWindow,
    /// The keyboard to the queue, or back to the page (Tab, F6).
    Pane,
    /// The song the keyboard is on taken out of the queue (Delete), or moved a row up or down
    /// (Alt and ↑ ↓), while the keyboard has the queue.
    TakeOut,
    Shift(i32),
}

/// The action of [text] pressed with Ctrl, Shift and Alt as said; none for a key that is no
/// shortcut. Space (play or pause) is the window's own, before any page.
pub fn action(text: &str, control: bool, shift: bool, alt: bool) -> Option<Action> {
    if alt {
        return match (control, shift) {
            (false, false) if text == char::from(Key::UpArrow).to_string() => Some(Action::Shift(-1)),
            (false, false) if text == char::from(Key::DownArrow).to_string() => Some(Action::Shift(1)),
            _ => None,
        };
    }
    let key = |key: Key| text == char::from(key).to_string();
    let letter = |letter: char| text.chars().eq([letter]) || text.chars().eq([letter.to_ascii_uppercase()]);
    match (control, shift) {
        (true, false) if key(Key::RightArrow) => Some(Action::Next),
        (true, false) if key(Key::LeftArrow) => Some(Action::Previous),
        (true, false) if key(Key::UpArrow) => Some(Action::Volume(true)),
        (true, false) if key(Key::DownArrow) => Some(Action::Volume(false)),
        (true, false) if letter('s') => Some(Action::Shuffle),
        (true, false) if letter('r') => Some(Action::Repeat),
        (true, false) if letter('f') => Some(Action::Find),
        (true, true) if letter('m') => Some(Action::MiniWindow),
        (true, _) if text == "+" || text == "=" => Some(Action::Zoom(1)),
        (true, false) if text == "-" => Some(Action::Zoom(-1)),
        (true, false) if text == "0" => Some(Action::Zoom(0)),
        (true, false) if text == "/" => Some(Action::Shortcuts),
        (true, false) => text.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| Action::Tab(n - 1)),
        (false, true) if key(Key::RightArrow) => Some(Action::Jump(true)),
        (false, true) if key(Key::LeftArrow) => Some(Action::Jump(false)),
        (false, _) if text == "?" => Some(Action::Shortcuts),
        (false, false) if key(Key::F1) => Some(Action::Shortcuts),
        (false, false) if key(Key::F11) => Some(Action::FullScreen),
        (false, false) if key(Key::UpArrow) => Some(Action::Cursor(0, -1)),
        (false, false) if key(Key::DownArrow) => Some(Action::Cursor(0, 1)),
        (false, false) if key(Key::LeftArrow) => Some(Action::Cursor(-1, 0)),
        (false, false) if key(Key::RightArrow) => Some(Action::Cursor(1, 0)),
        (false, false) if key(Key::Home) => Some(Action::CursorEnd(false)),
        (false, false) if key(Key::End) => Some(Action::CursorEnd(true)),
        (false, false) if key(Key::Return) => Some(Action::Enter),
        (false, false) if key(Key::Tab) || key(Key::F6) => Some(Action::Pane),
        (false, false) if key(Key::Delete) => Some(Action::TakeOut),
        (false, false) if letter('m') => Some(Action::Mute),
        _ => None,
    }
}

thread_local! {
    /// The volume's step before M muted it, to come back to.
    static MUTED_FROM: Cell<Option<u32>> = const { Cell::new(None) };
}

pub fn attach(window: &AppWindow) {
    let weak = window.as_weak();
    window.global::<Shortcuts>().on_pressed(move |text, control, shift, alt| {
        let Some(window) = weak.upgrade() else { return false };
        let Some(action) = action(&text, control, shift, alt) else {
            // A letter no shortcut takes, with no box to take it: typed into the tab's search.
            return !control && !alt && typed(&text) && crate::tabs::type_in(&window, &text);
        };
        // The queue's, while the keyboard has it (src/queue_keys.rs).
        if crate::queue_keys::has() {
            if let Some(taken) = crate::queue_keys::pressed(&window, action) {
                return taken;
            }
        }
        // The keyboard's place, where the Library has it; the keys go on otherwise.
        match action {
            Action::Pane => crate::queue_keys::take(&window),
            Action::TakeOut | Action::Shift(_) => false,
            // A list open in the Lists tab first, then the Library's page or view.
            Action::Cursor(across, down) => crate::lists::cursor_step(&window, across + down, None).unwrap_or_else(|| crate::sections::cursor_step(across, down, None)),
            Action::CursorEnd(last) => crate::lists::cursor_step(&window, 0, Some(last)).unwrap_or_else(|| crate::sections::cursor_step(0, 0, Some(last))),
            Action::Enter => crate::lists::cursor_enter(&window).unwrap_or_else(crate::sections::cursor_enter),
            _ => {
                act(&window, action);
                true
            }
        }
    });
    // JUKEBOX_KEYS=1 shows the card of shortcuts, for a picture of it.
    if std::env::var_os("JUKEBOX_KEYS").is_some() {
        show(window);
    }
}

fn act(window: &AppWindow, action: Action) {
    use crate::audio::volume;
    match action {
        Action::Next => window.invoke_next(),
        Action::Previous => window.invoke_previous(),
        Action::Jump(forward) => {
            window.invoke_jump(forward);
            crate::mini::bar::said_place(window);
        }
        Action::Volume(up) => {
            MUTED_FROM.with(|from| from.set(None));
            let step = volume::step();
            let to = if up { (step + 1).min(volume::STEPS) } else { step.saturating_sub(1) };
            crate::mini::bar::volume_by(window, to);
        }
        Action::Mute => {
            let step = volume::step();
            let to = match MUTED_FROM.with(Cell::take) {
                Some(from) if step == 0 => from,
                _ if step == 0 => volume::STEPS / 2,
                _ => {
                    MUTED_FROM.with(|from| from.set(Some(step)));
                    0
                }
            };
            crate::mini::bar::volume_by(window, to);
        }
        Action::Shuffle => window.global::<Going>().invoke_shuffle(),
        Action::Repeat => window.global::<Going>().invoke_cycle_repeat(),
        Action::Tab(n) => {
            use slint::Model;
            let Some(tab) = window.global::<Bars>().get_tabs().row_data(n) else { return };
            window.set_player_open(false);
            window.set_tab(tab);
        }
        Action::Shortcuts => show(window),
        Action::Find => crate::tabs::find(window),
        Action::Zoom(by) => crate::zoom::by(window, by),
        Action::MiniWindow => crate::mini_window::toggle(window),
        Action::Cursor(..) | Action::CursorEnd(_) | Action::Enter | Action::Pane | Action::TakeOut | Action::Shift(_) => {}
        Action::FullScreen => {
            let whole = !window.window().is_fullscreen();
            window.window().set_fullscreen(whole);
        }
    }
}

/// Whether [text] is something written (a letter, a figure, a mark), not a key of its own
/// (Slint gives those as characters of Unicode's private use area) nor a space.
pub fn typed(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_control() && !c.is_whitespace() && !('\u{e000}'..='\u{f8ff}').contains(&c))
}

/// The card of every shortcut, in the language in use.
fn show(window: &AppWindow) {
    let shortcuts = window.global::<Shortcuts>();
    shortcuts.set_title(own("keysTitle").into());
    shortcuts.set_groups(ModelRc::new(VecModel::from(groups())));
    shortcuts.set_open(true);
}

fn groups() -> Vec<ShortcutGroup> {
    let (left, right, up, down) = (arrow_sign(Key::LeftArrow), arrow_sign(Key::RightArrow), arrow_sign(Key::UpArrow), arrow_sign(Key::DownArrow));
    let ctrl = own("keyCtrl");
    let shift = own("keyShift");
    let line = |said: &str, keys: &[&str]| ShortcutLine {
        said: own(said).into(),
        keys: ModelRc::new(VecModel::from(keys.iter().map(|key| (*key).into()).collect::<Vec<slint::SharedString>>())),
    };
    let group = |heading: &str, lines: Vec<ShortcutLine>| ShortcutGroup { heading: own(heading).into(), lines: ModelRc::new(VecModel::from(lines)) };
    vec![
        group(
            "keysPlaying",
            vec![
                line("keysPlayPause", &[&own("keySpace")]),
                line("keysNext", &[&ctrl, "+", right]),
                line("keysPrevious", &[&ctrl, "+", left]),
                line("keysJump", &[&shift, "+", left, "/", right]),
                line("keysVolume", &[&ctrl, "+", down, "/", up]),
                line("keysMute", &["M"]),
                line("keysShuffle", &[&ctrl, "+", "S"]),
                line("keysRepeat", &[&ctrl, "+", "R"]),
            ],
        ),
        group(
            "keysMoving",
            vec![
                line("keysTabs", &[&ctrl, "+", "1…5"]),
                line("keysFind", &[&ctrl, "+", "F"]),
                line("keysRows", &[up, down, left, right, &own("keyEnter")]),
                line("keysQueue", &["Tab", "/", "F6"]),
                line("keysBack", &["Esc"]),
                line("keysRack", &[left, right, &own("keyHome"), &own("keyEnd"), &own("keyEnter")]),
                line("keysAll", &[&ctrl, "+", "A"]),
                line("keysPaste", &[&ctrl, "+", "V"]),
                line("keysCarry", &[&ctrl, "+", &own("keyDrag")]),
                line("keysZoom", &[&ctrl, "+", "+", "/", "−", "/", "0"]),
                line("keysFullScreen", &["F11"]),
                line("keysMiniWindow", &[&ctrl, "+", &shift, "+", "M"]),
                line("keysShortcuts", &["?", "/", "F1"]),
            ],
        ),
    ]
}

/// The arrow printed on the key's cap.
fn arrow_sign(key: Key) -> &'static str {
    match key {
        Key::LeftArrow => "←",
        Key::RightArrow => "→",
        Key::UpArrow => "↑",
        _ => "↓",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(key: Key) -> String {
        char::from(key).to_string()
    }

    #[test]
    fn the_keys_of_what_plays() {
        assert_eq!(action(&arrow(Key::RightArrow), true, false, false), Some(Action::Next));
        assert_eq!(action(&arrow(Key::F11), false, false, false), Some(Action::FullScreen));
        assert_eq!(action("f", true, false, false), Some(Action::Find));
        assert_eq!(action("M", true, true, false), Some(Action::MiniWindow));
        assert_eq!(action(&arrow(Key::Tab), false, false, false), Some(Action::Pane));
        assert_eq!(action(&arrow(Key::UpArrow), false, false, true), Some(Action::Shift(-1)));
        assert_eq!(action(&arrow(Key::Delete), false, false, false), Some(Action::TakeOut));
        assert!(typed("a") && typed("Ş") && typed("7"));
        assert!(!typed(" ") && !typed(&arrow(Key::F11)) && !typed("\t") && !typed(""));
        assert_eq!(action("+", true, true, false), Some(Action::Zoom(1)));
        assert_eq!(action("=", true, false, false), Some(Action::Zoom(1)));
        assert_eq!(action("-", true, false, false), Some(Action::Zoom(-1)));
        assert_eq!(action("0", true, false, false), Some(Action::Zoom(0)));
        assert_eq!(action(&arrow(Key::DownArrow), false, false, false), Some(Action::Cursor(0, 1)));
        assert_eq!(action(&arrow(Key::Return), false, false, false), Some(Action::Enter));
        assert_eq!(action(&arrow(Key::LeftArrow), true, false, false), Some(Action::Previous));
        assert_eq!(action(&arrow(Key::RightArrow), false, true, false), Some(Action::Jump(true)));
        assert_eq!(action(&arrow(Key::DownArrow), true, false, false), Some(Action::Volume(false)));
        assert_eq!(action("m", false, false, false), Some(Action::Mute));
        assert_eq!(action("S", true, false, false), Some(Action::Shuffle));
        assert_eq!(action("r", true, false, false), Some(Action::Repeat));
    }

    #[test]
    fn the_tabs_and_the_card() {
        assert_eq!(action("1", true, false, false), Some(Action::Tab(0)));
        assert_eq!(action("5", true, false, false), Some(Action::Tab(4)));
        assert_eq!(action("?", false, true, false), Some(Action::Shortcuts));
        assert_eq!(action(&arrow(Key::F1), false, false, false), Some(Action::Shortcuts));
    }

    #[test]
    fn a_plain_arrow_or_letter_is_no_shortcut() {
        // The arrows alone go about the Library's wall (what has them first keeps them: the rack,
        // the recap, a box typed in), letters with typing.
        assert_eq!(action(&arrow(Key::RightArrow), false, false, false), Some(Action::Cursor(1, 0)));
        assert_eq!(action("s", false, false, false), None);
        assert_eq!(action("m", true, false, false), None);
        assert_eq!(action("m", false, false, true), None);
    }
}
