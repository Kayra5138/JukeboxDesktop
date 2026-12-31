//! Settings › Sync › a phone › Songs only on the phone (docs/sync-protocol.md §8.1; the phone's
//! page of the same): the phone asked for its songs as the page opens, what is
//! here left out by the logic; the rest in groups by their folder on the page of cards
//! (GroupedCardListPage), each ticked or a folder at once (`Choosing`); Fetch in the bar along
//! the foot, one file at a time, how far it has come said there; once all have come, the page
//! asks again, and what came is gone from it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{SERVER, Server, own};
use crate::upkeep::choosing::Choosing;
use crate::{AppWindow, ButtonKind, CardAction, CardGroupData, CardRowData, CheckShape, FootBarData, SyncPage};
use jukebox_logic::sync::server::Fetching;
use jukebox_logic::sync::transfer::Offered;

/// What the page holds between one press and the next.
#[derive(Default)]
struct State {
    /// The phone whose songs these are, and its name.
    peer: String,
    name: String,
    /// Its songs not here, in the order of their paths; none yet while asked for.
    songs: Option<Vec<Offered>>,
    /// Asked for when the phone was not connected.
    away: bool,
    open: HashSet<String>,
    choosing: Choosing,
    fetching: Option<Fetching>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with_state<T>(work: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| work(&mut state.borrow_mut()))
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// The folder a song is in within the library, its groups' key: empty at the top.
fn folder_of(song: &Offered) -> &str {
    song.path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The key of the one group the tapes are in, whatever their folders (§8.1, "Tapes"): no
/// folder's name.
const TAPES: &str = "\u{1}tapes";

/// The songs by folder, in the order of their paths: each folder and its songs, the library's own
/// first; the tapes (said so, or under a tapes folder) in one group of their own, last. A folder's
/// songs are not always together in that order: the names of folders in it come between them.
fn groups_of(songs: &[Offered]) -> Vec<(String, Vec<&Offered>)> {
    let mut groups: Vec<(String, Vec<&Offered>)> = Vec::new();
    let mut tapes: Vec<&Offered> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for song in songs {
        if song.is_tape() {
            tapes.push(song);
            continue;
        }
        let folder = folder_of(song);
        match at.get(folder) {
            Some(&at) => groups[at].1.push(song),
            None => {
                at.insert(folder, groups.len());
                groups.push((folder.to_string(), vec![song]));
            }
        }
    }
    // The rest stay in their order.
    groups.sort_by_key(|(folder, _)| !folder.is_empty());
    if !tapes.is_empty() {
        groups.push((TAPES.to_string(), tapes));
    }
    groups
}

/// How many songs and how much: `Songs: 12, 84.3 MB in all`.
fn count_said(count: usize, bytes: u64) -> String {
    crate::words::put(
        &own("syncSongsCount"),
        &[("count", &crate::words::format::number(count as f64)), ("size", &crate::upkeep::pages::size_said(bytes as f64))],
    )
}

fn action(label: String, kind: ButtonKind, disabled: bool, busy: bool) -> CardAction {
    CardAction { label: label.into(), kind, disabled, busy }
}

/// The page as it stands.
pub fn shown(window: &AppWindow) {
    let page = window.global::<SyncPage>();
    with_state(|state| {
        let songs = state.songs.clone().unwrap_or_default();
        let keys: Vec<String> = songs.iter().map(|song| song.sid.clone()).collect();
        state.choosing.keep_to(&keys);
        let groups: Vec<CardGroupData> = groups_of(&songs)
            .into_iter()
            .map(|(folder, held)| {
                let ids: Vec<String> = held.iter().map(|song| song.sid.clone()).collect();
                let all = ids.iter().all(|id| state.choosing.has(id));
                let some = !all && ids.iter().any(|id| state.choosing.has(id));
                let title = match folder.as_str() {
                    "" => own("syncSongsTop"),
                    TAPES => own("syncSongsTapes"),
                    _ => folder.clone(),
                };
                let open = state.open.contains(&folder);
                let rows: Vec<CardRowData> = if !open {
                    Vec::new()
                } else {
                    held.iter()
                        .map(|song| {
                            // A tape is told by its folder, its group being all of them.
                            let under = Some(folder_of(song)).filter(|folder| song.is_tape() && !folder.is_empty()).map(String::from);
                            let under = under
                                .or_else(|| song.artist.clone().filter(|a| !a.is_empty()))
                                .unwrap_or_else(|| own("syncSongsNoArtist"));
                            CardRowData {
                                title: song.title.as_str().into(),
                                subtitle: format!("{under} · {}", crate::upkeep::pages::size_said(song.size as f64)).into(),
                                choice: true,
                                on: state.choosing.has(&song.sid),
                                shape: CheckShape::Box,
                                pressable: state.fetching.is_none(),
                                ..Default::default()
                            }
                        })
                        .collect()
                };
                CardGroupData {
                    subtitle: count_said(held.len(), held.iter().map(|song| song.size).sum()).into(),
                    open,
                    check: state.fetching.is_none(),
                    on: all,
                    mixed: some,
                    check_said: crate::words::put(&own("syncSongsTickFolder"), &[("folder", &title)]).into(),
                    title: title.into(),
                    rows: model(rows),
                }
            })
            .collect();
        let ticked: Vec<&Offered> = songs.iter().filter(|song| state.choosing.has(&song.sid)).collect();
        let foot = match &state.fetching {
            Some(fetching) => {
                let at = (fetching.done + fetching.failed + 1).min(fetching.total.max(1));
                let share = if fetching.bytes_total > 0 { fetching.bytes as f64 / fetching.bytes_total as f64 } else { 0. };
                let text = crate::words::put(
                    &own("syncFetching"),
                    &[
                        ("at", &crate::words::format::number(at as f64)),
                        ("total", &crate::words::format::number(fetching.total as f64)),
                        ("title", fetching.coming.as_ref().map_or("", |song| song.title.as_str())),
                        ("percent", &crate::words::format::percent((share * 100.).floor().min(100.))),
                    ],
                );
                FootBarData { text: text.into(), note: "".into(), actions: model(vec![action(own("syncFetchStop"), ButtonKind::Secondary, false, false)]) }
            }
            None => FootBarData {
                text: count_said(ticked.len(), ticked.iter().map(|song| song.size).sum()).into(),
                note: "".into(),
                actions: model(vec![
                    action(own("syncSongsClear"), ButtonKind::Secondary, false, false),
                    action(own("syncFetch"), ButtonKind::Primary, ticked.is_empty(), false),
                ]),
            },
        };
        let note = match &state.songs {
            Some(songs) if !songs.is_empty() => format!(
                "{}\n{}",
                crate::words::put(&own("syncSongsNote"), &[("name", &state.name)]),
                count_said(songs.len(), songs.iter().map(|song| song.size).sum())
            ),
            _ => crate::words::put(&own("syncSongsNote"), &[("name", &state.name)]),
        };
        page.set_songs_note(note.into());
        page.set_songs_empty(own(if state.away { "syncSongsAway" } else { "syncSongsNone" }).into());
        page.set_songs_loading(state.songs.is_none() && !state.away);
        crate::models::put_cards(page.get_songs_groups(), groups, |groups| page.set_songs_groups(groups));
        page.set_songs_foot(crate::models::kept(page.get_songs_foot(), foot));
        page.set_songs_footed(state.fetching.is_some() || !ticked.is_empty());
    });
}

/// The phone's songs asked for again: the page waits for them.
fn ask(window: &AppWindow) {
    let peer = with_state(|state| {
        state.songs = None;
        state.away = false;
        state.peer.clone()
    });
    let asked = SERVER.with(|server| server.borrow().as_ref().is_some_and(|server| server.ask_songs(&peer)));
    with_state(|state| state.away = !asked);
    shown(window);
}

/// The page opened for phone [peer]: its songs asked for.
pub fn open(window: &AppWindow, peer: &str) {
    let name = SERVER
        .with(|server| server.borrow().as_ref().map(Server::status))
        .and_then(|status| status.peers.into_iter().find(|p| p.id == peer).map(|p| p.name))
        .unwrap_or_default();
    with_state(|state| {
        if state.peer != peer {
            *state = State { peer: peer.to_string(), ..State::default() };
        }
        state.name = name;
    });
    ask(window);
}

/// The phone's songs that are not here, as the logic found them; none where it could not tell.
pub fn offered(window: &AppWindow, peer: &str, songs: Option<Vec<Offered>>) {
    let ours = with_state(|state| {
        if state.peer != peer {
            return false;
        }
        state.away = songs.is_none();
        state.songs = Some(songs.unwrap_or_default());
        true
    });
    if ours {
        shown(window);
    }
}

/// How fetching goes: said along the foot; once it has ended, how it went told and the songs
/// asked for again, what came gone from them.
pub fn fetching(window: &AppWindow, fetching: Fetching) {
    let ours = with_state(|state| state.peer == fetching.peer);
    // Songs brought by themselves (§8.2b) are told wherever the window is.
    if fetching.auto && fetching.ended && !fetching.dropped && fetching.done > 0 {
        let done = crate::words::format::number(fetching.done as f64);
        // One song said as one, not "1 songs".
        let said = if fetching.done == 1 { own("syncBroughtOne") } else { crate::words::put(&own("syncBrought"), &[("done", &done)]) };
        crate::notice::tell(window, &said, false);
    }
    if !ours {
        return;
    }
    if !fetching.ended {
        with_state(|state| state.fetching = Some(fetching));
        shown(window);
        return;
    }
    with_state(|state| state.fetching = None);
    let number = |n: usize| crate::words::format::number(n as f64);
    if fetching.auto {
        // Told above; a failed one is left to the page, as it was.
    } else if fetching.dropped {
        crate::notice::tell(window, &own("syncFetchAway"), true);
    } else if fetching.failed > 0 {
        crate::notice::tell(window, &crate::words::put(&own("syncFetchFailed"), &[("done", &number(fetching.done)), ("failed", &number(fetching.failed))]), true);
    } else if fetching.done > 0 {
        crate::notice::tell(window, &crate::words::put(&own("syncFetched"), &[("done", &number(fetching.done))]), false);
    }
    if fetching.dropped {
        shown(window);
    } else {
        with_state(|state| state.choosing.clear());
        ask(window);
    }
}

/// JUKEBOX_SYNC_SONGS=<n> fills the page with [n] made-up songs of a phone, the first folder
/// open and two ticked, for a picture of it (with JUKEBOX_SETTINGS=sync-songs); and
/// JUKEBOX_SYNC_FETCHING=1 as if they were coming.
fn for_a_picture(window: &AppWindow) {
    let Some(count) = std::env::var("JUKEBOX_SYNC_SONGS").ok().and_then(|n| n.parse::<usize>().ok()) else { return };
    let folders = ["Jazz/Live", "Road", "Rock"];
    let mut songs: Vec<Offered> = (0..count)
        .map(|n| Offered {
            sid: format!("picture-{n}"),
            path: format!("{}/Song {n:02}.mp3", folders[n % folders.len()]),
            size: 3_000_000 + n as u64 * 250_000,
            dur_s: 180 + n as i64,
            title: format!("Song {n:02}"),
            artist: (n % 4 != 3).then(|| "Phone Band".to_string()),
            album: None,
            cover_hash: None,
            tape: false,
        })
        .collect();
    songs.sort_by(|a, b| a.path.cmp(&b.path));
    let fetching = std::env::var_os("JUKEBOX_SYNC_FETCHING").is_some().then(|| Fetching {
        peer: "picture".into(),
        done: 1,
        total: 2,
        bytes: 4_000_000,
        bytes_total: 6_250_000,
        coming: songs.get(1).cloned(),
        ..Fetching::default()
    });
    with_state(|state| {
        *state = State { peer: "picture".into(), name: "Pixel".into(), fetching, ..State::default() };
        if let Some(first) = songs.first() {
            state.open.insert(folder_of(first).to_string());
        }
        let ticked: Vec<String> = songs.iter().take(2).map(|song| song.sid.clone()).collect();
        state.choosing.set(&ticked, true);
        state.songs = Some(songs);
    });
    shown(window);
}

/// Wires the page's presses.
pub fn attach(window: &AppWindow) {
    for_a_picture(window);
    let page = window.global::<SyncPage>();
    let weak = window.as_weak();
    page.on_open_songs(move |peer| {
        if let Some(window) = weak.upgrade() {
            open(&window, &peer);
        }
    });
    let weak = window.as_weak();
    page.on_songs_group(move |at| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            let songs = state.songs.clone().unwrap_or_default();
            if let Some((folder, _)) = groups_of(&songs).into_iter().nth(at.max(0) as usize)
                && !state.open.remove(&folder)
            {
                state.open.insert(folder);
            }
        });
        shown(&window);
    });
    let weak = window.as_weak();
    page.on_songs_group_check(move |at| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            let songs = state.songs.clone().unwrap_or_default();
            if let Some((_, held)) = groups_of(&songs).into_iter().nth(at.max(0) as usize) {
                let ids: Vec<String> = held.iter().map(|song| song.sid.clone()).collect();
                let all = ids.iter().all(|id| state.choosing.has(id));
                state.choosing.set(&ids, !all);
            }
        });
        shown(&window);
    });
    let weak = window.as_weak();
    page.on_songs_row(move |at, row| {
        let Some(window) = weak.upgrade() else { return };
        with_state(|state| {
            let songs = state.songs.clone().unwrap_or_default();
            if let Some(song) = groups_of(&songs).into_iter().nth(at.max(0) as usize).and_then(|(_, held)| held.get(row.max(0) as usize).copied()) {
                state.choosing.toggle(&song.sid);
            }
        });
        shown(&window);
    });
    let weak = window.as_weak();
    page.on_songs_foot_pressed(move |at| {
        let Some(window) = weak.upgrade() else { return };
        let (peer, fetching) = with_state(|state| (state.peer.clone(), state.fetching.is_some()));
        if fetching {
            SERVER.with(|server| server.borrow().as_ref().map(|server| server.stop_fetching(&peer)));
            return;
        }
        if at == 0 {
            with_state(|state| state.choosing.clear());
            shown(&window);
            return;
        }
        let ticked: Vec<Offered> = with_state(|state| {
            state.songs.iter().flatten().filter(|song| state.choosing.has(&song.sid)).cloned().collect()
        });
        if ticked.is_empty() {
            return;
        }
        let total = ticked.len();
        let bytes_total = ticked.iter().map(|song| song.size).sum();
        let sent = SERVER.with(|server| server.borrow().as_ref().is_some_and(|server| server.fetch(&peer, ticked)));
        if sent {
            with_state(|state| state.fetching = Some(Fetching { peer: peer.clone(), total, bytes_total, ..Fetching::default() }));
        } else {
            crate::notice::tell(&window, &own("syncFetchAway"), true);
        }
        shown(&window);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(path: &str, tape: bool) -> Offered {
        Offered { sid: path.into(), path: path.into(), size: 1, dur_s: 1, title: path.into(), artist: None, album: None, cover_hash: None, tape }
    }

    /// The tapes in one group, last: said so, or under a tapes folder by any of its names.
    #[test]
    fn the_tapes_are_one_group_at_the_end() {
        let songs = [
            offered("Kasetler/Book/1.mp3", false),
            offered("Rock/a.mp3", false),
            offered("Stories/b.mp3", true),
            offered("Tapes/Show/2.mp3", false),
            offered("Zed/c.mp3", false),
            offered("top.mp3", false),
        ];
        let groups: Vec<(String, Vec<&str>)> =
            groups_of(&songs).into_iter().map(|(key, held)| (key, held.iter().map(|song| song.path.as_str()).collect())).collect();
        assert_eq!(
            groups,
            [
                ("".to_string(), vec!["top.mp3"]),
                ("Rock".to_string(), vec!["Rock/a.mp3"]),
                ("Zed".to_string(), vec!["Zed/c.mp3"]),
                (TAPES.to_string(), vec!["Kasetler/Book/1.mp3", "Stories/b.mp3", "Tapes/Show/2.mp3"]),
            ]
        );
    }

    /// A folder is one group wherever its songs come in the order of their paths, folders of
    /// its own or others' names between them; the library's own folder first, as on the phone.
    #[test]
    fn a_folder_is_one_group() {
        let songs = [
            offered("Abba.mp3", false),
            offered("Jazz/a.mp3", false),
            offered("Jazz/Live/b.mp3", false),
            offered("Jazz/z.mp3", false),
            offered("Kiss.mp3", false),
            offered("Rock/c.mp3", false),
            offered("Toto.mp3", false),
        ];
        let groups = groups_of(&songs);
        let keys: Vec<(&str, usize)> = groups.iter().map(|(key, held)| (key.as_str(), held.len())).collect();
        assert_eq!(keys, [("", 3), ("Jazz", 2), ("Jazz/Live", 1), ("Rock", 1)]);
    }

    /// Ticking a song or a folder leaves the page scrolled to where it was, a folder open above
    /// it or not, and the rows under the pointer the same ones.
    #[test]
    fn ticking_leaves_the_page_where_it_is() {
        use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
        use slint::platform::{PointerEventButton, WindowEvent};
        use slint::{LogicalPosition, Model};

        i_slint_backend_testing::init_no_event_loop();
        let folder = tempfile::tempdir().unwrap();
        crate::settings::keep_in(&folder.path().join("jukebox.db"));
        let window = AppWindow::new().unwrap();
        crate::words::show(&window);
        attach(&window);
        let songs: Vec<Offered> =
            (0..30).flat_map(|f| (0..4).map(move |n| format!("Folder {f:02}/Song {f:02}-{n}"))).map(|path| offered(&path, false)).collect();
        with_state(|state| {
            *state = State { peer: "phone".into(), name: "Phone".into(), songs: Some(songs), ..State::default() };
            state.open = ["Folder 01", "Folder 05", "Folder 06"].map(String::from).into();
        });
        shown(&window);
        window.set_tab(3);
        window.global::<crate::Settings>().set_page("sync-songs".into());
        crate::columns::page_size(&window, 1200., 800.);
        window.show().unwrap();

        let song = |n: usize| -> ElementHandle {
            let label = format!("Folder 06/Song 06-{n}");
            ElementQuery::from_root(&window)
                .match_accessible_role(AccessibleRole::Button)
                .match_predicate(move |e| e.accessible_label().is_some_and(|said| said.contains(&label)))
                .find_first()
                .unwrap_or_else(|| panic!("song {n} is not on the page"))
        };
        for _ in 0..40 {
            window.window().dispatch_event(WindowEvent::PointerScrolled { position: LogicalPosition::new(600., 400.), delta_x: 0., delta_y: -30. });
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(50));
            let found = ElementQuery::from_root(&window)
                .match_accessible_role(AccessibleRole::Button)
                .match_predicate(|e| e.accessible_label().is_some_and(|said| said.contains("Song 06-3")))
                .find_first();
            if found.is_some_and(|e| e.absolute_position().y < 500.) {
                break;
            }
        }
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(600));
        let was = song(2).absolute_position();
        assert!(was.y > 0. && was.y < 700., "on the page: {}", was.y);
        let rows = window.global::<SyncPage>().get_songs_groups();
        for n in [2, 3, 2] {
            song(n).mock_single_click(PointerEventButton::Left);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
            assert_eq!(song(2).absolute_position(), was, "the page moved as song {n} was ticked");
        }
        assert_eq!(with_state(|state| state.choosing.count()), 1);
        // How far fetching has come is said without the page moving either.
        let coming = Fetching { peer: "phone".into(), total: 1, bytes: 1, bytes_total: 2, ..Fetching::default() };
        fetching(&window, coming);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        let found = window.global::<SyncPage>().get_songs_groups();
        assert!(found == rows, "the same list");
        assert!(found.row_data(6).unwrap().rows == rows.row_data(6).unwrap().rows, "and the same rows in it");
    }
}
