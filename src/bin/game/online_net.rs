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
    Activity, ClientMsg, FinishStatus, KickReason, Pose, Profile, RaceEvent, RacePhase, RaceSetup, RaceValue,
    RefuseReason, RoomState, ServerMsg,
};
use ob_presence::{Feed, FeedSender, Lights, PoseSample};
use ob_server::{Server, ServerConfig, ServerHandle, TrackTable};
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// The default UDP port a hosted game listens on.
pub(crate) const DEFAULT_PORT: u16 = 27020;
/// The room everybody joins (one room per server for now).
pub(crate) const ROOM: &str = "lobby";

/// The environment variables the launcher sets (and a player may set by hand).
pub(crate) mod env {
    /// The player's name in the room.
    pub(crate) const NAME: &str = "OVERBRIGHT_ONLINE_NAME";
    /// A join code: connect to that server.
    pub(crate) const JOIN: &str = "OVERBRIGHT_ONLINE_JOIN";
    /// A file holding the server's identity: host a game (the in-process server), keeping that join code.
    pub(crate) const HOST: &str = "OVERBRIGHT_ONLINE_HOST";
    /// The address the join code names for a hosted game (default: this machine's LAN address).
    pub(crate) const ADVERTISE: &str = "OVERBRIGHT_ONLINE_ADVERTISE";
    /// The UDP port a hosted game listens on.
    pub(crate) const PORT: &str = "OVERBRIGHT_ONLINE_PORT";
    /// A meeting server (`ob-server --rendezvous`, `IP:PORT`): a host registers its room part there, a joiner with a
    /// room code finds the host there (direct, then hole punching, then its relay). Empty: none (the default; the
    /// game holds no server address).
    pub(crate) const RENDEZVOUS: &str = "OVERBRIGHT_ONLINE_RENDEZVOUS";
    /// `off`: never use the meeting server's relay (a host does not offer it, a joiner does not fall back to it).
    /// Unset or `on`: the relay is the last resort after a direct and a punched try. Only read with a meeting server.
    pub(crate) const RELAY: &str = "OVERBRIGHT_ONLINE_RELAY";
    /// A file the game keeps its connection status in (`ob_net::ConnStatus`, the launcher's Online page reads it).
    /// Unset: nothing is written.
    pub(crate) const CONNECTION: &str = "OVERBRIGHT_ONLINE_CONNECTION";
    /// Ask the home router to forward the hosted port: `on` / `auto` (NAT-PMP, then UPnP), `upnp` or `natpmp`. Unset
    /// or `off`: nothing is asked and no socket is opened for it.
    pub(crate) const PORTMAP: &str = "OVERBRIGHT_ONLINE_PORTMAP";
    /// A file the game writes the mapping's result to (the launcher's Online page reads it).
    pub(crate) const PORTMAP_PRIVATE_OK: &str = "OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK";
    pub(crate) const STATUS: &str = "OVERBRIGHT_ONLINE_STATUS";
}

/// What the player asked of the router.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PortMapAsk {
    pub(crate) protocol: ob_net::portmap::Protocol,
    /// Test networks only (`OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK`): accept a private address as the router's.
    pub(crate) allow_private: bool,
}

/// How this run takes part.
#[derive(Clone, Debug)]
pub(crate) enum Role {
    /// Run the server in this process and play on it.
    Host { identity: PathBuf, advertise: Option<IpAddr>, port: u16, portmap: Option<PortMapAsk>, status_file: Option<PathBuf> },
    /// Join the server a join code names.
    Join(JoinTarget),
}

/// What an online run needs.
#[derive(Clone, Debug)]
pub(crate) struct OnlineConfig {
    pub(crate) name: String,
    pub(crate) role: Role,
    /// The meeting server ([`env::RENDEZVOUS`]); `None` by default.
    pub(crate) rendezvous: Option<SocketAddr>,
    /// The relay may be used ([`env::RELAY`]); default yes.
    pub(crate) relay: bool,
    /// Where the connection status is kept ([`env::CONNECTION`]).
    pub(crate) connection_file: Option<PathBuf>,
}

