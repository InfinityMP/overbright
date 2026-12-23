//! Overbright's own online server.
//!
//! - [`Hub`]: all the rules (rooms, host, pose relay, the race flow (every mode), limits, kicks) as a plain state machine
//!   that is fed events and a clock and returns what to send. No sockets, no threads: tests drive it directly.
//! - [`Server`]: the Hub on QUIC (`ob-net`): an accept loop, one task per connection, one task for the Hub. It
//!   runs in-process (the game's Host game) or as the `ob-server` program.
//! - [`verified`] and [`run_store`] (feature `store`, on for the program, off for the game): the verified-play server
//!   (`ob-server --verified`): players sign in with a per-server key of their own and submit run files, kept in an
//!   SQLite file by content hash.
//!
//! The rooms have no storage and no accounts: everything lives in memory and ends with the process. A player is a name, a car
//! look and a connection; a race result lives until the next race. Clients are not trusted: every message is size
//! capped and validated by `ob-net-proto` before it gets here, every client is rate limited, and a client that sends
//! garbage or floods is removed.

pub mod config;
pub mod failover;
mod activity;
pub mod admin;
mod challenge;
mod chat;
mod games;
mod handover;
mod hub;
mod interest;
mod lobby;
pub mod outbox;
mod look;
#[cfg(feature = "store")]
pub mod kit;
pub mod operator;
pub mod option_words;
mod plausible;
mod presence;
pub mod query;
mod race;
mod race_carry;
pub mod report;
pub mod relay;
pub mod rendezvous;
#[cfg(feature = "store")]
pub mod run_store;
mod server;
mod traffic;
pub mod smoke;
#[cfg(feature = "store")]
pub mod trials;
mod trust;
mod world;
#[cfg(feature = "store")]
pub mod verified;
/// Without the store there is no verified play: a lobby server's door to it (#991) cannot be made, so
/// [`Server::verified`] stays `None`.
#[cfg(not(feature = "store"))]
pub mod verified {
    use ob_net::quinn;
    use std::net::IpAddr;

    /// Never made without the `store` feature.
    #[derive(Clone)]
    pub enum VerifiedDoor {}

    impl VerifiedDoor {
        pub fn admit(&self, _ip: IpAddr) -> bool {
            match *self {}
        }

        pub fn hand(&self, _conn: quinn::Connection, _ip: IpAddr) {
            match *self {}
        }

        pub fn cert_hash(&self) -> [u8; 32] {
            match *self {}
        }
    }
}
pub mod witness;

pub use games::GameLimits;
pub use interest::InterestLimits;
pub use traffic::TrafficLimits;
pub use presence::HubLimits;
pub use hub::{
    ALL_MODES, ConnId, Gate, GateAsk, Hub, MIN_MESSAGE_CAP, MIN_PLAYER_BYTES_PER_SEC, Out, ServerConfig, TrackRules, TrackTable, Traffic, mode_bit,
    native_race_type,
};
pub use query::{QueryLimiter, QueryLimits, QueryState};
pub use relay::{RelayConfig, RelayState, RelayStats};
pub use rendezvous::{RvGate, RvGateSays, Registry, Rendezvous, RendezvousHandle, RvConfig};
pub use trust::{CarRules, CarTable, Moderation, fingerprint_ok as trust_fingerprint_ok, parse_name_filter};
pub use server::{RvStatus, Server, ServerError, ServerHandle};
