//! The server-info query on the server's side (#758, wire in `ob_net_proto::query`): what the server says about itself
//! and the limits on who may ask.
//!
//! - Anybody may ask: the question carries no secret and the answer holds protocol values only (version, feature bits,
//!   players now and at most, the operator's name when set).
//! - **Rate limit per source address**: each address (an IPv6 one by its /64) has a small allowance
//!   ([`QueryLimits::burst`], refilled [`QueryLimits::per_sec`] a second); past it the question is dropped without an
//!   answer. All sources together share one allowance ([`QueryLimits::global_per_sec`]) so a flood from many (or
//!   forged) addresses cannot make the server send a stream of answers. The table of addresses is bounded
//!   ([`QueryLimits::max_sources`]); when it is full, idle entries go first, and when none is idle a new address is
//!   dropped (nobody already known is pushed out).
//! - **No amplification**: the answer is never longer than the question ([`ob_net_proto::query::answer`], and the
//!   socket layer checks it again), and a question under the padded length gets none.
//! - A server that turned the query off ([`crate::Server::query`]) leaves the datagram to QUIC, which drops it.

use ob_net_proto::query::{answer, ServerInfo};
use ob_net_proto::{features, PROTOCOL_VERSION};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The limits on questions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueryLimits {
    /// Questions one address may send at once.
    pub burst: f64,
    /// Questions per second an address earns back.
    pub per_sec: f64,
    /// Answers per second, all addresses together (with a burst of the same size).
    pub global_per_sec: f64,
    /// Addresses remembered at once.
    pub max_sources: usize,
}

impl Default for QueryLimits {
    fn default() -> Self {
        Self { burst: 5.0, per_sec: 1.0, global_per_sec: 200.0, max_sources: 4096 }
    }
}

/// A source: an IPv4 address, or an IPv6 one's /64 (a host has a whole /64 to pick sources from).
fn source_key(a: IpAddr) -> [u8; 9] {
    let mut k = [0u8; 9];
    match a.to_canonical() {
        IpAddr::V4(v) => {
            k[0] = 4;
            k[1..5].copy_from_slice(&v.octets());
        }
        IpAddr::V6(v) => {
            k[0] = 6;
            k[1..9].copy_from_slice(&v.octets()[..8]);
        }
    }
    k
}

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// The rate limiter (see the module doc).
pub struct QueryLimiter {
    limits: QueryLimits,
    sources: HashMap<[u8; 9], Bucket>,
    global: Bucket,
}

impl QueryLimiter {
    pub fn new(limits: QueryLimits, now: Instant) -> Self {
        Self { limits, sources: HashMap::new(), global: Bucket { tokens: limits.global_per_sec, at: now } }
    }

    fn refill(b: &mut Bucket, cap: f64, per_sec: f64, now: Instant) {
        let dt = now.saturating_duration_since(b.at).as_secs_f64();
        b.tokens = (b.tokens + dt * per_sec).min(cap);
        b.at = now;
    }

    /// Whether a question from `from` at `now` gets an answer (and takes its allowance).
    pub fn allow(&mut self, from: IpAddr, now: Instant) -> bool {
        let l = self.limits;
        Self::refill(&mut self.global, l.global_per_sec, l.global_per_sec, now);
        if self.global.tokens < 1.0 {
            return false;
        }
        let key = source_key(from);
        if !self.sources.contains_key(&key) && self.sources.len() >= l.max_sources {
            // Entries that earned back their whole allowance say nothing a new one would not: forget them.
            let idle = Duration::from_secs_f64(l.burst / l.per_sec.max(1e-9));
            self.sources.retain(|_, b| now.saturating_duration_since(b.at) < idle);
            if self.sources.len() >= l.max_sources {
                return false;
            }
        }
        let b = self.sources.entry(key).or_insert(Bucket { tokens: l.burst, at: now });
        Self::refill(b, l.burst, l.per_sec, now);
        if b.tokens < 1.0 {
            return false;
        }
        b.tokens -= 1.0;
        self.global.tokens -= 1.0;
        true
    }

    /// Addresses remembered now.
    pub fn sources(&self) -> usize {
        self.sources.len()
    }
}

/// The numbers a server shares with its query answers (the server updates them as players come and go).
#[derive(Clone)]
pub struct QueryState {
    players: Arc<AtomicU16>,
    max_players: u16,
    name: Option<String>,
    features: u32,
}

