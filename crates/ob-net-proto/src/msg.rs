//! The messages. The order of variants and fields is the wire format (see the crate docs).

use crate::packed::{PackedPose, PoseBatch};
use serde::{Deserialize, Serialize};

/// What the player is doing, as its own game says ([`ClientMsg::SetActivity`], and the pose for drawing). Only
/// [`FreeRoam`](Activity::FreeRoam) and [`Paused`](Activity::Paused) (free roam's own pause, map or statistics) can be
/// loaded into the room's race: a player doing anything else sits a picked race out ([`RaceEvent::SatOut`]), so a race
/// pick never pulls it out of a career race, a shop or a scene (#767). New activities are appended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activity {
    #[default]
    FreeRoam,
    /// In the room's own race.
    Racing,
    /// Free roam's own pause, its map or its statistics: free roam is held under it.
    Paused,
    /// A race of its own (a career event, a challenge, Quick Race), its pause, results and reward (#767).
    CareerRace,
    /// A shop, the garage or a car lot, and their screens (#767).
    Shop,
    /// A scene: a shop's drive-in, a story scene, a movie, a magazine shoot (#767).
    Scene,
    /// Any other screen: a dialog, a message, the front end (#767).
    Menus,
}

impl Activity {
    /// Whether a race the host picks can be loaded for this player: free roam and its pause only.
    pub fn loadable(self) -> bool {
        matches!(self, Activity::FreeRoam | Activity::Paused)
    }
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

/// One fitted part of a [`CarLook`]: the part slot of the game's own part table and the part's hash in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookPart {
    pub slot: u8,
    pub hash: u32,
}

/// How a player's tuned car looks (version 6, [`features::CAR_LOOK`](crate::features::CAR_LOOK), #791): the car number
/// of its profile and what is fitted on it, as numbers of the game's own tables. A receiver builds the car from its
/// own game files with the game's own car assembly; a part it does not know falls back to the stock part. No file,
/// picture or model is ever sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarLook {
    /// The car number of the sender's [`Profile::car`] this look is for (a look of another car is not applied).
    pub car: u16,
    /// The fitted parts that are not the stock ones (body kit, paint, vinyls and their colours, decals, rims, ...),
    /// by slot, in rising slot order, each slot once, at most [`limits::MAX_LOOK_PARTS`].
    pub parts: Vec<LookPart>,
    /// The fitted performance part numbers (0 to [`limits::MAX_PERF_ID`]) as a bit set: number `n` is bit `n % 32` of
    /// word `n / 32`. The visible ones among them (engine bay, brakes, camber) show on the car.
    pub perf: [u32; 3],
}

/// Proof that this client held a slot before, to take it back after a dropped connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    pub player: u32,
    pub token: [u8; 16],
}

/// The kind of race a room runs. The order is the wire format: new modes are added at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RaceMode {
    Sprint,
    Circuit,
    /// Underground Racing League.
    Url,
    StreetX,
    Drag,
    Drift,
}

/// How a mode ranks its racers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scoring {
    /// The lowest time wins.
    Time,
    /// The highest score wins.
    Score,
}

impl RaceMode {
    /// What this mode's finish report carries.
    pub fn scoring(self) -> Scoring {
        match self {
            RaceMode::Drift => Scoring::Score,
            _ => Scoring::Time,
        }
    }

    /// Whether the mode can run more than one lap (Drift too on its laps tracks: Quick Race's Drift has a Laps row).
    pub fn lapped(self) -> bool {
        matches!(self, RaceMode::Circuit | RaceMode::Url | RaceMode::StreetX | RaceMode::Drift)
    }
}

/// Bits of [`RaceSetup::options`].
pub mod race_options {
    /// Run the track the other way (tracks that allow it).
    pub const REVERSE: u32 = 1;
    /// All defined bits; a message with another bit set is malformed.
    pub const ALL: u32 = 1;
}

/// Which race the host picked: the mode, the game's own track number, the laps and the options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceSetup {
    pub mode: RaceMode,
    /// The game's own track id.
    pub track: u32,
    /// 1 for the modes that are not lapped.
    pub laps: u8,
    /// [`race_options`] bits.
    pub options: u32,
}

impl RaceSetup {
    pub fn sprint(track: u32) -> Self {
        Self { mode: RaceMode::Sprint, track, laps: 1, options: 0 }
    }
}

/// What a racer reports at the end, and what the results show: a time (lower is better) or a score (higher is better),
/// as the mode says ([`RaceMode::scoring`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RaceValue {
    /// Milliseconds from the countdown's go to the finish.
    Time(u32),
    Score(u32),
}

