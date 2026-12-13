//! Connection statistics.

/// What the game's network overlay can show.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetStats {
    /// Round trip, milliseconds (the clock sync's best recent sample, else QUIC's estimate).
    pub rtt_ms: f32,
    /// Share of this connection's sent QUIC packets that were lost, 0 to 1.
    pub loss: f32,
    pub poses_sent: u64,
    pub poses_received: u64,
    /// Poses the client did not send because the rate cap held them back.
    pub poses_held_back: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    /// Seconds since the connection came up.
    pub connected_s: f32,
}
