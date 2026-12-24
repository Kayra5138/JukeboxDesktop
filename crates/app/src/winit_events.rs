//! The window's events from winit, before Slint has them, for everyone who wants them:
//! winit lets a window have one such listener, and a second set took the place of the first.
//! Each is asked in the order it came; the first to keep an event from Slint keeps it from the
//! ones after too. A window not drawn by winit (a test's) has none of this.

use std::cell::RefCell;

use slint::ComponentHandle;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};

use crate::AppWindow;

type Heard = Box<dyn FnMut(&WindowEvent) -> EventResult>;

thread_local! {
    static HEARD: RefCell<Vec<Heard>> = const { RefCell::new(Vec::new()) };
}

/// [heard] told of each of the window's events from winit.
pub fn listen(window: &AppWindow, heard: impl FnMut(&WindowEvent) -> EventResult + 'static) {
    let first = HEARD.with(|all| {
        let mut all = all.borrow_mut();
        all.push(Box::new(heard));
        all.len() == 1
    });
    if first {
        window.window().on_winit_window_event(|_, event| {
            HEARD.with(|all| {
                for heard in all.borrow_mut().iter_mut() {
                    if matches!(heard(event), EventResult::PreventDefault) {
                        return EventResult::PreventDefault;
                    }
                }
                EventResult::Propagate
            })
        });
    }
}

/// Ctrl held down holds the middle button's autoscroll back, a middle press then being the row's
/// it falls on (Ctrl and the middle button: the song to the end of the queue).
pub fn control_holds_autoscroll(window: &AppWindow) {
    let weak = window.as_weak();
    listen(window, move |event| {
        if let WindowEvent::ModifiersChanged(modifiers) = event {
            let control = modifiers.state().control_key();
            i_slint_core::items::autoscroll::hold_back(control);
            // A song's row then carried by a drag rather than the list scrolled (ui/carry.slint).
            if let Some(window) = weak.upgrade() {
                window.global::<crate::Carry>().set_control(control);
                window.global::<crate::Panning>().set_allowed(!control);
            }
        }
        EventResult::Propagate
    });
}

/// The mouse's back button, as Escape: back from the page open to where it was opened from, a
/// card put away (the phone's back). Its forward button has no way on to go yet.
pub fn mouse_back(window: &AppWindow) {
    use slint::platform::{Key, WindowEvent as SlintEvent};
    use slint::winit_030::winit::event::{ElementState, MouseButton};
    let weak = window.as_weak();
    listen(window, move |event| {
        if let WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } = event
            && let Some(window) = weak.upgrade()
        {
            let escape: slint::SharedString = Key::Escape.into();
            // Told after this event, never inside winit's own handling of it.
            let weak = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                let Some(window) = weak.upgrade() else { return };
                window.window().dispatch_event(SlintEvent::KeyPressed { text: escape.clone() });
                window.window().dispatch_event(SlintEvent::KeyReleased { text: escape });
            });
            return EventResult::PreventDefault;
        }
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests {
    /// winit keeps one listener for a window, a second set in place of the first (the
    /// library's Ctrl and wheel would have gone the moment another was set): every listener
    /// goes through `listen`, and nothing else sets one.
    #[test]
    fn the_window_has_one_listener_for_winit() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut setting = Vec::new();
        let mut stack = vec![folder];
        while let Some(folder) = stack.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs")
                    && std::fs::read_to_string(&path).unwrap().contains(concat!("on_winit_window_event", "("))
                {
                    setting.push(path.file_name().unwrap().to_string_lossy().to_string());
                }
            }
        }
        assert_eq!(setting, ["winit_events.rs"]);
    }
}
