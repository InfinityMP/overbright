//! Overbright's online wire protocol, version 6 (0.17: compact poses, by a feature bit; 0.15: career events, tuned cars, player challenges; 0.14: game rooms, the
//! shared world, shared traffic, the Server Lobby; 0.13: the lobby; 0.12's race and handover messages, 0.11's race
//! messages, and the room code's join exchange before them, see ob-net's `pake`). The spec, with a vector for every
//! message: docs/developing/room-protocol.md (`tests/room_spec.rs` checks it).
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
//!
//! Two more protocols live here with versions of their own: verified play ([`verified`], `overbright-vp/1`) and the
//! operators' admin protocol ([`admin`], `overbright-admin/1`, docs/developing/admin-protocol.md).

pub mod admin;
pub mod codec;
pub mod game_code;
mod msg;
pub mod packed;
pub mod query;
mod validate;
pub mod verified;

pub use codec::{DecodeError, FrameError, FrameReader};
pub use msg::*;
pub use packed::{BatchedPose, MAX_POSE_BATCH, PACKED_LEN, PackedPose, PoseBatch};
pub use validate::{Validate, chat_clean, chat_glyph, native_glyph, remote_glyph};

/// The protocol version both sides must speak. The server refuses another one in the first message (the room code's
/// exchange carries it too), with words that say which side is older ([`version_words`]).
///
/// 1: 0.10.0. 2: 0.11 (the race messages, and the room code: the join exchange covers the certificate and starts with
/// this version). 3: 0.12 (a racer's "did not finish" report and result; the host's handover to a successor, #718:
/// `Reach`, `SuccessorKey`, `SuccessorAck`, `BeSuccessor`, `Successor`, `HandoverToken`, `HandoverReady`). 4: 0.13 (the
/// lobby, #743: `StageSetup`, `SetReady`, `Start`, the lobby in the room state, each player's slot and lobby state,
/// feature bits in the server's hello and the join, the native font's characters only in remote text, at most
/// [`limits::MAX_ROOM_PLAYERS`] players in a room state; typed chat behind [`features::CHAT`], #756: `Chat`,
/// `ChatKey`, `ChatMute` up, `Chat`, `ChatRefused`, `ChatMuted` down; what each player is doing, #767: `Activity`'s
/// `CareerRace`, `Shop`, `Scene`, `Menus`, `SetActivity` up, `PlayerInfo::activity`, `RaceEvent::SatOut`). 5: 0.14 (game
/// rooms on a server, #762, behind [`features::GAME_ROOMS`]: `ListGames`, `CreateGame`, `JoinGame` up, `GameList`,
/// `GameCreated`, `GameRefused` down; the shared world room, #759, behind [`features::WORLD`]: `JoinWorld`, `WorldList` up, `World`, `Worlds`
/// down, `RefuseReason::NoWorld`, `ErrorCode::InWorld` and `NoWorld`; shared traffic, #864, behind
/// [`features::TRAFFIC`]: `TrafficTake`, `TrafficGive` up, `Traffic`, `TrafficCars` down, the datagrams
/// `DatagramUp::Traffic` and `DatagramDown::Traffic`; the Server Lobby, #772, behind [`features::HUB`]:
/// `EnterHub`, `Invite`, `AnswerInvite` up, `HubEntered`, `Presence`, `Lobbies`, `Invited`, `InviteSent`,
/// `InviteEnded`, `InviteRefused`, `HubRefused` down, `RefuseReason::NoHub`; trust and moderation, #760: `RefuseReason::BadCar`,
/// `KickReason::Banned`, `Barred`, `NoKey`, `ErrorCode::BadName`, `BadCar`). 6: 0.15 (a career event as the picked
/// race, #787: `PickCareerRace` up, `RaceEvent::CareerEvent` down; tuned cars, #791, behind [`features::CAR_LOOK`]:
/// `SetLook` up, `Look` down; player challenges, #778, behind [`features::CHALLENGES`]: `Challenge`, `ChallengeAnswer`,
/// `ChallengeWithdraw` up, `Challenge(ChallengeEvent)` down; chat reports, #761, behind [`features::REPORT`]: `ChatReport` up,
/// never answered). Every version 4 and 5 message keeps its bytes. 0.17 still speaks 6: compact poses (#795) are behind
/// [`features::COMPACT_POSE`], so 0.15 and 0.16 games and servers play with it as before.
pub const PROTOCOL_VERSION: u16 = 6;

