//! The records as a rack of sleeves you flick through, the one in front turned to face you and
//! the rest fanned away behind it: the phone's CoverFlow.tsx, its look of the Albums view held
//! sideways (rackWanted), which the desktop always is.

/// Whether the records are a rack, as the phone keeps it held sideways: `false` for their list,
/// anything else a rack (SETTINGS.coverFlow, rackWanted).
pub const RACK_SETTING: &str = "library:coverFlow:landscape";

/// The rack's own order (RACK_SORTS, library:sort:rack): by the colours of the covers, which it
/// starts in, or one of the library's.
pub const RACK_SORT_SETTING: &str = "library:sort:rack";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RackSort {
    Colour,
    Name,
    Added,
    Played,
}

impl RackSort {
    const ALL: [RackSort; 4] = [RackSort::Colour, RackSort::Name, RackSort::Added, RackSort::Played];

    pub fn word(self) -> &'static str {
        match self {
            RackSort::Colour => "colour",
            RackSort::Name => "name",
            RackSort::Added => "added",
            RackSort::Played => "played",
        }
    }

    /// As the phone reads it (asRackSort): by colour where it says nothing it knows.
    pub fn from_word(word: Option<&str>) -> RackSort {
        Self::ALL.into_iter().find(|sort| Some(sort.word()) == word).unwrap_or(RackSort::Colour)
    }

    pub fn next(self) -> RackSort {
        Self::ALL[(Self::ALL.iter().position(|&sort| sort == self).unwrap_or(0) + 1) % Self::ALL.len()]
    }

    /// The library's order it is, where it is one.
    pub fn order(self) -> crate::order::SortOrder {
        match self {
            RackSort::Added => crate::order::SortOrder::Added,
            RackSort::Played => crate::order::SortOrder::Played,
            RackSort::Colour | RackSort::Name => crate::order::SortOrder::Name,
        }
    }
}

pub mod colours;
pub mod maths;
pub mod pictures;
