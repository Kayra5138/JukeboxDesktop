//! A picture of somebody's own, chosen in the system's own dialog (`rfd`: the XDG portal on
//! Linux) where the phone opens its gallery (`pickImageAsync`), and kept in the app's artwork
//! folder as the phone keeps one (`covers::picked::adopt`). For every place a picture is chosen:
//! a list's own picture, a song's cover on its details, one cover for songs chosen together.
//! And a small text file, where the phone opens its picker for one (`pickTextFileAsync`): a
//! headphone correction saved from AutoEQ.

use std::path::PathBuf;

use slint::ComponentHandle;

use crate::{AppWindow, places};

/// Asks for a picture, then hands [then] its `file://` address in the app's artwork folder, or
/// None where what was chosen would not read as a picture; backing out of the dialog is nothing
/// asked, and [then] is not called. The dialog waits on a thread of its own, the window not.
pub fn picture(window: &AppWindow, then: impl FnOnce(&AppWindow, Option<String>) + Send + 'static) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let start = places::home().join("Pictures");
        let chosen: Option<PathBuf> = rfd::FileDialog::new()
            .set_directory(if start.is_dir() { start } else { places::home() })
            // A filter with a name: the portal (KDE's) turned down one named "" and showed no
            // dialog at all, so nothing happened when the button was pressed.
            .add_filter(crate::words::own("pictureFiles"), crate::covers::picked::KINDS)
            .pick_file();
        let Some(chosen) = chosen else { return };
        let kept = crate::covers::picked::adopt(&chosen, &places::artwork());
        let _ = weak.upgrade_in_event_loop(move |window| then(&window, kept));
    });
}

/// The most of a text file that is read (TextDocument.kt LIMIT): more than any file of settings
/// will be, little enough that a film chosen by mistake is turned away rather than read.
const TEXT_LIMIT: u64 = 256 * 1024;

/// Asks for a text file, then hands [then] its text (as UTF-8, what is not read as a mark in its
/// place, as the phone's String(bytes, UTF_8) does) and its name; Err where it could not be read
/// or is too large. Backing out of the dialog is nothing asked. Where to look first: Downloads,
/// where a file saved from AutoEQ's pages goes.
pub fn text(window: &AppWindow, then: impl FnOnce(&AppWindow, Result<(String, String), ()>) + Send + 'static) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let start = places::home().join("Downloads");
        let chosen: Option<PathBuf> = rfd::FileDialog::new().set_directory(if start.is_dir() { start } else { places::home() }).pick_file();
        let Some(chosen) = chosen else { return };
        let read = read_text(&chosen);
        let _ = weak.upgrade_in_event_loop(move |window| then(&window, read));
    });
}

/// [path]'s text and name, as [text] hands them.
fn read_text(path: &std::path::Path) -> Result<(String, String), ()> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|file| file.take(TEXT_LIMIT + 1).read_to_end(&mut bytes)).map_err(|_| ())?;
    if bytes.len() as u64 > TEXT_LIMIT {
        return Err(());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((String::from_utf8_lossy(&bytes).into_owned(), name))
}