/// Client to server, on the control stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// The first message: the protocol version and the client's build: free text, and after it, for a
    /// host that checks who joins (ob-server's `Gate`), what proves the player's name; never logged. Its layout is the same
    /// in every version (so is the answer that refuses another version, [`RefuseReason::VersionMismatch`]): an older or
    /// newer build always gets as far as the version check and is told which side is older.
    Hello { version: u16, build: String },
    /// Enter a room (made when it does not exist). With `resume` the client takes its old slot back. `features`: the
    /// [`features`](crate::features) this client takes (version 4; unknown bits are ignored).
    Join { room: String, profile: Profile, resume: Option<Resume>, features: u32 },
    /// Change this player's name, car or colour.
    SetProfile(Profile),
    /// Say a quick-chat phrase (the number is the flavor's; the text is the receiver's language).
    Say { phrase: u16 },
    /// The host picks the race everybody loads.
    PickRace(RaceSetup),
    /// This client has loaded the picked race.
    RaceReady,
    /// This client finished: its time from the countdown's go, or its score.
    FinishReport(RaceValue),
    /// The host cancels the race.
    AbortRace,
    /// Leave the room (the connection stays).
    Leave,
    /// The host lets a player the server removed (for repeated flagged results) join the room again. Takes the
    /// name as the host's list ([`ServerMsg::Barred`]) shows it.
    LetRejoin { name: String },
    /// This client's race ended without a finish: a blown engine or a false start in a drag, a car that is out. The
    /// server lists it as "did not finish" ([`FinishStatus::DidNotFinish`]) at the moment the report came.
    DidNotFinish,
    /// How the others could reach this player if it had to host the session (#718): the server picks the successor
    /// from the players that say they can be reached. Sent again when it changes.
    Reach(Reach),
    /// The successor's answer to [`ServerMsg::BeSuccessor`]: the fingerprint of the server key it made in advance.
    SuccessorKey { fingerprint: [u8; 16] },
    /// This player holds the successor's fingerprint announced by [`ServerMsg::Successor`].
    SuccessorAck { fingerprint: [u8; 16] },
    /// The host sets up or edits the room's lobby game (version 4). A changed race takes every ready mark back and
    /// stops a countdown; a changed name, size or access does not. Not while a race runs.
    StageSetup(LobbySetup),
    /// This player marks itself ready or not ready (version 4). It names no player: it is always the sender's own mark.
    /// Not ready while the countdown runs stops it.
    SetReady(bool),
    /// The host starts the staged race (version 4): every other player must be ready. The server answers with a
    /// [`Countdown`] in the room state; when it ends the room loads the race ([`RaceEvent::Load`]). A second Start
    /// while one counts down is refused ([`ErrorCode::CountdownRunning`]) and does not restart it.
    Start,
    /// A typed chat line (version 4, [`features::CHAT`](crate::features::CHAT)): 1 to [`limits::CHAT_CHARS`]
    /// characters of [`chat_glyph`](crate::chat_glyph)s, no space at either end ([`chat_clean`](crate::chat_clean)
    /// makes a line so). The server decides: it relays the line to the room ([`ServerMsg::Chat`]) or says why not
    /// ([`ServerMsg::ChatRefused`]); a line the decoder refuses is a malformed message.
    Chat { text: String },
    /// The key this player chats under, proven for this connection (version 4, chat): its Ed25519 signature of the
    /// connection's binding (see `ob_net::player_key::prove_room_key`). Mutes and bans hold the key, not the name.
    /// Sent once after [`ServerMsg::Joined`]; a second, different key on the same connection is ignored.
    ChatKey(KeyProof),
    /// The host mutes or unmutes a player of the room for chat (version 4, chat): the server relays none of its lines
    /// until the host unmutes it, also when it comes back under its key.
    ChatMute { player: u32, muted: bool },
    /// What this player is doing now (version 4, #767): sent when it changes, and once after the join. The server keeps
    /// it for the room state ([`PlayerInfo::activity`]) and loads a picked race only for players in free roam or its
    /// pause ([`Activity::loadable`]). The server keeps every change; the room state it makes for everybody takes from
    /// the lobby's allowance.
    SetActivity(Activity),
    /// The host takes another player out of the room (version 4, #750): the server sends that player
    /// [`ServerMsg::Removed`] with [`RemovedReason::Kicked`], and the room refuses it ([`RefuseReason::Removed`]) by
    /// its name and its connection for the rest of the room's life, until the host lets it in again
    /// ([`ClientMsg::LetRejoin`]). Not the host itself.
    Kick { player: u32 },
    /// Game rooms (version 5, [`features::GAME_ROOMS`](crate::features::GAME_ROOMS)): the server's lobby games from
    /// game number `from` on, at most [`limits::MAX_LISTED_GAMES`] ([`ServerMsg::GameList`]). Asked before a join (or
    /// in a room); the server rate limits it.
    ListGames { from: u32 },
    /// Game rooms (version 5): make a new lobby game on this server with this player as its host and `setup` staged.
    /// The answer is [`ServerMsg::Joined`], the room state and [`ServerMsg::GameCreated`] with the game's join code, or
    /// [`ServerMsg::GameRefused`] (the connection stays, not in a room). `features` as in [`ClientMsg::Join`].
    CreateGame { profile: Profile, setup: LobbySetup, features: u32 },
    /// Game rooms (version 5): join a lobby game of this server, by its number from the list (an open game only) or
    /// by its join code (any game; the server resolves it). The answer is a join's, or [`ServerMsg::GameRefused`].
    JoinGame { target: GameTarget, profile: Profile, features: u32 },
    /// Enter the server's shared world (version 5, [`features::WORLD`](crate::features::WORLD), #759): a free roam with
    /// no host, in one of the server's world instances. `instance`: the one to enter (numbered from 1), or `None` for
    /// the server's pick (the lowest-numbered one with room, a new one when every one is full). The server answers
    /// [`ServerMsg::Joined`] and the world's players ([`ServerMsg::World`]), or a refusal (no world on this server,
    /// the picked instance full, every instance full, the name taken). `features`: as in [`ClientMsg::Join`].
    JoinWorld { profile: Profile, resume: Option<Resume>, instance: Option<u16>, features: u32 },
    /// Ask for the server's world instances and how full each is (version 5, world): the answer is
    /// [`ServerMsg::Worlds`]. Taken after the hello, joined or not.
    WorldList,
    /// Shared traffic (version 5, [`features::TRAFFIC`](crate::features::TRAFFIC), #864): this player's car hit the
    /// group's shared traffic car `car` (its [`SharedCar::id`]) and runs it from now on in its own game, as offline
    /// after a hit, sending its states up in its own [`DatagramUp::Traffic`]. `epoch`: the [`TrafficRole::epoch`] the
    /// player holds; a stale one, a car already held or one the group does not have is ignored. The group learns who
    /// holds it from the next [`ServerMsg::Traffic`].
    TrafficTake { epoch: u16, car: u32 },
    /// Shared traffic (version 5): cars this player held (or ran as the group's owner until a moment ago) go back to
    /// the group's owner with their last states, at most [`limits::TRAFFIC_GIVE`]. The server hands them on in
    /// [`ServerMsg::TrafficCars`].
    TrafficGive { epoch: u16, cars: Vec<SharedCar> },
    /// Enter the server's Server Lobby (version 5, [`features::HUB`](crate::features::HUB), #772): from a greeted
    /// connection that is in no room. The player is listed in the lobby's presence under `profile` and gets
    /// [`ServerMsg::HubEntered`], then the presence list ([`ServerMsg::Presence`]) and the open lobbies
    /// ([`ServerMsg::Lobbies`]), then their changes. A second one in the lobby changes the profile. Refusals are
    /// [`ServerMsg::HubRefused`] and keep the connection.
    EnterHub { profile: Profile, features: u32 },
    /// Invite a player of the Server Lobby's presence list (its number there) into the lobby game this player is in
    /// (version 5, hub). The answer is [`ServerMsg::InviteSent`] or [`ServerMsg::InviteRefused`].
    Invite { player: u32 },
    /// Accept or decline an invite ([`ServerMsg::Invited`]) by its number (version 5, hub). Accepting joins the game as
    /// [`ClientMsg::JoinGame`] does (also a code game: the invite is the admission), from the Server Lobby only.
    AnswerInvite { invite: u32, accept: bool },
    /// The host picks a race that is a career event of its own career (version 6, #787): `setup` is what everybody
    /// loads, exactly as [`ClientMsg::PickRace`], and `event` is the career event's hash (the event's `unlock` in the
    /// game's career table, never 0). The server relays it to the room as [`RaceEvent::CareerEvent`] right after the
    /// load; it does nothing else with it. Each game works out for itself whether the event is open in its own save.
    PickCareerRace { setup: RaceSetup, event: u32 },
    /// The tuned car this player drives looks like this (version 6, [`features::CAR_LOOK`](crate::features::CAR_LOOK),
    /// #791). Sent when the look changes (the newest at most about once a second) and once after every join; the look
    /// is for the car of the sender's profile (a look of another car is dropped). The server keeps the newest, tells
    /// the others ([`ServerMsg::Look`]) and a joiner gets every look in the room. Its own allowance: past it the newest
    /// look waits and goes out when the allowance has a message again.
    SetLook(CarLook),
    // Version 6 (0.15), player challenges (#778): a block of its own, after the tuned cars'.
    /// Challenge another player of this room or world instance to a race (version 6,
    /// [`features::CHALLENGES`](crate::features::CHALLENGES), #778): enumerated rows only, no text. The server passes
    /// it on ([`ChallengeEvent::Offered`] to `to`, [`ChallengeEvent::Sent`] back) or refuses it
    /// ([`ChallengeEvent::Refused`]).
    Challenge { to: u32, race: ChallengeRace },
    /// The challenged player's answer to [`ChallengeEvent::Offered`] (version 6): accept starts the two-player race,
    /// decline ends the challenge. It names no player: only the challenged player can answer its own offer.
    ChallengeAnswer { challenge: u32, accept: bool },
    /// The challenger takes its open challenge back before it is answered (version 6).
    ChallengeWithdraw { challenge: u32 },
    // Version 6 (0.15), chat reports (#761): a block of its own, after the challenges'.
    /// Report a player's chat to the server's operator (version 6, [`features::REPORT`](crate::features::REPORT),
    /// #761): `player` is its number in this room, world instance or the Server Lobby. Sent only when the player
    /// confirmed it. The server sends that player's key and its own copy of the player's last few lines to the place
    /// its operator configured; nothing comes from the reporter but the number. Never answered: a report the server
    /// refuses (reports off, no proven key, not together, too many) is dropped without a word.
    ChatReport { player: u32 },
}

