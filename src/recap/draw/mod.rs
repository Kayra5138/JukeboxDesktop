//! The recap's cards drawn: the phone's ReportCards.tsx and MoreCards.tsx laid out by hand at a
//! card's size, and its views drawn on Canvas (GroundView.kt, SpiralView.kt, EmblemView.kt)
//! ported to Skia, which Android's Canvas is. Everything is measured in the card's unit, a 360th
//! of a story's width (`u`), so that the card on the page and the picture written out are one
//! design at two sizes; the page shows the picture itself, drawn at the size it is written out.

mod cards;
pub mod emblem;
pub mod ground;
mod more_cards;
pub mod paint;
pub mod random;
pub mod spiral;
pub mod text;

use std::collections::HashMap;

use skia_safe::{Canvas, Image, Rect};

use super::colour::{Lch, contrast, from_lch, mix, to_lch};
use super::ground::has_own_ground;
use super::palette::{Stops, card_palette, legible_stops, listener_palette};
use super::report::{Body, Card, Colours, Look, Size};
use text::{Laid, Style};

/// The pictures and colours the cards are drawn with: a cover for each track id the cards name,
/// the three colours read out of the covers the cards are dressed in, and a photograph of each
/// artist named where one was found, by the name as the cards spell it, with its terms.
#[derive(Default)]
pub struct Assets {
    pub covers: HashMap<String, Image>,
    pub tints: HashMap<String, Stops>,
    pub photos: HashMap<String, Image>,
    pub photo_terms: HashMap<String, super::photos::Photo>,
}

/// The paper the opening's band is: a little warm, so that it is paper and not a hole.
pub const PAPER: &str = "#f6f3ec";
pub const WHITE: &str = "#ffffff";
/// Every quieter line: white let through (SOFT, CARD_SOFT_ALPHA).
pub const SOFT: &str = "#ffffffd9";
/// The card's margin at its sides, in its units.
pub const PAD: f32 = 26.0;
/// How much of the figures' and the last card's height is their bright field.
const FIELD: f32 = 0.47;
const FIELD_CLOSING: f32 = 0.4;
/// Below this chroma a card's colour is a grey, with no hue of its own to make a field of.
const GREY_CHROMA: f64 = 6.0;
/// How much of a chart's card its leader's picture takes from the top, for five and for ten.
const LEADER_ART: f32 = 0.47;
const LEADER_ART_TEN: f32 = 0.34;
/// Where a story's heading begins and its name stands, as shares of its height (HEAD_AT, NAME_AT).
const HEAD_AT: f32 = 0.12;
const NAME_AT: f32 = 0.075;
/// The size of the signature's words.
const SIGNED: f32 = 18.0;
/// Where the app is to be found: the same in every language.
const HOME: &str = "github.com/Kayra5138/JukeboxAndroid";
/// The credit owed for the photographs, its last line this far over the very foot
/// (CREDIT_BELOW), and the room a card that is not a story makes for it under its name
/// (CREDIT_ROOM).
const CREDIT_BELOW: f32 = 8.0;
const CREDIT_ROOM: f32 = 44.0;
/// A story's shape, tall over wide.
const STORY_SHAPE: f32 = 16.0 / 9.0;
/// How many card units one of the phone's points is, a story written out 1080 wide on a
/// phone (2.8125 pixels a point, a unit 3 pixels): for the few lengths the phone writes in points
/// rather than in the card's units (a hair, a letter's spacing).
const POINT: f32 = 2.8125 / 3.0;

/// One card being drawn: its size and unit, its colours, how it is drawn, what it is drawn with.
pub struct Sheet<'a> {
    pub canvas: &'a Canvas,
    pub w: f32,
    pub h: f32,
    pub u: f32,
    pub pad: f32,
    pub look: &'a Look,
    pub stops: Stops,
    pub assets: &'a Assets,
}

impl Sheet<'_> {
    /// A cover by the track it is of.
    pub fn cover(&self, id: Option<&str>) -> Option<&Image> {
        id.and_then(|id| self.assets.covers.get(id))
    }

    /// An artist's picture (pictureFor): their photograph, else the cover of [sample], which is
    /// what the row showed before photographs, so that a chart where some have one does not read
    /// as broken.
    pub fn artist(&self, name: Option<&str>, sample: Option<&str>) -> Option<&Image> {
        name.and_then(|name| self.assets.photos.get(name)).or_else(|| self.cover(sample))
    }

    /// A length in the phone's points.
    pub fn pt(&self, points: f32) -> f32 {
        points * self.u * POINT
    }

    /// Writing [size] units large, of [weight], in [colour].
    pub fn style(&self, size: f32, weight: f32, colour: &str) -> Style {
        Style::new(size * self.u, weight, paint::ink(colour))
    }

    /// A time listened as the look says: minutes, or hours and minutes; short beside a row,
    /// whole under a name (useSpoken).
    pub fn spoken(&self, seconds: f64, whole: bool) -> String {
        let said = super::words::words();
        let minutes = super::report::minutes_in(seconds);
        if self.look.hours {
            crate::stats::period::format_duration(seconds)
        } else if whole {
            said.minutes(minutes)
        } else {
            said.minutes_short(minutes)
        }
    }
}

