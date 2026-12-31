//! The rules every .slint file under ui/ keeps, so that each kind of thing is drawn one way
//! and changing it in its one place changes it everywhere. Each rule says
//! where the thing belongs instead; a file that breaks one is named with its line.

use std::fs;
use std::path::{Path, PathBuf};

/// The files that are where lengths and colours are written: everything else takes them from
/// these.
const MEASURES: &[&str] = &["theme.slint", "sizes.slint", "generated/measures.slint"];
/// The one length written elsewhere: the window telling `Sizes.hairline` how big a pixel of
/// the screen is, which a global cannot know.
const SCREEN_PIXEL: (&str, &str) = ("app.slint", "property <length> screen-pixel: 1phx;");
const COLOURS: &[&str] = &["theme.slint"];
/// The one file with presses of its own: Pressable's, Absorb's under a pane, and KeepsDrag's
/// round a box of text.
const PRESSES: &str = "presses.slint";
const PRESS_AREAS: usize = 3;
/// What Slint's own widgets may be used for: what scrolls. Anything else is one of ours.
// And Palette, read for the system's light or dark alone (SystemLook, following it).
const WIDGETS: &[&str] = &["ListView", "ScrollView", "Palette"];
/// The one file that takes them from Slint, giving them the mouse's drag.
const SCROLLS: &str = "scrolls.slint";

#[test]
fn lengths_come_from_measures_or_sizes() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        if MEASURES.iter().any(|m| file.ends_with(m)) || (file == SCREEN_PIXEL.0 && text == SCREEN_PIXEL.1) {
            continue;
        }
        for unit in ["px", "phx"] {
            for word in words_ending(&text, unit) {
                if word.trim_start_matches(['-', '+']).parse::<f64>().is_ok_and(|n| n != 0.0) {
                    broken.push(format!("{file}:{line}: {word}{unit}: take it from Measures or Sizes"));
                }
            }
        }
    }
    assert_none(broken);
}

#[test]
fn colours_come_from_the_theme() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        if COLOURS.iter().any(|c| file.ends_with(c)) {
            continue;
        }
        let hex = text.char_indices().any(|(i, c)| {
            c == '#' && text[i + 1..].chars().take_while(char::is_ascii_hexdigit).count() >= 3
        });
        if hex || ["rgb(", "rgba(", "hsv(", "Colors."].iter().any(|c| text.contains(c)) {
            broken.push(format!("{file}:{line}: a colour of its own: take it from Theme"));
        }
    }
    assert_none(broken);
}

#[test]
fn only_pressable_answers_a_press() {
    let mut broken = Vec::new();
    let mut presses = 0;
    for (file, line, text) in lines() {
        if text.contains("TouchArea") {
            if file.ends_with(PRESSES) {
                presses += 1;
            } else {
                broken.push(format!("{file}:{line}: a TouchArea of its own: use Pressable (or Absorb, KeepsDrag)"));
            }
        }
    }
    if presses != PRESS_AREAS {
        broken.push(format!("{PRESSES} has {presses} TouchAreas: Pressable's, Absorb's and KeepsDrag's are to be the only ones"));
    }
    assert_none(broken);
}

#[test]
fn writing_is_sized_by_measures() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        if let Some(at) = text.find("font-size:") {
            let value = text[at + "font-size:".len()..].trim();
            // The phone's TYPE, or one of the few sizes it writes outside it (Stats' headline
            // and chart), each in sizes.slint with where it comes from.
            if !value.starts_with("Measures.type-") && !value.starts_with("Sizes.type-") && !value.starts_with("root.") {
                broken.push(format!("{file}:{line}: font-size {value} is not one of Measures.type-* or Sizes.type-*"));
            }
        }
    }
    assert_none(broken);
}

/// Capitals are made by the language in use (`Words.upper`): Slint's to-uppercase knows no
/// language and took the dot off a Turkish i.
#[test]
fn capitals_come_from_the_language() {
    let broken = lines()
        .into_iter()
        .filter(|(_, _, text)| text.contains("to-uppercase()"))
        .map(|(file, line, _)| format!("{file}:{line}: to-uppercase() knows no language; use Words.upper(text, Words.tag)"))
        .collect();
    assert_none(broken);
}

