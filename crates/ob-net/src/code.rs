//! The join code: where a host is and the secret that proves it is the host, as short text a player can paste or read
//! out.
//!
//! **Short code** (0.10.1 on): the address (IPv4 or IPv6, the port left out when it is the default 27020), a 30-bit
//! secret ([`Secret`]) and a check made of the first bits of a SHA-256 of both (catches a typo, 1 in 256 to 1 in 65536
//! slips through). The host is authenticated by the secret through a password-authenticated key exchange
//! ([`crate::pake`]), not by a certificate fingerprint in the code. Text: Crockford base32 (no I, L, O, U; it reads
//! `O` as 0 and `I` / `L` as 1), in blocks of four joined by `-`. Lengths in characters:
//!
//! | code                              | characters |
//! |-----------------------------------|-----------:|
//! | IPv4, default port                | 14         |
//! | IPv4, other port                  | 18         |
//! | IPv6, default port                | 34         |
//! | IPv6, other port                  | 38         |
//!
//! **Room code** (0.11 on): the room part (20 bits: which host to look for; all a meeting server will ever see), the
//! secret (30 bits, never sent anywhere) and a 5-bit check: 11 characters, `RRRR-SSSS-SSC` (the first block is the room
//! part). On the same network the host is found by its room part ([`crate::discovery`]).
//!
//! **Long code** (0.10.0): kind (4 or 6), the IP, the port, 16 bytes of the host's certificate fingerprint and a CRC-8,
//! in groups of five: 39 characters for IPv4, 58 for IPv6. Still read, and still what a code made with
//! [`JoinCode::new`] is.

use crate::pake::{RoomCode, RoomId, Secret};
use crate::tls::FINGERPRINT_LEN;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The port a hosted game listens on when nothing else is asked; a short code leaves it out.
pub const DEFAULT_PORT: u16 = 27020;

/// Why a code text was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeError {
    /// A character outside the alphabet.
    BadChar,
    /// The wrong number of characters.
    BadLength,
    /// A typo: the check does not match.
    BadChecksum,
    /// Not a known address family.
    BadKind,
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            CodeError::BadChar => "the join code has a character it cannot contain",
            CodeError::BadLength => "the join code has the wrong length",
            CodeError::BadChecksum => "the join code has a typo (its check failed)",
            CodeError::BadKind => "not an Overbright join code",
        })
    }
}

impl std::error::Error for CodeError {}

/// How the host proves itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    /// The short secret (password-authenticated key exchange).
    Secret(Secret),
    /// The long code's pinned certificate fingerprint.
    Fingerprint([u8; FINGERPRINT_LEN]),
}

/// Where to connect and how to know the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinCode {
    pub addr: SocketAddr,
    pub auth: Auth,
}

/// What a player typed: a code with the host's address, or a room code (the host is then looked for by its room part).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinTarget {
    Direct(JoinCode),
    Room(RoomCode),
}

fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
        }
    }
    crc
}

// ---- bits -------------------------------------------------------------------------------------------------------

fn push_bits(bits: &mut Vec<bool>, v: u128, n: u32) {
    for i in (0..n).rev() {
        bits.push((v >> i) & 1 == 1);
    }
}

fn take_bits(bits: &[bool], at: &mut usize, n: u32) -> u128 {
    let mut v = 0u128;
    for _ in 0..n {
        v = (v << 1) | bits[*at] as u128;
        *at += 1;
    }
    v
}

/// The check: the first `n` bits of SHA-256 over the payload bits (one byte per bit, so any length hashes).
fn check_bits(payload: &[bool], n: u32) -> u128 {
    let mut h = Sha256::new();
    h.update(b"overbright short join code");
    h.update(payload.iter().map(|&b| b as u8).collect::<Vec<u8>>());
    let d = h.finalize();
    let mut v = 0u128;
    for i in 0..n as usize {
        v = (v << 1) | ((d[i / 8] >> (7 - i % 8)) & 1) as u128;
    }
    v
}

