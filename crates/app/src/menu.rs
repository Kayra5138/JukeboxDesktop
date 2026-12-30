//! A song's menu, as the phone's (useTrackMenu, TrackMenu.tsx): asked for by the other button on
//! any row of songs, or its three dots, and drawn as the one kind of menu (ui/cards.slint,
//! ui/menus.slint): the song at the top, who it is by leading to them, the most used across
//! under it and the rest in a list, a tape's in place of a song's. Its entries are the phone's,
//! in its order, less what the desktop cannot do yet, which is left out rather than drawn dead.
//! And the question before something that cannot be taken back (ConfirmSheet), for whatever
//! needs to ask one (`ask`).

use std::cell::RefCell;
use std::time::Duration;

use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::library::Track;
use crate::playing::{self, Place};
use crate::upkeep::aside::Aside;
use crate::{AppWindow, Asking, Telling, Choosing, Library, MenuItem, OptionRow, PlainMenu, Prompting, RowLook, SongMenu, notice, sections, settings};

/// What a song's menu has, across the top and in the list, the phone's own (SONG_MENU).
const SONG_QUICK: &[&str] = &["playNext", "addToQueue", "addToPlaylist", "share"];
const SONG_ROWS: &[&str] =
    &["keepListened", "playSimilar", "playOnly", "phone", "album", "details", "tiles", "trim", "setAside", "bringBack", "asideWith", "delete"];
/// A tape's, in place of a song's (TAPE_MENU).
const TAPE_QUICK: &[&str] = &["playFromStart", "playNext", "addToQueue", "share"];
const TAPE_ROWS: &[&str] = &["markTape", "phone", "series", "tapeFolder", "tapeDetails", "delete"];

/// What the desktop does of those so far (sharing as a desktop can: src/share.rs). The game and
/// the tapes' places come with what they need.
const DONE_HERE: &[&str] = &[
    "playNext", "addToQueue", "addToPlaylist", "share", "keepListened", "playSimilar", "playOnly", "album", "details", "tapeFolder", "trim", "setAside", "bringBack",
    "asideWith", "delete",
];

/// What cannot be done to a song listened to and not kept (NOT_FOR_LISTENED): its file is the
/// app's own and the library has no such song, so there is no record to go to, no details to
/// edit and no file of the library's to delete. Put in a list or hearted, it is kept, and
/// becomes one.
const NOT_FOR_LISTENED: &[&str] = &["album", "tiles", "trim", "details", "delete", "setAside", "bringBack", "asideWith", "phone"];

/// What a song can be done with on the phone connected, in one place under its menu's one entry,
/// On the phone (the phone's SongOnComputer, mirrored): played there, next there,
/// or at the end of what plays there (docs/sync-protocol.md §7.3 `play.these`, `queue.add`); and
/// played on both devices from its start (§7.4 `link` with it; "directly there"),
/// which a tape is not.
const ON_THE_PHONE: &[&str] = &["phonePlay", "phoneBoth", "phoneNext", "phoneQueue"];

/// The three that say how a song is set aside, one at a time (ASIDE_BY): to set it aside, to
/// bring it back, or that it went with something else.
fn aside_entry(aside: Aside) -> &'static str {
    match aside {
        Aside::Not => "setAside",
        Aside::Itself => "bringBack",
        Aside::Others => "asideWith",
    }
}

/// The phone's setting for the rows' three dots (SETTINGS.moreButton).
const DOTS_SETTING: &str = "ui:moreButton";

#[derive(Deserialize)]
struct Said {
    label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    entries: std::collections::HashMap<String, Said>,
    quick: std::collections::HashMap<String, String>,
    row_menu: String,
    close: String,
    cancel: String,
    unknown_artist: String,
    sample: Sample,
    heart: Heart,
}

/// What the heart beside a song's name says, filled and emptied.
#[derive(Deserialize)]
struct Heart {
    add: Said,
    remove: Said,
}

#[derive(Deserialize)]
struct Sample {
    title: String,
    body: String,
    yes: String,
}

/// The menus' words in the language in use (the words' `menus`).
fn words() -> std::sync::Arc<Words> {
    crate::words::part("menus")
}

/// What the menu is open for: the song, the place in the queue it was asked for at (UP NEXT's
/// rows, which can be taken out of it), and the names its heading leads to.
struct Asked {
    track: Track,
    queued: Option<usize>,
    names: Vec<String>,
    /// Opened on the bar of what plays.
    playing: bool,
}

/// What a line typed in answer is given to (TextPrompt's onSubmit): taken, or refused with the
/// heading that says why, the card staying for another (the sleep timer's minutes).
type OnText = Box<dyn FnMut(String) -> Result<(), String>>;

