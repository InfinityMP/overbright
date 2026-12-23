//! Online play's transport adapter (experimental; off unless the launcher or the environment asks for it).
//!
//! [`Net`] holds the connection to a server (`ob_net::Client`), the in-process server when this player hosts
//! (`ob_server`), and translates between them and the game's own pieces: the server's join / car / pose / gone
//! messages become [`ob_presence::Feed`] values (the remote cars of `online_presence`), the local car becomes
//! [`ob_net_proto::Pose`]s sent at the server's rate, and the room's race messages become [`NetEvent`]s for the
//! sprint flow (`online_race`). It has no game state in it, so the end-to-end test drives it on its own.
//!
//! Nothing here runs unless a [`Net`] was made: the game holds `None` by default and `Game::online_net_tick` returns
//! at once. A `Net` is made only from [`OnlineConfig::from_env`], which reads variables the launcher sets with its
//! Online page switched on.
//!
//! Timing: [`Net::tick`] is called once per simulation tick (the fixed 1/60 s cadence), not per drawn frame; poses
//! go out every second tick (30 Hz, the server's cap) and arrive stamped with the server clock, so the interpolators
//! show every remote car smoothly at any frame rate.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, JoinTarget, ServerIdentity};
use ob_net_proto::{
    Activity, CarLook, Reach, ReachKind, ClientMsg, FinishStatus, KickReason, Pose, Profile, RaceEvent, RacePhase, RaceSetup, RaceValue,
    RefuseReason, RoomState, ServerMsg, SharedCar, TrafficBatch, TrafficRole,
};
use ob_presence::{Feed, FeedSender, Lights, PoseSample};
use ob_server::{Server, ServerConfig, ServerHandle, TrackTable};
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// The default UDP port a hosted game listens on.
pub const DEFAULT_PORT: u16 = 27020;
/// The room everybody joins (one room per server for now).
pub(crate) const ROOM: &str = "lobby";

/// The environment variables the launcher sets (and a player may set by hand).
pub mod env {
    use ob_net::session::env as shared;
    /// The player's name in the room.
    pub(crate) const NAME: &str = shared::NAME;
    /// A join code: connect to that server.
    pub(crate) const JOIN: &str = shared::JOIN;
    /// A file holding the server's identity: host a game (the in-process server), keeping that join code.
    pub(crate) const HOST: &str = shared::HOST;
    /// The address the join code names for a hosted game (default: this machine's LAN address).
    pub(crate) const ADVERTISE: &str = shared::ADVERTISE;
    /// The UDP port a hosted game listens on.
    pub const PORT: &str = "OVERBRIGHT_ONLINE_PORT";
    /// A meeting server (`ob-server --rendezvous`, `IP:PORT`): a host registers its room part there, a joiner with a
    /// room code finds the host there (direct, then hole punching, then its relay). Empty: none (the default; the
    /// game holds no server address).
    pub const RENDEZVOUS: &str = shared::RENDEZVOUS;
    /// `off`: never use the meeting server's relay (a host does not offer it, a joiner does not fall back to it).
    /// Unset or `on`: the relay is the last resort after a direct and a punched try. Only read with a meeting server.
    pub const RELAY: &str = shared::RELAY;
    /// A file the game keeps its connection status in (`ob_net::ConnStatus`, the launcher's Online page reads it).
    /// Unset: nothing is written.
    pub(crate) const CONNECTION: &str = shared::CONNECTION;
    /// Ask the home router to forward the hosted port: `on` / `auto` (NAT-PMP, then UPnP), `upnp` or `natpmp`. Unset
    /// or `off`: nothing is asked and no socket is opened for it.
    pub(crate) const PORTMAP: &str = shared::PORTMAP;
    /// A file the game writes the mapping's result to (the launcher's Online page reads it).
    pub(crate) const PORTMAP_PRIVATE_OK: &str = "OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK";
    pub(crate) const STATUS: &str = shared::STATUS;
}

/// What the player asked of the router.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortMapAsk {
    pub(crate) protocol: ob_net::portmap::Protocol,
    /// Test networks only (`OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK`): accept a private address as the router's.
    pub(crate) allow_private: bool,
}

/// How this run takes part.
#[derive(Clone, Debug)]
pub enum Role {
    /// Run the server in this process and play on it.
    Host { identity: PathBuf, advertise: Option<IpAddr>, port: u16, portmap: Option<PortMapAsk>, status_file: Option<PathBuf> },
    /// Join the server a join code names.
    Join(JoinTarget),
    /// Games on a lobby server (#764): create one there or join one, through the one route to the server
    /// (`internet::Route`).
    Server { route: crate::internet::Route, ask: crate::internet::ServerAsk },
    /// The server's shared world (#771): a free roam with no host, entered from the Online Main Menu through the same
    /// route to the server; `instance` a friend's (`None`: the server picks), `key` the player's key for this server
    /// (bans and the world's key check go by it).
    World {
        route: crate::internet::Route,
        instance: Option<u16>,
        key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>>,
    },
}

/// How a connection to a lobby server is used (#764 games, #771 the shared world).
#[derive(Clone, Debug)]
pub(crate) enum ServerJoin {
    Games(ob_net::GameAsk),
    World { instance: Option<u16>, key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>> },
}

/// What this game knows of the shared world instance it is in (#771): the server's last [`ServerMsg::World`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldSeen {
    /// The instance's number, from 1 (0 until the server said).
    pub instance: u16,
    /// The players in the instance, this one included.
    pub(crate) count: u16,
    pub(crate) capacity: u16,
    /// The server answered a question asked after the join: everything the connection sent right after the join (the
    /// player's key proof, which a ban answers with a removal) has been taken, so the entry is settled.
    pub settled: bool,
}

/// Who this player is, for a host that checks (`ob_server::Gate`), and how this game checks the others when it hosts.
/// `None` (the default): names are whatever each player typed.
#[derive(Clone)]
pub struct Pass {
    /// What proves this player's name to the lobby with this room part. Asked once per join; may wait for the network.
    pub token: std::sync::Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
    pub gate: ob_server::Gate,
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pass")
    }
}

impl Pass {
    /// The hello's build string for the lobby with this room part: the version, then the proof.
    fn build(pass: Option<&Pass>, room_part: Option<String>) -> Result<String, String> {
        let version = ob_core::build_info::VERSION;
        match (pass, room_part) {
            (None, _) => Ok(version.to_string()),
            (Some(p), Some(room)) => Ok(format!("{version} {}", (p.token)(&room)?)),
            (Some(_), None) => Err("online: this needs a room code".to_string()),
        }
    }
}

/// What an online run needs.
#[derive(Clone, Debug)]
pub struct OnlineConfig {
    pub name: String,
    pub role: Role,
    /// The meeting server ([`env::RENDEZVOUS`]); `None` by default.
    pub rendezvous: Option<SocketAddr>,
    /// The relay may be used ([`env::RELAY`]); default yes.
    pub relay: bool,
    /// Where the connection status is kept ([`env::CONNECTION`]).
    pub connection_file: Option<PathBuf>,
    /// Set when the players are checked; never from the environment.
    pub pass: Option<Pass>,
}

impl OnlineConfig {
    /// The run's online request from the environment: `None` when none was made (the default: no network code
    /// runs), `Some(Err)` for a request that cannot be followed.
    pub fn from_env() -> Option<Result<OnlineConfig, String>> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Result<OnlineConfig, String>> {
        let join = get(env::JOIN).filter(|s| !s.trim().is_empty());
        let host = get(env::HOST).filter(|s| !s.trim().is_empty());
        if join.is_none() && host.is_none() {
            return None;
        }
        Some((|| {
            let name = get(env::NAME).unwrap_or_default().trim().to_string();
            if name.is_empty() || name.chars().count() > 24 {
                return Err("online: the player name is empty or longer than 24 characters".to_string());
            }
            if !name.chars().all(ob_net_proto::remote_glyph) {
                return Err("online: the player name holds ^ or a character the game's font does not draw".to_string());
            }
            let role = match (join, host) {
                (Some(_), Some(_)) => return Err("online: host and join together".to_string()),
                (Some(code), None) => Role::Join(JoinTarget::parse(&code).map_err(|e| format!("online: {e}"))?),
                (None, Some(identity)) => {
                    let advertise = match get(env::ADVERTISE).filter(|s| !s.trim().is_empty()) {
                        Some(a) => {
                            Some(a.trim().parse::<IpAddr>().map_err(|_| format!("online: `{a}` is not an address"))?)
                        }
                        None => None,
                    };
                    let port = match get(env::PORT).filter(|s| !s.trim().is_empty()) {
                        Some(p) => p.trim().parse::<u16>().map_err(|_| format!("online: `{p}` is not a port"))?,
                        None => DEFAULT_PORT,
                    };
                    let portmap = match get(env::PORTMAP).map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
                        None => None,
                        Some(v) if v.eq_ignore_ascii_case("off") || v == "0" => None,
                        Some(v) => Some(PortMapAsk {
                            protocol: ob_net::portmap::Protocol::parse(&v)
                                .ok_or_else(|| format!("online: `{v}` is not a port mapping mode (on, upnp, natpmp, off)"))?,
                            allow_private: get(env::PORTMAP_PRIVATE_OK).is_some_and(|v| v.trim() == "1"),
                        }),
                    };
                    let status_file = get(env::STATUS).filter(|s| !s.trim().is_empty()).map(PathBuf::from);
                    Role::Host { identity: PathBuf::from(identity), advertise, port, portmap, status_file }
                }
                (None, None) => unreachable!(),
            };
            let rendezvous = match get(env::RENDEZVOUS).filter(|s| !s.trim().is_empty()) {
                Some(a) => Some(
                    ob_net::parse_server_addr(&a)
                        .map_err(|_| format!("online: the meeting server `{a}` is not an IP address (with an optional port)"))?,
                ),
                None => None,
            };
            let relay = !get(env::RELAY).is_some_and(|v| matches!(v.trim(), "off" | "0"));
            let connection_file = connection_file(&get);
            Ok(OnlineConfig { name, role, rendezvous, relay, connection_file, pass: None })
        })())
    }
}

/// The connection status file the environment names.
fn connection_file(get: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    get(env::CONNECTION).filter(|s| !s.trim().is_empty()).map(PathBuf::from)
}

/// Writes a status for the launcher to read (best effort: a failure to write changes nothing in the game).
pub(crate) fn write_status(file: &std::path::Path, s: &ob_net::ConnStatus) {
    let tmp = file.with_extension("tmp");
    if std::fs::write(&tmp, s.to_text()).is_ok() {
        let _ = std::fs::rename(&tmp, file);
    }
}

/// An online start that failed before a [`Net`] existed: the status file says why.
pub fn write_start_failure(file: Option<&std::path::Path>, host: bool, why: &str) {
    if let Some(f) = file {
        let mut s = ob_net::ConnStatus::new(host);
        s.phase = ob_net::Phase::Failed;
        s.reason = ob_net::status::plain_reason(why);
        write_status(f, &s);
    }
}

/// The status file named by the process environment (for a start that failed before its configuration was read).
pub fn connection_file_from_env() -> Option<PathBuf> {
    connection_file(&|k| std::env::var(k).ok())
}

