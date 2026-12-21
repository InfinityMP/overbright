//! The game's own unit tests, one module per file of `ob-game` they test, at the same path (`tests::unit::enh::sim_stream`
//! tests `ob_game::enh::sim_stream`). They were inline `#[cfg(test)]` modules in `crates/ob-game/src`; here `ob-game` is
//! compiled once for the program, the harness and every test (docs/developing/game-crate-split.md, step 4).
#[cfg(feature = "mimalloc")]
mod allocator;
mod audio;
mod enh {
    mod free_camera;
    mod mark;
    mod photo;
    mod sim_stream;
}
pub(crate) mod flow {
    pub(crate) mod race_setup;
}
mod garage {
    mod scene;
}
mod input {
    mod keys;
    mod pairs;
    mod queue;
}
mod menus {
    mod actions;
    mod garage_view;
    mod lobby_results;
}
mod online_challenge;
mod online_lobby;
mod online_presence;
mod online_race;
mod online_traffic;
mod online_world_chat;
mod render {
    mod clocks;
    mod frame {
        mod cars;
        mod scene;
    }
    mod native {
        mod cover;
    }
    mod snapshot;
    mod streak;
    mod visuals;
}
mod shell {
    mod cli;
    mod clock_tests;
    mod command;
    mod oom;
    mod studio_link;
    mod support;
    mod window;
}
mod trials {
    mod config;
}
