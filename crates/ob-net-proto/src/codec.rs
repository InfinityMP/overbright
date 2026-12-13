//! Encoding, decoding and framing. Nothing here panics on any input.

use crate::{MAX_CONTROL, MAX_DATAGRAM, Validate};
use serde::{Serialize, de::DeserializeOwned};

/// Why bytes did not become a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Longer than the cap for this kind of message.
    TooLong,
    /// Not a message of this type (bad tag, truncated, text not UTF-8, ...).
    Malformed,
    /// A message, but bytes follow it.
    Trailing,
    /// A message, but a value is out of range (the text names which).
    Invalid(&'static str),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::TooLong => write!(f, "message too long"),
            DecodeError::Malformed => write!(f, "malformed message"),
            DecodeError::Trailing => write!(f, "bytes after the message"),
            DecodeError::Invalid(what) => write!(f, "invalid value: {what}"),
        }
    }
}

impl std::error::Error for DecodeError {}

fn decode_capped<T: DeserializeOwned + Validate>(bytes: &[u8], cap: usize) -> Result<T, DecodeError> {
    if bytes.len() > cap {
        return Err(DecodeError::TooLong);
    }
    let (v, rest) = postcard::take_from_bytes::<T>(bytes).map_err(|_| DecodeError::Malformed)?;
    if !rest.is_empty() {
        return Err(DecodeError::Trailing);
    }
    v.validate().map_err(DecodeError::Invalid)?;
    Ok(v)
}

/// Decodes one control message (a frame's payload).
pub fn decode_control<T: DeserializeOwned + Validate>(bytes: &[u8]) -> Result<T, DecodeError> {
    decode_capped(bytes, MAX_CONTROL)
}

/// Decodes one datagram.
pub fn decode_datagram<T: DeserializeOwned + Validate>(bytes: &[u8]) -> Result<T, DecodeError> {
    decode_capped(bytes, MAX_DATAGRAM)
}

/// Encodes a control message as a frame: `u16` little-endian length, then the payload.
pub fn encode_control<T: Serialize>(msg: &T) -> Result<Vec<u8>, DecodeError> {
    let payload = postcard::to_stdvec(msg).map_err(|_| DecodeError::Malformed)?;
    if payload.len() > MAX_CONTROL {
        return Err(DecodeError::TooLong);
    }
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Encodes a datagram's bytes.
pub fn encode_datagram<T: Serialize>(msg: &T) -> Result<Vec<u8>, DecodeError> {
    let payload = postcard::to_stdvec(msg).map_err(|_| DecodeError::Malformed)?;
    if payload.len() > MAX_DATAGRAM {
        return Err(DecodeError::TooLong);
    }
    Ok(payload)
}

/// The stream cannot be cut into frames any more (the connection should be closed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// A frame announced more than [`MAX_CONTROL`] bytes.
    Oversize,
}

/// Cuts a byte stream into frames. Feed it what the stream delivers, in any chunking.
#[derive(Debug, Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole frame's payload, `Ok(None)` when more bytes are needed. After `Err` the stream is unusable.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        if self.buf.len() < 2 {
            return Ok(None);
        }
        let len = u16::from_le_bytes([self.buf[0], self.buf[1]]) as usize;
        if len > MAX_CONTROL {
            return Err(FrameError::Oversize);
        }
        if self.buf.len() < 2 + len {
            return Ok(None);
        }
        let payload = self.buf[2..2 + len].to_vec();
        self.buf.drain(..2 + len);
        Ok(Some(payload))
    }

    /// Bytes held back waiting for the rest of a frame (never more than a frame).
    pub fn pending(&self) -> usize {
        self.buf.len()
    }
}