impl QueryState {
    /// `name` is dropped when it is not clean native text (a server with a bad name then has none).
    pub fn new(max_players: usize, name: Option<String>) -> Self {
        Self::with_counter(Arc::default(), max_players, name)
    }

    /// As [`QueryState::new`], reading the players now from `counter` (the server keeps it current).
    pub fn with_counter(counter: Arc<AtomicU16>, max_players: usize, name: Option<String>) -> Self {
        let name = name.filter(|n| ServerInfo::name_ok(n));
        Self { players: counter, max_players: max_players.min(u16::MAX as usize) as u16, name, features: features::THIS_BUILD }
    }

    /// Says these feature bits (the server's offered ones, `ServerConfig::offered_features`) instead of every bit
    /// this build has.
    pub fn with_features(mut self, features: u32) -> Self {
        self.features = features;
        self
    }

    pub fn set_players(&self, n: usize) {
        self.players.store(n.min(u16::MAX as usize) as u16, Ordering::Relaxed);
    }

    /// What this server says now.
    pub fn info(&self) -> ServerInfo {
        let max = self.max_players;
        ServerInfo {
            version: PROTOCOL_VERSION,
            features: self.features,
            players: self.players.load(Ordering::Relaxed).min(max),
            max_players: max,
            name: self.name.clone(),
        }
    }
}

/// The hook the server's socket layer calls for every query-range datagram.
pub fn hook(state: QueryState, limits: QueryLimits) -> ob_net::query::QueryHook {
    let limiter = Mutex::new(QueryLimiter::new(limits, Instant::now()));
    Arc::new(move |from: SocketAddr, datagram: &[u8]| {
        // A well-formed question first: junk costs no allowance and gets no answer.
        let reply = answer(datagram, &state.info())?;
        let ok = limiter.lock().unwrap_or_else(|e| e.into_inner()).allow(from.ip(), Instant::now());
        ok.then_some(reply)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn an_address_has_a_burst_then_the_refill_rate() {
        let t0 = Instant::now();
        let mut l = QueryLimiter::new(QueryLimits::default(), t0);
        let a = ip("203.0.113.9");
        assert_eq!((0..8).filter(|_| l.allow(a, t0)).count(), 5);
        // Another address is not affected.
        assert!(l.allow(ip("203.0.113.10"), t0));
        // One second earns one back.
        assert!(!l.allow(a, t0 + Duration::from_millis(500)));
        assert!(l.allow(a, t0 + Duration::from_millis(1100)));
        assert!(!l.allow(a, t0 + Duration::from_millis(1200)));
    }

    #[test]
    fn an_ipv6_source_is_its_64_and_mapped_v4_is_v4() {
        let t0 = Instant::now();
        let mut l = QueryLimiter::new(QueryLimits::default(), t0);
        for i in 0..5u16 {
            assert!(l.allow(ip(&format!("2001:db8:1:2::{i:x}")), t0));
        }
        assert!(!l.allow(ip("2001:db8:1:2:ffff::1"), t0));
        assert!(l.allow(ip("2001:db8:1:3::1"), t0));
        let mut l = QueryLimiter::new(QueryLimits::default(), t0);
        for _ in 0..5 {
            assert!(l.allow(ip("::ffff:198.51.100.1"), t0));
        }
        assert!(!l.allow(ip("198.51.100.1"), t0));
    }

    #[test]
    fn all_sources_together_are_capped() {
        let t0 = Instant::now();
        let lim = QueryLimits { global_per_sec: 50.0, ..QueryLimits::default() };
        let mut l = QueryLimiter::new(lim, t0);
        let ok = (0..200u32).filter(|i| l.allow(IpAddr::from([10, 0, (i / 250) as u8, (i % 250) as u8]), t0)).count();
        assert_eq!(ok, 50);
    }

    #[test]
    fn the_table_is_bounded_and_nobody_known_is_pushed_out() {
        let t0 = Instant::now();
        let lim = QueryLimits { max_sources: 3, ..QueryLimits::default() };
        let mut l = QueryLimiter::new(lim, t0);
        for i in 1..=3u8 {
            assert!(l.allow(IpAddr::from([10, 0, 0, i]), t0));
        }
        // Full, nobody idle: a fourth is dropped, the first three keep their entries.
        assert!(!l.allow(ip("10.0.0.4"), t0));
        assert_eq!(l.sources(), 3);
        // Later (everybody earned the allowance back) idle entries are forgotten and the new one is taken.
        assert!(l.allow(ip("10.0.0.4"), t0 + Duration::from_secs(10)));
        assert!(l.sources() <= 3);
    }
}