/// Which game a [`ClientMsg::JoinGame`] means (version 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameTarget {
    /// The game's number in [`ServerMsg::GameList`]: an [`Access::Open`] game only.
    Listed { game: u32 },
    /// The game's join code (its [`CODE_BITS`](crate::game_code::CODE_BITS) bits, see [`crate::game_code`]).
    Code { code: u64 },
}

/// One lobby game in a [`ServerMsg::GameList`] (version 5): what the LAN tab's list shows. Nothing about the players
/// but how many there are; a code game shows its lock (its `setup.access`), never its code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEntry {
    /// The game's number on this server (counts up, never reused while the server runs).
    pub game: u32,
    pub setup: LobbySetup,
    /// Players in it now, at most `setup.max_players`.
    pub racers: u8,
    pub phase: GamePhase,
}

/// Where a listed game is (version 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamePhase {
    /// Players are in the game room.
    Waiting,
    /// The host's Start counts down.
    Countdown,
    /// A race is loading or running.
    Racing,
}

/// Why the server did not list, make or join a game (version 5). The connection stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameRefusal {
    /// The server has no game rooms, or the request did not take [`features::GAME_ROOMS`](crate::features::GAME_ROOMS).
    Off,
    /// No game has this number or this code (a wrong code counts as a miss against the asker's address).
    NoSuchGame,
    /// The game takes players with its join code only.
    NeedsCode,
    /// Too many wrong codes from this address: no code is looked up for it for this many more seconds.
    LockedOut { seconds: u16 },
    /// Too many wrong codes on the whole server just now: no code is looked up for anybody for a moment.
    Busy,
    /// Lists or new games asked too fast.
    TooFast,
    /// This address holds as many games as it may, or the server as many rooms as it may.
    TooManyGames,
    /// The game's setup was refused (the track, the mode).
    Setup(ErrorCode),
}

/// A key and its Ed25519 signature (the signature's two 32-byte halves, R and S) of what the receiver names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyProof {
    pub key: [u8; 32],
    pub sig_r: [u8; 32],
    pub sig_s: [u8; 32],
}

impl KeyProof {
    /// The signature's 64 bytes.
    pub fn signature(&self) -> [u8; 64] {
        let mut s = [0u8; 64];
        s[..32].copy_from_slice(&self.sig_r);
        s[32..].copy_from_slice(&self.sig_s);
        s
    }

    pub fn new(key: [u8; 32], sig: [u8; 64]) -> Self {
        let (mut sig_r, mut sig_s) = ([0u8; 32], [0u8; 32]);
        sig_r.copy_from_slice(&sig[..32]);
        sig_s.copy_from_slice(&sig[32..]);
        Self { key, sig_r, sig_s }
    }
}

/// Why the server did not relay a chat line (version 4). The line is gone; nothing else changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatRefusal {
    /// Chat is not on for this player: the server does not offer it, or the join did not take it.
    Off,
    /// No key proven on this connection yet ([`ClientMsg::ChatKey`]).
    NoKey,
    /// Faster than the server's chat allowance; the line may be sent again later.
    TooFast,
    /// The host muted this player ([`ClientMsg::ChatMute`]).
    Muted,
    /// The server's operator banned this key from chat.
    Banned,
}

