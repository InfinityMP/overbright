//! The test kit (crates/ob-testkit, docs/developing/testing.md), bound to the game
//! crate. One file, compiled into each place that needs it:
//! * integration tests (`tests/*.rs`): `mod common;`
//! * the library's unit tests: `crate::testkit` (src/lib.rs, `cfg(test)`)
//! * the game's test modules: `#[path = "../../../../tests/common/mod.rs"] mod testkit;`
//!   inside the module (crates/ob-game/src/*/*.rs).
//!
//! `bind!` names the layers' crates (`ob_core`, `ob_formats`) and takes the
//! `cfg(ob_game)` / `cfg(ob_private)` of the place it expands in.
#![allow(dead_code)]

ob_testkit::bind!();