/// Feature bits of this protocol version: what one side offers ([`ServerMsg::Hello`]) or takes ([`ClientMsg::Join`])
/// on top of the version. A feature is used only when both sides have its bit; a bit a side does not know is ignored
/// (it is a feature of a later build of the same version). A version bump may reuse no bit.
pub mod features {
    /// The server answers the unauthenticated server-info query (#758).
    pub const SERVER_QUERY: u32 = 1 << 0;
    /// Typed chat in the room, with the server's limits (#756).
    pub const CHAT: u32 = 1 << 1;
    /// Game rooms (version 5, #762): the server lists its lobby games, makes one for a host with a join code of its
    /// own and resolves the code for a joiner ([`crate::ClientMsg::ListGames`], [`crate::ClientMsg::CreateGame`],
    /// [`crate::ClientMsg::JoinGame`]).
    pub const GAME_ROOMS: u32 = 1 << 2;
    /// The server runs a shared world: free roam with no host, in instances (version 5, #759).
    pub const WORLD: u32 = 1 << 3;
    /// Shared traffic in free roam (version 5, #864): the server groups the players whose traffic areas touch, one game
    /// of each group runs the traffic and the server passes its cars on ([`crate::ServerMsg::Traffic`],
    /// [`crate::DatagramUp::Traffic`]).
    pub const TRAFFIC: u32 = 1 << 4;
    /// The Server Lobby (version 5, #772): presence, the pushed list of lobby games and invites
    /// ([`crate::ClientMsg::EnterHub`], [`crate::ClientMsg::Invite`], [`crate::ClientMsg::AnswerInvite`]).
    pub const HUB: u32 = 1 << 5;
    /// Tuned cars (version 6, #791): each player says how its car looks ([`crate::ClientMsg::SetLook`]) and the room
    /// is told ([`crate::ServerMsg::Look`]), so the others draw it as built.
    pub const CAR_LOOK: u32 = 1 << 6;
    /// Player challenges (version 6, #778): a player challenges another of its room or world instance to a
    /// two-player race ([`crate::ClientMsg::Challenge`]); the result counts only when the server saw both cars race.
    pub const CHALLENGES: u32 = 1 << 7;
    /// Chat reports (version 6, #761): the server's operator takes reports ([`crate::ClientMsg::ChatReport`]), so a
    /// game shows Report. A server offers it only when its operator named a place for reports.
    pub const REPORT: u32 = 1 << 8;
    /// Compact poses (version 6, since 0.17, #795): the game may send [`crate::DatagramUp::PoseQ`] and the server sends it
    /// [`crate::DatagramDown::PoseBatch`]. Without the bit on both sides poses travel as [`crate::DatagramUp::Pose`] and
    /// [`crate::DatagramDown::Pose`], as in 0.15 and 0.16; players with and without it share a room.
    pub const COMPACT_POSE: u32 = 1 << 9;
    /// Every bit this version defines.
    pub const DEFINED: u32 =
        SERVER_QUERY | CHAT | GAME_ROOMS | WORLD | TRAFFIC | HUB | CAR_LOOK | CHALLENGES | REPORT | COMPACT_POSE;
    /// The bits this build offers and takes (each feature's slice adds its bit when it is built). A game takes
    /// [`CHAT`], [`TRAFFIC`] and [`CHALLENGES`] only when it asks for them (`ob_net::ClientOptions`).
    pub const THIS_BUILD: u32 = DEFINED;
}

/// Which side of a version refusal is older.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OlderSide {
    /// This game is older: it needs the update.
    ThisGame,
    /// The other side (the server, the host) is older.
    Other,
}

/// Which side is older when the other side speaks `theirs` (`None`: the same version).
pub fn older_side(theirs: u16) -> Option<OlderSide> {
    match theirs.cmp(&PROTOCOL_VERSION) {
        std::cmp::Ordering::Less => Some(OlderSide::Other),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(OlderSide::ThisGame),
    }
}

/// The words of a version refusal for a dialog: which side is older and what to do. `other` names the other side
/// ("the server", "the host").
pub fn version_words(other: &str, theirs: u16) -> String {
    let ours = PROTOCOL_VERSION;
    match older_side(theirs) {
        Some(OlderSide::ThisGame) => format!(
            "This game is older than {other} (online version {ours} here, {theirs} there): update Overbright to play with it."
        ),
        Some(OlderSide::Other) => format!(
            "{} is older than this game (online version {theirs} there, {ours} here): it needs an update to Overbright's current version.",
            capitalised(other)
        ),
        None => format!("{} speaks the same online version ({ours}).", capitalised(other)),
    }
}

