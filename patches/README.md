# Patches to Slint

## slint-lens.patch: the glass bends what is under it

The phone app's glass themes bend what passes under a pane as a thick lens does
(glass-magnify, `Lens.kt` in the Android repo). Slint 1.19 blurs what is under a `Rectangle`
(`backdrop-blur`) but has no way to bend it, and no way for an app to run a shader of its own.
The patch adds five properties next to `backdrop-blur`, 0 for none:

| Property | What it does |
|---|---|
| `backdrop-lens-strength` | at the rim, draws from this share of the way to the pane's spine: magnified towards the rim |
| `backdrop-lens-across` | at the ends, draws from this share of the way to the middle, sideways |
| `backdrop-lens-fish` | the middle drawn larger than the edges, as through a fisheye |
| `backdrop-lens-zoom` | the whole pane this much nearer |
| `backdrop-lens-width` | a length: how wide a pane the lens was made for (0 for this one). A wider pane is bent as that one with its middle drawn out, its ends as that one's ends and its middle not sideways, so that the rows under a wide bar stay in line with those beside it |

They only work on a `Rectangle` that has `backdrop-blur` (0px for a lens without a blur), and
only with the Skia renderer, which the app picks. The lens is the Android shader in SkSL
(`i-slint-renderer-skia/lens.rs`), run before the blur as on the phone.

Touched: `i-slint-compiler` (the properties, moved onto the `BackdropBlur` item as the blur
is), `i-slint-core` (the item's fields), `i-slint-renderer-skia` (the shader, chained into the
backdrop filter).

`scripts/vendor-slint.sh` fetches the crates into `vendor/` (not kept in git) and applies it.
On a Slint update: run it with `SLINT=<version>`, fix what no longer applies, then make the
patch again with `diff -ruN` against the pristine crates.

## slint-hold-drag.patch: a held press still drags a list

