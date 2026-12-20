//! Career data (GLOBAL/GlobalB, chunk 0x80034A10; see docs/formats.md,
//! "Career"), the race tracks (chunk 0x34201), race routes
//! (TRACKS/ROUTES<region>/Paths<track>.bin and TrackPosMarkersAll.bin)
//! and the player's profile.
//!
//! The game reads the first 0x80034A10 only (0x512C00, guarded by
//! 0x8641F4); its children are tables of fixed-size records:
//!
//! | child   | record | what |
//! |---------|--------|------|
//! | 0x34A11 | 0x88   | events (races) |
//! | 0x34A12 | 0xA0   | shops |
//! | 0x34A14 | 0x44   | brands (0x838400): name, display name, hash |
//! | 0x34A16 | 0x40   | magazine and DVD rewards |
//! | 0x34A1C | 0x28   | part costs: visual points, prices, unlocks |
//! | 0x34A1D | —      | the string pool the records point into |

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use glam::Vec3;

use ob_formats::formats::hash::bin_hash;

mod added;
mod data;
use ob_assets::frontend::career::events;
mod intro;
mod lists;
mod native_map;
pub mod online;
mod added_parts;
mod persist;
mod profile;
mod race_end;
mod records;
mod rewards;
mod rules;
mod shops;
mod slots;
mod sms_rules;
#[cfg(test)]
mod marker_trace_tests;
pub mod stats;
use ob_assets::frontend::career::triggers;

pub use added::*;
pub use data::*;
pub use events::*;
pub use intro::*;
pub use lists::*;
pub use native_map::*;
use persist::*;
pub use profile::*;
pub use race_end::*;
pub use records::*;
pub use rewards::*;
// The tracks and their routes are the map data's (crates/ob-map), at their old paths.
pub use ob_map::frontend::career::*;
pub use shops::*;
pub use slots::*;
pub use stats::{CareerStats, PAGES, Row, STAGE_GOALS, career_rows};
pub use triggers::*;