/// How a player can be reached by the others (what [`ClientMsg::Reach`] reports).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReachKind {
    /// Nothing the others could use: behind a router with no mapped port, and no meeting server to help.
    Unreachable,
    /// The router opened a port (UPnP or NAT-PMP).
    Mapped,
    /// A public address.
    Public,
    /// It can register its room with the meeting server it joined through (the others then find it by lookup, and
    /// punch or relay).
    Rendezvous,
    /// An address on the local network, on a port the player keeps for it (#719; appended after the others, as every
    /// variant of this protocol version is).
    Lan,
}

/// A player's reachability report. The server does not probe it: a wrong claim only costs the session its
/// successor, never a player's secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    pub kind: ReachKind,
    /// The addresses (at most [`limits::MAX_REACH_ADDRS`]) where the player would listen; empty for
    /// [`ReachKind::Rendezvous`] and [`ReachKind::Unreachable`].
    pub addrs: Vec<std::net::SocketAddr>,
}

impl Reach {
    pub fn unreachable() -> Self {
        Self { kind: ReachKind::Unreachable, addrs: Vec::new() }
    }
    pub fn rendezvous() -> Self {
        Self { kind: ReachKind::Rendezvous, addrs: Vec::new() }
    }
    /// Whether the others could reach a player that reports this.
    pub fn reachable(&self) -> bool {
        self.kind != ReachKind::Unreachable
    }
}

/// The player the host named to take the session over, with the server key it made in advance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuccessorInfo {
    pub player: u32,
    /// The fingerprint of the successor's server certificate: nobody has to trust an unknown key later.
    pub fingerprint: [u8; 16],
    pub kind: ReachKind,
    pub addrs: Vec<std::net::SocketAddr>,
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
    /// The server removed this player from the room (repeated flagged results); the host can let it in again.
    Removed,
    /// The server runs no shared world (version 5, [`ClientMsg::JoinWorld`]).
    NoWorld,
    /// The server has no Server Lobby, or the request did not take [`features::HUB`](crate::features::HUB) (version 5,
    /// [`ClientMsg::EnterHub`]).
    NoHub,
    /// The profile's car is not one this server's car table lets a player drive (version 5, #760): an unknown car
    /// number, or a car no player can own (traffic). Only a server that has the operator's game data checks this.
    BadCar,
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
    /// The key this connection proved is on the operator's ban list (version 5, #760).
    Banned,
    /// The operator took this key off the server, or the server took it out of the shared world for flagged poses
    /// (version 5, #760): the key and the name may come back after `secs` seconds.
    Barred { secs: u32 },
    /// The shared world needs a proven player key ([`ClientMsg::ChatKey`]) soon after the join and none came
    /// (version 5, #760).
    NoKey,
}

/// A request the server did not act on (the connection stays).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    NotInRoom,
    NotHost,
    RaceBusy,
    NoRace,
    /// The finish report cannot be true (too short, from the future, or the wrong kind for the mode).
    BadFinish,
    SayTooFast,
    /// The new name is taken in the room or not allowed.
    NameTaken,
    /// The picked race is not one this server can run (laps, options or track not allowed).
    BadRace,
    /// A successor message from a player that is not the successor (#718).
    NotSuccessor,
    /// A lobby message in a room that has no lobby game (version 4).
    NoLobby,
    /// The host's Start while some other player is not ready.
    NotAllReady,
    /// A Start while the countdown runs: the running one goes on unchanged.
    CountdownRunning,
    /// The staged race's track is not in this server's (or this game's) data.
    TrackNotInstalled,
    /// The staged race's track does not run the staged mode.
    TrackNotForMode,
    /// The staged laps are out of the mode's range.
    BadLaps,
    /// The staged size is below the players already in the room.
    TooManyPlayers,
    /// Lobby messages faster than the server takes them.
    TooFast,
    /// A request a shared world room has no use for (version 5): it has no host, no lobby game, no race and no
    /// handover.
    InWorld,
    /// The server runs no shared world (version 5): its operator turned it off, or it never offers one.
    NoWorld,
    /// A new name the server's name filter refuses (version 5, #760).
    BadName,
    /// A new car this server's car table does not let a player drive (version 5, #760).
    BadCar,
}

/// How far a room's race is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RacePhase {
    #[default]
    Idle,
    /// Everybody loads the sprint.
    Loading {
        setup: RaceSetup,
    },
    /// The race starts at `go_at_us` (server clock, microseconds).
    Countdown {
        setup: RaceSetup,
        go_at_us: u64,
    },
    Running {
        setup: RaceSetup,
        go_at_us: u64,
    },
}

/// Where a player is in the lobby's round (version 4): the Game Room shows it next to the name. The server derives
/// it; a client never sends it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyState {
    /// In the room, not ready (the state of a newcomer, and of everybody after the host changed the race).
    #[default]
    NotReady,
    /// Marked ready ([`ClientMsg::SetReady`]).
    Ready,
    /// Loading the race the room started.
    Loading,
    /// In the race (loaded, counting down or driving, and not finished yet).
    Racing,
    /// Finished (or out of) the race and looking at the results, until it marks itself ready or not ready again.
    Results,
}

/// One player in a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub id: u32,
    pub profile: Profile,
    /// The player's place in the room, 0 to [`limits::MAX_ROOM_PLAYERS`] - 1, unique in the room: the grid slot it
    /// starts the race from and the row the Game Room shows it on. Kept while the player stays.
    pub slot: u8,
    pub state: LobbyState,
    /// What the player is doing, as its game last said ([`ClientMsg::SetActivity`], version 4, #767); free roam until
    /// it says. The server fills it in.
    pub activity: Activity,
}

impl PlayerInfo {
    /// Takes part in the race now running (loading or racing, not finished).
    pub fn in_race(&self) -> bool {
        matches!(self.state, LobbyState::Loading | LobbyState::Racing)
    }
}

/// Who may join a lobby game (version 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Access {
    /// Anybody who finds the game may join.
    #[default]
    Open,
    /// Only who has the game's join code (the room code's secret, proven without sending it; see ob-net's `pake`).
    Code,
}

