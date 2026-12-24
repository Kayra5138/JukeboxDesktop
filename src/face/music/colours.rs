//! The colour what moves with the music is drawn in (Spectrum.tsx's motionColourOf): one for
//! every motion but the clouds, which are the cover's own, in OKLCH as the
//! phone's colour.ts works (`crate::colour`), its numbers read out of Spectrum.tsx
//! (data/spectrum.json `numbers`).

use crate::colour::{Lch, from_lch, to_lch};

/// The black of a record, which its line is drawn on (CoverFace's disc).
pub const RECORD_BLACK: &str = "#111113";
/// Lighter than this, what the line is drawn over is light, and the line is dark.
const DARK_GROUND: f64 = 0.6;
/// How light the line is over what is dark, and how dark over what is light.
const SCOPE_LIGHT: f64 = 0.8;
const SCOPE_DARK: f64 = 0.38;
/// How colourful it is at the least, for the cover's colour to be seen in it.
const SCOPE_CHROMA: f64 = 0.13;
/// Less colourful than this, a cover is grey.
const GREY: f64 = 0.03;

/// The colour of what moves with the music: the hue of the colour the cover reads as on the whole
/// ([main]), made colourful enough to be seen as that colour, and as light or as dark as stands
/// out from [ground], what it is drawn over: the black of a record, the cover itself, the page
/// round it or under a cassette. A grey cover's is grey; before the cover is read, a grey that
/// stands out.
pub fn motion_colour_of(main: Option<&str>, ground: Option<&str>) -> String {
    let under = ground.map(to_lch);
    // Light over what is dark, dark over what is light.
    let l = if under.is_some_and(|under| under.l > DARK_GROUND) { SCOPE_DARK } else { SCOPE_LIGHT };
    let Some(main) = main else { return from_lch(Lch { l, c: 0., h: 0. }) };
    let lch = to_lch(main);
    from_lch(Lch { l, c: if lch.c < GREY { lch.c } else { lch.c.max(SCOPE_CHROMA) }, h: lch.h })
}

#[cfg(any(test, feature = "testing"))]
pub mod tests {
    use super::*;

    pub fn numbers() -> &'static [(&'static str, f64)] {
        &[
            ("DARK_GROUND", DARK_GROUND),
            ("SCOPE_LIGHT", SCOPE_LIGHT),
            ("SCOPE_DARK", SCOPE_DARK),
            ("SCOPE_CHROMA", SCOPE_CHROMA),
            ("GREY", GREY),
        ]
    }
}
