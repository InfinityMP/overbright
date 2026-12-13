//! The test switches (`ob_game`, `ob_private`) the test kit reads (build_support/stamp.rs).

#[allow(dead_code)]
#[path = "../../build_support/stamp.rs"]
mod stamp;

fn main() {
    let here = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    stamp::test_cfgs(&here.join("../.."));
}