/// Waits for the hosted server's registration with the meeting server `rv` and returns the room code players join
/// with (the room part the meeting server granted).
fn wait_registered(h: &ServerHandle, rv: SocketAddr) -> Result<String, String> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        match h.rendezvous_status() {
            ob_server::RvStatus::Registered { seen_as, .. } => {
                log::info!("online: registered with the meeting server {rv}, seen as {seen_as:?}");
                return Ok(h.room_code().to_text());
            }
            ob_server::RvStatus::Failed(why) if std::time::Instant::now() > end => {
                return Err(format!("online: the meeting server {rv} did not take the room: {why}"));
            }
            _ if std::time::Instant::now() > end => {
                return Err(format!("online: the meeting server {rv} did not answer"));
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

thread_local! {
    /// The Server Lobby's connection, handed to the next game made or joined on the lobby server (#773).
    static HUB_CLIENT: std::cell::RefCell<Option<Client>> = const { std::cell::RefCell::new(None) };
    /// The players the Server Lobby's Invite asked for, invited once the game made on that connection is joined (#774).
    static HUB_INVITES: std::cell::RefCell<Vec<(u32, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The players (number, name) to invite into the game the next start makes on the Server Lobby's connection.
pub fn offer_hub_invites(players: Vec<(u32, String)>) {
    HUB_INVITES.with(|s| *s.borrow_mut() = players);
}

fn take_hub_invites() -> Vec<(u32, String)> {
    HUB_INVITES.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

/// Why a join from the Server Lobby was turned down, for the words of its failure dialog (#774).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefuseKind {
    /// The game is gone, or its host left it, or the invite ended.
    Gone,
    Full,
    /// A game with a join code: only the host's invite or the code lets a player in.
    Locked,
}

/// Hands `c` (the Server Lobby's connection) to the next server game this thread starts.
pub fn offer_hub_client(c: Client) {
    HUB_CLIENT.with(|s| *s.borrow_mut() = Some(c));
}

/// Forgets an offer no start took.
pub fn drop_hub_offer() {
    let _ = take_hub_client();
}

/// Takes what [`offer_hub_client`] left: one start uses it, a start without one connects as before.
fn take_hub_client() -> Option<Client> {
    HUB_CLIENT.with(|s| s.borrow_mut().take())
}

/// Where the connection is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    /// Joined the room.
    Online,
    /// Over; the text says why.
    Closed(String),
}

/// One line of a finished race's results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultLine {
    /// The racer's player id in the room.
    pub player: u32,
    pub name: String,
    /// The racer's car (the game's car type number), as the room last listed it.
    pub car: Option<u16>,
    pub place: u8,
    pub status: FinishStatus,
    /// The time or score (`Finished` only).
    pub value: Option<RaceValue>,
    /// The time, for the lines that carry one.
    pub time_ms: Option<u32>,
    /// The server doubts this result (impossible speed, a jump, a finish that does not fit).
    pub flagged: bool,
}

impl ResultLine {
    /// The score, for the lines of a score race.
    pub fn score(&self) -> Option<u32> {
        match self.value {
            Some(RaceValue::Score(s)) => Some(s),
            _ => None,
        }
    }
}

/// What the game must act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetEvent {
    /// Load this race (the host's pick), then answer [`Net::race_ready`].
    Load {
        setup: RaceSetup,
        /// The racers' player ids in the order the server lists them (the same for every game): a racer's place in
        /// this list is its grid slot.
        racers: Vec<u32>,
    },
    /// The green light is at this server time.
    Go {
        go_at_us: u64,
    },
    Results {
        setup: RaceSetup,
        lines: Vec<ResultLine>,
    },
    Aborted,
    /// The race just loaded is a career event of the host's (#787): its hash.
    CareerEvent {
        event: u32,
    },
    /// Another player of the room sits the picked race out because it is busy (#767): its name and what it is doing.
    SatOut {
        name: String,
        /// Its car (the game's car type number), as the room lists it.
        car: Option<u16>,
        activity: Activity,
    },
    /// The server turned a request down (words for the player).
    Notice(String),
    /// The host is gone and the room is being carried on without it (#719, #720). `goodbye`: the host's own server said
    /// it was stopping; otherwise it only went quiet or the link closed, which this game's own link failing looks like too.
    HostLeft {
        goodbye: bool,
    },
    /// The takeover worked (#719): this game is back in the room, as its new host (`hosting`) or at the successor's.
    CarriedOn {
        hosting: bool,
    },
    Closed(String),
    /// The host took this player out of the room (#750): the connection is over, as for [`NetEvent::Closed`], and the
    /// game says so with the original's own words ("The host has removed you from the game.").
    Kicked,
    /// A player challenge's step (#778, #779): checked here (a player named is one of the room, or this game).
    Challenge(ob_net_proto::ChallengeEvent),
}

/// A chat line from the connection, cleaned again here whatever the server checked (#757): only characters the native font
/// draws, never `^` or a control character, at most 120 characters.
pub fn clean_remote_chat(text: &str) -> String {
    text.chars().filter(|&c| ob_net_proto::remote_glyph(c)).take(ob_net_proto::limits::CHAT_CHARS).collect()
}

/// What the room's chat box takes from the connection (#757).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatIn {
    /// A line a player said (clean: native-font characters only).
    Line { player: u32, name: String, text: String },
    Join(String),
    Leave(String),
    /// The server did not relay this game's line.
    Refused(ob_net_proto::ChatRefusal),
    /// The players the host muted, as the server lists them.
    Muted(Vec<u32>),
    /// The game's own note in the box (an invitation sent, answered or refused, #774).
    Note(String),
}

/// The local car as the game hands it over: plain numbers in the game's world axes.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalCar {
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub velocity: [f32; 3],
    pub spin: [f32; 3],
    /// The game's steering sign (positive left) over its lock: -1..1.
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    pub rpm: f32,
    pub speed: f32,
    pub gear: i8,
    pub lights: u8,
    pub activity: Activity,
}

/// A sender's 32-bit microsecond clock made into a steady one (it wraps every 71 minutes).
#[derive(Default)]
struct ClockUnwrap {
    last: Option<u32>,
    wraps: u64,
}

impl ClockUnwrap {
    fn seconds(&mut self, raw: u32) -> f64 {
        const HALF: u32 = 1 << 31;
        if let Some(l) = self.last {
            let back = l.wrapping_sub(raw);
            if raw < l && back > HALF {
                // Forward over the wrap.
                self.wraps += 1;
            } else if raw > l && raw.wrapping_sub(l) > HALF {
                // An old pose from before a wrap that has already been passed.
                let w = self.wraps.saturating_sub(1);
                return (w * (1u64 << 32) + u64::from(raw)) as f64 / 1e6;
            }
        }
        self.last = Some(raw);
        (self.wraps * (1u64 << 32) + u64::from(raw)) as f64 / 1e6
    }
}

/// The public port the router mapped, when it did (it may differ from the local one if that was taken).
/// Whether the server's room code is a room code kept at a meeting server (the server is registered with one).
fn client_meet_registered(h: &ServerHandle, meet: Option<ob_net::Meet>) -> bool {
    meet.is_some() && !matches!(h.rendezvous_status(), ob_server::RvStatus::Off)
}

fn mapping_port(m: &Option<ob_net::portmap::PortMapping>) -> Option<u16> {
    match m.as_ref()?.status() {
        ob_net::portmap::PortMapStatus::Mapped { external, .. } => Some(external.port()),
        _ => None,
    }
}

/// The short code a host gives out: the address, the router's public port when one was mapped (else the local
/// one) and the room's current secret. Used for the first code and for every renewed one.
pub(crate) fn host_code_text(h: &ServerHandle, ip: IpAddr, public_port: Option<u16>) -> String {
    let port = public_port.unwrap_or_else(|| h.local_addr().port());
    JoinCode::with_secret(SocketAddr::new(ip, port), h.room_code().secret).to_text()
}

/// The status file's text: `portmap ok|shared|private|failed`, then the public address and the sentence.
pub(crate) fn portmap_status_text(st: &ob_net::portmap::PortMapStatus) -> String {
    use ob_net::portmap::PortMapStatus as S;
    let (kind, addr) = match st {
        S::Mapped { external, .. } => ("ok", external.ip().to_string()),
        S::NotPublic { shared_provider: true, address, .. } => ("shared", address.to_string()),
        S::NotPublic { address, .. } => ("private", address.to_string()),
        S::Failed(_) => ("failed", String::new()),
    };
    format!("portmap {kind}\naddress {addr}\nmessage {}\n", st.message())
}

/// What of a status makes it worth writing at once (all but the ping).
#[derive(PartialEq)]
struct ConnStatusKey(ob_net::Phase, Option<ob_net::Route>, bool, bool, String, u32, String);

impl ConnStatusKey {
    fn of(s: &ob_net::ConnStatus) -> ConnStatusKey {
        ConnStatusKey(s.phase, s.route, s.port_mapped, s.registered, s.reason.clone(), s.players, s.room_code.clone())
    }
}

/// The connection and what hangs off it.
pub struct Net {
    client: Client,
    /// The hosted server and the address its join code names.
    server: Option<(ServerHandle, IpAddr)>,
    /// Code renewals already told to the host.
    renewals_told: u32,
    /// Hosting with a meeting server: the code players get is the room code.
    rendezvous: bool,
    /// The host was found by the local "who hosts here" question.
    found_local: bool,
    /// The join code of a hosted game, as text.
    pub code: Option<String>,
    /// This game's room is a lobby game on a server (#764): the server keeps the room, its host hand-over and its
    /// code; no server of this game's and no failover.
    pub on_server: bool,
    /// The number the server gave the game this one created (shown with its code).
    pub game_number: Option<u32>,
    /// The connection ended because the server turned the request down (not because it could not be reached).
    pub refused: bool,
    /// The connection ended on the server's own word (a refusal or a removal, with its reason), not the transport's.
    pub server_said: bool,
    /// What the refusal was, when it is one of those a friend's lobby or an invite has its own words for (#774).
    pub refuse_kind: Option<RefuseKind>,
    /// Players to invite once this game is joined, and the players invited (their names, for the notes) (#774).
    invite_after_join: Vec<(u32, String)>,
    invited: HashMap<u32, String>,
    /// The invites sent, by their number: whom each is for.
    invite_names: HashMap<u32, String>,
    /// Where the connection status is kept, what was written last and when.
    status_file: Option<PathBuf>,
    last_status: Option<(ob_net::ConnStatus, std::time::Instant)>,
    /// The router's forwarded port while this game hosts (removed when the game drops it).
    pub(crate) portmap: Option<ob_net::portmap::PortMapping>,
    feed: FeedSender,
    car_names: Vec<String>,
    profile: Profile,
    pub link: Link,
    pub me: Option<u32>,
    pub room: Option<RoomState>,
    /// The players the feed was told about, with the car it was told.
    told: HashMap<u32, (String, u16)>,
    /// The name of every player seen in the room, kept when one leaves: a race's results list them too.
    names: HashMap<u32, String>,
    clocks: HashMap<u32, ClockUnwrap>,
    epoch: u8,
    /// The last pose sent: its place, velocity, activity and the tick it went out on (the jump rule of [`Net::tick`]).
    last_sent: Option<([f32; 3], [f32; 3], Activity, u32)>,
    ticks: u32,
    /// What this game last told the room it is doing ([`ClientMsg::SetActivity`], #767), and the tick it did; `None`
    /// until it says it on this connection (a join or a new host forgets it).
    activity_told: Option<(Activity, u32)>,
    /// The look this game last told the room ([`ClientMsg::SetLook`], #791) and the tick it did; `None` until it says
    /// it on this connection (a join or a new host forgets it).
    look_told: Option<(CarLook, u32)>,
    /// The tick the game last looked at its own car's look.
    look_checked: Option<u32>,
    /// The look every other player last said, by player, and the look the feed was last given for each.
    looks: HashMap<u32, CarLook>,
    looks_fed: HashMap<u32, Option<ob_presence::Look>>,
    out: Vec<NetEvent>,
    /// What the room's chat box has not taken yet (#757).
    chat_in: Vec<ChatIn>,
    /// The last race phase the room reported (to tell a new one).
    phase: RacePhase,
    /// The poses that came in since the game last took them: who, where (the game's world axes) and when the sender
    /// took it (its clock as the server's, modulo 2^32 microseconds). The live race order follows them.
    seen: Vec<PoseSeen>,
    /// The players the server removed for flagged results, as it last told the host.
    barred: Vec<String>,
    /// The players whose chat this game hides (the Game Room's local Mute, #750).
    /// The port this game would host on if the host left (#719): kept free while it is a joiner, and what it reports as
    /// its address. `None`: this game hosts (its server is the session), or no address on the network is known.
    standby: Option<u16>,
    /// What the successor's server is made from when this game has to start it (#719).
    tracks: Option<TrackTable>,
    meet: Option<ob_net::Meet>,
    /// The host left and this game is carrying on without it (#719).
    failover: Option<Failover>,
    /// This game is leaving on purpose.
    leaving: bool,
    /// What this game told the room about the race it is in (#720), to say it again to a new host: it loaded the picked
    /// race, and it finished with this value. Forgotten when the race is over.
    ready_sent: std::cell::Cell<bool>,
    finish_sent: std::cell::Cell<Option<RaceValue>>,
    /// The go time this game was told of for the race it loaded (the room's phase tells it again to a game that
    /// reconnected to a new host, which may have missed the countdown message).
    go_told: Option<u64>,
    /// Until then a "there is no race" from the server is no news (a game that said its race state again to a new host
    /// whose race had just ended).
    quiet_until: Option<Instant>,
    /// Who may join, when this game hosts or takes the hosting over.
    gate: Option<ob_server::Gate>,
    /// Shared traffic (#864): what came in for the game's traffic since it last looked.
    pub traffic_in: TrafficInbox,
    /// This connection took shared traffic (`ClientOptions::traffic`): a game does, the tests' bots (no world) do not.
    traffic: bool,
    /// The connection is in the server's shared world (#771), not a room: its players come as `ServerMsg::World`.
    pub world: Option<WorldSeen>,
    /// The race loaded or run is this accepted player challenge's (#779), not the room's.
    challenge_race: Option<u32>,
}