/// What one of a few choices is given to (OptionSheet's onChoose).
type OnChoice = Box<dyn FnOnce(usize)>;

thread_local! {
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
    /// What a yes to the question asked does.
    static ON_YES: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    /// What is done with the line asked for.
    static ON_TEXT: RefCell<Option<OnText>> = RefCell::new(None);
    /// What is done with the choice made.
    static ON_CHOICE: RefCell<Option<OnChoice>> = RefCell::new(None);
    /// What is done once the card read has been put away.
    static ON_TOLD: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    /// What is done with the entry pressed on a plain menu.
    static ON_ENTRY: RefCell<Option<Box<dyn FnOnce(String)>>> = RefCell::new(None);
}

/// Whether [action] is offered for a song (offered): only where there is a record to go to, or a
/// folder of tapes, and not where the way to it leads to the page it is asked on ([hidden]); of
/// the three about setting aside, the one that says how it is ([aside]), and none for a tape,
/// which is in no Tracks view.
fn offered(action: &str, track: &Track, tape: bool, aside: Aside, hidden: &[&str]) -> bool {
    let listened = crate::listen::is_listened(&track.id);
    // On the phone only while one is connected.
    (DONE_HERE.contains(&action) || (action == "phone" && crate::handoff::phone_connected()))
        // Kept from its menu only where it is a song listened to and not kept (src/listen.rs).
        && (action != "keepListened" || listened)
        && !(listened && NOT_FOR_LISTENED.contains(&action))
        && !hidden.contains(&action)
        && (action != "album" || track.album.as_deref().is_some_and(|a| !a.trim().is_empty()))
        // The tapes the desktop knows are never a followed show's, whose way is to its series.
        && (action != "tapeFolder" || tape)
        // Where it can go some way: as a link, or as its file (share/ways.ts).
        && (action != "share" || crate::share::shareable(track, tape))
        && (!["setAside", "bringBack", "asideWith"].contains(&action) || (!tape && aside_entry(aside) == action))
}

/// The entries of the menu of [track] (a tape's where [tape]), across the top and in the list;
/// first in the list the way out of what it was asked for in (TakeOut): `takeOutQueue` in the
/// queue, `takeOutList` on the page of a list somebody arranged.
fn layout(track: &Track, tape: bool, aside: Aside, take_out: Option<&'static str>, hidden: &[&str]) -> (Vec<&'static str>, Vec<&'static str>) {
    let (quick, rows) = if tape { (TAPE_QUICK, TAPE_ROWS) } else { (SONG_QUICK, SONG_ROWS) };
    let shown = |action: &&&str| offered(action, track, tape, aside, hidden);
    let quick = quick.iter().filter(shown).copied().collect();
    let mut list: Vec<&str> = take_out.into_iter().collect();
    list.extend(rows.iter().filter(shown).copied());
    (quick, list)
}

/// The mark of each (TrackMenu's ICONS), by its name in ui/menus.slint.
fn icon(action: &str) -> &'static str {
    match action {
        "playNext" => "play-next",
        "addToQueue" => "queue",
        "playSimilar" => "sparkle",
        "keepListened" => "plus",
        "playOnly" => "play-outline",
        "album" => "disc",
        "details" => "pencil",
        "trim" => "trim",
        "tapeFolder" => "library",
        "addToPlaylist" => "list-add",
        "share" => "share",
        "takeOutQueue" | "takeOutList" => "minus",
        "setAside" | "asideWith" => "aside",
        "bringBack" => "brought-back",
        "delete" => "trash",
        "miniSettings" => "settings",
        "continueThere" | "letGo" | "phone" | "phonePlay" => "phone",
        "playBoth" | "phoneBoth" => "both-devices",
        "phoneNext" => "play-next",
        "phoneQueue" => "queue",
        _ => "",
    }
}