/// The game a host sets up in its lobby (version 4): what the lobby list shows and the race the Start button runs.
/// The host edits it with [`ClientMsg::StageSetup`]; the server keeps it in [`RoomState::lobby`]. Tracks and cars are
/// named by the game's own numbers only; a receiver refuses a number its game data does not have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbySetup {
    /// The game's name (1 to [`limits::GAME_NAME_CHARS`] characters the native font draws).
    pub name: String,
    /// The race the host staged: laps 1 to [`limits::LOBBY_MAX_LAPS`] for the lapped modes, 1 for the others.
    pub race: RaceSetup,
    /// The most players the game takes, 2 to [`limits::MAX_ROOM_PLAYERS`].
    pub max_players: u8,
    pub access: Access,
}

/// The host's Start, counting down (version 4). The countdown is released by simulation ticks: it ends at
/// [`Countdown::release_us`] on the server clock, `ticks` 1/60 s ticks after `from_us`, and a game releases it on the
/// first tick of its fixed 1/60 s step at or after that moment, so it ends on the same tick at any frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Countdown {
    /// Counts the room's countdowns (wraps): a new number is a new countdown, the same number the same one (a
    /// repeated room state never restarts what a game shows).
    pub number: u32,
    /// When the host's Start was taken, server clock microseconds.
    pub from_us: u64,
    /// Its length in 1/60 s ticks, 1 to [`limits::MAX_COUNTDOWN_TICKS`].
    pub ticks: u16,
}

impl Countdown {
    /// When the countdown ends, server clock microseconds (tick `ticks` of the 1/60 s step after `from_us`).
    pub fn release_us(&self) -> u64 {
        self.from_us.saturating_add(ticks_us(self.ticks))
    }
}

/// The length of `ticks` 1/60 s ticks in whole microseconds (rounded down; 60 ticks are exactly 1 s).
pub fn ticks_us(ticks: u16) -> u64 {
    u64::from(ticks) * 1_000_000 / 60
}

/// A room's lobby (version 4): the setup the host staged and the Start's countdown while it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lobby {
    pub setup: LobbySetup,
    pub countdown: Option<Countdown>,
}

/// The room as everybody in it sees it; sent whenever it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomState {
    pub room: String,
    pub host: u32,
    pub players: Vec<PlayerInfo>,
    pub race: RacePhase,
    /// The room's lobby (version 4); `None` for a room nobody set a game up in (a free-roam room).
    pub lobby: Option<Lobby>,
}

/// How a racer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinishStatus {
    Finished,
    /// Did not finish in time.
    TimedOut,
    /// Left or dropped during the race.
    Left,
    /// Reported, by the racer's own game, that its race ended without a finish ([`ClientMsg::DidNotFinish`]).
    DidNotFinish,
}

/// One line of the results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultEntry {
    pub player: u32,
    /// 1-based; the ones who did not finish follow the finishers, in the order they dropped out.
    pub place: u8,
    pub status: FinishStatus,
    /// The reported time or score (`Finished` only).
    pub value: Option<RaceValue>,
    /// The server doubts this result (#724 sets it); the entry stays in the list.
    pub flagged: bool,
}

