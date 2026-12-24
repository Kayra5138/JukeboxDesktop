//! The Recap, as the phone has it (its src/lib/stats/report.ts, recapMore.ts, ground.ts,
//! cardPalette.ts, tapesRecap.ts and components/report): the cards of a period, each saying one
//! thing, made from the listening the two apps share (`read`, `report`, `more`, `tapes`), drawn
//! as the phone draws them (`draw`: its React Native cards laid out by hand, its Canvas views
//! ported to Skia), paged through on a page of the Stats tab and written out as a picture.

pub(crate) use crate::colour;
pub mod choices;
pub mod cover_colour;
pub mod draw;
pub mod ground;
pub mod hide;
pub mod more;
pub mod palette;
pub mod photos;
pub mod pictures;
pub mod read;
pub mod report;
pub mod tapes;
pub mod words;

#[cfg(test)]
mod photos_tests;
#[cfg(test)]
mod tests;
