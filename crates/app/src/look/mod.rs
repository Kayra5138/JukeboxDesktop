//! Settings › Look as the phone has it (its Görünüş: Theme, Screen layout, Lists and rows, Motion
//! and vibration), and the window as they set it. The theme chosen, or the pair that follows the
//! system's light and dark (the XDG portal's color-scheme on Linux, the system's setting on
//! Windows and macOS: Slint's Palette, `SystemLook`), a different one each time the app opens
//! drawn from the ones ticked, the Custom theme made from its few colours, a theme held shown as
//! the whole app until let go, the shelves folded, a plain page for glass; the bars floating or a
//! frame round the pages, the bar along the top going out of the way as a list goes down, the
//! corners, the rail's tabs; the rows' three dots, the moment to have a song back, the scroll
//! bar; and the decoration held still. Each kept under the phone's key in the shared database,
//! read as the app opens and put into the window the moment it is set.
//!
//! The phone's own arithmetic is ported whole beside this and held to its answers
//! (data/look.json): `shuffle`, `pair`, `custom`, `hide`, `bars`, `tabs`.

pub mod words;

#[cfg(test)]
mod tests;

pub use jukebox_logic::look::*;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use i_slint_core::graphics::{GradientStop, LinearGradientBrush};
use slint::{Brush, Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::colour::{from_lch, to_lch, Lch};
use crate::theme::{parse, Made, Themes};
use crate::{
    AppWindow, Bars, ColourRow, Look, Motion, PreviewColours, RowLook, ScrollBarShown, ScrollBars, Settings,
    Swatch, SystemLook, ThemeKind, ThemeShelf, ThemeTile, menu, notice, settings,
};
use custom::{Role, Seeds, ROLES};
use jukebox_logic::look::worked;
use shuffle::{Pools, Side};

/// The steps of roundness, as Screen layout offers them (ROUNDNESS in measures.ts).
pub const ROUNDNESS: [&str; 7] = ["sharp", "slight", "normal", "round", "rounder", "roundest", "fullest"];

/// The middle step, where nothing is kept.
const MIDDLE_STEP: usize = 2;

/// The phone's keys (its db/index.ts SETTINGS; data/look.json holds these to it). The theme and
/// the corners are `settings::THEME`, `ROUNDNESS`, `COVER_ROUNDNESS`.
pub mod keys {
    pub const THEME_LIGHT: &str = "ui:theme:light";
    pub const THEME_DARK: &str = "ui:theme:dark";
    pub const SHUFFLE: &str = "ui:theme:shuffle";
    pub const POOL: &str = "ui:theme:shufflePool";
    pub const POOL_LIGHT: &str = "ui:theme:shufflePool:light";
    pub const POOL_DARK: &str = "ui:theme:shufflePool:dark";
    pub const SHELVES_SHOWN: &str = "ui:theme:shelvesShown";
    pub const STILL_GLASS_TOLD: &str = "ui:theme:stillGlassTold";
    pub const CUSTOM: &str = "ui:theme:custom";
    pub const PLAIN_GLASS: &str = "ui:plainGlass";
    pub const STILL: &str = "ui:reduceMotion";
    pub const DOTS: &str = "ui:moreButton";
    pub const UNDO: &str = "ui:undoOffers";
    pub const SCROLL_BAR: &str = "ui:scrollBar";
    pub const AUTO_HIDE: &str = "ui:topAutoHide";
}

/// The bar beside a long list (ScrollBarMode), in the order Lists and rows offers them.
const SCROLL_BARS: [&str; 3] = ["always", "moving", "never"];

/// The Custom theme, worked out here from its colours rather than drawn as it was exported.
const CUSTOM: &str = "custom";

/// How long after the last step of a scroll the list is taken to rest (topHide.ts REST_MS), and a
/// frame at the quickest, so that steps handed over together are not taken for a flick (FRAME_MS).
const REST: Duration = Duration::from_millis(140);
const FRAME_MS: f64 = 1000.0 / 120.0;

/// As strong as the Custom theme's strength slider goes (ColourEditor STRONGEST).
const STRONGEST: f64 = 0.3;

/// A switch kept as `'true'`/`'false'`, [default] where nothing is (switchSetting).
fn switch(key: &str, default: bool) -> bool {
    match settings::read(key).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    }
}

fn keep(key: &str, on: bool) {
    settings::write(key, if on { "true" } else { "false" });
}

struct State {
    themes: Rc<Themes>,
    /// What is chosen: a theme or `system`, and the pair that follows the system.
    choice: String,
    pair: (String, String),
    system_dark: bool,
    shuffle_on: bool,
    pools: Pools,
    /// The Custom theme's colours as kept, and as they are while one is being dragged.
    seeds: Seeds,
    draft: Seeds,
    made: Made,
    /// The stops of the cover playing, where it has a colour (Cover flat), and the ramps of the
    /// system's accent (System colours), once read: look::worked.
    cover: Option<Vec<String>>,
    ramps: Option<worked::Ramps>,
    plain: bool,
    shelves_shown: bool,
    /// The side a pressed theme is for while following.
    side: Side,
    ticking: bool,
    /// A theme held, shown and not chosen; one asked for by JUKEBOX_THEME, not kept.
    previewing: Option<String>,
    forced: Option<String>,
    roundness: usize,
    covers: usize,
    /// The Custom theme's colour open, and what its sliders last made with their values (a
    /// colour forgets its hue as it goes grey; the sliders do not).
    open: Option<Role>,
    held: Option<(String, Lch)>,
    /// The bar along the top as a list scrolls (topHide.ts), if it is to go at all: held here,
    /// asked at every step of every list.
    auto_hide: bool,
    hiding: hide::Hiding,
    last_y: f64,
    last_at: Instant,
    out_now: f64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static SETTLING: slint::Timer = slint::Timer::default();
    static ASKING_ACCENT: slint::Timer = slint::Timer::default();
}

