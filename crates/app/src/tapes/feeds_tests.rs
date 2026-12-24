//! The podcasts and the bookcase in a window of Slint's own that draws nothing, over the made-up
//! library the phone's views were worked out over (data/library.json) and a database of the
//! test's own; no feed asked of the network (a recorded one read in its place, feeds::RECORDED),
//! nothing put in the download queue (podcasts::refresh::KEPT_ASIDE).

use i_slint_backend_testing::{ElementHandle, ElementQuery};
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, Model};

use crate::library::phone;
use crate::{AppWindow, Bookcase, Library, Podcasts, db, sections, settings, songs};

use jukebox_logic::podcasts::episodes::Show;
use jukebox_logic::podcasts::refresh::KEPT_ASIDE;
use jukebox_logic::podcasts::store;

const FEED: &str = "https://feeds.example.com/talk";

/// The Library tab on the Tapes view, in a database kept in [folder], [setup] done to it first.
fn window_in(folder: &tempfile::TempDir, setup: impl FnOnce()) -> AppWindow {
    settings::keep_in(&folder.path().join("jukebox.db"));
    settings::write("library:view", "tapes");
    setup();
    let window = AppWindow::new().unwrap();
    crate::hooks::connect();
    crate::words::show(&window);
    let root = phone::data()["root"].as_str().unwrap().to_string();
    let rows = songs::made_up(phone::tracks(), &root);
    sections::show(&window, rows.clone());
    crate::menu::attach(&window);
    super::pages::connect(&window);
    super::feeds::attach(&window, rows);
    crate::columns::page_size(&window, 1200., 800.);
    window.show().unwrap();
    window
}

fn found(window: &AppWindow, label: &str) -> Vec<ElementHandle> {
    ElementQuery::from_root(window).match_accessible_label(label).find_all()
}

/// What stands on each line of the bookcase: a heading's words, or each thing's kind and name.
fn bookcase(window: &AppWindow) -> Vec<String> {
    window
        .global::<Bookcase>()
        .get_lines()
        .iter()
        .map(|line| {
            if !line.heading.is_empty() {
                return format!("# {}", line.heading);
            }
            line.things.iter().map(|thing| format!("{}:{}", thing.kind, thing.title.replace('\n', " "))).collect::<Vec<_>>().join(" | ")
        })
        .collect()
}

/// The view button turns the tapes into a bookcase and back, kept under the phone's key: the
/// books on their shelf, the show followed in its case with its episodes counted, the other
/// tapes spine out; the things sized as the phone sizes them and standing on their planks; a book
/// pressed opens its page, a show's case its show's.
#[test]
fn the_tapes_stand_on_a_bookcase() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, || {
        let shared = db::open(&settings::database()).unwrap();
        store::subscribe(&shared, "https://talk.example/feed", &Show { title: "Talk Show".into(), ..Show::default() }, 5).unwrap();
    });
    let library = window.global::<Library>();
    assert!(!library.get_bookcase());
    assert!(library.get_look_enabled(), "the tapes have a second look");
    library.invoke_step_look();
    assert!(library.get_bookcase());
    assert_eq!(library.get_look().as_str(), "bookcase");
    assert_eq!(settings::read("library:look:tapes").as_deref(), Some("bookcase"));
    window.global::<Bookcase>().invoke_sized(1200.);
    let lines = bookcase(&window);
    assert_eq!(lines[0], "# Books");
    assert_eq!(lines[1], "0:The Art of War", "a book of three parts, spine out");
    assert_eq!(lines[2], "# Following");
    assert_eq!(lines[3], "2:Talk Show");
    assert_eq!(lines[4], "# Tapes");
    let tapes: Vec<&str> = lines[5].split(" | ").collect();
    assert_eq!(tapes.len(), 3, "{tapes:?}");
    assert!(tapes.iter().all(|t| t.starts_with("3:")), "{tapes:?}");

    // Each thing as the phone sizes it, on its plank, the case of the shelves round them.
    let shelf = window.global::<Bookcase>().get_lines();
    let book = shelf.row_data(1).unwrap().things.row_data(0).unwrap();
    // Three parts: a thin book; a few minutes long, a hair over the shortest (the hours' logarithm).
    let tall = jukebox_logic::tapes::bookcase::size_of(&jukebox_logic::tapes::bookcase::Item {
        kind: jukebox_logic::tapes::bookcase::Kind::Book,
        key: String::new(),
        parts: 3,
        heard: jukebox_logic::tapes::shelves::Heard { share: 0., begun: false, finished: false, fresh: 3, seconds: 0. },
    });
    assert_eq!(book.width, tall.0);
    assert!((116. ..=120.).contains(&book.height), "{}", book.height);
    let case = shelf.row_data(3).unwrap().things.row_data(0).unwrap();
    assert_eq!((case.width, case.height), (95., 134.));
    assert_eq!(case.line.as_str(), "3 episodes");
    assert_eq!(case.fresh.as_str(), "3 new", "none of its episodes begun");
    assert!(case.carries);
    let first = shelf.row_data(0).unwrap();
    let last = shelf.row_data(shelf.row_count() - 1).unwrap();
    assert!(first.first && last.last);

    // A book pressed opens its own page; a show's case, the show's.
    window.global::<Bookcase>().invoke_pressed(1, 0);
    assert!(library.get_opened().open);
    assert_eq!(library.get_opened().title.as_str(), "The Art of War");
    library.invoke_back();
    window.global::<Bookcase>().invoke_pressed(3, 0);
    assert!(window.global::<Podcasts>().get_show_open());
    window.global::<Podcasts>().invoke_close_show();

    // And back to the list, kept.
    library.invoke_step_look();
    assert!(!library.get_bookcase());
    assert_eq!(settings::read("library:look:tapes").as_deref(), Some("list"));
}

