//! The round-trip time of every open connection as QUIC measures it now, for the admin's players list: the hub itself
//! keeps only the time measured when a player connected (its join allowance counts with that one).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ob_net::quinn;

use crate::ConnId;

type Map = HashMap<ConnId, quinn::Connection>;

/// The open connections of one server. Cheap to clone (shared).
#[derive(Clone, Default)]
pub(crate) struct Rtts(Arc<Mutex<Map>>);

/// Keeps a connection listed; dropped with its task.
pub(crate) struct Held(Rtts, ConnId);

impl Rtts {
    fn map(&self) -> MutexGuard<'_, Map> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn hold(&self, cid: ConnId, conn: &quinn::Connection) -> Held {
        self.map().insert(cid, conn.clone());
        Held(self.clone(), cid)
    }

    /// The connection's round-trip time now (None: not a connection of this server's socket).
    pub(crate) fn now(&self, cid: ConnId) -> Option<Duration> {
        self.map().get(&cid).map(quinn::Connection::rtt)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.map().remove(&self.1);
    }
}
