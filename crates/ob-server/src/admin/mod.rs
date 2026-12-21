//! The server side of the admin protocol (#1079, docs/developing/admin-protocol.md).
//!
//! - [`audit`]: the audit log (hash-chained JSON lines, monthly files, journal anchors, the chain check).
//! - [`moderation`]: the admin's moderation state (bans, mutes, cases, the undo bookkeeping) in a state file the
//!   server writes itself, and the action rate limits.
//! - `core` (an `impl Hub`): the actions, their undo, expiry and the read queries, answered from the hub's own state
//!   in one step ([`crate::Hub::admin_request`]).

pub mod audit;
mod core;
pub mod moderation;
#[cfg(test)]
mod tests;

pub use self::core::AdminCaller;
#[cfg(feature = "store")]
pub use moderation::StoreRankings;
pub use moderation::{Admin, AdminConfig, RankingsBans};
