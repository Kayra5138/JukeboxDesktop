//! The middle button's autoscroll: Slint's Flickable runs it in every list and page
//! (`i_slint_core::items::autoscroll`, patches/slint-middle-scroll.patch); the window shows its
//! anchor (`Autoscroll`, ui/scrolls.slint) where it says, and Escape asks it to end.

use i_slint_core::items::autoscroll;
use slint::ComponentHandle;

use crate::{AppWindow, Autoscroll};

/// Shows the anchor while an autoscroll runs, and lets Escape end it. JUKEBOX_AUTOSCROLL=<x>,<y>
/// shows the mark there as the window opens, up and down (`,across` both ways), for its picture.
pub fn attach(window: &AppWindow) {
    let weak = window.as_weak();
    autoscroll::on_change(move |anchor| {
        let Some(window) = weak.upgrade() else { return };
        let shown = window.global::<Autoscroll>();
        match anchor {
            Some(anchor) => {
                shown.set_x(anchor.x);
                shown.set_y(anchor.y);
                shown.set_across(anchor.across);
                shown.set_along(anchor.along);
                shown.set_on(true);
            }
            None => shown.set_on(false),
        }
    });
    window.global::<Autoscroll>().on_stop(autoscroll::stop);
    if let Ok(asked) = std::env::var("JUKEBOX_AUTOSCROLL") {
        let parts: Vec<&str> = asked.split(',').collect();
        let at = |i: usize| parts.get(i).and_then(|part| part.trim().parse::<f32>().ok());
        if let (Some(x), Some(y)) = (at(0), at(1)) {
            let shown = window.global::<Autoscroll>();
            shown.set_x(x);
            shown.set_y(y);
            shown.set_along(true);
            shown.set_across(parts.get(2) == Some(&"across"));
            shown.set_on(true);
        }
    }
}
