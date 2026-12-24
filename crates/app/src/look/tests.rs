//! Settings › Look held to the phone: its own answers for the draw, the pair, the Custom theme,
//! the bar going out of the way, the bars floating and the tabs' order (data/look.json, from
//! scripts/export-phone.mjs); and its pages in a window of Slint's own that draws nothing, each
//! switch put into the window at once and kept under the phone's key, in a database of the
//! test's own.

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use serde_json::Value;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model};

use super::*;
use crate::Theme;

const LOOK: &str = include_str!("../../../../data/look.json");

fn phone() -> Value {
    serde_json::from_str(LOOK).expect("data/look.json reads")
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

/// Every setting is kept under the phone's own key.
#[test]
fn keeps_under_the_phones_keys() {
    let keys = &phone()["keys"];
    let ours = [
        ("theme", settings::THEME),
        ("themeLight", keys::THEME_LIGHT),
        ("themeDark", keys::THEME_DARK),
        ("themeShuffle", keys::SHUFFLE),
        ("themeShufflePool", keys::POOL),
        ("themeShufflePoolLight", keys::POOL_LIGHT),
        ("themeShufflePoolDark", keys::POOL_DARK),
        ("themeShelvesShown", keys::SHELVES_SHOWN),
        ("stillGlassTold", keys::STILL_GLASS_TOLD),
        ("customTheme", keys::CUSTOM),
        ("plainGlass", keys::PLAIN_GLASS),
        ("reduceMotion", keys::STILL),
        ("moreButton", keys::DOTS),
        ("undoOffers", keys::UNDO),
        ("scrollBar", keys::SCROLL_BAR),
        ("topAutoHide", keys::AUTO_HIDE),
    ];
    for (name, key) in ours {
        assert_eq!(keys[name].as_str(), Some(key), "{name}");
    }
    // The phone's own, which the window of three columns has nothing of (the
    // settings cleaned): its bars floating and its tabs' order and those taken off.
    let phones = ["tabFloating", "topFloating", "miniFloating", "hiddenTabs", "tabOrder"];
    for name in phones {
        assert!(keys[name].is_string(), "{name}");
    }
    assert_eq!(keys.as_object().unwrap().len(), ours.len() + phones.len(), "every key the export names is held here or is the phone's");
}

/// The draw is the phone's: never the last theme where there is another, one alone every
/// time, nothing from nothing; each side of the pair from its own list.
#[test]
fn draws_as_the_phone_does() {
    let shuffle = &phone()["shuffle"];
    for case in shuffle["draws"].as_array().unwrap() {
        let pool = strings(&case["pool"]);
        let at = case["at"].as_f64().unwrap();
        let drawn = shuffle::drawn(&pool, case["last"].as_str().unwrap(), || at);
        assert_eq!(drawn.as_deref(), case["drawn"].as_str(), "{case}");
    }
    for case in shuffle["pairs"].as_array().unwrap() {
        let pools = Pools { any: Vec::new(), light: strings(&case["pools"]["light"]), dark: strings(&case["pools"]["dark"]) };
        let pair = (case["pair"]["light"].as_str().unwrap().to_string(), case["pair"]["dark"].as_str().unwrap().to_string());
        let at = case["at"].as_f64().unwrap();
        let drawn = shuffle::drawn_pair(&pools, &pair, || at);
        assert_eq!((drawn.0.as_str(), drawn.1.as_str()), (case["drawn"]["light"].as_str().unwrap(), case["drawn"]["dark"].as_str().unwrap()));
    }
}

/// The lists are read and written as the phone keeps them, in its themes' order.
#[test]
fn keeps_the_lists_as_the_phone_does() {
    let look = phone();
    let ids = strings(&look["themes"]);
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let shuffle = &look["shuffle"];
    for case in shuffle["pools"].as_array().unwrap() {
        assert_eq!(shuffle::pool_from(case[0].as_str(), &all), strings(&case[1]), "{case}");
    }
    for case in shuffle["written"].as_array().unwrap() {
        assert_eq!(shuffle::pool_to_setting(&strings(&case[0]), &all), case[1].as_str().unwrap());
    }
    for case in shuffle["withs"].as_array().unwrap() {
        let made = shuffle::with_theme(&strings(&case["pool"]), case["theme"].as_str().unwrap(), case["on"].as_bool().unwrap(), &all);
        assert_eq!(made, strings(&case["made"]), "{case}");
    }
}

/// What is chosen and the pair are read as the phone reads them, and a side the other way up
/// is said where the phone says it.
#[test]
fn reads_the_choice_and_the_pair_as_the_phone_does() {
    let look = phone();
    let ids = strings(&look["themes"]);
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let pairs = &look["pair"];
    assert_eq!(pairs["defaults"]["light"], pair::SYSTEM_LIGHT);
    assert_eq!(pairs["defaults"]["dark"], pair::SYSTEM_DARK);
    assert_eq!(pairs["defaults"]["choice"], pair::DEFAULT_CHOICE);
    for case in pairs["stored"].as_array().unwrap() {
        let (light, dark) = pair::pair_from(case["light"].as_str(), case["dark"].as_str(), &all);
        assert_eq!((light.as_str(), dark.as_str()), (case["pair"]["light"].as_str().unwrap(), case["pair"]["dark"].as_str().unwrap()));
    }
    for case in pairs["choices"].as_array().unwrap() {
        assert_eq!(pair::choice_from(case[0].as_str(), &all), case[1].as_str().unwrap(), "{case}");
    }
    // Of the themes the desktop has: the phone may have more than it.
    let themes = Themes::load();
    let mut held = 0;
    for case in pairs["crossed"].as_array().unwrap() {
        let pair = (case["light"].as_str().unwrap().to_string(), case["dark"].as_str().unwrap().to_string());
        if themes.get(&pair.0).is_none() || themes.get(&pair.1).is_none() {
            continue;
        }
        let dark_of = |id: &str| themes.get(id).unwrap().base == "dark";
        assert_eq!(pair::crossed(&pair, dark_of), case["crossed"].as_bool().unwrap(), "{case}");
        held += 1;
    }
    assert!(held > 50, "the pairs of the desktop's own themes are held to the phone");
}

/// The Custom theme's whole palette is the phone's for the same colours, every token; and its
/// colours are read, typed and kept as the phone's are.
#[test]
fn makes_the_custom_theme_as_the_phone_does() {
    let custom = &phone()["custom"];
    let defaults: Seeds = serde_json::from_value(custom["defaults"].clone()).unwrap();
    assert_eq!(defaults, custom::default_seeds());
    for (role, name) in [(Role::Background, "background"), (Role::Accent, "accent"), (Role::Surface, "surface")] {
        assert_eq!(role.presets().to_vec(), strings(&custom["presets"][name]));
    }
    let made = custom["made"].as_array().unwrap();
    assert!(made.len() > 20);
    for case in made {
        let seeds: Seeds = serde_json::from_value(case["seeds"].clone()).unwrap();
        let (dark, colours) = custom::custom_colours(&seeds);
        assert_eq!(dark, case["made"]["base"] == "dark", "{seeds:?}");
        let want = case["made"]["colours"].as_object().unwrap();
        assert_eq!(colours.len(), want.len(), "{seeds:?}: the same tokens");
        for (token, colour) in want {
            assert_eq!(colours.get(token).map(String::as_str), colour.as_str(), "{seeds:?}: {token}");
        }
    }
    for case in custom["typed"].as_array().unwrap() {
        assert_eq!(custom::seed_colour(case[0].as_str().unwrap()).as_deref(), case[1].as_str(), "{case}");
    }
    for case in custom["settings"].as_array().unwrap() {
        let want: Seeds = serde_json::from_value(case[1].clone()).unwrap();
        assert_eq!(custom::seeds_from(case[0].as_str()), want, "{case}");
    }
    for case in custom["written"].as_array().unwrap() {
        let seeds: Seeds = serde_json::from_value(case[0].clone()).unwrap();
        assert_eq!(custom::seeds_to_setting(&seeds), case[1].as_str().unwrap());
    }
}

/// The Custom theme as exported (with nothing chosen) is the one worked out here from its
/// default colours: the two halves of the port agree.
#[test]
fn the_custom_theme_with_nothing_chosen_is_the_exported_one() {
    let themes: Value = serde_json::from_str(include_str!("../../../../theme/themes.json")).unwrap();
    let exported = themes["themes"].as_array().unwrap().iter().find(|theme| theme["id"] == CUSTOM).unwrap();
    let (dark, colours) = custom::custom_colours(&custom::default_seeds());
    assert_eq!(dark, exported["base"] == "dark");
    for (token, colour) in exported["colours"].as_object().unwrap() {
        assert_eq!(colours.get(token).map(String::as_str), colour.as_str(), "{token}");
    }
}

/// The bar along the top goes and comes as the phone's does, step by step and as it settles.
#[test]
fn hides_the_bar_as_the_phone_does() {
    let hiding = &phone()["hide"];
    assert_eq!(hiding["backSpeed"].as_f64(), Some(hide::BACK_SPEED));
    for run in hiding["runs"].as_array().unwrap() {
        let (content, frame, room) = (run["content"].as_f64().unwrap(), run["frame"].as_f64().unwrap(), run["room"].as_f64().unwrap());
        let mut state = hide::Hiding::default();
        for step in run["steps"].as_array().unwrap() {
            let (at, speed) = (step["at"].as_f64().unwrap(), step["speed"].as_f64().unwrap());
            let (out, back) = hide::out_after(&mut state, at, speed, content, frame, room);
            assert_eq!((out, back), (step["out"].as_f64().unwrap(), step["back"].as_bool().unwrap()), "{step}");
            let mut resting = state;
            assert_eq!(hide::settle(&mut resting, room), step["settled"].as_f64().unwrap(), "{step} at rest");
        }
    }
}

/// Which bars float, upright and sideways, as the phone works it out from each one's switch.
#[test]
fn floats_as_the_phone_does() {
    let floats = |value: &Value| bars::Floats {
        top: value["top"].as_bool().unwrap(),
        tabs: value["tabs"].as_bool().unwrap(),
        mini: value["mini"].as_bool().unwrap(),
        top_merged: value["topMerged"].as_bool().unwrap(),
        bottom_merged: value["bottomMerged"].as_bool().unwrap(),
    };
    for case in phone()["bars"].as_array().unwrap() {
        let set = floats(&case["set"]);
        assert_eq!(bars::floats_from(set, false), floats(&case["upright"]), "{case}");
        assert_eq!(bars::floats_from(set, true), floats(&case["sideways"]), "{case}");
    }
}

/// The tabs taken off and their order are read, kept and moved as the phone does them.
#[test]
fn orders_the_tabs_as_the_phone_does() {
    let said = &phone()["tabs"];
    assert_eq!(tabs::TABS.to_vec(), strings(&said["all"]));
    assert_eq!(tabs::OPTIONAL.to_vec(), strings(&said["optional"]));
    for case in said["hidden"].as_array().unwrap() {
        assert_eq!(tabs::hidden_from(case[0].as_str()), strings(&case[1]), "{case}");
    }
    for case in said["stored"].as_array().unwrap() {
        let hidden = strings(&case[0]);
        let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
        assert_eq!(tabs::stored_hidden(&hidden), case[1].as_str().unwrap());
    }
    for case in said["orders"].as_array().unwrap() {
        assert_eq!(tabs::order_from(case[0].as_str(), &tabs::TABS), strings(&case[1]), "{case}");
    }
    for case in said["moves"].as_array().unwrap() {
        let tab = case["tab"].as_str().unwrap();
        let moved = tabs::moved(&tabs::TABS, &tab, case["by"].as_i64().unwrap() as i32);
        assert_eq!(moved, strings(&case["moved"]), "{case}");
    }
    // On the rail, which has all five, a place at a time.
    assert_eq!(tabs::moved_on_the_rail(&tabs::TABS, "lists", 1), ["library", "search", "lists", "stats", "settings"]);
    assert_eq!(tabs::moved_on_the_rail(&tabs::TABS, "stats", -1), ["library", "lists", "stats", "search", "settings"]);
    assert_eq!(tabs::moved_on_the_rail(&tabs::TABS, "library", -1), tabs::TABS);
}

/// The pages say nothing of a phone (§5, Your data): the desktop's own words where the phone's
/// would, following the system rather than the phone's light and dark; in every language.
#[test]
fn the_look_words_do_not_speak_of_a_phone() {
    let phone_in = ["phone", "telefon", "téléphone", "teléfono", "telefono", "celular", "телефон", "端末", "手机"];
    let english = words::shown();
    for said in [&english.follow, &english.follow_note, &english.still_note, &english.custom_note] {
        assert!(!phone_in.iter().any(|word| said.to_lowercase().contains(word)), "{said}");
    }
    for place in 0..crate::words::languages().len() {
        let own: std::sync::Arc<std::collections::HashMap<String, String>> = crate::words::part_in(place, "desktop");
        for key in ["followSystem", "stillNote"] {
            let said = own.get(key).cloned().unwrap_or_default();
            assert!(!said.is_empty() && !phone_in.iter().any(|word| said.to_lowercase().contains(word)), "{key}: {said}");
        }
    }
}

// The pages in a window of Slint's own.

/// The window with Settings open at [page], its look read from a database of the test's own
/// in which [kept] are set first.
fn window_at(page: &str, kept: &[(&str, &str)]) -> (AppWindow, tempfile::TempDir) {
    window_sized(page, kept, LogicalSize::new(1200., 1400.))
}

/// [window_at], the window [size] from the first.
fn window_sized(page: &str, kept: &[(&str, &str)], size: LogicalSize) -> (AppWindow, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    settings::keep_in(&folder.path().join("jukebox.db"));
    for (key, value) in kept {
        settings::write(key, value);
    }
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    crate::words::show_with(&window, 10);
    menu::questions(&window);
    connect(&window, Rc::new(Themes::load()));
    window.set_tab(3);
    window.global::<Settings>().set_page(page.into());
    crate::columns::page_size(&window, size.width, size.height);
    window.show().unwrap();
    (window, folder)
}

fn only(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

fn click(window: &AppWindow, label: &str, role: AccessibleRole) {
    only(window, label, role).mock_single_click(PointerEventButton::Left);
}

/// Each switch of Screen layout, Lists and rows and Motion is put into the window the moment it
/// is pressed, and kept under the phone's key.
#[test]
fn the_switches_act_at_once() {
    let (window, _folder) = window_at("settings-haptics", &[]);
    let w = words::shown();
    assert!(!window.global::<Motion>().get_still());
    click(&window, &w.still, AccessibleRole::Switch);
    assert!(window.global::<Motion>().get_still(), "held still at once");
    assert_eq!(settings::read(keys::STILL).as_deref(), Some("true"));

    window.global::<Settings>().set_page("settings-layout".into());
    // The window of three columns floats nothing and its tabs are the tree's, every one of them
    // (the settings cleaned): the page has no switch for the bars or the tabs, and
    // what the phone keeps of them changes nothing here.
    let layout = &words::words().layout;
    let switch = |label: &str| ElementQuery::from_root(&window).match_accessible_label(label).match_accessible_role(AccessibleRole::Switch).find_all().len();
    assert_eq!(switch(&layout.tabs["stats"]), 0, "no switch for a tab (the tree's own Stats is a tab)");
    only(&window, &w.auto_hide, AccessibleRole::Switch);
    assert!(!window.global::<Bars>().get_floats());
    assert_eq!(window.global::<Bars>().get_tabs().iter().collect::<Vec<_>>(), [0, 1, 4, 2, 3]);

    window.global::<Settings>().set_page("settings-rows".into());
    assert!(window.global::<RowLook>().get_dots());
    click(&window, &w.dots, AccessibleRole::Switch);
    assert!(!window.global::<RowLook>().get_dots(), "the rows' dots gone at once");
    assert_eq!(settings::read(keys::DOTS).as_deref(), Some("false"));
    click(&window, &w.scroll_bar_ways.row_data(2).unwrap(), AccessibleRole::Tab);
    assert_eq!(window.global::<ScrollBars>().get_shown(), ScrollBarShown::Never);
    assert_eq!(settings::read(keys::SCROLL_BAR).as_deref(), Some("never"));
}

/// Following the system's light and dark, the theme turns with it, each side the one chosen
/// for it; a theme pressed while following is the side's in the tray.
#[test]
fn following_the_system_follows_it() {
    let (window, _folder) = window_at("settings-look", &[(settings::THEME, "sepia")]);
    let look = window.global::<Look>();
    let theme = |window: &AppWindow| window.global::<Theme>().get_id().to_string();
    assert_eq!(theme(&window), "sepia");
    click(&window, &words::shown().follow, AccessibleRole::Switch);
    assert_eq!(settings::read(settings::THEME).as_deref(), Some(pair::SYSTEM));
    look.invoke_system_changed(true);
    assert_eq!(theme(&window), pair::SYSTEM_DARK);
    look.invoke_set_side(1);
    look.invoke_pick("midnight".into());
    assert_eq!(theme(&window), "midnight", "the dark side's, the system dark");
    assert_eq!(settings::read(keys::THEME_DARK).as_deref(), Some("midnight"));
    look.invoke_system_changed(false);
    assert_eq!(theme(&window), pair::SYSTEM_LIGHT);
    assert!(!look.get_crossed());
    look.invoke_set_side(0);
    look.invoke_pick("dark".into());
    assert!(look.get_crossed(), "a dark theme by day is said");
    // Stopping, the theme the system has it on just now stays.
    click(&window, &words::shown().follow, AccessibleRole::Switch);
    assert_eq!(settings::read(settings::THEME).as_deref(), Some("dark"));
}

fn centre(element: &ElementHandle) -> LogicalPosition {
    let (at, size) = (element.absolute_position(), element.size());
    LogicalPosition::new(at.x + size.width / 2., at.y + size.height / 2.)
}

/// A tile held is the whole app in its theme until let go, and nothing is chosen; a tile
/// clicked is chosen.
#[test]
fn a_tile_held_shows_its_theme_until_let_go() {
    let (window, _folder) = window_at("settings-look", &[(settings::THEME, "glass")]);
    let sepia = Themes::load().get("sepia").unwrap().name();
    let theme = |window: &AppWindow| window.global::<Theme>().get_id().to_string();
    let at = centre(&only(&window, &sepia, AccessibleRole::Button));
    let pointer = window.window();
    pointer.dispatch_event(WindowEvent::PointerMoved { position: at });
    pointer.dispatch_event(WindowEvent::PointerPressed { position: at, button: PointerEventButton::Left });
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
    assert_eq!(theme(&window), "glass", "not yet a hold");
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(400));
    assert_eq!(theme(&window), "sepia", "held, shown");
    pointer.dispatch_event(WindowEvent::PointerReleased { position: at, button: PointerEventButton::Left });
    assert_eq!(theme(&window), "glass", "let go, gone");
    assert_eq!(settings::read(settings::THEME).as_deref(), Some("glass"), "nothing chosen");
    click(&window, &sepia, AccessibleRole::Button);
    assert_eq!(theme(&window), "sepia");
    assert_eq!(settings::read(settings::THEME).as_deref(), Some("sepia"));
}

/// Ticked, the themes the draw is made from are kept as the phone keeps them, and a draw now is
/// one of them and not the one in use; with the draw on, the app opens in another of them.
#[test]
fn a_different_theme_each_time_draws_from_the_ticked() {
    let (window, _folder) = window_at("settings-look", &[(settings::THEME, "light")]);
    let look = window.global::<Look>();
    let theme = |window: &AppWindow| window.global::<Theme>().get_id().to_string();
    look.invoke_set_shuffle(true);
    look.invoke_set_ticking(true);
    for id in ["sepia", "mint", "light"] {
        look.invoke_pick(id.into());
    }
    // In the order of the phone's registry, as its pools are kept: Sepia among the special ones now.
    assert_eq!(settings::read(keys::POOL).as_deref(), Some("light,mint,sepia"));
    assert_eq!(theme(&window), "light", "a tick chooses nothing");
    look.invoke_set_ticking(false);
    look.invoke_draw_now();
    let drawn = theme(&window);
    assert!(drawn == "sepia" || drawn == "mint", "{drawn}");
    assert_eq!(settings::read(settings::THEME).as_deref(), Some(drawn.as_str()));
    // Opened again: another of them, kept as the choice.
    let again = AppWindow::new().unwrap();
    connect(&again, Rc::new(Themes::load()));
    let opened = theme(&again);
    assert!(opened != drawn && ["light", "sepia", "mint"].contains(&opened.as_str()), "{opened} after {drawn}");
    assert_eq!(settings::read(settings::THEME).as_deref(), Some(opened.as_str()));
}

/// The Custom theme is drawn in the colours worked out from the ones picked, kept as the phone
/// keeps them; a slider dragged changes the page and not the app until it is let go.
#[test]
fn the_custom_theme_is_its_colours() {
    let (window, _folder) = window_at("theme", &[(settings::THEME, "custom")]);
    let look = window.global::<Look>();
    let bg = |window: &AppWindow| window.global::<Theme>().get_bg();
    let kept = || custom::seeds_from(settings::read(keys::CUSTOM).as_deref()).background;
    assert_eq!(bg(&window), parse("#0f1f20"));
    look.invoke_open(0);
    look.invoke_swatch("#101a2e".into());
    let (_, made) = custom::custom_colours(&Seeds { background: "#101a2e".into(), ..custom::default_seeds() });
    assert_eq!(bg(&window), parse(&made["bg"]));
    assert_eq!(kept(), "#101a2e");
    let before = bg(&window);
    look.invoke_slide(2, 0.9, false);
    assert_eq!(bg(&window), before, "dragged, the app as it was");
    assert_ne!(look.get_made().bg, before, "the picture follows");
    look.invoke_slide(2, 0.9, true);
    assert_ne!(bg(&window), before, "let go, the app in it");
    assert!(!window.global::<Theme>().get_dark(), "a light page is a light theme");
    look.invoke_typed("#2a1".into(), false);
    assert_ne!(kept(), "#22aa11", "three digits wait");
    look.invoke_typed("#2a1".into(), true);
    assert_eq!(kept(), "#22aa11");
    look.invoke_reset_custom();
    assert_eq!(bg(&window), parse("#0f1f20"));
}

/// The bar along the top goes up with a page's list as it goes down, and comes back at once at
/// a quick pull up, only where that is set.
#[test]
fn the_top_bar_goes_with_a_list() {
    let (window, _folder) = window_at("settings", &[]);
    let bars = window.global::<Bars>();
    let room = bars.get_room();
    bars.invoke_scrolled(200., 3000., 700.);
    assert_eq!(bars.get_top_out(), 0., "off unless turned on");
    window.global::<Look>().invoke_set_auto_hide(true);
    for y in [10., 30., 60., 100., 150.] {
        bars.invoke_scrolled(y, 3000., 700.);
    }
    assert_eq!(bars.get_top_out(), room, "out of the way");
    assert!(!bars.get_gliding(), "point for point with the list");
    bars.invoke_scrolled(20., 3000., 700.);
    assert_eq!(bars.get_top_out(), 0., "back at a quick pull");
    assert!(bars.get_gliding());
    bars.invoke_scrolled(200., 3000., 700.);
    assert!(bars.get_top_out() > 0.);
    bars.invoke_bring_back();
    assert_eq!(bars.get_top_out(), 0., "a page opened, the bar all there");
}

/// The themes' tiles on their shelves, by name: where each is in the window.
fn tile_at(window: &AppWindow, id: &str) -> LogicalPosition {
    let name = Themes::load().get(id).unwrap().name();
    // Only a tile whole in the page, between the tree and the player (three columns): one a shelf
    // has run on past the page's edge is cut there, not in sight.
    let page = |name: &str| ElementQuery::from_root(window).match_type_name(name).find_first().expect(name);
    let (nav, player) = (page("NavColumn"), page("PlayerColumn"));
    let (left, right) = (nav.absolute_position().x + nav.size().width, player.absolute_position().x);
    let whole: Vec<ElementHandle> = ElementQuery::from_root(window)
        .match_accessible_label(&name)
        .match_accessible_role(AccessibleRole::Button)
        .find_all()
        .into_iter()
        .filter(|tile| tile.absolute_position().x >= left && tile.absolute_position().x + tile.size().width <= right)
        .collect();
    assert_eq!(whole.len(), 1, "one {name} in sight");
    whole[0].absolute_position()
}

/// A shelf goes sideways rather than wrapping (the phone's ShelfRow): dragged along, its tiles
/// move and the page does not; the theme in use, far along its shelf, is in sight from the first.
#[test]
fn the_shelves_go_sideways() {
    // The page as wide as it was in a window 640 across with its floating bars in from the edges.
    let (window, _folder) = window_sized("settings-look", &[(settings::THEME, "forest")], LogicalSize::new(608., 1400.));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
    // Dark pastel and Pastel third on their shelves, Forest last on Dark pastel's.
    let dusk = tile_at(&window, "dusk");
    let forest = tile_at(&window, "forest");
    let pastel = tile_at(&window, "pastel");
    assert_eq!(forest.y, dusk.y, "one shelf, not wrapped to another line");
    let nav = ElementQuery::from_root(&window).match_type_name("NavColumn").find_first().unwrap();
    let left = nav.absolute_position().x + nav.size().width;
    assert!(forest.x > left && forest.x + 86. < left + 608., "the theme in use in sight: {forest:?}");
    assert!(dusk.x < pastel.x, "its shelf brought along to it, the others not: {dusk:?} {pastel:?}");
    // Dragged along, slowly, a little crooked.
    let at = LogicalPosition::new(pastel.x + 40., pastel.y + 40.);
    crate::presses_tests::drag_paced(&window, at, (-150., 20.), Duration::ZERO, Duration::from_millis(30));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(2));
    let now = tile_at(&window, "pastel");
    assert!(now.x < pastel.x - 100., "the shelf went along: {} from {}", now.x, pastel.x);
    assert_eq!(now.y, pastel.y, "the page stayed");
    assert_eq!(tile_at(&window, "forest"), forest, "the other shelf stayed");
    assert_eq!(settings::read(settings::THEME).as_deref(), Some("forest"), "a drag chooses nothing");
}