fn item(words: &Words, action: &str) -> MenuItem {
    let label = match action {
        // The phone's is Delete from phone, its file erased; here it goes to the system's trash.
        "delete" => crate::words::own("moveToTrash"),
        "miniSettings" => crate::words::own("miniSettings"),
        "continueThere" => crate::words::own("syncContinueThere"),
        "playBoth" => crate::words::own("syncPlayBoth"),
        "letGo" => crate::words::own("syncLetGo"),
        "phone" => crate::words::own("syncOnPhone"),
        "phonePlay" => crate::words::own("syncPlayOnPhone"),
        "phoneBoth" => crate::words::own("syncPlayBoth"),
        "phoneNext" => crate::words::own("syncNextOnPhone"),
        "phoneQueue" => crate::words::own("syncQueueOnPhone"),
        _ => words.entries.get(action).map_or(action.to_string(), |said| said.label.clone()),
    };
    let short = words.quick.get(action).cloned().unwrap_or_else(|| label.clone());
    // The phone's entries say a line more, as the phone's own do.
    let detail = match action {
        "phone" => crate::words::own("syncOnPhoneHint"),
        "phonePlay" => crate::words::own("syncPlayOnPhoneHint"),
        "phoneBoth" => crate::words::own("syncPlayBothHint"),
        // From the bar of what plays: what plays here, from where it is (on_the_phone).
        "continueThere" => crate::words::own("syncContinueThereHint"),
        "playBoth" => crate::words::own("syncPlayBothHereHint"),
        "phoneNext" => crate::words::own("syncNextOnPhoneHint"),
        "phoneQueue" => crate::words::own("syncQueueOnPhoneHint"),
        _ => String::new(),
    };
    MenuItem {
        key: action.into(),
        label: label.into(),
        short: short.into(),
        icon: icon(action).into(),
        danger: action == "delete",
        detail: detail.into(),
    }
}

/// Opens the menu of the song on row [row] of [list] (`tracks`, `entries`, `page`, `list` the
/// list open in the Lists tab, `next`, the player's songs to come, or `now`, the song in the
/// player, held on the bar of what is playing) at [x], [y] in the window.
/// The song of row [row] of [list] to the end of the queue, as its menu's Add to queue does
/// (Ctrl and the middle button on its row).
pub fn queue_row(window: &AppWindow, list: &str, row: usize) {
    if let Some(track) = track_of_row(list, row) {
        playing::insert(window, track, Place::End);
    }
}

/// The song of row [row] of [list], as a song's menu names them.
pub fn track_of_row(list: &str, row: usize) -> Option<Track> {
    if list == "list" { crate::lists::track_at(row) } else { sections::track_at(list, row) }
}

pub fn open(window: &AppWindow, list: &str, row: usize, x: f32, y: f32) {
    let (track, queued) = if list == "now" {
        // As the phone's bar opens it (NowPlayingBar's HoldMenu): the song's own menu, nothing
        // taken out of it and no way out of a queue it is playing in.
        match playing::on_the_bar() {
            Some(track) => (track, None),
            None => return,
        }
    } else if list == "next" {
        match playing::queued(row) {
            Some((track, at)) => (track, Some(at)),
            None => return,
        }
    } else {
        let found = if list == "list" { crate::lists::track_at(row) } else { sections::track_at(list, row) };
        match found {
            Some(track) => (track, None),
            None => return,
        }
    };
    let words = words();
    let tape = sections::is_tape(&track);
    // On the page of its own record or folder, the way there is left out (WITHOUT_ALBUM); not
    // from the player, which is over every page.
    let (on_album, on_folder) = if list == "page" { sections::on_its_page(&track) } else { (false, false) };
    let hidden: Vec<&str> = [("album", on_album), ("tapeFolder", on_folder)].into_iter().filter(|(_, on)| *on).map(|(a, _)| a).collect();
    // Out of the list it is on the page of, where that list is an order somebody chose.
    let take_out = if queued.is_some() {
        Some("takeOutQueue")
    } else if list == "list" && crate::lists::open_arranged() {
        Some("takeOutList")
    } else {
        None
    };
    // How it is set aside, which only a song is: its menu says the one that fits.
    let aside = if tape {
        Aside::Not
    } else {
        let (library, root) = crate::songs::library();
        let music: Vec<Track> = library.into_iter().filter(|t| !crate::library::is_tape(&t.folder, &root)).collect();
        crate::upkeep::aside::aside_of(&track.id, &music)
    };
    let (quick, mut rows) = layout(&track, tape, aside, take_out, &hidden);
    // Held on the bar of what is playing, its menu ends with the way to the bar's own settings:
    // what holding it opens is chosen there.
    if list == "now" {
        // Continue on the phone and Play on both devices are in its On the phone card
        // (not twice); only Let go, while both play as one, stands here.
        if crate::linked::is_linked() {
            rows.push("letGo");
        }
        rows.push("miniSettings");
    }
    // A tape with nobody named says nothing there, and its artist leads nowhere; a song's
    // artists lead to them, a song by nobody says so.
    let names = if tape { Vec::new() } else { sections::names_of(&track) };
    let plain = match (tape, names.is_empty()) {
        (true, _) => track.artist.clone().unwrap_or_default(),
        (false, true) => words.unknown_artist.clone(),
        (false, false) => String::new(),
    };
    let menu = window.global::<SongMenu>();
    menu.set_song(sections::song_of(&track));
    menu.set_plain(plain.into());
    let said: Vec<SharedString> = names.iter().map(|n| n.as_str().into()).collect();
    menu.set_artists(ModelRc::new(VecModel::from(said)));
    menu.set_quick(ModelRc::new(VecModel::from(quick.iter().map(|a| item(&words, a)).collect::<Vec<_>>())));
    menu.set_entries(ModelRc::new(VecModel::from(rows.iter().map(|a| item(&words, a)).collect::<Vec<_>>())));
    // The heart where Favorites is on, for a song: a tape is nobody's favourite.
    let hearted = crate::lists::is_favorite(&track.id);
    menu.set_heart(!tape && crate::lists::favorites_shown());
    menu.set_hearted(hearted);
    menu.set_heart_said(heart_said(&words, hearted).into());
    menu.set_x(x);
    menu.set_y(y);
    menu.set_open(true);
    ASKED.with(|asked| *asked.borrow_mut() = Some(Asked { track, queued, names, playing: list == "now" }));
}

