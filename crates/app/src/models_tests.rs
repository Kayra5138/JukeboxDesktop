use slint::{Model, ModelRc, VecModel};

/// The same rows put again leave the list as it is; one row changed is changed in it; more or
/// fewer rows make a new list (a chip pressed kept its ripple only so).
#[test]
fn rows_put_again_keep_their_list() {
    let shown = std::cell::RefCell::new(ModelRc::new(VecModel::from(vec![1, 2, 3])));
    let first = shown.borrow().clone();
    let set = |rows: ModelRc<i32>| *shown.borrow_mut() = rows;
    let now = shown.borrow().clone();
    super::put(now, vec![1, 5, 3], set);
    assert!(*shown.borrow() == first, "the same list");
    assert_eq!(shown.borrow().iter().collect::<Vec<_>>(), vec![1, 5, 3]);
    let now = shown.borrow().clone();
    super::put(now, vec![1, 5], set);
    assert!(*shown.borrow() != first, "a list of its own");
    assert_eq!(shown.borrow().iter().collect::<Vec<_>>(), vec![1, 5]);
}

/// A card put again keeps the lists in it, and what changed is changed in them: the page of
/// cards stays as it was scrolled only so.
#[test]
fn cards_put_again_keep_the_rows_in_them() {
    use crate::{CardGroupData, CardRowData};
    let list = |on: bool, rows: usize| {
        let rows: Vec<CardRowData> = (0..rows).map(|n| CardRowData { title: format!("{n}").into(), on: on && n == 1, ..Default::default() }).collect();
        CardGroupData { title: "group".into(), rows: ModelRc::new(VecModel::from(rows)), ..Default::default() }
    };
    let shown = ModelRc::new(VecModel::from(vec![list(false, 3), list(false, 0)]));
    let rows = shown.row_data(0).unwrap().rows;
    super::put_cards(shown.clone(), vec![list(true, 3), list(false, 0)], |_| panic!("the same list"));
    assert!(shown.row_data(0).unwrap().rows == rows, "the same rows");
    assert!(rows.row_data(1).unwrap().on && !rows.row_data(0).unwrap().on);
    // One opened: rows of its own, the other card's left.
    super::put_cards(shown.clone(), vec![list(true, 3), list(false, 2)], |_| panic!("the same list"));
    assert!(shown.row_data(0).unwrap().rows == rows);
    assert_eq!(shown.row_data(1).unwrap().rows.row_count(), 2);
}