/// How often the system's accent is asked again while System colours are in use: it is changed
/// somewhere else and nothing says so (the phone asks each time the app comes to the front).
const ACCENT_AGAIN: Duration = Duration::from_secs(15);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

impl State {
    fn ids(&self) -> Vec<String> {
        self.themes.all.iter().map(|theme| theme.id.clone()).collect()
    }

    /// The palette [id] is worked out to now, for a theme worked out here (theme::WORKED_HERE):
    /// the Custom theme's colours, Cover flat's from the cover playing, System colours' from the
    /// system's accent on its light or dark side. None for a written-down theme, and for one of
    /// these with nothing around to work it from, which is then the default it is written as;
    /// System colours with no accent the default of the system's side.
    fn made_for(&self, id: &str) -> Option<Made> {
        let colours_of = |id: &str| self.themes.get(id).map(|theme| theme.palette());
        match id {
            CUSTOM => Some(Made { dark: self.made.dark, colours: self.made.colours.clone(), worked: None }),
            "cover" | "coverLight" => {
                let dark = id == "cover";
                worked::cover_theme(&colours_of(id)?, dark, self.cover.as_deref()).map(Made::worked)
            }
            "material" => {
                let plain = colours_of(self.drawn_as(id).as_str())?;
                worked::system_theme(self.ramps.as_ref(), self.system_dark, &plain).map(Made::worked)
            }
            _ => None,
        }
    }

    /// The written-down theme [id] is drawn on: itself, but for System colours the default of
    /// the system's side (material.ts' `plain`), which it is wholly while there is no accent.
    fn drawn_as(&self, id: &str) -> String {
        match id {
            "material" if self.ramps.is_none() => if self.system_dark { "dark" } else { "light" }.to_string(),
            _ => id.to_string(),
        }
    }

    /// Whether the desktop draws [id]: every theme, the written-down ones as they are written,
    /// those worked out from what is around them as they are worked out here.
    fn drawable(&self, id: &str) -> bool {
        self.themes.get(id).is_some_and(|theme| theme.drawable())
    }

    fn following(&self) -> bool {
        self.choice == pair::SYSTEM
    }

    /// The theme the choice comes to now, whatever is held.
    fn chosen_now(&self) -> String {
        let id = pair::resolved(&self.choice, self.system_dark, &self.pair);
        if self.drawable(id) {
            return id.to_string();
        }
        // A side, or a choice, the desktop cannot draw (a theme of the cover): the plain one.
        if self.following() {
            return (if self.system_dark { pair::SYSTEM_DARK } else { pair::SYSTEM_LIGHT }).to_string();
        }
        pair::DEFAULT_CHOICE.to_string()
    }

    /// The theme shown: one held, or asked for, or the one chosen.
    fn shown(&self) -> String {
        if let Some(id) = self.previewing.as_ref().or(self.forced.as_ref()).filter(|id| self.drawable(id)) {
            return id.clone();
        }
        self.chosen_now()
    }

    /// The themes in use: the one chosen, or the two the light and dark go between.
    fn in_use(&self) -> Vec<String> {
        if !self.following() {
            return vec![self.choice.clone()];
        }
        let mut both = vec![self.pair.0.clone()];
        if self.pair.1 != self.pair.0 {
            both.push(self.pair.1.clone());
        }
        both
    }

    /// The list a tick goes on: the side's, following; the one list otherwise.
    fn listed(&self) -> Side {
        if self.following() { self.side } else { Side::Any }
    }

    /// A list as the draw takes it: only what the desktop draws.
    fn drawn_from(&self, pool: &[String]) -> Vec<String> {
        pool.iter().filter(|id| self.drawable(id)).cloned().collect()
    }

    fn set_pair(&mut self, pair: (String, String)) {
        settings::write(keys::THEME_LIGHT, &pair.0);
        settings::write(keys::THEME_DARK, &pair.1);
        self.pair = pair;
    }

    fn choose(&mut self, id: &str) {
        self.choice = id.to_string();
        settings::write(settings::THEME, id);
    }

    /// [themes] put into the list [side] or taken out of it, kept.
    fn tick(&mut self, side: Side, themes: &[String], on: bool) {
        let ids = self.ids();
        let all: Vec<&str> = ids.iter().map(String::as_str).collect();
        let pool = themes.iter().fold(self.pools.of(side).clone(), |pool, id| shuffle::with_theme(&pool, id, on, &all));
        let key = match side {
            Side::Any => keys::POOL,
            Side::Light => keys::POOL_LIGHT,
            Side::Dark => keys::POOL_DARK,
        };
        settings::write(key, &shuffle::pool_to_setting(&pool, &all));
        *self.pools.of_mut(side) = pool;
    }

