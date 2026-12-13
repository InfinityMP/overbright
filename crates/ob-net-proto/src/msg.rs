//! The messages. The order of variants and fields is the wire format (see the crate docs).

use serde::{Deserialize, Serialize};

/// What the player is doing (as the game's presence code knows it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    #[default]
    FreeRoam,
    Racing,
    Paused,
}

/// Bits of [`Pose::lights`].
pub mod lights {
    pub const HEADLIGHTS: u8 = 1;
    pub const BRAKE: u8 = 2;
    pub const LEFT: u8 = 4;
    pub const RIGHT: u8 = 8;
    pub const REVERSE: u8 = 16;
    pub const NITRO: u8 = 32;
    /// All defined bits; a message with another bit set is malformed.
    pub const ALL: u8 = 63;
}

/// One car's state at one moment: what the receiver needs to draw it and play its engine (the fields of the game's
/// presence `RemotePose`, plus a sequence number and the lights). Units: metres, metres per second, radians per second;
/// the orientation is a unit quaternion x, y, z, w.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Counts up by one per pose the sender makes (wraps); the server relays every pose, the receiver orders them.
    pub seq: u16,
    /// The sender's clock when the state was taken: microseconds of the server clock (as the client estimates it),
    /// modulo 2^32 (wraps every 71 minutes).
    pub sent_us: u32,
    /// Changes when the sender jumped (teleport, reset, new activity): the receiver does not blend across it.
    pub epoch: u8,
    pub activity: Activity,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub orientation: [f32; 4],
    pub spin: [f32; 3],
    /// -1 (left) to 1 (right).
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    /// Engine speed, for the engine sound.
    pub rpm: f32,
    /// Forward speed (negative backwards).
    pub speed: f32,
    pub gear: i8,
    /// [`lights`] bits.
    pub lights: u8,
}

/// A player's look: the game maps the numbers (car id, paint colour as 0xRRGGBB).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub car: u16,
    pub color: u32,
}

/// Proof that this client held a slot before, to take it back after a dropped connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    pub player: u32,
    pub token: [u8; 16],
}

/// Client to server, on the control stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// The first message: the protocol version and the client's build (free text, for logs).
    Hello { version: u16, build: String },
    /// Enter a room (made when it does not exist). With `resume` the client takes its old slot back.
    Join { room: String, profile: Profile, resume: Option<Resume> },
    /// Change this player's name, car or colour.
    SetProfile(Profile),
    /// Say a quick-chat phrase (the number is the flavor's; the text is the receiver's language).
    Say { phrase: u16 },
    /// The host picks the sprint everybody loads (the game's own sprint id).
    PickSprint { sprint: u32 },
    /// This client has loaded the picked sprint.
    RaceReady,
    /// This client crossed the line after `time_ms` from the countdown's go.
    FinishReport { time_ms: u32 },
    /// The host cancels the race.
    AbortRace,
    /// Leave the room (the connection stays).
    Leave,
}

/// Why the server turned a client away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefuseReason {
    /// The server speaks `server`.
    VersionMismatch {
        server: u16,
    },
    ServerFull,
    RoomFull,
    NameTaken,
    BadName,
    /// Sent a message out of order (Join before Hello, a second Hello, ...).
    Protocol,
    Other(String),
}

/// Why the server removed a client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KickReason {
    /// Too many malformed messages.
    Malformed,
    /// Sent more than the limits allow.
    RateLimit,
    /// Did not say hello and join in time.
    Timeout,
    /// The same player came back with its resume token on another connection.
    Replaced,
    ServerClosing,
    Other(String),
}

/// A request the server did not act on (the connection stays).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    NotInRoom,
    NotHost,
    RaceBusy,
    NoRace,
    /// The finish report cannot be true (too short, or from the future).
    BadFinish,
    SayTooFast,
    /// The new name is taken in the room or not allowed.
    NameTaken,
}

/// How far a room's race is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RacePhase {
    #[default]
    Idle,
    /// Everybody loads the sprint.
    Loading {
        sprint: u32,
    },
    /// The race starts at `go_at_us` (server clock, microseconds).
    Countdown {
        sprint: u32,
        go_at_us: u64,
    },
    Running {
        sprint: u32,
        go_at_us: u64,
    },
}

/// One player in a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub id: u32,
    pub profile: Profile,
    /// Takes part in the race now running.
    pub in_race: bool,
}

/// The room as everybody in it sees it; sent whenever it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomState {
    pub room: String,
    pub host: u32,
    pub players: Vec<PlayerInfo>,
    pub race: RacePhase,
}

/// How a racer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinishStatus {
    Finished,
    /// Did not finish in time.
    TimedOut,
    /// Left or dropped during the race.
    Left,
}

/// One line of the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultEntry {
    pub player: u32,
    /// 1-based; the ones who did not finish follow the finishers, in the order they dropped out.
    pub place: u8,
    pub status: FinishStatus,
    /// The reported race time (`Finished` only).
    pub time_ms: Option<u32>,
}

/// What happens in a room's race.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RaceEvent {
    /// Load this sprint; answer with [`ClientMsg::RaceReady`].
    Load {
        sprint: u32,
        racers: Vec<u32>,
    },
    /// Everyone is ready (or the load timed out): go at this server time.
    Countdown {
        go_at_us: u64,
    },
    /// The final order.
    Results {
        sprint: u32,
        entries: Vec<ResultEntry>,
    },
    Aborted,
}

/// Server to client, on the control stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    /// The answer to a good Hello: the server's clock now (a first guess for the clock offset) and the most poses
    /// per second it takes from a client.
    Hello {
        version: u16,
        server_time_us: u64,
        pose_hz: u8,
    },
    /// The answer to a good Join; the room state follows.
    Joined {
        player: u32,
        token: [u8; 16],
    },
    Refused(RefuseReason),
    Room(RoomState),
    Said {
        player: u32,
        phrase: u16,
    },
    Race(RaceEvent),
    Error(ErrorCode),
    /// The server is about to close this connection.
    Kicked(KickReason),
}

/// Client to server, as datagrams.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum DatagramUp {
    Pose(Pose),
    /// Clock sync: `client_us` is the client's own clock, echoed back.
    ClockPing {
        id: u16,
        client_us: u64,
    },
}

/// Server to client, as datagrams.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum DatagramDown {
    Pose {
        player: u32,
        pose: Pose,
    },
    /// `server_us` is the server clock when the ping arrived.
    ClockPong {
        id: u16,
        client_us: u64,
        server_us: u64,
    },
}
