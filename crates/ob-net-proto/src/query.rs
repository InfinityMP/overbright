//! The server-info query (#758, feature bit [`crate::features::SERVER_QUERY`]): an unauthenticated question to a
//! server that says whether it is reachable and compatible, without joining it. It is not part of the control stream
//! (there is no join yet): one UDP datagram asks, one answers, on the server's own port, before QUIC sees it.
//!
//! - **Wire**, all fixed-width, little-endian, no postcard:
//!   - question: `[0x30]["OBQ"][asker's protocol version: u16][kind: u8 = 1][nonce: 8 bytes][zero padding]`, exactly
//!     [`QUERY_MIN_LEN`] bytes or more (at most [`MAX_DATAGRAM`]);
//!   - answer: `[0x31]["OBQ"][server's protocol version: u16][features: u32][nonce: 8][players: u16][max players: u16]`
//!     `[name length: u8][name: UTF-8]`, at most [`MAX_REPLY_LEN`] bytes.
//! - **First bytes** 0x30 and 0x31 are below 0x40 (a QUIC packet always has its fixed bit set), above the relay's
//!   types (below 0x20) and outside the hole-punch range (0x20 to 0x2F).
//! - **No amplification**: the question is padded to [`QUERY_MIN_LEN`] and a shorter one gets no answer; the longest
//!   possible answer ([`MAX_REPLY_LEN`]) is shorter than that, and [`answer`] never returns more bytes than the
//!   question had.
//! - **Protocol values only**: version, feature bits, player counts and the operator's name. A name is native-font
//!   text ([`crate::remote_glyph`]) of at most [`limits::ROOM_CHARS`] characters. No address, key, room or player name.
//! - **Silence for the unexpected**: whatever is not exactly a well-formed question (wrong length, magic, kind, padding
//!   that is not zero) gets no answer at all, so the port tells a scanner nothing it would not tell for any packet.
//!
//! The wire format here is part of version 4: a change of it bumps the protocol version (`tests/room_spec.rs` holds the
//! vectors).

use crate::{features, limits, remote_glyph, MAX_DATAGRAM, PROTOCOL_VERSION};

/// First byte of a question.
pub const QUERY_BYTE: u8 = 0x30;
/// First byte of an answer.
pub const REPLY_BYTE: u8 = 0x31;
/// Is this first byte one of the query's? (Taken out before QUIC.)
pub fn is_query_byte(b: u8) -> bool {
    b == QUERY_BYTE || b == REPLY_BYTE
}
const MAGIC: &[u8; 3] = b"OBQ";
/// The one kind of question there is: "what are you".
const KIND_INFO: u8 = 1;
/// The shortest question a server answers (the question is padded to it).
pub const QUERY_MIN_LEN: usize = 96;
/// The longest question taken (a datagram's cap).
pub const QUERY_MAX_LEN: usize = MAX_DATAGRAM;
/// Bytes before the name in an answer.
const REPLY_FIXED: usize = 1 + 3 + 2 + 4 + 8 + 2 + 2 + 1;
/// The longest answer: the fixed part and a name of [`limits::ROOM_CHARS`] two-byte characters.
pub const MAX_REPLY_LEN: usize = REPLY_FIXED + limits::ROOM_CHARS * 2;
const _: () = assert!(MAX_REPLY_LEN < QUERY_MIN_LEN);

/// Why a datagram is not a question or an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    Length,
    Magic,
    Kind,
    Padding,
    Name,
    Counts,
}

/// A question: who asks (its version, for the log) and a nonce the answer repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question {
    pub version: u16,
    pub nonce: [u8; 8],
}

/// What a server says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub version: u16,
    pub features: u32,
    /// Players in rooms now.
    pub players: u16,
    /// The most players at once.
    pub max_players: u16,
    /// The operator's name for the server, when set.
    pub name: Option<String>,
}

/// An answer: the question's nonce and the info.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub nonce: [u8; 8],
    pub info: ServerInfo,
}

/// How a server's version and features stand against this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compat {
    /// The same protocol version: `features` are the bits both sides have.
    Compatible { features: u32 },
    /// The server speaks an older version: it needs an update.
    ServerOlder { theirs: u16 },
    /// This game is older: it needs the update.
    GameOlder { theirs: u16 },
}

impl ServerInfo {
    pub fn compat(&self) -> Compat {
        match crate::older_side(self.version) {
            None => Compat::Compatible { features: self.features & features::THIS_BUILD & features::DEFINED },
            Some(crate::OlderSide::Other) => Compat::ServerOlder { theirs: self.version },
            Some(crate::OlderSide::ThisGame) => Compat::GameOlder { theirs: self.version },
        }
    }