    /// The draw made as the app opens (loadTheme), or asked for now (drawThemeNow): for each side
    /// of the pair while following, for the theme itself otherwise; written down as the choice.
    fn draw(&mut self, mut random: impl FnMut() -> f64) {
        if self.following() {
            let pools = Pools { any: Vec::new(), light: self.drawn_from(&self.pools.light), dark: self.drawn_from(&self.pools.dark) };
            let pair = shuffle::drawn_pair(&pools, &self.pair, &mut random);
            self.set_pair(pair);
            return;
        }
        let pool = self.drawn_from(&self.pools.any);
        if let Some(turn) = shuffle::drawn(&pool, &self.choice, &mut random)
            && turn != self.choice
        {
            self.choose(&turn);
        }
    }

    /// The Custom theme's colours, kept and worked out.
    fn seeds_changed(&mut self, seeds: Seeds) {
        let (dark, colours) = custom::custom_colours(&seeds);
        self.made = Made { dark, colours, worked: None };
        settings::write(keys::CUSTOM, &custom::seeds_to_setting(&seeds));
        self.seeds = seeds.clone();
        self.draft = seeds;
    }
}

/// Reads the look as it is kept, makes the draw where one is asked for, puts it all into
/// [window] and answers its pages.
pub fn connect(window: &AppWindow, themes: Rc<Themes>) {
    let ids: Vec<String> = themes.all.iter().map(|theme| theme.id.clone()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let pool = |key: &str| shuffle::pool_from(settings::read(key).as_deref(), &ids);
    let seeds = custom::seeds_from(settings::read(keys::CUSTOM).as_deref());
    let (dark, colours) = custom::custom_colours(&seeds);
    // The covers' own step; never set, the corners' (the phone's coverRoundness). JUKEBOX_ROUNDNESS
    // starts in another step, for pictures of it, without keeping it.
    let step_of = |name: Option<String>| name.and_then(|name| ROUNDNESS.iter().position(|&r| r == name));
    let roundness =
        step_of(std::env::var("JUKEBOX_ROUNDNESS").ok()).or(step_of(settings::read(settings::ROUNDNESS))).unwrap_or(MIDDLE_STEP);
    let covers = step_of(settings::read(settings::COVER_ROUNDNESS)).unwrap_or(roundness);
    let system_dark = window.global::<SystemLook>().get_dark();
    let mut state = State {
        choice: pair::choice_from(settings::read(settings::THEME).as_deref(), &ids),
        pair: pair::pair_from(settings::read(keys::THEME_LIGHT).as_deref(), settings::read(keys::THEME_DARK).as_deref(), &ids),
        system_dark,
        shuffle_on: switch(keys::SHUFFLE, false),
        pools: Pools { any: pool(keys::POOL), light: pool(keys::POOL_LIGHT), dark: pool(keys::POOL_DARK) },
        draft: seeds.clone(),
        seeds,
        made: Made { dark, colours, worked: None },
        cover: asked_cover(),
        ramps: None,
        plain: switch(keys::PLAIN_GLASS, false),
        shelves_shown: switch(keys::SHELVES_SHOWN, true),
        // The side a press chooses for: first the one the system is on.
        side: if system_dark { Side::Dark } else { Side::Light },
        ticking: false,
        previewing: None,
        // JUKEBOX_THEME=<id> starts in another theme, for pictures of it, without keeping it.
        forced: std::env::var("JUKEBOX_THEME").ok(),
        roundness,
        covers,
        open: None,
        held: None,
        auto_hide: switch(keys::AUTO_HIDE, false),
        hiding: hide::Hiding::default(),
        last_y: 0.,
        last_at: Instant::now(),
        out_now: 0.,
        themes,
    };
    // A different theme each time the app opens: drawn once, here, and kept as the choice, so
    // that for the rest of this run it is a chosen theme like any other.
    if state.shuffle_on && state.forced.is_none() {
        state.draw(fastrand::f64);
    }
    // JUKEBOX_CUSTOM_OPEN=<0–2> opens one of the Custom theme's colours, for pictures of it.
    state.open = std::env::var("JUKEBOX_CUSTOM_OPEN").ok().and_then(|at| at.parse::<usize>().ok()).and_then(|at| ROLES.get(at).copied());
    STATE.with(|kept| *kept.borrow_mut() = Some(state));

    // The rest of the look, each where it is drawn.
    window.global::<Motion>().set_still(still());
    // Nothing floats in the window of three columns (one whole window): the page's
    // bar is the top of the middle column. The phone's switches are kept as they are chosen,
    // being the phone's too.
    window.global::<Bars>().set_floats(false);
    window.global::<ScrollBars>().set_shown(scroll_bar_now());
    window.set_roundness(roundness as i32);
    window.global::<Settings>().set_cover_roundness(covers as i32);
    redraw(window);
    answer(window);
    ask_accent(window);
    let weak = window.as_weak();
    ASKING_ACCENT.with(|timer| {
        timer.start(slint::TimerMode::Repeated, ACCENT_AGAIN, move || {
            let Some(window) = weak.upgrade() else { return };
            if with(|state| state.in_use().iter().any(|id| id == "material")) == Some(true) {
                ask_accent(&window);
            }
        })
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            redraw(&window);
        }
    });
}

