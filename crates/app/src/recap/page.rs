//! The Recap's page on the window (the phone's ReportViewer): opened from the Stats tab on the
//! period it shows, its cards made and drawn on a thread of its own, the one showing drawn at the
//! size the page shows it and handed to the page as that picture, the ones either side of it drawn
//! next so that paging is at once; Save writes the one showing out as a PNG of the size chosen
//! (`RECAP_SIZES`), square at its corners, where the system's own dialog says.
//!
//! For pictures of it: JUKEBOX_RECAP=<n> opens the recap of the period Stats shows at card n
//! (with JUKEBOX_TAB=2), JUKEBOX_RECAP_SAVE=<file.png> writes that card out as Save does (a folder:
//! every card, `card-00.png` on), and
//! JUKEBOX_RECAP_ASK=<n> lets no more than n songs be asked of Deezer by name, and no more than
//! n artists' photographs of MusicBrainz and Commons, in the run (0: only what is kept).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use super::draw::{self, Assets};
use super::photos::{self, Finding, Photo};
use super::pictures::{Shelf, assets_of, photo_image, photo_widths};
use super::read::{Recap as Made, recap};
use super::words::words;
use crate::library::{Cache, Track};
use crate::stats::clock::Calendar;
use crate::stats::period::{PeriodId, Which};
use crate::{AppWindow, Recap, Theme, db, places};

/// What the page asks of the thread that makes and draws the cards.
enum Ask {
    /// Make the recap of a period, as the theme's accent colours a grey field, and show card [at].
    Open { period: (PeriodId, Which, i64), accent: String, at: usize, asked: u64, height: u32 },
    /// Show card [at] of the recap made.
    Show { at: usize, asked: u64 },
    /// Draw the cards [height] pixels tall from now on, the one showing again.
    Room { height: u32, at: usize, asked: u64 },
    /// Write card [at] out as a picture to [to].
    Save { at: usize, to: PathBuf },
    /// Let the recap made go: the page is closed.
    Forget,
    /// An artist's photograph found for recap [asked], from the thread that looks them up.
    Photo { asked: u64, name: String, photo: Option<Photo> },
}

thread_local! {
    static PAGE: std::cell::RefCell<Page> = const { std::cell::RefCell::new(Page { asks: None, asked: 0, height: 0 }) };
}

struct Page {
    asks: Option<Sender<Ask>>,
    /// Recaps asked for so far: a card drawn for one overtaken by a later is let go.
    asked: u64,
    /// How tall the page shows a card, in the window's pixels.
    height: u32,
}

fn ask(window: &AppWindow, what: impl FnOnce(u64) -> Ask) {
    PAGE.with(|page| {
        let mut page = page.borrow_mut();
        if page.asks.is_none() {
            let (sender, receiver) = channel();
            let weak = window.as_weak();
            let back = sender.clone();
            std::thread::Builder::new().name("recap".into()).spawn(move || work(receiver, back, weak)).ok();
            page.asks = Some(sender);
        }
        let asked = page.asked;
        if let Some(asks) = &page.asks {
            let _ = asks.send(what(asked));
        }
    });
}

/// Whether the period Stats shows has a recap worth offering: its button shown or not.
pub fn offer(window: &AppWindow, worth: bool) {
    window.global::<Recap>().set_offered(worth);
}