/// The colour the numbers of a chart are drawn in: the card's lightest, paler until it stands
/// out from the darkest as much as writing must (accentOn).
pub fn accent_on(stops: &Stops) -> String {
    let mut accent = mix(&stops[2], "#ffffff", 0.35);
    for _ in 0..6 {
        if contrast(&accent, &stops[0]) >= 4.5 {
            break;
        }
        accent = mix(&accent, "#ffffff", 0.3);
    }
    accent
}

/// The writing on paper: the card's darkest colour, darker still until it reads on the paper as
/// well as white reads on the colour (inkOn).
pub fn ink_on(stops: &Stops) -> String {
    let mut ink = stops[0].clone();
    for _ in 0..6 {
        if contrast(&ink, PAPER) >= 7.0 {
            break;
        }
        ink = mix(&ink, "#000000", 0.25);
    }
    ink
}

/// The bright field of the figures and the last card (fieldOf), worked out as the phone works it:
/// the card's lightest colour, or the theme's [accent] where that is a grey, made at least so
/// light and so strong, then lighter until the card's darkest reads on it. The phone's figures
/// are on a scale of a hundred where its colours' lightness is on one of one, so that the field
/// comes out white; kept so, as the phone draws it.
pub fn field_of(stops: &Stops, accent: &str) -> String {
    let own = to_lch(&stops[2]);
    let Lch { l, c, h } = if own.c < GREY_CHROMA { to_lch(accent) } else { own };
    let mut field = from_lch(Lch { l: l.max(70.0), c: if c < GREY_CHROMA { c } else { (c * 1.6).max(48.0) }, h });
    for _ in 0..8 {
        if contrast(&stops[0], &field) >= 4.5 {
            break;
        }
        field = mix(&field, "#ffffff", 0.2);
    }
    field
}

/// The colours a card is drawn in (paletteFor): the theme's where chosen, a listener's own, the
/// cover's made readable, or the card's fixed palette.
fn palette_for(card: &Card, assets: &Assets, look: &Look) -> Stops {
    if let Colours::Theme(stops) = &look.colours {
        return stops.clone();
    }
    if let Body::Listener { listener, .. } = &card.body {
        return legible_stops(&listener_palette(listener.kind).unwrap_or_else(|| card_palette("listener")));
    }
    if look.colours == Colours::Cover
        && let Some(tint) = card.tint.as_ref().and_then(|tint| assets.tints.get(tint))
    {
        return legible_stops(tint);
    }
    card_palette(card.kind())
}