/// The theme, its pair, its draws, the Custom colours, plain glass and the corners as they are
/// kept now, the paired phone's having arrived (sync): read again as `connect` reads them, and
/// drawn, without a draw of its own.
pub fn kept_changed(window: &AppWindow) {
    let changed = with(|state| {
        let ids = state.ids();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let pool = |key: &str| shuffle::pool_from(settings::read(key).as_deref(), &ids);
        state.choice = pair::choice_from(settings::read(settings::THEME).as_deref(), &ids);
        state.pair = pair::pair_from(settings::read(keys::THEME_LIGHT).as_deref(), settings::read(keys::THEME_DARK).as_deref(), &ids);
        state.shuffle_on = switch(keys::SHUFFLE, false);
        state.pools = Pools { any: pool(keys::POOL), light: pool(keys::POOL_LIGHT), dark: pool(keys::POOL_DARK) };
        let seeds = custom::seeds_from(settings::read(keys::CUSTOM).as_deref());
        let (dark, colours) = custom::custom_colours(&seeds);
        state.made = Made { dark, colours, worked: None };
        state.draft = seeds.clone();
        state.seeds = seeds;
        state.plain = switch(keys::PLAIN_GLASS, false);
        let step_of = |name: Option<String>| name.and_then(|name| ROUNDNESS.iter().position(|&r| r == name));
        state.roundness = step_of(settings::read(settings::ROUNDNESS)).unwrap_or(MIDDLE_STEP);
        state.covers = step_of(settings::read(settings::COVER_ROUNDNESS)).unwrap_or(state.roundness);
        (state.roundness, state.covers)
    });
    let Some((roundness, covers)) = changed else { return };
    window.set_roundness(roundness as i32);
    window.global::<Settings>().set_cover_roundness(covers as i32);
    redraw(window);
}

/// The cover of the song playing read as the [stops] of its colour, none for a song without a
/// cover or with a grey one (Surroundings.tsx: `colouredStops`): Cover flat turned to it. Only
/// the theme's colours are put in again, and the two tiles, never the pages (the phone's lesson:
/// a palette changed with every song had everything made again).
pub fn cover_is(window: &AppWindow, stops: Option<Vec<String>>) {
    if asked_cover().is_some() {
        return;
    }
    let shown = with(|state| {
        if state.cover == stops {
            return None;
        }
        state.cover = stops;
        Some(state.shown())
    })
    .flatten();
    let Some(shown) = shown else { return };
    if shown == "cover" || shown == "coverLight" {
        with(|state| paint(window, state));
    }
    retile(window, &["cover", "coverLight"]);
}

/// JUKEBOX_COVER=<three colours, comma-separated> stands in for the cover playing, for pictures
/// of Cover flat; its colour held whatever plays.
fn asked_cover() -> Option<Vec<String>> {
    let stops: Vec<String> = std::env::var("JUKEBOX_COVER").ok()?.split(',').map(|stop| stop.trim().to_string()).collect();
    (stops.len() == 3).then_some(stops)
}

/// Asks the system for its accent, off the window's thread (the portal may be slow to answer),
/// and puts System colours made of it in where it changed.
fn ask_accent(window: &AppWindow) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        // JUKEBOX_ACCENT=<#rrggbb> stands in for the system's, for pictures of it.
        let accent = std::env::var("JUKEBOX_ACCENT").ok().or_else(jukebox_logic::look::accent::system_accent);
        let ramps = accent.and_then(|accent| worked::ramps_of(&accent));
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                ramps_are(&window, ramps);
            }
        });
    });
}

/// The system's accent read as [ramps] (none: it has none): System colours made of them where
/// they changed, the theme put in again if it is the one shown, and its tile.
fn ramps_are(window: &AppWindow, ramps: Option<worked::Ramps>) {
    let shown = with(|state| {
        if state.ramps == ramps {
            return None;
        }
        state.ramps = ramps;
        Some(state.shown())
    })
    .flatten();
    let Some(shown) = shown else { return };
    if shown == "material" {
        with(|state| paint(window, state));
    }
    retile(window, &["material"]);
}

/// The tiles of [ids] on the shelves drawn again as the themes are now, each keeping what is
/// said of it (chosen, ticked): in place, the shelves not made again.
fn retile(window: &AppWindow, ids: &[&str]) {
    let look = window.global::<Look>();
    let again = |model: &ModelRc<ThemeTile>| {
        for at in 0..model.row_count() {
            let Some(was) = model.row_data(at) else { continue };
            if !ids.contains(&was.id.as_str()) {
                continue;
            }
            let made = with(|state| {
                let plain = state.drawn_as(&was.id);
                let tile = state.themes.get(&was.id)?.tile(state.made_for(&was.id).as_ref());
                Some(match state.themes.get(&plain).filter(|_| plain != was.id.as_str()) {
                    Some(plain) => ThemeTile { id: tile.id, name: tile.name, ..plain.tile(None) },
                    None => tile,
                })
            })
            .flatten();
            if let Some(tile) = made {
                model.set_row_data(at, ThemeTile { on: was.on, sun: was.sun, moon: was.moon, ticking: was.ticking, ticked: was.ticked, editable: was.editable, ..tile });
            }
        }
    };
    let kinds = look.get_kinds();
    for kind in kinds.iter() {
        for shelf in kind.shelves.iter() {
            again(&shelf.tiles);
        }
    }
    again(&look.get_folded());
}

/// Whether the decoration holds still, for what moves outside Slint (the mini player's spring).
pub fn still() -> bool {
    switch(keys::STILL, false)
}

fn scroll_bar_now() -> ScrollBarShown {
    match settings::read(keys::SCROLL_BAR).as_deref() {
        Some("moving") => ScrollBarShown::Moving,
        Some("never") => ScrollBarShown::Never,
        _ => ScrollBarShown::Always,
    }
}

/// Puts the theme shown into the window, and fills the pages again.
fn redraw(window: &AppWindow) {
    with(|state| {
        paint(window, state);
        fill(window, state);
    });
}

