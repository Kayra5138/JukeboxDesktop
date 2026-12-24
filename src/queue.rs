//! Where a song goes in the queue and where the one playing ends up after it, the phone's own
//! arithmetic carried whole (src/lib/player/queue.ts): the queue is addressed by place rather
//! than by song, since the same song can be in it more than once. Places are as the phone writes
//! them, -1 for none: no song playing, or "at the end".
//!
//! The phone's queue also keeps the songs it picked by itself after the ones somebody chose
//! (placeQueued), which `playing` keeps beside the queue (auto_from). And how the queue goes on: the
//! player's repeat, and where Next, Previous and a song's end go under it, as Media3 goes.

/// Where the place [current] ends up once a song is put in at [at] (indexAfterInsert).
pub fn index_after_insert(current: isize, at: isize) -> isize {
    if at <= current { current + 1 } else { current }
}

/// Where the place [current] ends up once the song at [at] is taken out (indexAfterRemove). The
/// one playing taken out leaves it at whatever slid into its place, which plays next.
pub fn index_after_remove(current: isize, at: isize) -> isize {
    if at < current { current - 1 } else { current }
}

/// How far, in rows, the row at [index] shifts while the row at [from] is dragged to [to]
/// (rowShift): everything between the two ends slides one place to fill the gap.
pub fn row_shift(index: isize, from: isize, to: isize) -> isize {
    if index == from {
        return 0;
    }
    if from < to {
        return if index > from && index <= to { -1 } else { 0 };
    }
    if from > to {
        return if index >= to && index < from { 1 } else { 0 };
    }
    0
}

/// Where the place [current] ends up once the song at [from] moves to [to] (indexAfterMove).
pub fn index_after_move(current: isize, from: isize, to: isize) -> isize {
    if current == from { to } else { current + row_shift(current, from, to) }
}

/// The place "Play next" asks for, given the one playing (playNextPosition): straight after it,
/// or at the end where none is known to be playing, the smaller surprise of the two.
pub fn play_next_position(current: isize) -> isize {
    if current < 0 { -1 } else { current + 1 }
}

/// How a song gets into a queue [length] long at [at] (-1 the end) (insertPlan).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The queue is empty: it becomes the song, which waits to be played.
    Replace,
    Insert(usize),
}

pub fn insert_plan(length: usize, at: isize) -> Plan {
    if length == 0 {
        return Plan::Replace;
    }
    Plan::Insert(if at < 0 { length } else { (at as usize).min(length) })
}

/// Where the picks begin, or -1 where that would leave none after it (within).
fn within(from: isize, length: usize) -> isize {
    if from >= 0 && (from as usize) < length { from } else { -1 }
}

/// The first picked song still to come, -1 for none (pendingFrom): where the picks begin, or the
/// song after the one playing where that is further on.
pub fn pending_from(auto_from: isize, current: isize, length: usize) -> isize {
    if auto_from < 0 { -1 } else { within(auto_from.max(current + 1), length) }
}

/// Where a song somebody queued goes, and where the picks begin after it (placeQueued): Add to
/// queue ([end]) in front of the first pick still to come, else on the end with the picks played
/// no longer told apart; Play next at [index], the picks moved on by one before them and begun
/// again after it among them.
pub fn place_queued(length: usize, auto_from: isize, current: isize, index: isize, end: bool) -> (isize, isize) {
    if auto_from < 0 {
        return (index, -1);
    }
    if end {
        let pending = pending_from(auto_from, current, length);
        return if pending < 0 { (length as isize, -1) } else { (pending, pending + 1) };
    }
    if index <= auto_from {
        return (index, auto_from + 1);
    }
    (index, within(index + 1, length + 1))
}

/// Where the picks begin once the song at [index] is taken out of a queue [length] long after
/// it (afterRemoving).
pub fn after_removing(auto_from: isize, index: isize, length: usize) -> isize {
    if auto_from < 0 { -1 } else { within(if index < auto_from { auto_from - 1 } else { auto_from }, length) }
}

/// Where the picks begin once the song at [from] is dragged to [to] (afterMoving): a pick dragged
/// above them has been chosen; one of somebody's own dragged below them is not handed over, the
/// picks begin after it; dropped on the boundary, a song stays on the side it came from.
pub fn after_moving(auto_from: isize, from: isize, to: isize, length: usize) -> isize {
    if auto_from < 0 || from == to {
        return auto_from;
    }
    let was_picked = from >= auto_from;
    let lifted = if from < auto_from { auto_from - 1 } else { auto_from };
    if to < lifted {
        return within(lifted + 1, length);
    }
    if to > lifted {
        return if was_picked { within(lifted, length) } else { within(to + 1, length) };
    }
    within(if was_picked { lifted } else { lifted + 1 }, length)
}

