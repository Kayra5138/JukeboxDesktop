//! The window, as Slint makes it from ui/app.slint: its components, structs and globals, and
//! nothing else. Kept in a crate of its own because the code Slint writes for it is some 60 MB
//! of Rust: built apart, it is compiled again only when a .slint file changes, never for
//! a change to the app's Rust, and with a lighter optimisation in release (Cargo.toml).

slint::include_modules!();
