//! The preview being heard now, whoever started it, and how to stop it (the phone's
//! useHeardPreview): a song of Discover's, or one being listened to from Search or a shared link
//! while it is fetched (the bar of what is playing went on naming the
//! song paused for it, as if nothing were heard). What the bar of what is playing stands aside
//! for (`Heard` in ui/heard.slint, the phone's PreviewBar).

use serde::Deserialize;
use slint::{ComponentHandle, Image};

use crate::{AppWindow, Heard};

#[derive(Deserialize, Default, Clone)]
struct PreviewWords {
    label: String,
    note: String,
    stop: String,
}

#[derive(Deserialize, Default, Clone)]
struct DiscoverWords {
    preview: PreviewWords,
}

/// Whose preview is heard: Discover's song (by its id), or a song listened to.
#[derive(Clone, Debug, PartialEq)]
enum Whose {
    Discover(String),
    Listen,
}

thread_local! {
    static WHOSE: std::cell::RefCell<Option<Whose>> = const { std::cell::RefCell::new(None) };
}

pub fn attach(window: &AppWindow) {
    window.global::<Heard>().on_stop(|| {
        match WHOSE.with(|whose| whose.borrow().clone()) {
            // A Discover song's tap on its row stops it, and the bar's is that tap.
            Some(Whose::Discover(id)) => crate::discover::engine::play(&id),
            Some(Whose::Listen) => crate::listen::stop_listen_preview(),
            None => {}
        }
    });
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            show(&window);
        }
    });
    show(window);
}

/// The bar shown for the preview heard now, or the bar of what is playing where none is.
pub fn show(window: &AppWindow) {
    let said = crate::words::part::<DiscoverWords>("discover").preview.clone();
    let discover = crate::discover::engine::heard_preview();
    let listened = crate::listen::listening().filter(|waiting| waiting.previewing);
    let (whose, title, artist, cover) = match (discover, listened) {
        (Some(preview), _) => (Whose::Discover(preview.id), preview.title, preview.artist, preview.cover_url),
        (None, Some(waiting)) => (Whose::Listen, waiting.title, waiting.artist, Some(waiting.cover)),
        (None, None) => {
            WHOSE.with(|whose| *whose.borrow_mut() = None);
            window.global::<Heard>().set_shown(false);
            return;
        }
    };
    WHOSE.with(|kept| *kept.borrow_mut() = Some(whose));
    let heard = window.global::<Heard>();
    heard.set_title(title.into());
    heard.set_artist(artist.into());
    heard.set_label(crate::words::format::upper(&said.label).into());
    heard.set_note(said.note.into());
    heard.set_stop_said(said.stop.into());
    heard.set_cover(cover.as_deref().and_then(picture).unwrap_or_default());
    heard.set_shown(true);
}

/// The picture at [address], where the app has it as a file: kept already by the queue or the
/// sleeves fetched ahead. Nothing is fetched for the bar.
fn picture(address: &str) -> Option<Image> {
    let kept = crate::covers::artwork::kept_in(&crate::places::artwork(), address)?;
    Image::load_from_path(&kept).ok()
}
