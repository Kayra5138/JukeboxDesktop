//! Settings: the phone's tree of pages (data/settings.json, from the phone's
//! scripts/settings-index.mjs) and its words (the words' `settings`, src/words), what the pages
//! say of the app, the language spoken (the phone's settings-language), and the
//! choices kept in the shared database's settings table under the phone's own keys
//! (SETTINGS in its src/lib/db/index.ts), so that a database the phone made opens here as the
//! phone left it, and the other way round.

use std::collections::HashMap;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use serde::Deserialize;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::sound::Shown as _;
use crate::theme::Themes;
use crate::{AppWindow, Credit, NoteTone, NoticeBlock, NoticeLine, Settings, SettingsHit, SettingsWords, db, places, songs, text};

pub use jukebox_logic::settings::*;

const TREE: &str = include_str!("../../../data/settings.json");
const CREDITS: &str = include_str!("../../../theme/credits.json");
const NOTICES: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");

/// The pages the desktop has that the phone does not: each with the page it is opened from
/// and its name among the desktop's own words.
const OWN_PAGES: &[(&str, &str, &str)] = &[("settings-notices", "settings-about", "notices"), ("settings-sync", "settings", "sync"), ("sync-songs", "settings-sync", "syncSongs")];

#[derive(Deserialize)]
struct TreeFile {
    pages: Vec<PageEntry>,
}

/// The tree in the language in use: each page with its name.
struct Tree {
    pages: Vec<PageEntry>,
    words: std::sync::Arc<Words>,
}

#[derive(Deserialize)]
struct PageEntry {
    page: String,
    parent: Option<String>,
    /// Its name, once read: in the file, its place in the strings.
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    search: String,
    language: String,
    language_note: String,
    translated: String,
    look: String,
    listening: String,
    other: String,
    theme: String,
    layout: String,
    rows: String,
    motion: String,
    sound: String,
    player: String,
    mini_player: String,
    queue: String,
    tapes: String,
    library: String,
    lists: String,
    storage: String,
    downloads: String,
    data: String,
    about: String,
    credits: String,
    version: String,
    corners: String,
    corners_note: String,
    cover_corners: String,
    cover_corners_note: String,
    corner_steps: Vec<String>,
    library_folder: String,
    folders_note: String,
    credits_note: String,
    edited: String,
    /// What a photograph a friend gave the app is said to be, its maker not named.
    friend: String,
    nothing: String,
    uses: HashMap<String, String>,
    licences: HashMap<String, String>,
    /// Each page's name, by its place in the strings.
    pages: HashMap<String, String>,
}

/// The tree, its pages named in the language in use.
fn tree() -> Tree {
    let file: TreeFile = serde_json::from_str(TREE).expect("data/settings.json reads");
    let words: std::sync::Arc<Words> = crate::words::part("settings");
    let mut pages: Vec<PageEntry> = file
        .pages
        .into_iter()
        .map(|entry| PageEntry { title: words.pages.get(&entry.title).cloned().unwrap_or(entry.title), ..entry })
        .collect();
    for (page, parent, title) in OWN_PAGES {
        pages.push(PageEntry { page: (*page).into(), parent: Some((*parent).into()), title: crate::words::own(title) });
    }
    // The pages of the library's upkeep, which the phone opens from Library and Storage beside
    // its tree rather than in it, by its own names (src/upkeep).
    for (page, parent) in crate::upkeep::pages::PAGES {
        pages.push(PageEntry { page: page.into(), parent: Some(parent.into()), title: crate::upkeep::pages::title_of(page) });
    }
    // Bringing in a correction from AutoEQ, the phone's ImportSheet opened from the equalizer.
    let shaping = crate::sound::shaping::words();
    pages.push(PageEntry {
        page: crate::sound::shaping::IMPORT_PAGE.into(),
        parent: Some("equalizer".into()),
        title: shaping.auto_eq.title.clone(),
    });
    // Tags, the phone's screen of a run of lookups over the library (src/lookup).
    pages.push(PageEntry { page: "metadata".into(), parent: Some("settings-library".into()), title: crate::lookup::title_of() });
    // The queue of downloads, opened from Downloads & Discover as the phone opens /downloads (src/youtube).
    pages.push(PageEntry { page: "downloads".into(), parent: Some("settings-downloads".into()), title: crate::youtube::words().downloads.clone() });
    Tree { pages, words }
}

