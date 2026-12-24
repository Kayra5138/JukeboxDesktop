//! The gradients the themes are written with, read from the CSS the Android app writes them
//! in, every stop where it is. Only the forms the themes use: a gradient this does not read
//! is an error, never something like it, and the test at the foot
//! reads every gradient of every theme.
//!
//! A full CSS engine (lightningcss) would read far more than the themes will ever write; these
//! few forms are read here instead.

use i_slint_core::graphics::{GradientStop, LinearGradientBrush, RadialGradientBrush};
use slint::{Brush, Color};

use crate::theme::parse;

#[derive(Debug, PartialEq)]
pub enum Gradient {
    /// `linear-gradient(<angle>deg, <colour> <n>%, …)`: along the angle as CSS has it
    /// (180deg runs from the top down).
    Linear { angle: f32, stops: Vec<(Color, f32)> },
    /// `radial-gradient(circle at <x>% <y>%, <colour> <n>%, …)`: a circle round a point given
    /// as shares of the box, reaching to the box's farthest corner as CSS's does.
    Radial { x: f32, y: f32, stops: Vec<(Color, f32)> },
    /// `radial-gradient(ellipse at <x>% <y>%, <colour> <n>%, …)`: an ellipse round a point,
    /// reaching the box's farthest corner with the shape of the farthest sides' ellipse, as CSS's
    /// does and React Native draws it (RadialGradient.kt `radiusToCorner`): √2 times as wide and
    /// as tall as the box's farthest sides from the point, which is Slint's own ellipse in a box
    /// centred on the point (`radii_or_default`). A flat theme's glows (withDepth).
    Ellipse { x: f32, y: f32, stops: Vec<(Color, f32)> },
    /// `linear-gradient(<0|90|180|270>deg, <colour> <n>px, …)` ending in nothing: light coming
    /// in from one edge [depth] deep and none past it, as the phone turns a blurred inset shadow
    /// into (softShadow.ts). Its stops are shares of the depth; drawn in a band that deep along
    /// the edge it comes from.
    Edge { from: Side, depth: f32, stops: Vec<(Color, f32)> },
}

/// The edge a light comes in from.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Gradient {
    pub fn read(css: &str) -> Result<Gradient, String> {
        let css = css.trim();
        let (kind, inside) = css
            .strip_suffix(')')
            .and_then(|c| c.split_once('('))
            .ok_or_else(|| format!("not a gradient: {css}"))?;
        let mut parts = inside.split(',').map(str::trim);
        let head = parts.next().unwrap_or_default();
        let parts: Vec<&str> = parts.collect();
        if parts.len() < 2 {
            return Err(format!("fewer than two stops: {css}"));
        }
        if kind.trim() == "linear-gradient" && parts.iter().all(|part| part.ends_with("px")) {
            return edge(head, &parts).map_err(|why| format!("{why}: {css}"));
        }
        let stops = parts.into_iter().map(stop).collect::<Result<Vec<_>, _>>()?;
        match kind.trim() {
            "linear-gradient" => {
                let angle = head
                    .strip_suffix("deg")
                    .and_then(|a| a.parse().ok())
                    .ok_or_else(|| format!("an angle not in degrees: {css}"))?;
                Ok(Gradient::Linear { angle, stops })
            }
            "radial-gradient" => {
                let (round, at) = match (head.strip_prefix("circle at "), head.strip_prefix("ellipse at ")) {
                    (Some(at), _) => (true, at),
                    (_, Some(at)) => (false, at),
                    _ => return Err(format!("a radial gradient not round a point: {css}")),
                };
                let (x, y) = point(at).ok_or_else(|| format!("a centre not in percent: {css}"))?;
                Ok(if round { Gradient::Radial { x, y, stops } } else { Gradient::Ellipse { x, y, stops } })
            }
            other => Err(format!("a gradient of a kind not read: {other}")),
        }
    }

    /// The gradient as Slint draws it. A radial one is centred in the box it is drawn in: put
    /// the box round its point with `Gradient::Radial`'s x and y (see `Sky` in app.slint).
    pub fn brush(&self) -> Brush {
        let stops = |stops: &[(Color, f32)]| {
            stops.iter().map(|&(color, position)| GradientStop { color, position }).collect::<Vec<_>>()
        };
        match self {
            Gradient::Linear { angle, stops: s } => {
                Brush::LinearGradient(LinearGradientBrush::new(*angle, stops(s)))
            }
            Gradient::Radial { stops: s, .. } => {
                Brush::RadialGradient(RadialGradientBrush::new_circle(stops(s)))
            }
            Gradient::Ellipse { stops: s, .. } => {
                Brush::RadialGradient(RadialGradientBrush::new_ellipse(stops(s)))
            }
            // Along the band, from the edge it comes from inwards.
            Gradient::Edge { from, stops: s, .. } => {
                let angle = match from {
                    Side::Top => 180.,
                    Side::Bottom => 0.,
                    Side::Left => 90.,
                    Side::Right => 270.,
                };
                Brush::LinearGradient(LinearGradientBrush::new(angle, stops(s)))
            }
        }
    }
}

