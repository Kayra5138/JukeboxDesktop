//! What was just done, said for a moment along the foot of the window, as the phone says it
//! (lib/ui/undo.ts, UndoNotice, Snack): a song taken out of a list or out of the queue offered
//! back for a few seconds ([offer_undo]), or only word of how something went ([tell]), in the
//! colour of a failure where it did not go. One at a time: a new one takes the place of the one
//! standing, which is settled then as it would have been when it ran out. Drawn by notice.slint.
//!
//! What is done at once is what is seen to be done: the song gone from the list or the queue.
//! What cannot be taken back waits for the offer to run out (`commit`), and is not done at all if
//! the offer is taken.

use std::cell::RefCell;
use std::time::Duration;

use serde::Deserialize;
use slint::ComponentHandle;

use crate::{AppWindow, Notice, settings};

const DATA: &str = include_str!("../../../data/notices.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    undo_ms: u64,
    undo_offers: String,
}

/// What the notices say, the phone's (the words' `notices`), in the language in use.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub undo: String,
    removed_from_list: String,
    removed_from_queue: String,
    /// What an offer to undo a reset says (the equalizer's way back to flat).
    pub reset: String,
}

impl Words {
    /// "Taken out of the list: [title]".
    pub fn removed_from_list(&self, title: &str) -> String {
        self.removed_from_list.replace("{title}", title)
    }

    /// "Taken out of the queue: [title]".
    pub fn removed_from_queue(&self, title: &str) -> String {
        self.removed_from_queue.replace("{title}", title)
    }
}

fn file() -> File {
    serde_json::from_str(DATA).expect("data/notices.json reads")
}

pub fn words() -> Words {
    (*crate::words::part::<Words>("notices")).clone()
}

/// How long a notice stands before it goes by itself (UNDO_MS).
fn undo_ms() -> u64 {
    file().undo_ms
}

/// How long somebody has asked the system to be given to act on something that goes away by
/// itself: Android's Time to take action on the phone (actionTime.ts). The desktops have no one
/// such setting that the app can read on all three yet, so nothing is asked for; Windows' "Show
/// notifications for" (SPI_GETMESSAGEDURATION) is the one to read here once it is.
fn asked() -> u64 {
    0
}

/// [ms], or longer where somebody has asked for more time to act (actionTime).
pub fn action_time(ms: u64, asked: u64) -> u64 {
    ms.max(asked)
}

/// Whether offers to undo are made at all (SETTINGS.undoOffers, on unless turned off); word of
/// how something went is not an offer and is said either way.
fn offering() -> bool {
    settings::read(&file().undo_offers).as_deref() != Some("false")
}

type Then = Box<dyn FnOnce()>;

/// The notice standing.
struct Offer {
    id: u64,
    undo: Option<Then>,
    commit: Option<Then>,
}

/// The one notice there is room for, and the count that gives each its number (the phone's
/// `offer` store and `made`). Answers with what is to be done once it has been let go of, since
/// what is done may say something itself.
#[derive(Default)]
struct Standing {
    made: u64,
    offer: Option<Offer>,
}

impl Standing {
    /// Whatever was waiting on the notice standing is to be done now, and nothing is said
    /// (settle).
    fn settle(&mut self) -> Option<Then> {
        self.offer.take().and_then(|offer| offer.commit)
    }

    /// A new notice in the place of the one standing, which is settled; its number, and what the
    /// one before was waiting on.
    fn put(&mut self, undo: Option<Then>, commit: Option<Then>) -> (u64, Option<Then>) {
        let before = self.settle();
        self.made += 1;
        self.offer = Some(Offer { id: self.made, undo, commit });
        (self.made, before)
    }

    /// Notice [id] has stood its time: settled, unless another has taken its place since.
    fn ran_out(&mut self, id: u64) -> Option<Option<Then>> {
        if self.offer.as_ref().is_some_and(|offer| offer.id == id) { Some(self.settle()) } else { None }
    }

    /// The offer taken: undone, and what was waiting on it never done (takeUndo).
    fn take(&mut self) -> Option<Then> {
        self.offer.take().and_then(|offer| offer.undo)
    }
}

