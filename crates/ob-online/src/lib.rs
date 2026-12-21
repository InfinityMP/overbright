//! Overbright's online client (experimental; off unless the launcher or the environment asks for it): the game's
//! transport adapter ([`net`]), the server's games and their words ([`internet`]), a car's look on the wire ([`look`])
//! and the local network's discovery port ([`lan`]). No game state: the game (src/bin/game) holds a [`net::Net`] and
//! drives it from its own flow; its old module paths (`online_net`, `online_internet`, `online_look`) re-export these.
//!
//! Moved out of the game program unchanged (issue #1078, docs/developing/game-crate-split.md, step 1).

pub mod internet;
pub mod lan;
pub mod look;
pub mod net;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_net;