/// Slint's own widgets only for what scrolls, and those only through scrolls.slint: Slint's
/// ScrollView and ListView do not scroll for a drag of the mouse, and no list did.
#[test]
fn slint_widgets_only_for_what_scrolls() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        if let Some(names) = text.strip_prefix("import {").filter(|_| text.contains("std-widgets")) {
            if file != SCROLLS {
                broken.push(format!("{file}:{line}: take ListView and ScrollView from {SCROLLS}, which scroll for a drag of the mouse"));
            }
            let names = names.split('}').next().unwrap_or_default();
            for name in names.split(',').map(|n| n.split(" as ").next().unwrap_or_default().trim()).filter(|n| !n.is_empty()) {
                if !WIDGETS.contains(&name) {
                    broken.push(format!("{file}:{line}: Slint's {name}: make it one of ours in controls.slint"));
                }
            }
        }
    }
    assert_none(broken);
}

/// Every scroller scrolls for a press dragged with the mouse, except while the pointer is over
/// something dragged itself (`Panning`, presses.slint): the scrollers of scrolls.slint, and each
/// bare Flickable told so where it stands.
#[test]
fn every_scroller_drags_with_the_mouse() {
    let mut broken = Vec::new();
    let all = lines();
    for (at, (file, line, text)) in all.iter().enumerate() {
        let scroller = text == "Flickable {" || text.ends_with(":= Flickable {") || text.contains("inherits StdListView") || text.contains("inherits StdScrollView");
        if !scroller {
            continue;
        }
        let mut depth = 1;
        let mut drags = false;
        for (other, _, inner) in &all[at + 1..] {
            if other != file || depth == 0 {
                break;
            }
            drags |= depth == 1 && inner == "mouse-drag-pan-enabled: Panning.allowed;";
            depth += inner.matches('{').count();
            depth -= inner.matches('}').count().min(depth);
        }
        if !drags {
            broken.push(format!("{file}:{line}: a scroller without mouse-drag-pan-enabled: Panning.allowed"));
        }
    }
    assert_none(broken);
}

/// What a tap does on the phone one click does here (a song played only at a
/// double click): nothing waits for a second click.
#[test]
fn one_click_does_what_a_tap_does() {
    let broken = lines()
        .into_iter()
        .filter(|(_, _, text)| text.contains("double-clicked"))
        .map(|(file, line, _)| format!("{file}:{line}: a double click; one click does what a tap does on the phone"))
        .collect();
    assert_none(broken);
}

/// Everything that moves holds still where the decoration is to (Settings › Motion, the phone's
/// "Hold the decoration still"): every animation's duration asks `Motion.still`, and a
/// new one that does not is found here rather than by someone it made unwell.
#[test]
fn every_animation_holds_still_when_asked() {
    let broken = lines()
        .into_iter()
        .filter(|(_, _, text)| text.trim_start().starts_with("animate ") && !text.contains("Motion.still"))
        .map(|(file, line, _)| format!("{file}:{line}: an animation that moves while held still; give its duration `Motion.still ? 0ms : …`"))
        .collect();
    assert_none(broken);
}

/// What moves by the window's clock rather than by `animate` (a press's turn, swell or beat: the
/// phone's Animated values that go out and come back, begun afresh at each press) goes through
/// `Moment` (moments.slint), which holds still with the decoration. The few that read
/// the clock themselves each say why they may.
#[test]
fn every_clocked_movement_holds_still_when_asked() {
    const CLOCKED: &[(&str, &str)] = &[
        ("moments.slint", "Moment itself, which asks Motion.still at every start"),
        ("app.slint", "the one clock what moves on and on is stepped by (Pacing), not run while held still"),
        ("presses.slint", "the ripple under a press, the flat wash instead while held still (`rippled`)"),
        ("controls.slint", "Busy's turning mark, which says something is being waited for"),
        ("mini-player.slint", "the bar's strip, which follows the pointer and springs back under it"),
        ("rack.slint", "the times of the pointer on the rack, for how fast a throw goes; it moves by Ticking"),
    ];
    let broken = lines()
        .into_iter()
        .filter(|(file, _, text)| text.contains("animation-tick()") && !CLOCKED.iter().any(|(own, _)| file == own))
        .map(|(file, line, _)| format!("{file}:{line}: moved by the clock outside Moment; start a `Moment` for it"))
        .collect();
    assert_none(broken);
}