impl Tree {
    fn entry(&self, page: &str) -> Option<&PageEntry> {
        self.pages.iter().find(|entry| entry.page == page)
    }

    /// The page [page] is opened from, the tab's own where it is not in the tree.
    fn parent_of(&self, page: &str) -> String {
        self.entry(page).and_then(|entry| entry.parent.clone()).unwrap_or_else(|| "settings".into())
    }

    fn title_of(&self, page: &str) -> String {
        self.entry(page).map_or_else(String::new, |entry| entry.title.clone())
    }

    fn words(&self) -> SettingsWords {
        let w = &self.words;
        SettingsWords {
            search: w.search.as_str().into(),
            language: w.language.as_str().into(),
            language_name: crate::words::languages()[crate::words::now()].name.as_str().into(),
            language_note: w.language_note.as_str().into(),
            look: w.look.as_str().into(),
            listening: w.listening.as_str().into(),
            other: w.other.as_str().into(),
            theme: w.theme.as_str().into(),
            layout: w.layout.as_str().into(),
            rows: w.rows.as_str().into(),
            motion: w.motion.as_str().into(),
            sound: w.sound.as_str().into(),
            player: w.player.as_str().into(),
            mini_player: w.mini_player.as_str().into(),
            queue: w.queue.as_str().into(),
            tapes: w.tapes.as_str().into(),
            library: w.library.as_str().into(),
            lists: w.lists.as_str().into(),
            storage: w.storage.as_str().into(),
            downloads: w.downloads.as_str().into(),
            data: w.data.as_str().into(),
            about: w.about.as_str().into(),
            credits: w.credits.as_str().into(),
            version: w.version.as_str().into(),
            corners: w.corners.as_str().into(),
            corners_note: w.corners_note.as_str().into(),
            cover_corners: w.cover_corners.as_str().into(),
            cover_corners_note: w.cover_corners_note.as_str().into(),
            corner_steps: ModelRc::new(VecModel::from(
                w.corner_steps.iter().map(|step| step.as_str().into()).collect::<Vec<slint::SharedString>>(),
            )),
            library_folder: w.library_folder.as_str().into(),
            folders_note: w.folders_note.as_str().into(),
            credits_note: w.credits_note.as_str().into(),
            notices: self.title_of("settings-notices").into(),
            sync: self.title_of("settings-sync").into(),
            choose_folder: crate::words::own("chooseFolder").into(),
            export_backup: crate::backup::said().export_all.title.as_str().into(),
            export_backup_note: crate::backup::said().export_all.note.as_str().into(),
            import_backup: crate::backup::said().import_backup.title.as_str().into(),
            import_backup_note: crate::backup::said().import_backup.note.as_str().into(),
            comes_later: crate::words::own("comesLater").into(),
        }
    }

    /// The names of the pages on the way to [page], Settings' own first and its own last.
    fn trail_of(&self, page: &str) -> Vec<String> {
        let mut trail = Vec::new();
        let mut at = Some(page.to_string());
        while let Some(page) = at {
            let entry = self.entry(&page);
            trail.insert(0, entry.map_or_else(|| page.clone(), |entry| entry.title.clone()));
            at = entry.and_then(|entry| entry.parent.clone());
        }
        trail
    }
}

/// A page's name and the words it shows, for the search: the phone's pages each by its name,
/// and the pages the desktop draws by every word on them as well.
struct PageWords {
    page: String,
    trail: Vec<String>,
    title: String,
    texts: Vec<String>,
}

/// A word found: the page it is on, the way there, the word, and whether it is the page's name
/// (searchSettings' SettingsHit).
#[derive(Debug, PartialEq)]
struct Hit {
    page: String,
    trail: Vec<String>,
    text: String,
    is_page: bool,
}

/// As many as are worth reading through; a word in a hundred places wants another word with it.
const AT_MOST: usize = 60;

