//! The server side of the admin protocol (#1079, docs/developing/admin-protocol.md).
//!
//! - [`audit`]: the audit log (hash-chained JSON lines, monthly files, journal anchors, the chain check).
//! - [`moderation`]: the admin's moderation state (bans, mutes, cases, the undo bookkeeping) in a state file the
//!   server writes itself, and the action rate limits.
//! - `core` (an `impl Hub`): the actions, their undo, expiry and the read queries, answered from the hub's own state
//!   in one step ([`crate::Hub::admin_request`]).
//! - [`socket`]: the local socket's place, folder and peer checks; [`session`]: its listener and one task per session
//!   (Unix); [`live`]: the sessions' live updates (topics, coalescing, `Missed` for a slow reader); `stream`: an open
//!   session on any stream, shared by both ways in.
//! - [`remote`]: the key way (remote operators on the game's port, off by default) and [`keys`], its keys file.
//! - [`cli`]: `ob-server admin …`, the operator's command line (through the `ob-admin` client); [`repair`]: its
//!   `state repair`, the state file rebuilt from the audit log.
//! - [`writer`]: the thread that writes audit lines and the state file off the server's loop.

pub mod audit;
pub mod cli;
mod core;
pub mod keys;
pub mod live;
pub mod moderation;
pub mod remote;
pub mod repair;
pub(crate) mod rtt;
#[cfg(unix)]
pub mod session;
pub mod socket;
mod stream;
pub mod writer;
#[cfg(test)]
mod tests;

pub use self::core::AdminCaller;
pub(crate) use self::core::AdminStep;
#[cfg(feature = "store")]
pub use moderation::StoreRankings;
pub use moderation::{Admin, AdminConfig, RankingsBans};
