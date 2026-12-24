//! The themes, as the Android app has them (theme/themes.json, written from its
//! src/lib/theme by scripts/export-theme.mjs), and putting one of them into the window's
//! `Theme` global, which everything is drawn from.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::gradient::{Gradient, Side, rims};
use crate::shadow::Inset;
use crate::{AppWindow, GlassInset, GlassLight, RimLight, SkyLayer, Theme, ThemeTile};

pub use jukebox_logic::theme::*;

const THEMES: &str = include_str!("../../../theme/themes.json");

/// The phone the look was made on, a Galaxy S24 (density 450 of Android's 160 a point): the phone
/// gives its blurs in pixels of its screen, which are this many to one of its points, and a
/// point of the phone is a pixel of the desktop's measures.
const PHONE_DENSITY: f32 = 450. / 160.;

/// How wide a pane floating on that phone is, in its points: its screen (1080 pixels across)
/// less the room either side of the bar of what is playing (FLOATING_MARGIN, 8, in
/// src/lib/ui/miniPlayer.ts, which cannot be read from Node: it reads the database). The lens
/// was made for a pane this wide; a wider one is bent as this one with its middle drawn out.
const PHONE_PANE_WIDTH: f32 = 1080. / PHONE_DENSITY - 2. * 8.;

/// The blur the phone draws for [radius] pixels of its screen, as a Gaussian's deviation in
/// the desktop's measures (what `backdrop-blur` takes). FrostView blurs a strip drawn [shrunk]
/// times smaller by radius / shrunk there, and Android turns a radius into a deviation as Skia
/// does (0.57735 r + 0.5, RenderEffect.createBlurEffect).
fn phone_blur(radius: f32, shrunk: f32) -> f32 {
    let there = radius / shrunk;
    let deviation = if there > 0. { 0.57735 * there + 0.5 } else { 0. };
    deviation * shrunk / PHONE_DENSITY
}
const MEASURES: &str = include_str!("../../../theme/measures.json");

