//! The core of Overbright's own asset format (docs/modding/asset-format/): the rules every file of the format follows,
//! and the pieces every reader of it shares.
//!
//! - [`rules`]: the registry of rule ids; every refusal names one ([`Refusal`]).
//! - [`float`]: floats that come back with the exact bits that were written (conventions.md §3.4).
//! - [`names`]: pack ids, logical paths, game names, 32-bit hash keys, references and `ob://` addresses (§6).
//! - [`digest`]: `sha256` and `xxh3-128` digests and digests of lists (§7).
//! - [`text`]: the text and TOML rules (§3.1–3.3): encoding, syntax, the `schema` key and its versions.
//! - [`json`]: JSON values: the schemas' text, the TOML-to-JSON mapping, RFC 8785's canonical form.
//! - [`fields`]: field tables; they check a TOML table and also give the pages' tables and the JSON Schemas.
//! - [`kinds`]: the field tables of the layered kinds Studio edits first (placements, races): their file checks
//!   and schemas.
//! - [`bundle`]: bundles (`.obz`) and pack files (`.obpk`): a zero-copy reader and a deterministic writer
//!   (layout.md §4).
//! - [`manifest`]: `pack.toml` format 2, today's format-1 texture-pack manifests, the content digest,
//!   `migrations.toml` (manifest.md, versioning.md §4.3).
//! - [`order`]: `order.txt` and `active.txt` (layering.md §2, layout.md §1).
//! - [`layering`]: the layer stack and the merge of items: merge, add, replace, disable, and the clash list
//!   (layering.md).
//! - [`import`]: the importer at stage 0: the player's own copy of the game into a base set, every content file
//!   kept byte for byte (import.md).
//! - [`docs`]: the generated parts of the specification (rule tables, field tables, schemas) and the check that
//!   the pages and the code agree.
//!
//! - [`engine_sounds`]: engine recordings and the engine-sound assignment of mod packs (audio.md §3.3).
//!
//! - [`mount`]: a finished base set mounted as the game's asset layer (import.md §13).
//!
//! The game reads its files through [`mount`] when an import exists; the rest of the format is still a draft
//! (docs/modding/asset-format/README.md).

// A refusal carries its whole context (pack, path, field, message) and is only made on the cold path.
#![allow(clippy::result_large_err)]

pub mod ai_tuning;
pub mod anim;
pub mod audio;
pub mod bundle;
pub mod cameras;
pub mod career;
pub mod cars;
pub mod collision;
pub mod cooked;
pub mod digest;
pub mod engine_sounds;
pub mod engine_tables;
pub mod docs;
pub mod fields;
pub mod game_tables;
pub mod graduate;
pub mod float;
pub mod import;
pub mod lighting;
pub mod json;
pub mod kinds;
pub mod layering;
pub mod magazines;
pub mod manifest;
pub mod modpack;
pub mod movies;
pub mod meshes;
pub mod mount;
pub mod names;
pub mod order;
pub mod packed;
pub mod districts;
pub mod records;
mod region_items;
pub mod residual;
pub mod roads;
mod roads_text;
pub mod route_files;
pub mod route_paths;
mod refusal;
pub mod rules;
pub mod scene_files;
pub mod smackables;
pub mod sound_archive;
pub mod stitches;
pub mod streams;
pub mod stream_sections;
pub mod string_tables;
pub mod strings;
pub mod layer_ops;
pub mod visibility;
pub mod world;
pub mod world_anims;
pub mod world_effects;
pub mod text;
pub mod text_files;
pub mod textures;
pub mod track_markers;
pub mod ui;

pub use refusal::Refusal;
pub use rules::Rule;