/// What the heart says it does: fill where it is empty, empty where it is full.
fn heart_said(words: &Words, hearted: bool) -> String {
    if hearted { words.heart.remove.label.clone() } else { words.heart.add.label.clone() }
}

/// Out of the player and to the Library tab, for a page of it to be opened there (the phone's
/// `leave`: the player put away under the page first).
fn leave(window: &AppWindow) {
    window.set_player_open(false);
    window.set_tab(0);
}

/// Does what the entry [action] of the menu that was open does.
fn chose(window: &AppWindow, action: &str) {
    let Some(Asked { track, queued, playing: on_the_bar, .. }) = ASKED.with(|asked| asked.borrow_mut().take()) else { return };
    // What is done to the song where it is answers in its rows (Echo); what goes somewhere answers
    // there, along the page's name.
    if matches!(action, "playNext" | "addToQueue" | "keepListened" | "addToPlaylist") {
        echo(window, &track.id);
    }
    match action {
        "playNext" => playing::insert(window, track, Place::Next),
        "addToQueue" => playing::insert(window, track, Place::End),
        "playSimilar" => playing::play_similar(window, track),
        // Copied into the library off the window's thread, its history with it; how it went
        // said where the song's heart is shown.
        "keepListened" => {
            let id = track.id.clone();
            std::thread::spawn(move || {
                let kept = crate::listen::keep_listened(&id);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(window) = crate::youtube::page::the_window() {
                        let said = crate::listen::kept_words();
                        if kept.is_some() {
                            notice::tell(&window, &said, false);
                        }
                    }
                });
            });
        }
        "playOnly" => playing::play_list(window, vec![track], 0),
        "album" => {
            leave(window);
            sections::go_to_album(&track);
        }
        // Opened over the tab it was asked in, the player put away first (the phone's goTo).
        "details" => {
            window.set_player_open(false);
            crate::details::open(window, &track.id);
        }
        "trim" => crate::trimming::open(window, track),
        "tapeFolder" => {
            leave(window);
            sections::go_to_folder(&track);
        }
        // Offered back for a few seconds where it was, as one taken out of a list is
        // (PlayerSheet's takeOutOfQueue).
        "takeOutQueue" => {
            if let Some(at) = queued {
                playing::take_out_offering_back(window, at);
            }
        }
        "addToPlaylist" => {
            // The lists where the menu was, as the phone's card takes the menu's place.
            let menu = window.global::<SongMenu>();
            crate::lists::add_to_list(window, vec![track.id], menu.get_x(), menu.get_y());
        }
        "takeOutList" => crate::lists::take_out_of_open(window, &track),
        "share" => crate::share::share(window, vec![track]),
        // A card of its own where the menu was, the song at its head.
        "phone" => {
            let menu = window.global::<SongMenu>();
            on_the_phone(window, track, (menu.get_x(), menu.get_y()), on_the_bar);
        }
        // Kept out of Tracks and of what keeps the music going, or back (setAside.ts).
        "setAside" | "bringBack" => crate::upkeep::pages::set_song_aside(window, &track.id, action == "setAside"),
        // Set aside with something else, which is brought back from where everything set aside is.
        "asideWith" => {
            leave(window);
            window.set_tab(3);
            window.global::<crate::Settings>().invoke_open("set-aside".into());
        }
        // To the system's trash once it has been asked, the system's question on the phone.
        "delete" => crate::upkeep::pages::ask_to_delete(window, vec![track]),
        "continueThere" => crate::handoff::continue_there(window),
        "playBoth" => crate::linked::link_here(window),
        "letGo" => crate::linked::let_go(window),
        "miniSettings" => {
            window.set_player_open(false);
            window.set_tab(3);
            window.global::<crate::Settings>().invoke_open("settings-miniplayer".into());
        }
        _ => {}
    }
}