/// A show followed from the page of podcasts: its feed's address typed opens its page (read from
/// a recorded feed), its episodes newest first, one to a guid; Follow follows it with the phone's
/// defaults and puts its three newest in the queue, as tapes of its folder; how many it keeps is
/// kept within the phone's range; the times to choose show what came out then; back on the page,
/// the show is among those followed; Stop following lets it go.
#[test]
fn a_show_is_followed_from_its_page() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, || {});
    let recorded = std::fs::read(format!("{}/../../data/podcasts/feeds/rss-itunes.xml", env!("CARGO_MANIFEST_DIR"))).unwrap();
    super::feeds::RECORDED.lock().unwrap().insert(FEED.to_string(), recorded);
    *KEPT_ASIDE.lock().unwrap() = Some(Vec::new());

    // Beside the bar of what is playing, on the Tapes view: Add tapes.
    let podcasts = window.global::<Podcasts>();
    podcasts.set_page(true);
    assert_eq!(podcasts.get_heading().as_str(), "Your podcasts");
    assert_eq!(podcasts.get_shows().row_count(), 0);
    assert_eq!(podcasts.get_empty().as_str(), "You follow no podcasts yet.");

    podcasts.invoke_search(FEED.into());
    assert!(podcasts.get_show_open());
    assert_eq!(podcasts.get_show_title().as_str(), "Talk & Tea");
    assert!(!podcasts.get_followed());
    let lines = podcasts.get_lines();
    let episodes: Vec<String> = lines.iter().filter(|line| line.kind == 2).map(|line| line.song.title.to_string()).collect();
    assert_eq!(episodes.len(), 7, "one to a guid, the ones with a file: {episodes:?}");
    assert_eq!(episodes[0], "Full month name", "newest first");
    assert!(!episodes.iter().any(|e| e == "Twice named"), "a guid named twice is the first it names");
    assert_eq!(podcasts.get_episodes_label().as_str(), "Episodes · 7");
    assert!(lines.iter().filter(|line| line.kind == 2).all(|line| line.actions.row_count() == 1), "each can be fetched");
    assert!(!found(&window, "Follow").is_empty(), "its button drawn");

    found(&window, "Follow")[0].mock_single_click(PointerEventButton::Left);
    let shared = db::open(&settings::database()).unwrap();
    let followed = store::subscription(&shared, FEED).expect("followed");
    assert_eq!((followed.keep, followed.next_count, followed.auto_download, followed.fetch_next), (3, 3, true, false));
    assert_eq!(store::saved_episodes(&shared, FEED).len(), 7, "its episodes noted as there already");
    let queued = KEPT_ASIDE.lock().unwrap().take().unwrap();
    let titles: Vec<&str> = queued.iter().map(|(video, _)| video["tape"]["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Full month name", "Episode 3: The Third", "Episode 2"], "the newest three");
    assert!(queued.iter().all(|(_, folder)| folder == "Music/Jukebox/Tapes/Talk & Tea"), "{queued:?}");
    assert!(podcasts.get_followed());
    assert!(!found(&window, "Stop following").is_empty());

    podcasts.invoke_set_keep(40);
    assert_eq!(store::subscription(&shared, FEED).unwrap().keep, 10, "no more than ten");
    assert_eq!(podcasts.get_keep(), 10);
    podcasts.invoke_set_fetch_next(true);
    assert!(store::subscription(&shared, FEED).unwrap().fetch_next);

    // The times: all, the past week, month and three months, then each year (2025, 2024).
    let times: Vec<String> = podcasts.get_times().iter().map(|t| t.to_string()).collect();
    assert_eq!(&times[4..], ["2025", "2024"]);
    podcasts.invoke_choose_time(4);
    let shown: Vec<String> = podcasts.get_lines().iter().filter(|line| line.kind == 2).map(|line| line.song.title.to_string()).collect();
    assert_eq!(shown, ["Full month name"]);
    podcasts.invoke_flip_order();
    podcasts.invoke_choose_time(0);
    let shown: Vec<String> = podcasts.get_lines().iter().filter(|line| line.kind == 2).map(|line| line.song.title.to_string()).collect();
    assert_eq!(shown.first().map(String::as_str), Some("Odd dates and lengths"), "oldest first");
    assert_eq!(shown.last().map(String::as_str), Some("Unreadable date"), "the undated last either way");

    // Back on the page, among those followed; opened again from there and let go.
    podcasts.invoke_close_show();
    assert!(!podcasts.get_show_open());
    let shows: Vec<String> = podcasts.get_shows().iter().map(|show| show.title.to_string()).collect();
    assert_eq!(shows, ["Talk & Tea"]);
    podcasts.invoke_open(0);
    assert!(podcasts.get_followed());
    *KEPT_ASIDE.lock().unwrap() = Some(Vec::new());
    podcasts.invoke_follow();
    assert!(store::subscription(&shared, FEED).is_none(), "let go");
    assert!(store::saved_episodes(&shared, FEED).is_empty());
    assert!(!podcasts.get_followed());
    *KEPT_ASIDE.lock().unwrap() = None;
}