/// Puts the theme shown into the window, and nothing else: a theme held is shown without the
/// shelves made again under the pointer holding it, which would let the press go with them
/// (the phone's previewing: Pages does not make the page again).
fn paint(window: &AppWindow, state: &State) {
    let id = state.shown();
    let made = state.made_for(&id);
    let made = made.as_ref();
    let (roundness, covers) = (ROUNDNESS[state.roundness], ROUNDNESS[state.covers]);
    let named = if state.themes.apply_as(window, &state.drawn_as(&id), roundness, covers, made, state.plain) {
        id
    } else {
        state.themes.apply_as(window, pair::DEFAULT_CHOICE, roundness, covers, None, state.plain);
        pair::DEFAULT_CHOICE.to_string()
    };
    let name = state.themes.get(&named).map_or(String::new(), |theme| theme.name());
    window.global::<Settings>().set_theme_name(name.into());
}

fn colour_of(hex: &str) -> Color {
    parse(hex)
}

/// What the pages show, as the look stands.
fn fill(window: &AppWindow, state: &mut State) {
    let look = window.global::<Look>();
    let w = words::words();
    look.set_words(words::shown());

    // Theme: the shelves, each theme's tile and what is said of it.
    let following = state.following();
    let ticks = state.shuffle_on && state.ticking;
    let pool = state.pools.of(state.listed()).clone();
    let tile_of = |state: &State, id: &str| -> Option<ThemeTile> {
        let theme = state.themes.get(id)?;
        // Drawn as it is now; System colours with no accent as the default it then is.
        let mut tile = theme.tile(state.made_for(id).as_ref());
        if let Some(plain) = state.themes.get(&state.drawn_as(id)).filter(|_| state.drawn_as(id) != id) {
            tile = ThemeTile { id: tile.id, name: tile.name, ..plain.tile(None) };
        }
        let side = if state.side == Side::Dark { &state.pair.1 } else { &state.pair.0 };
        tile.on = if following { id == side } else { id == state.choice };
        tile.sun = following && id == state.pair.0;
        tile.moon = following && id == state.pair.1;
        tile.ticking = ticks;
        tile.ticked = ticks && pool.iter().any(|one| one == id);
        tile.editable = id == CUSTOM;
        Some(tile)
    };
    let on_shelf = |state: &State, group: &str| -> Vec<String> {
        state.themes.all.iter().filter(|theme| theme.group == group && state.drawable(&theme.id)).map(|theme| theme.id.clone()).collect()
    };
    // Under each kind its shelves, a shelf with nothing on it left out and a kind with no shelf
    // (ThemeShelves' kinds).
    let kinds: Vec<ThemeKind> = crate::theme::KINDS
        .iter()
        .filter_map(|kind| {
            let shelves: Vec<ThemeShelf> = kind
                .shelves
                .iter()
                .filter_map(|group| {
                    let at = state.themes.groups.iter().position(|one| one.id == *group)?;
                    let ids = on_shelf(state, group);
                    if ids.is_empty() {
                        return None;
                    }
                    let tiles: Vec<ThemeTile> = ids.iter().filter_map(|id| tile_of(state, id)).collect();
                    Some(ThemeShelf {
                        at: at as i32,
                        whole: ids.iter().all(|id| pool.contains(id)),
                        chosen: tiles.iter().position(|tile| tile.on).map_or(-1, |at| at as i32),
                        tiles: ModelRc::new(VecModel::from(tiles)),
                    })
                })
                .collect();
            (!shelves.is_empty()).then(|| ThemeKind {
                name: kind.name().into(),
                costs: kind.costs,
                shelves: ModelRc::new(VecModel::from(shelves)),
            })
        })
        .collect();
    look.set_kinds(ModelRc::new(VecModel::from(kinds)));
    let folded: Vec<ThemeTile> = state.in_use().iter().filter(|id| state.drawable(id)).filter_map(|id| tile_of(state, id)).collect();
    look.set_folded(ModelRc::new(VecModel::from(folded)));
    look.set_shelves_shown(state.shelves_shown);
    look.set_following(following);
    look.set_side(if state.side == Side::Dark { 1 } else { 0 });
    let dark_of = |id: &str| state.themes.get(id).is_some_and(|theme| theme.base == "dark");
    look.set_crossed(pair::crossed(&state.pair, dark_of));
    look.set_shuffle(state.shuffle_on);
    look.set_ticking(ticks);
    let (light, dark) = (state.pools.light.len() as i64, state.pools.dark.len() as i64);
    look.set_split(if following { w.theme.shuffle.split.say2(light, dark).into() } else { SharedString::new() });
    let count = if following { state.pools.light.len() + state.pools.dark.len() } else { state.pools.any.len() };
    look.set_empty(count == 0);
    look.set_plain_glass(state.plain);
    look.set_plain_possible(state.in_use().iter().any(|id| state.themes.get(id).is_some_and(|theme| theme.has_picture())));

    fill_custom(window, state);

    // Screen layout, Lists and rows, Motion.
    look.set_auto_hide(state.auto_hide);
    look.set_dots(switch(keys::DOTS, true));
    look.set_undo(switch(keys::UNDO, true));
    look.set_scroll_bar(match scroll_bar_now() {
        ScrollBarShown::Always => 0,
        ScrollBarShown::Moving => 1,
        ScrollBarShown::Never => 2,
    });
    look.set_still(window.global::<Motion>().get_still());
}