/// Asks [title] ([body] under it) before something that cannot be taken back, [yes] its answer,
/// in red where [danger]; [then] is done if that is the answer (ConfirmSheet).
pub fn ask(window: &AppWindow, title: &str, body: &str, yes: &str, danger: bool, then: impl FnOnce() + 'static) {
    ask_with(window, title, body, &words().cancel, yes, danger, then);
}

/// [ask], the way out called [no] where Cancel is not the word for it (ConfirmSheet's
/// `cancelLabel`: the details' Keep editing).
pub fn ask_with(window: &AppWindow, title: &str, body: &str, no: &str, yes: &str, danger: bool, then: impl FnOnce() + 'static) {
    let asking = window.global::<Asking>();
    asking.set_title(title.into());
    asking.set_body(body.into());
    asking.set_yes(yes.into());
    asking.set_no(no.into());
    asking.set_danger(danger);
    ON_YES.with(|on| *on.borrow_mut() = Some(Box::new(then)));
    asking.set_open(true);
}

/// Says [title] and [body] on a card that goes only by its cross (the phone's Dialog `crossed`
/// and `firm`, no answers), for what has to be read; [then] once it has been put away.
pub fn tell_card(window: &AppWindow, title: &str, body: &str, then: impl FnOnce() + 'static) {
    let telling = window.global::<Telling>();
    telling.set_title(title.into());
    telling.set_body(body.into());
    ON_TOLD.with(|on| *on.borrow_mut() = Some(Box::new(then)));
    telling.set_open(true);
}

/// Asks for a line of text (TextPrompt): [heading], [placeholder] in the empty box, [initial] in
/// it to begin with (a name to be changed), [confirm] on the answer that gives it; [then] is
/// given what was typed, trimmed, never nothing.
pub fn prompt(window: &AppWindow, heading: &str, placeholder: &str, initial: &str, confirm: &str, then: impl FnOnce(String) + 'static) {
    let mut then = Some(then);
    prompt_until(window, heading, placeholder, initial, confirm, move |text| {
        if let Some(then) = then.take() {
            then(text);
        }
        Ok(())
    });
}

/// As [prompt], where nothing is an answer too (TextPrompt `optional`: a mark's note), [hint]
/// under the heading; [then] is given what was typed, trimmed, and may be given nothing.
pub fn prompt_optional(window: &AppWindow, heading: &str, hint: &str, placeholder: &str, initial: &str, confirm: &str, then: impl FnOnce(String) + 'static) {
    prompt(window, heading, placeholder, initial, confirm, then);
    let prompting = window.global::<Prompting>();
    prompting.set_hint(hint.into());
    prompting.set_optional(true);
}

/// As [prompt], [then] answering whether what was typed is taken: refused, it says why and the
/// heading says it in place of the question, where a Start that did nothing would be taken for a
/// press that was missed (the sleep timer's TextPrompt).
pub fn prompt_until(
    window: &AppWindow,
    heading: &str,
    placeholder: &str,
    initial: &str,
    confirm: &str,
    then: impl FnMut(String) -> Result<(), String> + 'static,
) {
    let prompting = window.global::<Prompting>();
    prompting.set_heading(heading.into());
    prompting.set_hint("".into());
    prompting.set_optional(false);
    prompting.set_placeholder(placeholder.into());
    prompting.set_initial(initial.into());
    prompting.set_confirm(confirm.into());
    ON_TEXT.with(|on| *on.borrow_mut() = Some(Box::new(then)));
    prompting.set_paged(false);
    prompting.set_open(true);
}

/// [prompt_until] asked from inside the player's card of settings: shown as a page of it, its way
/// back the card's (the phone's TextPrompt `page` in a TabbedCard; the sleep
/// timer's minutes were a card over the card).
pub fn prompt_in_panel(
    window: &AppWindow,
    heading: &str,
    placeholder: &str,
    initial: &str,
    confirm: &str,
    then: impl FnMut(String) -> Result<(), String> + 'static,
) {
    prompt_until(window, heading, placeholder, initial, confirm, then);
    window.global::<Prompting>().set_paged(true);
    window.global::<crate::Panel>().invoke_go("prompt".into());
}

/// Asks for one of a few choices on a card (the phone's OptionSheet): [heading], each choice's
/// name and what it means, the one [chosen] ticked, [note] under them all; [then] is given the
/// one pressed, which puts the card away.
pub fn choose(window: &AppWindow, heading: &str, note: &str, options: &[(String, String)], chosen: usize, then: impl FnOnce(usize) + 'static) {
    let choosing = window.global::<Choosing>();
    choosing.set_heading(heading.into());
    choosing.set_note(note.into());
    let rows: Vec<OptionRow> = options.iter().map(|(label, detail)| OptionRow { label: label.as_str().into(), detail: detail.as_str().into() }).collect();
    choosing.set_options(ModelRc::new(VecModel::from(rows)));
    choosing.set_chosen(chosen as i32);
    choosing.set_close_said(words().close.as_str().into());
    ON_CHOICE.with(|on| *on.borrow_mut() = Some(Box::new(then)));
    choosing.set_paged(false);
    choosing.set_open(true);
}