/// What happens in a room's race.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RaceEvent {
    /// Load this race; answer with [`ClientMsg::RaceReady`].
    Load {
        setup: RaceSetup,
        racers: Vec<u32>,
    },
    /// Everyone is ready (or the load timed out): go at this server time.
    Countdown {
        go_at_us: u64,
    },
    /// The final order.
    Results {
        setup: RaceSetup,
        entries: Vec<ResultEntry>,
    },
    Aborted,
    /// A player of the room sits the picked race out because it is busy (version 4, #767): sent to the whole room
    /// right after the [`Load`](RaceEvent::Load), once for each player that is not in free roam or its pause. It is not
    /// in the load's racers, so the race does not wait for it and the results do not list it.
    SatOut {
        player: u32,
        activity: Activity,
    },
    /// The race just loaded is a career event of the host's (version 6, #787): its hash, sent to the whole room right
    /// after the [`Load`](RaceEvent::Load) of a [`ClientMsg::PickCareerRace`] and before any [`SatOut`](RaceEvent::SatOut).
    /// A race picked with [`ClientMsg::PickRace`] or from the lobby has none.
    CareerEvent {
        event: u32,
    },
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
        /// The [`features`](crate::features) this server offers (version 4). Unknown bits are ignored.
        features: u32,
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
    /// The server took this player out of its room (the connection stays). Only the host can let it join again.
    Removed(RemovedReason),
    /// To the host: the names of the players the server removed from this room and that cannot join until the host
    /// lets them ([`ClientMsg::LetRejoin`]). Sent whenever the list changes.
    Barred { names: Vec<String> },
    /// To the player the server picked as successor (#718): make a server key now and answer with
    /// [`ClientMsg::SuccessorKey`].
    BeSuccessor,
    /// To everybody in the room: the successor and its key's fingerprint (`None`: there is none now). Answer with
    /// [`ClientMsg::SuccessorAck`].
    Successor(Option<SuccessorInfo>),
    /// To the successor only, over its own authenticated connection: the handover token of the host's meeting-server
    /// registration (the room part and the token), so only it can take the room part over.
    HandoverToken { room: u32, token: [u8; 16] },
    /// Every player in the room holds the successor's fingerprint: the host may leave.
    HandoverReady { successor: u32 },
    /// To the successor only, over its own authenticated connection (#719): what it needs to run this room when the
    /// host is gone. Sent whenever the room changes.
    Roster(HandoverRoster),
    /// To the successor only, over its own authenticated connection (#720): the race the room is running, so that it
    /// can go on when the host is gone (`None`: no race). Sent when the race changes and, while it runs, about once a
    /// second (the racers' checked progress). Every time in it is on the sending server's clock; the successor moves
    /// them onto its own.
    RaceCarry(Option<RaceCarry>),
    /// A chat line the server accepted (version 4, chat), to every player of the room that takes chat, the sender
    /// too (its own line comes back as the proof it went out). `player` is the sender's number; no key is shown.
    Chat { player: u32, text: String },
    /// The server did not relay this player's chat line, and why (version 4, chat).
    ChatRefused(ChatRefusal),
    /// The players of the room the host muted (version 4, chat), at most [`limits::MAX_MUTED`]; sent to the room's
    /// chat players when it changes and to a joiner when it is not empty.
    ChatMuted { players: Vec<u32> },
    /// Game rooms (version 5): the server's lobby games from the asked number on, by number, at most
    /// [`limits::MAX_LISTED_GAMES`]; `more` when there are games past the last one (ask again from its number + 1).
    GameList { games: Vec<GameEntry>, more: bool },
    /// Game rooms (version 5), to the host of a game it just made: the game's number and its join code (the server
    /// makes it; it ends when the game's room closes). Only the host gets it.
    GameCreated { game: u32, code: u64 },
    /// Game rooms (version 5): the list, the new game or the join was refused, and why.
    GameRefused(GameRefusal),
    /// The players of this player's world instance (version 5, world): who is new or changed (name, car, colour,
    /// activity) and who left, with the instance's number and how full it is. A joiner gets the whole instance in
    /// updates of at most [`limits::WORLD_BATCH`] players (itself in the first); then every member gets one update
    /// per change. A world has no room state ([`ServerMsg::Room`] is never sent in one).
    World(WorldUpdate),
    /// The server's world instances (version 5, world), the answer to [`ClientMsg::WorldList`]: each one that has
    /// players, by number, at most [`limits::MAX_WORLD_LIST`], and the capacity every instance has.
    Worlds { capacity: u16, instances: Vec<WorldInstance> },
    /// Shared traffic (version 5, [`features::TRAFFIC`](crate::features::TRAFFIC), #864): this player's part in the
    /// shared traffic now. Sent when it changes (joining, a group forming, merging or splitting, a new owner, a car
    /// taken or given back) and to a joiner in free roam.
    Traffic(TrafficRole),
    /// Shared traffic (version 5), to a group's owner: cars it runs from now on, with their last states (the previous
    /// owner's cars when it left or its group merged into this one, cars a player gave back), at most
    /// [`limits::MAX_TRAFFIC_CARS`]. `epoch` is the group's.
    TrafficCars { epoch: u16, cars: Vec<SharedCar> },
    /// The answer to a good [`ClientMsg::EnterHub`] (version 5, hub): this player's number in the presence list (the
    /// number it plays under in the games and the world it enters from the lobby).
    HubEntered { player: u32 },
    /// The Server Lobby's players and what each is doing (version 5, hub): to a player in the lobby, the whole list
    /// when it enters (in updates of at most [`limits::HUB_BATCH`]), then the changes, at most one round a second.
    Presence(PresenceUpdate),
    /// The server's lobby games (version 5, hub): to a player in the lobby, every game when it enters (in updates of at
    /// most [`limits::MAX_LISTED_GAMES`]), then the changes, at most one round a second.
    Lobbies(LobbyUpdate),
    /// An invite into a lobby game for this player (version 5, hub). Answer with [`ClientMsg::AnswerInvite`].
    Invited(InviteInfo),
    /// To the inviter: the invite went out under this number (version 5, hub).
    InviteSent { invite: u32, to: u32 },
    /// An invite ended (version 5, hub): an answer goes to the inviter; an expiry, a side leaving or the game closing to
    /// both sides still there.
    InviteEnded { invite: u32, why: InviteEnd },
    /// An invite or an answer the server did not act on, and why (version 5, hub). The connection stays.
    InviteRefused(InviteRefusal),
    /// A join from the Server Lobby (a game, the world, an invite's) or the lobby's own entry was refused (version 5,
    /// hub): unlike [`ServerMsg::Refused`] the connection stays, in the lobby where it was.
    HubRefused(RefuseReason),
    /// The tuned car another player of the room drives (version 6, [`features::CAR_LOOK`](crate::features::CAR_LOOK),
    /// #791), to the room's players that take the feature, not to its sender: when it changes and to a joiner for each
    /// player that has said one. `player` is the sender's number. A player without a look is drawn as the stock car.
    Look { player: u32, look: CarLook },
    // Version 6 (0.15), player challenges (#778): a block of its own, after the tuned cars'.
    /// A player challenge's step (version 6, [`features::CHALLENGES`](crate::features::CHALLENGES), #778).
    Challenge(ChallengeEvent),
}

/// Which way a challenge race runs (version 6, #778).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    #[default]
    Forward,
    /// The track the other way (tracks that run both ways).
    Reverse,
}

/// The race a player challenge offers (version 6, #778): the rows of the original's challenge popup, each one
/// enumerated (race mode, track number, laps, direction) and nothing the other side could fill with text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeRace {
    pub mode: RaceMode,
    /// The game's own track id; a receiver refuses one its data does not have.
    pub track: u32,
    /// 1 to [`limits::LOBBY_MAX_LAPS`](crate::limits::LOBBY_MAX_LAPS) for the lapped modes, 1 for the others.
    pub laps: u8,
    pub direction: Direction,
}

impl ChallengeRace {
    /// The race the two players load.
    pub fn setup(&self) -> RaceSetup {
        let options = match self.direction {
            Direction::Forward => 0,
            Direction::Reverse => race_options::REVERSE,
        };
        RaceSetup { mode: self.mode, track: self.track, laps: self.laps, options }
    }
}

/// What happens to a player challenge (version 6, #778). Players are named by their numbers in the room state or
/// the world updates; a challenge by the number the server gave it (from 1, never 0, not reused while the server
/// runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeEvent {
    /// To the challenger: its challenge went out, under this number.
    Sent { challenge: u32, to: u32, race: ChallengeRace },
    /// To the challenged player: a challenge to answer ([`ClientMsg::ChallengeAnswer`]) before it expires.
    Offered { challenge: u32, from: u32, race: ChallengeRace },
    /// To the challenger: its challenge was not passed on, and why.
    Refused(ChallengeRefusal),
    /// To both: the challenged player accepted; the race's load ([`RaceEvent::Load`]) follows, to the two of them only.
    Accepted { challenge: u32 },
    /// To both (or the one still here): the challenge is over without a race, or its race ended before a result.
    Ended { challenge: u32, why: ChallengeEnd },
    /// To both, after the race's results ([`RaceEvent::Results`]): whether the result counts, and who won.
    Result { challenge: u32, verdict: ChallengeVerdict },
}