    /// The same words every version refusal uses ([`crate::version_words`]), or `None` when the versions match.
    pub fn version_words(&self) -> Option<String> {
        (self.version != PROTOCOL_VERSION).then(|| crate::version_words("the server", self.version))
    }

    /// Whether the server's name (when it has one) is clean native text.
    pub fn name_ok(name: &str) -> bool {
        !name.is_empty() && name.chars().count() <= limits::ROOM_CHARS && name.chars().all(remote_glyph) && name.trim() == name
    }
}

/// The bytes of a question: padded with zeros to [`QUERY_MIN_LEN`].
pub fn encode_question(q: &Question) -> Vec<u8> {
    let mut b = Vec::with_capacity(QUERY_MIN_LEN);
    b.push(QUERY_BYTE);
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(&q.version.to_le_bytes());
    b.push(KIND_INFO);
    b.extend_from_slice(&q.nonce);
    b.resize(QUERY_MIN_LEN, 0);
    b
}

/// Reads a question: exactly well formed, at least [`QUERY_MIN_LEN`] and at most [`QUERY_MAX_LEN`] bytes, zero padding.
pub fn decode_question(b: &[u8]) -> Result<Question, QueryError> {
    if b.len() < QUERY_MIN_LEN || b.len() > QUERY_MAX_LEN {
        return Err(QueryError::Length);
    }
    if b[0] != QUERY_BYTE || &b[1..4] != MAGIC {
        return Err(QueryError::Magic);
    }
    if b[6] != KIND_INFO {
        return Err(QueryError::Kind);
    }
    if b[15..].iter().any(|&x| x != 0) {
        return Err(QueryError::Padding);
    }
    Ok(Question { version: u16::from_le_bytes([b[4], b[5]]), nonce: b[7..15].try_into().expect("8 bytes") })
}

/// The bytes of an answer; `None` when the info cannot be said within the rules (a name that is not native text, more
/// players than the maximum).
pub fn encode_answer(a: &Answer) -> Option<Vec<u8>> {
    let i = &a.info;
    let name = i.name.as_deref().unwrap_or("");
    if i.players > i.max_players || (i.name.is_some() && !ServerInfo::name_ok(name)) {
        return None;
    }
    let mut b = Vec::with_capacity(MAX_REPLY_LEN);
    b.push(REPLY_BYTE);
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(&i.version.to_le_bytes());
    b.extend_from_slice(&i.features.to_le_bytes());
    b.extend_from_slice(&a.nonce);
    b.extend_from_slice(&i.players.to_le_bytes());
    b.extend_from_slice(&i.max_players.to_le_bytes());
    b.push(name.len() as u8);
    b.extend_from_slice(name.as_bytes());
    debug_assert!(b.len() <= MAX_REPLY_LEN);
    Some(b)
}

/// Reads an answer: exact length, clean name, players not above the maximum.
pub fn decode_answer(b: &[u8]) -> Result<Answer, QueryError> {
    if b.len() < REPLY_FIXED || b.len() > MAX_REPLY_LEN {
        return Err(QueryError::Length);
    }
    if b[0] != REPLY_BYTE || &b[1..4] != MAGIC {
        return Err(QueryError::Magic);
    }
    let le16 = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let (players, max_players, n) = (le16(18), le16(20), b[22] as usize);
    if b.len() != REPLY_FIXED + n {
        return Err(QueryError::Length);
    }
    if players > max_players {
        return Err(QueryError::Counts);
    }
    let name = if n == 0 {
        None
    } else {
        let s = std::str::from_utf8(&b[REPLY_FIXED..]).map_err(|_| QueryError::Name)?;
        if !ServerInfo::name_ok(s) {
            return Err(QueryError::Name);
        }
        Some(s.to_owned())
    };
    Ok(Answer {
        nonce: b[10..18].try_into().expect("8 bytes"),
        info: ServerInfo { version: le16(4), features: u32::from_le_bytes(b[6..10].try_into().expect("4 bytes")), players, max_players, name },
    })
}

/// The whole rule of the server's side for one datagram: the answer to a well-formed question, or nothing. The answer
/// is never longer than the datagram it answers.
pub fn answer(datagram: &[u8], info: &ServerInfo) -> Option<Vec<u8>> {
    let q = decode_question(datagram).ok()?;
    let a = encode_answer(&Answer { nonce: q.nonce, info: info.clone() })?;
    (a.len() <= datagram.len()).then_some(a)
}
