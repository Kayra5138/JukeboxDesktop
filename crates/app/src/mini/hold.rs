//! The song on the bar of what is playing held, as the phone's is long-pressed (NowPlayingBar's
//! `held`, Settings › Mini player › Holding it opens, `mini:hold`): the pointer's long press is
//! the other button, as a row's menu is. Nothing, by default as on the phone; the
//! song's menu round the pointer; or the player opened with its queue up or with its words
//! (useOpenPlayerWith). The player stands sideways here, its words in the queue's column: with
//! the queue asked for, the words give it back its place.

use slint::ComponentHandle;

use super::Hold;
use crate::{AppWindow, Lyrics, MiniLook};

/// What holding the song does, for [window]'s bar.
pub fn connect(window: &AppWindow) {
    let weak = window.as_weak();
    window.global::<MiniLook>().on_held(move |x, y| {
        if let Some(window) = weak.upgrade() {
            held(&window, Hold::chosen(), x, y);
        }
    });
}

/// The song held at [x], [y] in the window, holding it set to [hold].
pub fn held(window: &AppWindow, hold: Hold, x: f32, y: f32) {
    match hold {
        Hold::Nothing => {}
        Hold::Menu => crate::menu::open(window, "now", 0, x, y),
        Hold::Queue | Hold::Lyrics => {
            window.global::<Lyrics>().invoke_show(hold == Hold::Lyrics);
            window.set_player_open(true);
        }
    }
}
