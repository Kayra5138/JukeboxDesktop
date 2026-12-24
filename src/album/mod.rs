//! A record's rest, found and fetched (the phone's lib/album): what the catalogue lists of it and
//! which of that the library has (rest.rs), and the downloads of the rest filed under the record
//! as they come in (placement.rs).

pub mod fetch;
pub mod order;
pub mod placement;
pub mod rest;
pub mod youtube;

#[cfg(test)]
mod tests;