/// A strip of colours along a slider, in enough pieces that it bends where the colours do.
fn strip(pieces: usize, at: impl Fn(f64) -> Lch) -> Brush {
    let stops: Vec<GradientStop> = (0..=pieces)
        .map(|index| {
            let part = index as f64 / pieces as f64;
            GradientStop { color: colour_of(&from_lch(at(part))), position: part as f32 }
        })
        .collect();
    Brush::LinearGradient(LinearGradientBrush::new(90., stops))
}

/// The Custom theme's page: its colours as they come out of the draft, the one open with its
/// suggestions, sliders and code, the picture of the app in them.
fn fill_custom(window: &AppWindow, state: &mut State) {
    let look = window.global::<Look>();
    let w = words::words();
    let c = &w.custom;
    let (_, made) = custom::custom_colours(&state.draft);
    let at = |token: &str| made.get(token).cloned().unwrap_or_default();
    let rows: Vec<ColourRow> = ROLES
        .iter()
        .map(|role| {
            let title = match role {
                Role::Background => &c.background,
                Role::Accent => &c.accent,
                Role::Surface => &c.surface,
            };
            let picked = role.of(&state.draft);
            let shown = at(role.token());
            let nudged = match &picked {
                Some(picked) if *picked != shown => crate::words::put(&c.nudged, &[("colour", &shown)]),
                _ => String::new(),
            };
            ColourRow {
                title: title.as_str().into(),
                code: picked.unwrap_or_else(|| c.automatic.clone()).into(),
                shown: colour_of(&shown),
                nudged: nudged.into(),
            }
        })
        .collect();
    look.set_colours(ModelRc::new(VecModel::from(rows)));
    look.set_open_colour(state.open.and_then(|open| ROLES.iter().position(|r| *r == open)).map_or(-1, |at| at as i32));
    look.set_automatic(state.draft.surface.is_none());
    let p = |token: &str| colour_of(&at(token));
    look.set_made(PreviewColours {
        bg: p("bg"),
        bar: p("bar"),
        surface: p("surface"),
        surface_raised: p("surfaceRaised"),
        border: p("border"),
        border_strong: p("borderStrong"),
        text: p("text"),
        text_secondary: p("textSecondary"),
        text_muted: p("textMuted"),
        text_faint: p("textFaint"),
        text_disabled: p("textDisabled"),
        primary: p("primary"),
        on_primary: p("onPrimary"),
        accent: p("accent"),
        accent_muted: p("accentMuted"),
        selected: p("selected"),
        on_selected: p("onSelected"),
    });
    look.set_custom_in_use(state.choice == CUSTOM);

    let Some(role) = state.open else { return };
    let Some(picked) = role.of(&state.draft) else { return };
    // The sliders' values are read from the colour afresh only where it is another than the one
    // they made (a suggestion, a code, a reset).
    let lch = match &state.held {
        Some((colour, lch)) if *colour == picked => *lch,
        _ => {
            let lch = to_lch(&picked);
            state.held = Some((picked.clone(), lch));
            lch
        }
    };
    let swatches: Vec<Swatch> =
        role.presets().iter().map(|preset| Swatch { colour: colour_of(preset), code: (*preset).into(), on: *preset == picked }).collect();
    look.set_swatches(ModelRc::new(VecModel::from(swatches)));
    look.set_hue(lch.h as f32);
    look.set_strength(lch.c.min(STRONGEST) as f32);
    look.set_lightness(lch.l as f32);
    // The hues in order at a lightness and strength every one of them can be shown at (RAINBOW).
    look.set_hue_track(strip(12, |part| Lch { l: 0.74, c: 0.14, h: part * 360.0 }));
    look.set_strength_track(strip(4, |part| Lch { l: lch.l, c: part * STRONGEST, h: lch.h }));
    look.set_lightness_track(strip(8, |part| Lch { l: part, c: lch.c, h: lch.h }));
    look.set_picked(colour_of(&picked));
    // The code as typed is left alone while it still means the colour.
    if custom::seed_colour(&look.get_code()).as_deref() != Some(picked.as_str()) {
        look.set_code(picked.as_str().into());
    }
}

/// The Custom theme's colours set to [next]: kept and drawn where they changed.
fn keep_seeds(window: &AppWindow, next: Seeds) {
    let changed = with(|state| {
        state.draft = next.clone();
        if next == state.seeds {
            return false;
        }
        state.seeds_changed(next);
        true
    });
    if changed == Some(true) {
        redraw(window);
    } else {
        with(|state| fill(window, state));
    }
}

/// How far the bar along the top is out of the way, set point for point (place) or gone there
/// by itself (moveTo).
fn place_bar(window: &AppWindow, out: f64, glides: bool) {
    let bars = window.global::<Bars>();
    bars.set_gliding(glides);
    bars.set_top_out(out as f32);
    with(|state| state.out_now = out);
}

/// The bar all there again, at once: a tab, a page or a view opened (bringBarBack).
fn bring_bar_back(window: &AppWindow) {
    SETTLING.with(|timer| timer.stop());
    with(|state| {
        state.hiding = hide::Hiding::default();
        state.last_y = 0.;
    });
    place_bar(window, 0., false);
}

