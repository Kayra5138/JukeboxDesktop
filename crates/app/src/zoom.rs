//! The whole window larger or smaller (Ctrl and plus, minus, nought, as a
//! browser has it): the system's own scale times the step chosen, kept on this computer
//! (`desktop:zoom`). The system's scale is read from winit as it changes (a window moved to
//! another screen) and the step put on it again.

use std::cell::Cell;

use slint::ComponentHandle;
use slint::platform::WindowEvent as SlintEvent;
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::WindowEvent;

use crate::{AppWindow, settings};

pub const KEY: &str = "desktop:zoom";

/// The steps, as the browsers' (in hundredths, so that they are kept exactly).
pub const STEPS: [u32; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

thread_local! {
    /// The system's own scale, as winit last said it.
    static SYSTEM: Cell<f32> = const { Cell::new(0.) };
}

/// The step [by] steps from [now] (nought: back to a hundred), never past either end; a step
/// kept that is not one of them is taken from the nearest.
pub fn stepped(now: u32, by: i32) -> u32 {
    if by == 0 {
        return 100;
    }
    let at = STEPS.iter().enumerate().min_by_key(|(_, step)| step.abs_diff(now)).map_or(5, |(at, _)| at) as i32;
    STEPS[(at + by).clamp(0, STEPS.len() as i32 - 1) as usize]
}

/// The step nearest [now].
fn nearest(now: u32) -> u32 {
    STEPS.iter().copied().min_by_key(|step| step.abs_diff(now)).unwrap_or(100)
}

fn kept() -> u32 {
    settings::read(KEY).and_then(|text| text.parse().ok()).map_or(100, nearest)
}

/// Once the window is shown, its scale as kept; and as winit says the system's changed.
pub fn attach(window: &AppWindow) {
    SYSTEM.with(|system| system.set(window.window().scale_factor()));
    apply(window);
    let weak = window.as_weak();
    crate::winit_events::listen(window, move |event| {
        if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event
            && let Some(window) = weak.upgrade()
        {
            SYSTEM.with(|system| system.set(*scale_factor as f32));
            // Slint takes the system's first; the step is put on it once it has.
            let weak = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(window) = weak.upgrade() {
                    apply(&window);
                }
            });
        }
        EventResult::Propagate
    });
}

/// A step larger ([by] 1), smaller (-1) or back to a hundred (0), kept.
pub fn by(window: &AppWindow, by: i32) {
    if SYSTEM.with(Cell::get) <= 0. {
        return;
    }
    settings::write(KEY, &stepped(kept(), by).to_string());
    apply(window);
}

fn apply(window: &AppWindow) {
    let system = SYSTEM.with(Cell::get);
    if system <= 0. {
        return;
    }
    let scale = system * kept() as f32 / 100.;
    let shown = window.window();
    if (shown.scale_factor() - scale).abs() < 0.001 {
        return;
    }
    let physical = shown.size();
    shown.dispatch_event(SlintEvent::ScaleFactorChanged { scale_factor: scale });
    // The same pixels, more or fewer of Slint's own across them.
    shown.dispatch_event(SlintEvent::Resized { size: physical.to_logical(scale) });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step at a time, as a browser's, never past either end; nought is a hundred again; a
    /// step kept that is no step is taken from the nearest.
    #[test]
    fn steps_as_a_browser() {
        assert_eq!(stepped(100, 1), 110);
        assert_eq!(stepped(100, -1), 90);
        assert_eq!(stepped(200, 1), 200);
        assert_eq!(stepped(50, -1), 50);
        assert_eq!(stepped(175, 0), 100);
        assert_eq!(stepped(120, 1), 150);
        assert_eq!(nearest(118), 125);
    }

    /// A step taken makes everything that much larger on the same pixels, and is kept; nought
    /// puts the system's own scale back.
    #[test]
    fn a_step_scales_the_window() {
        let folder = tempfile::tempdir().unwrap();
        settings::keep_in(&folder.path().join("jukebox.db"));
        let (window, _) = crate::presses_tests::library(1);
        SYSTEM.with(|system| system.set(window.window().scale_factor()));
        let system = window.window().scale_factor();
        let physical = window.window().size();
        by(&window, 1);
        by(&window, 1);
        assert_eq!(settings::read(KEY).as_deref(), Some("125"));
        assert!((window.window().scale_factor() - system * 1.25).abs() < 0.001);
        assert_eq!(window.window().size(), physical, "the same pixels");
        by(&window, 0);
        assert!((window.window().scale_factor() - system).abs() < 0.001);
    }
}
