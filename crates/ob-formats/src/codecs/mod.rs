//! Decoders of bitstreams that Overbright stores exactly as the original has them (docs/modding/asset-format/import.md
//! §4.3): VP6 pictures and the tags of EA audio headers. VP6, EA-XA, MicroTalk and EALayer3 are lossy or decode to
//! samples no integer format holds, so the open files keep the original streams and the game decodes them while it
//! plays. A decoder takes one frame, block or header as a slice and knows no container, file name or archive: that
//! is why it is not one of the original-encoding readers of [`crate::formats`]. The sound decoders are the audio
//! crate's (`ob_audio::audio::codec`); the movies' EA-XA blocks are decoded in `ob_assets::movie`.

pub mod tags;
pub mod vp6;