/// A property watched by a `changed` handler is worked out at every turn of the event loop; one
/// reading `absolute-position` there left the window's presses landing nowhere in the headless
/// tests, nine of them (what moves with the music placing the cover). Where something is
/// within a component is read from the `x`/`y` of the elements on the way to it; `absolute-position`
/// only where a press asks for it.
#[test]
fn a_watched_property_reads_no_absolute_position() {
    let all = lines();
    let mut broken = Vec::new();
    for (at, (file, line, text)) in all.iter().enumerate() {
        let Some(rest) = text.strip_prefix("property <").or_else(|| text.split_once(" property <").map(|(_, rest)| rest)) else { continue };
        let Some(name) = rest.split_once("> ").and_then(|(_, rest)| rest.split(':').next()).map(str::trim) else { continue };
        // Its binding: this line, and where it opens a block, the lines to the block's end.
        let mut binding = text.clone();
        if text.ends_with('{') {
            binding.extend(all[at + 1..].iter().take_while(|(other, _, inner)| other == file && !inner.starts_with('}')).map(|(_, _, inner)| inner.as_str()));
        }
        let watched = all.iter().any(|(other, _, inner)| other == file && *inner == format!("changed {name} => {{"));
        if watched && binding.contains("absolute-position") {
            broken.push(format!("{file}:{line}: `{name}` is watched and reads absolute-position: read the x and y on the way"));
        }
    }
    assert_none(broken);
}

/// A child not placed (no `x`/`y`) hands its least and most size up to the element it is in,
/// and a Flickable is at most as large as what it holds: with few words the lyrics' view came out
/// as short as them and sank to the foot of its column. A Flickable is always placed.
#[test]
fn a_flickable_is_placed() {
    let mut broken = Vec::new();
    let all = lines();
    for (at, (file, line, text)) in all.iter().enumerate() {
        if !(text == "Flickable {" || text.ends_with(":= Flickable {")) {
            continue;
        }
        let mut depth = 1;
        let (mut x, mut y) = (false, false);
        for (other, _, inner) in &all[at + 1..] {
            if other != file || depth == 0 {
                break;
            }
            if depth == 1 {
                x |= inner.starts_with("x:");
                y |= inner.starts_with("y:");
            }
            depth += inner.matches('{').count();
            depth -= inner.matches('}').count().min(depth);
        }
        if !(x && y) {
            broken.push(format!("{file}:{line}: a Flickable with no x and y: place it, or its content sizes its parent"));
        }
    }
    assert_none(broken);
}

/// Slint rounds a clip only by a radius bound where the clip is (passes/clip.rs): a component
/// whose own root clips, its corner given from outside, clipped square (the panes'
/// light). Such a component takes its corner as a property of its own and binds it inside.
#[test]
fn a_component_that_clips_rounds_its_own_clip() {
    let mut broken = Vec::new();
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    collect(&ui, &mut files);
    for path in files {
        let name = path.strip_prefix(&ui).unwrap().to_string_lossy().replace('\\', "/");
        let source = fs::read_to_string(&path).unwrap();
        let mut component: Option<(usize, bool, bool)> = None;
        for (i, line) in source.lines().enumerate() {
            if line.contains("component ") && line.contains(" inherits Rectangle") && line.trim_end().ends_with('{') {
                component = Some((i + 1, false, false));
            } else if line == "}" {
                if let Some((at, true, false)) = component {
                    broken.push(format!("{name}:{at}: clips at its root with no border-radius bound inside it"));
                }
                component = None;
            } else if let Some((_, clips, rounds)) = component.as_mut() {
                // Its root's own lines: four spaces in.
                if line.starts_with("    ") && !line.starts_with("     ") {
                    *clips |= line.trim() == "clip: true;";
                    *rounds |= line.trim_start().starts_with("border-radius:");
                }
            }
        }
    }
    assert_none(broken);
}

