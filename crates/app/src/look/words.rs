//! The words of Settings › Look's pages, the phone's own in the language in use (the words'
//! `look`, exported from its settings.ts, themes.ts and common.ts), and the desktop's own where
//! the phone's speak of the phone (following the system's light and dark; holding still "for
//! computers that stutter").

use std::collections::HashMap;

use serde::Deserialize;

use crate::words::counted::Counted;
use crate::LookWords;

#[derive(Deserialize, Clone)]
pub struct Titled {
    pub title: String,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct Shelves {
    pub hide: String,
    pub show: String,
}

#[derive(Deserialize, Clone)]
pub struct Sides {
    pub light: String,
    pub dark: String,
}

#[derive(Deserialize, Clone)]
pub struct Follow {
    pub note: String,
    pub side: Sides,
    pub crossed: String,
}

#[derive(Deserialize, Clone)]
pub struct Shuffle {
    pub title: String,
    pub note: String,
    pub tick: String,
    pub done: String,
    pub all: String,
    pub none: String,
    pub now: String,
    pub empty: String,
    pub split: Counted,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ThemeWords {
    pub shelves: Shelves,
    pub effects_note: String,
    pub plain_glass: Titled,
    pub follow: Follow,
    pub edit: String,
    pub shuffle: Shuffle,
    pub still_glass: String,
}

#[derive(Deserialize, Clone)]
pub struct Sample {
    pub title: String,
    pub line: String,
    pub chip: String,
    pub button: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CustomWords {
    pub preview: String,
    pub background: String,
    pub accent: String,
    pub surface: String,
    pub automatic: String,
    pub automatic_note: String,
    pub presets: String,
    pub hue: String,
    pub saturation: String,
    pub lightness: String,
    pub hex: String,
    pub note: String,
    #[serde(rename = "use")]
    pub use_: String,
    pub reset: String,
    pub sample: Sample,
    pub degrees: String,
    pub nudged: String,
    pub undone: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LayoutWords {
    pub auto_hide: String,
    pub auto_hide_note: String,
    pub tabs: HashMap<String, String>,
}

#[derive(Deserialize, Clone)]
pub struct ScrollBar {
    pub title: String,
    pub note: String,
    pub always: String,
    pub moving: String,
    pub never: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RowsWords {
    pub more_button: Titled,
    pub undo_offers: Titled,
    pub scroll_bar: ScrollBar,
}

#[derive(Deserialize, Clone)]
pub struct Words {
    pub theme: ThemeWords,
    pub custom: CustomWords,
    pub layout: LayoutWords,
    pub rows: RowsWords,
    pub still: Titled,
}

/// The words, in the language in use.
pub fn words() -> std::sync::Arc<Words> {
    crate::words::part("look")
}

/// What the colour code's box says while it is empty (the phone's HEX_HINT: a shape, no word).
const HEX_HINT: &str = "#rrggbb";

/// The words as the pages take them.
pub fn shown() -> LookWords {
    let w = words();
    let (t, c, l, r) = (&w.theme, &w.custom, &w.layout, &w.rows);
    let list = |items: &[&String]| -> slint::ModelRc<slint::SharedString> {
        slint::ModelRc::new(slint::VecModel::from(items.iter().map(|s| s.as_str().into()).collect::<Vec<slint::SharedString>>()))
    };
    LookWords {
        shelves_hide: t.shelves.hide.as_str().into(),
        shelves_show: t.shelves.show.as_str().into(),
        effects_note: t.effects_note.as_str().into(),
        plain_glass: t.plain_glass.title.as_str().into(),
        plain_glass_note: t.plain_glass.note.as_str().into(),
        follow: crate::words::own("followSystem").into(),
        follow_note: t.follow.note.as_str().into(),
        sides: list(&[&t.follow.side.light, &t.follow.side.dark]),
        crossed: t.follow.crossed.as_str().into(),
        edit: t.edit.as_str().into(),
        shuffle: t.shuffle.title.as_str().into(),
        shuffle_note: t.shuffle.note.as_str().into(),
        tick: t.shuffle.tick.as_str().into(),
        done: t.shuffle.done.as_str().into(),
        all: t.shuffle.all.as_str().into(),
        none: t.shuffle.none.as_str().into(),
        now: t.shuffle.now.as_str().into(),
        empty: t.shuffle.empty.as_str().into(),
        preview: c.preview.as_str().into(),
        automatic: c.automatic.as_str().into(),
        automatic_note: c.automatic_note.as_str().into(),
        presets: c.presets.as_str().into(),
        hue: c.hue.as_str().into(),
        saturation: c.saturation.as_str().into(),
        lightness: c.lightness.as_str().into(),
        hex: c.hex.as_str().into(),
        hex_hint: HEX_HINT.into(),
        custom_note: c.note.as_str().into(),
        r#use: c.use_.as_str().into(),
        reset: c.reset.as_str().into(),
        sample_title: c.sample.title.as_str().into(),
        sample_line: c.sample.line.as_str().into(),
        sample_chip: c.sample.chip.as_str().into(),
        sample_button: c.sample.button.as_str().into(),
        library: l.tabs.get("library").cloned().unwrap_or_default().into(),
        auto_hide: l.auto_hide.as_str().into(),
        auto_hide_note: l.auto_hide_note.as_str().into(),
        dots: r.more_button.title.as_str().into(),
        dots_note: r.more_button.note.as_str().into(),
        undo: r.undo_offers.title.as_str().into(),
        undo_note: r.undo_offers.note.as_str().into(),
        scroll_bar: r.scroll_bar.title.as_str().into(),
        scroll_bar_note: r.scroll_bar.note.as_str().into(),
        scroll_bar_ways: list(&[&r.scroll_bar.always, &r.scroll_bar.moving, &r.scroll_bar.never]),
        still: w.still.title.as_str().into(),
        // The phone's says "for phones that stutter".
        still_note: crate::words::own("stillNote").into(),
    }
}
