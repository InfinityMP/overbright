//! The server list (#765): the verified-play servers the player listed, kept as `server` lines in `online.txt`.
//!
//! This module holds the rules and no I/O: how an address as typed becomes the one stored form, which addresses are
//! refused, how the stored lines (untrusted: the file may be edited, damaged or copied from elsewhere) are read back,
//! and how an older single-server setting becomes a one-entry list. Nothing here opens a socket; the only probe a
//! listed server ever gets is the one the player's press on Refresh starts (see `Env::server_refresh`).

use super::online::{MAX_SERVERS, VpServer};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// The longest address text taken (an IPv6 address with a port is at most 47 characters).
pub const ADDR_MAX: usize = 64;

/// The most bytes of `online.txt` that are read: a larger file is not ours.
pub const FILE_MAX: u64 = 64 * 1024;

/// An address as typed into the one stored form `IP:PORT` (IPv6 as `[IP]:PORT`, lower case, an IPv4 address carried
/// in IPv6 as plain IPv4), or what is wrong in plain words. The port may be left out: the default one is meant
/// ([`ob_net::parse_server_addr`] holds the rules), so `203.0.113.5` and `203.0.113.5:27020` are the same entry.
/// Names are not taken: a name would need a lookup, and a lookup is a network request nobody asked for.
pub fn normalize_address(typed: &str) -> Result<String, String> {
    let t = typed.trim();
    let shape = || format!("The server is an IP address, like 203.0.113.5 ({} when you leave the port out) or 203.0.113.5:27040.", ob_net::DEFAULT_PORT);
    if t.chars().count() > ADDR_MAX || !t.is_ascii() || t.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(if t.is_empty() { "Type the server's address first.".into() } else { shape() });
    }
    let sa = match ob_net::parse_server_addr(t) {
        Ok(sa) => sa,
        Err(ob_net::AddrError::Empty) => return Err("Type the server's address first.".into()),
        Err(ob_net::AddrError::ZeroPort) => {
            return Err("The port cannot be 0: use the port the server's operator gave, like 27040, or leave it out.".into());
        }
        Err(ob_net::AddrError::Shape) => return Err(shape()),
    };
    let ip = match sa.ip() {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    };
    if ip.is_unspecified() || ip.is_multicast() || matches!(ip, IpAddr::V4(v4) if v4.is_broadcast()) {
        return Err("That is not the address of one server. Use the address its operator gave.".into());
    }
    if matches!(ip, IpAddr::V6(v6) if is_link_local(&v6)) {
        return Err("A link-local IPv6 address cannot be used here: it needs the network it belongs to. Use the server's other address.".into());
    }
    Ok(SocketAddr::new(ip, sa.port()).to_string())
}

fn is_link_local(a: &Ipv6Addr) -> bool {
    a.segments()[0] & 0xffc0 == 0xfe80
}

/// Adds `typed` to the list: the address stored, or why not (already listed, list full, unusable address).
pub fn add(list: &mut Vec<VpServer>, typed: &str) -> Result<(), String> {
    let addr = normalize_address(typed)?;
    if list.iter().any(|s| s.addr == addr) {
        return Err("That server is already in the list.".into());
    }
    if list.len() >= MAX_SERVERS {
        return Err(format!("The list holds at most {MAX_SERVERS} servers. Remove one first."));
    }
    list.push(VpServer { addr, cert: None });
    Ok(())
}

/// Reads `hex` as a 32-byte certificate hash (exactly 64 hex digits), else `None`.
pub fn parse_cert(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// One stored `server ADDR [CERT]` entry: `None` when the address is unusable (the entry is dropped, the rest of the
/// file stays). A certificate that is not 64 hex digits is dropped and the entry kept, unpinned: the next test pins it.
pub fn parse_entry(value: &str) -> Option<VpServer> {
    let mut it = value.split_whitespace();
    let addr = normalize_address(it.next()?).ok()?;
    Some(VpServer { addr, cert: it.next().and_then(parse_cert) })
}

/// Builds the list from the stored `(key, value)` lines in file order: `server` entries only (invalid ones dropped, a
/// repeated address kept once, at most [`MAX_SERVERS`]).
pub fn from_lines<'a>(lines: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<VpServer> {
    let mut list: Vec<VpServer> = Vec::new();
    for (k, v) in lines {
        if k == "server" {
            if let Some(e) = parse_entry(v) {
                if list.len() < MAX_SERVERS && !list.iter().any(|s| s.addr == e.addr) {
                    list.push(e);
                }
            }
        }
    }
    list
}

/// How a refreshed row reads (the answer to the version question, nothing else is kept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// The server speaks this game's online version.
    Fits,
    /// It answered, and speaks another version: the words say which side needs the update.
    OtherVersion(String),
    /// No usable answer (plain words).
    NoAnswer(String),
}

