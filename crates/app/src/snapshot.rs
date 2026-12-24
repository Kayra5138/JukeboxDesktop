//! A picture of the window as the app drew it, written to a file: to show what a change looks
//! like without capturing the screen, where whatever else is open would be in it.

use std::time::Duration;

use slint::ComponentHandle;

use crate::AppWindow;

/// JUKEBOX_SNAPSHOT=<file.png> writes the window to that file after JUKEBOX_SNAPSHOT_AT
/// seconds (1.5 by default), and closes the app unless it is measuring (JUKEBOX_BENCH);
/// JUKEBOX_SNAPSHOT_SIZE=<width>x<height> draws it that size. JUKEBOX_SNAPSHOT_RUN=<n>x<ms> takes n
/// of them, that far apart, for a moving picture: <file>-000.png and on, written once all are taken.
pub fn when_asked(window: &AppWindow) -> Option<slint::Timer> {
    let path = std::env::var("JUKEBOX_SNAPSHOT").ok()?;
    let after = std::env::var("JUKEBOX_SNAPSHOT_AT").ok().and_then(|s| s.parse().ok()).unwrap_or(1.5);
    let stays = std::env::var_os("JUKEBOX_BENCH").is_some();
    // JUKEBOX_SNAPSHOT_SIZE=<width>x<height>: a window of that size, for a long page whole.
    if let Some((width, height)) = std::env::var("JUKEBOX_SNAPSHOT_SIZE").ok().and_then(|size| {
        let (width, height) = size.split_once('x')?;
        Some((width.parse::<f32>().ok()?, height.parse::<f32>().ok()?))
    }) {
        window.window().set_size(slint::LogicalSize::new(width, height));
    }
    let run = std::env::var("JUKEBOX_SNAPSHOT_RUN").ok().and_then(|run| {
        let (count, apart) = run.split_once('x')?;
        Some((count.parse::<usize>().ok()?, Duration::from_millis(apart.parse().ok()?)))
    });
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    if let Some((count, apart)) = run {
        let begins = std::time::Instant::now() + Duration::from_secs_f64(after);
        let taken = std::cell::RefCell::new(Vec::with_capacity(count));
        timer.start(slint::TimerMode::Repeated, apart, move || {
            let Some(window) = weak.upgrade() else { return };
            if std::time::Instant::now() < begins {
                return;
            }
            let mut taken = taken.borrow_mut();
            if let Ok(pixels) = window.window().take_snapshot() {
                taken.push((begins.elapsed(), pixels));
            }
            if taken.len() < count {
                return;
            }
            let over = taken.last().map(|(at, _)| at.as_secs_f64()).unwrap_or(0.);
            let stem = path.trim_end_matches(".png");
            for (i, (_, pixels)) in taken.drain(..).enumerate() {
                let file = format!("{stem}-{i:03}.png");
                if let Err(error) = save(&pixels, &file) {
                    eprintln!("snapshot {file} failed: {error}");
                }
            }
            println!("snapshots: {count} of {stem} in {over:.2} s");
            let _ = slint::quit_event_loop();
        });
        return Some(timer);
    }
    timer.start(slint::TimerMode::SingleShot, Duration::from_secs_f64(after), move || {
        let Some(window) = weak.upgrade() else { return };
        match write(&window, &path) {
            Ok(()) => println!("snapshot: {path}"),
            Err(error) => eprintln!("snapshot {path} failed: {error}"),
        }
        if !stays {
            let _ = slint::quit_event_loop();
        }
    });
    Some(timer)
}

fn write(window: &AppWindow, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    save(&window.window().take_snapshot()?, path)
}

fn save(pixels: &slint::SharedPixelBuffer<slint::Rgba8Pixel>, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let picture = image::RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.as_bytes().to_vec())
        .ok_or("the snapshot is not the size it says")?;
    picture.save(path)?;
    Ok(())
}