impl OnlineConfig {
    /// The run's online request from the environment: `None` when none was made (the default: no network code
    /// runs), `Some(Err)` for a request that cannot be followed.
    pub(crate) fn from_env() -> Option<Result<OnlineConfig, String>> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    pub(crate) fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Result<OnlineConfig, String>> {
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
                    a.trim()
                        .parse::<SocketAddr>()
                        .map_err(|_| format!("online: the meeting server `{a}` is not an address with a port"))?,
                ),
                None => None,
            };
            let relay = !get(env::RELAY).is_some_and(|v| matches!(v.trim(), "off" | "0"));
            let connection_file = connection_file(&get);
            Ok(OnlineConfig { name, role, rendezvous, relay, connection_file })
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
pub(crate) fn write_start_failure(file: Option<&std::path::Path>, host: bool, why: &str) {
    if let Some(f) = file {
        let mut s = ob_net::ConnStatus::new(host);
        s.phase = ob_net::Phase::Failed;
        s.reason = ob_net::status::plain_reason(why);
        write_status(f, &s);
    }
}

/// The status file named by the process environment (for a start that failed before its configuration was read).
pub(crate) fn connection_file_from_env() -> Option<PathBuf> {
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

/// Where the connection is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Connecting,
    /// Joined the room.
    Online,
    /// Over; the text says why.
    Closed(String),
}

/// One line of a finished race's results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResultLine {
    pub(crate) name: String,
    pub(crate) place: u8,
    pub(crate) status: FinishStatus,
    /// The time or score (`Finished` only).
    pub(crate) value: Option<RaceValue>,
    /// The time, for the lines that carry one.
    pub(crate) time_ms: Option<u32>,
    /// The server doubts this result (impossible speed, a jump, a finish that does not fit).
    pub(crate) flagged: bool,
}

/// What the game must act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NetEvent {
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
    /// The server turned a request down (words for the player).
    Notice(String),
    Closed(String),
}

/// The local car as the game hands it over: plain numbers in the game's world axes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LocalCar {
    pub(crate) position: [f32; 3],
    pub(crate) orientation: [f32; 4],
    pub(crate) velocity: [f32; 3],
    pub(crate) spin: [f32; 3],
    /// The game's steering sign (positive left) over its lock: -1..1.
    pub(crate) steer: f32,
    pub(crate) throttle: f32,
    pub(crate) brake: f32,
    pub(crate) rpm: f32,
    pub(crate) speed: f32,
    pub(crate) gear: i8,
    pub(crate) lights: u8,
    pub(crate) activity: Activity,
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
pub(crate) struct Net {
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
    pub(crate) code: Option<String>,
    /// Where the connection status is kept, what was written last and when.
    status_file: Option<PathBuf>,
    last_status: Option<(ob_net::ConnStatus, std::time::Instant)>,
    /// The router's forwarded port while this game hosts (removed when the game drops it).
    pub(crate) portmap: Option<ob_net::portmap::PortMapping>,
    feed: FeedSender,
    car_names: Vec<String>,
    profile: Profile,
    pub(crate) link: Link,
    pub(crate) me: Option<u32>,
    pub(crate) room: Option<RoomState>,
    /// The players the feed was told about, with the car it was told.
    told: HashMap<u32, (String, u16)>,
    clocks: HashMap<u32, ClockUnwrap>,
    epoch: u8,
    last_sent: Option<([f32; 3], Activity)>,
    ticks: u32,
    out: Vec<NetEvent>,
    /// The last race phase the room reported (to tell a new one).
    phase: RacePhase,
    /// The poses that came in since the game last took them: who, where (the game's world axes) and when the sender
    /// took it (its clock as the server's, modulo 2^32 microseconds). The live race order follows them.
    seen: Vec<PoseSeen>,
    /// The players the server removed for flagged results, as it last told the host.
    barred: Vec<String>,
}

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
pub(crate) struct PoseSeen {
    pub(crate) player: u32,
    pub(crate) position: [f32; 3],
    /// The server clock when the sender took it, microseconds modulo 2^32.
    pub(crate) sent_us: u32,
}

/// The most poses kept for the game to take (about 16 players at 30 Hz for a second).
const SEEN_MAX: usize = 512;