/// A row's cover is centred in the row itself: from `parent.height` it stood half the
/// room above the first row and below the last too low, and left to the row's layout it stood
/// at the row's top.
#[test]
fn a_rows_cover_centres_on_the_row() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let source = fs::read_to_string(ui.join("media-row.slint")).unwrap();
    let row = source.split("export component MediaRow inherits MediaRowFrame").nth(1).expect("MediaRow is in media-row.slint");
    assert!(row.contains("y: (root.row-height - self.height) / 2;"), "media-row.slint: MediaRow's cover is to be centred on root.row-height");
}

/// What a .slint file may write in quotes that is not a word to anybody: signs the phone writes
/// the same in every language, and the app's own name.
const NOT_WORDS: &[&str] = &["A–Z", "Jukebox"];
/// Properties whose quoted values name a thing for the code (a page, a kind of field, a button
/// of the mini player, a path to draw), never shown; and calls given such a name.
const NAMES_FOR_CODE: &[&str] = &["kind", "id", "page", "commands", "buttons", "name", "wall-list"];
const CALLS_WITH_NAMES: &[&str] = &["Settings.open(", "Settings.open-found(", "SongMenu.ask(", "SongMenu.queue(", "SongMenu.carry(", "Carry.dropped(", "Upkeep.opened(", "Selecting.pick(", "Selecting.hold(", "Panel.go(", "Settings.title-of("];

/// No word anybody reads is written in a .slint file (the ten languages): every word comes
/// from the phone's tables or the desktop's own (src/words), into a global Rust fills; a word
/// written here would stay English whatever language is chosen.
#[test]
fn no_words_are_written_in_slint() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        if text.starts_with("import ") {
            continue;
        }
        for (start, end) in quoted(&text) {
            let inside = &text[start + 1..end];
            if !inside.chars().any(char::is_alphabetic) || NOT_WORDS.contains(&inside) {
                continue;
            }
            // A path's commands: its letters among its numbers (a word of path letters alone,
            // `Stats`, is still a word).
            if inside.chars().any(|c| c.is_ascii_digit()) && inside.chars().all(|c| "MLHVZACQSTmlhvzacqst0123456789 .,-".contains(c)) {
                continue;
            }
            let before = text[..start].trim_end();
            let after = text[end + 1..].trim_start();
            // A picture's file.
            if before.ends_with("@image-url(") {
                continue;
            }
            let compared = before.ends_with("==") || before.ends_with("!=") || after.starts_with("==") || after.starts_with("!=");
            // What the line sets: the property declared or bound, or the one assigned.
            let target = text.split([':', '=']).next().unwrap_or_default().trim();
            let target = target.rsplit([' ', '.', '>']).next().unwrap_or_default();
            // Or the field it is given to, in a struct written out (`{ title: …, page: "…" }`).
            let field = before.strip_suffix(':').map(|b| b.rsplit([' ', '{', ',', '(']).next().unwrap_or_default());
            let named = NAMES_FOR_CODE.contains(&target)
                || field.is_some_and(|field| NAMES_FOR_CODE.contains(&field))
                || CALLS_WITH_NAMES.iter().any(|call| before.ends_with(call))
                || inside.ends_with(".slint");
            if !compared && !named {
                broken.push(format!("{file}:{line}: \"{inside}\" is a word: take it from Words or the page's global (src/words)"));
            }
        }
    }
    assert_none(broken);
}

/// Where each quoted string in [text] starts and ends (the quotes' places).
fn quoted(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match (c, open) {
            ('\\', Some(_)) if !escaped => escaped = true,
            ('"', None) => open = Some(at),
            ('"', Some(start)) if !escaped => {
                out.push((start, at));
                open = None;
            }
            _ => escaped = false,
        }
    }
    out
}

/// Every line of every .slint file under ui/, with its comments taken off.
fn lines() -> Vec<(String, usize, String)> {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    collect(&ui, &mut files);
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let name = path.strip_prefix(&ui).unwrap().to_string_lossy().replace('\\', "/");
        let source = fs::read_to_string(&path).unwrap();
        for (i, line) in source.lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default().trim().to_string();
            if !code.is_empty() {
                out.push((name.clone(), i + 1, code));
            }
        }
    }
    out
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|e| e == "slint") {
            files.push(path);
        }
    }
}