/// Light from an edge: the angle says which (CSS: 180deg runs down, so from the top), the last
/// stop how deep, and it must end in nothing or it would not stop at the band's end.
fn edge(head: &str, parts: &[&str]) -> Result<Gradient, String> {
    let from = match head {
        "180deg" => Side::Top,
        "0deg" => Side::Bottom,
        "90deg" => Side::Left,
        "270deg" => Side::Right,
        _ => return Err("light in pixels from no edge".into()),
    };
    let stops = parts
        .iter()
        .map(|part| {
            let (colour, at) = part.split_once(' ').ok_or("a stop with no place")?;
            let at = at.trim().strip_suffix("px").and_then(|n| n.parse::<f32>().ok());
            match (colour.starts_with('#'), at) {
                (true, Some(at)) => Ok((parse(colour), at)),
                _ => Err("a stop not a hex colour at a pixel"),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (last, depth) = *stops.last().unwrap();
    if last.alpha() != 0 || depth <= 0. {
        return Err("light that does not end in nothing".into());
    }
    let stops = stops.into_iter().map(|(colour, at)| (colour, at / depth)).collect();
    Ok(Gradient::Edge { from, depth, stops })
}

/// `<x>% <y>%`: a point as shares of a box.
fn point(at: &str) -> Option<(f32, f32)> {
    let mut xy = at.split_whitespace().map(percent);
    match (xy.next(), xy.next(), xy.next()) {
        (Some(Ok(x)), Some(Ok(y)), None) => Some((x, y)),
        _ => None,
    }
}

/// A glint of light along the rim of a pane of glass (`Magnify.rim`, Obsidian's): an ellipse
/// round a point of the pane (`x`, `y`, shares of it) going from [from] there to [to] [reach]
/// points away, seen through the pane's edge alone (paneRim). Points, as React Native reads a
/// stop in pixels: a share of the longer of the ellipse's two radii, so that the glint is
/// [reach] long along that one and shorter along the other in the ellipse's shape
/// (RadialGradient.kt, `getFixedColorStops` with the larger radius).
#[derive(Debug, PartialEq, Clone)]
pub struct Rim {
    pub x: f32,
    pub y: f32,
    pub reach: f32,
    pub from: Color,
    pub to: Color,
}

/// `radial-gradient(ellipse at <x>% <y>%, <colour> 0px, <colour> <n>px), …`: the glints of a
/// rim, as the themes write them; any other form is refused.
pub fn rims(css: &str) -> Result<Vec<Rim>, String> {
    let mut out = Vec::new();
    for one in css.split("), ").map(|one| one.trim_end_matches(')')) {
        let inside = one
            .strip_prefix("radial-gradient(ellipse at ")
            .ok_or_else(|| format!("a rim not an ellipse round a point: {css}"))?;
        let parts: Vec<&str> = inside.split(',').map(str::trim).collect();
        let stop = |text: &str| -> Option<(Color, f32)> {
            let (colour, at) = text.split_once(' ')?;
            let at = at.trim().strip_suffix("px")?.parse::<f32>().ok()?;
            colour.starts_with('#').then(|| (parse(colour), at))
        };
        match (parts.as_slice(), parts.first().and_then(|at| point(at))) {
            ([_, first, last], Some((x, y))) => match (stop(first), stop(last)) {
                (Some((from, 0.)), Some((to, reach))) if reach > 0. => out.push(Rim { x, y, reach, from, to }),
                _ => return Err(format!("a rim's stops not from 0px to a length: {css}")),
            },
            _ => return Err(format!("a rim not of two stops round a point: {css}")),
        }
    }
    Ok(out)
}

/// `#rrggbbaa 40%`: a colour and where it stands, as a share of the way.
fn stop(text: &str) -> Result<(Color, f32), String> {
    let (colour, at) = text.split_once(' ').ok_or_else(|| format!("a stop with no place: {text}"))?;
    if !colour.starts_with('#') {
        return Err(format!("a stop's colour not in hex: {text}"));
    }
    Ok((parse(colour), percent(at.trim())?))
}

fn percent(text: &str) -> Result<f32, String> {
    text.strip_suffix('%')
        .and_then(|n| n.parse::<f32>().ok())
        .map(|n| n / 100.)
        .ok_or_else(|| format!("not in percent: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_linear_gradient() {
        let g = Gradient::read("linear-gradient(90deg, #b3d0ff59 0%, #f0c4e659 100%)").unwrap();
        assert_eq!(
            g,
            Gradient::Linear {
                angle: 90.,
                stops: vec![(parse("#b3d0ff59"), 0.), (parse("#f0c4e659"), 1.)]
            }
        );
    }

    #[test]
    fn reads_a_radial_gradient_round_a_point() {
        let g = Gradient::read("radial-gradient(circle at 12% 10%, #090012e6 0%, #09001200 60%)").unwrap();
        assert_eq!(
            g,
            Gradient::Radial {
                x: 0.12,
                y: 0.1,
                stops: vec![(parse("#090012e6"), 0.), (parse("#09001200"), 0.6)]
            }
        );
    }

    #[test]
    fn refuses_what_it_cannot_read_rather_than_guessing() {
        for css in [
            "linear-gradient(180deg, #ffffff80 0px, #ffffff40 48px)",
            "linear-gradient(45deg, #ffffff80 0px, #ffffff00 48px)",
            "linear-gradient(to bottom, #fff 0%, #000 100%)",
            "radial-gradient(ellipse, #fff 0%, #000 100%)",
            "radial-gradient(ellipse 30px 20px at 50% 50%, #fff 0%, #000 100%)",
            "conic-gradient(#fff 0%, #000 100%)",
            "linear-gradient(180deg, #fff 0%)",
        ] {
            assert!(Gradient::read(css).is_err(), "{css} was read");
        }
    }

    #[test]
    fn reads_an_ellipse_round_a_point() {
        let g = Gradient::read("radial-gradient(ellipse at 50% 100%, #c8784a14 0%, #c8784a00 45%)").unwrap();
        assert_eq!(
            g,
            Gradient::Ellipse { x: 0.5, y: 1., stops: vec![(parse("#c8784a14"), 0.), (parse("#c8784a00"), 0.45)] }
        );
    }

    #[test]
    fn reads_the_glints_of_a_rim() {
        let css = "radial-gradient(ellipse at 30% 0%, #c39cffff 0px, #c39cff00 110px), radial-gradient(ellipse at 70% 100%, #ff86cce6 0px, #ff86cc00 60px)";
        assert_eq!(
            rims(css).unwrap(),
            vec![
                Rim { x: 0.3, y: 0., reach: 110., from: parse("#c39cffff"), to: parse("#c39cff00") },
                Rim { x: 0.7, y: 1., reach: 60., from: parse("#ff86cce6"), to: parse("#ff86cc00") },
            ]
        );
        for css in [
            "radial-gradient(circle at 30% 0%, #fff 0px, #fff0 110px)",
            "radial-gradient(ellipse at 30% 0%, #fff 10px, #fff0 110px)",
            "radial-gradient(ellipse at 30% 0%, #fff 0%, #fff0 100%)",
            "radial-gradient(ellipse at 30% 0%, #fff 0px, #fff8 50px, #fff0 110px)",
        ] {
            assert!(rims(css).is_err(), "{css} was read");
        }
    }

    #[test]
    fn reads_light_from_an_edge() {
        let g = Gradient::read("linear-gradient(0deg, #ff2f8c27 0px, #ff2f8c00 11px)").unwrap();
        assert_eq!(
            g,
            Gradient::Edge {
                from: Side::Bottom,
                depth: 11.,
                stops: vec![(parse("#ff2f8c27"), 0.), (parse("#ff2f8c00"), 1.)]
            }
        );
    }

    /// Every gradient the desktop draws from the themes: each theme's sky, and the sheen on
    /// its panes of glass. A theme written in a form not read here breaks this, not the window.
    #[test]
    fn reads_every_gradient_the_themes_draw() {
        let themes: serde_json::Value =
            serde_json::from_str(include_str!("../theme/themes.json")).unwrap();
        for theme in themes["themes"].as_array().unwrap() {
            let id = theme["id"].as_str().unwrap();
            let sky = theme["sky"].as_array().cloned().unwrap_or_default();
            let over = theme.pointer("/picture/over").and_then(|o| o.as_array()).cloned().unwrap_or_default();
            let finish = theme.pointer("/glass/finish/layers").and_then(|l| l.as_array()).cloned();
            let mark = theme.pointer("/glass/mark/layers").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            let card = theme.pointer("/glass/card/layers").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            let page = theme["page"].as_array().cloned().unwrap_or_default();
            // Glass is drawn over a sky and has its light: a glass theme without them was not
            // exported whole.
            if theme["group"].as_str().unwrap().starts_with("glass") {
                assert!(!sky.is_empty() && finish.is_some(), "{id}: glass with no sky or no light");
            }
            for css in sky.iter().chain(&over).chain(&mark).chain(&card).chain(&page).chain(finish.iter().flatten()) {
                if let Err(error) = Gradient::read(css.as_str().unwrap()) {
                    panic!("{id}: {error}");
                }
            }
            if let Some(rim) = theme.pointer("/glass/magnify/rim").and_then(|r| r.as_str()) {
                if let Err(error) = rims(rim) {
                    panic!("{id}: {error}");
                }
            }
        }
    }
}
