//! The upkeep of the library, as the phone's Settings › Library tools and Storage have it: what
//! is set aside, the songs held twice, what could go to make room, and deleting a song; the
//! page of cards they are gone through on (the phone's CardList.tsx: a
//! box to tick at the left of a card, how something went said at the foot, a small
//! card asking before anything done to many that cannot be taken back).
//!
//! The decisions are in the files beside this one, each the phone's own, held to its outputs
//! (data/upkeep.json): `aside` what is set aside, `space` what could go and why, `merge` a
//! history moved onto another song, `remove` what deleting lets go of; which songs are copies of
//! each other is in copies.rs, which the lookups share. `choosing` is which cards are ticked.

pub mod aside;
pub mod choosing;
pub mod merge;
pub mod remove;
pub mod space;