/// Where the heading over the picks stands among [length] rows, -1 for none (dividerAt).
pub fn divider_at(auto_from: isize, length: usize) -> isize {
    within(auto_from, length)
}

/// The row on screen the queue's place [position] is drawn in, the heading at [divider] one of
/// the rows (shownIndex).
pub fn shown_index(position: isize, divider: isize) -> isize {
    if divider >= 0 && position >= divider { position + 1 } else { position }
}

/// The queue's place the row [row] on screen stands for, -1 for the heading itself (queueIndex).
pub fn queue_index(row: isize, divider: isize) -> isize {
    if divider < 0 || row < divider {
        return row;
    }
    if row == divider { -1 } else { row - 1 }
}

/// A drag on screen from row [from] to row [to] as a move in the queue, none for a drag that comes
/// to no move (queueMove): a row dropped on or past the heading is a place nearer the top in the
/// queue than on screen.
pub fn queue_move(from: isize, to: isize, divider: isize) -> Option<(isize, isize)> {
    let start = queue_index(from, divider);
    if start < 0 {
        return None;
    }
    if divider < 0 {
        return (to != start).then_some((start, to));
    }
    // Where the heading stands once the row is lifted out, and so whether the row comes down after it.
    let heading = if from < divider { divider - 1 } else { divider };
    let landing = if to > heading { to - 1 } else { to };
    (landing != start).then_some((start, landing))
}

/// The player's repeat (RepeatMode, kept under `player:repeat`): off, the whole queue round
/// again, or the one song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn key(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }

    /// The setting as it was kept, off for anything else, as the phone reads it back.
    pub fn from(stored: Option<&str>) -> Repeat {
        match stored {
            Some("all") => Repeat::All,
            Some("one") => Repeat::One,
            _ => Repeat::Off,
        }
    }

    /// The next of the button's three, round from off to all to one and only from one back to
    /// off (REPEAT_CYCLE).
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    /// As a button goes down the queue: repeat one moves on as off does, since the button asks
    /// for another song (Media3's next and previous take repeat one for off).
    fn pressed(self) -> Repeat {
        if self == Repeat::One { Repeat::Off } else { self }
    }
}

/// How far into a song Previous still goes to the song before rather than to this one's start,
/// in milliseconds (Media3's maxSeekToPreviousPosition, which the phone leaves as it comes).
pub const BACK_WITHIN_MS: f64 = 3_000.;

/// The song after [current] in a queue [length] long, under [repeat] as it stands for the
/// timeline (getNextWindowIndex): round to the first only with repeat all, none past the last.
fn after(current: usize, length: usize, repeat: Repeat) -> Option<usize> {
    if current + 1 < length {
        Some(current + 1)
    } else {
        (repeat == Repeat::All && length > 0).then_some(0)
    }
}

/// The song before [current] (getPreviousWindowIndex): round to the last only with repeat all.
fn before(current: usize, length: usize, repeat: Repeat) -> Option<usize> {
    if current > 0 && current <= length {
        Some(current - 1)
    } else {
        (repeat == Repeat::All && length > 0).then_some(length - 1)
    }
}

/// Where Next goes (seekToNextMediaItem): the song after, round only with repeat all; none
/// from the last, where it does nothing.
pub fn next_pressed(current: usize, length: usize, repeat: Repeat) -> Option<usize> {
    after(current, length, repeat.pressed())
}

/// What Previous does (seekToPrevious, a tape's seekToPreviousMediaItem): within the first
/// three seconds and with a song before it, that song; otherwise this one from its start. A
/// tape's Previous is always the part before, and nothing at the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    To(usize),
    Restart,
    Nothing,
}

pub fn previous_pressed(current: usize, length: usize, repeat: Repeat, position_ms: f64, tape: bool) -> Back {
    let earlier = before(current, length, repeat.pressed());
    match earlier {
        Some(at) if tape || position_ms <= BACK_WITHIN_MS => Back::To(at),
        None if tape => Back::Nothing,
        _ => Back::Restart,
    }
}