/// A form of the short code: characters, address bits, port present, check bits.
struct Shape {
    chars: usize,
    ip_bits: u32,
    port: bool,
    check: u32,
}

const V4: Shape = Shape { chars: 14, ip_bits: 32, port: false, check: 8 };
const V4_PORT: Shape = Shape { chars: 18, ip_bits: 32, port: true, check: 12 };
const V6: Shape = Shape { chars: 34, ip_bits: 128, port: false, check: 12 };
const V6_PORT: Shape = Shape { chars: 38, ip_bits: 128, port: true, check: 16 };

fn shape_for(chars: usize) -> Option<&'static Shape> {
    [&V4, &V4_PORT, &V6, &V6_PORT].into_iter().find(|s| s.chars == chars)
}

fn bits_to_text(bits: &[bool]) -> String {
    let mut out = String::new();
    for (i, c) in bits.chunks(5).enumerate() {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        let v = c.iter().fold(0usize, |a, &b| (a << 1) | b as usize);
        out.push(ALPHABET[v] as char);
    }
    out
}

fn short_text(a: SocketAddr, secret: Secret) -> String {
    let mut bits = Vec::new();
    match a.ip() {
        IpAddr::V4(ip) => push_bits(&mut bits, u32::from(ip) as u128, 32),
        IpAddr::V6(ip) => push_bits(&mut bits, u128::from(ip), 128),
    }
    if a.port() != DEFAULT_PORT {
        push_bits(&mut bits, a.port() as u128, 16);
    }
    push_bits(&mut bits, secret.bits() as u128, crate::pake::SECRET_BITS);
    let shape = match (a.is_ipv4(), a.port() != DEFAULT_PORT) {
        (true, false) => &V4,
        (true, true) => &V4_PORT,
        (false, false) => &V6,
        (false, true) => &V6_PORT,
    };
    let c = check_bits(&bits, shape.check);
    push_bits(&mut bits, c, shape.check);
    bits_to_text(&bits)
}

fn parse_short(shape: &Shape, vals: &[u8]) -> Result<JoinTarget, CodeError> {
    let mut bits = Vec::with_capacity(vals.len() * 5);
    for &v in vals {
        push_bits(&mut bits, v as u128, 5);
    }
    let payload_len = bits.len() - shape.check as usize;
    let mut at = payload_len;
    if take_bits(&bits, &mut at, shape.check) != check_bits(&bits[..payload_len], shape.check) {
        return Err(CodeError::BadChecksum);
    }
    let mut at = 0;
    let ip = match shape.ip_bits {
        32 => IpAddr::V4(Ipv4Addr::from(take_bits(&bits, &mut at, 32) as u32)),
        _ => IpAddr::V6(Ipv6Addr::from(take_bits(&bits, &mut at, 128))),
    };
    let port = if shape.port { take_bits(&bits, &mut at, 16) as u16 } else { DEFAULT_PORT };
    let secret = Secret::from_bits(take_bits(&bits, &mut at, crate::pake::SECRET_BITS) as u32);
    Ok(JoinTarget::Direct(JoinCode { addr: SocketAddr::new(ip, port), auth: Auth::Secret(secret) }))
}

// ---- the room code -------------------------------------------------------------------------------------------------

/// Characters of a room code (4 room, 6 secret, 1 check).
pub const ROOM_CODE_CHARS: usize = 11;
const ROOM_CHECK_BITS: u32 = 5;

fn room_check(payload: &[bool]) -> u128 {
    // Its own label, so a room code's check never matches one of a direct code's form by accident.
    let mut h = Sha256::new();
    h.update(b"overbright room code");
    h.update(payload.iter().map(|&b| b as u8).collect::<Vec<u8>>());
    (h.finalize()[0] >> (8 - ROOM_CHECK_BITS)) as u128
}

