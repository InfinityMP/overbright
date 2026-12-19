//! Overbright's online wire protocol, version 3 (0.12; 0.11's race messages, and the room code's join exchange before them,
//! see ob-net's `pake`).
//!
//! Two channels carry it (the transport, `ob-net`, is not this crate's business):
//! - one reliable ordered stream for control: [`ClientMsg`] up, [`ServerMsg`] down, each as a frame (a `u16`
//!   little-endian length, then the postcard bytes; [`codec::FrameReader`] cuts them out of the byte stream);
//! - unreliable datagrams for what may be lost: [`DatagramUp`] and [`DatagramDown`] (poses, clock sync), one
//!   postcard value per datagram, at most [`MAX_DATAGRAM`] bytes.
//!
//! Rules every message keeps:
//! - every size is capped ([`MAX_CONTROL`], [`MAX_DATAGRAM`], the string and list limits in [`limits`]);
//! - decoding never panics and never allocates more than the input holds: bytes in, a typed [`DecodeError`] out
//!   (`tests/fuzz.rs` throws random and mutated bytes at every decoder);
//! - a decoded message has passed [`Validate`] (finite numbers, bounded values, clean text), so the server and the
//!   client can use it without checking again;
//! - the variant order of the enums is the wire format: new variants are added at the end, and a changed layout
//!   bumps [`PROTOCOL_VERSION`] (the golden bytes in `tests/vectors.rs` catch an accidental change).
//!
//! No game types and no simulation: positions are plain metres, the game maps them.

pub mod codec;
mod msg;
mod validate;
pub mod verified;

pub use codec::{DecodeError, FrameError, FrameReader};
pub use msg::*;
pub use validate::Validate;

/// The protocol version both sides must speak. The server refuses another one in the first message (the room code's
/// exchange carries it too), with the words to update.
///
/// 1: 0.10.0. 2: 0.11 (the race messages, and the room code: the join exchange covers the certificate and starts with
/// this version). 3: 0.12 (a racer's "did not finish" report and result; the host's handover to a successor, #718:
/// `Reach`, `SuccessorKey`, `SuccessorAck`, `BeSuccessor`, `Successor`, `HandoverToken`, `HandoverReady`).
pub const PROTOCOL_VERSION: u16 = 3;

/// The ALPN name of a QUIC connection with a pinned certificate (a long code, or a resume). It names the transport,
/// not the message layout, and stays `overbright/1` across protocol versions: an older build then reaches the hello,
/// where the server refuses it with a message ([`RefuseReason::VersionMismatch`]) instead of failing the handshake
/// with no words.
pub const ALPN: &[u8] = b"overbright/1";

/// The most bytes of one control message (without its 2-byte frame header).
pub const MAX_CONTROL: usize = 4096;

/// The most bytes of one datagram (below the usual 1200-byte QUIC minimum payload).
pub const MAX_DATAGRAM: usize = 512;

/// The caps the validators check.
pub mod limits {
    /// Player names, characters.
    pub const NAME_CHARS: usize = 24;
    /// Room names, characters.
    pub const ROOM_CHARS: usize = 24;
    /// Free text (reasons), characters.
    pub const TEXT_CHARS: usize = 120;
    /// The client's build string in the hello, characters: room for an identity token after the version (a host that
    /// checks who joins reads it there, ob-server's `Gate`).
    pub const BUILD_CHARS: usize = 1200;
    /// Addresses one player reports where it would listen as a successor.
    pub const MAX_REACH_ADDRS: usize = 4;
    /// Players in one room (the server's own limit may be lower).
    pub const MAX_PLAYERS: usize = 16;
    /// Players in one room a server lets in, whatever its settings say: a race grid has eight slots
    /// (`ForwardStartingPosition` x8, slots 0..7), and a ninth car would share a slot with another.
    pub const MAX_ROOM_PLAYERS: usize = 8;
    /// The highest quick-chat phrase number.
    pub const MAX_PHRASE: u16 = 1023;
    /// The longest race a finish report may claim, milliseconds (one hour).
    pub const MAX_RACE_MS: u32 = 3_600_000;
    /// The most laps a race may have.
    pub const MAX_LAPS: u8 = 50;
    /// The highest score a finish report may claim.
    pub const MAX_SCORE: u32 = 100_000_000;
    /// Largest accepted coordinate magnitude, metres.
    pub const MAX_COORD: f32 = 100_000.0;
    /// Largest accepted speed magnitude, metres per second.
    pub const MAX_SPEED: f32 = 1_000.0;
    /// Largest accepted angular speed, radians per second.
    pub const MAX_SPIN: f32 = 1_000.0;
    /// Largest accepted engine speed, revolutions per minute.
    pub const MAX_RPM: f32 = 100_000.0;
}
