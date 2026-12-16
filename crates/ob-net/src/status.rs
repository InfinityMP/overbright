//! The connection status of an online run, in one place for everything that shows it: the game's status line, the
//! launcher's Online page and the test network's reports. It holds no socket and opens none: it is plain data that
//! the game fills from its connection ([`ConnStatus`]), writes as a small text file the launcher reads
//! ([`ConnStatus::to_text`] / [`ConnStatus::parse`]) and turns into the same words everywhere
//! ([`ConnStatus::summary`]).
//!
//! The hosting and joining entries (the launcher's today, the game's LAN tab later) both build their view of a run
//! from this, so a second entry shows the same state as the first.

use crate::PathKind;

/// Where the run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// A host that nobody has joined yet.
    Waiting,
    /// Looking for the host, or for the meeting server.
    Connecting,
    /// In the room.
    Connected,
    /// Could not connect, or the connection was lost; [`ConnStatus::reason`] says why.
    Failed,
    /// The run is over.
    Ended,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Waiting => "waiting",
            Phase::Connecting => "connecting",
            Phase::Connected => "connected",
            Phase::Failed => "failed",
            Phase::Ended => "ended",
        }
    }
    fn from_word(w: &str) -> Option<Phase> {
        Some(match w {
            "waiting" => Phase::Waiting,
            "connecting" => Phase::Connecting,
            "connected" => Phase::Connected,
            "failed" => Phase::Failed,
            "ended" => Phase::Ended,
            _ => return None,
        })
    }
}

/// How a joiner reached its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// On the same network: found by the local "who hosts here" question, or at an address inside one of this
    /// machine's own subnets. A private address alone does not count (a router's "outside" can be private too).
    LocalNetwork,
    /// Straight to the host's address (a forwarded port, or a public address).
    Direct,
    /// Straight to the host after both games punched through their routers.
    Punched,
    /// Through a relay.
    Relayed,
}

impl Route {
    /// The word the file and the test network's reports use.
    pub fn word(self) -> &'static str {
        match self {
            Route::LocalNetwork => "local",
            Route::Direct => "direct",
            Route::Punched => "punched",
            Route::Relayed => "relayed",
        }
    }
    fn from_word(w: &str) -> Option<Route> {
        Some(match w {
            "local" => Route::LocalNetwork,
            "direct" => Route::Direct,
            "punched" => Route::Punched,
            "relayed" => Route::Relayed,
            _ => return None,
        })
    }
    /// The words a player reads.
    pub fn label(self) -> &'static str {
        match self {
            Route::LocalNetwork => "local network",
            Route::Direct => "direct",
            Route::Punched => "punched through the routers",
            Route::Relayed => "relayed",
        }
    }
    /// A joiner's route from how the connection was made: `local` when the host was found by local discovery or sits
    /// in a subnet of one of our own interfaces ([`on_own_subnet`]); otherwise the path the transport took.
    pub fn from_path(p: PathKind, local: bool) -> Route {
        match p {
            PathKind::Direct | PathKind::Punched if local => Route::LocalNetwork,
            PathKind::Direct => Route::Direct,
            PathKind::Punched => Route::Punched,
            PathKind::Relayed => Route::Relayed,
        }
    }
}

/// Whether `ip` lies in the same subnet as `iface` with `prefix` network bits (different address families never do).
pub fn in_subnet(ip: std::net::IpAddr, iface: std::net::IpAddr, prefix: u32) -> bool {
    use std::net::IpAddr::{V4, V6};
    match (ip, iface) {
        (V4(a), V4(b)) => {
            let prefix = prefix.min(32);
            let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
            u32::from(a) & mask == u32::from(b) & mask
        }
        (V6(a), V6(b)) => {
            let prefix = prefix.min(128);
            let mask = if prefix == 0 { 0 } else { u128::MAX << (128 - prefix) };
            u128::from(a) & mask == u128::from(b) & mask
        }
        _ => false,
    }
}