/// Shared traffic (#864) as the connection hands it to the game: the group role last told, cars handed to this game
/// (a group it now owns, or a car given back), the other games' cars, and the other players' poses on the server's
/// clock (the traffic's avoidance and placer treat them as human racers).
#[derive(Default)]
pub struct TrafficInbox {
    pub role: Option<TrafficRole>,
    /// The role is new since the game last set it.
    pub role_new: bool,
    pub handed: Vec<SharedCar>,
    /// Each batch with its send time in server seconds.
    pub batches: Vec<(f64, Vec<SharedCar>)>,
    pub poses: Vec<(u32, f64, Pose)>,
}

/// The most traffic batches and poses kept for the game between two ticks (a stalled game drops the oldest).
const TRAFFIC_IN_MAX: usize = 512;

/// The server time a 32-bit microsecond stamp of now or the recent past names (the one nearest `now_us`), seconds.
pub fn stamp_seconds(now_us: u64, stamp: u32) -> f64 {
    let back = (now_us as u32).wrapping_sub(stamp) as i32;
    (now_us as i64 - i64::from(back)) as f64 / 1e6
}

/// The host left (#719): the work of [`ob_server::failover`] runs on a thread of its own.
struct Failover {
    rx: std::sync::mpsc::Receiver<Result<ob_server::failover::Outcome, ob_server::failover::FailoverError>>,
    /// Who the room named to take over, for the words shown.
    successor: String,
    me: u32,
}

/// The shared world's most players (this one included) with which each one's coming and going is said.
const WORLD_MOVES_SAID: u16 = 16;
/// How long the host's server may be silent before the others carry on without it (#719).
const HOST_SILENT: std::time::Duration = std::time::Duration::from_secs(2);

impl Drop for Net {
    /// The run is over: the page says so (a failure keeps its reason).
    fn drop(&mut self) {
        if let Some(f) = &self.status_file {
            write_status(f, &self.conn_status().ended());
        }
    }
}

/// One pose as the race order reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseSeen {
    pub player: u32,
    pub position: [f32; 3],
    /// The server clock when the sender took it, microseconds modulo 2^32.
    pub sent_us: u32,
}

/// The most poses kept for the game to take (about 16 players at 30 Hz for a second).
const SEEN_MAX: usize = 512;

/// The simulation's ticks per second ([`Net::tick`] runs once per tick).
const TICK_HZ: f32 = 60.0;
/// A pose this much farther than its speed could take it since the last one is a jump (metres): a restart on the
/// grid a few metres back snaps too.
const JUMP_SLACK_M: f32 = 2.0;
/// What a kicked game's connection ends with (the original's 0x7D162708; the game shows the player's own language's).
pub const KICKED_WORDS: &str = "The host has removed you from the game.";

/// The fewest simulation ticks between two activity messages (#767): a quarter of a second of the 1/60 s step.
pub(crate) const ACTIVITY_TICKS: u32 = 15;
/// The tuned car's look is looked at this often (ticks, a quarter second) and sent at most this often (a second): a
/// shop that flips parts quickly costs at most one message a second, the newest look (#791).
pub(crate) const LOOK_CHECK_TICKS: u32 = 15;
pub(crate) const LOOK_SEND_TICKS: u32 = 60;

impl Net {
    /// Starts the run's online part: the server first when hosting, then the connection. Returns the feed's
    /// receiving end for `RemotePlayers::attach`. `car` indexes `car_names` (the car the player drives).
    pub fn start(
        cfg: &OnlineConfig,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        tracks: Option<TrackTable>,
    ) -> Result<(Net, Receiver<Feed>), String> {
        let host = matches!(cfg.role, Role::Host { .. });
        if let Some(f) = &cfg.connection_file {
            // The page shows the start while the server comes up and the meeting server is asked (up to 15 s).
            write_status(f, &ob_net::ConnStatus::new(host));
        }
        match Self::start_inner(cfg, car, color, car_names, tracks) {
            Ok((mut net, rx)) => {
                net.status_file = cfg.connection_file.clone();
                net.publish(true);
                Ok((net, rx))
            }
            Err(e) => {
                write_start_failure(cfg.connection_file.as_deref(), host, &e);
                Err(e)
            }
        }
    }

