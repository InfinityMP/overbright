//! Overbright's settings layer (ARCHITECTURE.md "Layers"): the quality-of-life settings store and its option
//! table (`qol`: the Enhancements page's values, options.txt's `enh.*` lines, the values in force, the presets, durable
//! saves, crash reports, the waits log) and the extras' and pad options they hold (`extras`, `pad::extras`).
//! On ob-core only (`qol::setup`, which needs the game's assets, is the asset
//! crate's).

// The test kit (crates/ob-testkit, docs/developing/testing.md) for this crate's unit
// tests, bound to this crate.
#[cfg(test)]
mod testkit {
    ob_testkit::bind!();
}

pub mod exopts;
pub mod extras;
pub mod pad {
    pub mod extras;
}
pub mod qol;