/// Puts the page on [window]: its words, and what it does when it is opened, paged and saved.
pub fn attach(window: &AppWindow) {
    said(window);
    super::choosing::attach(window);
    let weak = window.as_weak();
    crate::words::when_changed(move || {
        if let Some(window) = weak.upgrade() {
            said(&window);
            // The cards' words are drawn into them: drawn again in the language chosen.
            if window.global::<Recap>().get_open() {
                open(&window, window.global::<Recap>().get_at().max(0) as usize);
            }
        }
    });
    let recap = window.global::<Recap>();
    let weak = window.as_weak();
    recap.on_show(move || {
        if let Some(window) = weak.upgrade() {
            open(&window, 0);
        }
    });
    let weak = window.as_weak();
    recap.on_close(move || {
        if let Some(window) = weak.upgrade() {
            let recap = window.global::<Recap>();
            super::choosing::put_away(&window);
            recap.set_open(false);
            recap.set_card(Image::default());
            PAGE.with(|page| page.borrow_mut().asked += 1);
            ask(&window, |_| Ask::Forget);
        }
    });
    let weak = window.as_weak();
    recap.on_go(move |to| {
        let Some(window) = weak.upgrade() else { return };
        let recap = window.global::<Recap>();
        let to = to.clamp(0, (recap.get_count() - 1).max(0));
        if to == recap.get_at() {
            return;
        }
        recap.set_at(to);
        recap.set_which_label(words().which(i64::from(to) + 1, i64::from(recap.get_count())).into());
        ask(&window, |asked| Ask::Show { at: to as usize, asked });
    });
    let weak = window.as_weak();
    recap.on_room(move |height| {
        let Some(window) = weak.upgrade() else { return };
        let pixels = (height * window.window().scale_factor()).round().max(0.0) as u32;
        let changed = PAGE.with(|page| std::mem::replace(&mut page.borrow_mut().height, pixels) != pixels);
        let recap = window.global::<Recap>();
        if changed && pixels > 0 && recap.get_open() {
            let at = recap.get_at().max(0) as usize;
            ask(&window, |asked| Ask::Room { height: pixels, at, asked });
        }
    });
    let weak = window.as_weak();
    recap.on_save(move || {
        let Some(window) = weak.upgrade() else { return };
        let recap = window.global::<Recap>();
        if recap.get_saving() || recap.get_count() == 0 {
            return;
        }
        recap.set_saving(true);
        let at = recap.get_at().max(0) as usize;
        let name = format!("jukebox-recap-{}.png", at + 1);
        let weak = window.as_weak();
        // The system's own dialog, on a thread of its own as the music folder's is.
        std::thread::spawn(move || {
            let chosen = rfd::FileDialog::new().set_file_name(&name).add_filter("PNG", &["png"]).save_file();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(window) = weak.upgrade() else { return };
                match chosen {
                    Some(to) => ask(&window, |_| Ask::Save { at, to }),
                    None => window.global::<Recap>().set_saving(false),
                }
            });
        });
    });
    // A picture of it: opened at card n.
    if let Some(at) = std::env::var("JUKEBOX_RECAP").ok().and_then(|n| n.parse::<usize>().ok()) {
        let weak = window.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
            if let Some(window) = weak.upgrade() {
                open(&window, at);
            }
        });
    }
}

/// The page's own words in the language in use.
fn said(window: &AppWindow) {
    let recap = window.global::<Recap>();
    let said = words();
    recap.set_label(said.recap.as_str().into());
    recap.set_open_label(said.open_recap.as_str().into());
    recap.set_save_label(said.save.as_str().into());
    recap.set_previous_label(crate::words::own("previousCard").into());
    recap.set_next_label(crate::words::own("nextCard").into());
}