/// The themes worked out from what is around them that the desktop works out itself: from a few
/// colours (look::custom), from the cover playing and from the system's accent (look::worked).
pub const WORKED_HERE: [&str; 4] = ["custom", "cover", "coverLight", "material"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeData {
    pub id: String,
    /// Its name's place in the words' `themes` (the phone's i18n themes.ts).
    name_key: String,
    pub group: String,
    pub base: String,
    /// Worked out from what is around it (the cover, the phone's palette, the user's own
    /// colours); written with nothing around it until the desktop works these out.
    pub dynamic: bool,
    colours: HashMap<String, String>,
    glass: Glass,
    /// What is drawn behind the pages, as CSS layers, the first on top: the photograph made
    /// plain, for a theme with one, until the desktop draws it (now unused there).
    sky: Option<Vec<String>>,
    picture: Option<Picture>,
    /// The theme's page as its tile shows it: CSS layers over its colour, the first on top.
    page: Vec<String>,
    /// What the theme has beyond its palette and its glass (the phone's Effects), as far as the
    /// desktop draws it.
    effects: Option<Effects>,
}

/// The theme's Effects that are not its glass's: what starts the music, the warmth of the
/// whole window, the rain on its pane.
#[derive(Deserialize, Default)]
struct Effects {
    control: Option<Control>,
    /// The whole window lit at this colour temperature, in kelvin (Sepia: Effects.warmth).
    warmth: Option<f32>,
    /// Rain on the pane in front of its picture (Rainy glass: Effects.rain).
    #[serde(default)]
    rain: bool,
    /// The page's sky is the cover's, by day or by night (Cover glass: Effects.coverSky).
    #[serde(rename = "coverSky")]
    cover_sky: Option<String>,
    /// A card's inset shadows, the first colour in them its depth's shade (withDepth).
    shadow: Option<String>,
}

#[derive(Deserialize)]
struct Control {
    /// The fill of the button that starts the music and its sign (controlGo), where the theme
    /// has its own.
    go: Option<Go>,
}

#[derive(Deserialize)]
struct Go {
    fill: String,
    ink: String,
}

/// A theme's photograph: its name (src/backdrop.rs), where an upright window
/// cuts it across, and the CSS layers laid over it, the first on top.
#[derive(Deserialize)]
struct Picture {
    name: String,
    upright: Option<f32>,
    foot: Option<String>,
    over: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Glass {
    bar_wash: String,
    frosted_wash: String,
    magnify: Option<Magnify>,
    finish: Option<Finish>,
    mark: Option<Finish>,
    card: Option<Finish>,
    grain: Option<f32>,
    cover_wash: Option<f32>,
    veil: Option<f32>,
}

/// The light of a pane of glass as the phone draws it (paneFinishOf): CSS layers, the first
/// on top, and inset shadows.
#[derive(Deserialize)]
struct Finish {
    layers: Vec<String>,
    insets: Vec<String>,
}

#[derive(Deserialize)]
struct Magnify {
    lens: Lens,
    halo: Option<Halo>,
    veil: Option<String>,
    edge: Option<String>,
    /// The light its glass catches along the rim of a floating pane (Magnify.rim, paneRim).
    rim: Option<String>,
}

#[derive(Deserialize)]
struct Lens {
    /// How far out of focus, in pixels of the phone's screen (FrostView's radius).
    blur: f32,
    strength: f32,
    across: f32,
    fish: f32,
    zoom: f32,
}

/// The glow of the page's colour round writing on glass-magnify (lensHalo): how strong, and
/// how far it reaches in points (a text shadow's radius on the phone).
#[derive(Deserialize)]
struct Halo {
    strength: f32,
    radius: f32,
}

#[derive(Deserialize)]
struct Radii {
    check: f32,
    control: f32,
    card: f32,
    pill: f32,
    cover: f32,
}

/// A shelf the themes stand on in Settings: glass light, glass dark, flat light and so on. The
/// shelves have no names of their own (which is light and which dark is seen); the kinds they
/// stand under do ([Kind]).
#[derive(Deserialize)]
pub struct Group {
    pub id: String,
}

/// The kinds of theme the shelves stand under, in their order, as the phone's ThemeShelves has
/// them: glass, with what it costs said once under its name, then its light shelf
/// and its dark; flat, the same two shelves; the special ones, one shelf. Each its name's place
/// in the words' `themes`.
pub struct Kind {
    pub name_key: &'static str,
    pub costs: bool,
    pub shelves: &'static [&'static str],
}

pub const KINDS: [Kind; 3] = [
    Kind { name_key: "glassKind", costs: true, shelves: &["glassLight", "glassDark"] },
    Kind { name_key: "flatKind", costs: false, shelves: &["flatLight", "flatDark"] },
    Kind { name_key: "specialGroup", costs: false, shelves: &["special"] },
];

/// The themes' names and their kinds', in the language in use (the phone's themes.ts).
fn names() -> std::sync::Arc<HashMap<String, String>> {
    crate::words::part("themes")
}

impl Kind {
    /// The kind's name, in the language in use.
    pub fn name(&self) -> String {
        names().get(self.name_key).cloned().unwrap_or_else(|| self.name_key.to_string())
    }
}

#[derive(Deserialize)]
struct File {
    groups: Vec<Group>,
    themes: Vec<ThemeData>,
}

pub struct Themes {
    pub groups: Vec<Group>,
    pub all: Vec<ThemeData>,
    radii: HashMap<String, Radii>,
}

impl ThemeData {
    fn colour(&self, name: &str) -> Color {
        self.colours.get(name).map(|c| parse(c)).unwrap_or_default()
    }

    /// The theme's palette as written, each token's name and its colour.
    pub fn palette(&self) -> crate::look::custom::Palette {
        self.colours.iter().map(|(name, colour)| (name.clone(), colour.clone())).collect()
    }

    /// The theme's name, in the language in use.
    pub fn name(&self) -> String {
        names().get(&self.name_key).cloned().unwrap_or_else(|| self.id.clone())
    }

    /// The name of the theme's photograph, where it has one (src/backdrop.rs).
    pub fn picture_name(&self) -> Option<&str> {
        self.picture.as_ref().map(|picture| picture.name.as_str())
    }

    /// Whether its page is a photograph, which a plain page can stand in for (hasDrawnSky).
    pub fn has_picture(&self) -> bool {
        self.picture.is_some() || self.cover_sky().is_some()
    }

    /// Whether its page is the sky of the cover playing (Cover glass), by day (true) or by night.
    pub fn cover_sky(&self) -> Option<bool> {
        self.effects.as_ref().and_then(|e| e.cover_sky.as_deref()).map(|side| side == "day")
    }

    /// Whether the desktop draws it: a theme worked out from what is around it only where the
    /// desktop works it out (the Custom theme's colours, Cover glass's sky, Cover flat's and
    /// System colours' palettes: look::worked). Every one, now.
    pub fn drawable(&self) -> bool {
        !self.dynamic || WORKED_HERE.contains(&self.id.as_str()) || self.cover_sky().is_some()
    }

    /// The theme as its tile in Settings draws it (Sample on the phone): its page, and a card
    /// on it with two lines of its writing and its colour; in [made]'s colours where it is
    /// worked out from what is around it (the Custom theme from its few colours). What the
    /// shelves say of it is left to them.
    pub fn tile(&self, made: Option<&Made>) -> ThemeTile {
        let worked = made.and_then(|m| m.worked.as_ref());
        let own = worked.is_none_or(|w| w.own_finish);
        let (card_lights, card_insets) = finished(&self.id, self.glass.card.as_ref().filter(|_| own));
        let colour = |name: &str| made.and_then(|m| m.colours.get(name)).map_or_else(|| self.colour(name), |c| parse(c));
        ThemeTile {
            id: self.id.as_str().into(),
            name: self.name().into(),
            bg: colour("bg"),
            page: layers_of(&self.id, worked.map_or(&self.page, |w| &w.page)),
            surface: colour("surface"),
            border: colour("border"),
            text: colour("text"),
            muted: colour("textMuted"),
            accent: colour("accent"),
            card_lights,
            card_insets,
            ..Default::default()
        }
    }
}

impl Themes {
    pub fn load() -> Self {
        let File { groups, themes: all } = serde_json::from_str(THEMES).expect("theme/themes.json reads");
        let measures: Value = serde_json::from_str(MEASURES).expect("theme/measures.json reads");
        let radii = serde_json::from_value(measures["radii"].clone()).expect("the radii read");
        Themes { groups, all, radii }
    }

    pub fn get(&self, id: &str) -> Option<&ThemeData> {
        self.all.iter().find(|theme| theme.id == id)
    }

    /// Puts the theme [id] into the window, with its corners at the step of roundness
    /// [roundness] (`normal` the middle one) and the covers' at their own step [covers]
    /// (radiiAt(level, covers)); in [made]'s colours where the theme is worked out (the Custom
    /// theme), and with a plain page in place of a photograph where [plain] (withPlainSky: the
    /// theme's `sky`). False if there is no such theme.
    pub fn apply_as(&self, window: &AppWindow, id: &str, roundness: &str, covers: &str, made: Option<&Made>, plain: bool) -> bool {
        let Some(theme) = self.get(id) else { return false };
        let g = window.global::<Theme>();
        g.set_id(theme.id.as_str().into());
        g.set_dark(made.map_or(theme.base == "dark", |m| m.dark));

        let colour = |name: &str| made.and_then(|m| m.colours.get(name)).map_or_else(|| theme.colour(name), |c| parse(c));
        macro_rules! colours {
            ($($name:literal => $set:ident),* $(,)?) => { $( g.$set(colour($name)); )* };
        }
        colours! {
            "bg" => set_bg, "bar" => set_bar, "surface" => set_surface,
            "surfaceRaised" => set_surface_raised, "border" => set_border,
            "borderStrong" => set_border_strong, "text" => set_text,
            "textSecondary" => set_text_secondary, "textMuted" => set_text_muted,
            "textFaint" => set_text_faint, "textDisabled" => set_text_disabled,
            "primary" => set_primary, "onPrimary" => set_on_primary, "accent" => set_accent,
            "onAccent" => set_on_accent, "accentMuted" => set_accent_muted,
            "accentSoft" => set_accent_soft, "danger" => set_danger,
            "dangerSoft" => set_danger_soft, "success" => set_success,
            "successSoft" => set_success_soft, "warning" => set_warning, "scrim" => set_scrim,
            "pressed" => set_pressed, "switchTrack" => set_switch_track,
            "switchThumb" => set_switch_thumb, "selected" => set_selected,
            "onSelected" => set_on_selected, "outline" => set_outline,
        }

        if let Some(radii) = self.radii.get(roundness).or_else(|| self.radii.get("normal")) {
            g.set_radius_check(radii.check);
            g.set_radius_control(radii.control);
            g.set_radius_card(radii.card);
            g.set_radius_pill(radii.pill);
        }
        if let Some(radii) = self.radii.get(covers).or_else(|| self.radii.get("normal")) {
            g.set_radius_cover(radii.cover);
        }

        let magnify = theme.glass.magnify.as_ref();
        g.set_glass(magnify.is_some());
        // A worked palette's own washes, its page being its own colour (barWashOf).
        let worked = made.and_then(|m| m.worked.as_ref());
        g.set_bar_wash(parse(worked.map_or(&theme.glass.bar_wash, |w| &w.bar_wash)));
        let frosted = worked.map_or(&theme.glass.frosted_wash, |w| &w.frosted_wash);
        // A pane of glass-magnify is under the lens's own veil, other glass under the frosted wash.
        let veil = magnify.and_then(|m| m.veil.as_deref()).unwrap_or(frosted);
        g.set_frosted_wash(parse(veil));
        // paneEdge: glass-magnify's edge, or the outline where the theme draws one, or a line.
        let edge = magnify.and_then(|m| m.edge.as_deref()).map(parse).unwrap_or_else(|| {
            let outline = colour("outline");
            if outline.alpha() > 0 { outline } else { colour("border") }
        });
        g.set_pane_edge(edge);
        // What sets a pane apart outside its edge, the theme family's way (look::outside).
        let shade = theme.effects.as_ref().and_then(|e| e.shadow.as_deref()).and_then(|css| {
            css.split_whitespace().find(|word| word.starts_with('#')).map(|word| word.trim_end_matches(',').to_string())
        });
        let colour_hex = |name: &str| made.and_then(|m| m.colours.get(name)).cloned().or_else(|| theme.colours.get(name).cloned()).unwrap_or_default();
        let outside = crate::look::outside::outside_of(&crate::look::outside::Facts {
            id: &theme.id,
            dark: made.map_or(theme.base == "dark", |m| m.dark),
            glass_edge: magnify.and_then(|m| m.edge.as_deref()),
            border: &colour_hex("border"),
            text: &colour_hex("text"),
            outline: &colour_hex("outline"),
            shade: shade.as_deref(),
        });
        let paint = |css: &str| if css.is_empty() { Color::from_argb_u8(0, 0, 0, 0) } else { parse(css) };
        g.set_outside_shade(paint(&outside.shade));
        g.set_outside_reach(outside.reach);
        g.set_outside_drop(outside.drop);
        g.set_outside_ring(paint(&outside.ring));
        g.set_outside_ring_width(outside.ring_width);
        // The glints along the rim of a floating pane, seen through its edge (paneRim).
        let rim: Vec<RimLight> = magnify
            .and_then(|m| m.rim.as_deref())
            .and_then(|css| rims(css).map_err(|e| eprintln!("{}: {e}", theme.id)).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|r| RimLight { x: r.x, y: r.y, reach: r.reach, from: r.from, to: r.to })
            .collect();
        g.set_rims(ModelRc::new(VecModel::from(rim)));
        // The whole window lit warm where the theme says (Effects.warmth, useWarmWindow): its
        // gains over everything drawn, covers and pictures with the rest; the window drawn again
        // whole, so that nothing is left under the old filter.
        let warmth = theme.effects.as_ref().and_then(|e| e.warmth).map(crate::warmth::gains);
        if i_slint_core::window_gains::get() != warmth {
            i_slint_core::window_gains::set(warmth);
            window.window().request_redraw();
        }
        // What starts the music: the theme's own, or a quiet button's (controlGo).
        // A worked palette without the light of its theme has none of its depth (System colours).
        let own = worked.is_none_or(|w| w.own_finish);
        let go = theme.effects.as_ref().filter(|_| own).and_then(|e| e.control.as_ref()).and_then(|c| c.go.as_ref());
        g.set_go_fill(go.map_or_else(|| colour("surfaceRaised"), |go| parse(&go.fill)));
        g.set_go_ink(go.map_or_else(|| colour("text"), |go| parse(&go.ink)));
        let (lights, insets) = finished(&theme.id, theme.glass.finish.as_ref().filter(|_| own));
        g.set_pane_lights(lights);
        g.set_pane_insets(insets);
        let mark = match worked {
            Some(w) => w.mark.as_ref().map(|m| Finish { layers: m.layers.clone(), insets: m.insets.clone() }),
            None => theme.glass.mark.as_ref().map(|m| Finish { layers: m.layers.clone(), insets: m.insets.clone() }),
        };
        let (lights, insets) = finished(&theme.id, mark.as_ref());
        g.set_mark_lights(lights);
        g.set_mark_insets(insets);
        // A card over a page: the frost without a lens (CardGlass), the theme's surface finish.
        g.set_card_wash(parse(frosted));
        let (lights, insets) = finished(&theme.id, theme.glass.card.as_ref().filter(|_| own));
        g.set_card_lights(lights);
        g.set_card_insets(insets);
        // A pane of glass-magnify blurs by its lens's own radius on a strip at half the size;
        // other glass by 20 on one an eighth the size (Frosted.tsx RADIUS, FrostView shrink).
        // JUKEBOX_BLUR_OFF: glass with no blur, to see what the blur does (docs/BUILDING.md, Measuring).
        let blurs = std::env::var_os("JUKEBOX_BLUR_OFF").is_none();
        g.set_blur(if !blurs { 0. } else { match magnify {
            Some(m) => phone_blur(m.lens.blur, 2.),
            None => phone_blur(20., 8.),
        } });
        g.set_card_blur(if blurs { phone_blur(20., 8.) } else { 0. });
        g.set_grain(theme.glass.grain.unwrap_or(0.));
        // Behind the player (PlayerSheet, CoverPage on the phone): the app out of focus by the
        // theme's veil, at most seven, and the cover out of focus under its wash of the page.
        g.set_cover_wash(theme.glass.cover_wash.unwrap_or(0.));
        g.set_veil(theme.glass.veil.unwrap_or(0.).min(7.));
        // JUKEBOX_LENS_OFF: glass with no lens, to see what the lens does (docs/BUILDING.md, Measuring).
        let lens = magnify.map(|m| &m.lens).filter(|_| std::env::var_os("JUKEBOX_LENS_OFF").is_none());
        g.set_lens_strength(lens.map_or(0., |l| l.strength));
        g.set_lens_across(lens.map_or(0., |l| l.across));
        g.set_lens_fish(lens.map_or(0., |l| l.fish));
        g.set_lens_zoom(lens.map_or(0., |l| l.zoom));
        g.set_lens_width(PHONE_PANE_WIDTH);
        // The glow round writing on glass-magnify, as a box (Slint draws no
        // shadow round letters): the page's colour as strong as the theme says, out of focus as
        // a text shadow of that radius is on the phone, given as CSS's blur, twice the deviation.
        let halo = magnify.and_then(|m| m.halo.as_ref()).filter(|_| lens.is_some());
        let bg = colour("bg");
        g.set_halo_colour(halo.map_or(Color::from_argb_u8(0, 0, 0, 0), |h| {
            Color::from_argb_u8((h.strength * 255.) as u8, bg.red(), bg.green(), bg.blue())
        }));
        g.set_halo_blur(halo.map_or(0., |h| 2. * phone_blur(h.radius * PHONE_DENSITY, 1.)));

        // Behind the pages: over the photograph its layers, without one (or with a plain page
        // asked for in its place) the photograph made plain.
        let picture = theme.picture.as_ref().filter(|_| !plain);
        let sky = match (picture, worked) {
            (Some(picture), _) => &picture.over,
            // A worked palette's page, its glow and its colour.
            (None, Some(w)) => &w.page,
            (None, None) => theme.sky.as_ref().unwrap_or(&theme.page),
        };
        g.set_sky(layers_of(&theme.id, sky));
        g.set_picture(picture.map_or("".into(), |p| p.name.as_str().into()));
        // Rain on its pane, over the photograph alone: a plain page has none (src/rain).
        g.set_rain(picture.is_some() && theme.effects.as_ref().is_some_and(|e| e.rain));
        g.set_picture_across(picture.and_then(|p| p.upright).unwrap_or(-1.));
        // The photograph cut to the window (src/backdrop).
        crate::backdrop::theme_is(window, picture.map(|p| p.name.as_str()), picture.and_then(|p| p.upright).unwrap_or(-1.));
        // Cover glass: its sky the cover's, made here (src/cover_sky), plain where asked.
        let ink = ["text", "textSecondary", "textMuted", "textFaint", "accent"];
        let colour_hex = |name: &str| made.and_then(|m| m.colours.get(name)).cloned().or_else(|| theme.colours.get(name).cloned()).unwrap_or_default();
        crate::cover_sky::theme_is(
            window,
            theme.cover_sky().map(|day| crate::cover_sky::Side {
                id: theme.id.clone(),
                day,
                plain,
                palette: crate::cover_sky::Palette { bg: colour_hex("bg"), ink: ink.iter().map(|name| colour_hex(name)).collect() },
            }),
        );
        // What the foot of the window fades to: the picture's foot as it is seen, else the page.
        g.set_page_foot(picture.and_then(|p| p.foot.as_deref()).map_or(colour("bg"), parse));
        true
    }
}

/// A theme's palette worked out as the app runs (the Custom theme's, look::custom; Cover flat's
/// and System colours', look::worked), and whether it came out dark; for the last two also its
/// washes, its page and its marks.
pub struct Made {
    pub dark: bool,
    pub colours: crate::look::custom::Palette,
    pub worked: Option<jukebox_logic::look::worked::Worked>,
}

impl Made {
    pub fn worked(worked: jukebox_logic::look::worked::Worked) -> Self {
        Made { dark: worked.dark, colours: worked.colours.clone(), worked: Some(worked) }
    }
}

/// A finish (a pane's light, a mark's) as Slint draws it: its layers, the lowest first, and its
/// inset shadows. One that cannot be read is left out and said; the tests read every one, so
/// it is never so in a build.
fn finished(id: &str, finish: Option<&Finish>) -> (ModelRc<GlassLight>, ModelRc<GlassInset>) {
    let lights: Vec<GlassLight> = finish
        .iter()
        .flat_map(|f| f.layers.iter().rev())
        .filter_map(|css| Gradient::read(css).map_err(|e| eprintln!("{id}: {e}")).ok())
        .map(|layer| {
            let (side, depth) = match &layer {
                Gradient::Edge { from, depth, .. } => (
                    match from {
                        Side::Top => 1,
                        Side::Bottom => 2,
                        Side::Left => 3,
                        Side::Right => 4,
                    },
                    *depth,
                ),
                _ => (0, 0.),
            };
            GlassLight { side, depth, brush: layer.brush() }
        })
        .collect();
    let insets: Vec<GlassInset> = finish
        .iter()
        .flat_map(|f| f.insets.iter())
        .filter_map(|css| Inset::read(css).map_err(|e| eprintln!("{id}: {e}")).ok())
        .map(|i| GlassInset { x: i.x, y: i.y, blur: i.blur, spread: i.spread, colour: i.colour })
        .collect();
    (ModelRc::new(VecModel::from(lights)), ModelRc::new(VecModel::from(insets)))
}

/// CSS layers, the first on top, as Slint draws them over the whole of something
/// (`Layers` in glass.slint): the lowest first. One that cannot be read, or that is light from
/// an edge (a pane's, not a page's), is left out and said; the tests read every one.
pub(crate) fn layers_of(id: &str, css: &[String]) -> ModelRc<SkyLayer> {
    let layers: Vec<SkyLayer> = css
        .iter()
        .rev()
        .filter_map(|css| Gradient::read(css).map_err(|e| eprintln!("{id}: {e}")).ok())
        .filter_map(|layer| {
            let (round, x, y) = match layer {
                Gradient::Radial { x, y, .. } | Gradient::Ellipse { x, y, .. } => (true, x, y),
                Gradient::Linear { .. } => (false, 0., 0.),
                Gradient::Edge { .. } => {
                    eprintln!("{id}: light from an edge on a page");
                    return None;
                }
            };
            Some(SkyLayer { round, x, y, brush: layer.brush() })
        })
        .collect();
    ModelRc::new(VecModel::from(layers))
}