/// [choose] asked from inside the player's card of settings: shown as a page of it, its way back
/// the card's (the phone's OptionSheet `page` in a TabbedCard; not a card over it).
pub fn choose_in_panel(window: &AppWindow, heading: &str, note: &str, options: &[(String, String)], chosen: usize, then: impl FnOnce(usize) + 'static) {
    choose(window, heading, note, options, chosen, then);
    window.global::<Choosing>().set_paged(true);
    window.global::<crate::Panel>().invoke_go("choose".into());
}

/// The card of what [track] can be done with on the phone connected (ON_THE_PHONE), at [at]; each
/// asked of the phone, and said where it cannot be (not connected; the phone's `no` says so too,
/// handoff::refused).
///
/// Opened from the bar of what plays ([playing]), its first two are what plays here as it is:
/// Continue on the phone (the queue from where it is, §7.3) and Play on both devices with it
/// (§7.4), the bar's menu having no entries of its own for them.
pub fn on_the_phone(window: &AppWindow, track: Track, at: (f32, f32), playing: bool) {
    let words = words();
    // Tapes are left out of playing on both (§7.4).
    let tape = sections::is_tape(&track);
    let entries = ON_THE_PHONE
        .iter()
        .filter(|action| !(tape && **action == "phoneBoth"))
        .map(|action| match *action {
            "phonePlay" if playing && crate::handoff::can_continue_there() => "continueThere",
            "phoneBoth" if playing && crate::linked::can_link_here() => "playBoth",
            action => action,
        })
        .map(|action| item(&words, action))
        .collect();
    let weak = window.as_weak();
    let artist = track.artist.clone().unwrap_or_default();
    let title = track.title.clone();
    plain(window, &title, &artist, Vec::new(), entries, at, move |action| {
        let Some(window) = weak.upgrade() else { return };
        let asked = match action.as_str() {
            "phonePlay" => crate::handoff::play_on_phone(&track),
            "continueThere" => {
                crate::handoff::continue_there(&window);
                true
            }
            "playBoth" => {
                crate::linked::link_here(&window);
                true
            }
            "phoneBoth" => crate::linked::play_on_both(&window, track.clone()),
            "phoneNext" => crate::handoff::queue_on_phone(&track, crate::sync::live::Put::Next),
            "phoneQueue" => crate::handoff::queue_on_phone(&track, crate::sync::live::Put::End),
            _ => return,
        };
        if !asked {
            notice::tell(&window, &crate::words::own("syncNotHanded"), true);
        }
    });
}

/// Opens a menu with nothing at its head but [title] (and [detail] under it), [quick] across the
/// top and [entries] under them, at [x], [y] in the window; [then] is given the word of the entry
/// pressed (the phone's SelectionActions sheet, a MenuCard).
pub fn plain(window: &AppWindow, title: &str, detail: &str, quick: Vec<MenuItem>, entries: Vec<MenuItem>, at: (f32, f32), then: impl FnOnce(String) + 'static) {
    plain_about(window, title, detail, "", quick, entries, at, then);
}

/// [plain] with what there is to say about the thing at length, under its entries: its first
/// line a heading (a Discover song's "Why this song" and why, DiscoverMenu).
#[allow(clippy::too_many_arguments)]
pub fn plain_about(window: &AppWindow, title: &str, detail: &str, about: &str, quick: Vec<MenuItem>, entries: Vec<MenuItem>, (x, y): (f32, f32), then: impl FnOnce(String) + 'static) {
    let menu = window.global::<PlainMenu>();
    let (heading, lines) = about.split_once('\n').unwrap_or((about, ""));
    menu.set_about_heading(heading.into());
    menu.set_about(lines.into());
    menu.set_title(title.into());
    menu.set_detail(detail.into());
    menu.set_quick(ModelRc::new(VecModel::from(quick)));
    menu.set_entries(ModelRc::new(VecModel::from(entries)));
    menu.set_close_said(words().close.as_str().into());
    menu.set_x(x);
    menu.set_y(y);
    ON_ENTRY.with(|on| *on.borrow_mut() = Some(Box::new(then)));
    menu.set_open(true);
}