#[cfg(test)]
thread_local! {
    /// How many times the recap was asked to be made again, for a test that makes none.
    pub static MADE_AGAIN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Makes the recap again on the card showing: its choices changed.
pub fn open_again(window: &AppWindow) {
    #[cfg(test)]
    {
        let _ = window;
        MADE_AGAIN.with(|again| again.set(again.get() + 1));
    }
    #[cfg(not(test))]
    if window.global::<Recap>().get_open() {
        open(window, window.global::<Recap>().get_at().max(0) as usize);
    }
}

/// Opens the recap of the period Stats shows, at card [at].
fn open(window: &AppWindow, at: usize) {
    let Some(period) = crate::stats::chosen() else { return };
    let accent = window.global::<Theme>().get_accent();
    let accent = format!("#{:02x}{:02x}{:02x}", accent.red(), accent.green(), accent.blue());
    let recap = window.global::<Recap>();
    recap.set_open(true);
    PAGE.with(|page| page.borrow_mut().asked += 1);
    // Until the page has said how tall it shows a card (`Room`, once it is laid out), the window's
    // height, which no card is taller than: drawn the size they are written out, 1080 by 1920, the
    // card and both its neighbours were thrown away a moment later (forty megabytes held
    // after).
    let height = PAGE.with(|page| page.borrow().height);
    let height = if height > 0 { height } else { window.window().size().height };
    ask(window, |asked| Ask::Open { period, accent, at, asked, height });
}

/// A recap made and what its cards are drawn with, on the thread that draws them.
struct Ready {
    made: Made,
    assets: Assets,
    /// The recap asked for that this is, and the card showing of it, for a photograph that comes.
    asked: u64,
    at: usize,
    /// How tall the cards are drawn for the page, in pixels.
    height: u32,
    /// Cards drawn already, by their place: the one showing and those either side.
    drawn: HashMap<usize, (Vec<u8>, u32, u32)>,
}

/// The thread that makes the recap and draws its cards: one ask at a time, the latest kept where
/// several are waiting (a card paged past is not drawn).
fn work(asks: Receiver<Ask>, back: Sender<Ask>, weak: slint::Weak<AppWindow>) {
    let mut ready: Option<Ready> = None;
    let mut may_ask = std::env::var("JUKEBOX_RECAP_ASK").ok().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
    while let Ok(mut next) = asks.recv() {
        // Only the latest of what is waiting, but never a save, a recap to make or a photograph
        // passed over (the page's height follows a recap asked for, and would find none made).
        while let Ok(later) = asks.try_recv() {
            if matches!(next, Ask::Save { .. } | Ask::Open { .. } | Ask::Photo { .. }) {
                handle(next, &mut ready, &weak, &back, &mut may_ask);
            }
            next = later;
        }
        handle(next, &mut ready, &weak, &back, &mut may_ask);
    }
}

fn handle(ask: Ask, ready: &mut Option<Ready>, weak: &slint::Weak<AppWindow>, back: &Sender<Ask>, may_ask: &mut usize) {
    match ask {
        Ask::Open { period, accent, at, asked, height } => {
            *ready = make(period, &accent, may_ask);
            crate::memory::give_back();
            let Some(made) = ready.as_mut() else { return };
            made.height = height;
            made.asked = asked;
            look_for_photos(made, back, may_ask);
            let shape = {
                let (w, h) = made.made.look.size.pixels();
                h as f32 / w as f32
            };
            let count = made.made.cards.len();
            let at = at.min(count.saturating_sub(1));
            made.at = at;
            let stamp_count = count as i32;
            let weak_count = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(window) = weak_count.upgrade() else { return };
                let recap = window.global::<Recap>();
                recap.set_shape(shape);
                recap.set_count(stamp_count);
                recap.set_at(at as i32);
                recap.set_which_label(words().which(at as i64 + 1, i64::from(stamp_count)).into());
            });
            show(ready, at, asked, weak);
            // A picture of it written out, as Save writes it; into a folder, every card.
            if let Ok(to) = std::env::var("JUKEBOX_RECAP_SAVE") {
                let to = PathBuf::from(to);
                if to.is_dir() {
                    for card in 0..count {
                        save(ready, card, &to.join(format!("card-{card:02}.png")), weak);
                    }
                } else {
                    save(ready, at, &to, weak);
                }
            }
        }
        Ask::Show { at, asked } => {
            if let Some(made) = ready.as_mut() {
                made.at = at;
            }
            show(ready, at, asked, weak);
        }
        Ask::Room { height, at, asked } => {
            if let Some(made) = ready.as_mut() {
                made.height = height;
                made.at = at;
                made.drawn.clear();
            }
            show(ready, at, asked, weak);
        }
        Ask::Save { at, to } => save(ready, at, &to, weak),
        Ask::Forget => {
            *ready = None;
            crate::memory::give_back();
        }
        Ask::Photo { asked, name, photo } => {
            let Some(made) = ready.as_mut().filter(|made| made.asked == asked) else { return };
            let Some(photo) = photo else { return };
            let Some(image) = photo_widths(&made.made.cards).get(&name).and_then(|&side| photo_image(&photo.path, side)) else { return };
            made.assets.photos.insert(name.clone(), image);
            made.assets.photo_terms.insert(name.clone(), photo);
            // Drawn again where it is: the card showing at once, its neighbours after it.
            made.drawn.clear();
            let at = made.at;
            show(ready, at, asked, weak);
        }
    }
}

/// The artists the recap draws by a photograph, each as it is known: what is kept now, on the
/// cards as they are first drawn; the rest looked up one after another on a thread of their own
/// (MusicBrainz's pace is one clock, and five at once would all read it before any moved it on),
/// each sent back as it lands, so that a row shows its cover until its photograph comes and never
/// a blank. None where the recap is set to draw covers.
fn look_for_photos(made: &mut Ready, back: &Sender<Ask>, may_ask: &mut usize) {
    if !made.made.photos {
        return;
    }
    let Ok(shared) = db::open(&places::database()) else { return };
    let widths = photo_widths(&made.made.cards);
    let mut wanted = Vec::new();
    for name in photos::named(&made.made.cards) {
        match photos::photo_for(&shared, &name, None) {
            Some(photo) => {
                if let Some(image) = widths.get(&name).and_then(|&side| photo_image(&photo.path, side)) {
                    made.assets.photos.insert(name.clone(), image);
                    made.assets.photo_terms.insert(name, photo);
                }
            }
            // Not known yet, where artists may be asked about.
            None if photos::read(&shared, &name).is_none() && *may_ask > 0 => {
                *may_ask -= 1;
                wanted.push(name);
            }
            None => {}
        }
    }
    if wanted.is_empty() {
        return;
    }
    let (back, asked) = (back.clone(), made.asked);
    std::thread::Builder::new()
        .name("recap-photos".into())
        .spawn(move || {
            let Ok(shared) = db::open(&places::database()) else { return };
            let lookup = |name: &str| crate::details::artist_photo::look_up(name);
            let keep = |url: &str| crate::covers::artwork::download(url);
            let finding = Finding { lookup: &lookup, keep: &keep, now_ms: crate::details::now_ms() };
            for name in wanted {
                let photo = photos::photo_for(&shared, &name, Some(&finding));
                // The page closed or another recap asked for: the rest is not wanted.
                if back.send(Ask::Photo { asked, name, photo }).is_err() {
                    return;
                }
            }
        })
        .ok();
}