fn room_bits(code: &RoomCode) -> Vec<bool> {
    let mut bits = Vec::with_capacity(ROOM_CODE_CHARS * 5);
    push_bits(&mut bits, code.room.bits() as u128, crate::pake::ROOM_BITS);
    push_bits(&mut bits, code.secret.bits() as u128, crate::pake::SECRET_BITS);
    bits
}

fn parse_room(vals: &[u8]) -> Result<JoinTarget, CodeError> {
    let mut bits = Vec::with_capacity(vals.len() * 5);
    for &v in vals {
        push_bits(&mut bits, v as u128, 5);
    }
    let payload = bits.len() - ROOM_CHECK_BITS as usize;
    let mut at = payload;
    if take_bits(&bits, &mut at, ROOM_CHECK_BITS) != room_check(&bits[..payload]) {
        return Err(CodeError::BadChecksum);
    }
    let mut at = 0;
    let room = RoomId::from_bits(take_bits(&bits, &mut at, crate::pake::ROOM_BITS) as u32);
    let secret = Secret::from_bits(take_bits(&bits, &mut at, crate::pake::SECRET_BITS) as u32);
    Ok(JoinTarget::Room(RoomCode { room, secret }))
}

impl RoomCode {
    /// The code as text: `RRRR-SSSS-SSC`, the first block being the room part.
    pub fn to_text(&self) -> String {
        let mut bits = room_bits(self);
        let c = room_check(&bits);
        push_bits(&mut bits, c, ROOM_CHECK_BITS);
        bits_to_text(&bits)
    }

    /// The room part as text (the first four characters of the code): what a meeting server is told.
    pub fn room_text(&self) -> String {
        self.to_text()[..4].to_string()
    }
}

// ---- the long code of 0.10.0 ---------------------------------------------------------------------------------------

fn legacy_bytes(addr: SocketAddr, fingerprint: &[u8; FINGERPRINT_LEN]) -> Vec<u8> {
    let mut b = Vec::with_capacity(32);
    match addr.ip() {
        IpAddr::V4(ip) => {
            b.push(4);
            b.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            b.push(6);
            b.extend_from_slice(&ip.octets());
        }
    }
    b.extend_from_slice(&addr.port().to_be_bytes());
    b.extend_from_slice(fingerprint);
    b.push(crc8(&b));
    b
}

