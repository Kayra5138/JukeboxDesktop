//! The writing on a recap card: laid out by parley (the layout Slint itself uses, the system's
//! fonts found by fontique and run into one another where a script needs another, Japanese
//! after Latin) and drawn by Skia from the same font data, as Slint's own renderer draws it.
//! What React Native's Text did on the phone is done here by hand: a size, a weight, spacing
//! between letters, a line height of its own, at most so many lines with the rest cut off
//! (`numberOfLines`), or made smaller until it fits (the phone's FittedText), lines broken
//! evenly (`textBreakStrategy="balanced"`), a shadow round the letters (`lifted`).

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use parley::fontique::Blob;
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontWeight, Layout, LayoutContext, LineHeight, PositionedLayoutItem,
    StyleProperty,
};
use skia_safe::{Canvas, Color, Data, Font, FontMgr, MaskFilter, Paint, Point, Typeface};

/// The recap's poster type (POSTER_FONT): Fira Sans Condensed at its heaviest, the phone's own
/// copy, cut down to the scripts the app writes in; licensed under the SIL Open Font License.
const POSTER: &[u8] = include_bytes!("../../../ui/fonts/FiraSansCondensed-Heavy.ttf");

/// How the writing is set: the phone's style props, in pixels already.
#[derive(Debug, Clone)]
pub struct Style {
    pub size: f32,
    pub weight: f32,
    /// The poster type rather than the system's.
    pub poster: bool,
    /// Room after each letter (letterSpacing).
    pub spacing: f32,
    /// A line height of its own (lineHeight); the font's own otherwise.
    pub line: Option<f32>,
    pub align: Align,
    pub colour: [u8; 4],
    /// A soft dark round the letters, its blur radius and colour (textShadow).
    pub shadow: Option<(f32, [u8; 4])>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Centre,
}

impl Style {
    pub fn new(size: f32, weight: f32, colour: [u8; 4]) -> Style {
        Style { size, weight, poster: false, spacing: 0.0, line: None, align: Align::Start, colour, shadow: None }
    }
    pub fn poster(mut self) -> Style {
        self.poster = true;
        self
    }
    pub fn spaced(mut self, spacing: f32) -> Style {
        self.spacing = spacing;
        self
    }
    pub fn line(mut self, line: f32) -> Style {
        self.line = Some(line);
        self
    }
    pub fn centred(mut self) -> Style {
        self.align = Align::Centre;
        self
    }
    pub fn shadow(mut self, radius: f32, colour: [u8; 4]) -> Style {
        self.shadow = Some((radius, colour));
        self
    }
    /// The same at [share] of its size, its spacing and line with it.
    pub fn scaled(&self, share: f32) -> Style {
        Style { size: self.size * share, spacing: self.spacing * share, line: self.line.map(|line| line * share), ..self.clone() }
    }
}

struct Fonts {
    font: FontContext,
    layout: LayoutContext<()>,
    poster: String,
    manager: FontMgr,
    typefaces: HashMap<(u64, u32), Option<Typeface>>,
}

thread_local! {
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}

fn with_fonts<T>(work: impl FnOnce(&mut Fonts) -> T) -> T {
    FONTS.with(|fonts| {
        let mut fonts = fonts.borrow_mut();
        let fonts = fonts.get_or_insert_with(|| {
            let mut font = FontContext::new();
            let registered = font.collection.register_fonts(Blob::new(Arc::new(POSTER)), None);
            let poster = registered
                .first()
                .and_then(|(family, _)| font.collection.family_name(*family).map(str::to_string))
                .unwrap_or_else(|| "Fira Sans Condensed".into());
            Fonts { font, layout: LayoutContext::new(), poster, manager: FontMgr::new(), typefaces: HashMap::new() }
        });
        work(fonts)
    })
}