    fn start_inner(
        cfg: &OnlineConfig,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        tracks: Option<TrackTable>,
    ) -> Result<(Net, Receiver<Feed>), String> {
        let mut mapped = None;
        let mut found_local = false;
        let tracks_kept = tracks.clone();
        let (server, code, join) = match &cfg.role {
            Role::Host { identity, advertise, port, portmap, status_file } => {
                let id = ServerIdentity::load_or_create(identity).map_err(|e| format!("online: {e}"))?;
                let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), *port));
                s.identity = Some(id);
                // The room code is kept beside the identity: the launcher showed it, and makes a new one when the hosted
                // session is over.
                s.code = Some(
                    ob_net::RoomCode::load_or_create(&ob_net::RoomCode::file_beside(identity))
                        .map_err(|e| format!("online: {e}"))?,
                );
                // The launcher shows no long code: new players need the secret; a pinned certificate only takes a
                // dropped player's slot back.
                s.accept_long_codes = false;
                // The server's default countdown is long enough for the start scene to play out before the green.
                // This game has its own copy of the game data, so its server also checks finish times against the
                // track's minimum lap time and refuses tracks it does not have.
                // The session must outlive this game (#718): the server prepares its handover while everybody is connected
                // (a reachable successor, its key's fingerprint held by every player, the meeting server's token).
                let gate = cfg.pass.as_ref().map(|p| p.gate.clone());
                s.config = ServerConfig { tracks, prepare_handover: true, gate, ..ServerConfig::default() };
                #[cfg(any(test, feature = "test-hooks"))]
                {
                    s.config = crate::test_net::patient_cfg(s.config);
                }
                // The local network's questions (#744, #747): on the discovery port (tests: one of their own).
                s.discovery = Some(crate::lan::discovery_port());
                // Tests host on any free port (0): unless the test named a discovery port of its own, their LAN discovery
                // answers take any free port too, not the fixed one other test runs on this machine would meet. The
                // shipped game always answers on 27021.
                #[cfg(any(test, feature = "test-hooks"))]
                if *port == 0 && crate::lan::TEST_DISCOVERY.with(|c| c.get()).is_none() {
                    s.discovery = Some(0);
                }
                if let Some(rv) = cfg.rendezvous {
                    // Registered from the listening socket, which also punches and serves the relay on the meeting
                    // server's port.
                    s.rendezvous = vec![rv];
                    if cfg.relay {
                        s.relay = Some(rv);
                    }
                }
                let h = s.start().map_err(|e| format!("online: the server did not start: {e}"))?;
                // The router is asked only when the player switched it on; it is the one place the game does so.
                let mapping = portmap.map(|ask| {
                    let mut o = ob_net::portmap::PortMapOptions::new(h.local_addr().port(), ask.protocol);
                    o.allow_private = ask.allow_private;
                    let m = ob_net::portmap::PortMapping::open(o);
                    let st = m.status();
                    log::info!("online: {}", st.message());
                    println!("online: port mapping: {}", st.message());
                    if let Some(f) = status_file {
                        let _ = std::fs::write(f, portmap_status_text(&st));
                    }
                    m
                });
                // An address typed by the player wins; else the one the router reported; else this machine's.
                let reported = mapping.as_ref().and_then(|m| m.status().public_address());
                let ip = advertise
                    .or(reported)
                    .or_else(ob_net::local_address_guess)
                    .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
                mapped = mapping;
                let public_port = match mapping_port(&mapped) {
                    Some(p) => p,
                    None => h.local_addr().port(),
                };
                // The short code (address + secret), naming the router's public port when one was mapped.
                let text = match cfg.rendezvous {
                    // The meeting server may hand out another room part: the room code is final once registered.
                    Some(rv) => wait_registered(&h, rv)?,
                    None => host_code_text(&h, ip, Some(public_port)),
                };
                let own = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
                (Some((h, ip)), Some(text), own)
            }
            Role::Server { route, ask } => {
                let (mut net, rx) = Self::connect_with(
                    &cfg.name,
                    route.server,
                    car,
                    color,
                    car_names,
                    None,
                    None,
                    None,
                    Some((*route, ServerJoin::Games(ask.game_ask()))),
                    true,
                    ob_core::build_info::VERSION.to_string(),
                )?;
                net.tracks = tracks_kept;
                return Ok((net, rx));
            }
            Role::World { route, instance, key } => {
                let join = ServerJoin::World { instance: *instance, key: key.clone() };
                let (net, rx) =
                    Self::connect_with(&cfg.name, route.server, car, color, car_names, None, None, None, Some((*route, join)), true, ob_core::build_info::VERSION.to_string())?;
                return Ok((net, rx));
            }
            Role::Join(JoinTarget::Room(room)) if cfg.rendezvous.is_some() => {
                let meet = ob_net::Meet { rendezvous: cfg.rendezvous.expect("checked"), code: *room, relay: cfg.relay };
                // The code's address is not used: the meeting server names the host.
                let unused = JoinCode::with_secret(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0), room.secret);
                let build = Pass::build(cfg.pass.as_ref(), Some(room.room_text()))?;
                let (mut net, rx) = Self::connect_with(&cfg.name, unused, car, color, car_names, None, None, Some(meet), None, true, build)?;
                net.tracks = tracks_kept;
                net.gate = cfg.pass.as_ref().map(|p| p.gate.clone());
                return Ok((net, rx));
            }
            Role::Join(target) => {
                found_local = matches!(target, JoinTarget::Room(_));
                let code = match target {
                    JoinTarget::Direct(c) => *c,
                    // A room code: its host answers on the local network to its room part.
                    JoinTarget::Room(room) => ob_net::discovery::join_by_room(
                        *room,
                        crate::lan::discovery_port(),
                        std::time::Duration::from_millis(1500),
                    )
                    .map_err(|e| format!("online: {e}"))?,
                };
                (None, None, code)
            }
        };
        let room_part = match (&server, &cfg.role) {
            (Some((h, _)), _) => Some(h.room_code().room_text()),
            (None, Role::Join(JoinTarget::Room(room))) => Some(room.room_text()),
            _ => None,
        };
        let build = Pass::build(cfg.pass.as_ref(), room_part)?;
        let (mut net, rx) =
            Self::connect_with(&cfg.name, join, car, color, car_names, server, code, None, None, true, build)?;
        net.gate = cfg.pass.as_ref().map(|p| p.gate.clone());
        net.tracks = tracks_kept;
        net.found_local = found_local;
        net.portmap = mapped;
        net.rendezvous = net.server.is_some() && cfg.rendezvous.is_some();
        Ok((net, rx))
    }

    /// Connects to `code` (tests: a server they started).
    pub fn connect(
        name: &str,
        code: JoinCode,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        server: Option<(ServerHandle, IpAddr)>,
        host_code: Option<String>,
    ) -> Result<(Net, Receiver<Feed>), String> {
        Self::connect_with(name, code, car, color, car_names, server, host_code, None, None, true, ob_core::build_info::VERSION.to_string())
    }

    /// Tests: [`Net::connect`] for a bot that drives no world, so it takes no shared traffic (#864): grouped with a
    /// game it would be the group's owner and run no cars.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn connect_bot(
        name: &str,
        code: JoinCode,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        server: Option<(ServerHandle, IpAddr)>,
        host_code: Option<String>,
    ) -> Result<(Net, Receiver<Feed>), String> {
        Self::connect_with(name, code, car, color, car_names, server, host_code, None, None, false, ob_core::build_info::VERSION.to_string())
    }

    /// Tests (#773): a bot that joins lobby game number `game` on a lobby server, as a player's Join does.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn connect_bot_game(
        name: &str,
        server: JoinCode,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        game: u32,
    ) -> Result<(Net, Receiver<Feed>), String> {
        let ask = ob_net::GameAsk::Join { target: ob_net_proto::GameTarget::Listed { game } };
        Self::connect_with(name, server, car, color, car_names, None, None, None, Some((crate::internet::Route::to(server), ServerJoin::Games(ask))), false, ob_core::build_info::VERSION.to_string())
    }

    /// [`Net::connect`], through a meeting server when `meet` is given.
    #[allow(clippy::too_many_arguments)]
    fn connect_with(
        name: &str,
        code: JoinCode,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        server: Option<(ServerHandle, IpAddr)>,
        host_code: Option<String>,
        meet: Option<ob_net::Meet>,
        on_server: Option<(crate::internet::Route, ServerJoin)>,
        traffic: bool,
        build: String,
    ) -> Result<(Net, Receiver<Feed>), String> {
        let (tx, rx) = ob_presence::feed();
        let profile = Profile { name: name.into(), car, color };
        let req = JoinRequest { room: ROOM.into(), profile: profile.clone(), resume: None };
        // Typed chat (#756) is asked for; the room's chat box (#757) is on only when the server offers it too.
        // Player challenges (#778) too: this game has their popup (#779); the server's rules decide the rest.
        let mut opts = ClientOptions {
            build,
            chat: true,
            traffic,
            challenges: true,
            ..ClientOptions::default()
        };
        // What the others are told about taking this game as their host if the host left (#719). The host's own game is
        // never its successor; a game that joined through a meeting server is found there; a game on a local network
        // keeps a port and is dialled at its address on that network.
        let mut standby = None;
        opts.reach = if server.is_some() || on_server.is_some() {
            Some(Reach::unreachable())
        } else if meet.is_some() {
            None
        } else {
            let lan = ob_net::local_address_guess();
            standby = lan.and_then(|_| ob_net::reserve_port());
            match (lan, standby) {
                (Some(ip), Some(port)) => Some(Reach { kind: ReachKind::Lan, addrs: vec![SocketAddr::new(ip, port)] }),
                _ => Some(Reach::unreachable()),
            }
        };
        // The developer harness's no-successor check (#790): this game offers itself to nobody, so a room of the host and
        // this game alone has no successor (a dev-harness build only).
        #[cfg(feature = "dev-harness")]
        if std::env::var("OB_ONLINE_UNREACHABLE").is_ok_and(|v| v.trim() == "1") {
            opts.reach = Some(Reach::unreachable());
            standby = None;
        }
        if meet.is_some() {
            // Direct, punch and relay each get their own time inside; a slow link that keeps progressing gets as long as
            // the server's join cap, a host that does not answer is given up on sooner (QUIC's idle timeout).
            opts.connect_timeout = ob_net::CONNECT_TIMEOUT;
            opts.meet = meet;
        }
        let games_on_server = on_server.is_some();
        let world = matches!(on_server, Some((_, ServerJoin::World { .. }))).then(WorldSeen::default);
        let adopted = if matches!(on_server, Some((_, ServerJoin::Games(_)))) { take_hub_client() } else { None };
        let client = match on_server {
            // The Server Lobby's connection (#773) makes or joins the game itself: the player stays one player of the
            // server, listed as in that game.
            Some((_, ServerJoin::Games(ask))) if adopted.is_some() => {
                let c = adopted.expect("checked");
                let features = c.features();
                c.send(match ask {
                    ob_net::GameAsk::Create { setup } => ClientMsg::CreateGame { profile: profile.clone(), setup, features },
                    ob_net::GameAsk::Join { target } => ClientMsg::JoinGame { target, profile: profile.clone(), features },
                    ob_net::GameAsk::List { from } => ClientMsg::ListGames { from },
                    ob_net::GameAsk::Hub => ClientMsg::EnterHub { profile: profile.clone(), features },
                    ob_net::GameAsk::Accept { invite } => ClientMsg::AnswerInvite { invite, accept: true },
                });
                Ok(c)
            }
            // A lobby server's games (#764): the one route to the server decides how the connection is made.
            Some((route, ServerJoin::Games(ask))) => {
                opts.games = Some(ask);
                route.connect(req, opts)
            }
            // Its shared world (#771), through the same route. The player's key for this server proves who it is.
            Some((route, ServerJoin::World { instance, key })) => {
                opts.chat_key = key;
                let join = ob_net::WorldJoin { profile: profile.clone(), resume: None, instance };
                route.connect_world(join, opts)
            }
            None => Client::connect(&code, req, opts),
        }
        .map_err(|e| format!("online: {e}"))?;
        let net = Net {
            on_server: games_on_server,
            game_number: None,
            refused: false,
            server_said: false,
            refuse_kind: None,
            invite_after_join: if games_on_server { take_hub_invites() } else { Vec::new() },
            invited: HashMap::new(),
            invite_names: HashMap::new(),
            client,
            rendezvous: false,
            server,
            renewals_told: 0,
            code: host_code,
            found_local: false,
            status_file: None,
            last_status: None,
            portmap: None,
            feed: tx,
            car_names,
            profile,
            link: Link::Connecting,
            me: None,
            room: None,
            told: HashMap::new(),
            names: HashMap::new(),
            clocks: HashMap::new(),
            epoch: 0,
            last_sent: None,
            activity_told: None,
            look_told: None,
            look_checked: None,
            looks: HashMap::new(),
            looks_fed: HashMap::new(),
            ticks: 0,
            out: Vec::new(),
            chat_in: Vec::new(),
            phase: RacePhase::Idle,
            seen: Vec::new(),
            barred: Vec::new(),
            standby,
            tracks: None,
            meet,
            failover: None,
            leaving: false,
            ready_sent: std::cell::Cell::new(false),
            finish_sent: std::cell::Cell::new(None),
            go_told: None,
            quiet_until: None,
            gate: None,
            traffic_in: TrafficInbox::default(),
            traffic,
            world,
            challenge_race: None,
        };
        Ok((net, rx))
    }

    /// This player's name as the room has it.
    pub fn my_name(&self) -> &str {
        &self.profile.name
    }

    /// How this game reached the host (`None` while connecting; a host's own connection is direct).
    pub fn path(&self) -> Option<ob_net::PathKind> {
        self.client.path()
    }

    /// Hosting: the room code (room part and secret) a player on the same network, or with the same meeting server,
    /// joins with.
    pub fn room_code(&self) -> Option<String> {
        self.server.as_ref().map(|(h, _)| h.room_code().to_text())
    }

    /// The room part of the code this game joined or hosts with (`None`: joined by address).
    pub fn room_part(&self) -> Option<String> {
        let own = self.server.as_ref().map(|(h, _)| h.room_code());
        own.or_else(|| self.client.meet().or(self.meet).map(|m| m.code)).map(|c| c.room_text())
    }

    /// Hosting: the meeting server holds the room now, so that its code leads here. Not yet so for about a second when
    /// the host before left faster than this game took over.
    pub fn registered(&self) -> bool {
        let status = self.server.as_ref().map(|(h, _)| h.rendezvous_status());
        matches!(status, Some(ob_server::RvStatus::Registered { .. }))
    }

    /// Hosting: the addresses this game was seen at by the meeting server, and its own on the local network.
    pub fn host_addresses(&self) -> Vec<SocketAddr> {
        let Some((h, _)) = &self.server else { return Vec::new() };
        let mut all = match h.rendezvous_status() {
            ob_server::RvStatus::Registered { seen_as, .. } => seen_as,
            _ => Vec::new(),
        };
        all.extend(ob_net::local_address_guess().map(|ip| SocketAddr::new(ip, h.local_addr().port())));
        all
    }

    /// How many players the room takes: what its host set up, else as many as can come.
    pub fn room_size(&self) -> usize {
        let most = ob_net_proto::limits::MAX_ROOM_PLAYERS;
        self.lobby().map_or(most, |l| usize::from(l.setup.max_players).min(most))
    }

    /// A race is picked, counted down or driven in the room.
    pub fn racing(&self) -> bool {
        self.phase != RacePhase::Idle
    }

    pub fn is_host(&self) -> bool {
        self.live() && matches!((self.me, &self.room), (Some(m), Some(r)) if r.host == m)
    }

    /// The session goes on: connected, or connecting (a join, a takeover). A connection that ended is no session any
    /// more (#786): the player plays offline, its menus the offline ones, whatever the room was when it ended.
    pub fn live(&self) -> bool {
        !matches!(self.link, Link::Closed(_))
    }

    /// Host, in the room: sets up the room's lobby game (#747: what the local network's lobby query is answered with).
    /// False (nothing sent) until the room state has come in and names this game the host: a message sent while the
    /// connection is still being made is not delivered.
    pub fn stage_lobby(&self, setup: ob_net_proto::LobbySetup) -> bool {
        if !self.is_host() {
            return false;
        }
        self.client.send(ClientMsg::StageSetup(setup));
        true
    }

    /// The room's lobby game, as the last room state had it.
    pub fn lobby(&self) -> Option<&ob_net_proto::Lobby> {
        self.room.as_ref().and_then(|r| r.lobby.as_ref())
    }

    /// The other players in the room (name, in the race).
    pub fn others(&self) -> Vec<(u32, String)> {
        let me = self.me;
        self.room
            .iter()
            .flat_map(|r| r.players.iter())
            .filter(|p| Some(p.id) != me)
            .map(|p| (p.id, p.profile.name.clone()))
            .collect()
    }

    /// The name of a player in the room, or of one that has left it.
    /// A room player's car (the game's car type number), as the room last listed it.
    pub(crate) fn car_of(&self, id: u32) -> Option<u16> {
        self.room.as_ref()?.players.iter().find(|p| p.id == id).map(|p| p.profile.car)
    }

    /// Typed chat is on for this game: the server offers it and this game took it (#757).
    pub fn chat_on(&self) -> bool {
        self.client.chat_on()
    }

    /// Sends what the player typed (cleaned by the client); false when chat is off or nothing is left.
    pub fn chat_send(&self, typed: &str) -> bool {
        self.client.chat(typed)
    }

    /// The server's operator takes chat reports from this game (#761): the server offers `REPORT` and this game took it.
    pub fn reports_on(&self) -> bool {
        self.live() && self.client.reports_on()
    }

    /// Reports a player of the room or world instance to the server's operator (only after the player confirmed it).
    pub fn report(&self, player: u32) -> bool {
        self.reports_on() && self.client.report(player)
    }

    /// The host mutes or unmutes a player's chat for the whole room (the server checks it is the host).
    pub fn chat_mute(&self, player: u32, muted: bool) -> bool {
        self.client.chat_mute(player, muted)
    }

    /// The chat events since the last call.
    pub fn take_chat(&mut self) -> Vec<ChatIn> {
        std::mem::take(&mut self.chat_in)
    }

    pub fn name_of(&self, id: u32) -> String {
        self.names.get(&id).cloned().unwrap_or_else(|| format!("Player {id}"))
    }

    /// The poses that came in since the last call, in the order they arrived.
    pub fn take_seen(&mut self) -> Vec<PoseSeen> {
        std::mem::take(&mut self.seen)
    }

    /// Shared traffic (#864): cars this game runs for its group, a car it took, cars it gives back.
    pub fn send_traffic(&self, batch: TrafficBatch) {
        self.client.send_traffic(batch);
    }

    pub fn send_msg(&self, m: ClientMsg) {
        self.client.send(m);
    }

    /// The server's clock now, microseconds.
    pub fn server_time_us(&self) -> u64 {
        self.client.server_time_us()
    }

    pub(crate) fn rtt_ms(&self) -> f32 {
        self.client.stats().rtt_ms
    }

    /// Players in the room, this one included.
    pub fn player_count(&self) -> usize {
        match &self.world {
            Some(w) => usize::from(w.count),
            None => self.room.as_ref().map_or(0, |r| r.players.len()),
        }
    }

    /// The connection as the shared status ([`ob_net::ConnStatus`]): the page, the file and the status line all
    /// read this.
    pub fn conn_status(&self) -> ob_net::ConnStatus {
        use ob_net::{ConnStatus, Phase, Route};
        let host = self.server.is_some();
        let mut s = ConnStatus::new(host);
        s.players = self.player_count() as u32;
        match &self.link {
            Link::Connecting => s.phase = Phase::Connecting,
            Link::Online => {
                s.phase = if host && s.players <= 1 { Phase::Waiting } else { Phase::Connected };
                if !host {
                    s.route = self.client.path().map(|p| {
                        let local = self.found_local
                            || self.client.resume_code().is_some_and(|c| ob_net::status::on_own_subnet(c.addr.ip()));
                        Route::from_path(p, local)
                    });
                    s.ping_ms = self.rtt_ms().round() as u32;
                }
            }
            Link::Closed(why) => {
                s.phase = Phase::Failed;
                s.reason = ob_net::status::plain_reason(why);
            }
        }
        if let Some((h, _)) = &self.server {
            s.port_mapped = mapping_port(&self.portmap).is_some();
            s.registered = matches!(h.rendezvous_status(), ob_server::RvStatus::Registered { .. });
            s.room_code = h.room_code().to_text();
        }
        s
    }

    /// Writes the status file when something the page shows changed (the ping at most once a second).
    pub(crate) fn publish(&mut self, force: bool) {
        let Some(f) = self.status_file.clone() else { return };
        let now = std::time::Instant::now();
        let s = self.conn_status();
        let due = match &self.last_status {
            None => true,
            Some((last, at)) => {
                let same = ConnStatusKey::of(last) == ConnStatusKey::of(&s);
                !same || (last != &s && at.elapsed() >= std::time::Duration::from_secs(1))
            }
        };
        if force || due {
            write_status(&f, &s);
            self.last_status = Some((s, now));
        }
    }

    /// How long the server has said nothing, once that is longer than a healthy link's pauses ([`HOST_SILENT`]; it
    /// answers a clock question twice a second). `None` as host, not in the room, and while the room is carried on.
    pub fn unanswered(&self) -> Option<std::time::Duration> {
        let quiet = self.client.silent_for();
        (self.server.is_none() && matches!(self.link, Link::Online) && self.failover.is_none() && quiet >= HOST_SILENT)
            .then_some(quiet)
    }

    /// What the status line says apart from the numbers that run on (the ping): it is shown again when this changes.
    pub fn status_key(&self) -> String {
        if self.unanswered().is_some() {
            return "unanswered".into();
        }
        let mut s = self.conn_status();
        s.ping_ms = 0;
        s.summary()
    }

    /// Whether the status line stays up: anything but a link that works.
    pub fn status_lasts(&self) -> bool {
        self.unanswered().is_some() || !matches!(self.link, Link::Online)
    }

    /// The status line: shown only while online.
    pub fn status_text(&self) -> String {
        if let Some(quiet) = self.unanswered() {
            return format!("Online: no answer from the server for {} s", quiet.as_secs());
        }
        format!("Online: {}", self.conn_status().summary())
    }

    /// Gives the feed player `id`'s look when it is for the car the feed was told (a look of another car is no look),
    /// once for each change (#791).
    fn feed_look(&mut self, id: u32) {
        let car = self.told.get(&id).map(|t| t.1);
        let look = self.looks.get(&id).filter(|l| Some(l.car) == car).map(crate::look::to_feed);
        if self.told.contains_key(&id) && self.looks_fed.get(&id) != Some(&look) {
            self.feed.send(Feed::Look { id, look: look.clone() });
            self.looks_fed.insert(id, look);
        }
    }

    /// Whether the game should look at its own car's look now (every [`LOOK_CHECK_TICKS`] ticks, so it is the same
    /// at any frame rate), and whether the server takes looks at all.
    pub fn look_check_due(&mut self) -> bool {
        if !matches!(self.link, Link::Online) || self.failover.is_some() || self.client.features() & ob_net_proto::features::CAR_LOOK == 0 {
            return false;
        }
        let due = self.look_checked.is_none_or(|at| self.ticks.wrapping_sub(at) >= LOOK_CHECK_TICKS);
        if due {
            self.look_checked = Some(self.ticks);
        }
        due
    }

    /// This player's tuned car looks like this (#791): the room is told when it changed, the newest look at most every
    /// [`LOOK_SEND_TICKS`] ticks, and once after every join. The look is for the car of the profile the room holds,
    /// so the car goes first (`set_car`) when it changed.
    pub fn set_look(&mut self, look: CarLook) {
        if !matches!(self.link, Link::Online) || self.failover.is_some() || self.client.features() & ob_net_proto::features::CAR_LOOK == 0 {
            return;
        }
        if look.car != self.profile.car {
            return;
        }
        let due = match &self.look_told {
            None => true,
            Some((told, _)) if *told == look => false,
            Some((_, at)) => self.ticks.wrapping_sub(*at) >= LOOK_SEND_TICKS,
        };
        if due {
            self.client.send(ClientMsg::SetLook(look.clone()));
            self.look_told = Some((look, self.ticks));
        }
    }

    /// The look this game last told the room (tests).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn look_told(&self) -> Option<&CarLook> {
        self.look_told.as_ref().map(|t| &t.0)
    }

    /// The car this player drives changed: the room is told (the others load its model).
    pub fn set_car(&mut self, car: u16) {
        if self.profile.car != car {
            self.profile.car = car;
            self.client.send(ClientMsg::SetProfile(self.profile.clone()));
        }
    }

    /// The host picks the race everybody loads.
    pub fn pick_race(&self, setup: RaceSetup) {
        self.client.pick_race(setup);
    }

    /// The host picks a race that is one of its career events (#787): everybody loads `setup` and hears the event.
    pub fn pick_career_race(&self, setup: RaceSetup, event: u32) {
        self.client.pick_career_race(setup, event);
    }

    /// This player marks itself ready or not ready for the staged race (the Game Room's Ready, #749).
    pub fn set_ready(&self, ready: bool) {
        self.client.send(ClientMsg::SetReady(ready));
    }

    /// The host's Start: the server counts the room's countdown down and then loads the staged race (#750, #751).
    pub fn lobby_start(&self) {
        self.client.send(ClientMsg::Start);
    }

    /// The host picks the sprint everybody loads.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn pick_sprint(&self, sprint: u32) {
        self.pick_race(RaceSetup::sprint(sprint));
    }

    /// Host: takes another player out of the room for the room's life (the Game Room's Kick Player, #750). Nothing for a
    /// guest (the server would refuse it) or for this game's own player.
    pub fn kick(&self, player: u32) {
        if self.is_host() && Some(player) != self.me {
            self.client.send(ClientMsg::Kick { player });
        }
    }

    /// The removed players the host can let back in (empty for a guest).
    pub fn barred(&self) -> &[String] {
        if self.live() { &self.barred } else { &[] }
    }

    /// Host: lets a player the server removed for flagged results join the room again.
    pub fn let_rejoin(&self, name: &str) {
        self.client.send(ob_net_proto::ClientMsg::LetRejoin { name: name.to_string() });
    }

    /// This client has loaded the picked sprint.
    pub fn race_ready(&self) {
        self.ready_sent.set(true);
        self.client.race_ready();
    }

    /// This client crossed the line `time_ms` after the green.
    pub fn finish(&self, time_ms: u32) {
        self.finish_value(RaceValue::Time(time_ms));
    }

    /// This client's race ended without a finish (a blown engine, a false start): the room lists it as "did not finish".
    pub fn did_not_finish(&self) {
        self.client.send(ClientMsg::DidNotFinish);
    }

    /// This client finished the race with this time or score.
    pub fn finish_value(&self, value: RaceValue) {
        self.finish_sent.set(Some(value));
        self.client.finish(value);
    }

    /// What this player is doing (#767), once per simulation tick: the room is told when it changed, the newest value
    /// at most every [`ACTIVITY_TICKS`] ticks (so a screen that flips quickly costs at most four messages a second),
    /// and once after every join. Counted in ticks, so it is the same at any frame rate.
    pub fn set_activity(&mut self, a: Activity) {
        if !matches!(self.link, Link::Online) || self.failover.is_some() {
            return;
        }
        let due = match self.activity_told {
            None => true,
            Some((told, _)) if told == a => false,
            Some((_, at)) => self.ticks.wrapping_sub(at) >= ACTIVITY_TICKS,
        };
        if due {
            self.client.send(ClientMsg::SetActivity(a));
            self.activity_told = Some((a, self.ticks));
        }
    }

    /// What this game last told the room it is doing (tests).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn activity_told(&self) -> Option<Activity> {
        self.activity_told.map(|t| t.0)
    }

    /// The next pose is a jump (the car was placed: a reset, a new race): the receivers do not blend across it.
    pub fn bump_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Everything the server told since the last call: the feed gets its values, the rest is returned.
    pub fn poll(&mut self) -> Vec<NetEvent> {
        if self.failover.is_some() {
            // The old connection is over; what it still says is of no use. The new one is awaited.
            let _ = self.client.poll_events();
            self.poll_failover();
        } else {
            let evs = self.client.poll_events();
            self.on_client_events(evs);
            self.watch_host();
        }
        self.check_code();
        self.publish(false);
        std::mem::take(&mut self.out)
    }

    fn on_client_events(&mut self, evs: Vec<ClientEvent>) {
        for ev in evs {
            match ev {
                ClientEvent::Connected => {}
                ClientEvent::Msg(ServerMsg::Kicked(KickReason::ServerClosing)) if self.can_carry_on() => {
                    // The host is stopping (it handed over first): carry on without it instead of closing.
                    self.begin_failover(true);
                }
                ClientEvent::Msg(m) => self.on_msg(m),
                ClientEvent::Pose { player, pose, .. } => self.on_pose(player, &pose),
                ClientEvent::Traffic { batch, .. } => {
                    let t = stamp_seconds(self.client.server_time_us(), batch.sent_us);
                    let b = &mut self.traffic_in.batches;
                    if b.len() >= TRAFFIC_IN_MAX {
                        b.remove(0);
                    }
                    b.push((t, batch.cars));
                }
                ClientEvent::Closed(why) => {
                    if self.can_carry_on() {
                        self.begin_failover(false);
                    } else if !matches!(self.link, Link::Closed(_)) {
                        self.link = Link::Closed(why.clone());
                        self.forget_all();
                        self.out.push(NetEvent::Closed(why));
                    }
                }
            }
            if self.failover.is_some() {
                return;
            }
        }
    }

    /// Whether the room can go on without its host: it is online, left by the host (not this game's own
    /// leaving), and the host named a successor whose key every player holds (#719). A race in progress is carried on
    /// (#720): the successor was told it, and the racers drive their own cars meanwhile.
    fn can_carry_on(&self) -> bool {
        !self.leaving
            && !self.on_server
            && self.server.is_none()
            && self.failover.is_none()
            && matches!(self.link, Link::Online)
            && self.client.handover_state().successor.is_some()
    }

    /// The host's server went quiet (about two seconds without a word, a pose or a clock answer: a killed game or a
    /// pulled cable): the others carry on without it.
    fn watch_host(&mut self) {
        #[cfg(any(test, feature = "test-hooks"))]
        if crate::test_net::just_stalled() {
            return;
        }
        if matches!(self.link, Link::Online) && self.client.silent_for() >= HOST_SILENT && self.can_carry_on() {
            self.begin_failover(false);
        }
    }

    /// `goodbye`: the host's server said it was stopping (`KickReason::ServerClosing`), so it is surely the host that left.
    fn begin_failover(&mut self, goodbye: bool) {
        let state = self.client.handover_state();
        let (Some(me), Some(info)) = (self.client.resume(), state.successor.clone()) else { return };
        let successor = self.name_of(info.player);
        // Without a standby port the others find this game through the meeting server, at whatever port it has: the
        // usual one when it is free (the host that left may be on this computer, its port still held).
        let port = self.standby.unwrap_or_else(|| {
            let free = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)).is_ok();
            if free { DEFAULT_PORT } else { 0 }
        });
        let mut server = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port));
        server.config = ServerConfig {
            tracks: self.tracks.clone(),
            prepare_handover: true,
            gate: self.gate.clone(),
            ..ServerConfig::default()
        };
        #[cfg(any(test, feature = "test-hooks"))]
        {
            server.config = crate::test_net::patient_cfg(server.config);
        }
        // Tests: the successor's LAN discovery answers on any free port, not the fixed one other test runs on this
        // machine would meet. The shipped game's successor answers on 27021 like any host.
        #[cfg(any(test, feature = "test-hooks"))]
        {
            server.discovery = Some(0);
        }
        let req = ob_server::failover::Request {
            state,
            me,
            profile: self.profile.clone(),
            room: ROOM.into(),
            secret: self.client.room_secret(),
            meet: self.client.meet().or(self.meet),
            build: ob_core::build_info::VERSION.to_string(),
            server,
            link: None,
            deadline: ob_server::failover::DEADLINE,
            traffic: self.traffic,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("ob-failover".into()).spawn(move || {
            let _ = tx.send(ob_server::failover::run(req));
        });
        if spawned.is_err() {
            return;
        }
        log::info!("online: the host left; carrying on ({successor} takes over)");
        self.client.close();
        self.link = Link::Connecting;
        self.out.push(NetEvent::Notice("The host left. Carrying on without them...".to_string()));
        self.out.push(NetEvent::HostLeft { goodbye });
        self.failover = Some(Failover { rx, successor, me: me.player });
    }

    fn poll_failover(&mut self) {
        let Some(f) = &self.failover else { return };
        let done = match f.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(ob_server::failover::FailoverError::TimedOut("the takeover stopped".into())),
        };
        let f = self.failover.take().expect("checked");
        use ob_server::failover::Outcome;
        match done {
            Ok(Outcome::Hosting { server, client, events }) => {
                let ip = ob_net::local_address_guess().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
                let rv = client_meet_registered(&server, self.meet);
                self.client = client;
                self.rendezvous = rv;
                self.code = Some(if rv { server.room_code().to_text() } else { host_code_text(&server, ip, None) });
                self.server = Some((server, ip));
                self.standby = None;
                self.out.push(NetEvent::Notice(format!("The host left. You are hosting now. Code: {}", self.code.clone().unwrap_or_default())));
                self.out.push(NetEvent::CarriedOn { hosting: true });
                let _ = f.me;
                self.activity_told = None;
                self.look_told = None;
                self.say_race_again();
                self.on_client_events(events);
            }
            Ok(Outcome::Joined { client, events }) => {
                self.client = client;
                self.out.push(NetEvent::Notice(format!("The host left. {} is hosting now.", f.successor)));
                self.out.push(NetEvent::CarriedOn { hosting: false });
                self.activity_told = None;
                self.look_told = None;
                self.say_race_again();
                self.on_client_events(events);
            }
            Err(e) => {
                let why = e.to_string();
                self.link = Link::Closed(why.clone());
                self.forget_all();
                self.out.push(NetEvent::Closed(why));
            }
        }
    }

    /// A new host holds the race as the old one last told it (#720): this game says what it told the room about its own
    /// race again, so a race the successor's copy has wrong (a finish it never heard, a racer it wrote off) is right.
    fn say_race_again(&mut self) {
        if self.phase == RacePhase::Idle {
            return;
        }
        self.quiet_until = Some(Instant::now() + Duration::from_secs(3));
        if self.ready_sent.get() {
            self.client.race_ready();
        }
        if let Some(v) = self.finish_sent.get() {
            self.client.finish(v);
        }
    }

    /// Hosting: after five wrong tries the server renewed the room code. The players in the room stay; the host is
    /// told the new code to give to the next ones.
    fn check_code(&mut self) {
        let Some((h, ip)) = &self.server else { return };
        let st = h.code_status();
        if st.renewals == self.renewals_told {
            return;
        }
        self.renewals_told = st.renewals;
        let text = if self.rendezvous { st.code.to_text() } else { host_code_text(h, *ip, mapping_port(&self.portmap)) };
        log::warn!("online: code renewed ({} failed tries)", st.failed_tries);
        self.out.push(NetEvent::Notice(format!(
            "Code renewed ({} failed tries). New code: {text} (same network: {})",
            st.failed_tries,
            st.code.to_text()
        )));
        self.code = Some(text);
    }

    fn forget_all(&mut self) {
        for (id, _) in self.told.drain() {
            self.feed.send(Feed::Gone { id });
        }
        self.looks.clear();
        self.looks_fed.clear();
        self.clocks.clear();
        self.seen.clear();
    }

    fn on_msg(&mut self, m: ServerMsg) {
        match m {
            ServerMsg::Hello { .. } => {}
            ServerMsg::Joined { player, .. } => {
                self.me = Some(player);
                self.link = Link::Online;
                // The shared world (#771): its list asked after the key proof the connection sent with the join; its
                // answer says the server has taken the proof (a banned key is removed before it).
                if self.world.is_some() {
                    self.client.send(ClientMsg::WorldList);
                }
                // The Server Lobby's Invite (#774): the game is made, so the players picked there are asked in.
                for (id, name) in std::mem::take(&mut self.invite_after_join) {
                    self.invited.insert(id, name);
                    self.client.send(ClientMsg::Invite { player: id });
                }
                // A new room (or a new host after a failover) knows nothing of what this player is doing.
                self.activity_told = None;
                self.look_told = None;
            }
            ServerMsg::Refused(r) => {
                let why = match r {
                    RefuseReason::VersionMismatch { server } => ob_net_proto::version_words("the server", server),
                    RefuseReason::ServerFull => "the server is full".to_string(),
                    RefuseReason::RoomFull => format!("the room is full ({} players at most)", ob_net_proto::limits::MAX_ROOM_PLAYERS),
                    RefuseReason::NameTaken => "that name is taken there: pick another".to_string(),
                    RefuseReason::BadName => "that name is not allowed".to_string(),
                    RefuseReason::Protocol => "protocol error".to_string(),
                    // A removal for flagged results or the host's Kick (#750): the room keeps the name out for its life.
                    RefuseReason::Removed => "you were removed from that room and cannot come back while it lasts".to_string(),
                    RefuseReason::Other(s) => s,
                    RefuseReason::NoWorld => "that server runs no shared world".to_string(),
                    RefuseReason::NoHub => "that server runs no Server Lobby".to_string(),
                    RefuseReason::BadCar => "that server does not let players drive this car".to_string(),
                };
                self.refused = true;
                self.server_said = true;
                self.link = Link::Closed(why.clone());
                self.out.push(NetEvent::Closed(why));
            }
            ServerMsg::Kicked(k) => {
                self.server_said = true;
                let why = match k {
                    KickReason::Malformed => "removed for bad messages".to_string(),
                    KickReason::RateLimit => "removed for sending too much".to_string(),
                    KickReason::Timeout => "timed out".to_string(),
                    KickReason::Replaced => "joined again from elsewhere".to_string(),
                    KickReason::ServerClosing => "the server stopped".to_string(),
                    KickReason::Other(s) => s,
                    KickReason::Banned => "this server's operator banned your key".to_string(),
                    KickReason::Barred { secs } => {
                        format!("removed by the server; you can come back in {} min", secs.div_ceil(60).max(1))
                    }
                    KickReason::NoKey => "the shared world needs your player key and none came".to_string(),
                };
                self.link = Link::Closed(why.clone());
                self.forget_all();
                self.out.push(NetEvent::Closed(why));
            }
            ServerMsg::Removed(ob_net_proto::RemovedReason::Kicked) => {
                // Out of the room for the room's life (#750): the session is over for this game.
                self.link = Link::Closed(KICKED_WORDS.to_string());
                self.forget_all();
                self.room = None;
                self.out.push(NetEvent::Kicked);
            }
            ServerMsg::Removed(ob_net_proto::RemovedReason::Flagged) => {
                // Out of the room, still connected: the host can let this player in again.
                self.forget_all();
                self.room = None;
                self.out.push(NetEvent::Notice("Removed from the room: too many flagged results".to_string()));
            }
            ServerMsg::Barred { names } => {
                let grew = names.len() > self.barred.len();
                self.barred = names.clone();
                if let Some(n) = names.last().filter(|_| grew) {
                    self.out.push(NetEvent::Notice(format!("{n} was removed for flagged results (pause menu: Let Player Back In)")));
                }
            }
            ServerMsg::Room(rs) => self.on_room(rs),
            ServerMsg::Look { player, look } => {
                // A server tells a look only for players of the room: a list past a room's size is not a room's.
                if Some(player) != self.me && (self.looks.contains_key(&player) || self.looks.len() < 4 * ob_net_proto::limits::MAX_ROOM_PLAYERS) {
                    self.looks.insert(player, look);
                    self.feed_look(player);
                }
            }
            ServerMsg::Said { .. } => {}
            ServerMsg::Race(ev) => self.on_race(ev),
            // The handover (#718) is kept by the connection (`ob_net::Client::successor`); the game uses it when the
            // host leaves (`Net::begin_failover`, #719).
            ServerMsg::BeSuccessor
            | ServerMsg::Successor(_)
            | ServerMsg::HandoverToken { .. }
            | ServerMsg::HandoverReady { .. }
            | ServerMsg::Roster(_)
            | ServerMsg::RaceCarry(_) => {}
            // Typed chat (#756), for the room's chat box (#757). The line comes from another game: it is cleaned again
            // here (nothing the native font does not draw, no `^`, at most 120 characters), whatever the server checked.
            ServerMsg::Chat { player, text } => {
                let text = clean_remote_chat(&text);
                if !text.trim().is_empty() && self.chat_on() {
                    let name = self.name_of(player);
                    self.push_chat(ChatIn::Line { player, name, text });
                }
            }
            ServerMsg::ChatRefused(why) => self.push_chat(ChatIn::Refused(why)),
            ServerMsg::ChatMuted { players } => self.push_chat(ChatIn::Muted(players)),
            // A game this one created on the server: its number and the join code the server made (#764).
            ServerMsg::GameCreated { game, code } => {
                self.game_number = Some(game);
                self.code = ob_net_proto::game_code::GameCode::new(code).map(|c| c.text());
            }
            // The server did not make or open the game (#764): the connection is of no use, and the words say why.
            ServerMsg::GameRefused(why) => {
                self.refuse_kind = match why {
                    ob_net_proto::GameRefusal::NoSuchGame => Some(RefuseKind::Gone),
                    ob_net_proto::GameRefusal::NeedsCode => Some(RefuseKind::Locked),
                    _ => None,
                };
                let why = crate::internet::refusal_words(why);
                self.refused = true;
                self.link = Link::Closed(why.clone());
                self.client.close();
                self.out.push(NetEvent::Closed(why));
            }
            // Only a browse (`internet::Browse`) asks for the list.
            ServerMsg::GameList { .. } => {}
            // The shared world (#759, entered with #771): its players, as a room's are; a room join never gets these.
            ServerMsg::World(u) if self.world.is_some() => self.on_world(u),
            ServerMsg::Worlds { .. } if self.world.is_some() => {
                if let Some(w) = self.world.as_mut() {
                    w.settled = true;
                }
            }
            ServerMsg::World(_) | ServerMsg::Worlds { .. } => {}
            // Shared traffic (#864): kept for the game's traffic (`Game::online_traffic_tick`).
            ServerMsg::Traffic(r) => {
                self.traffic_in.role = Some(r);
                self.traffic_in.role_new = true;
            }
            ServerMsg::TrafficCars { cars, .. } => self.traffic_in.handed.extend(cars),
            // The Server Lobby (#772): the game enters it with the hub screen (#773); a room join never gets these.
            ServerMsg::HubEntered { .. }
            | ServerMsg::Presence(_)
            | ServerMsg::Lobbies(_)
            | ServerMsg::Invited(_) => {}
            // The answers to the invites this player sent from its game (#774): notes in the room's chat box.
            ServerMsg::InviteSent { invite, to } => {
                if let Some(name) = self.invited.get(&to).cloned() {
                    self.note_in_chat(format!("{name} was invited"));
                    self.invite_names.insert(invite, name);
                }
            }
            ServerMsg::InviteEnded { invite, why } => {
                use ob_net_proto::InviteEnd as E;
                let text = match why {
                    E::Declined => "declined your invitation",
                    E::Expired => "did not answer your invitation",
                    E::NotJoined => "could not join",
                    E::Accepted | E::Left | E::GameClosed => "",
                };
                if !text.is_empty() {
                    let name = self.invite_names.remove(&invite).unwrap_or_else(|| "An invited player".to_string());
                    self.note_in_chat(format!("{name} {text}"));
                }
            }
            // An invite this player took that is not open any more, or one it sent that the server did not act on.
            ServerMsg::InviteRefused(why) => {
                use ob_net_proto::InviteRefusal as R;
                if self.me.is_none() {
                    // The accept of an invite: the game was never joined.
                    self.refused = true;
                    self.refuse_kind = Some(RefuseKind::Gone);
                    let words = crate::internet::invite_gone_words();
                    self.link = Link::Closed(words.clone());
                    self.out.push(NetEvent::Closed(words));
                } else {
                    let text = match why {
                        R::TooFast | R::TooMany => "Too many invitations: wait a moment",
                        R::Cooldown => "That player declined a moment ago: try again later",
                        R::AlreadyInvited => "That player has your invitation already",
                        R::AlreadyThere => "That player is in your game already",
                        R::NoSuchPlayer => "That player is not on the server any more",
                        R::Off | R::NotInGame | R::NotInHub | R::Yourself | R::NoSuchInvite => "The invitation did not go out",
                    };
                    self.note_in_chat(text.to_string());
                }
            }
            // A join made from the Server Lobby that the server turned down (#774): the connection would stay in the
            // lobby, but the game's session is over, and the lobby screen takes the player back.
            ServerMsg::HubRefused(why) => {
                self.refuse_kind = match why {
                    RefuseReason::RoomFull => Some(RefuseKind::Full),
                    RefuseReason::Removed => None,
                    _ => None,
                };
                let words = crate::internet::refused_words(&why);
                self.refused = true;
                self.link = Link::Closed(words.clone());
                self.out.push(NetEvent::Closed(words));
            }
            // Player challenges (version 6, #778, #779): a step naming a player this game does not have in its room is
            // dropped (the server names only room players; a late one after a leave says nothing new).
            ServerMsg::Challenge(ev) => self.on_challenge(ev),
            ServerMsg::Error(ob_net_proto::ErrorCode::NotSuccessor) => {}
            ServerMsg::Error(code) => {
                use ob_net_proto::ErrorCode as E;
                let text = match code {
                    E::NotHost => "Only the host can do that",
                    E::RaceBusy => "A race is already running",
                    E::NoRace if self.quiet_until.is_some_and(|t| Instant::now() < t) => return,
                    E::NoRace => "There is no race",
                    E::NotInRoom => "Not in a room",
                    E::BadFinish => "The server did not accept the finish time",
                    E::SayTooFast => "Too fast",
                    E::NameTaken => "That name is taken",
                    E::BadRace => "The server cannot run that race",
                    E::NotSuccessor => return,
                    E::NoLobby => "No game is set up in this room",
                    E::NotAllReady => "Not everybody is ready",
                    E::CountdownRunning => "The countdown is already running",
                    E::TrackNotInstalled => "That track is not in the host's game",
                    E::TrackNotForMode => "That track does not run this mode",
                    E::BadLaps => "That many laps are not possible in this mode",
                    E::TooManyPlayers => "More players are in the room than that",
                    E::TooFast => "Too fast",
                    E::InWorld => "The shared world has no host, lobby or race",
                    E::NoWorld => "This server runs no shared world",
                    E::BadName => "This server does not allow that name",
                    E::BadCar => "This server does not let players drive that car",
                };
                self.out.push(NetEvent::Notice(text.to_string()));
            }
        }
    }

    /// A note for the room's chat box (the toast when the room has no chat).
    fn note_in_chat(&mut self, text: String) {
        if self.chat_on() {
            self.push_chat(ChatIn::Note(text));
        } else {
            self.out.push(NetEvent::Notice(text));
        }
    }

    /// A chat event for the box; the oldest go when the game does not take them (a race on screen) for long.
    fn push_chat(&mut self, e: ChatIn) {
        if self.chat_in.len() >= 400 {
            self.chat_in.remove(0);
        }
        self.chat_in.push(e);
    }

    fn on_room(&mut self, rs: RoomState) {
        let me = self.me;
        // The chat box's join and leave lines (#757): only against a room state this game already had.
        let mut moves = Vec::new();
        if let Some(old) = self.room.as_ref().filter(|_| self.chat_on()) {
            for p in rs.players.iter().filter(|p| Some(p.id) != me && !old.players.iter().any(|o| o.id == p.id)) {
                moves.push(ChatIn::Join(p.profile.name.clone()));
            }
            for p in old.players.iter().filter(|p| Some(p.id) != me && !rs.players.iter().any(|n| n.id == p.id)) {
                moves.push(ChatIn::Leave(p.profile.name.clone()));
            }
        }
        moves.into_iter().for_each(|m| self.push_chat(m));
        let mut seen: BTreeMap<u32, (&str, u16)> = BTreeMap::new();
        for p in &rs.players {
            if Some(p.id) != me {
                seen.insert(p.id, (p.profile.name.as_str(), p.profile.car));
            }
        }
        // Gone first, then new or changed ones.
        let gone: Vec<u32> = self.told.keys().copied().filter(|id| !seen.contains_key(id)).collect();
        for id in gone {
            self.told.remove(&id);
            self.clocks.remove(&id);
            self.looks.remove(&id);
            self.looks_fed.remove(&id);
            self.feed.send(Feed::Gone { id });
        }
        for (id, (name, car)) in seen {
            let was = self.told.get(&id).cloned();
            if was.as_ref().map(|w| (w.0.as_str(), w.1)) == Some((name, car)) {
                continue;
            }
            self.feed.send(Feed::Join { id, name: name.to_string() });
            if let Some(n) = self.car_names.get(car as usize) {
                self.feed.send(Feed::Car { id, car: n.clone() });
            }
            self.told.insert(id, (name.to_string(), car));
            // The feed's car took the look back: say it again for this car.
            self.looks_fed.remove(&id);
            self.feed_look(id);
        }
        self.phase = rs.race;
        // A game that loaded the race and was not told the go time (the countdown message was with the host that left)
        // learns it from the room's phase (#720).
        if let RacePhase::Countdown { go_at_us, .. } | RacePhase::Running { go_at_us, .. } = rs.race {
            // A challenge race (#779) is not the room's: its go time comes only with its own countdown.
            if self.ready_sent.get() && self.go_told != Some(go_at_us) && self.challenge_race.is_none() {
                self.go_told = Some(go_at_us);
                self.out.push(NetEvent::Go { go_at_us });
            }
        }
        self.names.extend(rs.players.iter().map(|p| (p.id, p.profile.name.clone())));
        self.room = Some(rs);
    }

    /// A change of the world instance's players (#771): new or changed players join the feed (name, car), the ones
    /// that left go, as a room's state does (`on_room`); this player itself is never drawn.
    fn on_world(&mut self, u: ob_net_proto::WorldUpdate) {
        let me = self.me;
        let settled = self.world.is_some_and(|w| w.settled);
        self.world = Some(WorldSeen { instance: u.instance, count: u.count, capacity: u.capacity, settled });
        // Who comes and goes, once this game is in; not in a crowd, where the lines would push the chat out.
        let said = settled && u.count <= WORLD_MOVES_SAID;
        for id in u.left {
            if let Some((name, _)) = self.told.remove(&id) {
                self.feed.send(Feed::Gone { id });
                if said {
                    self.push_chat(ChatIn::Leave(name));
                }
            }
            self.clocks.remove(&id);
        }
        for p in u.players {
            self.names.insert(p.id, p.profile.name.clone());
            // This game's own player: its name for its own chat lines (#761), never a car in the feed.
            if Some(p.id) == me {
                continue;
            }
            let was = self.told.get(&p.id);
            if was.is_some_and(|w| w.0 == p.profile.name && w.1 == p.profile.car) {
                continue;
            }
            if said && was.is_none() {
                self.push_chat(ChatIn::Join(p.profile.name.clone()));
            }
            self.feed.send(Feed::Join { id: p.id, name: p.profile.name.clone() });
            if let Some(n) = self.car_names.get(p.profile.car as usize) {
                self.feed.send(Feed::Car { id: p.id, car: n.clone() });
            }
            self.told.insert(p.id, (p.profile.name, p.profile.car));
        }
    }

    fn race_over(&mut self) {
        self.ready_sent.set(false);
        self.finish_sent.set(None);
        self.go_told = None;
        self.challenge_race = None;
    }

    /// A player challenge's step from the server (#779). `Accepted` marks the race that follows as the challenge's: the
    /// room's own race phase is then not this game's (its go time comes only from the challenge's countdown).
    fn on_challenge(&mut self, ev: ob_net_proto::ChallengeEvent) {
        use ob_net_proto::{ChallengeEvent as E, ChallengeVerdict as V};
        // A player of this game's room, or of its world instance (a world session has no room: the instance's updates
        // are the list, #771).
        let known = |id: u32| {
            Some(id) == self.me
                || self.room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == id))
                || self.world.is_some() && self.told.contains_key(&id)
        };
        let ok = match ev {
            E::Sent { to, .. } => known(to),
            E::Offered { from, .. } => known(from) && Some(from) != self.me,
            E::Result { verdict: V::Won { winner }, .. } => known(winner) || self.names.contains_key(&winner),
            _ => true,
        };
        if !ok {
            return;
        }
        match ev {
            E::Accepted { challenge } => self.challenge_race = Some(challenge),
            E::Ended { challenge, .. } if self.challenge_race == Some(challenge) => self.challenge_race = None,
            _ => {}
        }
        self.out.push(NetEvent::Challenge(ev));
    }

    /// The server takes player challenges from this game (it offers the feature and the join took it).
    pub fn challenges_on(&self) -> bool {
        self.live() && self.client.features() & ob_net_proto::features::CHALLENGES != 0
    }

    /// The other players of the room or of the world instance this game can challenge (or report): everybody but this
    /// game, as the room lists them, or, in the shared world (which has no room, #771), the players the instance's
    /// updates told this game of.
    pub fn challengeable(&self) -> Vec<u32> {
        if self.world.is_some() {
            let mut ids: Vec<u32> = self.told.keys().copied().collect();
            ids.sort_unstable();
            return ids;
        }
        let me = self.me;
        self.room.as_ref().map(|r| r.players.iter().map(|p| p.id).filter(|&id| Some(id) != me).collect()).unwrap_or_default()
    }

    /// Challenges `to` to `race` (#778). The room is told this game is in free roam first: the server's busy test
    /// reads the last activity it was told, and the screens the race was picked on are busy.
    pub fn challenge(&mut self, to: u32, race: ob_net_proto::ChallengeRace) {
        self.set_activity_now(Activity::FreeRoam);
        self.client.send(ClientMsg::Challenge { to, race });
    }

    /// The answer to an offered challenge. An accept tells the room this game is free first, for the same reason.
    pub fn answer_challenge(&mut self, challenge: u32, accept: bool) {
        if accept {
            self.set_activity_now(Activity::FreeRoam);
        }
        self.client.send(ClientMsg::ChallengeAnswer { challenge, accept });
    }

    /// Takes this game's open challenge back.
    pub fn withdraw_challenge(&self, challenge: u32) {
        self.client.send(ClientMsg::ChallengeWithdraw { challenge });
    }

    /// Tells the room the activity now, whatever the pacing of [`Net::set_activity`].
    fn set_activity_now(&mut self, a: Activity) {
        if !matches!(self.link, Link::Online) || self.failover.is_some() {
            return;
        }
        if self.activity_told.map(|t| t.0) != Some(a) {
            self.client.send(ClientMsg::SetActivity(a));
            self.activity_told = Some((a, self.ticks));
        }
    }

    fn on_race(&mut self, ev: RaceEvent) {
        match ev {
            RaceEvent::Load { setup, racers } => {
                self.ready_sent.set(false);
                self.finish_sent.set(None);
                self.go_told = None;
                self.seen.clear();
                self.out.push(NetEvent::Load { setup, racers });
            }
            RaceEvent::Countdown { go_at_us } => {
                self.go_told = Some(go_at_us);
                self.out.push(NetEvent::Go { go_at_us });
            }
            RaceEvent::Aborted => {
                self.race_over();
                self.out.push(NetEvent::Aborted);
            }
            RaceEvent::CareerEvent { event } => self.out.push(NetEvent::CareerEvent { event }),
            // A busy player sits the race out (#767). Untrusted: only a player of the room state, never this game
            // itself (its own note comes from its own check of the load), and the name is the room state's.
            RaceEvent::SatOut { player, activity } => {
                let in_room = self.room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == player));
                if Some(player) != self.me && in_room {
                    self.out.push(NetEvent::SatOut { name: self.name_of(player), car: self.car_of(player), activity });
                }
            }
            RaceEvent::Results { setup, entries } => {
                self.race_over();
                let lines = entries
                    .iter()
                    .map(|e| ResultLine {
                        player: e.player,
                        name: self.name_of(e.player),
                        car: self.car_of(e.player),
                        place: e.place,
                        status: e.status,
                        value: e.value,
                        flagged: e.flagged,
                        time_ms: match e.value {
                            Some(RaceValue::Time(t)) => Some(t),
                            _ => None,
                        },
                    })
                    .collect();
                self.out.push(NetEvent::Results { setup, lines });
            }
        }
    }

    fn on_pose(&mut self, player: u32, p: &Pose) {
        if Some(player) == self.me || !self.told.contains_key(&player) {
            return;
        }
        if self.seen.len() < SEEN_MAX {
            self.seen.push(PoseSeen { player, position: p.position, sent_us: p.sent_us });
        }
        let time_s = self.clocks.entry(player).or_default().seconds(p.sent_us);
        if self.traffic_in.role.as_ref().is_some_and(|r| r.group != 0) {
            let q = &mut self.traffic_in.poses;
            if q.len() >= TRAFFIC_IN_MAX {
                q.remove(0);
            }
            q.push((player, stamp_seconds(self.client.server_time_us(), p.sent_us), *p));
        }
        self.feed.send(Feed::Pose {
            id: player,
            sample: PoseSample {
                time_s,
                epoch: p.epoch,
                position: p.position,
                rotation: p.orientation,
                velocity: p.velocity,
                steer: p.steer,
                throttle: p.throttle,
                rpm: p.rpm,
                speed: p.speed,
                gear: p.gear,
                lights: Lights(p.lights & (Lights::HEAD | Lights::BRAKE)),
                // The wire's activity (a checked enum) by its number; the drawing reads it back (`online_presence`).
                activity: p.activity as u8,
            },
        });
    }

    /// Once per simulation tick: the local car (`None` while there is no car in the world) goes out every second
    /// tick, the 30 Hz the server takes.
    pub fn tick(&mut self, car: Option<&LocalCar>) {
        self.ticks = self.ticks.wrapping_add(1);
        if !matches!(self.link, Link::Online) || self.ticks % 2 != 0 {
            return;
        }
        let Some(c) = car else { return };
        // A jump (World Map, Jump to Garage, a restart, a new world) or a new activity: the receivers do not blend
        // across it (#785). A car moves at most its speed times the time since the last pose; a place farther than
        // that from where the last pose would have taken it (with room for a crash's change of speed) is a jump.
        // In the room's own race the server counts every epoch change as a reset (`ob-server` plausibility), so
        // there only a long jump counts, as before.
        if let Some((last, last_v, act, at)) = self.last_sent {
            let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let d = len([c.position[0] - last[0], c.position[1] - last[1], c.position[2] - last[2]]);
            let gap_s = self.ticks.wrapping_sub(at).min(600) as f32 / TICK_HZ;
            let reach = if c.activity == Activity::Racing {
                20.0 + len(c.velocity) * 0.2
            } else {
                JUMP_SLACK_M + len(c.velocity).max(len(last_v)) * gap_s * 1.5
            };
            if d > reach || act != c.activity {
                self.bump_epoch();
            }
        } else {
            self.bump_epoch();
        }
        let pose = Pose {
            seq: 0,
            sent_us: 0,
            epoch: self.epoch,
            activity: c.activity,
            position: c.position,
            velocity: c.velocity,
            orientation: c.orientation,
            spin: c.spin,
            steer: c.steer.clamp(-1.0, 1.0),
            throttle: c.throttle.clamp(0.0, 1.0),
            brake: c.brake.clamp(0.0, 1.0),
            rpm: c.rpm.max(0.0),
            speed: c.speed,
            gear: c.gear,
            lights: c.lights & ob_net_proto::lights::ALL,
        };
        if self.client.send_pose(pose) {
            self.last_sent = Some((c.position, c.velocity, c.activity, self.ticks));
        } else {
            // Too soon for the server's cap: the next tick tries again.
            self.ticks = self.ticks.wrapping_sub(1);
        }
    }

    /// Leaves politely (the host's server stops with it).
    pub fn close(mut self) {
        self.leaving = true;
        if self.server.is_some() && !self.client.handover_ready() {
            // The others hold the successor's fingerprint before the host leaves (#718): give the room a moment to say so.
            let end = std::time::Instant::now() + std::time::Duration::from_millis(800);
            while std::time::Instant::now() < end && !self.client.handover_ready() {
                let _ = self.client.poll_events();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        self.client.close();
        if let Some((s, _)) = self.server.take() {
            s.stop();
        }
    }

    /// Tests: the in-process server's handle.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn server(&self) -> Option<&ServerHandle> {
        self.server.as_ref().map(|(h, _)| h)
    }

    /// Tests: this game's standby port and the address it reports for it (the local network's address is not known
    /// to a test).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn test_standby(&mut self, port: u16) {
        self.standby = Some(port);
        let reach = Reach { kind: ReachKind::Lan, addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)] };
        self.client.report_reach(reach);
    }

    /// Tests: the hosted server, taken out (the host's game dies with it).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn test_take_server(&mut self) -> Option<ServerHandle> {
        self.server.take().map(|(h, _)| h)
    }

    /// Poses the current connection took in (a new connection after a takeover starts again from 0).
    pub fn poses_received(&self) -> u64 {
        self.client.stats().poses_received
    }

    /// Everybody holds the successor's key (#718): the host may go now without the room ending.
    pub fn handover_ready(&self) -> bool {
        self.client.handover_ready()
    }

    /// Tests: the client's connection.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn client(&self) -> &Client {
        &self.client
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first code and a renewed one name the router's public port when one is mapped, else the local one, and
    /// both carry the room's secret.
    #[test]
    fn a_host_code_names_the_mapped_port() {
        let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        s.discovery = None;
        let h = s.start().unwrap();
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9));
        let local = h.local_addr().port();
        let plain = JoinCode::parse(&host_code_text(&h, ip, None)).unwrap();
        assert_eq!(plain.addr, SocketAddr::new(ip, local));
        let mapped = JoinCode::parse(&host_code_text(&h, ip, Some(40_001))).unwrap();
        assert_eq!(mapped.addr, SocketAddr::new(ip, 40_001));
        assert_eq!(mapped.auth, h.join_code(ip).auth, "the room's secret");
        assert_eq!(mapping_port(&None), None);
    }

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn port_mapping_is_opt_in_and_only_for_a_host() {
        let base = [(env::NAME, "Ann"), (env::HOST, "/x/id")];
        let role = |extra: &[(&str, &str)]| {
            let all: Vec<_> = base.iter().chain(extra.iter()).cloned().collect();
            OnlineConfig::from_vars(vars(&all)).unwrap()
        };
        let pm = |c: Result<OnlineConfig, String>| match c.unwrap().role {
            Role::Host { portmap, .. } => portmap,
            _ => panic!(),
        };
        assert_eq!(pm(role(&[])), None, "off unless asked");
        assert_eq!(pm(role(&[(env::PORTMAP, "off")])), None);
        assert_eq!(pm(role(&[(env::PORTMAP, "on")])).map(|a| a.protocol), Some(ob_net::portmap::Protocol::Auto));
        assert_eq!(pm(role(&[(env::PORTMAP, "upnp")])).map(|a| a.protocol), Some(ob_net::portmap::Protocol::Upnp));
        assert!(role(&[(env::PORTMAP, "bogus")]).is_err());
        // A joiner never maps: the variable is not even read.
        let j = OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::JOIN, "x"), (env::PORTMAP, "on")]));
        assert!(!matches!(j, Some(Ok(OnlineConfig { role: Role::Host { .. }, .. }))));
    }

    #[test]
    fn the_status_file_names_the_outcome() {
        use ob_net::portmap::PortMapStatus as S;
        let t = portmap_status_text(&S::Mapped { protocol: "UPnP", external: "203.0.113.7:27020".parse().unwrap() });
        assert!(t.starts_with("portmap ok\naddress 203.0.113.7\n") && t.contains("port opened automatically"));
        let t = portmap_status_text(&S::NotPublic { protocol: "UPnP", address: "100.70.0.1".parse().unwrap(), shared_provider: true });
        assert!(t.starts_with("portmap shared\n") && t.contains("carrier-grade"));
        assert!(portmap_status_text(&S::Failed("x".into())).starts_with("portmap failed\naddress \n"));
    }

    /// The relay permission and the status file come from the environment; the defaults ask for neither.
    #[test]
    fn the_relay_permission_and_the_status_file_are_read_from_the_environment() {
        let get = |extra: &[(&str, &str)]| {
            let room = ob_net::RoomCode { room: ob_net::RoomId::from_bits(5), secret: ob_net::Secret::from_bits(99) }.to_text();
            let mut all = vec![(env::NAME, "Ann"), (env::JOIN, room.as_str()), (env::RENDEZVOUS, "203.0.113.5:27030")];
            all.extend_from_slice(extra);
            OnlineConfig::from_vars(vars(&all)).unwrap().unwrap()
        };
        let d = get(&[]);
        assert!(d.relay, "the relay is a last resort unless the player says no");
        assert_eq!(d.connection_file, None);
        assert!(!get(&[(env::RELAY, "off")]).relay);
        assert!(get(&[(env::RELAY, "on")]).relay);
        assert_eq!(get(&[(env::CONNECTION, "/x/c.txt")]).connection_file, Some(PathBuf::from("/x/c.txt")));
    }

    /// A host's file says waiting with the room code, then counts a joiner; a joiner's says the route and the ping;
    /// both say the run is over when the game drops the connection. A start that fails says why.
    #[test]
    fn the_status_file_follows_the_connection() {
        use ob_net::{ConnStatus, Phase};
        let dir = std::env::temp_dir().join(format!("ob-online-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hf = dir.join("host-status.txt");
        let jf = dir.join("join-status.txt");
        let read = |f: &std::path::Path| ConnStatus::parse(&std::fs::read_to_string(f).unwrap()).unwrap();
        let cfg = OnlineConfig {
            name: "Host".into(),
            role: Role::Host {
                identity: dir.join("id"),
                advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                port: 0,
                portmap: None,
                status_file: None,
            },
            rendezvous: None,
            relay: true,
            connection_file: Some(hf.clone()),
            pass: None,
        };
        let (mut host, _rx) = Net::start(&cfg, 0, 0, vec!["350Z".into()], None).unwrap();
        assert_eq!(read(&hf).phase, Phase::Connecting, "before the room is joined");
        let pump = |nets: &mut [&mut Net], done: &dyn Fn(&[&mut Net]) -> bool| {
            for _ in 0..600 {
                for n in nets.iter_mut() {
                    n.poll();
                }
                if done(nets) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            false
        };
        assert!(pump(&mut [&mut host], &|n| n[0].link == Link::Online));
        let s = read(&hf);
        assert!(s.host && s.phase == Phase::Waiting && s.players == 1, "{s:?}");
        assert!(!s.room_code.is_empty() && !s.port_mapped && !s.registered, "{s:?}");
        assert_eq!(s.summary(), "Waiting for players");
        let code = JoinCode::parse(host.code.as_deref().unwrap()).unwrap();
        let (mut guest, _rx2) = Net::connect("Guest", code, 0, 0, vec!["350Z".into()], None, None).unwrap();
        guest.status_file = Some(jf.clone());
        assert!(pump(&mut [&mut host, &mut guest], &|n| n[0].player_count() == 2 && n[1].link == Link::Online));
        guest.publish(true);
        let j = read(&jf);
        assert_eq!(j.phase, Phase::Connected);
        assert_eq!(j.route, Some(ob_net::Route::LocalNetwork), "the host is at a loopback address: never left the machine");
        assert!(j.summary().starts_with("Connected, local network"), "{}", j.summary());
        assert_eq!(read(&hf).players, 2);
        assert_eq!(read(&hf).summary(), "Hosting, 2 players");
        drop(guest);
        assert_eq!(read(&jf).phase, Phase::Ended);
        drop(host);
        assert_eq!(read(&hf).phase, Phase::Ended);
        // A start that cannot happen (the key file's folder is a file): the page gets the reason.
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, "x").unwrap();
        let bad = OnlineConfig {
            role: Role::Host {
                identity: blocked.join("id"),
                advertise: None,
                port: 0,
                portmap: None,
                status_file: None,
            },
            ..cfg
        };
        assert!(Net::start(&bad, 0, 0, vec![], None).is_err());
        let f = read(&hf);
        assert_eq!(f.phase, Phase::Failed);
        assert!(!f.reason.is_empty() && !f.reason.starts_with("online:"), "{f:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_request_means_no_online() {
        assert!(OnlineConfig::from_vars(vars(&[])).is_none());
        assert!(OnlineConfig::from_vars(vars(&[(env::NAME, "Ann")])).is_none(), "a name alone asks for nothing");
        assert!(OnlineConfig::from_vars(vars(&[(env::JOIN, "  ")])).is_none());
    }

    #[test]
    fn a_player_name_with_the_native_line_break_is_refused() {
        let code = JoinCode::with_secret("127.0.0.1:27020".parse().unwrap(), ob_net::Secret::from_bits(7)).to_text();
        let get = |n: &str| OnlineConfig::from_vars(vars(&[(env::NAME, n), (env::JOIN, &code)])).unwrap();
        assert!(get("Ann").is_ok());
        assert!(get("Zo\u{e9}").is_ok());
        assert!(get("a^b").is_err(), "^ breaks a line wherever the name is drawn");
    }

    #[test]
    fn a_request_is_checked() {
        let code = JoinCode::with_secret("127.0.0.1:27020".parse().unwrap(), ob_net::Secret::from_bits(7)).to_text();
        let ok = OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::JOIN, &code)])).unwrap().unwrap();
        assert!(matches!(ok.role, Role::Join(_)));
        assert!(OnlineConfig::from_vars(vars(&[(env::JOIN, &code)])).unwrap().is_err(), "no name");
        assert!(OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::JOIN, "zzz")])).unwrap().is_err(), "bad code");
        let host = OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::HOST, "/x/id"), (env::PORT, "30000")]))
            .unwrap()
            .unwrap();
        assert!(matches!(host.role, Role::Host { port: 30000, .. }));
        assert!(
            OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::HOST, "/x/id"), (env::ADVERTISE, "nope")]))
                .unwrap()
                .is_err()
        );
        assert!(
            OnlineConfig::from_vars(vars(&[(env::NAME, "Ann"), (env::HOST, "/x/id"), (env::JOIN, &code)]))
                .unwrap()
                .is_err()
        );
    }

    /// The meeting server is unset by default (the game holds no server address) and must be an address with a port.
    #[test]
    fn the_meeting_server_is_off_unless_given_and_checked() {
        let host = |extra: &[(&str, &str)]| {
            let mut v = vec![(env::NAME, "Ann"), (env::HOST, "/x/id")];
            v.extend_from_slice(extra);
            OnlineConfig::from_vars(vars(&v)).unwrap()
        };
        assert_eq!(host(&[]).unwrap().rendezvous, None);
        assert_eq!(host(&[(env::RENDEZVOUS, " ")]).unwrap().rendezvous, None);
        assert_eq!(
            host(&[(env::RENDEZVOUS, "203.0.113.5:27030")]).unwrap().rendezvous,
            Some("203.0.113.5:27030".parse().unwrap())
        );
        assert_eq!(
            host(&[(env::RENDEZVOUS, "203.0.113.5")]).unwrap().rendezvous,
            Some("203.0.113.5:27020".parse().unwrap()),
            "no port: the default one"
        );
        assert!(host(&[(env::RENDEZVOUS, "203.0.113.5:0")]).is_err(), "port 0");
        assert!(host(&[(env::RENDEZVOUS, "meet.example")]).is_err(), "not an address");
    }

    #[test]
    fn the_sender_clock_is_made_steady_over_its_wrap() {
        let mut c = ClockUnwrap::default();
        let a = c.seconds(u32::MAX - 1_000_000);
        let b = c.seconds(500_000); // over the wrap
        assert!(b > a && (b - a - 1.5).abs() < 0.01, "{a} {b}");
        let old = c.seconds(u32::MAX - 600_000); // an old one that overtook
        assert!(old < b && old > a);
        let c2 = c.seconds(900_000);
        assert!(c2 > b);
    }
}