/// Everything [query] finds, in the order it is likely wanted, as the phone's searchSettings
/// finds it: pages by their name first, then a name or a line that begins with what was typed,
/// then the shortest; every word typed found, in any order, whatever its case or accents.
fn search(pages: &[PageWords], query: &str) -> Vec<Hit> {
    let folded_query = text::fold_for_match(query);
    let words: Vec<&str> = folded_query.split_whitespace().collect();
    let Some(first) = words.first() else { return Vec::new() };
    let mut found: Vec<(usize, Hit)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for page in pages {
        let candidates = std::iter::once((&page.title, true))
            .chain(page.texts.iter().filter(|text| **text != page.title).map(|text| (text, false)));
        for (text, is_page) in candidates {
            let folded = text::fold_for_match(text);
            if !words.iter().all(|word| folded.contains(word)) || !seen.insert((page.page.clone(), text.clone())) {
                continue;
            }
            // Its length as JavaScript counts it, as the phone's rank does.
            let rank = (if is_page { 0 } else if folded.starts_with(first) { 1 } else { 2 }) * 10_000
                + folded.encode_utf16().count();
            found.push((rank, Hit { page: page.page.clone(), trail: page.trail.clone(), text: text.clone(), is_page }));
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().take(AT_MOST).map(|(_, hit)| hit).collect()
}

/// Every page of the tree by its name, and the words of those the desktop draws.
fn pages_searched(tree: &Tree, themes: &Themes, credits: &[Credit], notices: &[NoticeBlock]) -> Vec<PageWords> {
    let w = &tree.words;
    let sound = crate::sound::words();
    let owned = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect::<Vec<_>>();
    tree.pages
        .iter()
        .map(|entry| {
            let texts: Vec<String> = match entry.page.as_str() {
                "settings" => owned(&[&w.look, &w.listening, &w.other]),
                "settings-language" => {
                    let mut texts = owned(&[&w.language_note]);
                    texts.extend(crate::words::languages().iter().map(|language| language.name.clone()));
                    texts.extend(crate::lyrics::translate::searched());
                    texts
                }
                "settings-look" => crate::theme::KINDS
                    .iter()
                    .map(|kind| kind.name())
                    .chain(themes.all.iter().filter(|theme| theme.drawable()).map(|theme| theme.name()))
                    .collect(),
                "settings-layout" => {
                    let mut texts = owned(&[&w.corners, &w.corners_note, &w.cover_corners, &w.cover_corners_note]);
                    texts.extend(w.corner_steps.iter().cloned());
                    texts
                }
                "settings-library" => {
                    let mut texts = owned(&[&w.library_folder, &w.folders_note, &crate::words::own("chooseFolder")]);
                    texts.extend(crate::shuffle_all::words_of());
                    texts.extend(crate::upkeep::pages::words_of("settings-library"));
                    texts.push(crate::lookup::title_of());
                    texts
                }
                "settings-storage" | "set-aside" | "duplicates" | "free-space" => crate::upkeep::pages::words_of(&entry.page),
                "metadata" => crate::lookup::words_of(),
                "settings-downloads" | "downloads" => crate::youtube::page::words_of(&entry.page),
                "settings-data" => {
                    let said = crate::backup::said();
                    owned(&[&said.export_all.title, &said.export_all.note, &said.import_backup.title, &said.import_backup.note])
                }
                "settings-about" => owned(&[&w.version, &w.credits, &tree.title_of("settings-notices")]),
                "settings-credits" => {
                    let mut texts = owned(&[&w.credits_note]);
                    texts.extend(credits.iter().map(|credit| credit.title.to_string()));
                    texts
                }
                "settings-notices" => notices.iter().map(|block| block.heading.to_string()).collect(),
                "settings-sync" => crate::sync::words_of(),
                "sync-songs" => vec![crate::words::own("syncSongsNote")],
                "settings-queue" | "settings-miniplayer" => crate::next::pages::of_page(&entry.page),
                "settings-tapes" => crate::tapes::pages::words_of(),
                "player-look" => crate::face::words_of(),
                // Its lyrics' folders, and the desktop's own row there: what closing the window
                // does (src/tray).
                "settings-player" => {
                    let mut texts = sound.of_page(&entry.page);
                    texts.extend(crate::lyrics::folders::words_of());
                    texts.extend(crate::tray::words_of());
                    texts.push(crate::words::own("songNotices"));
                    texts
                }
                // The pages of Listening the desktop draws (src/sound.rs).
                page => sound.of_page(page),
            };
            PageWords { page: entry.page.clone(), trail: tree.trail_of(&entry.page), title: entry.title.clone(), texts }
        })
        .collect()
}

/// A hit as Settings lists it: the word, and under it where it is, by the names of the pages on
/// the way, the page itself too unless it is what was found (SearchResults).
fn shown_hit(hit: Hit) -> SettingsHit {
    let trail = if hit.is_page { &hit.trail[..hit.trail.len().saturating_sub(1)] } else { &hit.trail[..] };
    SettingsHit { page: hit.page.into(), text: hit.text.into(), trail: trail.join(" › ").into() }
}

/// The recap's poster type among the credits (credits.ts `use`), carried in ui/fonts.
const RECAP_TYPE: &str = "recapType";

#[derive(Deserialize)]
struct CreditsFile {
    credits: Vec<CreditEntry>,
}

#[derive(Deserialize)]
struct CreditEntry {
    #[serde(rename = "use")]
    used_for: String,
    work: Option<String>,
    // None for a photograph given by a friend who asked not to be named (Rainy glass's):
    // the row says so and leads nowhere.
    by: Option<String>,
    from: Option<String>,
    url: Option<String>,
    licence: String,
    changed: bool,
}

/// What the desktop carries that others made, as the phone's Credits lists it (credits.ts):
/// the themes' photographs and the recap's typeface (ui/fonts). A credit for what the desktop
/// does not carry is left out until it does.
fn credits(words: &Words, themes: &Themes) -> Vec<Credit> {
    let file: CreditsFile = serde_json::from_str(CREDITS).expect("theme/credits.json reads");
    file.credits
        .into_iter()
        .filter(|credit| {
            credit.used_for == RECAP_TYPE || themes.all.iter().any(|theme| theme.picture_name() == Some(credit.used_for.as_str()))
        })
        .map(|credit| {
            // “Work” · by · from · edited here, as the phone's row says under its name.
            let named = credit.work.is_some() || credit.by.is_some();
            let about: Vec<String> = [
                credit.work.map(|work| format!("“{work}”")),
                credit.by,
                (!named).then(|| words.friend.clone()),
                credit.from,
                credit.changed.then(|| words.edited.clone()),
            ]
            .into_iter()
            .flatten()
            .collect();
            Credit {
                title: words.uses.get(&credit.used_for).map_or(credit.used_for.as_str(), String::as_str).into(),
                licence: words.licences.get(&credit.licence).map_or(credit.licence.as_str(), String::as_str).into(),
                about: about.join(" · ").into(),
                url: credit.url.unwrap_or_default().into(),
            }
        })
        .collect()
}

/// THIRD_PARTY_NOTICES.md as the app shows it: a block for each of its parts, a line for each
/// paragraph, item or row of a table (its cells after the first said after it, with dots
/// between), the links' words without where they go. The part that is a list of what to do
/// before a release is for whoever makes one, not for whoever uses the app, and is left out;
/// the heading of the whole is the page's own name.
fn notices(markdown: &str) -> Vec<NoticeBlock> {
    let mut blocks: Vec<(String, Vec<(String, String)>)> = vec![(String::new(), Vec::new())];
    let mut text = String::new();
    let mut cells: Vec<String> = Vec::new();
    let mut heading: Option<HeadingLevel> = None;
    for event in Parser::new_ext(markdown, pulldown_cmark::Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(level);
                text.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                if heading == Some(HeadingLevel::H2) {
                    blocks.push((std::mem::take(&mut text), Vec::new()));
                }
                heading = None;
                text.clear();
            }
            Event::Start(Tag::Paragraph | Tag::Item | Tag::TableRow | Tag::TableHead) => text.clear(),
            Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                let line = std::mem::take(&mut text);
                if !line.trim().is_empty() && heading.is_none() {
                    blocks.last_mut().expect("there is a block").1.push((String::new(), line.trim().into()));
                }
            }
            Event::Start(Tag::TableCell) => text.clear(),
            Event::End(TagEnd::TableCell) => cells.push(std::mem::take(&mut text).trim().into()),
            // The table's head says what its columns are, which its rows say well enough.
            Event::End(TagEnd::TableHead) => cells.clear(),
            Event::End(TagEnd::TableRow) => {
                let mut row = std::mem::take(&mut cells).into_iter();
                let first = row.next().unwrap_or_default();
                let rest: Vec<String> = row.filter(|cell| !cell.is_empty()).collect();
                blocks.last_mut().expect("there is a block").1.push((first, rest.join(" · ")));
            }
            Event::Text(words) | Event::Code(words) => text.push_str(&words),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            _ => {}
        }
    }
    blocks
        .into_iter()
        .filter(|(heading, lines)| !lines.is_empty() && !heading.starts_with("Before a release"))
        // The first part, under the heading of the whole, says how the file is made.
        .filter(|(heading, _)| !heading.is_empty())
        .map(|(heading, lines)| NoticeBlock {
            heading: heading.into(),
            lines: ModelRc::new(VecModel::from(
                lines
                    .into_iter()
                    .map(|(title, text)| NoticeLine { title: title.into(), text: text.into() })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect()
}

/// The music folder as Settings shows it: from the home folder as `~/`, else as it is.
pub(crate) fn folder_shown(folder: &Path, home: &Path) -> String {
    match folder.strip_prefix(home) {
        Ok(under) => format!("~/{}", with_slashes(under)),
        Err(_) => folder.display().to_string(),
    }
}

/// [under], a path from another, with `/` between its parts on every system, as the phone has it.
fn with_slashes(under: &Path) -> String {
    under.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The phone's `library:root` for [folder]: a folder from the home folder as the phone's is
/// from the top of its storage (`Music/Jukebox`); one outside the home folder whole.
fn root_for(folder: &Path, home: &Path) -> String {
    match folder.strip_prefix(home) {
        Ok(under) => with_slashes(under),
        Err(_) => folder.to_string_lossy().into_owned(),
    }
}

/// What Settings shows that is made of words, as it stands in the language in use.
struct Said {
    tree: Tree,
    searched: Vec<PageWords>,
}

/// Puts Settings' words in [window] in the language in use: the tree, its words, the credits
/// and what the search looks through.
fn said(window: &AppWindow, themes: &Themes) -> Said {
    let tree = tree();
    let settings = window.global::<Settings>();
    settings.set_words(tree.words());
    let credits = credits(&tree.words, themes);
    let notices = notices(NOTICES);
    let searched = pages_searched(&tree, themes, &credits, &notices);
    settings.set_credits(ModelRc::new(VecModel::from(credits)));
    settings.set_notices(ModelRc::new(VecModel::from(notices)));
    let languages: Vec<slint::SharedString> =
        crate::words::languages().iter().map(|language| language.name.as_str().into()).collect();
    settings.set_languages(ModelRc::new(VecModel::from(languages)));
    settings.set_language(crate::words::now() as i32);
    Said { tree, searched }
}

/// Fills Settings in [window] and answers it: the tree, its words, what its pages show, the
/// folder chosen and read again, a credit's page opened, the language chosen; and fills it
/// again in a language chosen.
pub fn connect(window: &AppWindow, themes: std::rc::Rc<Themes>) {
    let state = std::rc::Rc::new(std::cell::RefCell::new(said(window, &themes)));
    let settings = window.global::<Settings>();
    settings.set_version(env!("CARGO_PKG_VERSION").into());
    let weak = window.as_weak();
    let again = state.clone();
    let named = themes.clone();
    crate::words::when_changed(move || {
        let Some(window) = weak.upgrade() else { return };
        *again.borrow_mut() = said(&window, &named);
        let settings = window.global::<Settings>();
        let query = settings.get_query();
        settings.invoke_search(query);
    });
    let weak = window.as_weak();
    let looked = state.clone();
    settings.on_search(move |query| {
        let Some(window) = weak.upgrade() else { return };
        let said = looked.borrow();
        let hits: Vec<SettingsHit> = search(&said.searched, &query).into_iter().map(shown_hit).collect();
        let settings = window.global::<Settings>();
        let none = hits.is_empty() && !query.trim().is_empty();
        let nothing = said.tree.words.nothing.replace("{query}", query.trim());
        settings.set_nothing(if none { nothing.into() } else { "".into() });
        settings.set_hits(ModelRc::new(VecModel::from(hits)));
    });
    let titled = state.clone();
    settings.on_title_of(move |page, _language| titled.borrow().tree.title_of(&page).into());
    let parented = state.clone();
    settings.on_parent_of(move |page| parented.borrow().tree.parent_of(&page).into());
    // The languages, each written in itself, as the phone's sheet lists them; one chosen is
    // spoken at once, everywhere, and kept under the phone's key.
    let weak = window.as_weak();
    let asked = state.clone();
    settings.on_choose_language(move || {
        let Some(window) = weak.upgrade() else { return };
        let words = asked.borrow().tree.words.clone();
        let options: Vec<(String, String)> =
            crate::words::languages().iter().map(|language| (language.name.clone(), String::new())).collect();
        let note = format!("{} {}", words.language_note, words.translated);
        crate::menu::choose(&window, &words.language, &note, &options, crate::words::now(), crate::words::choose);
    });
    // JUKEBOX_SETTINGS=<page> opens a page of Settings, and JUKEBOX_SETTINGS_QUERY=<words>
    // searches it, for pictures of them.
    if let Ok(page) = std::env::var("JUKEBOX_SETTINGS") {
        settings.set_page(page.into());
    }
    // JUKEBOX_SETTINGS_UNFOLDED=1 opens what the page folds away (Crossfade's other transitions).
    if std::env::var_os("JUKEBOX_SETTINGS_UNFOLDED").is_some() {
        settings.set_unfolded(true);
    }
    if let Ok(query) = std::env::var("JUKEBOX_SETTINGS_QUERY") {
        settings.set_query(query.as_str().into());
        settings.invoke_search(query.into());
    }

    if let Ok(shared) = db::open(&places::database()) {
        settings.set_folder(folder_shown(&places::music(&shared), &places::home()).into());
    }
    settings.on_open_link(|url| {
        if let Err(error) = open::that_detached(url.as_str()) {
            eprintln!("could not open {url}: {error}");
        }
    });

    let weak = window.as_weak();
    settings.on_choose_folder(move || {
        let weak = weak.clone();
        // The system's own dialog, on a thread of its own: it waits for an answer, the window
        // must not.
        std::thread::spawn(move || {
            let home = places::home();
            let start = db::open(&places::database()).map_or_else(|_| home.clone(), |shared| places::music(&shared));
            let Some(folder) = rfd::FileDialog::new().set_directory(&start).pick_folder() else { return };
            let _ = weak.upgrade_in_event_loop(move |window| {
                write(LIBRARY_ROOT, &root_for(&folder, &home));
                let settings = window.global::<Settings>();
                settings.set_folder(folder_shown(&folder, &home).into());
                settings.set_folder_tone(NoteTone::Muted);
                settings.set_folder_note(crate::words::own("readingLibrary").into());
                let told = window.as_weak();
                songs::read_again(move |read| {
                    let Some(window) = told.upgrade() else { return };
                    let settings = window.global::<Settings>();
                    match read {
                        Ok(count) => {
                            settings.set_folder_tone(NoteTone::Good);
                            let files = crate::words::common().files.say(count as i64);
                            settings.set_folder_note(crate::words::put(&crate::words::own("inTheLibrary"), &[("files", &files)]).into());
                        }
                        Err(error) => {
                            settings.set_folder_tone(NoteTone::Bad);
                            let said = crate::words::own("folderUnreadable");
                            settings.set_folder_note(crate::words::put(&said, &[("error", &error.to_string())]).into());
                        }
                    }
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    /// Rainy glass's photograph, given by a friend who asked not to be named, is credited as the
    /// phone credits it: a friend's photograph, with permission, edited here, and no link to follow
    /// (read with a name and a link it could not be read at all).
    #[test]
    fn a_friends_photograph_is_credited_unnamed() {
        let tree = tree();
        let all = credits(&tree.words, &crate::theme::Themes::load());
        let rain = all.iter().find(|credit| credit.about.contains(tree.words.friend.as_str())).expect("Rainy glass's credit");
        assert_eq!(rain.url.as_str(), "");
        assert_eq!(rain.about.as_str(), format!("{} · {}", tree.words.friend, tree.words.edited));
        assert_eq!(rain.licence.as_str(), "With permission");
    }

    /// The tree is the phone's: every page but the tab's own is opened from a page in it, and
    /// the pages the desktop draws are all in it, by the phone's names.
    #[test]
    fn the_tree_is_the_phones() {
        let tree = tree();
        for entry in &tree.pages {
            if let Some(parent) = &entry.parent {
                assert!(tree.entry(parent).is_some(), "{} is opened from {parent}, which is not a page", entry.page);
            }
        }
        for page in [
            "settings-language", "settings-look", "settings-layout", "settings-rows", "settings-haptics",
            "settings-sound", "settings-player", "settings-miniplayer", "settings-queue", "settings-tapes",
            "settings-library", "settings-lists", "settings-storage", "settings-downloads", "settings-data",
            "settings-about", "settings-credits", "settings-notices", "settings-sync",
        ] {
            assert!(!tree.title_of(page).is_empty(), "{page} is not in the tree");
        }
        assert_eq!(tree.parent_of("settings-credits"), "settings-about");
        assert_eq!(tree.parent_of("settings-look"), "settings");
        assert_eq!(tree.title_of("settings-look"), "Theme");
        assert_eq!(tree.title_of("settings-notices"), "Third-party notices");
        assert_eq!(tree.words.corner_steps.len(), 7, "a name for each step of roundness");
    }

    /// The search finds as the phone's does: a page by its name before a word on a page, a
    /// word that begins with what was typed before one that has it inside, every word typed
    /// found in any order and whatever the accents, and where each is by the pages' names.
    #[test]
    fn finds_as_the_phone_does() {
        let page = |page: &str, trail: &[&str], title: &str, texts: &[&str]| PageWords {
            page: page.into(),
            trail: trail.iter().map(|t| t.to_string()).collect(),
            title: title.into(),
            texts: texts.iter().map(|t| t.to_string()).collect(),
        };
        let pages = [
            page("settings-layout", &["Settings", "Screen layout"], "Screen layout", &["Cover corners", "Corners"]),
            page("settings-look", &["Settings", "Theme"], "Theme", &["Sépia corner"]),
            page("settings-corners", &["Settings", "Corners"], "Corners", &[]),
        ];
        let found: Vec<(String, bool)> = search(&pages, "CORNER").into_iter().map(|hit| (hit.text, hit.is_page)).collect();
        assert_eq!(
            found,
            [("Corners".into(), true), ("Corners".into(), false), ("Sépia corner".into(), false), ("Cover corners".into(), false)]
        );
        assert_eq!(search(&pages, "corner sepia").len(), 1);
        assert!(search(&pages, "   ").is_empty());
        let hit = search(&pages, "screen").remove(0);
        assert_eq!(shown_hit(hit).trail, "Settings");
        let hit = search(&pages, "cover").remove(0);
        assert_eq!(shown_hit(hit).trail, "Settings › Screen layout");
    }

    /// The music folder kept as the phone keeps it: from the home folder, no slash at either end.
    #[test]
    fn keeps_the_folder_as_the_phone_does() {
        let home = Path::new("/home/someone");
        assert_eq!(root_for(Path::new("/home/someone/Music/Jukebox"), home), "Music/Jukebox");
        assert_eq!(root_for(Path::new("/media/music"), home), "/media/music");
        assert_eq!(folder_shown(Path::new("/home/someone/Music"), home), "~/Music");
    }

    /// The notices read: the photographs' part, a line for each of the table's rows and the
    /// permission under it; nothing of what is to be done before a release.
    #[test]
    fn reads_the_notices() {
        let blocks = notices(NOTICES);
        assert!(!blocks.is_empty());
        assert!(blocks.iter().all(|block| !block.heading.starts_with("Before a release")));
        let pictures = &blocks[0];
        assert!(pictures.lines.iter().any(|line| line.title.contains("Orb Waves")), "a row for each picture");
        assert!(pictures.lines.iter().any(|line| line.text.contains("permission")));
    }
}