/// Makes the recap of [period]: its cards, and the pictures and colours they are drawn with.
fn make(period: (PeriodId, Which, i64), accent: &str, may_ask: &mut usize) -> Option<Ready> {
    let shared = db::open(&places::database()).ok()?;
    let tracks: Vec<Track> = Cache::open(&places::library_cache()).and_then(|cache| cache.tracks()).unwrap_or_default();
    let root = places::root(&shared);
    let made = recap(&shared, &Calendar::here(), period, &tracks, &root, accent)
        .map_err(|error| eprintln!("the recap could not be read: {error}"))
        .ok()?;
    let shelf = Shelf::new(&tracks, places::music(&shared), crate::playing::cache_folder());
    let assets = assets_of(&made.cards, &made.names, &shelf, may_ask, made.look.backdrop == "blurred");
    Some(Ready { made, assets, asked: 0, at: 0, height: 0, drawn: HashMap::new() })
}

/// Card [at] drawn at the size the page shows it, rounded as the card on the page is: the same
/// design as the one written out, every length a share of the card (its unit), and not the
/// picture written out made smaller, which would hold some tens of megabytes for each card and
/// thin its hairlines out as it was shrunk.
fn drawn(ready: &mut Ready, at: usize) -> Option<(Vec<u8>, u32, u32)> {
    if let Some(done) = ready.drawn.get(&at) {
        return Some(done.clone());
    }
    let card = ready.made.cards.get(at)?;
    let (whole_w, whole_h) = ready.made.look.size.pixels();
    // Until the page has said how tall, the size it is written out.
    let h = if ready.height > 0 { ready.height.min(whole_h) } else { whole_h };
    let w = ((h as f32) * whole_w as f32 / whole_h as f32).round().max(1.0) as u32;
    let pixels = draw::picture(card, &ready.made.look, &ready.made.stamp, &ready.made.stripes, &ready.assets, w, h, false)?;
    // The one showing and those either side kept, the rest let go.
    ready.drawn.retain(|&kept, _| kept.abs_diff(at) <= 1);
    ready.drawn.insert(at, (pixels.clone(), w, h));
    Some((pixels, w, h))
}

/// Shows card [at], then draws the ones either side of it.
fn show(ready: &mut Option<Ready>, at: usize, asked: u64, weak: &slint::Weak<AppWindow>) {
    let Some(ready) = ready.as_mut() else { return };
    let Some((pixels, w, h)) = drawn(ready, at) else { return };
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(window) = weak.upgrade() else { return };
        // Still the recap and the card asked for.
        let current = PAGE.with(|page| page.borrow().asked) == asked;
        let recap = window.global::<Recap>();
        if !current || recap.get_at() != at as i32 {
            return;
        }
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&pixels, w, h);
        recap.set_card(Image::from_rgba8_premultiplied(buffer));
    });
    for near in [at + 1, at.wrapping_sub(1)] {
        if near < ready.made.cards.len() {
            let _ = drawn(ready, near);
        }
    }
    // The covers Skia decoded to draw them (its own cache, up to 32 MB) let go: the cards either
    // side are drawn already, and the next card asked for is drawn while this one is looked at.
    skia_safe::graphics::purge_resource_cache();
}

/// Writes card [at] out to [to] as a PNG, square at its corners, and says how that went.
fn save(ready: &mut Option<Ready>, at: usize, to: &std::path::Path, weak: &slint::Weak<AppWindow>) {
    let written = ready.as_ref().and_then(|ready| {
        let card = ready.made.cards.get(at)?;
        let (w, h) = ready.made.look.size.pixels();
        let pixels = draw::picture(card, &ready.made.look, &ready.made.stamp, &ready.made.stripes, &ready.assets, w, h, true)?;
        // Square at its corners and opaque all over: the premultiplied pixels are the pixels.
        let picture = image::RgbaImage::from_raw(w, h, pixels)?;
        picture.save_with_format(to, image::ImageFormat::Png).ok()
    });
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(window) = weak.upgrade() else { return };
        window.global::<Recap>().set_saving(false);
        let ok = written.is_some();
        crate::notice::tell(&window, &crate::words::own(if ok { "recapSaved" } else { "recapNotSaved" }), !ok);
    });
}