/// A feed that will not be read says so on the page, and a heard episode's days are kept under
/// the phone's key, off as "0".
#[test]
fn a_feed_that_will_not_read_says_so() {
    i_slint_backend_testing::init_no_event_loop();
    let folder = tempfile::tempdir().unwrap();
    let window = window_in(&folder, || {});
    let podcasts = window.global::<Podcasts>();
    podcasts.invoke_search("https://feeds.example.com/nothing-recorded".into());
    let lines = podcasts.get_lines();
    let said: Vec<String> = lines.iter().filter(|line| line.kind == 3).map(|line| line.text.to_string()).collect();
    assert_eq!(said, ["Could not read that podcast’s feed."]);
    let tapes = window.global::<crate::TapeSettings>();
    assert!(!tapes.get_delete_played());
    tapes.invoke_set_delete_played(true);
    assert_eq!(settings::read("podcasts:deletePlayedDays").as_deref(), Some("7"));
    tapes.invoke_set_delete_days(45);
    assert_eq!(settings::read("podcasts:deletePlayedDays").as_deref(), Some("30"));
    assert_eq!(tapes.get_delete_days(), 30);
    tapes.invoke_set_delete_played(false);
    assert_eq!(settings::read("podcasts:deletePlayedDays").as_deref(), Some("0"));
}