/// Why the server did not pass a challenge on (version 6, #778). Nothing changes for anybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeRefusal {
    /// Challenges are not on: the server does not offer them, or this player's or the other one's join did not take
    /// them.
    Off,
    /// No player of this number in the sender's room or world instance.
    NoSuchPlayer,
    /// A player cannot challenge itself.
    Yourself,
    /// The other player is busy: not in free roam or its pause, in a race, or in another challenge.
    Busy,
    /// The sender is in a race or already has an open challenge (sent or offered).
    Pending,
    /// Challenges faster than the server takes them.
    TooFast,
    /// The race is not one this server can run (the track, the mode, the laps, the direction).
    Race(ErrorCode),
}

/// How a challenge ended without a result (version 6, #778).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeEnd {
    /// The challenged player declined.
    Declined,
    /// The challenger took it back.
    Withdrawn,
    /// Nobody answered in time.
    Expired,
    /// The other player left the room or the world.
    Left,
    /// The race could not start (a player was busy when it was accepted, or nobody loaded it).
    NoRace,
}

/// Whether a challenge race's result counts (version 6, #778). It counts only when the server saw both cars race:
/// poses from each racer while the race ran, enough of them over long enough and far enough (the server's
/// `challenge_seen_*` settings), checked by its plausibility watch, and no flagged result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChallengeVerdict {
    /// The result counts: this player won.
    Won { winner: u32 },
    /// The result does not count.
    NotCounted(NotCounted),
}

/// Why a challenge race's result does not count (version 6, #778).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotCounted {
    /// The server did not see both cars race.
    NotSeen,
    /// Neither racer finished.
    NoFinish,
    /// The server doubted a racer's positions or finish.
    Flagged,
}

/// How a room or world shares its traffic (version 5, #864), the operator's or host's setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrafficMode {
    /// Players whose traffic areas touch share one traffic: one game runs it, the others draw it, and a car hit by one
    /// player moves for all.
    #[default]
    Shared,
    /// As [`Shared`](TrafficMode::Shared), but shared cars pass through the players that do not run them.
    Ghost,
    /// Every game runs its own traffic, as offline.
    Local,
}

/// A player's part in the shared traffic (version 5, [`ServerMsg::Traffic`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficRole {
    pub mode: TrafficMode,
    /// The player's traffic group: 0 when it is alone (or the mode is `Local`), and then it runs its own traffic as
    /// offline; else a number the server does not reuse while it runs.
    pub group: u32,
    /// Counts up with every change of the group (members, owner, held cars); traffic messages carry it.
    pub epoch: u16,
    /// The player whose game runs the group's traffic (0 when alone).
    pub owner: u32,
    /// The group's players, ascending, at most [`limits::MAX_TRAFFIC_GROUP`] (none when alone).
    pub members: Vec<u32>,
    /// Shared cars a player other than the owner runs after hitting them, at most [`limits::MAX_TRAFFIC_HELD`].
    pub held: Vec<TrafficHold>,
}

/// A shared car one player runs (version 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrafficHold {
    pub car: u32,
    pub player: u32,
}

/// Bits of [`SharedCar::flags`].
pub mod car_flags {
    /// The car was hit and rolls free (the game's MeloMvr), off its lane.
    pub const HIT: u8 = 1;
    pub const BRAKE: u8 = 2;
    pub const HEADLIGHTS: u8 = 4;
    /// All defined bits; a message with another bit set is malformed.
    pub const ALL: u8 = 7;
}

/// One shared traffic car at one moment (version 5, #864): what another game needs to draw it and to meet it.
/// Units as in [`Pose`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SharedCar {
    /// The car's identity in the server's session: the number of the player whose game placed it times 65536 plus
    /// that game's count of placements (a car placed again is a new car).
    pub id: u32,
    /// The car's model: the game's car type number.
    pub model: u16,
    /// [`car_flags`] bits.
    pub flags: u8,
    pub position: [f32; 3],
    /// Unit quaternion x, y, z, w.
    pub orientation: [f32; 4],
    pub velocity: [f32; 3],
}

/// Shared traffic cars at one moment (version 5, the datagrams [`DatagramUp::Traffic`] and
/// [`DatagramDown::Traffic`]): at most [`limits::TRAFFIC_BATCH`], so a batch fits a datagram.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrafficBatch {
    pub group: u32,
    pub epoch: u16,
    /// When the states were taken: microseconds of the server clock (as the sender estimates it), modulo 2^32.
    pub sent_us: u32,
    pub cars: Vec<SharedCar>,
}

/// What a player of the Server Lobby's presence list is doing (version 5, hub). The server derives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceState {
    /// In the Server Lobby itself.
    InHub,
    /// In a lobby game (its number in the lobby list; `None`: a room that is not a listed game).
    InGame { game: Option<u32> },
    /// Racing in a lobby game's race.
    Racing { game: Option<u32> },
    /// In the shared world, in this instance (from 1).
    FreeRoam { instance: u16 },
}

/// One player of the Server Lobby's presence list (version 5, hub).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceEntry {
    pub id: u32,
    pub profile: Profile,
    pub state: PresenceState,
}

/// A change of the Server Lobby's presence list (version 5, hub): see [`ServerMsg::Presence`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceUpdate {
    /// Players in the presence list now.
    pub count: u16,
    /// New or changed players, at most [`limits::HUB_BATCH`]; a known number replaces what the receiver had.
    pub players: Vec<PresenceEntry>,
    /// Players that left the list, at most [`limits::HUB_BATCH`].
    pub left: Vec<u32>,
}

/// A change of the Server Lobby's list of lobby games (version 5, hub): see [`ServerMsg::Lobbies`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyUpdate {
    /// Games on the server now.
    pub count: u16,
    /// New or changed games, at most [`limits::MAX_LISTED_GAMES`]; a known number replaces what the receiver had.
    pub games: Vec<GameEntry>,
    /// Games that closed, at most [`limits::MAX_LISTED_GAMES`].
    pub closed: Vec<u32>,
}

/// An invite for this player (version 5, hub): see [`ServerMsg::Invited`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteInfo {
    pub invite: u32,
    /// The inviter's number in the presence list.
    pub from: u32,
    /// The game, as the lobby list shows it.
    pub game: GameEntry,
}