/// The numbers written straight before [unit]: "12px" in "x: 12px + y" gives "12".
fn words_ending<'a>(text: &'a str, unit: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(unit) {
        let end = from + at;
        let start = text[..end]
            .rfind(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .map_or(0, |i| i + 1);
        if start < end {
            out.push(&text[start..end]);
        }
        from = end + unit.len();
    }
    out
}

fn assert_none(broken: Vec<String>) {
    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

/// Neither the pointer resting on a thing nor a press lays a wash over the whole of it: a wash over
/// every button and the whole of CoverFlow, as the mouse crossed them and again as they were pressed,
/// read as a fault ("nowhere"). The ripple, spreading from the press, is the one mark,
/// with the faint wash it lays while held down (Pressable's alone, never another's).
#[test]
fn neither_hover_nor_press_washes_a_thing() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        let looks = ["background", "opacity", "color"].iter().any(|word| text.contains(word));
        let hover = text.contains("has-hover") || text.contains("hovered");
        let press = text.contains(".pressed ?") || text.contains(".pressed &&");
        if looks && text.contains('?') && (hover || press) {
            broken.push(format!("{file}:{line}: a hover or a press changes how it looks: leave it to Pressable's ripple"));
        }
    }
    assert_none(broken);
}

/// Every file dialog's filter has a name: the desktop portal turned down one named "" and opened
/// no dialog at all, the button doing nothing (Choose a picture).
#[test]
fn a_file_dialogs_filter_has_a_name() {
    let mut broken = Vec::new();
    for folder in ["crates/app/src", "src"] {
        for entry in walk(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)) {
            let text = fs::read_to_string(&entry).unwrap_or_default();
            for (at, line) in text.lines().enumerate() {
                if line.contains(".add_filter(\"\"") {
                    broken.push(format!("{}:{}: a filter with no name", entry.display(), at + 1));
                }
            }
        }
    }
    assert_none(broken);
}

fn walk(folder: PathBuf) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
    found
}

/// No file of the repository holds what a merge left unsettled, its conflict's marks still in it.
#[test]
fn nothing_is_left_half_merged() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut broken = Vec::new();
    let mut files: Vec<PathBuf> = vec![top.join("CLAUDE.md"), top.join("README.md")];
    for folder in ["src", "crates/app/src", "ui", "docs", "tests"] {
        files.extend(walk_all(top.join(folder)));
    }
    for file in files {
        let text = fs::read_to_string(&file).unwrap_or_default();
        for (at, line) in text.lines().enumerate() {
            if line.starts_with("<<<<<<< ") || line.starts_with(">>>>>>> ") {
                broken.push(format!("{}:{}: a merge left unsettled", file.display(), at + 1));
            }
        }
    }
    assert_none(broken);
}

fn walk_all(folder: PathBuf) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk_all(path));
        } else if path.extension().is_some_and(|e| matches!(e.to_str(), Some("rs" | "slint" | "md" | "json"))) {
            found.push(path);
        }
    }
    found
}

/// The tabs are the tree down the left and nowhere else (three columns): no strip
/// of them over a page's bar and no rail is left to draw.
#[test]
fn the_tabs_are_the_tree_alone() {
    let broken = lines()
        .into_iter()
        .filter(|(_, _, text)| text.contains("TabStrip {") || text.contains("Rail {") || text.contains("from \"rail.slint\""))
        .map(|(file, line, _)| format!("{file}:{line}: tabs drawn elsewhere than the tree (columns.slint)"))
        .collect();
    assert_none(broken);
}

/// What lies behind the frame round the pages (the aurora's clouds, a breath's glow) lies behind
/// all of it, drawn in frame.slint's `BehindFrame`: drawn inside the player's column, the bar over
/// the page never saw it through its glass, and the frame read as three ("really
/// one whole"). No pane draws what is behind it.
#[test]
fn what_lies_behind_the_frame_is_drawn_behind_all_of_it() {
    let mut broken = Vec::new();
    for (file, line, text) in lines() {
        let allowed = ["frame.slint", "player.slint", "spectrum.slint"].iter().any(|name| file.ends_with(name));
        if text.contains("SpectrumStage") && !allowed {
            broken.push(format!("{file}:{line}: the player's stage drawn inside a pane: put it in frame.slint's BehindFrame"));
        }
    }
    assert_none(broken);
}

