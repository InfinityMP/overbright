//! ob-game-dev's test switches (`ob_game`, `ob_private`: build_support/stamp.rs), as ob-game's.

#[allow(dead_code)]
#[path = "../../build_support/stamp.rs"]
mod stamp;

fn main() {
    let here = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    stamp::test_cfgs(&here.join("../.."));
}
