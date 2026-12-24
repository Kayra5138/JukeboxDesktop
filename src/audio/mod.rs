//! The sound: decoding songs and playing them (player.rs), the app's own chain on Symphonia,
//! libopus, rubato and cpal; one song into the next on one output (mix.rs, the phone's
//! Crossfade 2.0), every fade on the phone's curve (fade.rs), as the phone's settings say
//! (transitions.rs); a tape at its own speed with its voice at its own pitch (sonic.rs, the
//! phone's Sonic), and the music at its own speed and pitch, Nightcore's or Slowed's
//! (music_speed.rs); the music shaped as the phone shapes it, its loudness evened out song by
//! song (loudness/), then the equalizer (equalizer.rs, its curves kept under names presets.rs,
//! a correction from AutoEQ's text autoeq.rs) and the effects (effects.rs), together
//! on the player's side in shaping.rs; the sleep timer's long way down (wind_down.rs); the
//! app's own volume (volume.rs); what is heard, by pitch, for what moves with the music
//! (spectrum.rs).

pub mod autoeq;
pub mod decode;
pub mod effects;
pub mod equalizer;
pub mod fade;
pub mod loudness;
pub mod mix;
pub mod music_speed;
pub mod player;
pub mod presets;
pub mod preview;
pub mod shaping;
pub mod sonic;
pub mod spectrum;
pub mod transitions;
pub mod volume;
pub mod wind_down;