/// Connects the menus of [window]'s rows, and its questions.
pub fn attach(window: &AppWindow) {
    let words = words();
    let look = window.global::<RowLook>();
    look.set_dots(settings::read(DOTS_SETTING).as_deref() != Some("false"));
    look.set_dots_said(words.row_menu.as_str().into());
    let menu = window.global::<SongMenu>();
    menu.set_close_said(words.close.as_str().into());

    let weak = window.as_weak();
    menu.on_ask(move |list, row, x, y| {
        if let Some(window) = weak.upgrade() {
            open(&window, &list, row.max(0) as usize, x, y);
        }
    });
    let weak = window.as_weak();
    menu.on_queue(move |list, row| {
        if let Some(window) = weak.upgrade() {
            queue_row(&window, &list, row.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    menu.on_chose(move |action| {
        if let Some(window) = weak.upgrade() {
            chose(&window, &action);
        }
    });
    let weak = window.as_weak();
    menu.on_artist(move |at| {
        let name = ASKED.with(|asked| asked.borrow_mut().take().and_then(|a| a.names.get(at.max(0) as usize).cloned()));
        if let (Some(window), Some(name)) = (weak.upgrade(), name) {
            leave(&window);
            sections::go_to_artist(&name);
        }
    });
    // The heart pressed: the song in Favorites or out, the menu left open for whatever else it
    // was asked for, as the phone's.
    let weak = window.as_weak();
    menu.on_heart_pressed(move || {
        let Some(window) = weak.upgrade() else { return };
        let Some(id) = ASKED.with(|asked| asked.borrow().as_ref().map(|asked| asked.track.id.clone())) else { return };
        let now = crate::lists::set_favorite(&window, &id, !crate::lists::is_favorite(&id));
        echo(&window, &id);
        let menu = window.global::<SongMenu>();
        menu.set_hearted(now);
        menu.set_heart_said(heart_said(&self::words(), now).into());
    });
    questions(window);
}

/// The question's yes answered with what it was asked for.
pub fn questions(window: &AppWindow) {
    window.global::<Telling>().on_closed(|| {
        if let Some(then) = ON_TOLD.with(|on| on.borrow_mut().take()) {
            then();
        }
    });
    window.global::<Asking>().on_confirmed(|| {
        if let Some(then) = ON_YES.with(|on| on.borrow_mut().take()) {
            then();
        }
    });
    window.global::<PlainMenu>().on_chose(|key| {
        if let Some(then) = ON_ENTRY.with(|on| on.borrow_mut().take()) {
            then(key.to_string());
        }
    });
    // Taken trimmed, and not at all where nothing is left of it: the card stays for a name.
    window.global::<Choosing>().on_chose(|at| {
        if let Some(then) = ON_CHOICE.with(|on| on.borrow_mut().take()) {
            then(at.max(0) as usize);
        }
    });
    let weak = window.as_weak();
    window.global::<Prompting>().on_submitted(move |text| {
        let text = text.trim();
        let optional = weak.upgrade().is_some_and(|window| window.global::<Prompting>().get_optional());
        if text.is_empty() && !optional {
            return false;
        }
        let Some(mut then) = ON_TEXT.with(|on| on.borrow_mut().take()) else { return true };
        match then(text.to_string()) {
            Ok(()) => true,
            Err(why) => {
                if let Some(window) = weak.upgrade() {
                    window.global::<Prompting>().set_heading(why.into());
                }
                ON_TEXT.with(|on| *on.borrow_mut() = Some(then));
                false
            }
        }
    });
}

/// JUKEBOX_MENU=<row> opens the menu of that row of the songs (of the page JUKEBOX_OPEN opened,
/// of the songs to come with JUKEBOX_PLAYER=1), at JUKEBOX_MENU_AT=<x>,<y> in the window (its middle by default), and
/// JUKEBOX_ASK=1 asks a question as the phone's lists ask one: for pictures of them, once the
/// library is read.
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let row: Option<usize> = std::env::var("JUKEBOX_MENU").ok().and_then(|s| s.parse().ok());
    let asks = std::env::var_os("JUKEBOX_ASK").is_some();
    if row.is_none() && !asks {
        return None;
    }
    let at: Option<(f32, f32)> = std::env::var("JUKEBOX_MENU_AT").ok().and_then(|s| {
        let (x, y) = s.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    });
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, Duration::from_millis(700), move || {
        let Some(window) = weak.upgrade() else { return };
        if let Some(row) = row {
            let size = window.window().size().to_logical(window.window().scale_factor());
            let (x, y) = at.unwrap_or((size.width / 2., size.height / 2.));
            // In the player, the menu of one of the songs to come: the first few songs added to
            // the queue for it, waiting there unplayed, as Add to queue leaves them.
            let list = if window.get_player_open() {
                "next"
            } else if window.global::<Library>().get_opened().open {
                "page"
            } else {
                "tracks"
            };
            if list == "next" {
                for at in 0..=row + 3 {
                    if let Some(track) = sections::track_at("tracks", at) {
                        playing::insert(&window, track, Place::End);
                    }
                }
            }
            open(&window, list, row, x, y);
            // JUKEBOX_MENU_CHOOSE=<entry> presses one of its entries (`album`, `takeOutQueue`…), for a
            // picture of what it does.
            if let Ok(action) = std::env::var("JUKEBOX_MENU_CHOOSE") {
                window.global::<SongMenu>().set_open(false);
                chose(&window, &action);
            }
        }
        if asks {
            let words = words();
            let sample = &words.sample;
            ask(&window, &sample.title, &sample.body, &sample.yes, true, || {});
        }
    });
    Some(timer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(album: Option<&str>) -> Track {
        Track {
            genre: None,
            id: "desktop:1".into(),
            path: Default::default(),
            filename: "a.mp3".into(),
            folder: "Music/Jukebox/".into(),
            title: "A".into(),
            artist: Some("B".into()),
            album: album.map(Into::into),
            album_artist: None,
            track: None,
            duration_sec: 1.,
            size: 0,
            modified: 0,
            added_at: 0,
            disc: None,
            year: None,
        }
    }

    /// A song's menu in the phone's order, less what the desktop does not do yet; the way to its
    /// record only where it has one and is not on its page; taken out of the queue first.
    #[test]
    fn lays_a_songs_menu_out_as_the_phone_does() {
        let on_record = song(Some("Record"));
        let not = Aside::Not;
        assert_eq!(
            layout(&on_record, false, not, None, &[]),
            (vec!["playNext", "addToQueue", "addToPlaylist", "share"], vec!["playSimilar", "playOnly", "album", "details", "trim", "setAside", "delete"])
        );
        assert_eq!(layout(&on_record, false, not, None, &["album"]).1, vec!["playSimilar", "playOnly", "details", "trim", "setAside", "delete"]);
        assert_eq!(layout(&song(Some("  ")), false, not, None, &[]).1, vec!["playSimilar", "playOnly", "details", "trim", "setAside", "delete"]);
        assert_eq!(
            layout(&song(None), false, not, Some("takeOutQueue"), &[]).1,
            vec!["takeOutQueue", "playSimilar", "playOnly", "details", "trim", "setAside", "delete"]
        );
        assert_eq!(layout(&song(None), false, not, Some("takeOutList"), &[]).1, vec!["takeOutList", "playSimilar", "playOnly", "details", "trim", "setAside", "delete"]);
        // Set aside by itself, its menu brings it back; with something else, it says so.
        assert_eq!(layout(&song(None), false, Aside::Itself, None, &[]).1, vec!["playSimilar", "playOnly", "details", "trim", "bringBack", "delete"]);
        assert_eq!(layout(&song(None), false, Aside::Others, None, &[]).1, vec!["playSimilar", "playOnly", "details", "trim", "asideWith", "delete"]);
    }

    /// A tape's: no record, nothing played only, never set aside; its folder, and deleting it; and
    /// shared only as its file, there being no link to somebody's own recording.
    #[test]
    fn lays_a_tapes_menu_out_as_the_phone_does() {
        assert_eq!(layout(&song(Some("Book")), true, Aside::Itself, None, &[]), (vec!["playNext", "addToQueue"], vec!["tapeFolder", "delete"]));
    }

    /// Every entry offered has its words and its mark.
    #[test]
    fn every_entry_is_said_and_marked() {
        let words = words();
        for action in DONE_HERE.iter().chain(["takeOutQueue", "takeOutList"].iter()) {
            assert!(words.entries.contains_key(*action), "{action} has no words");
            assert!(!icon(action).is_empty(), "{action} has no mark");
        }
    }
}

/// The rows of song [id] glow once (Echo, ui/echo.slint): what was done to
/// it answered where it is, with nothing held back for it. Let go of once the glow is over, so
/// that a row made later for it does not glow.
pub fn echo(window: &AppWindow, id: &str) {
    let echo = window.global::<crate::Echo>();
    echo.set_key(id.into());
    let rung = echo.get_rung() + 1;
    echo.set_rung(rung);
    echo.set_lit(true);
    // Lit a moment, then let go of to fade; the song let go of once it has.
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(140), move || {
        let Some(window) = weak.upgrade() else { return };
        let echo = window.global::<crate::Echo>();
        if echo.get_rung() == rung {
            echo.set_lit(false);
        }
    });
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(900), move || {
        let Some(window) = weak.upgrade() else { return };
        let echo = window.global::<crate::Echo>();
        if echo.get_rung() == rung {
            echo.set_key("".into());
        }
    });
}