/// How long one Refresh question waits for its answer.
const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The one question Refresh asks one server: is it there and does it speak this game's online version. Only the
/// version answer is read; the player's name, key and address are not part of it. Blocking: a worker calls it.
pub fn ask_version(addr: SocketAddr) -> Refreshed {
    match ob_net::query::ask(addr, ASK_WAIT) {
        Ok((a, _)) => match a.info.version_words() {
            None => Refreshed::Fits,
            Some(w) => Refreshed::OtherVersion(w),
        },
        Err(ob_net::query::QueryFailure::NoAnswer) => Refreshed::NoAnswer(format!(
            "No answer from {}. It may be off, its UDP port closed, an older version, or it does not answer this question.",
            ob_net::display_server_addr(&addr.to_string())
        )),
        Err(e) => Refreshed::NoAnswer(format!("Could not ask {}: {e}.", ob_net::display_server_addr(&addr.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_one_stored_form_and_bad_ones_are_explained() {
        assert_eq!(normalize_address("  203.0.113.5:27040 ").unwrap(), "203.0.113.5:27040");
        assert_eq!(normalize_address("[2001:DB8::1]:27040").unwrap(), "[2001:db8::1]:27040");
        assert_eq!(normalize_address("[::ffff:203.0.113.5]:27040").unwrap(), "203.0.113.5:27040");
        assert_eq!(normalize_address("[0:0:0:0:0:0:0:1]:5").unwrap(), "[::1]:5");
        assert!(normalize_address("").unwrap_err().contains("Type"));
        // No port: the default one (27020), the same stored entry as the typed-out form.
        assert_eq!(normalize_address("203.0.113.5").unwrap(), "203.0.113.5:27020");
        assert_eq!(normalize_address("203.0.113.5:27020").unwrap(), "203.0.113.5:27020");
        assert_eq!(normalize_address("[2001:DB8::1]").unwrap(), "[2001:db8::1]:27020");
        assert_eq!(normalize_address("2001:db8::1").unwrap(), "[2001:db8::1]:27020");
        assert_eq!(normalize_address("::ffff:203.0.113.5").unwrap(), "203.0.113.5:27020");
        for bad in ["play.example:1", "play.example", "203.0.113.5:99999", "203.0.113.5:-1", "1.2.3:4", "a b:1", "203.0.113.5:27040;x", "ünï:1", "1.2.3.4:5\n6.7.8.9:1", "[::1"] {
            assert!(normalize_address(bad).unwrap_err().contains("IP address"), "{bad:?}");
        }
        assert!(normalize_address("203.0.113.5:0").unwrap_err().contains("port cannot be 0"));
        for bad in ["0.0.0.0:1", "255.255.255.255:1", "224.0.0.1:1", "[::]:1", "[ff02::1]:1"] {
            assert!(normalize_address(bad).unwrap_err().contains("not the address of one server"), "{bad:?}");
        }
        assert!(normalize_address("[fe80::1]:1").unwrap_err().contains("link-local"));
        assert!(normalize_address(&format!("1.2.3.4:{}", "1".repeat(80))).is_err());
    }

    #[test]
    fn a_server_typed_with_and_without_the_default_port_is_one_entry() {
        let mut l = Vec::new();
        add(&mut l, "203.0.113.5").unwrap();
        assert_eq!(l[0].addr, "203.0.113.5:27020");
        assert!(add(&mut l, "203.0.113.5:27020").unwrap_err().contains("already"));
        assert!(add(&mut l, "[::ffff:203.0.113.5]").unwrap_err().contains("already"));
        add(&mut l, "203.0.113.5:27040").unwrap();
        assert_eq!(l.len(), 2, "another port is another server");
        // Saved lists: the old full form and a portless hand edit load as one entry, in the stored full form.
        let loaded = from_lines([("server", "203.0.113.9:27020"), ("server", "203.0.113.9"), ("server", "203.0.113.8")]);
        assert_eq!(loaded.iter().map(|s| s.addr.as_str()).collect::<Vec<_>>(), ["203.0.113.9:27020", "203.0.113.8:27020"]);
        // What is shown drops the default port and types back to the same entry.
        for s in &loaded {
            let shown = ob_net::display_server_addr(&s.addr);
            assert!(!shown.contains(":27020"), "{shown}");
            assert_eq!(normalize_address(&shown).unwrap(), s.addr);
        }
    }

    #[test]
    fn adding_keeps_the_list_clean() {
        let mut l = Vec::new();
        add(&mut l, "203.0.113.5:27040").unwrap();
        assert!(add(&mut l, "[::ffff:203.0.113.5]:27040").unwrap_err().contains("already"), "the same server in another spelling");
        assert!(add(&mut l, "nonsense").is_err());
        for i in 1..MAX_SERVERS {
            add(&mut l, &format!("10.0.0.{i}:1")).unwrap();
        }
        assert_eq!(l.len(), MAX_SERVERS);
        assert!(add(&mut l, "10.0.1.1:1").unwrap_err().contains("at most"));
        assert_eq!(l.len(), MAX_SERVERS);
        assert!(l.iter().all(|s| s.cert.is_none()));
    }

    #[test]
    fn stored_entries_are_untrusted_and_read_back_safely() {
        let good = "ab".repeat(32);
        let e = parse_entry(&format!("203.0.113.5:27040 {good}")).unwrap();
        assert_eq!(e.cert, Some([0xab; 32]));
        // A damaged pin is dropped, the entry kept; a damaged address drops the entry.
        assert_eq!(parse_entry("203.0.113.5:27040 zz").unwrap().cert, None);
        assert_eq!(parse_entry(&format!("203.0.113.5:27040 {}", "ab".repeat(31))).unwrap().cert, None);
        assert_eq!(parse_entry("203.0.113.5:27040 é".repeat(40).as_str()).unwrap().cert, None);
        assert!(parse_entry("").is_none() && parse_entry("play.example:1").is_none() && parse_entry("0.0.0.0:1").is_none());
        // Spelled differently in the file, stored in one form, kept once, capped.
        let mut lines = vec![("server", "[::ffff:10.0.0.1]:1"), ("server", "10.0.0.1:1"), ("server", "bad"), ("server", "10.0.0.2:1")];
        for i in 3..20 {
            lines.push(("server", Box::leak(format!("10.0.0.{i}:1").into_boxed_str())));
        }
        let l = from_lines(lines);
        assert_eq!(l.len(), MAX_SERVERS);
        assert_eq!(l[0].addr, "10.0.0.1:1");
        assert_eq!(l[1].addr, "10.0.0.2:1");
    }
}
