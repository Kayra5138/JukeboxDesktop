//! What the app carries that others made, and what it draws from the Android app's files:
//! every photograph has its maker credited, and every theme's photograph is one the app can
//! draw: what comes from the phone is carried whole or refused.

use std::fs;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn json(file: &str) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(root().join(file)).unwrap()).unwrap()
}

#[test]
fn every_photograph_has_its_credit() {
    let credits = json("theme/credits.json");
    let credited: Vec<&str> =
        credits["credits"].as_array().unwrap().iter().map(|c| c["use"].as_str().unwrap()).collect();
    for entry in fs::read_dir(root().join("ui/backdrops")).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        let name = file.strip_suffix(".jpg").unwrap_or(&file);
        assert!(credited.contains(&name), "ui/backdrops/{file} has no credit in theme/credits.json");
    }
}

/// A theme's photograph is in ui/backdrops, from where build.rs takes it into the program, or is
/// one a copy may go without (`permission`: the maker's leave is for Jukebox, not under the GPL).
#[test]
fn every_themes_photograph_can_be_drawn() {
    let credits = json("theme/credits.json");
    let themes = json("theme/themes.json");
    for theme in themes["themes"].as_array().unwrap() {
        let Some(name) = theme.pointer("/picture/name").and_then(|n| n.as_str()) else { continue };
        let id = theme["id"].as_str().unwrap();
        let credit = credits["credits"].as_array().unwrap().iter().find(|c| c["use"] == name);
        let may_be_absent = credit.is_some_and(|c| c["licence"] == "permission");
        assert!(may_be_absent || root().join(format!("ui/backdrops/{name}.jpg")).exists(), "{id}: no ui/backdrops/{name}.jpg");
    }
}

/// macOS calls a downloaded app whose bundle is not signed "damaged" and offers only the Trash; the
/// packager signs it only when told as whom, and the build looks at what it made.
#[test]
fn the_mac_app_is_signed() {
    let manifest = fs::read_to_string(root().join("crates/app/Cargo.toml")).unwrap();
    let mac = manifest.split("[package.metadata.packager.macos]").nth(1).expect("no macOS part");
    let mac = mac.split("\n[").next().unwrap();
    assert!(mac.lines().any(|line| line.starts_with("signing-identity = ")), "the macOS package has no signing-identity");
    let build = fs::read_to_string(root().join(".github/workflows/build.yml")).unwrap();
    assert!(build.contains("codesign --verify --deep --strict"), "the build does not check the Mac app's signature");
}

/// A shortcut on Windows shows the icon in the program it opens, not the installer's: the build
/// puts it there, and looks that it is there.
#[test]
fn the_windows_program_has_its_icon() {
    let script = fs::read_to_string(root().join("crates/app/build.rs")).unwrap();
    assert!(script.contains(".set_icon(\"../../packaging/icons/icon.ico\")"), "crates/app/build.rs puts no icon in the program");
    assert!(root().join("packaging/icons/icon.ico").exists());
    let build = fs::read_to_string(root().join(".github/workflows/build.yml")).unwrap();
    assert!(build.contains("ExtractIconEx"), "the build does not look for the program's icon");
}
