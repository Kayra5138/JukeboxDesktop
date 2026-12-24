//! What the logic asks of the window, handed in (jukebox_logic's `hook`): the logic is built
//! without the window, so where it must have the window look again it calls these. Connected as
//! the app starts, and by the tests' windows, before anything can ask.

/// Hands every one of the window's functions the logic calls to it; once is enough, again changes
/// nothing.
pub fn connect() {
    jukebox_logic::songs::READ_AGAIN.set(|done| crate::songs::read_again(done));
    jukebox_logic::songs::COVERS_CHANGED.set(crate::songs::covers_changed);
    jukebox_logic::lists::CHANGED_ELSEWHERE.set(crate::lists::changed_elsewhere);
    jukebox_logic::lookup::DESCRIBE.set(crate::lookup::describe);
    jukebox_logic::flow::colours::WANTED_AGAIN.set(crate::sections::colours_wanted);
    jukebox_logic::podcasts::refresh::CHANGED.set(crate::tapes::feeds::changed_elsewhere);
}