/// Every look of the library's views that src says (crates/app/src/sections.rs `set_look`) has its
/// own icon on the look button: the rack had none and showed the list's in both looks.
#[test]
fn every_look_has_its_icon() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sections = fs::read_to_string(root.join("crates/app/src/sections.rs")).unwrap();
    let page = fs::read_to_string(root.join("ui/pages/library.slint")).unwrap();
    let block = &sections[sections.find("let look = match view {").expect("the looks")..];
    let block = &block[..block.find("};").unwrap()];
    let mut broken = Vec::new();
    for look in block.split('"').skip(1).step_by(2) {
        if look != "list" && !page.contains(&format!("Library.look == \"{look}\" ? @image-url(\"../icons/look-{look}.svg\")")) {
            broken.push(format!("the look `{look}` has no icon of its own on the look button"));
        }
        if !root.join(format!("ui/icons/look-{look}.svg")).exists() {
            broken.push(format!("ui/icons/look-{look}.svg is missing"));
        }
    }
    assert_none(broken);
}

/// The window's frame is one glass (frame.slint `FrameGlass`, laid by the page's bar): the columns
/// and the bar are parts of it with no glass of their own (`framed`), and nothing else in them
/// blurs what is under it. Three panes each blurring on its own left a line where two met, however
/// they were laid ("one whole, no line between them").
#[test]
fn the_frame_is_one_glass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let columns = fs::read_to_string(root.join("ui/columns.slint")).unwrap();
    let page = fs::read_to_string(root.join("ui/page.slint")).unwrap();
    let mut broken = Vec::new();
    for column in ["NavColumn", "PlayerColumn"] {
        let body = &columns[columns.find(&format!("export component {column} inherits Pane {{")).expect(column)..];
        // The player's own glass only alone in the window, its mini mode, where no frame is.
        let own = if column == "PlayerColumn" { "framed: !root.alone;" } else { "framed: true;" };
        if !body[..body.find("\n}").unwrap()].contains(own) {
            broken.push(format!("{column} draws a glass of its own"));
        }
    }
    let bar = &page[page.find("export component PageBar inherits Pane {").expect("PageBar")..];
    let bar = &bar[..bar.find("\n}").unwrap()];
    if !bar.contains("framed: self.docked;") || !bar.contains("FrameGlass {") {
        broken.push("the page's bar does not lay the frame's one glass".into());
    }
    // No part of a lens either where it is docked: the lens bends with any of its parts, not its
    // strength alone, and each part of the frame bent what was behind it its own way.
    let glass = fs::read_to_string(root.join("ui/glass.slint")).unwrap();
    let pane = &glass[glass.find("export component Pane inherits Rectangle {").expect("Pane")..];
    for part in ["strength", "across", "fish", "zoom"] {
        if !pane.contains(&format!("backdrop-lens-{part}: root.lensed ?")) {
            broken.push(format!("a docked pane's lens `{part}` is not off"));
        }
    }
    for (file, line, text) in lines() {
        if (file.ends_with("columns.slint") || file.ends_with("page.slint")) && text.contains("backdrop-blur") {
            broken.push(format!("{file}:{line}: a blur of its own in the frame"));
        }
    }
    assert_none(broken);
}