thread_local! {
    static STANDING: RefCell<Standing> = RefCell::default();
    /// The one clock, started again for each notice.
    static CLOCK: slint::Timer = slint::Timer::default();
}

/// Says [text] for a few seconds in the place an offer to undo it would be, with nothing to
/// press: wherever the page has been scrolled to, it is seen. [bad] where it did not go, said in
/// the colour of a failure. Not turned off with the offers: it is not one.
pub fn tell(window: &AppWindow, text: &str, bad: bool) {
    show(window, text, bad, None, None, None);
}

/// Offers [undo] for a few seconds, said as [text], with Undo at its right; nothing is offered
/// where offers are turned off.
pub fn offer_undo(window: &AppWindow, text: &str, undo: impl FnOnce() + 'static) {
    if !offering() {
        settle(window);
        return;
    }
    show(window, text, false, Some(words().undo), Some(Box::new(undo)), None);
}

fn show(window: &AppWindow, text: &str, bad: bool, action: Option<String>, undo: Option<Then>, commit: Option<Then>) {
    let (id, before) = STANDING.with(|standing| standing.borrow_mut().put(undo, commit));
    if let Some(before) = before {
        before();
    }
    let notice = window.global::<Notice>();
    notice.set_text(text.into());
    notice.set_bad(bad);
    notice.set_action(action.unwrap_or_default().into());
    notice.set_id(id as i32);
    notice.set_shown(true);
    let weak = window.as_weak();
    let lasts = Duration::from_millis(action_time(undo_ms(), asked()));
    CLOCK.with(|clock| {
        clock.start(slint::TimerMode::SingleShot, lasts, move || {
            let Some(then) = STANDING.with(|standing| standing.borrow_mut().ran_out(id)) else { return };
            if let Some(window) = weak.upgrade() {
                window.global::<Notice>().set_shown(false);
            }
            if let Some(then) = then {
                then();
            }
        });
    });
}

/// The notice standing put away, and what it was waiting on done.
fn settle(window: &AppWindow) {
    CLOCK.with(|clock| clock.stop());
    let then = STANDING.with(|standing| standing.borrow_mut().settle());
    window.global::<Notice>().set_shown(false);
    if let Some(then) = then {
        then();
    }
}

