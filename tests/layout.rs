//! How the workspace is laid out: the code Slint writes for the window in a
//! crate of its own and nothing else in it, the logic in src/ without the window, and the window's
//! side of a module taking the logic's half in under the same name. The compiler already refuses
//! the logic a word of the window; these hold what it does not see.

use std::fs;
use std::path::Path;

fn top() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// crates/ui is the generated code alone: a line of Rust of our own there would be built with
/// the 60 MB of it, at its lighter optimisation, again at every change of a .slint file; and it
/// builds no test program of its own, which would be all of that once more (189 s, 7.6 GB).
#[test]
fn the_window_crate_holds_only_what_slint_writes() {
    let lib = fs::read_to_string(top().join("crates/ui/src/lib.rs")).unwrap();
    let code: Vec<&str> = lib.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//")).collect();
    assert_eq!(code, ["slint::include_modules!();"], "crates/ui/src/lib.rs holds Rust of its own: it belongs in crates/app or src/");
    let manifest = fs::read_to_string(top().join("crates/ui/Cargo.toml")).unwrap();
    assert!(manifest.contains("test = false"), "crates/ui builds a test program of its own");
}

/// A module with a half on each side has one name in both, the window's half taking the logic's
/// in, so that `crate::stats::clock` is the same path on either side.
#[test]
fn every_window_module_takes_in_its_logic() {
    let app = top().join("crates/app/src");
    let mut broken = Vec::new();
    for entry in fs::read_dir(&app).unwrap() {
        let path = entry.unwrap().path();
        let (name, file) = if path.is_dir() {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let file = if path.join("mod.rs").is_file() { path.join("mod.rs") } else { app.join(format!("{name}.rs")) };
            (name, file)
        } else {
            (path.file_stem().unwrap().to_string_lossy().into_owned(), path.clone())
        };
        let logic = top().join("src").join(&name);
        if !(logic.is_dir() || logic.with_extension("rs").is_file()) || !file.is_file() {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        if !text.contains(&format!("pub use jukebox_logic::{name}::*;")) {
            broken.push(format!("{}: no `pub use jukebox_logic::{name}::*;`", file.strip_prefix(top()).unwrap().display()));
        }
    }
    broken.sort();
    broken.dedup();
    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}
