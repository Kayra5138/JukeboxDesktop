# Third-party notices

What Jukebox Desktop carries that others made. The list of the themes' photographs is written
from the Android app's `src/lib/about/credits.ts` (exported to `theme/credits.json`), so that
both apps credit the same people for the same pictures; `tests/assets.rs` holds every picture
in `ui/backdrops/` to having its line there.

## The themes' photographs

| Work | Where it is used | Licence |
|---|---|---|
| ["Orb Waves"](https://perfecthue.com/wallpapers/orb-waves) by Jason Benjamin, PerfectHue | The picture `aero` behind its theme, in `ui/backdrops/aero.jpg` | Used with its maker's permission (see below) |
| [A photograph](https://wordpress.org/photos/photo/7716a27f58/) by Md Mahmudul hasan, WordPress Photo Directory | The picture `sundown` behind its theme, its colours edited, in `ui/backdrops/sundown.jpg` | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| ["DORFic 4K"](https://perfecthue.com/wallpapers/dorfic-4k) by Jason Benjamin, PerfectHue | The picture `dorfic` behind its theme, in `ui/backdrops/dorfic.jpg` | Used with its maker's permission (see below) |
| ["Cobalt Tech Waves"](https://perfecthue.com/wallpapers/cobalt-tech-waves) by Jason Benjamin, PerfectHue | The picture `frost` behind its theme, in `ui/backdrops/frost.jpg` | Used with its maker's permission (see below) |
| ["Deep Blue Mist"](https://perfecthue.com/wallpapers/deep-blue-mist) by Jason Benjamin, PerfectHue | The picture `night` behind its theme, in `ui/backdrops/night.jpg` | Used with its maker's permission (see below) |
| Shinjuku in the rain, a photograph by a friend of the author, who asked not to be named | The picture `rain` behind its theme, cut to the window, darkened and the faces in it blurred, in `ui/backdrops/rain.jpg` | Used with its maker's permission, given to the author; not for reuse |
| ["Neon jellyfish under a black light"](https://wordpress.org/photos/photo/12161f866d/) by mdburnette, WordPress Photo Directory | The picture `abyss` behind its theme, its colours edited, in `ui/backdrops/abyss.jpg` | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| ["Panoramic view of the rainforest in Sarapiquí"](https://wordpress.org/photos/photo/8266a5c34d/) by Juan Pablo Vega Murillo, WordPress Photo Directory | The picture `grove` behind its theme, its colours edited, in `ui/backdrops/grove.jpg` | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| ["Wave Ripples - Amber"](https://perfecthue.com/wallpapers/wave-ripples-amber) by Jason Benjamin, PerfectHue | The picture `amber` behind its theme, in `ui/backdrops/amber.jpg` | Used with its maker's permission (see below) |
| ["Obsidienne 20"](https://commons.wikimedia.org/wiki/File:Obsidienne_20.jpg) by Renhour48, Wikimedia Commons | The picture `obsidian` behind its theme, its colours edited, in `ui/backdrops/obsidian.jpg` | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| ["Cherry blossoms in bloom"](https://wordpress.org/photos/photo/26241e5bcb/) by annezazu, WordPress Photo Directory | The picture `sakura` behind its theme, its colours edited, in `ui/backdrops/sakura.jpg` | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| ["Sea Waves - Alt"](https://perfecthue.com/wallpapers/sea-waves-alt) by Jason Benjamin, PerfectHue | The picture `seaglass` behind its theme, its colours edited, in `ui/backdrops/seaglass.jpg` | Used with its maker's permission (see below) |
| ["Data Waves"](https://perfecthue.com/wallpapers/data-waves) by Jason Benjamin, PerfectHue | The picture `citrus` behind its theme, its colours edited, in `ui/backdrops/citrus.jpg` | Used with its maker's permission (see below) |

The pictures by Jason Benjamin (PerfectHue) are not under a free licence. He gave his permission
to the author of Jukebox to carry them in the app, Jukebox Desktop as well as the Android one.

The photographs used with their maker's permission are here for Jukebox alone: the GPL that
covers the code does not cover them, and they are not for use elsewhere without asking their
makers. A copy of the source without them builds all the same, with a plain page in their themes.

## The recap's typeface

| Work | Where it is used | Licence |
|---|---|---|
| [Fira Sans Condensed](https://github.com/mozilla/Fira) Heavy 4.301, by Carrois Apostrophe for Mozilla, © 2012–2018 The Mozilla Foundation, Telefonica S.A., Carrois Corporate GbR and bBox Type GmbH | The figures on the recap's cards, in `ui/fonts/FiraSansCondensed-Heavy.ttf` | [SIL OFL 1.1](ui/fonts/FiraSans-OFL.txt) |

The font is the Android app's own copy, cut down with fontTools' `pyftsubset` to Latin, Greek and
Cyrillic, the scripts the app writes in. It declares no Reserved Font Name, so the cut-down copy
keeps its name; the licence travels beside it.

## Code ported from others

| Work | Where it is used | Licence |
|---|---|---|
| Palette's colour quantiser (`ColorCutQuantizer`, its default filter and `ColorUtils.RGBToHSL`), as carried by [AndroidX](https://github.com/androidx/androidx) `androidx.palette` 1.0.0, © 2014 The Android Open Source Project | A cover's colours read for the recap's cards, as the phone's `CoverColour.kt` reads them, ported to Rust in `src/recap/cover_colour.rs` | [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| Kotlin's `Random(seed)` (`XorWowRandom` and `Random`'s `nextBoolean`, `nextFloat`, `nextInt`), from the [Kotlin standard library](https://github.com/JetBrains/kotlin), © 2010–2024 JetBrains s.r.o. and Kotlin Programming Language contributors | Where the recap's patterns and the night's stars are placed, as on the phone, ported to Rust in `src/recap/draw/random.rs` | [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| [franc](https://github.com/wooorm/franc) 6.2.0 with [trigram-utils](https://github.com/wooorm/trigram-utils), [n-gram](https://github.com/wooorm/n-gram) and [collapse-white-space](https://github.com/wooorm/collapse-white-space), © 2014 and later Titus Wormer; its trigrams and scripts in `data/franc.json` | Telling what language a song's words are in before they are translated, as the phone does, ported to Rust in `src/lyrics/translate/franc.rs` | [MIT](https://opensource.org/license/mit) |
| Sonic, as carried by [AndroidX Media3](https://github.com/androidx/media) 1.9.0 (`androidx.media3.common.audio.Sonic`), © 2017 The Android Open Source Project, © 2010 Bill Cox | A tape played faster or slower with its voice at its own pitch, ported to Rust in `src/audio/sonic.rs` | [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0) |

## Code carried as it is

| Work | Where it is used | Licence |
|---|---|---|
| yt-dlp's challenge solver, [yt-dlp/ejs](https://github.com/yt-dlp/ejs) 0.8.0 (`yt.solver.lib.min.js` and `yt.solver.core.min.js`, as yt-dlp 2026.10.26 carries them, which the phone runs), with what it bundles: [meriyah](https://github.com/meriyah/meriyah) 6.1.4, © 2019 and later KFlash and others, and [astring](https://github.com/davidbonnet/astring) 1.9.0, © 2015 David Bonnet | `src/youtube/solver/`: YouTube's player script taken apart to unscramble a stream's address, run in QuickJS (`src/youtube/solver.rs`) | [Unlicense](https://unlicense.org/); meriyah [ISC](https://opensource.org/license/isc-license-txt), astring [MIT](https://opensource.org/license/mit); their notices are at the head of `lib.min.js` |
| [fxtranslate](https://crates.io/crates/fxtranslate) 0.5.0, a Rust port of the Firefox Translations (Bergamot) engine, © Mozilla and its contributors, with the [gemmology](https://github.com/mozilla/gemmology) and [xsimd](https://github.com/xtensor-stack/xsimd) headers it carries | Translating a song's words (`src/lyrics/translate/engine.rs`) with Mozilla's Firefox Translations models, fetched from Mozilla when first needed and not carried in the app | [MPL 2.0](https://www.mozilla.org/MPL/2.0/); the models MPL 2.0; gemmology [MIT](https://opensource.org/license/mit), xsimd [BSD-3-Clause](https://opensource.org/license/bsd-3-clause) |
| [QuickJS-ng](https://github.com/quickjs-ng/quickjs), built from its source by the `rquickjs` crate, © Fabrice Bellard, Charlie Gordon and the QuickJS-ng contributors | Running the solver above | [MIT](https://opensource.org/license/mit) |

## Data

MusicBrainz's list of genres (`data/genres.json`, from the Android app's
`src/lib/metadata/data/genre-vocabulary.ts`), which a song's tags looked up are held to, is the
MusicBrainz Foundation's, under [CC0](https://creativecommons.org/publicdomain/zero/1.0/).

## Slint and LAME

Jukebox Desktop is under the GPL-3.0-or-later (`LICENSE`, as the Android app is),
and so takes [Slint](https://slint.dev), which draws its window, under Slint's GPL-3.0 licence of
its three. LAME, which makes a download's MP3 (`mp3lame-encoder`, built with `mp3lame-sys` from
LAME's own source), is under the LGPL, which the GPL's own terms meet: the app's whole source is
given, so LAME in it can always be relinked or replaced. The phone's FFmpeg carries the same LAME
under the same licence.

The patches to Slint and to [souvlaki](https://github.com/Sinono3/souvlaki) (`patches/`) are under
the licence of what they patch: GPL-3.0 as Slint is used here, and souvlaki's MIT.

## The crates

Every Rust crate built into the app, with its licence's whole text, is in
`THIRD_PARTY_LICENSES.txt`, which the packages carry (written by `scripts/licences.sh`).

## Services asked over the network

What they answer stays theirs.

- [MusicBrainz](https://musicbrainz.org), the Cover Art Archive and Apple's iTunes Search: a
  song's details and covers.
- [LRCLIB](https://lrclib.net): lyrics. Mozilla's translation models translate them on the
  computer itself.
- [ListenBrainz](https://listenbrainz.org): which artists are played alongside which, for
  Discover; Apple and [Deezer](https://www.deezer.com): its previews.
- YouTube and the [Internet Archive](https://archive.org): what is searched for and downloaded.
