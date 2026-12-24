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
