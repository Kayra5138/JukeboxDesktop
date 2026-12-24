//! The card that asks for a line of text (TextPrompt: a list's name, a mark's note) in a window
//! of Slint's own that draws nothing: its heading, its box and its answer one under another, each
//! clear of the next (they ran into each other, the box being nought high to the
//! card, a FocusScope's size handed to nothing; tests/ui_rules.rs keeps any other from it).

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::{ComponentHandle, LogicalSize};

fn one(window: &crate::AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    let found: Vec<ElementHandle> = ElementQuery::from_root(window).match_accessible_label(label).match_accessible_role(role).find_all();
    assert_eq!(found.len(), 1, "one {label}");
    found.into_iter().next().unwrap()
}

#[test]
fn the_heading_the_box_and_the_answer_stand_apart() {
    let (window, _) = crate::presses_tests::library(10);
    window.window().set_size(LogicalSize::new(1200., 800.));
    let prompt = window.global::<crate::Prompting>();
    prompt.set_heading("Name the list".into());
    prompt.set_placeholder("List name".into());
    prompt.set_confirm("Create".into());
    prompt.set_open(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    let span = |e: &ElementHandle| (e.absolute_position().y, e.absolute_position().y + e.size().height);
    let heading = span(&one(&window, "Name the list", AccessibleRole::Text));
    let field = span(&one(&window, "Name the list", AccessibleRole::TextInput));
    let answer = span(&one(&window, "Create", AccessibleRole::Button));
    assert!(heading.1 <= field.0, "the heading over the box: {heading:?} {field:?}");
    assert!(field.1 <= answer.0, "the box over the answer: {field:?} {answer:?}");
}

/// Asked from the player's card of settings (the sleep timer's own minutes), the line is asked on
/// a page of the card, not on a card of its own over it; refused, the page stays and says why in
/// its heading; taken, it goes back to the card.
#[test]
fn a_line_asked_from_the_players_card_is_a_page_of_it() {
    let (window, _) = crate::presses_tests::library(1);
    crate::menu::questions(&window);
    window.set_player_open(true);
    let panel = window.global::<crate::Panel>();
    panel.invoke_show(1);
    let taken = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    crate::menu::prompt_in_panel(&window, "How many minutes?", "Minutes", "30", "Start", {
        let taken = taken.clone();
        move |typed| {
            if typed == "0" {
                return Err("No more than 720".into());
            }
            taken.borrow_mut().push(typed);
            Ok(())
        }
    });
    let prompt = window.global::<crate::Prompting>();
    assert_eq!(panel.get_page().as_str(), "prompt");
    assert!(prompt.get_open() && prompt.get_paged(), "a page of the card");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    let boxes = ElementQuery::from_root(&window).match_accessible_role(AccessibleRole::TextInput).match_accessible_label("How many minutes?").find_all();
    assert_eq!(boxes.len(), 1, "one box, on the page, none on a card");
    assert!(!prompt.invoke_submitted("0".into()));
    assert_eq!(prompt.get_heading().as_str(), "No more than 720");
    assert!(prompt.invoke_submitted("45".into()));
    assert_eq!(*taken.borrow(), vec!["45".to_string()]);
    panel.invoke_up();
    assert_eq!(panel.get_page().as_str(), "");
    assert!(!prompt.get_open() && !prompt.get_paged());
}
