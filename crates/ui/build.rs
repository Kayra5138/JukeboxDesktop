//! Compiles the .slint files (ui/, at the top of the repository), first writing the measures
//! the Android app chose (theme/measures.json, from scripts/export-theme.mjs) as a Slint global
//! they import.

use std::fmt::Write;

use serde_json::Value;

/// The repository's top, where ui/ and theme/ are: this crate sits in crates/ui.
const TOP: &str = "../..";

fn main() {
    println!("cargo:rerun-if-changed={TOP}/theme/measures.json");
    write_measures();
    // With each element's name and kind beside it: the tests find the app's controls by what a
    // screen reader calls them and press, drag and step them in a window of Slint's own
    // (i-slint-backend-testing's ElementHandle needs it), and the tests and the app are built
    // from the same generated code.
    let config = slint_build::CompilerConfiguration::new().with_debug_info(true);
    slint_build::compile_with_config(format!("{TOP}/ui/app.slint"), config).expect("the .slint files compile");
}

/// Measures that are not lengths.
const UNITLESS: &[&str] = &["disabled"];

/// What is worked out from the measures at run time rather than written here: the corners
/// follow the roundness chosen, so they are the theme's (`Theme.radius-*`).
const LEFT_OUT: &[&str] = &["roundness", "radii"];

fn write_measures() {
    let json = std::fs::read_to_string(format!("{TOP}/theme/measures.json")).expect("theme/measures.json is there");
    let measures: serde_json::Map<String, Value> =
        serde_json::from_str(&json).expect("theme/measures.json is an object");

    let mut slint = String::from(
        "// Written by build.rs from theme/measures.json, the Android app's measures.ts.\n\
         // Not to be edited: change measures.ts there and run scripts/export-theme.mjs.\n\n\
         export global Measures {\n",
    );
    let mut names: Vec<_> = measures.iter().collect();
    names.sort_by(|a, b| a.0.cmp(b.0));
    for (name, value) in names {
        let name = kebab(name);
        if LEFT_OUT.contains(&name.as_str()) {
            continue;
        }
        match value {
            Value::Number(n) => property(&mut slint, &name, n.as_f64().unwrap()),
            Value::Object(parts) => {
                // `lines` holds a line's height for each size of writing: `line-body`.
                let stem = if name == "lines" { "line".to_string() } else { name.clone() };
                for (part, value) in parts {
                    if let Some(n) = value.as_f64() {
                        property(&mut slint, &format!("{stem}-{}", kebab(part)), n);
                    }
                }
            }
            _ => {}
        }
    }
    slint.push_str("}\n");

    std::fs::create_dir_all(format!("{TOP}/ui/generated")).unwrap();
    // Written only when it changes, so that a running hot reload is not woken for nothing.
    let path = format!("{TOP}/ui/generated/measures.slint");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(slint.as_str()) {
        std::fs::write(path, slint).unwrap();
    }
}

fn property(slint: &mut String, name: &str, value: f64) {
    if UNITLESS.contains(&name) {
        writeln!(slint, "    out property <float> {name}: {value};").unwrap();
    } else {
        writeln!(slint, "    out property <length> {name}: {value}px;").unwrap();
    }
}

/// `CARD_GAP` and `labelWidth` as Slint names them: `card-gap`, `label-width`.
fn kebab(name: &str) -> String {
    let mut out = String::new();
    let shouting = name.chars().all(|c| !c.is_lowercase());
    for (i, c) in name.chars().enumerate() {
        if c == '_' {
            out.push('-');
        } else if c.is_uppercase() && !shouting && i > 0 {
            out.push('-');
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}
