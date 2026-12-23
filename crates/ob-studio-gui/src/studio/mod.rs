//! Overbright Studio's window (`overbright-studio`, docs/modding/studio.md): the shell every workspace lives in.
//!
//! * [`workspace`]: the workspaces and the rail's order.
//! * [`jobs`]: the jobs that run and what the checks found (status bar, Jobs and Problems tabs).
//! * [`layout`]: where every part goes at a window size (pure geometry; the clip and overlap check).
//! * [`focus`]: the shell's own controls as the keys and the pad reach them, inside an area.
//! * [`inside`]: the keys and the pad inside an area, Find's entries, the places behind ←.
//! * [`nav`]: the areas, the key table, the pad's buttons, Esc / B and the legend row's rule.
//! * [`access`]: the window's UI size, high contrast and reduced motion; [`settings`]: the Settings page.
//! * [`live`]: the Live page (watch a server you run); [`live_servers`]: the servers it knows; [`live_form`]: its Add a
//!   server dialog.
//! * [`agents`]: the Agents page (connect an agent, what it did, its suggestions, Stop).
//! * [`automation`]: the Automation page (tools, templates, forms, check rules, script lines).
//! * [`address`]: `ob://` addresses of items and screens, back and forward.
//! * [`browser`]: the Browser workspace (the game's models and textures by name, and where each is used).
//! * [`looks`]: the Looks workspace (the mod's painted textures, a search over the region's, before and after, and the
//!   paint program's hand-off).
//! * [`runs`]: the Runs workspace's list (the editor's playback, Telemetry tab and compare are the editor's).
//! * [`changes`]: the Changes page (what the open mod changes, value by value, and who wins).
//! * [`mod_page`]: the Mod page (details, files, clashes, ready to share, export).
//! * [`new_mod`]: the New mod dialog; [`import_dialog`]: the Import dialog.
//! * [`media_form`]: the Browser's Add a sound or a movie dialog.
//! * [`strings_form`]: the Strings tab's Add language and Add string dialogs.
//! * [`guide`]: the tutorials, "Your first mod" and "Make your first race".
//! * [`home`]: the mods as Home and the status bar show them (read through the mod's history).
//! * [`memory`]: the panels' sizes and folds kept per workspace.
//! * [`shell`]: the window drawn with egui; [`draw`]: its painted pieces; [`words`]: its words.
//! * [`shot`]: the window drawn off-screen into a PNG.
//! * [`world`]: the World and Races workspaces: the map editor hosted in the window.

pub mod access;
pub mod address;
pub mod agents;
pub mod automation;
pub mod browser;
mod browser_views;
pub mod changes;
pub mod close_ask;
pub mod data;
pub mod dyno;
pub mod draw;
pub mod engine_form;
pub mod focus;
pub mod guide;
pub mod home;
pub mod bench;
pub mod bench_stage;
pub mod hud;
pub mod import_dialog;
pub mod inside;
pub mod bindings;
pub mod cars;
pub mod career;
pub mod keymap;
pub mod keys_page;
pub mod jobs;
pub mod lists;
pub mod live;
pub mod live_form;
pub mod live_panel;
pub mod live_tabs;
pub mod live_servers;
pub mod saves;
pub mod layout;
pub mod looks;
pub mod memory;
pub mod mod_page;
pub mod nav;
pub mod perf;
pub mod popout;
pub mod preview;
pub mod new_mod;
pub mod runs;
pub mod settings;
pub mod shell;
pub mod shot;
pub mod stack;
pub mod media_form;
pub mod strings_form;
mod undo;
pub mod windows;
pub mod words;
pub mod workspace;
pub mod world;

pub use shell::Studio;

#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod keys_page_tests;
#[cfg(test)]
mod windows_tests;
#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod lists_tests;
#[cfg(test)]
mod cars_tests;
#[cfg(test)]
mod career_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod live_tabs_tests;
#[cfg(test)]
mod live_focus_tests;
#[cfg(test)]
mod live_link_tests;
#[cfg(test)]
mod live_e2e_tests;
#[cfg(test)]
mod saves_tests;
#[cfg(test)]
mod automation_tests;
#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod docs_tests;
#[cfg(test)]
mod gaps_tests;
#[cfg(test)]
mod guide_tests;
#[cfg(test)]
mod guide_game_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod inside_tests;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod looks_tests;
#[cfg(test)]
mod hud_tests;
#[cfg(test)]
mod matrix;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod sticky_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod world_tests;
