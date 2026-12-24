//! A record's menu (the phone's AlbumMenu): the other button on a record, on its
//! wall or in its list in Albums. Its songs chosen, the record looked up as one, set aside or
//! brought back (upkeep::aside, `album` by the record's key), and the rest of it found
//! (album_rest).

use slint::ComponentHandle;

use crate::albums::Album;
use crate::{AppWindow, MenuItem, menu};

/// The menu of [album], at [at] in the window; [row]: where it stands on the wall, list or rack
/// ([list]: `wall`, `rack`) it was asked from, for its songs to be chosen there; None for no
/// Select.
pub fn open(window: &AppWindow, album: Album, row: Option<usize>, list: &'static str, at: (f32, f32)) {
    let said = crate::words::library().album_actions.clone();
    let aside = crate::db::open(&crate::settings::database())
        .map(|db| crate::upkeep::aside::rules(&db).has("album", &album.key))
        .unwrap_or(false);
    let item = |key: &str, said: &crate::words::Said, icon: &str| MenuItem {
        key: key.into(),
        label: said.label.as_str().into(),
        short: said.label.as_str().into(),
        icon: icon.into(),
        detail: said.hint.as_str().into(),
        ..MenuItem::default()
    };
    let mut entries = vec![
        item("rest", &said.rest, "disc"),
        item("lookUp", &said.look_up, "search"),
        if aside { item("bringBack", &said.bring_back, "brought-back") } else { item("setAside", &said.set_aside, "aside") },
    ];
    if row.is_some() {
        entries.insert(0, item("select", &said.select, "list-add"));
    }
    let detail = album.album_artist.clone().or_else(|| album.artist.clone()).unwrap_or_default();
    let weak = window.as_weak();
    let title = album.name.clone();
    menu::plain(window, &title, &detail, Vec::new(), entries, at, move |key| {
        let Some(window) = weak.upgrade() else { return };
        match key.as_str() {
            "select" => {
                if let Some(row) = row {
                    crate::selection::library::hold_songs(&window, list, row);
                }
            }
            "rest" => crate::album_rest::open(&window, &album),
            "lookUp" => {
                crate::lookup::look_up_album(&album);
            }
            "setAside" | "bringBack" => crate::upkeep::pages::set_album_aside(&window, &album.key, key == "setAside"),
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use slint::{ComponentHandle, Model};

    use crate::sections::View;
    use crate::{Library, PlainMenu};

    /// The other button on a record in Albums opens its menu: its name at the head, choosing its
    /// songs, looking it up, setting it aside; set aside, the next time it offers to bring it back.
    #[test]
    fn a_records_menu_sets_it_aside_and_brings_it_back() {
        let folder = tempfile::tempdir().unwrap();
        let (window, _sections) = crate::sections::zoom_tests::library(&folder, View::Albums, false);
        // Its answers heard, the database the test's own (settings::keep_in), never the real one.
        crate::menu::questions(&window);
        let read = || crate::db::open(&crate::settings::database()).map(|db| crate::upkeep::aside::rules(&db)).unwrap();
        assert_ne!(crate::settings::database(), crate::places::database(), "the test's own database");
        let menu = window.global::<PlainMenu>();
        let keys = || menu.get_entries().iter().map(|item| item.key.to_string()).collect::<Vec<_>>();
        window.global::<Library>().invoke_album_menu(0, 100., 100.);
        assert!(menu.get_open());
        assert!(!menu.get_title().is_empty(), "the record's name at its head");
        assert_eq!(keys(), ["select", "rest", "lookUp", "setAside"]);
        menu.set_open(false);
        menu.invoke_chose("setAside".into());
        assert_eq!(read().keys("album").count(), 1, "the record set aside");
        window.global::<Library>().invoke_album_menu(0, 100., 100.);
        assert_eq!(keys(), ["select", "rest", "lookUp", "bringBack"]);
        menu.set_open(false);
        menu.invoke_chose("bringBack".into());
        assert_eq!(read().keys("album").count(), 0, "brought back");
        // The record's own page: under its head Find the rest, then (after Look up) Set aside,
        // which sets it aside there and then says Bring back.
        let library = window.global::<Library>();
        library.invoke_open_wall(0);
        let links = || library.get_page_links().iter().map(|link| link.label.to_string()).collect::<Vec<_>>();
        assert_eq!(links().len(), 2);
        let set = links()[1].clone();
        library.invoke_page_link(1);
        assert_eq!(read().keys("album").count(), 1, "set aside from its page");
        assert_ne!(links()[1], set, "and the link says Bring back");
        library.invoke_page_link(1);
        assert_eq!(read().keys("album").count(), 0);
        assert!(!library.get_queue_said().is_empty());
    }
}