/// Connects the notice's Undo; JUKEBOX_TELL=<words> says something as the window opens, with
/// JUKEBOX_TELL_UNDO=1 offered back and JUKEBOX_TELL_BAD=1 gone wrong, for pictures of the card.
pub fn attach(window: &AppWindow) {
    let weak = window.as_weak();
    window.global::<Notice>().on_act(move || {
        CLOCK.with(|clock| clock.stop());
        let undo = STANDING.with(|standing| standing.borrow_mut().take());
        if let Some(window) = weak.upgrade() {
            window.global::<Notice>().set_shown(false);
        }
        if let Some(undo) = undo {
            undo();
        }
    });
    if let Ok(text) = std::env::var("JUKEBOX_TELL") {
        if std::env::var_os("JUKEBOX_TELL_UNDO").is_some() {
            offer_undo(window, &text, || {});
        } else {
            tell(window, &text, std::env::var_os("JUKEBOX_TELL_BAD").is_some());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// A note of what was done, for the closures to write in.
    fn log() -> Rc<RefCell<Vec<&'static str>>> {
        Rc::new(RefCell::new(Vec::new()))
    }

    fn noted(log: &Rc<RefCell<Vec<&'static str>>>, what: &'static str) -> Option<Then> {
        let log = log.clone();
        Some(Box::new(move || log.borrow_mut().push(what)))
    }

    /// A notice stands as long as the phone's, longer only where more time was asked for:
    /// actionTime's own answers (scripts/export-phone.mjs).
    #[test]
    fn stands_as_long_as_the_phones() {
        let data: serde_json::Value = serde_json::from_str(DATA).unwrap();
        assert_eq!(undo_ms(), 6000);
        for case in data["actionTime"].as_array().unwrap() {
            let [ms, asked, phone] = [0, 1, 2].map(|at| case[at].as_u64().unwrap());
            assert_eq!(action_time(ms, asked), phone, "{case}");
        }
        assert_eq!(action_time(undo_ms(), asked()), undo_ms());
    }

    /// One at a time: a new notice takes the old one's place, which is settled then, its commit
    /// done and its undo never; the old one's clock running out afterwards does nothing to the
    /// new one.
    #[test]
    fn a_new_notice_takes_the_old_ones_place() {
        let log = log();
        let mut standing = Standing::default();
        let (first, before) = standing.put(noted(&log, "undo 1"), noted(&log, "commit 1"));
        assert!(before.is_none());
        let (second, before) = standing.put(noted(&log, "undo 2"), None);
        assert_ne!(first, second);
        before.unwrap()();
        assert_eq!(*log.borrow(), ["commit 1"]);
        assert!(standing.ran_out(first).is_none(), "the first's clock is not the second's");
        assert!(standing.offer.as_ref().is_some_and(|offer| offer.id == second));
        standing.take().unwrap()();
        assert_eq!(*log.borrow(), ["commit 1", "undo 2"]);
        assert!(standing.offer.is_none());
    }

    /// Run out, a notice goes and what it waited on is done; taken, what it waited on never is.
    #[test]
    fn runs_out_or_is_taken() {
        let log = log();
        let mut standing = Standing::default();
        let (id, _) = standing.put(noted(&log, "undo"), noted(&log, "commit"));
        standing.ran_out(id).unwrap().unwrap()();
        assert_eq!(*log.borrow(), ["commit"]);
        assert!(standing.take().is_none(), "nothing is left to undo once it has run out");
        let (_, _) = standing.put(noted(&log, "undo again"), noted(&log, "never"));
        standing.take().unwrap()();
        assert!(standing.settle().is_none());
        assert_eq!(*log.borrow(), ["commit", "undo again"]);
    }

    /// In a window of Slint's own that draws nothing: a notice with Undo is there to be pressed,
    /// and pressed, it goes and its undo is done; another said in its place stands its own six
    /// seconds and is gone after them, the first one's clock having no say.
    #[test]
    fn the_window_says_it_and_puts_it_away() {
        use i_slint_backend_testing::{AccessibleRole, ElementQuery};
        use slint::platform::PointerEventButton;

        i_slint_backend_testing::init_no_event_loop();
        let window = AppWindow::new().unwrap();
        crate::words::show_with(&window, 10);
        attach(&window);
        crate::columns::page_size(&window, 1200., 800.);
        window.show().unwrap();
        let undo_button = |window: &AppWindow| {
            ElementQuery::from_root(window).match_accessible_label("Undo").match_accessible_role(AccessibleRole::Button).find_all()
        };
        let notice = window.global::<Notice>();

        let log = log();
        show(&window, "Taken out of the list: Song", false, Some(words().undo), noted(&log, "undone"), None);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
        let found = undo_button(&window);
        assert_eq!(found.len(), 1, "one Undo");
        found[0].mock_single_click(PointerEventButton::Left);
        assert_eq!(*log.borrow(), ["undone"]);
        assert!(!notice.get_shown());

        show(&window, "First", false, None, None, None);
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(4_000));
        tell(&window, "Second", true);
        assert_eq!((notice.get_text().as_str(), notice.get_bad()), ("Second", true));
        assert!(undo_button(&window).is_empty(), "word of how it went has nothing to press");
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(5_000));
        assert!(notice.get_shown(), "the first one's six seconds are not the second's");
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(1_100));
        assert!(!notice.get_shown());
    }

    /// The words are the phone's, the song's name where it puts it: at the end, where a line too
    /// long for the card is cut.
    #[test]
    fn says_what_the_phone_says() {
        let words = words();
        assert_eq!(words.undo, "Undo");
        assert_eq!(words.removed_from_list("Song"), "Taken out of the list: Song");
        assert_eq!(words.removed_from_queue("Song"), "Taken out of the queue: Song");
        assert_eq!(words.reset, "Reset");
        assert_eq!(file().undo_offers, "ui:undoOffers");
    }
}
