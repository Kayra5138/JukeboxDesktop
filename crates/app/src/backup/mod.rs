//! Your data's export and import, the window's side: the system's dialog, the question asked
//! before a backup is brought in, and what came of it said under the card (the backup itself is
//! jukebox_logic's backup).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use slint::ComponentHandle;

use crate::AppWindow;
pub use jukebox_logic::backup::*;

/// One import, or one export, at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

/// What came of it, said under Your data's card: good or not.
fn say(weak: &slint::Weak<AppWindow>, line: String, bad: bool) {
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(window) = weak.upgrade() {
            window.set_notice(line.into());
            window.set_notice_bad(bad);
        }
    });
}

fn ask(window: &AppWindow, opened: Opened) {
    let said: std::sync::Arc<Said> = crate::words::part("backup");
    let body = described(&opened);
    let weak = window.as_weak();
    if opened.occupied {
        // What each does in the desktop's own words: the phone's speak of the phone.
        let own = crate::words::own;
        let options = [(said.merge.clone(), own("mergeHint")), (said.replace.clone(), own("replaceHint"))];
        // Nothing chosen beforehand: neither is the one a backup is brought in by unless chosen.
        crate::menu::choose(window, &said.question, &body, &options, usize::MAX, move |chosen| {
            let mode = if chosen == 1 { Mode::Replace } else { Mode::Merge };
            go_in(weak, opened, mode);
        });
    } else {
        crate::menu::ask(window, &said.question, &body, &said.import, false, move || go_in(weak, opened, Mode::Replace));
    }
}

/// Brings [opened] in as [mode] away from the window, saying so, and tells the library its
/// plays have changed.
fn go_in(weak: slint::Weak<AppWindow>, opened: Opened, mode: Mode) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        say(&weak, crate::words::part::<Said>("backup").importing.clone(), false);
        let outcome = bring_into_places(opened, mode);
        match &outcome {
            Ok(outcome) => say(&weak, told(outcome), false),
            Err(refused) => say(&weak, refused.to_string(), true),
        }
        if outcome.is_ok() {
            // Its covers too: the songs' found ones, and what their records give the rest.
            let _ = slint::invoke_from_event_loop(|| {
                crate::songs::plays_changed();
                crate::songs::covers_changed();
                if let Some(window) = crate::youtube::page::the_window() {
                    crate::trimming::read_again(&window);
                }
            });
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// Wires the window's Your data: export-backup saves everything where the system's dialog says,
/// under the phone's name for it; import-backup opens a chosen backup (a .zip) away from the
/// window and asks before bringing it in; what came of either is said under the card.
pub fn attach(window: &AppWindow) {
    let weak = window.as_weak();
    window.on_export_backup(move || {
        if BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = weak.clone();
        std::thread::spawn(move || {
            let said: std::sync::Arc<Said> = crate::words::part("backup");
            let chosen = rfd::FileDialog::new()
                .set_title(&said.export_all.title)
                .set_file_name(export::file_name(chrono::Utc::now().timestamp_millis()))
                .add_filter(crate::words::own("backupFile"), &["zip"])
                .save_file();
            // Backing out of choosing a place is not a failure, and nothing is said of it.
            if let Some(file) = chosen {
                match export::export_from_places(&file) {
                    Ok(_) => say(&weak, said.saved.clone(), false),
                    Err(error) => {
                        eprintln!("the backup could not be saved: {error}");
                        say(&weak, said.export_all.failed.clone(), true);
                    }
                }
            }
            BUSY.store(false, Ordering::SeqCst);
        });
    });

    let weak = window.as_weak();
    window.on_import_backup(move || {
        if BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = weak.clone();
        std::thread::spawn(move || {
            let chosen = rfd::FileDialog::new()
                .set_title(&crate::words::part::<Said>("backup").import_backup.title)
                .add_filter(crate::words::own("backupFile"), &["zip"])
                .pick_file();
            let opened = chosen.map(|file| open_from_places(&file));
            BUSY.store(false, Ordering::SeqCst);
            match opened {
                None => {}
                Some(Err(refused)) => say(&weak, refused.to_string(), true),
                Some(Ok(opened)) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_notice("".into());
                            ask(&window, opened);
                        }
                    });
                }
            }
        });
    });
}

/// JUKEBOX_IMPORT_ASK=<backup.zip> opens that backup once the window is up and asks what Import
/// asks once one is chosen, for pictures of the question (with JUKEBOX_TAB=3 and
/// JUKEBOX_SETTINGS=settings-data); answered, it is brought in.
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let file = std::env::var_os("JUKEBOX_IMPORT_ASK")?;
    let mut opened = Some(open_from_places(Path::new(&file)));
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(700), move || {
        let (Some(window), Some(opened)) = (weak.upgrade(), opened.take()) else { return };
        match opened {
            Ok(opened) => ask(&window, opened),
            Err(refused) => {
                window.set_notice(refused.to_string().into());
                window.set_notice_bad(true);
            }
        }
    });
    Some(timer)
}

