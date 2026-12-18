//! Overbright Studio's operation layer, without a window (ARCHITECTURE.md, "Studio"): what Studio's window
//! (crates/ob-studio-gui), its command-line tool and its MCP adapter share.
//!
//! It does not depend on the game library (`nfsu2`): it reads the game through the lower crates (ob-assets,
//! ob-audio, ob-menus) and talks to a running test game through the programs, not a library link
//! (`scripts/checks/crate_layers.sh` refuses the dependency).

#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub mod automation;
pub mod browse;
pub mod browser;
pub mod changes;
pub mod bench;
pub mod bench_runs;
pub mod bisect;
pub mod builds;
pub mod career_board;
pub mod districts;
pub mod places;
pub mod career_check;
pub mod cars;
pub mod chase_view;
pub mod cli;
pub mod collision_view;
pub mod create;
pub mod data;
pub mod extensions;
pub mod dyno;
pub mod engine_sounds;
pub mod media_files;
pub mod history;
pub mod import;
pub mod keys;
pub mod looks;
pub mod mcp;
pub mod hud;
pub mod merge;
pub mod mesh_collision;
pub mod placement_checks;
pub mod player;
pub mod records;
pub mod registry;
pub mod roads;
pub mod runs;
pub mod saves;
pub mod session;
pub mod share;
pub mod strings;
pub mod validate;
pub mod vcs;
pub mod vcs_merge;
pub mod streaming;
pub mod world_checks;
pub mod writer_bugs;

/// The documents of a mod's history: the map (`map.obmap`), the texture list (`looks.toml`, [`looks`]), the HUD
/// layout (`frontend/ui/hud-layout.toml`, [`hud`]), the cars the mod adds (`cars/added.toml`, [`cars`]), its add-on parts (`cars/parts.toml`, [`cars::parts`]) and the record overlays of the cars, the performance packages and
/// the preset rides, and the career's events, stages, sponsors, milestones, cash pickups, challenges, tricks and tracks (`records/<kind>.toml`, [`records`]).
/// The moved places (`records/place.toml`, [`places`]) and the edited districts (`records/district.toml`,
/// [`districts`]) are documents of it as well.
pub const MOD_DOCS: &[&str] =
    &[ob_map::tools::map::store::FILE, looks::FILE, browser::model_loop::FILE, hud::FILE, records::FILES[0], records::FILES[1], records::FILES[2], records::FILES[3], records::FILES[4], records::FILES[5], records::FILES[6], records::FILES[7], records::FILES[8], records::FILES[9], records::FILES[10], records::FILES[11], records::FILES[12], records::FILES[13], records::FILES[14], records::FILES[15], records::FILES[16], records::FILES[17], records::FILES[18], cars::FILE, cars::parts::FILE];

/// The documents of the mod in `dir`: [`MOD_DOCS`], plus the strings and language files of every language the game
/// has or the mod folder holds (`text/<language>/strings.toml`, [`strings`]).
pub fn mod_docs(dir: &std::path::Path) -> Vec<String> {
    MOD_DOCS.iter().map(|d| d.to_string()).chain(strings::docs_of(dir)).collect()
}

/// Whether `doc` is a document of a mod (one of [`MOD_DOCS`], or a strings or language file under `text/`).
pub fn is_mod_doc(doc: &str) -> bool {
    MOD_DOCS.contains(&doc)
        || strings::language_of_file(doc).is_some()
        || doc.strip_prefix("text/").and_then(|d| d.strip_suffix("/language.toml")).is_some_and(ob_asset_format::strings::valid_language_key)
}
