//! A song carried by Ctrl and a drag from its row (ui/carry.slint): taken
//! up as the drag begins, and let go over the player down the right to the end of the queue, over
//! a list in the tree into that list; over anywhere else, nothing. Where it was let go is said by
//! the place itself, a moment after (`released`): what nothing claims by then is put down.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use slint::ComponentHandle;

use crate::library::Track;
use crate::playing::{self, Place};
use crate::{AppWindow, Carry, SongMenu};

thread_local! {
    static CARRIED: RefCell<Option<Track>> = const { RefCell::new(None) };
    /// The places that said it was let go over them, this time.
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// A letting go told, its place being looked for.
    static LETTING_GO: Cell<bool> = const { Cell::new(false) };
}

/// Of the places that said so, the one it goes to: a row of the queue, else a list, else the
/// player round the queue.
pub fn nearest(said: &[String]) -> Option<&str> {
    let first = |prefix: &str| said.iter().find(|place| place.starts_with(prefix)).map(String::as_str);
    first("queue:").or_else(|| first("list:")).or_else(|| first("queue"))
}

pub fn attach(window: &AppWindow) {
    // A press or a letting go of any button with a song still carried a moment later, and no
    // letting go of it told: put down, its pill with it (a pill left standing
    // after a double click; a press the row it came from never heard the end of, as one inside a
    // shelf's own scroller). Read from winit, which hears every press in the window.
    let weak = window.as_weak();
    crate::winit_events::listen(window, move |event| {
        use slint::winit_030::EventResult;
        use slint::winit_030::winit::event::WindowEvent;
        if let WindowEvent::MouseInput { .. } = event
            && weak.upgrade().is_some_and(|window| window.global::<Carry>().get_on())
        {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(250), move || {
                if let Some(window) = weak.upgrade()
                    && window.global::<Carry>().get_on()
                    && !LETTING_GO.with(Cell::get)
                {
                    put_down(&window);
                }
            });
        }
        EventResult::Propagate
    });
    let weak = window.as_weak();
    window.global::<SongMenu>().on_carry(move |list, row| {
        let Some(window) = weak.upgrade() else { return };
        let Some(track) = crate::menu::track_of_row(&list, row.max(0) as usize) else { return };
        let carry = window.global::<Carry>();
        carry.set_title(track.title.as_str().into());
        carry.set_on(true);
        CARRIED.with(|carried| *carried.borrow_mut() = Some(track));
    });
    let weak = window.as_weak();
    window.global::<Carry>().on_let_go(move || {
        let Some(window) = weak.upgrade() else { return };
        let carry = window.global::<Carry>();
        carry.set_released(carry.get_released() + 1);
        LETTING_GO.with(|going| going.set(true));
        // The places it could have gone look whether it is over them as the window next draws;
        // of those that say so, the nearest to the pointer is where it goes (a row of the queue
        // rather than the player round it).
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::from_millis(100), move || {
            LETTING_GO.with(|going| going.set(false));
            if let Some(window) = weak.upgrade() {
                let said = SAID.with(|said| std::mem::take(&mut *said.borrow_mut()));
                match nearest(&said) {
                    Some(place) => dropped(&window, place),
                    None => put_down(&window),
                }
            }
        });
    });
    let weak = window.as_weak();
    window.global::<Carry>().on_dropped(move |place| {
        if weak.upgrade().is_some() {
            SAID.with(|said| said.borrow_mut().push(place.to_string()));
        }
    });
}

fn put_down(window: &AppWindow) {
    CARRIED.with(|carried| carried.borrow_mut().take());
    window.global::<Carry>().set_on(false);
}

/// The song let go over [place]: "queue", or "list:<n>", the tree's way in at n.
pub fn dropped(window: &AppWindow, place: &str) {
    window.global::<Carry>().set_on(false);
    let Some(track) = CARRIED.with(|carried| carried.borrow_mut().take()) else { return };
    let own = crate::words::own;
    if place == "queue" {
        playing::insert(window, track, Place::End);
        crate::notice::tell(window, &own("dropQueuedOne"), false);
    } else if let Some(at) = place.strip_prefix("queue:").and_then(|at| at.parse::<usize>().ok()) {
        playing::insert(window, track, Place::At(at));
    } else if let Some(at) = place.strip_prefix("list:").and_then(|at| at.parse::<i32>().ok())
        && let Some(id) = crate::quick::list_at(at)
        && let Some(name) = crate::lists::put_into(window, id, std::slice::from_ref(&track.id))
    {
        crate::notice::tell(window, &crate::words::put(&own("carriedInto"), &[("name", &name)]), false);
    }
}

#[cfg(test)]
mod tests {
    use super::nearest;

    /// A row of the queue before a list, a list before the player round the queue; nothing said,
    /// nowhere.
    #[test]
    fn the_nearest_place_said_is_where_it_goes() {
        let said = |places: &[&str]| places.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(nearest(&said(&["queue", "queue:3"])), Some("queue:3"));
        assert_eq!(nearest(&said(&["queue", "list:2"])), Some("list:2"));
        assert_eq!(nearest(&said(&["queue"])), Some("queue"));
        assert_eq!(nearest(&[]), None);
    }
}