Slint's Flickable takes a mouse drag only if it begins within half a second of the press
(`DURATION_THRESHOLD`); a press held still a moment and then dragged went to the row under it
and the list stayed where it was (the player's Up next did not scroll). A finger
on the phone scrolls however long it rested first, so the time limit is taken out: what decides
is only whether the pointer has gone further than the slop in the list's direction. What is
dragged itself (a slider, the seek bar, the ≡ handle) turns the panning off by `Panning`.
Touched: `i-slint-core/items/flickable.rs`.

## slint-middle-scroll.patch: the middle button scrolls, as in a browser

The browsers on Windows and Linux scroll a page by the middle button: clicked, it puts an anchor down and the
pointer moved away from it scrolls that way, the further the faster, until any press, the wheel
or Escape; held down and moved, it scrolls while held. Slint 1.19 hands a middle press past every
Flickable to whatever is under it (a row took it), and a `.slint` file cannot see it before the
rows do, nor hold the pointer while the button is up. The patch makes the Flickable do it, so
every ScrollView, ListView and bare Flickable has it (`i-slint-core/items/flickable/autoscroll.rs`):

- its filter takes a middle press before its children where it can move and no Flickable inside
  it under the pointer can (the innermost scroller has it, as in a browser);
- `hold_back(true)` leaves a middle press to what it falls on: the app holds it back while Ctrl is
  down (Ctrl and the middle button on a song's row queue it);
- it keeps the pointer while autoscroll lasts, so every move and press in the window comes to
  it first; a press or the wheel ends it and goes no further;
- the content moves on the animation clock (`Simulation`, as a flick does), at Firefox's speed
  (`speed`: `accelerate` in AutoScrollChild.sys.mjs, nothing within 12 of the anchor), each way
  stopping at its end and drawing no frames while nothing moves;
- the cursor says which way it goes (the resize cursors, `move` at rest);
- `autoscroll::on_change` tells the app where the anchor is (it draws the mark with the theme),
  `autoscroll::stop` ends it (Escape), and `autoscroll::running`.

Touched: `i-slint-core/items/flickable.rs` (the two calls), `items/flickable/autoscroll.rs`
(new), `items.rs` (exported as `i_slint_core::items::autoscroll`).

## slint-nested-scroll.patch: a scroller inside a scroller

The Tracks view's shelves are rows of covers that go sideways on a page that goes up and down
(`ui/shelves.slint`, a Flickable in the page's ScrollView). Slint 1.19 left three things wrong
there, each mended in the Flickable, so that every scroller inside another has it:

- **A drag goes one way.** Each Flickable took a drag as soon as it had gone eight points its own
  way, so a drag along a shelf that wandered eight points up was taken by the page as well, and
  both moved. Now the way of a drag is decided once, the first time it goes further than the slop
  (`drag_way`: sideways where it has gone further sideways than up or down), and kept until the
  next press; a Flickable takes the drag only where it can move that way
  (`should_capture_mouse_direction`, `can_pan_along`). Every Flickable under the pointer decides
  alike, from the same press. A mostly sideways drag over a list that only goes up and down moves
  nothing (and, being further than a tap, plays nothing).
- **A fast fling reaches the shelf.** The page holds a press back from what is inside it for a
  tenth of a second (`FORWARD_DELAY`) to see whether it is its own drag; a shelf flung faster than
  about a thousand points a second had gone its whole way in that time, none of it reached the
  shelf, and the fling was lost. Now a move that shows the drag going the way the holding
  Flickable cannot go hands the press on at once (`input::hand_on_delayed_press`, called by
  `WindowInner::process_mouse_input` before the move is dispatched; `Flickable::hands_on`), with
  the time it was made, so the shelf counts the fling's speed from the press, and the move is its
  drag's first.
- **The wheel scrolls what is under the pointer.** A plain wheel over a Flickable that only goes
  sideways moves it sideways (`scroll_delta`, `wheel_goes_across`); Slint passed every up-or-down
  wheel on to the page. Only where it can still go that way: at its end the wheel goes on to the
  page, as a browser hands on what a scroller cannot take. Shift and the wheel are Slint's as they
  were: sideways, wherever the pointer is (a page that does not go sideways stays).

How Slint routes the wheel: the window dispatches it from the root down; a Flickable's filter
(`handle_mouse_filter`) takes it before its children only for a while after it scrolled itself
with the pointer still (`SCROLL_FILTER_DURATION`, so a page scrolled under the pointer keeps the
wheel as a shelf comes under it), and otherwise forwards it; the innermost Flickable whose
`process_wheel_event` finds it can move that way accepts it, else it goes back up to the page.

Touched: `i-slint-core/items/flickable.rs`, `input.rs` (`hand_on_delayed_press`), `window.rs`
(the call). Tested from the app: `crates/app/src/shelves_tests.rs`.

## slint-turned-image.patch: a picture turned through a camera

The records' rack (CoverFlow) draws each sleeve turned about the upright line through its middle
and seen through the phone's camera (Android's rotationY with its camera distance). Slint 1.19
draws no picture in perspective: the rack cut each sleeve into sixteen upright strips, and their
flat tops and bottoms made a staircase of whole pixels along every sloping edge; drawn whole by the CPU at rest instead, it cost a frame's work for every sleeve each
time the rack stopped, and moving it was strips again. The patch adds three properties to
`Image`, 0 for none:

| Property | What it does |
|---|---|
| `rotation-y` | an angle: turned about the upright line through the image's middle, positive taking its right edge away |
| `perspective` | a length: how far off the camera is (no turn where it is 0) |
| `pivot-y` | a length: how far down from the image's top the camera is level with (the turn's middle; the reflection under a sleeve turns about the sleeve's) |

A turned image is drawn through the camera's matrix (x' = x cos / w, y' = y / w, w = 1 + x sin /
distance about the pivot) by the graphics card, its edges anti-aliased instead of clipped to whole
pixels, and sampled from its mipmaps anisotropically: turned on its edge it is drawn far narrower
than it is tall. Only the Skia renderer turns it; the others draw it flat. Touched:
`i-slint-compiler/builtin_elements.rs` (the properties), `i-slint-core` (the item's fields, both
`ImageItem` and `ClippedImage`, and `RenderImage::turned`), `i-slint-renderer-skia/itemrenderer.rs`.

## souvlaki-desktop-entry.patch: the player's icon on the desktop's media controls

souvlaki 0.9.3 publishes MPRIS's `Identity` but not its optional `DesktopEntry`, the name of the
app's `.desktop` file, which Plasma's media applet takes a player's icon from: Jukebox showed a
generic icon there. The patch adds
`PlatformConfig::desktop_entry` (empty for none) and the property on `/org/mpris/MediaPlayer2`
in the dbus backend the app uses. Touched: `souvlaki` (config, dbus controls and interfaces);
`scripts/vendor-slint.sh` fetches it into `vendor/souvlaki` beside Slint.

## souvlaki-shuffle-loop.patch: shuffle and repeat on the desktop's media controls

Plasma's media applet has a shuffle and a repeat button for every player that offers MPRIS's
`Shuffle` and `LoopStatus`; souvlaki 0.9.3's dbus backend offers neither, so the buttons did
nothing for Jukebox. Its `SetShuffle` event was sent only on macOS. The patch
adds, on top of `souvlaki-desktop-entry.patch`:

- `LoopStatus` (`None`/`Track`/`Playlist`, as MPRIS names them: `as_str`, `from_name`) and the
  event `MediaControlEvent::SetLoop` in `lib.rs`;
- on `org.mpris.MediaPlayer2.Player` the properties `Shuffle` (bool) and `LoopStatus` (string),
  read from what the app last published and written as a request: a write sends `SetShuffle` or
  `SetLoop` (an unknown status is refused) and changes nothing itself, since the app may not do
  what was asked;
- `MediaControls::set_shuffle(Option<bool>)` (macOS's signature; `None` is off) and
  `set_loop(LoopStatus)`, which keep the state and send `PropertiesChanged`; on Windows, macOS
  (repeat), the zbus backend and the empty platform they do nothing, so the app calls them
  everywhere;
- the service's loop takes every change waiting at each turn and tells them in one
  `PropertiesChanged`, waiting 100 ms on the bus between turns rather than a second: it took one
  change a turn, so with the app publishing several at once the published state fell further
  behind (a `Get` after setting `LoopStatus` read the one before; found by hand with `busctl`).

Touched: `souvlaki` (`lib.rs`, dbus controls and interfaces, the other platforms' setters).
Tested from the app: `crates/app/src/mpris_tests.rs` reads, writes and hears both properties on
the session's bus.

## slint-warm-window.patch: the whole window under one colour filter

Sepia has no blue light (the phone's `Effects.warmth`, 3000K): the Android app lays one
`ColorMatrix` over its whole window, covers and pictures with the rest (`JukeboxWindowModule.kt`
`warmWindow`). A `.slint` file can only lay colour over what is under it, never multiply it, and
warming the palette alone would leave the covers and the photographs as they were. The patch
keeps three gains in `i_slint_core::window_gains` (`set`, `get`), which the app sets from the
theme (`warmth::gains`), and the Skia renderer, as it finishes each frame, fills the canvas once
with them blended in by `Modulate`: every channel of what was drawn multiplied by its gain, inside
the dirty region it is clipped to. No layer and no copy of the window, one fill a frame; nothing
at all while the gains are ones.

Touched: `i-slint-core` (`window_gains.rs`, its line in `lib.rs`), `i-slint-renderer-skia`
(`lib.rs`, after `post_render`).

## slint-window-frame.patch: one glass with a hole in it

The window of three columns has a frame round the page: the column down the left,
the bar over the page, the column down the right. Drawn as three panes, each blurred what was
under it on its own, and where two met there was a line however they were laid ("one whole, no
line between them"). The patch adds a hole to `backdrop-blur`, so that one `Rectangle` can frost
the whole window but the page:

| Property | What it does |
|---|---|
| `backdrop-hole-x`, `-y`, `-width`, `-height` | a rectangle, in the element's own places, where nothing is blurred (0 wide for none) |
| `backdrop-hole-radius` | its corners |

Touched: `i-slint-compiler` (the properties, moved onto the `BackdropBlur` item with the lens's),
`i-slint-core` (the item's fields), `i-slint-renderer-skia` (the hole cut out of the clip,
`ClipOp::Difference`, before the backdrop is laid). Applied after slint-lens.patch, whose lines it
sits beside; its name keeps it last.

## fxtranslate-ruzstd.patch: models unpacked by a safe ruzstd

The translation engine unpacks the models it downloads with `ruzstd`, and its newest release
(0.5.1) asks for 0.7, in which a small crafted file can take gigabytes of memory
(RUSTSEC-2026-0344, put right in 0.9.1). The models come from Mozilla over HTTPS, so somebody
would have to get in between; still, the patch asks for 0.9.1 and names the decoder where that
version keeps it. Gone once a release of the engine asks for it itself.

Touched: `fxtranslate` (`Cargo.toml`, `src/cache.rs`).