/// This machine's interface addresses with their prefix lengths.
#[cfg(unix)]
fn interface_addresses() -> Vec<(std::net::IpAddr, u32)> {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills a linked list that freeifaddrs releases; every pointer is read only while it lives.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut cur = list;
        while !cur.is_null() {
            let e = &*cur;
            if !e.ifa_addr.is_null() && !e.ifa_netmask.is_null() {
                match i32::from((*e.ifa_addr).sa_family) {
                    libc::AF_INET => {
                        let a = &*(e.ifa_addr as *const libc::sockaddr_in);
                        let m = &*(e.ifa_netmask as *const libc::sockaddr_in);
                        let prefix = u32::from_be(m.sin_addr.s_addr).count_ones();
                        out.push((IpAddr::V4(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr))), prefix));
                    }
                    libc::AF_INET6 => {
                        let a = &*(e.ifa_addr as *const libc::sockaddr_in6);
                        let m = &*(e.ifa_netmask as *const libc::sockaddr_in6);
                        let prefix = m.sin6_addr.s6_addr.iter().map(|b| b.count_ones()).sum();
                        out.push((IpAddr::V6(Ipv6Addr::from(a.sin6_addr.s6_addr)), prefix));
                    }
                    _ => {}
                }
            }
            cur = e.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Without an interface list: the address the system would route out from, as a /24 (and loopback).
#[cfg(not(unix))]
fn interface_addresses() -> Vec<(std::net::IpAddr, u32)> {
    let mut v = vec![(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 8)];
    if let Some(ip) = crate::local_address_guess() {
        v.push((ip, 24));
    }
    v
}

/// Whether `ip` is inside a subnet one of this machine's own interfaces is on (loopback included): the host is on
/// our network.
pub fn on_own_subnet(ip: std::net::IpAddr) -> bool {
    interface_addresses().into_iter().any(|(i, p)| in_subnet(ip, i, p))
}

/// What an online run knows about its connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnStatus {
    /// This run hosts (else it joins).
    pub host: bool,
    pub phase: Phase,
    /// A joiner's route, once connected.
    pub route: Option<Route>,
    /// A host: the router opened the port by itself (UPnP / NAT-PMP).
    pub port_mapped: bool,
    /// A host: the meeting server holds the room (so players can find it by the room code).
    pub registered: bool,
    /// The plain reason for [`Phase::Failed`] (and the last one for [`Phase::Ended`] after a loss).
    pub reason: String,
    /// Round trip to the host in milliseconds, 0 when not known.
    pub ping_ms: u32,
    /// Players in the room, this one included.
    pub players: u32,
    /// A host: the room code players join with right now (empty: none).
    pub room_code: String,
}

impl ConnStatus {
    pub fn new(host: bool) -> ConnStatus {
        ConnStatus {
            host,
            phase: Phase::Connecting,
            route: None,
            port_mapped: false,
            registered: false,
            reason: String::new(),
            ping_ms: 0,
            players: 0,
            room_code: String::new(),
        }
    }

    /// The run is going (its room code, if hosting, is the one to give out).
    pub fn live(&self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Connected | Phase::Connecting)
    }

    /// Worth showing on a page: a run that is going, or one that failed.
    pub fn shown(&self) -> bool {
        self.phase != Phase::Ended
    }

    /// The run is over; a failure keeps its reason.
    pub fn ended(mut self) -> ConnStatus {
        if self.phase != Phase::Failed {
            self.phase = Phase::Ended;
        }
        self
    }

    /// The status in words, one line: what the Online page and the game's overlay show.
    pub fn summary(&self) -> String {
        let mut s = match self.phase {
            Phase::Connecting if self.host => "Starting the game server".to_string(),
            Phase::Connecting => "Connecting".to_string(),
            Phase::Waiting => "Waiting for players".to_string(),
            Phase::Connected if self.host => {
                format!("Hosting, {} player{}", self.players, if self.players == 1 { "" } else { "s" })
            }
            Phase::Connected => match self.route {
                Some(r) => format!("Connected, {}", r.label()),
                None => "Connected".to_string(),
            },
            Phase::Failed => {
                if self.reason.is_empty() {
                    "Failed".to_string()
                } else {
                    format!("Failed: {}", self.reason)
                }
            }
            Phase::Ended => "Not running".to_string(),
        };
        if matches!(self.phase, Phase::Waiting | Phase::Connected) && self.host {
            if self.port_mapped {
                s.push_str(", port mapped");
            }
            if self.registered {
                s.push_str(", on the meeting server");
            }
        }
        if self.phase == Phase::Connected && !self.host && self.ping_ms > 0 {
            s.push_str(&format!(", ping {} ms", self.ping_ms));
        }
        s
    }

    /// The file's text (`key value` lines, like the launcher's other small files).
    pub fn to_text(&self) -> String {
        format!(
            "# Online connection status (written by the game while it runs).\nrole {}\nphase {}\nroute {}\nport_mapped {}\nregistered {}\nreason {}\nping {}\nplayers {}\nroom {}\n",
            if self.host { "host" } else { "join" },
            self.phase.word(),
            self.route.map_or("-", Route::word),
            u8::from(self.port_mapped),
            u8::from(self.registered),
            self.reason.replace(['\n', '\r'], " "),
            self.ping_ms,
            self.players,
            self.room_code.replace(['\n', '\r'], " "),
        )
    }

    /// Reads [`ConnStatus::to_text`] back; `None` when it is not a status file.
    pub fn parse(t: &str) -> Option<ConnStatus> {
        let mut s = ConnStatus::new(false);
        let mut phase = None;
        for l in t.lines() {
            let (k, v) = l.split_once(' ').unwrap_or((l, ""));
            let v = v.trim();
            match k {
                "role" => s.host = v == "host",
                "phase" => phase = Phase::from_word(v),
                "route" => s.route = Route::from_word(v),
                "port_mapped" => s.port_mapped = v == "1",
                "registered" => s.registered = v == "1",
                "reason" => s.reason = v.chars().take(200).collect(),
                "ping" => s.ping_ms = v.parse().unwrap_or(0),
                "players" => s.players = v.parse().unwrap_or(0),
                "room" => s.room_code = v.chars().take(40).collect(),
                _ => {}
            }
        }
        s.phase = phase?;
        Some(s)
    }
}

