//! How far the bar along the top of a tab is out of the way as its list is scrolled (the
//! phone's src/lib/ui/hideOnScroll.ts, ported whole): down, it goes up with the list point for
//! point; up, it stays away unless the list is pulled back quickly, which brings it back at
//! once, or comes back to its top; left part of the way when the list rests, it goes the rest
//! of the way, or near the top comes back.

/// How fast the list has to be pulled back up to bring the bar back, in points a millisecond.
pub const BACK_SPEED: f64 = 1.2;

/// Where a list was, and how far the bar is out of the way: nought, all there, to its height.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hiding {
    pub last: f64,
    pub out: f64,
}

/// How far the bar is out of the way once the list has come to [at] going at [speed], the
/// list [content] tall in a frame of [frame] and the bar [room]; and whether it comes back at
/// once (outAfter).
pub fn out_after(state: &mut Hiding, at: f64, speed: f64, content: f64, frame: f64, room: f64) -> (f64, bool) {
    // Held to where the list can be: the spring past either end is not a scroll either way.
    let end = (content - frame).max(0.0);
    let y = at.max(0.0).min(end);
    let by = y - state.last;
    state.last = y;
    // Too short to want the room: the bar is there.
    if end < room * 2.0 {
        state.out = 0.0;
        return (0.0, false);
    }
    if by > 0.0 {
        state.out = room.min(state.out + by);
    } else if by < 0.0 && speed >= BACK_SPEED && state.out > 0.0 {
        state.out = 0.0;
        return (0.0, true);
    }
    // Never further out than the list is from its top.
    state.out = state.out.min(y);
    (state.out, false)
}

/// Where the bar settles once the list rests (settle): part of the way out, the rest of the
/// way, or near the top, all there.
pub fn settle(state: &mut Hiding, room: f64) -> f64 {
    if state.out > 0.0 && state.out < room {
        state.out = if state.last > room { room } else { 0.0 };
    }
    state.out
}