/// Cover flat is the default palette turned to the cover playing: the accent and the page its
/// colour as the phone works them out (look::worked), its tile with it; a song with no colour,
/// the default again. The pages are not made again for it.
#[test]
fn cover_flat_takes_the_colour_of_the_cover() {
    let (window, _folder) = window_at("settings-look", &[(settings::THEME, "cover")]);
    let theme = window.global::<Theme>();
    let plain = Themes::load().get("dark").unwrap().palette();
    assert_eq!(theme.get_accent(), parse(&plain["accent"]));
    let stops: Vec<String> = ["#4a0f3c", "#a3207f", "#f070c8"].map(String::from).to_vec();
    let worked = worked::cover_theme(&plain, true, Some(&stops)).unwrap();
    let kinds = window.global::<Look>().get_kinds();
    cover_is(&window, Some(stops));
    assert_eq!(theme.get_accent(), parse(&worked.colours["accent"]));
    assert_eq!(theme.get_bg(), parse(&worked.colours["bg"]));
    assert_eq!(theme.get_bar_wash(), parse(&worked.bar_wash));
    assert!(kinds == window.global::<Look>().get_kinds(), "the shelves not made again");
    let tile = kinds.iter().flat_map(|kind| kind.shelves.iter().collect::<Vec<_>>()).flat_map(|shelf| shelf.tiles.iter().collect::<Vec<_>>()).find(|tile| tile.id == "cover").unwrap();
    assert_eq!(tile.accent, parse(&worked.colours["accent"]), "its tile in its colour");
    assert!(tile.on, "still the one chosen");
    cover_is(&window, None);
    assert_eq!(theme.get_accent(), parse(&plain["accent"]), "no colour, the default");
}

/// System colours are made of the system's accent on the side the system is on, and are the
/// default of that side while there is none.
#[test]
fn system_colours_take_the_systems_accent() {
    let (window, _folder) = window_at("settings-look", &[(settings::THEME, "material")]);
    let theme = window.global::<Theme>();
    let look = window.global::<Look>();
    look.invoke_system_changed(false);
    let light = Themes::load().get("light").unwrap().palette();
    assert_eq!(theme.get_bg(), parse(&light["bg"]), "no accent: the light default");
    let ramps = worked::ramps_of("#b8336a").unwrap();
    ramps_are(&window, Some(ramps.clone()));
    let made = worked::material_colours(&ramps, false, &light);
    assert_eq!((theme.get_bg(), theme.get_accent()), (parse(&made["bg"]), parse(&made["accent"])));
    assert!(!theme.get_dark());
    look.invoke_system_changed(true);
    let dark = worked::material_colours(&ramps, true, &Themes::load().get("dark").unwrap().palette());
    assert_eq!(theme.get_bg(), parse(&dark["bg"]), "the system dark, the dark side of it");
    assert!(theme.get_dark());
    assert_eq!(window.global::<Settings>().get_theme_name(), Themes::load().get("material").unwrap().name());
}