/// Writing laid out: its lines, how wide and tall, where its first capitals start and where its
/// last line stands.
pub struct Laid {
    layout: Layout<()>,
    style: Style,
    /// How wide the box it was laid out in is, for centring.
    pub width: f32,
    /// How far along it is drawn from where it is put: writing laid narrower than its box.
    shift: f32,
    pub height: f32,
    pub lines: usize,
    /// The widest line.
    pub widest: f32,
    /// The first line's baseline and the last's, from the top.
    pub first_baseline: f32,
    pub last_baseline: f32,
    /// How far under the top the first line's capitals begin.
    pub cap_top: f32,
}

/// [text] laid out in [style], broken to [width] where it is given.
pub fn lay(text: &str, style: &Style, width: Option<f32>) -> Laid {
    with_fonts(|fonts| {
        let family = if style.poster { format!("'{}', sans-serif", fonts.poster) } else { "sans-serif".to_string() };
        let mut builder = fonts.layout.ranged_builder(&mut fonts.font, text, 1.0, true);
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(family))));
        builder.push_default(StyleProperty::FontSize(style.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(if style.poster { 400.0 } else { style.weight })));
        builder.push_default(StyleProperty::LetterSpacing(style.spacing));
        builder.push_default(StyleProperty::Locale(parley::Language::parse(crate::words::tag()).ok()));
        if let Some(line) = style.line {
            builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(line)));
        }
        let mut layout: Layout<()> = builder.build(text);
        layout.break_all_lines(width);
        let alignment = if style.align == Align::Centre { Alignment::Center } else { Alignment::Start };
        layout.align(alignment, AlignmentOptions { align_when_overflowing: true, ..AlignmentOptions::default() });
        let lines: Vec<_> = layout.lines().map(|line| *line.metrics()).collect();
        let widest = lines.iter().map(|m| m.advance).fold(0.0, f32::max);
        let cap = cap_height(fonts, &layout);
        Laid {
            width: width.unwrap_or(widest),
            shift: 0.0,
            height: layout.height(),
            lines: lines.len(),
            widest,
            first_baseline: lines.first().map_or(0.0, |m| m.baseline),
            last_baseline: lines.last().map_or(0.0, |m| m.baseline),
            cap_top: lines.first().map_or(0.0, |m| m.baseline) - cap,
            layout,
            style: style.clone(),
        }
    })
}

/// How tall the capitals of the first run stand over its baseline.
fn cap_height(fonts: &mut Fonts, layout: &Layout<()>) -> f32 {
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                let size = run.run().font_size();
                if let Some(typeface) = typeface(fonts, run.run().font()) {
                    let (_, metrics) = Font::from_typeface(typeface, size).metrics();
                    if metrics.cap_height > 0.0 {
                        return metrics.cap_height;
                    }
                }
                return size * 0.7;
            }
        }
    }
    0.0
}

fn typeface(fonts: &mut Fonts, font: &parley::FontData) -> Option<Typeface> {
    let key = (font.data.id(), font.index);
    let manager = fonts.manager.clone();
    fonts
        .typefaces
        .entry(key)
        .or_insert_with(|| manager.new_from_data(Data::new_copy(font.data.data()), if font.index > 0 { Some(font.index) } else { None }))
        .clone()
}

/// [text] made smaller until it fits [width] in [lines] lines, never cut (FittedText), and
/// broken evenly where [balanced].
pub fn fitted(text: &str, style: &Style, width: f32, lines: usize, balanced: bool) -> Laid {
    let fits = |laid: &Laid| laid.lines <= lines && laid.widest <= width + 0.5;
    let whole = lay(text, style, Some(width));
    let laid = if fits(&whole) {
        whole
    } else {
        let (mut low, mut high) = (0.2f32, 1.0f32);
        for _ in 0..12 {
            let middle = (low + high) / 2.0;
            if fits(&lay(text, &style.scaled(middle), Some(width))) {
                low = middle;
            } else {
                high = middle;
            }
        }
        lay(text, &style.scaled(low), Some(width))
    };
    if balanced && laid.lines > 1 {
        let style = laid.style.clone();
        balance(text, &style, width, laid)
    } else {
        laid
    }
}

