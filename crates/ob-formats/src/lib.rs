//! Overbright's file-format parsers and the engine's tables
//! (ARCHITECTURE.md "Layers"): pure readers of the original's files (bundle
//! chunks, hashes, solids, scenery, textures, tracks, compressed packs, VIV
//! archives, VP6 video, routes, saves, texture-mod packages) and the numbers,
//! curves and names the original keeps in its executable
//! (docs/original/exe-tables.md). On ob-core only; the game and the other crates name
//! both modules here.

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit
// tests; the kit's hooks name this crate as `ob_formats`.
#[cfg(test)]
extern crate self as ob_formats;
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

/// This crate's build id (build_support/build_id.rs).
pub const BUILD_ID: ob_core::cache::BuildId = ob_core::cache::BuildId::from_hex(env!("OB_BUILD_ID"));

pub mod formats {
    pub mod ai_routes;
    pub mod bundle;
    pub mod camera_data;
    pub mod camera_tracks;
    pub mod channel_data;
    pub mod collision;
    pub mod comp;
    pub mod eagl;
    pub mod abk;
    pub mod effect_data;
    pub mod effects;
    pub mod fe_font;
    pub mod fe_font_data;
    pub mod feng;
    pub mod feng_data;
    pub mod fog_data;
    pub mod hash;
    pub mod huff;
    pub mod jdlz;
    pub mod light_data;
    pub mod lights;
    pub mod magazines;
    pub mod mixmap_data;
    pub mod movie;
    pub mod mpf;
    pub mod native_save;
    pub mod parameter_map;
    pub mod part_anim_data;
    pub mod parts;
    pub mod reader;
    pub mod roads;
    pub mod route_edit;
    pub mod scenery;
    pub mod skeleton_data;
    pub mod smackable;
    pub mod smackable_data;
    pub mod speech_banks;
    pub mod speech_data;
    pub mod solid;
    pub mod texture;
    pub mod texwizard;
    pub mod tpf;
    pub mod texture_anim;
    pub mod track;
    pub mod visibility;
    pub mod visibility_data;
    pub mod viv;
    pub mod vp6;
    pub mod world_anim;
    pub mod world_anim_data;
    pub mod zam;
    pub mod zip;
}

// The engine's tables, in code (docs/original/exe-tables.md).
pub mod exe_tables;
