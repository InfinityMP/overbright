//! The join code: a server's address and certificate fingerprint as short text a player can paste or read out.
//!
//! Bytes: kind (4 or 6: the address family), the IP, the port (big endian), the 16 fingerprint bytes, a CRC-8 of all
//! that. Text: Crockford base32 (no I, L, O, U; it reads `O` as 0 and `I`/`L` as 1), in groups of five joined by `-`.
//! An IPv4 code is 39 characters.

use crate::tls::FINGERPRINT_LEN;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Why a code text was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeError {
    /// A character outside the alphabet.
    BadChar,
    /// The wrong number of characters.
    BadLength,
    /// A typo: the check byte does not match.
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

/// Where to connect and which certificate to trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinCode {
    pub addr: SocketAddr,
    pub fingerprint: [u8; FINGERPRINT_LEN],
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

impl JoinCode {
    pub fn new(addr: SocketAddr, fingerprint: [u8; FINGERPRINT_LEN]) -> Self {
        Self { addr, fingerprint }
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(32);
        match self.addr.ip() {
            IpAddr::V4(ip) => {
                b.push(4);
                b.extend_from_slice(&ip.octets());
            }
            IpAddr::V6(ip) => {
                b.push(6);
                b.extend_from_slice(&ip.octets());
            }
        }
        b.extend_from_slice(&self.addr.port().to_be_bytes());
        b.extend_from_slice(&self.fingerprint);
        b.push(crc8(&b));
        b
    }

    /// The code as text.
    pub fn to_text(&self) -> String {
        let bytes = self.to_bytes();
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

    /// Reads a code (case, dashes and spaces do not matter).
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        let mut bytes = Vec::with_capacity(32);
        let (mut acc, mut bits) = (0u32, 0u32);
        let mut n = 0usize;
        for c in text.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let v = ALPHABET.iter().position(|&a| a as char == c).ok_or(CodeError::BadChar)? as u32;
            n += 1;
            if n > 64 {
                return Err(CodeError::BadLength);
            }
            acc = (acc << 5) | v;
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
        Ok(Self { addr: SocketAddr::new(ip, port), fingerprint })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp() -> [u8; 16] {
        std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
    }

    #[test]
    fn round_trip_v4_and_v6() {
        for addr in ["203.0.113.7:27015", "127.0.0.1:1", "[2001:db8::1]:65535"] {
            let c = JoinCode::new(addr.parse().unwrap(), fp());
            let t = c.to_text();
            assert_eq!(JoinCode::parse(&t).unwrap(), c, "{t}");
            assert_eq!(JoinCode::parse(&t.to_lowercase().replace('-', " ")).unwrap(), c);
        }
        assert_eq!(JoinCode::new("1.2.3.4:5".parse().unwrap(), fp()).to_text().len(), 39 + 7);
    }

    #[test]
    fn typos_are_caught_and_junk_never_panics() {
        let c = JoinCode::new("10.0.0.2:4000".parse().unwrap(), fp());
        let t = c.to_text();
        let mut hit = 0;
        for i in 0..t.len() {
            if t.as_bytes()[i] == b'-' {
                continue;
            }
            let mut s = t.clone().into_bytes();
            s[i] = if s[i] == b'7' { b'8' } else { b'7' };
            if JoinCode::parse(&String::from_utf8(s).unwrap()).is_err() {
                hit += 1;
            }
        }
        assert!(hit >= 38, "{hit}");
        for s in ["", "-", "UUUU", "0000", &"Z".repeat(100), "ü", "ZZZZZ-ZZZZZ"] {
            assert!(JoinCode::parse(s).is_err());
        }
    }
}
