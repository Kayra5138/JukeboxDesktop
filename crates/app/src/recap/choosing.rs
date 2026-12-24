//! The recap's own choices on the window (the phone's RecapSettings, under Customize beside its
//! cards): the page filled from the shared settings as it opens, every choice written under the
//! phone's key as it is made (`recap::choices`), and the cards made again as chosen once the page
//! is put away, on the card that was showing.
//!
//! For pictures of it: JUKEBOX_RECAP_CHOICES=1 opens the page with the recap (JUKEBOX_RECAP).

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::choices::{self, HEADED, Hidden, HiddenSong};
use super::hide::{Found, Song, hide_matches};
use super::more::MORE_CARDS;
use super::report::heading_of;
use super::words::words;
use crate::library::{Cache, Track};
use crate::stats::period::PeriodId;
use crate::{AppWindow, Recap, RecapChoiceRow, RecapChoiceWords, RecapChoices, RecapHideRow, RecapSwitch, RecapTray, places, settings};

thread_local! {
    static OPEN: RefCell<Open> = RefCell::new(Open::default());
}

/// What the page holds while it is open: the library looked through for what to hide, what was
/// found, and whether anything was chosen that the cards have to be made again for.
#[derive(Default)]
struct Open {
    tracks: Option<Rc<Vec<Track>>>,
    found: Vec<Found>,
    changed: bool,
}

fn kept(choice: &str) -> Option<String> {
    settings::read(&choices::key(choice))
}

fn write(choice: &str, value: &str) {
    settings::write(&choices::key(choice), value);
    OPEN.with(|open| open.borrow_mut().changed = true);
}

fn strings(list: &[String]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(list.iter().map(SharedString::from).collect::<Vec<_>>()))
}

/// The phone's key of each tray of the page.
fn tray_key(tray: RecapTray) -> &'static str {
    match tray {
        RecapTray::Colours => "colours",
        RecapTray::Backdrop => "backdrop",
        RecapTray::Wall => "wall",
        RecapTray::Rank => "rank",
        RecapTray::Rows => "rows",
        RecapTray::Time => "time",
        RecapTray::Size => "size",
    }
}

/// The phone's key of each switch of the page.
fn switch_key(switch: RecapSwitch) -> &'static str {
    match switch {
        RecapSwitch::Photos => "photos",
        RecapSwitch::Minutes => "minutes",
        RecapSwitch::Plays => "plays",
        RecapSwitch::Totals => "totals",
        RecapSwitch::Compare => "compare",
        RecapSwitch::Daily => "daily",
        RecapSwitch::Name => "name",
        RecapSwitch::Date => "date",
        RecapSwitch::Home => "home",
        RecapSwitch::Tapes => "tapes",
    }
}

/// The page's words in the language in use.
fn said(window: &AppWindow) {
    let w = words();
    let c = |key: &str| w.choice(key);
    let list = |keys: &[&str]| strings(&keys.iter().map(|key| c(key)).collect::<Vec<_>>());
    window.global::<RecapChoices>().set_words(RecapChoiceWords {
        look: c("look").into(),
        colours: c("colours").into(),
        colours_options: list(&["coloursCover", "coloursPalette", "coloursTheme"]),
        backdrop: c("backdrop").into(),
        backdrop_options: list(&[
            "backdropGradient",
            "backdropStripes",
            "backdropGrooves",
            "backdropWave",
            "backdropShapes",
            "backdropDots",
            "backdropBlurred",
        ]),
        backdrop_note: c("backdropNote").into(),
        wall: c("wall").into(),
        wall_options: list(&["wallOff", "wallFaint", "wallNormal", "wallStrong"]),
        photos: c("photos").into(),
        photos_note: c("photosNote").into(),
        content: c("content").into(),
        rank: c("rank").into(),
        rank_options: list(&["rankTime", "rankPlays"]),
        rows: c("rows").into(),
        rows_options: list(&["five", "ten"]),
        time: c("time").into(),
        time_options: list(&["minutes", "hours"]),
        minutes_on_rows: c("minutesOnRows").into(),
        minutes_note: c("minutesNote").into(),
        plays: c("plays").into(),
        plays_note: c("playsNote").into(),
        totals: c("totals").into(),
        totals_note: c("totalsNote").into(),
        compare: c("compare").into(),
        compare_note: c("compareNote").into(),
        daily: c("daily").into(),
        daily_note: c("dailyNote").into(),
        cards: c("cards").into(),
        cards_note: c("cardsNote").into(),
        hidden: c("hidden").into(),
        hidden_note: c("hiddenNote").into(),
        find_to_hide: c("findToHide").into(),
        words: c("words").into(),
        name: c("name").into(),
        date: c("date").into(),
        home: c("home").into(),
        size: c("size").into(),
        size_options: list(&["sizeStory", "sizePost", "sizeSquare"]),
        tapes: c("tapes").into(),
        tapes_cards: c("tapesCards").into(),
        tapes_note: c("tapesNote").into(),
        reset: c("reset").into(),
    });
    window.global::<Recap>().set_customize_label(w.customize_label.as_str().into());
}