/// A transport error as a short plain sentence for the page (the technical prefixes dropped).
pub fn plain_reason(e: &str) -> String {
    let mut t = e.trim();
    for p in ["online: ", "could not connect: "] {
        t = t.strip_prefix(p).unwrap_or(t);
    }
    let t = t.trim_end_matches('.');
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips_and_the_words_name_the_path() {
        let mut s = ConnStatus::new(false);
        s.phase = Phase::Connected;
        s.route = Some(Route::Punched);
        s.ping_ms = 31;
        s.players = 2;
        assert_eq!(ConnStatus::parse(&s.to_text()), Some(s.clone()));
        assert_eq!(s.summary(), "Connected, punched through the routers, ping 31 ms");
        for (p, local, word) in [
            (PathKind::Direct, false, "direct"),
            (PathKind::Direct, true, "local"),
            (PathKind::Punched, true, "local"),
            (PathKind::Relayed, true, "relayed"),
            (PathKind::Punched, false, "punched"),
            (PathKind::Relayed, false, "relayed"),
        ] {
            assert_eq!(Route::from_path(p, local).word(), word);
        }
        assert!(ConnStatus::parse("nonsense").is_none());
    }

    #[test]
    fn a_host_waits_then_counts_and_a_failure_says_why() {
        let mut h = ConnStatus::new(true);
        h.phase = Phase::Waiting;
        h.port_mapped = true;
        h.registered = true;
        h.room_code = "AB12-CD34".into();
        assert_eq!(h.summary(), "Waiting for players, port mapped, on the meeting server");
        assert_eq!(ConnStatus::parse(&h.to_text()), Some(h.clone()));
        h.phase = Phase::Connected;
        h.players = 3;
        assert!(h.summary().starts_with("Hosting, 3 players"));
        let mut f = ConnStatus::new(false);
        f.phase = Phase::Failed;
        f.reason = plain_reason("online: could not connect: the meeting server did not answer.");
        assert_eq!(f.summary(), "Failed: The meeting server did not answer");
        assert_eq!(f.clone().ended().phase, Phase::Failed, "a failure keeps its reason after the run");
        assert_eq!(ConnStatus::new(false).ended().summary(), "Not running");
    }

    #[test]
    fn subnets_are_matched_by_prefix_not_by_private_ranges() {
        let ip = |s: &str| -> std::net::IpAddr { s.parse().unwrap() };
        assert!(in_subnet(ip("192.168.1.77"), ip("192.168.1.5"), 24));
        assert!(!in_subnet(ip("192.168.2.77"), ip("192.168.1.5"), 24), "another private subnet is not ours");
        assert!(in_subnet(ip("192.168.2.77"), ip("192.168.1.5"), 16));
        assert!(!in_subnet(ip("10.0.0.2"), ip("192.168.1.5"), 24), "private but elsewhere");
        assert!(in_subnet(ip("127.0.0.1"), ip("127.0.0.1"), 8));
        assert!(in_subnet(ip("fd00::2"), ip("fd00::1"), 64));
        assert!(!in_subnet(ip("fd01::2"), ip("fd00::1"), 64));
        assert!(!in_subnet(ip("10.0.0.2"), ip("fd00::1"), 0), "families never match");
        assert!(in_subnet(ip("8.8.8.8"), ip("1.1.1.1"), 0));
        assert!(on_own_subnet(ip("127.0.0.1")), "loopback is on this machine");
        assert!(!on_own_subnet(ip("203.0.113.7")), "a documentation address is on no interface's subnet");
    }
}
