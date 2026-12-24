//! Podcasts followed, the phone's way (src/lib/podcasts and PodcastFeed.kt): a show's feed found
//! by its address or in Apple's directory and read (`feed`), what is kept of the shows and their
//! episodes in the shared database (`store`), an episode as a download of a tape into the show's
//! folder of the Tapes folder (`episodes`), the feeds read again now and then and what each show
//! is owed fetched (`refresh`), its page's episodes by when they came out (`when`), and the
//! episodes heard long enough ago to go (`played`). Which tapes are a show's episodes is
//! tapes::shows. The window's side is crates/app's tapes::feeds.

pub mod episodes;
pub mod feed;
pub mod played;
pub mod refresh;
pub mod store;
pub mod when;