/// A FocusScope hands the layout it stands in nothing of the size of what is in it
/// (the box asking for a list's name was nought high in its card, and the heading, the box and the
/// answer ran into each other). One holding something to draw is either sized itself (`height`)
/// or inside a Rectangle that is; one that only catches keys holds nothing.
#[test]
fn a_focus_scope_holding_something_is_sized() {
    let mut broken = Vec::new();
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    collect(&ui, &mut files);
    for path in files {
        let name = path.strip_prefix(&ui).unwrap().to_string_lossy().replace('\\', "/");
        let source = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = source.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            if !code.trim_end().ends_with("FocusScope {") {
                continue;
            }
            let indent = code.len() - code.trim_start().len();
            // What stands round it: the nearest line before it less far in that opens a block.
            let outer = lines[..i]
                .iter()
                .rev()
                .find(|l| {
                    let c = l.split("//").next().unwrap_or_default();
                    !c.trim().is_empty() && c.len() - c.trim_start().len() < indent && c.trim_end().ends_with('{')
                })
                .map(|l| l.trim())
                .unwrap_or_default();
            let mut sized = false;
            let mut holds = false;
            for inner in &lines[i + 1..] {
                let c = inner.split("//").next().unwrap_or_default();
                if c.trim().is_empty() {
                    continue;
                }
                let at = c.len() - c.trim_start().len();
                if at <= indent {
                    break;
                }
                if at == indent + 4 {
                    let t = c.trim();
                    sized |= t.starts_with("height:");
                    // An element in it, not a handler or a property.
                    holds |= t.ends_with('{') && !t.contains("=>") && !t.contains('(');
                }
            }
            let in_rectangle = outer == "Rectangle {" || outer.ends_with(":= Rectangle {");
            if holds && !sized && !in_rectangle && !code.contains("keys :=") {
                broken.push(format!("{name}:{}: a FocusScope holding something, unsized, in `{outer}`: size it, or put it in a Rectangle that is", i + 1));
            }
        }
    }
    assert_none(broken);
}

/// What stands on the chosen fill (`Mark`) is drawn in the colour made for it, onSelected, never in
/// a text colour of its own whatever the state: choosing's button kept its grey mark on the light
/// fill, all but gone (the phone's rule, haloOnFill). In a component that draws a
/// `Mark`, a mark's, words' or path's colour that is a text colour is chosen by the state.
#[test]
fn what_stands_on_the_chosen_fill_takes_its_colour() {
    let mut broken = Vec::new();
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut files = Vec::new();
    collect(&ui, &mut files);
    let texts = ["Theme.text-secondary", "Theme.text-muted", "Theme.text-faint", "Theme.text;"];
    for path in files {
        let name = path.strip_prefix(&ui).unwrap().to_string_lossy().replace('\\', "/");
        let source = fs::read_to_string(&path).unwrap();
        // Each component, from its head to the next one's.
        let starts: Vec<usize> = source.match_indices("component ").map(|(at, _)| at).collect();
        for (k, &start) in starts.iter().enumerate() {
            let end = starts.get(k + 1).copied().unwrap_or(source.len());
            let body = &source[start..end];
            if !body.contains(": Mark {") {
                continue;
            }
            let first = source[..start].lines().count();
            for (at, line) in body.lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default().trim();
                let colour = ["ink:", "color:", "fill:"].iter().any(|key| code.starts_with(key));
                if colour && texts.iter().any(|text| code.contains(text)) && !code.contains('?') {
                    broken.push(format!("{name}:{}: on the chosen fill, a text colour whatever the state: `on ? Theme.on-selected : …`", first + at));
                }
            }
        }
    }
    assert_none(broken);
}

/// A page of cards is changed in its place (`models::put_cards`), never given a list of cards
/// anew: they are of many heights, and the page would jump as one is ticked.
#[test]
fn a_page_of_cards_is_put_and_not_set_anew() {
    let setters: Vec<String> = lines()
        .iter()
        .filter(|(_, _, text)| text.contains("property <[CardGroupData]>") || text.contains("property <[ListCardData]>"))
        .filter_map(|(_, _, text)| text.split("]>").nth(1).map(|rest| rest.trim().trim_end_matches(';').replace('-', "_")))
        .map(|name| format!(".set_{name}("))
        .collect();
    assert!(setters.len() >= 3, "the pages of cards are not found: {setters:?}");
    let mut broken = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/app/src")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else { continue };
            // Other pages have cards of other kinds under the same name.
            if !text.contains("CardGroupData") && !text.contains("ListCardData") {
                continue;
            }
            for (at, line) in text.lines().enumerate() {
                let set = setters.iter().any(|setter| line.contains(setter.as_str()));
                if set && !line.contains("put_cards(") && !line.contains("ModelRc::default()") {
                    broken.push(format!("{}:{}: put it with models::put_cards", path.display(), at + 1));
                }
            }
        }
    }
    assert_none(broken);
}
