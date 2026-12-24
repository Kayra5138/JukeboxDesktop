//! Takes the themes' photographs that are in ui/backdrops into the program (src/backdrop.rs).
//! Whichever are there: those used with their maker's permission (theme/credits.json) are not under
//! the GPL, and a copy of the source without them builds all the same.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let folder = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("ui/backdrops");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut pictures: Vec<_> = std::fs::read_dir(&folder)
        .expect("ui/backdrops is there")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "jpg"))
        .collect();
    pictures.sort();
    let mut code = String::from("&[\n");
    for path in &pictures {
        let name = path.file_stem().unwrap().to_str().unwrap();
        // Written as Rust writes a string, a Windows path's backslashes escaped.
        writeln!(code, "    ({name:?}, include_bytes!({:?})),", path.to_str().unwrap()).unwrap();
    }
    code.push_str("]\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("backdrops.rs"), code).unwrap();
}