/// The version refusal's words in `text` (a connection error may carry them after "could not connect: "), or `None` when
/// `text` is not one: [`version_words`], or the words a joiner speaking another version than this build's (a test) gets.
/// The game shows these in a dialog of their own (#754).
pub fn version_words_in(text: &str) -> Option<&str> {
    let words = text.strip_prefix("could not connect: ").unwrap_or(text);
    let is = words.starts_with("This game is older than ")
        || words.contains(" is older than this game (online version ")
        || words.contains("runs another Overbright version");
    is.then_some(words)
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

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
    /// A lobby game's name, characters (version 4).
    pub const GAME_NAME_CHARS: usize = 24;
    /// The most laps a lobby race may have: the native Quick Race's Laps row (1 to 10).
    pub const LOBBY_MAX_LAPS: u8 = 10;
    /// The longest Start countdown, in 1/60 s ticks (30 s).
    pub const MAX_COUNTDOWN_TICKS: u16 = 1800;
    /// Players in a handover roster or a barred list (the server's own room limit is [`MAX_ROOM_PLAYERS`]).
    pub const MAX_PLAYERS: usize = 16;
    /// Players in one room a server lets in, whatever its settings say: a race grid has eight slots
    /// (`ForwardStartingPosition` x8, slots 0..7), and a ninth car would share a slot with another.
    pub const MAX_ROOM_PLAYERS: usize = 8;
    /// A typed chat line, characters ([`crate::chat_clean`] cuts a line to it; the decoder refuses a longer one).
    pub const CHAT_CHARS: usize = 120;
    /// Players a room's mute list names at once ([`crate::ServerMsg::ChatMuted`]).
    pub const MAX_MUTED: usize = MAX_ROOM_PLAYERS;
    /// Games in one [`crate::ServerMsg::GameList`] (version 5); a longer list is asked for page by page.
    pub const MAX_LISTED_GAMES: usize = 32;
    /// The highest game join code ([`crate::game_code`], version 5): 45 bits.
    pub const MAX_GAME_CODE: u64 = (1 << crate::game_code::CODE_BITS) - 1;
    /// Players one world update names, new or changed and left each (version 5): a joiner gets a big instance in
    /// several updates, so none comes near [`MAX_CONTROL`](crate::MAX_CONTROL) (the longest is measured in
    /// `tests/fuzz.rs`). A world instance itself has no fixed cap: its capacity is the operator's setting.
    pub const WORLD_BATCH: usize = 32;
    /// World instances one [`crate::ServerMsg::Worlds`] lists (version 5).
    pub const MAX_WORLD_LIST: usize = 64;
    /// Shared traffic cars in one traffic datagram (version 5, #864): the largest batch fits [`MAX_DATAGRAM`](crate::MAX_DATAGRAM)
    /// (measured in `tests/fuzz.rs`).
    pub const TRAFFIC_BATCH: usize = 9;
    /// Shared traffic cars in one [`crate::ServerMsg::TrafficCars`] (version 5).
    pub const MAX_TRAFFIC_CARS: usize = 64;
    /// Shared traffic cars in one [`crate::ClientMsg::TrafficGive`] (version 5).
    pub const TRAFFIC_GIVE: usize = 16;
    /// Players a [`crate::TrafficRole`] names as its group (version 5).
    pub const MAX_TRAFFIC_GROUP: usize = 32;
    /// Held cars a [`crate::TrafficRole`] names (version 5).
    pub const MAX_TRAFFIC_HELD: usize = 16;
    /// Players one Server Lobby presence update names, new or changed and left each (version 5); a bigger list goes
    /// out in several updates.
    pub const HUB_BATCH: usize = 32;
    /// Parts in one [`crate::CarLook`] (version 6): the original's part slots are 0 to 0xA9 (0xAA of them).
    pub const MAX_LOOK_PARTS: usize = 0xAA;
    /// The highest performance part number of a [`crate::CarLook`] (version 6): the original's are 0 to 0x43.
    pub const MAX_PERF_ID: u8 = 0x43;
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
