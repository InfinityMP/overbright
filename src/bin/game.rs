//! `game` — the career: the game's menus, explore mode in Bayview, and
//! races run on the career's events. The program is `ob_game`'s start
//! (crates/ob-game: the game as a library; docs/developing/game-crate-split.md).
// The shipped Windows game opens no console window (ob_core::console).
#![cfg_attr(all(windows, not(feature = "dev-harness")), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    // The developer harness's hooks in the game's paths (crates/ob-game/src/dev_hooks.rs; the harness is
    // crates/ob-game-dev).
    #[cfg(feature = "dev-harness")]
    ob_game::dev_hooks::install(ob_game_dev::dev::hooks::table());
    ob_game::shell::startup::main()
}
