//! Which bars float (the phone's src/lib/ui/floats.ts, ported whole): the top bar, the tabs and
//! the bar of what is playing, each on its own switch; the tabs floating, the bar of what is
//! playing floats with them, and sideways all float or none does. The desktop is always
//! sideways (its rail is the phone's rail), so there one switch is the three.

/// Which bars float, and how the floating ones are joined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Floats {
    pub top: bool,
    pub tabs: bool,
    pub mini: bool,
    pub top_merged: bool,
    pub bottom_merged: bool,
}

/// The bars as they are, from each one's switch (floatsFrom).
pub fn floats_from(set: Floats, sideways: bool) -> Floats {
    let upright = Floats { mini: set.mini || set.tabs, ..set };
    if !sideways {
        return upright;
    }
    let any = upright.top || upright.tabs || upright.mini;
    Floats { top: any, tabs: any, mini: any, ..upright }
}