fn legacy_text(addr: SocketAddr, fingerprint: &[u8; FINGERPRINT_LEN]) -> String {
    let bytes = legacy_bytes(addr, fingerprint);
    let mut chars = String::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in &bytes {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            chars.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        chars.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    let mut out = String::with_capacity(chars.len() + chars.len() / 5);
    for (i, c) in chars.chars().enumerate() {
        if i > 0 && i % 5 == 0 {
            out.push('-');
        }
        out.push(c);
    }
    out
}

fn parse_legacy(vals: &[u8]) -> Result<JoinCode, CodeError> {
    let mut bytes = Vec::with_capacity(32);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &v in vals {
        acc = (acc << 5) | v as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    let (ip_len, kind) = match bytes.first() {
        Some(4) => (4, 4),
        Some(6) => (16, 6),
        Some(_) => return Err(CodeError::BadKind),
        None => return Err(CodeError::BadLength),
    };
    let total = 1 + ip_len + 2 + FINGERPRINT_LEN + 1;
    if bytes.len() != total {
        return Err(CodeError::BadLength);
    }
    if crc8(&bytes[..total - 1]) != bytes[total - 1] {
        return Err(CodeError::BadChecksum);
    }
    let ip = if kind == 4 {
        IpAddr::V4(Ipv4Addr::new(bytes[1], bytes[2], bytes[3], bytes[4]))
    } else {
        let mut o = [0u8; 16];
        o.copy_from_slice(&bytes[1..17]);
        IpAddr::V6(Ipv6Addr::from(o))
    };
    let p = 1 + ip_len;
    let port = u16::from_be_bytes([bytes[p], bytes[p + 1]]);
    let mut fingerprint = [0u8; FINGERPRINT_LEN];
    fingerprint.copy_from_slice(&bytes[p + 2..p + 2 + FINGERPRINT_LEN]);
    Ok(JoinCode { addr: SocketAddr::new(ip, port), auth: Auth::Fingerprint(fingerprint) })
}

// ---- the public forms ------------------------------------------------------------------------------------------------

impl JoinCode {
    /// A long (0.10.0) code: the address and the certificate's fingerprint.
    pub fn new(addr: SocketAddr, fingerprint: [u8; FINGERPRINT_LEN]) -> Self {
        Self { addr, auth: Auth::Fingerprint(fingerprint) }
    }

    /// A short code: the address and the secret.
    pub fn with_secret(addr: SocketAddr, secret: Secret) -> Self {
        Self { addr, auth: Auth::Secret(secret) }
    }

    /// The code as text.
    pub fn to_text(&self) -> String {
        match &self.auth {
            Auth::Secret(s) => short_text(self.addr, *s),
            Auth::Fingerprint(f) => legacy_text(self.addr, f),
        }
    }

    /// Reads a code with an address (case, dashes and spaces do not matter). A room code is [`JoinTarget`]'s.
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        match JoinTarget::parse(text)? {
            JoinTarget::Direct(c) => Ok(c),
            JoinTarget::Room(_) => Err(CodeError::BadLength),
        }
    }
}

impl JoinTarget {
    /// Reads what a player typed or pasted: case, dashes, spaces and line breaks around and inside do not matter.
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        let mut vals: Vec<u8> = Vec::with_capacity(64);
        for c in text.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = ALPHABET.iter().position(|&a| a as char == c).ok_or(CodeError::BadChar)? as u8;
            if vals.len() >= 64 {
                return Err(CodeError::BadLength);
            }
            vals.push(v);
        }
        match vals.len() {
            39 | 58 => parse_legacy(&vals).map(JoinTarget::Direct),
            ROOM_CODE_CHARS => parse_room(&vals),
            n => match shape_for(n) {
                Some(shape) => parse_short(shape, &vals),
                None => Err(CodeError::BadLength),
            },
        }
    }

    pub fn secret(&self) -> Option<Secret> {
        match self {
            JoinTarget::Room(c) => Some(c.secret),
            JoinTarget::Direct(c) => match c.auth {
                Auth::Secret(s) => Some(s),
                Auth::Fingerprint(_) => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp() -> [u8; 16] {
        std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
    }

    fn sec() -> Secret {
        Secret::from_bits(0x2B5A_91C3)
    }

    fn room() -> RoomCode {
        RoomCode { room: RoomId::from_bits(0x5_1F2A), secret: sec() }
    }

    #[test]
    fn a_room_code_keeps_its_room_part_apart_from_the_secret() {
        // Two codes that differ only in the secret share the first block (the room part), and nothing else of the
        // first block depends on the secret: the room part is all that may ever be shown to a meeting server.
        let a = room();
        let b = RoomCode { room: a.room, secret: Secret::from_bits(sec().bits() ^ 0x3FFF_FFFF) };
        assert_eq!(a.room_text(), b.room_text());
        assert_eq!(a.to_text()[..4], b.to_text()[..4]);
        assert_ne!(a.to_text()[5..], b.to_text()[5..]);
        let c = RoomCode { room: RoomId::from_bits(a.room.bits() ^ 1), secret: a.secret };
        assert_ne!(a.room_text(), c.room_text());
        for bits in [0u32, 1, 0xFFFFF] {
            let r = RoomCode { room: RoomId::from_bits(bits), secret: Secret::from_bits(bits * 977) };
            assert_eq!(JoinTarget::parse(&r.to_text()).unwrap(), JoinTarget::Room(r));
        }
    }

    #[test]
    fn short_codes_round_trip_in_their_lengths() {
        for (addr, chars) in [
            ("203.0.113.7:27020", 14),
            ("127.0.0.1:1", 18),
            ("[2001:db8::1]:27020", 34),
            ("[2001:db8::1]:65535", 38),
        ] {
            let c = JoinCode::with_secret(addr.parse().unwrap(), sec());
            let t = c.to_text();
            assert_eq!(t.chars().filter(|c| *c != '-').count(), chars, "{t}");
            assert!(t.split('-').all(|b| b.len() <= 4), "blocks of four: {t}");
            assert_eq!(JoinCode::parse(&t).unwrap(), c, "{t}");
            assert_eq!(JoinCode::parse(&t.to_lowercase().replace('-', " ")).unwrap(), c);
        }
        let t = room().to_text();
        assert_eq!(t.len(), 13, "11 characters, two dashes: {t}");
        assert_eq!(JoinTarget::parse(&t).unwrap(), JoinTarget::Room(room()));
        assert_eq!(JoinTarget::parse(&t.to_lowercase().replace('-', "")).unwrap(), JoinTarget::Room(room()));
        assert_eq!(JoinCode::parse(&t), Err(CodeError::BadLength), "a room code has no address");
    }

    #[test]
    fn the_0_10_0_long_codes_are_still_read() {
        for addr in ["203.0.113.7:27015", "127.0.0.1:1", "[2001:db8::1]:65535"] {
            let c = JoinCode::new(addr.parse().unwrap(), fp());
            let t = c.to_text();
            assert_eq!(JoinCode::parse(&t).unwrap(), c, "{t}");
            assert_eq!(JoinCode::parse(&t.to_lowercase().replace('-', " ")).unwrap(), c);
        }
        assert_eq!(JoinCode::new("1.2.3.4:5".parse().unwrap(), fp()).to_text().len(), 39 + 7);
        let made = legacy_text("10.0.0.2:4000".parse().unwrap(), &fp());
        assert_eq!(JoinCode::parse(&made).unwrap().addr, "10.0.0.2:4000".parse().unwrap());
    }

    #[test]
    fn a_paste_with_whitespace_and_line_breaks_around_it_is_read() {
        let c = JoinCode::with_secret("192.168.1.20:27020".parse().unwrap(), sec());
        let t = c.to_text();
        for pasted in [format!("  {t}\n"), format!("\r\n\t{t} \r\n"), t.replace('-', "\n"), t.replace('-', " - ")] {
            assert_eq!(JoinCode::parse(&pasted).unwrap(), c, "{pasted:?}");
        }
    }

    #[test]
    fn typos_are_caught_and_junk_never_panics() {
        for (c, floor) in [
            (JoinCode::with_secret("10.0.0.2:27020".parse().unwrap(), sec()).to_text(), 13),
            (JoinCode::with_secret("10.0.0.2:4000".parse().unwrap(), sec()).to_text(), 17),
            (room().to_text(), 10),
        ] {
            let chars: Vec<char> = c.chars().filter(|c| *c != '-').collect();
            let mut hit = 0;
            for i in 0..chars.len() {
                let mut s = chars.clone();
                s[i] = if s[i] == '7' { '8' } else { '7' };
                if JoinTarget::parse(&s.iter().collect::<String>()).is_err() {
                    hit += 1;
                }
            }
            assert!(hit >= floor, "{c}: {hit} of {}", chars.len());
        }
        let long = JoinCode::new("10.0.0.2:4000".parse().unwrap(), fp()).to_text();
        let mut hit = 0;
        for i in 0..long.len() {
            if long.as_bytes()[i] == b'-' {
                continue;
            }
            let mut s = long.clone().into_bytes();
            s[i] = if s[i] == b'7' { b'8' } else { b'7' };
            if JoinCode::parse(&String::from_utf8(s).unwrap()).is_err() {
                hit += 1;
            }
        }
        assert!(hit >= 38, "{hit}");
        for s in ["", "-", "UUUU", "0000", &"Z".repeat(100), "ü", "ZZZZZ-ZZZZZ", &"0".repeat(8), &"0".repeat(14)] {
            let _ = JoinTarget::parse(s);
        }
        assert!(JoinTarget::parse("").is_err() && JoinTarget::parse("ü").is_err());
    }
}