/// What a later card is called on the page: what it is, not its heading, which may be written over.
fn card_title(card: &str) -> String {
    let key = match card {
        "first" => "cardFirst",
        "obsession" => "cardObsession",
        "newFaces" => "cardNewFaces",
        "album" => "cardAlbum",
        "months" => "cardMonths",
        _ => "cardListener",
    };
    words().choice(key)
}

/// The page as the settings stand.
fn fill(window: &AppWindow) {
    let page = window.global::<RecapChoices>();
    let tray = |choice: &str| choices::place_in_tray(choice, &choices::value_of(choice, kept(choice).as_deref())) as i32;
    let on = |choice: &str| choices::value_of(choice, kept(choice).as_deref()) == "true";
    page.set_colours(tray("colours"));
    page.set_backdrop(tray("backdrop"));
    page.set_wall(tray("wall"));
    page.set_rank(tray("rank"));
    page.set_rows(tray("rows"));
    page.set_time(tray("time"));
    page.set_size(tray("size"));
    page.set_photos(on("photos"));
    page.set_minutes(on("minutes"));
    page.set_plays(on("plays"));
    page.set_totals(on("totals"));
    page.set_compare(on("compare"));
    page.set_daily(on("daily"));
    page.set_name(on("name"));
    page.set_date(on("date"));
    page.set_home(on("home"));
    page.set_tapes(on("tapes"));
    let cards: Vec<RecapChoiceRow> =
        MORE_CARDS.iter().map(|card| RecapChoiceRow { title: card_title(card).into(), on: on(card), value: SharedString::new() }).collect();
    page.set_cards(ModelRc::new(VecModel::from(cards)));
    let written = choices::headings_of(kept("headings").as_deref());
    let headings: Vec<RecapChoiceRow> = HEADED
        .iter()
        .map(|card| RecapChoiceRow {
            title: heading_of(card, PeriodId::Year).into(),
            on: false,
            value: written.get(*card).cloned().unwrap_or_default().into(),
        })
        .collect();
    page.set_headings(ModelRc::new(VecModel::from(headings)));
    show_hidden(window);
}

/// A song's or an artist's row: its name, what it is, and the thing to do with it.
fn hide_row(title: &str, detail: Option<&str>, action: &str) -> RecapHideRow {
    RecapHideRow {
        title: title.into(),
        detail: detail.unwrap_or_default().into(),
        action: action.into(),
        said: format!("{action}: {title}").into(),
    }
}

/// What is kept off, and what the letters typed find.
fn show_hidden(window: &AppWindow) {
    let page = window.global::<RecapChoices>();
    let w = words();
    let hidden = Hidden::read(kept("hidden").as_deref());
    let an_artist = w.choice("anArtist");
    let rows: Vec<RecapHideRow> = hidden
        .artists
        .iter()
        .map(|name| hide_row(name, Some(&an_artist), &w.choice("show")))
        .chain(hidden.songs.iter().map(|song| hide_row(&song.title, song.artist.as_deref(), &w.choice("show"))))
        .collect();
    page.set_hidden(ModelRc::new(VecModel::from(rows)));
    let looking = page.get_looking().to_string();
    let found = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        // The library read only once something is looked for.
        if looking.trim().is_empty() {
            open.found.clear();
            return Vec::new();
        }
        let tracks = open
            .tracks
            .get_or_insert_with(|| Rc::new(Cache::open(&places::library_cache()).and_then(|cache| cache.tracks()).unwrap_or_default()))
            .clone();
        let songs: Vec<Song> = tracks.iter().map(|track| Song { id: &track.id, title: &track.title, artist: track.artist.as_deref() }).collect();
        let ids: Vec<String> = hidden.songs.iter().map(|song| song.id.clone()).collect();
        open.found = hide_matches(&looking, &songs, &ids, &hidden.artists);
        open.found.clone()
    });
    let rows: Vec<RecapHideRow> = found
        .iter()
        .map(|found| match found {
            Found::Artist { name } => hide_row(name, Some(&an_artist), &w.choice("hide")),
            Found::Song { title, artist, .. } => hide_row(title, artist.as_deref(), &w.choice("hide")),
        })
        .collect();
    page.set_found(ModelRc::new(VecModel::from(rows)));
}

fn change_hidden(window: &AppWindow, change: impl FnOnce(&mut Hidden)) {
    let mut hidden = Hidden::read(kept("hidden").as_deref());
    change(&mut hidden);
    write("hidden", &hidden.kept());
    show_hidden(window);
}