/// [text] in no more than [lines] lines, the rest cut off with an ellipsis (numberOfLines).
pub fn cut(text: &str, style: &Style, width: f32, lines: usize) -> Laid {
    let whole = lay(text, style, Some(width));
    if whole.lines <= lines && whole.widest <= width + 0.5 {
        return whole;
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        let tried: String = chars[..middle].iter().collect::<String>().trim_end().to_string() + "…";
        let laid = lay(&tried, style, Some(width));
        if laid.lines <= lines && laid.widest <= width + 0.5 {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    let kept: String = chars[..low].iter().collect::<String>().trim_end().to_string() + "…";
    lay(&kept, style, Some(width))
}

/// The narrowest width that still keeps [laid]'s number of lines, the lines as even as they come
/// (Android's balanced breaking), laid in the middle of [width] as the text is aligned.
fn balance(text: &str, style: &Style, width: f32, laid: Laid) -> Laid {
    let count = laid.lines;
    let (mut low, mut high) = (laid.widest / count as f32, width);
    for _ in 0..10 {
        let middle = (low + high) / 2.0;
        if lay(text, style, Some(middle)).lines <= count {
            high = middle;
        } else {
            low = middle;
        }
    }
    let mut even = lay(text, style, Some(high));
    if style.align == Align::Centre {
        // Placed as the whole width would have placed it: in the middle of it.
        even.shift = (width - high) / 2.0;
    }
    even.width = width;
    even
}

impl Laid {
    /// Draws the writing with its top left at ([x], [y]).
    pub fn draw(&self, canvas: &Canvas, x: f32, y: f32) {
        self.draw_in(canvas, x, y, self.style.colour);
    }

    /// Draws it in [colour] rather than its own.
    pub fn draw_in(&self, canvas: &Canvas, x: f32, y: f32, colour: [u8; 4]) {
        let x = x + self.shift;
        with_fonts(|fonts| {
            for line in self.layout.lines() {
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                    let Some(typeface) = typeface(fonts, run.run().font()) else { continue };
                    let mut font = Font::from_typeface(typeface, run.run().font_size());
                    font.set_subpixel(true);
                    font.set_edging(skia_safe::font::Edging::AntiAlias);
                    let synthesis = run.run().synthesis();
                    if synthesis.embolden() {
                        font.set_embolden(true);
                    }
                    let (ids, places): (Vec<u16>, Vec<Point>) =
                        run.positioned_glyphs().map(|glyph| (glyph.id as u16, Point::new(x + glyph.x, y + glyph.y))).unzip();
                    if let Some((radius, shade)) = self.style.shadow {
                        let mut paint = Paint::default();
                        paint.set_anti_alias(true);
                        paint.set_color(Color::from_argb(shade[3], shade[0], shade[1], shade[2]));
                        // Android's shadow radius, as the blur Skia's sigma is (ConvertRadiusToSigma).
                        paint.set_mask_filter(MaskFilter::blur(skia_safe::BlurStyle::Normal, 0.57735 * radius + 0.5, false));
                        canvas.draw_glyphs_at(&ids, skia_safe::canvas::GlyphPositions::Points(&places), Point::default(), &font, &paint);
                    }
                    let mut paint = Paint::default();
                    paint.set_anti_alias(true);
                    paint.set_color(Color::from_argb(colour[3], colour[0], colour[1], colour[2]));
                    canvas.draw_glyphs_at(&ids, skia_safe::canvas::GlyphPositions::Points(&places), Point::default(), &font, &paint);
                }
            }
        });
    }
}

/// The poster type's figure at a size of one: how tall its capitals stand, how far they are
/// under the line's top, and how wide [figure] is (the phone measures its `1` so).
pub fn poster_figure(figure: &str) -> (f32, f32, f32) {
    let probe = 100.0;
    let laid = lay(figure, &Style::new(probe, 400.0, [0, 0, 0, 255]).poster(), None);
    let cap = laid.first_baseline - laid.cap_top;
    let ascender = laid.first_baseline;
    (cap / probe, ascender / probe, laid.widest / probe)
}