/// Where the queue goes when a song ends by itself (the timeline's next under its repeat mode):
/// the same song again with repeat one, the next, round with repeat all, none past the last.
pub fn after_end(current: usize, length: usize, repeat: Repeat) -> Option<usize> {
    if repeat == Repeat::One && current < length { Some(current) } else { after(current, length, repeat) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> serde_json::Value {
        serde_json::from_str(include_str!("../data/menus.json")).expect("data/menus.json reads")
    }

    fn cases(name: &str) -> Vec<Vec<serde_json::Value>> {
        serde_json::from_value(data()["queue"][name].clone()).unwrap()
    }

    fn int(value: &serde_json::Value) -> isize {
        value.as_i64().unwrap() as isize
    }

    /// Every case the phone's own queue.ts worked out (scripts/export-phone.mjs).
    #[test]
    fn places_songs_as_the_phone_does() {
        for case in cases("afterInsert") {
            assert_eq!(index_after_insert(int(&case[0]), int(&case[1])), int(&case[2]), "after insert {case:?}");
        }
        for case in cases("afterRemove") {
            assert_eq!(index_after_remove(int(&case[0]), int(&case[1])), int(&case[2]), "after remove {case:?}");
        }
        for case in cases("playNext") {
            assert_eq!(play_next_position(int(&case[0])), int(&case[1]), "play next {case:?}");
        }
        for case in cases("rowShift") {
            assert_eq!(row_shift(int(&case[0]), int(&case[1]), int(&case[2])), int(&case[3]), "row shift {case:?}");
        }
        for case in cases("afterMove") {
            assert_eq!(index_after_move(int(&case[0]), int(&case[1]), int(&case[2])), int(&case[3]), "after move {case:?}");
        }
        for case in cases("plan") {
            let said = &case[2];
            let phone = if said["replace"] == true { Plan::Replace } else { Plan::Insert(said["index"].as_u64().unwrap() as usize) };
            assert_eq!(insert_plan(case[0].as_u64().unwrap() as usize, int(&case[1])), phone, "plan {case:?}");
        }
    }

    /// Where the picks begin through each edit, as the phone's section.ts has it.
    #[test]
    fn keeps_the_picks_at_the_end_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../data/next.json")).unwrap();
        for case in data["autoplay"]["section"].as_array().unwrap() {
            let n = |key: &str| case[key].as_i64().unwrap() as isize;
            let length = n("length") as usize;
            assert_eq!(pending_from(n("autoFrom"), n("currentIndex"), length), n("pending"), "{case}");
            for (end, key) in [(false, "next"), (true, "end")] {
                let phone = (case[key]["index"].as_i64().unwrap() as isize, case[key]["autoFrom"].as_i64().unwrap() as isize);
                assert_eq!(place_queued(length, n("autoFrom"), n("currentIndex"), n("index"), end), phone, "{key} {case}");
            }
            assert_eq!(after_removing(n("autoFrom"), n("index"), length.saturating_sub(1)), n("removed"), "{case}");
        }
        // A row dragged, and the heading over the picks among the rows on screen.
        for case in data["autoplay"]["moves"].as_array().unwrap() {
            let n = |key: &str| case[key].as_i64().unwrap() as isize;
            let length = n("length") as usize;
            assert_eq!(after_moving(n("autoFrom"), n("from"), n("to"), length), n("moved"), "after moving {case}");
            let divider = divider_at(n("autoFrom"), length);
            assert_eq!(divider, n("divider"), "divider {case}");
            assert_eq!(shown_index(n("from"), divider), n("shown"), "shown {case}");
            assert_eq!(queue_index(n("from"), divider), n("row"), "row {case}");
            let phone = (!case["move"].is_null()).then(|| (case["move"]["from"].as_i64().unwrap() as isize, case["move"]["to"].as_i64().unwrap() as isize));
            assert_eq!(queue_move(n("from"), n("to"), divider), phone, "move {case}");
        }
    }

    /// How the buttons and a song's end go down the queue under each repeat, as Media3 has them.
    #[test]
    fn goes_on_as_the_player_does() {
        assert_eq!([Repeat::Off.next(), Repeat::All.next(), Repeat::One.next()], [Repeat::All, Repeat::One, Repeat::Off]);
        assert_eq!(Repeat::from(Some("one")), Repeat::One);
        assert_eq!(Repeat::from(Some("ONE")), Repeat::Off);
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            assert_eq!(next_pressed(0, 3, repeat), Some(1));
            assert_eq!(previous_pressed(2, 3, repeat, 1_000., false), Back::To(1));
            assert_eq!(previous_pressed(2, 3, repeat, 3_001., false), Back::Restart);
            assert_eq!(previous_pressed(2, 3, repeat, 9_000., true), Back::To(1));
        }
        assert_eq!(next_pressed(2, 3, Repeat::Off), None);
        assert_eq!(next_pressed(2, 3, Repeat::One), None);
        assert_eq!(next_pressed(2, 3, Repeat::All), Some(0));
        assert_eq!(previous_pressed(0, 3, Repeat::Off, 0., false), Back::Restart);
        assert_eq!(previous_pressed(0, 3, Repeat::One, 0., false), Back::Restart);
        assert_eq!(previous_pressed(0, 3, Repeat::All, 0., false), Back::To(2));
        assert_eq!(previous_pressed(0, 3, Repeat::Off, 0., true), Back::Nothing);
        assert_eq!(after_end(1, 3, Repeat::One), Some(1));
        assert_eq!(after_end(2, 3, Repeat::Off), None);
        assert_eq!(after_end(2, 3, Repeat::All), Some(0));
        assert_eq!(after_end(0, 1, Repeat::All), Some(0));
    }
}