/// Draws [card] on [canvas] at [width] by [height]: [whole] as it is written out, square at its
/// corners; otherwise rounded, as the card on the page is.
#[allow(clippy::too_many_arguments)]
pub fn draw(canvas: &Canvas, card: &Card, look: &Look, stamp: &str, stripes: &[f64], assets: &Assets, width: f32, height: f32, whole: bool) {
    let u = (width / 360.0).min(height / (360.0 * STORY_SHAPE));
    let pad = PAD * u;
    let story = look.size == Size::Story;
    // What is owed to the photographers on it, drawn onto the card itself: it is about to be a
    // file somebody posts, and nothing said round it survives that. None on a card of covers.
    let credits = super::photos::credits_on(card, &assets.photo_terms, &super::words::words());
    let foot = if story { pad.max(NAME_AT * height) } else { pad + if credits.is_some() { CREDIT_ROOM * u } else { 0.0 } };
    let top = if story { pad.max(HEAD_AT * height) } else { pad * 1.4 };
    let stops = palette_for(card, assets, look);
    let sheet = Sheet { canvas, w: width, h: height, u, pad, look, stops, assets };

    canvas.save();
    if !whole {
        canvas.clip_path(&paint::rounded(Rect::from_wh(width, height), 26.0 * u), None, true);
    }
    // The chart of songs' leader as the poster: its picture across the top.
    let leader = match &card.body {
        Body::Ranking { of: "tracks", entries, .. } => entries.first().and_then(|entry| sheet.cover(entry.sample.as_deref())),
        _ => None,
    };
    let art_height =
        if leader.is_some() { width.min(height * if look.rows > super::report::RANKED { LEADER_ART_TEN } else { LEADER_ART }) } else { 0.0 };
    let fielded = matches!(card.body, Body::Numbers { .. } | Body::Closing { .. });
    let closing = matches!(card.body, Body::Closing { .. });
    let field_height = if fielded { height * if closing { FIELD_CLOSING } else { FIELD } } else { 0.0 };
    let edge = if leader.is_some() { art_height } else { field_height } - top;

    // What the card is drawn on: the chosen ground, but for the cards with their own.
    let s = &sheet.stops;
    let ground_stops: Stops = if fielded {
        [s[0].clone(), s[0].clone(), s[0].clone()]
    } else if leader.is_some() {
        [s[0].clone(), s[0].clone(), s[1].clone()]
    } else {
        s.clone()
    };
    let backdrop = if has_own_ground(card) { "gradient" } else { look.backdrop };
    let seed = card.tint.clone().unwrap_or_else(|| card.kind().to_string());
    let down = leader.map(|_| art_height / height);
    ground::draw(canvas, width, height, backdrop, &ground_stops, down, sheet.cover(card.tint.as_deref()), stripes, &seed, u);
    if let Some(image) = leader {
        cards::leader_art(&sheet, image, art_height);
    }
    if fielded {
        canvas.draw_rect(Rect::from_wh(width, field_height), &paint::fill(paint::colour(&field_of(&sheet.stops, &look.accent))));
    }
    if let Body::Opening { wall, .. } = &card.body
        && !wall.is_empty()
        && look.wall > 0.0
    {
        cards::tone_wall(&sheet, wall);
    }
    // Readable on whatever is under it: in the card's darkest over a bright field, white with a
    // soft dark round it over a picture or a ground (`lifted`).
    let lifted = |style: Style| style.shadow(4.0 * u, [0, 0, 0, 153]);
    if look.home {
        let style = if fielded { sheet.style(8.5, 600.0, &sheet.stops[0]) } else { lifted(sheet.style(8.5, 600.0, SOFT)) };
        let home = text::cut(HOME, &style.spaced(sheet.pt(0.3)).centred(), width - 2.0 * pad, 1);
        home.draw(canvas, pad, 9.0 * u);
    }

    // The name and the period at the foot, one line in the middle, dots between.
    let words: Vec<String> = [
        look.name.then(|| vec!["JUKEBOX".to_string(), crate::words::format::upper(&super::words::words().recap)]),
        look.date.then(|| vec![crate::words::format::upper(stamp)]),
    ]
    .into_iter()
    .flatten()
    .flatten()
    .collect();
    let signature: Option<Laid> = (!words.is_empty()).then(|| {
        let style = lifted(sheet.style(SIGNED, 800.0, WHITE)).spaced(2.7 * u).centred();
        text::fitted(&words.join(" · "), &style, width - 2.0 * pad, 1, false)
    });
    let signed = signature.as_ref().map_or(0.0, |laid| laid.height + 12.0 * u);
    if let Some(laid) = &signature {
        laid.draw(canvas, pad, height - foot - laid.height);
    }
    // Under the name at the very foot, small, where it can never land on a name: three lines at
    // most, smaller where they will not fit, the last line on the box's foot.
    if let Some(credits) = &credits {
        let style = lifted(sheet.style(7.5, 500.0, SOFT).line(10.0 * u)).centred();
        let laid = text::fitted(credits, &style, width - 2.0 * pad, 3, false);
        laid.draw(canvas, pad, height - CREDIT_BELOW * u - laid.height);
    }
    // The body, between the top and the signature, a little room under it.
    let body = Rect::from_ltrb(pad, top, width - pad, height - foot - signed - 12.0 * u);
    match &card.body {
        Body::First { .. } | Body::Obsession { .. } | Body::NewFaces { .. } | Body::Album { .. } | Body::Months { .. } | Body::Listener { .. } => {
            more_cards::body(&sheet, card, body)
        }
        _ => cards::body(&sheet, card, body, edge / u),
    }
    canvas.restore();
}

/// A card drawn into a picture of [width] by [height] pixels: RGBA, its alpha premultiplied.
#[allow(clippy::too_many_arguments)]
pub fn picture(card: &Card, look: &Look, stamp: &str, stripes: &[f64], assets: &Assets, width: u32, height: u32, whole: bool) -> Option<Vec<u8>> {
    let mut surface = skia_safe::surfaces::raster_n32_premul((width as i32, height as i32))?;
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    draw(surface.canvas(), card, look, stamp, stripes, assets, width as f32, height as f32, whole);
    let info = skia_safe::ImageInfo::new((width as i32, height as i32), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Premul, None);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    surface.read_pixels(&info, &mut pixels, (width * 4) as usize, (0, 0)).then_some(pixels)
}
