//! The simulation stream shared by the game and the map editor: what
//! `game --simulate` / `--simulate-world` writes ([`format`]) and the
//! problems the AI met that both sides detect from it ([`detect`]). The
//! editor's Simulate tab (crates/ob-studio-gui, `editor::sim`) records and
//! plays it back; the game's side is crates/ob-game/src/enh/sim_stream.rs. A run is
//! checked whole by [`complete`], and its player's car is raced against as a
//! ghost with [`ghost`].

pub mod complete;
pub mod detect;
pub mod format;
pub mod ghost;
pub mod live;
pub mod portable;
pub mod to_race;