/// Opens the page in the cards' place, or puts it away and makes the cards again where anything
/// was chosen.
fn customize(window: &AppWindow) {
    let recap = window.global::<Recap>();
    if recap.get_editing() {
        put_away(window);
        if OPEN.with(|open| std::mem::take(&mut open.borrow_mut().changed)) {
            super::page::open_again(window);
        }
    } else {
        fill(window);
        recap.set_editing(true);
    }
}

/// Puts the page away, letting go of the library it looked through.
pub fn put_away(window: &AppWindow) {
    window.global::<Recap>().set_editing(false);
    window.global::<RecapChoices>().set_looking(SharedString::new());
    OPEN.with(|open| {
        let mut open = open.borrow_mut();
        open.tracks = None;
        open.found.clear();
    });
}

pub fn attach(window: &AppWindow) {
    said(window);
    // A picture of it: the page open over the recap opened for one.
    if std::env::var("JUKEBOX_RECAP_CHOICES").is_ok() && std::env::var("JUKEBOX_RECAP").is_ok() {
        let weak = window.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
            if let Some(window) = weak.upgrade() {
                customize(&window);
            }
        });
    }
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
            if window.global::<Recap>().get_editing() {
                fill(&window);
            }
        }
    });
    let recap = window.global::<Recap>();
    let weak = window.as_weak();
    recap.on_customize(move || {
        if let Some(window) = weak.upgrade() {
            customize(&window);
        }
    });
    let page = window.global::<RecapChoices>();
    page.on_pick(|tray, place| {
        let choice = tray_key(tray);
        if let Some(value) = choices::tray_value(choice, place.max(0) as usize) {
            write(choice, value);
        }
    });
    page.on_switch(|switch, on| write(switch_key(switch), if on { "true" } else { "false" }));
    page.on_card(|place, on| {
        if let Some(card) = MORE_CARDS.get(place.max(0) as usize) {
            write(card, if on { "true" } else { "false" });
        }
    });
    let weak = window.as_weak();
    page.on_heading(move |place| {
        let Some(window) = weak.upgrade() else { return };
        let Some(card) = HEADED.get(place.max(0) as usize).copied() else { return };
        let w = words();
        let written = choices::headings_of(kept("headings").as_deref());
        let again = window.as_weak();
        crate::menu::prompt_optional(
            &window,
            &w.choice("headings"),
            &w.choice("headingHint"),
            &heading_of(card, PeriodId::Year),
            written.get(card).map_or("", String::as_str),
            &w.save,
            move |text| {
                write("headings", &choices::with_heading(choices::headings_of(kept("headings").as_deref()), card, &text));
                if let Some(window) = again.upgrade() {
                    fill(&window);
                }
            },
        );
    });
    let weak = window.as_weak();
    page.on_look_for(move |_| {
        if let Some(window) = weak.upgrade() {
            show_hidden(&window);
        }
    });
    let weak = window.as_weak();
    page.on_hide(move |place| {
        let Some(window) = weak.upgrade() else { return };
        let Some(found) = OPEN.with(|open| open.borrow().found.get(place.max(0) as usize).cloned()) else { return };
        window.global::<RecapChoices>().set_looking(SharedString::new());
        change_hidden(&window, |hidden| match found {
            Found::Artist { name } => hidden.hide_artist(&name),
            Found::Song { id, title, artist } => hidden.hide_song(HiddenSong { id, title, artist }),
        });
    });
    let weak = window.as_weak();
    page.on_show(move |place| {
        let Some(window) = weak.upgrade() else { return };
        let place = place.max(0) as usize;
        change_hidden(&window, |hidden| {
            if place < hidden.artists.len() {
                let name = hidden.artists[place].clone();
                hidden.show_artist(&name);
            } else if let Some(song) = hidden.songs.get(place - hidden.artists.len()).cloned() {
                hidden.show_song(&song.id);
            }
        });
    });
    let weak = window.as_weak();
    page.on_reset(move || {
        let Some(window) = weak.upgrade() else { return };
        let w = words();
        let again = window.as_weak();
        crate::menu::ask(&window, &w.choice("resetAsk"), &w.choice("resetNote"), &w.choice("resetYes"), false, move || {
            for (key, value) in choices::reset() {
                settings::write(&key, &value);
            }
            OPEN.with(|open| open.borrow_mut().changed = true);
            if let Some(window) = again.upgrade() {
                fill(&window);
            }
        });
    });
}

/// The library the page looks through, given by a test rather than read from the cache.
#[cfg(test)]
pub fn look_through(tracks: Vec<Track>) {
    OPEN.with(|open| open.borrow_mut().tracks = Some(Rc::new(tracks)));
}

#[cfg(test)]
#[path = "choosing_tests.rs"]
mod tests;