/// A step of a page's list (makeTopHider's `at`): the bar out of the way with it, back at a
/// quick pull, and settled a moment after the last step.
fn scrolled(window: &AppWindow, y: f64, content: f64, frame: f64) {
    if with(|state| state.auto_hide) != Some(true) || content <= 0. || frame <= 0. {
        return;
    }
    let room = window.global::<Bars>().get_room() as f64;
    let Some((out, back, now)) = with(|state| {
        let at = Instant::now();
        let ms = at.duration_since(state.last_at).as_secs_f64() * 1000.0;
        let speed = (y - state.last_y).abs() / ms.max(FRAME_MS);
        state.last_y = y;
        state.last_at = at;
        let (out, back) = hide::out_after(&mut state.hiding, y, speed, content, frame, room);
        (out, back, state.out_now)
    }) else {
        return;
    };
    if back {
        place_bar(window, 0., true);
    } else if (out - now).abs() >= 0.5 {
        place_bar(window, out, false);
    }
    let weak = window.as_weak();
    SETTLING.with(|timer| {
        timer.start(slint::TimerMode::SingleShot, REST, move || {
            let Some(window) = weak.upgrade() else { return };
            let Some((to, now)) = with(|state| (hide::settle(&mut state.hiding, room), state.out_now)) else { return };
            if (to - now).abs() >= 0.5 {
                place_bar(&window, to, true);
            }
        });
    });
}

