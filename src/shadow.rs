//! The inset shadows a pane of glass is finished with, read from the CSS the Android app
//! writes them in (`inset <x> <y> <blur> <spread> <colour>`, paneFinishOf): a line of light
//! along its top, a ring inside its edge. Only inset ones, in pixels; anything else is an
//! error, never something like it, and the test reads every one of every theme.

use slint::Color;

use crate::theme::parse;

#[derive(Debug, PartialEq, Clone)]
pub struct Inset {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub colour: Color,
}

impl Inset {
    pub fn read(css: &str) -> Result<Inset, String> {
        let words: Vec<&str> = css.split_whitespace().collect();
        let [inset, x, y, blur, spread, colour] = words[..] else {
            return Err(format!("not an inset shadow of four lengths and a colour: {css}"));
        };
        if inset != "inset" || !colour.starts_with('#') {
            return Err(format!("not an inset shadow in a hex colour: {css}"));
        }
        let length = |word: &str| {
            let n = word.strip_suffix("px").unwrap_or(word);
            n.parse::<f32>()
                .ok()
                .filter(|_| word == "0" || word.ends_with("px"))
                .ok_or_else(|| format!("a length not in pixels: {css}"))
        };
        Ok(Inset { x: length(x)?, y: length(y)?, blur: length(blur)?, spread: length(spread)?, colour: parse(colour) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_inset_shadow() {
        assert_eq!(
            Inset::read("inset 0 -1px 0 0 #0b2a4a33").unwrap(),
            Inset { x: 0., y: -1., blur: 0., spread: 0., colour: parse("#0b2a4a33") }
        );
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        for css in ["0 1px 0 0 #fff", "inset 0 1em 0 0 #ffffff", "inset 0 1px 0 #ffffff", "inset 0 1px 0 0 white"] {
            assert!(Inset::read(css).is_err(), "{css} was read");
        }
    }

    #[test]
    fn reads_every_inset_of_every_theme() {
        let themes: serde_json::Value =
            serde_json::from_str(include_str!("../theme/themes.json")).unwrap();
        for theme in themes["themes"].as_array().unwrap() {
            let id = theme["id"].as_str().unwrap();
            let finish = theme.pointer("/glass/finish/insets").and_then(|i| i.as_array()).cloned();
            let mark = theme.pointer("/glass/mark/insets").and_then(|i| i.as_array()).cloned();
            let card = theme.pointer("/glass/card/insets").and_then(|i| i.as_array()).cloned();
            for css in finish.iter().flatten().chain(mark.iter().flatten()).chain(card.iter().flatten()) {
                if let Err(error) = Inset::read(css.as_str().unwrap()) {
                    panic!("{id}: {error}");
                }
            }
        }
    }
}