/// How an invite ended (version 5, hub).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InviteEnd {
    /// The invited player accepted and is in the game.
    Accepted,
    Declined,
    /// Nobody answered in time.
    Expired,
    /// The other side left (the server, the Server Lobby, or the inviter its game).
    Left,
    /// The game closed.
    GameClosed,
    /// The invited player accepted but the join was refused (the game full, its name taken there, removed).
    NotJoined,
}

/// Why the server did not act on an invite or an answer (version 5, hub).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InviteRefusal {
    /// The server has no Server Lobby, or this player did not enter it.
    Off,
    /// Accepting is taken from the Server Lobby only (leave the game or the world first).
    NotInHub,
    /// No player of the presence list has this number.
    NoSuchPlayer,
    /// An invite for oneself.
    Yourself,
    /// The inviter is in no lobby game.
    NotInGame,
    /// The invited player is in the game already.
    AlreadyThere,
    /// An invite from this player to that one is open already.
    AlreadyInvited,
    /// Invites sent faster than the server's allowance.
    TooFast,
    /// The inviter has as many open invites as it may, or the invited player as many as it may get.
    TooMany,
    /// That player declined this inviter's invite a short while ago.
    Cooldown,
    /// No open invite for this player has this number.
    NoSuchInvite,
}

/// One player of a shared world instance (version 5, world): what the others draw and list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldPlayer {
    pub id: u32,
    pub profile: Profile,
    pub activity: Activity,
}

/// A change of a world instance's players (version 5, world): see [`ServerMsg::World`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldUpdate {
    /// The instance's number, from 1.
    pub instance: u16,
    /// The players in the instance now (never above `capacity`).
    pub count: u16,
    /// The most players the instance takes (the operator's setting).
    pub capacity: u16,
    /// Players that are new or changed, at most [`limits::WORLD_BATCH`]; a known number replaces what the receiver had.
    pub players: Vec<WorldPlayer>,
    /// Players that left, at most [`limits::WORLD_BATCH`].
    pub left: Vec<u32>,
}

/// One world instance in [`ServerMsg::Worlds`] (version 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldInstance {
    /// From 1.
    pub instance: u16,
    pub players: u16,
}

/// How far the carried race was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryStage {
    /// Loading; at `deadline_us` whoever has not loaded is out.
    Loading { deadline_us: u64 },
    Countdown { go_at_us: u64 },
    /// `first_finish_us`: when the first finish was accepted (the stragglers' time-out runs from it).
    Running { go_at_us: u64, first_finish_us: Option<u64> },
}

/// How a carried racer's race ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryOutcome {
    Finished { value: RaceValue, at_us: u64 },
    TimedOut { at_us: u64 },
    Left { at_us: u64 },
    /// The racer reported "did not finish" itself (#725); appended after the handover variants.
    DidNotFinish { at_us: u64 },
}

/// What the server has checked of a racer's positions so far (the plausibility watch of #724).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CarryWatch {
    /// The last position the checks hold the next pose against, and when it was taken.
    pub anchor: [f32; 3],
    pub anchor_us: u64,
    /// Metres driven so far, as checked.
    pub path_m: f32,
    /// Resets the racer announced in this race.
    pub resets: u32,
    pub epoch: u8,
}

/// One racer of a [`RaceCarry`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CarryRacer {
    pub player: u32,
    pub ready: bool,
    pub outcome: Option<CarryOutcome>,
    /// The server doubted this racer's positions or finish.
    pub flagged: bool,
    /// Flags this player has collected in the session (repeated ones take it out of the room).
    pub flags: u32,
    /// `None` until a pose was checked.
    pub watch: Option<CarryWatch>,
}

/// The race a room runs, as its successor needs it to go on with it (#720).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RaceCarry {
    pub setup: RaceSetup,
    pub stage: CarryStage,
    /// The host's own player number: its car is not driven any more.
    pub host: u32,
    /// The sender's clock when this was made.
    pub server_us: u64,
    pub racers: Vec<CarryRacer>,
}

/// What the successor needs to carry the room on (#719): the room's code, and who is in it. Resume tokens are not in
/// it: each entry holds the token's digest (see `ob_net::resume_digest`), which cannot be used to take a slot back at
/// the host that is leaving.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoverRoster {
    /// The room's name.
    pub room: String,
    /// The room part and the secret of the room code (`None`: this host cannot say; short-code joiners then cannot
    /// come back).
    pub code: Option<(u32, u32)>,
    /// The next player number the new server hands out.
    pub next_player: u32,
    /// The players, in join order.
    pub players: Vec<RosterEntry>,
    /// Names (lower case) of the players the host removed for flagged results: they stay out at the new host (#720).
    pub barred: Vec<String>,
}

/// One player of a [`HandoverRoster`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntry {
    pub player: u32,
    pub profile: Profile,
    /// The digest of the player's resume token.
    pub digest: [u8; 16],
}

/// Why the server took a player out of its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemovedReason {
    /// Too many flagged results (impossible speed, jumps, finish times) in this session.
    Flagged,
    /// The host took this player out of the room ([`ClientMsg::Kick`], version 4).
    Kicked,
}

/// Client to server, as datagrams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DatagramUp {
    Pose(Pose),
    /// Clock sync: `client_us` is the client's own clock, echoed back.
    ClockPing {
        id: u16,
        client_us: u64,
    },
    /// Shared traffic (version 5, #864): the cars this player's game runs for its group (the owner's, or the ones
    /// it holds), at most [`limits::TRAFFIC_BATCH`] a datagram; the server passes each car on to the members that are
    /// near it.
    Traffic(TrafficBatch),
    /// The compact pose (behind [`crate::features::COMPACT_POSE`], #795): the same state as [`DatagramUp::Pose`] in [`PACKED_LEN`] bytes, at the
    /// precision of [`crate::packed`].
    PoseQ(PackedPose),
}

/// Server to client, as datagrams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// Shared traffic (version 5, #864): the group's cars near this player, from the game that runs them, as the
    /// server picked them for this player (nearer cars more often, within the player's allowance).
    Traffic(TrafficBatch),
    /// Compact poses (behind [`crate::features::COMPACT_POSE`], #795): several cars in one datagram, each as [`DatagramUp::PoseQ`] has it.
    PoseBatch(PoseBatch),
}
