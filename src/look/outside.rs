//! What sets a pane apart from the page outside its edge ("something outside the
//! panes, only outside, to show they stand apart from the rest of the page"), by the kind of theme,
//! since no one way suits them all. The phone has nothing outside a pane (Android cut every outer
//! shadow off); this is the desktop's own, worked out from what each theme already has rather than
//! written theme by theme:
//!
//! - glass, light: the soft wide shade the glass casts on its picture, in the theme's own dark tone
//!   (its line's colour);
//! - glass, dark: the light its coloured edge spills, as strong as the edge is (Sundown's pink,
//!   Abyss's teal, Amber's gold; Glass and Aurora faint); Rainy glass fainter and closer, a mist;
//! - flat, light, and Sepia: paper lifted off paper, a short shade in the theme's own shade colour
//!   (its depth's, withDepth);
//! - flat, dark: a shade is not seen there, so a dark hairline outside and the page darkening a
//!   little round it;
//! - Pure black: only a grey hairline (nothing is darker than its page, and no light on OLED);
//! - High contrast: a thick plain line, nothing else.
//!
//! The Custom theme, System colours and Adaptive take the flat rule of their side.

use crate::colour::{parse, with_alpha};

/// What is drawn outside a pane: a shade fading out over [reach] points from its edge, [drop] more
/// below and as much less above (a lifted thing's), and a ring of [ring_width] round it. Colours
/// `#rrggbbaa`; an empty one, none.
#[derive(Debug, Clone, PartialEq)]
pub struct Outside {
    pub shade: String,
    pub reach: f32,
    pub drop: f32,
    pub ring: String,
    pub ring_width: f32,
}

/// What a theme has to work it out from.
pub struct Facts<'a> {
    pub id: &'a str,
    pub dark: bool,
    /// Its glass's edge, where it is a glass theme (Magnify.edge).
    pub glass_edge: Option<&'a str>,
    pub border: &'a str,
    pub text: &'a str,
    pub outline: &'a str,
    /// The colour of a card's shade in its depth (the first colour of Effects.shadow), if any.
    pub shade: Option<&'a str>,
}

/// The colour at [alpha] of [colour]'s own (its alpha set aside).
fn at(colour: &str, alpha: f64) -> String {
    let rgb = parse(colour).map(|(rgb, _)| crate::colour::to_hex(rgb)).unwrap_or_else(|| "#000000".into());
    with_alpha(&rgb, alpha)
}

fn alpha_of(colour: &str) -> f64 {
    parse(colour).map_or(1.0, |(_, alpha)| alpha)
}

const NONE: &str = "";

pub fn outside_of(theme: &Facts) -> Outside {
    let none = |shade: String, reach: f32, drop: f32| Outside { shade, reach, drop, ring: NONE.into(), ring_width: 0.0 };
    let line = |ring: String, width: f32| Outside { shade: NONE.into(), reach: 0.0, drop: 0.0, ring, ring_width: width };
    match theme.id {
        "contrast" => return line(at(theme.outline, 1.0), 2.0),
        "black" => return line(with_alpha(theme.outline, 1.0), 1.0),
        _ => {}
    }
    match (theme.glass_edge, theme.dark) {
        // Glass over a light picture: the shade it casts, wide and soft, in its own dark tone.
        (Some(_), false) => none(at(theme.border, 0.22), 26.0, 8.0),
        // Glass over a dark picture: its edge's light spilling out, as strong as the edge.
        (Some(edge), true) => {
            let strength = (alpha_of(edge) * 0.9).min(0.4);
            if theme.id == "rain" {
                none(at(edge, strength * 0.6), 16.0, 0.0)
            } else {
                none(at(edge, strength), 22.0, 0.0)
            }
        }
        // Paper off paper: a short shade in the theme's own shade colour.
        (None, false) => none(at(theme.shade.unwrap_or(theme.text), 0.16), 14.0, 5.0),
        // Dark and flat: a dark hairline, the page darker a little round it.
        (None, true) => Outside { shade: "#00000047".into(), reach: 16.0, drop: 0.0, ring: "#000000d9".into(), ring_width: 1.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn themes() -> Vec<Value> {
        let file: Value = serde_json::from_str(include_str!("../../theme/themes.json")).unwrap();
        file["themes"].as_array().unwrap().clone()
    }

    fn of(theme: &Value) -> Outside {
        let colour = |name: &str| theme["colours"][name].as_str().unwrap_or("#000000");
        let shade = theme["effects"]["shadow"].as_str().and_then(|css| css.split_whitespace().find(|word| word.starts_with('#')).map(|w| w.trim_end_matches(',')));
        outside_of(&Facts {
            id: theme["id"].as_str().unwrap(),
            dark: theme["base"] == "dark",
            glass_edge: theme["glass"]["magnify"]["edge"].as_str(),
            border: colour("border"),
            text: colour("text"),
            outline: colour("outline"),
            shade,
        })
    }

    fn find(id: &str) -> Outside {
        of(themes().iter().find(|theme| theme["id"] == id).unwrap())
    }

    /// Every theme is set apart some way, each family its own.
    #[test]
    fn every_theme_is_set_apart_its_familys_way() {
        for theme in themes() {
            let outside = of(&theme);
            assert!(!outside.shade.is_empty() || !outside.ring.is_empty(), "{}", theme["id"]);
        }
        // Glass, light: a shade below, in the theme's own dark tone, not grey.
        let frost = find("frost");
        assert!(frost.drop > 0.0 && frost.ring.is_empty() && frost.shade.starts_with("#1b254a"), "{frost:?}");
        // Glass, dark: its edge's colour, the faint edge fainter.
        let (sundown, glass) = (find("sundown"), find("glass"));
        assert!(sundown.shade.starts_with("#ff2f8c") && sundown.drop == 0.0, "{sundown:?}");
        assert!(alpha_of(&glass.shade) < alpha_of(&sundown.shade));
        assert!(alpha_of(&find("rain").shade) < alpha_of(&find("abyss").shade), "the rain a mist");
        // Flat, light: a short lifted shade; Sepia the same in its warm tone.
        let light = find("light");
        assert!(light.drop > 0.0 && light.reach < frost.reach && light.ring.is_empty(), "{light:?}");
        assert!(!find("sepia").shade.starts_with("#1a1a2e"), "Sepia's own tone");
        // Flat, dark: a dark line and the page darker round it.
        let dusk = find("dusk");
        assert!(dusk.ring_width > 0.0 && !dusk.shade.is_empty() && dusk.drop == 0.0, "{dusk:?}");
        // Pure black and high contrast: lines alone, the latter thick.
        let (black, contrast) = (find("black"), find("contrast"));
        assert!(black.shade.is_empty() && black.ring_width == 1.0);
        assert!(contrast.shade.is_empty() && contrast.ring_width == 2.0);
        // Worked out by their side: the Custom theme (dark by default) as flat dark.
        assert_eq!(find("custom").ring_width, 1.0);
    }
}
