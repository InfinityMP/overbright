//! A server address as a person types it (one parser for the game's Servers screen, the launcher's Online page, the
//! operator's `--remote` and the meeting-server setting).
//!
//! The port may be left out: the game's default ([`DEFAULT_PORT`], 27020) is meant then. Accepted forms:
//!
//! | typed | meaning |
//! |---|---|
//! | `203.0.113.5` | `203.0.113.5:27020` |
//! | `203.0.113.5:27040` | as typed |
//! | `[2001:db8::1]` | `[2001:db8::1]:27020` |
//! | `[2001:db8::1]:27040` | as typed |
//! | `2001:db8::1` (no brackets) | `[2001:db8::1]:27020`: a bare IPv6 address is read as an address, never as an address and port, because the last group would be ambiguous |
//!
//! Port 0 is refused. Names are not taken (that would be a lookup nobody asked for). Nothing here opens a socket.

use crate::DEFAULT_PORT;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// Why a typed address is not usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrError {
    /// Nothing typed.
    Empty,
    /// Not an IP address with an optional port (a name, junk, a port out of range).
    Shape,
    /// The port is 0.
    ZeroPort,
}

/// Reads `typed` as a server address, the default port when it has none (see the module docs).
pub fn parse_server_addr(typed: &str) -> Result<SocketAddr, AddrError> {
    let t = typed.trim();
    if t.is_empty() {
        return Err(AddrError::Empty);
    }
    let sa = if let Ok(sa) = t.parse::<SocketAddr>() {
        sa
    } else if let Ok(ip) = t.parse::<IpAddr>() {
        SocketAddr::new(ip, DEFAULT_PORT)
    } else if let Some(inner) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        SocketAddr::new(IpAddr::V6(inner.parse::<Ipv6Addr>().map_err(|_| AddrError::Shape)?), DEFAULT_PORT)
    } else {
        return Err(AddrError::Shape);
    };
    if sa.port() == 0 { Err(AddrError::ZeroPort) } else { Ok(sa) }
}

/// An address as a person reads it: the port left off when it is the default (`203.0.113.5`, `[2001:db8::1]`), else
/// `IP:PORT`. Anything that is not a socket address is returned unchanged. Lists, pins and keys stay keyed by the full
/// `IP:PORT`; this is for showing only.
pub fn display_server_addr(full: &str) -> String {
    match full.parse::<SocketAddr>() {
        Ok(sa) if sa.port() == DEFAULT_PORT => match sa.ip() {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        },
        _ => full.to_string(),
    }
}

/// What is wrong with a typed meeting-server address, in words for the player (`None`: empty or fine).
pub fn meeting_server_problem(typed: &str) -> Option<String> {
    match parse_server_addr(typed) {
        Ok(_) | Err(AddrError::Empty) => None,
        Err(AddrError::ZeroPort) => Some("The meeting server's port cannot be 0: leave the port out, or use the one its operator gave.".into()),
        Err(AddrError::Shape) => Some(format!(
            "The meeting server is an IP address, like 203.0.113.5 ({DEFAULT_PORT} when you leave the port out) or 203.0.113.5:27030."
        )),
    }
}

/// The meeting-server setting as the game is told it: the full `IP:PORT` (the setting as typed when it is not usable).
pub fn meeting_server_full(typed: &str) -> String {
    parse_server_addr(typed).map_or_else(|_| typed.trim().to_string(), |a| a.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parser_table() {
        let ok = |t: &str| parse_server_addr(t).map(|a| a.to_string());
        // v4
        assert_eq!(ok("203.0.113.5"), Ok("203.0.113.5:27020".into()));
        assert_eq!(ok("  203.0.113.5 "), Ok("203.0.113.5:27020".into()));
        assert_eq!(ok("203.0.113.5:27040"), Ok("203.0.113.5:27040".into()));
        assert_eq!(ok("203.0.113.5:27020"), Ok("203.0.113.5:27020".into()));
        assert_eq!(ok("203.0.113.5:1"), Ok("203.0.113.5:1".into()));
        // v6
        assert_eq!(ok("[2001:db8::1]"), Ok("[2001:db8::1]:27020".into()));
        assert_eq!(ok("[2001:db8::1]:27040"), Ok("[2001:db8::1]:27040".into()));
        assert_eq!(ok("2001:db8::1"), Ok("[2001:db8::1]:27020".into()));
        assert_eq!(ok("::1"), Ok("[::1]:27020".into()));
        // port 0
        assert_eq!(ok("203.0.113.5:0"), Err(AddrError::ZeroPort));
        assert_eq!(ok("[::1]:0"), Err(AddrError::ZeroPort));
        // junk
        assert_eq!(ok(""), Err(AddrError::Empty));
        assert_eq!(ok("   "), Err(AddrError::Empty));
        for bad in ["lobby.example", "lobby.example:27020", "203.0.113.5:", "203.0.113.5:99999", "203.0.113", "[203.0.113.5]", "[::1", "::1]", "[]", "1.2.3.4 5", "203.0.113.5:abc", "http://1.2.3.4"] {
            assert_eq!(ok(bad), Err(AddrError::Shape), "{bad}");
        }
    }

    #[test]
    fn display_drops_only_the_default_port() {
        assert_eq!(display_server_addr("203.0.113.5:27020"), "203.0.113.5");
        assert_eq!(display_server_addr("203.0.113.5:27040"), "203.0.113.5:27040");
        assert_eq!(display_server_addr("[2001:db8::1]:27020"), "[2001:db8::1]");
        assert_eq!(display_server_addr("[2001:db8::1]:5"), "[2001:db8::1]:5");
        assert_eq!(display_server_addr("not an address"), "not an address");
        // what is shown can be typed back
        for a in ["203.0.113.5:27020", "[2001:db8::1]:27020", "10.0.0.1:9"] {
            assert_eq!(parse_server_addr(&display_server_addr(a)).unwrap().to_string(), a);
        }
    }
}