impl Net {
    /// Starts the run's online part: the server first when hosting, then the connection. Returns the feed's
    /// receiving end for `RemotePlayers::attach`. `car` indexes `car_names` (the car the player drives).
    pub(crate) fn start(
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
                s.config = ServerConfig { tracks, ..ServerConfig::default() };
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
            Role::Join(JoinTarget::Room(room)) if cfg.rendezvous.is_some() => {
                let meet = ob_net::Meet { rendezvous: cfg.rendezvous.expect("checked"), code: *room, relay: cfg.relay };
                // The code's address is not used: the meeting server names the host.
                let unused = JoinCode::with_secret(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0), room.secret);
                return Self::connect_with(&cfg.name, unused, car, color, car_names, None, None, Some(meet));
            }
            Role::Join(target) => {
                found_local = matches!(target, JoinTarget::Room(_));
                let code = match target {
                    JoinTarget::Direct(c) => *c,
                    // A room code: its host answers on the local network to its room part.
                    JoinTarget::Room(room) => ob_net::discovery::join_by_room(
                        *room,
                        ob_net::discovery::DISCOVERY_PORT,
                        std::time::Duration::from_millis(1500),
                    )
                    .map_err(|e| format!("online: {e}"))?,
                };
                (None, None, code)
            }
        };
        let (mut net, rx) = Self::connect(&cfg.name, join, car, color, car_names, server, code)?;
        net.found_local = found_local;
        net.portmap = mapped;
        net.rendezvous = net.server.is_some() && cfg.rendezvous.is_some();
        Ok((net, rx))
    }

    /// Connects to `code` (tests: a server they started).
    pub(crate) fn connect(
        name: &str,
        code: JoinCode,
        car: u16,
        color: u32,
        car_names: Vec<String>,
        server: Option<(ServerHandle, IpAddr)>,
        host_code: Option<String>,
    ) -> Result<(Net, Receiver<Feed>), String> {
        Self::connect_with(name, code, car, color, car_names, server, host_code, None)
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
    ) -> Result<(Net, Receiver<Feed>), String> {
        let (tx, rx) = ob_presence::feed();
        let profile = Profile { name: name.into(), car, color };
        let req = JoinRequest { room: ROOM.into(), profile: profile.clone(), resume: None };
        let mut opts = ClientOptions { build: ob_core::build_info::VERSION.to_string(), ..ClientOptions::default() };
        if meet.is_some() {
            // Direct, punch and relay each get their own time inside.
            opts.connect_timeout = std::time::Duration::from_secs(8);
            opts.meet = meet;
        }
        let client = Client::connect(&code, req, opts).map_err(|e| format!("online: {e}"))?;
        let net = Net {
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
            clocks: HashMap::new(),
            epoch: 0,
            last_sent: None,
            ticks: 0,
            out: Vec::new(),
            phase: RacePhase::Idle,
            seen: Vec::new(),
            barred: Vec::new(),
        };
        Ok((net, rx))
    }

    /// How this game reached the host (`None` while connecting; a host's own connection is direct).
    pub(crate) fn path(&self) -> Option<ob_net::PathKind> {
        self.client.path()
    }

    /// Hosting: the room code (room part and secret) a player on the same network, or with the same meeting server,
    /// joins with.
    pub(crate) fn room_code(&self) -> Option<String> {
        self.server.as_ref().map(|(h, _)| h.room_code().to_text())
    }

    pub(crate) fn is_host(&self) -> bool {
        matches!((self.me, &self.room), (Some(m), Some(r)) if r.host == m)
    }

    /// The other players in the room (name, in the race).
    pub(crate) fn others(&self) -> Vec<(u32, String)> {
        let me = self.me;
        self.room
            .iter()
            .flat_map(|r| r.players.iter())
            .filter(|p| Some(p.id) != me)
            .map(|p| (p.id, p.profile.name.clone()))
            .collect()
    }

    pub(crate) fn name_of(&self, id: u32) -> String {
        self.room
            .as_ref()
            .and_then(|r| r.players.iter().find(|p| p.id == id))
            .map_or_else(|| format!("Player {id}"), |p| p.profile.name.clone())
    }

    /// The poses that came in since the last call, in the order they arrived.
    pub(crate) fn take_seen(&mut self) -> Vec<PoseSeen> {
        std::mem::take(&mut self.seen)
    }

    /// The server's clock now, microseconds.
    pub(crate) fn server_time_us(&self) -> u64 {
        self.client.server_time_us()
    }

    pub(crate) fn rtt_ms(&self) -> f32 {
        self.client.stats().rtt_ms
    }

    /// Players in the room, this one included.
    pub(crate) fn player_count(&self) -> usize {
        self.room.as_ref().map_or(0, |r| r.players.len())
    }

    /// The connection as the shared status ([`ob_net::ConnStatus`]): the page, the file and the status line all
    /// read this.
    pub(crate) fn conn_status(&self) -> ob_net::ConnStatus {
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

    /// The status line: shown only while online.
    pub(crate) fn status_text(&self) -> String {
        format!("Online: {}", self.conn_status().summary())
    }

    /// The car this player drives changed: the room is told (the others load its model).
    pub(crate) fn set_car(&mut self, car: u16) {
        if self.profile.car != car {
            self.profile.car = car;
            self.client.send(ClientMsg::SetProfile(self.profile.clone()));
        }
    }

    /// The host picks the race everybody loads.
    pub(crate) fn pick_race(&self, setup: RaceSetup) {
        self.client.pick_race(setup);
    }

    /// The host picks the sprint everybody loads.
    #[cfg(test)]
    pub(crate) fn pick_sprint(&self, sprint: u32) {
        self.pick_race(RaceSetup::sprint(sprint));
    }

    /// The removed players the host can let back in (empty for a guest).
    pub(crate) fn barred(&self) -> &[String] {
        &self.barred
    }

    /// Host: lets a player the server removed for flagged results join the room again.
    pub(crate) fn let_rejoin(&self, name: &str) {
        self.client.send(ob_net_proto::ClientMsg::LetRejoin { name: name.to_string() });
    }

    /// This client has loaded the picked sprint.
    pub(crate) fn race_ready(&self) {
        self.client.race_ready();
    }

    /// This client crossed the line `time_ms` after the green.
    pub(crate) fn finish(&self, time_ms: u32) {
        self.client.finish(RaceValue::Time(time_ms));
    }

    /// This client's race ended without a finish (a blown engine, a false start): the room lists it as "did not finish".
    pub(crate) fn did_not_finish(&self) {
        self.client.send(ClientMsg::DidNotFinish);
    }

    /// This client finished the race with this time or score.
    pub(crate) fn finish_value(&self, value: RaceValue) {
        self.client.finish(value);
    }

    /// The next pose is a jump (the car was placed: a reset, a new race): the receivers do not blend across it.
    pub(crate) fn bump_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Everything the server told since the last call: the feed gets its values, the rest is returned.
    pub(crate) fn poll(&mut self) -> Vec<NetEvent> {
        for ev in self.client.poll_events() {
            match ev {
                ClientEvent::Connected => {}
                ClientEvent::Msg(m) => self.on_msg(m),
                ClientEvent::Pose { player, pose, .. } => self.on_pose(player, &pose),
                ClientEvent::Closed(why) => {
                    if !matches!(self.link, Link::Closed(_)) {
                        self.link = Link::Closed(why.clone());
                        self.forget_all();
                        self.out.push(NetEvent::Closed(why));
                    }
                }
            }
        }
        self.check_code();
        self.publish(false);
        std::mem::take(&mut self.out)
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
        self.clocks.clear();
        self.seen.clear();
    }

    fn on_msg(&mut self, m: ServerMsg) {
        match m {
            ServerMsg::Hello { .. } => {}
            ServerMsg::Joined { player, .. } => {
                self.me = Some(player);
                self.link = Link::Online;
            }
            ServerMsg::Refused(r) => {
                let why = match r {
                    RefuseReason::VersionMismatch { server } => {
                        format!("the server speaks online version {server}; this game speaks {}: update the older one", ob_net_proto::PROTOCOL_VERSION)
                    }
                    RefuseReason::ServerFull | RefuseReason::RoomFull => "the server is full".to_string(),
                    RefuseReason::NameTaken => "that name is taken there: pick another".to_string(),
                    RefuseReason::BadName => "that name is not allowed".to_string(),
                    RefuseReason::Protocol => "protocol error".to_string(),
                    RefuseReason::Removed => "the host's server removed you from that room for flagged results".to_string(),
                    RefuseReason::Other(s) => s,
                };
                self.link = Link::Closed(why.clone());
                self.out.push(NetEvent::Closed(why));
            }
            ServerMsg::Kicked(k) => {
                let why = match k {
                    KickReason::Malformed => "removed for bad messages".to_string(),
                    KickReason::RateLimit => "removed for sending too much".to_string(),
                    KickReason::Timeout => "timed out".to_string(),
                    KickReason::Replaced => "joined again from elsewhere".to_string(),
                    KickReason::ServerClosing => "the server stopped".to_string(),
                    KickReason::Other(s) => s,
                };
                self.link = Link::Closed(why.clone());
                self.forget_all();
                self.out.push(NetEvent::Closed(why));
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
            ServerMsg::Said { .. } => {}
            ServerMsg::Race(ev) => self.on_race(ev),
            ServerMsg::Error(code) => {
                use ob_net_proto::ErrorCode as E;
                let text = match code {
                    E::NotHost => "Only the host can do that",
                    E::RaceBusy => "A race is already running",
                    E::NoRace => "There is no race",
                    E::NotInRoom => "Not in a room",
                    E::BadFinish => "The server did not accept the finish time",
                    E::SayTooFast => "Too fast",
                    E::NameTaken => "That name is taken",
                    E::BadRace => "The server cannot run that race",
                };
                self.out.push(NetEvent::Notice(text.to_string()));
            }
        }
    }

    fn on_room(&mut self, rs: RoomState) {
        let me = self.me;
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
        }
        self.phase = rs.race;
        self.room = Some(rs);
    }

    fn on_race(&mut self, ev: RaceEvent) {
        match ev {
            RaceEvent::Load { setup, racers } => {
                self.seen.clear();
                self.out.push(NetEvent::Load { setup, racers });
            }
            RaceEvent::Countdown { go_at_us } => self.out.push(NetEvent::Go { go_at_us }),
            RaceEvent::Aborted => self.out.push(NetEvent::Aborted),
            RaceEvent::Results { setup, entries } => {
                let lines = entries
                    .iter()
                    .map(|e| ResultLine {
                        name: self.name_of(e.player),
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
            },
        });
    }

    /// Once per simulation tick: the local car (`None` while there is no car in the world) goes out every second
    /// tick, the 30 Hz the server takes.
    pub(crate) fn tick(&mut self, car: Option<&LocalCar>) {
        self.ticks = self.ticks.wrapping_add(1);
        if !matches!(self.link, Link::Online) || self.ticks % 2 != 0 {
            return;
        }
        let Some(c) = car else { return };
        // A jump (a reset, a new world) or a new activity: the receivers do not blend across it.
        if let Some((last, act)) = self.last_sent {
            let d = ((c.position[0] - last[0]).powi(2)
                + (c.position[1] - last[1]).powi(2)
                + (c.position[2] - last[2]).powi(2))
            .sqrt();
            let v = (c.velocity[0].powi(2) + c.velocity[1].powi(2) + c.velocity[2].powi(2)).sqrt();
            if d > 20.0 + v * 0.2 || act != c.activity {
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
            self.last_sent = Some((c.position, c.activity));
        } else {
            // Too soon for the server's cap: the next tick tries again.
            self.ticks = self.ticks.wrapping_sub(1);
        }
    }

    /// Leaves politely (the host's server stops with it).
    pub(crate) fn close(mut self) {
        self.client.close();
        if let Some((s, _)) = self.server.take() {
            s.stop();
        }
    }

    /// Tests: the in-process server's handle.
    #[cfg(test)]
    pub(crate) fn server(&self) -> Option<&ServerHandle> {
        self.server.as_ref().map(|(h, _)| h)
    }

    /// Tests: the client's connection.
    #[cfg(test)]
    pub(crate) fn client(&self) -> &Client {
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
        assert!(host(&[(env::RENDEZVOUS, "203.0.113.5")]).is_err(), "no port");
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
