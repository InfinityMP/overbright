//! The server side of the admin protocol (#1079, docs/developing/admin-protocol.md).
//!
//! - [`audit`]: the audit log (hash-chained JSON lines, monthly files, journal anchors, the chain check).

pub mod audit;