/// Answers the pages: every press, kept under the phone's key and put into the window at once.
fn answer(window: &AppWindow) {
    let look = window.global::<Look>();
    macro_rules! on {
        ($set:ident, |$window:ident $(, $arg:ident)*| $body:block) => {{
            let weak = window.as_weak();
            look.$set(move |$($arg),*| {
                let Some($window) = weak.upgrade() else { return };
                $body
            });
        }};
    }

    on!(on_system_changed, |window, dark| {
        with(|state| state.system_dark = dark);
        redraw(&window);
    });
    on!(on_pick, |window, id| {
        let told = with(|state| {
            if state.shuffle_on && state.ticking {
                let side = state.listed();
                let on = !state.pools.of(side).iter().any(|one| *one == id.as_str());
                state.tick(side, &[id.to_string()], on);
                return false;
            }
            if state.following() {
                let pair = match state.side {
                    Side::Dark => (state.pair.0.clone(), id.to_string()),
                    _ => (id.to_string(), state.pair.1.clone()),
                };
                state.set_pair(pair);
            } else {
                state.choose(&id);
            }
            // A theme of glass chosen with the decoration held still is told, the first time,
            // that it will be without its blur.
            let glass = state.themes.get(&id).is_some_and(|theme| theme.group.starts_with("glass"));
            glass && still() && !switch(keys::STILL_GLASS_TOLD, false)
        });
        redraw(&window);
        if told == Some(true) {
            let w = words::words();
            menu::tell_card(&window, &w.still.title, &w.theme.still_glass, || keep(keys::STILL_GLASS_TOLD, true));
        }
    });
    on!(on_preview, |window, id| {
        with(|state| {
            state.previewing = (!id.is_empty()).then(|| id.to_string());
            paint(&window, state);
        });
    });
    on!(on_fold, |window, shown| {
        keep(keys::SHELVES_SHOWN, shown);
        with(|state| state.shelves_shown = shown);
        redraw(&window);
    });
    on!(on_set_plain_glass, |window, on| {
        keep(keys::PLAIN_GLASS, on);
        with(|state| state.plain = on);
        redraw(&window);
    });
    on!(on_set_side, |window, at| {
        with(|state| state.side = if at == 1 { Side::Dark } else { Side::Light });
        redraw(&window);
    });
    on!(on_follow, |window, on| {
        with(|state| {
            if on {
                state.choose(pair::SYSTEM);
            } else {
                // The theme the system has it on just now, so that nothing on the screen changes.
                let now = state.chosen_now();
                state.choose(&now);
            }
        });
        redraw(&window);
    });
    on!(on_set_shuffle, |window, on| {
        keep(keys::SHUFFLE, on);
        with(|state| {
            state.shuffle_on = on;
            if !on {
                state.ticking = false;
            }
        });
        redraw(&window);
    });
    on!(on_set_ticking, |window, on| {
        with(|state| {
            // The shelves shown for ticking, if they were folded.
            if on && !state.shelves_shown {
                state.shelves_shown = true;
                keep(keys::SHELVES_SHOWN, true);
            }
            state.ticking = on;
        });
        redraw(&window);
    });
    on!(on_tick_shelf, |window, at| {
        with(|state| {
            let Some(group) = state.themes.groups.get(at.max(0) as usize).map(|group| group.id.clone()) else { return };
            let side = state.listed();
            let on_shelf: Vec<String> = state
                .themes
                .all
                .iter()
                .filter(|theme| theme.group == group && state.drawable(&theme.id))
                .map(|theme| theme.id.clone())
                .collect();
            let whole = on_shelf.iter().all(|id| state.pools.of(side).contains(id));
            state.tick(side, &on_shelf, !whole);
        });
        redraw(&window);
    });
    on!(on_draw_now, |window| {
        with(|state| state.draw(fastrand::f64));
        redraw(&window);
    });

    // The Custom theme.
    on!(on_open, |window, at| {
        with(|state| {
            state.open = if at >= 0 { ROLES.get(at as usize).copied() } else { None };
            state.held = None;
            fill(&window, state);
        });
    });
    on!(on_swatch, |window, code| {
        let Some(next) = with(|state| state.open.map(|role| role.with(&state.draft, Some(code.to_string())))).flatten() else { return };
        keep_seeds(&window, next);
    });
    on!(on_slide, |window, which, value, settled| {
        let Some(next) = with(|state| {
            let role = state.open?;
            let picked = role.of(&state.draft)?;
            let mut lch = state.held.as_ref().filter(|(colour, _)| *colour == picked).map_or_else(|| to_lch(&picked), |(_, lch)| *lch);
            match which {
                0 => lch.h = value as f64,
                1 => lch.c = value as f64,
                _ => lch.l = value as f64,
            }
            let colour = from_lch(lch);
            state.held = Some((colour.clone(), lch));
            Some(role.with(&state.draft, Some(colour)))
        })
        .flatten() else {
            return;
        };
        if settled {
            keep_seeds(&window, next);
        } else {
            // While it is dragged, the page alone: the whole app drawn again at every step would
            // have the slider stutter (theme.tsx's draft).
            with(|state| {
                state.draft = next;
                fill_custom(&window, state);
            });
        }
    });
    look.on_slider_said(|which, value, _language| {
        let w = words::words();
        let round = |v: f64| crate::text::js_round(v);
        let said = match which {
            0 => crate::words::put(&w.custom.degrees, &[("value", &format!("{}", round(value as f64)))]),
            1 => crate::words::format::percent(round(value as f64 / STRONGEST * 100.0)),
            _ => crate::words::format::percent(round(value as f64 * 100.0)),
        };
        said.into()
    });
    on!(on_typed, |window, text, done| {
        // Six digits are a colour and are taken at once; three wait until the typing is done,
        // being the first half of six as well (ColourEditor `type`).
        let digits = text.trim().trim_start_matches('#').len();
        if !done && digits != 6 {
            return;
        }
        let colour = custom::seed_colour(&text);
        let Some(next) = with(|state| state.open.zip(colour).map(|(role, colour)| role.with(&state.draft, Some(colour)))).flatten() else {
            // Done with what is no colour: the code of the colour it is, back in the box.
            if done {
                let picked = with(|state| state.open.and_then(|role| role.of(&state.draft))).flatten();
                window.global::<Look>().set_code(picked.unwrap_or_default().into());
            }
            return;
        };
        keep_seeds(&window, next);
    });
    on!(on_set_automatic, |window, on| {
        let Some(next) = with(|state| {
            // Turned off, it starts from the card it had, so that nothing moves until moved.
            let (_, made) = custom::custom_colours(&state.draft);
            Role::Surface.with(&state.draft, if on { None } else { made.get("surface").cloned() })
        }) else {
            return;
        };
        keep_seeds(&window, next);
    });
    on!(on_use_custom, |window| {
        with(|state| state.choose(CUSTOM));
        redraw(&window);
    });
    on!(on_reset_custom, |window| {
        let Some(was) = with(|state| state.draft.clone()) else { return };
        keep_seeds(&window, custom::default_seeds());
        // Offered back for a moment: three colours picked by hand are gone in one press.
        if was != custom::default_seeds() {
            let undone = words::words().custom.undone.clone();
            let back = window.as_weak();
            notice::offer_undo(&window, &undone, move || {
                if let Some(window) = back.upgrade() {
                    keep_seeds(&window, was);
                }
            });
        }
    });

    // Screen layout.
    on!(on_set_auto_hide, |window, on| {
        keep(keys::AUTO_HIDE, on);
        with(|state| state.auto_hide = on);
        if !on {
            bring_bar_back(&window);
        }
        with(|state| fill(&window, state));
    });

    // Lists and rows, Motion.
    on!(on_set_dots, |window, on| {
        keep(keys::DOTS, on);
        window.global::<RowLook>().set_dots(on);
        with(|state| fill(&window, state));
    });
    on!(on_set_undo, |window, on| {
        keep(keys::UNDO, on);
        with(|state| fill(&window, state));
    });
    on!(on_set_scroll_bar, |window, at| {
        settings::write(keys::SCROLL_BAR, SCROLL_BARS[at.clamp(0, 2) as usize]);
        window.global::<ScrollBars>().set_shown(scroll_bar_now());
        with(|state| fill(&window, state));
    });
    on!(on_set_still, |window, on| {
        keep(keys::STILL, on);
        window.global::<Motion>().set_still(on);
        with(|state| fill(&window, state));
    });

    // The corners, kept under the phone's keys.
    let weak = window.as_weak();
    window.on_choose_roundness(move |step| {
        let Some(window) = weak.upgrade() else { return };
        let step = step.clamp(0, 6) as usize;
        with(|state| state.roundness = step);
        settings::write(settings::ROUNDNESS, ROUNDNESS[step]);
        redraw(&window);
    });
    let weak = window.as_weak();
    window.global::<Settings>().on_choose_cover_roundness(move |step| {
        let Some(window) = weak.upgrade() else { return };
        let step = step.clamp(0, 6) as usize;
        with(|state| state.covers = step);
        settings::write(settings::COVER_ROUNDNESS, ROUNDNESS[step]);
        redraw(&window);
    });

    // The bar along the top, out of the way with a page's list.
    let bars = window.global::<Bars>();
    let weak = window.as_weak();
    bars.on_scrolled(move |y, content, frame| {
        if let Some(window) = weak.upgrade() {
            scrolled(&window, y as f64, content as f64, frame as f64);
        }
    });
    let weak = window.as_weak();
    bars.on_bring_back(move || {
        if let Some(window) = weak.upgrade() {
            bring_bar_back(&window);
        }
    });
}
