//! A song shared, the window's side: the ways asked on a card where there is more than one, and
//! what came of it said (links, codes and the clipboard are jukebox_logic's share).

pub mod page;

use serde::Deserialize;
use slint::ComponentHandle;

use crate::library::{self, Track};
use crate::{AppWindow, menu, notice};
pub use jukebox_logic::share::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    title: String,
    link: String,
    link_detail: String,
}

/// [tracks] shared (useShare): the one way there is at once, or the ways asked on a card of their
/// own where there is more than one.
pub fn share(window: &AppWindow, tracks: Vec<Track>) {
    let root = db_root();
    let ways = ways(&tracks, |track| library::is_tape(&track.folder, &root));
    match ways.as_slice() {
        [] => {}
        [way] => go(window, &tracks, *way),
        _ => {
            let words: std::sync::Arc<Words> = crate::words::part("share");
            let said = |way: Way| match way {
                Way::Link => (words.link.clone(), words.link_detail.clone()),
                Way::File => (crate::words::own("showFile"), crate::words::own("showFileDetail")),
            };
            let options: Vec<(String, String)> = ways.iter().map(|&way| said(way)).collect();
            let weak = window.as_weak();
            menu::choose(window, &words.title, "", &options, usize::MAX, move |at| {
                if let (Some(window), Some(&way)) = (weak.upgrade(), ways.get(at)) {
                    go(&window, &tracks, way);
                }
            });
        }
    }
}

/// [tracks] gone [way]: the link copied, or the file shown in its folder.
fn go(window: &AppWindow, tracks: &[Track], way: Way) {
    let Some(track) = tracks.first() else { return };
    match way {
        Way::Link => {
            let copied = copy(&message_for(&shared_song_of(track)));
            notice::tell(window, &crate::words::own(if copied { "linkCopied" } else { "notCopied" }), !copied);
        }
        Way::File => show_files(tracks.iter().map(|track| track.path.clone()).filter(|path| path.is_file()).collect()),
    }
}

