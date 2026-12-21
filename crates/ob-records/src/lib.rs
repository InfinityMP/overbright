//! Overbright's server on the Infinity network (docs/developing/infinity.md, "The server"): one program and one SQLite
//! file.
//!
//! Games tell it their races, laps and lobby visits (`POST /v1/events`, with an identity token addressed to this
//! server) and read records and boards. Lobbies stay between the players: nothing of a race passes through here while it
//! is run. TLS is the operator's proxy's.
pub mod flood;
mod http;
pub mod store;

pub use http::{App, serve};
